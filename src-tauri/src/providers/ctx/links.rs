//! Link policy for URLs that Rust opens in the system browser (SEC-1 S2-A, ADR-0027).
//!
//! A policy lists the hosts a kind of link may point at and, for each host, the only paths that
//! are accepted. A host alone is not enough: Google hosts also serve redirectors and search
//! pages, and a calendar event can carry any link its organizer chose.

/// How a path is matched. Paths are compared after the `url` crate has removed dot segments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathRule {
    /// The whole path must be equal.
    Exact(&'static str),
    /// The path must start with this text (include the trailing slash).
    Prefix(&'static str),
    /// A Google Meet room code: `/abc-defg-hij`.
    MeetCode,
}

/// One allowed host (`*.zoom.us` also matches when `host` is `zoom.us`) and its allowed paths.
#[derive(Debug, Clone, Copy)]
pub struct HostRule {
    pub host: &'static str,
    pub paths: &'static [PathRule],
    /// Refuse queries that look like a redirect target. Off only for the sign-in endpoint, whose
    /// path is exact and whose query must carry the `redirect_uri` of the loopback listener.
    pub refuse_redirect_queries: bool,
}

/// Query parameter names that make a link bounce somewhere else. None of the allowed links needs
/// them, so their presence is refused on every host.
const REDIRECT_PARAMETERS: [&str; 12] = [
    "continue",
    "url",
    "q",
    "u",
    "redirect",
    "redirect_uri",
    "redirect_url",
    "next",
    "return",
    "returnurl",
    "dest",
    "goto",
];

/// Why a path or query was refused. Carries no URL text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkRefusal {
    PathNotAllowed,
    EncodedSeparator,
    RedirectParameter,
}

impl PathRule {
    fn matches(self, path: &str) -> bool {
        match self {
            Self::Exact(text) => path == text,
            Self::Prefix(prefix) => path.len() > prefix.len() && path.starts_with(prefix),
            Self::MeetCode => is_meet_code(path),
        }
    }
}

fn is_meet_code(path: &str) -> bool {
    let Some(code) = path.strip_prefix('/') else {
        return false;
    };
    let parts: Vec<&str> = code.split('-').collect();
    parts.len() == 3
        && [3_usize, 4, 3]
            .iter()
            .zip(&parts)
            .all(|(len, part)| part.len() == *len && part.bytes().all(|b| b.is_ascii_lowercase()))
}

impl HostRule {
    /// Whether `domain` is this host (or, for `zoom.us`, one of its subdomains, because regional
    /// hosts such as `us02web.zoom.us` are common in invitations).
    pub fn matches_host(&self, domain: &str) -> bool {
        domain == self.host
            || (self.host == "zoom.us"
                && domain.ends_with(".zoom.us")
                && domain.len() > ".zoom.us".len())
    }

    /// Checks the path and the query of an already parsed URL.
    pub fn check(&self, path: &str, query_names: &[String]) -> Result<(), LinkRefusal> {
        let lowered = path.to_ascii_lowercase();
        if ["%2f", "%5c", "%2e", "%00"]
            .iter()
            .any(|encoded| lowered.contains(encoded))
        {
            return Err(LinkRefusal::EncodedSeparator);
        }
        if !self.paths.iter().any(|rule| rule.matches(path)) {
            return Err(LinkRefusal::PathNotAllowed);
        }
        let bounces = self.refuse_redirect_queries
            && query_names
                .iter()
                .any(|name| REDIRECT_PARAMETERS.contains(&name.to_ascii_lowercase().as_str()));
        if bounces {
            return Err(LinkRefusal::RedirectParameter);
        }
        Ok(())
    }
}

/// Browser sign-in: only the authorization endpoint.
pub const OAUTH_BROWSER_HOSTS: [HostRule; 1] = [HostRule {
    host: "accounts.google.com",
    paths: &[PathRule::Exact("/o/oauth2/v2/auth")],
    refuse_redirect_queries: false,
}];

