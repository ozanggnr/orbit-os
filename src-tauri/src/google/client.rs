//! Google Calendar & Tasks read-only API calls over `Ctx::http_send` (`www.googleapis.com` only),
//! with 401 -> refresh -> retry once, bounded pagination, ETag support, and `429`/`5xx` handling.

use std::collections::BTreeMap;

use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime, UtcOffset};
use url::Url;

use super::mapping::{
    map_calendar_list, map_events, map_task_lists, map_tasks, EventsListResponse,
    MappedCalendarData, MappedTasksData, TasksListResponse, MAX_EVENTS_TOTAL, MAX_TASKS_TOTAL,
};
use super::state::{GoogleCalendarInfo, GoogleErrorKind};
use super::token::{TokenError, TokenManager};
use crate::providers::ctx::{Ctx, HttpMethod, HttpRequest, HttpResponse};
use crate::providers::ProviderError;

const CALENDAR_LIST_URL: &str = "https://www.googleapis.com/calendar/v3/users/me/calendarList";
const CALENDAR_EVENTS_BASE: &str = "https://www.googleapis.com/calendar/v3/calendars";
const TASK_LISTS_URL: &str = "https://www.googleapis.com/tasks/v1/users/@me/lists";
const TASKS_BASE: &str = "https://www.googleapis.com/tasks/v1/lists";
const MAX_PAGES_PER_FEED: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiError {
    InvalidGrant,
    InvalidClient,
    /// The project has not enabled this API (Google answers 403 `accessNotConfigured`).
    ApiNotEnabled(GoogleApi),
    RateLimited(Option<u64>),
    Server,
    Network,
    InvalidResponse,
    NotModified,
}

/// Which Google API a request went to, so a "not enabled" answer can name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoogleApi {
    Calendar,
    Tasks,
}

fn api_of(url: &str) -> GoogleApi {
    if url.contains("/tasks/v1/") {
        GoogleApi::Tasks
    } else {
        GoogleApi::Calendar
    }
}

/// True for the 403 Google sends when the API is switched off for the project.
fn is_api_not_enabled(body: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(body) else {
        return false;
    };
    text.contains("accessNotConfigured") || text.contains("SERVICE_DISABLED")
}

impl From<TokenError> for ApiError {
    fn from(value: TokenError) -> Self {
        match value {
            TokenError::InvalidGrant | TokenError::NoRefreshToken => Self::InvalidGrant,
            TokenError::InvalidClient => Self::InvalidClient,
            TokenError::RateLimited(r) => Self::RateLimited(r),
            TokenError::Server => Self::Server,
            TokenError::InvalidResponse => Self::InvalidResponse,
            TokenError::Network | TokenError::NotConfigured | TokenError::KeychainUnavailable => {
                Self::Network
            }
        }
    }
}

impl From<ApiError> for GoogleErrorKind {
    fn from(value: ApiError) -> Self {
        match value {
            ApiError::InvalidGrant => Self::InvalidGrant,
            ApiError::InvalidClient => Self::InvalidClient,
            ApiError::ApiNotEnabled(GoogleApi::Calendar) => Self::ApiNotEnabledCalendar,
            ApiError::ApiNotEnabled(GoogleApi::Tasks) => Self::ApiNotEnabledTasks,
            ApiError::RateLimited(_) => Self::RateLimited,
            ApiError::Server => Self::Server,
            ApiError::InvalidResponse => Self::InvalidResponse,
            ApiError::Network | ApiError::NotModified => Self::Network,
        }
    }
}

/// Performs an authenticated GET with transparent single-retry after a `401 Unauthorized`.
async fn authed_get(
    ctx: &Ctx,
    tokens: &TokenManager,
    url: &str,
    etag: Option<&str>,
) -> Result<HttpResponse, ApiError> {
    let token = tokens.access_token(ctx, false).await?;
    let resp = send_get(ctx, url, token.expose(), etag).await?;
    if resp.status == 401 {
        let refreshed = tokens.access_token_replacing(ctx, &token).await?;
        let retry = send_get(ctx, url, refreshed.expose(), etag).await?;
        return check_status(retry, api_of(url));
    }
    check_status(resp, api_of(url))
}

async fn send_get(
    ctx: &Ctx,
    url: &str,
    bearer: &str,
    etag: Option<&str>,
) -> Result<HttpResponse, ApiError> {
    ctx.http_send(HttpRequest {
        method: HttpMethod::Get,
        url,
        bearer: Some(bearer),
        if_none_match: etag,
        form: None,
        json: None,
    })
    .await
    .map_err(|err| match err {
        ProviderError::Timeout | ProviderError::Unavailable(_) => ApiError::Network,
        _ => ApiError::InvalidResponse,
    })
}

