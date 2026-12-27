//! Service tests on the fake transport. Short timings stand in for the product values; no real network.

use std::sync::Arc;
use std::time::Duration;

use super::client::tests::{ok, status, track, FakeTransport, SYNCED};
use super::client::{RawResponse, TransportError};
use super::*;

const FAST: Config = Config {
    debounce: Duration::from_millis(20),
    cache_capacity: 50,
    negative_ttl: Duration::from_millis(60),
    max_per_minute: 10,
    backoff_base: Duration::from_millis(80),
    backoff_max: Duration::from_millis(200),
};

type Script = Vec<Result<RawResponse, TransportError>>;

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn service(script: Script, config: Config) -> (Arc<LyricsService>, Arc<FakeTransport>) {
    let fake = Arc::new(FakeTransport::new(script));
    let service = Arc::new(LyricsService::new(
        Arc::clone(&fake) as Arc<dyn LyricsTransport>,
        config,
    ));
    service.set_enabled(true);
    (service, fake)
}

fn other(title: &str) -> Track {
    Track {
        title: title.to_owned(),
        ..track()
    }
}

#[test]
fn safe_mode_keeps_the_service_off_whatever_the_setting_says() {
    let (service, fake) = service(vec![ok(SYNCED)], FAST);
    service.lock_off();
    service.set_enabled(true);
    assert!(!service.is_enabled());
    assert_eq!(
        runtime().block_on(service.lyrics_for(track())),
        LyricsOutcome::Disabled
    );
    assert_eq!(fake.calls(), 0);
}

#[test]
fn disabled_makes_no_calls_at_all() {
    let fake = Arc::new(FakeTransport::new(vec![ok(SYNCED)]));
    let service = LyricsService::new(Arc::clone(&fake) as Arc<dyn LyricsTransport>, FAST);
    assert_eq!(
        runtime().block_on(service.lyrics_for(track())),
        LyricsOutcome::Disabled
    );
    assert_eq!(fake.calls(), 0);
}

#[test]
fn a_second_ask_for_the_same_track_is_served_from_memory() {
    let (service, fake) = service(vec![ok(SYNCED)], FAST);
    let rt = runtime();
    assert!(matches!(
        rt.block_on(service.lyrics_for(track())),
        LyricsOutcome::Synced(_)
    ));
    assert!(matches!(
        rt.block_on(service.lyrics_for(track())),
        LyricsOutcome::Synced(_)
    ));
    assert_eq!(fake.calls(), 1);
}

#[test]
fn not_found_is_remembered_for_a_while_and_then_asked_again() {
    let (service, fake) = service(
        vec![status(404), status(404), status(404), status(404)],
        FAST,
    );
    let rt = runtime();
    assert_eq!(
        rt.block_on(service.lyrics_for(track())),
        LyricsOutcome::NotFound
    );
    let calls = fake.calls();
    assert_eq!(
        rt.block_on(service.lyrics_for(track())),
        LyricsOutcome::NotFound
    );
    assert_eq!(fake.calls(), calls, "the miss is remembered");
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(
        rt.block_on(service.lyrics_for(track())),
        LyricsOutcome::NotFound
    );
    assert!(fake.calls() > calls, "the memory expired");
}

#[test]
fn the_oldest_entry_is_dropped_when_the_cache_is_full() {
    let config = Config {
        cache_capacity: 2,
        ..FAST
    };
    let (service, fake) = service(vec![ok(SYNCED), ok(SYNCED), ok(SYNCED), ok(SYNCED)], config);
    let rt = runtime();
    for name in ["a", "b", "c"] {
        rt.block_on(service.lyrics_for(other(name)));
    }
    assert_eq!(fake.calls(), 3);
    rt.block_on(service.lyrics_for(other("c")));
    rt.block_on(service.lyrics_for(other("b")));
    assert_eq!(fake.calls(), 3, "b and c are still cached");
    rt.block_on(service.lyrics_for(other("a")));
    assert_eq!(fake.calls(), 4, "a was evicted");
}

