//! The glyph library (fontlearn.js and the app's glyphs.json store): a glyph no font of a set names (past the standard
//! 258, no 'post' names) is known by its outline's fingerprint; the library keeps the character for it - taught once by
//! hand in the review, or learned from the same font installed on the PC (its own Unicode cmap names that glyph). A
//! character taught wrong is forgotten again (the glyph then reads as unknown, to be taught once more).
//!
//! The store is the app's own file, read and written in its shape: one JSON object, fingerprint -> character
//! (`{"1a2b3c4d": "Σ"}`), written with one space of indent through a temporary file (never half a file). The app keeps
//! it as `%APPDATA%\JDCAD\jdtakeoff\glyphs.json` on Windows ([`default_path`]).

use crate::decode::{printable, GlyphLib};
use crate::tables::STANDARD_MAC_NAMES;
use crate::truetype::read_font;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The glyph library.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlyphStore {
    /// fingerprint -> character, in the order they were taught
    entries: Vec<(String, String)>,
    path: Option<PathBuf>,
}

/// Where the app keeps its glyph library: %APPDATA%\JDCAD\jdtakeoff\glyphs.json (Windows), else the user's config
/// folder (~/.config/JDCAD/jdtakeoff/glyphs.json).
pub fn default_path() -> Option<PathBuf> {
    if let Some(a) = std::env::var_os("APPDATA") {
        return Some(PathBuf::from(a).join("JDCAD").join("jdtakeoff").join("glyphs.json"));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("JDCAD").join("jdtakeoff").join("glyphs.json"))
}

/// A fingerprint the library keeps: eight hex digits.
fn good_key(k: &str) -> bool {
    k.len() == 8 && k.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
/// A character the library keeps: one to four UTF-16 units (a letter, a ligature written out).
fn good_char(v: &str) -> bool {
    let n = v.encode_utf16().count();
    (1..=4).contains(&n)
}

impl GlyphStore {
    /// An empty library kept nowhere.
    pub fn new() -> Self {
        Self::default()
    }

    /// The library in a file (an empty one when the file is not there or does not read).
    pub fn open(path: impl AsRef<Path>) -> Self {
        let p = path.as_ref().to_path_buf();
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        let mut s = Self::from_json(&text);
        s.path = Some(p);
        s
    }

    /// The library from its JSON text (a byte-order mark allowed; anything that is not a fingerprint and its character
    /// left out).
    pub fn from_json(text: &str) -> Self {
        let t = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut entries = vec![];
        if let Ok(serde_json::Value::Object(m)) = serde_json::from_str::<serde_json::Value>(t) {
            for (k, v) in m {
                if let serde_json::Value::String(c) = v {
                    entries.push((k, c));
                }
            }
        }
        GlyphStore { entries, path: None }
    }

    /// The library as the app writes it.
    pub fn to_json(&self) -> String {
        let mut m = serde_json::Map::new();
        for (k, v) in &self.entries {
            m.insert(k.clone(), serde_json::Value::String(v.clone()));
        }
        let mut buf = vec![];
        let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
        serde::Serialize::serialize(&serde_json::Value::Object(m), &mut ser).expect("a map of strings");
        String::from_utf8(buf).expect("JSON is UTF-8")
    }

    /// The file it is kept in.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The character the library keeps for a fingerprint.
    pub fn char_of(&self, key: &str) -> Option<&str> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// Teaches characters (fingerprint -> character): each one kept when it is a fingerprint and a character of one to
    /// four units; a fingerprint taught again takes its new character. -> how many went in.
    pub fn add<'a>(&mut self, entries: impl IntoIterator<Item = (&'a str, &'a str)>) -> usize {
        let mut n = 0;
        for (k, v) in entries {
            if !good_key(k) || !good_char(v) {
                continue;
            }
            match self.entries.iter_mut().find(|(e, _)| e == k) {
                Some(e) => e.1 = v.to_string(),
                None => self.entries.push((k.to_string(), v.to_string())),
            }
            n += 1;
        }
        n
    }

    /// Forgets the characters of fingerprints taught wrong. -> how many were taken out.
    pub fn remove<'a>(&mut self, keys: impl IntoIterator<Item = &'a str>) -> usize {
        let keys: HashSet<&str> = keys.into_iter().collect();
        let before = self.entries.len();
        self.entries.retain(|(k, _)| !keys.contains(k.as_str()));
        before - self.entries.len()
    }

    /// Writes the library to its file (through a temporary file and a rename).
    pub fn save(&self) -> std::io::Result<()> {
        let Some(p) = &self.path else { return Err(std::io::Error::other("the glyph library is kept in no file")) };
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = p.with_extension(format!("json.{}.tmp", std::process::id()));
        std::fs::write(&tmp, self.to_json())?;
        std::fs::rename(&tmp, p)
    }
}

