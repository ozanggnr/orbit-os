//! Windows Terminal. The program and the shape of its arguments are fixed (ADR-0015).

use std::env;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::platform::{PlatformError, TerminalLauncher, TerminalRun};

pub struct WindowsTerminal;

/// `wt.exe -d <folder> [<claude.exe> --resume <id>]`.
fn arguments(folder: &Path, run: Option<(&Path, &str)>) -> Result<Vec<OsString>, PlatformError> {
    let mut arguments = vec![OsString::from("-d"), safe_value(folder.as_os_str())?];
    if let Some((claude, session)) = run {
        arguments.push(safe_value(claude.as_os_str())?);
        arguments.push("--resume".into());
        arguments.push(safe_value(OsStr::new(session))?);
    }
    Ok(arguments)
}

/// Windows Terminal reads `;` as the start of another command, even inside quotes.
fn safe_value(value: &OsStr) -> Result<OsString, PlatformError> {
    let text = value.to_string_lossy();
    if text.contains(';') || text.contains('"') || text.chars().any(char::is_control) {
        Err(PlatformError::UnsafeValue)
    } else {
        Ok(value.to_owned())
    }
}

/// The app execution alias of Windows Terminal. A search of PATH could find another `wt.exe`.
fn windows_terminal() -> Result<PathBuf, PlatformError> {
    let local = env::var_os("LOCALAPPDATA").ok_or(PlatformError::MissingProgram)?;
    let path = PathBuf::from(local).join(r"Microsoft\WindowsApps\wt.exe");
    // The alias is a reparse point that only `symlink_metadata` can read.
    path.symlink_metadata()
        .map(|_| path)
        .map_err(|_| PlatformError::MissingProgram)
}

/// The full path of `claude.exe`. A bare name would be looked up in the session folder first, so a
/// file there could run instead. A `.cmd` shim is refused: it would need the command interpreter.
fn claude() -> Result<PathBuf, PlatformError> {
    let installed = env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(r".local\bin"));
    let on_path = env::var_os("PATH").unwrap_or_default();
    installed
        .into_iter()
        .chain(env::split_paths(&on_path))
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join("claude.exe"))
        .find(|path| path.is_file())
        .ok_or(PlatformError::MissingProgram)
}

impl TerminalLauncher for WindowsTerminal {
    fn open(&self, folder: &Path, run: TerminalRun) -> Result<(), PlatformError> {
        let claude = match &run {
            TerminalRun::Shell => None,
            TerminalRun::ClaudeResume(session) => Some((claude()?, session.as_str())),
        };
        let run = claude.as_ref().map(|(path, id)| (path.as_path(), *id));
        Command::new(windows_terminal()?)
            .args(arguments(folder, run)?)
            .spawn()
            .map(drop)
            .map_err(|_| PlatformError::Refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_argument_shape_is_fixed() {
        let shell = arguments(Path::new(r"C:\a b"), None).unwrap();
        assert_eq!(shell, ["-d", r"C:\a b"]);
        let claude = Path::new(r"C:\bin\claude.exe");
        let resume = arguments(Path::new(r"C:\a"), Some((claude, "abc"))).unwrap();
        assert_eq!(
            resume,
            ["-d", r"C:\a", r"C:\bin\claude.exe", "--resume", "abc"]
        );
    }

    #[test]
    fn a_folder_cannot_add_a_command() {
        for folder in [r"C:\a;calc", "C:\\a\"b", "C:\\a\nb"] {
            assert_eq!(
                arguments(Path::new(folder), None),
                Err(PlatformError::UnsafeValue),
                "{folder}"
            );
        }
    }
}
