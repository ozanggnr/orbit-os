//! The real sources of app discovery (UI-9a): the machine's Start Menu shortcuts, the shell's apps folder, the
//! registered application paths, the uninstall entries and the per-user programs folder. Everything is read only.
//! The decisions about what is listed are in `discovery`, which tests them with a fake of [`Sources`].

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use super::discovery::{Installed, Shortcut, Sources};
use super::registry::{self, Hive};
use super::{apps, com};
use crate::platform::AppEntry;

const APPS_FOLDER: &str = r"shell:AppsFolder";
const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
/// Programs of the current user live here, one folder per vendor or app.
const USER_PROGRAMS_DEPTH: usize = 2;
const USER_PROGRAMS_MAX_ENTRIES: usize = 500;

pub struct SystemSources;

/// `"C:\x\app.exe",0` or `C:\x\app.exe,1` becomes `C:\x\app.exe`.
fn program_from_icon_text(text: &str) -> Option<PathBuf> {
    let trimmed = text.trim();
    let unquoted = match trimmed.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => trimmed.rsplit_once(',').map_or(trimmed, |(path, _)| path),
    };
    let path = PathBuf::from(unquoted.trim());
    let is_exe = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"));
    (path.is_absolute() && is_exe).then_some(path)
}

/// Program files named by the user's programs folder, looked for two folders deep.
fn user_programs() -> Vec<PathBuf> {
    let Some(base) = env::var_os("LOCALAPPDATA") else {
        return Vec::new();
    };
    let mut queue = vec![(PathBuf::from(base).join("Programs"), 0usize)];
    let mut found = Vec::new();
    let mut index = 0;
    while index < queue.len() && found.len() < USER_PROGRAMS_MAX_ENTRIES {
        let (dir, depth) = queue[index].clone();
        index += 1;
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        for item in read.flatten() {
            let Ok(meta) = item.metadata() else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let path = item.path();
            if meta.is_dir() {
                if depth + 1 < USER_PROGRAMS_DEPTH {
                    queue.push((path, depth + 1));
                }
            } else if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            {
                found.push(path);
            }
        }
    }
    found
}

impl Sources for SystemSources {
    fn shell_apps(&self) -> Vec<AppEntry> {
        com::apps_in(APPS_FOLDER).unwrap_or_default()
    }

    fn shortcuts(&self) -> Vec<Shortcut> {
        apps::shortcut_files(&apps::start_menu_roots())
            .into_iter()
            .filter_map(|path| {
                let name = path.file_stem()?.to_string_lossy().into_owned();
                let resolved = com::shortcut_target(&path.to_string_lossy());
                let (target, args) = match resolved {
                    Some((target, args)) => (Some(PathBuf::from(target)), args),
                    None => (None, String::new()),
                };
                Some(Shortcut {
                    path,
                    name,
                    target,
                    args,
                })
            })
            .collect()
    }

    fn registered(&self) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for hive in [Hive::Machine, Hive::User] {
            for key in registry::sub_keys(hive, APP_PATHS) {
                if !key.to_ascii_lowercase().ends_with(".exe") {
                    continue;
                }
                let path = format!(r"{APP_PATHS}\{key}");
                if let Some(text) = registry::text_value(hive, &path, "") {
                    if let Some(exe) = program_from_icon_text(&text) {
                        found.push(exe);
                    }
                }
            }
        }
        found
    }

    fn installed(&self) -> Vec<Installed> {
        let mut found = Vec::new();
        for (hive, root) in [
            (Hive::Machine, UNINSTALL),
            (Hive::Machine, UNINSTALL_32),
            (Hive::User, UNINSTALL),
        ] {
            for key in registry::sub_keys(hive, root) {
                let path = format!(r"{root}\{key}");
                let Some(name) = registry::text_value(hive, &path, "DisplayName") else {
                    continue;
                };
                let exe = registry::text_value(hive, &path, "DisplayIcon")
                    .and_then(|text| program_from_icon_text(&text));
                if let Some(exe) = exe {
                    found.push(Installed { name, exe });
                }
            }
        }
        found
    }

    fn scanned(&self) -> Vec<PathBuf> {
        user_programs()
    }

    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn description(&self, _exe: &Path) -> Option<String> {
        // The name comes from the uninstall entry or from the file name; the file's own version text is not read.
        None
    }

    fn excluded_roots(&self) -> Vec<PathBuf> {
        env::var_os("SystemRoot")
            .map(|root| vec![PathBuf::from(root)])
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::program_from_icon_text;
    use std::path::PathBuf;

    #[test]
    fn icon_text_gives_the_program_path_without_quotes_or_icon_index() {
        let expected = Some(PathBuf::from(r"C:\Apps\Tool\tool.exe"));
        assert_eq!(
            program_from_icon_text(r#""C:\Apps\Tool\tool.exe",0"#),
            expected
        );
        assert_eq!(program_from_icon_text(r"C:\Apps\Tool\tool.exe,1"), expected);
        assert_eq!(program_from_icon_text(r"C:\Apps\Tool\tool.exe"), expected);
        assert_eq!(program_from_icon_text(r"C:\Apps\Tool\tool.ico"), None);
        assert_eq!(program_from_icon_text(r"tool.exe"), None);
        assert_eq!(program_from_icon_text(""), None);
    }
}
