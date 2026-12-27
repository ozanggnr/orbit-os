//! Google Tasks for the Tasks tab: lists, tasks, and (only when the user allowed it) writes
//! (UI-7b, ADR-0037).
//!
//! Every request is pinned to five endpoint and method pairs (`tasklists.list`, `tasks.list`,
//! `tasks.insert`, `tasks.patch`, `tasks.delete`); anything else is refused before it leaves the app.
//! Ids from the page are checked against the Google id character set and length, and are percent
//! encoded into the path. Titles and notes are bounded and stripped of control characters. Writes are
//! limited to 30 a minute and stop for a while after Google answers 429 or 5xx. Titles, notes and ids
//! are never logged.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Map, Value};
use time::Date;
use url::Url;

use super::mapping::RawTask;
use super::state::{GoogleAccountState, GoogleTaskList, GoogleTaskRow};
use super::token::TokenError;
use super::{now_ms, save_setting, GoogleService, SETTING_SCOPES, SETTING_TASK_EDITING};
use crate::providers::ctx::{HttpMethod, HttpRequest, HttpResponse};
use crate::providers::ProviderError;

const TASKS_ROOT: &str = "https://www.googleapis.com/tasks/v1";
const GOOGLE_API_HOST: &str = "www.googleapis.com";
pub const MAX_TITLE_CHARS: usize = 1024;
pub const MAX_NOTES_CHARS: usize = 8192;
pub const MAX_ID_LEN: usize = 128;
pub const WRITES_PER_MINUTE: usize = 30;
const WRITE_WINDOW_MS: i64 = 60_000;
const MAX_LISTS: usize = 50;
const MAX_LIST_TITLE_CHARS: usize = 120;
const MAX_PAGES: usize = 3;
const MAX_TASKS_PER_LIST: usize = 300;
const SERVER_PAUSE_MS: i64 = 10_000;
const RATE_LIMIT_PAUSE_MS: i64 = 60_000;
const MAX_PAUSE_MS: i64 = 10 * 60_000;
const QUERY_NAMES: [&str; 4] = ["maxResults", "showCompleted", "showHidden", "pageToken"];
const READ_ONLY_SCOPES: &str =
    "https://www.googleapis.com/auth/calendar.readonly https://www.googleapis.com/auth/tasks.readonly";

/// Why a Tasks call did not happen or did not work. Closed set; no Google text crosses the boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskOpError {
    /// Not signed in to Google.
    NotConnected,
    /// The sign-in is no longer valid and needs a new one.
    NeedsReconnect,
    /// "Allow editing tasks" is off.
    EditingOff,
    /// Google did not grant, or no longer grants, the Tasks write scope.
    NeedsScope,
    /// The list or task is gone (404 or 410).
    NotFound,
    /// Too many writes, or Google asked to slow down (429).
    RateLimited,
    Server,
    Network,
    /// The input is not acceptable (id, title, notes or day).
    Invalid,
}

/// At most [`WRITES_PER_MINUTE`] writes in any sliding minute.
#[derive(Debug, Default)]
pub struct WriteLimiter {
    calls: Vec<i64>,
}

impl WriteLimiter {
    pub fn allow(&mut self, now_ms: i64) -> bool {
        self.calls
            .retain(|t| now_ms.saturating_sub(*t) < WRITE_WINDOW_MS);
        if self.calls.len() >= WRITES_PER_MINUTE {
            return false;
        }
        self.calls.push(now_ms);
        true
    }
}

/// A Google list or task id: letters, digits, `-` and `_`, up to 128 characters.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A calendar day written `YYYY-MM-DD`.
pub fn valid_day(text: &str) -> bool {
    let Ok(format) = time::format_description::parse_borrowed::<2>("[year]-[month]-[day]") else {
        return false;
    };
    text.len() == 10 && Date::parse(text, &format).is_ok()
}

fn strip_controls(raw: &str, keep_newlines: bool) -> String {
    raw.chars()
        .filter(|c| !c.is_control() || (keep_newlines && *c == '\n'))
        .collect()
}

