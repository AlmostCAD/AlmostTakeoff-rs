//! Double lines that pair like a duct but are not one (notduct.js): pipes drawn in the duct's pen (by their label or
//! one side dashed), the small closed boxes round a room's or a tag's name, cabinets, units drawn as boxes beside their
//! tags, refrigerant lines side by side, liners, louvers, instruments. Only a stretch with no size of its own is ever
//! left out; what is left out is kept and named.

use almosttakeoff_model::JsHypot;
use crate::ducts::{leader_of_label, size_label, TraceOpts, UnitShape, UnitTag};
use crate::graph::Link;
use crate::{js_round, Linework, Stretch, Wall, DEG};
use almosttakeoff_geom::SegIndex;
use almosttakeoff_model::{Line, Pt, Rect, Seg};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::LazyLock;

const SVC: &str = "DTS|DTR|HWS|HWR|HHWS|HHWR|CHS|CHR|CHWS|CHWR|CWS|CWR|CW|HW|HWC|HS|HR|HPS|HPR|LPS|LPR|MPS|MPR|LPC|HPC|PC|PD|CD|CND|COND|GAS|NG|RL|RS|RHG|SL|HG|LL|DCW|DHW|DHWR|HWRC|GS|GR|GWS|GWR|SAN|STM|VTR|FOS|FOR|RWL|VAC|HPWS|HPWR|CWP|ICW|FW";
static PIPE_TEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r#"^(?:\d+(?:[ -]\d+/\d+)?|\d+/\d+)\s*(?:"|'')?\s*(?:Ø|DIA\.?)?\s*[-–]?\s*(?:{SVC})\b"#)).unwrap());
static PIPE_FRAC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^(?:\d+[ -])?[1-7]/(?:2|4|8|16)\s*"\s*(?:Ø|DIA\.?)?$"#).unwrap());
static PIPE_ALONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:DTS|DTR|HWS|HWR|HHWS|HHWR|CHWS|CHWR|CWS|CWR|HPS|HPR|LPS|LPR|MPS|MPR|RL|RS|RHG|DCW|DHW|DHWR|GWS|GWR|HPWS|HPWR)$").unwrap());
static PIPE_NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^(?:(?:RS|RL|R|HG|SL|LL)(?:\s*/\s*(?:RS|RL|R|HG|SL|LL))+\b|REFRIGERANT\b|CONDENSATE\b|(?:\d+(?:[ -]\d+/\d+)?|\d+/\d+)\s*"?\s*CD\b)"#).unwrap());
static BAR_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]{1,5}[A-Z0-9]*(?:-[A-Z0-9]+){0,3}$").unwrap());
static BAR_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{2,5}(?: ?CFM)?$").unwrap());
static INDOOR_UNIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:FCU|BC|UH|CUH|HUH|EUH|UV|PTAC|SSHP|MSHP|DSHP|IDU|DH|AHU|ERV|HRV|ACCU|ACU|CU|CCU|ODU|VF|IF|SF|RF|CF|TF)-").unwrap());
static OUTDOOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:ACCU|ACU|CU|CCU|ODU)-").unwrap());
static TAG_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[A-Z]{1,4}[-.]?)?\d{1,4}(?:\.\d{1,2})?[A-Z]?$|^[A-Z]{1,4}\d{0,3}[A-Z]?$").unwrap());
/// An instrument's or a control's tag (AFMS-1, T-4, TT, SD, D-3-1).
pub static INSTRUMENT_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:AFMS|AFM|FMS|TT|T|H|RH|SD|DP|P|PS|FS|CO|CO2|LS|SP|MD|D|EP|AT)(?:-\d+[A-Z]?(?:-\d+)?)?$").unwrap());
static WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

/// Text upper-cased, its quote marks straightened, its spaces single.
pub fn norm(t: &str) -> String {
    let up: String = t.to_uppercase().chars().map(|c| if matches!(c, '\u{201c}' | '\u{201d}' | '\u{2033}') { '"' } else { c }).collect();
    WS.replace_all(&up, " ").trim().to_string()
}

/// A tag the BAR_TAG lookaheads allow: a letter and a digit somewhere in it.
fn bar_tag(t: &str) -> bool {
    t.chars().any(|c| c.is_ascii_uppercase()) && t.chars().any(|c| c.is_ascii_digit()) && t.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-') && BAR_TAG.is_match(t)
}

/// Whether a line of text is a pipe's label (never a duct size).
pub fn pipe_text(t: &str) -> bool {
    let s = norm(t);
    if s.is_empty() || size_label(&s).is_some() {
        return false;
    }
    PIPE_TEXT.is_match(&s) || PIPE_FRAC.is_match(&s) || PIPE_ALONE.is_match(&s) || PIPE_NOTE.is_match(&s)
}

fn along(st: &Stretch, x: f64, y: f64) -> (f64, f64) {
    (st.dir[0] * x + st.dir[1] * y, st.nrm[0] * x + st.nrm[1] * y)
}

