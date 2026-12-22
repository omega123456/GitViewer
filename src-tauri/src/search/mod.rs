mod fuzzy;
mod glob;
pub mod index;
mod prefilter;
mod query;
mod rules;
mod signature;
mod structured;
mod ticket;
mod walk;

use crate::{error::Result, repo::Repo};
use index::{IndexedFiles, Request};
use query::SearchQuery;
use serde::Serialize;
use std::cmp::Ordering;
use ticket::Ticket;

pub use ticket::SUPERSEDED;

pub const DEFAULT_LIMIT: usize = 50;
pub const MAX_LIMIT: usize = 200;
const SCAN_CHUNK: usize = 32_768;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileMatch {
    pub path: String,
    pub positions: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileSearchResult {
    pub matches: Vec<FileMatch>,
    pub total: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct FileSearch<'a> {
    pub query: &'a str,
    pub ignored: bool,
    pub limit: Option<usize>,
}

struct Budget {
    limit: usize,
    ticket: Ticket,
}

pub async fn files(repo: &Repo, search: FileSearch<'_>) -> Result<FileSearchResult> {
    let ticket = repo.file_index.issue_ticket();
    let request = Request {
        ignored: search.ignored,
        ticket: &ticket,
    };
    let files = repo.file_index.snapshot(repo, request).await?;
    let query = query::parse(search.query);
    let limit = bounded_limit(search.limit);
    let budget = Budget { limit, ticket };
    tokio::task::spawn_blocking(move || rank(&files, &query, &budget)).await?
}

fn bounded_limit(limit: Option<usize>) -> usize {
    limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
}

fn rank(files: &IndexedFiles, query: &SearchQuery, budget: &Budget) -> Result<FileSearchResult> {
    budget.ticket.ensure_current()?;
    match query {
        SearchQuery::Empty => Ok(first_files(files, budget.limit)),
        SearchQuery::Fuzzy(fuzzy) => fuzzy::rank(files, fuzzy, budget),
        SearchQuery::Structured(structured) => structured::rank(files, structured, budget),
    }
}

fn first_files(files: &IndexedFiles, limit: usize) -> FileSearchResult {
    let matches = files.entries.iter().take(limit).map(|entry| FileMatch {
        path: entry.path.clone(),
        positions: Vec::new(),
    });
    FileSearchResult {
        matches: matches.collect(),
        total: files.entries.len(),
    }
}

fn best_first<T>(candidates: &mut Vec<T>, limit: usize, compare: impl Fn(&T, &T) -> Ordering) {
    if candidates.len() > limit {
        candidates.select_nth_unstable_by(limit - 1, &compare);
        candidates.truncate(limit);
    }
    candidates.sort_unstable_by(compare);
}
