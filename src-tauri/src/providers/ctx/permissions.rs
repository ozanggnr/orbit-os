//! Declared permissions and the checks that enforce them. Anything not declared is denied.
//!
//! Providers are compiled into the app, so this is not a sandbox: it stops mistakes and path
//! tricks, and it makes each provider's reach reviewable. Providers must use the path returned by
//! `Ctx::authorize_path`, because that is the path that was checked.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf, Prefix};

use std::sync::Arc;

use super::super::r#trait::ProviderError;
use crate::platform::Host;

/// Programs that run arbitrary command text. A provider can never declare them.
const SHELL_PROGRAMS: [&str; 14] = [
    "bash",
    "cmd",
    "conhost",
    "cscript",
    "dash",
    "mshta",
    "powershell",
    "pwsh",
    "regsvr32",
    "rundll32",
    "sh",
    "wscript",
    "wsl",
    "zsh",
];

/// Ordered: each level includes the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FsAccess {
    /// Names, sizes and times only, never file content.
    Metadata,
    /// Metadata, plus at most this many bytes from the start and from the end of a file.
    Excerpt(u32),
    Read,
    Write,
}

/// Access to `root` and everything below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsPermission {
    pub root: PathBuf,
    pub access: FsAccess,
}

/// Something a provider may ask the operating system to do. Paths and ids are still validated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    ListApps,
    LaunchApp,
    /// Open an existing local folder with the default handler.
    OpenFolder,
    /// Show an existing local folder selected in the file manager.
    Reveal,
    /// Open a terminal in an existing local folder.
    Terminal,
    /// Resume a Claude Code session in a terminal.
    ClaudeResume,
    /// Write text to the clipboard. There is no way to read it.
    Clipboard,
    /// Open an allowlisted HTTPS URL in the default browser (M9 OAuth, meeting/task links).
    OpenHttpsUrl,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Permissions {
    pub capabilities: Vec<Capability>,
    pub fs: Vec<FsPermission>,
    /// Exact host names, HTTPS only. No wildcards, ports or IP addresses.
    pub hosts: Vec<String>,
    /// Absolute paths of executables.
    pub programs: Vec<PathBuf>,
}

/// One concrete access that an action needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccessRequest {
    Path { path: PathBuf, access: FsAccess },
    Host(String),
    Program(PathBuf),
    Capability(Capability),
}

impl Permissions {
    pub(crate) fn validate(&self) -> Result<(), String> {
        for permission in &self.fs {
            check_path_form(&permission.root)?;
            if permission.root.parent().is_none() {
                return Err("a file permission covers a whole drive".to_owned());
            }
        }
        for host in &self.hosts {
            if !is_valid_host(host) {
                return Err(format!("the host '{host}' is not an exact host name"));
            }
        }
        self.programs.iter().try_for_each(|p| check_program(p))
    }

    /// True when every declared permission is covered by `grant`.
    pub(crate) fn is_within(&self, grant: &Permissions) -> bool {
        let Ok(grant) = Ctx::new(grant.clone(), Arc::default()) else {
            return false;
        };
        self.capabilities
            .iter()
            .all(|c| grant.authorize_capability(*c).is_ok())
            && self
                .fs
                .iter()
                .all(|p| grant.authorize_path(&p.root, p.access).is_ok())
            && self.hosts.iter().all(|h| grant.authorize_host(h).is_ok())
            && self
                .programs
                .iter()
                .all(|p| grant.authorize_program(p).is_ok())
    }
}

/// What a provider gets for one call. Its roots and programs are resolved once, at registration,
/// so a link created later cannot move them somewhere else.
#[derive(Clone)]
pub struct Ctx {
    permissions: Permissions,
    pub(super) host: Arc<Host>,
    /// Held by every copy, so it lives as long as the blocking work that a copy was moved into.
    lease: Option<Arc<()>>,
    /// Test-only mapping from declared HTTPS host to local mock HTTP origin (`http://127.0.0.1:<port>`).
    #[cfg(test)]
    pub(super) test_endpoints: std::collections::BTreeMap<String, String>,
}

impl std::fmt::Debug for Ctx {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Ctx")
            .field("permissions", &self.permissions)
            .finish_non_exhaustive()
    }
}

