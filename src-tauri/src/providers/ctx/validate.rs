//! Checks of paths that the owner types into the settings, and the paths that come from the system.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::permissions::check_path_form;

/// Longest list of folders that one provider takes.
pub const MAX_PATHS: usize = 32;
/// Files of the skills folder that must never be read.
const FORBIDDEN_FILES: [&str; 2] = ["config.json", "config.json.bak"];

/// What the paths of a provider's configuration have to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PathKind {
    None,
    Folders,
    JsonFile,
}

/// Removes the `\\?\` prefix that canonicalize adds on Windows; many programs do not accept it.
pub fn simplify(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path.to_owned(),
    }
}

/// Returns the canonical paths, without duplicates. The error names the rule, never the path.
pub fn check_paths(kind: PathKind, paths: &[String]) -> Result<Vec<PathBuf>, &'static str> {
    let limit = match kind {
        PathKind::None => 0,
        PathKind::Folders => MAX_PATHS,
        PathKind::JsonFile => 1,
    };
    if paths.len() > limit {
        return Err("too many paths");
    }
    let mut checked: Vec<PathBuf> = Vec::new();
    for text in paths {
        let path = check_one(kind, Path::new(text.trim()))?;
        if !checked.contains(&path) {
            checked.push(path);
        }
    }
    Ok(checked)
}

fn canonical_home() -> Option<PathBuf> {
    let raw = if cfg!(windows) {
        env::var_os("USERPROFILE")
    } else {
        env::var_os("HOME")
    }?;
    fs::canonicalize(raw).ok().map(|p| simplify(&p))
}

fn system_directories() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(windows)]
    {
        for var in [
            "SystemRoot",
            "WINDIR",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramData",
        ] {
            if let Some(raw) = env::var_os(var) {
                let p = fs::canonicalize(&raw).unwrap_or_else(|_| PathBuf::from(raw));
                dirs.push(simplify(&p));
            }
        }
    }
    #[cfg(not(windows))]
    {
        for raw in [
            "/bin", "/sbin", "/usr", "/etc", "/sys", "/proc", "/dev", "/boot", "/lib", "/lib64",
            "/root", "/var", "/run",
        ] {
            let p = Path::new(raw);
            if p.exists() {
                dirs.push(fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));
            }
        }
    }
    dirs
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

fn is_within(path: &Path, ancestor: &Path) -> bool {
    if cfg!(windows) {
        let p = path.to_string_lossy().to_ascii_lowercase();
        let a = ancestor
            .to_string_lossy()
            .trim_end_matches('\\')
            .to_ascii_lowercase();
        p == a || p.starts_with(&format!("{a}\\"))
    } else {
        path == ancestor || path.starts_with(ancestor)
    }
}

fn check_restricted(
    kind: PathKind,
    resolved: &Path,
    home: Option<&Path>,
    sys_dirs: &[PathBuf],
) -> Result<(), &'static str> {
    if resolved.parent().is_none() {
        return Err("a whole drive is not allowed");
    }
    if kind == PathKind::Folders && home.is_some_and(|h| same_path(resolved, h)) {
        return Err("the home directory itself is not allowed");
    }
    if sys_dirs.iter().any(|sys| is_within(resolved, sys)) {
        return Err("system directories are not allowed");
    }
    Ok(())
}

fn check_one(kind: PathKind, path: &Path) -> Result<PathBuf, &'static str> {
    check_path_form(path).map_err(|_| "the path must be absolute and local, without '..'")?;
    let resolved = fs::canonicalize(path).map_err(|_| "the path does not exist")?;
    check_path_form(&resolved).map_err(|_| "the path leads to a network or device path")?;
    let simple = simplify(&resolved);
    let home = canonical_home();
    let sys_dirs = system_directories();
    check_restricted(kind, &simple, home.as_deref(), &sys_dirs)?;
    match kind {
        PathKind::Folders if !resolved.is_dir() => Err("the path is not a folder"),
        PathKind::JsonFile if !is_json_file(&resolved) => Err("the path is not a .json file"),
        _ => Ok(simple),
    }
}

fn is_json_file(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    path.is_file() && name.ends_with(".json") && !FORBIDDEN_FILES.contains(&name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn folders_must_exist_and_are_canonical_and_unique() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("a");
        fs::create_dir(&folder).unwrap();
        fs::write(dir.path().join("f"), "x").unwrap();

        let twice = [text(&folder), format!("  {}  ", text(&folder))];
        let checked = check_paths(PathKind::Folders, &twice).unwrap();
        assert_eq!(checked.len(), 1);
        assert!(!checked[0].to_string_lossy().starts_with(r"\\?\"));

        for bad in [
            "relative".to_owned(),
            text(&dir.path().join("missing")),
            text(&dir.path().join("f")),
            text(&folder.join("..")),
            r"\\server\share".to_owned(),
            if cfg!(windows) { r"C:\" } else { "/" }.to_owned(),
        ] {
            assert!(
                check_paths(PathKind::Folders, std::slice::from_ref(&bad)).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn home_directory_itself_and_system_directories_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let home = simplify(&fs::canonicalize(dir.path()).unwrap());
        let project = home.join("projects");
        let sys = home.join("Windows");
        let sys_sub = sys.join("System32");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&sys_sub).unwrap();

        assert_eq!(
            check_restricted(
                PathKind::Folders,
                &home,
                Some(&home),
                std::slice::from_ref(&sys)
            ),
            Err("the home directory itself is not allowed")
        );
        assert!(check_restricted(
            PathKind::Folders,
            &project,
            Some(&home),
            std::slice::from_ref(&sys)
        )
        .is_ok());
        assert_eq!(
            check_restricted(
                PathKind::Folders,
                &sys,
                Some(&home),
                std::slice::from_ref(&sys)
            ),
            Err("system directories are not allowed")
        );
        assert_eq!(
            check_restricted(PathKind::Folders, &sys_sub, Some(&home), &[sys]),
            Err("system directories are not allowed")
        );

        if let Some(real_home) = canonical_home() {
            assert!(check_paths(PathKind::Folders, &[text(&real_home)]).is_err());
        }
        if let Some(real_sys) = system_directories().into_iter().find(|p| p.is_dir()) {
            assert!(check_paths(PathKind::Folders, &[text(&real_sys)]).is_err());
        }
    }

    #[test]
    fn the_skills_file_is_json_and_never_the_config() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["cache.json", "config.json", "config.json.bak", "x.txt"] {
            fs::write(dir.path().join(name), "{}").unwrap();
        }
        let check = |name: &str| check_paths(PathKind::JsonFile, &[text(&dir.path().join(name))]);
        assert!(check("cache.json").is_ok());
        for name in ["config.json", "config.json.bak", "x.txt", ""] {
            assert!(check(name).is_err(), "{name}");
        }
        assert!(check_paths(PathKind::None, &["x".to_owned()]).is_err());
    }
}
