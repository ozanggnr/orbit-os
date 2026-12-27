//! Command line flags. Full argv is parsed in an order-independent pass before dispatch (FIX-1).
//! Unknown flags and invalid values are rejected with a short static message that never echoes paths.

use std::fmt;
use std::path::{Path, PathBuf};

use super::WindowMode;

const SAFE: &str = "--safe";
const ENABLE_AUTOSTART: &str = "--enable-autostart";
const WINDOW_MODE: &str = "--window-mode";
const DATA_DIR: &str = "--data-dir";
const TOGGLE_OVERLAY: &str = "--toggle-overlay";
const TOGGLE_ISLAND: &str = "--toggle-island";
const QUIT: &str = "--quit";
/// Uninstaller cleanup mode: no window, no database, and it ends right after.
pub const CLEANUP: &str = "--cleanup";
/// Taskbar recovery mode: puts the taskbar back and ends. No window, no database (ADR-0039).
pub const RESTORE_TASKBAR: &str = "--restore-taskbar";

/// Standalone no-UI actions that run and exit before any window, database or single-instance setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandaloneAction {
    Cleanup,
    RestoreTaskbar,
}

/// What a second start asks the running copy to do. On Wayland a program cannot grab a global shortcut,
/// so the desktop's own keyboard settings run `orbit-os --toggle-overlay` instead. A first start ignores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteCommand {
    ToggleOverlay,
    ToggleIsland,
    /// Ends the running copy (ADR-0039). A first start with `--quit` has nothing to end and exits at once.
    Quit,
}

/// Static CLI parse errors. Never echo raw arguments or paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    UnknownFlag,
    InvalidValue(&'static str),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFlag => f.write_str("unknown command-line flag"),
            Self::InvalidValue(flag) => write!(f, "invalid or missing value for {flag}"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchFlags {
    pub safe: bool,
    pub enable_autostart: bool,
    pub window_mode: Option<WindowMode>,
    /// Replaces the app data directory (database, boot file, logs, WebView2 profile). Absolute
    /// paths only. The end-to-end run uses it to stay away from the owner's data.
    pub data_dir: Option<PathBuf>,
    /// No-UI action (`--cleanup`, `--restore-taskbar`) recognized regardless of argument order.
    pub action: Option<StandaloneAction>,
    /// The last of `--toggle-overlay`, `--toggle-island` and `--quit`.
    pub command: Option<RemoteCommand>,
    /// Arguments that were not understood (tolerant `parse` only). Only the count is kept, for the log.
    pub ignored: usize,
}

/// Strict CLI parser for process startup: parses all arguments regardless of position and rejects
/// unknown flags or malformed values with a short static error (never echoing paths).
pub fn parse_cli<I>(args: I, autostart_env: Option<&str>) -> Result<LaunchFlags, ParseError>
where
    I: IntoIterator<Item = String>,
{
    parse_inner(args, autostart_env, true)
}

/// Tolerant parser for forwarded second-instance arguments where unknown arguments are counted and ignored.
pub fn parse<I>(args: I, autostart_env: Option<&str>) -> LaunchFlags
where
    I: IntoIterator<Item = String>,
{
    parse_inner(args, autostart_env, false).unwrap_or_default()
}

fn parse_inner<I>(
    args: I,
    autostart_env: Option<&str>,
    strict: bool,
) -> Result<LaunchFlags, ParseError>
where
    I: IntoIterator<Item = String>,
{
    let mut flags = LaunchFlags {
        enable_autostart: autostart_env == Some("1"),
        ..LaunchFlags::default()
    };
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
            None => (arg, None),
        };
        let takes_value = name == WINDOW_MODE || name == DATA_DIR;
        // A following flag is not a value: `--window-mode --safe` must still turn safe mode on.
        let value = match inline {
            None if takes_value => args.next_if(|next| !next.starts_with("--")),
            inline => inline,
        };
        match apply_flag(&mut flags, &name, value) {
            Ok(()) => {}
            Err(error) if strict => return Err(error),
            Err(_) => flags.ignored += 1,
        }
    }
    Ok(flags)
}

