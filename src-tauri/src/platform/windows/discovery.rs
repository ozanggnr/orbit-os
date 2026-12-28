//! Which programs Orbit offers as apps (UI-9a). A program is often reachable in more than one way: a Start Menu
//! shortcut, the Store apps folder, a registered application path, an uninstall entry, or just a folder under
//! the install roots. A program that has no Start Menu shortcut (a per-user install, a shortcut that was
//! deleted) used to be missed because only the first two were read.
//!
//! This file is the pure part: it takes what each source found and decides what is listed. The real sources
//! (registry, shortcut files, folders) are behind [`Sources`]; tests use a fake and never touch the machine.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::platform::AppEntry;

/// A Start Menu shortcut with what it points to. `target` is `None` when the shortcut could not be resolved
/// (a Store app link, for example); such a shortcut is kept as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub path: PathBuf,
    pub name: String,
    pub target: Option<PathBuf>,
    pub args: String,
}

/// An uninstall entry that names a program file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    pub exe: PathBuf,
}

/// Everything discovery reads. One method per source, so a fake can answer each on its own.
pub trait Sources {
    /// Store apps and the other entries of the shell's apps folder: `(launch id, display name)`.
    fn shell_apps(&self) -> Vec<AppEntry>;
    fn shortcuts(&self) -> Vec<Shortcut>;
    /// Program files named by the registered application paths of the machine and of the user.
    fn registered(&self) -> Vec<PathBuf>;
    fn installed(&self) -> Vec<Installed>;
    /// Program files found by looking in the install roots (per-user programs and the program folders).
    fn scanned(&self) -> Vec<PathBuf>;
    fn is_file(&self, path: &Path) -> bool;
    /// The description the program file gives itself (its file version info).
    fn description(&self, exe: &Path) -> Option<String>;
    /// Folders whose programs are never apps (the Windows folder).
    fn excluded_roots(&self) -> Vec<PathBuf>;
}

/// Words that make a shortcut name something other than an app.
const JUNK_WORDS: [&str; 11] = [
    "uninstall",
    "uninstaller",
    "readme",
    "updater",
    "repair",
    "license",
    "licence",
    "eula",
    "changelog",
    "documentation",
    "manual",
];
const JUNK_NAME_PHRASES: [&str; 3] = ["release notes", "user guide", "help"];
/// Parts of a program file name that mark an uninstaller, updater, installer, crash handler or helper.
const JUNK_FILE_PARTS: [&str; 13] = [
    "unins",
    "uninstall",
    "update",
    "setup",
    "install",
    "crash",
    "helper",
    "proxy",
    "elevat",
    "service",
    "redist",
    "notification",
    "report",
];

fn words(name: &str) -> Vec<String> {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// True for a shortcut or entry that is a help page, readme, uninstaller or the like.
pub fn is_junk_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    let list = words(name);
    list.iter().any(|word| JUNK_WORDS.contains(&word.as_str()))
        || JUNK_NAME_PHRASES.iter().any(|phrase| {
            if phrase.contains(' ') {
                lower.contains(phrase)
            } else {
                list.iter().any(|word| word == phrase)
            }
        })
}

fn file_stem_lower(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// True for a program file that is not an app on its own.
pub fn is_junk_program(path: &Path) -> bool {
    let stem = file_stem_lower(path);
    JUNK_FILE_PARTS.iter().any(|part| stem.contains(part))
}

fn is_exe(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

/// One program reached in two ways has one key: the lower-case path and the lower-case arguments.
fn key(target: &Path, args: &str) -> (String, String) {
    (
        target.to_string_lossy().to_lowercase(),
        args.trim().to_lowercase(),
    )
}

fn is_under(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| path.starts_with(root))
}

/// A readable name for a program that gave none: `my-app_x64.exe` becomes `My App X64`.
pub fn name_from_file(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let spaced: String = stem
        .chars()
        .map(|c| if c == '-' || c == '_' { ' ' } else { c })
        .collect();
    let named: Vec<String> = spaced
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        })
        .collect();
    let joined = named.join(" ");
    (!joined.is_empty()).then_some(joined)
}

struct Listing {
    entries: Vec<AppEntry>,
    targets: HashSet<(String, String)>,
    names: HashSet<String>,
}

impl Listing {
    fn push_named(&mut self, id: String, name: String) {
        self.names.insert(name.trim().to_lowercase());
        self.entries.push(AppEntry { id, name });
    }
}

fn add_shortcuts(listing: &mut Listing, sources: &dyn Sources) {
    for shortcut in sources.shortcuts() {
        if is_junk_name(&shortcut.name) {
            continue;
        }
        if let Some(target) = &shortcut.target {
            if is_exe(target) && is_junk_program(target) {
                continue;
            }
            // The same program with the same arguments listed twice is one app. A program with different
            // arguments (a web app window, another profile) is its own app and keeps the shortcut's name.
            if !listing.targets.insert(key(target, &shortcut.args)) {
                continue;
            }
        }
        listing.push_named(shortcut.path.to_string_lossy().into_owned(), shortcut.name);
    }
}