#[test]
fn skipping_a_track_cancels_the_older_request_before_it_is_sent() {
    let (service, fake) = service(vec![ok(SYNCED), ok(SYNCED)], FAST);
    runtime().block_on(async {
        let first = {
            let service = Arc::clone(&service);
            tokio::spawn(async move { service.lyrics_for(other("first")).await })
        };
        tokio::task::yield_now().await;
        let second = {
            let service = Arc::clone(&service);
            tokio::spawn(async move { service.lyrics_for(other("second")).await })
        };
        assert_eq!(first.await.unwrap(), LyricsOutcome::Superseded);
        assert!(matches!(second.await.unwrap(), LyricsOutcome::Synced(_)));
    });
    assert_eq!(fake.calls(), 1);
}

#[test]
fn two_askers_for_one_track_share_one_request() {
    let (service, fake) = service(vec![ok(SYNCED)], FAST);
    runtime().block_on(async {
        let one = {
            let service = Arc::clone(&service);
            tokio::spawn(async move { service.lyrics_for(track()).await })
        };
        tokio::task::yield_now().await;
        let two = {
            let service = Arc::clone(&service);
            tokio::spawn(async move { service.lyrics_for(track()).await })
        };
        assert!(matches!(one.await.unwrap(), LyricsOutcome::Synced(_)));
        assert!(matches!(two.await.unwrap(), LyricsOutcome::Synced(_)));
    });
    assert_eq!(fake.calls(), 1);
}

#[test]
fn an_error_means_offline_and_a_pause_before_the_next_try() {
    let (service, fake) = service(vec![Err(TransportError::Network), ok(SYNCED)], FAST);
    let rt = runtime();
    assert_eq!(
        rt.block_on(service.lyrics_for(track())),
        LyricsOutcome::Offline
    );
    assert_eq!(fake.calls(), 1);
    assert_eq!(
        rt.block_on(service.lyrics_for(track())),
        LyricsOutcome::Offline
    );
    assert_eq!(fake.calls(), 1, "backing off: nothing is sent");
    std::thread::sleep(Duration::from_millis(100));
    assert!(matches!(
        rt.block_on(service.lyrics_for(track())),
        LyricsOutcome::Synced(_)
    ));
}

#[test]
fn the_rate_limit_stops_requests_without_a_network_call() {
    let config = Config {
        max_per_minute: 2,
        ..FAST
    };
    let (service, fake) = service(vec![ok(SYNCED), ok(SYNCED), ok(SYNCED)], config);
    let rt = runtime();
    rt.block_on(service.lyrics_for(other("a")));
    rt.block_on(service.lyrics_for(other("b")));
    assert_eq!(
        rt.block_on(service.lyrics_for(other("c"))),
        LyricsOutcome::Offline
    );
    assert_eq!(fake.calls(), 2);
}

#[test]
fn turning_it_off_forgets_everything_and_cancels_waiting_lookups() {
    let (service, fake) = service(vec![ok(SYNCED), ok(SYNCED)], FAST);
    let rt = runtime();
    rt.block_on(service.lyrics_for(track()));
    service.set_enabled(false);
    assert_eq!(
        rt.block_on(service.lyrics_for(track())),
        LyricsOutcome::Disabled
    );
    service.set_enabled(true);
    rt.block_on(service.lyrics_for(track()));
    assert_eq!(fake.calls(), 2, "the cache did not survive the switch");
    rt.block_on(async {
        let waiting = {
            let service = Arc::clone(&service);
            tokio::spawn(async move { service.lyrics_for(other("late")).await })
        };
        tokio::task::yield_now().await;
        service.set_enabled(false);
        assert_eq!(waiting.await.unwrap(), LyricsOutcome::Disabled);
    });
    assert_eq!(fake.calls(), 2);
}

#[test]
fn clearing_the_cache_makes_the_next_ask_fetch_again() {
    let (service, fake) = service(vec![ok(SYNCED), ok(SYNCED)], FAST);
    let rt = runtime();
    rt.block_on(service.lyrics_for(track()));
    service.clear();
    rt.block_on(service.lyrics_for(track()));
    assert_eq!(fake.calls(), 2);
}

#[test]
fn outcomes_and_errors_print_no_track_data_or_lyrics() {
    let lines = lrc::parse_lrc("[00:01.00]secret lyric line");
    let printed = format!(
        "{:?} {:?} {:?}",
        LyricsOutcome::Synced(lines),
        LyricsOutcome::Plain("secret lyric line".to_owned()),
        client::Unavailable
    );
    assert!(!printed.contains("secret"));
    assert!(!printed.contains("Band"));
    assert!(!TransportError::Network.to_string().contains("lrclib"));
}
