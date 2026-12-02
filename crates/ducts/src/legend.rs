//! The legend sheet's symbols read as templates, and every place one is drawn on a plan found by its lines
//! (legend.js): a symbol is found by one of its lines - its longest, the ANCHOR - and proved by the rest: every line of
//! the template, moved as the anchor says (turned, mirrored, scaled), must be drawn there too, and its letters.
//!
//! The legend's tables come from the ruled-table reader (cells with their text, rows); they are handed in.

use almosttakeoff_model::JsHypot;
use almosttakeoff_geom::SegIndex;
use almosttakeoff_model::{Page, Pg, Pt, Rect, Seg, Word};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(SYMBOL|DESCRIPTION)$").unwrap());
static OR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-?OR-?$").unwrap());
static WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
const DEG: f64 = 180.0 / std::f64::consts::PI;

fn in_box(x: f64, y: f64, b: Rect, pad: f64) -> bool {
    x >= b[0] - pad && x <= b[2] + pad && y >= b[1] - pad && y <= b[3] + pad
}

/// A ruled table's cell (grid.js): its rows, its box, its text.
#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub r0: usize,
    pub r1: usize,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub text: String,
}

/// A ruled table (grid.js): its cells and its rows' rule heights.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub cells: Vec<Cell>,
    pub row_y: Vec<f64>,
}

/// One line, curve or polyline of a template.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// 's' a line, 'c' a curve, 'p' a polyline of short lines.
    pub k: char,
    pub p: Vec<f64>,
    pub l: f64,
    pub w: f64,
    pub fill: bool,
}

/// A legend symbol: its name (the description), where it is drawn, its lines and its letters.
#[derive(Clone, Debug, Default)]
pub struct Template {
    pub name: String,
    pub bx: Rect,
    pub items: Vec<Item>,
    pub words: Vec<String>,
    pub n: usize,
    pub li: usize,
    /// (the core of a symbol: all its drawing, and the scale it is drawn at on the sheet)
    pub full: Option<Vec<Item>>,
    pub scale: Option<f64>,
}

/// The legend's entries from a legend sheet's page: the ruled table headed SYMBOL / DESCRIPTION, each description's
/// lines grouped by their gaps into one entry, the symbol's lines, curves and words from the symbol column beside it.
pub fn read_legend(page: &Page, tables: &[Table]) -> Vec<Template> {
    let (pg, words, lines) = (&page.pg, &page.words, &page.lines);
    let mut out: Vec<Template> = vec![];
    for t in tables {
        let heads: Vec<&Cell> = t.cells.iter().filter(|c| HEAD.is_match(c.text.trim())).collect();
        if heads.is_empty() {
            continue;
        }
        let last = t.cells.iter().map(|c| c.r1).max().unwrap_or(0);
        let mut body: Vec<&Cell> = t.cells.iter().filter(|c| c.r1 == last && c.r0 < last && c.y1 - c.y0 > 40.0).collect();
        body.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let kind_of = |c: &Cell| heads.iter().find(|h| h.x0 >= c.x0 - 1.0 && h.x1 <= c.x1 + 1.0).map(|h| h.text.trim().to_string()).unwrap_or_default();
        let cols: Vec<(&Cell, String)> = body.iter().map(|c| (*c, kind_of(c))).collect();
        for i in 0..cols.len() {
            if cols[i].1 != "SYMBOL" || cols.get(i + 1).map(|c| c.1.as_str()) != Some("DESCRIPTION") {
                continue;
            }
            let (sc, dc) = (cols[i].0, cols[i + 1].0);
            let (body_y0, body_y1) = (sc.y0, sc.y1);
            let (dx, sx) = ([dc.x0 - 1.0, dc.x1 + 1.0], [sc.x0 - 1.0, sc.x1 + 1.0]);
            struct L {
                t: String,
                y0: f64,
                y1: f64,
                size: f64,
                cy: f64,
            }
            let mut ls: Vec<L> = lines
                .iter()
                .filter(|l| l.x1 > dx[0] && l.x0 < dx[1] && l.cy > body_y0 && l.cy < body_y1 && l.ang.abs() < 5.0)
                .map(|l| L { t: page.words_of(l).filter(|w| w.cx > dx[0] && w.cx < dx[1]).map(|w| w.t.as_str()).collect::<Vec<_>>().join(" "), y0: l.y0, y1: l.y1, size: l.size, cy: l.cy })
                .filter(|l| !l.t.is_empty())
                .collect();
            ls.sort_by(|a, b| b.cy.total_cmp(&a.cy));
            let mut groups: Vec<(Vec<String>, f64, f64)> = vec![];
            for l in &ls {
                match groups.last_mut() {
                    Some(g) if g.1 - l.y1 < 0.9 * l.size => {
                        g.0.push(l.t.clone());
                        g.1 = g.1.min(l.y0);
                    }
                    _ => groups.push((vec![l.t.clone()], l.y0, l.y1)),
                }
            }
            for gi in 0..groups.len() {
                let g = &groups[gi];
                let above = if gi > 0 { groups[gi - 1].1 } else { body_y1 };
                let below = if gi + 1 < groups.len() { groups[gi + 1].2 } else { body_y0 };
                let band = [(g.1 + below) / 2.0, (g.2 + above) / 2.0];
                let name = WS.replace_all(&g.0.join(" "), " ").trim().to_string();
                let or = words.iter().find(|w| OR.is_match(&w.t) && w.cx > sx[0] && w.cx < sx[1] && w.cy > band[0] && w.cy < band[1]);
                let boxes: Vec<Rect> = match or {
                    Some(o) => vec![[sx[0], band[0], o.x0 - 1.0, band[1]], [o.x1 + 1.0, band[0], sx[1], band[1]]],
                    None => vec![[sx[0], band[0], sx[1], band[1]]],
                };
                for b in boxes {
                    if let Some(mut e) = symbol_in(pg, words, b, &[sc.x0, sc.x1], &t.row_y) {
                        if e.n >= 2 {
                            e.name = name.clone();
                            e.li = out.len();
                            out.push(e);
                        }
                    }
                }
            }
        }
    }
    out
}

