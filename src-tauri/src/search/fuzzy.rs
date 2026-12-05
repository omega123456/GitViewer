use super::glob::{
    CONTAINS, EXACT, FUZZY, FoldedName, NameKind, PREFIX, utf16_length, utf16_units,
};
use super::index::{IndexedFiles, IndexedPath};
use super::query::{FuzzyQuery, Segment};
use super::ticket::Ticket;
use super::{Budget, FileMatch, FileSearchResult, SCAN_CHUNK, best_first};
use crate::error::Result;
use frizbee::{CaseMatching, Config, Matcher, Pattern, PatternConfig, Scoring};
use std::{cmp::Ordering, ops::Range};

const AUTO_THREADS: usize = 0;
const STRICT_SUBSEQUENCE: Option<u16> = Some(0);
const UNUSED_HAYSTACK_INDEX: u32 = 0;
const WORD_START_BONUS: u16 = 8;
const GAP_OPEN_PENALTY: u16 = 3;
const NO_BONUS: u16 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tier {
    NameExact,
    NamePrefix,
    NameContains,
    NameFuzzy,
    Path,
}

const LITERAL_NAME_TIERS: [(u8, Tier); 3] = [
    (EXACT, Tier::NameExact),
    (PREFIX, Tier::NamePrefix),
    (CONTAINS, Tier::NameContains),
];

impl Tier {
    fn of_name(segment: &Segment, entry: &IndexedPath) -> Self {
        let name = FoldedName::new(entry.name());
        let literal_tier = segment
            .matches(&name, NameKind::File)
            .map_or(FUZZY, |found| found.tier);
        LITERAL_NAME_TIERS
            .iter()
            .find(|(tier, _)| *tier == literal_tier)
            .map_or(Self::NameFuzzy, |(_, named)| *named)
    }

    fn is_literal(self) -> bool {
        self < Self::NameFuzzy
    }
}

#[derive(Debug, Clone, Copy)]
struct Hit {
    index: usize,
    score: u16,
}

#[derive(Debug, Clone, Copy)]
struct Candidate {
    hit: Hit,
    tier: Tier,
}

struct Highlight<'a> {
    text: &'a str,
    byte_offset: usize,
}

impl Candidate {
    fn highlight<'a>(&self, entry: &'a IndexedPath) -> Highlight<'a> {
        if self.tier == Tier::Path {
            return Highlight {
                text: &entry.path,
                byte_offset: 0,
            };
        }
        Highlight {
            text: entry.name(),
            byte_offset: entry.name_start,
        }
    }
}

pub(super) fn rank(
    files: &IndexedFiles,
    query: &FuzzyQuery,
    budget: &Budget,
) -> Result<FileSearchResult> {
    let mut matcher = matcher_for(query);
    let name_hits = scan(&mut matcher, &files.names(), &budget.ticket)?;
    let path_hits = scan(&mut matcher, &files.entries, &budget.ticket)?;
    let tiering = Tiering::new(files, &query.name_segment, &name_hits);
    let mut candidates = tiering.candidates(path_hits);
    let total = candidates.len();
    best_first(&mut candidates, budget.limit, |left, right| {
        compare(files, left, right)
    });
    budget.ticket.ensure_current()?;
    let mut highlighter = Highlighter {
        matcher,
        name_segment: &query.name_segment,
        files,
    };
    let matches = candidates
        .iter()
        .map(|candidate| highlighter.file_match(candidate))
        .collect();
    Ok(FileSearchResult { matches, total })
}

fn matcher_for(query: &FuzzyQuery) -> Matcher {
    let patterns: Vec<Pattern> = query
        .terms
        .iter()
        .map(|term| Pattern::new(term, PatternConfig::default()))
        .collect();
    let config = Config::default()
        .casing(CaseMatching::Ignore)
        .max_typos(STRICT_SUBSEQUENCE)
        .scoring(word_start_scoring());
    Matcher::from_patterns(&patterns, &config)
}

fn word_start_scoring() -> Scoring {
    Scoring {
        capitalization_bonus: WORD_START_BONUS,
        delimiter_bonus: WORD_START_BONUS,
        gap_open_penalty: GAP_OPEN_PENALTY,
        matching_case_bonus: NO_BONUS,
        ..Scoring::default()
    }
}

fn widen(index: u32) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}

fn scan<S: AsRef<str> + Sync>(
    matcher: &mut Matcher,
    haystacks: &[S],
    ticket: &Ticket,
) -> Result<Vec<Hit>> {
    let mut hits = Vec::new();
    for (chunk_number, chunk) in haystacks.chunks(SCAN_CHUNK).enumerate() {
        ticket.ensure_current()?;
        let first_index = chunk_number * SCAN_CHUNK;
        let found = matcher.match_list_parallel(chunk, AUTO_THREADS);
        hits.extend(found.into_iter().map(|matched| Hit {
            index: first_index + widen(matched.index),
            score: matched.score,
        }));
    }
    Ok(hits)
}

struct Tiering<'a> {
    files: &'a IndexedFiles,
    name_segment: &'a Segment,
    name_scores: Vec<Option<u16>>,
}

