//! Reading the text of a page whatever state its text layer is in (fontdecode.js). Each font of the page gets a
//! decoder:
//!
//! - live: the font says what its characters are (a ToUnicode map, or a standard encoding): the reader's own
//!   characters;
//! - glyph: the text is "dead" - a subset TrueType font with no ToUnicode and a wrong encoding, the way a model's PDF
//!   export writes them. Such a font keeps the original glyph ids, so code -> glyph id (the font's own cmap) -> the
//!   glyph's name (the 'post' table when it has names, else the standard Macintosh order every Windows TrueType font
//!   starts with) -> the character. Exact, with no OCR. A font in an order of its own (the TrueType Roman fonts, a
//!   printer driver's) is read by the shift its own text proves (fontorder), worked out over every page the font is on
//!   (`orders`, kept by the set: a page read before its font was told is read again);
//! - none: neither reads (OCR's, not ported here).
//!
//! A glyph nothing names (past the standard 258, no names in the font) is looked up by the fingerprint of its outline
//! in the glyph library; still unknown, it reads as U+FFFD and its fingerprint is kept so the review can ask for it -
//! never invented.

use almosttakeoff_model::JsHypot;
use crate::fontorder::solve_order;
use crate::quality::{broken_text, scrambled, word_score};
use crate::tables::{STANDARD_MAC_CHARS, STANDARD_MAC_NAMES};
use crate::truetype::{read_font, simple_code_to_gid, Font, OrderedMap};
use crate::vocab::text_score;
use almosttakeoff_model::{Glyph, Pg};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock};

/// What a glyph nothing reads shows.
pub const UNKNOWN: &str = "\u{fffd}";

/// How a Type0 font's CIDs become glyph ids.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum CidToGid {
    #[default]
    None,
    Identity,
    Map(Vec<u16>),
}

/// A font as the file holds it (pdffonts.js): what the reader's own characters do not tell - whether a font carries
/// a ToUnicode map, and its embedded program with the original glyph ids.
#[derive(Clone, Debug, Default)]
pub struct RawFont {
    /// Its BaseFont name, subset tag and all.
    pub name: String,
    /// Its names (a Type0 font also by its descendant's).
    pub names: Vec<String>,
    /// 'TrueType', 'Type0', 'Type1', 'Type3', ...
    pub subtype: String,
    pub cid: bool,
    pub to_unicode: bool,
    /// The encoding's name, 'differences', or ''.
    pub encoding: String,
    pub symbolic: bool,
    pub program: Option<Vec<u8>>,
    /// 'FontFile2', 'FontFile3', 'FontFile'.
    pub program_kind: Option<String>,
    pub cid_to_gid: CidToGid,
    pub descendant: Option<String>,
}

/// The glyph library: a character for an outline fingerprint.
pub trait GlyphLib {
    fn get(&self, key: &str) -> Option<String>;
}

/// A character a person reads (not a control code, not a private-use or replacement character).
pub fn printable(u: &str) -> bool {
    !u.is_empty() && !u.chars().any(|c| matches!(c as u32, 0..=0x1f | 0x7f..=0x9f | 0xe000..=0xf8ff | 0xfffd))
}

static STD_BY_NAME: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let mut m = HashMap::new();
    for (i, n) in STANDARD_MAC_NAMES.iter().enumerate() {
        // (the first name wins, as a JS Map built in order keeps the last: the names are all different)
        m.insert(*n, STANDARD_MAC_CHARS[i]);
    }
    m
});

