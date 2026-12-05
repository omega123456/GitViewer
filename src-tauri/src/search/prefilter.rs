use super::glob::Token;
use super::signature::{SignedText, byte_bit, is_non_ascii};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prefilter {
    required: u32,
    token_bytes: Vec<Vec<u8>>,
    wants_non_ascii: bool,
}

impl Prefilter {
    pub fn of(tokens: &[Token]) -> Self {
        let literals: Vec<Vec<char>> = tokens
            .iter()
            .map(|token| token.literal_chars().collect())
            .collect();
        let wants_non_ascii = literals
            .iter()
            .flatten()
            .any(|character| !character.is_ascii());
        let required = required_mask(&literals);
        let token_bytes = literals.iter().map(|chars| ascii_bytes(chars)).collect();
        Self {
            required,
            token_bytes,
            wants_non_ascii,
        }
    }

    pub fn admits(&self, candidate: SignedText<'_>) -> bool {
        if is_non_ascii(candidate.signature) {
            return true;
        }
        if self.wants_non_ascii {
            return false;
        }
        if !holds_every_class(candidate.signature, self.required) {
            return false;
        }
        self.token_bytes
            .iter()
            .all(|wanted| holds_in_order(candidate.text.as_bytes(), wanted))
    }
}

fn holds_every_class(signature: u32, required: u32) -> bool {
    signature & required == required
}

fn ascii_bytes(chars: &[char]) -> Vec<u8> {
    let ascii = chars
        .iter()
        .filter_map(|&character| u8::try_from(character).ok());
    ascii.filter(u8::is_ascii).collect()
}

fn required_mask(literals: &[Vec<char>]) -> u32 {
    let bytes = literals.iter().flat_map(|chars| ascii_bytes(chars));
    bytes.fold(0, |mask, byte| mask | byte_bit(byte))
}

fn holds_in_order(text: &[u8], wanted: &[u8]) -> bool {
    let mut lowered = text.iter().map(u8::to_ascii_lowercase);
    wanted
        .iter()
        .all(|&byte| lowered.any(|candidate| candidate == byte))
}
