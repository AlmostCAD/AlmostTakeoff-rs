//! Air device tags on a plan (tags.js): the diamond with the device's letter in it, the cfm beside it, "TYP n" when
//! one tag stands for n alike devices, and the leader line from the diamond to the device; tags that write a type over
//! a bar or in an oval; cfm labels alone; linking tags to devices.

use almosttakeoff_model::JsHypot;
use crate::{Device, Tag, TextRef, TypeInfo};
use almosttakeoff_geom::SegIndex;
use almosttakeoff_model::{Line, Path, Pt, Seg, Word};
use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

static LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]{1,2}\d{0,2}$").unwrap());
pub(crate) static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{1,2}(,\d{3})+$|^\d{2,5}$").unwrap());
static TYPICAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\(?TYP(?:ICAL|\.)?\s*(?:OF\s*)?(\d{1,2})\)?\.?$").unwrap());
static TYP_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\(?TYP(?:ICAL|\.)?(?:\.?OF)?$").unwrap());
static TYP_BARE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\(?TYP(?:ICAL|\.)?\s*(?:OF)?$").unwrap());
static BAR_TYPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]{1,3}\d{0,2}-\d{1,3}[A-Z]?$").unwrap());
static RING_TYPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]{1,3}\d{1,2}[A-Z]?(?:-\d{1,3}[A-Z]?)?$").unwrap());
static EQUIPMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:CAV|VAV|FPB|TU|FCU|FC|AHU|RTU|ACU|ACCU|CU|HP|EF|SF|RF|TF|UH|CUH|HUH|DH|ERV|HRV|MAU|DOAS|P|B|ET|AS|HX|WH)-").unwrap());
static CFM_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{2,5}|\d{1,2},\d{3})\s*CFM$").unwrap());
static SIZE_TYPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^(\d{1,3})\s*["']?\s*[X×]\s*(\d{1,3})\s*["']?\s+([A-Z]{1,3}\d{0,2})$"#).unwrap());
static DASH_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]{1,5}-\d{1,3}[A-Z]?$").unwrap());
static HEAD_TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[|\]\[.,;:]+$").unwrap());
static HEAD_MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\((?:E|N|R|EX|NEW)\)$").unwrap());
static OED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bOED\b|OPEN[\s-]*END").unwrap());
static TRAIL_JUNK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Z0-9 ()]+$").unwrap());
static N12: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{1,2}\b").unwrap());
static N12_TYP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{1,2}\)?\.?$").unwrap());

fn ang0(a: f64) -> bool {
    a % 360.0 == 0.0
}

fn num_of(t: &str) -> f64 {
    t.replace(',', "").parse().unwrap_or(f64::NAN)
}

/// JS parseInt of a leading number.
fn parse_int(t: &str) -> f64 {
    let d: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    d.parse().unwrap_or(f64::NAN)
}

struct Diamond {
    cx: f64,
    cy: f64,
    r: f64,
    sides: Vec<usize>,
}

/// The diamond around a word: its centre and half width, or None.
fn diamond_around(w: &Word, segs: &[Seg], index: &SegIndex) -> Option<Diamond> {
    let s = w.size;
    let ids = index.query(w.cx - 1.8 * s, w.cy - 1.8 * s, w.cx + 1.8 * s, w.cy + 1.8 * s);
    let (mut p, mut q) = (vec![], vec![]); // (seg index, k, L)
    for i in ids {
        let g = &segs[i];
        let (dx, dy) = (g.x2 - g.x1, g.y2 - g.y1);
        let l = dx.jhypot(dy);
        if l < 0.35 * s {
            continue;
        }
        if (dx.abs() - dy.abs()).abs() / l > 0.14 {
            continue;
        }
        if dx * dy < 0.0 {
            p.push((i, (g.x1 + g.y1 + g.x2 + g.y2) / 2.0, l));
        } else {
            q.push((i, (g.x1 - g.y1 + g.x2 - g.y2) / 2.0, l));
        }
    }
    let levels = |list: &[(usize, f64, f64)], k0: f64, sign: f64| {
        let mut ks: Vec<f64> = vec![];
        for &(_, k, _) in list {
            let d = sign * (k - k0);
            if d < 0.5 * s || d > 1.7 * s {
                continue;
            }
            if !ks.iter().any(|x| (x - k).abs() < 0.6) {
                ks.push(k);
            }
        }
        ks
    };
    let (u0, v0) = (w.cx + w.cy, w.cx - w.cy);
    let (u_hi, u_lo, v_hi, v_lo) = (levels(&p, u0, 1.0), levels(&p, u0, -1.0), levels(&q, v0, 1.0), levels(&q, v0, -1.0));
    let on_d = |x: f64, y: f64, cx: f64, cy: f64, r: f64| ((x - cx).abs() + (y - cy).abs() - r).abs() < 0.08 * r + 0.5;
    let mut best: Option<(Diamond, f64)> = None;
    for &uh in &u_hi {
        for &ul in &u_lo {
            for &vh in &v_hi {
                for &vl in &v_lo {
                    let (ru, rv) = ((uh - ul) / 2.0, (vh - vl) / 2.0);
                    if (ru - rv).abs() > 0.15 * ru.max(rv) {
                        continue;
                    }
                    let r = (ru + rv) / 2.0;
                    let (um, vm) = ((uh + ul) / 2.0, (vh + vl) / 2.0);
                    let (cx, cy) = ((um + vm) / 2.0, (um - vm) / 2.0);
                    if r < 0.6 * s || r > 1.6 * s || (cx - w.cx).jhypot(cy - w.cy) > 0.45 * s {
                        continue;
                    }
                    let mut sides = vec![];
                    let mut on = 0.0;
                    for (list, lines) in [(&p, [uh, ul]), (&q, [vh, vl])] {
                        for &(gi, k, l) in list.iter() {
                            if !lines.iter().any(|c| (c - k).abs() < 0.6) {
                                continue;
                            }
                            let g = &segs[gi];
                            if !on_d(g.x1, g.y1, cx, cy, r) || !on_d(g.x2, g.y2, cx, cy, r) {
                                continue;
                            }
                            sides.push(gi);
                            on += l;
                        }
                    }
                    let share = on / (4.0 * r * std::f64::consts::SQRT_2);
                    if share >= 0.6 && best.as_ref().is_none_or(|b| share > b.1) {
                        best = Some((Diamond { cx, cy, r, sides }, share));
                    }
                }
            }
        }
    }
    best.map(|b| b.0)
}

