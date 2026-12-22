use super::rules::ListingRules;
use super::signature::{SignedText, signature_of};
use super::ticket::{Generations, Ticket};
use super::walk::Listing;
use crate::{
    error::Result,
    git,
    lock::lock_recovering,
    repo::{Repo, Repository},
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::OnceCell;

#[derive(Debug)]
pub struct IndexedPath {
    pub path: String,
    pub name_start: usize,
    path_signature: u32,
    name_signature: u32,
}

impl IndexedPath {
    fn new(path: String) -> Self {
        let name_start = path
            .rfind(git::PATH_SEPARATOR)
            .map_or(0, |separator| separator + git::PATH_SEPARATOR.len());
        let path_signature = signature_of(&path);
        let name_signature = signature_of(&path[name_start..]);
        Self {
            path,
            name_start,
            path_signature,
            name_signature,
        }
    }

    pub fn name(&self) -> &str {
        &self.path[self.name_start..]
    }

    pub fn folders(&self) -> &str {
        &self.path[..self.name_start]
    }

    pub fn signed_name(&self) -> SignedText<'_> {
        SignedText {
            text: self.name(),
            signature: self.name_signature,
        }
    }

    pub fn signed_folders(&self) -> SignedText<'_> {
        SignedText {
            text: self.folders(),
            signature: self.path_signature,
        }
    }
}

impl AsRef<str> for IndexedPath {
    fn as_ref(&self) -> &str {
        &self.path
    }
}

#[derive(Debug)]
pub struct IndexedFiles {
    pub entries: Vec<IndexedPath>,
}

impl IndexedFiles {
    pub fn new(paths: Vec<String>) -> Self {
        Self {
            entries: paths.into_iter().map(IndexedPath::new).collect(),
        }
    }

    pub fn names(&self) -> Vec<&str> {
        self.entries.iter().map(IndexedPath::name).collect()
    }
}

#[derive(Debug, Default)]
struct Slot {
    current: Mutex<Option<Arc<IndexedFiles>>>,
    stale: AtomicBool,
    refreshing: AtomicBool,
    building: tokio::sync::Mutex<()>,
}

impl Slot {
    fn current(&self) -> Option<Arc<IndexedFiles>> {
        lock_recovering(&self.current).clone()
    }

    fn is_stale(&self) -> bool {
        self.stale.load(Ordering::SeqCst)
    }

    fn mark_stale(&self) {
        self.stale.store(true, Ordering::SeqCst);
    }

    fn is_outdated(&self) -> bool {
        self.current().is_some() && self.is_stale()
    }

    async fn store(&self, listing: Listing) -> Result<Arc<IndexedFiles>> {
        self.stale.store(false, Ordering::SeqCst);
        let files = read_in_background(listing)
            .await
            .inspect_err(|_| self.mark_stale())?;
        *lock_recovering(&self.current) = Some(files.clone());
        Ok(files)
    }
}

async fn read_in_background(listing: Listing) -> Result<Arc<IndexedFiles>> {
    let indexed = move || listing.read().map(IndexedFiles::new);
    tokio::task::spawn_blocking(indexed).await?.map(Arc::new)
}

#[derive(Debug, Default)]
pub struct FileIndex {
    tracked: Slot,
    with_ignored: Slot,
    rules: OnceCell<ListingRules>,
    searches: Generations,
}

#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    pub ignored: bool,
    pub ticket: &'a Ticket,
}

impl FileIndex {
    fn slot(&self, ignored: bool) -> &Slot {
        if ignored {
            return &self.with_ignored;
        }
        &self.tracked
    }

    pub fn issue_ticket(&self) -> Ticket {
        self.searches.issue()
    }

    pub async fn snapshot(&self, repo: &Repo, request: Request<'_>) -> Result<Arc<IndexedFiles>> {
        let slot = self.slot(request.ignored);
        if let Some(files) = slot.current() {
            return Ok(files);
        }
        let _building = slot.building.lock().await;
        request.ticket.ensure_current()?;
        if let Some(files) = slot.current() {
            return Ok(files);
        }
        slot.store(self.listing(repo, request.ignored).await?).await
    }

    async fn rebuild(&self, repo: &Repo, ignored: bool) -> Result<()> {
        let slot = self.slot(ignored);
        let _building = slot.building.lock().await;
        slot.store(self.listing(repo, ignored).await?).await?;
        Ok(())
    }

    async fn listing(&self, repo: &Repo, ignored: bool) -> Result<Listing> {
        let rules = self
            .rules
            .get_or_try_init(|| ListingRules::read(repo))
            .await?;
        Ok(Listing::new(repo, rules.clone(), ignored))
    }

    pub fn mark_stale_all(&self) {
        self.tracked.mark_stale();
        self.with_ignored.mark_stale();
    }

    pub fn mark_stale_ignored(&self) {
        self.with_ignored.mark_stale();
    }
}

pub struct ReleasedRefresh {
    pub outdated_again: bool,
}

pub struct Refresh {
    repo: Repository,
    ignored: bool,
}

impl Refresh {
    pub fn claim(repo: &Repository, ignored: bool) -> Option<Self> {
        let slot = repo.file_index.slot(ignored);
        let claimed = slot.is_outdated() && !slot.refreshing.swap(true, Ordering::SeqCst);
        claimed.then(|| Self {
            repo: repo.clone(),
            ignored,
        })
    }

    pub async fn run(&self) -> Result<()> {
        self.repo.file_index.rebuild(&self.repo, self.ignored).await
    }

    pub fn release(self) -> ReleasedRefresh {
        let repo = self.repo.clone();
        let ignored = self.ignored;
        drop(self);
        ReleasedRefresh {
            outdated_again: repo.file_index.slot(ignored).is_outdated(),
        }
    }
}

impl Drop for Refresh {
    fn drop(&mut self) {
        let slot = self.repo.file_index.slot(self.ignored);
        slot.refreshing.store(false, Ordering::SeqCst);
    }
}
