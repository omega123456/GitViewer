use std::borrow::Cow;

use unicode_normalization::{IsNormalized, UnicodeNormalization, char::compose, is_nfc_quick};

pub const EXACT: u8 = 0;
pub const PREFIX: u8 = 1;
pub const CONTAINS: u8 = 2;
pub const FUZZY: u8 = 3;

const FUZZY_MIN_CHARS: usize = 3;
const ANY_RUN: char = '*';
const ANY_ONE: char = '?';
const GLOB_WILDCARDS: [char; 2] = [ANY_RUN, ANY_ONE];
const EXTENSION_DOT: char = '.';

pub fn nfc(text: &str) -> Cow<'_, str> {
    let already_normalized = text.is_ascii() || is_nfc_quick(text.chars()) == IsNormalized::Yes;
    if already_normalized {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.nfc().collect())
}

pub fn has_wildcard(text: &str) -> bool {
    text.contains(GLOB_WILDCARDS)
}

pub fn utf16_units(character: char) -> u32 {
    u32::try_from(character.len_utf16()).unwrap_or(1)
}

pub fn utf16_length(text: &str) -> u32 {
    text.chars().map(utf16_units).sum()
}

fn fold_char(character: char) -> char {
    let mut lower = character.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(folded), None) => folded,
        _ => character,
    }
}

#[derive(Debug, Clone)]
pub struct FoldedName {
    chars: Vec<char>,
    utf16: Vec<u32>,
}

impl FoldedName {
    pub fn new(display: &str) -> Self {
        let mut folded = Self {
            chars: Vec::with_capacity(display.len()),
            utf16: Vec::with_capacity(display.len() + 1),
        };
        let mut offset = 0;
        for character in display.chars() {
            folded.push(character, offset);
            offset += utf16_units(character);
        }
        folded.utf16.push(offset);
        folded
    }

    fn push(&mut self, character: char, offset: u32) {
        let folded = fold_char(character);
        if let Some(composed) = self.composed_with_last(folded) {
            self.chars.pop();
            self.chars.push(composed);
            return;
        }
        self.chars.push(folded);
        self.utf16.push(offset);
    }

    fn composed_with_last(&self, mark: char) -> Option<char> {
        if mark.is_ascii() {
            return None;
        }
        compose(*self.chars.last()?, mark)
    }

