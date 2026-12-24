use axum::extract::{FromRef, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Serialize;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::auth::{AuthToken, OidcVerifier, TokenVerifier};
use crate::error::ApiError;
use crate::patterns;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub verifier: Arc<dyn TokenVerifier>,
    pub admin_identities: Arc<HashSet<(String, String)>>,
}

impl FromRef<AppState> for PgPool {
    fn from_ref(state: &AppState) -> Self {
        state.pool.clone()
    }
}

#[derive(Clone)]
pub struct AuthUser {
    pub id: i64,
    pub issuer: String,
    pub subject: String,
    pub is_admin: bool,
}

pub struct Config {
    pub database_url: String,
    pub bind_addr: String,
    pub oidc_issuer: String,
    pub oidc_audience: String,
    pub oidc_jwks_url: String,
    pub admin_identities: HashSet<(String, String)>,
}

impl Config {
    pub fn from_env() -> Result<Self, Box<dyn std::error::Error>> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    fn from_lookup(
        mut lookup: impl FnMut(&str) -> Option<String>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        fn required(
            name: &str,
            lookup: &mut impl FnMut(&str) -> Option<String>,
        ) -> Result<String, Box<dyn std::error::Error>> {
            lookup(name)
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| format!("required environment variable {name} is missing").into())
        }

        let admin_identities =
            parse_admin_identities(&lookup("DAISY_ADMIN_IDENTITIES").unwrap_or_default());
        let oidc_issuer = required("DAISY_OIDC_ISSUER", &mut lookup)?;
        let oidc_jwks_url = required("DAISY_OIDC_JWKS_URL", &mut lookup)?;
        validate_oidc_url(&oidc_issuer, "DAISY_OIDC_ISSUER")?;
        validate_oidc_url(&oidc_jwks_url, "DAISY_OIDC_JWKS_URL")?;
        Ok(Self {
            database_url: required("DAISY_DATABASE_URL", &mut lookup)?,
            bind_addr: lookup("DAISY_BIND_ADDR")
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| "127.0.0.1:3000".to_string()),
            oidc_issuer,
            oidc_audience: required("DAISY_OIDC_AUDIENCE", &mut lookup)?,
            oidc_jwks_url,
            admin_identities,
        })
    }
}

fn validate_oidc_url(value: &str, name: &str) -> Result<(), Box<dyn std::error::Error>> {
    let url = reqwest::Url::parse(value)
        .map_err(|error| format!("{name} must be an absolute URL: {error}"))?;
    let host = url
        .host_str()
        .ok_or_else(|| format!("{name} must include a host"))?;
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .map(|address| address.is_loopback())
            .unwrap_or(false);
    match url.scheme() {
        "https" => Ok(()),
        "http" if loopback => Ok(()),
        _ => {
            Err(format!("{name} must use https, except loopback http for local development").into())
        }
    }
}

pub fn parse_admin_identities(value: &str) -> HashSet<(String, String)> {
    value
        .split(',')
        .filter_map(|entry| {
            let (issuer, subject) = entry.trim().split_once('|')?;
            if issuer.is_empty() || subject.is_empty() {
                None
            } else {
                Some((issuer.to_string(), subject.to_string()))
            }
        })
        .collect()
}

pub async fn run_migrations(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("../../../data/migrations").run(pool).await
}

async fn upsert_user(pool: &PgPool, token: &AuthToken) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO users (issuer, subject, email, display_name) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (issuer, subject) DO UPDATE SET \
         last_seen_at = now(), \
         email = COALESCE(EXCLUDED.email, users.email), \
         display_name = COALESCE(EXCLUDED.display_name, users.display_name) \
         RETURNING id",
    )
    .bind(&token.issuer)
    .bind(&token.subject)
    .bind(&token.email)
    .bind(&token.display_name)
    .fetch_one(pool)
    .await
}

pub async fn require_auth(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let header = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .ok_or(ApiError::Unauthorized)?;
    let token = header
        .strip_prefix("Bearer ")
        .filter(|token| !token.is_empty() && !token.chars().any(char::is_whitespace))
        .ok_or(ApiError::Unauthorized)?;
    let claims = state
        .verifier
        .verify(token)
        .await
        .map_err(|_| ApiError::Unauthorized)?;
    let is_admin = state
        .admin_identities
        .contains(&(claims.issuer.clone(), claims.subject.clone()));
    let user_id = upsert_user(&state.pool, &claims).await?;
    request.extensions_mut().insert(AuthUser {
        id: user_id,
        issuer: claims.issuer,
        subject: claims.subject,
        is_admin,
    });
    Ok(next.run(request).await)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MeResponse {
    id: i64,
    issuer: String,
    subject: String,
    is_admin: bool,
}

async fn health() -> &'static str {
    "ok"
}

async fn me(Extension(user): Extension<AuthUser>) -> Json<MeResponse> {
    Json(MeResponse {
        id: user.id,
        issuer: user.issuer,
        subject: user.subject,
        is_admin: user.is_admin,
    })
}

