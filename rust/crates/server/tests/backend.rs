use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::{KeyPair as RsaKeyPair, KeySize};
use aws_lc_rs::signature::{KeyPair as SignatureKeyPair, RSA_PKCS1_SHA256};
use axum::http::HeaderValue;
use axum::routing::get;
use axum::{Json as AxumJson, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use daisy_server::app::{build_router, run_migrations, AppState};
use daisy_server::auth::{HmacVerifier, OidcVerifier, TokenVerifier};
use pattern_schema::PatternDefinition;
use reqwest::header::{
    ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_REQUEST_HEADERS, ACCESS_CONTROL_REQUEST_METHOD,
    ORIGIN,
};
use reqwest::{Client, StatusCode};
use serde_json::Value;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const SKIRT: &str = include_str!("../../../../data/patterns/skirt.json");
const BODICE: &str = include_str!("../../../../data/patterns/bodice.json");
const TROUSER: &str = include_str!("../../../../data/patterns/trouser.json");
const ISSUER: &str = "https://issuer.test";
const AUDIENCE: &str = "daisy-test";
const ADMIN_SUBJECT: &str = "admin-subject";
static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

struct TestApp {
    base_url: String,
    verifier: Arc<HmacVerifier>,
    client: Client,
    pool: PgPool,
}

fn database_url() -> String {
    std::env::var("DAISY_TEST_DATABASE_URL")
        .expect("DAISY_TEST_DATABASE_URL must point at a disposable Postgres database")
}

async fn spawn_app() -> TestApp {
    spawn_app_with_cors(Vec::new()).await
}

async fn spawn_app_with_cors(cors_origins: Vec<HeaderValue>) -> TestApp {
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&database_url())
        .await
        .expect("test database must be reachable");
    run_migrations(&pool).await.expect("migrations must apply");
    let verifier = Arc::new(HmacVerifier::new(
        "integration-test-secret",
        ISSUER,
        AUDIENCE,
    ));
    let admin = HashSet::from([(ISSUER.to_string(), ADMIN_SUBJECT.to_string())]);
    let state = AppState {
        pool: pool.clone(),
        verifier: verifier.clone(),
        admin_identities: Arc::new(admin),
        cors_origins: Arc::new(cors_origins),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, build_router(state)).await.unwrap();
    });
    TestApp {
        base_url: format!("http://{address}"),
        verifier,
        client: Client::new(),
        pool,
    }
}

fn unique_name(prefix: &str) -> String {
    format!(
        "{prefix}-{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::SeqCst)
    )
}

fn token(app: &TestApp, subject: &str) -> String {
    app.verifier.mint(
        subject,
        Some(&format!("{subject}@example.test")),
        Some(subject),
        3600,
    )
}

fn auth(token: &str) -> String {
    format!("Bearer {token}")
}

fn skirt_definition(name: &str) -> PatternDefinition {
    let mut definition: PatternDefinition = serde_json::from_str(SKIRT).unwrap();
    definition.meta.name = name.to_string();
    definition
}

fn definition_json(name: &str) -> Value {
    serde_json::json!({ "definition": skirt_definition(name) })
}

async fn create_pattern(app: &TestApp, user_token: &str, name: &str) -> Value {
    let response = app
        .client
        .post(format!("{}/patterns", app.base_url))
        .header("authorization", auth(user_token))
        .json(&definition_json(name))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

async fn submit_pattern(app: &TestApp, user_token: &str, id: i64) -> Value {
    let response = app
        .client
        .post(format!("{}/patterns/{id}/submit", app.base_url))
        .header("authorization", auth(user_token))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

async fn approve_submission(app: &TestApp, admin_token: &str, id: i64) -> Value {
    let response = app
        .client
        .post(format!("{}/admin/submissions/{id}/approve", app.base_url))
        .header("authorization", auth(admin_token))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

#[derive(serde::Serialize)]
struct OidcTestClaims<'a> {
    iss: &'a str,
    sub: &'a str,
    aud: Vec<&'a str>,
    exp: usize,
}

async fn serve_jwks(jwks: Value) -> String {
    async fn jwks_document(
        axum::extract::State(jwks): axum::extract::State<Value>,
    ) -> AxumJson<Value> {
        AxumJson(jwks)
    }

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = Router::new()
        .route("/jwks", get(jwks_document))
        .with_state(jwks);
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{address}/jwks")
}

fn sign_oidc_token<T: serde::Serialize + ?Sized>(
    key_pair: &RsaKeyPair,
    kid: &str,
    claims: &T,
) -> String {
    let header = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&serde_json::json!({
            "alg": "RS256",
            "typ": "JWT",
            "kid": kid,
        }))
        .unwrap(),
    );
    let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap());
    let signing_input = format!("{header}.{payload}");
    let mut signature = vec![0; key_pair.public_modulus_len()];
    key_pair
        .sign(
            &RSA_PKCS1_SHA256,
            &SystemRandom::new(),
            signing_input.as_bytes(),
            &mut signature,
        )
        .unwrap();
    format!(
        "{signing_input}.{}",
        URL_SAFE_NO_PAD.encode(signature.as_slice())
    )
}

fn corrupt_signature(token: &str) -> String {
    let mut parts = token.split('.').map(str::to_string).collect::<Vec<_>>();
    let signature = parts.pop().unwrap();
    let replacement = if signature.starts_with('A') { 'B' } else { 'A' };
    parts.push(format!("{replacement}{}", &signature[1..]));
    parts.join(".")
}

fn unsigned_oidc_token<T: serde::Serialize + ?Sized>(claims: &T) -> String {
    let header = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&serde_json::json!({
            "alg": "none",
            "typ": "JWT",
        }))
        .unwrap(),
    );
    let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap());
    format!("{header}.{payload}.")
}