/// The leader from a diamond: pieces leaving its outline, followed end to end -> its far end.
fn leader_of(d: &Diamond, segs: &[Seg], index: &SegIndex, max_hops: usize) -> Option<Pt> {
    let on_outline = |x: f64, y: f64| ((x - d.cx).abs() + (y - d.cy).abs() - d.r).abs() < 1.2;
    let sides: HashSet<usize> = d.sides.iter().copied().collect();
    let mut start: Option<(usize, f64, Pt)> = None;
    for i in index.query(d.cx - d.r - 2.0, d.cy - d.r - 2.0, d.cx + d.r + 2.0, d.cy + d.r + 2.0) {
        if sides.contains(&i) {
            continue;
        }
        let g = &segs[i];
        let l = (g.x2 - g.x1).jhypot(g.y2 - g.y1);
        if l < 2.0 {
            continue;
        }
        let (a, b) = (on_outline(g.x1, g.y1), on_outline(g.x2, g.y2));
        if a == b {
            continue;
        }
        let o = if a { [g.x2, g.y2] } else { [g.x1, g.y1] };
        if (o[0] - d.cx).abs() + (o[1] - d.cy).abs() <= d.r {
            continue;
        }
        if start.is_none_or(|s| l > s.1) {
            start = Some((i, l, o));
        }
    }
    let (g0, _, end) = start?;
    let mut used = HashSet::from([g0]);
    let [mut x, mut y] = end;
    for _ in 0..max_hops {
        let mut next = None;
        for i in index.query(x - 1.0, y - 1.0, x + 1.0, y + 1.0) {
            if used.contains(&i) {
                continue;
            }
            let g = &segs[i];
            if (g.x2 - g.x1).jhypot(g.y2 - g.y1) < 0.5 {
                continue;
            }
            if (g.x1 - x).jhypot(g.y1 - y) < 0.8 {
                next = Some((i, [g.x2, g.y2]));
            } else if (g.x2 - x).jhypot(g.y2 - y) < 0.8 {
                next = Some((i, [g.x1, g.y1]));
            }
            if next.is_some() {
                break;
            }
        }
        let Some((i, e)) = next else { break };
        used.insert(i);
        [x, y] = e;
    }
    Some([x, y])
}

fn in_region(region: Option<[f64; 4]>, cx: f64, cy: f64) -> bool {
    region.is_none_or(|r| cx >= r[0] && cx <= r[2] && cy >= r[1] && cy <= r[3])
}