impl GlyphLib for GlyphStore {
    fn get(&self, key: &str) -> Option<String> {
        self.char_of(key).map(String::from)
    }
}

/// A font's name for matching: no subset tag, no style separators, no foundry endings ("MT", "PS", "Std", "Pro"),
/// lower case.
pub fn font_name_key(name: &str) -> String {
    let b = name.as_bytes();
    let n = if b.len() >= 7 && b[6] == b'+' && b[..6].iter().all(|c| c.is_ascii_uppercase()) { &name[7..] } else { name };
    let mut t: String = n.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect();
    for end in ["mt", "ps", "std", "pro"] {
        if let Some(s) = t.strip_suffix(end) {
            t = s.to_string();
            break;
        }
    }
    for end in ["regular", "roman", "book"] {
        if let Some(s) = t.strip_suffix(end) {
            t = s.to_string();
            break;
        }
    }
    t
}

/// An installed font file and the names it gives itself.
#[derive(Clone, Debug, PartialEq)]
pub struct InstalledFont {
    pub path: PathBuf,
    pub names: Vec<String>,
}

/// The installed fonts to read for a set's fonts: those whose own names match one of `set_fonts` (BaseFont names),
/// at most `max`, in the order given.
pub fn match_fonts(set_fonts: &[&str], candidates: &[InstalledFont], max: usize) -> Vec<PathBuf> {
    let want: HashSet<String> = set_fonts.iter().map(|n| font_name_key(n)).filter(|k| !k.is_empty()).collect();
    let mut out = vec![];
    for c in candidates {
        if c.names.iter().any(|n| want.contains(&font_name_key(n))) {
            out.push(c.path.clone());
        }
        if out.len() >= max {
            break;
        }
    }
    out
}