pub fn build_router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/auth/me", get(me))
        .route(
            "/patterns",
            post(patterns::create_pattern).get(patterns::list_patterns),
        )
        .route(
            "/patterns/{id}",
            get(patterns::get_pattern)
                .patch(patterns::update_pattern)
                .delete(patterns::delete_pattern),
        )
        .route("/patterns/{id}/submit", post(patterns::submit_pattern))
        .route("/patterns/{id}/rescind", post(patterns::rescind_pattern))
        .route("/patterns/{id}/proposals", post(patterns::create_proposal))
        .route("/admin/submissions", get(patterns::list_submission_queue))
        .route(
            "/admin/submissions/{id}/approve",
            post(patterns::approve_submission),
        )
        .route(
            "/admin/submissions/{id}/reject",
            post(patterns::reject_submission),
        )
        .route("/admin/proposals", get(patterns::list_proposal_queue))
        .route(
            "/admin/proposals/{id}/approve",
            post(patterns::approve_proposal),
        )
        .route(
            "/admin/proposals/{id}/reject",
            post(patterns::reject_proposal),
        )
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth));

    Router::new()
        .route("/health", get(health))
        .merge(protected)
        .with_state(state)
        .layer(axum::extract::DefaultBodyLimit::max(1024 * 1024))
        .layer(TimeoutLayer::with_status_code(
            axum::http::StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(10),
        ))
        .layer(tower::limit::ConcurrencyLimitLayer::new(128))
        .layer(TraceLayer::new_for_http())
}

pub async fn serve(config: Config) -> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await?;
    run_migrations(&pool).await?;
    let state = AppState {
        pool,
        verifier: Arc::new(OidcVerifier::new(
            config.oidc_issuer,
            config.oidc_audience,
            config.oidc_jwks_url,
        )),
        admin_identities: Arc::new(config.admin_identities),
    };
    let listener = tokio::net::TcpListener::bind(&config.bind_addr).await?;
    tracing::info!(address = %config.bind_addr, "daisy-server listening");
    axum::serve(listener, build_router(state)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{parse_admin_identities, Config};
    use std::collections::HashMap;

    #[test]
    fn admin_identities_are_issuer_scoped_pairs() {
        let parsed = parse_admin_identities(
            "https://issuer.test|subject-a, invalid, |missing-issuer, https://issuer.test|subject-b",
        );
        assert!(parsed.contains(&("https://issuer.test".to_string(), "subject-a".to_string())));
        assert!(parsed.contains(&("https://issuer.test".to_string(), "subject-b".to_string())));
        assert_eq!(parsed.len(), 2);
    }

    #[test]
    fn production_config_fails_closed_when_required_values_are_missing() {
        assert!(Config::from_lookup(|_| None).is_err());
        assert!(Config::from_lookup(
            |name| (name != "DAISY_OIDC_JWKS_URL").then(|| "configured".to_string())
        )
        .is_err());
    }

    #[test]
    fn production_config_rejects_non_loopback_plain_http_oidc_urls() {
        let values = HashMap::from([
            ("DAISY_DATABASE_URL", "postgres://example.invalid/daisy"),
            ("DAISY_OIDC_ISSUER", "http://issuer.example"),
            ("DAISY_OIDC_AUDIENCE", "daisy-api"),
            ("DAISY_OIDC_JWKS_URL", "https://issuer.example/jwks.json"),
        ]);
        assert!(
            Config::from_lookup(|name| values.get(name).map(|value| value.to_string())).is_err()
        );
        let values = HashMap::from([
            ("DAISY_DATABASE_URL", "postgres://example.invalid/daisy"),
            ("DAISY_OIDC_ISSUER", "http://127.0.0.1:8080"),
            ("DAISY_OIDC_AUDIENCE", "daisy-api"),
            ("DAISY_OIDC_JWKS_URL", "http://127.0.0.1:8080/jwks.json"),
        ]);
        assert!(
            Config::from_lookup(|name| values.get(name).map(|value| value.to_string())).is_ok()
        );
    }

    #[test]
    fn production_config_uses_explicit_values_and_default_bind() {
        let values = HashMap::from([
            ("DAISY_DATABASE_URL", "postgres://example.invalid/daisy"),
            ("DAISY_OIDC_ISSUER", "https://issuer.test"),
            ("DAISY_OIDC_AUDIENCE", "daisy-api"),
            ("DAISY_OIDC_JWKS_URL", "https://issuer.test/jwks.json"),
            ("DAISY_ADMIN_IDENTITIES", "https://issuer.test|admin"),
        ]);
        let config = Config::from_lookup(|name| values.get(name).map(|value| value.to_string()))
            .expect("complete configuration must parse");
        assert_eq!(config.bind_addr, "127.0.0.1:3000");
        assert_eq!(config.admin_identities.len(), 1);
    }
}
