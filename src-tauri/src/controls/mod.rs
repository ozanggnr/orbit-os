//! Quick Controls of the island (UI-3b, ADR-0035): power actions, the default speaker volume, and two fixed
//! launchers. Everything that touches the system sits behind a trait, so tests and dev builds run on fakes and
//! can never lock, sleep, sign out, restart, shut down or change the volume of the machine.
//!
//! Real power calls are compiled only into release builds (`cfg(not(debug_assertions))`). The real volume
//! writer is compiled everywhere but refuses to write in a debug build unless the owner sets
//! `ORBIT_ALLOW_VOLUME_WRITE=1` for a manual check. Reading the volume is always allowed.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use specta::Type;

pub mod gate;
#[cfg(any(not(windows), test))]
mod unsupported;

pub use gate::{GateError, PowerGate, Requested};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PowerAction {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

impl PowerAction {
    /// Sign out, restart and shut down can lose unsaved work, so they take a second step.
    pub fn needs_confirmation(self) -> bool {
        matches!(self, Self::SignOut | Self::Restart | Self::ShutDown)
    }

    /// The only text that reaches the log for a power action.
    pub fn name(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Sleep => "sleep",
            Self::SignOut => "sign-out",
            Self::Restart => "restart",
            Self::ShutDown => "shut-down",
        }
    }
}

/// The launchers are a fixed list. The frontend names one; it never passes a URI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LaunchTarget {
    Snip,
    Settings,
}

impl LaunchTarget {
    /// The URI scheme that is opened. These two strings are the whole allowlist.
    pub fn uri(self) -> &'static str {
        match self {
            Self::Snip => "ms-screenclip:",
            Self::Settings => "ms-settings:",
        }
    }
}

/// Output volume of the default speaker as a whole percent, 0 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VolumeState {
    pub level: u8,
    pub muted: bool,
}

/// Core Audio uses a scalar from 0.0 to 1.0.
pub fn scalar_to_percent(scalar: f32) -> u8 {
    if !scalar.is_finite() {
        return 0;
    }
    (scalar.clamp(0.0, 1.0) * 100.0).round() as u8
}

