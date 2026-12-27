//! Installed applications from `.desktop` files, their icons, and launching them.

use std::collections::HashSet;
use std::env;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::platform::desktop_entry::{self, DesktopEntry, FieldContext};
use crate::platform::{AppCatalog, AppEntry, IconSource, PlatformError};

/// Real files are a few KB. A bigger one is not a launcher.
const MAX_FILE_BYTES: u64 = 64 * 1024;
const MAX_FILES: usize = 6_000;
const MAX_FOLDER_DEPTH: usize = 4;
const MAX_ICON_BYTES: u64 = 2 * 1024 * 1024;
/// Largest first: the planet draws the icon at about 48 px and wants some room to scale down.
const ICON_SIZES: [&str; 6] = ["256x256", "128x128", "96x96", "64x64", "48x48", "scalable"];

pub struct Apps {
    data_dirs: Vec<PathBuf>,
    desktops: Vec<String>,
}

impl Apps {
    pub fn from_environment() -> Self {
        Self::new(
            super::data_dirs_from_environment(),
            super::current_desktops(),
        )
    }

    pub fn new(data_dirs: Vec<PathBuf>, desktops: Vec<String>) -> Self {
        Self {
            data_dirs,
            desktops,
        }
    }

    /// Every visible application, the user's folder first so its file wins over a system file of the same id.
    fn scan(&self) -> Vec<(String, PathBuf, DesktopEntry)> {
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        for dir in &self.data_dirs {
            let root = dir.join("applications");
            let mut files = Vec::new();
            collect_files(&root, &root, 0, &mut files);
            for (id, path) in files {
                if found.len() >= MAX_FILES || !seen.insert(id.clone()) {
                    continue;
                }
                let Some(entry) = read_entry(&path) else {
                    continue;
                };
                if desktop_entry::is_visible(&entry, &self.desktops) && !entry.needs_terminal {
                    found.push((id, path, entry));
                }
            }
        }
        found
    }

    fn find(&self, id: &str) -> Option<(PathBuf, DesktopEntry)> {
        if !is_valid_id(id) {
            return None;
        }
        self.data_dirs.iter().find_map(|dir| {
            let root = dir.join("applications");
            let mut files = Vec::new();
            collect_files(&root, &root, 0, &mut files);
            let (_, path) = files.into_iter().find(|(file_id, _)| file_id == id)?;
            let entry = read_entry(&path)?;
            Some((path, entry))
        })
    }
}

/// A desktop file id: `firefox.desktop`, or `kde-org.kate.desktop` for a file in a subfolder.
/// Nothing that could leave the applications folder.
fn is_valid_id(id: &str) -> bool {
    id.ends_with(".desktop")
        && id.len() <= 255
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
}

/// `.desktop` files below `root`, with their ids (`/` in the relative path becomes `-`).
fn collect_files(root: &Path, dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    if depth > MAX_FOLDER_DEPTH || out.len() >= MAX_FILES {
        return;
    }
    let Ok(read) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = read.flatten().collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_files(root, &path, depth + 1, out);
        } else if path.extension().is_some_and(|e| e == "desktop") {
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            let id = relative.to_string_lossy().replace('/', "-");
            if is_valid_id(&id) {
                out.push((id, path));
            }
        }
    }
}

fn read_entry(path: &Path) -> Option<DesktopEntry> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    desktop_entry::parse_entry(&fs::read_to_string(path).ok()?)
}

impl AppCatalog for Apps {
    fn list(&self) -> Result<Vec<AppEntry>, PlatformError> {
        let mut apps: Vec<AppEntry> = self
            .scan()
            .into_iter()
            .map(|(id, _, entry)| AppEntry {
                id,
                name: entry.name,
            })
            .collect();
        apps.sort_by_key(|app| app.name.to_lowercase());
        Ok(apps)
    }

