//! The one page the lyrics feature may open in the default browser: the LRCLIB home page, for the attribution
//! link under the lyrics. The frontend only asks for "the source"; the address is fixed here and checked again
//! against an exact host and path rule before the system opener sees it.

use crate::providers::ctx::links::PathRule;
use crate::providers::ctx::{validate_allowlisted_https_url, HostRule};

pub const SOURCE_URL: &str = "https://lrclib.net/";

pub const LYRICS_HOSTS: [HostRule; 1] = [HostRule {
    host: "lrclib.net",
    paths: &[PathRule::Exact("/")],
    refuse_redirect_queries: true,
}];

/// Opens the LRCLIB home page. `false` when the address is refused or the system could not open it.
pub fn open_source_page() -> bool {
    let Ok(url) = validate_allowlisted_https_url(SOURCE_URL, &LYRICS_HOSTS) else {
        return false;
    };
    open(url.as_str())
}

#[cfg(windows)]
fn open(url: &str) -> bool {
    use crate::platform::windows::Explorer;
    use crate::platform::Opener;
    Explorer.open_https_url(url).is_ok()
}

#[cfg(target_os = "linux")]
fn open(url: &str) -> bool {
    use crate::platform::linux::XdgOpen;
    use crate::platform::Opener;
    XdgOpen.open_https_url(url).is_ok()
}

#[cfg(not(any(windows, target_os = "linux")))]
fn open(_url: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_address_passes_its_own_rule_and_nothing_else_does() {
        assert!(validate_allowlisted_https_url(SOURCE_URL, &LYRICS_HOSTS).is_ok());
        for refused in [
            "https://lrclib.net/api/get?track_name=x",
            "https://lrclib.net.evil.example/",
            "http://lrclib.net/",
            "https://evil.example/",
            "https://lrclib.net/?url=https://evil.example",
        ] {
            assert!(
                validate_allowlisted_https_url(refused, &LYRICS_HOSTS).is_err(),
                "{refused} must be refused"
            );
        }
    }
}