/// The character of a glyph name: standard names, uniXXXX, uXXXX(XX); None when the name does not say.
pub fn char_of_name(n: &str) -> Option<String> {
    if n.is_empty() {
        return None;
    }
    if n == "space" || n == "nbspace" || n == "uni00A0" {
        return Some(" ".into());
    }
    if let Some(c) = STD_BY_NAME.get(n) {
        return if c.is_empty() { None } else { Some(c.to_string()) };
    }
    let hex_at = |s: &str, min: usize, max: usize| -> Option<String> {
        let digits: String = s.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        if digits.len() < min {
            return None;
        }
        let take = digits.len().min(max);
        let rest = &s[take..];
        if !(rest.is_empty() || rest.starts_with('.')) {
            return None;
        }
        u32::from_str_radix(&digits[..take], 16).ok().and_then(char::from_u32).map(String::from)
    };
    if let Some(r) = n.strip_prefix("uni") {
        if let Some(c) = hex_at(r, 4, 4) {
            return Some(c);
        }
    }
    if let Some(r) = n.strip_prefix('u') {
        let digits: usize = r.chars().take_while(|c| c.is_ascii_hexdigit()).count();
        if (4..=6).contains(&digits) {
            if let Some(c) = hex_at(r, digits, digits) {
                return Some(c);
            }
        }
    }
    let base = n.split('.').next().unwrap_or("");
    if base != n { char_of_name(base) } else { None }
}

/// The text a run of glyphs reads in content order (a space where they do not touch), with `decode` per glyph.
fn run_text(glyphs: &[&Glyph], decode: &dyn Fn(&Glyph) -> Option<String>) -> String {
    let mut s = String::new();
    let mut prev: Option<&Glyph> = None;
    for g in glyphs {
        if let Some(p) = prev {
            let ex = p.x + p.dx * p.adv;
            let ey = p.y + p.dy * p.adv;
            if (g.x - ex).jhypot(g.y - ey) > 0.35 * p.size.max(1.0) {
                s.push(' ');
            }
        }
        match decode(g) {
            Some(c) => s.push_str(&c),
            None => s.push_str(UNKNOWN),
        }
        prev = Some(g);
    }
    s
}

/// Glyphs of a font's text that never told its order: it is read by the Mac order from then on.
const GIVE_UP: usize = 20000;

/// A font that names nothing, as its text over the set's pages has told it so far.
#[derive(Clone, Debug, Default)]
pub struct OrderEntry {
    pub key: String,
    pub k: Option<i32>,
    pub by: Option<&'static str>,
    pub uses: BTreeMap<u32, usize>,
    pub runs: Vec<Vec<Option<u32>>>,
    pub n: usize,
}

/// The orders of fonts that name nothing, shared by a set's pages.
pub type Orders = HashMap<String, OrderEntry>;

