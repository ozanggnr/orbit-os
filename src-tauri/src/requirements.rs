//! Minimum system (M11, ADR-0033). Orbit OS needs Windows 10 version 1809 or newer and the Microsoft Edge
//! WebView2 Runtime 110 or newer. Below that it shows one plain message and ends, instead of failing in a
//! way nobody can read. The check is pure; the Windows calls are in `platform::windows::system`.

/// Windows 10 version 1809, the first build the supported WebView2 runtimes run on.
pub const MIN_WINDOWS_BUILD: u32 = 17763;
/// The oldest WebView2 Runtime that the bundled Tauri version supports.
pub const MIN_WEBVIEW2_MAJOR: u32 = 110;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    WindowsTooOld { build: u32 },
    WebViewMissing,
    WebViewTooOld { major: u32 },
}

/// The first number of a dotted version such as `120.0.2210.91` or `121.0.2277.4 dev`.
pub fn webview_major(version: &str) -> Option<u32> {
    version.trim().split('.').next()?.parse().ok()
}

/// `None` for an unknown value means "could not read it": a missing build number is not a reason to refuse,
/// a missing WebView2 runtime is.
pub fn check(windows_build: Option<u32>, webview_version: Option<&str>) -> Option<Problem> {
    if let Some(build) = windows_build {
        if build < MIN_WINDOWS_BUILD {
            return Some(Problem::WindowsTooOld { build });
        }
    }
    let Some(version) = webview_version else {
        return Some(Problem::WebViewMissing);
    };
    match webview_major(version) {
        None => Some(Problem::WebViewMissing),
        Some(major) if major < MIN_WEBVIEW2_MAJOR => Some(Problem::WebViewTooOld { major }),
        Some(_) => None,
    }
}

/// The message for the owner. Plain words, one next step.
pub fn message(problem: &Problem) -> String {
    match problem {
        Problem::WindowsTooOld { .. } => {
            "Orbit OS needs Windows 10 version 1809 or newer. Update Windows, then start Orbit OS again.".to_owned()
        }
        Problem::WebViewMissing => {
            "Orbit OS needs the Microsoft Edge WebView2 Runtime, and it was not found. Install it from \
             https://developer.microsoft.com/microsoft-edge/webview2/ and start Orbit OS again."
                .to_owned()
        }
        Problem::WebViewTooOld { .. } => format!(
            "Orbit OS needs the Microsoft Edge WebView2 Runtime {MIN_WEBVIEW2_MAJOR} or newer. Update Microsoft \
             Edge or the WebView2 Runtime, then start Orbit OS again."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_current_system_passes() {
        assert_eq!(check(Some(26100), Some("126.0.2592.87")), None);
        assert_eq!(check(Some(MIN_WINDOWS_BUILD), Some("110.0.0.0")), None);
    }

    #[test]
    fn an_old_windows_is_refused_with_its_build() {
        assert_eq!(
            check(Some(17134), Some("126.0.0.0")),
            Some(Problem::WindowsTooOld { build: 17134 })
        );
    }

    #[test]
    fn a_missing_or_unreadable_webview_is_refused() {
        assert_eq!(check(Some(22631), None), Some(Problem::WebViewMissing));
        assert_eq!(check(Some(22631), Some("")), Some(Problem::WebViewMissing));
        assert_eq!(
            check(Some(22631), Some("unknown")),
            Some(Problem::WebViewMissing)
        );
    }

    #[test]
    fn an_old_webview_is_refused() {
        assert_eq!(
            check(Some(22631), Some("109.0.1518.78")),
            Some(Problem::WebViewTooOld { major: 109 })
        );
    }

    #[test]
    fn versions_compare_as_numbers_and_ignore_a_channel_suffix() {
        assert_eq!(webview_major("99.0.1"), Some(99));
        assert_eq!(
            check(Some(22631), Some("99.0.1")),
            Some(Problem::WebViewTooOld { major: 99 })
        );
        assert_eq!(webview_major("121.0.2277.4 dev"), Some(121));
        assert_eq!(check(Some(22631), Some("121.0.2277.4 dev")), None);
    }

    #[test]
    fn an_unreadable_windows_build_does_not_block_the_start() {
        assert_eq!(check(None, Some("126.0.0.0")), None);
    }

    #[test]
    fn every_message_names_the_next_step() {
        for problem in [
            Problem::WindowsTooOld { build: 1 },
            Problem::WebViewMissing,
            Problem::WebViewTooOld { major: 1 },
        ] {
            let text = message(&problem);
            assert!(text.contains("start Orbit OS again"), "{text}");
        }
    }
}