/// The Google Cloud Console pages of the setup guide: fixed paths, no query.
pub const CONSOLE_HOSTS: [HostRule; 1] = [HostRule {
    host: "console.cloud.google.com",
    paths: &[
        PathRule::Exact("/projectcreate"),
        PathRule::Exact("/apis/library/calendar-json.googleapis.com"),
        PathRule::Exact("/apis/library/tasks.googleapis.com"),
        PathRule::Exact("/auth/branding"),
        PathRule::Exact("/auth/audience"),
        PathRule::Exact("/auth/clients"),
    ],
    refuse_redirect_queries: true,
}];

/// Meeting and event links found in calendar events.
pub const MEETING_LINK_HOSTS: [HostRule; 5] = [
    HostRule {
        host: "meet.google.com",
        paths: &[PathRule::MeetCode, PathRule::Prefix("/lookup/")],
        refuse_redirect_queries: true,
    },
    HostRule {
        host: "zoom.us",
        paths: &[
            PathRule::Prefix("/j/"),
            PathRule::Prefix("/my/"),
            PathRule::Prefix("/s/"),
            PathRule::Prefix("/wc/"),
        ],
        refuse_redirect_queries: true,
    },
    HostRule {
        host: "teams.microsoft.com",
        paths: &[
            PathRule::Prefix("/l/meetup-join/"),
            PathRule::Prefix("/meet/"),
        ],
        refuse_redirect_queries: true,
    },
    HostRule {
        host: "calendar.google.com",
        paths: &[PathRule::Exact("/calendar/event")],
        refuse_redirect_queries: true,
    },
    HostRule {
        host: "www.google.com",
        paths: &[PathRule::Exact("/calendar/event")],
        refuse_redirect_queries: true,
    },
];

/// Links to Google Tasks items.
pub const TASKS_LINK_HOSTS: [HostRule; 2] = [
    HostRule {
        host: "tasks.google.com",
        paths: &[
            PathRule::Exact("/"),
            PathRule::Prefix("/task/"),
            PathRule::Prefix("/embed/"),
        ],
        refuse_redirect_queries: true,
    },
    HostRule {
        host: "calendar.google.com",
        paths: &[
            PathRule::Exact("/tasks"),
            PathRule::Exact("/calendar/r/tasks"),
        ],
        refuse_redirect_queries: true,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn check(rule: &HostRule, path: &str, query: &[&str]) -> Result<(), LinkRefusal> {
        let names: Vec<String> = query.iter().map(|name| (*name).to_owned()).collect();
        rule.check(path, &names)
    }

    #[test]
    fn meet_codes_are_three_four_three_lowercase_letters() {
        for good in ["/abc-defg-hij", "/zzz-zzzz-zzz"] {
            assert!(is_meet_code(good), "{good}");
        }
        for bad in [
            "/",
            "/abc",
            "/abc-defg-hi",
            "/ABC-defg-hij",
            "/abc-defg-hij/x",
            "/a1c-defg-hij",
            "abc-defg-hij",
        ] {
            assert!(!is_meet_code(bad), "{bad}");
        }
    }

    #[test]
    fn encoded_separators_and_bounce_parameters_are_refused_on_every_host() {
        let zoom = &MEETING_LINK_HOSTS[1];
        assert_eq!(check(zoom, "/j/123", &[]), Ok(()));
        assert_eq!(check(zoom, "/j/123", &["pwd"]), Ok(()));
        assert_eq!(
            check(zoom, "/j/..%2f..%2furl", &[]),
            Err(LinkRefusal::EncodedSeparator)
        );
        assert_eq!(
            check(zoom, "/j/%2E%2E/x", &[]),
            Err(LinkRefusal::EncodedSeparator)
        );
        for name in ["q", "Q", "url", "continue", "redirect_uri", "next"] {
            assert_eq!(
                check(zoom, "/j/123", &[name]),
                Err(LinkRefusal::RedirectParameter),
                "{name}"
            );
        }
    }

    #[test]
    fn a_prefix_needs_something_after_it() {
        let zoom = &MEETING_LINK_HOSTS[1];
        assert_eq!(check(zoom, "/j/", &[]), Err(LinkRefusal::PathNotAllowed));
        assert_eq!(check(zoom, "/j", &[]), Err(LinkRefusal::PathNotAllowed));
    }
}