fn add_program(
    listing: &mut Listing,
    sources: &dyn Sources,
    excluded: &[PathBuf],
    exe: &Path,
    given_name: Option<&str>,
) {
    if !is_exe(exe) || is_junk_program(exe) || is_under(exe, excluded) || !sources.is_file(exe) {
        return;
    }
    if listing.targets.contains(&key(exe, "")) {
        return;
    }
    let name = given_name
        .map(str::to_owned)
        .or_else(|| sources.description(exe))
        .filter(|name| !name.trim().is_empty())
        .or_else(|| name_from_file(exe));
    let Some(name) = name else {
        return;
    };
    if is_junk_name(&name) || listing.names.contains(&name.trim().to_lowercase()) {
        return;
    }
    listing.targets.insert(key(exe, ""));
    listing.push_named(exe.to_string_lossy().into_owned(), name);
}

/// The apps of the machine. Shortcuts come first and keep their own names; the Store apps follow; programs
/// that only the registry or a folder knows come last, and only when nothing above already reaches them.
pub fn discover(sources: &dyn Sources) -> Vec<AppEntry> {
    let excluded = sources.excluded_roots();
    let mut listing = Listing {
        entries: Vec::new(),
        targets: HashSet::new(),
        names: HashSet::new(),
    };
    add_shortcuts(&mut listing, sources);
    for app in sources.shell_apps() {
        if !is_junk_name(&app.name) {
            listing.push_named(app.id, app.name);
        }
    }
    for installed in sources.installed() {
        add_program(
            &mut listing,
            sources,
            &excluded,
            &installed.exe,
            Some(&installed.name),
        );
    }
    for exe in sources.registered() {
        add_program(&mut listing, sources, &excluded, &exe, None);
    }
    for exe in sources.scanned() {
        add_program(&mut listing, sources, &excluded, &exe, None);
    }
    listing.entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Fixture machine: paths are plain strings, nothing is read from the real one.
    #[derive(Default)]
    struct Fake {
        shell: Vec<AppEntry>,
        shortcuts: Vec<Shortcut>,
        registered: Vec<PathBuf>,
        installed: Vec<Installed>,
        scanned: Vec<PathBuf>,
        files: HashSet<PathBuf>,
        descriptions: HashMap<PathBuf, String>,
    }

    impl Fake {
        fn file(&mut self, path: &str) -> PathBuf {
            let path = PathBuf::from(path);
            self.files.insert(path.clone());
            path
        }
    }

    impl Sources for Fake {
        fn shell_apps(&self) -> Vec<AppEntry> {
            self.shell.clone()
        }
        fn shortcuts(&self) -> Vec<Shortcut> {
            self.shortcuts.clone()
        }
        fn registered(&self) -> Vec<PathBuf> {
            self.registered.clone()
        }
        fn installed(&self) -> Vec<Installed> {
            self.installed.clone()
        }
        fn scanned(&self) -> Vec<PathBuf> {
            self.scanned.clone()
        }
        fn is_file(&self, path: &Path) -> bool {
            self.files.contains(path)
        }
        fn description(&self, exe: &Path) -> Option<String> {
            self.descriptions.get(exe).cloned()
        }
        fn excluded_roots(&self) -> Vec<PathBuf> {
            vec![PathBuf::from(r"C:\Windows")]
        }
    }

    fn shortcut(name: &str, target: &str, args: &str) -> Shortcut {
        Shortcut {
            path: PathBuf::from(format!(r"C:\Start\{name}.lnk")),
            name: name.to_owned(),
            target: (!target.is_empty()).then(|| PathBuf::from(target)),
            args: args.to_owned(),
        }
    }

    fn names(entries: &[AppEntry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn a_per_user_install_without_a_shortcut_is_found_by_the_folder_scan() {
        let mut fake = Fake::default();
        let exe = fake.file(r"C:\Users\u\AppData\Local\Programs\Vendor\Browser\browser.exe");
        fake.descriptions
            .insert(exe.clone(), "Vendor Browser".to_owned());
        fake.scanned.push(exe.clone());
        let found = discover(&fake);
        assert_eq!(names(&found), ["Vendor Browser"]);
        assert_eq!(found[0].id, exe.to_string_lossy());
    }

    #[test]
    fn an_app_that_only_the_registered_paths_know_is_listed_with_its_own_description() {
        let mut fake = Fake::default();
        let exe = fake.file(r"C:\Program Files\Vendor\Browser\Application\browser.exe");
        fake.descriptions
            .insert(exe.clone(), "Vendor Browser".to_owned());
        fake.registered.push(exe);
        assert_eq!(names(&discover(&fake)), ["Vendor Browser"]);
    }

    #[test]
    fn a_program_without_a_description_gets_a_readable_name_from_its_file() {
        let mut fake = Fake::default();
        let exe = fake.file(r"C:\Tools\my-tool_x64.exe");
        fake.registered.push(exe);
        assert_eq!(names(&discover(&fake)), ["My Tool X64"]);
    }

    #[test]
    fn a_store_app_entry_is_kept() {
        let fake = Fake {
            shell: vec![AppEntry {
                id: "Vendor.Notes_abc!App".to_owned(),
                name: "Notes".to_owned(),
            }],
            ..Fake::default()
        };
        let found = discover(&fake);
        assert_eq!(found[0].id, "Vendor.Notes_abc!App");
        assert_eq!(names(&found), ["Notes"]);
    }

    #[test]
    fn one_program_reached_three_ways_is_listed_once_with_the_shortcut_name() {
        let mut fake = Fake::default();
        let exe = fake.file(r"C:\Program Files\Vendor\Browser\Application\browser.exe");
        fake.shortcuts
            .push(shortcut("Vendor Browser", exe.to_str().unwrap(), ""));
        fake.registered.push(exe.clone());
        fake.scanned.push(exe);
        let found = discover(&fake);
        assert_eq!(names(&found), ["Vendor Browser"]);
        assert!(found[0].id.ends_with("Vendor Browser.lnk"));
    }

    #[test]
    fn the_same_arguments_twice_are_one_app_but_other_arguments_are_another() {
        let mut fake = Fake::default();
        let exe = r"C:\Program Files\Vendor\Browser\Application\browser.exe";
        fake.shortcuts
            .push(shortcut("Web Mail", exe, "--app=https://mail.example"));
        fake.shortcuts
            .push(shortcut("Web Mail (2)", exe, "--APP=https://mail.example"));
        fake.shortcuts.push(shortcut(
            "Web Calendar",
            exe,
            "--app=https://calendar.example",
        ));
        assert_eq!(names(&discover(&fake)), ["Web Mail", "Web Calendar"]);
    }

    #[test]
    fn a_registered_program_with_the_name_of_a_listed_app_is_not_added_again() {
        let mut fake = Fake::default();
        fake.shell.push(AppEntry {
            id: "Vendor.Browser".to_owned(),
            name: "Vendor Browser".to_owned(),
        });
        let exe = fake.file(r"C:\Program Files\Vendor\Browser\browser.exe");
        fake.descriptions
            .insert(exe.clone(), "vendor browser".to_owned());
        fake.registered.push(exe);
        assert_eq!(discover(&fake).len(), 1);
    }

    #[test]
    fn uninstallers_updaters_help_and_readme_links_are_skipped() {
        let mut fake = Fake::default();
        for name in [
            "Uninstall Tool",
            "Tool Readme",
            "Tool Help",
            "Release Notes",
            "Tool Updater",
        ] {
            fake.shortcuts.push(shortcut(name, "", ""));
        }
        fake.shortcuts
            .push(shortcut("Tool", r"C:\Tool\unins000.exe", ""));
        let unins = fake.file(r"C:\Tool\unins000.exe");
        let updater = fake.file(r"C:\Tool\ToolUpdate.exe");
        let crash = fake.file(r"C:\Tool\crashpad_handler.exe");
        fake.registered.extend([unins, updater, crash]);
        fake.installed.push(Installed {
            name: "Tool Setup".to_owned(),
            exe: PathBuf::from(r"C:\Tool\setup.exe"),
        });
        assert!(discover(&fake).is_empty());
    }

    #[test]
    fn a_program_in_the_windows_folder_or_missing_from_disk_is_not_listed() {
        let mut fake = Fake::default();
        let system = fake.file(r"C:\Windows\System32\tool.exe");
        fake.registered.push(system);
        fake.registered.push(PathBuf::from(r"C:\Gone\gone.exe"));
        fake.registered.push(PathBuf::from(r"C:\Docs\guide.pdf"));
        assert!(discover(&fake).is_empty());
    }

    #[test]
    fn an_uninstall_entry_names_the_app_with_its_display_name() {
        let mut fake = Fake::default();
        let exe = fake.file(r"C:\Program Files\Vendor\Editor\editor.exe");
        fake.installed.push(Installed {
            name: "Vendor Editor".to_owned(),
            exe,
        });
        assert_eq!(names(&discover(&fake)), ["Vendor Editor"]);
    }

    #[test]
    fn the_name_helper_and_the_junk_rules_behave() {
        assert_eq!(
            name_from_file(Path::new(r"C:\a\b.exe")).as_deref(),
            Some("B")
        );
        assert!(is_junk_name("Uninstall Vendor Editor"));
        assert!(is_junk_name("Vendor Editor Help"));
        assert!(!is_junk_name("Helpful Notes"));
        assert!(is_junk_program(Path::new(r"C:\x\GoogleUpdate.exe")));
        assert!(!is_junk_program(Path::new(r"C:\x\editor.exe")));
    }
}