impl Ctx {
    pub(crate) fn new(declared: Permissions, host: Arc<Host>) -> Result<Self, String> {
        let fs = declared
            .fs
            .into_iter()
            .map(|FsPermission { root, access }| {
                resolve(&root).map(|root| FsPermission { root, access })
            })
            .collect::<Result<_, _>>()?;
        let programs = declared
            .programs
            .iter()
            .map(|program| resolve(program))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            permissions: Permissions {
                capabilities: declared.capabilities,
                fs,
                hosts: declared.hosts,
                programs,
            },
            host,
            lease: None,
            #[cfg(test)]
            test_endpoints: std::collections::BTreeMap::new(),
        })
    }

    #[cfg(test)]
    pub fn with_test_endpoints(
        mut self,
        endpoints: std::collections::BTreeMap<String, String>,
    ) -> Self {
        self.test_endpoints = endpoints;
        self
    }

    /// Returns the resolved path. Open that one, not the path you passed in.
    pub fn authorize_path(&self, path: &Path, access: FsAccess) -> Result<PathBuf, ProviderError> {
        let resolved = resolve(path).map_err(ProviderError::PermissionDenied)?;
        let allowed =
            self.permissions.fs.iter().any(|permission| {
                permission.access >= access && is_below(&resolved, &permission.root)
            });
        if allowed {
            Ok(resolved)
        } else {
            Err(ProviderError::PermissionDenied(format!(
                "{access:?} access to an undeclared path"
            )))
        }
    }

    pub fn authorize_capability(&self, capability: Capability) -> Result<(), ProviderError> {
        if self.permissions.capabilities.contains(&capability) {
            Ok(())
        } else {
            Err(ProviderError::PermissionDenied(format!(
                "undeclared capability {capability:?}"
            )))
        }
    }

    pub fn authorize_host(&self, host: &str) -> Result<(), ProviderError> {
        if is_valid_host(host) && self.permissions.hosts.iter().any(|known| known == host) {
            Ok(())
        } else {
            Err(ProviderError::PermissionDenied(
                "undeclared network host".to_owned(),
            ))
        }
    }

    /// Returns the resolved executable. Start that one, with separate arguments.
    pub fn authorize_program(&self, program: &Path) -> Result<PathBuf, ProviderError> {
        check_program(program).map_err(ProviderError::PermissionDenied)?;
        let resolved = resolve(program).map_err(ProviderError::PermissionDenied)?;
        // Checked again, because a link can point at a shell.
        check_program(&resolved).map_err(ProviderError::PermissionDenied)?;
        let allowed = self
            .permissions
            .programs
            .iter()
            .any(|known| fold_case(known) == fold_case(&resolved));
        if allowed {
            Ok(resolved)
        } else {
            Err(ProviderError::PermissionDenied(
                "undeclared program".to_owned(),
            ))
        }
    }

    pub(crate) fn with_lease(&self, lease: Arc<()>) -> Self {
        Self {
            lease: Some(lease),
            ..self.clone()
        }
    }

    /// Checks every request, and returns a context that allows these requests and nothing else.
    pub(crate) fn narrowed_to(&self, requests: &[AccessRequest]) -> Result<Self, ProviderError> {
        let start = Permissions::default();
        let permissions = requests.iter().try_fold(start, |mut allowed, request| {
            match request {
                AccessRequest::Path { path, access } => allowed.fs.push(FsPermission {
                    root: self.authorize_path(path, *access)?,
                    access: *access,
                }),
                AccessRequest::Host(host) => {
                    self.authorize_host(host)?;
                    allowed.hosts.push(host.clone());
                }
                AccessRequest::Program(program) => {
                    allowed.programs.push(self.authorize_program(program)?);
                }
                AccessRequest::Capability(capability) => {
                    self.authorize_capability(*capability)?;
                    allowed.capabilities.push(*capability);
                }
            }
            Ok::<_, ProviderError>(allowed)
        })?;
        Ok(Self {
            permissions,
            lease: self.lease.clone(),
            host: Arc::clone(&self.host),
            #[cfg(test)]
            test_endpoints: self.test_endpoints.clone(),
        })
    }
}

/// Absolute, local, without `..`, and on Windows without alternate data streams.
pub(super) fn check_path_form(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("a path is not absolute".to_owned());
    }
    for component in path.components() {
        match component {
            Component::Prefix(prefix)
                if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) =>
            {
                return Err("network and device paths are not allowed".to_owned());
            }
            Component::ParentDir => return Err("a path contains '..'".to_owned()),
            Component::Normal(name) if cfg!(windows) && name.to_string_lossy().contains(':') => {
                return Err("a path names a data stream".to_owned());
            }
            _ => {}
        }
    }
    Ok(())
}

