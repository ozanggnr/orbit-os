//! What providers need from the operating system, one small trait per concern. Windows (`windows`) and Linux
//! (`linux`) are sibling modules; core and the registry do not know which one they use.

use std::env;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub mod desktop_entry;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(windows)]
pub mod windows;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    /// Stable launch id (on Windows the AppUserModelID or parsing name in the apps folder).
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalRun {
    /// The default shell of the terminal.
    Shell,
    /// `claude --resume <id>`. The id was validated as a UUID.
    ClaudeResume(String),
}

/// Fixed texts only: system messages can contain paths.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlatformError {
    #[error("not supported on this system")]
    Unsupported,
    #[error("the system refused the request")]
    Refused,
    #[error("a required program was not found")]
    MissingProgram,
    #[error("the value is not safe to pass on")]
    UnsafeValue,
}

/// `git` of a normal installation, or the first one in an absolute folder of PATH.
pub fn find_git() -> Option<PathBuf> {
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    let installed = env::var_os("ProgramFiles").map(|f| PathBuf::from(f).join(r"Git\cmd"));
    let on_path = env::var_os("PATH").unwrap_or_default();
    installed
        .into_iter()
        .chain(env::split_paths(&on_path))
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(name))
        .find(|path| path.is_file())
}

pub trait AppCatalog: Send + Sync {
    /// Fast first phase (e.g. Start Menu shortcuts) before the full catalog enumerates.
    fn list_fast(&self) -> Result<Vec<AppEntry>, PlatformError> {
        Ok(Vec::new())
    }
    fn list(&self) -> Result<Vec<AppEntry>, PlatformError>;
    fn launch(&self, id: &str) -> Result<(), PlatformError>;
}

pub trait IconSource: Send + Sync {
    /// A square PNG of the app's icon.
    fn png(&self, app_id: &str) -> Result<Vec<u8>, PlatformError>;
}

pub trait Opener: Send + Sync {
    fn open_folder(&self, folder: &Path) -> Result<(), PlatformError>;
    fn reveal(&self, folder: &Path) -> Result<(), PlatformError>;
    /// Opens an already-allowlisted HTTPS URL in the default browser.
    fn open_https_url(&self, _url: &str) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported)
    }
}

pub trait TerminalLauncher: Send + Sync {
    fn open(&self, folder: &Path, run: TerminalRun) -> Result<(), PlatformError>;
}

pub trait Clipboard: Send + Sync {
    fn write_text(&self, text: &str) -> Result<(), PlatformError>;
}

/// The adapters of this system. `Default` refuses everything, which is what tests start from.
pub struct Host {
    pub apps: Arc<dyn AppCatalog>,
    pub icons: Arc<dyn IconSource>,
    pub opener: Arc<dyn Opener>,
    pub terminal: Arc<dyn TerminalLauncher>,
    pub clipboard: Arc<dyn Clipboard>,
}

pub struct Unsupported;

impl AppCatalog for Unsupported {
    fn list_fast(&self) -> Result<Vec<AppEntry>, PlatformError> {
        Err(PlatformError::Unsupported)
    }
    fn list(&self) -> Result<Vec<AppEntry>, PlatformError> {
        Err(PlatformError::Unsupported)
    }
    fn launch(&self, _: &str) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported)
    }
}

impl IconSource for Unsupported {
    fn png(&self, _: &str) -> Result<Vec<u8>, PlatformError> {
        Err(PlatformError::Unsupported)
    }
}

impl Opener for Unsupported {
    fn open_folder(&self, _: &Path) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported)
    }
    fn reveal(&self, _: &Path) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported)
    }
    fn open_https_url(&self, _: &str) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported)
    }
}

impl TerminalLauncher for Unsupported {
    fn open(&self, _: &Path, _: TerminalRun) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported)
    }
}

impl Clipboard for Unsupported {
    fn write_text(&self, _: &str) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported)
    }
}

impl Default for Host {
    fn default() -> Self {
        Self {
            apps: Arc::new(Unsupported),
            icons: Arc::new(Unsupported),
            opener: Arc::new(Unsupported),
            terminal: Arc::new(Unsupported),
            clipboard: Arc::new(Unsupported),
        }
    }
}

/// The adapters of this system. The clipboard belongs to the app framework, so the caller adds it.
pub fn native(clipboard: Arc<dyn Clipboard>) -> Host {
    #[cfg(windows)]
    {
        Host {
            apps: Arc::new(windows::Apps),
            icons: Arc::new(windows::Apps),
            opener: Arc::new(windows::Explorer),
            terminal: Arc::new(windows::WindowsTerminal),
            clipboard,
        }
    }
    #[cfg(target_os = "linux")]
    {
        Host {
            apps: Arc::new(linux::Apps::from_environment()),
            icons: Arc::new(linux::Apps::from_environment()),
            opener: Arc::new(linux::XdgOpen),
            terminal: Arc::new(linux::LinuxTerminal),
            clipboard,
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Host {
            clipboard,
            ..Host::default()
        }
    }
}