/// The air device tags among a plan's words (diamonds): the cfm and "TYP n" beside each matched best fit first.
pub fn find_tags(words: &[Word], segs: &[Seg], index: &SegIndex, letters: &HashSet<String>, region: Option<[f64; 4]>) -> Vec<Tag> {
    let mut tags: Vec<Tag> = vec![];
    for (wi, w) in words.iter().enumerate() {
        if !LETTER.is_match(&w.t) || !in_region(region, w.cx, w.cy) || !ang0(w.ang) {
            continue;
        }
        if !letters.is_empty() && !letters.contains(&w.t) {
            continue;
        }
        let Some(d) = diamond_around(w, segs, index) else { continue };
        let leader = leader_of(&d, segs, index, 5);
        tags.push(Tag { letter: w.t.clone(), typ: 1, cx: d.cx, cy: d.cy, r: d.r, size: w.size, word: Some(TextRef::Word(wi)), leader, ..Default::default() });
    }
    // beside a diamond: how far a word's near edge is from the diamond's left or right point, and how far below
    let beside = |t: &Tag, x0: f64, x1: f64, cy: f64, below: bool| -> Option<f64> {
        let s = t.size;
        let (gr, gl) = (x0 - (t.cx + t.r), (t.cx - t.r) - x1);
        let g = if gr >= -0.4 * s {
            gr
        } else if gl >= -0.4 * s {
            gl
        } else {
            return None;
        };
        if g > 2.2 * s {
            return None;
        }
        let dv = t.cy - cy;
        if if below { dv < -0.5 * s || dv > 1.4 * s } else { dv > 0.2 * s || dv < -2.6 * s } {
            return None;
        }
        Some(g.abs() + 1.5 * (dv - if below { 0.35 * s } else { -1.1 * s }).abs())
    };
    // (x0, x1, cy) of each candidate
    let matches = |tags: &[Tag], cands: &[(f64, f64, f64)], below: bool| {
        let mut pairs = vec![];
        for (ti, t) in tags.iter().enumerate() {
            for (ni, n) in cands.iter().enumerate() {
                if let Some(c) = beside(t, n.0, n.1, n.2, below) {
                    pairs.push((ti, ni, c));
                }
            }
        }
        pairs.sort_by(|a, b| a.2.total_cmp(&b.2));
        let (mut td, mut nd) = (HashSet::new(), HashSet::new());
        let mut out = vec![];
        for (ti, ni, _) in pairs {
            if td.contains(&ti) || nd.contains(&ni) {
                continue;
            }
            td.insert(ti);
            nd.insert(ni);
            out.push((ti, ni));
        }
        out
    };
    let tag_words: HashSet<usize> = tags.iter().filter_map(|t| t.word.and_then(TextRef::word)).collect();
    let nums: Vec<usize> = (0..words.len()).filter(|&i| {
        let w = &words[i];
        NUMBER.is_match(&w.t) && in_region(region, w.cx, w.cy) && ang0(w.ang) && !tag_words.contains(&i)
    }).collect();
    let cands: Vec<(f64, f64, f64)> = nums.iter().map(|&i| (words[i].x0, words[i].x1, words[i].cy)).collect();
    for (ti, ni) in matches(&tags, &cands, true) {
        let w = &words[nums[ni]];
        tags[ti].cfm = Some(num_of(&w.t));
        tags[ti].cfm_word = Some(TextRef::Word(nums[ni]));
    }
    // "TYP 5", "TYP. OF 5", "TYPICAL OF 4": the words on one line, the number last
    let next = |a: usize, re: &Regex| -> Option<usize> {
        let aw = &words[a];
        (0..words.len()).find(|&x| x != a && re.is_match(&words[x].t) && (words[x].cy - aw.cy).abs() < 0.4 * aw.size && words[x].x0 > aw.x1 - 1.0 && words[x].x0 - aw.x1 < 1.5 * aw.size)
    };
    static OF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^OF$").unwrap());
    let mut typs: Vec<(f64, f64, f64, f64, usize)> = vec![]; // x0, x1, cy, n, word
    for (wi, w) in words.iter().enumerate() {
        if !in_region(region, w.cx, w.cy) {
            continue;
        }
        if let Some(one) = TYPICAL.captures(&w.t) {
            typs.push((w.x0, w.x1, w.cy, one[1].parse().unwrap(), wi));
            continue;
        }
        if !TYP_WORD.is_match(&w.t) {
            continue;
        }
        let of = if w.t.ends_with("OF") { None } else { next(wi, &OF) };
        if let Some(n) = next(of.unwrap_or(wi), &N12_TYP) {
            typs.push((w.x0, words[n].x1, w.cy, parse_int(&words[n].t), wi));
        }
    }
    let cands: Vec<(f64, f64, f64)> = typs.iter().map(|t| (t.0, t.1, t.2)).collect();
    for (ti, ni) in matches(&tags, &cands, false) {
        tags[ti].typ = typs[ni].3 as usize;
        tags[ti].typ_word = Some(TextRef::Word(typs[ni].4));
    }
    tags
}

/// A line's or word's text box (what typicalOf reads).
#[derive(Clone, Copy)]
struct TextBox<'a> {
    t: &'a str,
    x0: f64,
    x1: f64,
    cy: f64,
    size: f64,
}

/// "TYP 5", "TYP. OF 5", "(TYP.OF 5)", "TYPICAL OF 4" - or OCR's "TYPICAL OF" with its "4." just after it.
fn typical_of(o: TextBox, words: &[Word]) -> Option<f64> {
    let t = o.t.trim().to_uppercase();
    let stripped = TRAIL_JUNK.replace(&t, "");
    if let Some(m) = TYPICAL.captures(&stripped) {
        return m[1].parse().ok();
    }
    if !TYP_BARE.is_match(&t) {
        return None;
    }
    let n = words.iter().find(|w| w.x0 >= o.x1 - 1.0 && w.x0 - o.x1 < 1.5 * o.size && (w.cy - o.cy).abs() < 0.5 * o.size && N12.is_match(&w.t))?;
    let d: String = n.t.chars().take_while(|c| c.is_ascii_digit()).collect();
    d.parse().ok()
}

fn shape_of(t: &str) -> String {
    t.chars().map(|c| if c.is_ascii_uppercase() { 'A' } else if c.is_ascii_digit() { '9' } else { c }).collect()
}
fn first_letters(t: &str) -> String {
    t.chars().take_while(|c| c.is_ascii_uppercase()).collect()
}