    fn launch(&self, id: &str) -> Result<(), PlatformError> {
        let (path, entry) = self.find(id).ok_or(PlatformError::Refused)?;
        if !desktop_entry::is_visible(&entry, &self.desktops) || entry.needs_terminal {
            return Err(PlatformError::Refused);
        }
        let file_name = path.to_string_lossy();
        let context = FieldContext {
            name: &entry.name,
            icon: entry.icon.as_deref(),
            desktop_file: &file_name,
        };
        let argv = desktop_entry::exec_argv(&entry.exec, &context)
            .map_err(|_| PlatformError::UnsafeValue)?;
        spawn(&argv)
    }
}

/// Starts the program in its own session, with no input or output, from an argument list.
fn spawn(argv: &[String]) -> Result<(), PlatformError> {
    let program = argv.first().ok_or(PlatformError::UnsafeValue)?;
    let path = super::resolve_program(program, env::var_os("PATH").as_deref())
        .ok_or(PlatformError::MissingProgram)?;
    Command::new(path)
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(drop)
        .map_err(|_| PlatformError::Refused)
}

impl IconSource for Apps {
    fn png(&self, app_id: &str) -> Result<Vec<u8>, PlatformError> {
        let (_, entry) = self.find(app_id).ok_or(PlatformError::Refused)?;
        let icon = entry.icon.ok_or(PlatformError::Unsupported)?;
        let path = find_icon(&icon, &self.data_dirs).ok_or(PlatformError::Unsupported)?;
        let meta = fs::metadata(&path).map_err(|_| PlatformError::Refused)?;
        if meta.len() > MAX_ICON_BYTES {
            return Err(PlatformError::Refused);
        }
        let bytes = fs::read(&path).map_err(|_| PlatformError::Refused)?;
        // Only PNG goes to the frontend; anything else falls back to the monogram.
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Ok(bytes)
        } else {
            Err(PlatformError::Unsupported)
        }
    }
}

