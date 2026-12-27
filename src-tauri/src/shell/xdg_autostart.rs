//! Linux autostart: `~/.config/autostart/orbit-os.desktop` (XDG Autostart specification) behind
//! `AutostartEntry`. The consent rules are the same as on Windows and live in `autostart.rs`; this file
//! only writes and removes the one file. It uses the standard library only, so it is tested on every platform.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::autostart::AutostartEntry;

pub const FILE_NAME: &str = "orbit-os.desktop";

/// The file text. The program path is quoted so a path with spaces stays one argument, and `%` is doubled
/// because it starts a field code. A path with a line break cannot be written safely and is refused.
pub fn render(exe: &Path) -> Result<String, String> {
    let path = exe.to_str().ok_or("the program path is not text")?;
    if path.contains(['\n', '\r', '\0']) {
        return Err("the program path has a control character".to_owned());
    }
    let mut quoted = String::with_capacity(path.len() + 2);
    quoted.push('"');
    for c in path.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=Orbit OS\nComment=Orbital launcher\nExec={quoted}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    ))
}

/// `$XDG_CONFIG_HOME` or `$HOME/.config`, both only when absolute.
pub fn config_dir(xdg_config_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    let absolute = |value: &str| Path::new(value).is_absolute().then(|| PathBuf::from(value));
    xdg_config_home
        .filter(|v| !v.is_empty())
        .and_then(absolute)
        .or_else(|| {
            home.filter(|v| !v.is_empty())
                .and_then(absolute)
                .map(|h| h.join(".config"))
        })
}

/// The program that login should start: the AppImage file when running from one (its mount point is
/// temporary), else the running executable.
pub fn launch_target(appimage: Option<&str>, current_exe: PathBuf) -> PathBuf {
    appimage
        .filter(|path| Path::new(path).is_absolute())
        .map_or(current_exe, PathBuf::from)
}

/// The entry for this user and this program, from the environment.
pub fn from_environment() -> Result<XdgAutostartEntry, String> {
    let exe = std::env::current_exe().map_err(|_| "the program path is unknown".to_owned())?;
    let target = launch_target(std::env::var("APPIMAGE").ok().as_deref(), exe);
    let dir = config_dir(
        std::env::var("XDG_CONFIG_HOME").ok().as_deref(),
        std::env::var("HOME").ok().as_deref(),
    )
    .ok_or("no per-user config folder")?;
    Ok(XdgAutostartEntry::new(&dir, target))
}

pub struct XdgAutostartEntry {
    file: PathBuf,
    exe: PathBuf,
}

impl XdgAutostartEntry {
    pub fn new(config_dir: &Path, exe: PathBuf) -> Self {
        Self {
            file: config_dir.join("autostart").join(FILE_NAME),
            exe,
        }
    }
}

impl AutostartEntry for XdgAutostartEntry {
    fn enable(&self) -> Result<(), String> {
        let text = render(&self.exe)?;
        let folder = self.file.parent().ok_or("no folder")?;
        fs::create_dir_all(folder)
            .map_err(|_| "could not create the autostart folder".to_owned())?;
        fs::write(&self.file, text).map_err(|_| "could not write the autostart file".to_owned())
    }

    fn disable(&self) -> Result<(), String> {
        match fs::remove_file(&self.file) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(_) => Err("could not remove the autostart file".to_owned()),
        }
    }

    fn is_enabled(&self) -> Result<bool, String> {
        match fs::read_to_string(&self.file) {
            Ok(text) => Ok(!text.lines().any(|line| line.trim() == "Hidden=true")),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(_) => Err("could not read the autostart file".to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn scratch() -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("orbit-xdg-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch folder");
        dir
    }

    #[test]
    fn the_program_path_is_quoted_and_escaped() {
        let text = render(Path::new("/opt/Orbit OS/orbit-os")).expect("render");
        assert!(text.contains("Exec=\"/opt/Orbit OS/orbit-os\"\n"));
        let hostile = render(Path::new("/tmp/a\"b$c`d\\e%f")).expect("render");
        assert!(hostile.contains(r#"Exec="/tmp/a\"b\$c\`d\\e%%f""#));
    }

    #[test]
    fn a_path_with_a_line_break_is_refused() {
        assert!(render(Path::new("/tmp/a\nExec=evil")).is_err());
    }

    // Absolute paths here are Unix paths.
    #[cfg(unix)]
    #[test]
    fn the_config_folder_follows_xdg_and_ignores_relative_values() {
        assert_eq!(
            config_dir(Some("/cfg"), Some("/home/u")),
            Some(PathBuf::from("/cfg"))
        );
        assert_eq!(
            config_dir(None, Some("/home/u")),
            Some(PathBuf::from("/home/u/.config"))
        );
        assert_eq!(
            config_dir(Some("relative"), Some("/home/u")),
            Some(PathBuf::from("/home/u/.config"))
        );
        assert_eq!(config_dir(Some(""), None), None);
        assert_eq!(config_dir(None, Some("home")), None);
    }

    // Absolute paths here are Unix paths.
    #[cfg(unix)]
    #[test]
    fn an_appimage_is_started_by_its_file_not_its_temporary_mount() {
        let exe = PathBuf::from("/tmp/.mount_abc/usr/bin/orbit-os");
        assert_eq!(
            launch_target(Some("/home/u/Orbit-OS.AppImage"), exe.clone()),
            PathBuf::from("/home/u/Orbit-OS.AppImage")
        );
        assert_eq!(launch_target(Some("relative.AppImage"), exe.clone()), exe);
        assert_eq!(launch_target(None, exe.clone()), exe);
    }

    #[test]
    fn enable_disable_and_status_follow_the_file() {
        let dir = scratch();
        let entry = XdgAutostartEntry::new(&dir, PathBuf::from("/opt/orbit-os"));
        assert_eq!(entry.is_enabled(), Ok(false));
        entry.enable().expect("enable");
        assert_eq!(entry.is_enabled(), Ok(true));
        assert!(dir.join("autostart").join(FILE_NAME).is_file());
        entry.disable().expect("disable");
        assert_eq!(entry.is_enabled(), Ok(false));
        entry.disable().expect("disable of a missing file");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_the_user_marked_hidden_counts_as_off() {
        let dir = scratch();
        let entry = XdgAutostartEntry::new(&dir, PathBuf::from("/opt/orbit-os"));
        entry.enable().expect("enable");
        let file = dir.join("autostart").join(FILE_NAME);
        let text = fs::read_to_string(&file).expect("read");
        fs::write(&file, format!("{text}Hidden=true\n")).expect("write");
        assert_eq!(entry.is_enabled(), Ok(false));
        let _ = fs::remove_dir_all(&dir);
    }
}
