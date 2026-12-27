//! Tests of the feeds service with a scripted resolver and transport: no socket is opened and nothing is
//! fetched from the network.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex as StdMutex;

use async_trait::async_trait;
use time::{Duration, OffsetDateTime};

use super::*;
use crate::feeds::net::{PinnedRequest, RawResponse, Resolver, Transport};
use crate::google::NoopGoogleEvents;
use crate::platform::Host;
use crate::secrets::test_support::InMemorySecretStore;

const SECRET_PATH: &str = "SENTINEL_FEED_SECRET_PATH_4471";
const FEED_URL: &str = "https://calendar.example.com/ical/SENTINEL_FEED_SECRET_PATH_4471/basic.ics";
const SENTINEL_TITLE: &str = "SENTINEL_FEED_EVENT_TITLE_2290";

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

struct FixedResolver(Vec<IpAddr>);

#[async_trait]
impl Resolver for FixedResolver {
    async fn resolve(&self, _: &str, _: u16) -> Result<Vec<IpAddr>, FetchError> {
        Ok(self.0.clone())
    }
}

#[derive(Default)]
struct Script {
    responses: StdMutex<Vec<Result<RawResponse, FetchError>>>,
    calls: AtomicUsize,
}

#[async_trait]
impl Transport for Script {
    async fn get(&self, _: &PinnedRequest<'_>) -> Result<RawResponse, FetchError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut responses = self.responses.lock().unwrap();
        if responses.is_empty() {
            Err(FetchError::Network)
        } else {
            responses.remove(0)
        }
    }
}

struct Harness {
    service: Arc<FeedsService>,
    google: Arc<GoogleService>,
    secrets: Arc<InMemorySecretStore>,
    script: Arc<Script>,
    db: Db,
}

fn harness_with(resolved: Vec<IpAddr>) -> Harness {
    let db = Db::open_in_memory().unwrap();
    let secrets = Arc::new(InMemorySecretStore::default());
    let google = GoogleService::test_instance(
        db.clone(),
        None,
        secrets.clone(),
        Arc::new(Host::default()),
        BTreeMap::new(),
        Arc::new(NoopGoogleEvents),
    );
    let script = Arc::new(Script::default());
    let fetcher = Arc::new(Fetcher::new(
        Arc::new(FixedResolver(resolved)),
        script.clone(),
    ));
    let service = FeedsService::new(db.clone(), secrets.clone(), fetcher, google.clone());
    Harness {
        service,
        google,
        secrets,
        script,
        db,
    }
}

fn harness() -> Harness {
    harness_with(vec!["93.184.216.34".parse().unwrap()])
}

fn ics_tomorrow(title: &str) -> RawResponse {
    let day = OffsetDateTime::now_utc() + Duration::days(1);
    let stamp = format!(
        "{:04}{:02}{:02}T100000Z",
        day.year(),
        u8::from(day.month()),
        day.day()
    );
    let body = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:e1@example.com\r\nSUMMARY:{title}\r\nDTSTART:{stamp}\r\nDTEND:{stamp}\r\nLOCATION:https://meet.google.com/abc-defg-hij\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    RawResponse {
        status: 200,
        etag: Some("\"v1\"".to_owned()),
        body: body.into_bytes(),
        ..RawResponse::default()
    }
}

fn queue(h: &Harness, responses: Vec<Result<RawResponse, FetchError>>) {
    *h.script.responses.lock().unwrap() = responses;
}

fn titles(h: &Harness) -> Vec<String> {
    h.google
        .data()
        .events
        .into_iter()
        .map(|e| e.title)
        .collect()
}

