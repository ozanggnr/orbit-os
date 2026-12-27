//! The one real network path of the lyrics feature (UI-8c, ADR-0040).
//!
//! Policy, matching the calendar-feed client: https only, host fixed to `lrclib.net` by the request type,
//! no redirects, no system proxy, 8 s to connect and 8 s in total, at most 256 KB of answer (counted after
//! decompression), and the answer must claim to be JSON. No error from here carries the address or any body.
//! Nothing in the test suite calls this type; tests use the fake transport in `client.rs`.

use std::time::Duration;

use async_trait::async_trait;

use super::client::{user_agent, LrclibRequest, LyricsTransport, RawResponse, TransportError};

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(8);
/// The largest answer that is read. Larger answers are refused, not truncated.
pub const MAX_BODY_BYTES: usize = 256 * 1024;

pub struct ReqwestTransport;

#[async_trait]
impl LyricsTransport for ReqwestTransport {
    async fn get(&self, request: &LrclibRequest) -> Result<RawResponse, TransportError> {
        crate::providers::ctx::http::ensure_crypto_provider();
        let url = request.url().map_err(|_| TransportError::Network)?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .gzip(true)
            .no_proxy()
            .https_only(true)
            .user_agent(user_agent())
            .build()
            .map_err(|_| TransportError::Network)?;
        let mut response = client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(map_send_error)?;
        let status = response.status().as_u16();
        if status == 200 && !is_json(response.headers()) {
            return Err(TransportError::BadContent);
        }
        if response
            .content_length()
            .is_some_and(|len| len > MAX_BODY_BYTES as u64)
        {
            return Err(TransportError::TooLarge);
        }
        let mut body: Vec<u8> = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(map_send_error)? {
            if body.len().saturating_add(chunk.len()) > MAX_BODY_BYTES {
                return Err(TransportError::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(RawResponse { status, body })
    }
}

fn is_json(headers: &reqwest::header::HeaderMap) -> bool {
    headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            let kind = value.split(';').next().unwrap_or("").trim().to_lowercase();
            kind == "application/json" || kind.ends_with("+json")
        })
}

fn map_send_error(error: reqwest::Error) -> TransportError {
    if error.is_timeout() {
        TransportError::Timeout
    } else {
        TransportError::Network
    }
}

#[cfg(test)]
mod tests {
    use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE};

    use super::*;

    fn headers(value: &str) -> HeaderMap {
        let mut map = HeaderMap::new();
        map.insert(CONTENT_TYPE, HeaderValue::from_str(value).unwrap());
        map
    }

    #[test]
    fn only_json_content_types_pass() {
        assert!(is_json(&headers("application/json")));
        assert!(is_json(&headers("Application/JSON; charset=utf-8")));
        assert!(is_json(&headers("application/problem+json")));
        assert!(!is_json(&headers("text/html")));
        assert!(!is_json(&headers("text/plain; charset=utf-8")));
        assert!(!is_json(&HeaderMap::new()));
    }

    #[test]
    fn the_limits_match_the_brief() {
        assert_eq!(CONNECT_TIMEOUT, Duration::from_secs(8));
        assert_eq!(TOTAL_TIMEOUT, Duration::from_secs(8));
        assert_eq!(MAX_BODY_BYTES, 262_144);
    }
}