fn check_status(resp: HttpResponse, api: GoogleApi) -> Result<HttpResponse, ApiError> {
    match resp.status {
        200..=299 => Ok(resp),
        304 => Err(ApiError::NotModified),
        401 => Err(ApiError::InvalidGrant),
        403 if is_api_not_enabled(&resp.body) => Err(ApiError::ApiNotEnabled(api)),
        429 => Err(ApiError::RateLimited(resp.retry_after_secs)),
        500..=599 => Err(ApiError::Server),
        _ => Err(ApiError::InvalidResponse),
    }
}

pub async fn fetch_calendars(
    ctx: &Ctx,
    tokens: &TokenManager,
    etag: Option<&str>,
) -> Result<(Vec<GoogleCalendarInfo>, Option<String>), ApiError> {
    let url = format!("{CALENDAR_LIST_URL}?maxResults=50&minAccessRole=reader");
    let resp = authed_get(ctx, tokens, &url, etag).await?;
    let list = map_calendar_list(&resp.body).map_err(|_| ApiError::InvalidResponse)?;
    Ok((list, resp.etag))
}

/// Fetches events from 45 days ago to 75 days ahead across selected calendars (the month view shows the month
/// before and after the current one), capped at 500 total. One request window; no extra network calls.
pub async fn fetch_events(
    ctx: &Ctx,
    tokens: &TokenManager,
    calendars: &[GoogleCalendarInfo],
    selected_ids: &[String],
    show_declined: bool,
    now_ms: i64,
) -> Result<MappedCalendarData, ApiError> {
    let now_dt =
        OffsetDateTime::from_unix_timestamp(now_ms / 1_000).unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let time_min = (now_dt - Duration::days(crate::google::mapping::WINDOW_BACK_DAYS))
        .format(&Rfc3339)
        .map_err(|_| ApiError::InvalidResponse)?;
    let time_max = (now_dt + Duration::days(crate::google::mapping::WINDOW_AHEAD_DAYS))
        .format(&Rfc3339)
        .map_err(|_| ApiError::InvalidResponse)?;
    // All-day events carry their exact `YYYY-MM-DD` `start_date` for local grouping in the UI,
    // avoiding unsound multi-threaded local-offset queries on Unix.
    let local_offset = UtcOffset::UTC;

    let active: Vec<&GoogleCalendarInfo> = if selected_ids.is_empty() {
        calendars.iter().filter(|c| c.primary).collect()
    } else {
        calendars
            .iter()
            .filter(|c| selected_ids.contains(&c.id))
            .collect()
    };

    let mut combined = MappedCalendarData::default();
    for cal in active {
        if combined.events.len() >= MAX_EVENTS_TOTAL {
            break;
        }
        let mut page_token: Option<String> = None;
        for _ in 0..MAX_PAGES_PER_FEED {
            let remaining = MAX_EVENTS_TOTAL.saturating_sub(combined.events.len());
            if remaining == 0 {
                break;
            }
            let url = build_events_url(&cal.id, &time_min, &time_max, page_token.as_deref())?;
            let resp = authed_get(ctx, tokens, &url, None).await?;
            let page: EventsListResponse =
                serde_json::from_slice(&resp.body).map_err(|_| ApiError::InvalidResponse)?;
            combined.event_keys.extend(event_keys_of(&page.items));
            let mapped = map_events(
                &cal.id,
                &cal.name,
                page.items,
                show_declined,
                now_ms,
                local_offset,
                remaining,
            );
            combined.events.extend(mapped.events);
            combined.planets.extend(mapped.planets);
            combined.action_urls.extend(mapped.action_urls);
            page_token = page.next_page_token.filter(|s| !s.is_empty());
            if page_token.is_none() {
                break;
            }
        }
    }
    combined.events.sort_by(|a, b| {
        b.all_day
            .cmp(&a.all_day)
            .then_with(|| a.starts_at.total_cmp_opt(&b.starts_at))
            .then_with(|| a.title.cmp(&b.title))
    });
    Ok(combined)
}

/// `uid|start` keys for the events of one page; a calendar feed copy of the same event is dropped.
fn event_keys_of(items: &[crate::google::mapping::RawEvent]) -> Vec<String> {
    items
        .iter()
        .filter_map(|raw| {
            let uid = raw.i_cal_uid.as_deref()?;
            let start = raw.start.as_ref()?;
            if let Some(date) = start.date.as_deref() {
                return Some(crate::feeds::expand::dedupe_key(uid, true, Some(date), 0));
            }
            let ms = crate::google::mapping::parse_rfc3339_ms(start.date_time.as_deref()?)?;
            Some(crate::feeds::expand::dedupe_key(uid, false, None, ms))
        })
        .collect()
}

