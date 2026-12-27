//! Installed apps: Start menu entries and Store apps, which the system lists together.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;

use super::support::{action, label, planet, unique_by, unknown_action, Known};
use super::{
    ActionId, ActionOutcome, ActionSpec, Capability, Ctx, IconRef, Permissions, PlanetId,
    PlanetSpec, Provider, ProviderError, ProviderId, ProviderManifest, ProviderStatus,
    RefreshPolicy, Timeouts,
};
use crate::icons::{stable_hash, IconStore};
use crate::platform::AppEntry;

const ID: &str = "apps";
const REFRESH_SECONDS: u32 = 300;
/// Entries of the Start menu that are not apps.
const JUNK_PREFIXES: [&str; 3] = ["uninstall", "readme", "release notes"];
const JUNK_ENDINGS: [&str; 6] = [".url", ".htm", ".html", ".chm", ".txt", ".pdf"];

pub fn permissions() -> Permissions {
    Permissions {
        capabilities: vec![Capability::ListApps, Capability::LaunchApp],
        ..Permissions::default()
    }
}

pub struct AppsProvider {
    icons: Arc<IconStore>,
    known: Known<String>,
}

impl AppsProvider {
    pub fn new(icons: Arc<IconStore>) -> Self {
        Self {
            icons,
            known: Known::default(),
        }
    }
}

fn is_app(entry: &AppEntry) -> bool {
    let name = entry.name.trim().to_lowercase();
    let id = entry.id.to_lowercase();
    !JUNK_PREFIXES.iter().any(|junk| name.starts_with(junk))
        && !JUNK_ENDINGS.iter().any(|ending| id.ends_with(ending))
        && !id.starts_with("http")
}

/// Real apps, each name once.
fn clean(entries: Vec<AppEntry>) -> Vec<AppEntry> {
    let apps = entries.into_iter().filter(is_app).collect();
    let by_id = unique_by(apps, |app: &AppEntry| app.id.to_lowercase());
    unique_by(by_id, |app| app.name.trim().to_lowercase())
}

impl AppsProvider {
    fn build_planets(&self, entries: Vec<AppEntry>) -> Vec<PlanetSpec> {
        let listed: Vec<(PlanetSpec, String)> = clean(entries)
            .into_iter()
            .filter_map(|app| {
                let title = label(&app.name)?;
                let external = stable_hash(&app.name.trim().to_lowercase());
                let spec = PlanetSpec {
                    icon: IconRef::App(self.icons.register(&app.id)),
                    ..planet(ID, &external, title, "app-window", "open")
                };
                Some((spec, app.id))
            })
            .collect();
        self.known.replace(
            listed
                .iter()
                .map(|(spec, id)| (spec.id.clone(), id.clone())),
        );
        listed.into_iter().map(|(spec, _)| spec).collect()
    }
}

#[async_trait]
impl Provider for AppsProvider {
    fn manifest(&self) -> ProviderManifest {
        ProviderManifest {
            id: ProviderId::from(ID),
            name: "Apps".to_owned(),
            category: "tools".to_owned(),
            permissions: permissions(),
            refresh: RefreshPolicy::Interval {
                seconds: REFRESH_SECONDS,
            },
            timeouts: Timeouts {
                list: Duration::from_secs(15),
                ..Timeouts::default()
            },
        }
    }

    async fn list_fast(&self, ctx: &Ctx) -> Option<Result<Vec<PlanetSpec>, ProviderError>> {
        let result = ctx.blocking(|ctx| ctx.list_apps_fast()).await;
        Some(result.map(|entries| self.build_planets(entries)))
    }

    async fn list(&self, ctx: &Ctx) -> Result<Vec<PlanetSpec>, ProviderError> {
        let entries = ctx.blocking(|ctx| ctx.list_apps()).await?;
        Ok(self.build_planets(entries))
    }

    async fn actions(&self, _planet: &PlanetId) -> Vec<ActionSpec> {
        vec![action("open", "Open", Capability::LaunchApp)]
    }

    async fn perform(
        &self,
        ctx: &Ctx,
        planet: &PlanetId,
        action: &ActionId,
        _args: Value,
    ) -> Result<ActionOutcome, ProviderError> {
        if action.as_str() != "open" {
            return Err(unknown_action());
        }
        let app_id = self.known.get(planet)?;
        ctx.blocking(move |ctx| ctx.launch_app(&app_id)).await?;
        Ok(ActionOutcome::default())
    }

    fn status(&self) -> ProviderStatus {
        ProviderStatus::Ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str) -> AppEntry {
        AppEntry {
            id: id.to_owned(),
            name: name.to_owned(),
        }
    }

    #[test]
    fn junk_and_duplicates_are_dropped() {
        let kept = clean(vec![
            app("a", "Code"),
            app("A", "Code again"),
            app("b", "code "),
            app("c", "Uninstall Code"),
            app(r"C:\x\manual.chm", "Manual"),
            app("https://example.com", "Website"),
            app("d", "Terminal"),
        ]);
        assert_eq!(kept, [app("a", "Code"), app("d", "Terminal")]);
    }
}