/// (round 8) The bars a tag is drawn with in the duct's pen (an underline, or between a tag and its CFM): never a
/// duct's wall. -> the indices of the segs that are bars.
pub fn tag_bars(lines: &[&Line], segs: &[Seg]) -> HashSet<usize> {
    let mut out = HashSet::new();
    struct T {
        dx: f64,
        dy: f64,
        sz: f64,
        a0: f64,
        a1: f64,
        lo: f64,
        hi: f64,
        tag: bool,
        num: bool,
    }
    let mut ts = vec![];
    for l in lines {
        let t = norm(&l.t);
        if t.is_empty() || t.chars().count() > 12 || !l.x0.is_finite() || size_label(&t).is_some() {
            continue;
        }
        let (dx, dy) = (l.dx, l.dy);
        let sz = if l.size != 0.0 { l.size } else { l.y1 - l.y0 };
        if !(sz > 0.0) {
            continue;
        }
        let (a0, a1, lo, hi) = (l.a0, l.a1, l.n - 0.21 * sz, l.n + 0.74 * sz);
        if a1 - a0 <= 0.0 {
            continue;
        }
        ts.push(T { dx, dy, sz, a0, a1, lo, hi, tag: bar_tag(&t), num: BAR_NUM.is_match(&t) });
    }
    if ts.is_empty() || segs.is_empty() {
        return out;
    }
    let index = SegIndex::new(segs);
    let look = |t: &T, a0: f64, a1: f64, m0: f64, m1: f64, min_len: f64, max_len: f64, out: &mut HashSet<usize>| {
        let pts: Vec<Pt> = [(a0, m0), (a1, m0), (a1, m1), (a0, m1)].iter().map(|&(a, m)| [t.dx * a - t.dy * m, t.dy * a + t.dx * m]).collect();
        let xs: Vec<f64> = pts.iter().map(|p| p[0]).collect();
        let ys: Vec<f64> = pts.iter().map(|p| p[1]).collect();
        let mn = |v: &[f64]| v.iter().cloned().fold(f64::INFINITY, f64::min);
        let mx = |v: &[f64]| v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        for i in index.query(mn(&xs), mn(&ys), mx(&xs), mx(&ys)) {
            let g = &segs[i];
            let l = (g.x2 - g.x1).jhypot(g.y2 - g.y1);
            if l < min_len || l > max_len {
                continue;
            }
            if (((g.x2 - g.x1) * -t.dy + (g.y2 - g.y1) * t.dx) / l).abs() > (3.0 * PI / 180.0).sin() {
                continue;
            }
            let ga = [t.dx * g.x1 + t.dy * g.y1, t.dx * g.x2 + t.dy * g.y2];
            let gm = (-t.dy * (g.x1 + g.x2) + t.dx * (g.y1 + g.y2)) / 2.0;
            if ga[0].min(ga[1]) < a0 || ga[0].max(ga[1]) > a1 || gm < m0 || gm > m1 {
                continue;
            }
            out.insert(i);
        }
    };
    for (ai, a) in ts.iter().enumerate() {
        let wa = a.a1 - a.a0;
        if !a.tag {
            continue;
        }
        look(a, a.a0 - 0.5 * a.sz, a.a1 + 0.5 * a.sz, a.lo - 0.35 * a.sz, a.lo + 0.1 * a.sz, 0.7 * wa, 1.4 * wa + a.sz, &mut out);
        for (bi, b) in ts.iter().enumerate() {
            if bi == ai || !b.num || (a.dx - b.dx).abs() > 0.02 || (a.dy - b.dy).abs() > 0.02 {
                continue;
            }
            let gap = a.lo - b.hi;
            if gap < -0.1 * a.sz || gap > 1.2 * a.sz.max(b.sz) {
                continue;
            }
            let wb = b.a1 - b.a0;
            if a.a1.min(b.a1) - a.a0.max(b.a0) < 0.4 * wa.min(wb) {
                continue;
            }
            let (s0, s1) = (a.a0.min(b.a0), a.a1.max(b.a1));
            look(a, s0 - 0.8 * a.sz, s1 + 0.8 * a.sz, b.hi - 0.3 * b.sz, a.lo + 0.3 * a.sz, 0.5 * wa.min(wb), s1 - s0 + 1.6 * a.sz, &mut out);
        }
    }
    out
}

/// A pipe label of a view: the text, where it is, and where its leader ends.
#[derive(Clone, Debug, Default)]
pub struct PipeLabel {
    pub t: String,
    pub cx: f64,
    pub cy: f64,
    pub size: f64,
    pub at: Option<Pt>,
}

