//! Typed settings. `SettingChange` is the only list of keys: an unknown key or a wrong value type
//! does not deserialize, on the IPC side and on the database side alike.

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use specta::Type;

use super::StoreError;
use crate::shell::{DesktopChoice, WindowModeChoice};

/// Version of the setting keys and value shapes. Bump it together with an upgrade step.
pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

/// Removed settings keys from older versions; ignored on load without crashing or warning.
const LEGACY_KEYS: [&str; 2] = ["mode", "panels"];

const MODIFIERS: [&str; 4] = ["Ctrl", "Alt", "Shift", "Super"];
/// Without Tab and Esc: those belong to the system (Alt+Tab, Ctrl+Shift+Esc) and to safe mode
/// (Ctrl+Alt+Shift+Esc, the project plan §1.5), which must always work.
const NAMED_KEYS: [&str; 5] = ["Space", "Enter", "Home", "End", "Insert"];
/// One modifier is not enough, because a global Ctrl+C or Alt+F4 would break every other app.
const MIN_MODIFIERS: usize = 2;
const MAX_FUNCTION_KEY: u8 = 24;
pub const MIN_MAX_PLANETS: u8 = 8;
pub const MAX_MAX_PLANETS: u8 = 40;
pub const DEFAULT_MAX_PLANETS: u8 = 24;
pub const DEFAULT_ISLAND_HOTKEY: &str = "Ctrl+Alt+Shift+I";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    System,
    Full,
    Reduced,
}

/// Lean UI-3 island tabs in their default order (ADR-0025).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum IslandTabId {
    Workbench,
    Agenda,
    Search,
    Notes,
    Todo,
    /// UI-3b: power, volume and launchers (ADR-0035).
    Controls,
    /// UI-3b: the system media session.
    Music,
    /// UI-3b: world clocks, battery and system stats.
    Widgets,
}

pub const DEFAULT_ISLAND_TABS: [IslandTabId; 8] = [
    IslandTabId::Workbench,
    IslandTabId::Agenda,
    IslandTabId::Search,
    IslandTabId::Notes,
    IslandTabId::Todo,
    IslandTabId::Controls,
    IslandTabId::Music,
    IslandTabId::Widgets,
];

/// World clocks on the island's Widgets tab (zone names are checked again by `Intl` in the frontend).
pub const MAX_WORLD_CLOCKS: usize = 4;
const MAX_ZONE_NAME_LEN: usize = 64;

/// Which picture an app gets (UI-8a, ADR-0038): its own icon, a generated planet, or the icon unless it cannot be shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum AppImageMode {
    #[default]
    Auto,
    Icons,
    Planets,
}

/// Visibility mode for the UI-4 bottom dock (ADR-0026).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum DockVisibility {
    #[default]
    Smart,
    Always,
    Autohide,
}

/// Optional RegisterHotKey modifier prefix for dock slot jumping (1..9). Never uses Win+digit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum DockHotkeyModifier {
    Off,
    CtrlAlt,
    CtrlAltShift,
    AltShift,
}

