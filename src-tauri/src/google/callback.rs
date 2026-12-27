//! One-shot loopback OAuth callback server (`127.0.0.1:0`) and strict HTTP request parser
//! (M9, ADR-0027). Accepts only `GET /callback` with exact matching state, reflects zero input,
//! closes after the first callback that carries the right state (or a 3-minute timeout), and
//! cleans up on cancel or drop. Connections that do not carry the right state (port probes, junk,
//! slow clients) get the error page and are ignored, so a local process cannot end the sign-in by
//! hitting the random port first (SEC-1 S1-A).

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use url::Url;

use super::pkce::constant_time_eq;

pub const CALLBACK_TIMEOUT: Duration = Duration::from_secs(180);
const PER_CONN_READ_TIMEOUT: Duration = Duration::from_secs(5);
pub const MAX_REQUEST_LINE_BYTES: usize = 2_048;
pub const MAX_HEADER_BYTES: usize = 8_192;
const MAX_CODE_LEN: usize = 512;
/// Connections handled at the same time. Further ones are dropped, so probes cannot pile up.
const MAX_CONCURRENT_CONNECTIONS: usize = 8;

const STATIC_HEADERS: &str = concat!(
    "Content-Type: text/html; charset=utf-8\r\n",
    "Cache-Control: no-store\r\n",
    "Referrer-Policy: no-referrer\r\n",
    "X-Content-Type-Options: nosniff\r\n",
    "Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\n",
    "Connection: close\r\n",
);