/// The pipe labels of a view.
pub fn pipe_labels(lines: &[Line], region: Rect, lw: Option<&Linework>, thin: &dyn Fn(&Seg) -> bool) -> Vec<PipeLabel> {
    let mut out = vec![];
    for l in lines {
        if l.cx < region[0] - 10.0 || l.cx > region[2] + 10.0 || l.cy < region[1] - 10.0 || l.cy > region[3] + 10.0 {
            continue;
        }
        if !pipe_text(&l.t) {
            continue;
        }
        let pad = if l.ocr.is_none() { 5.0 } else { 5f64.max(0.7 * l.size) };
        let at = lw.and_then(|lw| leader_of_label(l.bbox(), lw, thin, &TraceOpts { ang: l.ang, pad, ..Default::default() }));
        out.push(PipeLabel { t: l.t.clone(), cx: l.cx, cy: l.cy, size: l.size, at });
    }
    out
}

/// The pipe label a stretch carries -> its text.
pub fn pipe_label_of(st: &Stretch, labels: &[PipeLabel], pt_per_ft: f64) -> Option<String> {
    for l in labels {
        let (u, r) = along(st, l.cx, l.cy);
        let size = if l.size != 0.0 { l.size } else { 6.0 };
        if u >= st.u0 - 2.0 && u <= st.u1 + 2.0 && (r - st.rho).abs() <= st.d_pt / 2.0 + 4.0 + 0.6 * size {
            return Some(norm(&l.t));
        }
        if (st.u0 - u).max(u - st.u1) <= 4.0 * pt_per_ft && (r - st.rho).abs() <= st.d_pt / 2.0 + 1.0 && l.t.chars().count() <= 12 {
            return Some(norm(&l.t));
        }
        if let Some(at) = l.at {
            let (ua, ra) = along(st, at[0], at[1]);
            if ua >= st.u0 - 3.0 && ua <= st.u1 + 3.0 && (ra - st.rho).abs() <= st.d_pt / 2.0 + 3.0 {
                return Some(norm(&l.t));
            }
        }
    }
    None
}

#[derive(Clone, Copy, Debug)]
struct Piece {
    u0: f64,
    u1: f64,
    len: f64,
}

/// A stretch's faces by identity (their wall index), once each.
fn faces_of(st: &Stretch) -> Vec<(usize, &Wall)> {
    let mut seen = HashSet::new();
    let mut out = vec![];
    for b in &st.bands {
        for (k, f) in b.faces.iter().enumerate() {
            if seen.insert(b.fi[k]) {
                out.push((b.fi[k], f));
            }
        }
    }
    out
}

fn sides(st: &Stretch) -> [Vec<Piece>; 2] {
    let mut out: [Vec<Piece>; 2] = [vec![], vec![]];
    for (_, f) in faces_of(st) {
        let um = (f.u0 + f.u1) / 2.0;
        let m = [f.dir[0] * um + f.nrm[0] * f.rho, f.dir[1] * um + f.nrm[1] * f.rho];
        let e0 = [f.dir[0] * f.u0 + f.nrm[0] * f.rho, f.dir[1] * f.u0 + f.nrm[1] * f.rho];
        let e1 = [f.dir[0] * f.u1 + f.nrm[0] * f.rho, f.dir[1] * f.u1 + f.nrm[1] * f.rho];
        let (_, r) = along(st, m[0], m[1]);
        let (a, b) = (along(st, e0[0], e0[1]).0, along(st, e1[0], e1[1]).0);
        out[if r < st.rho { 0 } else { 1 }].push(Piece { u0: a.min(b), u1: a.max(b), len: (b - a).abs() });
    }
    for s in out.iter_mut() {
        s.sort_by(|x, y| x.u0.total_cmp(&y.u0));
    }
    out
}

fn median(a: &[f64]) -> f64 {
    let mut s = a.to_vec();
    s.sort_by(f64::total_cmp);
    if s.is_empty() {
        0.0
    } else {
        s[s.len() / 2]
    }
}

fn dashed(side: &[Piece]) -> bool {
    if side.len() < 4 {
        return false;
    }
    let inner = if side.len() > 4 { &side[1..side.len() - 1] } else { side };
    let lens: Vec<f64> = inner.iter().map(|f| f.len).collect();
    let m = median(&lens);
    if !(1.0..=20.0).contains(&m) {
        return false;
    }
    let dev = lens.iter().map(|x| (x - m).abs()).sum::<f64>() / lens.len() as f64;
    if dev > 0.2 * m {
        return false;
    }
    let gaps: Vec<f64> = (1..side.len()).map(|i| side[i].u0 - side[i - 1].u1).collect();
    let gm = median(&gaps);
    gm >= 0.8 && gaps.iter().filter(|g| **g > 0.4).count() as f64 >= 0.6 * gaps.len() as f64
}

fn solid_side(side: &[Piece], span: f64) -> bool {
    side.iter().any(|f| f.len >= 30f64.max(0.5 * span)) || side.iter().filter(|f| f.len >= 30.0).map(|f| f.len).sum::<f64>() >= 0.6 * span
}

