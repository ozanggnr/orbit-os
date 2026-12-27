//! Update rules that need no network and no clock of their own (M11, ADR-0033): which versions may be offered,
//! which hosts may be contacted, and when the next check is due. Pure.

use semver::Version;
use url::Url;

/// How often an automatic check may happen.
pub const CHECK_INTERVAL_MS: u64 = 24 * 60 * 60 * 1000;

/// The only host the manifest may come from. The path is fixed by the configured endpoint.
pub const MANIFEST_HOST: &str = "github.com";

/// Hosts a release asset may be downloaded from. GitHub redirects release downloads to its own CDN.
const DOWNLOAD_HOSTS: [&str; 2] = ["github.com", "githubusercontent.com"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The version is not valid semver.
    BadVersion,
    /// Older than what runs now.
    Downgrade,
    /// The same version that runs now.
    NotNewer,
    /// A version that failed its health trial twice (`update::health`).
    Blocked,
}

/// Decides whether `remote` may be offered while `current` runs. Downgrades are always refused, whatever the
/// manifest says; so is a version on the block list.
pub fn evaluate_offer(current: &str, remote: &str, blocked: &[String]) -> Result<Version, Refusal> {
    let current = Version::parse(current).map_err(|_| Refusal::BadVersion)?;
    let remote = Version::parse(remote).map_err(|_| Refusal::BadVersion)?;
    if blocked
        .iter()
        .any(|entry| entry.parse::<Version>().ok().as_ref() == Some(&remote))
    {
        return Err(Refusal::Blocked);
    }
    match remote.cmp(&current) {
        std::cmp::Ordering::Less => Err(Refusal::Downgrade),
        std::cmp::Ordering::Equal => Err(Refusal::NotNewer),
        std::cmp::Ordering::Greater => Ok(remote),
    }
}

/// HTTPS, no credentials in the URL, no custom port, and the host is exactly `github.com`.
pub fn is_allowed_manifest_url(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    has_plain_https_authority(&url) && url.host_str() == Some(MANIFEST_HOST)
}

/// HTTPS and a GitHub host (or a subdomain of `githubusercontent.com`). A look-alike such as
/// `evilgithubusercontent.com` or `github.com.evil.test` is refused.
pub fn is_allowed_download_url(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    if !has_plain_https_authority(&url) {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    DOWNLOAD_HOSTS.iter().any(|allowed| {
        host == *allowed
            || host
                .strip_suffix(allowed)
                .is_some_and(|rest| rest.ends_with('.'))
    })
}

fn has_plain_https_authority(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
}

/// An automatic check is due when none ever ran, or the last one is at least a day old. A clock that moved
/// backwards (last check in the future) counts as due, so a wrong date cannot switch checks off for years.
pub fn is_check_due(last_checked_ms: Option<u64>, now_ms: u64) -> bool {
    match last_checked_ms {
        None => true,
        Some(last) if last > now_ms => true,
        Some(last) => now_ms - last >= CHECK_INTERVAL_MS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_version_is_offered() {
        assert_eq!(
            evaluate_offer("0.1.0", "0.2.0", &[]).unwrap().to_string(),
            "0.2.0"
        );
        assert!(
            evaluate_offer("1.9.9", "1.10.0", &[]).is_ok(),
            "compared as numbers, not text"
        );
        assert!(evaluate_offer("1.0.0-beta.1", "1.0.0", &[]).is_ok());
    }

    #[test]
    fn a_downgrade_or_the_same_version_is_refused() {
        assert_eq!(
            evaluate_offer("0.2.0", "0.1.9", &[]),
            Err(Refusal::Downgrade)
        );
        assert_eq!(
            evaluate_offer("1.0.0", "1.0.0-rc.1", &[]),
            Err(Refusal::Downgrade)
        );
        assert_eq!(
            evaluate_offer("0.2.0", "0.2.0", &[]),
            Err(Refusal::NotNewer)
        );
    }

    #[test]
    fn a_blocked_version_is_refused_even_when_newer() {
        let blocked = vec!["0.3.0".to_owned()];
        assert_eq!(
            evaluate_offer("0.2.0", "0.3.0", &blocked),
            Err(Refusal::Blocked)
        );
        assert!(evaluate_offer("0.2.0", "0.3.1", &blocked).is_ok());
    }

    #[test]
    fn garbage_versions_are_refused() {
        assert_eq!(
            evaluate_offer("0.2.0", "latest", &[]),
            Err(Refusal::BadVersion)
        );
        assert_eq!(evaluate_offer("x", "0.2.0", &[]), Err(Refusal::BadVersion));
    }

    #[test]
    fn the_manifest_must_come_from_github_over_https() {
        assert!(is_allowed_manifest_url(
            "https://github.com/o/r/releases/latest/download/latest.json"
        ));
        for bad in [
            "http://github.com/o/r/releases/latest/download/latest.json",
            "https://github.com.evil.test/latest.json",
            "https://evil.test/github.com/latest.json",
            "https://user:pw@github.com/latest.json",
            "https://github.com:8443/latest.json",
            "https://raw.githubusercontent.com/o/r/main/latest.json",
            "not a url",
        ] {
            assert!(!is_allowed_manifest_url(bad), "{bad}");
        }
    }

    #[test]
    fn downloads_may_come_from_github_and_its_cdn_only() {
        assert!(is_allowed_download_url(
            "https://github.com/o/r/releases/download/v1/setup.exe"
        ));
        assert!(is_allowed_download_url(
            "https://objects.githubusercontent.com/x/setup.exe"
        ));
        assert!(is_allowed_download_url(
            "https://release-assets.githubusercontent.com/x"
        ));
        for bad in [
            "http://github.com/x",
            "https://evilgithubusercontent.com/x",
            "https://github.com.evil.test/x",
            "https://githubusercontent.com.evil.test/x",
            "https://example.com/x",
            "https://objects.githubusercontent.com:444/x",
        ] {
            assert!(!is_allowed_download_url(bad), "{bad}");
        }
    }

    #[test]
    fn checks_run_at_most_once_a_day() {
        let day = CHECK_INTERVAL_MS;
        assert!(is_check_due(None, 5));
        assert!(!is_check_due(Some(1_000), 1_000 + day - 1));
        assert!(is_check_due(Some(1_000), 1_000 + day));
    }

    #[test]
    fn a_clock_that_went_backwards_does_not_stop_checks() {
        assert!(is_check_due(Some(10_000_000_000), 1_000));
    }
}
