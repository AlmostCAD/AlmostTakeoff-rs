//! A page's text layer judged (textlayer.js, the page-level parts): the fonts whose text layer is broken or only
//! suspect (set aside, their places for OCR - not ported here), and which way the sheet's text runs (a sheet drawn
//! turned on its page is read upright: pdfread's turn_page).

use crate::words::{build_words, WordOpts};
use almosttakeoff_fonts::quality::{broken_text, scrambled};
use almosttakeoff_fonts::Decoder;
use almosttakeoff_model::{Glyph, Pg};
use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

/// A sheet number's shape (sheets.js SHEET_NO).
pub static SHEET_NO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[A-Z]{1,3}[-.]?\d{1,4}(?:\.\d{1,2})?[A-Z]?)$").unwrap());

/// A font must write this many words of two characters or more to be judged.
const MIN_WORDS: usize = 3;

/// A line of a judged font: where it is drawn.
#[derive(Clone, Debug)]
pub struct LayerLine {
    pub t: String,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub size: f64,
    pub ang: f64,
}

/// A font whose text layer is broken (or only suspect).
#[derive(Clone, Debug)]
pub struct LayerFont {
    pub font: String,
    pub name: String,
    pub inv: bool,
    /// 'junk', 'junk-lines', 'latin' or 'none'.
    pub why: &'static str,
    pub broken: bool,
    /// Its glyphs (indices into pg.glyphs).
    pub glyphs: Vec<usize>,
    pub lines: Vec<LayerLine>,
}

/// The fonts of a page whose text layer is broken (or only suspect), judged on what was read: a font read by its own
/// glyphs is exact and left alone; a glyph the glyph library can learn (it has an outline key) is no junk.
pub fn layer_fonts(pg: &Pg, decoders: &BTreeMap<String, Decoder>) -> Vec<LayerFont> {
    let mut groups: Vec<((String, bool), Vec<usize>)> = vec![];
    let mut at: HashMap<(String, bool), usize> = HashMap::new();
    for (i, g) in pg.glyphs.iter().enumerate() {
        if !(g.size > 0.0) {
            continue;
        }
        let k = (g.f.clone(), g.inv);
        let j = *at.entry(k.clone()).or_insert_with(|| {
            groups.push((k, vec![]));
            groups.len() - 1
        });
        groups[j].1.push(i);
    }
    let mut out = vec![];
    for ((f, inv), idx) in groups {
        let Some(d) = decoders.get(&f) else { continue };
        if d.mode == "glyph" {
            continue;
        }
        let gs: Vec<Glyph> = idx.iter().map(|&i| {
            let mut g = pg.glyphs[i].clone();
            if g.ch == "\u{fffd}" && g.key.is_some() {
                g.ch = "#".into();
            }
            g
        }).collect();
        let (words, lines) = build_words(&gs, WordOpts::default());
        if words.iter().filter(|w| w.t.trim().chars().count() >= 2).count() < MIN_WORDS {
            continue;
        }
        let text = lines.iter().map(|l| l.t.as_str()).collect::<Vec<_>>().join("\n");
        let why = broken_text(&text).or_else(|| (d.mode == "none" || scrambled(&text)).then_some("none"));
        let Some(why) = why else { continue };
        out.push(LayerFont {
            font: f,
            name: d.name.clone(),
            inv,
            why,
            broken: why != "none",
            glyphs: idx,
            lines: lines.iter().map(|l| LayerLine { t: l.t.clone(), x0: l.x0, y0: l.y0, x1: l.x1, y1: l.y1, size: l.size, ang: l.ang }).collect(),
        });
    }
    out
}

/// A page needs this many glyphs of text to tell which way it runs.
const TURN_MIN: usize = 40;

/// Which way a page's text runs: (the turn that reads it left to right, glyphs counted, share). None: too little text.
/// A sheet drawn turned is told by most of its text running one other way (60% or more, three times what runs left to
/// right) and its sheet number with it.
pub fn text_turn(pg: &Pg, skip: &HashSet<usize>) -> Option<(f64, usize, f64)> {
    let q_of = |dx: f64, dy: f64| -> i64 {
        let a = (dy.atan2(dx) * 180.0) / std::f64::consts::PI;
        let q = (a / 90.0 + 0.5).floor();
        if (a - 90.0 * q).abs() > 10.0 { -1 } else { ((q as i64 % 4) + 4) % 4 }
    };
    let mut n = [0usize; 4];
    let glyphs: Vec<&Glyph> = pg.glyphs.iter().enumerate().filter(|(i, _)| !skip.contains(i)).map(|(_, g)| g).collect();
    for g in &glyphs {
        if !(g.size > 0.0) || g.sp || g.ch.trim().is_empty() {
            continue;
        }
        let q = q_of(g.dx, g.dy);
        if q >= 0 {
            n[q as usize] += 1;
        }
    }
    let total: usize = n.iter().sum();
    if total < TURN_MIN {
        return None;
    }
    let mx = *n.iter().max().unwrap();
    let best = n.iter().position(|&v| v == mx).unwrap();
    let upright = (0.0, total, n[0] as f64 / total as f64);
    if best == 0 || (n[best] as f64) < 0.6 * total as f64 || n[best] < 3 * n[0] {
        return Some(upright);
    }
    // its sheet number: the biggest word shaped like one (a letter and a digit)
    let read: Vec<Glyph> = glyphs.iter().filter(|g| !g.ch.is_empty() && g.ch != "\u{fffd}").map(|g| (*g).clone()).collect();
    let (words, _) = build_words(&read, WordOpts::default());
    let mut nums: Vec<_> = words.iter().filter(|w| SHEET_NO.is_match(&w.t) && w.t.chars().any(|c| c.is_ascii_digit()) && w.t.chars().any(|c| c.is_ascii_uppercase())).collect();
    crate::jsort::js_sort(&mut nums, |a, b| b.size - a.size);
    if let Some(w) = nums.first() {
        if q_of(w.dx, w.dy) != best as i64 {
            return Some(upright);
        }
    }
    Some((90.0 * best as f64, total, n[best] as f64 / total as f64))
}