/// One wall dashed and the other solid: two pipes side by side.
pub fn one_side_dashed(st: &Stretch) -> bool {
    let [a, b] = sides(st);
    let span = st.u1 - st.u0;
    (dashed(&a) && solid_side(&b, span)) || (dashed(&b) && solid_side(&a, span))
}

/// Closed at both ends: a line across it within 2 pt of each end.
pub fn closed_box(st: &Stretch) -> bool {
    let mut us = vec![];
    for b in &st.bands {
        for w in &b.rung_walls {
            let m = [w.dir[0] * (w.u0 + w.u1) / 2.0 + w.nrm[0] * w.rho, w.dir[1] * (w.u0 + w.u1) / 2.0 + w.nrm[1] * w.rho];
            us.push(along(st, m[0], m[1]).0);
        }
    }
    us.iter().any(|u| (u - st.u0).abs() <= 2.0) && us.iter().any(|u| (u - st.u1).abs() <= 2.0)
}

/// Cabinets (round 7): closed boxes 3 ft or longer with no size that nothing links to. -> their indices.
pub fn cabinets_of(stretches: &[Stretch], links: &[&Link], pt_per_ft: f64) -> Vec<usize> {
    let mut touched = HashSet::new();
    for l in links {
        if l.kind == "cap" || l.kind == "open" {
            continue;
        }
        touched.insert(l.from.s);
        if let Some(t) = l.to {
            touched.insert(t.s);
        }
        if let Some(s) = l.stretch {
            touched.insert(s);
        }
    }
    let mut out = vec![];
    for (i, st) in stretches.iter().enumerate() {
        if touched.contains(&i) || st.vav.is_some() || st.dropped || (st.size.is_some() && !st.size_by_depth) {
            continue;
        }
        if st.u1 - st.u0 < 3.0 * pt_per_ft || !closed_box(st) {
            continue;
        }
        out.push(i);
    }
    out
}

/// (round 8) Cabinets named by a unit's tag written beside them (within 3 ft), nearest pairs first. -> cabinet index -> tag.
pub fn name_cabinets(stretches: &[Stretch], cabinets: &[usize], tags: &[UnitTag], pt_per_ft: f64, taken: &HashSet<String>) -> HashMap<usize, String> {
    let mut pairs = vec![];
    for &ci in cabinets {
        let st = &stretches[ci];
        for l in tags {
            let t = l.t.trim().to_string();
            if t.is_empty() || taken.contains(&t) {
                continue;
            }
            let mut d = f64::INFINITY;
            for x in [l.x0, l.x1] {
                for y in [l.y0, l.y1] {
                    let (u, r) = along(st, x, y);
                    let du = 0f64.max(st.u0 - u).max(u - st.u1);
                    let dr = 0f64.max((r - st.rho).abs() - st.d_pt / 2.0);
                    d = d.min(du.jhypot(dr));
                }
            }
            let (uc, rc) = along(st, (l.x0 + l.x1) / 2.0, (l.y0 + l.y1) / 2.0);
            if uc > st.u0 && uc < st.u1 && (rc - st.rho).abs() < st.d_pt / 2.0 {
                d = 0.0;
            }
            if d <= 3.0 * pt_per_ft {
                pairs.push((ci, t, d));
            }
        }
    }
    pairs.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut out = HashMap::new();
    let mut used = HashSet::new();
    for (ci, t, _) in pairs {
        if out.contains_key(&ci) || used.contains(&t) {
            continue;
        }
        used.insert(t.clone());
        out.insert(ci, t);
    }
    out
}

/// (0.119.0) Narrow double lines with no size whose two lines neither start nor end together and have no line across.
pub fn lines_side_by_side(st: &Stretch) -> bool {
    st.size.is_none() && st.vav.is_none() && st.w_in.unwrap_or(f64::NAN) < 10.0 && !st.bands.is_empty() && st.bands.iter().all(|b| b.fit > 0.6 && b.rungs == 0)
}

/// (0.119.0) A louver drawn in the duct's pen as a thin box at the wall, a louver note's leader ending on it.
pub fn louver_outline(st: &Stretch, at: &[Pt]) -> bool {
    if st.size.is_some() || st.vav.is_some() || st.w_in.is_some_and(|w| w >= 12.0) {
        return false;
    }
    at.iter().any(|&[x, y]| {
        let (u, r) = (st.dir[0] * x + st.dir[1] * y, st.nrm[0] * x + st.nrm[1] * y);
        u >= st.u0 - 2.0 && u <= st.u1 + 2.0 && (r - st.rho).abs() <= st.d_pt / 2.0 + 2.0
    })
}

