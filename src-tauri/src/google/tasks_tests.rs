//! Google Tasks reading and writing against a fake local Tasks server (`127.0.0.1:0`), reached through the
//! test-only endpoint table of `Ctx`. No real network is used (UI-7b, ADR-0037).

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

use super::pkce::{known_scopes, GOOGLE_SCOPES, GOOGLE_SCOPES_EDIT};
use super::state::GoogleAccountState;
use super::tasks_write::{TaskOpError, WRITES_PER_MINUTE};
use super::tests::{
    block_on, eventually, send_loopback_callback, test_config, wait_for_state, RecordingOpener,
    RecordingSink,
};
use super::token::refresh_token_key;
use super::{save_setting, GoogleService, SETTING_SCOPES, SETTING_TASK_EDITING};
use crate::platform::Host;
use crate::secrets::test_support::InMemorySecretStore;
use crate::secrets::{SecretStore, SecretValue};
use crate::store::Db;

const TASK_JSON: &str =
    r#"{"id":"T1","title":"Pay rent","status":"needsAction","due":"2026-12-24T00:00:00.000Z"}"#;

#[test]
fn reading_lists_and_tasks_works_with_the_read_only_sign_in() {
    block_on(async {
        let (svc, fake) = service(Mode::ReadOnly).await;
        fake.reply(
            200,
            r#"{"items":[{"id":"L1","title":"My tasks"},{"id":"bad id!","title":"x"},{"id":"L2"}]}"#,
        );
        let lists = svc.task_lists().await.unwrap();
        assert_eq!(
            lists
                .iter()
                .map(|l| (l.id.as_str(), l.title.as_str()))
                .collect::<Vec<_>>(),
            [("L1", "My tasks"), ("L2", "Tasks")]
        );

        fake.reply(
            200,
            r#"{"items":[
                {"id":"T1","title":"Pay rent","status":"needsAction","due":"2026-12-24T00:00:00.000Z","notes":"line\u0007 one"},
                {"id":"T2","title":"Done thing","status":"completed"},
                {"id":"T3","title":"Gone","deleted":true},
                {"id":"../x","title":"Bad id"}]}"#,
        );
        let rows = svc.tasks_in_list("L1", true).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].due.as_deref(), Some("2026-12-24"));
        assert_eq!(rows[0].notes.as_deref(), Some("line one"));
        assert!(!rows[0].done && rows[1].done);

        let seen = fake.requests();
        assert_eq!(seen[0].method, "GET");
        assert!(seen[0].path.starts_with("/tasks/v1/users/@me/lists"));
        assert_eq!(seen[1].method, "GET");
        assert!(seen[1].path.starts_with("/tasks/v1/lists/L1/tasks?"));
        assert!(seen[1].path.contains("showCompleted=true"));
        assert!(seen.iter().all(|r| r.had_bearer));
    });
}

#[test]
fn every_write_uses_the_pinned_method_path_and_body() {
    block_on(async {
        let (svc, fake) = service(Mode::Editing).await;
        fake.reply(200, TASK_JSON);
        let created = svc
            .task_create(
                "L1",
                "  Pay rent\u{7} ",
                Some("2026-12-24"),
                Some("Landlord"),
            )
            .await
            .unwrap();
        assert_eq!(
            (created.id.as_str(), created.list_id.as_str()),
            ("T1", "L1")
        );

        fake.reply(200, TASK_JSON);
        svc.task_update("L1", "T1", "Pay the rent", None)
            .await
            .unwrap();
        fake.reply(200, TASK_JSON);
        svc.task_set_done("L1", "T1", true).await.unwrap();
        fake.reply(200, TASK_JSON);
        svc.task_set_done("L1", "T1", false).await.unwrap();
        fake.reply(204, "");
        svc.task_delete("L1", "T1").await.unwrap();

        let seen = fake.requests();
        let shape: Vec<(&str, &str)> = seen
            .iter()
            .map(|r| (r.method.as_str(), r.path.as_str()))
            .collect();
        assert_eq!(
            shape,
            [
                ("POST", "/tasks/v1/lists/L1/tasks"),
                ("PATCH", "/tasks/v1/lists/L1/tasks/T1"),
                ("PATCH", "/tasks/v1/lists/L1/tasks/T1"),
                ("PATCH", "/tasks/v1/lists/L1/tasks/T1"),
                ("DELETE", "/tasks/v1/lists/L1/tasks/T1"),
            ]
        );
        let body = |n: usize| -> serde_json::Value { serde_json::from_str(&seen[n].body).unwrap() };
        // A day goes out as midnight UTC; control characters are stripped; the title is trimmed.
        assert_eq!(body(0)["title"], "Pay rent");
        assert_eq!(body(0)["due"], "2026-12-24T00:00:00.000Z");
        assert_eq!(body(0)["notes"], "Landlord");
        // Clearing the day sends null.
        assert_eq!(body(1)["title"], "Pay the rent");
        assert!(body(1)["due"].is_null());
        assert_eq!(body(2)["status"], "completed");
        assert_eq!(body(3)["status"], "needsAction");
        assert!(body(3)["completed"].is_null());
        assert!(seen[4].body.is_empty());
    });
}