/// A ring of short lines round a word (an oval tag drawn as chords): its box, or None.
fn ring_around(w: &Word, segs: &[Seg], index: &SegIndex) -> Option<[f64; 4]> {
    let s = w.size;
    let (cx, cy) = ((w.x0 + w.x1) / 2.0, (w.y0 + w.y1) / 2.0);
    let (ex, ey) = ((w.x1 - w.x0) / 2.0 + s, (w.y1 - w.y0) / 2.0 + s);
    let b = [w.x0 - 1.3 * s, w.y0 - 1.0 * s, w.x1 + 1.3 * s, w.y1 + 1.0 * s];
    let in_b = |x: f64, y: f64| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3];
    let in_w = |x: f64, y: f64| x > w.x0 && x < w.x1 && y > w.y0 && y < w.y1;
    let mut nearest: Vec<(i64, f64, usize)> = vec![]; // dir, d, seg (insertion order kept)
    for i in index.query(b[0], b[1], b[2], b[3]) {
        let g = &segs[i];
        if !in_b(g.x1, g.y1) || !in_b(g.x2, g.y2) || (g.x2 - g.x1).jhypot(g.y2 - g.y1) > 0.9 * s {
            continue;
        }
        let (mx, my) = ((g.x1 + g.x2) / 2.0, (g.y1 + g.y2) / 2.0);
        if in_w(mx, my) {
            continue;
        }
        let (nx, ny) = ((mx - cx) / ex, (my - cy) / ey);
        let dir = ((((ny.atan2(nx)) + std::f64::consts::PI) / (2.0 * std::f64::consts::PI)) * 16.0).floor() as i64 % 16;
        let d = nx.jhypot(ny);
        match nearest.iter_mut().find(|e| e.0 == dir) {
            Some(e) => {
                if d < e.1 {
                    e.1 = d;
                    e.2 = i;
                }
            }
            None => nearest.push((dir, d, i)),
        }
    }
    if nearest.len() < 14 {
        return None;
    }
    let mut ds: Vec<f64> = nearest.iter().map(|e| e.1).collect();
    ds.sort_by(f64::total_cmp);
    if ds[ds.len() - 2] > 1.8 * ds[1] {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for e in &nearest {
        let g = &segs[e.2];
        x0 = x0.min(g.x1).min(g.x2);
        y0 = y0.min(g.y1).min(g.y2);
        x1 = x1.max(g.x1).max(g.x2);
        y1 = y1.max(g.y1).max(g.y2);
    }
    if !(x0 < w.x0 && x1 > w.x1 && y0 < w.y0 + 0.2 * s && y1 > w.y1 - 0.2 * s) {
        return None;
    }
    Some([x0, y0, x1, y1])
}

/// The thin line leaving a tag's box, followed end to end to its far end, or None.
fn leader_of_box(bx: [f64; 4], segs: &[Seg], index: &SegIndex, pad: f64, skip: Option<usize>, paths: Option<&[Path]>, max_w: f64, max_hops: usize) -> Option<Pt> {
    let [x0, y0, x1, y1] = bx;
    let near = |x: f64, y: f64| x >= x0 - pad && x <= x1 + pad && y >= y0 - pad && y <= y1 + pad;
    let thin = |g: &Seg| match paths {
        None => true,
        Some(p) => p.get(g.p).is_none_or(|p| p.w <= max_w),
    };
    let mut start: Option<(usize, f64, Pt)> = None;
    for i in index.query(x0 - pad, y0 - pad, x1 + pad, y1 + pad) {
        let g = &segs[i];
        if Some(i) == skip || !thin(g) {
            continue;
        }
        let l = (g.x2 - g.x1).jhypot(g.y2 - g.y1);
        if l < 2.0 {
            continue;
        }
        let (a, b) = (near(g.x1, g.y1), near(g.x2, g.y2));
        if a == b {
            continue;
        }
        let end = if a { [g.x2, g.y2] } else { [g.x1, g.y1] };
        if start.is_none_or(|s| l > s.1) {
            start = Some((i, l, end));
        }
    }
    let (g0, _, end) = start?;
    let mut used = HashSet::from([g0]);
    let [mut x, mut y] = end;
    for _ in 0..max_hops {
        let mut next = None;
        for i in index.query(x - 1.0, y - 1.0, x + 1.0, y + 1.0) {
            let g = &segs[i];
            if used.contains(&i) || !thin(g) || (g.x2 - g.x1).jhypot(g.y2 - g.y1) < 2.5 {
                continue;
            }
            if (g.x1 - x).jhypot(g.y1 - y) < 0.8 {
                next = Some((i, [g.x2, g.y2]));
                break;
            }
            if (g.x2 - x).jhypot(g.y2 - y) < 0.8 {
                next = Some((i, [g.x1, g.y1]));
                break;
            }
        }
        let Some((i, e)) = next else { break };
        used.insert(i);
        [x, y] = e;
    }
    Some([x, y])
}

