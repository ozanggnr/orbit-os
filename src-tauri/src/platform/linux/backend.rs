//! Which GDK display backend the app uses (ADR-0034). X11 is the baseline: the island and the dock need
//! window hints and an input shape that Wayland does not give a normal client. On a Wayland session this
//! means XWayland. `GDK_BACKEND` set by the user is never overridden.

use std::env;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The user set `GDK_BACKEND`; left as it is.
    UserSet,
    /// `GDK_BACKEND=x11` is set for this process.
    ForcedX11,
    /// No `DISPLAY` is available (a pure Wayland session without XWayland): GTK picks Wayland.
    NoX11Available,
}

impl Choice {
    /// A fixed text for the log: no values from the environment.
    pub fn describe(self) -> &'static str {
        match self {
            Self::UserSet => "display backend chosen by the user (GDK_BACKEND)",
            Self::ForcedX11 => "display backend x11 (XWayland on a Wayland session)",
            Self::NoX11Available => {
                "display backend wayland (no X server available), shell features limited"
            }
        }
    }
}

pub fn decide(gdk_backend: Option<&str>, display: Option<&str>) -> Choice {
    if gdk_backend.is_some_and(|v| !v.is_empty()) {
        Choice::UserSet
    } else if display.is_some_and(|v| !v.is_empty()) {
        Choice::ForcedX11
    } else {
        Choice::NoX11Available
    }
}

/// Call once, first thing in `main`, before any thread or GTK call.
pub fn apply() -> Choice {
    let choice = decide(
        env::var("GDK_BACKEND").ok().as_deref(),
        env::var("DISPLAY").ok().as_deref(),
    );
    if choice == Choice::ForcedX11 {
        env::set_var("GDK_BACKEND", "x11");
    }
    choice
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x11_is_the_default_when_a_display_exists() {
        assert_eq!(decide(None, Some(":0")), Choice::ForcedX11);
        assert_eq!(decide(Some(""), Some(":0")), Choice::ForcedX11);
    }

    #[test]
    fn a_user_choice_is_never_overridden() {
        assert_eq!(decide(Some("wayland"), Some(":0")), Choice::UserSet);
        assert_eq!(decide(Some("x11"), None), Choice::UserSet);
    }

    #[test]
    fn without_an_x_server_the_toolkit_decides() {
        assert_eq!(decide(None, None), Choice::NoX11Available);
        assert_eq!(decide(None, Some("")), Choice::NoX11Available);
    }
}
