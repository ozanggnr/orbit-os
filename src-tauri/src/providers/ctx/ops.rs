//! What a provider can do through `Ctx`. Every operation checks the declared permissions first and
//! uses the path that was checked.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use super::super::r#trait::ProviderError;
use super::permissions::{check_path_form, Capability, Ctx, FsAccess};
use super::validate::simplify;
use crate::platform::{AppEntry, PlatformError, TerminalRun};

/// Most bytes kept of a program's output.
const MAX_OUTPUT_BYTES: u64 = 64 * 1024;
const WAIT_STEP: Duration = Duration::from_millis(20);
/// Upper limit for one folder, so a huge folder cannot stall a scan.
const MAX_DIR_ITEMS: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    pub is_dir: bool,
    pub len: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirItem {
    pub name: String,
    pub path: PathBuf,
    /// Links and junctions are reported as links, never as what they point to.
    pub is_link: bool,
    pub info: FileInfo,
}

/// The start of a file, and its end when the file is longer than one window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excerpt {
    pub head: Vec<u8>,
    pub tail: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutput {
    pub is_success: bool,
    pub stdout: Vec<u8>,
}

/// A session id in UUID form, the only id that may reach a command line.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionId(String);

impl SessionId {
    pub fn parse(text: &str) -> Option<Self> {
        let is_uuid = text.len() == 36
            && text.bytes().enumerate().all(|(index, byte)| match index {
                8 | 13 | 18 | 23 => byte == b'-',
                _ => matches!(byte, b'0'..=b'9' | b'a'..=b'f'),
            });
        is_uuid.then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<PlatformError> for ProviderError {
    fn from(error: PlatformError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// The kind of an I/O error only: messages of the system can contain paths.
fn io_error(error: io::Error) -> ProviderError {
    ProviderError::Unavailable(error.kind().to_string())
}

fn info(metadata: &fs::Metadata) -> FileInfo {
    FileInfo {
        is_dir: metadata.is_dir(),
        len: metadata.len(),
        modified: metadata.modified().ok(),
    }
}

impl Ctx {
    /// Runs blocking work on its own thread, so that the time limit of a call can end the wait.
    pub async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Ctx) -> Result<T, ProviderError> + Send + 'static,
    ) -> Result<T, ProviderError> {
        let ctx = self.clone();
        tokio::task::spawn_blocking(move || work(&ctx))
            .await
            .map_err(|_| ProviderError::Crashed)?
    }

    pub fn metadata(&self, path: &Path) -> Result<FileInfo, ProviderError> {
        let path = self.authorize_path(path, FsAccess::Metadata)?;
        fs::metadata(path).map(|m| info(&m)).map_err(io_error)
    }

    pub fn read_dir(&self, path: &Path) -> Result<Vec<DirItem>, ProviderError> {
        let resolved = self.authorize_path(path, FsAccess::Metadata)?;
        let entries = fs::read_dir(resolved).map_err(io_error)?;
        Ok(entries
            .take(MAX_DIR_ITEMS)
            .filter_map(Result::ok)
            .filter_map(|entry| {
                // Does not follow links.
                let metadata = entry.metadata().ok()?;
                Some(DirItem {
                    name: entry.file_name().to_string_lossy().into_owned(),
                    path: path.join(entry.file_name()),
                    is_link: metadata.file_type().is_symlink(),
                    info: info(&metadata),
                })
            })
            .collect())
    }

    /// The whole file, if it is not larger than `max_bytes`.
    pub fn read_file(&self, path: &Path, max_bytes: u64) -> Result<Vec<u8>, ProviderError> {
        let path = self.authorize_path(path, FsAccess::Read)?;
        let file = File::open(path).map_err(io_error)?;
        let mut bytes = Vec::new();
        file.take(max_bytes + 1)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        if bytes.len() as u64 > max_bytes {
            return Err(ProviderError::InvalidData(
                "the file is too large".to_owned(),
            ));
        }
        Ok(bytes)
    }

    /// At most `max_bytes` from the start and `max_bytes` from the end of a file.
    pub fn read_excerpt(&self, path: &Path, max_bytes: u32) -> Result<Excerpt, ProviderError> {
        let path = self.authorize_path(path, FsAccess::Excerpt(max_bytes))?;
        let mut file = File::open(path).map_err(io_error)?;
        let len = file.metadata().map_err(io_error)?.len();
        let window = u64::from(max_bytes);
        let mut head = Vec::new();
        (&mut file)
            .take(window)
            .read_to_end(&mut head)
            .map_err(io_error)?;
        let tail = if len > window {
            let start = len.saturating_sub(window);
            file.seek(SeekFrom::Start(start)).map_err(io_error)?;
            let mut tail = Vec::new();
            file.take(window).read_to_end(&mut tail).map_err(io_error)?;
            Some(tail)
        } else {
            None
        };
        Ok(Excerpt { head, tail })
    }

    /// Runs a declared program in a folder with separate arguments, and waits at most `limit`.
    pub fn run(
        &self,
        program: &Path,
        args: &[&str],
        folder: &Path,
        env: &[(&str, &str)],
        limit: Duration,
    ) -> Result<RunOutput, ProviderError> {
        let program = self.authorize_program(program)?;
        let folder = self.authorize_path(folder, FsAccess::Metadata)?;
        let mut command = Command::new(simplify(&program));
        command
            .args(args.iter().map(OsStr::new))
            .current_dir(simplify(&folder));
        // Nothing of the user's `GIT_*` environment (pager, ssh command, external diff, config
        // paths, ...) may steer the child; the caller passes the safe values explicitly.
        scrub_git_variables(&mut command, std::env::vars_os().map(|(name, _)| name));
        command
            .envs(env.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        hide_console(&mut command);
        wait_for(command, limit)
    }

    pub fn list_apps_fast(&self) -> Result<Vec<AppEntry>, ProviderError> {
        self.authorize_capability(Capability::ListApps)?;
        Ok(self.host.apps.list_fast()?)
    }

    pub fn list_apps(&self) -> Result<Vec<AppEntry>, ProviderError> {
        self.authorize_capability(Capability::ListApps)?;
        Ok(self.host.apps.list()?)
    }

    pub fn launch_app(&self, app_id: &str) -> Result<(), ProviderError> {
        self.authorize_capability(Capability::LaunchApp)?;
        Ok(self.host.apps.launch(app_id)?)
    }

    pub fn open_folder(&self, folder: &Path) -> Result<(), ProviderError> {
        self.authorize_capability(Capability::OpenFolder)?;
        Ok(self.host.opener.open_folder(&existing_folder(folder)?)?)
    }

    pub fn reveal(&self, folder: &Path) -> Result<(), ProviderError> {
        self.authorize_capability(Capability::Reveal)?;
        Ok(self.host.opener.reveal(&existing_folder(folder)?)?)
    }

    pub fn open_terminal(&self, folder: &Path) -> Result<(), ProviderError> {
        self.authorize_capability(Capability::Terminal)?;
        let folder = existing_folder(folder)?;
        Ok(self.host.terminal.open(&folder, TerminalRun::Shell)?)
    }

    pub fn resume_claude(&self, folder: &Path, session: &SessionId) -> Result<(), ProviderError> {
        self.authorize_capability(Capability::ClaudeResume)?;
        let folder = existing_folder(folder)?;
        let run = TerminalRun::ClaudeResume(session.as_str().to_owned());
        Ok(self.host.terminal.open(&folder, run)?)
    }

    pub fn copy_text(&self, text: &str) -> Result<(), ProviderError> {
        self.authorize_capability(Capability::Clipboard)?;
        Ok(self.host.clipboard.write_text(text)?)
    }
}

/// Removes every inherited `GIT_*` variable from the child's environment (SEC-1 S5-A). Windows
/// variable names are case-insensitive, so the prefix is compared that way on every platform.
fn scrub_git_variables(command: &mut Command, inherited: impl IntoIterator<Item = OsString>) {
    for name in inherited {
        let is_git = name
            .to_str()
            .is_some_and(|text| text.len() >= 4 && text[..4].eq_ignore_ascii_case("GIT_"));
        if is_git {
            command.env_remove(&name);
        }
    }
}

/// An existing local folder. The resolved form is returned, without the `\\?\` prefix.
fn existing_folder(folder: &Path) -> Result<PathBuf, ProviderError> {
    check_path_form(folder).map_err(ProviderError::PermissionDenied)?;
    let resolved = fs::canonicalize(folder).map_err(io_error)?;
    check_path_form(&resolved).map_err(ProviderError::PermissionDenied)?;
    if resolved.is_dir() {
        Ok(simplify(&resolved))
    } else {
        Err(ProviderError::Unavailable("not a folder".to_owned()))
    }
}

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_: &mut Command) {}

fn wait_for(mut command: Command, limit: Duration) -> Result<RunOutput, ProviderError> {
    let mut child = command.spawn().map_err(io_error)?;
    let pipe = child.stdout.take();
    // Read while waiting, or a program with much output never ends.
    let reader = thread::spawn(move || {
        let mut kept = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = (&mut pipe).take(MAX_OUTPUT_BYTES).read_to_end(&mut kept);
            let _ = io::copy(&mut pipe, &mut io::sink());
        }
        kept
    });
    let end = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().map_err(io_error)? {
            return Ok(RunOutput {
                is_success: status.success(),
                stdout: reader.join().unwrap_or_default(),
            });
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ProviderError::Timeout);
        }
        thread::sleep(WAIT_STEP);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::permissions::{FsPermission, Permissions};
    use super::*;
    use std::sync::Arc;

