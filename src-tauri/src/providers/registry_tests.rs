use super::super::fake::{grant, planet, Behavior, FakeProvider, Recorder};
use super::super::{AccessRequest, FsAccess, FsPermission, Timeouts};
use super::*;
use tauri::async_runtime::block_on;

fn enabled(planets: Vec<PlanetSpec>) -> Remembered {
    Remembered {
        enabled: true,
        planets,
    }
}

fn registry_with(provider: &Arc<FakeProvider>) -> (Registry, ProviderId) {
    let registry = Registry::default();
    let id = registry
        .register(provider.clone(), &grant(), |_| enabled(Vec::new()))
        .unwrap();
    (registry, id)
}

fn status_of(registry: &Registry, id: &ProviderId) -> ProviderStatus {
    registry.status(id).unwrap().status
}

#[test]
fn refresh_publishes_planets_and_status() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    assert!(registry.planets().is_empty());

    let recorder = Recorder::default();
    block_on(registry.refresh(&id, &recorder)).unwrap();
    assert_eq!(recorder.take(), ["save 1", "planets"]);

    assert_eq!(registry.planets(), [planet("apps", "one")]);
    assert_eq!(status_of(&registry, &id), ProviderStatus::Ready);
}

#[test]
fn a_failing_provider_is_degraded_and_keeps_stale_planets() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    block_on(registry.refresh(&id, &Recorder::default())).unwrap();

    let cases = [
        (Behavior::Fail, DegradedReason::Unavailable),
        (Behavior::Panic, DegradedReason::Crashed),
        (Behavior::PanicAfterYield, DegradedReason::Crashed),
        (Behavior::InvalidPlanet, DegradedReason::InvalidData),
        (Behavior::UndeclaredPath, DegradedReason::PermissionDenied),
        (Behavior::ChangedManifest, DegradedReason::PermissionDenied),
    ];
    for (behavior, reason) in cases {
        provider.set(behavior);
        block_on(registry.refresh(&id, &Recorder::default())).unwrap();
        assert_eq!(status_of(&registry, &id), ProviderStatus::Degraded(reason));
        assert_eq!(registry.planets(), [planet("apps", "one")]);
    }

    provider.set(Behavior::Work);
    block_on(registry.refresh(&id, &Recorder::default())).unwrap();
    assert_eq!(status_of(&registry, &id), ProviderStatus::Ready);
}

#[test]
fn one_crashing_provider_does_not_affect_another() {
    let (bad, good) = (FakeProvider::new("bad"), FakeProvider::new("good"));
    bad.set(Behavior::Panic);
    let registry = Registry::default();
    for provider in [&bad, &good] {
        let id = registry
            .register(provider.clone(), &grant(), |_| enabled(Vec::new()))
            .unwrap();
        block_on(registry.refresh(&id, &Recorder::default())).unwrap();
    }
    assert_eq!(registry.planets(), [planet("good", "one")]);
}

#[test]
fn a_changed_manifest_stops_every_call() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    block_on(registry.refresh(&id, &Recorder::default())).unwrap();
    provider.set(Behavior::ChangedManifest);
    let calls = provider.calls();

    block_on(registry.refresh(&id, &Recorder::default())).unwrap();
    let result =
        block_on(registry.perform(&PlanetId::from("apps:one"), None, &Recorder::default()));

    assert!(matches!(
        result,
        Err(RegistryError::Provider(ProviderError::PermissionDenied(_)))
    ));
    assert_eq!(provider.calls(), calls);
}

#[test]
fn registration_rejects_invalid_excessive_and_duplicate_manifests() {
    let provider = FakeProvider::new("apps");
    let registry = Registry::default();
    let remember = |_: &ProviderId| enabled(Vec::new());

    let nothing = Permissions::default();
    assert_eq!(
        registry.register(provider.clone(), &nothing, remember),
        Err(RegistryError::ExceedsGrant)
    );
    assert!(matches!(
        registry.register(FakeProvider::new("Not A Slug"), &grant(), remember),
        Err(RegistryError::InvalidManifest(_))
    ));
    registry
        .register(provider.clone(), &grant(), remember)
        .unwrap();
    assert_eq!(
        registry.register(provider.clone(), &grant(), remember),
        Err(RegistryError::Duplicate)
    );
    assert_eq!(provider.calls(), 0);
}

#[test]
fn a_metadata_grant_refuses_a_manifest_that_reads_content() {
    let provider = FakeProvider::new("apps");
    let metadata_only = Permissions {
        fs: vec![FsPermission {
            root: std::env::temp_dir(),
            access: FsAccess::Metadata,
        }],
        ..grant()
    };
    let result = Registry::default().register(provider, &metadata_only, |_| enabled(Vec::new()));
    assert_eq!(result, Err(RegistryError::ExceedsGrant));
}

