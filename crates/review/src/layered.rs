//! A plan sheet sorted into its layers for the review screen (the classic's app.js layersFor, #applyLayerMarks,
//! #layerFp, #hitBox and layerdraw.js hitLayers): every line and word of the sheet given its class (the layers crate's
//! classify_page against what the reading read on it), the reviewer's marks laid over the engine's classes (a line or
//! word put in another layer, kept in the review's `layers.marks`), the counts a class at a time, and what is drawn at
//! a point of the sheet. The layers' state - Show as layers, Color by layer, the hidden layers, the marks - is the
//! review's (`layers`, as the classic keeps it), no step of Undo.

use crate::review::Review;
use almosttakeoff_layers::{classify_page, layer_ids, layer_runs_of_design, layer_shown, LAYERS};
use almosttakeoff_model::{js_hypot, Page, Rect};
use almosttakeoff_pipeline::SetResult;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

/// A line or word the reviewer put in another layer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LayerMark {
    /// 'p' a line (a path), 'w' a word.
    pub k: String,
    /// Its index on the page.
    pub i: usize,
    /// The class it is put in.
    pub c: String,
    /// The class the reading gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
    /// What it is apart from its index (a word's text and place, a line's box): a page read anew with its lines in
    /// another order does not put the mark on the wrong one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fp: String,
    #[serde(default)]
    pub t: String,
}

/// The layers' state the review keeps (`layers`): Show as layers, Color by layer, the hidden classes, the marks by page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LayersState {
    pub on: bool,
    pub colour: bool,
    pub hidden: Vec<String>,
    pub marks: BTreeMap<String, Vec<LayerMark>>,
}

impl LayersState {
    /// The review's layers, made safe as the classic's cleanReview makes them (none kept: all off, nothing hidden).
    pub fn of(review: &Review) -> LayersState {
        review.extra.get("layers").map(LayersState::clean).unwrap_or_default()
    }

    /// Kept layers made safe: marks on pages named by their number, of a line or a word with an index and a class
    /// (at most the last 2,000 a page; words cut to 40 characters), at most 100 hidden classes.
    pub fn clean(v: &Value) -> LayersState {
        let Some(o) = v.as_object() else { return LayersState::default() };
        let mut marks = BTreeMap::new();
        if let Some(m) = o.get("marks").and_then(Value::as_object) {
            for (pg, list) in m {
                if pg.is_empty() || !pg.bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                let Some(list) = list.as_array() else { continue };
                let ok: Vec<LayerMark> = list
                    .iter()
                    .filter_map(|x| {
                        let k = x["k"].as_str().filter(|k| *k == "p" || *k == "w")?;
                        let i = x["i"].as_u64().filter(|_| x["i"].is_u64())?;
                        let c = x["c"].as_str()?;
                        Some(LayerMark {
                            k: k.into(),
                            i: i as usize,
                            c: c.chars().take(40).collect(),
                            was: x["was"].as_str().map(|w| w.chars().take(40).collect()),
                            fp: x["fp"].as_str().map(|f| f.chars().take(200).collect()).unwrap_or_default(),
                            t: x["t"].as_str().unwrap_or("").into(),
                        })
                    })
                    .collect();
                let ok: Vec<LayerMark> = ok.iter().skip(ok.len().saturating_sub(2000)).cloned().collect();
                if !ok.is_empty() {
                    marks.insert(pg.clone(), ok);
                }
            }
        }
        LayersState {
            on: truthy(o.get("on")),
            colour: truthy(o.get("colour")),
            hidden: o.get("hidden").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).take(100).collect()).unwrap_or_default(),
            marks,
        }
    }

    pub fn value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    pub fn hidden_set(&self) -> HashSet<String> {
        self.hidden.iter().cloned().collect()
    }

    pub fn marks_on(&self, n: usize) -> &[LayerMark] {
        self.marks.get(&n.to_string()).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Hides (or shows) layer `id` (None: every layer shown again); showing a layer shows its parents too.
    pub fn set_hidden(&mut self, id: Option<&str>, hidden: bool) {
        let mut set: Vec<String> = self.hidden.clone();
        match id {
            None => set.clear(),
            Some(id) if hidden => {
                if !set.iter().any(|h| h == id) {
                    set.push(id.into());
                }
            }
            Some(id) => {
                set.retain(|h| h != id);
                let mut q = almosttakeoff_layers::layer_parent(id);
                while let Some(p) = q {
                    set.retain(|h| h != p);
                    q = almosttakeoff_layers::layer_parent(p);
                }
            }
        }
        self.hidden = set;
    }
}

/// JS's !!x for what JSON holds.
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// A class's row in the Layers list: its id, label, parent and count on the sheet (a parent counts its children).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassCount {
    pub id: &'static str,
    pub label: &'static str,
    pub parent: Option<&'static str>,
    pub n: usize,
}

