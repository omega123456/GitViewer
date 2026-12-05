use super::glob::{self, FoldedName, Match, NameKind, Pattern, Token, Words};
use super::prefilter::Prefilter;
use super::signature::SignedText;
use crate::git::PATH_SEPARATOR;

const WINDOWS_SEPARATOR: char = '\\';

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchQuery {
    Empty,
    Fuzzy(FuzzyQuery),
    Structured(StructuredQuery),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyQuery {
    pub terms: Vec<String>,
    pub name_segment: Segment,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructuredQuery {
    pub folder_segments: Vec<Segment>,
    pub name_segment: Option<Segment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    phrase: Option<Pattern>,
    tokens: Vec<Token>,
    prefilter: Prefilter,
}

impl Segment {
    fn new(raw: &str) -> Self {
        let tokens: Vec<Token> = raw.split_whitespace().map(Token::new).collect();
        let joins_plain_words = tokens.len() > 1 && !glob::has_wildcard(raw);
        let phrase = joins_plain_words.then(|| Pattern::new(raw));
        let prefilter = Prefilter::of(&tokens);
        Self {
            phrase,
            tokens,
            prefilter,
        }
    }

    pub fn admits(&self, candidate: SignedText<'_>) -> bool {
        self.prefilter.admits(candidate)
    }

    pub fn matches(&self, name: &FoldedName, kind: NameKind) -> Option<Match> {
        let words = Words {
            phrase: self.phrase.as_ref(),
            tokens: &self.tokens,
        };
        glob::match_words(words, name, kind)
    }
}

pub fn parse(raw: &str) -> SearchQuery {
    let text = raw.trim().replace(WINDOWS_SEPARATOR, PATH_SEPARATOR);
    if text.is_empty() {
        return SearchQuery::Empty;
    }
    if !is_structured(&text) {
        return SearchQuery::Fuzzy(fuzzy_query(&text));
    }
    structured_query(&text).map_or(SearchQuery::Empty, SearchQuery::Structured)
}

fn is_structured(text: &str) -> bool {
    glob::has_wildcard(text) || text.contains(PATH_SEPARATOR)
}

fn fuzzy_query(text: &str) -> FuzzyQuery {
    FuzzyQuery {
        terms: text
            .split_whitespace()
            .map(|term| glob::nfc(term).into_owned())
            .collect(),
        name_segment: Segment::new(text),
    }
}

fn structured_query(text: &str) -> Option<StructuredQuery> {
    let lists_folder = text.ends_with(PATH_SEPARATOR);
    let mut segments: Vec<&str> = text
        .split(PATH_SEPARATOR)
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .collect();
    let name_segment = take_name_segment(&mut segments, lists_folder);
    let nothing_to_match = segments.is_empty() && name_segment.is_none();
    if nothing_to_match {
        return None;
    }
    let folder_segments = segments.into_iter().map(Segment::new).collect();
    Some(StructuredQuery {
        folder_segments,
        name_segment,
    })
}

fn take_name_segment(segments: &mut Vec<&str>, lists_folder: bool) -> Option<Segment> {
    if lists_folder {
        return None;
    }
    segments.pop().map(Segment::new)
}