impl DockHotkeyModifier {
    pub fn prefix(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::CtrlAlt => Some("Ctrl+Alt"),
            Self::CtrlAltShift => Some("Ctrl+Alt+Shift"),
            Self::AltShift => Some("Alt+Shift"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub theme: Theme,
    pub motion: Motion,
    /// App pictures: the icon, a generated planet, or the icon with a planet as fallback.
    pub app_images: AppImageMode,
    pub hotkey: String,
    /// The owner's choice. `shell::autostart` decides whether it may be carried out.
    pub autostart: bool,
    /// Dev builds and safe mode ignore it and use a floating window.
    pub window_mode: WindowModeChoice,
    /// "Use Orbit as my desktop" (ADR-0039). `Unset` until the first-run screen or the settings answer it.
    pub desktop_mode: DesktopChoice,
    /// Hide the Windows taskbar (auto-hide) while Orbit runs in desktop mode. Off until the owner agrees.
    pub hide_taskbar: bool,
    /// Maximum number of app planets shown across Favorites and Frequent (8..=40, default 24).
    pub max_planets: u8,
    /// Automatically add apps to Frequent after 3 launches from Orbit within 14 days.
    pub auto_add: bool,
    /// Top island toggle (defaults to true on Windows for new and existing installs; false on Linux).
    pub island_enabled: bool,
    /// Global hotkey that toggles and focuses the top island.
    pub island_hotkey: String,
    /// Visible top island tabs and their display order (at least 1 unique tab).
    pub island_tabs: Vec<IslandTabId>,
    /// IANA zone names of the world clocks, at most four. The frontend formats them with `Intl.DateTimeFormat`.
    pub island_world_clocks: Vec<String>,
    /// Show the foreground app's icon and name in the collapsed island pill (off by default).
    pub island_active_app: bool,
    /// Show ISO week numbers beside the Calendar tab's month grid (off by default).
    pub island_week_numbers: bool,
    /// Synced lyrics on the island Music tab (UI-8c, ADR-0040). Off until the owner has read what is sent.
    pub lyrics_enabled: bool,
    /// Moves lyrics earlier (positive) or later (negative), in milliseconds, in steps of 250 up to 2 s.
    pub lyrics_offset_ms: i32,
    /// Bottom dock toggle (defaults to true on Windows, false on Linux; disabled in safe mode).
    pub dock_enabled: bool,
    /// Bottom dock visibility rule: smart (default), always, or autohide.
    pub dock_visibility: DockVisibility,
    /// Cosine-squared lens magnification on dock hover (disabled under reduced motion).
    pub dock_magnification: bool,
    /// Show running unpinned windows after a separator in the bottom dock.
    pub dock_show_running: bool,
    /// Show battery readout in the bottom dock on machines with a battery.
    pub dock_show_battery: bool,
    /// Check GitHub for a new version about once a day (M11). Nothing is installed without a click.
    pub update_checks: bool,
    /// Optional modifier for global dock slot shortcuts 1..9 (`off` by default; never Win+digit).
    pub dock_hotkeys: DockHotkeyModifier,
    /// Ordered dock pin keys backed by the `dock_pins` SQLite table (migration 0005).
    pub dock_pins: Vec<String>,
    /// The first-run screen was answered. Written once by the frontend, never cleared by Rust.
    pub onboarding_completed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            motion: Motion::System,
            app_images: AppImageMode::Auto,
            hotkey: "Ctrl+Alt+Shift+Space".to_owned(),
            autostart: false,
            window_mode: WindowModeChoice::Auto,
            desktop_mode: DesktopChoice::Unset,
            hide_taskbar: false,
            max_planets: DEFAULT_MAX_PLANETS,
            auto_add: true,
            island_enabled: cfg!(windows),
            island_hotkey: DEFAULT_ISLAND_HOTKEY.to_owned(),
            island_tabs: DEFAULT_ISLAND_TABS.to_vec(),
            island_world_clocks: Vec::new(),
            island_active_app: false,
            island_week_numbers: false,
            lyrics_enabled: false,
            lyrics_offset_ms: 0,
            dock_enabled: cfg!(windows),
            dock_visibility: DockVisibility::Smart,
            dock_magnification: true,
            dock_show_running: true,
            dock_show_battery: true,
            update_checks: true,
            dock_hotkeys: DockHotkeyModifier::Off,
            dock_pins: Vec::new(),
            onboarding_completed: false,
        }
    }
}