/// The names a TrueType / OpenType font gives itself (family, full name, PostScript name) from its 'name' table.
pub fn sfnt_names(bytes: &[u8]) -> Vec<String> {
    let u16at = |o: usize| -> Option<u16> { Some(((*bytes.get(o)? as u16) << 8) | *bytes.get(o + 1)? as u16) };
    let u32at = |o: usize| -> Option<u32> { Some(((u16at(o)? as u32) << 16) | u16at(o + 2)? as u32) };
    let mut out: Vec<String> = vec![];
    let Some(tag) = u32at(0) else { return out };
    if tag != 0x0001_0000 && tag != 0x4f54_544f && tag != 0x7472_7565 {
        return out;
    }
    let n = u16at(4).unwrap_or(0) as usize;
    if n == 0 || n > 200 {
        return out;
    }
    let mut table = None;
    for i in 0..n {
        let r = 12 + i * 16;
        if bytes.get(r..r + 4) == Some(b"name") {
            table = u32at(r + 8).zip(u32at(r + 12)).map(|(o, l)| (o as usize, l as usize));
            break;
        }
    }
    let Some((off, len)) = table else { return out };
    if len < 6 || len > 1024 * 1024 {
        return out;
    }
    let Some(t) = bytes.get(off..(off + len).min(bytes.len())) else { return out };
    let tu16 = |o: usize| -> Option<u16> { Some(((*t.get(o)? as u16) << 8) | *t.get(o + 1)? as u16) };
    let count = tu16(2).unwrap_or(0) as usize;
    let strings = tu16(4).unwrap_or(0) as usize;
    for i in 0..count {
        let r = 6 + i * 12;
        if r + 12 > t.len() {
            break;
        }
        let (platform, enc, id, l, o) = (tu16(r).unwrap(), tu16(r + 2).unwrap(), tu16(r + 6).unwrap(), tu16(r + 8).unwrap() as usize, tu16(r + 10).unwrap() as usize);
        if ![1, 4, 6].contains(&id) || strings + o + l > t.len() {
            continue;
        }
        let raw = &t[strings + o..strings + o + l];
        let s = if platform == 3 && (enc == 1 || enc == 0 || enc == 10) {
            String::from_utf16_lossy(&raw.chunks(2).filter(|p| p.len() == 2).map(|p| ((p[0] as u16) << 8) | p[1] as u16).collect::<Vec<_>>())
        } else if platform == 1 && enc == 0 {
            raw.iter().map(|&c| c as char).collect()
        } else {
            continue;
        };
        let s = s.replace('\0', "").trim().to_string();
        if !s.is_empty() && !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// The characters of glyph fingerprints `keys`, read from installed fonts (their bytes): only fingerprints a font both
/// draws the same way and names through its Unicode cmap (the lowest code point wins). -> fingerprint -> character.
pub fn learn_glyphs(keys: &[&str], fonts: &[Vec<u8>]) -> HashMap<String, String> {
    let want: HashSet<&str> = keys.iter().copied().filter(|k| !k.is_empty()).collect();
    let mut out: HashMap<String, String> = HashMap::new();
    if want.is_empty() {
        return out;
    }
    for bytes in fonts {
        let Some(font) = read_font(bytes, &STANDARD_MAC_NAMES) else { continue };
        if !font.has_glyf {
            continue;
        }
        // the character of each glyph from the font's Unicode cmaps
        let mut chars: Vec<(u32, String)> = vec![];
        let mut at: HashMap<u32, usize> = HashMap::new();
        for c in font.cmaps.iter().filter(|c| (c.platform == 3 && (c.encoding == 1 || c.encoding == 10)) || c.platform == 0) {
            for (code, gid) in c.map.iter() {
                if (0xd800..=0xdfff).contains(&code) {
                    continue;
                }
                let Some(ch) = char::from_u32(code) else { continue };
                let s = ch.to_string();
                if !printable(&s) {
                    continue;
                }
                match at.get(&gid) {
                    Some(&i) => {
                        if code < chars[i].1.chars().next().map(|c| c as u32).unwrap_or(u32::MAX) {
                            chars[i].1 = s;
                        }
                    }
                    None => {
                        at.insert(gid, chars.len());
                        chars.push((gid, s));
                    }
                }
            }
        }
        for (gid, ch) in chars {
            if let Some(k) = font.outline_key(gid) {
                if k != "empty" && want.contains(k.as_str()) && !out.contains_key(&k) {
                    out.insert(k, ch);
                }
            }
        }
        if out.len() == want.len() {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_names_match_however_they_are_written() {
        assert_eq!(font_name_key("ABCDEF+ArialNarrow-Bold"), font_name_key("Arial Narrow Bold"));
        assert_eq!(font_name_key("Arial,BoldMT"), font_name_key("Arial Bold"));
        assert_eq!(font_name_key("AAAAAA+TestSans"), "testsans");
        let c = vec![InstalledFont { path: "a".into(), names: vec!["Arial".into()] }, InstalledFont { path: "b".into(), names: vec!["TestSans".into(), "TestSans Regular".into()] }];
        assert_eq!(match_fonts(&["AAAAAA+TestSans"], &c, 6), vec![PathBuf::from("b")]);
        assert!(match_fonts(&["X+Nothing"], &c, 6).is_empty());
    }

    #[test]
    fn the_store_keeps_good_entries_and_forgets_on_request() {
        let mut s = GlyphStore::from_json("\u{feff}{\"0a1b2c3d\": \"Σ\", \"bad\": \"x\", \"11112222\": 5}");
        assert_eq!(s.char_of("0a1b2c3d"), Some("Σ"));
        assert_eq!(s.add([("deadbeef", "Ø"), ("NOTHEX00", "a"), ("12345678", ""), ("abcdef01", "toolong")]), 1);
        assert_eq!(GlyphLib::get(&s, "deadbeef").as_deref(), Some("Ø"));
        assert_eq!(s.remove(["0a1b2c3d"]), 1);
        assert!(s.char_of("0a1b2c3d").is_none());
        let back = GlyphStore::from_json(&s.to_json());
        assert_eq!(back.char_of("deadbeef"), Some("Ø"));
        assert!(s.to_json().starts_with("{\n \""), "one space of indent, as the app writes it");
    }
}
