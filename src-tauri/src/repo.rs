use crate::{
    app::{emit_closed, emit_files_changed, emit_head_changed, emit_status_changed},
    error::{Error, Result},
    fs,
    git::{self, detect::MINIMUM_GIT_VERSION},
    lock::lock_recovering,
    status::{self, Status},
    watch, worktree,
};
use serde::Serialize;
use std::{
    collections::{BTreeSet, HashMap},
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::Mutex;

pub type Repository = Arc<Repo>;
#[derive(Default)]
pub struct Registry {
    pub repos: Mutex<HashMap<String, Repository>>,
}
pub struct Repo {
    pub root: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    pub project: PathBuf,
    status: Mutex<Arc<Status>>,
    pub stale: Arc<AtomicBool>,
    folded_untracked: std::sync::Mutex<Option<BTreeSet<String>>>,
    pub history_stale: Arc<AtomicBool>,
    pub writes: Mutex<()>,
    pub histories: Mutex<HashMap<String, crate::history::Session>>,
    pub watchers: std::sync::Mutex<Vec<crate::watch::Watcher>>,
    pub directory_reads: AtomicUsize,
    pub untracked_lines: std::sync::Mutex<HashMap<String, crate::lines::CachedCount>>,
    pub file_index: crate::search::index::FileIndex,
}
pub struct Reread {
    pub status: Arc<Status>,
    pub changed: bool,
    pub moved: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub id: String,
    pub name: String,
    pub root: String,
    pub project: String,
    pub status: Status,
}
impl Registry {
    pub async fn open(&self, path: &str) -> Result<Info> {
        let supported = git::detect::environment().await.supported;
        if !supported {
            return Err(Error::new(
                "missing_git",
                format!("Git {MINIMUM_GIT_VERSION} or newer is required"),
            ));
        }
        let output = git::run(
            Path::new(path),
            &[
                "rev-parse",
                "--path-format=absolute",
                "--show-toplevel",
                "--git-dir",
                "--git-common-dir",
            ],
            None,
        )
        .await?
        .accept(&[git::EXIT_SUCCESS])
        .map_err(|error| Error::new("invalid_repository", error.message))?;
        let text = output.text();
        let mut lines = text.lines().map(str::trim);
        let root = std::fs::canonicalize(lines.next().unwrap_or_default())?;
        let id = root.to_string_lossy().into_owned();
        let existing = self.repos.lock().await.get(&id).cloned();
        if let Some(repo) = existing {
            return Ok(repo.info().await);
        }
        let git_dir = worktree::canonical(lines.next().unwrap_or_default());
        let common_dir = worktree::canonical(lines.next().unwrap_or_default());
        let project = worktree::list(&root)
            .await?
            .into_iter()
            .next()
            .map(|main| PathBuf::from(main.id))
            .unwrap_or_default();
        let repo = Arc::new(Repo::at(Location {
            root,
            git_dir,
            common_dir,
            project,
        }));
        repo.refresh().await?;
        let winner = self.repos.lock().await.entry(id).or_insert(repo).clone();
        Ok(winner.info().await)
    }
    pub async fn get(&self, id: &str) -> Result<Repository> {
        self.repos
            .lock()
            .await
            .get(id)
            .cloned()
            .ok_or_else(|| Error::new("invalid_repository", "Repository is not open"))
    }
}
fn last_fetch(common_dir: &Path) -> Option<String> {
    let linked = std::fs::read_dir(common_dir.join("worktrees"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path());
    std::iter::once(common_dir.to_path_buf())
        .chain(linked)
        .filter_map(|dir| {
            std::fs::metadata(dir.join("FETCH_HEAD"))
                .ok()?
                .modified()
                .ok()
        })
        .max()
        .map(|time| chrono::DateTime::<chrono::Utc>::from(time).to_rfc3339())
}
pub const UNTRACKED_FILE_LIMIT: usize = 5_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UntrackedListing {
    Files,
    Folders,
}
impl UntrackedListing {
    fn argument(self) -> &'static str {
        match self {
            Self::Files => "--untracked-files=all",
            Self::Folders => "--untracked-files=normal",
        }
    }
}
pub struct Location {
    pub root: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    pub project: PathBuf,
}
impl Location {
    pub fn standalone(root: PathBuf) -> Self {
        Self {
            git_dir: root.join(git::DOT_GIT),
            common_dir: root.join(git::DOT_GIT),
            project: root.clone(),
            root,
        }
    }
}
impl Repo {
    pub fn new(root: PathBuf) -> Self {
        Self::at(Location::standalone(root))
    }
    pub fn at(location: Location) -> Self {
        let Location {
            root,
            git_dir,
            common_dir,
            project,
        } = location;
        Self {
            root,
            git_dir,
            common_dir,
            project,
            status: Mutex::new(Arc::default()),
            stale: Arc::new(AtomicBool::new(true)),
            folded_untracked: std::sync::Mutex::new(None),
            history_stale: Arc::new(AtomicBool::new(false)),
            writes: Mutex::new(()),
            histories: Mutex::new(HashMap::new()),
            watchers: std::sync::Mutex::new(Vec::new()),
            directory_reads: AtomicUsize::new(0),
            untracked_lines: std::sync::Mutex::new(HashMap::new()),
            file_index: crate::search::index::FileIndex::default(),
        }
    }
    pub async fn info(&self) -> Info {
        Info {
            id: self.root.to_string_lossy().into_owned(),
            name: fs::file_name_of(&self.root),
            root: self.root.to_string_lossy().into_owned(),
            project: self.project.to_string_lossy().into_owned(),
            status: Status::clone(&*self.status.lock().await),
        }
    }
    async fn read_status(&self, listing: UntrackedListing) -> Result<Status> {
        let output = git::run(
            &self.root,
            &["status", "--porcelain=v2", "-z", "-b", listing.argument()],
            None,
        )
        .await?
        .accept(&[git::EXIT_SUCCESS])?;
        status::parse(&output.bytes)
    }
    fn remember_folded(&self, folders: Option<BTreeSet<String>>) {
        *lock_recovering(&self.folded_untracked) = folders;
    }
    fn is_folded(&self) -> bool {
        lock_recovering(&self.folded_untracked).is_some()
    }
    async fn read_every_untracked_file(&self) -> Result<Status> {
        let listed = self.read_status(UntrackedListing::Files).await?;
        let within_limit = listed.untracked_count() <= UNTRACKED_FILE_LIMIT;
        if within_limit {
            self.remember_folded(None);
            return Ok(listed);
        }
        let folded = self.read_status(UntrackedListing::Folders).await?;
        self.remember_folded(Some(folded.untracked_folders()));
        Ok(folded)
    }
    async fn read_folded(&self, folded: BTreeSet<String>) -> Result<Status> {
        let listed = self.read_status(UntrackedListing::Folders).await?;
        let current = listed.untracked_folders();
        if current.is_empty() {
            self.remember_folded(None);
            return Ok(listed);
        }
        let folded_folders_remain = folded.is_subset(&current);
        if folded_folders_remain {
            return Ok(listed);
        }
        self.read_every_untracked_file().await
    }
    async fn read_listed(&self) -> Result<Status> {
        let folded = lock_recovering(&self.folded_untracked).clone();
        let Some(folded) = folded else {
            return self.read_every_untracked_file().await;
        };
        self.read_folded(folded).await
    }
    async fn read(&self, status: &mut Arc<Status>) -> Result<Reread> {
        self.stale.store(false, Ordering::SeqCst);
        let parsed = self
            .read_listed()
            .await
            .inspect_err(|_| self.stale.store(true, Ordering::SeqCst))?;
        let next = Status {
            fetched: last_fetch(&self.common_dir),
            untracked_folded: self.is_folded(),
            ..parsed
        };
        let previous = std::mem::replace(status, Arc::new(next));
        let moved = (&previous.oid, &previous.branch) != (&status.oid, &status.branch);
        if moved {
            self.history_stale.store(true, Ordering::SeqCst);
        }
        if status.conflicted {
            let merging = self.merging_name().await?;
            Arc::make_mut(status).merging = merging;
        }
        Ok(Reread {
            changed: previous != *status,
            moved,
            status: status.clone(),
        })
    }
    async fn merging_name(&self) -> Result<Option<String>> {
        let named = git::run(
            &self.root,
            &["name-rev", "--name-only", "--always", "MERGE_HEAD"],
            None,
        )
        .await?
        .accept(&[git::EXIT_SUCCESS, git::EXIT_FATAL])?;
        let name = named.text().trim().to_owned();
        let has_name = named.succeeded() && !name.is_empty();
        if !has_name {
            return Ok(None);
        }
        Ok(Some(
            name.strip_prefix(REMOTES_PREFIX)
                .unwrap_or(name.as_str())
                .to_owned(),
        ))
    }
    pub async fn reread(&self) -> Result<Reread> {
        let mut status = self.status.lock().await;
        self.read(&mut status).await
    }
    pub async fn refresh(&self) -> Result<Arc<Status>> {
        Ok(self.reread().await?.status)
    }
    pub async fn snapshot(&self) -> Result<Arc<Status>> {
        let mut status = self.status.lock().await;
        if self.stale.load(Ordering::SeqCst) {
            return Ok(self.read(&mut status).await?.status);
        }
        Ok(status.clone())
    }
    pub async fn writable(&self) -> Result<Arc<Status>> {
        let status = self.refresh().await?;
        if status.conflicted {
            return Err(Error::refused(
                "Resolve existing conflicts in a terminal before changing this repository",
            ));
        }
        Ok(status)
    }
    pub fn path(&self, relative: &str) -> Result<PathBuf> {
        let full = self.root.join(inside(relative)?);
        let ancestor = existing_ancestor(&full)?;
        contained(&self.root, &std::fs::canonicalize(ancestor)?)?;
        Ok(full)
    }
    pub fn paths(&self) -> Paths<'_> {
        Paths {
            repo: self,
            directories: HashMap::new(),
        }
    }
}
const REMOTES_PREFIX: &str = "remotes/";
fn existing_ancestor(path: &Path) -> Result<&Path> {
    let mut ancestor = path;
    while !ancestor.exists() {
        ancestor = ancestor
            .parent()
            .ok_or_else(|| Error::refused("Invalid path"))?;
    }
    Ok(ancestor)
}
fn leaves_tree(component: Component<'_>) -> bool {
    !matches!(component, Component::Normal(_) | Component::CurDir)
}
fn names_git_directory(component: Component<'_>) -> bool {
    component
        .as_os_str()
        .to_string_lossy()
        .eq_ignore_ascii_case(git::DOT_GIT)
}
fn escapes_working_tree(path: &Path) -> bool {
    let leaves = path.components().any(leaves_tree);
    let enters_git = path.components().any(names_git_directory);
    path.is_absolute() || leaves || enters_git
}
fn inside(relative: &str) -> Result<&Path> {
    let path = Path::new(relative);
    if escapes_working_tree(path) {
        return Err(Error::refused("Path must stay within the working tree"));
    }
    Ok(path)
}
fn contained(root: &Path, resolved: &Path) -> Result<()> {
    if !resolved.starts_with(root) {
        return Err(Error::refused("Symlink points outside the repository"));
    }
    Ok(())
}
pub struct Paths<'a> {
    repo: &'a Repo,
    directories: HashMap<PathBuf, PathBuf>,
}
impl Paths<'_> {
    fn directory(&mut self, path: &Path) -> Result<PathBuf> {
        if let Some(resolved) = self.directories.get(path) {
            return Ok(resolved.clone());
        }
        let resolved = std::fs::canonicalize(path)?;
        self.directories
            .insert(path.to_path_buf(), resolved.clone());
        Ok(resolved)
    }
    pub fn resolve(&mut self, relative: &str) -> Result<PathBuf> {
        let full = self.repo.root.join(inside(relative)?);
        let linked = std::fs::symlink_metadata(&full)
            .is_ok_and(|metadata| metadata.file_type().is_symlink());
        let (Some(parent), Some(name)) = (full.parent(), full.file_name()) else {
            return self.repo.path(relative);
        };
        if linked {
            return self.repo.path(relative);
        }
        if full.exists() {
            contained(&self.repo.root, &self.directory(parent)?.join(name))?;
            return Ok(full);
        }
        let ancestor = existing_ancestor(parent)?;
        contained(&self.repo.root, &self.directory(ancestor)?)?;
        Ok(full)
    }
}
fn announce_change<R: Runtime>(app: &AppHandle<R>, id: &str, change: watch::Change) {
    if change == watch::Change::Files {
        let _ = emit_files_changed(app, id);
        return;
    }
    let _ = emit_status_changed(app, id);
    if change == watch::Change::Head {
        let _ = emit_head_changed(app, id);
    }
}
pub async fn open_watched<R: Runtime>(app: &AppHandle<R>, path: &str) -> Result<Info> {
    let registry = app.state::<Registry>();
    let info = registry.open(path).await?;
    let repo = registry.get(&info.id).await?;
    let emitter = app.clone();
    let id = info.id.clone();
    watch::start(&repo, move |change| announce_change(&emitter, &id, change))?;
    emit_head_changed(app, &info.id)?;
    Ok(info)
}
pub async fn refresh_announced<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<()> {
    let repo = app.state::<Registry>().get(id).await?;
    let _write = repo.writes.lock().await;
    repo.file_index.mark_stale_all();
    let reread = repo.reread().await;
    emit_status_changed(app, id)?;
    let moved = reread.as_ref().is_ok_and(|reread| reread.moved);
    if moved {
        emit_head_changed(app, id)?;
    }
    reread?;
    Ok(())
}
pub async fn close_announced<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<()> {
    app.state::<Registry>().repos.lock().await.remove(id);
    emit_closed(app, id)
}
