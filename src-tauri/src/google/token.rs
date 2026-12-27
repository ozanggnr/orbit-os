//! OAuth token exchange, single-flight access-token refresh (60 s before expiry), and best-effort
//! revocation over `Ctx::http_send` pinned to `oauth2.googleapis.com` (M9, ADR-0027).

use std::sync::{Arc, PoisonError, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tokio::sync::Mutex;

use super::state::GoogleErrorKind;
use crate::providers::ctx::{Ctx, HttpMethod, HttpRequest};
use crate::providers::{ProviderError, ProviderId};
use crate::secrets::{SecretError, SecretKey, SecretStore, SecretValue};

const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
/// Refresh access token transparently 60 seconds before expiry.
const REFRESH_LEAD_SECS: i64 = 60;
/// Pause before the one retry of a failed credential delete.
const DELETE_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(250);
const MIN_EXPIRES_SECS: i64 = 60;
const MAX_EXPIRES_SECS: i64 = 86_400;

#[derive(Clone)]
pub struct GoogleClientConfig {
    pub client_id: String,
    pub client_secret: SecretValue,
}

impl std::fmt::Debug for GoogleClientConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GoogleClientConfig")
            .field("configured", &true)
            .finish()
    }
}

impl GoogleClientConfig {
    /// Developer convenience, debug builds only: the gitignored `.env.local` (`ORBIT_GOOGLE_CLIENT_ID`,
    /// `ORBIT_GOOGLE_CLIENT_SECRET`) read by `build.rs`. Missing or empty values return `None`.
    #[cfg(debug_assertions)]
    pub fn from_dev_env() -> Option<Self> {
        let id = option_env!("ORBIT_GOOGLE_CLIENT_ID")?.trim();
        let secret = option_env!("ORBIT_GOOGLE_CLIENT_SECRET")?.trim();
        if id.is_empty() || secret.is_empty() {
            return None;
        }
        Some(Self {
            client_id: id.to_owned(),
            client_secret: SecretValue::new(secret.to_owned()),
        })
    }

    /// Release builds never carry a client: the user brings their own (ADR-0036).
    #[cfg(not(debug_assertions))]
    pub fn from_dev_env() -> Option<Self> {
        None
    }
}

