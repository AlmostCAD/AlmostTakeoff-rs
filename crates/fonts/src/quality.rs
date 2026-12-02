//! A text layer judged by its characters (textlayer.js, its pure checks): a layer that is there but does not match
//! the letters drawn - control, private-use or replacement characters, Latin letters standing for another script, or
//! letters moved (its words with too few vowels) - and the drawing's own check, text that reads as no drawing's words.
//! The character checks are docling's (text_quality.py, MIT), as the JS engine ported them.

use crate::vocab::{strip_punct, token_reads};
use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

/// How much of a text reads as a drawing's words, counting only its tokens of four characters or more (a short token
/// always "reads"). -> (score 0..1, tokens)
pub fn word_score(text: &str) -> (f64, usize) {
    let toks: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(strip_punct)
        .filter(|t| t.chars().count() >= 4)
        .collect();
    if toks.is_empty() {
        return (0.0, 0);
    }
    (toks.iter().filter(|t| token_reads(t)).count() as f64 / toks.len() as f64, toks.len())
}

/// A text that reads as no drawing's words: three long tokens or more, under a fifth of them reading.
pub fn scrambled(text: &str) -> bool {
    let (s, n) = word_score(text);
    n >= 3 && s < 0.2
}

const MIN_CHARS: usize = 20;
const JUNK_SHARE: f64 = 0.03;
const JUNK_LINE_SHARE: f64 = 0.1;
const MIN_JUNK_LINES: f64 = 3.0;
const MIN_LATIN_LETTERS: usize = 50;
const ACCENTED_LATIN_SHARE: f64 = 0.5;
const MIN_WORD_LETTERS: usize = 200;
const MIN_VOWEL_SHARE: f64 = 0.25;
const WORD_MIN: usize = 3;
const WORD_MAX: usize = 20;

static PRIVATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{Co}$").unwrap());
static CONTROL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{Cc}$").unwrap());
static LATIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{Script=Latin}$").unwrap());
static LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{L}$").unwrap());
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"GLYPH<[^>]*>").unwrap());

fn one(re: &Regex, ch: char) -> bool {
    let mut b = [0u8; 4];
    re.is_match(ch.encode_utf8(&mut b))
}
fn is_space(ch: char) -> bool {
    ch.is_whitespace() || ch == '\u{feff}'
}
/// A control, private-use or replacement character.
fn is_junk(ch: char) -> bool {
    ch == '\u{fffd}' || one(&PRIVATE, ch) || (one(&CONTROL, ch) && !is_space(ch))
}
/// A line with U+FFFD or a control character after its first character (private-use is not counted: icon fonts).
fn has_replacement(line: &str) -> bool {
    line.trim_start_matches(is_space).chars().skip(1).any(|ch| ch == '\u{fffd}' || (one(&CONTROL, ch) && !is_space(ch)))
}
/// The line without a lone junk character at its start (an unmapped bullet).
fn without_bullet(line: &str) -> String {
    let cs: Vec<char> = line.trim_start_matches(is_space).chars().collect();
    if cs.len() >= 2 && is_junk(cs[0]) && is_space(cs[1]) {
        return cs[1..].iter().collect();
    }
    if cs.len() == 1 && is_junk(cs[0]) {
        return String::new();
    }
    line.to_string()
}
fn is_latin(ch: char) -> bool {
    one(&LETTER, ch) && one(&LATIN, ch)
}
fn is_lower(ch: char) -> bool {
    let up: String = ch.to_uppercase().collect();
    let lo: String = ch.to_lowercase().collect();
    up != ch.to_string() && lo == ch.to_string()
}
fn is_vowel(ch: char) -> bool {
    let base = ch.to_string().nfd().next().unwrap_or(ch);
    let lo: String = base.to_lowercase().collect();
    matches!(lo.as_str(), "a" | "e" | "i" | "o" | "u" | "y" | "æ" | "œ" | "ø" | "ı" | "ə")
}

/// Whether the Latin letters stand for another script or were moved.
fn wrong_latin(text: &str) -> bool {
    let t = PLACEHOLDER.replace_all(text, " ");
    let latin: Vec<char> = t.chars().filter(|&c| is_latin(c)).collect();
    if latin.len() < MIN_LATIN_LETTERS {
        return false;
    }
    let accented = latin.iter().filter(|&&ch| {
        let c = ch as u32;
        (0xc0..=0x24f).contains(&c) && ch != 'Ø' && ch != 'ø'
    }).count();
    if accented as f64 >= ACCENTED_LATIN_SHARE * latin.len() as f64 {
        return true;
    }
    let mut words: Vec<char> = vec![];
    for tok in t.split(is_space) {
        let letters: Vec<char> = tok.chars().filter(|&c| is_latin(c)).collect();
        if letters.len() >= WORD_MIN && letters.len() <= WORD_MAX && letters.iter().any(|&c| is_lower(c)) {
            words.extend(letters);
        }
    }
    if words.len() < MIN_WORD_LETTERS {
        return false;
    }
    let vowels = words.iter().filter(|&&c| is_vowel(c)).count();
    (vowels as f64) < MIN_VOWEL_SHARE * words.len() as f64
}

/// Whether a text layer does not match the text drawn (docling's is_broken_text_layer): its text, lines joined by
/// newlines. -> 'junk', 'junk-lines', 'latin', or None (also when unsure: too little text).
pub fn broken_text(text: &str) -> Option<&'static str> {
    let s = text.trim_matches(is_space);
    if s.chars().count() < MIN_CHARS {
        return None;
    }
    let lines: Vec<String> = split_lines(s).into_iter().map(without_bullet).collect();
    let chars: Vec<char> = lines.iter().flat_map(|l| l.chars().filter(|&c| !is_space(c)).collect::<Vec<_>>()).collect();
    if chars.is_empty() {
        return None;
    }
    if chars.iter().filter(|&&c| is_junk(c)).count() as f64 >= JUNK_SHARE * chars.len() as f64 {
        return Some("junk");
    }
    if lines.iter().filter(|l| has_replacement(l)).count() as f64 >= MIN_JUNK_LINES.max(JUNK_LINE_SHARE * lines.len() as f64) {
        return Some("junk-lines");
    }
    if wrong_latin(s) { Some("latin") } else { None }
}

/// Python's str.splitlines (as the JS split it: /\r\n|[\n\r\v\f\x1c\x1d\x1e\x85  ]/).
fn split_lines(s: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut start = 0;
    let b: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    while i < b.len() {
        let (at, c) = b[i];
        if c == '\r' && i + 1 < b.len() && b[i + 1].1 == '\n' {
            out.push(&s[start..at]);
            start = b[i + 1].0 + 1;
            i += 2;
            continue;
        }
        if matches!(c, '\n' | '\r' | '\u{0b}' | '\u{0c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}') {
            out.push(&s[start..at]);
            start = at + c.len_utf8();
        }
        i += 1;
    }
    out.push(&s[start..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junk_characters_break_a_layer() {
        assert_eq!(broken_text("\u{e001}\u{e002}\u{e003} \u{e004}\u{e005}\u{e006} \u{e007}\u{e008} more text here"), Some("junk"));
        assert_eq!(broken_text("SUPPLY AIR DUCT SCHEDULE AND NOTES"), None);
        assert_eq!(broken_text("short"), None, "too little to tell");
    }

    #[test]
    fn scrambled_capitals_read_as_no_words() {
        assert!(scrambled("QXZV WRTPLK MNBVC ZXCVB"));
        assert!(!scrambled("SUPPLY RETURN EXHAUST DIFFUSER"));
    }
}
