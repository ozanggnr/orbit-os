//! Fetching a calendar feed from a user-supplied URL (UI-7a, ADR-0036).
//!
//! The fetch is DNS-rebinding safe by construction: the host is resolved **once per hop**, every returned
//! address is checked against the non-public ranges, and the connection is then pinned to that exact
//! address (the URL's host name still drives TLS verification). Redirects are followed by hand, at most 3,
//! and each target is validated like the first URL. The response is capped at 5 MB *after* decompression.
//! Resolver and transport are traits so tests run without sockets; there is no runtime bypass switch.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use url::{Host, Url};

use super::url::{is_forbidden_ip, validate_hop, FeedUrlError};

pub const MAX_BODY_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_REDIRECTS: usize = 3;
/// One deadline for the whole fetch, redirects included.
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_LOCATION_LEN: usize = 2_048;
const MAX_VALIDATOR_LEN: usize = 256;
const HTTPS_PORT: u16 = 443;

/// Why a fetch failed. Closed, carries no URL, host or response text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchError {
    InvalidUrl(FeedUrlError),
    /// A resolved address (or a redirect target) is not public.
    Forbidden,
    Network,
    Timeout,
    TooLarge,
    TooManyRedirects,
    NotFound,
    Denied,
    BadStatus,
}

/// Validators from the last good fetch, sent back so an unchanged feed costs no body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Conditional {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

