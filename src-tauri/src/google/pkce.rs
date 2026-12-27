//! Pure PKCE S256, CSPRNG state generation, constant-time comparison, and OAuth URL builder
//! (M9, ADR-0027). Sign-in asks for read-only scopes (`calendar.readonly`, `tasks.readonly`). The Tasks
//! write scope is asked for only when the user turns on "Allow editing tasks" (UI-7b, ADR-0037).

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use sha2::{Digest, Sha256};
use url::Url;

pub const GOOGLE_AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// Scopes requested at sign-in.
pub const GOOGLE_SCOPES: &str =
    "https://www.googleapis.com/auth/calendar.readonly https://www.googleapis.com/auth/tasks.readonly";
/// The Tasks read and write scope.
pub const TASKS_WRITE_SCOPE: &str = "https://www.googleapis.com/auth/tasks";
/// Scopes requested by the "Allow editing tasks" step. `include_granted_scopes=true` (set below) makes
/// Google keep the scopes already granted, so the user is asked only for the new one.
pub const GOOGLE_SCOPES_EDIT: &str =
    "https://www.googleapis.com/auth/calendar.readonly https://www.googleapis.com/auth/tasks";
const KNOWN_SCOPES: [&str; 3] = [
    "https://www.googleapis.com/auth/calendar.readonly",
    "https://www.googleapis.com/auth/tasks.readonly",
    TASKS_WRITE_SCOPE,
];

/// True when the granted scope string (space separated, as Google writes it) holds the Tasks write scope.
pub fn grants_tasks_write(scope: &str) -> bool {
    scope.split_whitespace().any(|s| s == TASKS_WRITE_SCOPE)
}

/// The granted scopes this app knows, as one short string that is safe to store.
pub fn known_scopes(scope: &str) -> String {
    KNOWN_SCOPES
        .iter()
        .filter(|known| scope.split_whitespace().any(|s| s == **known))
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone)]
pub struct PkcePair {
    pub verifier: String,
    pub challenge: String,
}

impl std::fmt::Debug for PkcePair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PkcePair(hidden)")
    }
}

/// Generates a 48-byte OS-CSPRNG PKCE verifier (64 base64url chars, within RFC 7636 43..=128)
/// and its S256 challenge.
pub fn generate_pkce() -> Result<PkcePair, &'static str> {
    let mut bytes = [0u8; 48];
    getrandom::fill(&mut bytes).map_err(|_| "os csprng unavailable")?;
    let verifier = URL_SAFE_NO_PAD.encode(bytes);
    let challenge = s256_challenge(&verifier);
    Ok(PkcePair {
        verifier,
        challenge,
    })
}

/// Computes RFC 7636 `BASE64URL-ENCODE(SHA256(ASCII(verifier)))`.
pub fn s256_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// Generates a 256-bit OS-CSPRNG state token (43 base64url chars, well above 128-bit floor).
pub fn generate_state() -> Result<String, &'static str> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "os csprng unavailable")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Constant-time byte slice comparison to prevent timing side channels on OAuth `state`.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Builds the Google Desktop OAuth 2.0 authorization URL with PKCE S256 and read-only scopes.
pub fn build_auth_url(
    client_id: &str,
    port: u16,
    state: &str,
    challenge: &str,
    edit_tasks: bool,
) -> Result<String, &'static str> {
    if client_id.trim().is_empty() || port == 0 || state.len() < 22 || challenge.len() != 43 {
        return Err("invalid oauth parameters");
    }
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let mut url = Url::parse(GOOGLE_AUTH_ENDPOINT).map_err(|_| "invalid auth endpoint")?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair(
            "scope",
            if edit_tasks {
                GOOGLE_SCOPES_EDIT
            } else {
                GOOGLE_SCOPES
            },
        )
        .append_pair("include_granted_scopes", "true")
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("state", state)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc7636_test_vector_matches_s256_challenge() {
        // RFC 7636 Appendix B official test vector.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert_eq!(s256_challenge(verifier), expected);
    }

    #[test]
    fn generated_pkce_and_state_have_required_entropy_and_charset() {
        let pkce = generate_pkce().unwrap();
        assert!((43..=128).contains(&pkce.verifier.len()));
        assert_eq!(pkce.challenge, s256_challenge(&pkce.verifier));
        assert!(pkce
            .verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));

        let s1 = generate_state().unwrap();
        let s2 = generate_state().unwrap();
        assert!(s1.len() >= 43);
        assert_ne!(s1, s2);
    }

    #[test]
    fn constant_time_eq_checks_exact_bytes() {
        assert!(constant_time_eq(b"abc123", b"abc123"));
        assert!(!constant_time_eq(b"abc123", b"abc124"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }

    #[test]
    fn auth_url_uses_accounts_google_readonly_scopes_and_pkce() {
        let pkce = generate_pkce().unwrap();
        let state = generate_state().unwrap();
        let raw = build_auth_url(
            "fake-client-id.apps.googleusercontent.com",
            54321,
            &state,
            &pkce.challenge,
            false,
        )
        .unwrap();
        let parsed = Url::parse(&raw).unwrap();
        assert_eq!(parsed.scheme(), "https");
        assert_eq!(parsed.host_str(), Some("accounts.google.com"));
        let params: std::collections::BTreeMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(
            params.get("redirect_uri").map(String::as_str),
            Some("http://127.0.0.1:54321/callback")
        );
        assert_eq!(
            params.get("response_type").map(String::as_str),
            Some("code")
        );
        assert_eq!(
            params.get("access_type").map(String::as_str),
            Some("offline")
        );
        assert_eq!(params.get("prompt").map(String::as_str), Some("consent"));
        assert_eq!(
            params.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(params.get("scope").map(String::as_str), Some(GOOGLE_SCOPES));
        assert_eq!(
            params.get("include_granted_scopes").map(String::as_str),
            Some("true")
        );
        assert!(!raw.contains(&pkce.verifier));
    }

    #[test]
    fn the_edit_step_asks_for_the_tasks_scope_and_keeps_what_was_granted() {
        let raw = build_auth_url("client", 54321, &"s".repeat(43), &"c".repeat(43), true).unwrap();
        let params: std::collections::BTreeMap<_, _> = Url::parse(&raw)
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect();
        assert_eq!(
            params.get("scope").map(String::as_str),
            Some(GOOGLE_SCOPES_EDIT)
        );
        assert!(grants_tasks_write(GOOGLE_SCOPES_EDIT));
        assert!(!grants_tasks_write(GOOGLE_SCOPES));
        assert_eq!(
            params.get("include_granted_scopes").map(String::as_str),
            Some("true")
        );
    }

    #[test]
    fn granted_scopes_are_read_exactly_and_unknown_ones_are_dropped() {
        // `tasks.readonly` is not the write scope, and a lookalike is not either.
        assert!(!grants_tasks_write(
            "openid https://www.googleapis.com/auth/tasks.readonly"
        ));
        assert!(!grants_tasks_write(
            "https://www.googleapis.com/auth/tasksX https://evil.example/auth/tasks"
        ));
        let stored = known_scopes(
            "https://www.googleapis.com/auth/tasks openid https://www.googleapis.com/auth/calendar.readonly junk",
        );
        assert_eq!(
            stored,
            "https://www.googleapis.com/auth/calendar.readonly https://www.googleapis.com/auth/tasks"
        );
        assert_eq!(known_scopes(""), "");
    }
}