/// (0.119.0) An unsized pair lying wholly inside a wider duct's walls along 80% of its length or more.
pub fn liner_inside(si: usize, all: &[Stretch]) -> bool {
    let st = &all[si];
    if st.size.is_some() || st.vav.is_some() {
        return false;
    }
    let l = st.u1 - st.u0;
    all.iter().enumerate().any(|(ti, t)| {
        if ti == si || t.d_pt < st.d_pt + 2.0 || st.w_in.unwrap_or(f64::NAN) > 0.8 * t.w_in.unwrap_or(f64::NAN) {
            return false;
        }
        let dot = st.dir[0] * t.dir[0] + st.dir[1] * t.dir[1];
        if dot.abs() < (1.5 * PI / 180.0).cos() {
            return false;
        }
        let mid = st.mid();
        let r = t.nrm[0] * mid[0] + t.nrm[1] * mid[1];
        if (r - t.rho).abs() + st.d_pt / 2.0 > t.d_pt / 2.0 + 0.5 {
            return false;
        }
        let (ua, ub) = (t.dir[0] * st.a[0] + t.dir[1] * st.a[1], t.dir[0] * st.b[0] + t.dir[1] * st.b[1]);
        let over = ua.max(ub).min(t.u1) - ua.min(ub).max(t.u0);
        over >= 0.8 * l
    })
}

/// (round 8) Units drawn as a closed box with their tag written beside it (no leader, within 3 ft); condensing units on
/// one pad (one tag per 8 ft). -> the stretches left.
pub fn units_beside(stretches: Vec<Stretch>, tags: &[UnitTag], pt_per_ft: f64, found: &mut Vec<String>, shapes: &mut Vec<UnitShape>) -> Vec<Stretch> {
    let ft = pt_per_ft;
    let boxes: Vec<usize> = (0..stretches.len())
        .filter(|&i| {
            let st = &stretches[i];
            let l = st.u1 - st.u0;
            (st.size.is_none() || st.size_by_depth) && st.vav.is_none() && l >= 1.5 * ft && l <= 8.0 * ft && l <= 4.0 * st.d_pt && st.w_in.is_some_and(|w| w >= 12.0) && closed_box(st)
        })
        .collect();
    let mut pairs = vec![];
    for l in tags {
        let t = l.t.trim().to_string();
        if t.is_empty() || l.at.is_some() || found.contains(&t) || !INDOOR_UNIT.is_match(&t) {
            continue;
        }
        for &bi in &boxes {
            let st = &stretches[bi];
            let mut d = f64::INFINITY;
            for x in [l.x0, l.x1] {
                for y in [l.y0, l.y1] {
                    let (u, r) = along(st, x, y);
                    d = d.min((0f64.max(st.u0 - u).max(u - st.u1)).jhypot(0f64.max((r - st.rho).abs() - st.d_pt / 2.0)));
                }
            }
            if d <= 3.0 * ft {
                pairs.push((bi, t.clone(), d));
            }
        }
    }
    pairs.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut named: Vec<(usize, String)> = vec![];
    let mut used: HashSet<String> = HashSet::new();
    for (bi, t, _) in pairs {
        if named.iter().any(|n| n.0 == bi) || used.contains(&t) {
            continue;
        }
        named.push((bi, t.clone()));
        used.insert(t);
    }
    let outs: Vec<&UnitTag> = tags.iter().filter(|l| { let t = l.t.trim(); OUTDOOR.is_match(t) && !used.contains(t) && !found.iter().any(|f| f == t) }).collect();
    for (si, st) in stretches.iter().enumerate() {
        let l = st.u1 - st.u0;
        if named.iter().any(|n| n.0 == si) || (st.size.is_some() && !st.size_by_depth) || st.vav.is_some() || l <= 8.0 * ft || l > 30.0 * ft || st.w_in.is_none_or(|w| w < 12.0) {
            continue;
        }
        let by: Vec<&&UnitTag> = outs
            .iter()
            .filter(|lt| {
                if used.contains(lt.t.trim()) {
                    return false;
                }
                let (u, r) = match lt.at {
                    Some(at) => along(st, at[0], at[1]),
                    None => along(st, lt.cx, lt.cy),
                };
                u >= st.u0 && u <= st.u1 && (r - st.rho).abs() - st.d_pt / 2.0 <= if lt.at.is_some() { 1.0 } else { 3.0 } * ft
            })
            .collect();
        if (by.len() as f64) < (l / (8.0 * ft)).ceil() {
            continue;
        }
        let first = by[0].t.trim().to_string();
        named.push((si, first.clone()));
        for (k, lt) in by.iter().enumerate() {
            let t = lt.t.trim().to_string();
            used.insert(t.clone());
            if k != 0 && !found.contains(&t) {
                found.push(t);
            }
        }
    }
    if named.is_empty() {
        return stretches;
    }
    for (si, t) in &named {
        if !found.contains(t) {
            found.push(t.clone());
        }
        shapes.push(UnitShape::of(t, &stretches[*si]));
    }
    let within = |p: Pt, x: &Stretch| {
        let (u, r) = (x.dir[0] * p[0] + x.dir[1] * p[1], x.nrm[0] * p[0] + x.nrm[1] * p[1]);
        u >= x.u0 - ft && u <= x.u1 + ft && (r - x.rho).abs() <= x.d_pt / 2.0 + ft
    };
    let bs: Vec<Stretch> = named.iter().map(|n| stretches[n.0].clone()).collect();
    stretches.into_iter().enumerate().filter(|(i, st)| !named.iter().any(|n| n.0 == *i) && (st.size.is_some() || st.vav.is_some() || !bs.iter().any(|x| within(st.a, x) && within(st.b, x)))).map(|(_, s)| s).collect()
}

