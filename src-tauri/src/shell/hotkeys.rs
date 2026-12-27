//! Global hotkeys (the project plan §1.5). The safe-mode hotkey comes first, always, and cannot be changed.
//! A taken hotkey is a conflict to report, never an error that stops the app.

/// Not a valid value of the `hotkey` setting (Esc is refused there), so nothing can replace it.
pub const SAFE_MODE_HOTKEY: &str = "Ctrl+Alt+Shift+Esc";
pub use super::exit::EXIT_HOTKEY;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    SafeMode,
    /// Ends the app (ADR-0039). A chord this long is not pressed by accident, so it needs no second step.
    Exit,
    Toggle,
    IslandToggle,
    DockSlot(u8),
}

/// The system side. The plugin implements it; tests use a fake.
pub trait Registrar {
    fn register(&self, hotkey: &str, action: HotkeyAction) -> Result<(), String>;
    fn unregister(&self, hotkey: &str) -> Result<(), String>;
}

#[derive(Debug, Default)]
pub struct Hotkeys {
    has_safe_mode: bool,
    has_exit: bool,
    /// `register_exit` ran, so a missing exit hotkey is a conflict to report.
    wants_exit: bool,
    /// The orbit toggle hotkey that works right now.
    active_toggle: Option<String>,
    /// The one from the settings. It differs from `active_toggle` while there is a conflict.
    wanted_toggle: Option<String>,
    /// The island toggle hotkey that works right now.
    active_island: Option<String>,
    /// The island hotkey from settings (differs from `active_island` on conflict).
    wanted_island: Option<String>,
    /// Optional dock shortcuts (`<modifier>+1..9` for the items, `<modifier>+0` to move the keyboard into the
    /// dock; never Win+digit).
    wanted_dock_prefix: Option<String>,
    active_dock: Vec<String>,
    dock_conflicts: Vec<String>,
}

impl Hotkeys {
    /// Must run before anything else that can fail during startup.
    pub fn register_safe_mode(&mut self, registrar: &dyn Registrar) {
        if !self.has_safe_mode {
            self.has_safe_mode = try_register(registrar, SAFE_MODE_HOTKEY, HotkeyAction::SafeMode);
        }
    }

    /// Always on, like the safe-mode hotkey: the way out must not depend on a setting or on safe mode.
    pub fn register_exit(&mut self, registrar: &dyn Registrar) {
        self.wants_exit = true;
        if !self.has_exit {
            self.has_exit = try_register(registrar, EXIT_HOTKEY, HotkeyAction::Exit);
        }
    }

    /// Switches to `hotkey`. If another app owns it, the previous one keeps working.
    pub fn set_toggle(&mut self, registrar: &dyn Registrar, hotkey: &str) {
        self.wanted_toggle = Some(hotkey.to_owned());
        if self.active_toggle.as_deref() == Some(hotkey)
            || !try_register(registrar, hotkey, HotkeyAction::Toggle)
        {
            return;
        }
        if let Some(previous) = self.active_toggle.replace(hotkey.to_owned()) {
            unregister_warn(registrar, &previous);
        }
    }

    /// Switches the island hotkey. If taken (including by the main toggle hotkey), keeps previous.
    pub fn set_island_toggle(&mut self, registrar: &dyn Registrar, hotkey: &str) {
        self.wanted_island = Some(hotkey.to_owned());
        if self.active_island.as_deref() == Some(hotkey) {
            return;
        }
        if self.active_toggle.as_deref() == Some(hotkey)
            || !try_register(registrar, hotkey, HotkeyAction::IslandToggle)
        {
            return;
        }
        if let Some(previous) = self.active_island.replace(hotkey.to_owned()) {
            unregister_warn(registrar, &previous);
        }
    }

    /// The toggle hotkey from the settings, whether it works or not.
    pub fn wanted(&self) -> Option<&String> {
        self.wanted_toggle.as_ref()
    }

    /// The island hotkey from settings, whether it works or not.
    pub fn wanted_island(&self) -> Option<&String> {
        self.wanted_island.as_ref()
    }

    /// Registers or clears optional `<prefix>+1..9` dock slot hotkeys and `<prefix>+0` (slot 0 focuses the dock
    /// toolbar, the only way into it without a pointer) via `RegisterHotKey`.
    pub fn set_dock_hotkeys(&mut self, registrar: &dyn Registrar, prefix: Option<&str>) {
        let next = prefix.map(ToOwned::to_owned);
        if self.wanted_dock_prefix == next && self.dock_conflicts.is_empty() {
            return;
        }
        for prev in self.active_dock.drain(..) {
            unregister_warn(registrar, &prev);
        }
        self.dock_conflicts.clear();
        self.wanted_dock_prefix = next.clone();
        let Some(prefix) = next else {
            return;
        };
        for slot in 0u8..=9 {
            let combo = format!("{prefix}+{slot}");
            let collides = self.active_toggle.as_deref() == Some(combo.as_str())
                || self.active_island.as_deref() == Some(combo.as_str());
            if collides || !try_register(registrar, &combo, HotkeyAction::DockSlot(slot)) {
                self.dock_conflicts.push(combo);
            } else {
                self.active_dock.push(combo);
            }
        }
    }