pub fn clean_title(raw: &str) -> Result<String, TaskOpError> {
    let text = strip_controls(raw, false);
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_TITLE_CHARS {
        return Err(TaskOpError::Invalid);
    }
    Ok(text.to_owned())
}

pub fn clean_notes(raw: Option<&str>) -> Result<Option<String>, TaskOpError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let text = strip_controls(raw, true);
    let text = text.trim();
    if text.chars().count() > MAX_NOTES_CHARS {
        return Err(TaskOpError::Invalid);
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

fn clean_due(raw: Option<&str>) -> Result<Option<String>, TaskOpError> {
    match raw.map(str::trim) {
        None | Some("") => Ok(None),
        Some(day) if valid_day(day) => Ok(Some(day.to_owned())),
        Some(_) => Err(TaskOpError::Invalid),
    }
}

/// Google keeps only the day of a due date and writes it as midnight UTC.
fn due_to_google(day: &str) -> String {
    format!("{day}T00:00:00.000Z")
}

fn due_from_google(due: Option<&str>) -> Option<String> {
    let day = due?.get(..10)?;
    valid_day(day).then(|| day.to_owned())
}

fn lists_url() -> String {
    format!("{TASKS_ROOT}/users/@me/lists?maxResults=100")
}

fn tasks_url(
    list_id: &str,
    task_id: Option<&str>,
    query: &[(&str, &str)],
) -> Result<String, TaskOpError> {
    if !valid_id(list_id) || task_id.is_some_and(|id| !valid_id(id)) {
        return Err(TaskOpError::Invalid);
    }
    let mut url = Url::parse(TASKS_ROOT).map_err(|_| TaskOpError::Invalid)?;
    {
        let mut segments = url.path_segments_mut().map_err(|_| TaskOpError::Invalid)?;
        segments.push("lists").push(list_id).push("tasks");
        if let Some(id) = task_id {
            segments.push(id);
        }
    }
    if !query.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (name, value) in query {
            pairs.append_pair(name, value);
        }
    }
    Ok(url.into())
}

/// True only for the five calls the Tasks tab makes: this host, these paths, these methods, valid ids.
pub fn pinned(method: HttpMethod, url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https"
        || parsed.host_str() != Some(GOOGLE_API_HOST)
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.fragment().is_some()
    {
        return false;
    }
    let reads = matches!(method, HttpMethod::Get);
    if parsed
        .query_pairs()
        .any(|(name, _)| !reads || !QUERY_NAMES.contains(&name.as_ref()))
    {
        return false;
    }
    let Some(segments) = parsed.path_segments() else {
        return false;
    };
    let parts: Vec<&str> = segments.collect();
    match (method, parts.as_slice()) {
        (HttpMethod::Get, ["tasks", "v1", "users", "@me", "lists"]) => true,
        (HttpMethod::Get | HttpMethod::PostJson, ["tasks", "v1", "lists", list, "tasks"]) => {
            valid_id(list)
        }
        (
            HttpMethod::PatchJson | HttpMethod::Delete,
            ["tasks", "v1", "lists", list, "tasks", task],
        ) => valid_id(list) && valid_id(task),
        _ => false,
    }
}

fn token_error(error: TokenError) -> TaskOpError {
    match error {
        TokenError::InvalidGrant | TokenError::NoRefreshToken | TokenError::InvalidClient => {
            TaskOpError::NeedsReconnect
        }
        TokenError::RateLimited(_) => TaskOpError::RateLimited,
        TokenError::Server => TaskOpError::Server,
        TokenError::Network
        | TokenError::NotConfigured
        | TokenError::KeychainUnavailable
        | TokenError::InvalidResponse => TaskOpError::Network,
    }
}

fn mentions(body: &[u8], needles: &[&str]) -> bool {
    std::str::from_utf8(body).is_ok_and(|text| needles.iter().any(|n| text.contains(n)))
}