pub fn refresh_token_key() -> SecretKey {
    SecretKey {
        provider_id: ProviderId::from("google"),
        name: "oauth_refresh_token".to_owned(),
    }
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: Option<i64>,
    refresh_token: Option<String>,
    /// The scopes Google actually granted. The user can untick some on the consent screen.
    scope: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OAuthErrorResponse {
    error: Option<String>,
}

#[derive(Clone)]
struct CachedAccessToken {
    token: SecretValue,
    expires_at_secs: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenError {
    NotConfigured,
    NoRefreshToken,
    InvalidGrant,
    /// Google does not accept the client id or secret (`invalid_client`).
    InvalidClient,
    KeychainUnavailable,
    Network,
    Server,
    RateLimited(Option<u64>),
    InvalidResponse,
}

impl From<TokenError> for GoogleErrorKind {
    fn from(value: TokenError) -> Self {
        match value {
            TokenError::InvalidGrant => Self::InvalidGrant,
            TokenError::InvalidClient => Self::InvalidClient,
            TokenError::KeychainUnavailable => Self::KeychainUnavailable,
            TokenError::RateLimited(_) => Self::RateLimited,
            TokenError::Server => Self::Server,
            TokenError::InvalidResponse => Self::InvalidResponse,
            TokenError::Network | TokenError::NotConfigured | TokenError::NoRefreshToken => {
                Self::Network
            }
        }
    }
}

/// Manages the in-memory access token and keychain-backed refresh token with single-flight refresh.
pub struct TokenManager {
    config: RwLock<Option<GoogleClientConfig>>,
    secrets: Arc<dyn SecretStore>,
    cached: Mutex<Option<CachedAccessToken>>,
    /// Serializes token refreshes so concurrent 401/expiring callers share one network call.
    refresh_lock: Mutex<()>,
}

impl TokenManager {
    pub fn new(config: Option<GoogleClientConfig>, secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            config: RwLock::new(config),
            secrets,
            cached: Mutex::new(None),
            refresh_lock: Mutex::new(()),
        }
    }

    fn config(&self) -> Option<GoogleClientConfig> {
        self.config
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Swaps the client at runtime (the user saved or removed their own). The cached access token belongs
    /// to the old client, so it is dropped by the caller with `invalidate_access_token`.
    pub fn set_config(&self, config: Option<GoogleClientConfig>) {
        *self.config.write().unwrap_or_else(PoisonError::into_inner) = config;
    }

    pub fn is_configured(&self) -> bool {
        self.config().is_some()
    }

    pub fn client_id(&self) -> Option<String> {
        self.config().map(|c| c.client_id)
    }

    pub fn has_refresh_token(&self) -> Result<bool, TokenError> {
        self.secrets
            .get(&refresh_token_key())
            .map(|opt| opt.is_some())
            .map_err(|_| TokenError::KeychainUnavailable)
    }

    /// Exchanges an authorization code + PKCE verifier for tokens and persists the refresh token.
    /// Returns the scopes Google granted (empty when the answer names none).
    pub async fn exchange_code(
        &self,
        ctx: &Ctx,
        code: &str,
        verifier: &str,
        port: u16,
    ) -> Result<String, TokenError> {
        let cfg = self.config().ok_or(TokenError::NotConfigured)?;
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", redirect_uri.as_str()),
            ("client_id", cfg.client_id.as_str()),
            ("client_secret", cfg.client_secret.expose()),
        ];
        let resp = send_token_request(ctx, &form).await?;
        let parsed = parse_token_response(resp)?;
        let refresh = parsed.refresh_token.ok_or(TokenError::InvalidResponse)?;
        self.secrets
            .set(&refresh_token_key(), SecretValue::new(refresh))
            .map_err(|_| TokenError::KeychainUnavailable)?;
        self.store_access_token(parsed.access_token, parsed.expires_in)
            .await;
        Ok(parsed.scope.unwrap_or_default())
    }

    /// Returns a valid access token, refreshing transparently when within 60 s of expiry (or when
    /// `force_refresh` is true after a 401). Single-flight mutex prevents refresh races.
    pub async fn access_token(
        &self,
        ctx: &Ctx,
        force_refresh: bool,
    ) -> Result<SecretValue, TokenError> {
        let now = now_secs();
        if !force_refresh {
            if let Some(valid) = self.valid_cached(now).await {
                return Ok(valid);
            }
        }
        let _guard = self.refresh_lock.lock().await;
        let now = now_secs();
        if !force_refresh {
            if let Some(valid) = self.valid_cached(now).await {
                return Ok(valid);
            }
        }
        self.refresh_locked(ctx).await
    }

    /// Returns a usable access token after `rejected` got a 401. When another caller already
    /// replaced the rejected token while this one waited for the lock, that newer token is
    /// returned and no second refresh is made (SEC-1 S1-C), so N concurrent 401s cost one refresh.
    pub async fn access_token_replacing(
        &self,
        ctx: &Ctx,
        rejected: &SecretValue,
    ) -> Result<SecretValue, TokenError> {
        let _guard = self.refresh_lock.lock().await;
        if let Some(valid) = self.valid_cached(now_secs()).await {
            if valid != *rejected {
                return Ok(valid);
            }
        }
        self.refresh_locked(ctx).await
    }

    /// Clears the in-memory access token (e.g. after a 401 before retrying).
    pub async fn invalidate_access_token(&self) {
        *self.cached.lock().await = None;
    }

    /// Best-effort revocation at Google followed by clearing keychain and memory. Works offline.
    /// Best-effort revoke, then delete of the refresh token (one retry). `Err` means the
    /// credential store still holds the token.
    pub async fn revoke_and_clear(&self, ctx: &Ctx) -> Result<(), SecretError> {
        let refresh = self.secrets.get(&refresh_token_key()).ok().flatten();
        let access = self.cached.lock().await.take().map(|c| c.token);
        let token_to_revoke = refresh.or(access);
        if let Some(token) = token_to_revoke {
            let form = [("token", token.expose())];
            let _ = ctx
                .http_send(HttpRequest {
                    method: HttpMethod::PostForm,
                    url: REVOKE_URL,
                    bearer: None,
                    if_none_match: None,
                    form: Some(&form),
                    json: None,
                })
                .await;
        }
        if self.secrets.delete(&refresh_token_key()).is_ok() {
            return Ok(());
        }
        tokio::time::sleep(DELETE_RETRY_DELAY).await;
        self.secrets.delete(&refresh_token_key())
    }

    async fn valid_cached(&self, now: i64) -> Option<SecretValue> {
        let guard = self.cached.lock().await;
        guard
            .as_ref()
            .filter(|c| c.expires_at_secs - REFRESH_LEAD_SECS > now)
            .map(|c| c.token.clone())
    }

    async fn store_access_token(&self, token: String, expires_in: Option<i64>) {
        let ttl = expires_in
            .unwrap_or(3_600)
            .clamp(MIN_EXPIRES_SECS, MAX_EXPIRES_SECS);
        *self.cached.lock().await = Some(CachedAccessToken {
            token: SecretValue::new(token),
            expires_at_secs: now_secs().saturating_add(ttl),
        });
    }

    async fn refresh_locked(&self, ctx: &Ctx) -> Result<SecretValue, TokenError> {
        let cfg = self.config().ok_or(TokenError::NotConfigured)?;
        let refresh = self
            .secrets
            .get(&refresh_token_key())
            .map_err(|_| TokenError::KeychainUnavailable)?
            .ok_or(TokenError::NoRefreshToken)?;
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.expose()),
            ("client_id", cfg.client_id.as_str()),
            ("client_secret", cfg.client_secret.expose()),
        ];
        let resp = send_token_request(ctx, &form).await?;
        match parse_token_response(resp) {
            Ok(parsed) => {
                if let Some(rotated) = parsed.refresh_token {
                    let _ = self
                        .secrets
                        .set(&refresh_token_key(), SecretValue::new(rotated));
                }
                let value = SecretValue::new(parsed.access_token.clone());
                self.store_access_token(parsed.access_token, parsed.expires_in)
                    .await;
                Ok(value)
            }
            Err(TokenError::InvalidGrant) => {
                *self.cached.lock().await = None;
                let _ = self.secrets.delete(&refresh_token_key());
                Err(TokenError::InvalidGrant)
            }
            Err(err) => Err(err),
        }
    }
}

