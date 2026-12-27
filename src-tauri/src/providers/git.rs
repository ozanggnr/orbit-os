//! Git repositories below the folders that the owner chose.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use async_trait::async_trait;
use serde_json::Value;

use super::support::{action, label, planet, unknown_action, Known};
use super::{
    ActionId, ActionOutcome, ActionSpec, Badge, Capability, Ctx, DegradedReason, FsAccess,
    FsPermission, Permissions, PlanetId, PlanetSpec, Provider, ProviderError, ProviderId,
    ProviderManifest, ProviderStatus, RefreshPolicy, Timeouts,
};
use crate::icons::stable_hash;

const ID: &str = "git";
const REFRESH_SECONDS: u32 = 30;
/// Levels below a root that are searched.
const MAX_DEPTH: usize = 3;
const MAX_REPOS: usize = 200;
const MAX_FOLDERS_VISITED: usize = 5_000;
/// Only the most recently used repositories are asked whether they have changes.
const DIRTY_CHECKS: usize = 8;
const STATUS_LIMIT: Duration = Duration::from_secs(5);
/// All status checks of one refresh together.
const STATUS_BUDGET: Duration = Duration::from_secs(8);
const MAX_GIT_FILE: u64 = 64 * 1024;
const SKIPPED: [&str; 7] = [
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "venv",
    "__pycache__",
];
/// Settings of a repository with which `git status` could run a program or read other files.
/// The walk and the status checks together stay under the list time limit.
const WALK_BUDGET: Duration = Duration::from_secs(5);
/// Matched anywhere in the file, so no spelling of a section header gets past.
/// This is a denylist (ADR-0015): a new git setting that runs commands needs a new entry and test.
const RISKY_CONFIG: [&str; 14] = [
    "filter",
    "include",
    "fsmonitor",
    "extensions",
    "partialclone",
    "promisor",
    "sshcommand",
    "uploadpack",
    "receivepack",
    "gitproxy",
    "hookspath",
    "pager",
    "external",
    "alias",
];
/// `status` runs no hook, pager, external diff, or file system monitor, and ignores submodules.
const STATUS_ARGS: [&str; 13] = [
    "--no-pager",
    "-c",
    "core.fsmonitor=false",
    "-c",
    if cfg!(windows) {
        "core.hooksPath=NUL"
    } else {
        "core.hooksPath=/dev/null"
    },
    "-c",
    "core.pager=cat",
    "-c",
    "diff.external=",
    "status",
    "--porcelain=v1",
    "-z",
    "--ignore-submodules=all",
];