impl Conditional {
    fn is_empty(&self) -> bool {
        self.etag.is_none() && self.last_modified.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchOutcome {
    Fresh {
        body: Vec<u8>,
        etag: Option<String>,
        last_modified: Option<String>,
    },
    NotModified,
}

/// One request the transport must send to exactly `ip`.
pub struct PinnedRequest<'a> {
    pub url: &'a Url,
    pub ip: IpAddr,
    pub if_none_match: Option<&'a str>,
    pub if_modified_since: Option<&'a str>,
}

#[derive(Debug, Clone, Default)]
pub struct RawResponse {
    pub status: u16,
    pub location: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub body: Vec<u8>,
}

#[async_trait]
pub trait Resolver: Send + Sync {
    async fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, FetchError>;
}

#[async_trait]
pub trait Transport: Send + Sync {
    async fn get(&self, request: &PinnedRequest<'_>) -> Result<RawResponse, FetchError>;
}

/// The system resolver.
pub struct SystemResolver;

#[async_trait]
impl Resolver for SystemResolver {
    async fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, FetchError> {
        let lookup = tokio::net::lookup_host((host, port));
        let addrs = tokio::time::timeout(RESOLVE_TIMEOUT, lookup)
            .await
            .map_err(|_| FetchError::Timeout)?
            .map_err(|_| FetchError::Network)?;
        Ok(addrs.map(|addr| addr.ip()).collect())
    }
}

/// HTTPS over reqwest (rustls), pinned to the address it is given. Redirects are never followed here.
#[derive(Default)]
pub struct ReqwestTransport {
    /// Tests only: lets a local fake server speak plain http. Compiled out of every real build.
    #[cfg(test)]
    pub(crate) allow_http: bool,
}

#[async_trait]
impl Transport for ReqwestTransport {
    async fn get(&self, request: &PinnedRequest<'_>) -> Result<RawResponse, FetchError> {
        crate::providers::ctx::http::ensure_crypto_provider();
        let mut builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .gzip(true)
            // A proxy would resolve the name itself and skip the pinned, checked address (ADR-0036).
            .no_proxy()
            .user_agent(concat!("OrbitOS/", env!("CARGO_PKG_VERSION")));
        #[cfg(test)]
        let https_only = !self.allow_http;
        #[cfg(not(test))]
        let https_only = true;
        builder = builder.https_only(https_only);
        if let Some(Host::Domain(domain)) = request.url.host() {
            let port = request.url.port_or_known_default().unwrap_or(HTTPS_PORT);
            builder = builder.resolve(domain, SocketAddr::new(request.ip, port));
        }
        let client = builder.build().map_err(|_| FetchError::Network)?;
        let mut call = client.get(request.url.clone()).header(
            reqwest::header::ACCEPT,
            "text/calendar, text/plain;q=0.8, */*;q=0.5",
        );
        if let Some(etag) = request.if_none_match {
            call = call.header(reqwest::header::IF_NONE_MATCH, etag);
        }
        if let Some(since) = request.if_modified_since {
            call = call.header(reqwest::header::IF_MODIFIED_SINCE, since);
        }
        let mut response = call.send().await.map_err(map_send_error)?;
        let status = response.status().as_u16();
        let header = |name| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(ToOwned::to_owned)
        };
        let location = header(reqwest::header::LOCATION);
        let etag = header(reqwest::header::ETAG).filter(|v| v.len() <= MAX_VALIDATOR_LEN);
        let last_modified =
            header(reqwest::header::LAST_MODIFIED).filter(|v| v.len() <= MAX_VALIDATOR_LEN);
        if response
            .content_length()
            .is_some_and(|declared| declared > MAX_BODY_BYTES as u64)
        {
            return Err(FetchError::TooLarge);
        }
        // Chunks arrive already decompressed, so the cap counts what the parser would see.
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(map_send_error)? {
            if body.len().saturating_add(chunk.len()) > MAX_BODY_BYTES {
                return Err(FetchError::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(RawResponse {
            status,
            location,
            etag,
            last_modified,
            body,
        })
    }
}

fn map_send_error(error: reqwest::Error) -> FetchError {
    if error.is_timeout() {
        FetchError::Timeout
    } else {
        FetchError::Network
    }
}

/// Resolves, validates, pins and follows redirects.
pub struct Fetcher {
    resolver: Arc<dyn Resolver>,
    transport: Arc<dyn Transport>,
}

impl Fetcher {
    pub fn new(resolver: Arc<dyn Resolver>, transport: Arc<dyn Transport>) -> Self {
        Self {
            resolver,
            transport,
        }
    }

    pub fn system() -> Self {
        Self::new(
            Arc::new(SystemResolver),
            Arc::new(ReqwestTransport::default()),
        )
    }

    pub async fn fetch(
        &self,
        start: &Url,
        conditional: &Conditional,
    ) -> Result<FetchOutcome, FetchError> {
        tokio::time::timeout(TOTAL_TIMEOUT, self.follow(start, conditional))
            .await
            .map_err(|_| FetchError::Timeout)?
    }

    async fn follow(
        &self,
        start: &Url,
        conditional: &Conditional,
    ) -> Result<FetchOutcome, FetchError> {
        let mut url = start.clone();
        for hop in 0..=MAX_REDIRECTS {
            validate_hop(&url).map_err(FetchError::InvalidUrl)?;
            let ip = self.pinned_address(&url).await?;
            // Validators belong to the original URL only.
            let first = hop == 0;
            let request = PinnedRequest {
                url: &url,
                ip,
                if_none_match: conditional.etag.as_deref().filter(|_| first),
                if_modified_since: conditional.last_modified.as_deref().filter(|_| first),
            };
            let response = self.transport.get(&request).await?;
            match response.status {
                200..=299 => {
                    return Ok(FetchOutcome::Fresh {
                        body: response.body,
                        etag: response.etag,
                        last_modified: response.last_modified,
                    })
                }
                304 if first && !conditional.is_empty() => return Ok(FetchOutcome::NotModified),
                301 | 302 | 303 | 307 | 308 => {
                    if hop == MAX_REDIRECTS {
                        return Err(FetchError::TooManyRedirects);
                    }
                    let location = response.location.ok_or(FetchError::BadStatus)?;
                    if location.len() > MAX_LOCATION_LEN {
                        return Err(FetchError::BadStatus);
                    }
                    url = url
                        .join(&location)
                        .map_err(|_| FetchError::InvalidUrl(FeedUrlError::Invalid))?;
                }
                404 | 410 => return Err(FetchError::NotFound),
                401 | 403 => return Err(FetchError::Denied),
                _ => return Err(FetchError::BadStatus),
            }
        }
        Err(FetchError::TooManyRedirects)
    }

    /// Resolves the host once. Refuses the whole answer when any address is not public, so a name that
    /// mixes a public and a private address is never used.
    async fn pinned_address(&self, url: &Url) -> Result<IpAddr, FetchError> {
        match url.host() {
            Some(Host::Ipv4(ip)) => Ok(IpAddr::V4(ip)),
            Some(Host::Ipv6(ip)) => Ok(IpAddr::V6(ip)),
            Some(Host::Domain(name)) => {
                let port = url.port_or_known_default().unwrap_or(HTTPS_PORT);
                let addresses = self.resolver.resolve(name, port).await?;
                if addresses.is_empty() {
                    return Err(FetchError::Network);
                }
                if addresses.iter().any(|ip| is_forbidden_ip(*ip)) {
                    return Err(FetchError::Forbidden);
                }
                Ok(addresses[0])
            }
            None => Err(FetchError::InvalidUrl(FeedUrlError::Invalid)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io::Write;
    use std::sync::Mutex;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(future)
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    /// Answers from a table; the table can change between calls to model DNS rebinding.
    #[derive(Default)]
    struct ScriptedResolver {
        answers: Mutex<BTreeMap<String, Vec<Vec<IpAddr>>>>,
        calls: Mutex<Vec<String>>,
    }

    impl ScriptedResolver {
        fn answer(&self, host: &str, rounds: Vec<Vec<IpAddr>>) {
            self.answers.lock().unwrap().insert(host.to_owned(), rounds);
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl Resolver for ScriptedResolver {
        async fn resolve(&self, host: &str, _: u16) -> Result<Vec<IpAddr>, FetchError> {
            self.calls.lock().unwrap().push(host.to_owned());
            let mut answers = self.answers.lock().unwrap();
            let rounds = answers.get_mut(host).ok_or(FetchError::Network)?;
            if rounds.len() > 1 {
                Ok(rounds.remove(0))
            } else {
                Ok(rounds[0].clone())
            }
        }
    }

    #[derive(Default)]
    struct ScriptedTransport {
        responses: Mutex<Vec<RawResponse>>,
        seen: Mutex<Vec<(String, IpAddr, bool)>>,
    }

    impl ScriptedTransport {
        fn reply(&self, responses: Vec<RawResponse>) {
            *self.responses.lock().unwrap() = responses;
        }
        fn seen(&self) -> Vec<(String, IpAddr, bool)> {
            self.seen.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl Transport for ScriptedTransport {
        async fn get(&self, request: &PinnedRequest<'_>) -> Result<RawResponse, FetchError> {
            self.seen.lock().unwrap().push((
                request.url.to_string(),
                request.ip,
                request.if_none_match.is_some() || request.if_modified_since.is_some(),
            ));
            let mut responses = self.responses.lock().unwrap();
            if responses.is_empty() {
                return Err(FetchError::Network);
            }
            Ok(responses.remove(0))
        }
    }

    fn ok(body: &str) -> RawResponse {
        RawResponse {
            status: 200,
            body: body.as_bytes().to_vec(),
            ..RawResponse::default()
        }
    }

    fn redirect(to: &str) -> RawResponse {
        RawResponse {
            status: 302,
            location: Some(to.to_owned()),
            ..RawResponse::default()
        }
    }

    fn setup() -> (Fetcher, Arc<ScriptedResolver>, Arc<ScriptedTransport>) {
        let resolver = Arc::new(ScriptedResolver::default());
        let transport = Arc::new(ScriptedTransport::default());
        let fetcher = Fetcher::new(resolver.clone(), transport.clone());
        (fetcher, resolver, transport)
    }

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn a_public_host_is_resolved_once_and_the_connection_is_pinned_to_that_address() {
        let (fetcher, resolver, transport) = setup();
        resolver.answer("cal.example.com", vec![vec![ip("93.184.216.34")]]);
        transport.reply(vec![ok("BEGIN:VCALENDAR")]);
        let outcome = block_on(fetcher.fetch(
            &url("https://cal.example.com/a.ics"),
            &Conditional::default(),
        ));
        assert!(matches!(outcome, Ok(FetchOutcome::Fresh { .. })));
        assert_eq!(resolver.calls(), ["cal.example.com"]);
        assert_eq!(transport.seen()[0].1, ip("93.184.216.34"));
    }

    #[test]
    fn dns_rebinding_cannot_change_the_address_after_the_check() {
        let (fetcher, resolver, transport) = setup();
        // The first answer is public; any second lookup would answer with loopback.
        resolver.answer(
            "rebind.example.com",
            vec![vec![ip("93.184.216.34")], vec![ip("127.0.0.1")]],
        );
        transport.reply(vec![ok("x")]);
        block_on(fetcher.fetch(
            &url("https://rebind.example.com/a.ics"),
            &Conditional::default(),
        ))
        .unwrap();
        assert_eq!(resolver.calls().len(), 1, "one lookup per hop");
        assert_eq!(transport.seen()[0].1, ip("93.184.216.34"));
    }

    #[test]
    fn a_name_that_resolves_to_a_private_or_mixed_answer_is_refused_before_any_request() {
        for answer in [
            vec![ip("10.0.0.5")],
            vec![ip("93.184.216.34"), ip("169.254.169.254")],
            vec![ip("::1")],
            vec![ip("fd00::7")],
            vec![ip("100.64.1.1")],
        ] {
            let (fetcher, resolver, transport) = setup();
            resolver.answer("evil.example.com", vec![answer]);
            transport.reply(vec![ok("x")]);
            let result = block_on(fetcher.fetch(
                &url("https://evil.example.com/a.ics"),
                &Conditional::default(),
            ));
            assert_eq!(result, Err(FetchError::Forbidden));
            assert!(transport.seen().is_empty());
        }
    }

    #[test]
    fn every_redirect_hop_is_validated_again() {
        // To a host that resolves to a private address.
        let (fetcher, resolver, transport) = setup();
        resolver.answer("cal.example.com", vec![vec![ip("93.184.216.34")]]);
        resolver.answer("inner.example.com", vec![vec![ip("10.0.0.5")]]);
        transport.reply(vec![redirect("https://inner.example.com/secret"), ok("x")]);
        let result = block_on(fetcher.fetch(
            &url("https://cal.example.com/a.ics"),
            &Conditional::default(),
        ));
        assert_eq!(result, Err(FetchError::Forbidden));
        assert_eq!(transport.seen().len(), 1);

        // To a literal private address, to plain http, and to webcal.
        for (target, expected) in [
            (
                "https://127.0.0.1/x",
                FetchError::InvalidUrl(FeedUrlError::Forbidden),
            ),
            (
                "https://[::1]/x",
                FetchError::InvalidUrl(FeedUrlError::Forbidden),
            ),
            (
                "http://cal.example.com/x",
                FetchError::InvalidUrl(FeedUrlError::NotHttps),
            ),
            (
                "webcal://cal.example.com/x",
                FetchError::InvalidUrl(FeedUrlError::NotHttps),
            ),
            (
                "https://user:pw@cal.example.com/x",
                FetchError::InvalidUrl(FeedUrlError::Userinfo),
            ),
        ] {
            let (fetcher, resolver, transport) = setup();
            resolver.answer("cal.example.com", vec![vec![ip("93.184.216.34")]]);
            transport.reply(vec![redirect(target), ok("x")]);
            let result = block_on(fetcher.fetch(
                &url("https://cal.example.com/a.ics"),
                &Conditional::default(),
            ));
            assert_eq!(result, Err(expected), "{target}");
        }
    }

    #[test]
    fn at_most_three_redirects_are_followed_and_relative_targets_work() {
        let (fetcher, resolver, transport) = setup();
        resolver.answer("cal.example.com", vec![vec![ip("93.184.216.34")]]);
        transport.reply(vec![
            redirect("/b"),
            redirect("/c"),
            redirect("https://cal.example.com/d"),
            ok("done"),
        ]);
        let ok_result =
            block_on(fetcher.fetch(&url("https://cal.example.com/a"), &Conditional::default()));
        assert!(matches!(ok_result, Ok(FetchOutcome::Fresh { .. })));
        assert_eq!(transport.seen()[3].0, "https://cal.example.com/d");

        transport.reply(vec![
            redirect("/1"),
            redirect("/2"),
            redirect("/3"),
            redirect("/4"),
            ok("late"),
        ]);
        let too_many =
            block_on(fetcher.fetch(&url("https://cal.example.com/a"), &Conditional::default()));
        assert_eq!(too_many, Err(FetchError::TooManyRedirects));
    }

    #[test]
    fn validators_go_to_the_first_url_only_and_304_needs_them() {
        let (fetcher, resolver, transport) = setup();
        resolver.answer("cal.example.com", vec![vec![ip("93.184.216.34")]]);
        let conditional = Conditional {
            etag: Some("\"v1\"".to_owned()),
            last_modified: None,
        };
        transport.reply(vec![
            redirect("/next"),
            RawResponse {
                status: 304,
                ..RawResponse::default()
            },
        ]);
        // A 304 on a redirected hop never counts as "not modified".
        let result = block_on(fetcher.fetch(&url("https://cal.example.com/a"), &conditional));
        assert_eq!(result, Err(FetchError::BadStatus));
        let seen = transport.seen();
        assert!(seen[0].2 && !seen[1].2);

        transport.reply(vec![RawResponse {
            status: 304,
            ..RawResponse::default()
        }]);
        let unchanged = block_on(fetcher.fetch(&url("https://cal.example.com/a"), &conditional));
        assert_eq!(unchanged, Ok(FetchOutcome::NotModified));

        transport.reply(vec![RawResponse {
            status: 304,
            ..RawResponse::default()
        }]);
        let unasked =
            block_on(fetcher.fetch(&url("https://cal.example.com/a"), &Conditional::default()));
        assert_eq!(unasked, Err(FetchError::BadStatus));
    }

    #[test]
    fn statuses_map_to_closed_errors() {
        for (status, expected) in [
            (404, FetchError::NotFound),
            (410, FetchError::NotFound),
            (401, FetchError::Denied),
            (403, FetchError::Denied),
            (500, FetchError::BadStatus),
        ] {
            let (fetcher, resolver, transport) = setup();
            resolver.answer("cal.example.com", vec![vec![ip("93.184.216.34")]]);
            transport.reply(vec![RawResponse {
                status,
                ..RawResponse::default()
            }]);
            let result =
                block_on(fetcher.fetch(&url("https://cal.example.com/a"), &Conditional::default()));
            assert_eq!(result, Err(expected), "{status}");
        }
    }

    /// A tiny http server on a local socket for the real transport. Test only; the fetcher's own address
    /// policy is covered above with the scripted transport.
    async fn serve_once(head: String, body: Vec<u8>) -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = vec![0u8; 4_096];
                let _ = stream.read(&mut buffer).await;
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&body).await;
                let _ = stream.shutdown().await;
            }
        });
        port
    }

    async fn real_get(port: u16) -> Result<RawResponse, FetchError> {
        let target = url(&format!("http://127.0.0.1:{port}/feed.ics"));
        let transport = ReqwestTransport { allow_http: true };
        transport
            .get(&PinnedRequest {
                url: &target,
                ip: ip("127.0.0.1"),
                if_none_match: None,
                if_modified_since: None,
            })
            .await
    }

    #[test]
    fn the_real_transport_reads_a_body_and_decodes_gzip() {
        block_on(async {
            let plain = serve_once(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nETag: \"abc\"\r\n\r\n".to_owned(),
                b"BEGIN:VCALENDAR".to_vec(),
            )
            .await;
            let response = real_get(plain).await.unwrap();
            assert_eq!(
                (response.status, response.body.as_slice()),
                (200, b"BEGIN:VCALENDAR".as_slice())
            );
            assert_eq!(response.etag.as_deref(), Some("\"abc\""));

            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            encoder
                .write_all(b"BEGIN:VCALENDAR\r\nEND:VCALENDAR")
                .unwrap();
            let zipped = encoder.finish().unwrap();
            let gz = serve_once(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Encoding: gzip\r\n\r\n".to_owned(),
                zipped,
            )
            .await;
            let decoded = real_get(gz).await.unwrap();
            assert!(decoded.body.starts_with(b"BEGIN:VCALENDAR"));
        });
    }

    #[test]
    fn a_body_over_five_megabytes_is_refused_plain_and_after_decompression() {
        block_on(async {
            // Declared too large up front.
            let declared = serve_once(
                format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                    MAX_BODY_BYTES + 1
                ),
                Vec::new(),
            )
            .await;
            assert_eq!(real_get(declared).await.unwrap_err(), FetchError::TooLarge);

            // Streamed without a length.
            let streamed = serve_once(
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_owned(),
                vec![b'a'; MAX_BODY_BYTES + 10],
            )
            .await;
            assert_eq!(real_get(streamed).await.unwrap_err(), FetchError::TooLarge);

            // A gzip bomb: a few kilobytes on the wire, 8 MB when decoded.
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
            encoder.write_all(&vec![0u8; 8 * 1024 * 1024]).unwrap();
            let bomb = encoder.finish().unwrap();
            assert!(
                bomb.len() < 64 * 1024,
                "the fixture must be small on the wire"
            );
            let port = serve_once(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Encoding: gzip\r\n\r\n".to_owned(),
                bomb,
            )
            .await;
            assert_eq!(real_get(port).await.unwrap_err(), FetchError::TooLarge);
        });
    }

    #[test]
    fn the_real_transport_never_follows_a_redirect_and_refuses_plain_http_in_real_builds() {
        block_on(async {
            let port = serve_once("HTTP/1.1 302 Found\r\nConnection: close\r\nLocation: https://elsewhere.example.com/\r\n\r\n".to_owned(), Vec::new()).await;
            let response = real_get(port).await.unwrap();
            assert_eq!(response.status, 302);
            assert_eq!(
                response.location.as_deref(),
                Some("https://elsewhere.example.com/")
            );

            // Without the test-only switch an http target is not fetched at all.
            let port = serve_once(
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_owned(),
                b"x".to_vec(),
            )
            .await;
            let target = url(&format!("http://127.0.0.1:{port}/feed.ics"));
            let strict = ReqwestTransport::default()
                .get(&PinnedRequest {
                    url: &target,
                    ip: ip("127.0.0.1"),
                    if_none_match: None,
                    if_modified_since: None,
                })
                .await;
            assert!(strict.is_err());
        });
    }
}
