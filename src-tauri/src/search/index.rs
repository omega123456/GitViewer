use super::signature::{SignedText, signature_of};
use super::ticket::{Generations, Ticket};
use crate::{error::Result, git};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::Mutex;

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
    cached: Mutex<Option<Arc<IndexedFiles>>>,
    stale: AtomicBool,
}

impl Slot {
    fn mark_stale(&self) {
        self.stale.store(true, Ordering::SeqCst);
    }

    async fn snapshot(&self, listing: Listing<'_>) -> Result<Arc<IndexedFiles>> {
        let mut cached = self.cached.lock().await;
        let was_stale = self.stale.swap(false, Ordering::SeqCst);
        let reusable = cached.clone().filter(|_| !was_stale);
        if let Some(files) = reusable {
            return Ok(files);
        }
        let paths = listing.read().await.inspect_err(|_| self.mark_stale())?;
        let files = Arc::new(IndexedFiles::new(paths));
        *cached = Some(files.clone());
        Ok(files)
    }
}

#[derive(Clone, Copy)]
struct Listing<'a> {
    root: &'a Path,
    ignored: bool,
}

impl Listing<'_> {
    async fn read(self) -> Result<Vec<String>> {
        let mut arguments = vec!["ls-files", "--cached", "--others", "-z"];
        if !self.ignored {
            arguments.push("--exclude-standard");
        }
        git::nul_list(self.root, &arguments).await
    }
}

#[derive(Debug, Default)]
pub struct FileIndex {
    tracked: Slot,
    with_ignored: Slot,
    searches: Generations,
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

    pub async fn snapshot(&self, root: &Path, ignored: bool) -> Result<Arc<IndexedFiles>> {
        let listing = Listing { root, ignored };
        self.slot(ignored).snapshot(listing).await
    }

    pub fn mark_stale_all(&self) {
        self.tracked.mark_stale();
        self.with_ignored.mark_stale();
    }

    pub fn mark_stale_ignored(&self) {
        self.with_ignored.mark_stale();
    }
}