/// A text line in a view as the not-duct rules read it.
#[derive(Clone, Debug, Default)]
pub struct TextAt {
    pub t: String,
    pub cx: f64,
    pub cy: f64,
}

/// A tag's box: no longer than 5 ft, no wider than 30", closed at both ends, a room's or a tag's name inside. -> the name.
pub fn tag_box_of(st: &Stretch, lines: &[TextAt], pt_per_ft: f64, is_equip_tag: &dyn Fn(&str) -> bool) -> Option<String> {
    if st.u1 - st.u0 > 5.0 * pt_per_ft || st.w_in.is_some_and(|w| w > 30.0) || !closed_box(st) {
        return None;
    }
    for l in lines {
        let (u, r) = along(st, l.cx, l.cy);
        if u <= st.u0 + 1.0 || u >= st.u1 - 1.0 || (r - st.rho).abs() > st.d_pt / 2.0 - 0.5 {
            continue;
        }
        let t = norm(&l.t);
        if t.chars().count() <= 7 && TAG_WORD.is_match(&t) && size_label(&t).is_none() && !is_equip_tag(&t) {
            return Some(t);
        }
    }
    None
}

/// Pipes drawn as a solid line with a dashed one beside it where every dash paired with the solid line on its own.
fn dashed_along_one(stretches: &[Stretch]) -> HashSet<usize> {
    let mut keys: Vec<usize> = vec![];
    let mut by_face: HashMap<usize, (Wall, Vec<(usize, usize)>)> = HashMap::new(); // face -> (wall, [(stretch, band)])
    for (si, st) in stretches.iter().enumerate() {
        if st.size.is_some() && !st.size_by_depth {
            continue;
        }
        for (bi, b) in st.bands.iter().enumerate() {
            for (k, f) in b.faces.iter().enumerate() {
                let e = by_face.entry(b.fi[k]).or_insert_with(|| {
                    keys.push(b.fi[k]);
                    (f.clone(), vec![])
                });
                e.1.push((si, bi));
            }
        }
    }
    let mut out = HashSet::new();
    for k in keys {
        let (f, list) = &by_face[&k];
        if list.len() < 3 {
            continue;
        }
        let mut pieces = vec![];
        for &(si, bi) in list {
            let b = &stretches[si].bands[bi];
            for (j, g) in b.faces.iter().enumerate() {
                if b.fi[j] == k {
                    continue;
                }
                let a = f.dir[0] * (g.dir[0] * g.u0 + g.nrm[0] * g.rho) + f.dir[1] * (g.dir[1] * g.u0 + g.nrm[1] * g.rho);
                let c = f.dir[0] * (g.dir[0] * g.u1 + g.nrm[0] * g.rho) + f.dir[1] * (g.dir[1] * g.u1 + g.nrm[1] * g.rho);
                pieces.push(Piece { u0: a.min(c), u1: a.max(c), len: (c - a).abs() });
            }
        }
        pieces.sort_by(|x, y| x.u0.total_cmp(&y.u0));
        let uniq: Vec<Piece> = pieces.iter().enumerate().filter(|(i, x)| *i == 0 || (x.u0 - pieces[i - 1].u0).abs() > 0.05 || (x.u1 - pieces[i - 1].u1).abs() > 0.05).map(|(_, x)| *x).collect();
        let span = if uniq.is_empty() { 0.0 } else { uniq.last().unwrap().u1 - uniq[0].u0 };
        if dashed(&uniq) && f.u1 - f.u0 >= 0.8 * span {
            for &(si, _) in list {
                out.insert(si);
            }
        }
    }
    out
}

fn line_key(w: &Wall) -> (i64, i64) {
    (js_round(w.theta / (0.6 * DEG)) as i64, js_round(w.rho / 0.3) as i64)
}