#[test]
fn remembered_planets_show_before_the_first_refresh_if_still_valid() {
    let registry = Registry::default();
    registry
        .register(FakeProvider::new("a"), &grant(), |_| {
            enabled(vec![planet("a", "old")])
        })
        .unwrap();
    registry
        .register(FakeProvider::new("b"), &grant(), |_| {
            enabled(vec![planet("a", "wrong-owner")])
        })
        .unwrap();
    assert_eq!(registry.planets(), [planet("a", "old")]);
}

#[test]
fn disabled_providers_are_left_alone() {
    let provider = FakeProvider::new("apps");
    let registry = Registry::default();
    let id = registry
        .register(provider.clone(), &grant(), |_| Remembered {
            enabled: false,
            planets: vec![planet("apps", "one")],
        })
        .unwrap();
    block_on(registry.refresh(&id, &Recorder::default())).unwrap();
    assert_eq!(provider.calls(), 0);
    assert!(registry.planets().is_empty());
    assert_eq!(status_of(&registry, &id), ProviderStatus::Disabled);

    let (registry, _) = registry_with(&provider);
    assert_eq!(registry.active_ids().len(), 1);
}

#[test]
fn a_suspended_registry_calls_no_provider_and_lists_nothing() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    block_on(registry.refresh(&id, &Recorder::default())).unwrap();
    let calls = provider.calls();

    registry.set_suspended(true);
    let refresh = block_on(registry.refresh(&id, &Recorder::default()));
    assert_eq!(refresh, Err(RegistryError::Suspended));
    let planet_id = PlanetId::from("apps:one");
    let perform = block_on(registry.perform(&planet_id, None, &Recorder::default()));
    assert_eq!(perform, Err(RegistryError::Suspended));
    assert_eq!(provider.calls(), calls);
    assert!(registry.planets().is_empty());
    assert!(registry.active_ids().is_empty());
    assert_eq!(registry.statuses()[0].status, ProviderStatus::Disabled);

    registry.set_suspended(false);
    assert_eq!(registry.planets().len(), 1);
    assert_eq!(registry.statuses()[0].status, ProviderStatus::Ready);
}

#[test]
fn a_refresh_that_ends_after_the_suspension_is_dropped() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    block_on(async {
        let recorder = Recorder::default();
        let mut slow = Box::pin(registry.refresh(&id, &recorder));
        provider.set(Behavior::WaitForever);
        let first = poll_fn(|cx| Poll::Ready(slow.as_mut().poll(cx))).await;
        assert!(first.is_pending());
        provider.set(Behavior::Work);
        registry.set_suspended(true);
        assert_eq!(slow.await, Err(RegistryError::Suspended));
        assert!(recorder.take().is_empty());
    });
}

#[test]
fn a_slow_older_refresh_does_not_overwrite_a_newer_one() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    block_on(async {
        let recorder = Recorder::default();
        let mut slow = Box::pin(registry.refresh(&id, &recorder));
        provider.set(Behavior::WaitForever);
        let first = poll_fn(|cx| Poll::Ready(slow.as_mut().poll(cx))).await;
        assert!(first.is_pending());

        provider.set(Behavior::Work);
        registry.refresh(&id, &Recorder::default()).await.unwrap();

        provider.set(Behavior::Fail);
        slow.await.unwrap();
        assert!(recorder.take().is_empty());
    });
    assert_eq!(status_of(&registry, &id), ProviderStatus::Ready);
}

#[test]
fn perform_runs_listed_actions_only() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    let planet_id = PlanetId::from("apps:one");
    let run = |planet: &PlanetId, action: Option<&str>| {
        block_on(registry.perform(planet, action.map(ActionId::from), &Recorder::default()))
    };
    assert_eq!(run(&planet_id, None), Err(RegistryError::NotFound));
    block_on(registry.refresh(&id, &Recorder::default())).unwrap();

    assert_eq!(run(&planet_id, None).unwrap().0, id);
    assert_eq!(provider.performed(), ["open"]);
    assert_eq!(
        run(&planet_id, Some("format-disk")),
        Err(RegistryError::NotFound)
    );
    assert_eq!(
        run(&PlanetId::from("apps:other"), None),
        Err(RegistryError::NotFound)
    );
    assert_eq!(provider.performed(), ["open"]);
}

#[test]
fn perform_checks_every_kind_of_declared_access_first() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    block_on(registry.refresh(&id, &Recorder::default())).unwrap();
    let outside = std::env::current_dir().unwrap();
    let denied = [
        AccessRequest::Path {
            path: outside.clone(),
            access: FsAccess::Read,
        },
        AccessRequest::Path {
            path: std::env::temp_dir(),
            access: FsAccess::Write,
        },
        AccessRequest::Host("evil.example".to_owned()),
        AccessRequest::Program(outside.join("evil.exe")),
    ];
    for request in denied {
        provider.set_requires(vec![request.clone()]);
        let result =
            block_on(registry.perform(&PlanetId::from("apps:one"), None, &Recorder::default()));
        assert!(
            matches!(
                result,
                Err(RegistryError::Provider(ProviderError::PermissionDenied(_)))
            ),
            "{request:?}"
        );
    }
    assert!(provider.performed().is_empty());
}

