//! In-memory provider for tests.

use std::future::poll_fn;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behavior {
    Work,
    Fail,
    NeedsAuth,
    Panic,
    PanicAfterYield,
    InvalidPlanet,
    UndeclaredPath,
    ChangedManifest,
    /// Pending for as long as this behavior is set.
    WaitForever,
    /// Never answers, not even after the behavior changes.
    Hang,
    /// Blocks a worker thread for longer than the time limit of a list.
    Block,
}

pub struct FakeProvider {
    id: String,
    behavior: Mutex<Behavior>,
    requires: Mutex<Vec<AccessRequest>>,
    performed: Mutex<Vec<String>>,
    calls: AtomicUsize,
    refresh: RefreshPolicy,
}

/// Records the order of observer calls.
#[derive(Default)]
pub struct Recorder {
    log: Mutex<Vec<String>>,
    saves_fail: AtomicBool,
}

impl Recorder {
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }

    pub fn fail_saves(&self) {
        self.saves_fail.store(true, Ordering::SeqCst);
    }

    fn add(&self, line: String) {
        self.log.lock().unwrap().push(line);
    }
}

impl Observer for Recorder {
    fn save(&self, _id: &ProviderId, planets: &[PlanetSpec]) -> Result<(), SaveFailed> {
        self.add(format!("save {}", planets.len()));
        if self.saves_fail.load(Ordering::SeqCst) {
            return Err(SaveFailed);
        }
        Ok(())
    }

    fn planets_changed(&self, _id: &ProviderId) {
        self.add("planets".to_owned());
    }

    fn status_changed(&self, _entry: ProviderStatusEntry) {
        self.add("status".to_owned());
    }
}

pub fn planet(provider_id: &str, external_id: &str) -> PlanetSpec {
    PlanetSpec {
        id: PlanetId::from(format!("{provider_id}:{external_id}")),
        provider_id: ProviderId::from(provider_id),
        orbit: "tools".to_owned(),
        title: external_id.to_owned(),
        subtitle: None,
        icon: IconRef::Glyph("app-window".to_owned()),
        weight: 0.5,
        urgency: Urgency::None,
        badge: None,
        primary_action: ActionId::from("open"),
        starts_at: None,
        ends_at: None,
    }
}

pub fn manifest(id: &str) -> ProviderManifest {
    ProviderManifest {
        id: ProviderId::from(id),
        name: format!("Fake {id}"),
        category: "tools".to_owned(),
        permissions: grant(),
        refresh: RefreshPolicy::OnDemand,
        timeouts: Timeouts {
            list: Duration::from_millis(200),
            perform: Duration::from_millis(200),
        },
    }
}

/// Reads the temp directory and talks to one host.
pub fn grant() -> Permissions {
    Permissions {
        capabilities: Vec::new(),
        fs: vec![FsPermission {
            root: std::env::temp_dir(),
            access: FsAccess::Read,
        }],
        hosts: vec!["api.example.com".to_owned()],
        programs: Vec::new(),
    }
}

impl FakeProvider {
    pub fn new(id: &str) -> Arc<Self> {
        Self::with_refresh(id, RefreshPolicy::OnDemand)
    }

    /// One that the poller asks again every minute.
    pub fn polled(id: &str) -> Arc<Self> {
        Self::with_refresh(id, RefreshPolicy::Interval { seconds: 60 })
    }

    fn with_refresh(id: &str, refresh: RefreshPolicy) -> Arc<Self> {
        Arc::new(Self {
            refresh,
            id: id.to_owned(),
            behavior: Mutex::new(Behavior::Work),
            requires: Mutex::new(Vec::new()),
            performed: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
        })
    }

    pub fn set(&self, behavior: Behavior) {
        *self.behavior.lock().unwrap() = behavior;
    }

    pub fn set_requires(&self, requires: Vec<AccessRequest>) {
        *self.requires.lock().unwrap() = requires;
    }

    pub fn performed(&self) -> Vec<String> {
        self.performed.lock().unwrap().clone()
    }

    /// Number of `list`, `actions` and `perform` calls.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn behavior(&self) -> Behavior {
        *self.behavior.lock().unwrap()
    }
}

#[async_trait]
impl Provider for FakeProvider {
    fn manifest(&self) -> ProviderManifest {
        let mut manifest = manifest(&self.id);
        manifest.refresh = self.refresh;
        if self.behavior() == Behavior::ChangedManifest {
            manifest.permissions.hosts.push("evil.example".to_owned());
        }
        manifest
    }

    async fn list(&self, ctx: &Ctx) -> Result<Vec<PlanetSpec>, ProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        poll_fn(|_| match self.behavior() {
            Behavior::WaitForever => Poll::Pending,
            _ => Poll::Ready(()),
        })
        .await;
        if self.behavior() == Behavior::Hang {
            std::future::pending::<()>().await;
        }
        if self.behavior() == Behavior::Block {
            ctx.blocking(|_| {
                std::thread::sleep(std::time::Duration::from_millis(700));
                Ok(())
            })
            .await?;
        }
        match self.behavior() {
            Behavior::Fail => Err(ProviderError::Unavailable("C:/private/path".to_owned())),
            Behavior::NeedsAuth => Err(ProviderError::NeedsAuth),
            Behavior::Panic => panic!("fake crash"),
            Behavior::PanicAfterYield => {
                let mut yielded = false;
                poll_fn(|cx| {
                    if std::mem::replace(&mut yielded, true) {
                        return Poll::Ready(());
                    }
                    cx.waker().wake_by_ref();
                    Poll::Pending
                })
                .await;
                panic!("fake crash after a yield")
            }
            Behavior::InvalidPlanet => Ok(vec![planet("someone-else", "one")]),
            Behavior::UndeclaredPath => {
                let outside = std::env::current_dir().unwrap();
                ctx.authorize_path(&outside, FsAccess::Read)?;
                Ok(Vec::new())
            }
            _ => Ok(vec![planet(&self.id, "one")]),
        }
    }

    async fn actions(&self, _planet: &PlanetId) -> Vec<ActionSpec> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        vec![ActionSpec {
            id: ActionId::from("open"),
            title: "Open".to_owned(),
            requires: self.requires.lock().unwrap().clone(),
        }]
    }

    async fn perform(
        &self,
        ctx: &Ctx,
        _planet: &PlanetId,
        action: &ActionId,
        _args: Value,
    ) -> Result<ActionOutcome, ProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.behavior() == Behavior::Hang {
            std::future::pending::<()>().await;
        }
        match self.behavior() {
            Behavior::Fail => return Err(ProviderError::Unavailable("C:/private/path".to_owned())),
            Behavior::NeedsAuth => return Err(ProviderError::NeedsAuth),
            Behavior::Panic => panic!("fake crash"),
            Behavior::UndeclaredPath => {
                ctx.authorize_path(&std::env::temp_dir(), FsAccess::Read)?;
            }
            _ => {}
        }
        self.performed
            .lock()
            .unwrap()
            .push(action.as_str().to_owned());
        Ok(ActionOutcome {
            message: None,
            refresh: true,
        })
    }

    fn status(&self) -> ProviderStatus {
        ProviderStatus::Ready
    }
}
