//! Integration & security tests against a real local mock Google server (`127.0.0.1:0`),
//! including sentinel log-leak verification and wire-output secret checks.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

use super::state::{GoogleAccountState, GoogleErrorKind};
use super::token::{refresh_token_key, GoogleClientConfig};
use super::{GoogleDataSnapshot, GoogleEventSink, GoogleService, GoogleStatusSnapshot};
use crate::platform::{Host, Opener, PlatformError};
use crate::secrets::test_support::InMemorySecretStore;
use crate::secrets::{SecretStore, SecretValue};
use crate::store::Db;

const FAKE_CLIENT_ID: &str = "fake-test-client-id.apps.googleusercontent.com";
const FAKE_CLIENT_SECRET: &str = "FAKE_SENTINEL_CLIENT_SECRET_DO_NOT_LEAK_991";
const SENTINEL_AUTH_CODE: &str = "SENTINEL_AUTH_CODE_7721";
const SENTINEL_ACCESS_TOKEN: &str = "ya29.SENTINEL_ACCESS_TOKEN_8832";
const SENTINEL_ACCESS_TOKEN_2: &str = "ya29.SENTINEL_ACCESS_TOKEN_REFRESHED_8833";
const SENTINEL_REFRESH_TOKEN: &str = "1//SENTINEL_REFRESH_TOKEN_9944";
const SENTINEL_EVENT_TITLE: &str = "SENTINEL_CONFIDENTIAL_BOARD_MEETING_5512";
const SENTINEL_TASK_TITLE: &str = "SENTINEL_PRIVATE_SALARY_REVIEW_6613";

#[derive(Default)]
pub(super) struct RecordingOpener {
    opened: Mutex<Vec<String>>,
    fail: Mutex<bool>,
}

impl RecordingOpener {
    pub(super) fn last_url(&self) -> Option<String> {
        self.opened.lock().unwrap().last().cloned()
    }
}

