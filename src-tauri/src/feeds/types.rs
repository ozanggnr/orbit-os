//! Wire types of the calendar feeds (UI-7a). They carry the feed's name and a masked address, never the URL.

use serde::{Deserialize, Serialize};
use specta::Type;

/// Why a feed could not be added or read. Closed: no URL, host or response text travels with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum FeedErrorKind {
    /// The address is not a web address.
    InvalidUrl,
    /// The address does not start with https:// (or webcal://).
    NotHttps,
    /// The address contains a user name or password.
    CredentialsInUrl,
    /// The address, or where it redirects, points at this computer or a private network.
    NotPublic,
    /// A port other than 443.
    UnsupportedPort,
    Network,
    Timeout,
    TooLarge,
    TooManyRedirects,
    /// The server answered 404 or 410.
    NotFound,
    /// The server answered 401 or 403.
    Denied,
    BadResponse,
    /// The response is not an iCalendar file.
    NotCalendar,
    /// The saved address is missing from the credential store.
    CredentialMissing,
    NoSecureStorage,
    Storage,
    LimitReached,
    RateLimited,
    InvalidName,
}

impl FeedErrorKind {
    /// Stable short code kept in the database (at most 32 characters).
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidUrl => "invalidUrl",
            Self::NotHttps => "notHttps",
            Self::CredentialsInUrl => "credentialsInUrl",
            Self::NotPublic => "notPublic",
            Self::UnsupportedPort => "unsupportedPort",
            Self::Network => "network",
            Self::Timeout => "timeout",
            Self::TooLarge => "tooLarge",
            Self::TooManyRedirects => "tooManyRedirects",
            Self::NotFound => "notFound",
            Self::Denied => "denied",
            Self::BadResponse => "badResponse",
            Self::NotCalendar => "notCalendar",
            Self::CredentialMissing => "credentialMissing",
            Self::NoSecureStorage => "noSecureStorage",
            Self::Storage => "storage",
            Self::LimitReached => "limitReached",
            Self::RateLimited => "rateLimited",
            Self::InvalidName => "invalidName",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        const ALL: [FeedErrorKind; 19] = [
            FeedErrorKind::InvalidUrl,
            FeedErrorKind::NotHttps,
            FeedErrorKind::CredentialsInUrl,
            FeedErrorKind::NotPublic,
            FeedErrorKind::UnsupportedPort,
            FeedErrorKind::Network,
            FeedErrorKind::Timeout,
            FeedErrorKind::TooLarge,
            FeedErrorKind::TooManyRedirects,
            FeedErrorKind::NotFound,
            FeedErrorKind::Denied,
            FeedErrorKind::BadResponse,
            FeedErrorKind::NotCalendar,
            FeedErrorKind::CredentialMissing,
            FeedErrorKind::NoSecureStorage,
            FeedErrorKind::Storage,
            FeedErrorKind::LimitReached,
            FeedErrorKind::RateLimited,
            FeedErrorKind::InvalidName,
        ];
        ALL.into_iter().find(|k| k.code() == code)
    }
}

/// One calendar feed as the Settings page shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FeedInfo {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// Site name with the secret part hidden, for example `calendar.example.com/••••`.
    pub masked_url: String,
    #[specta(type = Option<specta_typescript::Number>)]
    pub last_updated_ms: Option<f64>,
    pub last_error: Option<FeedErrorKind>,
    pub event_count: u32,
    pub refreshing: bool,
}

/// What every feed command answers: the list as it is now, and the reason when the action did not work.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FeedResult {
    pub feeds: Vec<FeedInfo>,
    pub error: Option<FeedErrorKind>,
}

/// Answer of "Remove all connections": how many stored secrets could not be deleted (0 when all is gone).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoveAllResult {
    pub failed: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_round_trips_through_its_database_code() {
        for code in [
            "invalidUrl",
            "notHttps",
            "credentialsInUrl",
            "notPublic",
            "unsupportedPort",
            "network",
            "timeout",
            "tooLarge",
            "tooManyRedirects",
            "notFound",
            "denied",
            "badResponse",
            "notCalendar",
            "credentialMissing",
            "noSecureStorage",
            "storage",
            "limitReached",
            "rateLimited",
            "invalidName",
        ] {
            let kind = FeedErrorKind::from_code(code).unwrap();
            assert_eq!(kind.code(), code);
            assert!(code.len() <= 32);
        }
        assert!(FeedErrorKind::from_code("nope").is_none());
    }
}
