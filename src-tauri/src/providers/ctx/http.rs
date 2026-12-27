//! Bounded HTTPS client and strict allowlisted URL validation inside `Ctx` (M9, ADR-0027).
//!
//! Every outbound request enforces manifest-declared hosts (`authorize_host`), HTTPS-only
//! transport, zero redirects (cannot escape to undeclared hosts), timeouts, and a 2 MiB response
//! size ceiling. Headers, query parameters, and response bodies are never logged.

use std::sync::OnceLock;
use std::time::Duration;

use reqwest::{redirect, Client, Method};
use url::{Host, Url};

use super::super::r#trait::ProviderError;
use super::links::HostRule;
use super::permissions::{Capability, Ctx};

/// Hard ceiling for any single HTTP response body (2 MiB).
pub const MAX_HTTP_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_URL_LENGTH: usize = 2_048;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    PostForm,
    /// Google Tasks `insert`. The body is `HttpRequest::json`.
    PostJson,
    /// Google Tasks `patch`. The body is `HttpRequest::json`.
    PatchJson,
    /// Google Tasks `delete`.
    Delete,
}

pub struct HttpRequest<'a> {
    pub method: HttpMethod,
    pub url: &'a str,
    pub bearer: Option<&'a str>,
    pub if_none_match: Option<&'a str>,
    pub form: Option<&'a [(&'a str, &'a str)]>,
    /// Request body for `PostJson` and `PatchJson`.
    pub json: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub etag: Option<String>,
    pub retry_after_secs: Option<u64>,
    pub body: Vec<u8>,
}