/// Air device tags that write a type and its cfm under it: over a bar, or in an oval ("S2" / "250"). letters: the
/// schedule's types (a type it does not list counts when written like one, flagged); taken: words other tags took.
#[allow(clippy::too_many_arguments)]
pub fn find_type_tags(words: &[Word], segs: &[Seg], index: &SegIndex, letters: &HashSet<String>, letters_order: &[String], region: Option<[f64; 4]>, taken: &HashSet<usize>, paths: Option<&[Path]>, lines: Option<&[Line]>) -> Vec<Tag> {
    let mut out: Vec<Tag> = vec![];
    let mut used: HashSet<usize> = HashSet::new();
    let known = !letters.is_empty();
    let shapes: HashSet<String> = letters_order.iter().map(|t| shape_of(t)).collect();
    let firsts: HashSet<String> = letters_order.iter().map(|t| first_letters(t)).collect();
    let looks_like = |t: &str| if known { letters.contains(t) || (shapes.contains(&shape_of(t)) && firsts.contains(&first_letters(t))) } else { !EQUIPMENT.is_match(t) };
    for (wi, w) in words.iter().enumerate() {
        if taken.contains(&wi) || !in_region(region, w.cx, w.cy) || !ang0(w.ang) || !looks_like(&w.t) {
            continue;
        }
        let (is_bar, is_ring) = (BAR_TYPE.is_match(&w.t), RING_TYPE.is_match(&w.t));
        if !is_bar && !is_ring {
            continue;
        }
        let (s, ww) = (w.size, w.x1 - w.x0);
        let mut bar: Option<(f64, f64, f64, usize)> = None; // a, b, y, seg
        if is_bar {
            for i in index.query(w.x0 - s, w.y0 - 0.8 * s, w.x1 + s, w.y0 + 0.3 * s) {
                let g = &segs[i];
                if (g.y2 - g.y1).abs() > 0.3 {
                    continue;
                }
                let (a, b, y) = (g.x1.min(g.x2), g.x1.max(g.x2), (g.y1 + g.y2) / 2.0);
                if y > w.y0 + 0.3 * s || y < w.y0 - 0.8 * s {
                    continue;
                }
                let over = b.min(w.x1) - a.max(w.x0);
                if over < 0.6 * ww || b - a > 2.2 * ww + s {
                    continue;
                }
                if bar.is_none_or(|br| (y - w.y0).abs() < (br.2 - w.y0).abs()) {
                    bar = Some((a, b, y, i));
                }
            }
        }
        let ring = if bar.is_none() && is_ring { ring_around(w, segs, index) } else { None };
        if bar.is_none() && ring.is_none() {
            continue;
        }
        let floor = bar.map(|b| b.2).unwrap_or_else(|| ring.unwrap()[1]);
        let half = if bar.is_some() { 0.6 * ww } else { (ring.unwrap()[2] - ring.unwrap()[0]) / 2.0 };
        let reach = if bar.is_some() { 0.9 } else { 1.0 };
        let Some(ni) = (0..words.len()).find(|&oi| {
            let o = &words[oi];
            oi != wi && !taken.contains(&oi) && !used.contains(&oi) && NUMBER.is_match(&o.t) && ang0(o.ang) && o.y1 <= floor + 0.3 * s && floor - o.y1 < reach * s && (o.cx - w.cx).abs() < half.max(0.6 * (o.x1 - o.x0)) + 0.3 * s
        }) else {
            continue;
        };
        used.insert(ni);
        let n = &words[ni];
        let bx = match (bar, ring) {
            (Some(b), _) => [w.x0.min(n.x0).min(b.0), n.y0, w.x1.max(n.x1).max(b.1), w.y1],
            (None, Some(r)) => [r[0].min(n.x0), n.y0, r[2].max(n.x1), r[3]],
            _ => unreachable!(),
        };
        let leader = match (bar, ring) {
            (Some(b), _) => leader_of_box(bx, segs, index, 0.45 * s, Some(b.3), paths, 1.0, 6),
            (None, Some(r)) => leader_of_box(r, segs, index, 1.0, None, paths, 1.0, 6),
            _ => None,
        };
        let listed = !known || letters.contains(&w.t);
        out.push(Tag {
            letter: w.t.clone(),
            cfm: Some(num_of(&n.t)),
            typ: 1,
            cx: (bx[0] + bx[2]) / 2.0,
            cy: (bx[1] + bx[3]) / 2.0,
            r: (bx[2] - bx[0]).max(bx[3] - bx[1]) / 2.0,
            size: s,
            word: Some(TextRef::Word(wi)),
            cfm_word: Some(TextRef::Word(ni)),
            leader,
            style: Some(if bar.is_some() { "bar" } else { "oval" }.into()),
            unknown_type: !listed,
            ..Default::default()
        });
    }
    // "TYP. OF 5" level with a tag, just beside it: that many alike devices
    let boxes: Vec<(TextBox, TextRef)> = match lines {
        Some(ls) => ls.iter().enumerate().map(|(i, l)| (TextBox { t: &l.t, x0: l.x0, x1: l.x1, cy: l.cy, size: l.size }, TextRef::Line(i))).collect(),
        None => words.iter().enumerate().map(|(i, l)| (TextBox { t: &l.t, x0: l.x0, x1: l.x1, cy: l.cy, size: l.size }, TextRef::Word(i))).collect(),
    };
    let centre = |r: TextRef| match (r, lines) {
        (TextRef::Line(i), Some(ls)) => (ls[i].cx, ls[i].cy),
        (TextRef::Word(i), _) => (words[i].cx, words[i].cy),
        _ => (f64::NAN, f64::NAN),
    };
    for (l, lref) in boxes {
        let (lcx, lcy) = centre(lref);
        let n = if in_region(region, lcx, lcy) { typical_of(l, words) } else { None };
        let Some(n) = n else { continue };
        let mut best: Option<usize> = None;
        let mut bd = f64::INFINITY;
        for (ti, t) in out.iter().enumerate() {
            let s = t.size;
            let gap = (l.x0 - (t.cx + t.r)).max((t.cx - t.r) - l.x1).max(0.0);
            let wcy = t.word.map(|r| centre(r).1).unwrap_or(f64::NAN);
            let ccy = t.cfm_word.map(|r| centre(r).1).unwrap_or(f64::NAN);
            let dv = if (l.cy - wcy).abs() < 0.6 * s {
                0.0
            } else if (l.cy - ccy).abs() < 0.6 * s {
                0.1
            } else {
                f64::INFINITY
            };
            if gap > 3.0 * s || !dv.is_finite() {
                continue;
            }
            if gap + dv < bd {
                bd = gap + dv;
                best = Some(ti);
            }
        }
        if let Some(b) = best {
            if out[b].typ == 1 {
                out[b].typ = n as usize;
                out[b].typ_word = Some(lref);
            }
        }
    }
    out
}