#[test]
fn an_action_gets_no_access_beyond_what_it_requires() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    block_on(registry.refresh(&id, &Recorder::default())).unwrap();
    provider.set(Behavior::UndeclaredPath);
    let run = || {
        let planet = PlanetId::from("apps:one");
        block_on(registry.perform(&planet, None, &Recorder::default()))
    };
    // The manifest allows the temp directory, but this action does not ask for it.
    assert!(matches!(
        run(),
        Err(RegistryError::Provider(ProviderError::PermissionDenied(_)))
    ));
    provider.set_requires(vec![AccessRequest::Path {
        path: std::env::temp_dir(),
        access: FsAccess::Read,
    }]);
    assert!(run().is_ok());
}

#[test]
fn a_status_is_announced_once_and_a_failed_save_degrades() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    let recorder = Recorder::default();
    provider.set(Behavior::Fail);
    block_on(registry.refresh(&id, &recorder)).unwrap();
    block_on(registry.refresh(&id, &recorder)).unwrap();
    assert_eq!(recorder.take(), ["status"]);

    provider.set(Behavior::Work);
    recorder.fail_saves();
    block_on(registry.refresh(&id, &recorder)).unwrap();
    assert_eq!(recorder.take(), ["save 1", "planets", "status"]);
    assert_eq!(registry.planets().len(), 1);
    assert_eq!(
        status_of(&registry, &id),
        ProviderStatus::Degraded(DegradedReason::CacheFailed)
    );
}

#[test]
fn a_crash_in_perform_is_an_error_and_degrades() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    block_on(registry.refresh(&id, &Recorder::default())).unwrap();
    provider.set(Behavior::Panic);
    let result =
        block_on(registry.perform(&PlanetId::from("apps:one"), None, &Recorder::default()));
    assert_eq!(result, Err(RegistryError::Provider(ProviderError::Crashed)));
    assert_eq!(
        status_of(&registry, &id),
        ProviderStatus::Degraded(DegradedReason::Crashed)
    );
}

#[test]
fn a_hanging_provider_times_out_and_keeps_stale_planets() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    block_on(registry.refresh(&id, &Recorder::default())).unwrap();
    provider.set(Behavior::Hang);
    let limit = Timeouts::default().list;

    let started = Instant::now();
    block_on(registry.refresh(&id, &Recorder::default())).unwrap();

    assert!(started.elapsed() < limit);
    assert_eq!(
        status_of(&registry, &id),
        ProviderStatus::Degraded(DegradedReason::Timeout)
    );
    assert_eq!(registry.planets(), [planet("apps", "one")]);
    let planet_id = PlanetId::from("apps:one");
    let result = block_on(registry.perform(&planet_id, None, &Recorder::default()));
    assert_eq!(result, Err(RegistryError::Provider(ProviderError::Timeout)));
}

#[test]
fn unchanged_planets_are_not_announced_again() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    let recorder = Recorder::default();
    block_on(registry.refresh(&id, &recorder)).unwrap();
    recorder.take();
    block_on(registry.refresh(&id, &recorder)).unwrap();
    assert!(recorder.take().is_empty());
}

#[test]
fn a_replaced_provider_drops_the_results_of_the_old_one() {
    let provider = FakeProvider::new("apps");
    let (registry, id) = registry_with(&provider);
    block_on(async {
        let recorder = Recorder::default();
        let mut slow = Box::pin(registry.refresh(&id, &recorder));
        provider.set(Behavior::WaitForever);
        let first = poll_fn(|cx| Poll::Ready(slow.as_mut().poll(cx))).await;
        assert!(first.is_pending());
        provider.set(Behavior::Work);
        let disabled = Remembered {
            enabled: false,
            planets: Vec::new(),
        };
        registry
            .replace(FakeProvider::new("apps"), &grant(), disabled)
            .unwrap();
        slow.await.unwrap();
        assert!(recorder.take().is_empty());
    });
    assert_eq!(status_of(&registry, &id), ProviderStatus::Disabled);
    assert!(registry.planets().is_empty());
    assert_eq!(
        registry.replace(FakeProvider::new("new"), &grant(), Remembered::default()),
        Err(RegistryError::NotFound)
    );
}

#[test]
fn on_demand_providers_never_become_due() {
    let provider = FakeProvider::new("apps");
    let (registry, _) = registry_with(&provider);
    assert!(registry.due(Instant::now()).is_empty());
}

/// Giving up on the answer does not stop the work, so the poller must not start it again.
#[test]
fn a_scan_that_outlives_its_time_limit_is_not_started_again() {
    let provider = FakeProvider::polled("apps");
    let (registry, id) = registry_with(&provider);
    provider.set(Behavior::Block);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime
        .block_on(registry.refresh(&id, &Recorder::default()))
        .unwrap();
    let much_later = Instant::now() + Duration::from_secs(3600);
    assert!(registry.due(much_later).is_empty());
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(registry.due(much_later), [id]);
}
