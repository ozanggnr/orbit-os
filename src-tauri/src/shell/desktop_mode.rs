//! Pure rules for "Use Orbit as my desktop" (UI-8b, ADR-0039): which window mode applies, when the taskbar
//! may be hidden, and what a close or minimise request does in each mode. No window, no thread; the
//! controller feeds these functions and `desktop_win` carries the answers out.

use super::{DesktopChoice, WindowMode};

/// What `WindowModeChoice::Auto` means. A new install has not answered the first-run question yet, so
/// it gets a normal window. An install from before the question (onboarding already done, no answer) keeps
/// the desktop layer it always had, but the taskbar setting stays off until the owner turns it on.
pub fn auto_is_desktop(choice: DesktopChoice, onboarding_completed: bool) -> bool {
    match choice {
        DesktopChoice::Desktop => true,
        DesktopChoice::Window => false,
        DesktopChoice::Unset => onboarding_completed,
    }
}

/// True for the modes that cover the screen (everything except the normal window).
pub fn is_desktop_mode(mode: WindowMode) -> bool {
    mode != WindowMode::Floating
}

/// The taskbar may be switched to auto-hide only when the owner asked for it, the window covers the screen,
/// safe mode is off and the main window has drawn its first healthy frame. A failed start never gets here.
pub fn taskbar_wanted(
    hide_setting: bool,
    mode: WindowMode,
    is_safe_mode: bool,
    is_ready: bool,
) -> bool {
    hide_setting && is_desktop_mode(mode) && !is_safe_mode && is_ready
}

/// What Alt+F4 or WM_CLOSE on the main window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAction {
    /// A normal window: closing it ends the app (so safe mode can always be left).
    Quit,
    /// Desktop mode: ignored beyond dropping back to the resting state. Only Exit quits.
    Ignore,
}

pub fn close_action(mode: WindowMode) -> CloseAction {
    if is_desktop_mode(mode) {
        CloseAction::Ignore
    } else {
        CloseAction::Quit
    }
}

/// Desktop mode swallows the minimise command (SC_MINIMIZE); a normal window minimises as usual.
pub fn blocks_minimise(mode: WindowMode) -> bool {
    is_desktop_mode(mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_install_gets_a_window_until_it_answers() {
        assert!(!auto_is_desktop(DesktopChoice::Unset, false));
        assert!(auto_is_desktop(DesktopChoice::Desktop, false));
        assert!(!auto_is_desktop(DesktopChoice::Window, true));
    }

    #[test]
    fn an_install_from_before_the_question_keeps_its_layer() {
        assert!(auto_is_desktop(DesktopChoice::Unset, true));
    }

    #[test]
    fn the_taskbar_needs_every_condition() {
        let bottom = WindowMode::DesktopBottom;
        assert!(taskbar_wanted(true, bottom, false, true));
        assert!(!taskbar_wanted(false, bottom, false, true));
        assert!(!taskbar_wanted(true, WindowMode::Floating, false, true));
        assert!(!taskbar_wanted(true, bottom, true, true));
        assert!(!taskbar_wanted(true, bottom, false, false));
    }

    #[test]
    fn close_and_minimise_depend_on_the_mode() {
        assert_eq!(close_action(WindowMode::DesktopBottom), CloseAction::Ignore);
        assert_eq!(
            close_action(WindowMode::DesktopWorkerw),
            CloseAction::Ignore
        );
        assert_eq!(close_action(WindowMode::Floating), CloseAction::Quit);
        assert!(blocks_minimise(WindowMode::DesktopBottom));
        assert!(!blocks_minimise(WindowMode::Floating));
    }
}
