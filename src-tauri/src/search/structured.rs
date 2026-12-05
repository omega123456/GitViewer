use super::glob::{EXACT, FoldedName, NameKind, utf16_length};
use super::index::{IndexedFiles, IndexedPath};
use super::query::{Segment, StructuredQuery};
use super::ticket::Ticket;
use super::{Budget, FileMatch, FileSearchResult, SCAN_CHUNK, best_first};
use crate::{error::Result, git::PATH_SEPARATOR};
use std::cmp::Ordering;

const SEPARATOR_UNITS: u32 = 1;

#[derive(Debug, Default)]
struct SegmentHits {
    penalty: u32,
    gap: usize,
    positions: Vec<u32>,
}

#[derive(Debug)]
struct Scored {
    index: usize,
    penalty: u32,
    gap: usize,
    depth: usize,
    positions: Vec<u32>,
}

#[derive(Debug, Clone, Copy)]
struct Ancestor<'a> {
    name: &'a str,
    utf16_start: u32,
}

struct AncestorHit {
    ancestor_index: usize,
    tier: u8,
    positions: Vec<u32>,
}

pub(super) fn rank(
    files: &IndexedFiles,
    query: &StructuredQuery,
    budget: &Budget,
) -> Result<FileSearchResult> {
    let mut scored = scan(files, query, &budget.ticket)?;
    let total = scored.len();
    best_first(&mut scored, budget.limit, compare);
    let matches = scored
        .into_iter()
        .map(|found| FileMatch {
            path: files.entries[found.index].path.clone(),
            positions: found.positions,
        })
        .collect();
    Ok(FileSearchResult { matches, total })
}

fn scan(files: &IndexedFiles, query: &StructuredQuery, ticket: &Ticket) -> Result<Vec<Scored>> {
    let mut scored = Vec::new();
    for (chunk_number, chunk) in files.entries.chunks(SCAN_CHUNK).enumerate() {
        ticket.ensure_current()?;
        let first_index = chunk_number * SCAN_CHUNK;
        let found = chunk
            .iter()
            .zip(first_index..)
            .filter_map(|(entry, index)| score(query, entry, index));
        scored.extend(found);
    }
    Ok(scored)
}

fn compare(left: &Scored, right: &Scored) -> Ordering {
    left.penalty
        .cmp(&right.penalty)
        .then(left.gap.cmp(&right.gap))
        .then(left.depth.cmp(&right.depth))
        .then(left.index.cmp(&right.index))
}

fn admits(query: &StructuredQuery, entry: &IndexedPath) -> bool {
    let name_admitted = query
        .name_segment
        .as_ref()
        .is_none_or(|segment| segment.admits(entry.signed_name()));
    let folders_admitted = query
        .folder_segments
        .iter()
        .all(|segment| segment.admits(entry.signed_folders()));
    name_admitted && folders_admitted
}

fn score(query: &StructuredQuery, entry: &IndexedPath, index: usize) -> Option<Scored> {
    if !admits(query, entry) {
        return None;
    }
    let ancestors = ancestors(entry.folders());
    let name = match_name(query.name_segment.as_ref(), entry)?;
    let folders = match_folders(&query.folder_segments, &ancestors)?;
    let mut positions = folders.positions;
    positions.extend(name.positions);
    positions.sort_unstable();
    positions.dedup();
    let penalty = name.penalty + folders.penalty;
    let gap = folders.gap;
    let depth = ancestors.len();
    Some(Scored {
        index,
        penalty,
        gap,
        depth,
        positions,
    })
}

fn ancestors(folders: &str) -> Vec<Ancestor<'_>> {
    let mut utf16_start = 0;
    let mut ancestors = Vec::new();
    for name in folders.split_terminator(PATH_SEPARATOR) {
        ancestors.push(Ancestor { name, utf16_start });
        utf16_start += utf16_length(name) + SEPARATOR_UNITS;
    }
    ancestors
}

fn match_name(segment: Option<&Segment>, entry: &IndexedPath) -> Option<SegmentHits> {
    let Some(segment) = segment else {
        return Some(SegmentHits::default());
    };
    let name = FoldedName::new(entry.name());
    let found = segment.matches(&name, NameKind::File)?;
    let name_start = utf16_length(entry.folders());
    Some(SegmentHits {
        penalty: u32::from(found.tier),
        gap: 0,
        positions: name.utf16_positions(&found.positions, name_start),
    })
}

fn match_folders(segments: &[Segment], ancestors: &[Ancestor<'_>]) -> Option<SegmentHits> {
    let mut hits = SegmentHits::default();
    let mut upper = ancestors.len();
    for segment in segments.iter().rev() {
        let found = best_ancestor_match(segment, &ancestors[..upper])?;
        hits.gap += upper - 1 - found.ancestor_index;
        hits.penalty += u32::from(found.tier);
        hits.positions.extend(found.positions);
        upper = found.ancestor_index;
    }
    Some(hits)
}

fn match_ancestor(
    segment: &Segment,
    ancestor: Ancestor<'_>,
    ancestor_index: usize,
) -> Option<AncestorHit> {
    let name = FoldedName::new(ancestor.name);
    let found = segment.matches(&name, NameKind::Folder)?;
    let tier = found.tier;
    let positions = name.utf16_positions(&found.positions, ancestor.utf16_start);
    Some(AncestorHit {
        ancestor_index,
        tier,
        positions,
    })
}

fn improves(best: Option<&AncestorHit>, found: &AncestorHit) -> bool {
    best.is_none_or(|best| found.tier < best.tier)
}

fn best_ancestor_match(segment: &Segment, ancestors: &[Ancestor<'_>]) -> Option<AncestorHit> {
    let mut best: Option<AncestorHit> = None;
    for (ancestor_index, &ancestor) in ancestors.iter().enumerate().rev() {
        let Some(found) = match_ancestor(segment, ancestor, ancestor_index) else {
            continue;
        };
        if !improves(best.as_ref(), &found) {
            continue;
        }
        let exact = found.tier == EXACT;
        best = Some(found);
        if exact {
            break;
        }
    }
    best
}