#[tokio::test]
async fn oidc_rs256_tokens_are_verified_against_jwks() {
    let key_pair = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
    let public_key = key_pair.public_key();
    let jwks_url = serve_jwks(serde_json::json!({
        "keys": [{
            "kty": "RSA",
            "kid": "test-key",
            "n": URL_SAFE_NO_PAD.encode(public_key.modulus().big_endian_without_leading_zero()),
            "e": URL_SAFE_NO_PAD.encode(public_key.exponent().big_endian_without_leading_zero()),
        }]
    }))
    .await;
    let verifier = OidcVerifier::new(ISSUER, AUDIENCE, jwks_url);

    let claims = OidcTestClaims {
        iss: ISSUER,
        sub: "oidc-user",
        aud: vec!["another-audience", AUDIENCE],
        exp: (jsonwebtoken::get_current_timestamp() + 3600) as usize,
    };
    let token = sign_oidc_token(&key_pair, "test-key", &claims);
    let verified = verifier
        .verify(&token)
        .await
        .expect("valid RS256 OIDC token must verify");
    assert_eq!(verified.subject, "oidc-user");

    let unknown_key_token = sign_oidc_token(&key_pair, "unknown-key", &claims);
    assert!(verifier.verify(&unknown_key_token).await.is_err());
    assert!(verifier.verify(&corrupt_signature(&token)).await.is_err());
    assert!(verifier
        .verify(&unsigned_oidc_token(&claims))
        .await
        .is_err());

    let future_nbf = serde_json::json!({
        "iss": ISSUER,
        "sub": "oidc-user",
        "aud": [AUDIENCE],
        "exp": jsonwebtoken::get_current_timestamp() + 3600,
        "nbf": jsonwebtoken::get_current_timestamp() + 120,
    });
    let future_nbf_token = sign_oidc_token(&key_pair, "test-key", &future_nbf);
    assert!(verifier.verify(&future_nbf_token).await.is_err());

    for bad_claims in [
        OidcTestClaims {
            iss: "https://wrong-issuer.test",
            sub: "oidc-user",
            aud: vec![AUDIENCE],
            exp: (jsonwebtoken::get_current_timestamp() + 3600) as usize,
        },
        OidcTestClaims {
            iss: ISSUER,
            sub: "oidc-user",
            aud: vec!["wrong-audience"],
            exp: (jsonwebtoken::get_current_timestamp() + 3600) as usize,
        },
        OidcTestClaims {
            iss: ISSUER,
            sub: "oidc-user",
            aud: vec![AUDIENCE],
            exp: jsonwebtoken::get_current_timestamp().saturating_sub(120) as usize,
        },
    ] {
        let bad_token = sign_oidc_token(&key_pair, "test-key", &bad_claims);
        assert!(verifier.verify(&bad_token).await.is_err());
    }
}