enum OrderSaid {
    Own { k: i32, by: &'static str, chars: HashMap<u32, Option<String>> },
    Mac,
    Pending(String),
}

fn glyph_code(g: &Glyph) -> Option<u32> {
    g.c.as_ref().and_then(|v| v.as_f64()).map(|v| v as u32)
}

fn subset_free(name: &str) -> &str {
    let b = name.as_bytes();
    if b.len() > 7 && b[6] == b'+' && b[..6].iter().all(|c| c.is_ascii_uppercase()) { &name[7..] } else { name }
}

fn order_of(orders: &mut Orders, name: &str, prog: &Font, glyphs: &[&Glyph], gid_of: &dyn Fn(u32) -> Option<u32>) -> OrderSaid {
    let key = format!("{}|{}", subset_free(name), prog.num_glyphs);
    let e = orders.entry(key.clone()).or_insert_with(|| OrderEntry { key: key.clone(), ..Default::default() });
    let mut prev: Option<&Glyph> = None;
    let mut run: Vec<Option<u32>> = vec![];
    for g in glyphs {
        let Some(gid) = glyph_code(g).and_then(gid_of) else { continue };
        if let Some(p) = prev {
            let ex = p.x + p.dx * p.adv;
            let ey = p.y + p.dy * p.adv;
            if (g.x - ex).jhypot(g.y - ey) > 0.35 * p.size.max(1.0) {
                run.push(None);
            }
        }
        run.push(Some(gid));
        *e.uses.entry(gid).or_insert(0) += 1;
        prev = Some(g);
    }
    if !run.is_empty() && e.k.is_none() {
        e.n += run.len();
        e.runs.push(run);
    }
    let bx = |gid: u32| prog.glyph_box(gid);
    let empty = |gid: u32| prog.glyph_empty(gid);
    if e.k.is_none() && e.n <= GIVE_UP {
        if let Some(s) = solve_order(&e.uses, &e.runs, &bx, &empty, None) {
            e.k = Some(s.k);
            e.by = Some(s.by);
            e.runs.clear();
        }
    }
    match e.k {
        None => {
            if e.n > GIVE_UP { OrderSaid::Mac } else { OrderSaid::Pending(key) }
        }
        Some(0) => OrderSaid::Mac,
        Some(k) => {
            let chars = solve_order(&e.uses, &[], &bx, &empty, Some(k)).and_then(|o| o.chars).unwrap_or_default();
            OrderSaid::Own { k, by: e.by.unwrap_or("before"), chars }
        }
    }
}

/// How a font's glyph ids are found from its codes.
enum GidOf {
    Simple(OrderedMap),
    Cid(CidToGid),
}
impl GidOf {
    fn get(&self, c: u32) -> Option<u32> {
        match self {
            GidOf::Simple(m) => m.get(c),
            GidOf::Cid(CidToGid::Map(m)) => m.get(c as usize).map(|&g| g as u32),
            GidOf::Cid(_) => Some(c),
        }
    }
}

/// A font's glyphs read by their ids.
struct GlyphReader {
    prog: Arc<Font>,
    gid_of: GidOf,
    named: bool,
    own: Option<HashMap<u32, Option<String>>>,
}

impl GlyphReader {
    /// The character of a glyph and, when the glyph library gave it, its fingerprint.
    fn read(&self, g: &Glyph, lib: Option<&dyn GlyphLib>) -> (Option<String>, Option<String>) {
        let Some(gid) = glyph_code(g).and_then(|c| self.gid_of.get(c)) else { return (None, None) };
        if gid >= self.prog.num_glyphs {
            return (None, None);
        }
        if self.named {
            if let Some(c) = self.prog.post_names.as_ref().and_then(|n| n.get(gid as usize)).and_then(|n| char_of_name(n)) {
                return (Some(c), None);
            }
        } else if let Some(own) = &self.own {
            if let Some(Some(c)) = own.get(&gid) {
                return (Some(c.clone()), None);
            }
        } else if gid < 258 {
            let c = if gid == 3 { " " } else { STANDARD_MAC_CHARS[gid as usize] };
            if !c.is_empty() {
                return (Some(c.to_string()), None);
            }
        }
        let k = self.prog.outline_key(gid);
        match (k, lib) {
            (Some(k), Some(lib)) => match lib.get(&k) {
                Some(c) if !c.is_empty() => (Some(c), Some(k)),
                _ => (None, None),
            },
            _ => (None, None),
        }
    }
    fn key(&self, g: &Glyph) -> Option<String> {
        let gid = glyph_code(g).and_then(|c| self.gid_of.get(c))?;
        self.prog.outline_key(gid)
    }
}

/// How a decoder reads a glyph.
#[derive(Clone, Copy, Debug, PartialEq)]
enum CharKind {
    /// The reader's character (a glyph id where it gives none).
    Live,
    /// The glyph id (a space for a space code).
    Glyph,
}

/// A font's decoder.
pub struct Decoder {
    /// 'live', 'glyph' or 'none'.
    pub mode: &'static str,
    pub name: String,
    pub score: f64,
    pub glyphs: usize,
    /// Read by its own order: (k, how it was told).
    pub order: Option<(i32, &'static str)>,
    /// The key of an order not told yet.
    pub pending: Option<String>,
    /// Its character map does not match its letters: read by its glyphs.
    pub wrong_map: bool,
    reader: Option<GlyphReader>,
    kind: CharKind,
}

fn live(g: &Glyph) -> Option<String> {
    if printable(&g.u) {
        Some(g.u.clone())
    } else if g.sp {
        Some(" ".into())
    } else {
        None
    }
}

impl Decoder {
    /// The character of a glyph (None: nothing reads it) and its library key when the library read it.
    pub fn char_lib(&self, g: &Glyph, lib: Option<&dyn GlyphLib>) -> (Option<String>, Option<String>) {
        match self.kind {
            CharKind::Live => {
                if let Some(c) = live(g) {
                    return (Some(c), None);
                }
                match &self.reader {
                    Some(r) => r.read(g, lib),
                    None => (None, None),
                }
            }
            CharKind::Glyph => {
                let (c, k) = match &self.reader {
                    Some(r) => r.read(g, lib),
                    None => (None, None),
                };
                if c.is_some() {
                    return (c, k);
                }
                (if g.sp { Some(" ".into()) } else { None }, None)
            }
        }
    }
    /// The outline fingerprint of a glyph (to learn an unknown one).
    pub fn key(&self, g: &Glyph) -> Option<String> {
        self.reader.as_ref().and_then(|r| r.key(g))
    }
}

/// What makeDecoders keeps across a set's pages.
#[derive(Default)]
pub struct DecodeCache {
    /// Parsed font programs, by the raw font's identity.
    pub programs: HashMap<usize, Option<Arc<Font>>>,
    /// The orders of fonts that name nothing.
    pub orders: Orders,
}

/// The decoders of a page's fonts. pg: the page read (its glyphs and fonts); raw: the page's fonts as the file holds
/// them, by loaded name. -> loaded name -> decoder.
pub fn make_decoders(pg: &Pg, raw: &HashMap<String, Arc<RawFont>>, lib: Option<&dyn GlyphLib>, cache: &mut DecodeCache, use_orders: bool) -> BTreeMap<String, Decoder> {
    let mut by_font: HashMap<&str, Vec<&Glyph>> = HashMap::new();
    for g in &pg.glyphs {
        by_font.entry(g.f.as_str()).or_default().push(g);
    }
    let mut out = BTreeMap::new();
    for (ln, fo) in &pg.fonts {
        let glyphs: Vec<&Glyph> = by_font.get(ln.as_str()).cloned().unwrap_or_default();
        let info = raw.get(ln);
        let mut reader: Option<GlyphReader> = None;
        let mut order: Option<OrderSaid> = None;
        if let Some(info) = info {
            if info.program.is_some() && info.program_kind.as_deref() == Some("FontFile2") {
                let id = Arc::as_ptr(info) as usize;
                let prog = cache.programs.entry(id).or_insert_with(|| read_font(info.program.as_deref().unwrap_or(&[]), &STANDARD_MAC_NAMES).map(Arc::new)).clone();
                if let Some(prog) = prog {
                    let gid_of = if info.cid { GidOf::Cid(info.cid_to_gid.clone()) } else { GidOf::Simple(simple_code_to_gid(&prog)) };
                    let named = prog.post_format == Some(2.0) && prog.post_names.is_some();
                    // a font with no names: its own order when its text tells one (else the Mac order)
                    if !named && !info.to_unicode && prog.has_glyf && use_orders && !glyphs.is_empty() {
                        order = Some(order_of(&mut cache.orders, &fo.name, &prog, &glyphs, &|c| gid_of.get(c)));
                    }
                    let own = match &order {
                        Some(OrderSaid::Own { chars, .. }) => Some(chars.clone()),
                        _ => None,
                    };
                    reader = Some(GlyphReader { prog, gid_of, named, own });
                }
            }
        }
        let has_own = matches!(order, Some(OrderSaid::Own { .. }));
        let glyph_fn = |g: &Glyph| reader.as_ref().and_then(|r| r.read(g, lib).0);
        let (mode, kind, score, wrong_map);
        if info.is_some_and(|i| i.to_unicode) || reader.is_none() {
            // the font names its characters (or nothing else can be read): the reader's characters; a dead one falls
            // to its glyph
            let char_fn = |g: &Glyph| live(g).or_else(|| glyph_fn(g));
            let (s, toks) = text_score(&run_text(&glyphs, &char_fn));
            let mut m = "live";
            let mut k = CharKind::Live;
            let mut sc = s;
            let mut wm = false;
            if reader.is_none() && !glyphs.is_empty() && toks >= 3 && s < 0.15 {
                m = "none";
            }
            // a character map that is there but does not match the letters drawn, while the font's own glyphs read:
            // read by its glyphs, exact (judged by its words of four characters or more)
            if reader.is_some() && !glyphs.is_empty() {
                let layer = run_text(&glyphs, &live);
                if broken_text(&layer).is_some() || scrambled(&layer) {
                    let own = run_text(&glyphs, &|g| glyph_fn(g).or_else(|| g.sp.then(|| " ".to_string())));
                    let (a, _) = word_score(&layer);
                    let (b, bt) = word_score(&own);
                    if broken_text(&own).is_none() && bt >= 3 && b >= 0.5 && b >= a + 0.3 {
                        m = "glyph";
                        k = CharKind::Glyph;
                        sc = text_score(&own).0;
                        wm = true;
                    }
                }
            }
            mode = m;
            kind = k;
            score = sc;
            wrong_map = wm;
        } else {
            let (a, at) = text_score(&run_text(&glyphs, &live));
            let (b, bt) = text_score(&run_text(&glyphs, &glyph_fn));
            // the glyph ids read better (or the reader gives control codes): the glyphs; a tie keeps the reader's. A
            // font whose own order its text proved reads by its glyphs
            let mut m;
            let sc;
            if has_own || b > a || (b == a && glyphs.iter().any(|g| !printable(&g.u) && !g.sp)) {
                m = "glyph";
                kind = CharKind::Glyph;
                sc = b;
            } else {
                m = "live";
                kind = CharKind::Live;
                sc = a;
            }
            if !has_own && !glyphs.is_empty() && at.max(bt) >= 3 && sc < 0.15 {
                m = "none";
            }
            mode = m;
            score = sc;
            wrong_map = false;
        }
        let (ord, pending) = match order {
            Some(OrderSaid::Own { k, by, .. }) => (Some((k, by)), None),
            Some(OrderSaid::Pending(key)) => (None, Some(key)),
            _ => (None, None),
        };
        out.insert(ln.clone(), Decoder { mode, name: fo.name.clone(), score, glyphs: glyphs.len(), order: ord, pending, wrong_map, reader, kind });
    }
    out
}

/// Every glyph of a page with its character: g.ch (U+FFFD when unknown), g.key (the outline fingerprint of an
/// unknown); g.lib (its fingerprint) when the glyph library gave the character.
pub fn decode_glyphs(pg: &mut Pg, decoders: &BTreeMap<String, Decoder>, lib: Option<&dyn GlyphLib>) {
    for g in pg.glyphs.iter_mut() {
        let d = decoders.get(&g.f);
        let (c, k) = match d {
            Some(d) => d.char_lib(g, lib),
            None => (None, None),
        };
        g.lib = k;
        match c {
            Some(c) => {
                g.ch = c;
                g.key = None;
            }
            None => {
                g.ch = UNKNOWN.into();
                g.key = d.and_then(|d| d.key(g));
            }
        }
    }
}

/// The font of a page a reader named (its font object's name: the BaseFont, subset tag and all), as pdffonts.js
/// fontByName: the same subset tag + family, or a name one starts with.
pub fn font_by_name<'a>(fonts: &'a [(String, Arc<RawFont>)], name: &str) -> Option<&'a Arc<RawFont>> {
    if name.is_empty() {
        return None;
    }
    if let Some((_, f)) = fonts.iter().find(|(k, _)| k == name) {
        return Some(f);
    }
    let b = name.as_bytes();
    if b.len() > 7 && b[6] == b'+' && b[..6].iter().all(|c| c.is_ascii_uppercase()) {
        let tag = &name[..7];
        if let Some((_, f)) = fonts.iter().find(|(k, _)| k.starts_with(tag)) {
            return Some(f);
        }
    }
    fonts.iter().find(|(k, _)| k.starts_with(name) || name.starts_with(k.as_str())).map(|(_, f)| f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_their_characters() {
        assert_eq!(char_of_name("A").as_deref(), Some("A"));
        assert_eq!(char_of_name("Oslash").as_deref(), Some("Ø"));
        assert_eq!(char_of_name("uni00B0").as_deref(), Some("°"));
        assert_eq!(char_of_name("u2205").as_deref(), Some("∅"));
        assert_eq!(char_of_name("A.sc").as_deref(), Some("A"));
        assert_eq!(char_of_name(".notdef"), None);
        assert_eq!(char_of_name("glyph123"), None, "a name that says nothing reads nothing");
    }

    #[test]
    fn printable_leaves_out_control_and_private_use() {
        assert!(printable("A"));
        assert!(printable("-"));
        assert!(!printable("\u{1}"));
        assert!(!printable("\u{e001}"));
        assert!(!printable(UNKNOWN));
        assert!(!printable(""));
    }
}
