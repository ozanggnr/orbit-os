//! Pure JSON -> domain mappers for Google Calendar and Google Tasks (M9, ADR-0027).
//!
//! Enforces strict bounds (pagination, title/notes length), allowlisted meeting/task URLs,
//! safe handling of all-day/timed/multi-day/DST/cancelled/declined/missing-title/unicode events,
//! and emits both rich wire items (no URLs) and `PlanetSpec` items + internal URL lookup maps.

use std::collections::BTreeMap;

use serde::Deserialize;
use time::format_description::well_known::Rfc3339;
use time::{Date, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use super::state::{GoogleCalendarInfo, GoogleEventItem, GoogleTaskItem};
use crate::providers::ctx::{validate_allowlisted_https_url, MEETING_LINK_HOSTS, TASKS_LINK_HOSTS};
use crate::providers::{ActionId, Badge, IconRef, PlanetId, PlanetSpec, ProviderId, Urgency};

pub const MAX_CALENDARS: usize = 50;
pub const MAX_EVENTS_TOTAL: usize = 500;
/// Days before and after now that events are fetched and cached (UI-7b: the month view).
pub const WINDOW_BACK_DAYS: i64 = 45;
pub const WINDOW_AHEAD_DAYS: i64 = 75;
/// Only events this close to now become planets of the orbit; the calendar view reads the rest as events.
const ORBIT_BACK_MS: i64 = 86_400_000;
const ORBIT_AHEAD_MS: i64 = 14 * 86_400_000;

/// True when an event is near enough to now to appear in the orbit's day ring.
pub fn near_now(starts_at: Option<i64>, now_ms: i64) -> bool {
    starts_at.is_none_or(|s| s >= now_ms - ORBIT_BACK_MS && s <= now_ms + ORBIT_AHEAD_MS)
}
pub const MAX_TASK_LISTS: usize = 20;
pub const MAX_TASKS_TOTAL: usize = 200;
const MAX_TITLE_CHARS: usize = 120;
const MAX_LOCATION_CHARS: usize = 120;
const MAX_NOTES_CHARS: usize = 200;
const MAX_ID_CHARS: usize = 180;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarListResponse {
    #[serde(default)]
    pub items: Vec<RawCalendarEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawCalendarEntry {
    pub id: Option<String>,
    pub summary: Option<String>,
    pub background_color: Option<String>,
    #[serde(default)]
    pub primary: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventsListResponse {
    #[serde(default)]
    pub items: Vec<RawEvent>,
    pub next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawEvent {
    pub id: Option<String>,
    pub status: Option<String>,
    pub summary: Option<String>,
    pub location: Option<String>,
    pub html_link: Option<String>,
    pub hangout_link: Option<String>,
    pub conference_data: Option<RawConferenceData>,
    pub start: Option<RawEventTime>,
    pub end: Option<RawEventTime>,
    #[serde(default)]
    pub attendees: Vec<RawAttendee>,
    /// Stable id shared by every copy of an event; used to drop a calendar-feed copy of a Google event.
    #[serde(rename = "iCalUID")]
    pub i_cal_uid: Option<String>,
    /// Set by the feeds code only: the zone of this event could not be resolved.
    #[serde(skip)]
    pub zone_unknown: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawConferenceData {
    #[serde(default)]
    pub entry_points: Vec<RawEntryPoint>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawEntryPoint {
    pub entry_point_type: Option<String>,
    pub uri: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawEventTime {
    pub date: Option<String>,
    pub date_time: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawAttendee {
    #[serde(rename = "self", default)]
    pub is_self: bool,
    pub response_status: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskListsResponse {
    #[serde(default)]
    pub items: Vec<RawTaskList>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawTaskList {
    pub id: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TasksListResponse {
    #[serde(default)]
    pub items: Vec<RawTask>,
    pub next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawTask {
    pub id: Option<String>,
    pub title: Option<String>,
    pub status: Option<String>,
    pub due: Option<String>,
    pub notes: Option<String>,
    pub web_view_link: Option<String>,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Debug, Default, Clone)]
pub struct MappedCalendarData {
    pub events: Vec<GoogleEventItem>,
    pub planets: Vec<PlanetSpec>,
    /// Internal Rust-only map from `planet_id` -> allowlisted HTTPS URL for `Join` / `Open`.
    pub action_urls: BTreeMap<PlanetId, String>,
    /// Dedupe keys (`uid|start`) of the mapped events, see `feeds::expand::dedupe_key`.
    pub event_keys: Vec<String>,
}

#[derive(Debug, Default, Clone)]
pub struct MappedTasksData {
    pub tasks: Vec<GoogleTaskItem>,
    pub planets: Vec<PlanetSpec>,
    /// Internal Rust-only map from `planet_id` -> allowlisted HTTPS URL (`tasks.google.com`).
    pub action_urls: BTreeMap<PlanetId, String>,
}

pub fn clean_text(raw: Option<&str>, max_chars: usize) -> Option<String> {
    let text = raw?;
    let collapsed: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = collapsed.split_whitespace().collect::<Vec<_>>().join(" ");
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().count() <= max_chars {
        Some(trimmed)
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        Some(out)
    }
}

fn sanitize_id(raw: &str) -> String {
    let filtered: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(MAX_ID_CHARS)
        .collect();
    if filtered.is_empty() {
        "item".to_owned()
    } else {
        filtered
    }
}

pub fn parse_rfc3339_ms(raw: &str) -> Option<i64> {
    let dt = OffsetDateTime::parse(raw.trim(), &Rfc3339).ok()?;
    let millis = dt.unix_timestamp_nanos() / 1_000_000;
    i64::try_from(millis).ok()
}

/// Parses an all-day `YYYY-MM-DD` date string into `UtcOffset`-adjusted start-of-day epoch ms.
pub fn parse_date_start_ms(raw: &str, offset: UtcOffset) -> Option<(String, i64)> {
    let trimmed = raw.trim();
    if trimmed.len() != 10 {
        return None;
    }
    let year: i32 = trimmed[0..4].parse().ok()?;
    let month_u8: u8 = trimmed[5..7].parse().ok()?;
    let day: u8 = trimmed[8..10].parse().ok()?;
    let month = time::Month::try_from(month_u8).ok()?;
    let date = Date::from_calendar_date(year, month, day).ok()?;
    let pdt = PrimitiveDateTime::new(date, Time::MIDNIGHT);
    let odt = pdt.assume_offset(offset);
    let ms = i64::try_from(odt.unix_timestamp_nanos() / 1_000_000).ok()?;
    Some((trimmed.to_owned(), ms))
}

fn pick_meeting_url(raw: &RawEvent) -> Option<String> {
    let mut candidates: Vec<&str> = Vec::new();
    if let Some(conf) = &raw.conference_data {
        for ep in &conf.entry_points {
            if ep.entry_point_type.as_deref() == Some("video") {
                if let Some(uri) = ep.uri.as_deref() {
                    candidates.push(uri);
                }
            }
        }
    }
    if let Some(hangout) = raw.hangout_link.as_deref() {
        candidates.push(hangout);
    }
    if let Some(loc) = raw.location.as_deref() {
        for token in loc.split_whitespace() {
            if token.starts_with("https://") {
                candidates.push(token);
            }
        }
    }
    if let Some(html) = raw.html_link.as_deref() {
        candidates.push(html);
    }
    candidates.into_iter().find_map(|c| {
        validate_allowlisted_https_url(c, &MEETING_LINK_HOSTS)
            .ok()
            .map(String::from)
    })
}

fn is_self_declined(attendees: &[RawAttendee]) -> bool {
    attendees
        .iter()
        .any(|a| a.is_self && a.response_status.as_deref() == Some("declined"))
}

pub fn map_calendar_list(bytes: &[u8]) -> Result<Vec<GoogleCalendarInfo>, &'static str> {
    let parsed: CalendarListResponse =
        serde_json::from_slice(bytes).map_err(|_| "malformed calendar list")?;
    let mut out = Vec::new();
    for item in parsed.items.into_iter().take(MAX_CALENDARS) {
        let Some(id) = item.id.filter(|s| !s.trim().is_empty() && s.len() <= 256) else {
            continue;
        };
        let name = clean_text(item.summary.as_deref(), 80).unwrap_or_else(|| "Calendar".to_owned());
        let color = item.background_color.filter(|c| {
            c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
        });
        out.push(GoogleCalendarInfo {
            id,
            name,
            color,
            primary: item.primary,
        });
    }
    out.sort_by(|a, b| b.primary.cmp(&a.primary).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

/// Maps raw Google Calendar events into wire-safe items, Day-ring `PlanetSpec`s, and internal
/// allowlisted action URLs. Skips `cancelled` events and (unless `show_declined`) declined events.
pub fn map_events(
    calendar_id: &str,
    calendar_name: &str,
    raw_events: Vec<RawEvent>,
    show_declined: bool,
    now_ms: i64,
    local_offset: UtcOffset,
    max_remaining: usize,
) -> MappedCalendarData {
    let mut out = MappedCalendarData::default();
    let cal_slug = sanitize_id(calendar_id);

    for (idx, raw) in raw_events.into_iter().enumerate() {
        if out.events.len() >= max_remaining {
            break;
        }
        if raw.status.as_deref() == Some("cancelled") {
            continue;
        }
        let declined = is_self_declined(&raw.attendees);
        if declined && !show_declined {
            continue;
        }
        let Some(EventTimes {
            all_day,
            start_date,
            end_date,
            starts_at,
            ends_at,
        }) = extract_event_times(&raw, local_offset)
        else {
            continue;
        };
        let raw_id = raw.id.as_deref().unwrap_or("event");
        let ext_id = format!("{cal_slug}-{}-{idx}", sanitize_id(raw_id));
        let planet_id = PlanetId::from(format!("calendar:{ext_id}"));
        let title = clean_text(raw.summary.as_deref(), MAX_TITLE_CHARS)
            .unwrap_or_else(|| "No title".to_owned());
        let location = clean_text(raw.location.as_deref(), MAX_LOCATION_CHARS);
        let meeting_url = pick_meeting_url(&raw);
        let joinable = meeting_url.is_some();

        let urgency = compute_urgency(all_day, starts_at, ends_at, now_ms);
        let badge = if all_day {
            Some(Badge::Text("All day".to_owned()))
        } else if declined {
            Some(Badge::Text("Declined".to_owned()))
        } else {
            None
        };
        let subtitle = location
            .clone()
            .or_else(|| clean_text(Some(calendar_name), 60));

        if let Some(url) = meeting_url {
            out.action_urls.insert(planet_id.clone(), url);
        }
        if near_now(starts_at, now_ms) {
            out.planets.push(PlanetSpec {
                id: planet_id.clone(),
                provider_id: ProviderId::from("calendar"),
                orbit: "day".to_owned(),
                title: title.clone(),
                subtitle,
                icon: IconRef::Glyph("calendar".to_owned()),
                weight: if all_day { 0.55 } else { 0.8 },
                urgency,
                badge,
                primary_action: ActionId::from(if joinable { "join" } else { "noop" }),
                starts_at: starts_at.map(|v| v as f64),
                ends_at: ends_at.map(|v| v as f64),
            });
        }
        out.events.push(GoogleEventItem {
            id: ext_id,
            planet_id: planet_id.as_str().to_owned(),
            calendar_id: calendar_id.to_owned(),
            calendar_name: calendar_name.to_owned(),
            title,
            location,
            all_day,
            start_date,
            end_date,
            starts_at: starts_at.map(|v| v as f64),
            ends_at: ends_at.map(|v| v as f64),
            declined,
            joinable,
            time_zone_unknown: raw.zone_unknown,
        });
    }
    out
}

struct EventTimes {
    all_day: bool,
    start_date: Option<String>,
    end_date: Option<String>,
    starts_at: Option<i64>,
    ends_at: Option<i64>,
}

fn extract_event_times(raw: &RawEvent, offset: UtcOffset) -> Option<EventTimes> {
    let start = raw.start.as_ref()?;
    if let Some(dt) = start.date_time.as_deref() {
        let s = parse_rfc3339_ms(dt)?;
        let e = raw
            .end
            .as_ref()
            .and_then(|end| end.date_time.as_deref())
            .and_then(parse_rfc3339_ms)
            .filter(|&end_ms| end_ms >= s)
            .or(Some(s + 30 * 60 * 1_000));
        return Some(EventTimes {
            all_day: false,
            start_date: None,
            end_date: None,
            starts_at: Some(s),
            ends_at: e,
        });
    }
    if let Some(date) = start.date.as_deref() {
        let (iso, start_ms) = parse_date_start_ms(date, offset)?;
        // The end date is exclusive, and Google writes the next day for a one-day event. Only a span of two days
        // or more is kept; an end that is missing, malformed or not after the start means one day.
        let end_date = raw
            .end
            .as_ref()
            .and_then(|end| end.date.as_deref())
            .and_then(|d| parse_date_start_ms(d, offset))
            .filter(|(_, end_ms)| *end_ms - start_ms > 86_400_000)
            .map(|(end_iso, _)| end_iso);
        return Some(EventTimes {
            all_day: true,
            start_date: Some(iso),
            end_date,
            starts_at: Some(start_ms),
            ends_at: None,
        });
    }
    None
}

fn compute_urgency(
    all_day: bool,
    starts_at: Option<i64>,
    ends_at: Option<i64>,
    now_ms: i64,
) -> Urgency {
    if all_day {
        return Urgency::None;
    }
    let Some(s) = starts_at else {
        return Urgency::None;
    };
    let e = ends_at.unwrap_or(s + 30 * 60 * 1_000);
    if now_ms >= s && now_ms <= e {
        Urgency::Now
    } else if s > now_ms && s - now_ms <= 15 * 60 * 1_000 {
        Urgency::Soon
    } else {
        Urgency::None
    }
}

pub fn map_task_lists(bytes: &[u8]) -> Result<Vec<(String, String)>, &'static str> {
    let parsed: TaskListsResponse =
        serde_json::from_slice(bytes).map_err(|_| "malformed task lists")?;
    Ok(parsed
        .items
        .into_iter()
        .take(MAX_TASK_LISTS)
        .filter_map(|item| {
            let id = item.id.filter(|s| !s.trim().is_empty() && s.len() <= 256)?;
            let title = clean_text(item.title.as_deref(), 80).unwrap_or_else(|| "Tasks".to_owned());
            Some((id, title))
        })
        .collect())
}

pub fn map_tasks(
    list_id: &str,
    list_title: &str,
    raw_tasks: Vec<RawTask>,
    max_remaining: usize,
) -> MappedTasksData {
    let mut out = MappedTasksData::default();
    let list_slug = sanitize_id(list_id);

    for (idx, raw) in raw_tasks.into_iter().enumerate() {
        if out.tasks.len() >= max_remaining {
            break;
        }
        if raw.deleted || raw.hidden {
            continue;
        }
        let done = raw.status.as_deref() == Some("completed");
        if done {
            continue;
        }
        let raw_id = raw.id.as_deref().unwrap_or("task");
        let ext_id = format!("{list_slug}-{}-{idx}", sanitize_id(raw_id));
        let planet_id = PlanetId::from(format!("tasks:{ext_id}"));
        let title = clean_text(raw.title.as_deref(), MAX_TITLE_CHARS)
            .unwrap_or_else(|| "Untitled task".to_owned());
        let due = raw
            .due
            .as_deref()
            .and_then(|d| d.get(0..10))
            .filter(|d| d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-')
            .map(ToOwned::to_owned);
        let notes = clean_text(raw.notes.as_deref(), MAX_NOTES_CHARS);
        let open_url = raw
            .web_view_link
            .as_deref()
            .and_then(|u| validate_allowlisted_https_url(u, &TASKS_LINK_HOSTS).ok())
            .map(String::from)
            .unwrap_or_else(|| "https://tasks.google.com/".to_owned());

        out.action_urls.insert(planet_id.clone(), open_url);
        out.planets.push(PlanetSpec {
            id: planet_id.clone(),
            provider_id: ProviderId::from("tasks"),
            orbit: "day".to_owned(),
            title: title.clone(),
            subtitle: due.clone().or_else(|| Some(list_title.to_owned())),
            icon: IconRef::Glyph("check-square".to_owned()),
            weight: 0.6,
            urgency: Urgency::None,
            badge: Some(Badge::Text("Google".to_owned())),
            primary_action: ActionId::from("open"),
            starts_at: None,
            ends_at: None,
        });
        out.tasks.push(GoogleTaskItem {
            id: ext_id,
            planet_id: planet_id.as_str().to_owned(),
            list_id: list_id.to_owned(),
            list_title: list_title.to_owned(),
            title,
            due,
            notes,
            done,
            openable: true,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_day_events_carry_the_exclusive_end_date_and_far_events_are_not_planets() {
        let json = r#"{ "items": [
            { "id": "trip", "summary": "Trip", "start": { "date": "2026-03-26" }, "end": { "date": "2026-04-01" } },
            { "id": "one", "summary": "One", "start": { "date": "2026-03-27" }, "end": { "date": "2026-03-28" } },
            { "id": "bad", "summary": "Bad", "start": { "date": "2026-03-27" }, "end": { "date": "2026-03-20" } },
            { "id": "far", "summary": "Far", "start": { "dateTime": "2026-05-20T10:00:00Z" }, "end": { "dateTime": "2026-05-20T11:00:00Z" } }
        ] }"#;
        let resp: EventsListResponse = serde_json::from_str(json).unwrap();
        let now = parse_rfc3339_ms("2026-03-27T09:00:00Z").unwrap();
        let mapped = map_events(
            "primary",
            "Work",
            resp.items,
            false,
            now,
            UtcOffset::UTC,
            MAX_EVENTS_TOTAL,
        );
        let by = |id: &str| mapped.events.iter().find(|e| e.title == id).unwrap();
        assert_eq!(by("Trip").end_date.as_deref(), Some("2026-04-01"));
        assert_eq!(by("One").end_date, None);
        assert_eq!(
            by("Bad").end_date,
            None,
            "an end before the start means one day"
        );
        assert!(!by("Far").time_zone_unknown);
        // The month view reads all four; only the two that start within a day of now are planets of the orbit.
        assert_eq!(mapped.events.len(), 4);
        assert_eq!(mapped.planets.len(), 2);
    }

    #[test]
    fn maps_anonymized_events_covering_all_edge_cases() {
        let json = r#"{
          "items": [
            {
              "id": "ev_all_day",
              "status": "confirmed",
              "summary": "Company Holiday 🎉",
              "start": { "date": "2026-12-22" },
              "end": { "date": "2026-12-23" }
            },
            {
              "id": "ev_timed_meet",
              "status": "confirmed",
              "summary": "Design Sync",
              "location": "Room 3B",
              "hangoutLink": "https://meet.google.com/abc-defg-hij",
              "start": { "dateTime": "2026-12-22T10:00:00+02:00" },
              "end": { "dateTime": "2026-12-22T10:45:00+02:00" }
            },
            {
              "id": "ev_midnight_dst",
              "status": "confirmed",
              "summary": "Late Rollout",
              "location": "https://evil.example/phish",
              "start": { "dateTime": "2026-03-29T23:30:00-04:00" },
              "end": { "dateTime": "2026-03-30T01:15:00-04:00" }
            },
            {
              "id": "ev_cancelled",
              "status": "cancelled",
              "summary": "Should not appear",
              "start": { "dateTime": "2026-12-22T12:00:00Z" },
              "end": { "dateTime": "2026-12-22T13:00:00Z" }
            },
            {
              "id": "ev_declined",
              "status": "confirmed",
              "summary": "Optional Sync",
              "start": { "dateTime": "2026-12-22T14:00:00Z" },
              "end": { "dateTime": "2026-12-22T15:00:00Z" },
              "attendees": [{ "self": true, "responseStatus": "declined" }]
            },
            {
              "id": "ev_no_title",
              "status": "confirmed",
              "summary": "   ",
              "start": { "dateTime": "2026-12-22T16:00:00Z" },
              "end": { "dateTime": "2026-12-22T16:30:00Z" },
              "unknownFutureField": { "nested": [1, 2, 3] }
            },
            {
              "id": "ev_huge_title",
              "status": "confirmed",
              "summary": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
              "start": { "dateTime": "2026-12-22T17:00:00Z" },
              "end": { "dateTime": "2026-12-22T17:30:00Z" }
            }
          ]
        }"#;
        let resp: EventsListResponse = serde_json::from_str(json).unwrap();
        let now = parse_rfc3339_ms("2026-12-22T09:50:00+02:00").unwrap();
        let mapped = map_events(
            "primary",
            "Work",
            resp.items,
            false,
            now,
            UtcOffset::UTC,
            MAX_EVENTS_TOTAL,
        );
        // Cancelled + declined hidden => 5 events remain.
        assert_eq!(mapped.events.len(), 5);
        assert!(mapped.events[0].all_day);
        assert_eq!(mapped.events[0].title, "Company Holiday 🎉");
        assert!(mapped.events[1].joinable);
        assert_eq!(mapped.planets[1].urgency, Urgency::Soon);
        // Evil meeting link is NOT joinable, shown as plain text location only.
        assert!(!mapped.events[2].joinable);
        assert_eq!(
            mapped.events[2].location.as_deref(),
            Some("https://evil.example/phish")
        );
        // Missing title falls back to "No title".
        assert_eq!(mapped.events[3].title, "No title");
        // Oversized title is truncated cleanly.
        assert_eq!(mapped.events[4].title.chars().count(), MAX_TITLE_CHARS);
        assert!(mapped.events[4].title.ends_with('…'));

        // Showing declined includes the declined event.
        let resp2: EventsListResponse = serde_json::from_str(json).unwrap();
        let with_declined = map_events(
            "primary",
            "Work",
            resp2.items,
            true,
            now,
            UtcOffset::UTC,
            MAX_EVENTS_TOTAL,
        );
        assert_eq!(with_declined.events.len(), 6);
        assert!(with_declined.events.iter().any(|e| e.declined));
    }

    #[test]
    fn maps_tasks_and_enforces_caps_and_malformed_json() {
        assert!(map_calendar_list(b"{not json").is_err());
        assert!(map_task_lists(b"{not json").is_err());

        let tasks_json = r#"{
          "items": [
            { "id": "t1", "title": "Review Q4 roadmap", "status": "needsAction", "due": "2026-12-24T00:00:00.000Z", "notes": "Line 1\nLine 2" },
            { "id": "t2", "title": "Already done", "status": "completed" },
            { "id": "t3", "title": "Deleted", "status": "needsAction", "deleted": true }
          ]
        }"#;
        let parsed: TasksListResponse = serde_json::from_str(tasks_json).unwrap();
        let mapped = map_tasks("list1", "My Tasks", parsed.items, 1);
        assert_eq!(mapped.tasks.len(), 1);
        assert_eq!(mapped.tasks[0].due.as_deref(), Some("2026-12-24"));
        assert_eq!(mapped.tasks[0].notes.as_deref(), Some("Line 1 Line 2"));
        assert!(mapped.tasks[0].openable);
    }
}