trait OptF64Cmp {
    fn total_cmp_opt(&self, other: &Self) -> std::cmp::Ordering;
}

impl OptF64Cmp for Option<f64> {
    fn total_cmp_opt(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (Some(a), Some(b)) => a.total_cmp(b),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
    }
}

fn build_events_url(
    calendar_id: &str,
    time_min: &str,
    time_max: &str,
    page_token: Option<&str>,
) -> Result<String, ApiError> {
    let mut url = Url::parse(CALENDAR_EVENTS_BASE).map_err(|_| ApiError::InvalidResponse)?;
    {
        let mut segs = url
            .path_segments_mut()
            .map_err(|_| ApiError::InvalidResponse)?;
        segs.push(calendar_id);
        segs.push("events");
    }
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("singleEvents", "true")
            .append_pair("orderBy", "startTime")
            .append_pair("timeMin", time_min)
            .append_pair("timeMax", time_max)
            .append_pair("maxResults", "100");
        if let Some(token) = page_token {
            q.append_pair("pageToken", token);
        }
    }
    Ok(url.into())
}

pub async fn fetch_tasks(ctx: &Ctx, tokens: &TokenManager) -> Result<MappedTasksData, ApiError> {
    let url = format!("{TASK_LISTS_URL}?maxResults=20");
    let resp = authed_get(ctx, tokens, &url, None).await?;
    let lists = map_task_lists(&resp.body).map_err(|_| ApiError::InvalidResponse)?;

    let mut combined = MappedTasksData::default();
    for (list_id, list_title) in lists {
        if combined.tasks.len() >= MAX_TASKS_TOTAL {
            break;
        }
        let mut page_token: Option<String> = None;
        for _ in 0..MAX_PAGES_PER_FEED {
            let remaining = MAX_TASKS_TOTAL.saturating_sub(combined.tasks.len());
            if remaining == 0 {
                break;
            }
            let url = build_tasks_url(&list_id, page_token.as_deref())?;
            let resp = authed_get(ctx, tokens, &url, None).await?;
            let page: TasksListResponse =
                serde_json::from_slice(&resp.body).map_err(|_| ApiError::InvalidResponse)?;
            let mapped = map_tasks(&list_id, &list_title, page.items, remaining);
            combined.tasks.extend(mapped.tasks);
            combined.planets.extend(mapped.planets);
            combined.action_urls.extend(mapped.action_urls);
            page_token = page.next_page_token.filter(|s| !s.is_empty());
            if page_token.is_none() {
                break;
            }
        }
    }
    let _ = BTreeMap::<String, String>::new();
    Ok(combined)
}

fn build_tasks_url(list_id: &str, page_token: Option<&str>) -> Result<String, ApiError> {
    let mut url = Url::parse(TASKS_BASE).map_err(|_| ApiError::InvalidResponse)?;
    {
        let mut segs = url
            .path_segments_mut()
            .map_err(|_| ApiError::InvalidResponse)?;
        segs.push(list_id);
        segs.push("tasks");
    }
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("showCompleted", "false")
            .append_pair("showHidden", "false")
            .append_pair("maxResults", "100");
        if let Some(token) = page_token {
            q.append_pair("pageToken", token);
        }
    }
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forbidden(body: &str) -> HttpResponse {
        HttpResponse {
            status: 403,
            etag: None,
            retry_after_secs: None,
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn a_disabled_api_names_which_api() {
        let body = r#"{"error":{"code":403,"errors":[{"reason":"accessNotConfigured"}]}}"#;
        assert_eq!(
            check_status(forbidden(body), api_of(CALENDAR_LIST_URL)).unwrap_err(),
            ApiError::ApiNotEnabled(GoogleApi::Calendar)
        );
        assert_eq!(
            check_status(forbidden(body), api_of(TASK_LISTS_URL)).unwrap_err(),
            ApiError::ApiNotEnabled(GoogleApi::Tasks)
        );
        assert_eq!(
            GoogleErrorKind::from(ApiError::ApiNotEnabled(GoogleApi::Tasks)),
            GoogleErrorKind::ApiNotEnabledTasks
        );
    }

    #[test]
    fn another_403_is_not_reported_as_a_disabled_api() {
        assert_eq!(
            check_status(
                forbidden(r#"{"error":{"message":"nope"}}"#),
                GoogleApi::Calendar
            )
            .unwrap_err(),
            ApiError::InvalidResponse
        );
    }
}