async fn send_token_request(
    ctx: &Ctx,
    form: &[(&str, &str)],
) -> Result<crate::providers::ctx::HttpResponse, TokenError> {
    ctx.http_send(HttpRequest {
        method: HttpMethod::PostForm,
        url: TOKEN_URL,
        bearer: None,
        if_none_match: None,
        form: Some(form),
        json: None,
    })
    .await
    .map_err(|err| match err {
        ProviderError::Timeout | ProviderError::Unavailable(_) => TokenError::Network,
        _ => TokenError::InvalidResponse,
    })
}

fn parse_token_response(
    resp: crate::providers::ctx::HttpResponse,
) -> Result<TokenResponse, TokenError> {
    if (200..300).contains(&resp.status) {
        let parsed: TokenResponse =
            serde_json::from_slice(&resp.body).map_err(|_| TokenError::InvalidResponse)?;
        if parsed.access_token.trim().is_empty() {
            return Err(TokenError::InvalidResponse);
        }
        return Ok(parsed);
    }
    if resp.status == 429 {
        return Err(TokenError::RateLimited(resp.retry_after_secs));
    }
    if resp.status >= 500 {
        return Err(TokenError::Server);
    }
    if let Ok(err) = serde_json::from_slice::<OAuthErrorResponse>(&resp.body) {
        match err.error.as_deref() {
            // A refresh token issued to another client is refused as one of these two.
            Some("invalid_grant" | "unauthorized_client") => return Err(TokenError::InvalidGrant),
            Some("invalid_client") => return Err(TokenError::InvalidClient),
            _ => {}
        }
    }
    Err(TokenError::InvalidResponse)
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::ctx::HttpResponse;

    fn reply(status: u16, body: &str) -> HttpResponse {
        HttpResponse {
            status,
            etag: None,
            retry_after_secs: None,
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn the_token_endpoint_errors_map_to_closed_kinds() {
        let err = |body: &str| parse_token_response(reply(400, body)).unwrap_err();
        assert_eq!(
            err(r#"{"error":"invalid_client"}"#),
            TokenError::InvalidClient
        );
        assert_eq!(
            err(r#"{"error":"invalid_grant"}"#),
            TokenError::InvalidGrant
        );
        // A refresh token issued to another client comes back as one of these.
        assert_eq!(
            err(r#"{"error":"unauthorized_client"}"#),
            TokenError::InvalidGrant
        );
        assert_eq!(err("not json"), TokenError::InvalidResponse);
        assert_eq!(
            GoogleErrorKind::from(TokenError::InvalidClient),
            GoogleErrorKind::InvalidClient
        );
    }

    #[test]
    fn the_client_can_be_swapped_at_runtime() {
        let secrets: Arc<dyn SecretStore> =
            Arc::new(crate::secrets::test_support::InMemorySecretStore::default());
        let tokens = TokenManager::new(None, secrets);
        assert!(!tokens.is_configured());
        tokens.set_config(Some(GoogleClientConfig {
            client_id: "id".to_owned(),
            client_secret: SecretValue::new("secret-0001".to_owned()),
        }));
        assert_eq!(tokens.client_id().as_deref(), Some("id"));
        tokens.set_config(None);
        assert!(tokens.client_id().is_none());
    }
}
