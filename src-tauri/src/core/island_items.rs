//! Local plain-text notes and todos use cases for the UI-3 top island (ADR-0025).
//! Never logs note bodies or todo text.

use std::sync::Arc;

use super::{now_ms, Core, CoreError};
use crate::icons::IconStore;
use crate::providers::IconRef;
use crate::shell::dock::KnownApp;
use crate::store::dock_pins;
use crate::store::notes::{self, Note};
use crate::store::todos::{self, TodoItem};

impl Core {
    pub fn icon_store(&self) -> Arc<IconStore> {
        Arc::clone(&self.icons)
    }

    pub fn dock_pins_list(&self) -> Result<Vec<String>, CoreError> {
        Ok(self.outputs.db.transaction(dock_pins::list)?)
    }

    pub fn dock_pins_seed(&self) -> Result<Vec<String>, CoreError> {
        Ok(self
            .outputs
            .db
            .transaction(dock_pins::seed_from_favorites_if_needed)?)
    }

    pub fn dock_pin(&self, key: &str) -> Result<Vec<String>, CoreError> {
        Ok(self.outputs.db.transaction(|c| dock_pins::pin(c, key))?)
    }

    pub fn dock_unpin(&self, key: &str) -> Result<Vec<String>, CoreError> {
        Ok(self.outputs.db.transaction(|c| dock_pins::unpin(c, key))?)
    }

    pub fn dock_reorder(&self, keys: &[String]) -> Result<Vec<String>, CoreError> {
        Ok(self
            .outputs
            .db
            .transaction(|c| dock_pins::replace_all(c, keys))?)
    }

    /// Maps current `apps`-provider planets into matchable `KnownApp` entries for the dock.
    pub fn dock_known_apps(&self) -> Vec<KnownApp> {
        self.registry
            .planets()
            .into_iter()
            .filter(|p| p.provider_id.as_str() == "apps")
            .map(|p| {
                let icon_key = match p.icon {
                    IconRef::App(key) => Some(key),
                    _ => None,
                };
                let slug =
                    p.id.as_str()
                        .strip_prefix("apps:")
                        .unwrap_or(p.id.as_str())
                        .to_ascii_lowercase();
                let mut match_tokens = vec![slug.clone()];
                let title_compact = p.title.to_ascii_lowercase().replace(' ', "");
                if !title_compact.is_empty() && title_compact != slug {
                    match_tokens.push(title_compact);
                }
                KnownApp {
                    planet_id: p.id.as_str().to_owned(),
                    title: p.title,
                    icon_key,
                    match_tokens,
                }
            })
            .collect()
    }
    pub fn list_notes(&self) -> Result<Vec<Note>, CoreError> {
        Ok(self.outputs.db.transaction(notes::list)?)
    }

    pub fn create_note(&self, body: &str) -> Result<Note, CoreError> {
        let now = now_ms();
        Ok(self
            .outputs
            .db
            .transaction(|c| notes::create(c, body, now))?)
    }

    pub fn update_note(&self, id: &str, body: &str) -> Result<Option<Note>, CoreError> {
        let now = now_ms();
        Ok(self
            .outputs
            .db
            .transaction(|c| notes::update(c, id, body, now))?)
    }

    pub fn delete_note(&self, id: &str) -> Result<(), CoreError> {
        Ok(self.outputs.db.transaction(|c| notes::delete(c, id))?)
    }

    /// The database handle, for the reminder service.
    pub fn database(&self) -> crate::store::Db {
        self.outputs.db.clone()
    }

    pub fn list_todos(&self) -> Result<Vec<TodoItem>, CoreError> {
        Ok(self.outputs.db.transaction(todos::list)?)
    }

    pub fn create_todo(
        &self,
        text: &str,
        due: Option<&str>,
        remind_at: Option<i64>,
    ) -> Result<TodoItem, CoreError> {
        let now = now_ms();
        Ok(self
            .outputs
            .db
            .transaction(|c| todos::create_with_reminder(c, text, due, remind_at, now))?)
    }

    /// Sets, moves or clears the reminder of a local task.
    pub fn set_todo_reminder(
        &self,
        id: &str,
        remind_at: Option<i64>,
    ) -> Result<TodoItem, CoreError> {
        let now = now_ms();
        Ok(self
            .outputs
            .db
            .transaction(|c| todos::set_reminder(c, id, remind_at, now))?)
    }

    /// Moves the reminder ten minutes ahead of now.
    pub fn snooze_todo(&self, id: &str) -> Result<TodoItem, CoreError> {
        let now = now_ms();
        Ok(self.outputs.db.transaction(|c| todos::snooze(c, id, now))?)
    }

    pub fn update_todo(
        &self,
        id: &str,
        text: &str,
        due: Option<&str>,
    ) -> Result<TodoItem, CoreError> {
        Ok(self
            .outputs
            .db
            .transaction(|c| todos::update(c, id, text, due))?)
    }

    pub fn toggle_todo(&self, id: &str, done: bool) -> Result<TodoItem, CoreError> {
        Ok(self
            .outputs
            .db
            .transaction(|c| todos::toggle(c, id, done))?)
    }

    pub fn delete_todo(&self, id: &str) -> Result<(), CoreError> {
        Ok(self.outputs.db.transaction(|c| todos::delete(c, id))?)
    }

    pub fn clear_completed_todos(&self) -> Result<u32, CoreError> {
        let cleared = self.outputs.db.transaction(todos::clear_completed)?;
        Ok(cleared as u32)
    }
}