fn seg_len(s: &Seg) -> f64 {
    (s.x2 - s.x1).jhypot(s.y2 - s.y1)
}

fn symbol_in(pg: &Pg, words: &[Word], b: Rect, rules_x: &[f64], rules_y: &[f64]) -> Option<Template> {
    let (pp, ss, cv) = (&pg.paths, &pg.segs, &pg.curves);
    let mut items: Vec<Item> = vec![];
    let on_rule = |s: &Seg| rules_x.iter().any(|x| (s.x1 - x).abs() < 1.5 && (s.x2 - x).abs() < 1.5) || rules_y.iter().any(|y| (s.y1 - y).abs() < 1.5 && (s.y2 - y).abs() < 1.5);
    let white = |f: &str| {
        let c = f.as_bytes();
        c.len() == 7 && c[0] == b'#' && [1, 3, 5].iter().all(|&i| c[i].eq_ignore_ascii_case(&b'f') && c[i + 1].is_ascii_hexdigit())
    };
    for p in pp {
        let segs = &ss[p.s.min(ss.len())..(p.s + p.n).min(ss.len())];
        if p.paint == "f" {
            if white(&p.fill) || p.nc > 0 {
                continue;
            }
            let inside = p.n > 0 && segs.iter().all(|s| in_box(s.x1, s.y1, b, 0.0) && in_box(s.x2, s.y2, b, 0.0));
            if inside && p.n <= 8 {
                for s in segs {
                    if seg_len(s) >= 0.3 {
                        items.push(Item { k: 's', p: vec![s.x1, s.y1, s.x2, s.y2], l: seg_len(s), w: 0.0, fill: true });
                    }
                }
            }
            continue;
        }
        for s in segs {
            if !in_box(s.x1, s.y1, b, 0.0) || !in_box(s.x2, s.y2, b, 0.0) || on_rule(s) || seg_len(s) < 0.3 {
                continue;
            }
            items.push(Item { k: 's', p: vec![s.x1, s.y1, s.x2, s.y2], l: seg_len(s), w: p.w, fill: false });
        }
        for c in &cv[p.c0.min(cv.len())..(p.c0 + p.nc).min(cv.len())] {
            let q = c.q;
            if !in_box(q[0], q[1], b, 0.0) || !in_box(q[6], q[7], b, 0.0) {
                continue;
            }
            items.push(Item { k: 'c', p: q.to_vec(), l: (q[6] - q[0]).jhypot(q[7] - q[1]), w: p.w, fill: false });
        }
    }
    if items.is_empty() {
        return None;
    }
    let mut seen = HashSet::new();
    let key = |it: &Item, rev: bool| {
        let pts: Vec<f64> = if rev && it.k == 's' { vec![it.p[2], it.p[3], it.p[0], it.p[1]] } else { it.p.clone() };
        format!("{}{:.2}:{}", it.k, it.w, pts.iter().map(|v| format!("{v:.1}")).collect::<Vec<_>>().join(","))
    };
    let uniq: Vec<Item> = items
        .into_iter()
        .filter(|it| {
            let (k, k2) = (key(it, false), key(it, true));
            if seen.contains(&k) || seen.contains(&k2) {
                return false;
            }
            seen.insert(k);
            true
        })
        .collect();
    let items = chains(uniq);
    let bx = box_of(&items);
    let ws: Vec<String> = words.iter().filter(|w| in_box(w.cx, w.cy, bx, 1.0) && !OR.is_match(&w.t)).map(|w| w.t.clone()).collect();
    let n = items.len();
    Some(Template { name: String::new(), bx, items, words: ws, n, li: 0, full: None, scale: None })
}