/// One typed change: `{ "key": "theme", "value": "dark" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "key",
    content = "value",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum SettingChange {
    Theme(Theme),
    Motion(Motion),
    AppImages(AppImageMode),
    Hotkey(String),
    Autostart(bool),
    WindowMode(WindowModeChoice),
    DesktopMode(DesktopChoice),
    HideTaskbar(bool),
    MaxPlanets(u8),
    AutoAdd(bool),
    IslandEnabled(bool),
    IslandHotkey(String),
    IslandTabs(Vec<IslandTabId>),
    IslandWorldClocks(Vec<String>),
    IslandActiveApp(bool),
    IslandWeekNumbers(bool),
    LyricsEnabled(bool),
    LyricsOffsetMs(i32),
    DockEnabled(bool),
    DockVisibility(DockVisibility),
    DockMagnification(bool),
    DockShowRunning(bool),
    DockShowBattery(bool),
    UpdateChecks(bool),
    DockHotkeys(DockHotkeyModifier),
    DockPins(Vec<String>),
    OnboardingCompleted(bool),
}

impl SettingChange {
    fn validate(&self) -> Result<(), StoreError> {
        match self {
            Self::Hotkey(hotkey) | Self::IslandHotkey(hotkey) if !is_valid_hotkey(hotkey) => {
                Err(StoreError::Invalid("the hotkey is not valid"))
            }
            Self::MaxPlanets(count) if !(MIN_MAX_PLANETS..=MAX_MAX_PLANETS).contains(count) => {
                Err(StoreError::Invalid("maxPlanets must be between 8 and 40"))
            }
            Self::LyricsOffsetMs(offset) if !is_valid_lyrics_offset(*offset) => Err(
                StoreError::Invalid("lyricsOffsetMs must be a multiple of 250 within 2000"),
            ),
            Self::IslandTabs(tabs) if !are_valid_island_tabs(tabs) => Err(StoreError::Invalid(
                "islandTabs must contain 1 to 8 unique tabs",
            )),
            Self::IslandWorldClocks(zones) if !are_valid_world_clocks(zones) => Err(
                StoreError::Invalid("islandWorldClocks must contain at most 4 unique zone names"),
            ),
            Self::DockPins(pins) if !are_valid_dock_pins(pins) => Err(StoreError::Invalid(
                "dockPins must contain at most 24 unique valid pin keys",
            )),
            _ => Ok(()),
        }
    }
}

/// Steps of a quarter second, at most two seconds either way.
fn is_valid_lyrics_offset(offset: i32) -> bool {
    offset.abs() <= LYRICS_OFFSET_MAX_MS && offset % LYRICS_OFFSET_STEP_MS == 0
}

const LYRICS_OFFSET_MAX_MS: i32 = 2_000;
const LYRICS_OFFSET_STEP_MS: i32 = 250;

fn are_valid_dock_pins(pins: &[String]) -> bool {
    pins.len() <= super::dock_pins::MAX_DOCK_PINS
        && pins.iter().enumerate().all(|(i, key)| {
            super::dock_pins::is_valid_pin_key(key) && !pins[..i].iter().any(|prev| prev == key)
        })
}

/// Only the shape is checked here: a zone name is a short path of letters, digits and `_ - + /`.
fn is_valid_zone_name(zone: &str) -> bool {
    let mut chars = zone.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && zone.len() <= MAX_ZONE_NAME_LEN
        && !zone.contains("..")
        && zone
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
}

fn are_valid_world_clocks(zones: &[String]) -> bool {
    zones.len() <= MAX_WORLD_CLOCKS
        && zones.iter().enumerate().all(|(i, zone)| {
            is_valid_zone_name(zone) && !zones[..i].iter().any(|prev| prev == zone)
        })
}

fn are_valid_island_tabs(tabs: &[IslandTabId]) -> bool {
    if tabs.is_empty() || tabs.len() > DEFAULT_ISLAND_TABS.len() {
        return false;
    }
    tabs.iter()
        .enumerate()
        .all(|(i, tab)| !tabs[..i].contains(tab))
}