/// Installs the `ring` crypto provider once. Every HTTPS client of the app (Google, calendar feeds) calls it first.
pub fn ensure_crypto_provider() {
    static CRYPTO: OnceLock<()> = OnceLock::new();
    CRYPTO.get_or_init(|| {
        // `ring` compiles on Windows MSVC without requiring cmake/nasm (unlike `aws-lc-rs`).
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

fn shared_client() -> Result<&'static Client, ProviderError> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();

    ensure_crypto_provider();

    CLIENT
        .get_or_init(|| {
            Client::builder()
                .redirect(redirect::Policy::none())
                .connect_timeout(CONNECT_TIMEOUT)
                .timeout(REQUEST_TIMEOUT)
                .user_agent(concat!("OrbitOS/", env!("CARGO_PKG_VERSION")))
                .build()
                .map_err(|_| "http client build failed".to_owned())
        })
        .as_ref()
        .map_err(|msg| ProviderError::Unavailable(msg.clone()))
}

/// Validates a URL against an HTTPS host-and-path allowlist (`links.rs`). Rejects non-HTTPS schemes, userinfo
/// tricks (`@`), explicit ports, IP literals, trailing dots, non-ASCII/IDN homographs, control
/// characters, and lookalike suffixes. Allows `*.zoom.us` only when `zoom.us` is in `allowed`, and
/// accepts only the paths that the matching host rule lists, without redirect-style queries.
pub fn validate_allowlisted_https_url(
    raw: &str,
    allowed_hosts: &[HostRule],
) -> Result<Url, ProviderError> {
    if raw.is_empty()
        || raw.len() > MAX_URL_LENGTH
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\' || c == '"')
    {
        return Err(ProviderError::PermissionDenied("invalid url".to_owned()));
    }
    // Reject mixed-case or non-https schemes before parsing.
    let Some(after_scheme) = raw.strip_prefix("https://") else {
        return Err(ProviderError::PermissionDenied("https required".to_owned()));
    };
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let raw_authority = &after_scheme[..authority_end];
    if raw_authority.is_empty()
        || !raw_authority.is_ascii()
        || raw_authority.contains('@')
        || raw_authority.contains(':')
        || raw_authority.ends_with('.')
        || raw_authority.bytes().any(|b| b.is_ascii_uppercase())
    {
        return Err(ProviderError::PermissionDenied(
            "invalid url authority".to_owned(),
        ));
    }
    let parsed = Url::parse(raw)
        .map_err(|_| ProviderError::PermissionDenied("url parse failed".to_owned()))?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
    {
        return Err(ProviderError::PermissionDenied(
            "url authority not allowed".to_owned(),
        ));
    }
    let Some(Host::Domain(domain)) = parsed.host() else {
        return Err(ProviderError::PermissionDenied(
            "ip host not allowed".to_owned(),
        ));
    };
    if domain.ends_with('.')
        || domain.split('.').any(|label| {
            label.is_empty()
                || label.starts_with("xn--")
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        })
    {
        return Err(ProviderError::PermissionDenied(
            "host form not allowed".to_owned(),
        ));
    }
    let Some(rule) = allowed_hosts.iter().find(|rule| rule.matches_host(domain)) else {
        return Err(ProviderError::PermissionDenied(
            "host not in allowlist".to_owned(),
        ));
    };
    let query_names: Vec<String> = parsed
        .query_pairs()
        .map(|(name, _)| name.into_owned())
        .collect();
    rule.check(parsed.path(), &query_names)
        .map_err(|_| ProviderError::PermissionDenied("path not in allowlist".to_owned()))?;
    Ok(parsed)
}

fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    let raw = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    raw.trim().parse::<u64>().ok()
}

impl Ctx {
    /// Opens an HTTPS URL in the system browser after checking `Capability::OpenHttpsUrl` and the
    /// exact host allowlist.
    pub fn open_https_url(
        &self,
        raw_url: &str,
        allowed_hosts: &[HostRule],
    ) -> Result<(), ProviderError> {
        self.authorize_capability(Capability::OpenHttpsUrl)?;
        let validated = validate_allowlisted_https_url(raw_url, allowed_hosts)?;
        Ok(self.host.opener.open_https_url(validated.as_str())?)
    }

    /// Sends a bounded HTTPS request to a manifest-declared host. Redirects are disabled.
    pub async fn http_send(&self, req: HttpRequest<'_>) -> Result<HttpResponse, ProviderError> {
        let parsed = Url::parse(req.url)
            .map_err(|_| ProviderError::PermissionDenied("invalid request url".to_owned()))?;
        if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.port().is_some() {
            return Err(ProviderError::PermissionDenied(
                "https without userinfo or port required".to_owned(),
            ));
        }
        let Some(Host::Domain(host)) = parsed.host() else {
            return Err(ProviderError::PermissionDenied(
                "request host must be a domain".to_owned(),
            ));
        };
        self.authorize_host(host)?;

        let effective_url = self.resolve_effective_url(host, &parsed)?;
        let client = shared_client()?;
        let method = match req.method {
            HttpMethod::Get => Method::GET,
            HttpMethod::PostForm | HttpMethod::PostJson => Method::POST,
            HttpMethod::PatchJson => Method::PATCH,
            HttpMethod::Delete => Method::DELETE,
        };
        let mut builder = client.request(method, effective_url);
        if let Some(token) = req.bearer {
            builder = builder.bearer_auth(token);
        }
        if let Some(etag) = req.if_none_match {
            builder = builder.header(reqwest::header::IF_NONE_MATCH, etag);
        }
        if let Some(form) = req.form {
            builder = builder.form(form);
        }
        if let Some(body) = req.json {
            builder = builder
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.to_owned());
        }
        let mut response = builder.send().await.map_err(|err| {
            if err.is_timeout() {
                ProviderError::Timeout
            } else {
                ProviderError::Unavailable("network request failed".to_owned())
            }
        })?;
        let status = response.status().as_u16();
        let etag = response
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.len() <= 256)
            .map(ToOwned::to_owned);
        let retry_after_secs = parse_retry_after(response.headers());
        let body = read_bounded_body(&mut response, MAX_HTTP_BODY_BYTES).await?;
        Ok(HttpResponse {
            status,
            etag,
            retry_after_secs,
            body,
        })
    }

    #[cfg(not(test))]
    fn resolve_effective_url(&self, _host: &str, parsed: &Url) -> Result<String, ProviderError> {
        Ok(parsed.as_str().to_owned())
    }

    #[cfg(test)]
    fn resolve_effective_url(&self, host: &str, parsed: &Url) -> Result<String, ProviderError> {
        if let Some(origin) = self.test_endpoints.get(host) {
            let mut target = origin.trim_end_matches('/').to_owned();
            target.push_str(parsed.path());
            if let Some(query) = parsed.query() {
                target.push('?');
                target.push_str(query);
            }
            return Ok(target);
        }
        Ok(parsed.as_str().to_owned())
    }
}