fn chains(items: Vec<Item>) -> Vec<Item> {
    let short = |it: &Item| it.k == 's' && it.l < 4.0;
    let key = |it: &Item, end: bool| format!("{}|{:.1},{:.1}", it.w, it.p[if end { 2 } else { 0 }], it.p[if end { 3 } else { 1 }]);
    let mut by_start: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        if short(it) {
            by_start.entry(key(it, false)).or_default().push(i);
        }
    }
    let mut used: HashSet<usize> = HashSet::new();
    let mut out = vec![];
    for (i, it) in items.iter().enumerate() {
        if !short(it) || used.contains(&i) {
            continue;
        }
        let mut members = vec![i];
        let mut cur = i;
        for _ in 0..400 {
            let j = by_start.get(&key(&items[cur], true)).and_then(|l| l.iter().copied().find(|q| !used.contains(q) && !members.contains(q)));
            let Some(j) = j else { break };
            members.push(j);
            cur = j;
        }
        if members.len() < 4 {
            continue;
        }
        for &j in &members {
            used.insert(j);
        }
        let mut pts = vec![it.p[0], it.p[1]];
        let mut l = 0.0;
        for &j in &members {
            pts.push(items[j].p[2]);
            pts.push(items[j].p[3]);
            l += items[j].l;
        }
        out.push(Item { k: 'p', p: pts, l, w: it.w, fill: it.fill });
    }
    for (i, it) in items.into_iter().enumerate() {
        if !used.contains(&i) {
            out.push(it);
        }
    }
    out
}

fn box_of(items: &[Item]) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for it in items {
        for j in (0..it.p.len()).step_by(2) {
            x0 = x0.min(it.p[j]);
            x1 = x1.max(it.p[j]);
            y0 = y0.min(it.p[j + 1]);
            y1 = y1.max(it.p[j + 1]);
        }
    }
    [x0, y0, x1, y1]
}

#[derive(Clone, Copy)]
struct Line4 {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

fn anchor_of(it: &Item) -> Line4 {
    if it.k == 's' {
        Line4 { x1: it.p[0], y1: it.p[1], x2: it.p[2], y2: it.p[3] }
    } else {
        Line4 { x1: it.p[0], y1: it.p[1], x2: it.p[6], y2: it.p[7] }
    }
}

struct Placement {
    a: Line4,
    c: Line4,
    m: f64,
    scale: f64,
    ca: f64,
    sa: f64,
    cc: f64,
    sc: f64,
    rot: f64,
}

impl Placement {
    fn new(a: Line4, c: Line4, mirror: bool) -> Self {
        let ta = (a.y2 - a.y1).atan2(a.x2 - a.x1);
        let tc = (c.y2 - c.y1).atan2(c.x2 - c.x1);
        let al = (a.x2 - a.x1).jhypot(a.y2 - a.y1);
        let scale = (c.x2 - c.x1).jhypot(c.y2 - c.y1) / if al == 0.0 { 1.0 } else { al };
        Placement { a, c, m: if mirror { -1.0 } else { 1.0 }, scale, ca: (-ta).cos(), sa: (-ta).sin(), cc: tc.cos(), sc: tc.sin(), rot: ((tc - ta) * DEG + 360.0) % 360.0 }
    }
    fn map(&self, x: f64, y: f64) -> Pt {
        let (dx, dy) = (x - self.a.x1, y - self.a.y1);
        let ax = (dx * self.ca - dy * self.sa) * self.scale;
        let ay = (dx * self.sa + dy * self.ca) * self.m * self.scale;
        [self.c.x1 + ax * self.cc - ay * self.sc, self.c.y1 + ax * self.sc + ay * self.cc]
    }
}

/// A legend symbol found on a plan.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Found {
    pub name: String,
    pub li: usize,
    pub at: Pt,
    #[serde(rename = "box")]
    pub bx: Rect,
    pub rot: f64,
    pub mirror: bool,
    pub scale: f64,
    pub score: f64,
    pub n: usize,
    pub hit: usize,
    pub words: Vec<String>,
    #[serde(skip)]
    used: HashSet<i64>,
    #[serde(skip)]
    hits: Vec<u8>,
    #[serde(skip)]
    word_box: Rect,
}