fn row_from(list_id: &str, raw: RawTask) -> Option<GoogleTaskRow> {
    let id = raw.id.filter(|id| valid_id(id))?;
    if raw.deleted {
        return None;
    }
    let title: String = strip_controls(raw.title.as_deref().unwrap_or(""), false)
        .trim()
        .chars()
        .take(MAX_TITLE_CHARS)
        .collect();
    let notes: String = strip_controls(raw.notes.as_deref().unwrap_or(""), true)
        .trim()
        .chars()
        .take(MAX_NOTES_CHARS)
        .collect();
    Some(GoogleTaskRow {
        id,
        list_id: list_id.to_owned(),
        title: if title.is_empty() {
            "Untitled task".to_owned()
        } else {
            title
        },
        notes: (!notes.is_empty()).then_some(notes),
        due: due_from_google(raw.due.as_deref()),
        done: raw.status.as_deref() == Some("completed"),
    })
}

#[derive(Debug, Deserialize)]
struct ListsResponse {
    #[serde(default)]
    items: Vec<RawList>,
}

#[derive(Debug, Deserialize)]
struct RawList {
    id: Option<String>,
    title: Option<String>,
}

impl GoogleService {
    fn require_connected(&self) -> Result<(), TaskOpError> {
        match self.lock().machine.state {
            GoogleAccountState::Connected => Ok(()),
            GoogleAccountState::ReauthNeeded => Err(TaskOpError::NeedsReconnect),
            _ => Err(TaskOpError::NotConnected),
        }
    }

    /// Writing needs a live sign-in, the user's "Allow editing tasks", and the granted scope.
    fn require_write(&self) -> Result<(), TaskOpError> {
        self.require_connected()?;
        let guard = self.lock();
        if !guard.task_editing {
            return Err(TaskOpError::EditingOff);
        }
        if !guard.tasks_write_granted {
            return Err(TaskOpError::NeedsScope);
        }
        Ok(())
    }

    /// Takes one write from the minute's allowance, unless Google asked us to pause.
    fn admit(&self, write: bool) -> Result<(), TaskOpError> {
        let now = now_ms();
        let mut guard = self.lock();
        if now < guard.task_pause_until_ms {
            return Err(TaskOpError::RateLimited);
        }
        if write && !guard.write_limiter.allow(now) {
            return Err(TaskOpError::RateLimited);
        }
        Ok(())
    }

    fn pause_tasks(&self, ms: i64) {
        let until = now_ms().saturating_add(ms.clamp(0, MAX_PAUSE_MS));
        let mut guard = self.lock();
        guard.task_pause_until_ms = guard.task_pause_until_ms.max(until);
    }

    /// Google says the token has no write scope: stop writing and show what is really granted.
    fn scope_lost(&self) {
        let status = {
            let mut guard = self.lock();
            guard.tasks_write_granted = false;
            guard.task_editing = false;
            super::snapshot_status(&guard, guard.stale)
        };
        save_setting(&self.db, SETTING_TASK_EDITING, None);
        save_setting(
            &self.db,
            SETTING_SCOPES,
            Some(super::pkce::known_scopes(READ_ONLY_SCOPES)),
        );
        self.events.status_changed(status);
    }

    async fn send_tasks(
        &self,
        method: HttpMethod,
        url: &str,
        bearer: &str,
        body: Option<&str>,
    ) -> Result<HttpResponse, TaskOpError> {
        self.ctx
            .http_send(HttpRequest {
                method,
                url,
                bearer: Some(bearer),
                if_none_match: None,
                form: None,
                json: body,
            })
            .await
            .map_err(|error| match error {
                ProviderError::Timeout | ProviderError::Unavailable(_) => TaskOpError::Network,
                _ => TaskOpError::Invalid,
            })
    }

