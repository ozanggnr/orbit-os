//! Skills from the cache file of skills-mcp (the project plan §1.10). Only that one file is read.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::Value;

use super::support::{action, label, planet, unique_by, unknown_action, Known};
use super::{
    ActionId, ActionOutcome, ActionSpec, Capability, Ctx, DegradedReason, FsAccess, FsPermission,
    Permissions, PlanetId, PlanetSpec, Provider, ProviderError, ProviderId, ProviderManifest,
    ProviderStatus, RefreshPolicy, Timeouts,
};
use crate::icons::stable_hash;

const ID: &str = "skills";
const REFRESH_SECONDS: u32 = 60;
const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;
const MAX_SKILLS: usize = 2_000;
const STALE_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

pub fn permissions(file: &Path) -> Permissions {
    Permissions {
        capabilities: vec![Capability::Clipboard],
        fs: vec![FsPermission {
            root: file.to_owned(),
            access: FsAccess::Read,
        }],
        ..Permissions::default()
    }
}

#[derive(Deserialize)]
struct CacheFile {
    /// Entries are read one by one, so one odd entry does not lose the others.
    skills: Vec<Value>,
}

#[derive(Deserialize)]
struct Skill {
    name: String,
    #[serde(default)]
    purpose: Option<String>,
    #[serde(default)]
    command: Option<String>,
}

pub struct SkillsProvider {
    file: PathBuf,
    /// The command of each skill.
    known: Known<String>,
    is_stale: AtomicBool,
}

impl SkillsProvider {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            known: Known::default(),
            is_stale: AtomicBool::new(false),
        }
    }
}

fn parse(bytes: &[u8]) -> Result<Vec<Skill>, ProviderError> {
    let file: CacheFile = serde_json::from_slice(bytes)
        .map_err(|_| ProviderError::InvalidData("not a skills cache".to_owned()))?;
    let total = file.skills.len();
    let skills: Vec<Skill> = file
        .skills
        .into_iter()
        .take(MAX_SKILLS)
        .filter_map(|skill| serde_json::from_value(skill).ok())
        .collect();
    if total > 0 && skills.is_empty() {
        return Err(ProviderError::InvalidData("no skill has a name".to_owned()));
    }
    Ok(unique_by(skills, |skill: &Skill| skill.name.clone()))
}

/// A command is pasted into a terminal by the owner, so it must be a single clean line.
fn command_of(skill: &Skill) -> Option<String> {
    let command = skill.command.as_deref().map(str::trim)?;
    let is_line = !command.is_empty() && !command.chars().any(char::is_control);
    is_line.then(|| command.to_owned())
}

fn to_planet(skill: &Skill) -> Option<(PlanetSpec, String)> {
    let command = command_of(skill)?;
    let title = label(&skill.name)?;
    let spec = PlanetSpec {
        orbit: "skills".to_owned(),
        subtitle: skill.purpose.as_deref().and_then(label),
        ..planet(ID, &stable_hash(&skill.name), title, "sparkles", "copy")
    };
    Some((spec, command))
}

#[async_trait]
impl Provider for SkillsProvider {
    fn manifest(&self) -> ProviderManifest {
        ProviderManifest {
            id: ProviderId::from(ID),
            name: "Skills".to_owned(),
            category: "skills".to_owned(),
            permissions: permissions(&self.file),
            refresh: RefreshPolicy::Interval {
                seconds: REFRESH_SECONDS,
            },
            timeouts: Timeouts::default(),
        }
    }

    async fn list(&self, ctx: &Ctx) -> Result<Vec<PlanetSpec>, ProviderError> {
        let file = self.file.clone();
        let (skills, modified) = ctx
            .blocking(move |ctx| {
                let modified = ctx.metadata(&file)?.modified;
                Ok((parse(&ctx.read_file(&file, MAX_FILE_BYTES)?)?, modified))
            })
            .await?;
        let is_stale = modified.is_some_and(|modified| {
            SystemTime::now()
                .duration_since(modified)
                .is_ok_and(|age| age > STALE_AFTER)
        });
        self.is_stale.store(is_stale, Ordering::Release);
        let listed: Vec<(PlanetSpec, String)> = skills.iter().filter_map(to_planet).collect();
        self.known.replace(
            listed
                .iter()
                .map(|(spec, command)| (spec.id.clone(), command.clone())),
        );
        Ok(listed.into_iter().map(|(spec, _)| spec).collect())
    }

    async fn actions(&self, _planet: &PlanetId) -> Vec<ActionSpec> {
        vec![action("copy", "Copy command", Capability::Clipboard)]
    }

    async fn perform(
        &self,
        ctx: &Ctx,
        planet: &PlanetId,
        action: &ActionId,
        _args: Value,
    ) -> Result<ActionOutcome, ProviderError> {
        if action.as_str() != "copy" {
            return Err(unknown_action());
        }
        let command = self.known.get(planet)?;
        ctx.blocking(move |ctx| ctx.copy_text(&command)).await?;
        Ok(ActionOutcome {
            message: Some("Command copied".to_owned()),
            refresh: false,
        })
    }

    fn status(&self) -> ProviderStatus {
        if self.is_stale.load(Ordering::Acquire) {
            ProviderStatus::Degraded(DegradedReason::Stale)
        } else {
            ProviderStatus::Ready
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Arc;
    use tauri::async_runtime::block_on;

    fn list(content: &str) -> Result<Vec<PlanetSpec>, ProviderError> {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cache.json");
        fs::write(&file, content).unwrap();
        let ctx = Ctx::new(permissions(&file), Arc::default()).unwrap();
        block_on(SkillsProvider::new(file).list(&ctx))
    }

    #[test]
    fn unknown_fields_and_odd_entries_are_tolerated() {
        let planets = list(
            r#"{"fetchedAt":"x","new":1,"skills":[
                {"name":"one","purpose":"does one","command":"/one","more":[1]},
                {"name":"two","command":"/two"},
                {"name":"one","command":"/again"},
                {"name":"no command"},
                {"name":"two lines","command":"a\nb"},
                {"purpose":"no name"},
                7
            ]}"#,
        )
        .unwrap();
        let titles: Vec<&str> = planets.iter().map(|p| p.title.as_str()).collect();
        assert_eq!(titles, ["one", "two"]);
        assert_eq!(planets[0].subtitle.as_deref(), Some("does one"));
        assert_eq!(planets[0].orbit, "skills");
    }

    #[test]
    fn another_shape_is_an_error_and_not_a_crash() {
        for content in [
            "",
            "[]",
            r#"{"skills":{}}"#,
            r#"{"skills":[{"title":"x"}]}"#,
        ] {
            assert!(
                matches!(list(content), Err(ProviderError::InvalidData(_))),
                "{content}"
            );
        }
    }

    #[test]
    fn a_missing_or_huge_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cache.json");
        let ctx = Ctx::new(permissions(&file), Arc::default()).unwrap();
        assert!(block_on(SkillsProvider::new(file.clone()).list(&ctx)).is_err());
        fs::write(&file, vec![b' '; MAX_FILE_BYTES as usize + 1]).unwrap();
        assert!(block_on(SkillsProvider::new(file).list(&ctx)).is_err());
    }
}