/// Every place a legend symbol is drawn on the page within `region`: by an anchor line, proved by the rest of its
/// lines and its letters, in two passes (loose: where it recurs and which of its lines are its core; strict: every
/// instance of the core). -> one match per place, best first.
pub fn find_symbols(page: &Page, legend: &[Template], region: Option<Rect>, duct_width: Option<f64>) -> Vec<Found> {
    let (tol, min_score, anchors, scales) = (0.7, 0.85, 4usize, [0.5, 2.0]);
    let (pg, words) = (&page.pg, &page.words);
    let (ss, pp, cv) = (&pg.segs, &pg.paths, &pg.curves);
    let in_r = |x: f64, y: f64| region.is_none_or(|r| in_box(x, y, r, 0.0));
    let grey = |c: &str| c.len() >= 3 && c.starts_with('#') && u8::from_str_radix(&c[1..3], 16).is_ok_and(|v| v >= 100);
    let ok_path = |pi: usize| pp.get(pi).is_some_and(|p| p.paint != "f" && !grey(&p.color) && duct_width.is_none_or(|w| (p.w - w).abs() > 0.05));
    let index = SegIndex::new(ss);
    let chords: Vec<Seg> = cv.iter().map(|c| Seg::new(c.q[0], c.q[1], c.q[6], c.q[7])).collect();
    let curve_index = SegIndex::new(&chords);
    let mut by_len: Vec<(usize, f64, f64)> = vec![];
    for (si, s) in ss.iter().enumerate() {
        if ok_path(s.p) && in_r(s.x1, s.y1) {
            by_len.push((si, seg_len(s), pp[s.p].w));
        }
    }
    by_len.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut curves_by_len: Vec<(usize, f64, f64)> = vec![];
    for (ci, c) in cv.iter().enumerate() {
        if ok_path(c.p) && in_r(c.q[0], c.q[1]) {
            curves_by_len.push((ci, (c.q[6] - c.q[0]).jhypot(c.q[7] - c.q[1]), pp[c.p].w));
        }
    }
    curves_by_len.sort_by(|a, b| a.1.total_cmp(&b.1));
    let near = |list: &[(usize, f64, f64)], lo: f64, hi: f64, w: Option<f64>| -> Vec<(usize, f64, f64)> {
        let i0 = list.partition_point(|e| e.1 < lo);
        list[i0..].iter().take_while(|e| e.1 <= hi).filter(|e| w.is_none_or(|w| (e.2 - w).abs() < 0.08)).copied().collect()
    };
    let pen_ok = |pi: usize, w: Option<f64>| w.is_none_or(|w| w == 0.0 || (pp[pi].w - w).abs() < 0.08);
    let under = |px: f64, py: f64, ux: f64, uy: f64, w: Option<f64>| -> Option<usize> {
        for si in index.query(px - tol, py - tol, px + tol, py + tol) {
            let s = &ss[si];
            if !ok_path(s.p) || !pen_ok(s.p, w) {
                continue;
            }
            let sl = seg_len(s);
            if sl < 0.2 {
                continue;
            }
            let (vx, vy) = ((s.x2 - s.x1) / sl, (s.y2 - s.y1) / sl);
            if (ux * vx + uy * vy).abs() < 0.985 {
                continue;
            }
            let t = (px - s.x1) * vx + (py - s.y1) * vy;
            if t < -tol || t > sl + tol {
                continue;
            }
            if (px - s.x1 - vx * t).jhypot(py - s.y1 - vy * t) <= tol {
                return Some(si);
            }
        }
        None
    };
    let drawn_seg = |x1: f64, y1: f64, x2: f64, y2: f64, w: Option<f64>, used: &mut HashSet<i64>| -> bool {
        let l = (x2 - x1).jhypot(y2 - y1);
        if l < 0.2 {
            return true;
        }
        let (ux, uy) = ((x2 - x1) / l, (y2 - y1) / l);
        let Some(mid) = under((x1 + x2) / 2.0, (y1 + y2) / 2.0, ux, uy, w) else { return false };
        let n = 2f64.max((l / 3.0).ceil()) as usize;
        let mut on = 0;
        let mut ids = vec![mid];
        for i in 0..=n {
            let (px, py) = (x1 + ux * (l * i as f64) / n as f64, y1 + uy * (l * i as f64) / n as f64);
            if let Some(h) = under(px, py, ux, uy, w) {
                on += 1;
                ids.push(h);
            }
        }
        let ok = on as f64 >= 0.9 * (n + 1) as f64;
        if ok {
            for id in ids {
                used.insert(id as i64);
            }
        }
        ok
    };
    let drawn_curve = |q: &[f64], w: Option<f64>, used: &mut HashSet<i64>| -> bool {
        let mid = [0.125 * q[0] + 0.375 * q[2] + 0.375 * q[4] + 0.125 * q[6], 0.125 * q[1] + 0.375 * q[3] + 0.375 * q[5] + 0.125 * q[7]];
        for ci in curve_index.query(q[0].min(q[6]) - tol, q[1].min(q[7]) - tol, q[0].max(q[6]) + tol, q[1].max(q[7]) + tol) {
            let c = cv[ci].q;
            if !ok_path(cv[ci].p) || !pen_ok(cv[ci].p, w) {
                continue;
            }
            let ends = ((c[0] - q[0]).jhypot(c[1] - q[1]) <= tol && (c[6] - q[6]).jhypot(c[7] - q[7]) <= tol) || ((c[0] - q[6]).jhypot(c[1] - q[7]) <= tol && (c[6] - q[0]).jhypot(c[7] - q[1]) <= tol);
            if !ends {
                continue;
            }
            let cm = [0.125 * c[0] + 0.375 * c[2] + 0.375 * c[4] + 0.125 * c[6], 0.125 * c[1] + 0.375 * c[3] + 0.375 * c[5] + 0.125 * c[7]];
            if (cm[0] - mid[0]).jhypot(cm[1] - mid[1]) <= 2.0 * tol {
                used.insert(-1 - ci as i64);
                return true;
            }
        }
        false
    };
    let drawn_item = |it: &Item, pl: &Placement, used: &mut HashSet<i64>| -> bool {
        let w = if it.fill { None } else { Some(it.w) };
        match it.k {
            's' => {
                let (a, b) = (pl.map(it.p[0], it.p[1]), pl.map(it.p[2], it.p[3]));
                drawn_seg(a[0], a[1], b[0], b[1], w, used)
            }
            'p' => {
                let (mut on, mut n) = (0, 0);
                let mut j = 0;
                while j + 3 < it.p.len() {
                    let (a, b) = (pl.map(it.p[j], it.p[j + 1]), pl.map(it.p[j + 2], it.p[j + 3]));
                    n += 1;
                    if drawn_seg(a[0], a[1], b[0], b[1], w, used) {
                        on += 1;
                    }
                    j += 2;
                }
                n > 0 && on as f64 >= 0.9 * n as f64
            }
            _ => {
                let mut q = vec![];
                for j in (0..8).step_by(2) {
                    let p = pl.map(it.p[j], it.p[j + 1]);
                    q.push(p[0]);
                    q.push(p[1]);
                }
                drawn_curve(&q, Some(it.w), used)
            }
        }
    };
    let pen_of = |it: &Item| if it.fill { "f".to_string() } else { format!("{:.2}", it.w) };
    let pass = |templates: &[Option<Template>], min: f64, n_anchors: usize, need_words: bool, min_hits: usize| -> Vec<Found> {
        let mut out = vec![];
        for (li, e) in templates.iter().enumerate() {
            let Some(e) = e else { continue };
            if e.items.len() < 2 {
                continue;
            }
            let mut order: Vec<usize> = (0..e.items.len()).collect();
            order.sort_by(|a, b| e.items[*b].l.total_cmp(&e.items[*a].l));
            let mut seen = HashSet::new();
            let sc = match e.scale {
                Some(s) => [s / 1.1, s * 1.1],
                None => scales,
            };
            let cands_of = |i: usize| {
                let it = &e.items[i];
                let pen = if it.fill { None } else { Some(it.w) };
                if it.k == 's' { near(&by_len, it.l * sc[0], it.l * sc[1], pen) } else { near(&curves_by_len, it.l * sc[0], it.l * sc[1], pen) }
            };
            let mut rare: Vec<(usize, Vec<(usize, f64, f64)>, String)> = order.iter().copied().filter(|&i| e.items[i].l >= 4.0 && e.items[i].k != 'p' && !e.items[i].fill).map(|i| (i, cands_of(i), pen_of(&e.items[i]))).filter(|a| !a.1.is_empty() && a.1.len() <= 3000).collect();
            rare.sort_by_key(|a| a.1.len());
            let mut per_pen: HashMap<String, usize> = HashMap::new();
            let anchors_of: Vec<&(usize, Vec<(usize, f64, f64)>, String)> = rare.iter().filter(|a| { let n = per_pen.entry(a.2.clone()).or_insert(0); *n += 1; *n <= 2 }).take(n_anchors + 2).collect();
            for (ai, cand_list, _) in anchors_of {
                let ai = *ai;
                let a = anchor_of(&e.items[ai]);
                if e.items[ai].l < 2.0 {
                    continue;
                }
                let cands: Vec<Line4> = cand_list.iter().map(|c| { let s = if e.items[ai].k == 's' { &ss[c.0] } else { &chords[c.0] }; Line4 { x1: s.x1, y1: s.y1, x2: s.x2, y2: s.y2 } }).collect();
                let a_pen = pen_of(&e.items[ai]);
                let mut ord: Vec<usize> = (0..e.items.len()).collect();
                ord.sort_by(|&x, &y| ((pen_of(&e.items[x]) != a_pen) as i32).cmp(&((pen_of(&e.items[y]) != a_pen) as i32)).then(e.items[y].l.total_cmp(&e.items[x].l)));
                let mut pen_count: HashMap<String, usize> = HashMap::new();
                for &i in &ord {
                    *pen_count.entry(pen_of(&e.items[i])).or_insert(0) += 1;
                }
                for c0 in &cands {
                    for flip in [false, true] {
                        let c = if flip { Line4 { x1: c0.x2, y1: c0.y2, x2: c0.x1, y2: c0.y1 } } else { *c0 };
                        for mirror in [false, true] {
                            let pl = Placement::new(a, c, mirror);
                            let mut hits = vec![0u8; e.items.len()];
                            let mut used: HashSet<i64> = HashSet::new();
                            let (mut hit, mut miss) = (0usize, 0usize);
                            let full_small = e.full.is_some() && e.items.len() <= 5;
                            let need = min_hits.max(((e.items.len() as f64 * min).ceil() as usize).saturating_sub(full_small as usize));
                            let allowed = e.items.len().saturating_sub(need);
                            let (mut ok, mut gate, mut gate_tries, mut gate_hits) = (true, false, 0usize, 0usize);
                            let gate_pen = if pen_count.get(&a_pen).copied().unwrap_or(0) < 2 { ord.iter().map(|&i| pen_of(&e.items[i])).find(|p| *p != a_pen).unwrap_or(a_pen.clone()) } else { a_pen.clone() };
                            for &i in &ord {
                                let drawn = i == ai || drawn_item(&e.items[i], &pl, &mut used);
                                if drawn {
                                    hits[i] = 1;
                                    hit += 1;
                                } else {
                                    miss += 1;
                                    if miss > allowed {
                                        ok = false;
                                        break;
                                    }
                                }
                                if !gate && pen_of(&e.items[i]) == gate_pen {
                                    gate_tries += 1;
                                    if drawn {
                                        gate_hits += 1;
                                    }
                                    if gate_hits >= 2 {
                                        gate = true;
                                    } else if gate_tries >= 3 || gate_tries >= pen_count[&gate_pen] {
                                        ok = false;
                                        break;
                                    }
                                }
                            }
                            if !gate {
                                ok = false;
                            }
                            if !ok || hit < need {
                                continue;
                            }
                            let score = hit as f64 / e.items.len() as f64;
                            let box_of_placed = |list: &[Item]| {
                                let mut pts = vec![];
                                for it in list {
                                    for j in (0..it.p.len()).step_by(2) {
                                        pts.push(pl.map(it.p[j], it.p[j + 1]));
                                    }
                                }
                                [pts.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min), pts.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min), pts.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max), pts.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max)]
                            };
                            let bx = box_of_placed(&e.items);
                            let full_box = e.full.as_ref().map(|f| box_of_placed(f)).unwrap_or(bx);
                            let reach = 0.6 * (full_box[2] - full_box[0]).jhypot(full_box[3] - full_box[1]) + 2.0;
                            let (cx, cy) = ((bx[0] + bx[2]) / 2.0, (bx[1] + bx[3]) / 2.0);
                            let word_box = [cx - reach, cy - reach, cx + reach, cy + reach];
                            if need_words && !e.words.is_empty() {
                                let here: Vec<&str> = words.iter().filter(|w| in_box(w.cx, w.cy, word_box, 0.0)).map(|w| w.t.as_str()).collect();
                                if !e.words.iter().all(|t| here.contains(&t.as_str())) {
                                    continue;
                                }
                            }
                            let key = ((bx[0] + 0.5).floor() as i64, (bx[1] + 0.5).floor() as i64, mirror, (pl.rot / 15.0 + 0.5).floor() as i64);
                            if !seen.insert(key) {
                                continue;
                            }
                            out.push(Found { name: e.name.clone(), li, used, at: [cx, cy], bx, word_box, rot: (pl.rot * 10.0 + 0.5).floor() / 10.0, mirror, scale: (pl.scale * 100.0 + 0.5).floor() / 100.0, score: (score * 100.0 + 0.5).floor() / 100.0, n: e.items.len(), hit, hits, words: vec![] });
                        }
                    }
                }
            }
        }
        out
    };
    let all: Vec<Option<Template>> = legend.iter().cloned().map(Some).collect();
    let loose = pass(&all, 0.0, anchors, true, 4);
    let cores: Vec<Option<Template>> = legend
        .iter()
        .enumerate()
        .map(|(li, e)| {
            let all: Vec<&Found> = loose.iter().filter(|f| f.li == li).collect();
            if all.len() < 2 {
                return None;
            }
            let mut bins: Vec<(i64, usize)> = vec![];
            for f in &all {
                let k = (f.scale.ln() / 1.08f64.ln() + 0.5).floor() as i64;
                match bins.iter_mut().find(|b| b.0 == k) {
                    Some(b) => b.1 += 1,
                    None => bins.push((k, 1)),
                }
            }
            bins.sort_by(|a, b| b.1.cmp(&a.1));
            let (k_best, n_best) = bins[0];
            if n_best < 2 {
                return None;
            }
            let sc = 1.08f64.powi(k_best as i32);
            let mut m: Vec<&&Found> = all.iter().filter(|f| f.scale > sc / 1.12 && f.scale < sc * 1.12).collect();
            m.sort_by(|a, b| b.hit.cmp(&a.hit));
            m.truncate(30);
            let mut count = vec![0f64; e.items.len()];
            for f in &m {
                for (i, c) in count.iter_mut().enumerate() {
                    *c += f.hits[i] as f64;
                }
            }
            let mut pens: Vec<(String, Vec<usize>)> = vec![];
            for (i, it) in e.items.iter().enumerate() {
                let k = pen_of(it);
                match pens.iter_mut().find(|p| p.0 == k) {
                    Some(p) => p.1.push(i),
                    None => pens.push((k, vec![i])),
                }
            }
            let mut keep_pen = HashSet::new();
            for (k, idx) in &pens {
                let low = idx.iter().filter(|&&i| count[i] < 0.5 * m.len() as f64).count();
                let mean = idx.iter().map(|&i| count[i]).sum::<f64>() / (idx.len() * m.len()) as f64;
                if low <= 1 && mean >= 0.6 {
                    keep_pen.insert(k.clone());
                }
            }
            let keep: Vec<Item> = e.items.iter().filter(|it| keep_pen.contains(&pen_of(it))).cloned().collect();
            let ink = |l: &[Item]| l.iter().map(|it| it.l).sum::<f64>();
            if keep.iter().filter(|it| !it.fill).count() < 3 || ink(&keep) < 0.12 * ink(&e.items) || ink(&keep) * sc < 10.0 {
                return None;
            }
            Some(Template { n: keep.len(), items: keep, full: Some(e.items.clone()), scale: Some(sc), ..e.clone() })
        })
        .collect();
    let strict: Vec<Found> = pass(&cores, min_score, 3, false, 3).into_iter().filter(|f| f.hit >= 3).collect();
    let mut found = vec![];
    for mut f in strict {
        let e = &legend[f.li];
        let here: Vec<String> = words.iter().filter(|w| in_box(w.cx, w.cy, f.word_box, 0.0)).map(|w| w.t.clone()).collect();
        if !e.words.is_empty() && !e.words.iter().all(|t| here.contains(t)) {
            continue;
        }
        f.words = here;
        found.push(f);
    }
    found.sort_by(|p, q| q.hit.cmp(&p.hit).then(q.score.total_cmp(&p.score)));
    let overlap = |a: Rect, b: Rect| {
        let (w, h) = (a[2].min(b[2]) - a[0].max(b[0]), a[3].min(b[3]) - a[1].max(b[1]));
        if w <= 0.0 || h <= 0.0 {
            return 0.0;
        }
        let area = |r: Rect| 1f64.max((r[2] - r[0]) * (r[3] - r[1]));
        (w * h) / area(a).min(area(b))
    };
    let mut kept: Vec<Found> = vec![];
    for f in found {
        let dup = kept.iter().any(|k| {
            let shared = f.used.iter().filter(|id| k.used.contains(id)).count();
            (k.at[0] - f.at[0]).jhypot(k.at[1] - f.at[1]) < 2.0 || (k.li == f.li && (shared >= 2 || overlap(k.bx, f.bx) > if f.hit < k.hit { 0.1 } else { 0.5 })) || (in_box(f.bx[0], f.bx[1], k.bx, 0.5) && in_box(f.bx[2], f.bx[3], k.bx, 0.5) && f.hit <= k.hit)
        });
        if !dup {
            kept.push(f);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use almosttakeoff_model::Path;

    /// A damper-like symbol: a box with a diagonal, 6 lines, drawn in a 0.5 pen.
    fn symbol(ox: f64, oy: f64, k: f64, p: usize) -> Vec<Seg> {
        let pts = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
        let mut out = vec![];
        for i in 0..4 {
            let (a, b) = (pts[i], pts[(i + 1) % 4]);
            out.push(Seg::with_path(ox + k * a[0], oy + k * a[1], ox + k * b[0], oy + k * b[1], p));
        }
        out.push(Seg::with_path(ox, oy, ox + 10.0 * k, oy + 6.0 * k, p));
        out.push(Seg::with_path(ox + 5.0 * k, oy, ox + 5.0 * k, oy + 6.0 * k, p));
        out
    }

    #[test]
    fn a_legend_symbol_is_found_wherever_the_plan_draws_it_and_nowhere_else() {
        let tmpl_segs = symbol(0.0, 0.0, 1.0, 0);
        let items: Vec<Item> = tmpl_segs.iter().map(|s| Item { k: 's', p: vec![s.x1, s.y1, s.x2, s.y2], l: seg_len(s), w: 0.5, fill: false }).collect();
        let t = Template { name: "DAMPER".into(), bx: box_of(&items), n: items.len(), items, ..Default::default() };
        // on the plan: three of them (one turned a quarter), and a lone box with no diagonal
        let mut segs = symbol(100.0, 100.0, 1.0, 0);
        segs.extend(symbol(200.0, 100.0, 1.0, 0));
        for s in symbol(0.0, 0.0, 1.0, 0) {
            segs.push(Seg::with_path(300.0 - s.y1, 100.0 + s.x1, 300.0 - s.y2, 100.0 + s.x2, 0));
        }
        segs.push(Seg::with_path(400.0, 100.0, 410.0, 100.0, 0));
        segs.push(Seg::with_path(410.0, 100.0, 410.0, 106.0, 0));
        let page = Page { pg: Pg { view: [0.0, 0.0, 600.0, 400.0], paths: vec![Path { w: 0.5, ..Default::default() }], segs, ..Default::default() }, ..Default::default() };
        let f = find_symbols(&page, &[t], None, None);
        assert_eq!(f.len(), 3, "{:?}", f.iter().map(|x| x.at).collect::<Vec<_>>());
        assert!(f.iter().all(|x| x.name == "DAMPER" && x.hit >= 3));
        assert!(f.iter().any(|x| (x.rot - 90.0).abs() < 1.0 || (x.rot - 270.0).abs() < 1.0), "one turned");
    }
}