fn apply_flag(
    flags: &mut LaunchFlags,
    name: &str,
    value: Option<String>,
) -> Result<(), ParseError> {
    match (name, value) {
        (SAFE, None) => flags.safe = true,
        (CLEANUP, None) => flags.action = Some(StandaloneAction::Cleanup),
        (RESTORE_TASKBAR, None) => flags.action = Some(StandaloneAction::RestoreTaskbar),
        (TOGGLE_OVERLAY, None) => flags.command = Some(RemoteCommand::ToggleOverlay),
        (TOGGLE_ISLAND, None) => flags.command = Some(RemoteCommand::ToggleIsland),
        (QUIT, None) => flags.command = Some(RemoteCommand::Quit),
        (ENABLE_AUTOSTART, None) => flags.enable_autostart = true,
        (WINDOW_MODE, Some(value)) if WindowMode::from_name(&value).is_some() => {
            flags.window_mode = WindowMode::from_name(&value);
        }
        (DATA_DIR, Some(value)) if Path::new(&value).is_absolute() => {
            flags.data_dir = Some(value.into());
        }
        (WINDOW_MODE, _) => return Err(ParseError::InvalidValue(WINDOW_MODE)),
        (DATA_DIR, _) => return Err(ParseError::InvalidValue(DATA_DIR)),
        (SAFE, Some(_)) => return Err(ParseError::InvalidValue(SAFE)),
        (CLEANUP, Some(_)) => return Err(ParseError::InvalidValue(CLEANUP)),
        (RESTORE_TASKBAR, Some(_)) => return Err(ParseError::InvalidValue(RESTORE_TASKBAR)),
        (TOGGLE_OVERLAY, Some(_)) => return Err(ParseError::InvalidValue(TOGGLE_OVERLAY)),
        (TOGGLE_ISLAND, Some(_)) => return Err(ParseError::InvalidValue(TOGGLE_ISLAND)),
        (QUIT, Some(_)) => return Err(ParseError::InvalidValue(QUIT)),
        (ENABLE_AUTOSTART, Some(_)) => return Err(ParseError::InvalidValue(ENABLE_AUTOSTART)),
        _ => return Err(ParseError::UnknownFlag),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(args: &[&str]) -> LaunchFlags {
        parse(args.iter().map(|arg| (*arg).to_owned()), None)
    }

    fn strict(args: &[&str]) -> Result<LaunchFlags, ParseError> {
        parse_cli(args.iter().map(|arg| (*arg).to_owned()), None)
    }

    #[test]
    fn no_arguments_mean_defaults() {
        assert_eq!(flags(&[]), LaunchFlags::default());
        assert_eq!(strict(&[]), Ok(LaunchFlags::default()));
    }

    #[test]
    fn every_flag_is_understood() {
        let data_dir = std::env::temp_dir();
        let parsed = strict(&[
            "--safe",
            "--enable-autostart",
            "--window-mode=desktop-workerw",
            "--data-dir",
            data_dir.to_str().unwrap(),
        ])
        .unwrap();
        assert_eq!(
            parsed,
            LaunchFlags {
                safe: true,
                enable_autostart: true,
                window_mode: Some(WindowMode::DesktopWorkerw),
                data_dir: Some(data_dir),
                action: None,
                command: None,
                ignored: 0,
            }
        );
    }

    #[test]
    fn every_mode_and_action_flag_is_order_independent_with_data_dir() {
        let dir = std::env::temp_dir();
        let dir_str = dir.to_str().unwrap();
        let inline = format!("--data-dir={dir_str}");

        type FlagCheck = fn(&LaunchFlags) -> bool;
        let cases: &[(&str, FlagCheck)] = &[
            ("--restore-taskbar", |f| {
                f.action == Some(StandaloneAction::RestoreTaskbar)
            }),
            ("--cleanup", |f| f.action == Some(StandaloneAction::Cleanup)),
            ("--quit", |f| f.command == Some(RemoteCommand::Quit)),
            ("--toggle-overlay", |f| {
                f.command == Some(RemoteCommand::ToggleOverlay)
            }),
            ("--toggle-island", |f| {
                f.command == Some(RemoteCommand::ToggleIsland)
            }),
            ("--safe", |f| f.safe),
            ("--enable-autostart", |f| f.enable_autostart),
        ];

        for &(flag, check) in cases {
            for argv in [
                vec![flag, "--data-dir", dir_str],
                vec!["--data-dir", dir_str, flag],
                vec![flag, &inline],
                vec![&inline, flag],
            ] {
                let parsed = strict(&argv).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
                assert_eq!(parsed.data_dir.as_deref(), Some(dir.as_path()), "{argv:?}");
                assert!(check(&parsed), "flag check failed for {argv:?}: {parsed:?}");
            }
        }

        // Also check --window-mode before and after --data-dir.
        for argv in [
            vec!["--window-mode", "floating", "--data-dir", dir_str],
            vec!["--data-dir", dir_str, "--window-mode", "floating"],
            vec!["--data-dir", dir_str, "--window-mode=floating"],
        ] {
            let parsed = strict(&argv).unwrap();
            assert_eq!(parsed.data_dir.as_deref(), Some(dir.as_path()));
            assert_eq!(parsed.window_mode, Some(WindowMode::Floating));
        }
    }

    #[test]
    fn strict_parse_rejects_unknown_flags_and_never_echoes_paths() {
        let secret_path = "C:\\Users\\alice\\secret-folder";
        let err = strict(&["--bogus-flag", "--data-dir", secret_path]).unwrap_err();
        assert_eq!(err, ParseError::UnknownFlag);
        let msg = err.to_string();
        assert!(!msg.contains("bogus"));
        assert!(!msg.contains("alice"));
        assert!(!msg.contains("secret"));

        let bad_dir = strict(&["--data-dir", "relative/secret/path"]).unwrap_err();
        assert_eq!(bad_dir, ParseError::InvalidValue(DATA_DIR));
        assert!(!bad_dir.to_string().contains("secret"));

        assert_eq!(
            strict(&["--restore-taskbar=1"]).unwrap_err(),
            ParseError::InvalidValue(RESTORE_TASKBAR)
        );
        assert_eq!(
            strict(&["--cleanup=1"]).unwrap_err(),
            ParseError::InvalidValue(CLEANUP)
        );
        assert_eq!(
            strict(&["stray-positional"]).unwrap_err(),
            ParseError::UnknownFlag
        );
    }

    #[test]
    fn duplicate_flags_are_deterministic_and_last_value_wins() {
        let dir_a = std::env::temp_dir();
        let dir_b = dir_a.join("orbit-second");
        let parsed = strict(&[
            "--safe",
            "--safe",
            "--data-dir",
            dir_a.to_str().unwrap(),
            "--data-dir",
            dir_b.to_str().unwrap(),
            "--window-mode",
            "floating",
            "--window-mode",
            "desktop-bottom",
            "--toggle-island",
            "--toggle-overlay",
            "--cleanup",
            "--restore-taskbar",
        ])
        .unwrap();
        assert!(parsed.safe);
        assert_eq!(parsed.data_dir, Some(dir_b));
        assert_eq!(parsed.window_mode, Some(WindowMode::DesktopBottom));
        assert_eq!(parsed.command, Some(RemoteCommand::ToggleOverlay));
        assert_eq!(parsed.action, Some(StandaloneAction::RestoreTaskbar));
    }

    #[test]
    fn remote_commands_are_understood_and_the_last_one_wins() {
        assert_eq!(
            flags(&["--toggle-overlay"]).command,
            Some(RemoteCommand::ToggleOverlay)
        );
        assert_eq!(
            flags(&["--toggle-island"]).command,
            Some(RemoteCommand::ToggleIsland)
        );
        assert_eq!(
            flags(&["--toggle-island", "--toggle-overlay"]).command,
            Some(RemoteCommand::ToggleOverlay)
        );
        assert_eq!(flags(&["--quit"]).command, Some(RemoteCommand::Quit));
        assert_eq!(flags(&["--quit"]).ignored, 0);
        assert_eq!(flags(&["--toggle-overlay"]).ignored, 0);
        // A command with a value is not a command.
        assert_eq!(flags(&["--toggle-overlay=1"]).command, None);
        // Safe mode still wins next to a command.
        assert!(flags(&["--toggle-overlay", "--safe"]).safe);
    }

    #[test]
    fn the_window_mode_also_takes_a_separate_value() {
        let parsed = flags(&["--window-mode", "floating"]);
        assert_eq!(parsed.window_mode, Some(WindowMode::Floating));
    }

    #[test]
    fn tolerant_parse_ignores_bad_arguments_and_never_hides_safe_mode() {
        for args in [
            &["--window-mode", "--safe"][..],
            &["--window-mode=pink", "--safe"],
            &["--nope", "--safe"],
            &["--data-dir=relative", "--safe"],
            &["--safe", "stray"],
        ] {
            let parsed = flags(args);
            assert!(parsed.safe, "{args:?}");
            assert_eq!(parsed.ignored, 1, "{args:?}");
            assert_eq!((parsed.window_mode, parsed.data_dir), (None, None));
        }
    }

    #[test]
    fn the_autostart_variable_needs_the_exact_value() {
        assert!(parse([], Some("1")).enable_autostart);
        for value in [None, Some(""), Some("0"), Some("true")] {
            assert!(!parse([], value).enable_autostart);
        }
    }
}
