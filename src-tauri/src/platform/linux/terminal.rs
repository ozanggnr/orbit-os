//! Opens a terminal in a folder. The terminal programs and the shape of their arguments are fixed;
//! the working folder is set on the process, not put into an argument.

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::platform::{PlatformError, TerminalLauncher, TerminalRun};

pub struct LinuxTerminal;

/// `(program, flag that precedes the command to run)`, in the order they are tried.
const TERMINALS: [(&str, &str); 5] = [
    ("x-terminal-emulator", "-e"),
    ("gnome-terminal", "--"),
    ("konsole", "-e"),
    ("xfce4-terminal", "-x"),
    ("xterm", "-e"),
];

/// A session id is a lowercase UUID (checked by the caller as well).
fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.chars().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                matches!(c, '0'..='9' | 'a'..='f')
            }
        })
}

/// The `claude` program of a normal installation (`~/.local/bin`) or an absolute folder of PATH.
fn claude() -> Result<PathBuf, PlatformError> {
    let installed = env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/bin"));
    let on_path = env::var_os("PATH").unwrap_or_default();
    installed
        .into_iter()
        .chain(env::split_paths(&on_path))
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join("claude"))
        .find(|path| path.is_file())
        .ok_or(PlatformError::MissingProgram)
}

/// The arguments after the terminal's own program name.
fn arguments(flag: &str, run: Option<(&Path, &str)>) -> Vec<String> {
    match run {
        None => Vec::new(),
        Some((claude, session)) => vec![
            flag.to_owned(),
            claude.to_string_lossy().into_owned(),
            "--resume".to_owned(),
            session.to_owned(),
        ],
    }
}

impl TerminalLauncher for LinuxTerminal {
    fn open(&self, folder: &Path, run: TerminalRun) -> Result<(), PlatformError> {
        if !folder.is_absolute() || !folder.is_dir() {
            return Err(PlatformError::Refused);
        }
        let claude_run = match &run {
            TerminalRun::Shell => None,
            TerminalRun::ClaudeResume(session) => {
                if !is_uuid(session) {
                    return Err(PlatformError::UnsafeValue);
                }
                Some((claude()?, session.as_str()))
            }
        };
        let path = env::var_os("PATH");
        let (program, flag) = TERMINALS
            .iter()
            .find_map(|(name, flag)| {
                super::resolve_program(name, path.as_deref()).map(|p| (p, *flag))
            })
            .ok_or(PlatformError::MissingProgram)?;
        let extra = arguments(flag, claude_run.as_ref().map(|(p, s)| (p.as_path(), *s)));
        Command::new(program)
            .args(extra)
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
            .map_err(|_| PlatformError::Refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lowercase_uuids_are_session_ids() {
        assert!(is_uuid("123e4567-e89b-12d3-a456-426614174000"));
        for bad in [
            "",
            "123E4567-E89B-12D3-A456-426614174000",
            "123e4567-e89b-12d3-a456-42661417400;",
            "x; rm -rf /",
        ] {
            assert!(!is_uuid(bad), "{bad}");
        }
    }

    #[test]
    fn the_resume_arguments_have_a_fixed_shape() {
        let session = "123e4567-e89b-12d3-a456-426614174000";
        assert!(arguments("-e", None).is_empty());
        assert_eq!(
            arguments(
                "--",
                Some((Path::new("/home/u/.local/bin/claude"), session))
            ),
            ["--", "/home/u/.local/bin/claude", "--resume", session]
        );
    }

    #[test]
    fn a_bad_session_id_or_folder_is_refused_before_anything_starts() {
        assert_eq!(
            LinuxTerminal.open(Path::new("/"), TerminalRun::ClaudeResume("a; b".to_owned())),
            Err(PlatformError::UnsafeValue)
        );
        assert_eq!(
            LinuxTerminal.open(Path::new("relative"), TerminalRun::Shell),
            Err(PlatformError::Refused)
        );
    }
}