pub fn permissions(roots: &[PathBuf], git: Option<&Path>) -> Permissions {
    Permissions {
        capabilities: vec![Capability::OpenFolder, Capability::Terminal],
        fs: roots
            .iter()
            .map(|root| FsPermission {
                root: root.clone(),
                access: FsAccess::Read,
            })
            .collect(),
        programs: git.map(Path::to_owned).into_iter().collect(),
        ..Permissions::default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Repo {
    path: PathBuf,
    branch: String,
    used: Option<SystemTime>,
}

pub struct GitProvider {
    roots: Vec<PathBuf>,
    /// `None` when git is not installed: repositories are listed without their state.
    git: Option<PathBuf>,
    known: Known<PathBuf>,
    is_missing_git: AtomicBool,
}

impl GitProvider {
    pub fn new(roots: Vec<PathBuf>, git: Option<PathBuf>) -> Self {
        Self {
            roots,
            git,
            known: Known::default(),
            is_missing_git: AtomicBool::new(false),
        }
    }
}

/// Folders that contain `.git`, without looking inside them.
fn find(ctx: &Ctx, roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut queue: Vec<(PathBuf, usize)> = roots.iter().map(|root| (root.clone(), 0)).collect();
    let mut repos = Vec::new();
    let mut next = 0;
    let started = Instant::now();
    while next < queue.len()
        && repos.len() < MAX_REPOS
        && next < MAX_FOLDERS_VISITED
        && started.elapsed() < WALK_BUDGET
    {
        let (folder, depth) = queue[next].clone();
        next += 1;
        // A folder that cannot be read is skipped.
        let Ok(items) = ctx.read_dir(&folder) else {
            continue;
        };
        let is_repo = items.iter().any(|item| item.name == ".git");
        if is_repo {
            repos.push(folder);
        }
        // A configured root is looked into even when it is a repository itself.
        if (!is_repo || depth == 0) && depth < MAX_DEPTH {
            let children = items.into_iter().filter(|item| {
                item.info.is_dir
                    && !item.is_link
                    && !item.name.starts_with('.')
                    && !SKIPPED.contains(&item.name.to_lowercase().as_str())
            });
            queue.extend(children.map(|item| (item.path, depth + 1)));
        }
    }
    repos.sort();
    repos.dedup();
    repos
}

/// The git folder of a repository: `.git` itself, or what a `.git` file points to.
fn git_folder(ctx: &Ctx, repo: &Path) -> Option<PathBuf> {
    let dot_git = repo.join(".git");
    if ctx.metadata(&dot_git).ok()?.is_dir {
        return Some(dot_git);
    }
    let text = read_text(ctx, &dot_git)?;
    let target = text.strip_prefix("gitdir:")?.trim();
    Some(repo.join(target))
}

fn read_text(ctx: &Ctx, path: &Path) -> Option<String> {
    let bytes = ctx.read_file(path, MAX_GIT_FILE).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The branch name, or the short commit id when no branch is checked out.
fn branch_of(head: &str) -> String {
    let head = head.trim();
    match head.strip_prefix("ref: refs/heads/") {
        Some(branch) => branch.to_owned(),
        None => head.chars().take(7).collect(),
    }
}

fn read_repo(ctx: &Ctx, path: PathBuf) -> Repo {
    let folder = git_folder(ctx, &path);
    let branch = folder
        .as_ref()
        .and_then(|folder| read_text(ctx, &folder.join("HEAD")))
        .map(|head| branch_of(&head))
        .unwrap_or_default();
    let used = folder.and_then(|folder| {
        ["index", "HEAD"]
            .iter()
            .filter_map(|name| ctx.metadata(&folder.join(name)).ok()?.modified)
            .max()
    });
    Repo { path, branch, used }
}

fn is_safe_for_status(ctx: &Ctx, repo: &Path) -> bool {
    // Only a plain, complete `.git` folder: its settings are the ones git will read. Git skips an
    // incomplete one and searches on, and `commondir` sends it to another folder.
    let folder = repo.join(".git");
    let is_folder = |name: &str| {
        ctx.metadata(&folder.join(name))
            .is_ok_and(|info| info.is_dir)
    };
    if !is_folder("objects")
        || !is_folder("refs")
        || ctx.metadata(&folder.join("commondir")).is_ok()
    {
        return false;
    }
    if ctx.metadata(&folder.join("HEAD")).is_err() {
        return false;
    }
    read_text(ctx, &folder.join("config")).is_some_and(|config| {
        let config = config.to_lowercase();
        !RISKY_CONFIG.iter().any(|risky| config.contains(risky))
    })
}

/// `None` when unknown: no git, a risky repository, a failure or a time limit.
fn is_dirty(ctx: &Ctx, git: &Path, repo: &Path, limit: Duration) -> Option<bool> {
    if !is_safe_for_status(ctx, repo) {
        return None;
    }
    // Git is told where everything is, so it discovers nothing, and it may not fetch.
    let folder = repo.join(".git");
    let folder = folder.to_str()?;
    let env = [
        ("GIT_DIR", folder),
        ("GIT_COMMON_DIR", folder),
        ("GIT_WORK_TREE", repo.to_str()?),
        ("GIT_NO_LAZY_FETCH", "1"),
        ("GIT_ALLOW_PROTOCOL", "none"),
        ("GIT_OPTIONAL_LOCKS", "0"),
        ("GIT_TERMINAL_PROMPT", "0"),
    ];
    let output = ctx.run(git, &STATUS_ARGS, repo, &env, limit).ok()?;
    output.is_success.then_some(!output.stdout.is_empty())
}

fn scan(ctx: &Ctx, roots: &[PathBuf], git: Option<&Path>) -> Vec<(Repo, Option<bool>)> {
    let mut repos: Vec<Repo> = find(ctx, roots)
        .into_iter()
        .map(|path| read_repo(ctx, path))
        .collect();
    repos.sort_by(|a, b| b.used.cmp(&a.used).then_with(|| a.path.cmp(&b.path)));
    let started = Instant::now();
    repos
        .into_iter()
        .enumerate()
        .map(|(index, repo)| {
            let left = STATUS_BUDGET.saturating_sub(started.elapsed());
            let git = git.filter(|_| index < DIRTY_CHECKS && !left.is_zero());
            let dirty = git.and_then(|git| is_dirty(ctx, git, &repo.path, left.min(STATUS_LIMIT)));
            (repo, dirty)
        })
        .collect()
}

fn to_planet(repo: &Repo, dirty: Option<bool>) -> Option<PlanetSpec> {
    let title = label(&repo.path.file_name()?.to_string_lossy())?;
    let external = stable_hash(&repo.path.to_string_lossy());
    let is_dirty = dirty == Some(true);
    let changes = if is_dirty { " Â· changes" } else { "" };
    Some(PlanetSpec {
        orbit: "projects".to_owned(),
        subtitle: label(&format!("{}{changes}", repo.branch)),
        badge: is_dirty.then(|| Badge::Text("â€¢".to_owned())),
        ..planet(ID, &external, title, "git-branch", "open")
    })
}

#[async_trait]
impl Provider for GitProvider {
    fn manifest(&self) -> ProviderManifest {
        ProviderManifest {
            id: ProviderId::from(ID),
            name: "Git repositories".to_owned(),
            category: "projects".to_owned(),
            permissions: permissions(&self.roots, self.git.as_deref()),
            refresh: RefreshPolicy::Interval {
                seconds: REFRESH_SECONDS,
            },
            timeouts: Timeouts {
                list: Duration::from_secs(15),
                ..Timeouts::default()
            },
        }
    }

    async fn list(&self, ctx: &Ctx) -> Result<Vec<PlanetSpec>, ProviderError> {
        let (roots, git) = (self.roots.clone(), self.git.clone());
        let repos = ctx
            .blocking(move |ctx| Ok(scan(ctx, &roots, git.as_deref())))
            .await?;
        self.is_missing_git
            .store(self.git.is_none() && !repos.is_empty(), Ordering::Release);
        let listed: Vec<(PlanetSpec, PathBuf)> = repos
            .into_iter()
            .filter_map(|(repo, dirty)| to_planet(&repo, dirty).map(|spec| (spec, repo.path)))
            .collect();
        self.known.replace(
            listed
                .iter()
                .map(|(spec, path)| (spec.id.clone(), path.clone())),
        );
        Ok(listed.into_iter().map(|(spec, _)| spec).collect())
    }

    async fn actions(&self, _planet: &PlanetId) -> Vec<ActionSpec> {
        vec![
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
        let repo = self.known.get(planet)?;
        match action.as_str() {
            "open" => ctx.blocking(move |ctx| ctx.open_folder(&repo)).await?,
            "terminal" => ctx.blocking(move |ctx| ctx.open_terminal(&repo)).await?,
            _ => return Err(unknown_action()),
        }
        Ok(ActionOutcome::default())
    }

    fn status(&self) -> ProviderStatus {
        if self.is_missing_git.load(Ordering::Acquire) {
            ProviderStatus::Degraded(DegradedReason::Unavailable)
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

    fn ctx(root: &Path, git: Option<&Path>) -> Ctx {
        Ctx::new(permissions(&[root.to_owned()], git), Arc::default()).unwrap()
    }

    /// A folder that looks like a repository. No git is needed to read it.
    fn repo(root: &Path, name: &str, head: &str, config: &str) -> PathBuf {
        let path = root.join(name);
        for part in ["objects", "refs"] {
            fs::create_dir_all(path.join(".git").join(part)).unwrap();
        }
        fs::write(path.join(".git/HEAD"), head).unwrap();
        fs::write(path.join(".git/config"), config).unwrap();
        path
    }

    #[test]
    fn repositories_are_found_to_a_limited_depth_and_not_in_dependencies() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let names = [
            "a",
            "group/b",
            "node_modules/c",
            ".hidden/d",
            "a/nested",
            "1/2/3/4/e",
        ];
        for name in names {
            repo(root, name, "ref: refs/heads/main\n", "");
        }
        let ctx = ctx(root, None);
        let found = find(&ctx, &[root.to_owned()]);
        assert_eq!(found, [root.join("a"), root.join("group").join("b")]);
    }

    #[test]
    fn a_root_that_is_a_repository_does_not_hide_the_ones_inside_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        repo(root, ".", "x", "");
        repo(root, "a", "x", "");
        let found = find(&ctx(root, None), &[root.to_owned()]);
        assert_eq!(found, [root.to_owned(), root.join("a")]);
    }

    #[test]
    fn the_branch_comes_from_head() {
        assert_eq!(branch_of("ref: refs/heads/feat/x\n"), "feat/x");
        assert_eq!(branch_of("0123456789abcdef\n"), "0123456");
        let dir = tempfile::tempdir().unwrap();
        let path = repo(dir.path(), "a", "ref: refs/heads/v2\n", "");
        let worktree = dir.path().join("w");
        fs::create_dir(&worktree).unwrap();
        fs::write(worktree.join(".git"), "gitdir: ../a/.git\n").unwrap();
        let ctx = ctx(dir.path(), None);
        assert_eq!(read_repo(&ctx, path).branch, "v2");
        assert!(!is_safe_for_status(&ctx, &worktree));
    }

    #[test]
    fn a_repository_that_could_run_a_program_is_not_asked_for_its_status() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx(dir.path(), None);
        let plain = repo(dir.path(), "plain", "x", "[core]\n\tbare = false\n");
        assert!(is_safe_for_status(&ctx, &plain));
        for (index, config) in [
            "[filter \"x\"]\n clean = calc",
            "[core]\n fsmonitor = calc",
            "[include]\n path = ../evil",
            "[includeIf \"gitdir:x\"]\n path = y",
            "[extensions]\n worktreeConfig = true",
            "[extensions]\n partialClone = o",
            "[remote \"o\"]\n promisor = true",
            "[remote \"o\"]\n uploadpack = calc",
            "[core]\n sshCommand = calc",
        ]
        .iter()
        .enumerate()
        {
            let risky = repo(dir.path(), &format!("r{index}"), "x", config);
            assert!(!is_safe_for_status(&ctx, &risky), "{config}");
        }
    }

    /// Git would read the settings of another folder, which nobody has looked at.
    #[test]
    fn a_git_folder_that_points_elsewhere_or_is_incomplete_is_not_asked() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx(dir.path(), None);
        let shared = repo(dir.path(), "shared", "x", "");
        fs::write(shared.join(".git/commondir"), "../x").unwrap();
        assert!(!is_safe_for_status(&ctx, &shared));
        for missing in ["HEAD", "objects", "refs"] {
            let broken = repo(dir.path(), missing, "x", "");
            let part = broken.join(".git").join(missing);
            if part.is_dir() {
                fs::remove_dir(part).unwrap();
            } else {
                fs::remove_file(part).unwrap();
            }
            assert!(!is_safe_for_status(&ctx, &broken), "{missing}");
        }
    }

    #[test]
    fn a_dirty_repository_gets_a_badge() {
        let repo = Repo {
            path: PathBuf::from("/x/app"),
            branch: "main".to_owned(),
            used: None,
        };
        let spec = to_planet(&repo, Some(true)).unwrap();
        assert_eq!(spec.subtitle.as_deref(), Some("main Â· changes"));
        assert!(spec.badge.is_some());
        assert!(to_planet(&repo, None).unwrap().badge.is_none());
    }

    /// Runs the real git. Run with `cargo test -- --ignored`.
    #[test]
    #[ignore = "needs git on this machine"]
    fn real_git_reports_changes() {
        let git = crate::platform::find_git().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r");
        fs::create_dir(&path).unwrap();
        let made = std::process::Command::new(&git)
            .arg("init")
            .arg(&path)
            .output()
            .unwrap();
        assert!(made.status.success());
        let ctx = ctx(dir.path(), Some(&git));
        assert_eq!(is_dirty(&ctx, &git, &path, STATUS_LIMIT), Some(false));
        fs::write(path.join("new"), "x").unwrap();
        assert_eq!(is_dirty(&ctx, &git, &path, STATUS_LIMIT), Some(true));
    }

    /// Hostile-repo fixture: local config sets every command-running setting to write a marker
    /// file. Listing and dirty-state checks must never execute any of them.
    #[test]
    fn hostile_repo_fixture_never_executes_configured_commands() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("pwned.marker");
        let cmd = if cfg!(windows) {
            format!("cmd /c echo pwned > \"{}\"", marker.display())
        } else {
            format!("sh -c 'echo pwned > \"{}\"'", marker.display())
        };
        let cases = [
            ("fsmonitor", format!("[core]\n\tfsmonitor = {cmd}\n")),
            ("ssh", format!("[core]\n\tsshCommand = {cmd}\n")),
            ("hooks", format!("[core]\n\thooksPath = {}\n", dir.path().display())),
            ("pager", format!("[core]\n\tpager = {cmd}\n")),
            ("diffext", format!("[diff]\n\texternal = {cmd}\n")),
            (
                "filter",
                format!("[filter \"evil\"]\n\tclean = {cmd}\n\tsmudge = {cmd}\n"),
            ),
            ("alias", format!("[alias]\n\tstatus = !{cmd}\n")),
            (
                "combined",
                format!(
                    "[core]\n\tfsmonitor = {cmd}\n\tsshCommand = {cmd}\n\thooksPath = {}\n\tpager = {cmd}\n\
                     [diff]\n\texternal = {cmd}\n\
                     [filter \"evil\"]\n\tclean = {cmd}\n\tsmudge = {cmd}\n\
                     [alias]\n\tstatus = !{cmd}\n",
                    dir.path().display()
                ),
            ),
        ];

        let git = crate::platform::find_git();
        let ctx = ctx(dir.path(), git.as_deref());
        for (name, config) in &cases {
            let path = repo(dir.path(), name, "ref: refs/heads/main\n", config);
            fs::write(path.join("tracked.txt"), "dirty").unwrap();
            assert!(!is_safe_for_status(&ctx, &path), "must refuse {name}");
            if let Some(git_bin) = git.as_deref() {
                assert_eq!(is_dirty(&ctx, git_bin, &path, STATUS_LIMIT), None);
            }
        }
        let scanned = scan(&ctx, &[dir.path().to_path_buf()], git.as_deref());
        assert_eq!(scanned.len(), cases.len());
        assert!(scanned.iter().all(|(_, dirty)| dirty.is_none()));
        assert!(!marker.exists(), "hostile git config command was executed");
    }
}
