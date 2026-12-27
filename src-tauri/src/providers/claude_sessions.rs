//! Claude Code sessions: metadata only (the project plan §1.8). From a session file only the fields of
//! `Line` are ever decoded, and only from the first and last bytes of the file. Message content is
//! never decoded, kept or logged.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::Value;

use super::support::{action, label, planet, unknown_action, Known};
use super::{
    ActionId, ActionOutcome, ActionSpec, Capability, Ctx, DirItem, FsAccess, FsPermission,
    Permissions, PlanetId, PlanetSpec, Provider, ProviderError, ProviderId, ProviderManifest,
    ProviderStatus, RefreshPolicy, SessionId, Timeouts, Urgency,
};

const ID: &str = "claude";
const REFRESH_SECONDS: u32 = 15;
/// Bytes read from each end of a session file.
pub const EXCERPT_BYTES: u32 = 64 * 1024;
/// Only the most recently changed sessions are listed.
const MAX_SESSIONS: usize = 40;
const ACTIVE_FOR: Duration = Duration::from_secs(5 * 60);
const SHORT_ID: usize = 8;

pub fn permissions(root: &Path) -> Permissions {
    Permissions {
        capabilities: vec![
            Capability::OpenFolder,
            Capability::Terminal,
            Capability::ClaudeResume,
        ],
        fs: vec![FsPermission {
            root: root.to_owned(),
            access: FsAccess::Excerpt(EXCERPT_BYTES),
        }],
        ..Permissions::default()
    }
}

/// The only fields that are decoded. Everything else of a line is skipped by the parser.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(rename = "type")]
    kind: Option<String>,
    cwd: Option<String>,
    relocated_cwd: Option<String>,
    custom_title: Option<String>,
    ai_title: Option<String>,
    summary: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Meta {
    cwd: Option<String>,
    moved_to: Option<String>,
    custom_title: Option<String>,
    ai_title: Option<String>,
    summary: Option<String>,
}

impl Meta {
    /// The first folder counts, and the last of everything else.
    fn with(mut self, line: Line) -> Self {
        self.cwd = self.cwd.or(line.cwd);
        match line.kind.as_deref() {
            Some("relocated") => self.moved_to = line.relocated_cwd.or(self.moved_to),
            Some("custom-title") => self.custom_title = line.custom_title.or(self.custom_title),
            Some("ai-title") => self.ai_title = line.ai_title.or(self.ai_title),
            Some("summary") => self.summary = line.summary.or(self.summary),
            _ => {}
        }
        self
    }

    fn folder(&self) -> Option<&str> {
        self.moved_to.as_deref().or(self.cwd.as_deref())
    }

    fn title(&self) -> Option<&str> {
        [&self.custom_title, &self.ai_title, &self.summary]
            .into_iter()
            .find_map(|title| title.as_deref().filter(|title| !title.trim().is_empty()))
    }
}

/// Lines that are cut off at the edge of a window do not parse and are skipped.
fn read_lines(meta: Meta, bytes: &[u8]) -> Meta {
    bytes
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Line>(line).ok())
        .fold(meta, Meta::with)
}

#[derive(Debug, Clone)]
struct SessionFile {
    id: SessionId,
    path: PathBuf,
    project: String,
    len: u64,
    modified: SystemTime,
}

#[derive(Debug, Clone)]
struct Session {
    file: SessionFile,
    meta: Meta,
}

#[derive(Debug, Clone)]
struct Target {
    folder: PathBuf,
    session: SessionId,
}

/// Parsed values of files that did not change since the last list.
type Cache = HashMap<PathBuf, (u64, SystemTime, Meta)>;

pub struct ClaudeSessionsProvider {
    root: PathBuf,
    known: Known<Target>,
    cache: Arc<Mutex<Cache>>,
}

impl ClaudeSessionsProvider {
    /// `root` is the `projects` folder of Claude Code.
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            known: Known::default(),
            cache: Arc::default(),
        }
    }
}

fn session_file(project: &str, item: DirItem) -> Option<SessionFile> {
    let id = SessionId::parse(item.name.strip_suffix(".jsonl")?)?;
    let is_file = !item.info.is_dir && !item.is_link;
    is_file.then_some(SessionFile {
        id,
        project: project.to_owned(),
        path: item.path,
        len: item.info.len,
        modified: item.info.modified?,
    })
}