#[tokio::test]
async fn authentication_validation_and_admin_authorization() {
    let app = spawn_app().await;

    let health = app
        .client
        .get(format!("{}/health", app.base_url))
        .send()
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);

    for request in [
        app.client.get(format!("{}/auth/me", app.base_url)),
        app.client
            .get(format!("{}/auth/me", app.base_url))
            .header("authorization", "Bearer malformed"),
        app.client
            .get(format!("{}/auth/me", app.base_url))
            .header("authorization", "Bearer has whitespace"),
    ] {
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    let wrong_audience = HmacVerifier::new("integration-test-secret", ISSUER, "wrong-audience");
    let wrong_issuer =
        HmacVerifier::new("integration-test-secret", "https://wrong.example", AUDIENCE);
    let wrong_secret = HmacVerifier::new("wrong-secret", ISSUER, AUDIENCE);
    let expired = app.verifier.mint("expired-user", None, None, -120);
    for bad_token in [
        wrong_audience.mint("user", None, None, 3600),
        wrong_issuer.mint("user", None, None, 3600),
        wrong_secret.mint("user", None, None, 3600),
        expired,
    ] {
        let response = app
            .client
            .get(format!("{}/auth/me", app.base_url))
            .header("authorization", auth(&bad_token))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let invalid_user_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM users WHERE subject IN ('user', 'expired-user')")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(invalid_user_rows, 0, "invalid tokens must not upsert users");

    let user_token = token(&app, "ordinary-user");
    let response = app
        .client
        .get(format!("{}/auth/me", app.base_url))
        .header("authorization", auth(&user_token))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let me: Value = response.json().await.unwrap();
    assert_eq!(me["subject"], "ordinary-user");
    assert_eq!(me["isAdmin"], false);

    let admin_token = token(&app, ADMIN_SUBJECT);
    let response = app
        .client
        .get(format!("{}/auth/me", app.base_url))
        .header("authorization", auth(&admin_token))
        .send()
        .await
        .unwrap();
    let me: Value = response.json().await.unwrap();
    assert_eq!(me["isAdmin"], true);

    let denied = app
        .client
        .get(format!("{}/admin/submissions", app.base_url))
        .header("authorization", auth(&user_token))
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    let allowed = app
        .client
        .get(format!("{}/admin/submissions", app.base_url))
        .header("authorization", auth(&admin_token))
        .send()
        .await
        .unwrap();
    assert_eq!(allowed.status(), StatusCode::OK);
}

#[tokio::test]
async fn pattern_crud_visibility_and_validation() {
    let app = spawn_app().await;
    let owner_token = token(&app, "crud-owner");
    let other_token = token(&app, "crud-other");
    let admin_token = token(&app, ADMIN_SUBJECT);
    let name = unique_name("crud-pattern");
    let created = create_pattern(&app, &owner_token, &name).await;
    let id = created["id"].as_i64().unwrap();
    assert_eq!(created["status"], "private");
    assert!(created["ownerUserId"].as_i64().unwrap() > 0);
    assert_eq!(
        created["definition"]["meta"]["authorUserId"],
        created["ownerUserId"]
    );

    let owner_list = app
        .client
        .get(format!("{}/patterns", app.base_url))
        .header("authorization", auth(&owner_token))
        .send()
        .await
        .unwrap()
        .json::<Vec<Value>>()
        .await
        .unwrap();
    assert!(owner_list.iter().any(|row| row["id"].as_i64() == Some(id)));
    let other_list = app
        .client
        .get(format!("{}/patterns", app.base_url))
        .header("authorization", auth(&other_token))
        .send()
        .await
        .unwrap()
        .json::<Vec<Value>>()
        .await
        .unwrap();
    assert!(!other_list.iter().any(|row| row["id"].as_i64() == Some(id)));

    let admin_private_read = app
        .client
        .get(format!("{}/patterns/{id}", app.base_url))
        .header("authorization", auth(&admin_token))
        .send()
        .await
        .unwrap();
    assert_eq!(admin_private_read.status(), StatusCode::NOT_FOUND);

    for method in ["get", "patch", "delete"] {
        let url = format!("{}/patterns/{id}", app.base_url);
        let builder = match method {
            "get" => app.client.get(url),
            "patch" => app.client.patch(url).json(&definition_json(&name)),
            _ => app.client.delete(url),
        };
        let response = builder
            .header("authorization", auth(&other_token))
            .send()
            .await
            .unwrap();
        assert!(matches!(
            response.status(),
            StatusCode::NOT_FOUND | StatusCode::FORBIDDEN
        ));
    }

    let mut renamed = skirt_definition(&unique_name("crud-renamed"));
    renamed.meta.author_user_id = Some(999999);
    let response = app
        .client
        .patch(format!("{}/patterns/{id}", app.base_url))
        .header("authorization", auth(&owner_token))
        .json(&serde_json::json!({ "definition": renamed }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let updated: Value = response.json().await.unwrap();
    assert_eq!(
        updated["definition"]["meta"]["authorUserId"],
        created["ownerUserId"]
    );

    let bad_name = unique_name("bad-pattern");
    let mut bad_schema = definition_json(&bad_name);
    bad_schema["definition"]["schemaVersion"] = serde_json::json!(2);
    let response = app
        .client
        .post(format!("{}/patterns", app.base_url))
        .header("authorization", auth(&owner_token))
        .json(&bad_schema)
        .send()
        .await
        .unwrap();
    assert!(response.status().is_client_error());

    let mut dangling = skirt_definition(&bad_name);
    dangling.segments.get_mut("centre back seam").unwrap().from = "missing point".to_string();
    let response = app
        .client
        .post(format!("{}/patterns", app.base_url))
        .header("authorization", auth(&owner_token))
        .json(&serde_json::json!({ "definition": dangling }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM patterns WHERE name = $1")
        .bind(&bad_name)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(stored, 0);

    let malformed = app
        .client
        .post(format!("{}/patterns", app.base_url))
        .header("authorization", auth(&owner_token))
        .header("content-type", "application/json")
        .body("{")
        .send()
        .await
        .unwrap();
    assert!(malformed.status().is_client_error());

    let oversized = format!("{{{}\"definition\":null}}", " ".repeat(1024 * 1024));
    let response = app
        .client
        .post(format!("{}/patterns", app.base_url))
        .header("authorization", auth(&owner_token))
        .header("content-type", "application/json")
        .body(oversized)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let delete = app
        .client
        .delete(format!("{}/patterns/{id}", app.base_url))
        .header("authorization", auth(&owner_token))
        .send()
        .await
        .unwrap();
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn canonical_blocks_are_accepted_and_invalid_evaluable_definitions_rejected() {
    let app = spawn_app().await;
    let user_token = token(&app, "canonical-validation-user");
    for (index, source) in [SKIRT, BODICE, TROUSER].iter().enumerate() {
        let mut definition: PatternDefinition = serde_json::from_str(source).unwrap();
        definition.meta.name = unique_name(&format!("canonical-block-{index}"));
        let response = app
            .client
            .post(format!("{}/patterns", app.base_url))
            .header("authorization", auth(&user_token))
            .json(&serde_json::json!({ "definition": definition }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
    }

    let mut no_default = skirt_definition(&unique_name("canonical-validation-no-default"));
    no_default.parameters.get_mut("waist").unwrap().default_mm = None;
    let response = app
        .client
        .post(format!("{}/patterns", app.base_url))
        .header("authorization", auth(&user_token))
        .json(&serde_json::json!({ "definition": no_default }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);

    for (case, mutate) in [
        (
            "invalid expression",
            Box::new(|definition: &mut PatternDefinition| {
                definition.points.get_mut("CB Waist").unwrap().x = "1 +".to_string();
            }) as Box<dyn Fn(&mut PatternDefinition)>,
        ),
        (
            "point dependency cycle",
            Box::new(|definition: &mut PatternDefinition| {
                definition.points.get_mut("CB Waist").unwrap().x =
                    "point(\"CB Waist\").x + 1".to_string();
            }),
        ),
        (
            "negative square root",
            Box::new(|definition: &mut PatternDefinition| {
                definition.points.get_mut("CB Waist").unwrap().x = "sqrt(-1)".to_string();
            }),
        ),
    ] {
        let mut definition = skirt_definition(&unique_name(case));
        mutate(&mut definition);
        let response = app
            .client
            .post(format!("{}/patterns", app.base_url))
            .header("authorization", auth(&user_token))
            .json(&serde_json::json!({ "definition": definition }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{case}");
    }
}

#[tokio::test]
async fn submission_lifecycle_queue_rescind_and_reject() {
    let app = spawn_app().await;
    let user_token = token(&app, "lifecycle-user");
    let other_token = token(&app, "lifecycle-other");
    let admin_token = token(&app, ADMIN_SUBJECT);

    let first = create_pattern(&app, &user_token, &unique_name("lifecycle-first")).await;
    let second = create_pattern(&app, &user_token, &unique_name("lifecycle-second")).await;
    let first_id = first["id"].as_i64().unwrap();
    let second_id = second["id"].as_i64().unwrap();

    let cross_submit = app
        .client
        .post(format!("{}/patterns/{first_id}/submit", app.base_url))
        .header("authorization", auth(&other_token))
        .send()
        .await
        .unwrap();
    assert!(matches!(
        cross_submit.status(),
        StatusCode::NOT_FOUND | StatusCode::FORBIDDEN
    ));

    assert_eq!(
        submit_pattern(&app, &user_token, first_id).await["status"],
        "pending"
    );
    assert_eq!(
        submit_pattern(&app, &user_token, second_id).await["status"],
        "pending"
    );

    let double_submit = app
        .client
        .post(format!("{}/patterns/{first_id}/submit", app.base_url))
        .header("authorization", auth(&user_token))
        .send()
        .await
        .unwrap();
    assert_eq!(double_submit.status(), StatusCode::CONFLICT);
    let pending_patch = app
        .client
        .patch(format!("{}/patterns/{first_id}", app.base_url))
        .header("authorization", auth(&user_token))
        .json(&definition_json("pending mutation"))
        .send()
        .await
        .unwrap();
    assert_eq!(pending_patch.status(), StatusCode::CONFLICT);

    let queue: Vec<Value> = app
        .client
        .get(format!("{}/admin/submissions", app.base_url))
        .header("authorization", auth(&admin_token))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let first_pos = queue
        .iter()
        .position(|row| row["id"].as_i64() == Some(first_id))
        .unwrap();
    let second_pos = queue
        .iter()
        .position(|row| row["id"].as_i64() == Some(second_id))
        .unwrap();
    assert!(first_pos < second_pos, "submissions must be oldest first");

    let cross_rescind = app
        .client
        .post(format!("{}/patterns/{second_id}/rescind", app.base_url))
        .header("authorization", auth(&other_token))
        .send()
        .await
        .unwrap();
    assert!(matches!(
        cross_rescind.status(),
        StatusCode::NOT_FOUND | StatusCode::FORBIDDEN
    ));

    let rescinded = app
        .client
        .post(format!("{}/patterns/{second_id}/rescind", app.base_url))
        .header("authorization", auth(&user_token))
        .send()
        .await
        .unwrap();
    assert_eq!(rescinded.status(), StatusCode::OK);
    assert_eq!(
        rescinded.json::<Value>().await.unwrap()["status"],
        "private"
    );

    let rejected = app
        .client
        .post(format!(
            "{}/admin/submissions/{first_id}/reject",
            app.base_url
        ))
        .header("authorization", auth(&admin_token))
        .json(&serde_json::json!({ "reason": "construction needs review" }))
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::OK);
    let rejected: Value = rejected.json().await.unwrap();
    assert_eq!(rejected["status"], "private");
    assert_eq!(rejected["rejectReason"], "construction needs review");

    let repeated_reject = app
        .client
        .post(format!(
            "{}/admin/submissions/{first_id}/reject",
            app.base_url
        ))
        .header("authorization", auth(&admin_token))
        .json(&serde_json::json!({ "reason": "again" }))
        .send()
        .await
        .unwrap();
    assert_eq!(repeated_reject.status(), StatusCode::CONFLICT);

    for reason in ["", &"x".repeat(1001)] {
        let submit_again = app
            .client
            .post(format!("{}/patterns/{first_id}/submit", app.base_url))
            .header("authorization", auth(&user_token))
            .send()
            .await
            .unwrap();
        assert_eq!(submit_again.status(), StatusCode::OK);
        let response = app
            .client
            .post(format!(
                "{}/admin/submissions/{first_id}/reject",
                app.base_url
            ))
            .header("authorization", auth(&admin_token))
            .json(&serde_json::json!({ "reason": reason }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let rescind = app
            .client
            .post(format!("{}/patterns/{first_id}/rescind", app.base_url))
            .header("authorization", auth(&user_token))
            .send()
            .await
            .unwrap();
        assert_eq!(rescind.status(), StatusCode::OK);
    }
}

async fn create_canonical_pattern(
    app: &TestApp,
    user_token: &str,
    admin_token: &str,
    prefix: &str,
) -> Value {
    let created = create_pattern(app, user_token, &unique_name(prefix)).await;
    let id = created["id"].as_i64().unwrap();
    submit_pattern(app, user_token, id).await;
    approve_submission(app, admin_token, id).await
}

#[tokio::test]
async fn approval_preserves_identity_and_canonical_rows_are_immutable() {
    let app = spawn_app().await;
    let author_token = token(&app, "canonical-author");
    let second_token = token(&app, "canonical-second-user");
    let admin_token = token(&app, ADMIN_SUBJECT);
    let canonical = create_canonical_pattern(&app, &author_token, &admin_token, "canonical").await;
    let id = canonical["id"].as_i64().unwrap();

    assert_eq!(canonical["status"], "approved");
    assert!(canonical["ownerUserId"].is_null());
    assert!(canonical["authorUserId"].as_i64().unwrap() > 0);

    for token in [author_token.clone(), second_token.clone()] {
        let response = app
            .client
            .get(format!("{}/patterns/{id}", app.base_url))
            .header("authorization", auth(&token))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
    let second_list: Vec<Value> = app
        .client
        .get(format!("{}/patterns", app.base_url))
        .header("authorization", auth(&second_token))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(second_list.iter().any(|row| row["id"].as_i64() == Some(id)));

    for token in [author_token, second_token.clone()] {
        let patch = app
            .client
            .patch(format!("{}/patterns/{id}", app.base_url))
            .header("authorization", auth(&token))
            .json(&definition_json("direct mutation"))
            .send()
            .await
            .unwrap();
        assert_eq!(patch.status(), StatusCode::FORBIDDEN);
        let delete = app
            .client
            .delete(format!("{}/patterns/{id}", app.base_url))
            .header("authorization", auth(&token))
            .send()
            .await
            .unwrap();
        assert_eq!(delete.status(), StatusCode::FORBIDDEN);
    }

    let approved_rescind = app
        .client
        .post(format!("{}/patterns/{id}/rescind", app.base_url))
        .header("authorization", auth(&second_token))
        .send()
        .await
        .unwrap();
    assert_eq!(approved_rescind.status(), StatusCode::FORBIDDEN);

    let repeated_approve = app
        .client
        .post(format!("{}/admin/submissions/{id}/approve", app.base_url))
        .header("authorization", auth(&admin_token))
        .send()
        .await
        .unwrap();
    assert_eq!(repeated_approve.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn edit_proposals_queue_reject_and_atomic_verbatim_approval() {
    let app = spawn_app().await;
    let author_token = token(&app, "proposal-author");
    let proposer_token = token(&app, "proposal-user");
    let admin_token = token(&app, ADMIN_SUBJECT);
    let canonical =
        create_canonical_pattern(&app, &author_token, &admin_token, "proposal-target").await;
    let pattern_id = canonical["id"].as_i64().unwrap();

    let private =
        create_pattern(&app, &author_token, &unique_name("proposal-private-target")).await;
    let private_id = private["id"].as_i64().unwrap();
    let wrong_target = app
        .client
        .post(format!("{}/patterns/{private_id}/proposals", app.base_url))
        .header("authorization", auth(&proposer_token))
        .json(&definition_json("not canonical"))
        .send()
        .await
        .unwrap();
    assert_eq!(wrong_target.status(), StatusCode::NOT_FOUND);
    let missing_target = app
        .client
        .post(format!("{}/patterns/999999999/proposals", app.base_url))
        .header("authorization", auth(&proposer_token))
        .json(&definition_json("missing target"))
        .send()
        .await
        .unwrap();
    assert_eq!(missing_target.status(), StatusCode::NOT_FOUND);

    let mut invalid_payload = skirt_definition(&unique_name("proposal-invalid"));
    invalid_payload.points.get_mut("CB Waist").unwrap().x = "sqrt(-1)".to_string();
    let invalid_response = app
        .client
        .post(format!("{}/patterns/{pattern_id}/proposals", app.base_url))
        .header("authorization", auth(&proposer_token))
        .json(&serde_json::json!({ "definition": invalid_payload }))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid_response.status(), StatusCode::BAD_REQUEST);

    let mut rejected_payload = skirt_definition(&unique_name("proposal-rejected"));
    rejected_payload
        .parameters
        .get_mut("waistEase")
        .unwrap()
        .default_mm = Some(24.0);
    let rejected_response = app
        .client
        .post(format!("{}/patterns/{pattern_id}/proposals", app.base_url))
        .header("authorization", auth(&proposer_token))
        .json(&serde_json::json!({ "definition": rejected_payload }))
        .send()
        .await
        .unwrap();
    assert_eq!(rejected_response.status(), StatusCode::CREATED);
    let rejected: Value = rejected_response.json().await.unwrap();
    let rejected_id = rejected["id"].as_i64().unwrap();

    let mut approved_payload = skirt_definition(&unique_name("proposal-approved"));
    approved_payload
        .parameters
        .get_mut("waistEase")
        .unwrap()
        .default_mm = Some(30.0);
    let approved_response = app
        .client
        .post(format!("{}/patterns/{pattern_id}/proposals", app.base_url))
        .header("authorization", auth(&proposer_token))
        .json(&serde_json::json!({ "definition": approved_payload.clone() }))
        .send()
        .await
        .unwrap();
    assert_eq!(approved_response.status(), StatusCode::CREATED);
    let approved: Value = approved_response.json().await.unwrap();
    let approved_id = approved["id"].as_i64().unwrap();

    let queue: Vec<Value> = app
        .client
        .get(format!("{}/admin/proposals", app.base_url))
        .header("authorization", auth(&admin_token))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let rejected_pos = queue
        .iter()
        .position(|row| row["id"].as_i64() == Some(rejected_id))
        .unwrap();
    let approved_pos = queue
        .iter()
        .position(|row| row["id"].as_i64() == Some(approved_id))
        .unwrap();
    assert!(
        rejected_pos < approved_pos,
        "proposals must be oldest first"
    );

    let reject = app
        .client
        .post(format!(
            "{}/admin/proposals/{rejected_id}/reject",
            app.base_url
        ))
        .header("authorization", auth(&admin_token))
        .json(&serde_json::json!({ "reason": "not an improvement" }))
        .send()
        .await
        .unwrap();
    assert_eq!(reject.status(), StatusCode::OK);
    assert_eq!(
        reject.json::<Value>().await.unwrap()["rejectReason"],
        "not an improvement"
    );

    let approve = app
        .client
        .post(format!(
            "{}/admin/proposals/{approved_id}/approve",
            app.base_url
        ))
        .header("authorization", auth(&admin_token))
        .send()
        .await
        .unwrap();
    assert_eq!(approve.status(), StatusCode::OK);
    assert_eq!(approve.json::<Value>().await.unwrap()["status"], "approved");

    let updated: Value = app
        .client
        .get(format!("{}/patterns/{pattern_id}", app.base_url))
        .header("authorization", auth(&proposer_token))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(updated["id"].as_i64().unwrap(), pattern_id);
    assert_eq!(updated["status"], "approved");
    assert_eq!(
        updated["definition"]["meta"]["name"],
        approved_payload.meta.name
    );
    assert_eq!(
        updated["definition"]["parameters"]["waistEase"]["defaultMm"],
        30.0
    );

    let repeated = app
        .client
        .post(format!(
            "{}/admin/proposals/{approved_id}/approve",
            app.base_url
        ))
        .header("authorization", auth(&admin_token))
        .send()
        .await
        .unwrap();
    assert_eq!(repeated.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn concurrent_submission_decisions_apply_exactly_one_terminal_state() {
    let app = spawn_app().await;
    let user_token = token(&app, "race-submission-user");
    let admin_token = token(&app, ADMIN_SUBJECT);
    let created = create_pattern(&app, &user_token, &unique_name("race-submission")).await;
    let id = created["id"].as_i64().unwrap();
    submit_pattern(&app, &user_token, id).await;

    let approve_client = app.client.clone();
    let approve_url = format!("{}/admin/submissions/{id}/approve", app.base_url);
    let approve_token = auth(&admin_token);
    let reject_client = app.client.clone();
    let reject_url = format!("{}/admin/submissions/{id}/reject", app.base_url);
    let reject_token = auth(&admin_token);
    let (approve_response, reject_response) = tokio::join!(
        async move {
            approve_client
                .post(approve_url)
                .header("authorization", approve_token)
                .send()
                .await
                .unwrap()
        },
        async move {
            reject_client
                .post(reject_url)
                .header("authorization", reject_token)
                .json(&serde_json::json!({ "reason": "race rejection" }))
                .send()
                .await
                .unwrap()
        }
    );
    let statuses = [approve_response.status(), reject_response.status()];
    assert!(
        statuses.contains(&StatusCode::OK) && statuses.contains(&StatusCode::CONFLICT),
        "exactly one terminal decision must win, got {statuses:?}"
    );

    let row: Value = app
        .client
        .get(format!("{}/patterns/{id}", app.base_url))
        .header("authorization", auth(&user_token))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(matches!(
        row["status"].as_str(),
        Some("approved" | "private")
    ));
}

#[tokio::test]
async fn concurrent_proposal_decisions_apply_exactly_one_terminal_state() {
    let app = spawn_app().await;
    let author_token = token(&app, "race-proposal-author");
    let proposer_token = token(&app, "race-proposal-user");
    let admin_token = token(&app, ADMIN_SUBJECT);
    let canonical =
        create_canonical_pattern(&app, &author_token, &admin_token, "race-proposal-target").await;
    let pattern_id = canonical["id"].as_i64().unwrap();
    let proposal_response = app
        .client
        .post(format!("{}/patterns/{pattern_id}/proposals", app.base_url))
        .header("authorization", auth(&proposer_token))
        .json(&definition_json(&unique_name("race-proposal")))
        .send()
        .await
        .unwrap();
    assert_eq!(proposal_response.status(), StatusCode::CREATED);
    let proposal_id = proposal_response.json::<Value>().await.unwrap()["id"]
        .as_i64()
        .unwrap();

    let approve_client = app.client.clone();
    let approve_url = format!("{}/admin/proposals/{proposal_id}/approve", app.base_url);
    let approve_token = auth(&admin_token);
    let reject_client = app.client.clone();
    let reject_url = format!("{}/admin/proposals/{proposal_id}/reject", app.base_url);
    let reject_token = auth(&admin_token);
    let (approve_response, reject_response) = tokio::join!(
        async move {
            approve_client
                .post(approve_url)
                .header("authorization", approve_token)
                .send()
                .await
                .unwrap()
        },
        async move {
            reject_client
                .post(reject_url)
                .header("authorization", reject_token)
                .json(&serde_json::json!({ "reason": "race rejection" }))
                .send()
                .await
                .unwrap()
        }
    );
    let statuses = [approve_response.status(), reject_response.status()];
    assert!(
        statuses.contains(&StatusCode::OK) && statuses.contains(&StatusCode::CONFLICT),
        "exactly one terminal decision must win, got {statuses:?}"
    );

    let status: String =
        sqlx::query_scalar("SELECT status FROM pattern_edit_proposals WHERE id = $1")
            .bind(proposal_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert!(matches!(status.as_str(), "approved" | "rejected"));
}

#[tokio::test]
async fn cors_is_exact_origin_opt_in_and_never_wildcard() {
    let allowed = "http://localhost:5173";
    let app = spawn_app_with_cors(vec![HeaderValue::from_static("http://localhost:5173")]).await;

    let response = app
        .client
        .get(format!("{}/health", app.base_url))
        .header(ORIGIN, allowed)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(),
        allowed
    );

    let response = app
        .client
        .get(format!("{}/health", app.base_url))
        .header(ORIGIN, "http://localhost:5174")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response
        .headers()
        .get(ACCESS_CONTROL_ALLOW_ORIGIN)
        .is_none());

    let response = app
        .client
        .get(format!("{}/health", app.base_url))
        .header(ORIGIN, "https://evil.example.test")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response
        .headers()
        .get(ACCESS_CONTROL_ALLOW_ORIGIN)
        .is_none());

    let response = app
        .client
        .request(
            reqwest::Method::OPTIONS,
            format!("{}/auth/me", app.base_url),
        )
        .header(ORIGIN, allowed)
        .header(ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .header(ACCESS_CONTROL_REQUEST_HEADERS, "authorization")
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
    assert_eq!(
        response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(),
        allowed
    );
    assert_ne!(
        response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(),
        "*"
    );

    let response = app
        .client
        .request(
            reqwest::Method::OPTIONS,
            format!("{}/patterns/1/delta", app.base_url),
        )
        .header(ORIGIN, allowed)
        .header(ACCESS_CONTROL_REQUEST_METHOD, "PUT")
        .header(
            ACCESS_CONTROL_REQUEST_HEADERS,
            "authorization, content-type",
        )
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
    assert_eq!(
        response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(),
        allowed
    );

    let response = app
        .client
        .request(
            reqwest::Method::OPTIONS,
            format!("{}/auth/me", app.base_url),
        )
        .header(ORIGIN, "https://evil.example.test")
        .header(ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .header(ACCESS_CONTROL_REQUEST_HEADERS, "authorization")
        .send()
        .await
        .unwrap();
    assert!(response
        .headers()
        .get(ACCESS_CONTROL_ALLOW_ORIGIN)
        .is_none());
}

#[tokio::test]
async fn canonical_deltas_validate_isolate_rebase_and_become_stale_end_to_end() {
    let app = spawn_app().await;
    let author_token = token(&app, "delta-author");
    let second_token = token(&app, "delta-second-user");
    let admin_token = token(&app, ADMIN_SUBJECT);

    let created = create_pattern(&app, &author_token, &unique_name("delta-target")).await;
    let pattern_id = created["id"].as_i64().unwrap();
    let delta_payload = serde_json::json!({
        "pointDeltas": {
            "CB Waist": { "x": 3.5, "y": -2.0 },
            "Front Side Waist": { "x": -4.0, "y": 1.25 }
        }
    });
    for stage in ["private", "pending"] {
        for (token, expected) in [
            (&author_token, StatusCode::CONFLICT),
            (&second_token, StatusCode::NOT_FOUND),
        ] {
            let response = app
                .client
                .put(format!("{}/patterns/{pattern_id}/delta", app.base_url))
                .header("authorization", auth(token))
                .json(&delta_payload)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), expected, "{stage} target delta status");
        }
        if stage == "private" {
            submit_pattern(&app, &author_token, pattern_id).await;
        }
    }
    approve_submission(&app, &admin_token, pattern_id).await;

    let unknown = app
        .client
        .put(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&second_token))
        .json(&serde_json::json!({
            "pointDeltas": { "Missing Point": { "x": 1.0, "y": 0.0 } }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);

    let excessive = app
        .client
        .put(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&second_token))
        .json(&serde_json::json!({
            "pointDeltas": { "CB Waist": { "x": 1000.1, "y": 0.0 } }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(excessive.status(), StatusCode::BAD_REQUEST);

    let nonfinite = app
        .client
        .put(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&second_token))
        .header("content-type", "application/json")
        .body(r#"{"pointDeltas":{"CB Waist":{"x":1e999,"y":0}}}"#)
        .send()
        .await
        .unwrap();
    assert!(nonfinite.status().is_client_error());
    let malformed = app
        .client
        .put(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&second_token))
        .json(&serde_json::json!({
            "pointDeltas": { "CB Waist": { "x": "large", "y": 0.0 } }
        }))
        .send()
        .await
        .unwrap();
    assert!(malformed.status().is_client_error());

    let mut oversized = serde_json::Map::new();
    for index in 0..257 {
        oversized.insert(
            format!("Synthetic Point {index}"),
            serde_json::json!({ "x": 1.0, "y": 0.0 }),
        );
    }
    let too_many = app
        .client
        .put(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&second_token))
        .json(&serde_json::json!({ "pointDeltas": Value::Object(oversized) }))
        .send()
        .await
        .unwrap();
    assert_eq!(too_many.status(), StatusCode::BAD_REQUEST);

    let oversized_body = format!("{{\"pointDeltas\":{{}}}}{}", " ".repeat(1024 * 1024));
    let too_large = app
        .client
        .put(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&second_token))
        .header("content-type", "application/json")
        .body(oversized_body)
        .send()
        .await
        .unwrap();
    assert_eq!(too_large.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let put = app
        .client
        .put(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&second_token))
        .json(&delta_payload)
        .send()
        .await
        .unwrap();
    assert_eq!(put.status(), StatusCode::OK);
    let stored: Value = put.json().await.unwrap();
    assert_eq!(stored["stale"], false);
    assert_eq!(stored["pointDeltas"]["CB Waist"]["x"], 3.5);
    assert_eq!(stored["pointDeltas"]["Front Side Waist"]["y"], 1.25);

    let author_read = app
        .client
        .get(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&author_token))
        .send()
        .await
        .unwrap();
    assert_eq!(author_read.status(), StatusCode::NOT_FOUND);
    let second_read = app
        .client
        .get(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&second_token))
        .send()
        .await
        .unwrap();
    assert_eq!(second_read.status(), StatusCode::OK);

    let mut proposal_payload = skirt_definition(&unique_name("delta-proposal"));
    proposal_payload
        .parameters
        .get_mut("waistEase")
        .unwrap()
        .default_mm = Some(33.0);
    let proposal_response = app
        .client
        .post(format!("{}/patterns/{pattern_id}/proposals", app.base_url))
        .header("authorization", auth(&second_token))
        .json(&serde_json::json!({ "definition": proposal_payload.clone() }))
        .send()
        .await
        .unwrap();
    assert_eq!(proposal_response.status(), StatusCode::CREATED);
    let proposal_id = proposal_response.json::<Value>().await.unwrap()["id"]
        .as_i64()
        .unwrap();
    let approve = app
        .client
        .post(format!(
            "{}/admin/proposals/{proposal_id}/approve",
            app.base_url
        ))
        .header("authorization", auth(&admin_token))
        .send()
        .await
        .unwrap();
    assert_eq!(approve.status(), StatusCode::OK);

    let updated: Value = app
        .client
        .get(format!("{}/patterns/{pattern_id}", app.base_url))
        .header("authorization", auth(&second_token))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        updated["definition"]["parameters"]["waistEase"]["defaultMm"],
        33.0
    );
    assert_eq!(
        updated["definition"]["meta"]["name"],
        proposal_payload.meta.name
    );

    let stale_read = app
        .client
        .get(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&second_token))
        .send()
        .await
        .unwrap();
    assert_eq!(stale_read.status(), StatusCode::OK);
    assert_eq!(stale_read.json::<Value>().await.unwrap()["stale"], true);

    let refresh = app
        .client
        .put(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&second_token))
        .json(&delta_payload)
        .send()
        .await
        .unwrap();
    assert_eq!(refresh.status(), StatusCode::OK);
    assert_eq!(refresh.json::<Value>().await.unwrap()["stale"], false);

    let delete = app
        .client
        .delete(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&second_token))
        .send()
        .await
        .unwrap();
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);
    let missing = app
        .client
        .get(format!("{}/patterns/{pattern_id}/delta", app.base_url))
        .header("authorization", auth(&second_token))
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

fn ops_definition(name: &str, ops: Value) -> Value {
    let mut definition = skirt_definition(name);
    definition.ops = serde_json::from_value(ops).unwrap();
    serde_json::json!({ "definition": definition })
}

async fn create_raw(app: &TestApp, user_token: &str, payload: &Value) -> reqwest::Response {
    app.client
        .post(format!("{}/patterns", app.base_url))
        .header("authorization", auth(user_token))
        .json(payload)
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn patterns_with_valid_ops_are_accepted_and_stored() {
    let app = spawn_app().await;
    let user_token = token(&app, "ops-author");
    let payload = ops_definition(
        &unique_name("ops-valid"),
        serde_json::json!([
            { "kind": "slit", "params": { "piece": "Back" } },
            { "kind": "boxPleat", "params": { "piece": "Back" } }
        ]),
    );
    let response = create_raw(&app, &user_token, &payload).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created: Value = response.json().await.unwrap();
    let ops = created["definition"]["ops"].as_array().unwrap();
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0]["kind"], "slit");
}

#[tokio::test]
async fn patterns_with_unknown_op_kinds_are_rejected() {
    let app = spawn_app().await;
    let user_token = token(&app, "ops-author-unknown");
    let payload = ops_definition(
        &unique_name("ops-unknown"),
        serde_json::json!([{ "kind": "gathering", "params": {} }]),
    );
    let response = create_raw(&app, &user_token, &payload).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body: Value = response.json().await.unwrap();
    assert!(body["message"]
        .as_str()
        .unwrap()
        .contains("Unknown op kind"));
}

#[tokio::test]
async fn patterns_with_invalid_op_params_are_rejected() {
    let app = spawn_app().await;
    let user_token = token(&app, "ops-author-invalid");
    for (params, fragment) in [
        (
            serde_json::json!({"piece": "Back", "surprise": 1}),
            "unsupported param",
        ),
        (
            serde_json::json!({"piece": "Back", "slitDepthMm": 100_001}),
            "platform limit",
        ),
    ] {
        let payload = ops_definition(
            &unique_name("ops-invalid"),
            serde_json::json!([{ "kind": "slit", "params": params }]),
        );
        let response = create_raw(&app, &user_token, &payload).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body: Value = response.json().await.unwrap();
        assert!(
            body["message"].as_str().unwrap().contains(fragment),
            "expected {fragment:?} in {body}"
        );
    }
}

#[tokio::test]
async fn patterns_with_too_many_ops_are_rejected() {
    let app = spawn_app().await;
    let user_token = token(&app, "ops-author-budget");
    let ops = serde_json::json!((0..33)
        .map(|_| serde_json::json!({ "kind": "slit", "params": { "piece": "Back" } }))
        .collect::<Vec<_>>());
    let payload = ops_definition(&unique_name("ops-budget"), ops);
    let response = create_raw(&app, &user_token, &payload).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body: Value = response.json().await.unwrap();
    assert!(body["message"]
        .as_str()
        .unwrap()
        .contains("limited to 32 ops"));
}

#[tokio::test]
async fn op_patterns_pass_validation_on_submit() {
    let app = spawn_app().await;
    let user_token = token(&app, "ops-author-submit");
    let payload = ops_definition(
        &unique_name("ops-submit"),
        serde_json::json!([
            { "kind": "ruffle", "params": { "piece": "Back", "fullness": 2, "depthMm": 60 } }
        ]),
    );
    let response = create_raw(&app, &user_token, &payload).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created: Value = response.json().await.unwrap();
    let id = created["id"].as_i64().unwrap();
    let submitted = submit_pattern(&app, &user_token, id).await;
    assert_eq!(submitted["status"], "pending");
}