pub fn percent_to_scalar(percent: u8) -> f32 {
    f32::from(percent.min(100)) / 100.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ControlsError {
    #[error("not available here")]
    Unavailable,
    #[error("the system refused")]
    Refused,
}

pub trait PowerBackend: Send + Sync {
    fn support(&self) -> PowerSupport;
    fn run(&self, action: PowerAction) -> Result<(), ControlsError>;
}

pub trait VolumeBackend: Send + Sync {
    fn available(&self) -> bool;
    fn read(&self) -> Result<VolumeState, ControlsError>;
    fn set_level(&self, percent: u8) -> Result<(), ControlsError>;
    fn set_muted(&self, muted: bool) -> Result<(), ControlsError>;
}

pub trait Launcher: Send + Sync {
    fn available(&self) -> bool;
    fn open(&self, target: LaunchTarget) -> Result<(), ControlsError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PowerSupport {
    Available,
    /// Compiled out of debug builds on purpose.
    DevBuild,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ControlsStatus {
    pub power: PowerSupport,
    /// `None` when the system has no default speaker or the platform has no volume support.
    pub volume: Option<VolumeState>,
    pub launchers: bool,
}

/// What a power request or confirmation came to. The refusals are values, not errors, so the island can say
/// what happened in its own words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PowerOutcome {
    Ran,
    NeedsConfirm { token: String },
    RateLimited,
    Expired,
    Invalid,
    Unavailable,
    Failed,
}

pub struct SystemControls {
    power: Arc<dyn PowerBackend>,
    volume: Arc<dyn VolumeBackend>,
    launcher: Arc<dyn Launcher>,
    gate: Mutex<PowerGate>,
}

impl SystemControls {
    pub fn new(
        power: Arc<dyn PowerBackend>,
        volume: Arc<dyn VolumeBackend>,
        launcher: Arc<dyn Launcher>,
    ) -> Self {
        Self {
            power,
            volume,
            launcher,
            gate: Mutex::new(PowerGate::default()),
        }
    }

    /// The backends of this platform and build.
    pub fn system() -> Self {
        #[cfg(windows)]
        {
            use crate::platform::windows::controls as platform;
            Self::new(
                platform::power(),
                Arc::new(platform::AudioEndpoint::new()),
                Arc::new(platform::ShellLauncher),
            )
        }
        #[cfg(not(windows))]
        {
            Self::new(
                Arc::new(unsupported::NoPower),
                Arc::new(unsupported::NoVolume),
                Arc::new(unsupported::NoLauncher),
            )
        }
    }

    fn gate(&self) -> std::sync::MutexGuard<'_, PowerGate> {
        self.gate.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Read-only. Called while the Controls tab is visible.
    pub fn status(&self) -> ControlsStatus {
        ControlsStatus {
            power: self.power.support(),
            volume: if self.volume.available() {
                self.volume.read().ok()
            } else {
                None
            },
            launchers: self.launcher.available(),
        }
    }

    fn run(&self, action: PowerAction, now: Instant) -> PowerOutcome {
        // Reserve the quiet period first, so a second request that arrives while this one runs is refused.
        let earlier = self.gate().mark_ran(now);
        match self.power.run(action) {
            Ok(()) => {
                // Sleep returns after the machine wakes; count the gap from then.
                self.gate().mark_ran(Instant::now());
                tracing::info!(action = action.name(), result = "ran", "power action");
                PowerOutcome::Ran
            }
            Err(error) => {
                self.gate().restore_ran(earlier);
                let result = if error == ControlsError::Unavailable {
                    "unavailable"
                } else {
                    "refused"
                };
                tracing::warn!(action = action.name(), result, "power action");
                if error == ControlsError::Unavailable {
                    PowerOutcome::Unavailable
                } else {
                    PowerOutcome::Failed
                }
            }
        }
    }

    /// First step. Lock and sleep run here; the other three return a token.
    pub fn request_power(&self, action: PowerAction, window: &str, now: Instant) -> PowerOutcome {
        if self.power.support() != PowerSupport::Available {
            return PowerOutcome::Unavailable;
        }
        let requested = self.gate().request(action, window, now);
        match requested {
            Ok(Requested::RunNow) => self.run(action, now),
            Ok(Requested::Confirm(token)) => PowerOutcome::NeedsConfirm { token },
            Err(GateError::RateLimited) => {
                tracing::warn!(
                    action = action.name(),
                    result = "rate-limited",
                    "power action"
                );
                PowerOutcome::RateLimited
            }
            Err(_) => PowerOutcome::Invalid,
        }
    }

    /// Second step.
    pub fn confirm_power(&self, token: &str, window: &str, now: Instant) -> PowerOutcome {
        let confirmed = self.gate().confirm(token, window, now);
        match confirmed {
            Ok(action) => self.run(action, now),
            Err(GateError::Expired) => PowerOutcome::Expired,
            Err(GateError::RateLimited) => PowerOutcome::RateLimited,
            Err(GateError::WrongWindow) => {
                tracing::warn!(result = "wrong-window", "power confirmation");
                PowerOutcome::Invalid
            }
            Err(GateError::Unknown) => PowerOutcome::Invalid,
        }
    }

    /// Drops an open confirmation, for example when the island collapses or the tab changes.
    pub fn cancel_power(&self) {
        self.gate().cancel();
    }

    pub fn set_volume(&self, percent: u8) -> Result<(), ControlsError> {
        self.volume.set_level(percent.min(100))
    }

    pub fn set_muted(&self, muted: bool) -> Result<(), ControlsError> {
        self.volume.set_muted(muted)
    }

    pub fn launch(&self, target: LaunchTarget) -> Result<(), ControlsError> {
        self.launcher.open(target)
    }
}

#[cfg(test)]
pub(crate) mod fakes {
    //! Backends that record what they were asked and touch nothing.

    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    pub struct FakePower {
        pub calls: Mutex<Vec<PowerAction>>,
        pub fail: bool,
    }

    impl PowerBackend for FakePower {
        fn support(&self) -> PowerSupport {
            PowerSupport::Available
        }
        fn run(&self, action: PowerAction) -> Result<(), ControlsError> {
            self.calls.lock().unwrap().push(action);
            if self.fail {
                Err(ControlsError::Refused)
            } else {
                Ok(())
            }
        }
    }

    pub struct FakeVolume {
        pub state: Mutex<VolumeState>,
        pub writes: Mutex<Vec<String>>,
    }

    impl FakeVolume {
        pub fn new(level: u8, muted: bool) -> Self {
            Self {
                state: Mutex::new(VolumeState { level, muted }),
                writes: Mutex::new(Vec::new()),
            }
        }
    }

    impl VolumeBackend for FakeVolume {
        fn available(&self) -> bool {
            true
        }
        fn read(&self) -> Result<VolumeState, ControlsError> {
            Ok(*self.state.lock().unwrap())
        }
        fn set_level(&self, percent: u8) -> Result<(), ControlsError> {
            self.state.lock().unwrap().level = percent;
            self.writes.lock().unwrap().push(format!("level {percent}"));
            Ok(())
        }
        fn set_muted(&self, muted: bool) -> Result<(), ControlsError> {
            self.state.lock().unwrap().muted = muted;
            self.writes.lock().unwrap().push(format!("muted {muted}"));
            Ok(())
        }
    }

    #[derive(Default)]
    pub struct FakeLauncher {
        pub opened: Mutex<Vec<LaunchTarget>>,
    }

    impl Launcher for FakeLauncher {
        fn available(&self) -> bool {
            true
        }
        fn open(&self, target: LaunchTarget) -> Result<(), ControlsError> {
            self.opened.lock().unwrap().push(target);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::fakes::{FakeLauncher, FakePower, FakeVolume};
    use super::*;

    fn controls(power: Arc<FakePower>) -> (SystemControls, Arc<FakeVolume>, Arc<FakeLauncher>) {
        let volume = Arc::new(FakeVolume::new(40, false));
        let launcher = Arc::new(FakeLauncher::default());
        let controls = SystemControls::new(power, volume.clone(), launcher.clone());
        (controls, volume, launcher)
    }

    #[test]
    fn lock_runs_at_once_and_is_recorded() {
        let power = Arc::new(FakePower::default());
        let (controls, ..) = controls(power.clone());
        let outcome = controls.request_power(PowerAction::Lock, "island", Instant::now());
        assert_eq!(outcome, PowerOutcome::Ran);
        assert_eq!(*power.calls.lock().unwrap(), vec![PowerAction::Lock]);
    }

    #[test]
    fn restart_runs_only_after_the_confirmation() {
        let power = Arc::new(FakePower::default());
        let (controls, ..) = controls(power.clone());
        let now = Instant::now();
        let PowerOutcome::NeedsConfirm { token } =
            controls.request_power(PowerAction::Restart, "island", now)
        else {
            panic!("expected a token");
        };
        assert!(power.calls.lock().unwrap().is_empty());
        assert_eq!(
            controls.confirm_power(&token, "island", now),
            PowerOutcome::Ran
        );
        assert_eq!(*power.calls.lock().unwrap(), vec![PowerAction::Restart]);
    }

    #[test]
    fn replay_wrong_window_and_expiry_never_reach_the_backend() {
        let power = Arc::new(FakePower::default());
        let (controls, ..) = controls(power.clone());
        let now = Instant::now();
        let take = |action| match controls.request_power(action, "island", now) {
            PowerOutcome::NeedsConfirm { token } => token,
            other => panic!("expected a token, got {other:?}"),
        };
        let token = take(PowerAction::ShutDown);
        assert_eq!(
            controls.confirm_power(&token, "dock", now),
            PowerOutcome::Invalid
        );
        let token = take(PowerAction::ShutDown);
        let late = now + Duration::from_secs(6);
        assert_eq!(
            controls.confirm_power(&token, "island", late),
            PowerOutcome::Expired
        );
        assert_eq!(
            controls.confirm_power(&token, "island", now),
            PowerOutcome::Invalid
        );
        assert!(power.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn a_second_action_within_ten_seconds_is_refused() {
        let power = Arc::new(FakePower::default());
        let (controls, ..) = controls(power.clone());
        let now = Instant::now();
        assert_eq!(
            controls.request_power(PowerAction::Sleep, "island", now),
            PowerOutcome::Ran
        );
        assert_eq!(
            controls.request_power(PowerAction::Lock, "island", now + Duration::from_secs(3)),
            PowerOutcome::RateLimited
        );
        assert_eq!(power.calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_refusing_system_is_reported_and_starts_no_quiet_period() {
        let power = Arc::new(FakePower {
            fail: true,
            ..FakePower::default()
        });
        let (controls, ..) = controls(power);
        let now = Instant::now();
        assert_eq!(
            controls.request_power(PowerAction::Lock, "island", now),
            PowerOutcome::Failed
        );
        assert_eq!(
            controls.request_power(PowerAction::Lock, "island", now),
            PowerOutcome::Failed
        );
    }

    #[test]
    fn status_reads_the_volume_and_writes_are_clamped() {
        let (controls, volume, launcher) = controls(Arc::new(FakePower::default()));
        let status = controls.status();
        assert_eq!(
            status.volume,
            Some(VolumeState {
                level: 40,
                muted: false
            })
        );
        assert!(status.launchers);
        controls.set_volume(250).unwrap();
        controls.set_muted(true).unwrap();
        assert_eq!(
            *volume.writes.lock().unwrap(),
            vec!["level 100", "muted true"]
        );
        controls.launch(LaunchTarget::Snip).unwrap();
        assert_eq!(*launcher.opened.lock().unwrap(), vec![LaunchTarget::Snip]);
    }

    #[test]
    fn volume_mapping_rounds_clamps_and_survives_nan() {
        assert_eq!(scalar_to_percent(0.0), 0);
        assert_eq!(scalar_to_percent(0.504), 50);
        assert_eq!(scalar_to_percent(0.505), 51);
        assert_eq!(scalar_to_percent(1.7), 100);
        assert_eq!(scalar_to_percent(-1.0), 0);
        assert_eq!(scalar_to_percent(f32::NAN), 0);
        assert_eq!(percent_to_scalar(100), 1.0);
        assert_eq!(percent_to_scalar(200), 1.0);
        assert!((percent_to_scalar(37) - 0.37).abs() < f32::EPSILON);
        for percent in 0..=100u8 {
            assert_eq!(scalar_to_percent(percent_to_scalar(percent)), percent);
        }
    }

    #[test]
    fn only_two_launch_targets_exist_and_both_are_fixed_schemes() {
        assert_eq!(LaunchTarget::Snip.uri(), "ms-screenclip:");
        assert_eq!(LaunchTarget::Settings.uri(), "ms-settings:");
    }

    #[test]
    fn the_unsupported_platform_reports_nothing_available() {
        let controls = SystemControls::new(
            Arc::new(unsupported::NoPower),
            Arc::new(unsupported::NoVolume),
            Arc::new(unsupported::NoLauncher),
        );
        let status = controls.status();
        assert_eq!(status.power, PowerSupport::Unsupported);
        assert_eq!(status.volume, None);
        assert!(!status.launchers);
        assert_eq!(
            controls.request_power(PowerAction::Lock, "island", Instant::now()),
            PowerOutcome::Unavailable
        );
        assert!(controls.set_volume(10).is_err());
    }
}
