use super::glob::nfc;
use super::rules::ListingRules;
use crate::{
    error::{Error, Result},
    fs::worktree_path,
    git,
    repo::Repo,
};
use gix_index::{File, decode, entry::Mode};
use ignore::{DirEntry, WalkBuilder, WalkState};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::mpsc::{self, Sender},
};

const SKIP_CHECKSUM: bool = true;
const METADATA_LINK_PREFIX: &str = "gitdir: ";

type Collector<'listing> =
    Box<dyn FnMut(std::result::Result<DirEntry, ignore::Error>) -> WalkState + Send + 'listing>;

#[derive(Debug)]
pub struct Listing {
    root: PathBuf,
    index_file: PathBuf,
    shared_excludes: PathBuf,
    ignored: bool,
    rules: ListingRules,
}

impl Listing {
    pub fn new(repo: &Repo, rules: ListingRules, ignored: bool) -> Self {
        Self {
            root: repo.root.clone(),
            index_file: repo.git_dir.join("index"),
            shared_excludes: repo.common_dir.join("info").join("exclude"),
            ignored,
            rules,
        }
    }

    pub fn read(&self) -> Result<Vec<String>> {
        let mut paths = self.indexed()?;
        let known: HashSet<String> = paths.iter().map(|path| self.identity(path)).collect();
        let only_on_disk = self
            .on_disk()?
            .into_iter()
            .filter(|path| !known.contains(&self.identity(path)));
        paths.extend(only_on_disk);
        paths.sort_unstable();
        paths.dedup();
        Ok(paths)
    }

    fn identity(&self, path: &str) -> String {
        if self.rules.ignore_case {
            return path.to_lowercase();
        }
        path.to_owned()
    }

    fn indexed(&self) -> Result<Vec<String>> {
        let index = File::at_or_default(
            &self.index_file,
            self.rules.object_hash,
            SKIP_CHECKSUM,
            decode::Options::default(),
        )
        .map_err(|error| Error::unexpected(error.to_string()))?;
        let files = index
            .entries()
            .iter()
            .filter(|entry| entry.mode != Mode::DIR);
        Ok(files.map(|entry| entry.path(&index).to_string()).collect())
    }

    fn on_disk(&self) -> Result<Vec<String>> {
        std::fs::read_dir(&self.root)?;
        let (found, paths) = mpsc::channel();
        self.walker()
            .build_parallel()
            .run(|| self.collector(found.clone()));
        drop(found);
        Ok(paths.into_iter().collect())
    }

    fn collector(&self, found: Sender<String>) -> Collector<'_> {
        Box::new(move |visited| {
            let listed = visited.ok().and_then(|entry| self.listed_path(&entry));
            let _ = listed.map(|path| found.send(path));
            WalkState::Continue
        })
    }

    fn walker(&self) -> WalkBuilder {
        let mut walker = WalkBuilder::new(&self.root);
        walker
            .standard_filters(false)
            .follow_links(false)
            .require_git(false)
            .current_dir(&self.root)
            .filter_entry(belongs_to_repository);
        if !self.ignored {
            self.apply_ignore_rules(&mut walker);
        }
        walker
    }

    fn apply_ignore_rules(&self, walker: &mut WalkBuilder) {
        walker
            .git_ignore(true)
            .ignore_case_insensitive(self.rules.ignore_case);
        let shared = self
            .rules
            .excludes_file
            .iter()
            .chain([&self.shared_excludes]);
        let unreadable = shared
            .filter(|excludes| excludes.is_file())
            .filter_map(|excludes| walker.add_ignore(excludes));
        for error in unreadable {
            tracing::warn!(%error, "Some shared ignore rules could not be read");
        }
    }

    fn listed_path(&self, entry: &DirEntry) -> Option<String> {
        if is_folder(entry) {
            return None;
        }
        let path = worktree_path(&self.root, entry.path())?;
        if self.rules.precompose_unicode {
            return Some(nfc(&path).into_owned());
        }
        Some(path)
    }
}

fn is_folder(entry: &DirEntry) -> bool {
    entry.file_type().is_some_and(|kind| kind.is_dir())
}

fn belongs_to_repository(entry: &DirEntry) -> bool {
    let is_root = entry.depth() == 0;
    if is_root {
        return true;
    }
    let is_metadata = entry.file_name().eq_ignore_ascii_case(git::DOT_GIT);
    !is_metadata && !is_nested_repository(entry)
}

fn is_nested_repository(entry: &DirEntry) -> bool {
    is_folder(entry)
        && nested_metadata(entry.path()).is_some_and(|metadata| metadata.join(git::HEAD).is_file())
}

fn nested_metadata(folder: &Path) -> Option<PathBuf> {
    let metadata = folder.join(git::DOT_GIT);
    let kind = std::fs::metadata(&metadata).ok()?;
    if kind.is_dir() {
        return Some(metadata);
    }
    let link = std::fs::read_to_string(&metadata).ok()?;
    let target = link.strip_prefix(METADATA_LINK_PREFIX)?.trim_end();
    Some(folder.join(target))
}