/// (round 9) A wall that is one piece of a line drawn in pieces (a dash pattern): on its line, pieces carry on both
/// before and after it with gaps alike.
pub fn dash_of_line(fi: usize, walls: &[Wall], line_of: &HashMap<(i64, i64), Vec<usize>>) -> bool {
    let face = &walls[fi];
    let len = face.u1 - face.u0;
    if !(1.0..=25.0).contains(&len) {
        return false;
    }
    let (kt, kr) = line_key(face);
    let mut on: Vec<usize> = vec![];
    for dt in [-1, 0, 1] {
        for dr in [-1, 0, 1] {
            for &wi in line_of.get(&(kt + dt, kr + dr)).into_iter().flatten() {
                let w = &walls[wi];
                if wi != fi && (w.rho - face.rho).abs() < 0.35 && (w.theta - face.theta).abs() < 0.6 * DEG {
                    on.push(wi);
                }
            }
        }
    }
    let mut n = [0, 0];
    let mut first = [f64::NAN, f64::NAN];
    for (k, sg) in [1.0, -1.0].iter().enumerate() {
        let mut cur = fi;
        for _ in 0..20 {
            let mut next = None;
            let mut best = f64::INFINITY;
            for &wi in &on {
                let w = &walls[wi];
                let c = &walls[cur];
                let g = if *sg > 0.0 { w.u0 - c.u1 } else { c.u0 - w.u1 };
                if g >= 0.5 && g <= 1.5 * len && g < best {
                    best = g;
                    next = Some(wi);
                }
            }
            let Some(nx) = next else { break };
            if cur == fi {
                first[k] = best;
            }
            n[k] += 1;
            cur = nx;
        }
    }
    n[0] >= 1 && n[1] >= 1 && (first[0] - first[1]).abs() <= 1f64.max(0.2 * first[0].max(first[1]))
}

fn unit_inside(st: &Stretch, lines: &[TextAt], is_equip_tag: &dyn Fn(&str) -> bool) -> bool {
    lines.iter().any(|l| {
        let (u, r) = along(st, l.cx, l.cy);
        u > st.u0 && u < st.u1 && (r - st.rho).abs() < st.d_pt / 2.0 && is_equip_tag(&norm(&l.t))
    })
}

/// An instrument's box: no longer than 3 ft, no wider than 8", unsized, an instrument tag's leader ending on it.
pub fn instrument_of(st: &Stretch, inst: &[(String, Option<Pt>)], pt_per_ft: f64) -> Option<String> {
    if st.size.is_some() || st.w_in.is_some_and(|w| w > 8.0) || st.u1 - st.u0 > 3.0 * pt_per_ft {
        return None;
    }
    for (t, at) in inst {
        let Some(at) = at else { continue };
        let (ua, ra) = along(st, at[0], at[1]);
        if ua >= st.u0 - 3.0 && ua <= st.u1 + 3.0 && (ra - st.rho).abs() <= st.d_pt / 2.0 + 3.0 {
            return Some(norm(t));
        }
    }
    None
}

/// A double line left out: what it was taken for, why, the text that said so, where.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NotDuct {
    /// 'pipe', 'tag', 'unit', 'leader'.
    pub kind: String,
    pub why: String,
    pub text: String,
    pub a: Pt,
    pub b: Pt,
    pub d_pt: f64,
    pub w_in: Option<f64>,
}

impl NotDuct {
    pub fn of(st: &Stretch, kind: &str, why: &str, text: &str) -> Self {
        NotDuct { kind: kind.into(), why: why.into(), text: text.into(), a: st.a, b: st.b, d_pt: st.d_pt, w_in: st.w_in }
    }
}