impl<'a> Tiering<'a> {
    fn new(files: &'a IndexedFiles, name_segment: &'a Segment, name_hits: &[Hit]) -> Self {
        let mut name_scores: Vec<Option<u16>> = vec![None; files.entries.len()];
        for hit in name_hits {
            name_scores[hit.index] = Some(hit.score);
        }
        Self {
            files,
            name_segment,
            name_scores,
        }
    }

    fn candidates(&self, path_hits: Vec<Hit>) -> Vec<Candidate> {
        path_hits
            .into_iter()
            .map(|path_hit| self.candidate(path_hit))
            .collect()
    }

    fn candidate(&self, path_hit: Hit) -> Candidate {
        let Some(score) = self.name_scores[path_hit.index] else {
            return Candidate {
                hit: path_hit,
                tier: Tier::Path,
            };
        };
        let index = path_hit.index;
        let entry = &self.files.entries[index];
        Candidate {
            hit: Hit { index, score },
            tier: Tier::of_name(self.name_segment, entry),
        }
    }
}

fn compare(files: &IndexedFiles, left: &Candidate, right: &Candidate) -> Ordering {
    let left_entry = &files.entries[left.hit.index];
    let right_entry = &files.entries[right.hit.index];
    left.tier
        .cmp(&right.tier)
        .then(right.hit.score.cmp(&left.hit.score))
        .then(left_entry.name().len().cmp(&right_entry.name().len()))
        .then(left_entry.path.len().cmp(&right_entry.path.len()))
        .then(left.hit.index.cmp(&right.hit.index))
}

struct Highlighter<'a> {
    matcher: Matcher,
    name_segment: &'a Segment,
    files: &'a IndexedFiles,
}

impl Highlighter<'_> {
    fn file_match(&mut self, candidate: &Candidate) -> FileMatch {
        let entry = &self.files.entries[candidate.hit.index];
        FileMatch {
            path: entry.path.clone(),
            positions: self.positions(entry, candidate),
        }
    }

    fn positions(&mut self, entry: &IndexedPath, candidate: &Candidate) -> Vec<u32> {
        if candidate.tier.is_literal() {
            return literal_positions(self.name_segment, entry);
        }
        fuzzy_positions(&mut self.matcher, entry, candidate)
    }
}

fn literal_positions(segment: &Segment, entry: &IndexedPath) -> Vec<u32> {
    let name = FoldedName::new(entry.name());
    let name_start = utf16_length(entry.folders());
    segment
        .matches(&name, NameKind::File)
        .map(|found| name.utf16_positions(&found.positions, name_start))
        .unwrap_or_default()
}

fn fuzzy_positions(matcher: &mut Matcher, entry: &IndexedPath, candidate: &Candidate) -> Vec<u32> {
    let Highlight { text, byte_offset } = candidate.highlight(entry);
    let mut aligned: Vec<usize> = matcher
        .match_one_indices(text, UNUSED_HAYSTACK_INDEX)
        .map(|matched| matched.indices)
        .unwrap_or_default()
        .into_iter()
        .map(widen)
        .collect();
    aligned.sort_unstable();
    let matched_bytes: Vec<usize> = snapped_to_word_starts(text.as_bytes(), &aligned)
        .into_iter()
        .map(|byte| byte_offset + byte)
        .collect();
    utf16_positions(&entry.path, &matched_bytes)
}

fn is_word_start(text: &[u8], position: usize) -> bool {
    let Some(previous) = position.checked_sub(1).map(|index| text[index]) else {
        return true;
    };
    let after_delimiter = previous.is_ascii() && !previous.is_ascii_alphanumeric();
    let camel_hump = previous.is_ascii_lowercase() && text[position].is_ascii_uppercase();
    after_delimiter || camel_hump
}

fn is_same_word_start(text: &[u8], candidate: usize, wanted: u8) -> bool {
    text[candidate].to_ascii_lowercase() == wanted && is_word_start(text, candidate)
}

fn snapped(text: &[u8], position: usize, earliest: usize) -> usize {
    let keeps_position = !text[position].is_ascii() || is_word_start(text, position);
    if keeps_position {
        return position;
    }
    let wanted = text[position].to_ascii_lowercase();
    (earliest..position)
        .find(|&candidate| is_same_word_start(text, candidate, wanted))
        .unwrap_or(position)
}

fn snapped_to_word_starts(text: &[u8], aligned: &[usize]) -> Vec<usize> {
    let mut earliest = 0;
    let mut positions = Vec::with_capacity(aligned.len());
    for &position in aligned {
        let chosen = snapped(text, position, earliest);
        positions.push(chosen);
        earliest = chosen + 1;
    }
    positions
}

fn touches(matched_bytes: &[usize], character_bytes: &Range<usize>) -> bool {
    matched_bytes
        .iter()
        .any(|byte| character_bytes.contains(byte))
}

fn utf16_positions(text: &str, matched_bytes: &[usize]) -> Vec<u32> {
    let mut positions = Vec::new();
    let mut unit = 0;
    for (start, character) in text.char_indices() {
        let units = utf16_units(character);
        let character_bytes = start..start + character.len_utf8();
        if touches(matched_bytes, &character_bytes) {
            positions.extend(unit..unit + units);
        }
        unit += units;
    }
    positions
}
