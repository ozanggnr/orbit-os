//! Folders that the owner pinned in the settings.

use std::path::PathBuf;

use async_trait::async_trait;
use serde_json::Value;

use super::support::{action, label, planet, unknown_action, Known};
use super::{
    ActionId, ActionOutcome, ActionSpec, Capability, Ctx, FsAccess, FsPermission, Permissions,
    PlanetId, PlanetSpec, Provider, ProviderError, ProviderId, ProviderManifest, ProviderStatus,
    RefreshPolicy, Timeouts,
};
use crate::icons::stable_hash;

const ID: &str = "folders";
const REFRESH_SECONDS: u32 = 60;

pub fn permissions(folders: &[PathBuf]) -> Permissions {
    Permissions {
        capabilities: vec![Capability::OpenFolder, Capability::Reveal],
        fs: folders
            .iter()
            .map(|root| FsPermission {
                root: root.clone(),
                access: FsAccess::Metadata,
            })
            .collect(),
        ..Permissions::default()
    }
}

pub struct FoldersProvider {
    folders: Vec<PathBuf>,
    known: Known<PathBuf>,
}

impl FoldersProvider {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self {
            folders,
            known: Known::default(),
        }
    }
}

#[async_trait]
impl Provider for FoldersProvider {
    fn manifest(&self) -> ProviderManifest {
        ProviderManifest {
            id: ProviderId::from(ID),
            name: "Folders".to_owned(),
            category: "projects".to_owned(),
            permissions: permissions(&self.folders),
            refresh: RefreshPolicy::Interval {
                seconds: REFRESH_SECONDS,
            },
            timeouts: Timeouts::default(),
        }
    }

    async fn list(&self, ctx: &Ctx) -> Result<Vec<PlanetSpec>, ProviderError> {
        let folders = self.folders.clone();
        let present = ctx
            .blocking(move |ctx| {
                Ok(folders
                    .into_iter()
                    .filter(|folder| ctx.metadata(folder).is_ok_and(|info| info.is_dir))
                    .collect::<Vec<_>>())
            })
            .await?;
        let listed: Vec<(PlanetSpec, PathBuf)> = present
            .into_iter()
            .filter_map(|folder| {
                let title = label(&folder.file_name()?.to_string_lossy())?;
                let external = stable_hash(&folder.to_string_lossy());
                let spec = PlanetSpec {
                    orbit: "projects".to_owned(),
                    subtitle: label(&folder.to_string_lossy()),
                    ..planet(ID, &external, title, "folder", "open")
                };
                Some((spec, folder))
            })
            .collect();
        self.known.replace(
            listed
                .iter()
                .map(|(spec, folder)| (spec.id.clone(), folder.clone())),
        );
        Ok(listed.into_iter().map(|(spec, _)| spec).collect())
    }

    async fn actions(&self, _planet: &PlanetId) -> Vec<ActionSpec> {
        vec![
            action("open", "Open folder", Capability::OpenFolder),
            action("reveal", "Show in file manager", Capability::Reveal),
        ]
    }

    async fn perform(
        &self,
        ctx: &Ctx,
        planet: &PlanetId,
        action: &ActionId,
        _args: Value,
    ) -> Result<ActionOutcome, ProviderError> {
        let folder = self.known.get(planet)?;
        match action.as_str() {
            "open" => ctx.blocking(move |ctx| ctx.open_folder(&folder)).await?,
            "reveal" => ctx.blocking(move |ctx| ctx.reveal(&folder)).await?,
            _ => return Err(unknown_action()),
        }
        Ok(ActionOutcome::default())
    }

    fn status(&self) -> ProviderStatus {
        ProviderStatus::Ready
    }
}