/// The stretches with no size of their own that are pipes or tag boxes, taken out -> (keep, out), keep in order.
pub fn not_duct(stretches: Vec<Stretch>, pipe_lbls: &[PipeLabel], inst_lbls: &[(String, Option<Pt>)], lines: &[TextAt], pt_per_ft: f64, is_equip_tag: &dyn Fn(&str) -> bool, walls: Option<&[Wall]>) -> (Vec<Stretch>, Vec<NotDuct>) {
    let mut keep: Vec<usize> = vec![];
    let mut out: Vec<NotDuct> = vec![];
    let mut pipe_faces: HashSet<usize> = HashSet::new();
    let mut rest: Vec<usize> = vec![];
    let dash_pairs = dashed_along_one(&stretches);
    let line_of: Option<HashMap<(i64, i64), Vec<usize>>> = walls.map(|ws| {
        let mut m: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, w) in ws.iter().enumerate() {
            m.entry(line_key(w)).or_default().push(i);
        }
        m
    });
    let mut pipes: Vec<usize> = vec![];
    for (si, st) in stretches.iter().enumerate() {
        if st.size.is_some() && !st.size_by_depth {
            keep.push(si);
            continue;
        }
        if let Some(pipe) = pipe_label_of(st, pipe_lbls, pt_per_ft) {
            out.push(NotDuct::of(st, "pipe", "label", &pipe));
            pipes.push(si);
            for (fi, _) in faces_of(st) {
                pipe_faces.insert(fi);
            }
            continue;
        }
        if one_side_dashed(st) || dash_pairs.contains(&si) {
            out.push(NotDuct::of(st, "pipe", "dashed", ""));
            for (fi, _) in faces_of(st) {
                pipe_faces.insert(fi);
            }
            continue;
        }
        if let (Some(lo), Some(ws)) = (&line_of, walls) {
            if faces_of(st).iter().any(|(fi, f)| st.u1 - st.u0 <= 1.3 * (f.u1 - f.u0) + 1.0 && dash_of_line(*fi, ws, lo)) {
                out.push(NotDuct::of(st, "pipe", "dashes", ""));
                continue;
            }
        }
        rest.push(si);
    }
    // (JS finds the label-told pipes again by their ends: the first stretch with those ends - the same one here)
    let in_line = |st: &Stretch, p: &Stretch| {
        if (st.dir[0] * p.dir[0] + st.dir[1] * p.dir[1]).abs() < (3.0 * PI / 180.0).cos() || (st.d_pt - p.d_pt).abs() > 2.0 {
            return false;
        }
        let m = st.mid();
        if (p.nrm[0] * m[0] + p.nrm[1] * m[1] - p.rho).abs() > 1.5 {
            return false;
        }
        let ua = p.dir[0] * st.a[0] + p.dir[1] * st.a[1];
        let ub = p.dir[0] * st.b[0] + p.dir[1] * st.b[1];
        (ua.min(ub) - p.u1).max(p.u0 - ua.max(ub)) <= 6.0 * pt_per_ft
    };
    let turning = |st: &Stretch, p: &Stretch| {
        if (st.d_pt - p.d_pt).abs() > 2.0 || (st.dir[0] * p.dir[0] + st.dir[1] * p.dir[1]).abs() > (10.0 * PI / 180.0).sin() {
            return false;
        }
        let reach = st.d_pt.max(p.d_pt) + 3.0;
        [st.a, st.b].iter().any(|q| [p.a, p.b].iter().any(|r| (q[0] - r[0]).jhypot(q[1] - r[1]) <= reach))
    };
    let mut grew = true;
    while grew {
        grew = false;
        let mut i = rest.len();
        while i > 0 {
            i -= 1;
            let si = rest[i];
            let st = &stretches[si];
            if st.size.is_some() || !pipes.iter().any(|&p| in_line(st, &stretches[p]) || turning(st, &stretches[p])) {
                continue;
            }
            out.push(NotDuct::of(st, "pipe", "in line", ""));
            for (fi, _) in faces_of(st) {
                pipe_faces.insert(fi);
            }
            pipes.push(si);
            rest.remove(i);
            grew = true;
        }
    }
    let mut sized_faces: HashMap<usize, f64> = HashMap::new();
    for st in &stretches {
        if st.size.is_some() && !st.size_by_depth {
            for (fi, _) in faces_of(st) {
                let e = sized_faces.entry(fi).or_insert(0.0);
                *e = e.max(st.d_pt);
            }
        }
    }
    for &si in &rest {
        let st = &stretches[si];
        if st.size.is_none() && faces_of(st).iter().any(|(fi, _)| sized_faces.get(fi).is_some_and(|w| st.d_pt > 1.25 * w)) && !unit_inside(st, lines, is_equip_tag) {
            out.push(NotDuct::of(st, "pipe", "wall", ""));
            continue;
        }
        if st.size.is_none() && st.w_in.is_some_and(|w| w >= 30.0) && faces_of(st).iter().any(|(fi, _)| pipe_faces.contains(fi)) && !unit_inside(st, lines, is_equip_tag) {
            out.push(NotDuct::of(st, "pipe", "beside", ""));
            continue;
        }
        if st.size.is_some() {
            keep.push(si);
            continue;
        }
        if let Some(tag) = tag_box_of(st, lines, pt_per_ft, is_equip_tag) {
            out.push(NotDuct::of(st, "tag", "box", &tag));
            continue;
        }
        if let Some(inst) = instrument_of(st, inst_lbls, pt_per_ft) {
            out.push(NotDuct::of(st, "tag", "instrument", &inst));
            continue;
        }
        keep.push(si);
    }
    keep.sort();
    let keep_set: HashSet<usize> = keep.into_iter().collect();
    let kept = stretches.into_iter().enumerate().filter(|(i, _)| keep_set.contains(i)).map(|(_, s)| s).collect();
    (kept, out)
}

/// The view's lines of text near a region as TextAt.
pub fn texts(lines: &[&Line]) -> Vec<TextAt> {
    lines.iter().map(|l| TextAt { t: l.t.clone(), cx: l.cx, cy: l.cy }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_labels_are_told_from_duct_sizes() {
        assert!(pipe_text("1 1/2\" HWS"));
        assert!(pipe_text("3/4\" CHWR"));
        assert!(pipe_text("HWR"));
        assert!(pipe_text("RS/RL UP TO LEVEL 2"));
        assert!(!pipe_text("12\"x10\" RA"), "a duct size is no pipe");
        assert!(!pipe_text("CW"), "never CW alone");
        assert!(!pipe_text("1/2\" GYP. BD."));
    }

    #[test]
    fn a_tag_with_a_letter_and_a_digit_is_a_bar_tag() {
        assert!(bar_tag("VAV-7") && bar_tag("UH-2A-04") && bar_tag("T2-1"));
        assert!(!bar_tag("OFFICE") && !bar_tag("1200"));
    }
}
