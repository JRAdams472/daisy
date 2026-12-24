use async_trait::async_trait;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock};

#[derive(Clone, Debug)]
pub struct AuthToken {
    pub issuer: String,
    pub subject: String,
    pub email: Option<String>,
    pub display_name: Option<String>,
}

#[async_trait]
pub trait TokenVerifier: Send + Sync {
    async fn verify(&self, token: &str) -> Result<AuthToken, String>;
}

#[derive(Debug, Serialize, Deserialize)]
struct JwtClaims {
    iss: String,
    sub: String,
    aud: serde_json::Value,
    exp: usize,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

fn auth_token(claims: JwtClaims) -> Result<AuthToken, String> {
    fn bounded(value: &str, field: &str, max_chars: usize) -> Result<(), String> {
        if value.is_empty() {
            return Err(format!("empty {field} claim"));
        }
        if value.chars().count() > max_chars {
            return Err(format!("oversized {field} claim"));
        }
        Ok(())
    }

    bounded(&claims.iss, "issuer", 512)?;
    bounded(&claims.sub, "subject", 255)?;
    for (value, field) in [
        (claims.email.as_deref(), "email"),
        (claims.name.as_deref(), "display name"),
    ] {
        if let Some(value) = value {
            if value.chars().count() > 512 {
                return Err(format!("oversized {field} claim"));
            }
        }
    }
    Ok(AuthToken {
        issuer: claims.iss,
        subject: claims.sub,
        email: claims.email,
        display_name: claims.name,
    })
}

fn validation(algorithm: Algorithm, issuer: &str, audience: &str) -> Validation {
    let mut validation = Validation::new(algorithm);
    validation.required_spec_claims.insert("iss".to_string());
    validation.required_spec_claims.insert("sub".to_string());
    validation.required_spec_claims.insert("aud".to_string());
    validation.set_issuer(&[issuer]);
    validation.set_audience(&[audience]);
    validation.validate_nbf = true;
    validation
}

pub struct HmacVerifier {
    secret: String,
    issuer: String,
    audience: String,
}

impl HmacVerifier {
    pub fn new(
        secret: impl Into<String>,
        issuer: impl Into<String>,
        audience: impl Into<String>,
    ) -> Self {
        Self {
            secret: secret.into(),
            issuer: issuer.into(),
            audience: audience.into(),
        }
    }

    pub fn mint(
        &self,
        subject: &str,
        email: Option<&str>,
        display_name: Option<&str>,
        expires_in_seconds: i64,
    ) -> String {
        let now = jsonwebtoken::get_current_timestamp();
        let claims = JwtClaims {
            iss: self.issuer.clone(),
            sub: subject.to_string(),
            aud: serde_json::Value::String(self.audience.clone()),
            exp: (now as i64 + expires_in_seconds) as usize,
            email: email.map(str::to_string),
            name: display_name.map(str::to_string),
        };
        encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(self.secret.as_bytes())
                .expect("HMAC encoding key must be valid"),
        )
        .expect("test token encoding must succeed")
    }
}

#[async_trait]
impl TokenVerifier for HmacVerifier {
    async fn verify(&self, token: &str) -> Result<AuthToken, String> {
        let validation = validation(Algorithm::HS256, &self.issuer, &self.audience);
        decode::<JwtClaims>(
            token,
            &DecodingKey::from_secret(self.secret.as_bytes()).map_err(|error| error.to_string())?,
            &validation,
        )
        .map(|data| data.claims)
        .map_err(|error| error.to_string())
        .and_then(auth_token)
    }
}

#[derive(Clone, Debug, Deserialize)]
struct Jwk {
    kty: String,
    kid: Option<String>,
    n: String,
    e: String,
}

#[derive(Debug, Deserialize)]
struct Jwks {
    keys: Vec<Jwk>,
}

type CachedJwks = (Instant, Arc<HashMap<String, Jwk>>);

pub struct OidcVerifier {
    client: reqwest::Client,
    issuer: String,
    audience: String,
    jwks_url: String,
    keys: RwLock<Option<CachedJwks>>,
    fetch_lock: Mutex<()>,
}