impl Settings {
    fn with(self, change: SettingChange) -> Self {
        match change {
            SettingChange::Theme(theme) => Self { theme, ..self },
            SettingChange::Motion(motion) => Self { motion, ..self },
            SettingChange::AppImages(app_images) => Self { app_images, ..self },
            SettingChange::Hotkey(hotkey) => Self { hotkey, ..self },
            SettingChange::Autostart(autostart) => Self { autostart, ..self },
            SettingChange::WindowMode(window_mode) => Self {
                window_mode,
                ..self
            },
            SettingChange::DesktopMode(desktop_mode) => Self {
                desktop_mode,
                ..self
            },
            SettingChange::HideTaskbar(hide_taskbar) => Self {
                hide_taskbar,
                ..self
            },
            SettingChange::MaxPlanets(max_planets) => Self {
                max_planets,
                ..self
            },
            SettingChange::AutoAdd(auto_add) => Self { auto_add, ..self },
            SettingChange::IslandEnabled(island_enabled) => Self {
                island_enabled,
                ..self
            },
            SettingChange::IslandHotkey(island_hotkey) => Self {
                island_hotkey,
                ..self
            },
            SettingChange::IslandTabs(island_tabs) => Self {
                island_tabs,
                ..self
            },
            SettingChange::IslandWorldClocks(island_world_clocks) => Self {
                island_world_clocks,
                ..self
            },
            SettingChange::IslandActiveApp(island_active_app) => Self {
                island_active_app,
                ..self
            },
            SettingChange::IslandWeekNumbers(island_week_numbers) => Self {
                island_week_numbers,
                ..self
            },
            SettingChange::LyricsEnabled(lyrics_enabled) => Self {
                lyrics_enabled,
                ..self
            },
            SettingChange::LyricsOffsetMs(lyrics_offset_ms) => Self {
                lyrics_offset_ms,
                ..self
            },
            SettingChange::DockEnabled(dock_enabled) => Self {
                dock_enabled,
                ..self
            },
            SettingChange::DockVisibility(dock_visibility) => Self {
                dock_visibility,
                ..self
            },
            SettingChange::DockMagnification(dock_magnification) => Self {
                dock_magnification,
                ..self
            },
            SettingChange::DockShowRunning(dock_show_running) => Self {
                dock_show_running,
                ..self
            },
            SettingChange::DockShowBattery(dock_show_battery) => Self {
                dock_show_battery,
                ..self
            },
            SettingChange::UpdateChecks(update_checks) => Self {
                update_checks,
                ..self
            },
            SettingChange::DockHotkeys(dock_hotkeys) => Self {
                dock_hotkeys,
                ..self
            },
            SettingChange::DockPins(dock_pins) => Self { dock_pins, ..self },
            SettingChange::OnboardingCompleted(onboarding_completed) => Self {
                onboarding_completed,
                ..self
            },
        }
    }
}

/// Settings plus the stored keys that could not be used. Those fall back to their default, and the
/// caller can report them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSnapshot {
    pub schema_version: u32,
    pub values: Settings,
    pub rejected_keys: Vec<String>,
}

/// `Modifier+Modifier+Key`: canonical spelling and no repeated modifier.
fn is_valid_hotkey(hotkey: &str) -> bool {
    let parts: Vec<&str> = hotkey.split('+').collect();
    let Some((key, modifiers)) = parts.split_last() else {
        return false;
    };
    let all_known = modifiers.iter().all(|part| MODIFIERS.contains(part));
    let unique = modifiers
        .iter()
        .enumerate()
        .all(|(index, part)| !modifiers[..index].contains(part));
    modifiers.len() >= MIN_MODIFIERS && all_known && unique && is_valid_key(key)
}

fn is_valid_key(key: &str) -> bool {
    let single = key.len() == 1
        && key
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    let function = (1..=MAX_FUNCTION_KEY).any(|number| key == format!("F{number}"));
    single || function || NAMED_KEYS.contains(&key)
}

fn parse_row(key: &str, value_json: &str) -> Option<SettingChange> {
    let value: Value = serde_json::from_str(value_json).ok()?;
    let change: SettingChange =
        serde_json::from_value(json!({ "key": key, "value": value })).ok()?;
    change.validate().ok()?;
    Some(change)
}