/// Air flow labels: "150" over "CFM", or "545 CFM" on one line, beside the device they are for (style 'cfm').
pub fn find_cfm_labels(words: &[Word], lines: &[Line], letters: &HashSet<String>, region: Option<[f64; 4]>, taken: &HashSet<usize>, reach_ft: f64) -> Vec<Tag> {
    let mut out = vec![];
    let mut used: HashSet<usize> = HashSet::new();
    let over = |bx: [f64; 4], size: f64| -> Option<&Line> {
        let mut c: Vec<&Line> = lines.iter().filter(|o| o.ang % 360.0 == 0.0 && o.y0 > bx[3] - 0.35 * size && o.cy - bx[3] < 1.3 * size && o.x1 > bx[0] - 0.5 * size && o.x0 < bx[2] + 0.5 * size).collect();
        c.sort_by(|a, b| a.cy.total_cmp(&b.cy));
        c.first().copied()
    };
    let label = |cfm: f64, bx: [f64; 4], word: TextRef, cfm_word: Option<TextRef>, size: f64, out: &mut Vec<Tag>| {
        let head = over(bx, size);
        let ht0 = head.map(|h| h.t.trim().to_uppercase()).unwrap_or_default();
        let ht1 = HEAD_TAIL.replace(&ht0, "");
        let ht = HEAD_MARK.replace(&ht1, "").to_string();
        let st = SIZE_TYPE.captures(&ht);
        let ty = match &st {
            Some(c) if letters.is_empty() || letters.contains(&c[3]) => c[3].to_string(),
            _ => String::new(),
        };
        if ty.is_empty() && DASH_TAG.is_match(&ht) && !letters.contains(&ht) {
            return;
        }
        if OED.is_match(&ht) {
            return;
        }
        let all = if !ty.is_empty() { let h = head.unwrap(); [bx[0].min(h.x0), bx[1], bx[2].max(h.x1), h.y1] } else { bx };
        let typ = (0..lines.len()).find(|&i| {
            let o = &lines[i];
            o.cy <= all[3] && all[1] - o.cy < 1.6 * size && o.x1 > all[0] - 3.0 * size && o.x0 < all[2] + 3.0 * size && typical_of(TextBox { t: &o.t, x0: o.x0, x1: o.x1, cy: o.cy, size: o.size }, words).is_some()
        });
        let typ_n = typ.and_then(|i| typical_of(TextBox { t: &lines[i].t, x0: lines[i].x0, x1: lines[i].x1, cy: lines[i].cy, size: lines[i].size }, words)).unwrap_or(1.0);
        out.push(Tag {
            letter: ty,
            cfm: Some(cfm),
            typ: typ_n as usize,
            cx: (all[0] + all[2]) / 2.0,
            cy: (all[1] + all[3]) / 2.0,
            r: (all[2] - all[0]).max(all[3] - all[1]) / 2.0,
            size,
            word: Some(word),
            cfm_word,
            typ_word: typ.map(TextRef::Line),
            style: Some("cfm".into()),
            reach: Some(reach_ft),
            face_in: st.map(|c| [c[1].parse().unwrap(), c[2].parse().unwrap()]),
            ..Default::default()
        });
    };
    for (li, l) in lines.iter().enumerate() {
        if !in_region(region, l.cx, l.cy) || l.ang % 360.0 != 0.0 {
            continue;
        }
        let t = l.t.trim().to_uppercase();
        let ws = &l.words;
        if ws.iter().any(|w| taken.contains(w) || used.contains(w)) {
            continue;
        }
        if let Some(one) = CFM_LINE.captures(&t) {
            used.extend(ws.iter().copied());
            let w0 = ws.first().map(|&i| TextRef::Word(i)).unwrap_or(TextRef::Line(li));
            label(num_of(&one[1]), [l.x0, l.y0, l.x1, l.y1], w0, ws.last().map(|&i| TextRef::Word(i)), l.size, &mut out);
            continue;
        }
        if t != "CFM" {
            continue;
        }
        let Some(ni) = (0..words.len()).find(|&i| {
            let w = &words[i];
            !taken.contains(&i) && !used.contains(&i) && NUMBER.is_match(&w.t) && ang0(w.ang) && w.cy > l.cy && w.cy - l.cy < 1.9 * l.size && (w.cx - l.cx).abs() < 0.5 * (w.x1 - w.x0).max(l.x1 - l.x0) + 0.6 * l.size
        }) else {
            continue;
        };
        used.insert(ni);
        used.extend(ws.iter().copied());
        let n = &words[ni];
        label(num_of(&n.t), [n.x0.min(l.x0), l.y0, n.x1.max(l.x1), n.y1], TextRef::Word(ni), ws.first().map(|&i| TextRef::Word(i)), l.size, &mut out);
    }
    out
}

fn same_face(d: &Device, [a, b]: [f64; 2]) -> bool {
    ((d.w - a).abs() <= 1f64.max(0.1 * a) && (d.h - b).abs() <= 1f64.max(0.1 * b)) || ((d.w - b).abs() <= 1f64.max(0.1 * b) && (d.h - a).abs() <= 1f64.max(0.1 * a))
}

/// How a device fits a letter: 0 fits, 1 fits but its neck was not read, -1 does not fit.
fn fit(d: &Device, letter: &str, types: &[(String, TypeInfo)]) -> i32 {
    let Some((_, t)) = types.iter().find(|(l, _)| l == letter) else { return 1 };
    if d.wall.is_some() {
        if t.wall_pt.is_empty() {
            return 1;
        }
        return if t.wall_pt.iter().any(|&l| (d.w.max(d.h) - l).abs() <= 1f64.max(0.1 * l)) { 0 } else { -1 };
    }
    if let Some(s) = &t.service {
        if (s == "SA") != (d.diag == "x") {
            return -1;
        }
    }
    if let Some(f) = t.face_pt {
        if !same_face(d, f) {
            return -1;
        }
    }
    if let (Some(tn), Some(dn)) = (t.neck_in.filter(|v| *v != 0.0), d.neck_in.filter(|v| *v != 0.0)) {
        return if (tn - dn).abs() <= 1.01 { 0 } else { -1 };
    }
    if t.neck_in.is_some_and(|v| v != 0.0) {
        1
    } else {
        0
    }
}