    /// One pinned Tasks request: limits, bearer, one refresh after a 401, and the status mapping.
    async fn tasks_call(
        &self,
        method: HttpMethod,
        url: &str,
        body: Option<&str>,
    ) -> Result<HttpResponse, TaskOpError> {
        if !pinned(method, url) {
            return Err(TaskOpError::Invalid);
        }
        self.admit(!matches!(method, HttpMethod::Get))?;
        let token = self
            .tokens
            .access_token(&self.ctx, false)
            .await
            .map_err(token_error)?;
        let mut response = self.send_tasks(method, url, token.expose(), body).await?;
        if response.status == 401 {
            let fresh = self
                .tokens
                .access_token_replacing(&self.ctx, &token)
                .await
                .map_err(token_error)?;
            response = self.send_tasks(method, url, fresh.expose(), body).await?;
        }
        self.check_task_status(response)
    }

    fn check_task_status(&self, response: HttpResponse) -> Result<HttpResponse, TaskOpError> {
        match response.status {
            200..=299 => Ok(response),
            401 => Err(TaskOpError::NeedsReconnect),
            403 if mentions(
                &response.body,
                &[
                    "insufficientPermissions",
                    "ACCESS_TOKEN_SCOPE_INSUFFICIENT",
                    "insufficient authentication scopes",
                ],
            ) =>
            {
                self.scope_lost();
                Err(TaskOpError::NeedsScope)
            }
            403 => Err(TaskOpError::Server),
            404 | 410 => Err(TaskOpError::NotFound),
            429 => {
                let wait = response
                    .retry_after_secs
                    .map_or(RATE_LIMIT_PAUSE_MS, |s| (s as i64).saturating_mul(1_000));
                self.pause_tasks(wait);
                Err(TaskOpError::RateLimited)
            }
            500..=599 => {
                self.pause_tasks(SERVER_PAUSE_MS);
                Err(TaskOpError::Server)
            }
            _ => Err(TaskOpError::Invalid),
        }
    }

    /// The user's task lists. Works with the read-only sign-in.
    pub async fn task_lists(&self) -> Result<Vec<GoogleTaskList>, TaskOpError> {
        self.require_connected()?;
        let response = self.tasks_call(HttpMethod::Get, &lists_url(), None).await?;
        let parsed: ListsResponse =
            serde_json::from_slice(&response.body).map_err(|_| TaskOpError::Server)?;
        Ok(parsed
            .items
            .into_iter()
            .filter_map(|raw| {
                let id = raw.id.filter(|id| valid_id(id))?;
                let title: String = strip_controls(raw.title.as_deref().unwrap_or(""), false)
                    .trim()
                    .chars()
                    .take(MAX_LIST_TITLE_CHARS)
                    .collect();
                Some(GoogleTaskList {
                    id,
                    title: if title.is_empty() {
                        "Tasks".to_owned()
                    } else {
                        title
                    },
                })
            })
            .take(MAX_LISTS)
            .collect())
    }