    pub fn wanted_dock_prefix(&self) -> Option<&str> {
        self.wanted_dock_prefix.as_deref()
    }

    /// Tries the missing ones again: the app that owned them may be gone.
    pub fn retry(&mut self, registrar: &dyn Registrar) {
        self.register_safe_mode(registrar);
        if self.wants_exit {
            self.register_exit(registrar);
        }
        if let Some(wanted) = self.wanted_toggle.clone() {
            self.set_toggle(registrar, &wanted);
        }
        if let Some(wanted) = self.wanted_island.clone() {
            self.set_island_toggle(registrar, &wanted);
        }
        if !self.dock_conflicts.is_empty() {
            let prefix = self.wanted_dock_prefix.clone();
            self.set_dock_hotkeys(registrar, prefix.as_deref());
        }
    }

    /// Hotkeys that are wanted but belong to another app (or collide with another Orbit hotkey).
    pub fn conflicts(&self) -> Vec<String> {
        let safe_mode = (!self.has_safe_mode).then(|| SAFE_MODE_HOTKEY.to_owned());
        let exit = (self.wants_exit && !self.has_exit).then(|| EXIT_HOTKEY.to_owned());
        let toggle = self
            .wanted_toggle
            .clone()
            .filter(|_| self.wanted_toggle != self.active_toggle);
        let island = self
            .wanted_island
            .clone()
            .filter(|_| self.wanted_island != self.active_island);
        safe_mode
            .into_iter()
            .chain(exit)
            .chain(toggle)
            .chain(island)
            .chain(self.dock_conflicts.iter().cloned())
            .collect()
    }
}

fn unregister_warn(registrar: &dyn Registrar, previous: &str) {
    if let Err(error) = registrar.unregister(previous) {
        tracing::warn!(%error, hotkey = previous, "the old hotkey could not be released");
    }
}

