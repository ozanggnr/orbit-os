//! Folders and links through `xdg-open`, started from an argument list (no shell).

use std::env;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::platform::{Opener, PlatformError};

pub struct XdgOpen;

fn xdg_open(target: &str) -> Result<(), PlatformError> {
    let program = super::resolve_program("xdg-open", env::var_os("PATH").as_deref())
        .ok_or(PlatformError::MissingProgram)?;
    // `--` keeps a target that starts with `-` from being read as an option.
    Command::new(program)
        .arg("--")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|_| PlatformError::Refused)
}

/// An HTTPS link without user info, a port-less IP literal check is left to the allowlist that came first.
fn is_safe_https(url: &str) -> bool {
    if !url.starts_with("https://")
        || url.len() > 2_048
        || url
            .chars()
            .any(|c| c.is_control() || c == '"' || c.is_whitespace())
    {
        return false;
    }
    url::Url::parse(url).is_ok_and(|parsed| {
        parsed.scheme() == "https"
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed.host_str().is_some()
    })
}

impl Opener for XdgOpen {
    fn open_folder(&self, folder: &Path) -> Result<(), PlatformError> {
        if !folder.is_absolute() || !folder.is_dir() {
            return Err(PlatformError::Refused);
        }
        xdg_open(&folder.to_string_lossy())
    }

    /// There is no portable "select this folder in the file manager"; the folder itself is opened.
    fn reveal(&self, folder: &Path) -> Result<(), PlatformError> {
        self.open_folder(folder)
    }

    fn open_https_url(&self, url: &str) -> Result<(), PlatformError> {
        if !is_safe_https(url) {
            return Err(PlatformError::UnsafeValue);
        }
        xdg_open(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_https_links_pass() {
        assert!(is_safe_https(
            "https://github.com/ozanggnr/orbit-os/releases"
        ));
        for bad in [
            "http://example.com",
            "file:///etc/passwd",
            "https://user:pw@example.com/",
            "https://example.com/a b",
            "https://example.com/\"x",
            "https://example.com/\n",
            "javascript:alert(1)",
            "https://",
        ] {
            assert!(!is_safe_https(bad), "{bad}");
        }
    }

    #[test]
    fn a_relative_or_missing_folder_is_refused() {
        assert_eq!(
            XdgOpen.open_folder(Path::new("relative")),
            Err(PlatformError::Refused)
        );
        assert_eq!(
            XdgOpen.open_folder(Path::new("/definitely/not/here")),
            Err(PlatformError::Refused)
        );
    }
}
