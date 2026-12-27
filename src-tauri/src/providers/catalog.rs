//! The providers of the app. Builds each one from its stored configuration and says what it may
//! declare at most.

use std::path::PathBuf;
use std::sync::Arc;

use super::apps::{self, AppsProvider};
use super::calendar::{self, CalendarProvider};
use super::claude_sessions::{self, ClaudeSessionsProvider};
use super::folders::{self, FoldersProvider};
use super::git::{self, GitProvider};
use super::skills::{self, SkillsProvider};
use super::tasks::{self, TasksProvider};
use super::{PathKind, Permissions, Provider, ProviderId};
use crate::google::GoogleService;
use crate::icons::IconStore;

/// Makes a provider again when its configuration changes.
pub trait ProviderFactory: Send + Sync {
    fn ids(&self) -> Vec<ProviderId>;
    fn path_kind(&self, id: &ProviderId) -> PathKind;
    /// `paths` were checked against `path_kind`. Returns the provider and its grant.
    fn build(&self, id: &ProviderId, paths: &[PathBuf])
        -> Option<(Arc<dyn Provider>, Permissions)>;
}

pub struct Catalog {
    /// The profile folder of the user.
    pub home: PathBuf,
    pub git: Option<PathBuf>,
    pub icons: Arc<IconStore>,
    pub google: Arc<GoogleService>,
}

impl ProviderFactory for Catalog {
    fn ids(&self) -> Vec<ProviderId> {
        [
            "apps", "calendar", "claude", "folders", "git", "skills", "tasks",
        ]
        .map(ProviderId::from)
        .to_vec()
    }

    fn path_kind(&self, id: &ProviderId) -> PathKind {
        match id.as_str() {
            "folders" | "git" => PathKind::Folders,
            "skills" => PathKind::JsonFile,
            _ => PathKind::None,
        }
    }

    fn build(
        &self,
        id: &ProviderId,
        paths: &[PathBuf],
    ) -> Option<(Arc<dyn Provider>, Permissions)> {
        let built: (Arc<dyn Provider>, Permissions) = match id.as_str() {
            "apps" => (
                Arc::new(AppsProvider::new(Arc::clone(&self.icons))),
                apps::permissions(),
            ),
            "calendar" => (
                Arc::new(CalendarProvider::new(Arc::clone(&self.google))),
                calendar::permissions(),
            ),
            "claude" => {
                let root = self.home.join(".claude").join("projects");
                (
                    Arc::new(ClaudeSessionsProvider::new(root.clone())),
                    claude_sessions::permissions(&root),
                )
            }
            "folders" => (
                Arc::new(FoldersProvider::new(paths.to_vec())),
                folders::permissions(paths),
            ),
            "git" => (
                Arc::new(GitProvider::new(paths.to_vec(), self.git.clone())),
                git::permissions(paths, self.git.as_deref()),
            ),
            "skills" => {
                let default = self.home.join(".skills-mcp").join("cache.json");
                let file = paths.first().cloned().unwrap_or(default);
                (
                    Arc::new(SkillsProvider::new(file.clone())),
                    skills::permissions(&file),
                )
            }
            "tasks" => (
                Arc::new(TasksProvider::new(Arc::clone(&self.google))),
                tasks::permissions(),
            ),
            _ => return None,
        };
        Some(built)
    }
}