/// Follows links in the existing part of the path and keeps the rest as it is.
pub(super) fn resolve(path: &Path) -> Result<PathBuf, String> {
    check_path_form(path)?;
    let mut existing = path;
    let mut missing: Vec<OsString> = Vec::new();
    // `symlink_metadata` also sees a broken link, which must not count as a missing file.
    while let Err(error) = existing.symlink_metadata() {
        if !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) {
            return Err("a path cannot be inspected".to_owned());
        }
        let (Some(parent), Some(name)) = (existing.parent(), existing.file_name()) else {
            return Err("a path has no existing root".to_owned());
        };
        missing.push(name.to_owned());
        existing = parent;
    }
    let base = existing
        .canonicalize()
        .map_err(|_| "a path cannot be resolved".to_owned())?;
    let resolved = missing
        .iter()
        .rev()
        .fold(base, |path, name| path.join(name));
    check_path_form(&resolved)?;
    Ok(resolved)
}

fn fold_case(path: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_owned()
    }
}

fn is_below(path: &Path, root: &Path) -> bool {
    fold_case(path).starts_with(fold_case(root))
}

fn is_valid_host(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    let valid_label = |label: &&str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
    };
    // A numeric last label means an IP address.
    let is_name = labels
        .last()
        .is_some_and(|last| last.bytes().any(|byte| byte.is_ascii_lowercase()));
    labels.len() >= 2 && host.len() <= 253 && is_name && labels.iter().all(valid_label)
}

