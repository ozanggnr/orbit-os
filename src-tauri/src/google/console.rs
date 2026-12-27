//! The Google Cloud Console pages the setup guide opens (UI-7a, ADR-0036).
//!
//! The frontend names a page; Rust owns the address. Each address is a fixed https URL on one host with an
//! exact path, checked again by `CONSOLE_HOSTS` when it is opened.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ConsolePage {
    CreateProject,
    CalendarApi,
    TasksApi,
    Branding,
    Audience,
    Clients,
}

impl ConsolePage {
    pub fn url(self) -> &'static str {
        match self {
            Self::CreateProject => "https://console.cloud.google.com/projectcreate",
            Self::CalendarApi => {
                "https://console.cloud.google.com/apis/library/calendar-json.googleapis.com"
            }
            Self::TasksApi => "https://console.cloud.google.com/apis/library/tasks.googleapis.com",
            Self::Branding => "https://console.cloud.google.com/auth/branding",
            Self::Audience => "https://console.cloud.google.com/auth/audience",
            Self::Clients => "https://console.cloud.google.com/auth/clients",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::ctx::{validate_allowlisted_https_url, CONSOLE_HOSTS};

    #[test]
    fn every_page_passes_the_console_allowlist_and_nothing_else_does() {
        for page in [
            ConsolePage::CreateProject,
            ConsolePage::CalendarApi,
            ConsolePage::TasksApi,
            ConsolePage::Branding,
            ConsolePage::Audience,
            ConsolePage::Clients,
        ] {
            assert!(
                validate_allowlisted_https_url(page.url(), &CONSOLE_HOSTS).is_ok(),
                "{page:?}"
            );
        }
        for bad in [
            "https://console.cloud.google.com/auth/clients?continue=https://evil.example.com",
            "https://console.cloud.google.com/logout",
            "https://console.cloud.google.com/auth/clients/../../x",
            "http://console.cloud.google.com/auth/clients",
            "https://console.cloud.google.com.evil.example.com/auth/clients",
            "https://accounts.google.com/auth/clients",
        ] {
            assert!(
                validate_allowlisted_https_url(bad, &CONSOLE_HOSTS).is_err(),
                "{bad}"
            );
        }
    }
}