/// Links tags to devices and gives every device its letter and cfm: a leader decides; then, closest first over the
/// whole plan, each tag takes the devices that fit its letter (n for "TYP n"); a device no tag reached takes the only
/// schedule letter its size, diagonal and neck fit.
pub fn link_tags(tags: &mut [Tag], devices: &mut [Device], types: &[(String, TypeInfo)], pt_per_ft: Option<f64>) {
    let (reach, typ_reach) = (14.0, 22.0);
    for d in devices.iter_mut() {
        d.letter = None;
        d.cfm = None;
        d.tag = None;
        d.how = None;
        d.flags = vec![];
        d.neck_in = match (d.neck_pt, pt_per_ft) {
            (Some(n), Some(p)) if n != 0.0 && p != 0.0 => Some(js_round_half((n / p) * 12.0 * 2.0) / 2.0),
            _ => None,
        };
    }
    for t in tags.iter_mut() {
        t.devices = vec![];
        t.flags = vec![];
    }
    let give = |d: &mut Device, ti: usize, t: &mut Tag, how: &str, di: usize| {
        d.letter = Some(t.letter.clone());
        d.cfm = t.cfm;
        d.tag = Some(ti);
        d.how = Some(how.into());
        t.devices.push(di);
        if fit(d, &t.letter, types) < 0 {
            d.flags.push(format!("tagged {} but drawn like another device (size or neck)", t.letter));
        }
    };
    // 1. a leader's end on (or at) a device
    for ti in 0..tags.len() {
        let Some([x, y]) = tags[ti].leader else { continue };
        let mut best = None;
        let mut bd = f64::INFINITY;
        for (di, d) in devices.iter().enumerate() {
            if d.tag.is_some() {
                continue;
            }
            let out = (d.x0 - x).max(0.0).max(x - d.x1) + (d.y0 - y).max(0.0).max(y - d.y1);
            let lim = 0.5 * if d.wall.is_some() { d.w.max(d.h) } else { d.w.min(d.h) } + 2.0;
            if out > lim {
                continue;
            }
            let c = (d.cx - x).jhypot(d.cy - y) + out * 4.0;
            if c < bd {
                bd = c;
                best = Some(di);
            }
        }
        if let Some(di) = best {
            give(&mut devices[di], ti, &mut tags[ti], "leader", di);
        }
    }
    // 2. closest first
    let ppf = pt_per_ft.filter(|v| *v != 0.0).unwrap_or(9.0);
    let (max_d, max_typ) = (ppf * reach, ppf * typ_reach);
    for _ in 0..devices.len() + tags.len() {
        let mut best: Option<(usize, usize, f64)> = None;
        for (ti, t) in tags.iter().enumerate() {
            if t.devices.len() >= t.typ {
                continue;
            }
            let froms: Vec<(f64, f64)> = if t.devices.is_empty() { vec![(t.cx, t.cy)] } else { t.devices.iter().map(|&i| (devices[i].cx, devices[i].cy)).collect() };
            for (di, d) in devices.iter().enumerate() {
                if d.tag.is_some() {
                    continue;
                }
                let f = fit(d, &t.letter, types);
                if f < 0 {
                    continue;
                }
                let dist = froms.iter().map(|o| (d.cx - o.0).jhypot(d.cy - o.1)).fold(f64::INFINITY, f64::min) * if f == 1 { 1.15 } else { 1.0 };
                let lim = if !t.devices.is_empty() { max_typ } else if let Some(r) = t.reach { ppf * r } else { max_d };
                if dist > lim {
                    continue;
                }
                if d.wall.is_some() && t.devices.is_empty() {
                    let (lx, ly) = t.leader.map(|l| (l[0], l[1])).unwrap_or((t.cx, t.cy));
                    if (d.cx - lx).jhypot(d.cy - ly) > ppf * 4.0 {
                        continue;
                    }
                }
                if best.is_none_or(|b| dist < b.2) {
                    best = Some((ti, di, dist));
                }
            }
        }
        let Some((ti, di, _)) = best else { break };
        let how = if tags[ti].devices.is_empty() { "near" } else { "typ" };
        give(&mut devices[di], ti, &mut tags[ti], how, di);
    }
    for t in tags.iter_mut() {
        if t.devices.is_empty() {
            t.flags.push("no device found for this tag".into());
        } else if t.devices.len() < t.typ {
            t.flags.push(format!("TYP {} but {} alike devices found", t.typ, t.devices.len()));
        }
    }
    // 3. a device no tag reached: the only schedule letter its size, diagonal and neck fit
    for d in devices.iter_mut() {
        if d.tag.is_some() {
            continue;
        }
        let ls: Vec<&String> = types.iter().map(|(l, _)| l).filter(|l| fit(d, l, types) == 0).collect();
        let loose: Vec<&String> = if !ls.is_empty() { ls } else { types.iter().map(|(l, _)| l).filter(|l| fit(d, l, types) > 0).collect() };
        if loose.len() == 1 {
            d.letter = Some(loose[0].clone());
            d.how = Some("size".into());
            let neck = d.neck_in.filter(|v| *v != 0.0).map(|n| format!(" and {}\" neck", fmt_num(n))).unwrap_or_default();
            d.flags.push(format!("no tag: {} by its size{}", loose[0], neck));
        } else if !loose.is_empty() {
            d.flags.push(format!("no tag: {} by its size", loose.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" / ")));
        } else {
            d.flags.push("no tag, and no schedule size fits".into());
        }
    }
}

