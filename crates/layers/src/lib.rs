//! Every line, arc, fill and word on a plan sheet given a CLASS (layers.js): duct (by system), air device, tag, room
//! tag, grid, dimension, wall, door, window, fixture, hatch, text, the sheet's own frame - so a sheet can be shown as
//! layers and what the engine did not read is its own class (duct-pen lines near no duct run).
//!
//! Three tiers, strongest first: (1) the PDF's own optional-content layer names; (2) what the engine read on the view
//! (runs by system, devices, VAV boxes, tags, marks, schedules, view titles, title block, border); (3) the pen and the
//! geometry of what is left (grey architecture: walls, doors, windows, fixtures; grids, dimensions, hatches, shapes).

use almosttakeoff_model::JsHypot;
use almosttakeoff_geom::SegIndex;
use almosttakeoff_model::{Page, Path, Pt, Rect, Seg};
use almosttakeoff_planread::PlanView;
use almosttakeoff_plan::TextRef;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::LazyLock;

/// The tree: (id, label, parent), parents first.
pub const LAYERS: [(&str, &str, Option<&str>); 50] = [
    ("other", "Unclassified", None),
    ("duct", "Ductwork", None),
    ("duct.SA", "Supply", Some("duct")),
    ("duct.RA", "Return", Some("duct")),
    ("duct.EA", "Exhaust", Some("duct")),
    ("duct.TA", "Transfer", Some("duct")),
    ("duct.OA", "Outside air", Some("duct")),
    ("duct.unread", "Not read as a run", Some("duct")),
    ("device", "Air devices", None),
    ("equip", "Equipment", None),
    ("equip.vav", "VAV boxes", Some("equip")),
    ("equip.unit", "Units", Some("equip")),
    ("tag", "Tags and labels", None),
    ("tag.size", "Duct sizes", Some("tag")),
    ("tag.device", "Device tags", Some("tag")),
    ("tag.room", "Room tags", Some("tag")),
    ("tag.keynote", "Keynotes", Some("tag")),
    ("tag.mark", "Damper and access marks", Some("tag")),
    ("tag.equip", "Equipment tags", Some("tag")),
    ("tag.leader", "Leaders", Some("tag")),
    ("text", "Text", None),
    ("text.title", "View titles", Some("text")),
    ("text.dim", "Dimension text", Some("text")),
    ("text.note", "Notes", Some("text")),
    ("text.table", "Schedule text", Some("text")),
    ("dim", "Dimensions", None),
    ("grid", "Grids", None),
    ("grid.line", "Grid lines", Some("grid")),
    ("grid.bubble", "Grid bubbles", Some("grid")),
    ("arch", "Architecture", None),
    ("arch.wall", "Walls", Some("arch")),
    ("arch.door", "Doors", Some("arch")),
    ("arch.window", "Windows", Some("arch")),
    ("arch.fixture", "Fixtures and furniture", Some("arch")),
    ("arch.hidden", "Hidden and ceiling lines", Some("arch")),
    ("arch.other", "Other architecture", Some("arch")),
    ("hatch", "Hatches and fills", None),
    ("hatch.fill", "Fills", Some("hatch")),
    ("hatch.mask", "White masks", Some("hatch")),
    ("hatch.pattern", "Hatch patterns", Some("hatch")),
    ("sheet", "Sheet", None),
    ("sheet.border", "Border", Some("sheet")),
    ("sheet.titleblock", "Title block", Some("sheet")),
    ("sheet.table", "Schedules", Some("sheet")),
    ("sheet.legend", "Legend and notes", Some("sheet")),
    ("symbol", "Symbols", None),
    ("pipe", "Piping and other lines", None),
    ("hidden", "Dashed lines", None),
    ("heavy", "Heavy lines", None),
    ("image", "Pictures", None),
];

/// The class ids in order (index = class number; 0 = 'other').
pub fn layer_ids() -> Vec<&'static str> {
    LAYERS.iter().map(|l| l.0).filter(|id| !id.is_empty()).collect()
}

/// A class's label for the Layers list (its id when no class has it: layers.js layerLabel).
pub fn layer_label(id: &str) -> &str {
    LAYERS.iter().find(|l| l.0 == id).map(|l| l.1).unwrap_or(id)
}

/// The class a class sits under (layers.js layerParent).
pub fn layer_parent(id: &str) -> Option<&'static str> {
    LAYERS.iter().find(|l| l.0 == id).and_then(|l| l.2)
}

/// A class in the Layers list's tree: its id, label, count and the classes under it.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerNode {
    pub id: String,
    pub label: String,
    pub parent: Option<String>,
    pub n: usize,
    pub children: Vec<LayerNode>,
}

/// The classes as a tree for a panel (layers.js layerTree): the classes a page has (its `classes`, parents first, in
/// the classes' order), each under its parent when the parent is listed, else at the top.
pub fn layer_tree(classes: &[(String, usize)]) -> Vec<LayerNode> {
    let node = |id: &str, n: usize| LayerNode { id: id.to_string(), label: layer_label(id).to_string(), parent: layer_parent(id).map(String::from), n, children: vec![] };
    let mut roots: Vec<LayerNode> = vec![];
    for (id, n) in classes {
        let parent = layer_parent(id).filter(|p| classes.iter().any(|(q, _)| q == p));
        match parent {
            // (a parent is listed before its children: it is already in the tree)
            Some(p) => {
                if let Some(r) = roots.iter_mut().find(|r| r.id == p) {
                    r.children.push(node(id, *n));
                } else if let Some(r) = roots.iter_mut().flat_map(|r| r.children.iter_mut()).find(|c| c.id == p) {
                    r.children.push(node(id, *n));
                }
            }
            None => roots.push(node(id, *n)),
        }
    }
    roots
}

/// Whether a class shows, given the hidden ones (a hidden parent hides its children: layers.js layerShown).
pub fn layer_shown(id: &str, hidden: &HashSet<String>) -> bool {
    let mut q = Some(id);
    while let Some(c) = q {
        if hidden.contains(c) {
            return false;
        }
        q = layer_parent(c);
    }
    true
}

fn class_index(id: &str) -> u8 {
    LAYERS.iter().position(|l| l.0 == id && !id.is_empty()).unwrap_or(0) as u8
}