impl OidcVerifier {
    pub fn new(
        issuer: impl Into<String>,
        audience: impl Into<String>,
        jwks_url: impl Into<String>,
    ) -> Self {
        Self {
            client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(3))
                .timeout(Duration::from_secs(5))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("JWKS HTTP client configuration must be valid"),
            issuer: issuer.into(),
            audience: audience.into(),
            jwks_url: jwks_url.into(),
            keys: RwLock::new(None),
            fetch_lock: Mutex::new(()),
        }
    }

    async fn fetch_keys(&self) -> Result<HashMap<String, Jwk>, String> {
        const MAX_JWKS_BYTES: usize = 256 * 1024;
        const MAX_JWKS_KEYS: usize = 64;

        let mut response = self
            .client
            .get(&self.jwks_url)
            .send()
            .await
            .map_err(|_| "unable to fetch signing keys".to_string())?
            .error_for_status()
            .map_err(|_| "unable to fetch signing keys".to_string())?;
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "unable to fetch signing keys".to_string())?
        {
            if body.len() + chunk.len() > MAX_JWKS_BYTES {
                return Err("signing key document is too large".to_string());
            }
            body.extend_from_slice(&chunk);
        }
        let jwks = serde_json::from_slice::<Jwks>(&body)
            .map_err(|_| "invalid signing key document".to_string())?;
        if jwks.keys.len() > MAX_JWKS_KEYS {
            return Err("too many signing keys".to_string());
        }
        let keys = jwks
            .keys
            .into_iter()
            .filter(|key| key.kty == "RSA")
            .filter_map(|key| key.kid.clone().map(|kid| (kid, key)))
            .collect::<HashMap<_, _>>();
        if keys.is_empty() {
            return Err("no usable signing keys".to_string());
        }
        Ok(keys)
    }

    async fn cached_key_for(&self, kid: &str) -> Option<Result<Jwk, String>> {
        const TTL: Duration = Duration::from_secs(300);
        const UNKNOWN_KEY_REFRESH_INTERVAL: Duration = Duration::from_secs(10);
        let (fetched, keys) = self.keys.read().await.as_ref()?.clone();
        let age = fetched.elapsed();
        if age >= TTL {
            return None;
        }
        if let Some(key) = keys.get(kid) {
            return Some(Ok(key.clone()));
        }
        (age < UNKNOWN_KEY_REFRESH_INTERVAL).then(|| Err("unknown signing key".to_string()))
    }

    async fn key_for(&self, kid: &str) -> Result<Jwk, String> {
        if let Some(result) = self.cached_key_for(kid).await {
            return result;
        }
        let _refresh_permit = self.fetch_lock.lock().await;
        if let Some(result) = self.cached_key_for(kid).await {
            return result;
        }
        let fresh = self.fetch_keys().await?;
        let key = fresh.get(kid).cloned();
        *self.keys.write().await = Some((Instant::now(), Arc::new(fresh)));
        key.ok_or_else(|| "unknown signing key".to_string())
    }
}

#[async_trait]
impl TokenVerifier for OidcVerifier {
    async fn verify(&self, token: &str) -> Result<AuthToken, String> {
        let header =
            jsonwebtoken::decode_header(token).map_err(|_| "malformed token".to_string())?;
        if header.alg != Algorithm::RS256 {
            return Err("unsupported signing algorithm".to_string());
        }
        let kid = header
            .kid
            .ok_or_else(|| "missing signing key id".to_string())?;
        let jwk = self.key_for(&kid).await?;
        let key = DecodingKey::from_rsa_components(&jwk.n, &jwk.e)
            .map_err(|_| "invalid signing key".to_string())?;
        let validation = validation(Algorithm::RS256, &self.issuer, &self.audience);
        decode::<JwtClaims>(token, &key, &validation)
            .map(|data| data.claims)
            .map_err(|_| "token validation failed".to_string())
            .and_then(auth_token)
    }
}