/// A plan sheet sorted into its layers.
#[derive(Clone, Debug, Default)]
pub struct Layered {
    pub n: usize,
    /// The classes the reading gave each line and word (indices into the layers crate's LAYERS).
    pub read_paths: Vec<u8>,
    pub read_words: Vec<u8>,
    /// The classes with the reviewer's marks laid over.
    pub paths: Vec<u8>,
    pub words: Vec<u8>,
    /// Each line's box (sheet points; None: it draws nothing).
    pub boxes: Vec<Option<Rect>>,
    /// The classes with their counts (a parent with its children's), parents always, children with some.
    pub classes: Vec<ClassCount>,
    /// How many items each tier classed: ocg, engine, style, other.
    pub tier: [usize; 4],
    /// The marks laid over.
    pub marked: usize,
    /// The legend's symbols found on the sheet (a line of one is named by the legend).
    pub symbols: Vec<(String, Rect)>,
}

/// What is drawn at a point: a line or a word, its index, its class.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// 'path' or 'word'.
    pub kind: &'static str,
    pub i: usize,
    pub cls: &'static str,
}

/// The class index of an id ('other' for none).
pub fn class_index(id: &str) -> u8 {
    LAYERS.iter().position(|l| l.0 == id).unwrap_or(0) as u8
}

fn class_id(ci: u8) -> &'static str {
    LAYERS.get(ci as usize).map(|l| l.0).unwrap_or("other")
}

/// Sorts plan sheet n of a reading into its layers (none: no plan view was read on it), the review's marks laid over.
/// ocg: the PDF's own optional-content layers (id -> name; a plotted DXF's are the reading's `layers`).
pub fn layered_page(result: &SetResult, n: usize, state: &LayersState, ocg: Option<&std::collections::HashMap<String, String>>) -> Option<Layered> {
    let plans: Vec<&almosttakeoff_planread::PlanView> = result.plans.iter().filter(|p| p.page == n).collect();
    if plans.is_empty() {
        return None;
    }
    let page = result.page_models.iter().find(|p| p.n == n)?;
    let designs: Vec<Value> = plans.iter().map(|p| almosttakeoff_exports::design_takeoff(result, p, &almosttakeoff_exports::DesignOpts::default())).collect();
    let runs: Vec<_> = plans.iter().zip(&designs).map(|(p, d)| layer_runs_of_design(p, d)).collect();
    let tables: Vec<Rect> = result.schedules.iter().filter(|s| s.page == n).filter_map(|s| s.bbox).collect();
    let ocg = ocg.filter(|o| !o.is_empty()).or((!result.layers.is_empty()).then_some(&result.layers));
    let c = classify_page(page, &plans, &runs, ocg, &tables);
    let boxes = path_boxes(page);
    let symbols = plans.iter().flat_map(|p| p.symbols.iter().map(|s| (s.name.clone(), s.bx))).collect();
    let mut ld = Layered { n, read_paths: c.paths.clone(), read_words: c.words.clone(), paths: c.paths, words: c.words, boxes, classes: vec![], tier: c.tier, marked: 0, symbols };
    apply_marks(&mut ld, page, state.marks_on(n));
    Some(ld)
}

/// Each line's box on the page (sheet points).
pub fn path_boxes(page: &Page) -> Vec<Option<Rect>> {
    let pg = &page.pg;
    pg.paths
        .iter()
        .map(|p| {
            let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for s in pg.segs.get(p.s..(p.s + p.n).min(pg.segs.len())).unwrap_or(&[]) {
                x0 = x0.min(s.x1).min(s.x2);
                x1 = x1.max(s.x1).max(s.x2);
                y0 = y0.min(s.y1).min(s.y2);
                y1 = y1.max(s.y1).max(s.y2);
            }
            for c in pg.curves.get(p.c0..(p.c0 + p.nc).min(pg.curves.len())).unwrap_or(&[]) {
                for j in (0..8).step_by(2) {
                    x0 = x0.min(c.q[j]);
                    x1 = x1.max(c.q[j]);
                    y0 = y0.min(c.q[j + 1]);
                    y1 = y1.max(c.q[j + 1]);
                }
            }
            (x0 != f64::INFINITY).then_some([x0, y0, x1, y1])
        })
        .collect()
}