pub fn load(connection: &Connection) -> Result<SettingsSnapshot, StoreError> {
    let found: u32 = connection.query_row(
        "SELECT settings_schema_version FROM meta WHERE id = 1",
        [],
        |row| row.get(0),
    )?;
    if found != SETTINGS_SCHEMA_VERSION {
        return Err(StoreError::SettingsSchema {
            found,
            supported: SETTINGS_SCHEMA_VERSION,
        });
    }
    let mut statement = connection.prepare("SELECT key, value_json FROM settings ORDER BY key")?;
    let rows: Vec<(String, String)> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;

    let defaults = SettingsSnapshot {
        schema_version: SETTINGS_SCHEMA_VERSION,
        values: Settings::default(),
        rejected_keys: Vec::new(),
    };
    let mut snapshot = rows.into_iter().fold(defaults, with_row);
    snapshot.values.dock_pins = super::dock_pins::list(connection)?;
    Ok(snapshot)
}

fn with_row(snapshot: SettingsSnapshot, (key, value_json): (String, String)) -> SettingsSnapshot {
    if LEGACY_KEYS.contains(&key.as_str()) {
        return snapshot;
    }
    match parse_row(&key, &value_json) {
        Some(change) => SettingsSnapshot {
            values: snapshot.values.with(change),
            ..snapshot
        },
        None => SettingsSnapshot {
            rejected_keys: [snapshot.rejected_keys, vec![key]].concat(),
            ..snapshot
        },
    }
}

/// Forgets the settings that decide where things are on the screen.
pub fn reset_layout(connection: &Connection) -> Result<(), StoreError> {
    let defaults = Settings::default();
    set(connection, &SettingChange::WindowMode(defaults.window_mode))?;
    set(connection, &SettingChange::IslandTabs(defaults.island_tabs))?;
    set(
        connection,
        &SettingChange::DockVisibility(defaults.dock_visibility),
    )
}