/// JS Math.round.
fn js_round_half(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// A number written as JS writes it (no ".0").
pub fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// (round 11) The devices left when those only the open-ended duct's row fits by size are taken out (only one that
/// meets a real air device's box goes).
pub fn drop_open_end_by_size(devices: Vec<Device>, types: &[(String, TypeInfo)]) -> Vec<Device> {
    let open = |l: &Option<String>| l.as_ref().is_some_and(|l| types.iter().any(|(k, t)| k == l && t.open_end));
    let real: Vec<usize> = (0..devices.len()).filter(|&i| devices[i].letter.is_some() && !open(&devices[i].letter)).collect();
    let meets = |a: &Device, b: &Device| a.x0 <= b.x1 && b.x0 <= a.x1 && a.y0 <= b.y1 && b.y0 <= a.y1;
    let drop: Vec<bool> = devices.iter().map(|d| d.how.as_deref() == Some("size") && open(&d.letter) && real.iter().any(|&e| meets(d, &devices[e]))).collect();
    devices.into_iter().zip(drop).filter(|(_, x)| !x).map(|(d, _)| d).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(t: &str, cx: f64, cy: f64, size: f64) -> Word {
        let w = 0.6 * size * t.len() as f64;
        Word { t: t.into(), x0: cx - w / 2.0, x1: cx + w / 2.0, y0: cy - 0.3 * size, y1: cy + 0.5 * size, cx, cy: cy + 0.1 * size, size, dx: 1.0, ..Default::default() }
    }
    fn diamond(cx: f64, cy: f64, r: f64) -> Vec<Seg> {
        vec![Seg::new(cx - r, cy, cx, cy + r), Seg::new(cx, cy + r, cx + r, cy), Seg::new(cx + r, cy, cx, cy - r), Seg::new(cx, cy - r, cx - r, cy)]
    }

    #[test]
    fn a_letter_in_a_diamond_with_its_cfm_beside_and_typ_above_is_one_tag() {
        let a = word("B", 100.0, 100.0, 10.0);
        let mut segs = diamond(a.cx, a.cy, 11.0);
        // its leader from the bottom point down to a device
        segs.push(Seg::new(a.cx, a.cy - 11.0, a.cx, a.cy - 60.0));
        let cfm = word("250", 125.0, 96.0, 10.0);
        let mut typ = word("TYP", 122.0, 112.0, 10.0);
        typ.x0 = 113.0;
        typ.x1 = 128.0;
        let mut n = word("2", 133.0, 112.0, 10.0);
        n.x0 = 130.0;
        n.x1 = 136.0;
        let words = vec![typ, n, a, cfm];
        let ix = SegIndex::new(&segs);
        let tags = find_tags(&words, &segs, &ix, &HashSet::new(), None);
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].letter, "B");
        assert_eq!(tags[0].cfm, Some(250.0));
        assert_eq!(tags[0].typ, 2);
        let l = tags[0].leader.unwrap();
        assert!(l[1] < 50.0, "the leader followed to its end ({l:?})");
    }

    #[test]
    fn a_letter_with_no_diamond_is_no_tag() {
        let words = vec![word("B", 100.0, 100.0, 10.0)];
        let segs = vec![Seg::new(0.0, 0.0, 10.0, 0.0)];
        assert!(find_tags(&words, &segs, &SegIndex::new(&segs), &HashSet::new(), None).is_empty());
    }

    #[test]
    fn tags_take_the_devices_that_fit_their_letter_nearest_first() {
        let dev = |cx: f64, diag: &str| Device { x0: cx - 9.0, x1: cx + 9.0, y0: -9.0, y1: 9.0, cx, cy: 0.0, w: 18.0, h: 18.0, diag: diag.into(), ..Default::default() };
        let mut devices = vec![dev(0.0, "x"), dev(40.0, "x"), dev(400.0, "one")];
        let mut tags = vec![Tag { letter: "A".into(), typ: 2, cx: 10.0, cy: 30.0, ..Default::default() }];
        let types = vec![
            ("A".to_string(), TypeInfo { service: Some("SA".into()), face_pt: Some([18.0, 18.0]), ..Default::default() }),
            ("R".to_string(), TypeInfo { service: Some("RA".into()), face_pt: Some([18.0, 18.0]), ..Default::default() }),
        ];
        link_tags(&mut tags, &mut devices, &types, Some(9.0));
        assert_eq!(tags[0].devices.len(), 2);
        assert_eq!(devices[0].how.as_deref(), Some("near"));
        assert_eq!(devices[1].how.as_deref(), Some("typ"));
        // the return grille no tag reached: R by its size and its one diagonal
        assert_eq!(devices[2].letter.as_deref(), Some("R"));
        assert_eq!(devices[2].how.as_deref(), Some("size"));
    }

    #[test]
    fn typical_reads_every_way_it_is_written() {
        let w = |t: &str| typical_of(TextBox { t, x0: 0.0, x1: 10.0, cy: 0.0, size: 5.0 }, &[]);
        assert_eq!(w("TYP 5"), Some(5.0));
        assert_eq!(w("(TYP.OF 5)"), Some(5.0));
        assert_eq!(w("TYPICAL OF 4"), Some(4.0));
        assert_eq!(w("TYP. OF 12."), Some(12.0));
        assert_eq!(w("TYPE 5"), None);
    }
}