/// The newest session files of all projects, newest first.
fn newest(ctx: &Ctx, root: &Path) -> Result<Vec<SessionFile>, ProviderError> {
    let projects = ctx.read_dir(root)?;
    let mut files: Vec<SessionFile> = projects
        .into_iter()
        .filter(|project| project.info.is_dir && !project.is_link)
        .flat_map(|project| {
            let items = ctx.read_dir(&project.path).unwrap_or_default();
            items
                .into_iter()
                .filter_map(move |item| session_file(&project.name, item))
        })
        .collect();
    files.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.id.cmp(&b.id)));
    files.truncate(MAX_SESSIONS);
    Ok(files)
}

fn meta_of(ctx: &Ctx, file: &SessionFile, cache: &Cache) -> Option<Meta> {
    if let Some((len, modified, meta)) = cache.get(&file.path) {
        if (*len, *modified) == (file.len, file.modified) {
            return Some(meta.clone());
        }
    }
    let excerpt = ctx.read_excerpt(&file.path, EXCERPT_BYTES).ok()?;
    let head = read_lines(Meta::default(), &excerpt.head);
    Some(match excerpt.tail {
        Some(tail) => read_lines(head, &tail),
        None => head,
    })
}

fn scan(ctx: &Ctx, root: &Path, cache: &Mutex<Cache>) -> Result<Vec<Session>, ProviderError> {
    let files = newest(ctx, root)?;
    let previous = cache.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let sessions: Vec<Session> = files
        .into_iter()
        .filter_map(|file| {
            let meta = meta_of(ctx, &file, &previous)?;
            Some(Session { file, meta })
        })
        .collect();
    let next = sessions
        .iter()
        .map(|Session { file, meta }| (file.path.clone(), (file.len, file.modified, meta.clone())))
        .collect();
    *cache.lock().unwrap_or_else(PoisonError::into_inner) = next;
    Ok(sessions)
}

/// The last part of a path that was written on any system.
fn folder_name(folder: &str) -> &str {
    folder
        .rsplit(['\\', '/'])
        .find(|part| !part.is_empty())
        .unwrap_or(folder)
}

fn to_planet(session: &Session, now: SystemTime) -> Option<(PlanetSpec, Target)> {
    let folder = session.meta.folder()?;
    let id = session.file.id.as_str();
    let project = match folder_name(folder) {
        "" => session.file.project.as_str(),
        name => name,
    };
    let fallback = format!("{project} {}", &id[..SHORT_ID]);
    let title = label(session.meta.title().unwrap_or(&fallback))?;
    let age = now
        .duration_since(session.file.modified)
        .unwrap_or_default();
    let is_active = age < ACTIVE_FOR;
    let spec = PlanetSpec {
        orbit: if is_active { "now" } else { "projects" }.to_owned(),
        urgency: if is_active {
            Urgency::Now
        } else {
            Urgency::None
        },
        subtitle: label(project),
        ..planet(ID, id, title, "terminal", "resume")
    };
    let target = Target {
        folder: PathBuf::from(folder),
        session: session.file.id.clone(),
    };
    Some((spec, target))
}

#[async_trait]
impl Provider for ClaudeSessionsProvider {
    fn manifest(&self) -> ProviderManifest {
        ProviderManifest {
            id: ProviderId::from(ID),
            name: "Claude Code sessions".to_owned(),
            category: "projects".to_owned(),
            permissions: permissions(&self.root),
            refresh: RefreshPolicy::Interval {
                seconds: REFRESH_SECONDS,
            },
            timeouts: Timeouts::default(),
        }
    }

    async fn list(&self, ctx: &Ctx) -> Result<Vec<PlanetSpec>, ProviderError> {
        let (root, cache) = (self.root.clone(), Arc::clone(&self.cache));
        let sessions = ctx.blocking(move |ctx| scan(ctx, &root, &cache)).await?;
        let now = SystemTime::now();
        let listed: Vec<(PlanetSpec, Target)> = sessions
            .iter()
            .filter_map(|session| to_planet(session, now))
            .collect();
        self.known.replace(
            listed
                .iter()
                .map(|(spec, target)| (spec.id.clone(), target.clone())),
        );
        Ok(listed.into_iter().map(|(spec, _)| spec).collect())
    }

    async fn actions(&self, _planet: &PlanetId) -> Vec<ActionSpec> {
        vec![
            action("resume", "Resume session", Capability::ClaudeResume),
            action("open", "Open folder", Capability::OpenFolder),
            action("terminal", "Open terminal here", Capability::Terminal),
        ]
    }

