//! Decides whether drawing makes sense right now (the project plan §1.7). Pure; `runtime` collects the facts.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::window_state::ShellState;

/// Anything but `Visible` puts the frontend into the Hidden tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Visibility {
    Visible,
    Hidden,
    Minimized,
    /// The session is locked.
    Locked,
    /// Another app covers the whole screen (a game, a video, a presentation).
    FullscreenApp,
    /// Another window covers the whole shell window.
    Covered,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowFacts {
    pub is_foreground: bool,
    pub is_minimized: bool,
    pub is_fullscreen_app_active: bool,
    pub is_covered: bool,
    /// The desktop came to the front ("Show desktop") and hides the resting window.
    pub is_behind_desktop: bool,
}

pub fn visibility(state: ShellState, is_locked: bool, facts: WindowFacts) -> Visibility {
    // Only a resting window can be behind something.
    let is_behind = state == ShellState::Resting;
    if state == ShellState::Hidden {
        Visibility::Hidden
    } else if is_locked {
        Visibility::Locked
    } else if facts.is_minimized {
        Visibility::Minimized
    } else if is_behind && facts.is_fullscreen_app_active {
        Visibility::FullscreenApp
    } else if is_behind && facts.is_covered {
        Visibility::Covered
    } else {
        Visibility::Visible
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAR: WindowFacts = WindowFacts {
        is_foreground: false,
        is_minimized: false,
        is_fullscreen_app_active: false,
        is_covered: false,
        is_behind_desktop: false,
    };
    const BEHIND: WindowFacts = WindowFacts {
        is_fullscreen_app_active: true,
        is_covered: true,
        ..CLEAR
    };

    #[test]
    fn resting_reacts_to_everything_in_front() {
        let covered = WindowFacts {
            is_covered: true,
            ..CLEAR
        };
        let minimized = WindowFacts {
            is_minimized: true,
            ..CLEAR
        };
        let resting = |facts| visibility(ShellState::Resting, false, facts);
        assert_eq!(resting(CLEAR), Visibility::Visible);
        assert_eq!(resting(BEHIND), Visibility::FullscreenApp);
        assert_eq!(resting(covered), Visibility::Covered);
        assert_eq!(resting(minimized), Visibility::Minimized);
    }

    #[test]
    fn overlay_is_in_front_of_everything_but_the_lock_screen() {
        let overlay = |locked| visibility(ShellState::Overlay, locked, BEHIND);
        assert_eq!(overlay(false), Visibility::Visible);
        assert_eq!(overlay(true), Visibility::Locked);
    }

    #[test]
    fn a_hidden_window_is_hidden_whatever_else_is_true() {
        let hidden = visibility(ShellState::Hidden, true, CLEAR);
        assert_eq!(hidden, Visibility::Hidden);
    }
}