fn check_program(program: &Path) -> Result<(), String> {
    check_path_form(program)?;
    let stem = program
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if SHELL_PROGRAMS.contains(&stem.as_str()) {
        return Err("command interpreters are not allowed".to_owned());
    }
    let is_exe = program
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    if cfg!(windows) && !is_exe {
        return Err("a program is not an .exe file".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn frozen(permissions: Permissions) -> Ctx {
        Ctx::new(permissions, Arc::default()).unwrap()
    }

    fn fs_only(root: &Path, access: FsAccess) -> Permissions {
        Permissions {
            fs: vec![FsPermission {
                root: root.to_owned(),
                access,
            }],
            ..Permissions::default()
        }
    }

    #[test]
    fn paths_below_the_root_are_allowed_up_to_the_declared_access() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("a.txt"), "x").unwrap();
        let ctx = frozen(fs_only(&root, FsAccess::Read));

        for path in [
            root.clone(),
            root.join("a.txt"),
            root.join("new").join("b.txt"),
        ] {
            assert!(ctx.authorize_path(&path, FsAccess::Metadata).is_ok());
            assert!(ctx.authorize_path(&path, FsAccess::Read).is_ok());
            assert!(ctx.authorize_path(&path, FsAccess::Write).is_err());
        }
    }

    #[test]
    fn paths_outside_the_root_are_denied() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        fs::create_dir(&root).unwrap();
        let ctx = frozen(fs_only(&root, FsAccess::Write));

        for path in [
            dir.path().to_owned(),
            dir.path().join("data2").join("x"),
            root.join("..").join("x"),
            PathBuf::from("data"),
        ] {
            assert!(
                ctx.authorize_path(&path, FsAccess::Metadata).is_err(),
                "{path:?}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_path_tricks_are_handled() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Data");
        fs::create_dir(&root).unwrap();
        let ctx = frozen(fs_only(&root, FsAccess::Read));

        let upper = PathBuf::from(root.to_string_lossy().to_uppercase()).join("NEW.TXT");
        assert!(ctx.authorize_path(&upper, FsAccess::Read).is_ok());
        for path in [
            root.join("a.txt:stream"),
            PathBuf::from(r"\\server\share\x"),
            PathBuf::from(r"\\.\PhysicalDrive0"),
            PathBuf::from(r"\\?\UNC\server\share"),
        ] {
            assert!(
                ctx.authorize_path(&path, FsAccess::Read).is_err(),
                "{path:?}"
            );
        }
    }

    /// Junctions need no admin rights, unlike symbolic links.
    #[cfg(windows)]
    fn make_junction(link: &Path, target: &Path) {
        let created = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(created.status.success());
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_cannot_escape_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let (root, secret) = (dir.path().join("data"), dir.path().join("secret"));
        fs::create_dir(&root).unwrap();
        fs::create_dir(&secret).unwrap();
        let link = root.join("link");
        make_junction(&link, &secret);

        let ctx = frozen(fs_only(&root, FsAccess::Read));
        assert!(ctx.authorize_path(&link, FsAccess::Read).is_err());
        assert!(ctx
            .authorize_path(&link.join("x.txt"), FsAccess::Read)
            .is_err());

        fs::remove_dir(&secret).unwrap();
        assert!(ctx.authorize_path(&link, FsAccess::Read).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_root_replaced_by_a_junction_later_does_not_move_the_permission() {
        let dir = tempfile::tempdir().unwrap();
        let (root, secret) = (dir.path().join("data"), dir.path().join("secret"));
        fs::create_dir(&root).unwrap();
        fs::create_dir(&secret).unwrap();
        let ctx = frozen(fs_only(&root, FsAccess::Read));
        fs::remove_dir(&root).unwrap();
        make_junction(&root, &secret);
        assert!(ctx
            .authorize_path(&root.join("x.txt"), FsAccess::Read)
            .is_err());
    }

    #[test]
    fn a_narrowed_context_allows_only_the_requests() {
        let dir = tempfile::tempdir().unwrap();
        let wide = frozen(Permissions {
            hosts: vec!["example.com".to_owned()],
            ..fs_only(dir.path(), FsAccess::Write)
        });
        let request = AccessRequest::Path {
            path: dir.path().join("a"),
            access: FsAccess::Read,
        };
        let narrow = wide.narrowed_to(&[request]).unwrap();
        assert!(narrow
            .authorize_path(&dir.path().join("a"), FsAccess::Read)
            .is_ok());
        assert!(narrow
            .authorize_path(&dir.path().join("a"), FsAccess::Write)
            .is_err());
        assert!(narrow
            .authorize_path(&dir.path().join("b"), FsAccess::Read)
            .is_err());
        assert!(narrow.authorize_host("example.com").is_err());
        assert!(wide
            .narrowed_to(&[AccessRequest::Host("evil.example".to_owned())])
            .is_err());
    }

    #[test]
    fn hosts_must_match_exactly() {
        let ctx = frozen(Permissions {
            hosts: vec!["www.googleapis.com".to_owned()],
            ..Permissions::default()
        });
        assert!(ctx.authorize_host("www.googleapis.com").is_ok());
        for host in [
            "googleapis.com",
            "evil.www.googleapis.com",
            "www.googleapis.com.evil.com",
            "www.googleapis.com:443",
            "WWW.googleapis.com",
            "",
        ] {
            assert!(ctx.authorize_host(host).is_err(), "{host}");
        }
    }

    #[test]
    fn declared_hosts_must_be_exact_names() {
        for host in [
            "*.google.com",
            "localhost",
            "127.0.0.1",
            "https://a.com",
            "a.com/x",
            "-a.com",
            "a..com",
            "[::1]",
        ] {
            assert!(!is_valid_host(host), "{host}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn only_declared_programs_run_and_shells_never_do() {
        let dir = tempfile::tempdir().unwrap();
        let program = |name: &str| dir.path().join(name);
        let declare = |path: PathBuf| Permissions {
            programs: vec![path],
            ..Permissions::default()
        };
        let ctx = frozen(declare(program("git.exe")));
        assert!(ctx.authorize_program(&program("git.exe")).is_ok());
        assert!(ctx.authorize_program(&program("GIT.EXE")).is_ok());
        assert!(ctx.authorize_program(&program("other.exe")).is_err());
        for name in ["cmd.exe", "PowerShell.exe", "run.bat", "run.cmd", "git"] {
            assert!(declare(program(name)).validate().is_err(), "{name}");
            assert!(
                frozen(declare(program(name)))
                    .authorize_program(&program(name))
                    .is_err(),
                "{name}"
            );
        }
        assert!(declare(PathBuf::from("git.exe")).validate().is_err());
    }

    #[test]
    fn a_whole_drive_cannot_be_declared() {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        assert!(fs_only(Path::new(root), FsAccess::Metadata)
            .validate()
            .is_err());
    }

    #[test]
    fn nothing_declared_means_nothing_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = frozen(Permissions::default());
        assert!(ctx.authorize_path(dir.path(), FsAccess::Metadata).is_err());
        assert!(ctx.authorize_host("example.com").is_err());
        assert!(ctx.authorize_program(&dir.path().join("git.exe")).is_err());
    }

    #[test]
    fn a_manifest_cannot_exceed_its_grant() {
        let dir = tempfile::tempdir().unwrap();
        let grant = fs_only(dir.path(), FsAccess::Metadata);
        assert!(fs_only(&dir.path().join("sub"), FsAccess::Metadata).is_within(&grant));
        assert!(!fs_only(dir.path(), FsAccess::Read).is_within(&grant));
        assert!(!fs_only(dir.path().parent().unwrap(), FsAccess::Metadata).is_within(&grant));
        let host = Permissions {
            hosts: vec!["example.com".to_owned()],
            ..Permissions::default()
        };
        assert!(!host.is_within(&grant));
    }
}