fn try_register(registrar: &dyn Registrar, hotkey: &str, action: HotkeyAction) -> bool {
    let result = registrar.register(hotkey, action);
    if let Err(error) = &result {
        tracing::warn!(%error, hotkey, "the hotkey could not be registered");
    }
    result.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut};

    #[derive(Default)]
    struct FakeSystem {
        taken: RefCell<Vec<String>>,
        registered: RefCell<Vec<(String, HotkeyAction)>>,
    }

    impl FakeSystem {
        fn taking(hotkeys: &[&str]) -> Self {
            let system = Self::default();
            *system.taken.borrow_mut() = hotkeys.iter().map(|h| (*h).to_owned()).collect();
            system
        }

        fn names(&self) -> Vec<String> {
            let registered = self.registered.borrow();
            registered.iter().map(|(name, _)| name.clone()).collect()
        }
    }

    impl Registrar for FakeSystem {
        fn register(&self, hotkey: &str, action: HotkeyAction) -> Result<(), String> {
            if self.taken.borrow().iter().any(|taken| taken == hotkey) {
                return Err("taken".to_owned());
            }
            self.registered
                .borrow_mut()
                .push((hotkey.to_owned(), action));
            Ok(())
        }

        fn unregister(&self, hotkey: &str) -> Result<(), String> {
            self.registered
                .borrow_mut()
                .retain(|(name, _)| name != hotkey);
            Ok(())
        }
    }

    const DEFAULT: &str = "Ctrl+Alt+Space";
    const ISLAND: &str = "Ctrl+Alt+Shift+I";

    fn started(system: &FakeSystem) -> Hotkeys {
        let mut hotkeys = Hotkeys::default();
        hotkeys.register_safe_mode(system);
        hotkeys.set_toggle(system, DEFAULT);
        hotkeys
    }

    #[test]
    fn the_safe_mode_hotkey_is_registered_first() {
        let system = FakeSystem::default();
        let hotkeys = started(&system);
        let expected = [
            (SAFE_MODE_HOTKEY.to_owned(), HotkeyAction::SafeMode),
            (DEFAULT.to_owned(), HotkeyAction::Toggle),
        ];
        assert_eq!(*system.registered.borrow(), expected);
        assert!(hotkeys.conflicts().is_empty());
    }

    #[test]
    fn rebinding_releases_the_old_hotkey_and_keeps_safe_mode() {
        let system = FakeSystem::default();
        let mut hotkeys = started(&system);
        hotkeys.set_toggle(&system, "Ctrl+Shift+K");
        assert_eq!(system.names(), [SAFE_MODE_HOTKEY, "Ctrl+Shift+K"]);
        hotkeys.set_toggle(&system, "Ctrl+Shift+K");
        assert_eq!(system.names().len(), 2);
    }

    #[test]
    fn a_taken_hotkey_is_a_conflict_and_the_old_one_keeps_working() {
        let system = FakeSystem::taking(&["Ctrl+Shift+K"]);
        let mut hotkeys = started(&system);
        hotkeys.set_toggle(&system, "Ctrl+Shift+K");
        assert_eq!(hotkeys.conflicts(), ["Ctrl+Shift+K"]);
        assert_eq!(system.names(), [SAFE_MODE_HOTKEY, DEFAULT]);
        hotkeys.set_toggle(&system, DEFAULT);
        assert!(hotkeys.conflicts().is_empty());
    }

    #[test]
    fn island_hotkey_registers_rebinds_and_reports_conflicts() {
        let system = FakeSystem::taking(&["Ctrl+Alt+N"]);
        let mut hotkeys = started(&system);
        hotkeys.set_island_toggle(&system, ISLAND);
        assert!(hotkeys.conflicts().is_empty());
        assert_eq!(system.names(), [SAFE_MODE_HOTKEY, DEFAULT, ISLAND]);

        // Taken hotkey reports conflict and keeps previous active.
        hotkeys.set_island_toggle(&system, "Ctrl+Alt+N");
        assert_eq!(hotkeys.conflicts(), ["Ctrl+Alt+N"]);
        assert_eq!(system.names(), [SAFE_MODE_HOTKEY, DEFAULT, ISLAND]);

        // Colliding with main toggle hotkey also reports conflict.
        hotkeys.set_island_toggle(&system, DEFAULT);
        assert_eq!(hotkeys.conflicts(), [DEFAULT]);

        hotkeys.set_island_toggle(&system, ISLAND);
        assert!(hotkeys.conflicts().is_empty());
    }

    #[test]
    fn conflicts_at_startup_are_reported_and_retried() {
        let system = FakeSystem::taking(&[SAFE_MODE_HOTKEY, DEFAULT, ISLAND]);
        let mut hotkeys = started(&system);
        hotkeys.set_island_toggle(&system, ISLAND);
        hotkeys.retry(&system);
        assert_eq!(hotkeys.conflicts(), [SAFE_MODE_HOTKEY, DEFAULT, ISLAND]);
        system.taken.borrow_mut().clear();
        hotkeys.retry(&system);
        assert!(hotkeys.conflicts().is_empty());
        hotkeys.retry(&system);
        assert_eq!(system.names(), [SAFE_MODE_HOTKEY, DEFAULT, ISLAND]);
    }

    #[test]
    fn the_exit_hotkey_is_always_on_and_a_conflict_is_retried() {
        let system = FakeSystem::taking(&[EXIT_HOTKEY]);
        let mut hotkeys = Hotkeys::default();
        hotkeys.register_safe_mode(&system);
        hotkeys.register_exit(&system);
        assert_eq!(hotkeys.conflicts(), [EXIT_HOTKEY]);
        system.taken.borrow_mut().clear();
        hotkeys.retry(&system);
        assert!(hotkeys.conflicts().is_empty());
        assert_eq!(system.names(), [SAFE_MODE_HOTKEY, EXIT_HOTKEY]);
        assert!(system
            .registered
            .borrow()
            .iter()
            .any(|(_, action)| *action == HotkeyAction::Exit));
    }

    #[test]
    fn dock_hotkeys_register_slots_0_to_9_report_conflicts_and_clear() {
        let system = FakeSystem::taking(&["Ctrl+Alt+3"]);
        let mut hotkeys = started(&system);
        hotkeys.set_dock_hotkeys(&system, Some("Ctrl+Alt"));
        assert_eq!(hotkeys.conflicts(), ["Ctrl+Alt+3"]);
        // safe + toggle + 9 non-conflicting slots (0 focuses the dock, 1..9 minus the taken 3 are items)
        assert_eq!(system.names().len(), 2 + 9);
        assert!(system.names().iter().any(|name| name == "Ctrl+Alt+0"));

        hotkeys.set_dock_hotkeys(&system, None);
        assert!(hotkeys.conflicts().is_empty());
        assert_eq!(system.names(), [SAFE_MODE_HOTKEY, DEFAULT]);
    }

    #[test]
    fn the_plugin_understands_every_spelling_that_the_setting_allows() {
        let safe_mode: Shortcut = SAFE_MODE_HOTKEY.parse().unwrap();
        let modifiers = Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT;
        assert_eq!(safe_mode, Shortcut::new(Some(modifiers), Code::Escape));

        let named = ["Space", "Enter", "Home", "End", "Insert"].map(str::to_owned);
        let functions = (1..=24).map(|number| format!("F{number}"));
        let letters = ('A'..='Z').chain('0'..='9').map(String::from);
        for key in named.into_iter().chain(functions).chain(letters) {
            for modifiers in ["Ctrl+Alt", "Super+Shift"] {
                let hotkey = format!("{modifiers}+{key}");
                assert!(hotkey.parse::<Shortcut>().is_ok(), "{hotkey}");
            }
        }
    }
}