    async fn perform(
        &self,
        ctx: &Ctx,
        planet: &PlanetId,
        action: &ActionId,
        _args: Value,
    ) -> Result<ActionOutcome, ProviderError> {
        let Target { folder, session } = self.known.get(planet)?;
        match action.as_str() {
            "resume" => {
                ctx.blocking(move |ctx| ctx.resume_claude(&folder, &session))
                    .await?
            }
            "open" => ctx.blocking(move |ctx| ctx.open_folder(&folder)).await?,
            "terminal" => ctx.blocking(move |ctx| ctx.open_terminal(&folder)).await?,
            _ => return Err(unknown_action()),
        }
        Ok(ActionOutcome::default())
    }

    fn status(&self) -> ProviderStatus {
        ProviderStatus::Ready
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;
    use tauri::async_runtime::block_on;

    pub const SENTINEL: &str = "SENTINEL-MESSAGE-TEXT";
    pub const SESSION: &str = "11111111-2222-3333-4444-555555555555";

    /// A synthetic session file with message text in every place where real files hold content.
    pub fn write_session(root: &Path, project: &str, id: &str, extra: &[String]) -> PathBuf {
        let folder = root.join(project);
        fs::create_dir_all(&folder).unwrap();
        let mut lines = vec![
            format!(r#"{{"type":"session-owner","accountUuid":"{SENTINEL}"}}"#),
            format!(r#"{{"type":"last-prompt","lastPrompt":"{SENTINEL}"}}"#),
            format!(
                r#"{{"type":"user","cwd":"C:\\work\\demo","message":{{"content":"{SENTINEL}"}},"toolUseResult":"{SENTINEL}"}}"#
            ),
            format!(r#"{{"type":"assistant","message":{{"content":[{{"text":"{SENTINEL}"}}]}}}}"#),
        ];
        lines.extend_from_slice(extra);
        let path = folder.join(format!("{id}.jsonl"));
        fs::write(&path, lines.join("\n")).unwrap();
        path
    }

    fn list(root: &Path) -> Vec<PlanetSpec> {
        let provider = ClaudeSessionsProvider::new(root.to_owned());
        let ctx = Ctx::new(permissions(root), Arc::default()).unwrap();
        block_on(provider.list(&ctx)).unwrap()
    }

    #[test]
    fn a_session_shows_metadata_and_never_message_text() {
        let dir = tempfile::tempdir().unwrap();
        write_session(dir.path(), "c--work-demo", SESSION, &[]);
        fs::write(dir.path().join("c--work-demo/notes.jsonl"), SENTINEL).unwrap();

        let planets = list(dir.path());

        assert_eq!(planets.len(), 1);
        assert_eq!(planets[0].title, "demo 11111111");
        assert_eq!(planets[0].subtitle.as_deref(), Some("demo"));
        assert_eq!(planets[0].urgency, Urgency::Now);
        assert_eq!(planets[0].orbit, "now");
        assert!(!format!("{planets:?}").contains(SENTINEL));
    }

    #[test]
    fn titles_come_from_title_entries_at_the_end_of_a_long_file() {
        let dir = tempfile::tempdir().unwrap();
        let filler = format!(
            r#"{{"type":"attachment","attachment":"{}"}}"#,
            SENTINEL.repeat(20_000)
        );
        let titles = [
            filler,
            r#"{"type":"ai-title","aiTitle":"Old title"}"#.to_owned(),
            r#"{"type":"ai-title","aiTitle":"New title"}"#.to_owned(),
            r#"{"type":"relocated","relocatedCwd":"C:\\work\\moved"}"#.to_owned(),
        ];
        write_session(dir.path(), "p", SESSION, &titles);

        let planets = list(dir.path());

        assert_eq!(planets[0].title, "New title");
        assert_eq!(planets[0].subtitle.as_deref(), Some("moved"));
    }

    #[test]
    fn an_old_session_is_not_urgent() {
        let dir = tempfile::tempdir().unwrap();
        write_session(dir.path(), "p", SESSION, &[]);
        let ctx = Ctx::new(permissions(dir.path()), Arc::default()).unwrap();
        let sessions = scan(&ctx, dir.path(), &Mutex::default()).unwrap();
        let later = SystemTime::now() + ACTIVE_FOR * 2;
        let (spec, _) = to_planet(&sessions[0], later).unwrap();
        assert_eq!(
            (spec.urgency, spec.orbit.as_str()),
            (Urgency::None, "projects")
        );
    }

    #[test]
    fn a_missing_projects_folder_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("none");
        let ctx = Ctx::new(permissions(&root), Arc::default()).unwrap();
        assert!(scan(&ctx, &root, &Mutex::default()).is_err());
    }
}