const SUCCESS_HTML: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<title>Orbit OS</title><style>body{font-family:system-ui,sans-serif;background:#090b10;\
color:#e5e7eb;display:grid;place-items:center;min-height:100vh;margin:0}main{max-width:360px;\
padding:24px;border:1px solid #262b36;border-radius:12px;text-align:center}h1{font-size:18px;\
margin:0 0 8px}p{font-size:14px;color:#9ca3af;margin:0}</style></head><body><main>\
<h1>Google account connected</h1><p>You can close this tab and return to Orbit OS.</p>\
</main></body></html>";

const DENIED_HTML: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<title>Orbit OS</title><style>body{font-family:system-ui,sans-serif;background:#090b10;\
color:#e5e7eb;display:grid;place-items:center;min-height:100vh;margin:0}main{max-width:360px;\
padding:24px;border:1px solid #262b36;border-radius:12px;text-align:center}h1{font-size:18px;\
margin:0 0 8px}p{font-size:14px;color:#9ca3af;margin:0}</style></head><body><main>\
<h1>Sign-in cancelled</h1><p>Access was not granted. You can close this tab and return to Orbit OS.</p>\
</main></body></html>";

const ERROR_HTML: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<title>Orbit OS</title><style>body{font-family:system-ui,sans-serif;background:#090b10;\
color:#e5e7eb;display:grid;place-items:center;min-height:100vh;margin:0}main{max-width:360px;\
padding:24px;border:1px solid #262b36;border-radius:12px;text-align:center}h1{font-size:18px;\
margin:0 0 8px}p{font-size:14px;color:#9ca3af;margin:0}</style></head><body><main>\
<h1>Sign-in could not be completed</h1><p>Return to Orbit OS and try again.</p>\
</main></body></html>";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallbackOutcome {
    Code(String),
    Denied,
    Invalid,
    Timeout,
    Cancelled,
}

fn http_response(status: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status}\r\n{STATIC_HEADERS}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

/// Pure parser for the raw HTTP request bytes arriving at the loopback listener.
/// Strictly requires `GET /callback?... HTTP/1.x` with an exact, single `state` match.
pub fn parse_callback_request(raw: &[u8], expected_state: &str) -> CallbackOutcome {
    classify_request(raw, expected_state).0
}

/// Like `parse_callback_request`, plus whether the request carried exactly the expected state.
/// Only a request with the right state may end the sign-in.
fn classify_request(raw: &[u8], expected_state: &str) -> (CallbackOutcome, bool) {
    const REJECT: (CallbackOutcome, bool) = (CallbackOutcome::Invalid, false);
    if raw.is_empty() || raw.len() > MAX_HEADER_BYTES {
        return REJECT;
    }
    let Some(line_end) = raw.windows(2).position(|w| w == b"\r\n") else {
        return REJECT;
    };
    if line_end == 0 || line_end > MAX_REQUEST_LINE_BYTES {
        return REJECT;
    }
    let Ok(request_line) = std::str::from_utf8(&raw[..line_end]) else {
        return REJECT;
    };
    let mut parts = request_line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return REJECT;
    };
    if method != "GET" || !(version == "HTTP/1.1" || version == "HTTP/1.0") {
        return REJECT;
    }
    if !target.starts_with("/callback?") {
        return REJECT;
    }
    let Ok(parsed) = Url::parse(&format!("http://127.0.0.1{target}")) else {
        return REJECT;
    };
    if parsed.path() != "/callback" {
        return REJECT;
    }
    extract_verified_params(&parsed, expected_state)
}

fn extract_verified_params(parsed: &Url, expected_state: &str) -> (CallbackOutcome, bool) {
    let mut state: Option<String> = None;
    let mut code: Option<String> = None;
    let mut error: Option<String> = None;

    for (k, v) in parsed.query_pairs() {
        let slot = match k.as_ref() {
            "state" => &mut state,
            "code" => &mut code,
            "error" => &mut error,
            _ => continue,
        };
        if slot.replace(v.into_owned()).is_some() {
            return (CallbackOutcome::Invalid, false);
        }
    }
    let Some(received_state) = state else {
        return (CallbackOutcome::Invalid, false);
    };
    if !constant_time_eq(received_state.as_bytes(), expected_state.as_bytes()) {
        return (CallbackOutcome::Invalid, false);
    }
    if let Some(err) = error {
        let outcome = if err == "access_denied" {
            CallbackOutcome::Denied
        } else {
            CallbackOutcome::Invalid
        };
        return (outcome, true);
    }
    let outcome = match code {
        Some(c)
            if !c.is_empty()
                && c.len() <= MAX_CODE_LEN
                && c.bytes().all(|b| b.is_ascii_graphic()) =>
        {
            CallbackOutcome::Code(c)
        }
        _ => CallbackOutcome::Invalid,
    };
    (outcome, true)
}

/// One-shot loopback listener on `127.0.0.1` with an OS-assigned port.
/// Dropping `LoopbackServer` closes the listening socket immediately, including on panic.
pub struct LoopbackServer {
    listener: TcpListener,
    port: u16,
}

impl LoopbackServer {
    pub async fn bind() -> Result<Self, std::io::Error> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        Ok(Self { listener, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Waits for the first callback that carries the expected state and closes the listener right
    /// afterwards, or stops early on timeout or cancellation. Other connections get the error
    /// page and are ignored. Each one runs in its own task with a read timeout.
    pub async fn wait_once(
        self,
        expected_state: String,
        timeout: Duration,
        mut cancel: watch::Receiver<bool>,
    ) -> CallbackOutcome {
        let listener = self.listener;
        let state: Arc<str> = Arc::from(expected_state);
        let in_flight = Arc::new(AtomicUsize::new(0));
        let (done_tx, mut done_rx) = mpsc::channel::<CallbackOutcome>(MAX_CONCURRENT_CONNECTIONS);
        let sleep = tokio::time::sleep(timeout);
        tokio::pin!(sleep);
        let cancelled = wait_cancelled(&mut cancel);
        tokio::pin!(cancelled);

        loop {
            let step = std::future::poll_fn(|cx| {
                if cancelled.as_mut().poll(cx).is_ready() {
                    return Poll::Ready(Step::Done(CallbackOutcome::Cancelled));
                }
                if sleep.as_mut().poll(cx).is_ready() {
                    return Poll::Ready(Step::Done(CallbackOutcome::Timeout));
                }
                if let Poll::Ready(Some(outcome)) = done_rx.poll_recv(cx) {
                    return Poll::Ready(Step::Done(outcome));
                }
                match listener.poll_accept(cx) {
                    Poll::Ready(Ok((stream, _addr))) => Poll::Ready(Step::Connection(stream)),
                    Poll::Ready(Err(_)) => Poll::Ready(Step::Done(CallbackOutcome::Invalid)),
                    Poll::Pending => Poll::Pending,
                }
            })
            .await;
            match step {
                // Returning drops `listener`, which closes the port immediately.
                Step::Done(outcome) => return outcome,
                Step::Connection(stream) => {
                    if in_flight.fetch_add(1, Ordering::AcqRel) >= MAX_CONCURRENT_CONNECTIONS {
                        in_flight.fetch_sub(1, Ordering::AcqRel);
                        continue;
                    }
                    spawn_connection(stream, &state, &in_flight, &done_tx);
                }
            }
        }
    }
}

enum Step {
    Done(CallbackOutcome),
    Connection(TcpStream),
}

fn spawn_connection(
    stream: TcpStream,
    state: &Arc<str>,
    in_flight: &Arc<AtomicUsize>,
    done_tx: &mpsc::Sender<CallbackOutcome>,
) {
    let state = Arc::clone(state);
    let in_flight = Arc::clone(in_flight);
    let done_tx = done_tx.clone();
    tokio::spawn(async move {
        let (outcome, state_matched) = handle_connection(stream, &state).await;
        in_flight.fetch_sub(1, Ordering::AcqRel);
        if state_matched {
            let _ = done_tx.send(outcome).await;
        }
    });
}

async fn wait_cancelled(cancel: &mut watch::Receiver<bool>) {
    if *cancel.borrow() {
        return;
    }
    while cancel.changed().await.is_ok() {
        if *cancel.borrow() {
            return;
        }
    }
}

async fn handle_connection(mut stream: TcpStream, expected_state: &str) -> (CallbackOutcome, bool) {
    let raw = match tokio::time::timeout(PER_CONN_READ_TIMEOUT, read_headers(&mut stream)).await {
        Ok(Ok(bytes)) => bytes,
        _ => {
            let _ = stream
                .write_all(&http_response("400 Bad Request", ERROR_HTML))
                .await;
            let _ = stream.shutdown().await;
            return (CallbackOutcome::Invalid, false);
        }
    };
    let (outcome, state_matched) = classify_request(&raw, expected_state);
    let reply = match &outcome {
        CallbackOutcome::Code(_) => http_response("200 OK", SUCCESS_HTML),
        CallbackOutcome::Denied => http_response("200 OK", DENIED_HTML),
        _ => http_response("400 Bad Request", ERROR_HTML),
    };
    let _ = stream.write_all(&reply).await;
    let _ = stream.shutdown().await;
    (outcome, state_matched)
}

async fn read_headers(stream: &mut TcpStream) -> Result<Vec<u8>, ()> {
    let mut buf = Vec::with_capacity(1_024);
    let mut chunk = [0u8; 512];
    loop {
        let n = stream.read(&mut chunk).await.map_err(|_| ())?;
        if n == 0 {
            break;
        }
        if buf.len().saturating_add(n) > MAX_HEADER_BYTES {
            return Err(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_callback_extracts_code_and_rejects_malformed_or_wrong_state() {
        let state = "state-token-0123456789abcdef";
        let ok = format!(
            "GET /callback?state={state}&code=auth-code-99 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
        );
        assert_eq!(
            parse_callback_request(ok.as_bytes(), state),
            CallbackOutcome::Code("auth-code-99".to_owned())
        );

        let denied = format!("GET /callback?state={state}&error=access_denied HTTP/1.1\r\n\r\n");
        assert_eq!(
            parse_callback_request(denied.as_bytes(), state),
            CallbackOutcome::Denied
        );

        let bad_cases = [
            // Wrong state
            "GET /callback?state=wrong&code=abc HTTP/1.1\r\n\r\n".to_owned(),
            // Denied without valid state (cannot cancel victim's flow)
            "GET /callback?state=wrong&error=access_denied HTTP/1.1\r\n\r\n".to_owned(),
            // Wrong HTTP method
            format!("POST /callback?state={state}&code=abc HTTP/1.1\r\n\r\n"),
            // Wrong path
            format!("GET /other?state={state}&code=abc HTTP/1.1\r\n\r\n"),
            // Duplicate state or code parameters
            format!("GET /callback?state={state}&state={state}&code=abc HTTP/1.1\r\n\r\n"),
            format!("GET /callback?state={state}&code=a&code=b HTTP/1.1\r\n\r\n"),
            // Missing code
            format!("GET /callback?state={state} HTTP/1.1\r\n\r\n"),
            // Oversized request line
            format!(
                "GET /callback?state={state}&code={} HTTP/1.1\r\n\r\n",
                "a".repeat(3_000)
            ),
            // Malformed line
            "GARBAGE".to_owned(),
        ];
        for raw in bad_cases {
            assert_eq!(
                parse_callback_request(raw.as_bytes(), state),
                CallbackOutcome::Invalid,
                "must reject: {raw}"
            );
        }
    }

    #[test]
    fn static_pages_have_no_scripts_or_external_assets() {
        for html in [SUCCESS_HTML, DENIED_HTML, ERROR_HTML] {
            let lower = html.to_ascii_lowercase();
            assert!(!lower.contains("<script"));
            assert!(!lower.contains("http://"));
            assert!(!lower.contains("https://"));
        }
    }

    fn block_on<F: Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(f)
    }

    async fn send(port: u16, request: &str) -> String {
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        client.write_all(request.as_bytes()).await.unwrap();
        let mut resp = String::new();
        client.read_to_string(&mut resp).await.unwrap();
        resp
    }

    #[test]
    fn junk_first_does_not_end_the_flow_and_valid_callback_then_closes_the_port() {
        block_on(async {
            let server = LoopbackServer::bind().await.unwrap();
            let port = server.port();
            let (_tx, rx) = watch::channel(false);
            let task = tokio::spawn(server.wait_once(
                "expected-state-123".to_owned(),
                Duration::from_secs(5),
                rx,
            ));

            // A probe with the wrong state is answered with the error page and ignored.
            let resp = send(
                port,
                "GET /callback?state=<script>xss</script>&code=bad HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            )
            .await;
            assert!(resp.starts_with("HTTP/1.1 400 Bad Request"));
            assert!(!resp.contains("<script>"));
            assert!(!resp.contains("xss"));
            let resp = send(port, "GARBAGE\r\n\r\n").await;
            assert!(resp.starts_with("HTTP/1.1 400 Bad Request"));
            assert!(!task.is_finished());

            // The real callback still succeeds.
            let resp = send(
                port,
                "GET /callback?state=expected-state-123&code=good HTTP/1.1\r\n\r\n",
            )
            .await;
            assert!(resp.starts_with("HTTP/1.1 200 OK"));
            assert_eq!(
                task.await.unwrap(),
                CallbackOutcome::Code("good".to_owned())
            );
            // Listener is closed: a further connection is refused.
            assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
        });
    }

    #[test]
    fn a_matching_state_with_a_google_error_ends_the_flow_as_invalid() {
        block_on(async {
            let server = LoopbackServer::bind().await.unwrap();
            let port = server.port();
            let (_tx, rx) = watch::channel(false);
            let task = tokio::spawn(server.wait_once("s-1".to_owned(), Duration::from_secs(5), rx));
            let resp = send(
                port,
                "GET /callback?state=s-1&error=server_error HTTP/1.1\r\n\r\n",
            )
            .await;
            assert!(resp.starts_with("HTTP/1.1 400 Bad Request"));
            assert_eq!(task.await.unwrap(), CallbackOutcome::Invalid);
        });
    }

    #[test]
    fn an_idle_connection_does_not_block_the_real_callback() {
        block_on(async {
            let server = LoopbackServer::bind().await.unwrap();
            let port = server.port();
            let (_tx, rx) = watch::channel(false);
            let task = tokio::spawn(server.wait_once("s-2".to_owned(), Duration::from_secs(5), rx));

            // Holds a connection open without sending anything (slowloris style).
            let _idle = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let resp = send(port, "GET /callback?state=s-2&code=c HTTP/1.1\r\n\r\n").await;
            assert!(resp.starts_with("HTTP/1.1 200 OK"));
            assert_eq!(task.await.unwrap(), CallbackOutcome::Code("c".to_owned()));
        });
    }

    #[test]
    fn loopback_handles_cancel_and_timeout() {
        block_on(async {
            let server = LoopbackServer::bind().await.unwrap();
            let port = server.port();
            let (tx, rx) = watch::channel(false);
            let task = tokio::spawn(server.wait_once("s".to_owned(), Duration::from_secs(5), rx));
            tx.send(true).unwrap();
            assert_eq!(task.await.unwrap(), CallbackOutcome::Cancelled);
            assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());

            let server2 = LoopbackServer::bind().await.unwrap();
            let (_tx2, rx2) = watch::channel(false);
            let outcome = server2
                .wait_once("s".to_owned(), Duration::from_millis(30), rx2)
                .await;
            assert_eq!(outcome, CallbackOutcome::Timeout);
        });
    }

    #[test]
    fn oversized_client_is_rejected_and_the_flow_runs_until_timeout() {
        block_on(async {
            let server = LoopbackServer::bind().await.unwrap();
            let port = server.port();
            let (_tx, rx) = watch::channel(false);
            let task =
                tokio::spawn(server.wait_once("s".to_owned(), Duration::from_millis(400), rx));

            let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let huge = vec![b'A'; MAX_HEADER_BYTES + 256];
            let _ = client.write_all(&huge).await;
            assert_eq!(task.await.unwrap(), CallbackOutcome::Timeout);
        });
    }
}
