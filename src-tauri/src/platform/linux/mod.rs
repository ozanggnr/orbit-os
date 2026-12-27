//! Linux adapters (M12a): installed apps from `.desktop` files, icons, `xdg-open` and a terminal.
//!
//! No call here goes through a shell. A program is started from an argument list (`Command`), and the
//! `Exec` line of a `.desktop` file is split by `desktop_entry::exec_argv`, which treats `;`, `$(...)` and
//! backticks as plain text.

mod apps;
mod backend;
mod opener;
mod terminal;
pub mod timezone;

pub use apps::Apps;
pub use backend::{apply as apply_display_backend, Choice as DisplayChoice};
pub use opener::XdgOpen;
pub use terminal::LinuxTerminal;

use std::env;
use std::path::{Path, PathBuf};

/// `XDG_DATA_HOME` (or `~/.local/share`) first, then `XDG_DATA_DIRS` (or the two standard folders).
/// Relative values are ignored, as the specification says.
pub fn data_dirs(
    data_home: Option<&str>,
    home: Option<&str>,
    data_dirs: Option<&str>,
) -> Vec<PathBuf> {
    let absolute = |value: &str| Path::new(value).is_absolute().then(|| PathBuf::from(value));
    let first = data_home
        .filter(|v| !v.is_empty())
        .and_then(absolute)
        .or_else(|| {
            home.filter(|v| !v.is_empty())
                .and_then(absolute)
                .map(|h| h.join(".local/share"))
        });
    let rest = data_dirs
        .filter(|v| !v.is_empty())
        .unwrap_or("/usr/local/share:/usr/share")
        .split(':')
        .filter_map(absolute);
    first.into_iter().chain(rest).collect()
}

/// The data folders of this session, from the environment.
pub fn data_dirs_from_environment() -> Vec<PathBuf> {
    data_dirs(
        env::var("XDG_DATA_HOME").ok().as_deref(),
        env::var("HOME").ok().as_deref(),
        env::var("XDG_DATA_DIRS").ok().as_deref(),
    )
}

/// `XDG_CURRENT_DESKTOP` is a colon-separated list such as `ubuntu:GNOME`.
pub fn current_desktops() -> Vec<String> {
    env::var("XDG_CURRENT_DESKTOP")
        .map(|value| {
            value
                .split(':')
                .filter(|p| !p.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// A program name found in an absolute folder of `PATH`, or an absolute path that is a file.
pub fn resolve_program(program: &str, path_variable: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    if program.contains('/') {
        let path = PathBuf::from(program);
        return (path.is_absolute() && path.is_file()).then_some(path);
    }
    env::split_paths(path_variable?)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(program))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_folders_follow_the_specification() {
        let dirs = data_dirs(None, Some("/home/u"), None);
        assert_eq!(
            dirs,
            [
                PathBuf::from("/home/u/.local/share"),
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share")
            ]
        );
        let custom = data_dirs(Some("/data"), Some("/home/u"), Some("/a:rel:/b"));
        assert_eq!(
            custom,
            [
                PathBuf::from("/data"),
                PathBuf::from("/a"),
                PathBuf::from("/b")
            ]
        );
    }

    #[test]
    fn a_relative_program_path_is_not_resolved() {
        assert_eq!(resolve_program("./evil", None), None);
        assert_eq!(resolve_program("bin/evil", None), None);
        assert_eq!(resolve_program("evil", None), None);
    }

    #[test]
    fn only_absolute_folders_of_path_are_searched() {
        let dir = std::env::temp_dir().join(format!("orbit-resolve-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        std::fs::write(dir.join("tool-x"), b"").expect("file");
        let joined = env::join_paths([Path::new("relative"), dir.as_path()]).expect("join");
        assert_eq!(
            resolve_program("tool-x", Some(&joined)),
            Some(dir.join("tool-x"))
        );
        let relative_only = env::join_paths([Path::new("relative")]).expect("join");
        assert_eq!(resolve_program("tool-x", Some(&relative_only)), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