    pub fn utf16_positions(&self, char_positions: &[usize], base: u32) -> Vec<u32> {
        char_positions
            .iter()
            .flat_map(|&position| self.utf16[position]..self.utf16[position + 1])
            .map(|unit| unit + base)
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    chars: Vec<char>,
}

impl Pattern {
    pub fn new(text: &str) -> Self {
        Self {
            chars: nfc(text).chars().map(fold_char).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    Literal(Pattern),
    Glob(Pattern),
}

impl Token {
    pub fn new(word: &str) -> Self {
        if has_wildcard(word) {
            return Self::Glob(Pattern::new(word));
        }
        Self::Literal(Pattern::new(word))
    }

    fn pattern(&self) -> &Pattern {
        match self {
            Self::Literal(pattern) | Self::Glob(pattern) => pattern,
        }
    }

    pub fn literal_chars(&self) -> impl Iterator<Item = char> + '_ {
        let chars = self.pattern().chars.iter().copied();
        chars.filter(|character| !GLOB_WILDCARDS.contains(character))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameKind {
    File,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub tier: u8,
    pub positions: Vec<usize>,
}

impl Match {
    fn new(tier: u8, positions: Vec<usize>) -> Self {
        Self { tier, positions }
    }
}

#[derive(Clone, Copy)]
pub struct Words<'words> {
    pub phrase: Option<&'words Pattern>,
    pub tokens: &'words [Token],
}

pub fn match_words(words: Words<'_>, name: &FoldedName, kind: NameKind) -> Option<Match> {
    let Words { phrase, tokens } = words;
    if let [token] = tokens {
        return match_token(token, name, kind);
    }
    let phrase_match = phrase.and_then(|phrase| {
        let literal = LiteralPattern {
            chars: &phrase.chars,
            worst: CONTAINS,
        };
        match_literal(literal, name, kind)
    });
    if phrase_match.is_some() {
        return phrase_match;
    }
    match_every_token(tokens, name, kind)
}

fn match_every_token(tokens: &[Token], name: &FoldedName, kind: NameKind) -> Option<Match> {
    let mut tier = CONTAINS;
    let mut positions = Vec::new();
    for token in tokens {
        let found = match_token(token, name, kind)?;
        tier = tier.max(found.tier);
        positions.extend(found.positions);
    }
    positions.sort_unstable();
    positions.dedup();
    Some(Match { tier, positions })
}

fn match_token(token: &Token, name: &FoldedName, kind: NameKind) -> Option<Match> {
    match token {
        Token::Literal(pattern) => {
            let literal = LiteralPattern {
                chars: &pattern.chars,
                worst: FUZZY,
            };
            match_literal(literal, name, kind)
        }
        Token::Glob(pattern) => {
            glob(&pattern.chars, &name.chars).map(|positions| Match::new(EXACT, positions))
        }
    }
}

#[derive(Clone, Copy)]
struct LiteralPattern<'pattern> {
    chars: &'pattern [char],
    worst: u8,
}

fn whole_run(tier: u8, start: usize, length: usize) -> Option<Match> {
    Some(Match::new(tier, (start..start + length).collect()))
}

fn match_literal(literal: LiteralPattern<'_>, name: &FoldedName, kind: NameKind) -> Option<Match> {
    let LiteralPattern {
        chars: pattern,
        worst,
    } = literal;
    let chars = name.chars.as_slice();
    if pattern.is_empty() {
        return None;
    }
    let is_exact = chars == pattern || stem(chars, kind) == Some(pattern);
    if is_exact {
        return whole_run(EXACT, 0, pattern.len());
    }
    if chars.starts_with(pattern) {
        return whole_run(PREFIX, 0, pattern.len());
    }
    let contained_at = chars
        .windows(pattern.len())
        .position(|window| window == pattern);
    if let Some(start) = contained_at {
        return whole_run(CONTAINS, start, pattern.len());
    }
    let fuzzy_allowed = worst >= FUZZY && pattern.len() >= FUZZY_MIN_CHARS;
    if !fuzzy_allowed {
        return None;
    }
    subsequence(pattern, chars).map(|positions| Match::new(FUZZY, positions))
}

fn stem(chars: &[char], kind: NameKind) -> Option<&[char]> {
    if kind == NameKind::Folder {
        return None;
    }
    let extension_dot = chars
        .iter()
        .rposition(|&character| character == EXTENSION_DOT)
        .filter(|&position| position > 0)?;
    Some(&chars[..extension_dot])
}

fn subsequence(pattern: &[char], text: &[char]) -> Option<Vec<usize>> {
    let end = earliest_subsequence_end(pattern, text)?;
    let start = latest_subsequence_start(pattern, text, end);
    let mut positions = Vec::with_capacity(pattern.len());
    for (position, &character) in text.iter().enumerate().take(end + 1).skip(start) {
        let matches_next = pattern.get(positions.len()) == Some(&character);
        if matches_next {
            positions.push(position);
        }
    }
    Some(positions)
}

fn earliest_subsequence_end(pattern: &[char], text: &[char]) -> Option<usize> {
    let mut matched = 0;
    for (position, &character) in text.iter().enumerate() {
        if character == pattern[matched] {
            matched += 1;
        }
        if matched == pattern.len() {
            return Some(position);
        }
    }
    None
}

fn latest_subsequence_start(pattern: &[char], text: &[char], end: usize) -> usize {
    let mut remaining = pattern.len();
    for position in (0..=end).rev() {
        if text[position] == pattern[remaining - 1] {
            remaining -= 1;
        }
        if remaining == 0 {
            return position;
        }
    }
    end
}

fn glob(pattern: &[char], text: &[char]) -> Option<Vec<usize>> {
    let mut cursor = GlobCursor::new(pattern, text);
    while cursor.has_text_left() {
        cursor.step()?;
    }
    cursor.finish()
}

struct StarBacktrack {
    pattern_after_star: usize,
    text_consumed: usize,
    recorded_positions: usize,
}

struct GlobCursor<'glob> {
    pattern: &'glob [char],
    text: &'glob [char],
    pattern_index: usize,
    text_index: usize,
    positions: Vec<usize>,
    star: Option<StarBacktrack>,
}

impl<'glob> GlobCursor<'glob> {
    fn new(pattern: &'glob [char], text: &'glob [char]) -> Self {
        let pattern_index = 0;
        let text_index = 0;
        let positions = Vec::new();
        let star = None;
        Self {
            pattern,
            text,
            pattern_index,
            text_index,
            positions,
            star,
        }
    }

    fn has_text_left(&self) -> bool {
        self.text_index < self.text.len()
    }

    fn step(&mut self) -> Option<()> {
        let wanted = self.pattern.get(self.pattern_index).copied();
        if wanted == Some(ANY_ONE) {
            self.advance_both();
            return Some(());
        }
        if wanted == Some(self.text[self.text_index]) {
            self.positions.push(self.text_index);
            self.advance_both();
            return Some(());
        }
        if wanted == Some(ANY_RUN) {
            self.remember_star();
            return Some(());
        }
        self.backtrack_to_star()
    }

    fn advance_both(&mut self) {
        self.pattern_index += 1;
        self.text_index += 1;
    }

    fn remember_star(&mut self) {
        self.star = Some(StarBacktrack {
            pattern_after_star: self.pattern_index + 1,
            text_consumed: self.text_index,
            recorded_positions: self.positions.len(),
        });
        self.pattern_index += 1;
    }

    fn backtrack_to_star(&mut self) -> Option<()> {
        let star = self.star.as_mut()?;
        self.pattern_index = star.pattern_after_star;
        self.text_index = star.text_consumed + 1;
        self.positions.truncate(star.recorded_positions);
        star.text_consumed = self.text_index;
        Some(())
    }

    fn at_star(&self) -> bool {
        self.pattern.get(self.pattern_index) == Some(&ANY_RUN)
    }

    fn finish(mut self) -> Option<Vec<usize>> {
        while self.at_star() {
            self.pattern_index += 1;
        }
        (self.pattern_index == self.pattern.len()).then_some(self.positions)
    }
}