macro_rules! re {
    ($n:ident, $p:expr) => {
        static $n: LazyLock<Regex> = LazyLock::new(|| Regex::new($p).unwrap());
    };
}
re!(L_WALL, r"WALL");
re!(L_DOOR, r"DOOR");
re!(L_WIN, r"GLAZ|WIND");
re!(L_PIPE, r"PIPE|SPRK|MECH-?PIP|REFR|CONDS?\b");
re!(L_EQ, r"HVAC-?EQPM|M-EQPM");
re!(L_DUCT, r"HVAC|DUCT|CDFF|DIFF");
re!(L_FIX, r"FURN|FIXT|EQPM|CASE|PLMB|SANR|APPL");
re!(L_GRID, r"GRID|COLS");
re!(L_DIM, r"DIMS?\b|DIMENSION");
re!(L_PLUMB, r"PLUMB");
re!(L_TB, r"TTLB|TITLE|BORDER|FRAME|SHEET");
re!(L_HATCH, r"PATT|HATCH|SOLID|FILL");
re!(L_ANNO, r"ANNO|TEXT|NOTE|IDEN|SYMB|TAG|LABL");
re!(L_ARCH, r"^A-|ARCH|FLOR|CLNG|CEIL|STAIR|ROOF|ELEV");
re!(L_ELEC, r"^E-|ELEC|LITE|POWR|COMM");
re!(DIM_TEXT, r#"^(\d+'(-\s?\d+(\s\d+/\d+)?")?|\d+(\s\d+/\d+)?"|\d+/\d+"|\d+'-\d+")$"#);
re!(GRID_TEXT, r"^([A-Z]{1,2}|\d{1,2}|[A-Z]\.\d|\d\.\d)$");

/// What an optional-content layer's name says it holds (AIA / NCS layer names, and plain words).
pub fn class_of_layer_name(name: &str) -> Option<&'static str> {
    let t = name.to_uppercase();
    if t.is_empty() {
        return None;
    }
    let rules: [(&Regex, &str); 15] = [
        (&L_WALL, "arch.wall"),
        (&L_DOOR, "arch.door"),
        (&L_WIN, "arch.window"),
        (&L_PIPE, "pipe"),
        (&L_EQ, "equip"),
        (&L_DUCT, "duct"),
        (&L_FIX, "arch.fixture"),
        (&L_GRID, "grid"),
        (&L_DIM, "dim"),
        (&L_PLUMB, "pipe"),
        (&L_TB, "sheet.titleblock"),
        (&L_HATCH, "hatch"),
        (&L_ANNO, "text.note"),
        (&L_ARCH, "arch.other"),
        (&L_ELEC, "pipe"),
    ];
    rules.iter().find(|(r, _)| r.is_match(&t)).map(|(_, c)| *c)
}

fn lum(hex: &str) -> f64 {
    almosttakeoff_geom::lum(hex).unwrap_or(0.0)
}
fn seg_len(s: &Seg) -> f64 {
    (s.x2 - s.x1).jhypot(s.y2 - s.y1)
}
fn in_box(x: f64, y: f64, b: Rect, pad: f64) -> bool {
    x >= b[0] - pad && x <= b[2] + pad && y >= b[1] - pad && y <= b[3] + pad
}
fn seg_in_box(s: &Seg, b: Rect, pad: f64) -> bool {
    in_box(s.x1, s.y1, b, pad) && in_box(s.x2, s.y2, b, pad)
}

/// A duct run as the layers read it: its system, and its polyline in sheet points with a half width per piece.
#[derive(Clone, Debug, Default)]
pub struct LayerRun {
    pub sys: String,
    pub id: String,
    pub half: f64,
    pub halves: Vec<f64>,
    pub pts: Vec<Pt>,
}

struct RunIndex<'a> {
    cell: f64,
    map: HashMap<(i64, i64), Vec<(usize, usize)>>,
    runs: &'a [LayerRun],
}