pub fn set(connection: &Connection, change: &SettingChange) -> Result<(), StoreError> {
    change.validate()?;
    if let SettingChange::DockPins(pins) = change {
        super::dock_pins::replace_all(connection, pins)?;
        return Ok(());
    }
    let encoded = serde_json::to_value(change)?;
    let key = encoded["key"]
        .as_str()
        .ok_or(StoreError::Invalid("the setting has no key"))?;
    connection.execute(
        "INSERT INTO settings (key, value_json) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value_json = excluded.value_json",
        params![key, encoded["value"].to_string()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::Db;
    use super::*;

    fn insert_raw(db: &Db, key: &str, value_json: &str) {
        db.transaction(|c| {
            c.execute(
                "INSERT INTO settings (key, value_json) VALUES (?1, ?2)",
                params![key, value_json],
            )?;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn empty_database_returns_defaults() {
        let db = Db::open_in_memory().unwrap();
        let snapshot = db.transaction(load).unwrap();
        assert_eq!(snapshot.values, Settings::default());
        assert!(!snapshot.values.autostart);
        assert_eq!(snapshot.values.island_enabled, cfg!(windows));
        assert_eq!(snapshot.values.island_hotkey, DEFAULT_ISLAND_HOTKEY);
        assert_eq!(snapshot.values.island_tabs, DEFAULT_ISLAND_TABS);
        assert_eq!(snapshot.schema_version, SETTINGS_SCHEMA_VERSION);
    }

    #[test]
    fn onboarding_completed_defaults_to_false() {
        let db = Db::open_in_memory().unwrap();
        let snapshot = db.transaction(load).unwrap();
        assert!(!snapshot.values.onboarding_completed);
    }

    #[test]
    fn onboarding_completed_can_be_set_and_read_back() {
        let db = Db::open_in_memory().unwrap();
        db.transaction(|c| set(c, &SettingChange::OnboardingCompleted(true)))
            .unwrap();
        let snapshot = db.transaction(load).unwrap();
        assert!(snapshot.values.onboarding_completed);
        assert!(snapshot.rejected_keys.is_empty());
    }

    #[test]
    fn onboarding_completed_rejects_non_bool_values() {
        for input in [
            r#"{"key":"onboardingCompleted","value":"yes"}"#,
            r#"{"key":"onboardingCompleted","value":1}"#,
            r#"{"key":"onboardingCompleted","value":null}"#,
        ] {
            assert!(
                serde_json::from_str::<SettingChange>(input).is_err(),
                "{input}"
            );
        }
        let db = Db::open_in_memory().unwrap();
        insert_raw(&db, "onboardingCompleted", "\"yes\"");
        let snapshot = db.transaction(load).unwrap();
        assert!(!snapshot.values.onboarding_completed);
        assert_eq!(snapshot.rejected_keys, ["onboardingCompleted"]);
    }

    #[test]
    fn every_key_round_trips_and_overwrites() {
        let db = Db::open_in_memory().unwrap();
        let custom_tabs = vec![IslandTabId::Search, IslandTabId::Notes, IslandTabId::Todo];
        let clocks = vec!["Europe/Istanbul".to_owned(), "America/New_York".to_owned()];
        let changes = [
            SettingChange::Theme(Theme::Light),
            SettingChange::Theme(Theme::Dark),
            SettingChange::Motion(Motion::Reduced),
            SettingChange::AppImages(AppImageMode::Planets),
            SettingChange::Hotkey("Ctrl+Shift+K".to_owned()),
            SettingChange::Autostart(true),
            SettingChange::WindowMode(WindowModeChoice::DesktopWorkerw),
            SettingChange::DesktopMode(DesktopChoice::Desktop),
            SettingChange::HideTaskbar(true),
            SettingChange::MaxPlanets(16),
            SettingChange::AutoAdd(false),
            SettingChange::IslandEnabled(false),
            SettingChange::IslandHotkey("Ctrl+Alt+N".to_owned()),
            SettingChange::IslandTabs(custom_tabs.clone()),
            SettingChange::IslandWorldClocks(clocks.clone()),
            SettingChange::IslandActiveApp(true),
            SettingChange::IslandWeekNumbers(true),
            SettingChange::LyricsEnabled(true),
            SettingChange::LyricsOffsetMs(-750),
            SettingChange::OnboardingCompleted(true),
        ];
        for change in &changes {
            db.transaction(|c| set(c, change)).unwrap();
        }
        let snapshot = db.transaction(load).unwrap();
        assert_eq!(
            snapshot.values,
            Settings {
                theme: Theme::Dark,
                motion: Motion::Reduced,
                app_images: AppImageMode::Planets,
                hotkey: "Ctrl+Shift+K".to_owned(),
                autostart: true,
                window_mode: WindowModeChoice::DesktopWorkerw,
                desktop_mode: DesktopChoice::Desktop,
                hide_taskbar: true,
                max_planets: 16,
                auto_add: false,
                island_enabled: false,
                island_hotkey: "Ctrl+Alt+N".to_owned(),
                island_tabs: custom_tabs,
                island_world_clocks: clocks,
                island_active_app: true,
                island_week_numbers: true,
                lyrics_enabled: true,
                lyrics_offset_ms: -750,
                onboarding_completed: true,
                ..Settings::default()
            }
        );
        assert!(snapshot.rejected_keys.is_empty());
    }

    #[test]
    fn island_tabs_validation_rejects_empty_or_duplicates() {
        let db = Db::open_in_memory().unwrap();
        assert!(db
            .transaction(|c| set(c, &SettingChange::IslandTabs(vec![])))
            .is_err());
        assert!(db
            .transaction(|c| set(
                c,
                &SettingChange::IslandTabs(vec![IslandTabId::Notes, IslandTabId::Notes])
            ))
            .is_err());
    }

    #[test]
    fn eight_unique_tabs_are_accepted_and_nine_cannot_exist() {
        let db = Db::open_in_memory().unwrap();
        db.transaction(|c| set(c, &SettingChange::IslandTabs(DEFAULT_ISLAND_TABS.to_vec())))
            .unwrap();
        let mut too_many = DEFAULT_ISLAND_TABS.to_vec();
        too_many.push(IslandTabId::Music);
        assert!(db
            .transaction(|c| set(c, &SettingChange::IslandTabs(too_many)))
            .is_err());
    }

    #[test]
    fn world_clocks_are_limited_unique_and_shaped_like_zone_names() {
        let db = Db::open_in_memory().unwrap();
        let ok = |zones: &[&str]| {
            let zones: Vec<String> = zones.iter().map(|z| (*z).to_owned()).collect();
            db.transaction(|c| set(c, &SettingChange::IslandWorldClocks(zones)))
                .is_ok()
        };
        assert!(ok(&[]));
        assert!(ok(&[
            "UTC",
            "Europe/Istanbul",
            "America/Argentina/Buenos_Aires",
            "Etc/GMT+5"
        ]));
        assert!(!ok(&["UTC", "UTC"]));
        assert!(!ok(&["A", "B", "C", "D", "E"]));
        assert!(!ok(&[""]));
        assert!(!ok(&["../etc"]));
        assert!(!ok(&["Europe/Istanbul; drop"]));
        assert!(!ok(&["1Europe"]));
        assert!(!ok(&[&"A".repeat(65)]));
    }

    #[test]
    fn lyrics_are_off_by_default_and_the_offset_is_validated() {
        let db = Db::open_in_memory().unwrap();
        let snapshot = db.transaction(load).unwrap();
        assert!(!snapshot.values.lyrics_enabled);
        assert_eq!(snapshot.values.lyrics_offset_ms, 0);
        for invalid in [100, -2_250, 2_500, 1] {
            let err = db.transaction(|c| set(c, &SettingChange::LyricsOffsetMs(invalid)));
            assert!(err.is_err(), "{invalid} must be refused");
        }
        for valid in [-2_000, -250, 0, 250, 2_000] {
            db.transaction(|c| set(c, &SettingChange::LyricsOffsetMs(valid)))
                .unwrap();
        }
    }

    #[test]
    fn max_planets_range_is_validated() {
        let db = Db::open_in_memory().unwrap();
        for invalid in [0, 7, 41, 255] {
            let err = db.transaction(|c| set(c, &SettingChange::MaxPlanets(invalid)));
            assert!(matches!(err, Err(StoreError::Invalid(_))), "{invalid}");
        }
        for valid in [8, 24, 40] {
            db.transaction(|c| set(c, &SettingChange::MaxPlanets(valid)))
                .unwrap();
        }
        let snapshot = db.transaction(load).unwrap();
        assert_eq!(snapshot.values.max_planets, 40);
    }

    #[test]
    fn legacy_removed_keys_are_ignored_silently() {
        let db = Db::open_in_memory().unwrap();
        insert_raw(&db, "mode", "\"business\"");
        insert_raw(&db, "panels", "\"both\"");
        insert_raw(&db, "theme", "\"dark\"");
        let snapshot = db.transaction(load).unwrap();
        assert_eq!(snapshot.values.theme, Theme::Dark);
        assert!(snapshot.rejected_keys.is_empty());
    }

    #[test]
    fn unknown_keys_wrong_types_and_extra_fields_do_not_deserialize() {
        for input in [
            r#"{"key":"apiKey","value":"x"}"#,
            r#"{"key":"theme","value":"pink"}"#,
            r#"{"key":"autostart","value":"yes"}"#,
            r#"{"key":"Theme","value":"dark"}"#,
            r#"{"key":"windowMode","value":"DesktopBottom"}"#,
            r#"{"key":"panels","value":"both"}"#,
            r#"{"key":"theme","value":"dark","extra":1}"#,
            r#"{"key":"theme"}"#,
        ] {
            assert!(
                serde_json::from_str::<SettingChange>(input).is_err(),
                "{input}"
            );
        }
    }

    #[test]
    fn bad_stored_rows_are_reported_and_fall_back_to_defaults() {
        let db = Db::open_in_memory().unwrap();
        insert_raw(&db, "theme", "\"pink\"");
        insert_raw(&db, "legacyKey", "1");
        insert_raw(&db, "motion", "\"reduced\"");
        let snapshot = db.transaction(load).unwrap();
        assert_eq!(snapshot.values.theme, Theme::System);
        assert_eq!(snapshot.values.motion, Motion::Reduced);
        assert_eq!(snapshot.rejected_keys, ["legacyKey", "theme"]);
    }

    #[test]
    fn unsupported_settings_schema_is_an_error() {
        let db = Db::open_in_memory().unwrap();
        db.transaction(|c| {
            c.execute("UPDATE meta SET settings_schema_version = 7", [])?;
            Ok(())
        })
        .unwrap();
        assert!(matches!(
            db.transaction(load),
            Err(StoreError::SettingsSchema { found: 7, .. })
        ));
    }

    #[test]
    fn hotkeys_are_validated() {
        for valid in [
            "Ctrl+Alt+Space",
            "Ctrl+Alt+Shift+I",
            "Super+Shift+1",
            "Ctrl+Alt+F12",
            "Alt+Shift+Q",
        ] {
            assert!(is_valid_hotkey(valid), "{valid}");
        }
        for invalid in [
            "",
            "A",
            "Shift+A",
            "Ctrl+C",
            "Alt+F4",
            "Alt+Shift+Tab",
            "Ctrl+Shift+Esc",
            "Ctrl+Alt+",
            "Ctrl+Alt",
            "Ctrl+Ctrl+A",
            "ctrl+alt+a",
            "Ctrl+Alt+F25",
            "Ctrl+A+B",
            "Ctrl+Alt+Shift+Esc",
            "Shift+Ctrl+Alt+Esc",
        ] {
            assert!(!is_valid_hotkey(invalid), "{invalid}");
        }
        let db = Db::open_in_memory().unwrap();
        let change = SettingChange::Hotkey("A".to_owned());
        assert!(matches!(
            db.transaction(|c| set(c, &change)),
            Err(StoreError::Invalid(_))
        ));
        let bad_island = SettingChange::IslandHotkey("Ctrl+C".to_owned());
        assert!(matches!(
            db.transaction(|c| set(c, &bad_island)),
            Err(StoreError::Invalid(_))
        ));
    }

    #[test]
    fn dock_settings_and_pins_round_trip_and_validate() {
        let db = Db::open_in_memory().unwrap();
        let changes = [
            SettingChange::DockEnabled(false),
            SettingChange::DockVisibility(DockVisibility::Autohide),
            SettingChange::DockMagnification(false),
            SettingChange::DockShowRunning(false),
            SettingChange::DockShowBattery(false),
            SettingChange::UpdateChecks(false),
            SettingChange::DockHotkeys(DockHotkeyModifier::CtrlAlt),
            SettingChange::DockPins(vec!["apps:code".to_owned(), "apps:term".to_owned()]),
        ];
        for change in &changes {
            db.transaction(|c| set(c, change)).unwrap();
        }
        let snap = db.transaction(load).unwrap();
        assert!(!snap.values.dock_enabled);
        assert_eq!(snap.values.dock_visibility, DockVisibility::Autohide);
        assert!(!snap.values.dock_magnification);
        assert!(!snap.values.dock_show_running);
        assert!(!snap.values.dock_show_battery);
        assert!(!snap.values.update_checks);
        assert_eq!(snap.values.dock_hotkeys, DockHotkeyModifier::CtrlAlt);
        assert_eq!(snap.values.dock_pins, ["apps:code", "apps:term"]);

        let bad_pin = SettingChange::DockPins(vec![r"C:\bad.exe".to_owned()]);
        assert!(matches!(
            db.transaction(|c| set(c, &bad_pin)),
            Err(StoreError::Invalid(_))
        ));
    }
}