async fn read_bounded_body(
    response: &mut reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, ProviderError> {
    if let Some(declared) = response.content_length() {
        if declared > limit as u64 {
            return Err(ProviderError::InvalidData(
                "response exceeds size limit".to_owned(),
            ));
        }
    }
    let mut out = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| ProviderError::Unavailable("response stream failed".to_owned()))?
    {
        if out.len().saturating_add(chunk.len()) > limit {
            return Err(ProviderError::InvalidData(
                "response exceeds size limit".to_owned(),
            ));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::ctx::links::{MEETING_LINK_HOSTS, OAUTH_BROWSER_HOSTS, TASKS_LINK_HOSTS};

    #[test]
    fn valid_meeting_and_oauth_urls_pass() {
        assert!(validate_allowlisted_https_url(
            "https://accounts.google.com/o/oauth2/v2/auth?client_id=abc",
            &OAUTH_BROWSER_HOSTS
        )
        .is_ok());
        for url in [
            "https://meet.google.com/abc-defg-hij",
            "https://zoom.us/j/123456789",
            "https://us02web.zoom.us/j/123456789",
            "https://teams.microsoft.com/l/meetup-join/123",
            "https://calendar.google.com/calendar/event?eid=123",
            "https://www.google.com/calendar/event?eid=123",
        ] {
            assert!(
                validate_allowlisted_https_url(url, &MEETING_LINK_HOSTS).is_ok(),
                "{url}"
            );
        }
        assert!(
            validate_allowlisted_https_url("https://tasks.google.com/", &TASKS_LINK_HOSTS).is_ok()
        );
    }

    #[test]
    fn allowlist_bypasses_are_rejected() {
        let attacks = [
            // Non-HTTPS and script/file schemes
            "http://meet.google.com/abc",
            "HTTP://meet.google.com/abc",
            "HTTPS://meet.google.com/abc",
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "file:///C:/Windows/System32/cmd.exe",
            // Userinfo tricks
            "https://meet.google.com@evil.example/abc",
            "https://user:pass@meet.google.com/abc",
            // Lookalike hosts and suffixes
            "https://meet.google.com.evil.example/abc",
            "https://evil-meet.google.com/abc",
            "https://evilzoom.us/j/123",
            "https://zoom.us.evil.com/j/123",
            // Trailing dot
            "https://meet.google.com./abc",
            // Mixed case authority
            "https://Meet.Google.Com/abc",
            "https://MEET.GOOGLE.COM/abc",
            // Explicit port tricks
            "https://meet.google.com:443/abc",
            "https://meet.google.com:8443/abc",
            // Backslash / whitespace / control chars
            "https://meet.google.com\\@evil.com",
            "https://meet.google.com/abc\r\nX-Inject: 1",
            // IDN / Cyrillic homograph & punycode
            "https://m\u{0435}et.google.com/abc",
            "https://xn--mt-7mb.google.com/abc",
            // IP literals
            "https://127.0.0.1/abc",
            "https://[::1]/abc",
            // Non-calendar path on www.google.com (open-redirect surface `/url?q=...`)
            "https://www.google.com/url?q=https://evil.example",
            "https://www.google.com/search?q=test",
        ];
        for attack in attacks {
            assert!(
                validate_allowlisted_https_url(attack, &MEETING_LINK_HOSTS).is_err(),
                "attack must be rejected: {attack}"
            );
        }
    }

    #[test]
    fn only_listed_paths_open_and_redirect_shapes_are_rejected() {
        // Real shapes that invitations and the Calendar and Tasks APIs produce.
        for url in [
            "https://meet.google.com/abc-defg-hij?authuser=0",
            "https://meet.google.com/lookup/abcdef123",
            "https://zoom.us/j/123456789?pwd=abc",
            "https://us02web.zoom.us/my/someone",
            "https://teams.microsoft.com/l/meetup-join/19%3ameeting",
            "https://teams.microsoft.com/meet/123456",
            "https://calendar.google.com/calendar/event?eid=abc",
            "https://www.google.com/calendar/event?eid=abc",
        ] {
            assert!(
                validate_allowlisted_https_url(url, &MEETING_LINK_HOSTS).is_ok(),
                "{url}"
            );
        }
        for url in [
            "https://tasks.google.com/task/abc?sa=6",
            "https://tasks.google.com/embed/list/xyz",
            "https://calendar.google.com/tasks",
        ] {
            assert!(
                validate_allowlisted_https_url(url, &TASKS_LINK_HOSTS).is_ok(),
                "{url}"
            );
        }
        // Open-redirect, search, feed and account shapes on allowed hosts.
        for url in [
            "https://www.google.com/url?q=https://evil.example",
            "https://www.google.com/calendar/render?cid=x",
            "https://www.google.com/calendar/event/../../url?q=https://evil.example",
            "https://calendar.google.com/calendar/ical/x/private-abc/basic.ics",
            "https://calendar.google.com/calendar/r?cid=x",
            "https://calendar.google.com/calendar/event?eid=x&continue=https://evil.example",
            "https://calendar.google.com/calendar/event?eid=x&url=https://evil.example",
            "https://calendar.google.com/calendar/event?q=https://evil.example",
            "https://calendar.google.com/accounts/Logout?continue=https://evil.example",
            "https://meet.google.com/",
            "https://meet.google.com/new",
            "https://meet.google.com/landing?next=https://evil.example",
            "https://meet.google.com/abc-defg-hij/../../x",
            "https://zoom.us/",
            "https://zoom.us/j/..%2f..%2fredirect",
            "https://zoom.us/download",
            "https://zoom.us/j/1?redirect=https://evil.example",
            "https://teams.microsoft.com/",
            "https://teams.microsoft.com/l/chat/0/0?users=x",
        ] {
            assert!(
                validate_allowlisted_https_url(url, &MEETING_LINK_HOSTS).is_err(),
                "must be rejected: {url}"
            );
        }
        for url in [
            "https://tasks.google.com/task/x?continue=https://evil.example",
            "https://calendar.google.com/calendar/event?eid=x",
            "https://tasks.google.com/signin",
        ] {
            assert!(
                validate_allowlisted_https_url(url, &TASKS_LINK_HOSTS).is_err(),
                "must be rejected for tasks: {url}"
            );
        }
        // Only the authorization endpoint may be opened for sign-in.
        assert!(validate_allowlisted_https_url(
            "https://accounts.google.com/o/oauth2/v2/auth?client_id=a",
            &OAUTH_BROWSER_HOSTS
        )
        .is_ok());
        for url in [
            "https://accounts.google.com/Logout?continue=https://evil.example",
            "https://accounts.google.com/o/oauth2/v2/auth/../../../ServiceLogin",
            "https://accounts.google.com/",
        ] {
            assert!(
                validate_allowlisted_https_url(url, &OAUTH_BROWSER_HOSTS).is_err(),
                "{url}"
            );
        }
    }
}