/// The reviewer's marks laid over the reading's classes, and the counts done again (the classic's #applyLayerMarks).
pub fn apply_marks(ld: &mut Layered, page: &Page, marks: &[LayerMark]) {
    ld.paths = ld.read_paths.clone();
    ld.words = ld.read_words.clone();
    for m in marks {
        let Some(ci) = LAYERS.iter().position(|l| l.0 == m.c).map(|i| i as u8) else { continue };
        let kind = if m.k == "w" { "word" } else { "path" };
        if !m.fp.is_empty() && fingerprint(page, &ld.boxes, kind, m.i) != m.fp {
            continue;
        }
        if m.k == "p" && m.i < ld.paths.len() {
            ld.paths[m.i] = ci;
        }
        if m.k == "w" && m.i < ld.words.len() {
            ld.words[m.i] = ci;
        }
    }
    let mut counts = vec![0usize; LAYERS.len()];
    for &ci in ld.paths.iter().chain(ld.words.iter()) {
        counts[ci as usize] += 1;
    }
    counts[class_index("image") as usize] += page.pg.images.len();
    let mut classes: Vec<ClassCount> = LAYERS.iter().enumerate().map(|(i, l)| ClassCount { id: l.0, label: l.1, parent: l.2, n: counts[i] }).collect();
    for i in 0..classes.len() {
        if let Some(p) = classes[i].parent {
            let k = classes[i].n;
            if let Some(q) = classes.iter_mut().find(|q| q.id == p) {
                q.n += k;
            }
        }
    }
    ld.classes = classes.into_iter().filter(|c| c.n > 0 || c.parent.is_none()).collect();
    ld.marked = marks.len();
}

/// What a line or word is apart from its index: a word's text and place, a line's box (rounded) - the classic's
/// #layerFp.
pub fn fingerprint(page: &Page, boxes: &[Option<Rect>], kind: &str, i: usize) -> String {
    if kind == "word" {
        return page.words.get(i).map(|w| format!("{}@{},{}", w.t, js_round(w.cx), js_round(w.cy))).unwrap_or_default();
    }
    match boxes.get(i).copied().flatten() {
        Some(b) => b.iter().map(|v| js_round(*v).to_string()).collect::<Vec<_>>().join(","),
        None => String::new(),
    }
}

/// The box round a line or word (sheet points).
pub fn hit_box(page: &Page, boxes: &[Option<Rect>], hit: &Hit) -> Option<Rect> {
    if hit.kind == "word" {
        let w = page.words.get(hit.i)?;
        return Some([w.x0, w.y0.min(w.y1), w.x1, w.y0.max(w.y1)]);
    }
    boxes.get(hit.i).copied().flatten()
}

fn js_round(v: f64) -> i64 {
    (v + 0.5).floor() as i64
}

/// What is drawn at sheet point (x, y), the nearest within `tol` points, of the classes shown (layerdraw.js hitLayers):
/// a word first (a word over a line is what the click meant), else the nearest line.
pub fn hit_layers(page: &Page, ld: &Layered, hidden: &HashSet<String>, x: f64, y: f64, tol: f64) -> Option<Hit> {
    let shown = |ci: u8| layer_shown(class_id(ci), hidden);
    let mut best: Option<Hit> = None;
    let mut bd = f64::INFINITY;
    for (wi, w) in page.words.iter().enumerate() {
        let ci = ld.words.get(wi).copied().unwrap_or(0);
        if !shown(ci) {
            continue;
        }
        if x >= w.x0 - tol && x <= w.x1 + tol && y >= w.y0.min(w.y1) - tol && y <= w.y0.max(w.y1) + tol {
            let d = js_hypot(x - w.cx, y - w.cy) * 0.25;
            if d < bd {
                bd = d;
                best = Some(Hit { kind: "word", i: wi, cls: class_id(ci) });
            }
        }
    }
    if best.is_some() {
        return best;
    }
    let pg = &page.pg;
    for (pi, p) in pg.paths.iter().enumerate() {
        let ci = ld.paths.get(pi).copied().unwrap_or(0);
        if !shown(ci) {
            continue;
        }
        let reach = tol + p.w / 2.0;
        for s in pg.segs.get(p.s..(p.s + p.n).min(pg.segs.len())).unwrap_or(&[]) {
            let (vx, vy) = (s.x2 - s.x1, s.y2 - s.y1);
            let l2 = vx * vx + vy * vy;
            let t = if l2 != 0.0 { (((x - s.x1) * vx + (y - s.y1) * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let d = js_hypot(x - s.x1 - vx * t, y - s.y1 - vy * t);
            if d <= reach && d < bd {
                bd = d;
                best = Some(Hit { kind: "path", i: pi, cls: class_id(ci) });
            }
        }
        for c in pg.curves.get(p.c0..(p.c0 + p.nc).min(pg.curves.len())).unwrap_or(&[]) {
            let q = c.q;
            for j in 0..=8 {
                let u = j as f64 / 8.0;
                let mt = 1.0 - u;
                let bx = mt * mt * mt * q[0] + 3.0 * mt * mt * u * q[2] + 3.0 * mt * u * u * q[4] + u * u * u * q[6];
                let by = mt * mt * mt * q[1] + 3.0 * mt * mt * u * q[3] + 3.0 * mt * u * u * q[5] + u * u * u * q[7];
                let d = js_hypot(x - bx, y - by);
                if d <= reach + 1.0 && d < bd {
                    bd = d;
                    best = Some(Hit { kind: "path", i: pi, cls: class_id(ci) });
                }
            }
        }
    }
    best
}

/// The classes the layers list names (every id, in the tree's order).
pub fn class_ids() -> Vec<&'static str> {
    layer_ids()
}
