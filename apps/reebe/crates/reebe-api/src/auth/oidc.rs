use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{decode, decode_header, DecodingKey, Validation};
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock};
use tracing::{info, warn};

use super::{AuthError, AuthenticatedUser, OidcConfig};

/// How long after a refresh an unknown key id does not cause another one. Anyone can send
/// a token with a made-up key id, and each refresh is a request to the issuer.
const REFRESH_COOLDOWN: Duration = Duration::from_secs(10);

/// Fetches and caches a JWKS from the OIDC issuer, validates JWT Bearer tokens.
pub struct JwksClient {
    config: OidcConfig,
    http: reqwest::Client,
    /// Cached JWK set; refreshed on key-not-found or explicit refresh.
    cache: RwLock<JwkSet>,
    /// When a request last caused a refresh, so that requests cannot cause many.
    last_refresh: Mutex<Option<Instant>>,
}

impl JwksClient {
    /// Build a new client. Pre-fetches JWKS on construction; logs a warning (not a panic)
    /// if the issuer is unreachable so the server can still start.
    pub async fn new(config: OidcConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("failed to build reqwest client");

        let client = Self {
            config,
            http,
            cache: RwLock::new(JwkSet { keys: vec![] }),
            last_refresh: Mutex::new(None),
        };

        if let Err(e) = client.refresh_jwks().await {
            warn!(error = %e, "Could not pre-fetch JWKS; will retry on first request");
        }

        client
    }

    async fn refresh_jwks(&self) -> Result<(), AuthError> {
        let url = format!(
            "{}/.well-known/jwks.json",
            self.config.issuer_url.trim_end_matches('/')
        );
        info!(url = %url, "Fetching JWKS");

        let jwks: JwkSet = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| AuthError::JwksFetch(e.to_string()))?
            .error_for_status()
            .map_err(|e| AuthError::JwksFetch(e.to_string()))?
            .json()
            .await
            .map_err(|e| AuthError::JwksFetch(e.to_string()))?;

        *self.cache.write().await = jwks;
        Ok(())
    }

    /// Refresh the JWKS, unless a request did so within [`REFRESH_COOLDOWN`]. Requests
    /// that arrive during a refresh wait for it.
    async fn refresh_after_cooldown(&self) {
        let mut last_refresh = self.last_refresh.lock().await;
        if last_refresh.is_some_and(|at| at.elapsed() < REFRESH_COOLDOWN) {
            return;
        }
        if let Err(e) = self.refresh_jwks().await {
            warn!(error = %e, "JWKS refresh failed during key rotation retry");
        }
        *last_refresh = Some(Instant::now());
    }

    /// Validate a raw JWT string and return the authenticated user.
    /// On `KeyNotFound`, refreshes the JWKS once and retries (handles key rotation).
    pub async fn validate(&self, token: &str) -> Result<AuthenticatedUser, AuthError> {
        let header = decode_header(token).map_err(|e| AuthError::InvalidToken(e.to_string()))?;

        let result = self.validate_with_cache(token, &header).await;

        if matches!(result, Err(AuthError::KeyNotFound)) {
            // Key may have rotated; refresh and retry once.
            self.refresh_after_cooldown().await;
            return self.validate_with_cache(token, &header).await;
        }

        result
    }

    async fn validate_with_cache(
        &self,
        token: &str,
        header: &jsonwebtoken::Header,
    ) -> Result<AuthenticatedUser, AuthError> {
        let jwks = self.cache.read().await;

        let jwk = match &header.kid {
            Some(kid) => jwks.find(kid).ok_or(AuthError::KeyNotFound)?,
            // No kid: try the first key in the set.
            None => jwks.keys.first().ok_or(AuthError::KeyNotFound)?,
        };

        let decoding_key =
            DecodingKey::from_jwk(jwk).map_err(|e| AuthError::InvalidToken(e.to_string()))?;

        let mut validation = Validation::new(header.alg);
        match &self.config.audience {
            // `set_audience` alone accepts a token that names no audience at all.
            Some(aud) => {
                validation.set_audience(&[aud]);
                validation.set_required_spec_claims(&["exp", "aud"]);
            }
            None => validation.validate_aud = false,
        }
        validation.validate_nbf = true;

        let token_data = decode::<serde_json::Value>(token, &decoding_key, &validation)
            .map_err(|e| AuthError::InvalidToken(e.to_string()))?;

        let username = token_data
            .claims
            .get(&self.config.username_claim)
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();

        let groups = token_data
            .claims
            .get(&self.config.groups_claim)
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        Ok(AuthenticatedUser { username, groups })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[tokio::test]
    async fn unknown_key_ids_fetch_the_jwks_once_per_cooldown() {
        let fetches = Arc::new(AtomicUsize::new(0));
        let counter = fetches.clone();
        let app = axum::Router::new().fallback(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            async { axum::Json(serde_json::json!({ "keys": [] })) }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer_url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = JwksClient::new(OidcConfig {
            issuer_url,
            ..Default::default()
        })
        .await;
        for i in 0..5 {
            let header = jsonwebtoken::Header {
                kid: Some(format!("unknown-{i}")),
                ..Default::default()
            };
            let key = jsonwebtoken::EncodingKey::from_secret(b"any");
            let token = jsonwebtoken::encode(&header, &serde_json::json!({}), &key).unwrap();
            assert!(matches!(
                client.validate(&token).await,
                Err(AuthError::KeyNotFound)
            ));
        }
        // One when the client starts, one for the first unknown key.
        assert_eq!(fetches.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_token_needs_the_configured_audience_and_a_valid_period() {
        // The base64 of "secret".
        let jwks = serde_json::json!({ "keys": [{ "kty": "oct", "kid": "k", "k": "c2VjcmV0" }] });
        let app = axum::Router::new().fallback(move || async move { axum::Json(jwks) });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer_url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let config = |audience: Option<&str>| OidcConfig {
            issuer_url: issuer_url.clone(),
            audience: audience.map(str::to_string),
            ..Default::default()
        };
        let reebe = JwksClient::new(config(Some("reebe"))).await;
        let any = JwksClient::new(config(None)).await;

        let now = chrono::Utc::now().timestamp();
        let (past, future) = (now - 3600, now + 3600);
        for (claims, for_reebe, for_any) in [
            (
                serde_json::json!({ "exp": future, "aud": "reebe" }),
                true,
                true,
            ),
            (
                serde_json::json!({ "exp": future, "aud": "other" }),
                false,
                true,
            ),
            (serde_json::json!({ "exp": future }), false, true),
            (serde_json::json!({ "aud": "reebe" }), false, false),
            (
                serde_json::json!({ "exp": past, "aud": "reebe" }),
                false,
                false,
            ),
            (
                serde_json::json!({ "exp": future, "nbf": future, "aud": "reebe" }),
                false,
                false,
            ),
        ] {
            let header = jsonwebtoken::Header {
                kid: Some("k".to_string()),
                ..Default::default()
            };
            let key = jsonwebtoken::EncodingKey::from_secret(b"secret");
            let token = jsonwebtoken::encode(&header, &claims, &key).unwrap();
            assert_eq!(reebe.validate(&token).await.is_ok(), for_reebe, "{claims}");
            assert_eq!(any.validate(&token).await.is_ok(), for_any, "{claims}");
        }
    }
}