    fn ctx(root: &Path, access: FsAccess) -> Ctx {
        let permissions = Permissions {
            fs: vec![FsPermission {
                root: root.to_owned(),
                access,
            }],
            ..Permissions::default()
        };
        Ctx::new(permissions, Arc::default()).unwrap()
    }

    #[test]
    fn an_excerpt_is_bounded_at_both_ends() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a");
        fs::write(&file, "0123456789").unwrap();
        let ctx = ctx(dir.path(), FsAccess::Excerpt(4));

        let excerpt = ctx.read_excerpt(&file, 4).unwrap();
        assert_eq!(excerpt.head, b"0123");
        assert_eq!(excerpt.tail.as_deref(), Some(&b"6789"[..]));
        assert!(ctx.read_excerpt(&file, 5).is_err());
        assert!(ctx.read_file(&file, 100).is_err());
    }

    #[test]
    fn a_file_over_the_cap_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a");
        fs::write(&file, "01234").unwrap();
        let ctx = ctx(dir.path(), FsAccess::Read);
        assert_eq!(ctx.read_file(&file, 5).unwrap(), b"01234");
        assert!(matches!(
            ctx.read_file(&file, 4),
            Err(ProviderError::InvalidData(_))
        ));
    }

    #[test]
    fn nothing_is_launched_without_the_capability() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx(dir.path(), FsAccess::Read);
        let session = SessionId::parse("00000000-0000-0000-0000-000000000000").unwrap();
        for result in [
            ctx.launch_app("x"),
            ctx.open_folder(dir.path()),
            ctx.reveal(dir.path()),
            ctx.open_terminal(dir.path()),
            ctx.resume_claude(dir.path(), &session),
            ctx.copy_text("x"),
        ] {
            assert!(matches!(result, Err(ProviderError::PermissionDenied(_))));
        }
        assert!(ctx.list_apps().is_err());
    }

    #[test]
    fn a_session_id_is_a_lowercase_uuid_only() {
        assert!(SessionId::parse("0f8fad5b-d9cb-469f-a165-70867728950e").is_some());
        for bad in [
            "",
            "0f8fad5b-d9cb-469f-a165-70867728950",
            "0F8FAD5B-D9CB-469F-A165-70867728950E",
            "0f8fad5b-d9cb-469f-a165-7086772895;e",
            "0f8fad5bd9cb-469f-a165-70867728950e-",
            "--help",
        ] {
            assert!(SessionId::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn every_inherited_git_variable_is_removed_and_others_are_kept() {
        let mut command = Command::new("git");
        let inherited = [
            "GIT_SSH_COMMAND",
            "git_external_diff",
            "GIT_CONFIG_GLOBAL",
            "PATH",
            "GITHUB_TOKEN",
            "GI",
        ]
        .map(OsString::from);
        scrub_git_variables(&mut command, inherited);
        let envs: BTreeMap<String, Option<String>> = command
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.map(|v| v.to_string_lossy().into_owned()),
                )
            })
            .collect();
        for removed in ["GIT_SSH_COMMAND", "git_external_diff", "GIT_CONFIG_GLOBAL"] {
            assert_eq!(envs.get(removed), Some(&None), "{removed} must be removed");
        }
        for untouched in ["PATH", "GITHUB_TOKEN", "GI"] {
            assert!(
                !envs.contains_key(untouched),
                "{untouched} must stay as it is"
            );
        }
        // Values set afterwards by the caller win over the scrub.
        command.env("GIT_TERMINAL_PROMPT", "0");
        assert_eq!(
            command
                .get_envs()
                .find(|(k, _)| *k == "GIT_TERMINAL_PROMPT")
                .and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned())),
            Some("0".to_owned())
        );
    }
}
