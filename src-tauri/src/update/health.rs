//! Update health trial (M11, ADR-0033). After an update the new version has to reach its first interactive frame
//! and then run 60 seconds without a failure of the main window to count as healthy. A version that fails two runs
//! in a row is put on a block list: it is never offered again, and the owner sees a notice with a link to the
//! previous release. A pure state machine; the clock is an argument, nothing here reads time or the disk.

use serde::{Deserialize, Serialize};

/// First interactive frame, then this long without a main-window failure.
pub const HEALTHY_AFTER_MS: u64 = 60_000;
/// Failed runs in a row that block a version.
pub const MAX_FAILED_RUNS: u8 = 2;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trial {
    pub version: String,
    /// The version that ran before the update (for the link to its release page).
    pub previous: Option<String>,
    /// Runs in a row that did not become healthy.
    pub failed_runs: u8,
    /// This run has started and has not ended cleanly or become healthy yet.
    pub run_open: bool,
    pub first_frame_ms: Option<u64>,
    /// The main window failed during this run (already counted).
    pub failed_this_run: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthState {
    /// The version that ran last. A different one at launch means an update happened.
    pub last_running: Option<String>,
    pub trial: Option<Trial>,
    pub blocked: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HealthEvent {
    Launch {
        version: String,
    },
    FirstFrame,
    /// The main-window watchdog gave up or the window crashed.
    MainWindowFailure,
    /// The owner quit normally. Not a failure, not a success.
    CleanExit,
    /// Time passes; call about every 5 seconds while a trial runs.
    Tick,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HealthAction {
    TrialStarted {
        version: String,
    },
    Healthy {
        version: String,
    },
    /// Two failed runs in a row. `previous` is where the owner can go back to.
    Blocked {
        version: String,
        previous: Option<String>,
    },
}

fn reopen(trial: Trial) -> Trial {
    Trial {
        run_open: true,
        first_frame_ms: None,
        failed_this_run: false,
        ..trial
    }
}

fn launch(state: HealthState, version: &str) -> (HealthState, Vec<HealthAction>) {
    let was_running = state.last_running.clone();
    let same_version = was_running.as_deref() == Some(version);
    let state = HealthState {
        last_running: Some(version.to_owned()),
        ..state
    };
    match (&state.trial, same_version) {
        (Some(trial), true) if trial.version == version => {
            // The previous run of this version never reached health: a crash if it did not end cleanly.
            let crashed = trial.run_open && !trial.failed_this_run;
            let failed_runs = trial.failed_runs + u8::from(crashed);
            if failed_runs >= MAX_FAILED_RUNS {
                let previous = trial.previous.clone();
                let mut blocked = state.blocked;
                if !blocked.iter().any(|entry| entry == version) {
                    blocked.push(version.to_owned());
                }
                let next = HealthState {
                    blocked,
                    trial: None,
                    ..state
                };
                return (
                    next,
                    vec![HealthAction::Blocked {
                        version: version.to_owned(),
                        previous,
                    }],
                );
            }
            let trial = reopen(Trial {
                failed_runs,
                ..trial.clone()
            });
            (
                HealthState {
                    trial: Some(trial),
                    ..state
                },
                Vec::new(),
            )
        }
        _ if was_running.is_some() && !same_version => {
            // An update (or a manual change of version): a fresh trial of the new version.
            let trial = reopen(Trial {
                version: version.to_owned(),
                previous: was_running,
                ..Trial::default()
            });
            (
                HealthState {
                    trial: Some(trial),
                    ..state
                },
                vec![HealthAction::TrialStarted {
                    version: version.to_owned(),
                }],
            )
        }
        _ => (
            HealthState {
                trial: None,
                ..state
            },
            Vec::new(),
        ),
    }
}

/// Advances the state. Returns the next state and what the caller must do about it.
pub fn step(
    state: HealthState,
    event: &HealthEvent,
    now_ms: u64,
) -> (HealthState, Vec<HealthAction>) {
    if let HealthEvent::Launch { version } = event {
        return launch(state, version);
    }
    let Some(trial) = state.trial.clone() else {
        return (state, Vec::new());
    };
    match event {
        HealthEvent::FirstFrame if trial.first_frame_ms.is_none() => {
            let trial = Trial {
                first_frame_ms: Some(now_ms),
                ..trial
            };
            (
                HealthState {
                    trial: Some(trial),
                    ..state
                },
                Vec::new(),
            )
        }
        HealthEvent::MainWindowFailure if !trial.failed_this_run => {
            let trial = Trial {
                failed_this_run: true,
                failed_runs: trial.failed_runs + 1,
                ..trial
            };
            (
                HealthState {
                    trial: Some(trial),
                    ..state
                },
                Vec::new(),
            )
        }
        HealthEvent::CleanExit => {
            let trial = Trial {
                run_open: false,
                ..trial
            };
            (
                HealthState {
                    trial: Some(trial),
                    ..state
                },
                Vec::new(),
            )
        }
        HealthEvent::Tick => {
            let is_healthy = !trial.failed_this_run
                && trial
                    .first_frame_ms
                    .is_some_and(|first| now_ms.saturating_sub(first) >= HEALTHY_AFTER_MS);
            if is_healthy {
                let version = trial.version;
                (
                    HealthState {
                        trial: None,
                        ..state
                    },
                    vec![HealthAction::Healthy { version }],
                )
            } else {
                (state, Vec::new())
            }
        }
        _ => (state, Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(
        state: HealthState,
        events: &[(HealthEvent, u64)],
    ) -> (HealthState, Vec<HealthAction>) {
        events
            .iter()
            .fold((state, Vec::new()), |(state, mut actions), (event, now)| {
                let (next, new) = step(state, event, *now);
                actions.extend(new);
                (next, actions)
            })
    }

    fn launch(version: &str) -> HealthEvent {
        HealthEvent::Launch {
            version: version.to_owned(),
        }
    }

    /// State after a first install of 0.1.0 that has been healthy: no trial.
    fn installed() -> HealthState {
        apply(HealthState::default(), &[(launch("0.1.0"), 0)]).0
    }

    #[test]
    fn a_first_install_starts_no_trial() {
        let (state, actions) = apply(HealthState::default(), &[(launch("0.1.0"), 0)]);
        assert_eq!(state.last_running.as_deref(), Some("0.1.0"));
        assert!(state.trial.is_none() && actions.is_empty());
    }

    #[test]
    fn an_update_starts_a_trial_that_ends_healthy_after_sixty_seconds() {
        let (state, actions) = apply(
            installed(),
            &[
                (launch("0.2.0"), 1_000),
                (HealthEvent::FirstFrame, 3_000),
                (HealthEvent::Tick, 62_999),
            ],
        );
        assert!(
            state.trial.is_some(),
            "59.999 s after the first frame is not enough"
        );
        assert_eq!(
            actions,
            [HealthAction::TrialStarted {
                version: "0.2.0".into()
            }]
        );

        let (state, actions) = apply(state, &[(HealthEvent::Tick, 63_000)]);
        assert!(state.trial.is_none());
        assert_eq!(
            actions,
            [HealthAction::Healthy {
                version: "0.2.0".into()
            }]
        );
    }

    #[test]
    fn the_sixty_seconds_count_from_the_first_frame_not_from_the_launch() {
        let state = apply(
            installed(),
            &[(launch("0.2.0"), 0), (HealthEvent::Tick, 120_000)],
        )
        .0;
        assert!(state.trial.is_some(), "no first frame yet");
    }

    #[test]
    fn a_main_window_failure_stops_the_run_from_becoming_healthy() {
        let state = apply(
            installed(),
            &[
                (launch("0.2.0"), 0),
                (HealthEvent::FirstFrame, 1_000),
                (HealthEvent::MainWindowFailure, 2_000),
                (HealthEvent::Tick, 100_000),
            ],
        )
        .0;
        let trial = state.trial.unwrap();
        assert_eq!(trial.failed_runs, 1);
    }

    #[test]
    fn two_failed_runs_in_a_row_block_the_version_and_name_the_previous_one() {
        let (state, actions) = apply(
            installed(),
            &[
                (launch("0.2.0"), 0),
                (HealthEvent::MainWindowFailure, 5_000),
                (launch("0.2.0"), 10_000),
                (HealthEvent::MainWindowFailure, 15_000),
                (launch("0.2.0"), 20_000),
            ],
        );
        assert_eq!(state.blocked, ["0.2.0"]);
        assert!(state.trial.is_none());
        assert_eq!(
            actions.last(),
            Some(&HealthAction::Blocked {
                version: "0.2.0".into(),
                previous: Some("0.1.0".into())
            })
        );
    }

    #[test]
    fn a_crash_without_a_clean_exit_counts_as_a_failed_run() {
        let (state, _) = apply(
            installed(),
            &[
                (launch("0.2.0"), 0),
                (launch("0.2.0"), 10_000),
                (launch("0.2.0"), 20_000),
            ],
        );
        assert_eq!(state.blocked, ["0.2.0"]);
    }

    #[test]
    fn quitting_normally_is_not_a_failure() {
        let (state, actions) = apply(
            installed(),
            &[
                (launch("0.2.0"), 0),
                (HealthEvent::CleanExit, 5_000),
                (launch("0.2.0"), 10_000),
                (HealthEvent::CleanExit, 15_000),
                (launch("0.2.0"), 20_000),
                (HealthEvent::CleanExit, 25_000),
                (launch("0.2.0"), 30_000),
            ],
        );
        assert!(state.blocked.is_empty());
        assert_eq!(state.trial.unwrap().failed_runs, 0);
        assert_eq!(actions.len(), 1, "only TrialStarted");
    }

    #[test]
    fn one_failed_run_followed_by_a_healthy_run_does_not_block() {
        let (state, actions) = apply(
            installed(),
            &[
                (launch("0.2.0"), 0),
                (HealthEvent::MainWindowFailure, 1_000),
                (launch("0.2.0"), 10_000),
                (HealthEvent::FirstFrame, 11_000),
                (HealthEvent::Tick, 71_000),
            ],
        );
        assert!(state.blocked.is_empty() && state.trial.is_none());
        assert_eq!(
            actions.last(),
            Some(&HealthAction::Healthy {
                version: "0.2.0".into()
            })
        );
    }

    #[test]
    fn a_failure_is_counted_once_per_run() {
        let state = apply(
            installed(),
            &[
                (launch("0.2.0"), 0),
                (HealthEvent::MainWindowFailure, 1_000),
                (HealthEvent::MainWindowFailure, 2_000),
            ],
        )
        .0;
        assert_eq!(state.trial.unwrap().failed_runs, 1);
    }

    #[test]
    fn a_newer_update_replaces_a_running_trial() {
        let state = apply(
            installed(),
            &[(launch("0.2.0"), 0), (launch("0.3.0"), 10_000)],
        )
        .0;
        let trial = state.trial.unwrap();
        assert_eq!(
            (
                trial.version.as_str(),
                trial.previous.as_deref(),
                trial.failed_runs
            ),
            ("0.3.0", Some("0.2.0"), 0)
        );
    }

    #[test]
    fn a_clock_that_moves_backwards_never_heals_early() {
        let state = apply(
            installed(),
            &[
                (launch("0.2.0"), 0),
                (HealthEvent::FirstFrame, 500_000),
                (HealthEvent::Tick, 1_000),
            ],
        )
        .0;
        assert!(state.trial.is_some());
    }

    #[test]
    fn events_without_a_trial_change_nothing() {
        let state = installed();
        for event in [
            HealthEvent::FirstFrame,
            HealthEvent::MainWindowFailure,
            HealthEvent::CleanExit,
            HealthEvent::Tick,
        ] {
            let (next, actions) = step(state.clone(), &event, 1_000);
            assert_eq!(next, state);
            assert!(actions.is_empty());
        }
    }

    #[test]
    fn the_state_survives_a_round_trip_through_json() {
        let state = apply(
            installed(),
            &[(launch("0.2.0"), 0), (HealthEvent::FirstFrame, 1_000)],
        )
        .0;
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(serde_json::from_str::<HealthState>(&json).unwrap(), state);
    }
}