/// An absolute path, or a name looked up in `icons/<theme>/<size>/apps/` of each data folder and in
/// `pixmaps`. Only PNG files are used (a vector icon has no rasterizer here, so the monogram stands in).
fn find_icon(icon: &str, data_dirs: &[PathBuf]) -> Option<PathBuf> {
    if icon.contains('\0') {
        return None;
    }
    if icon.starts_with('/') {
        let path = PathBuf::from(icon);
        return (path.extension().is_some_and(|e| e == "png") && path.is_file()).then_some(path);
    }
    if !icon
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
    {
        return None;
    }
    let file = format!("{icon}.png");
    for size in ICON_SIZES {
        for dir in data_dirs {
            for theme in themes(&dir.join("icons")) {
                let candidate = theme.join(size).join("apps").join(&file);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    data_dirs
        .iter()
        .map(|dir| dir.join("pixmaps").join(&file))
        .find(|p| p.is_file())
}

/// `hicolor` first, then the other theme folders.
fn themes(icons: &Path) -> Vec<PathBuf> {
    let mut themes = vec![icons.join("hicolor")];
    if let Ok(read) = fs::read_dir(icons) {
        let mut others: Vec<_> = read
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n != "hicolor"))
            .collect();
        others.sort();
        themes.extend(others);
    }
    themes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn scratch() -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!("orbit-apps-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("user/applications")).expect("user folder");
        fs::create_dir_all(dir.join("system/applications/sub")).expect("system folder");
        dir
    }

    fn write(path: &Path, text: &str) {
        fs::write(path, text).expect("write");
    }

    fn entry(name: &str, extra: &str) -> String {
        format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true\n{extra}")
    }

    fn apps(dir: &Path) -> Apps {
        Apps::new(
            vec![dir.join("user"), dir.join("system")],
            vec!["GNOME".to_owned()],
        )
    }

    #[test]
    fn lists_visible_apps_sorted_and_the_user_folder_wins() {
        let dir = scratch();
        write(&dir.join("user/applications/b.desktop"), &entry("Beta", ""));
        write(
            &dir.join("system/applications/b.desktop"),
            &entry("Beta System", ""),
        );
        write(
            &dir.join("system/applications/a.desktop"),
            &entry("alpha", ""),
        );
        write(
            &dir.join("system/applications/hidden.desktop"),
            &entry("Hidden", "NoDisplay=true\n"),
        );
        write(
            &dir.join("system/applications/kde.desktop"),
            &entry("Kde", "OnlyShowIn=KDE;\n"),
        );
        write(
            &dir.join("system/applications/term.desktop"),
            &entry("Term", "Terminal=true\n"),
        );
        write(&dir.join("system/applications/readme.txt"), "x");
        write(
            &dir.join("system/applications/sub/c.desktop"),
            &entry("Gamma", ""),
        );
        let list = apps(&dir).list().expect("list");
        let names: Vec<_> = list.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["alpha", "Beta", "Gamma"]);
        assert!(list.iter().any(|a| a.id == "sub-c.desktop"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_oversized_desktop_file_is_ignored() {
        let dir = scratch();
        let big = entry("Big", &"#".repeat(70_000));
        write(&dir.join("system/applications/big.desktop"), &big);
        assert!(apps(&dir).list().expect("list").is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ids_that_could_leave_the_folder_are_refused() {
        let dir = scratch();
        let catalog = apps(&dir);
        for id in [
            "../x.desktop",
            "/etc/passwd",
            "a/b.desktop",
            ".hidden.desktop",
            "x",
            "x.desktop;rm",
            "",
        ] {
            assert_eq!(catalog.launch(id), Err(PlatformError::Refused), "{id}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hostile_exec_line_never_reaches_a_shell() {
        let dir = scratch();
        let marker = dir.join("pwned");
        let exec = format!(
            "Exec=true ; touch {} $(touch {}) `touch {}`",
            marker.display(),
            marker.display(),
            marker.display()
        );
        write(
            &dir.join("system/applications/evil.desktop"),
            &format!("[Desktop Entry]\nType=Application\nName=Evil\n{exec}\n"),
        );
        // \`true\` ignores its arguments, so the launch works, and nothing may create the marker file.
        let result = apps(&dir).launch("evil.desktop");
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!marker.exists(), "the Exec line was run by a shell");
        assert!(matches!(
            result,
            Ok(()) | Err(PlatformError::MissingProgram)
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_program_that_is_not_installed_is_reported_without_a_shell() {
        let dir = scratch();
        write(
            &dir.join("system/applications/gone.desktop"),
            "[Desktop Entry]\nType=Application\nName=Gone\nExec=definitely-not-installed-xyz %U\n",
        );
        assert_eq!(
            apps(&dir).launch("gone.desktop"),
            Err(PlatformError::MissingProgram)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hidden_app_cannot_be_launched_by_id() {
        let dir = scratch();
        write(
            &dir.join("system/applications/h.desktop"),
            &entry("H", "Hidden=true\n"),
        );
        assert_eq!(apps(&dir).launch("h.desktop"), Err(PlatformError::Refused));
        let _ = fs::remove_dir_all(&dir);
    }

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    #[test]
    fn icons_come_from_the_theme_folders_and_must_be_png() {
        let dir = scratch();
        write(
            &dir.join("system/applications/i.desktop"),
            &entry("I", "Icon=sample\n"),
        );
        fs::create_dir_all(dir.join("system/icons/hicolor/48x48/apps")).expect("icons");
        fs::create_dir_all(dir.join("system/icons/hicolor/256x256/apps")).expect("icons");
        write(
            &dir.join("system/icons/hicolor/48x48/apps/sample.png"),
            "small",
        );
        fs::write(
            dir.join("system/icons/hicolor/256x256/apps/sample.png"),
            PNG,
        )
        .expect("png");
        assert_eq!(apps(&dir).png("i.desktop").expect("icon"), PNG);
        // The largest size is tried first; a file that is not PNG falls back to the monogram.
        fs::write(
            dir.join("system/icons/hicolor/256x256/apps/sample.png"),
            b"not a png",
        )
        .expect("bad");
        assert_eq!(apps(&dir).png("i.desktop"), Err(PlatformError::Unsupported));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_icon_name_with_path_characters_is_not_looked_up() {
        assert_eq!(
            find_icon("../../etc/passwd", &[PathBuf::from("/usr/share")]),
            None
        );
        assert_eq!(find_icon("a b", &[PathBuf::from("/usr/share")]), None);
        assert_eq!(find_icon("/etc/passwd", &[]), None);
    }
}