#[test]
fn a_401_refreshes_the_token_once_and_retries() {
    block_on(async {
        let (svc, fake) = service(Mode::Editing).await;
        fake.reply(401, r#"{"error":{"code":401}}"#);
        fake.reply(200, TASK_JSON);
        svc.task_set_done("L1", "T1", true).await.unwrap();
        assert_eq!(
            fake.token_calls(),
            2,
            "one token for the first try, one refresh"
        );
        assert_eq!(fake.requests().len(), 2);

        // A second 401 after the refresh asks the user to sign in again.
        fake.reply(401, "{}");
        fake.reply(401, "{}");
        assert_eq!(
            svc.task_set_done("L1", "T1", true).await.unwrap_err(),
            TaskOpError::NeedsReconnect
        );
    });
}

#[test]
fn a_403_for_scope_stops_writing_and_updates_the_status() {
    block_on(async {
        let (svc, fake) = service(Mode::Editing).await;
        assert!(svc.status().task_editing && svc.status().tasks_write_granted);
        fake.reply(
            403,
            r#"{"error":{"errors":[{"reason":"insufficientPermissions"}]}}"#,
        );
        assert_eq!(
            svc.task_create("L1", "x", None, None).await.unwrap_err(),
            TaskOpError::NeedsScope
        );
        let status = svc.status();
        assert!(!status.task_editing && !status.tasks_write_granted);
        // The next write is refused without a request.
        let before = fake.requests().len();
        assert_eq!(
            svc.task_create("L1", "x", None, None).await.unwrap_err(),
            TaskOpError::EditingOff
        );
        assert_eq!(fake.requests().len(), before);
    });
}

#[test]
fn a_missing_task_is_not_found() {
    block_on(async {
        let (svc, fake) = service(Mode::Editing).await;
        for status in [404, 410] {
            fake.reply(status, "{}");
            assert_eq!(
                svc.task_delete("L1", "T1").await.unwrap_err(),
                TaskOpError::NotFound
            );
        }
    });
}

#[test]
fn a_429_and_a_5xx_pause_further_calls_without_requests() {
    block_on(async {
        let (svc, fake) = service(Mode::Editing).await;
        fake.reply_with_retry_after(429, "{}", 120);
        assert_eq!(
            svc.task_set_done("L1", "T1", true).await.unwrap_err(),
            TaskOpError::RateLimited
        );
        let sent = fake.requests().len();
        // Reads and writes both wait for the pause to end.
        assert_eq!(
            svc.task_lists().await.unwrap_err(),
            TaskOpError::RateLimited
        );
        assert_eq!(
            svc.task_set_done("L1", "T1", true).await.unwrap_err(),
            TaskOpError::RateLimited
        );
        assert_eq!(fake.requests().len(), sent);

        let (svc, fake) = service(Mode::Editing).await;
        fake.reply(503, "{}");
        assert_eq!(
            svc.task_delete("L1", "T1").await.unwrap_err(),
            TaskOpError::Server
        );
        let sent = fake.requests().len();
        assert_eq!(
            svc.task_delete("L1", "T1").await.unwrap_err(),
            TaskOpError::RateLimited
        );
        assert_eq!(fake.requests().len(), sent);
    });
}

#[test]
fn ids_titles_notes_and_days_that_are_not_valid_never_reach_the_network() {
    block_on(async {
        let (svc, fake) = service(Mode::Editing).await;
        let long_id = "a".repeat(129);
        for id in [
            "",
            "../x",
            "a/b",
            "a b",
            "%2e%2e",
            "a?b=1",
            "a#b",
            "é",
            long_id.as_str(),
        ] {
            assert_eq!(
                svc.task_delete(id, "T1").await.unwrap_err(),
                TaskOpError::Invalid,
                "list id {id:?}"
            );
            assert_eq!(
                svc.task_delete("L1", id).await.unwrap_err(),
                TaskOpError::Invalid,
                "task id {id:?}"
            );
            assert_eq!(
                svc.tasks_in_list(id, false).await.unwrap_err(),
                TaskOpError::Invalid
            );
        }
        let too_long = "x".repeat(1025);
        assert_eq!(
            svc.task_create("L1", &too_long, None, None)
                .await
                .unwrap_err(),
            TaskOpError::Invalid
        );
        assert_eq!(
            svc.task_create("L1", "  \u{7} ", None, None)
                .await
                .unwrap_err(),
            TaskOpError::Invalid
        );
        let long_notes = "n".repeat(8193);
        assert_eq!(
            svc.task_create("L1", "ok", None, Some(&long_notes))
                .await
                .unwrap_err(),
            TaskOpError::Invalid
        );
        for day in ["2026-02-30", "tomorrow", "2026-12-24T10:00:00Z", "26-1-1"] {
            assert_eq!(
                svc.task_create("L1", "ok", Some(day), None)
                    .await
                    .unwrap_err(),
                TaskOpError::Invalid,
                "{day}"
            );
        }
        // The longest allowed title goes through.
        fake.reply(200, TASK_JSON);
        svc.task_create("L1", &"x".repeat(1024), None, None)
            .await
            .unwrap();
        assert_eq!(fake.requests().len(), 1, "only the valid call was sent");
    });
}

#[test]
fn the_thirty_first_write_in_a_minute_is_refused_without_a_request() {
    block_on(async {
        let (svc, fake) = service(Mode::Editing).await;
        for _ in 0..WRITES_PER_MINUTE {
            fake.reply(200, TASK_JSON);
            svc.task_set_done("L1", "T1", true).await.unwrap();
        }
        assert_eq!(
            svc.task_set_done("L1", "T1", true).await.unwrap_err(),
            TaskOpError::RateLimited
        );
        assert_eq!(fake.requests().len(), WRITES_PER_MINUTE);
    });
}

#[test]
fn writes_need_the_toggle_and_the_scope_but_reads_do_not() {
    block_on(async {
        // Signed in read-only: every write is refused before a request.
        let (svc, fake) = service(Mode::ReadOnly).await;
        assert!(!svc.status().task_editing && !svc.status().tasks_write_granted);
        assert_eq!(
            svc.task_create("L1", "x", None, None).await.unwrap_err(),
            TaskOpError::EditingOff
        );
        assert_eq!(fake.requests().len(), 0);

        // The scope is granted but the user switched editing off: refused too.
        let (svc, fake) = service(Mode::GrantedButOff).await;
        assert!(svc.status().tasks_write_granted && !svc.status().task_editing);
        assert_eq!(
            svc.task_delete("L1", "T1").await.unwrap_err(),
            TaskOpError::EditingOff
        );
        assert_eq!(fake.requests().len(), 0);

        // Not signed in at all.
        let svc = disconnected_service();
        assert_eq!(
            svc.task_lists().await.unwrap_err(),
            TaskOpError::NotConnected
        );
    });
}

#[test]
fn turning_editing_on_asks_for_the_tasks_scope_and_trusts_what_google_grants() {
    block_on(async {
        let (svc, fake, opener) = service_with_opener(Mode::ReadOnly).await;
        fake.grant_scope(GOOGLE_SCOPES_EDIT);
        svc.set_task_editing(true).await.unwrap();
        let auth_url = opener.last_url().expect("consent page opened");
        let params: BTreeMap<_, _> = Url::parse(&auth_url)
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect();
        assert_eq!(params["scope"], GOOGLE_SCOPES_EDIT);
        assert_eq!(params["include_granted_scopes"], "true");
        send_loopback_callback(&auth_url, "code-1").await;
        wait_for_state(&svc, GoogleAccountState::Connected).await;
        eventually("scope stored", || svc.status().tasks_write_granted).await;
        assert!(svc.status().task_editing);
        assert_eq!(
            stored(&svc, SETTING_SCOPES).as_deref(),
            Some(known_scopes(GOOGLE_SCOPES_EDIT).as_str())
        );

        // Turning it off stops writes at once and keeps the sign-in.
        svc.set_task_editing(false).await.unwrap();
        assert!(!svc.status().task_editing && svc.status().tasks_write_granted);
        assert_eq!(svc.status().state, GoogleAccountState::Connected);
        assert_eq!(stored(&svc, SETTING_TASK_EDITING), None);
        assert_eq!(
            svc.task_create("L1", "x", None, None).await.unwrap_err(),
            TaskOpError::EditingOff
        );
        // Turning it on again needs no second consent: the scope is already granted.
        svc.set_task_editing(true).await.unwrap();
        assert!(svc.status().task_editing);
    });
}

#[test]
fn a_consent_with_the_tasks_scope_unticked_leaves_the_app_read_only() {
    block_on(async {
        let (svc, fake, opener) = service_with_opener(Mode::ReadOnly).await;
        // The user unticks the Tasks box: Google answers with the read-only scopes only.
        fake.grant_scope(GOOGLE_SCOPES);
        svc.set_task_editing(true).await.unwrap();
        let auth_url = opener.last_url().unwrap();
        send_loopback_callback(&auth_url, "code-2").await;
        wait_for_state(&svc, GoogleAccountState::Connected).await;
        eventually("callback finished", || fake.token_calls() >= 1).await;
        let status = svc.status();
        assert!(!status.tasks_write_granted && !status.task_editing);
        assert_eq!(
            svc.task_set_done("L1", "T1", true).await.unwrap_err(),
            TaskOpError::EditingOff
        );
    });
}

#[test]
fn disconnecting_forgets_the_granted_scopes() {
    block_on(async {
        let (svc, _fake) = service(Mode::Editing).await;
        svc.disconnect().await;
        let status = svc.status();
        assert!(!status.tasks_write_granted && !status.task_editing);
        assert_eq!(stored(&svc, SETTING_SCOPES), None);
        assert_eq!(stored(&svc, SETTING_TASK_EDITING), None);
    });
}

fn stored(svc: &GoogleService, key: &str) -> Option<String> {
    svc.db
        .transaction(|c| crate::store::connections::get_setting(c, key))
        .unwrap()
}

#[derive(Clone, Copy)]
enum Mode {
    ReadOnly,
    Editing,
    GrantedButOff,
}

async fn service(mode: Mode) -> (Arc<GoogleService>, FakeTasks) {
    let (svc, fake, _opener) = service_with_opener(mode).await;
    (svc, fake)
}

async fn service_with_opener(mode: Mode) -> (Arc<GoogleService>, FakeTasks, Arc<RecordingOpener>) {
    let fake = FakeTasks::start().await;
    let db = Db::open_in_memory().unwrap();
    let scopes = match mode {
        Mode::ReadOnly => GOOGLE_SCOPES,
        Mode::Editing | Mode::GrantedButOff => GOOGLE_SCOPES_EDIT,
    };
    save_setting(&db, SETTING_SCOPES, Some(known_scopes(scopes)));
    if matches!(mode, Mode::Editing) {
        save_setting(&db, SETTING_TASK_EDITING, Some("1".to_owned()));
    }
    let secrets = Arc::new(InMemorySecretStore::default());
    secrets
        .set(
            &refresh_token_key(),
            SecretValue::new("1//FAKE_REFRESH".to_owned()),
        )
        .unwrap();
    let opener = Arc::new(RecordingOpener::default());
    let host = Arc::new(Host {
        opener: opener.clone(),
        ..Host::default()
    });
    let svc = GoogleService::test_instance(
        db,
        test_config(),
        secrets,
        host,
        fake.endpoints(),
        Arc::new(RecordingSink::default()),
    );
    assert_eq!(svc.status().state, GoogleAccountState::Connected);
    (svc, fake, opener)
}

fn disconnected_service() -> Arc<GoogleService> {
    GoogleService::test_instance(
        Db::open_in_memory().unwrap(),
        test_config(),
        Arc::new(InMemorySecretStore::default()),
        Arc::new(Host::default()),
        BTreeMap::new(),
        Arc::new(RecordingSink::default()),
    )
}

/// A recorded request of the fake server. Tokens are never kept, only whether a bearer was sent.
#[derive(Clone, Debug)]
struct Seen {
    method: String,
    path: String,
    body: String,
    had_bearer: bool,
}

struct Scripted {
    status: u16,
    body: String,
    retry_after: Option<u64>,
}

#[derive(Clone)]
struct FakeTasks {
    origin: String,
    requests: Arc<Mutex<Vec<Seen>>>,
    script: Arc<Mutex<VecDeque<Scripted>>>,
    token_calls: Arc<AtomicUsize>,
    scope: Arc<Mutex<String>>,
}

impl FakeTasks {
    async fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let fake = Self {
            origin,
            requests: Arc::default(),
            script: Arc::default(),
            token_calls: Arc::default(),
            scope: Arc::new(Mutex::new(GOOGLE_SCOPES_EDIT.to_owned())),
        };
        let shared = fake.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let shared = shared.clone();
                tokio::spawn(async move { shared.serve(stream).await });
            }
        });
        fake
    }

    fn endpoints(&self) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("oauth2.googleapis.com".to_owned(), self.origin.clone()),
            ("www.googleapis.com".to_owned(), self.origin.clone()),
        ])
    }

    fn reply(&self, status: u16, body: &str) {
        self.script.lock().unwrap().push_back(Scripted {
            status,
            body: body.to_owned(),
            retry_after: None,
        });
    }

    fn reply_with_retry_after(&self, status: u16, body: &str, secs: u64) {
        self.script.lock().unwrap().push_back(Scripted {
            status,
            body: body.to_owned(),
            retry_after: Some(secs),
        });
    }

    fn grant_scope(&self, scope: &str) {
        *self.scope.lock().unwrap() = scope.to_owned();
    }

    fn token_calls(&self) -> usize {
        self.token_calls.load(Ordering::SeqCst)
    }

    /// Requests that reached the Tasks API (token and calendar calls are left out).
    fn requests(&self) -> Vec<Seen> {
        self.requests.lock().unwrap().clone()
    }

    async fn serve(&self, mut stream: tokio::net::TcpStream) {
        let Some((head, body)) = read_request(&mut stream).await else {
            return;
        };
        let mut lines = head.lines();
        let mut first = lines.next().unwrap_or("").split_whitespace();
        let method = first.next().unwrap_or("").to_owned();
        let path = first.next().unwrap_or("/").to_owned();
        let had_bearer = head
            .lines()
            .any(|l| l.to_ascii_lowercase().starts_with("authorization: bearer "));
        let (status, extra, payload) = if path.starts_with("/token") {
            let n = self.token_calls.fetch_add(1, Ordering::SeqCst);
            let scope = self.scope.lock().unwrap().clone();
            (
                200,
                String::new(),
                format!(
                    r#"{{"access_token":"ya29.FAKE_{n}","expires_in":3600,"refresh_token":"1//FAKE_REFRESH","token_type":"Bearer","scope":"{scope}"}}"#
                ),
            )
        } else if path.starts_with("/calendar/") {
            (200, String::new(), r#"{"items":[]}"#.to_owned())
        } else {
            self.requests.lock().unwrap().push(Seen {
                method,
                path: path.clone(),
                body,
                had_bearer,
            });
            match self.script.lock().unwrap().pop_front() {
                Some(s) => (
                    s.status,
                    s.retry_after
                        .map(|n| format!("Retry-After: {n}\r\n"))
                        .unwrap_or_default(),
                    s.body,
                ),
                None => (200, String::new(), r#"{"items":[]}"#.to_owned()),
            }
        };
        let reply = format!(
            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        );
        let _ = stream.write_all(reply.as_bytes()).await;
        let _ = stream.shutdown().await;
    }
}

/// Reads one HTTP request: the head, then the body as far as `Content-Length` says.
async fn read_request(stream: &mut tokio::net::TcpStream) -> Option<(String, String)> {
    let mut data: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        data.extend_from_slice(&chunk[..n]);
        if let Some(end) = find_head_end(&data) {
            let head = String::from_utf8_lossy(&data[..end]).into_owned();
            let want = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            while data.len() < end + 4 + want {
                let n = stream.read(&mut chunk).await.ok()?;
                if n == 0 {
                    break;
                }
                data.extend_from_slice(&chunk[..n]);
            }
            let body = String::from_utf8_lossy(&data[(end + 4).min(data.len())..]).into_owned();
            return Some((head, body));
        }
    }
}

fn find_head_end(data: &[u8]) -> Option<usize> {
    data.windows(4).position(|w| w == b"\r\n\r\n")
}