impl<'a> RunIndex<'a> {
    fn new(runs: &'a [LayerRun]) -> Self {
        let cell = 40.0;
        let mut map: HashMap<(i64, i64), Vec<(usize, usize)>> = HashMap::new();
        for (ri, r) in runs.iter().enumerate() {
            for i in 0..r.pts.len().saturating_sub(1) {
                let (a, b) = (r.pts[i], r.pts[i + 1]);
                let (x0, x1, y0, y1) = (a[0].min(b[0]) - r.half, a[0].max(b[0]) + r.half, a[1].min(b[1]) - r.half, a[1].max(b[1]) + r.half);
                for cx in (x0 / cell).floor() as i64..=(x1 / cell).floor() as i64 {
                    for cy in (y0 / cell).floor() as i64..=(y1 / cell).floor() as i64 {
                        map.entry((cx, cy)).or_default().push((ri, i));
                    }
                }
            }
        }
        RunIndex { cell, map, runs }
    }
    fn at(&self, x: f64, y: f64, pad: f64) -> Option<&'a LayerRun> {
        let k = ((x / self.cell).floor() as i64, (y / self.cell).floor() as i64);
        let mut best = None;
        let mut bd = f64::INFINITY;
        for &(ri, i) in self.map.get(&k).into_iter().flatten() {
            let r = &self.runs[ri];
            let (a, b) = (r.pts[i], r.pts[i + 1]);
            let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = vx * vx + vy * vy;
            let t = if l2 != 0.0 { (((x - a[0]) * vx + (y - a[1]) * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let d = (x - a[0] - vx * t).jhypot(y - a[1] - vy * t);
            let half = r.halves.get(i).copied().unwrap_or(r.half);
            if d <= half + pad && d < bd {
                bd = d;
                best = Some(r);
            }
        }
        best
    }
}

/// What a page's classes are.
#[derive(Clone, Debug, Default)]
pub struct Classified {
    pub paths: Vec<u8>,
    pub words: Vec<u8>,
    pub glyphs: Vec<u8>,
    pub images: Vec<u8>,
    /// How many items each tier classed: ocg, engine, style, other.
    pub tier: [usize; 4],
    /// Each class with its count (a parent counts its children); a child with none is left out.
    pub classes: Vec<(String, usize)>,
    pub title_block: Option<Rect>,
}

/// Classify one page. plans: the plan views read on it; runs: each plan's runs (sheet points, by system); ocg: the
/// PDF's optional-content layers (id -> name); tables: the schedules' boxes on this page.
pub fn classify_page(page: &Page, plans: &[&PlanView], runs: &[Vec<LayerRun>], ocg: Option<&HashMap<String, String>>, tables: &[Rect]) -> Classified {
    let pg = &page.pg;
    let (p_, s_, g_, w_) = (&pg.paths, &pg.segs, &pg.glyphs, &page.words);
    let mut path_cls = vec![0u8; p_.len()];
    let mut word_cls = vec![0u8; w_.len()];
    let mut glyph_cls = vec![0u8; g_.len()];
    let mut image_cls = vec![0u8; pg.images.len()];
    let mut tier = [0usize; 4];
    let index = SegIndex::new(s_);
    let view = pg.view;
    let (pw, ph) = (view[2] - view[0], view[3] - view[1]);
    let path_box: Vec<Rect> = p_
        .iter()
        .map(|p| {
            let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for s in &s_[p.s.min(s_.len())..(p.s + p.n).min(s_.len())] {
                x0 = x0.min(s.x1).min(s.x2);
                x1 = x1.max(s.x1).max(s.x2);
                y0 = y0.min(s.y1).min(s.y2);
                y1 = y1.max(s.y1).max(s.y2);
            }
            for c in &pg.curves[p.c0.min(pg.curves.len())..(p.c0 + p.nc).min(pg.curves.len())] {
                for j in (0..8).step_by(2) {
                    x0 = x0.min(c.q[j]);
                    x1 = x1.max(c.q[j]);
                    y0 = y0.min(c.q[j + 1]);
                    y1 = y1.max(c.q[j + 1]);
                }
            }
            if x0 == f64::INFINITY { [0.0; 4] } else { [x0, y0, x1, y1] }
        })
        .collect();
    let grey = |p: &Path| lum(if p.paint == "f" { &p.fill } else { &p.color }) >= 100.0;
    let white = |p: &Path| lum(if p.paint == "f" { &p.fill } else { &p.color }) >= 250.0;
    let seg_path = |si: usize| s_.get(si).map(|s| s.p).unwrap_or(usize::MAX);
    let tier_of = |t: &str| match t {
        "ocg" => 0,
        "engine" => 1,
        "style" => 2,
        _ => 3,
    };
    macro_rules! set_path {
        ($pi:expr, $id:expr, $t:expr) => {{
            let pi: usize = $pi;
            if pi < path_cls.len() && path_cls[pi] == 0 {
                path_cls[pi] = class_index($id);
                tier[tier_of($t)] += 1;
            }
        }};
    }
    macro_rules! set_word {
        ($wi:expr, $id:expr, $t:expr) => {{
            let wi: usize = $wi;
            if wi < word_cls.len() && word_cls[wi] == 0 {
                word_cls[wi] = class_index($id);
                tier[tier_of($t)] += 1;
            }
        }};
    }
    let words_in = |word_cls: &[u8], b: Rect, pad: f64| -> Vec<usize> { (0..w_.len()).filter(|&wi| word_cls[wi] == 0 && in_box(w_[wi].cx, w_[wi].cy, b, pad)).collect() };
    // tier 1: the PDF's own layers
    if let Some(ocg) = ocg.filter(|o| !o.is_empty()) {
        for (pi, p) in p_.iter().enumerate() {
            let Some(id) = &p.oc else { continue };
            if let Some(cls) = ocg.get(id).and_then(|n| class_of_layer_name(n)) {
                set_path!(pi, cls, "ocg");
            }
        }
        for (gi, g) in g_.iter().enumerate() {
            if let Some(cls) = g.oc.as_ref().and_then(|id| ocg.get(id)).and_then(|n| class_of_layer_name(n)) {
                if glyph_cls[gi] == 0 {
                    glyph_cls[gi] = class_index(cls);
                }
            }
        }
        for wi in 0..w_.len() {
            if let Some(&g0) = w_[wi].gi.first() {
                if glyph_cls.get(g0).is_some_and(|c| *c != 0) {
                    let id = LAYERS[glyph_cls[g0] as usize].0;
                    set_word!(wi, id, "ocg");
                }
            }
        }
    }
    // tier 2: the sheet's border
    for pi in 0..p_.len() {
        let b = path_box[pi];
        if b[2] - b[0] > 0.9 * pw && b[3] - b[1] > 0.9 * ph {
            set_path!(pi, "sheet.border", "engine");
        }
    }
    let views = &page.sheet.views;
    let views_x1 = (!views.is_empty()).then(|| views.iter().map(|v| v.x1).fold(f64::NEG_INFINITY, f64::max));
    let tb_x = page.sheet.number_box.map(|nb| nb[0].min(page.sheet.title_box.map(|t| t[0]).unwrap_or(f64::INFINITY)) - 6.0);
    let title_block = match (tb_x, views_x1) {
        (Some(tx), Some(vx)) if tx > vx - 30.0 => Some([tx.min(vx + 4.0), view[1], view[2], view[3]]),
        (Some(tx), None) => Some([tx, view[1], view[2], view[3]]),
        _ => None,
    };
    for v in views {
        let Some(li) = v.line else { continue };
        if let Some(l) = page.lines.get(li) {
            for &wi in &l.words {
                set_word!(wi, "text.title", "engine");
            }
        }
    }
    for (k, plan) in plans.iter().enumerate() {
        let ppf = plan.pt_per_ft.unwrap_or(9.0);
        let region = plan.region;
        let rs = runs.get(k).cloned().unwrap_or_default();
        let rix = RunIndex::new(&rs);
        let duct_w = plan.duct_width;
        let is_duct_pen = |p: &Path| duct_w.is_some_and(|w| p.paint != "f" && !grey(p) && (p.w - w).abs() < 0.03);
        struct Left {
            kind: String,
            text: String,
            a: Pt,
            b: Pt,
            dir: Pt,
            l: f64,
            half: f64,
        }
        let left: Vec<Left> = plan
            .not_duct
            .iter()
            .map(|x| {
                let l = (x.b[0] - x.a[0]).jhypot(x.b[1] - x.a[1]);
                let l = if l == 0.0 { 1.0 } else { l };
                Left { kind: x.kind.clone(), text: x.text.clone(), a: x.a, b: x.b, dir: [(x.b[0] - x.a[0]) / l, (x.b[1] - x.a[1]) / l], l, half: x.d_pt / 2.0 + 1.5 }
            })
            .collect();
        let left_at = |px: f64, py: f64| {
            left.iter().find(|q| {
                let (dx, dy) = (px - q.a[0], py - q.a[1]);
                let u = dx * q.dir[0] + dy * q.dir[1];
                let r = -dx * q.dir[1] + dy * q.dir[0];
                u >= -2.0 && u <= q.l + 2.0 && r.abs() <= q.half
            })
        };
        for pi in 0..p_.len() {
            let p = &p_[pi];
            if path_cls[pi] != 0 || !is_duct_pen(p) || p.n == 0 {
                continue;
            }
            let b = path_box[pi];
            if !(b[2] >= region[0] && b[0] <= region[2] && b[3] >= region[1] && b[1] <= region[3]) {
                continue;
            }
            let (mut hit, mut miss, mut off, mut off_n): (Option<&LayerRun>, usize, Option<&Left>, usize) = (None, 0, None, 0);
            for s in &s_[p.s..(p.s + p.n).min(s_.len())] {
                if hit.is_some() {
                    break;
                }
                let (mx, my) = ((s.x1 + s.x2) / 2.0, (s.y1 + s.y2) / 2.0);
                let pad = if seg_len(s) < 8.0 { 2f64.max(0.5 * ppf) } else { 1.5 };
                hit = rix.at(mx, my, pad).or_else(|| if rix.at(s.x1, s.y1, pad).is_some() { rix.at(s.x2, s.y2, pad) } else { None });
                if hit.is_none() {
                    miss += 1;
                    if !left.is_empty() {
                        if let Some(q) = left_at(mx, my) {
                            off = Some(q);
                            off_n += 1;
                        }
                    }
                }
            }
            if let Some(h) = hit {
                let id = format!("duct.{}", h.sys);
                let cls = if class_index(&id) != 0 { id.as_str() } else { "duct" };
                set_path!(pi, cls, "engine");
            } else if let Some(o) = off.filter(|_| off_n as f64 >= miss as f64 / 2.0) {
                set_path!(pi, if o.kind == "pipe" { "pipe" } else if o.kind == "unit" { "equip.unit" } else { "tag" }, "engine");
            } else if miss > 0 {
                set_path!(pi, "duct.unread", "engine");
            }
        }
        for q in left.iter().filter(|q| q.kind == "tag") {
            let n = [-q.dir[1] * q.half, q.dir[0] * q.half];
            let xs = [q.a[0] + n[0], q.a[0] - n[0], q.b[0] + n[0], q.b[0] - n[0]];
            let ys = [q.a[1] + n[1], q.a[1] - n[1], q.b[1] + n[1], q.b[1] - n[1]];
            let bx = [xs.iter().cloned().fold(f64::INFINITY, f64::min), ys.iter().cloned().fold(f64::INFINITY, f64::min), xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max), ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max)];
            for wi in words_in(&word_cls, bx, 0.5) {
                if !w_[wi].t.is_empty() && q.text.contains(&w_[wi].t.to_uppercase()) {
                    set_word!(wi, "tag", "engine");
                }
            }
        }
        for dv in &plan.devices {
            let b = [dv.x0, dv.y0, dv.x1, dv.y1];
            for si in index.query(b[0] - 1.0, b[1] - 1.0, b[2] + 1.0, b[3] + 1.0) {
                if seg_in_box(&s_[si], b, 1.2) {
                    set_path!(seg_path(si), "device", "engine");
                }
            }
            for pi in 0..p_.len() {
                if path_cls[pi] == 0 && p_[pi].nc > 0 && in_box(path_box[pi][0], path_box[pi][1], b, 1.2) && in_box(path_box[pi][2], path_box[pi][3], b, 1.2) {
                    set_path!(pi, "device", "engine");
                }
            }
        }
        let mark_leader = |path_cls: &mut Vec<u8>, tier: &mut [usize; 4], from: Pt, to: Pt, pad: f64, cls: &str| {
            let b = [from[0].min(to[0]) - pad, from[1].min(to[1]) - pad, from[0].max(to[0]) + pad, from[1].max(to[1]) + pad];
            let l = (to[0] - from[0]).jhypot(to[1] - from[1]);
            if l < 1.0 {
                return;
            }
            for si in index.query(b[0], b[1], b[2], b[3]) {
                let pi = seg_path(si);
                let Some(p) = p_.get(pi) else { continue };
                if path_cls[pi] != 0 || grey(p) || p.w > 0.5 || p.paint == "f" {
                    continue;
                }
                let s = &s_[si];
                if !seg_in_box(s, b, 0.5) {
                    continue;
                }
                let d = |x: f64, y: f64| ((to[0] - from[0]) * (from[1] - y) - (from[0] - x) * (to[1] - from[1])).abs() / l;
                if d(s.x1, s.y1) < 2.5 && d(s.x2, s.y2) < 2.5 {
                    path_cls[pi] = class_index(cls);
                    tier[1] += 1;
                }
            }
        };
        for t in &plan.tags {
            let b = [t.cx - t.r - 1.0, t.cy - t.r - 1.0, t.cx + t.r + 1.0, t.cy + t.r + 1.0];
            for si in index.query(b[0], b[1], b[2], b[3]) {
                if seg_in_box(&s_[si], b, 0.8) {
                    set_path!(seg_path(si), "tag.device", "engine");
                }
            }
            for w in [t.word, t.cfm_word, t.typ_word].into_iter().flatten() {
                match w {
                    TextRef::Word(wi) => set_word!(wi, "tag.device", "engine"),
                    // (a line: the JS engine finds no word by the line object and classes nothing)
                    TextRef::Line(_) => {}
                }
            }
            if let Some(ld) = t.leader {
                mark_leader(&mut path_cls, &mut tier, [t.cx, t.cy], ld, t.r + 1.0, "tag.device");
            }
        }
        for l in &plan.labels {
            for wi in words_in(&word_cls, l.bx, 0.5) {
                set_word!(wi, "tag.size", "engine");
            }
            if let Some(at) = l.at {
                mark_leader(&mut path_cls, &mut tier, [(l.bx[0] + l.bx[2]) / 2.0, (l.bx[1] + l.bx[3]) / 2.0], at, (l.bx[2] - l.bx[0]).max(l.bx[3] - l.bx[1]) / 2.0 + 1.0, "tag.size");
            }
        }
        for r in &plan.rooms {
            for wi in words_in(&word_cls, r.tag_box, 0.5) {
                set_word!(wi, "tag.room", "engine");
            }
            if r.leader {
                mark_leader(&mut path_cls, &mut tier, r.tag, [r.x, r.y], 3.0, "tag.room");
            }
        }
        for v in &plan.vavs {
            if let Some(lb) = v.label {
                for wi in words_in(&word_cls, lb, 0.5) {
                    set_word!(wi, "tag.equip", "engine");
                }
            }
            if let Some(bx) = v.bx.as_ref().filter(|b| b.at.as_deref() == Some("controls")) {
                let reach = 2.6 * ppf;
                let b = [bx.x - reach, bx.y - reach, bx.x + reach, bx.y + reach];
                for si in index.query(b[0], b[1], b[2], b[3]) {
                    let pi = seg_path(si);
                    let Some(p) = p_.get(pi) else { continue };
                    if path_cls[pi] != 0 || grey(p) || p.w > 0.5 || !seg_in_box(&s_[si], b, 0.0) {
                        continue;
                    }
                    if seg_len(&s_[si]) <= reach {
                        set_path!(pi, "equip.vav", "engine");
                    }
                }
            }
        }
        for kn in &plan.keyed {
            let b = [kn.at[0] - kn.r - 1.0, kn.at[1] - kn.r - 1.0, kn.at[0] + kn.r + 1.0, kn.at[1] + kn.r + 1.0];
            for si in index.query(b[0], b[1], b[2], b[3]) {
                if seg_in_box(&s_[si], b, 0.8) {
                    set_path!(seg_path(si), "tag.keynote", "engine");
                }
            }
            for wi in words_in(&word_cls, b, 0.0) {
                set_word!(wi, "tag.keynote", "engine");
            }
            for tip in &kn.tips {
                mark_leader(&mut path_cls, &mut tier, kn.at, *tip, kn.r + 1.0, "tag.keynote");
            }
        }
        for m in &plan.marks {
            let b = [m.at[0] - 4.0, m.at[1] - 4.0, m.at[0] + 4.0, m.at[1] + 4.0];
            for si in index.query(b[0], b[1], b[2], b[3]) {
                let pi = seg_path(si);
                let Some(p) = p_.get(pi) else { continue };
                if path_cls[pi] == 0 && !is_duct_pen(p) && seg_in_box(&s_[si], b, 1.0) {
                    set_path!(pi, "tag.mark", "engine");
                }
            }
        }
        for e in &plan.equipment {
            for wi in words_in(&word_cls, [e.x - 1.0, e.y - 1.0, e.x + 1.0, e.y + 1.0], 0.0) {
                set_word!(wi, "tag.equip", "engine");
            }
        }
        for e in &plan.equipment {
            let reach = 4.0 * ppf;
            for si in index.query(e.x - reach, e.y - reach, e.x + reach, e.y + reach) {
                let pi = seg_path(si);
                if path_cls.get(pi) == Some(&class_index("duct.unread")) && seg_len(&s_[si]) < 8.0 * ppf {
                    path_cls[pi] = class_index("equip.unit");
                }
            }
        }
    }
    for &b in tables {
        for si in index.query(b[0] - 1.0, b[1] - 1.0, b[2] + 1.0, b[3] + 1.0) {
            if seg_in_box(&s_[si], b, 1.0) {
                set_path!(seg_path(si), "sheet.table", "engine");
            }
        }
        for wi in 0..w_.len() {
            if word_cls[wi] == 0 && in_box(w_[wi].cx, w_[wi].cy, b, 0.0) {
                set_word!(wi, "text.table", "engine");
            }
        }
    }
    if let Some(tb) = title_block {
        for pi in 0..p_.len() {
            if path_cls[pi] == 0 && in_box(path_box[pi][0], path_box[pi][1], tb, 0.0) && in_box(path_box[pi][2], path_box[pi][3], tb, 0.0) {
                set_path!(pi, "sheet.titleblock", "engine");
            }
        }
        for wi in 0..w_.len() {
            if word_cls[wi] == 0 && in_box(w_[wi].cx, w_[wi].cy, tb, 0.0) {
                set_word!(wi, "sheet.titleblock", "engine");
            }
        }
    }
    // tier 3: pictures, fills
    for c in image_cls.iter_mut() {
        *c = class_index("image");
    }
    for pi in 0..p_.len() {
        let p = &p_[pi];
        if path_cls[pi] != 0 || p.paint != "f" {
            continue;
        }
        if white(p) {
            set_path!(pi, "hatch.mask", "style");
        } else if grey(p) {
            set_path!(pi, "arch.fixture", "style");
        } else {
            let b = path_box[pi];
            set_path!(pi, if (b[2] - b[0]).max(b[3] - b[1]) < 6.0 { "tag.leader" } else { "hatch.fill" }, "style");
        }
    }
    // grids
    {
        let regions: Vec<Rect> = if !plans.is_empty() { plans.iter().map(|p| p.region).collect() } else { views.iter().map(|v| v.region()).collect() };
        let mut bubbles: Vec<(f64, f64, f64)> = vec![];
        for pi in 0..p_.len() {
            let p = &p_[pi];
            if path_cls[pi] != 0 || p.nc < 2 || p.paint == "f" {
                continue;
            }
            let bb = path_box[pi];
            let (w, h) = (bb[2] - bb[0], bb[3] - bb[1]);
            if !(6.0..=44.0).contains(&w) || (w - h).abs() > 2.0 {
                continue;
            }
            let (cx, cy) = ((bb[0] + bb[2]) / 2.0, (bb[1] + bb[3]) / 2.0);
            let Some(wi) = (0..w_.len()).find(|&k| word_cls[k] == 0 && GRID_TEXT.is_match(&w_[k].t) && (w_[k].cx - cx).abs() < w * 0.3 && (w_[k].cy - cy).abs() < h * 0.3 && w_[k].size < h) else { continue };
            set_path!(pi, "grid.bubble", "style");
            set_word!(wi, "grid.bubble", "style");
            for pj in 0..p_.len() {
                if path_cls[pj] == 0 && in_box(path_box[pj][0], path_box[pj][1], bb, 0.0) && in_box(path_box[pj][2], path_box[pj][3], bb, 0.0) {
                    set_path!(pj, "grid.bubble", "style");
                }
            }
            bubbles.push((cx, cy, w / 2.0));
        }
        if !bubbles.is_empty() {
            struct Cand {
                pi: usize,
                h: bool,
                pos: f64,
                a: f64,
                b: f64,
            }
            let mut cand = vec![];
            for (si, s) in s_.iter().enumerate() {
                let pi = s.p;
                let Some(p) = p_.get(pi) else { continue };
                if path_cls[pi] != 0 || p.paint == "f" || p.w > 1.0 {
                    continue;
                }
                let (dx, dy) = ((s.x2 - s.x1).abs(), (s.y2 - s.y1).abs());
                if dx > 0.2 && dy > 0.2 {
                    continue;
                }
                let h = dx >= dy;
                let _ = si;
                cand.push(Cand { pi, h, pos: if h { (s.y1 + s.y2) / 2.0 } else { (s.x1 + s.x2) / 2.0 }, a: if h { s.x1.min(s.x2) } else { s.y1.min(s.y2) }, b: if h { s.x1.max(s.x2) } else { s.y1.max(s.y2) } });
            }
            for horiz in [true, false] {
                let mut rows: Vec<&Cand> = cand.iter().filter(|c| c.h == horiz).collect();
                rows.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.a.total_cmp(&b.a)));
                let mut i = 0;
                while i < rows.len() {
                    let mut j = i;
                    while j + 1 < rows.len() && rows[j + 1].pos - rows[i].pos < 0.4 {
                        j += 1;
                    }
                    let line = &rows[i..=j];
                    i = j + 1;
                    if line.len() < 3 {
                        continue;
                    }
                    let a = line.iter().map(|c| c.a).fold(f64::INFINITY, f64::min);
                    let b = line.iter().map(|c| c.b).fold(f64::NEG_INFINITY, f64::max);
                    let span = b - a;
                    let pos = line[0].pos;
                    let from_bubble = bubbles.iter().any(|q| ((if horiz { q.1 } else { q.0 }) - pos).abs() < 3.0 && [a, b].iter().any(|e| ((if horiz { q.0 } else { q.1 }) - e).abs() < q.2 + 30.0));
                    if !from_bubble {
                        continue;
                    }
                    let reg = regions.iter().find(|r| if horiz { r[1] <= pos && pos <= r[3] } else { r[0] <= pos && pos <= r[2] });
                    let ext = reg.map(|r| if horiz { r[2] - r[0] } else { r[3] - r[1] }).unwrap_or(pw.max(ph));
                    if span < 0.25 * ext {
                        continue;
                    }
                    for c in line {
                        set_path!(c.pi, "grid.line", "style");
                    }
                }
            }
        }
    }
    // dimensions
    for wi in 0..w_.len() {
        if word_cls[wi] == 0 && DIM_TEXT.is_match(&w_[wi].t) {
            set_word!(wi, "text.dim", "style");
        }
    }
    for wi in 0..w_.len() {
        if word_cls[wi] != class_index("text.dim") {
            continue;
        }
        let w = &w_[wi];
        let reach = 1.2 * w.size;
        let b = [w.x0 - 4.0 * w.size, w.y0 - reach, w.x1 + 4.0 * w.size, w.y1 + reach];
        for si in index.query(b[0], b[1], b[2], b[3]) {
            let pi = seg_path(si);
            let Some(p) = p_.get(pi) else { continue };
            if path_cls[pi] != 0 || grey(p) || p.paint == "f" || p.w > 0.6 {
                continue;
            }
            let s = &s_[si];
            let ang = (s.y2 - s.y1).atan2(s.x2 - s.x1);
            let along = (ang - w.ang * PI / 180.0).sin().abs() < 0.1;
            if !along || !seg_in_box(s, b, 2.0) {
                continue;
            }
            set_path!(pi, "dim", "style");
            for (ex, ey) in [(s.x1, s.y1), (s.x2, s.y2)] {
                for sj in index.query(ex - 1.0, ey - 1.0, ex + 1.0, ey + 1.0) {
                    let pj = seg_path(sj);
                    let Some(q) = p_.get(pj) else { continue };
                    if path_cls[pj] != 0 || grey(q) || q.w > 0.6 || seg_len(&s_[sj]) > 14.0 {
                        continue;
                    }
                    set_path!(pj, "dim", "style");
                }
            }
        }
    }
    // the screened grey architecture
    {
        let grey_paths: Vec<usize> = (0..p_.len()).filter(|&pi| path_cls[pi] == 0 && grey(&p_[pi]) && p_[pi].paint != "f").collect();
        if !grey_paths.is_empty() {
            for &pi in &grey_paths {
                let p = &p_[pi];
                if p.nc == 0 || path_cls[pi] != 0 {
                    continue;
                }
                let bb = path_box[pi];
                let (w, h) = (bb[2] - bb[0], bb[3] - bb[1]);
                if w.max(h) < 4.0 || w.max(h) > 60.0 {
                    continue;
                }
                set_path!(pi, "arch.door", "style");
                let q = pg.curves[p.c0].q;
                let qe = pg.curves[p.c0 + p.nc - 1].q;
                for (ex, ey) in [(q[0], q[1]), (qe[6], qe[7])] {
                    for sj in index.query(ex - 1.0, ey - 1.0, ex + 1.0, ey + 1.0) {
                        let pj = seg_path(sj);
                        if path_cls.get(pj).is_none_or(|c| *c != 0) || !grey(&p_[pj]) || seg_len(&s_[sj]) > 1.3 * w.max(h) {
                            continue;
                        }
                        set_path!(pj, "arch.door", "style");
                    }
                }
            }
            let mut wall_segs = vec![];
            for &pi in &grey_paths {
                if path_cls[pi] != 0 {
                    continue;
                }
                let p = &p_[pi];
                for k in p.s..(p.s + p.n).min(s_.len()) {
                    if seg_len(&s_[k]) >= 6.0 {
                        wall_segs.push(k);
                    }
                }
            }
            let mut wall_set: HashSet<usize> = HashSet::new();
            let mut wall_order: Vec<usize> = vec![];
            for &si in &wall_segs {
                let s = &s_[si];
                let l = seg_len(s);
                let (ux, uy) = ((s.x2 - s.x1) / l, (s.y2 - s.y1) / l);
                let (nx, ny) = (-uy, ux);
                let b = [s.x1.min(s.x2) - 14.0, s.y1.min(s.y2) - 14.0, s.x1.max(s.x2) + 14.0, s.y1.max(s.y2) + 14.0];
                for sj in index.query(b[0], b[1], b[2], b[3]) {
                    if sj == si {
                        continue;
                    }
                    let pj = seg_path(sj);
                    let Some(pp) = p_.get(pj) else { continue };
                    if !grey(pp) || pp.paint == "f" {
                        continue;
                    }
                    let t = &s_[sj];
                    let lj = seg_len(t);
                    if lj < 6.0 {
                        continue;
                    }
                    let (vx, vy) = ((t.x2 - t.x1) / lj, (t.y2 - t.y1) / lj);
                    if (ux * vx + uy * vy).abs() < 0.995 {
                        continue;
                    }
                    let off = ((t.x1 - s.x1) * nx + (t.y1 - s.y1) * ny).abs();
                    if !(1.5..=14.0).contains(&off) {
                        continue;
                    }
                    let (b0, b1) = ((t.x1 - s.x1) * ux + (t.y1 - s.y1) * uy, (t.x2 - s.x1) * ux + (t.y2 - s.y1) * uy);
                    if l.min(b0.max(b1)) - 0f64.max(b0.min(b1)) < 4.0 {
                        continue;
                    }
                    for x in [si, sj] {
                        if wall_set.insert(x) {
                            wall_order.push(x);
                        }
                    }
                }
            }
            for &si in &wall_order {
                set_path!(seg_path(si), "arch.wall", "style");
            }
            for &pi in &grey_paths {
                if path_cls[pi] != 0 {
                    continue;
                }
                let p = &p_[pi];
                let mut across = 0;
                for k in p.s..(p.s + p.n).min(s_.len()) {
                    let s = &s_[k];
                    let l = seg_len(s);
                    if !(2.0..=14.0).contains(&l) {
                        continue;
                    }
                    let on_wall = |x: f64, y: f64| index.query(x - 0.8, y - 0.8, x + 0.8, y + 0.8).iter().any(|sj| wall_set.contains(sj));
                    if on_wall(s.x1, s.y1) && on_wall(s.x2, s.y2) {
                        across += 1;
                    }
                }
                if across > 0 && across as f64 >= 1f64.max(p.n as f64 / 2.0) {
                    set_path!(pi, "arch.window", "style");
                }
            }
            for &pi in &grey_paths {
                if path_cls[pi] != 0 {
                    continue;
                }
                let p = &p_[pi];
                let bb = path_box[pi];
                if (p.closed || p.n >= 3 || p.nc > 0) && (bb[2] - bb[0]).max(bb[3] - bb[1]) <= 60.0 {
                    set_path!(pi, "arch.fixture", "style");
                }
            }
        }
    }
    // shapes: the pieces that touch end to end put back into shapes, each classed whole
    {
        let rest: Vec<usize> = (0..p_.len()).filter(|&pi| path_cls[pi] == 0 && (p_[pi].n > 0 || p_[pi].nc > 0)).collect();
        if !rest.is_empty() {
            let pen = |p: &Path| if grey(p) { 'g' } else if p.w >= 1.6 { 'h' } else { 'k' };
            let mut parent: HashMap<usize, usize> = rest.iter().map(|&pi| (pi, pi)).collect();
            fn find(parent: &mut HashMap<usize, usize>, mut a: usize) -> usize {
                while parent[&a] != a {
                    let g = parent[&parent[&a]];
                    parent.insert(a, g);
                    a = g;
                }
                a
            }
            let ends = |pi: usize| -> Vec<Pt> {
                let p = &p_[pi];
                let mut out = vec![];
                for s in &s_[p.s..(p.s + p.n).min(s_.len())] {
                    out.push([s.x1, s.y1]);
                    out.push([s.x2, s.y2]);
                }
                for c in &pg.curves[p.c0..(p.c0 + p.nc).min(pg.curves.len())] {
                    out.push([c.q[0], c.q[1]]);
                    out.push([c.q[6], c.q[7]]);
                }
                out
            };
            let cell = 2.0;
            let mut grid: HashMap<(i64, i64), Vec<(usize, f64, f64)>> = HashMap::new();
            for &pi in &rest {
                for [x, y] in ends(pi) {
                    grid.entry(((x / cell).floor() as i64, (y / cell).floor() as i64)).or_default().push((pi, x, y));
                }
            }
            for &pi in &rest {
                let f = pen(&p_[pi]);
                for [x, y] in ends(pi) {
                    for gx in -1..=1 {
                        for gy in -1..=1 {
                            for &(pj, x2, y2) in grid.get(&((x / cell).floor() as i64 + gx, (y / cell).floor() as i64 + gy)).into_iter().flatten() {
                                if pj == pi || pen(&p_[pj]) != f {
                                    continue;
                                }
                                if (x - x2).abs() <= 0.35 && (y - y2).abs() <= 0.35 {
                                    let (a, b) = (find(&mut parent, pi), find(&mut parent, pj));
                                    if a != b {
                                        parent.insert(a, b);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let mut comp_keys: Vec<usize> = vec![];
            let mut comps: HashMap<usize, Vec<usize>> = HashMap::new();
            for &pi in &rest {
                let r = find(&mut parent, pi);
                comps.entry(r).or_insert_with(|| {
                    comp_keys.push(r);
                    vec![]
                });
                comps.get_mut(&r).unwrap().push(pi);
            }
            let mut dashed: Vec<usize> = vec![];
            for horiz in [true, false] {
                struct Row {
                    pi: usize,
                    pen: char,
                    pos: f64,
                    a: f64,
                    b: f64,
                }
                let mut rows = vec![];
                for k in &comp_keys {
                    let list = &comps[k];
                    if list.len() != 1 {
                        continue;
                    }
                    let pi = list[0];
                    let p = &p_[pi];
                    if p.n != 1 {
                        continue;
                    }
                    let s = &s_[p.s];
                    let (dx, dy) = ((s.x2 - s.x1).abs(), (s.y2 - s.y1).abs());
                    if (if horiz { dy } else { dx }) > 0.2 || dx.max(dy) > 12.0 {
                        continue;
                    }
                    rows.push(Row { pi, pen: pen(p), pos: if horiz { (s.y1 + s.y2) / 2.0 } else { (s.x1 + s.x2) / 2.0 }, a: if horiz { s.x1.min(s.x2) } else { s.y1.min(s.y2) }, b: if horiz { s.x1.max(s.x2) } else { s.y1.max(s.y2) } });
                }
                rows.sort_by(|u, v| u.pen.cmp(&v.pen).then(u.pos.total_cmp(&v.pos)).then(u.a.total_cmp(&v.a)));
                let mut i = 0;
                while i < rows.len() {
                    let mut j = i;
                    while j + 1 < rows.len() && rows[j + 1].pen == rows[i].pen && rows[j + 1].pos - rows[i].pos < 0.3 {
                        j += 1;
                    }
                    let mut k = i;
                    while k <= j {
                        let mut m = k;
                        while m < j && rows[m + 1].a - rows[m].b < 8.0 && rows[m + 1].a - rows[m].b > -0.5 {
                            m += 1;
                        }
                        if m - k + 1 >= 4 {
                            for row in &rows[k..=m] {
                                if !dashed.contains(&row.pi) {
                                    dashed.push(row.pi);
                                }
                            }
                        }
                        k = m + 1;
                    }
                    i = j + 1;
                }
            }
            for &pi in &dashed {
                set_path!(pi, if grey(&p_[pi]) { "arch.hidden" } else { "hidden" }, "style");
            }
            for k in &comp_keys {
                let live: Vec<usize> = comps[k].iter().copied().filter(|&pi| path_cls[pi] == 0).collect();
                if live.is_empty() {
                    continue;
                }
                let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
                for &pi in &live {
                    let b = path_box[pi];
                    x0 = x0.min(b[0]);
                    y0 = y0.min(b[1]);
                    x1 = x1.max(b[2]);
                    y1 = y1.max(b[3]);
                }
                let span = (x1 - x0).max(y1 - y0);
                let p = &p_[live[0]];
                let cls = if grey(p) {
                    if span <= 60.0 && live.len() >= 2 {
                        "arch.fixture"
                    } else if span > 60.0 && live.len() <= 2 {
                        "arch.wall"
                    } else {
                        "arch.other"
                    }
                } else if p.w >= 1.6 {
                    "heavy"
                } else if span <= 24.0 && live.len() >= 3 {
                    "symbol"
                } else {
                    "pipe"
                };
                for pi in live {
                    set_path!(pi, cls, "style");
                }
            }
        }
    }
    // hatch patterns
    {
        let mut keys: Vec<(i64, i64, i64)> = vec![];
        let mut by_ang: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
        for pi in 0..p_.len() {
            let p = &p_[pi];
            if path_cls[pi] != class_index("pipe") || p.n != 1 {
                continue;
            }
            let s = &s_[p.s];
            let l = seg_len(s);
            if !(1.0..=40.0).contains(&l) {
                continue;
            }
            let mut ang = (((s.y2 - s.y1).atan2(s.x2 - s.x1) * 180.0 / PI + 180.0) % 180.0 + 0.5).floor() as i64;
            if ang == 180 {
                ang = 0;
            }
            if ang % 45 != 0 {
                continue;
            }
            let key = (ang, ((s.x1 + s.x2) / 2.0 / 60.0).floor() as i64, ((s.y1 + s.y2) / 2.0 / 60.0).floor() as i64);
            by_ang.entry(key).or_insert_with(|| {
                keys.push(key);
                vec![]
            });
            by_ang.get_mut(&key).unwrap().push(pi);
        }
        for k in keys {
            if by_ang[&k].len() >= 12 {
                for &pi in &by_ang[&k] {
                    path_cls[pi] = class_index("hatch.pattern");
                }
            }
        }
    }
    for wi in 0..w_.len() {
        if word_cls[wi] == 0 {
            set_word!(wi, "text.note", "style");
        }
    }
    for wi in 0..w_.len() {
        for &gi in &w_[wi].gi {
            if glyph_cls.get(gi).is_some_and(|c| *c == 0) {
                glyph_cls[gi] = word_cls[wi];
            }
        }
    }
    for c in glyph_cls.iter_mut() {
        if *c == 0 {
            *c = class_index("text.note");
        }
    }
    // the tree with counts
    let mut counts = vec![0usize; LAYERS.len()];
    for &c in path_cls.iter().chain(word_cls.iter()).chain(image_cls.iter()) {
        counts[c as usize] += 1;
    }
    let ids = layer_ids();
    let mut classes: Vec<(String, Option<&str>, usize)> = ids.iter().enumerate().map(|(ci, id)| (id.to_string(), LAYERS[ci].2, counts[ci])).collect();
    for i in 0..classes.len() {
        if let Some(par) = classes[i].1 {
            let n = classes[i].2;
            if let Some(p) = classes.iter_mut().find(|c| c.0 == par) {
                p.2 += n;
            }
        }
    }
    tier[3] = counts[0];
    let classes = classes.into_iter().filter(|c| c.2 > 0 || c.1.is_none()).map(|c| (c.0, c.2)).collect();
    Classified { paths: path_cls, words: word_cls, glyphs: glyph_cls, images: image_cls, tier, classes, title_block }
}

/// A run's points put on the plan's square where they are within a degree and a half of it (exports.js squareTurns).
pub fn square_turns(pts: &[Pt], tol_deg: f64, max_move: f64) -> Vec<Pt> {
    let p = pts;
    if p.len() < 2 || p.windows(2).any(|w| (w[1][0] - w[0][0]).jhypot(w[1][1] - w[0][1]) < 1e-6) {
        return pts.to_vec();
    }
    let tol = tol_deg.to_radians();
    let q = PI / 4.0;
    let wrap = |mut a: f64| {
        while a <= -PI {
            a += 2.0 * PI;
        }
        while a > PI {
            a -= 2.0 * PI;
        }
        a
    };
    let n = p.len() - 1;
    let (mut ang, mut mid, mut fixed) = (vec![], vec![], vec![]);
    for i in 0..n {
        let mut a = (p[i + 1][1] - p[i][1]).atan2(p[i + 1][0] - p[i][0]);
        let k = (a / q + 0.5).floor();
        let f = (a - k * q).abs() < tol;
        if f {
            a = k * q;
        }
        fixed.push(f);
        ang.push(a);
        mid.push([(p[i][0] + p[i + 1][0]) / 2.0, (p[i][1] + p[i + 1][1]) / 2.0]);
    }
    let mut straight = vec![false; n];
    for i in 1..n {
        let t = wrap(ang[i] - ang[i - 1]);
        let std = [0.0, q, 2.0 * q, 3.0 * q].into_iter().find(|s| (t.abs() - s).abs() < tol);
        straight[i] = std == Some(0.0);
        let Some(std) = std else { continue };
        if fixed[i] {
            continue;
        }
        let sg = if t > 0.0 { 1.0 } else if t < 0.0 { -1.0 } else { 1.0 };
        ang[i] = ang[i - 1] + sg * std;
    }
    let dir: Vec<Pt> = ang.iter().map(|a| [a.cos(), a.sin()]).collect();
    let on_line = |pp: Pt, i: usize, mid: &[Pt]| {
        let (d, m) = (dir[i], mid[i]);
        let s = (pp[0] - m[0]) * d[0] + (pp[1] - m[1]) * d[1];
        [m[0] + s * d[0], m[1] + s * d[1]]
    };
    for i in 1..n {
        if straight[i] && wrap(ang[i] - ang[i - 1]).abs() < 1e-9 {
            mid[i] = on_line(mid[i], i - 1, &mid);
        }
    }
    let mut out = vec![on_line(p[0], 0, &mid)];
    for i in 1..n {
        let (a, b) = (dir[i - 1], dir[i]);
        let cr = a[0] * b[1] - a[1] * b[0];
        if cr.abs() < 1e-9 {
            out.push(on_line(p[i], i, &mid));
            continue;
        }
        let w = [mid[i][0] - mid[i - 1][0], mid[i][1] - mid[i - 1][1]];
        let s = (w[0] * b[1] - w[1] * b[0]) / cr;
        out.push([mid[i - 1][0] + s * a[0], mid[i - 1][1] + s * a[1]]);
    }
    out.push(on_line(p[n], n - 1, &mid));
    if out.iter().zip(p).any(|(o, q)| (o[0] - q[0]).jhypot(o[1] - q[1]) > max_move) {
        return pts.to_vec();
    }
    out
}

/// A settled plan's runs as the layers read them (the design takeoff's runs back in sheet points): fragments and runs
/// labelled existing left out, turns squared, points rounded to hundredths of a foot as the takeoff writes them.
pub fn layer_runs(plan: &PlanView, settled: &almosttakeoff_systems::Settled) -> Vec<LayerRun> {
    let ppf = plan.pt_per_ft.unwrap_or(9.0);
    let (ox, oy) = (plan.region[0].floor(), plan.region[1].floor());
    let r2 = |v: f64| (v * 100.0 + 0.5).floor() / 100.0;
    let mut out = vec![];
    for r in &settled.runs {
        let lab: Vec<&almosttakeoff_ducts::Stretch> = plan.runs[r.i].stretches.iter().filter_map(|&i| plan.stretches.get(i)).filter(|s| s.label.is_some()).collect();
        let existing = !lab.is_empty() && lab.iter().all(|s| s.existing);
        if r.fragment || existing || r.pts.len() < 2 || r.len_ft < 0.5 {
            continue;
        }
        let pts: Vec<Pt> = square_turns(&r.pts, 1.5, ppf / 4.0).iter().map(|p| [r2((p[0] - ox) / ppf), r2((p[1] - oy) / ppf)]).collect();
        let w_of = |z: &almosttakeoff_model::Size| if z.shape == "round" { z.w } else if z.shape == "oval" { z.w.max(z.d) } else { z.w.max(z.d) };
        let widest = r.sizes.iter().map(w_of).fold(8f64, f64::max);
        let halves: Vec<f64> = (0..pts.len() - 1).map(|i| { let w = r.sizes.get(i.min(r.sizes.len().saturating_sub(1))).map(w_of).filter(|w| *w != 0.0).unwrap_or(widest); (w / 12.0) * ppf / 2.0 }).collect();
        out.push(LayerRun { sys: r.sys.clone().unwrap_or_default(), id: r.id.clone(), half: halves.iter().cloned().fold(f64::NEG_INFINITY, f64::max), halves, pts: pts.iter().map(|p| [ox + p[0] * ppf, oy + p[1] * ppf]).collect() });
    }
    out
}

/// A view's runs as layers.js classifyPage takes them: its design takeoff's runs (designTakeoff, what is handed on -
/// systems a riser's label, a louver or a fan gave included) back in sheet points, each piece's half width its size's
/// (the run's widest, 8" at least, where a piece has none).
pub fn layer_runs_of_design(plan: &PlanView, design: &serde_json::Value) -> Vec<LayerRun> {
    let ppf = plan.pt_per_ft.filter(|p| *p != 0.0).unwrap_or(9.0);
    let (ox, oy) = (plan.region[0].floor(), plan.region[1].floor());
    let w_of = |z: &serde_json::Value| -> f64 {
        match z.as_array() {
            Some(a) if a.len() == 1 => a[0].as_f64().unwrap_or(0.0),
            Some(a) if !a.is_empty() => {
                let w = a[0].as_f64().unwrap_or(0.0);
                let d = a.get(1).and_then(|v| v.as_f64()).filter(|d| *d != 0.0).unwrap_or(w);
                w.max(d)
            }
            _ => 0.0,
        }
    };
    let mut out = vec![];
    for r in design["runs"].as_array().into_iter().flatten() {
        let sizes: Vec<serde_json::Value> = r["sizes"].as_array().cloned().unwrap_or_default();
        let pts: Vec<Pt> = r["pts"].as_array().into_iter().flatten().map(|p| [p[0].as_f64().unwrap_or(0.0), p[1].as_f64().unwrap_or(0.0)]).collect();
        let widest = sizes.iter().map(w_of).fold(8f64, f64::max);
        let halves: Vec<f64> = (0..pts.len().saturating_sub(1))
            .map(|i| {
                let w = if sizes.is_empty() { 0.0 } else { w_of(&sizes[i.min(sizes.len() - 1)]) };
                ((if w != 0.0 { w } else { widest }) / 12.0) * ppf / 2.0
            })
            .collect();
        out.push(LayerRun {
            sys: r["sys"].as_str().unwrap_or("").to_string(),
            id: r["id"].as_str().unwrap_or("").to_string(),
            half: halves.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
            halves,
            pts: pts.iter().map(|p| [ox + p[0] * ppf, oy + p[1] * ppf]).collect(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layers_name_says_what_it_holds() {
        assert_eq!(class_of_layer_name("A-WALL"), Some("arch.wall"));
        assert_eq!(class_of_layer_name("M-HVAC-DUCT"), Some("duct"));
        assert_eq!(class_of_layer_name("S-GRID"), Some("grid"));
        assert_eq!(class_of_layer_name("P-PIPE"), Some("pipe"));
        assert_eq!(class_of_layer_name(""), None);
        assert_eq!(class_of_layer_name("XYZ"), None);
    }

    #[test]
    fn turns_a_hair_off_square_are_squared_and_far_off_ones_kept() {
        let p = square_turns(&[[0.0, 0.0], [10.0, 0.1], [10.1, 10.0]], 1.5, f64::INFINITY);
        assert!((p[1][1] - p[0][1]).abs() < 1e-9 && (p[2][0] - p[1][0]).abs() < 1e-9, "{p:?}");
        let q = square_turns(&[[0.0, 0.0], [10.0, 3.0]], 1.5, f64::INFINITY);
        assert_eq!(q[1], [10.0, 3.0], "17 degrees off is left as drawn");
    }
}