    /// The tasks of one list, in Google's order. Completed tasks only when asked for.
    pub async fn tasks_in_list(
        &self,
        list_id: &str,
        show_completed: bool,
    ) -> Result<Vec<GoogleTaskRow>, TaskOpError> {
        self.require_connected()?;
        let flag = if show_completed { "true" } else { "false" };
        let mut rows: Vec<GoogleTaskRow> = Vec::new();
        let mut page: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut query = vec![
                ("showCompleted", flag),
                ("showHidden", flag),
                ("maxResults", "100"),
            ];
            if let Some(token) = page.as_deref() {
                query.push(("pageToken", token));
            }
            let url = tasks_url(list_id, None, &query)?;
            let response = self.tasks_call(HttpMethod::Get, &url, None).await?;
            let parsed: super::mapping::TasksListResponse =
                serde_json::from_slice(&response.body).map_err(|_| TaskOpError::Server)?;
            rows.extend(
                parsed
                    .items
                    .into_iter()
                    .filter_map(|raw| row_from(list_id, raw)),
            );
            page = parsed.next_page_token.filter(|t| !t.is_empty());
            if page.is_none() || rows.len() >= MAX_TASKS_PER_LIST {
                break;
            }
        }
        rows.truncate(MAX_TASKS_PER_LIST);
        Ok(rows)
    }

    fn one_row(list_id: &str, response: &HttpResponse) -> Result<GoogleTaskRow, TaskOpError> {
        let raw: RawTask =
            serde_json::from_slice(&response.body).map_err(|_| TaskOpError::Server)?;
        row_from(list_id, raw).ok_or(TaskOpError::Server)
    }

    /// Adds a task. Needs "Allow editing tasks".
    pub async fn task_create(
        self: &Arc<Self>,
        list_id: &str,
        title: &str,
        due: Option<&str>,
        notes: Option<&str>,
    ) -> Result<GoogleTaskRow, TaskOpError> {
        self.require_write()?;
        let title = clean_title(title)?;
        let due = clean_due(due)?;
        let notes = clean_notes(notes)?;
        let url = tasks_url(list_id, None, &[])?;
        let mut body = Map::new();
        body.insert("title".to_owned(), Value::String(title));
        if let Some(day) = due {
            body.insert("due".to_owned(), Value::String(due_to_google(&day)));
        }
        if let Some(text) = notes {
            body.insert("notes".to_owned(), Value::String(text));
        }
        let body = Value::Object(body).to_string();
        let response = self
            .tasks_call(HttpMethod::PostJson, &url, Some(&body))
            .await?;
        let row = Self::one_row(list_id, &response)?;
        self.after_task_write();
        Ok(row)
    }

    /// Changes a task's title and due day (`None` clears the day).
    pub async fn task_update(
        self: &Arc<Self>,
        list_id: &str,
        task_id: &str,
        title: &str,
        due: Option<&str>,
    ) -> Result<GoogleTaskRow, TaskOpError> {
        self.require_write()?;
        let title = clean_title(title)?;
        let due = clean_due(due)?;
        let url = tasks_url(list_id, Some(task_id), &[])?;
        let body = json!({
            "title": title,
            "due": due.map(|day| due_to_google(&day)),
        })
        .to_string();
        let response = self
            .tasks_call(HttpMethod::PatchJson, &url, Some(&body))
            .await?;
        let row = Self::one_row(list_id, &response)?;
        self.after_task_write();
        Ok(row)
    }

    /// Marks a task done, or open again.
    pub async fn task_set_done(
        self: &Arc<Self>,
        list_id: &str,
        task_id: &str,
        done: bool,
    ) -> Result<GoogleTaskRow, TaskOpError> {
        self.require_write()?;
        let url = tasks_url(list_id, Some(task_id), &[])?;
        let body = if done {
            json!({ "status": "completed" })
        } else {
            json!({ "status": "needsAction", "completed": null })
        }
        .to_string();
        let response = self
            .tasks_call(HttpMethod::PatchJson, &url, Some(&body))
            .await?;
        let row = Self::one_row(list_id, &response)?;
        self.after_task_write();
        Ok(row)
    }

    /// Deletes a task for good. The Tasks tab delays this call by the undo window.
    pub async fn task_delete(
        self: &Arc<Self>,
        list_id: &str,
        task_id: &str,
    ) -> Result<(), TaskOpError> {
        self.require_write()?;
        let url = tasks_url(list_id, Some(task_id), &[])?;
        self.tasks_call(HttpMethod::Delete, &url, None).await?;
        self.after_task_write();
        Ok(())
    }

    /// The orbit and the day panel read the cached tasks, so one refresh follows a burst of writes.
    fn after_task_write(self: &Arc<Self>) {
        #[cfg(not(test))]
        {
            use std::sync::atomic::Ordering;
            if !self.refresh_after_write.swap(true, Ordering::SeqCst) {
                let service = Arc::clone(self);
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    service.refresh_after_write.store(false, Ordering::SeqCst);
                    let _ = service.refresh_now(true).await;
                });
            }
        }
    }
}
