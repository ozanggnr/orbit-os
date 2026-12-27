//! Opt-in numeric diagnostics from the renderer (M10b-2).
//!
//! Off unless the process was started with `ORBIT_DIAG=1`. The report holds one enum (the frame tier) and a
//! few numbers, never a title, a name, a path or any content. It exists so that frame tiers and frame times
//! can be checked on the real release binary, which no browser test can do.

use serde::Deserialize;
use specta::Type;

use super::types::{IpcError, IpcErrorCode};

/// Largest value (milliseconds or frames) that is accepted. Anything above it is a broken probe.
const MAX_REPORTED: f64 = 100_000.0;
/// Largest epoch time that is accepted (the year 5138). A real clock is far below it.
const MAX_EPOCH_MS: f64 = 1.0e14;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DiagTier {
    Interacting,
    Resting,
    Hidden,
    Static,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiagReport {
    pub tier: DiagTier,
    /// Frames drawn during the second that this report covers.
    pub frames: u32,
    /// 95th percentile of the time between two frames, in milliseconds. Zero when fewer than two frames.
    pub frame_p95_ms: f64,
    /// Longest time between two frames of the second, in milliseconds.
    pub frame_max_ms: f64,
    /// 95th percentile of the time that drawing a frame took on the main thread, in milliseconds.
    pub render_p95_ms: f64,
    /// Longest engine step of the second, in milliseconds.
    pub step_max_ms: f64,
    /// Longest time from the first pointer move after a rest to the end of the first frame drawn
    /// after it, in milliseconds. Null when the second had no such wake.
    pub wake_ms: Option<f64>,
    /// When the first frame of the orbit was drawn, as Unix epoch milliseconds. Sent once, in the
    /// first report of a page; null in every other.
    pub first_frame_epoch_ms: Option<f64>,
}

impl DiagReport {
    /// Every number must be finite, not negative and not absurd.
    pub fn is_sane(&self) -> bool {
        [
            self.frame_p95_ms,
            self.frame_max_ms,
            self.render_p95_ms,
            self.step_max_ms,
        ]
        .iter()
        .chain(self.wake_ms.iter())
        .all(|value| value.is_finite() && (0.0..=MAX_REPORTED).contains(value))
            && self
                .first_frame_epoch_ms
                .is_none_or(|value| value.is_finite() && (0.0..=MAX_EPOCH_MS).contains(&value))
            && f64::from(self.frames) <= MAX_REPORTED
    }
}

pub fn is_enabled_in(value: Option<&str>) -> bool {
    value == Some("1")
}

fn is_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| is_enabled_in(std::env::var("ORBIT_DIAG").ok().as_deref()))
}

/// Tells the renderer whether diagnostics are on, and logs the report when they are.
/// Passing `None` only asks. With diagnostics off the report is dropped without being looked at.
#[tauri::command]
pub async fn diag_report(report: Option<DiagReport>) -> Result<bool, IpcError> {
    if !is_enabled() {
        return Ok(false);
    }
    if let Some(report) = report {
        if !report.is_sane() {
            return Err(IpcErrorCode::InvalidInput.into());
        }
        tracing::info!(
            tier = ?report.tier,
            frames = report.frames,
            frame_p95_ms = report.frame_p95_ms,
            frame_max_ms = report.frame_max_ms,
            render_p95_ms = report.render_p95_ms,
            step_max_ms = report.step_max_ms,
            wake_ms = report.wake_ms.unwrap_or(-1.0),
            first_frame_epoch_ms = report.first_frame_epoch_ms.unwrap_or(-1.0),
            "frame stats"
        );
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> DiagReport {
        DiagReport {
            tier: DiagTier::Interacting,
            frames: 60,
            frame_p95_ms: 16.7,
            frame_max_ms: 20.0,
            render_p95_ms: 1.2,
            step_max_ms: 0.4,
            wake_ms: None,
            first_frame_epoch_ms: None,
        }
    }

    #[test]
    fn only_the_exact_value_one_turns_diagnostics_on() {
        assert!(is_enabled_in(Some("1")));
        for off in [None, Some(""), Some("0"), Some("true"), Some("yes")] {
            assert!(!is_enabled_in(off), "{off:?}");
        }
    }

    #[test]
    fn the_wake_and_first_frame_numbers_are_checked_like_the_others() {
        let wake = DiagReport {
            wake_ms: Some(80.0),
            first_frame_epoch_ms: Some(1.78e12),
            ..report()
        };
        assert!(wake.is_sane());
        for bad in [f64::NAN, -1.0, 1.0e9] {
            assert!(
                !DiagReport {
                    wake_ms: Some(bad),
                    ..report()
                }
                .is_sane(),
                "{bad}"
            );
        }
        for bad in [f64::INFINITY, -1.0, 1.0e15] {
            let broken = DiagReport {
                first_frame_epoch_ms: Some(bad),
                ..report()
            };
            assert!(!broken.is_sane(), "{bad}");
        }
    }

    #[test]
    fn a_report_with_a_broken_number_is_refused() {
        assert!(report().is_sane());
        for bad in [f64::NAN, f64::INFINITY, -1.0, 1.0e9] {
            let broken = DiagReport {
                render_p95_ms: bad,
                ..report()
            };
            assert!(!broken.is_sane(), "{bad}");
        }
        let too_many = DiagReport {
            frames: 1_000_000,
            ..report()
        };
        assert!(!too_many.is_sane());
    }

    #[test]
    fn the_wire_names_are_camel_case() {
        let json = r#"{"tier":"resting","frames":20,"frameP95Ms":50.1,"frameMaxMs":60.0,"renderP95Ms":0.8,"stepMaxMs":0.2}"#;
        let parsed: DiagReport = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.tier, DiagTier::Resting);
        assert_eq!(parsed.frames, 20);
        assert!(serde_json::from_str::<DiagReport>(r#"{"tier":"nonsense"}"#).is_err());
    }
}