impl Opener for RecordingOpener {
    fn open_folder(&self, _: &Path) -> Result<(), PlatformError> {
        Ok(())
    }
    fn reveal(&self, _: &Path) -> Result<(), PlatformError> {
        Ok(())
    }
    fn open_https_url(&self, url: &str) -> Result<(), PlatformError> {
        if *self.fail.lock().unwrap() {
            return Err(PlatformError::Refused);
        }
        self.opened.lock().unwrap().push(url.to_owned());
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct RecordingSink {
    statuses: Mutex<Vec<GoogleStatusSnapshot>>,
    datas: Mutex<Vec<GoogleDataSnapshot>>,
    planet_pings: AtomicUsize,
}

impl GoogleEventSink for RecordingSink {
    fn status_changed(&self, status: GoogleStatusSnapshot) {
        self.statuses.lock().unwrap().push(status);
    }
    fn data_changed(&self, data: GoogleDataSnapshot) {
        self.datas.lock().unwrap().push(data);
    }
    fn planets_changed(&self) {
        self.planet_pings.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MockMode {
    Normal,
    ExpireOnceThenRefresh,
    InvalidGrantOnRefresh,
    RateLimit429,
    OfflineError,
}

struct MockGoogleServer {
    origin: String,
    mode: Arc<Mutex<MockMode>>,
    token_calls: Arc<AtomicUsize>,
    revoke_calls: Arc<AtomicUsize>,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for MockGoogleServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

impl MockGoogleServer {
    async fn start(initial: MockMode) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let mode = Arc::new(Mutex::new(initial));
        let token_calls = Arc::new(AtomicUsize::new(0));
        let revoke_calls = Arc::new(AtomicUsize::new(0));
        let api_401_emitted = Arc::new(AtomicUsize::new(0));

        let m = Arc::clone(&mode);
        let tc = Arc::clone(&token_calls);
        let rc = Arc::clone(&revoke_calls);
        let e401 = Arc::clone(&api_401_emitted);

        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let m = Arc::clone(&m);
                let tc = Arc::clone(&tc);
                let rc = Arc::clone(&rc);
                let e401 = Arc::clone(&e401);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8_192];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                    let current = *m.lock().unwrap();
                    let (status, headers, body) = respond(path, &req, current, &tc, &rc, &e401);
                    let reply = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(reply.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        Self {
            origin: format!("http://127.0.0.1:{port}"),
            mode,
            token_calls,
            revoke_calls,
            handle,
        }
    }

    fn set_mode(&self, next: MockMode) {
        *self.mode.lock().unwrap() = next;
    }

    fn endpoints(&self) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("oauth2.googleapis.com".to_owned(), self.origin.clone()),
            ("www.googleapis.com".to_owned(), self.origin.clone()),
        ])
    }
}

fn respond(
    path: &str,
    req: &str,
    mode: MockMode,
    token_calls: &AtomicUsize,
    revoke_calls: &AtomicUsize,
    api_401_emitted: &AtomicUsize,
) -> (&'static str, &'static str, String) {
    if path.starts_with("/revoke") {
        revoke_calls.fetch_add(1, Ordering::SeqCst);
        return ("200 OK", "", "{}".to_owned());
    }
    if path.starts_with("/token") {
        let n = token_calls.fetch_add(1, Ordering::SeqCst);
        if mode == MockMode::InvalidGrantOnRefresh && req.contains("grant_type=refresh_token") {
            return (
                "400 Bad Request",
                "",
                r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#.to_owned(),
            );
        }
        let access = if n == 0 {
            SENTINEL_ACCESS_TOKEN
        } else {
            SENTINEL_ACCESS_TOKEN_2
        };
        return (
            "200 OK",
            "",
            format!(
                r#"{{"access_token":"{access}","expires_in":3600,"refresh_token":"{SENTINEL_REFRESH_TOKEN}","token_type":"Bearer"}}"#
            ),
        );
    }
    if mode == MockMode::RateLimit429 {
        return (
            "429 Too Many Requests",
            "Retry-After: 45\r\n",
            r#"{"error":"rateLimitExceeded"}"#.to_owned(),
        );
    }
    if mode == MockMode::OfflineError {
        return (
            "503 Service Unavailable",
            "",
            r#"{"error":"unavailable"}"#.to_owned(),
        );
    }
    if mode == MockMode::ExpireOnceThenRefresh
        && api_401_emitted.fetch_add(1, Ordering::SeqCst) == 0
    {
        return (
            "401 Unauthorized",
            "",
            r#"{"error":"invalid_token"}"#.to_owned(),
        );
    }
    if path.starts_with("/calendar/v3/users/me/calendarList") {
        return (
            "200 OK",
            "ETag: \"cal-etag-1\"\r\n",
            r##"{"items":[{"id":"primary","summary":"Work Calendar","backgroundColor":"#3b82f6","primary":true},{"id":"team@example.com","summary":"Team","backgroundColor":"#10b981","primary":false}]}"##.to_owned(),
        );
    }
    if path.starts_with("/calendar/v3/calendars/") {
        return (
            "200 OK",
            "",
            format!(
                r#"{{"items":[{{"id":"ev1","status":"confirmed","summary":"{SENTINEL_EVENT_TITLE}","hangoutLink":"https://meet.google.com/abc-defg-hij","start":{{"dateTime":"2026-12-22T15:00:00Z"}},"end":{{"dateTime":"2026-12-22T15:30:00Z"}}}}]}}"#
            ),
        );
    }
    if path.starts_with("/tasks/v1/users/@me/lists") {
        return (
            "200 OK",
            "",
            r#"{"items":[{"id":"list-1","title":"My Tasks"}]}"#.to_owned(),
        );
    }
    if path.starts_with("/tasks/v1/lists/") {
        return (
            "200 OK",
            "",
            format!(
                r#"{{"items":[{{"id":"task-1","title":"{SENTINEL_TASK_TITLE}","status":"needsAction","due":"2026-12-23T00:00:00.000Z","notes":"Prepare numbers"}}]}}"#
            ),
        );
    }
    ("404 Not Found", "", "{}".to_owned())
}

pub(super) fn test_config() -> Option<GoogleClientConfig> {
    Some(GoogleClientConfig {
        client_id: FAKE_CLIENT_ID.to_owned(),
        client_secret: SecretValue::new(FAKE_CLIENT_SECRET.to_owned()),
    })
}

pub(super) async fn send_loopback_callback(auth_url: &str, code: &str) {
    let parsed = Url::parse(auth_url).unwrap();
    let params: BTreeMap<_, _> = parsed.query_pairs().into_owned().collect();
    let redirect = Url::parse(params.get("redirect_uri").unwrap()).unwrap();
    let state = params.get("state").unwrap();
    let port = redirect.port().unwrap();

    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let req = format!(
        "GET /callback?state={state}&code={code} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp).await;
    assert!(resp.starts_with("HTTP/1.1 200 OK"));
}

/// Upper bound for every "wait until X" in this module. Tests poll a condition and return as soon as it
/// holds, so the bound only matters when something is really broken; it is generous so that a starved CPU
/// (a busy CI box, a pinned core) can never turn a slow scheduler into a failure.
const EVENTUALLY: Duration = Duration::from_secs(30);

/// Polls `cond` until it holds. Never decides anything from a fixed sleep.
pub(super) async fn eventually<F: FnMut() -> bool>(what: &str, mut cond: F) {
    let start = std::time::Instant::now();
    while !cond() {
        assert!(start.elapsed() < EVENTUALLY, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

pub(super) async fn wait_for_state(svc: &GoogleService, target: GoogleAccountState) {
    eventually(&format!("state {target:?}"), || {
        svc.status().state == target
    })
    .await;
}

pub(super) fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

#[test]
fn full_connect_refresh_disconnect_and_wire_safety() {
    block_on(async {
        let mock = MockGoogleServer::start(MockMode::Normal).await;
        let opener = Arc::new(RecordingOpener::default());
        let host = Arc::new(Host {
            opener: opener.clone(),
            ..Host::default()
        });
        let secrets = Arc::new(InMemorySecretStore::default());
        let sink = Arc::new(RecordingSink::default());
        let db = Db::open_in_memory().unwrap();
        let svc = GoogleService::test_instance(
            db,
            test_config(),
            secrets.clone(),
            host,
            mock.endpoints(),
            sink.clone(),
        );

        assert_eq!(svc.status().state, GoogleAccountState::Disconnected);
        let started = svc.connect_start().await.unwrap();
        assert_eq!(started.state, GoogleAccountState::Connecting);

        let auth_url = opener.last_url().expect("browser opened");
        send_loopback_callback(&auth_url, SENTINEL_AUTH_CODE).await;
        wait_for_state(&svc, GoogleAccountState::Connected).await;
        eventually("first event data", || !svc.data().events.is_empty()).await;

        // Refresh token lives in keychain.
        assert_eq!(
            secrets.get(&refresh_token_key()).unwrap().unwrap().expose(),
            SENTINEL_REFRESH_TOKEN
        );

        let status = svc.status();
        let data = svc.data();
        assert_eq!(status.calendars.len(), 2);
        assert_eq!(data.events.len(), 1);
        assert_eq!(data.tasks.len(), 1);
        assert!(data.events[0].joinable);

        // Page-facing command outputs NEVER contain tokens, secrets, codes, or raw URLs.
        let status_json = serde_json::to_string(&status).unwrap();
        let data_json = serde_json::to_string(&data).unwrap();
        for wire in [&status_json, &data_json] {
            for forbidden in [
                SENTINEL_REFRESH_TOKEN,
                SENTINEL_ACCESS_TOKEN,
                SENTINEL_AUTH_CODE,
                FAKE_CLIENT_SECRET,
                "https://",
            ] {
                assert!(!wire.contains(forbidden), "wire leaked {forbidden}: {wire}");
            }
        }

        // Disconnect revokes, deletes keychain entry, and purges memory + SQLite cache.
        let after = svc.disconnect().await;
        assert_eq!(after.state, GoogleAccountState::Disconnected);
        assert!(mock.revoke_calls.load(Ordering::SeqCst) >= 1);
        assert!(secrets.get(&refresh_token_key()).unwrap().is_none());
        assert!(svc.data().events.is_empty());
        assert!(svc.data().tasks.is_empty());
        assert!(svc.calendar_planets().is_empty());
        assert!(svc.task_planets().is_empty());
        let db_rows: i64 = svc
            .db
            .transaction(|c| {
                Ok(c.query_row(
                    "SELECT count(*) FROM provider_cache WHERE provider_id IN ('calendar', 'tasks')",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(db_rows, 0);

        // Idempotent offline disconnect succeeds cleanly.
        let again = svc.disconnect().await;
        assert_eq!(again.state, GoogleAccountState::Disconnected);
    });
}

/// Connects a service against the mock server and waits for the first data.
async fn connected_service(
    secrets: Arc<InMemorySecretStore>,
) -> (Arc<GoogleService>, MockGoogleServer) {
    let mock = MockGoogleServer::start(MockMode::Normal).await;
    let opener = Arc::new(RecordingOpener::default());
    let host = Arc::new(Host {
        opener: opener.clone(),
        ..Host::default()
    });
    let svc = GoogleService::test_instance(
        Db::open_in_memory().unwrap(),
        test_config(),
        secrets,
        host,
        mock.endpoints(),
        Arc::new(RecordingSink::default()),
    );
    svc.connect_start().await.unwrap();
    let auth_url = opener.last_url().expect("browser opened");
    send_loopback_callback(&auth_url, SENTINEL_AUTH_CODE).await;
    wait_for_state(&svc, GoogleAccountState::Connected).await;
    eventually("first event data", || !svc.data().events.is_empty()).await;
    (svc, mock)
}

#[test]
fn connect_refuses_before_the_browser_opens_when_no_secure_storage_exists() {
    block_on(async {
        let mock = MockGoogleServer::start(MockMode::Normal).await;
        let secrets = Arc::new(InMemorySecretStore::default());
        secrets.set_unavailable(true);
        let opener = Arc::new(RecordingOpener::default());
        let host = Arc::new(Host {
            opener: opener.clone(),
            ..Host::default()
        });
        let svc = GoogleService::test_instance(
            Db::open_in_memory().unwrap(),
            test_config(),
            secrets.clone(),
            host,
            mock.endpoints(),
            Arc::new(RecordingSink::default()),
        );
        assert_eq!(
            svc.connect_start().await.err(),
            Some(GoogleErrorKind::KeychainUnavailable)
        );
        assert!(opener.last_url().is_none(), "the browser must not open");
        assert_eq!(svc.status().state, GoogleAccountState::Disconnected);
    });
}

#[test]
fn disconnect_retries_a_failed_keychain_delete_once() {
    block_on(async {
        let secrets = Arc::new(InMemorySecretStore::default());
        let (svc, _mock) = connected_service(secrets.clone()).await;
        secrets.fail_next_deletes(1);
        let after = svc.disconnect().await;
        assert_eq!(after.state, GoogleAccountState::Disconnected);
        assert!(secrets.get(&refresh_token_key()).unwrap().is_none());
    });
}

#[test]
fn disconnect_never_reports_success_while_the_keychain_delete_fails() {
    block_on(async {
        let secrets = Arc::new(InMemorySecretStore::default());
        let (svc, _mock) = connected_service(secrets.clone()).await;
        secrets.fail_next_deletes(2);
        let after = svc.disconnect().await;
        assert_eq!(after.state, GoogleAccountState::Error);
        assert_eq!(after.error, Some(GoogleErrorKind::KeychainCleanupFailed));
        // The token is still stored, so the account is not pretending to be clean ...
        assert!(secrets.get(&refresh_token_key()).unwrap().is_some());
        // ... but every cached item and in-memory list is purged regardless.
        assert!(svc.data().events.is_empty());
        assert!(svc.data().tasks.is_empty());
        assert!(svc.calendar_planets().is_empty());
        assert!(svc.task_planets().is_empty());
        // A later Disconnect finishes the cleanup.
        let again = svc.disconnect().await;
        assert_eq!(again.state, GoogleAccountState::Disconnected);
        assert!(secrets.get(&refresh_token_key()).unwrap().is_none());
    });
}

#[test]
fn handles_401_refresh_retry_429_offline_stale_and_invalid_grant() {
    block_on(async {
        let mock = MockGoogleServer::start(MockMode::ExpireOnceThenRefresh).await;
        let secrets = Arc::new(InMemorySecretStore::default());
        secrets
            .set(
                &refresh_token_key(),
                SecretValue::new(SENTINEL_REFRESH_TOKEN.to_owned()),
            )
            .unwrap();
        let svc = GoogleService::test_instance(
            Db::open_in_memory().unwrap(),
            test_config(),
            secrets.clone(),
            Arc::new(Host::default()),
            mock.endpoints(),
            Arc::new(RecordingSink::default()),
        );
        assert_eq!(svc.status().state, GoogleAccountState::Connected);

        // 401 -> transparent refresh -> retry succeeds.
        let st = svc.refresh_now(true).await;
        assert_eq!(st.state, GoogleAccountState::Connected);
        assert_eq!(st.error, None);
        assert_eq!(svc.data().events.len(), 1);
        assert!(mock.token_calls.load(Ordering::SeqCst) >= 2);

        // 429 with Retry-After keeps cached events and marks stale.
        mock.set_mode(MockMode::RateLimit429);
        let st429 = svc.refresh_now(true).await;
        assert_eq!(st429.state, GoogleAccountState::Connected);
        assert_eq!(st429.error, Some(GoogleErrorKind::RateLimited));
        assert!(st429.stale);
        assert_eq!(svc.data().events.len(), 1);

        // Offline 503 keeps cached data stale.
        mock.set_mode(MockMode::OfflineError);
        let st_off = svc.refresh_now(true).await;
        assert_eq!(st_off.error, Some(GoogleErrorKind::Server));
        assert!(st_off.stale);
        assert_eq!(svc.data().events.len(), 1);

        // Revoked refresh token -> invalid_grant clears keychain and transitions to ReauthNeeded.
        mock.set_mode(MockMode::InvalidGrantOnRefresh);
        svc.tokens.invalidate_access_token().await;
        let st_reauth = svc.refresh_now(true).await;
        assert_eq!(st_reauth.state, GoogleAccountState::ReauthNeeded);
        assert_eq!(st_reauth.error, Some(GoogleErrorKind::InvalidGrant));
        assert!(secrets.get(&refresh_token_key()).unwrap().is_none());
    });
}

#[test]
fn concurrent_start_cancels_previous_listener_cleanly() {
    block_on(async {
        let mock = MockGoogleServer::start(MockMode::Normal).await;
        let opener = Arc::new(RecordingOpener::default());
        let host = Arc::new(Host {
            opener: opener.clone(),
            ..Host::default()
        });
        let svc = GoogleService::test_instance(
            Db::open_in_memory().unwrap(),
            test_config(),
            Arc::new(InMemorySecretStore::default()),
            host,
            mock.endpoints(),
            Arc::new(RecordingSink::default()),
        );

        svc.connect_start().await.unwrap();
        let first_url = opener.last_url().unwrap();
        let first_port = Url::parse(
            Url::parse(&first_url)
                .unwrap()
                .query_pairs()
                .find(|(k, _)| k == "redirect_uri")
                .unwrap()
                .1
                .as_ref(),
        )
        .unwrap()
        .port()
        .unwrap();

        // Second start cancels the first listener.
        svc.connect_start().await.unwrap();
        // The cancelled listener closes when its task next runs; wait for that instead of guessing a delay.
        let start = std::time::Instant::now();
        while tokio::net::TcpStream::connect(("127.0.0.1", first_port))
            .await
            .is_ok()
        {
            assert!(
                start.elapsed() < EVENTUALLY,
                "the first listener never closed"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        // Cancel closes the second listener too.
        let after = svc.connect_cancel();
        assert_eq!(after.state, GoogleAccountState::Disconnected);
    });
}

struct SharedLogBuffer(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for SharedLogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn sentinel_tokens_codes_secrets_and_titles_never_appear_in_logs() {
    let buffer = Arc::new(Mutex::new(Vec::<u8>::new()));
    let make_writer = {
        let buf = Arc::clone(&buffer);
        move || SharedLogBuffer(Arc::clone(&buf))
    };
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(make_writer)
        .finish();

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    tracing::subscriber::with_default(subscriber, || {
        rt.block_on(async {
            let mock = MockGoogleServer::start(MockMode::Normal).await;
            let opener = Arc::new(RecordingOpener::default());
            let host = Arc::new(Host {
                opener: opener.clone(),
                ..Host::default()
            });
            let svc = GoogleService::test_instance(
                Db::open_in_memory().unwrap(),
                test_config(),
                Arc::new(InMemorySecretStore::default()),
                host,
                mock.endpoints(),
                Arc::new(RecordingSink::default()),
            );
            svc.connect_start().await.unwrap();
            let auth_url = opener.last_url().unwrap();
            send_loopback_callback(&auth_url, SENTINEL_AUTH_CODE).await;
            wait_for_state(&svc, GoogleAccountState::Connected).await;
            let _ = svc.refresh_now(true).await;
            mock.set_mode(MockMode::OfflineError);
            let _ = svc.refresh_now(true).await;
            let _ = svc.disconnect().await;
        });
    });

    let logs = String::from_utf8_lossy(&buffer.lock().unwrap()).into_owned();
    for sentinel in [
        FAKE_CLIENT_SECRET,
        SENTINEL_AUTH_CODE,
        SENTINEL_ACCESS_TOKEN,
        SENTINEL_ACCESS_TOKEN_2,
        SENTINEL_REFRESH_TOKEN,
        SENTINEL_EVENT_TITLE,
        SENTINEL_TASK_TITLE,
    ] {
        assert!(
            !logs.contains(sentinel),
            "log leaked sentinel {sentinel}: {logs}"
        );
    }
}

#[test]
fn single_flight_refresh_coalesces_concurrent_token_refreshes() {
    block_on(async {
        let mock = MockGoogleServer::start(MockMode::Normal).await;
        let secrets = Arc::new(InMemorySecretStore::default());
        secrets
            .set(
                &refresh_token_key(),
                SecretValue::new(SENTINEL_REFRESH_TOKEN.to_owned()),
            )
            .unwrap();
        let svc = GoogleService::test_instance(
            Db::open_in_memory().unwrap(),
            test_config(),
            secrets,
            Arc::new(Host::default()),
            mock.endpoints(),
            Arc::new(RecordingSink::default()),
        );
        let svc_a = Arc::clone(&svc);
        let svc_b = Arc::clone(&svc);
        let t1 = tokio::spawn(async move { svc_a.refresh_now(true).await });
        let t2 = tokio::spawn(async move { svc_b.refresh_now(true).await });
        let a = t1.await.unwrap();
        let b = t2.await.unwrap();
        assert_eq!(a.state, GoogleAccountState::Connected);
        assert_eq!(b.state, GoogleAccountState::Connected);
        assert_eq!(mock.token_calls.load(Ordering::SeqCst), 1);
    });
}

#[test]
fn concurrent_401s_cost_one_token_refresh() {
    block_on(async {
        let secrets = Arc::new(InMemorySecretStore::default());
        let (svc, mock) = connected_service(secrets).await;
        let rejected = svc.tokens.access_token(&svc.ctx, false).await.unwrap();
        // The mock hands out the same access token on every refresh, so count refresh calls.
        let before = mock.token_calls.load(Ordering::SeqCst);
        let mut tasks = Vec::new();
        for _ in 0..4 {
            let svc = Arc::clone(&svc);
            let rejected = rejected.clone();
            tasks.push(tokio::spawn(async move {
                svc.tokens
                    .access_token_replacing(&svc.ctx, &rejected)
                    .await
                    .is_ok()
            }));
        }
        for task in tasks {
            assert!(task.await.unwrap());
        }
        assert_eq!(mock.token_calls.load(Ordering::SeqCst) - before, 1);
    });
}

#[test]
fn oversized_http_response_above_2mib_is_rejected() {
    block_on(async {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut req = [0u8; 512];
                let _ = stream.read(&mut req).await;
                let big = vec![b'x'; crate::providers::ctx::MAX_HTTP_BODY_BYTES + 1024];
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    big.len()
                );
                let _ = stream.write_all(hdr.as_bytes()).await;
                let _ = stream.write_all(&big).await;
            }
        });
        let ctx =
            crate::providers::ctx::Ctx::new(super::google_permissions(), Arc::new(Host::default()))
                .unwrap()
                .with_test_endpoints(BTreeMap::from([(
                    "www.googleapis.com".to_owned(),
                    format!("http://127.0.0.1:{port}"),
                )]));
        let res = ctx
            .http_send(crate::providers::ctx::HttpRequest {
                method: crate::providers::ctx::HttpMethod::Get,
                url: "https://www.googleapis.com/calendar/v3/users/me/calendarList",
                bearer: None,
                if_none_match: None,
                form: None,
                json: None,
            })
            .await;
        assert!(matches!(
            res,
            Err(crate::providers::ProviderError::InvalidData(_))
        ));
        server.abort();
    });
}

#[test]
fn dropping_loopback_server_on_panic_closes_port() {
    block_on(async {
        let server = super::callback::LoopbackServer::bind().await.unwrap();
        let port = server.port();
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _held = server;
            panic!("simulated panic while holding listener");
        }));
        assert!(panicked.is_err());
        assert!(tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_err());
    });
}

/// What a wake does to account data (M10c-1b): a refresh when the data is older than its normal
/// interval, nothing when it is fresh, and the clock is injected so that the test does not sleep.
#[test]
fn waking_refreshes_stale_account_data_once_and_leaves_fresh_data_alone() {
    block_on(async {
        let (svc, mock) = connected_service(Arc::new(InMemorySecretStore::default())).await;
        let updated = |svc: &GoogleService| svc.status().last_updated_ms;
        let fresh_at = updated(&svc).expect("the first refresh stored a time") as i64;
        let interval = super::state::REFRESH_INTERVAL_MS as i64;

        // A short nap: the data is 5 minutes old, the interval is 15. Nothing happens.
        let calls_before = mock.token_calls.load(Ordering::SeqCst);
        assert!(!svc.refresh_after_wake_at(fresh_at + 5 * 60 * 1_000).await);
        assert_eq!(updated(&svc), Some(fresh_at as f64));

        // A night: the data is 8 hours old. One refresh, and the time moves on.
        tokio::time::sleep(Duration::from_millis(5)).await;
        assert!(
            svc.refresh_after_wake_at(fresh_at + 8 * 60 * 60 * 1_000)
                .await
        );
        assert!(updated(&svc).expect("still stored") as i64 > fresh_at);
        assert!(mock.token_calls.load(Ordering::SeqCst) >= calls_before);

        // Exactly one interval counts as stale, one millisecond less does not.
        let after = updated(&svc).expect("stored") as i64;
        assert!(svc.is_refresh_due_at(after + interval));
        assert!(!svc.is_refresh_due_at(after + interval - 1));
    });
}

#[test]
fn waking_does_not_refresh_an_account_that_is_not_connected() {
    block_on(async {
        let svc = GoogleService::test_instance(
            Db::open_in_memory().unwrap(),
            test_config(),
            Arc::new(InMemorySecretStore::default()),
            Arc::new(Host::default()),
            MockGoogleServer::start(MockMode::Normal).await.endpoints(),
            Arc::new(RecordingSink::default()),
        );
        assert!(!svc.refresh_after_wake_at(i64::MAX / 2).await);
    });
}

const OTHER_CLIENT_ID: &str = "other-test-client-id.apps.googleusercontent.com";

#[test]
fn a_token_from_another_client_asks_for_a_reconnect_without_a_network_call() {
    block_on(async {
        let secrets = Arc::new(InMemorySecretStore::default());
        let (svc, mock) = connected_service(secrets.clone()).await;
        assert_eq!(svc.status().state, GoogleAccountState::Connected);
        let calls_before = mock.token_calls.load(Ordering::SeqCst);

        // The user saves a different client while a token from the first one is stored.
        let valid_id = "123456789012-abcdefabcdefabcdefabcdefabcdef.apps.googleusercontent.com";
        let status = svc.save_client(valid_id, "fake-secret-0001").await.unwrap();
        assert_eq!(status.state, GoogleAccountState::ReauthNeeded);
        assert_eq!(status.error, Some(GoogleErrorKind::InvalidGrant));
        assert_eq!(mock.token_calls.load(Ordering::SeqCst), calls_before);
        assert_eq!(svc.client_info().client_id.as_deref(), Some(valid_id));

        // Saving the same client again keeps whatever state a reconnect gives.
        let again = svc.save_client(valid_id, "fake-secret-0002").await.unwrap();
        assert_eq!(again.state, GoogleAccountState::ReauthNeeded);
    });
}

#[test]
fn removing_the_client_disconnects_and_forgets_it() {
    block_on(async {
        let secrets = Arc::new(InMemorySecretStore::default());
        let (svc, _mock) = connected_service(secrets.clone()).await;
        let valid_id = "123456789012-abcdefabcdefabcdefabcdefabcdef.apps.googleusercontent.com";
        svc.save_client(valid_id, "fake-secret-0001").await.unwrap();
        let status = svc.remove_client().await.unwrap();
        assert!(secrets.get(&refresh_token_key()).unwrap().is_none());
        assert!(secrets
            .get(&crate::secrets::google_client_secret_key())
            .unwrap()
            .is_none());
        assert_ne!(svc.client_info().source, super::config::ClientSource::Saved);
        assert_ne!(status.state, GoogleAccountState::Connected);
        assert!(svc.data().events.is_empty());
    });
}

#[test]
fn invalid_client_shapes_are_refused_before_anything_is_stored() {
    block_on(async {
        let secrets = Arc::new(InMemorySecretStore::default());
        let (svc, _mock) = connected_service(secrets.clone()).await;
        assert!(svc.save_client("bad id", "fake-secret-0001").await.is_err());
        assert!(svc.save_client(OTHER_CLIENT_ID, "x").await.is_err());
        assert!(secrets
            .get(&crate::secrets::google_client_secret_key())
            .unwrap()
            .is_none());
    });
}

#[test]
fn connect_attempts_are_rate_limited() {
    block_on(async {
        let mock = MockGoogleServer::start(MockMode::Normal).await;
        let host = Arc::new(Host {
            opener: Arc::new(RecordingOpener::default()),
            ..Host::default()
        });
        let svc = GoogleService::test_instance(
            Db::open_in_memory().unwrap(),
            test_config(),
            Arc::new(InMemorySecretStore::default()),
            host,
            mock.endpoints(),
            Arc::new(RecordingSink::default()),
        );
        for _ in 0..super::state::AttemptLimiter::MAX {
            svc.connect_start().await.unwrap();
        }
        assert_eq!(
            svc.connect_start().await.err(),
            Some(GoogleErrorKind::RateLimited)
        );
        svc.connect_cancel();
    });
}

#[test]
fn unconfigured_service_does_not_touch_secret_store() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingStore(AtomicUsize);
    impl crate::secrets::SecretStore for CountingStore {
        fn get(
            &self,
            _: &crate::secrets::SecretKey,
        ) -> Result<Option<crate::secrets::SecretValue>, crate::secrets::SecretError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        }
        fn set(
            &self,
            _: &crate::secrets::SecretKey,
            _: crate::secrets::SecretValue,
        ) -> Result<(), crate::secrets::SecretError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn delete(&self, _: &crate::secrets::SecretKey) -> Result<(), crate::secrets::SecretError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    let store = Arc::new(CountingStore(AtomicUsize::new(0)));
    let svc = GoogleService::new_resolved(
        Db::open_in_memory().unwrap(),
        store.clone(),
        Arc::new(Host::default()),
        Arc::new(RecordingSink::default()),
    );
    // In release builds `new_resolved` has no client; in debug builds `.env.local` may exist,
    // so also test `GoogleService::test_instance` with `config = None` directly.
    if svc.status().state == GoogleAccountState::NotConfigured {
        assert_eq!(store.0.load(Ordering::SeqCst), 0);
    }

    let direct_store = Arc::new(CountingStore(AtomicUsize::new(0)));
    let direct = GoogleService::test_instance(
        Db::open_in_memory().unwrap(),
        None,
        direct_store.clone(),
        Arc::new(Host::default()),
        BTreeMap::new(),
        Arc::new(RecordingSink::default()),
    );
    assert_eq!(direct.status().state, GoogleAccountState::NotConfigured);
    assert_eq!(direct_store.0.load(Ordering::SeqCst), 0);
}