#[test]
fn an_added_feed_keeps_its_url_in_the_credential_store_only() {
    block_on(async {
        let h = harness();
        queue(&h, vec![Ok(ics_tomorrow(SENTINEL_TITLE))]);
        let info = h.service.add("  Work  calendar ", FEED_URL).await.unwrap();
        assert_eq!(info.name, "Work calendar");
        assert_eq!(info.masked_url, "calendar.example.com/••••");
        assert!(!info.masked_url.contains(SECRET_PATH));
        assert_eq!(info.last_error, None);
        assert_eq!(info.event_count, 1);

        let stored = h.secrets.get(&ics_feed_key(&info.id)).unwrap().unwrap();
        assert_eq!(stored.expose(), FEED_URL);
        // Nothing of the URL is in any feed table.
        let leaked: i64 = h
            .db
            .transaction(|c| {
                Ok(c.query_row(
                    "SELECT (SELECT COUNT(*) FROM calendar_feeds WHERE name || ifnull(last_error,'') || ifnull(etag,'') LIKE '%SENTINEL_FEED_SECRET%')
                          + (SELECT COUNT(*) FROM feed_cache WHERE json LIKE '%SENTINEL_FEED_SECRET%')
                          + (SELECT COUNT(*) FROM connection_settings WHERE value LIKE '%SENTINEL_FEED_SECRET%')",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(leaked, 0);
        assert_eq!(titles(&h), [SENTINEL_TITLE]);
    });
}

#[test]
fn refusals_leave_no_row_and_no_secret() {
    block_on(async {
        let h = harness();
        for (url, kind) in [
            ("http://calendar.example.com/a.ics", FeedErrorKind::NotHttps),
            (
                "https://u:p@calendar.example.com/a.ics",
                FeedErrorKind::CredentialsInUrl,
            ),
            ("https://127.0.0.1/a.ics", FeedErrorKind::NotPublic),
            (
                "https://calendar.example.com:8443/a.ics",
                FeedErrorKind::UnsupportedPort,
            ),
            ("not a url", FeedErrorKind::InvalidUrl),
        ] {
            assert_eq!(h.service.add("Work", url).await.unwrap_err(), kind, "{url}");
        }
        assert_eq!(
            h.service.add("   ", FEED_URL).await.unwrap_err(),
            FeedErrorKind::InvalidName
        );
        assert!(h.service.list().is_empty());
        assert!(h.secrets.list_keys().unwrap().is_empty());
        assert_eq!(h.script.calls.load(Ordering::SeqCst), 0);
    });
}

#[test]
fn webcal_is_accepted_as_https() {
    block_on(async {
        let h = harness();
        queue(&h, vec![Ok(ics_tomorrow("x"))]);
        let info = h
            .service
            .add("Outlook", "webcal://outlook.example.com/owa/calendar/x.ics")
            .await
            .unwrap();
        let stored = h.secrets.get(&ics_feed_key(&info.id)).unwrap().unwrap();
        assert!(stored.expose().starts_with("https://outlook.example.com/"));
    });
}

#[test]
fn without_secure_storage_nothing_is_saved_and_nothing_falls_back_to_plain_text() {
    block_on(async {
        let h = harness();
        h.secrets.set_unavailable(true);
        let err = h.service.add("Work", FEED_URL).await.unwrap_err();
        assert_eq!(err, FeedErrorKind::NoSecureStorage);
        assert!(h.service.list().is_empty());
        assert_eq!(h.script.calls.load(Ordering::SeqCst), 0);
    });
}

#[test]
fn the_sixth_feed_is_refused() {
    block_on(async {
        let h = harness();
        for n in 0..MAX_FEEDS {
            queue(&h, vec![Ok(ics_tomorrow("x"))]);
            h.service
                .add(
                    &format!("Feed {n}"),
                    &format!("https://calendar.example.com/{n}.ics"),
                )
                .await
                .unwrap();
        }
        assert_eq!(
            h.service
                .add("Sixth", "https://calendar.example.com/6.ics")
                .await
                .unwrap_err(),
            FeedErrorKind::LimitReached
        );
        assert_eq!(h.service.list().len(), MAX_FEEDS);
    });
}

#[test]
fn adding_is_rate_limited_to_five_attempts_a_minute() {
    block_on(async {
        let h = harness();
        for n in 0..AttemptLimiter::MAX {
            queue(&h, vec![Ok(ics_tomorrow("x"))]);
            let info = h
                .service
                .add("Feed", &format!("https://calendar.example.com/{n}.ics"))
                .await
                .unwrap();
            h.service.remove(&info.id).unwrap();
        }
        assert_eq!(
            h.service
                .add("Feed", "https://calendar.example.com/more.ics")
                .await
                .unwrap_err(),
            FeedErrorKind::RateLimited
        );
        assert!(h.service.list().is_empty());
    });
}

#[test]
fn a_private_resolution_is_refused_and_shows_nothing() {
    block_on(async {
        let h = harness_with(vec!["10.0.0.5".parse().unwrap()]);
        queue(&h, vec![Ok(ics_tomorrow(SENTINEL_TITLE))]);
        let info = h.service.add("Work", FEED_URL).await.unwrap();
        assert_eq!(info.last_error, Some(FeedErrorKind::NotPublic));
        assert_eq!(
            h.script.calls.load(Ordering::SeqCst),
            0,
            "no request is made"
        );
        assert!(titles(&h).is_empty());
    });
}

#[test]
fn a_failed_refresh_keeps_the_last_events_and_backs_off_then_recovers() {
    block_on(async {
        let h = harness();
        queue(&h, vec![Ok(ics_tomorrow(SENTINEL_TITLE))]);
        let info = h.service.add("Work", FEED_URL).await.unwrap();

        queue(&h, vec![Err(FetchError::Timeout)]);
        let failed = h.service.retry(&info.id).await.unwrap();
        assert_eq!(failed.last_error, Some(FeedErrorKind::Timeout));
        assert_eq!(titles(&h), [SENTINEL_TITLE], "the last good events stay");
        assert!(
            !h.service.is_refresh_due_at(now_ms() + 60_000),
            "backed off"
        );
        assert!(h.service.is_refresh_due_at(now_ms() + BACKOFF_CAP_MS + 1));

        // Retry honours the back-off: no request, a closed "wait" answer.
        let calls = h.script.calls.load(Ordering::SeqCst);
        assert_eq!(
            h.service.retry(&info.id).await.err(),
            Some(FeedErrorKind::RateLimited)
        );
        assert_eq!(h.script.calls.load(Ordering::SeqCst), calls);

        // A wake forgets the back-off, and the next refresh heals the feed.
        queue(&h, vec![Ok(ics_tomorrow("Fresh title"))]);
        h.service.refresh_after_wake().await;
        let healed = h
            .service
            .list()
            .into_iter()
            .find(|f| f.id == info.id)
            .unwrap();
        assert_eq!(healed.last_error, None);
        assert_eq!(titles(&h), ["Fresh title"]);
    });
}

#[test]
fn not_modified_keeps_the_events_and_a_non_calendar_is_an_error() {
    block_on(async {
        let h = harness();
        queue(&h, vec![Ok(ics_tomorrow(SENTINEL_TITLE))]);
        let info = h.service.add("Work", FEED_URL).await.unwrap();
        queue(
            &h,
            vec![Ok(RawResponse {
                status: 304,
                ..RawResponse::default()
            })],
        );
        let same = h.service.retry(&info.id).await.unwrap();
        assert_eq!(same.last_error, None);
        assert_eq!(titles(&h), [SENTINEL_TITLE]);

        queue(
            &h,
            vec![Ok(RawResponse {
                status: 200,
                body: b"<html>login</html>".to_vec(),
                ..RawResponse::default()
            })],
        );
        let bad = h.service.retry(&info.id).await.unwrap();
        assert_eq!(bad.last_error, Some(FeedErrorKind::NotCalendar));
        assert_eq!(titles(&h), [SENTINEL_TITLE]);
    });
}

#[test]
fn a_disabled_feed_is_not_fetched_and_no_feeds_means_no_work() {
    block_on(async {
        let h = harness();
        assert!(
            !h.service.is_refresh_due_at(i64::MAX),
            "no feeds: never due"
        );
        h.service.refresh_after_wake().await;
        assert_eq!(h.script.calls.load(Ordering::SeqCst), 0);

        queue(&h, vec![Ok(ics_tomorrow(SENTINEL_TITLE))]);
        let info = h.service.add("Work", FEED_URL).await.unwrap();
        let calls = h.script.calls.load(Ordering::SeqCst);
        h.service.set_enabled(&info.id, false).await.unwrap();
        assert!(titles(&h).is_empty(), "a disabled feed shows nothing");
        assert!(!h.service.is_refresh_due_at(i64::MAX));
        h.service.refresh_due().await;
        assert_eq!(h.script.calls.load(Ordering::SeqCst), calls);

        queue(&h, vec![Ok(ics_tomorrow(SENTINEL_TITLE))]);
        h.service.set_enabled(&info.id, true).await.unwrap();
        assert_eq!(titles(&h), [SENTINEL_TITLE]);
    });
}

#[test]
fn due_feeds_refresh_after_the_interval_and_a_wake_clears_the_back_off() {
    block_on(async {
        let h = harness();
        queue(&h, vec![Ok(ics_tomorrow("a"))]);
        let info = h.service.add("Work", FEED_URL).await.unwrap();
        assert!(!h
            .service
            .is_refresh_due_at(now_ms() + REFRESH_INTERVAL_MS - 5_000));
        assert!(h
            .service
            .is_refresh_due_at(now_ms() + REFRESH_INTERVAL_MS + 5_000));

        queue(&h, vec![Err(FetchError::Network)]);
        h.service.retry(&info.id).await.unwrap();
        assert!(!h.service.is_refresh_due_at(now_ms() + 60_000));
        queue(&h, vec![Ok(ics_tomorrow("b"))]);
        h.service.refresh_after_wake().await;
        assert_eq!(titles(&h), ["b"]);
    });
}

#[test]
fn rename_remove_and_remove_all_clean_up_every_trace() {
    block_on(async {
        let h = harness();
        queue(&h, vec![Ok(ics_tomorrow(SENTINEL_TITLE))]);
        let a = h
            .service
            .add("A", "https://calendar.example.com/a.ics")
            .await
            .unwrap();
        queue(&h, vec![Ok(ics_tomorrow("other"))]);
        let b = h
            .service
            .add("B", "https://calendar.example.com/b.ics")
            .await
            .unwrap();
        h.service.rename(&a.id, "Team").unwrap();
        assert_eq!(h.service.list()[0].name, "Team");
        assert_eq!(
            h.service.rename(&a.id, "  "),
            Err(FeedErrorKind::InvalidName)
        );

        h.service.remove(&a.id).unwrap();
        assert!(h.secrets.get(&ics_feed_key(&a.id)).unwrap().is_none());
        assert_eq!(h.service.list().len(), 1);
        assert_eq!(titles(&h), ["other"]);

        assert_eq!(h.service.remove_all(), 0);
        assert!(h.secrets.get(&ics_feed_key(&b.id)).unwrap().is_none());
        assert!(h.service.list().is_empty());
        assert!(titles(&h).is_empty());
        assert!(!h.service.is_refresh_due_at(i64::MAX));
    });
}

#[test]
fn a_feed_whose_secret_cannot_be_deleted_is_kept() {
    block_on(async {
        let h = harness();
        queue(&h, vec![Ok(ics_tomorrow("x"))]);
        let info = h.service.add("A", FEED_URL).await.unwrap();
        h.secrets.fail_next_deletes(1);
        assert_eq!(
            h.service.remove(&info.id),
            Err(FeedErrorKind::NoSecureStorage)
        );
        assert_eq!(
            h.service.list().len(),
            1,
            "the row stays so the address is not orphaned"
        );
        h.service.remove(&info.id).unwrap();
        assert!(h.service.list().is_empty());
    });
}

#[test]
fn cached_events_survive_a_restart_without_a_network_call() {
    block_on(async {
        let h = harness();
        queue(&h, vec![Ok(ics_tomorrow(SENTINEL_TITLE))]);
        h.service.add("Work", FEED_URL).await.unwrap();
        let calls = h.script.calls.load(Ordering::SeqCst);

        let google = GoogleService::test_instance(
            h.db.clone(),
            None,
            h.secrets.clone(),
            Arc::new(Host::default()),
            BTreeMap::new(),
            Arc::new(NoopGoogleEvents),
        );
        let fetcher = Arc::new(Fetcher::new(
            Arc::new(FixedResolver(vec![])),
            h.script.clone(),
        ));
        let again = FeedsService::new(h.db.clone(), h.secrets.clone(), fetcher, google.clone());
        let shown: Vec<String> = google.data().events.into_iter().map(|e| e.title).collect();
        assert_eq!(shown, [SENTINEL_TITLE]);
        assert_eq!(h.script.calls.load(Ordering::SeqCst), calls);
        assert!(
            !again.is_refresh_due_at(now_ms() + 60_000),
            "a fresh feed waits for its interval"
        );
    });
}
