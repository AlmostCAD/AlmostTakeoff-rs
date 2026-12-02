//! The page model the plan readers read: one drawing-set page as the PDF reading leaves it - every glyph, word, line,
//! drawn segment, curve and path (pen width, colour, dash), the sheet as it is SHOWN (its /Rotate applied, y up, PDF
//! points), the sheet's number, title, kind and views with their scales - and the set's schedules and what is drawn from
//! them (air device types, VAV box tags and inlets, equipment tags).
//!
//! The JSON shape is the JavaScript engine's own (camelCase keys), so a page dumped from it reads here as it is:
//! `tools/dump-fixtures.mjs` writes `tests/fixtures/<set>.pages.json`. Where the JS objects point at each other, the
//! model holds indices: a line's `words` index the page's `words`, a view's `line` / `lines` index its `lines`.
//!
//! Additive only: fields are never renamed or removed once here (the PDF reading writes this shape too). Every field
//! has a default, so a writer may leave out what it does not know.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// A point in page points (y up, the shown sheet's bottom left at 0, 0).
pub type Pt = [f64; 2];
/// A box [x0, y0, x1, y1] in page points.
pub type Rect = [f64; 4];

/// No path: a segment made up by a test, not drawn by a path.
pub const NO_PATH: usize = usize::MAX;
fn no_path() -> usize {
    NO_PATH
}
fn is_no_path(p: &usize) -> bool {
    *p == NO_PATH
}
fn is_false(b: &bool) -> bool {
    !*b
}
/// The length of (x, y) exactly as the JS engine's Math.hypot gives it (V8: the two scaled by the larger, their squares
/// summed with Kahan's compensation, the root scaled back). A correctly rounded hypot differs from it in the last bit for
/// about a third of drawing coordinates, which turns ties the JS engine breaks by order (two distances alike, a sort by
/// score) the other way.
pub fn js_hypot(x: f64, y: f64) -> f64 {
    if x.is_infinite() || y.is_infinite() {
        return f64::INFINITY;
    }
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    let (a, b) = (x.abs(), y.abs());
    let max = if b > a { b } else { a };
    if max == 0.0 {
        return 0.0;
    }
    let (mut sum, mut comp) = (0.0f64, 0.0f64);
    for v in [a, b] {
        let n = v / max;
        let summand = n * n - comp;
        let pre = sum + summand;
        comp = (pre - sum) - summand;
        sum = pre;
    }
    sum.sqrt() * max
}

/// `x.jhypot(y)`: [`js_hypot`] in the method form the readers write.
pub trait JsHypot {
    fn jhypot(self, y: f64) -> f64;
}
impl JsHypot for f64 {
    fn jhypot(self, y: f64) -> f64 {
        js_hypot(self, y)
    }
}

fn ident() -> [f64; 6] {
    [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
}

/// One straight piece of a drawn path.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Seg {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    /// The path it belongs to (`Pg::paths`), or [`NO_PATH`].
    #[serde(default = "no_path", skip_serializing_if = "is_no_path")]
    pub p: usize,
    /// A letter's stroke that OCR read as text (no drawing).
    #[serde(skip_serializing_if = "is_false")]
    pub ocr_text: bool,
}

impl Default for Seg {
    fn default() -> Self {
        Seg { x1: 0.0, y1: 0.0, x2: 0.0, y2: 0.0, p: NO_PATH, ocr_text: false }
    }
}

impl Seg {
    pub fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Self {
        Seg { x1, y1, x2, y2, ..Default::default() }
    }
    pub fn with_path(x1: f64, y1: f64, x2: f64, y2: f64, p: usize) -> Self {
        Seg { x1, y1, x2, y2, p, ocr_text: false }
    }
    pub fn len(&self) -> f64 {
        (self.x2 - self.x1).jhypot(self.y2 - self.y1)
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0.0
    }
}

/// A cubic Bezier piece of a path: [x0, y0, x1, y1, x2, y2, x3, y3].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Curve {
    pub q: [f64; 8],
    #[serde(default = "no_path", skip_serializing_if = "is_no_path")]
    pub p: usize,
}
impl Default for Curve {
    fn default() -> Self {
        Curve { q: [0.0; 8], p: NO_PATH }
    }
}

/// A drawn path: its segments `s..s+n`, its curves `c0..c0+nc`, how it is painted and its pen.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Path {
    pub s: usize,
    pub n: usize,
    pub c0: usize,
    pub nc: usize,
    pub closed: bool,
    /// 's' stroke, 'f' fill, 'b' both.
    pub paint: String,
    /// The line width in points (the CTM's scale applied).
    pub w: f64,
    /// The stroke colour, '#rrggbb'.
    pub color: String,
    /// The fill colour, '#rrggbb'.
    pub fill: String,
    /// Drawn with a dash pattern.
    pub dash: bool,
    /// The optional-content group (layer) it is drawn in.
    pub oc: Option<String>,
    /// The dash pattern as drawn: its dashes and gaps in points (the CTM's scale applied); empty when solid, or not known
    /// (the JS engine's pages keep only whether a path is dashed). Kept for drawing the sheet from its own lines.
    #[serde(skip)]
    pub pat: Vec<f64>,
}
impl Default for Path {
    fn default() -> Self {
        Path { s: 0, n: 0, c0: 0, nc: 0, closed: false, paint: "s".into(), w: 1.0, color: "#000000".into(), fill: "#000000".into(), dash: false, oc: None, pat: Vec::new() }
    }
}

/// One glyph drawn: its code, font, character read, where it sits and its baseline.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Glyph {
    /// The character code (as the content stream has it).
    pub c: Option<Value>,
    /// The font's loaded name (`Pg::fonts`).
    pub f: String,
    /// pdf.js's own character (not to be trusted for a dead font).
    pub u: String,
    pub x: f64,
    pub y: f64,
    /// The baseline's direction.
    pub dx: f64,
    pub dy: f64,
    pub size: f64,
    pub adv: f64,
    pub sp: bool,
    pub oc: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub inv: bool,
    /// The character as decoded ('\u{fffd}' when nothing read it).
    pub ch: String,
    /// Read through the glyph library (its key).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lib: Option<String>,
    /// The outline fingerprint of a glyph nothing read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// How sure OCR was (0..100), on glyphs OCR read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ocr: Option<f64>,
}

/// A picture's box.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Image {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// A font as the page loads it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FontInfo {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    pub missing: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// How a font's text was read (live, glyph ids, none).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FontRead {
    pub name: String,
    pub mode: String,
    pub score: Option<f64>,
    pub glyphs: usize,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// The page's drawing: everything in the shown frame.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Pg {
    pub n: usize,
    /// The shown sheet [x0, y0, x1, y1].
    pub view: Rect,
    /// The page's /Rotate (degrees clockwise).
    pub rotate: f64,
    /// The PDF's own box (user space).
    pub user_view: Rect,
    /// The matrix from PDF user space into the shown frame.
    #[serde(default = "ident")]
    pub shown: [f64; 6],
    pub fonts: BTreeMap<String, FontInfo>,
    pub glyphs: Vec<Glyph>,
    pub segs: Vec<Seg>,
    pub curves: Vec<Curve>,
    pub paths: Vec<Path>,
    pub images: Vec<Image>,
    /// Lines read from pictures (schedule rules plotted as tiles): only for the tables.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rsegs: Option<Vec<Seg>>,
    /// The quarter turns the sheet was found drawn at on its page (degrees).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<f64>,
    /// A text layer judged broken (fonts set aside).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<Value>,
}
impl Default for Pg {
    fn default() -> Self {
        Pg {
            n: 0,
            view: [0.0; 4],
            rotate: 0.0,
            user_view: [0.0; 4],
            shown: ident(),
            fonts: BTreeMap::new(),
            glyphs: vec![],
            segs: vec![],
            curves: vec![],
            paths: vec![],
            images: vec![],
            rsegs: None,
            turn: None,
            layer: None,
        }
    }
}

impl Pg {
    /// The path a segment is drawn by (None for a made-up segment).
    pub fn path_of(&self, s: &Seg) -> Option<&Path> {
        self.paths.get(s.p)
    }
}

/// A word: glyphs that touch along one baseline.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Word {
    pub t: String,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub cx: f64,
    pub cy: f64,
    pub size: f64,
    /// The baseline's angle in degrees (0 = left to right).
    pub ang: f64,
    pub dx: f64,
    pub dy: f64,
    /// Where it starts and ends along the baseline.
    pub a0: f64,
    pub a1: f64,
    /// The baseline's offset across.
    pub n: f64,
    /// The font.
    pub f: String,
    /// Its glyphs (indices into `Pg::glyphs`).
    pub gi: Vec<usize>,
    /// Glyphs nothing could read.
    pub unk: usize,
    pub keys: Vec<String>,
    /// How sure OCR was (only on words OCR read).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ocr: Option<f64>,
}

impl Word {
    pub fn bbox(&self) -> Rect {
        [self.x0, self.y0, self.x1, self.y1]
    }
}

/// A line of text: the words of one baseline that sit close.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Line {
    pub t: String,
    /// Its words (indices into `Page::words`).
    pub words: Vec<usize>,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub cx: f64,
    pub cy: f64,
    pub size: f64,
    pub ang: f64,
    pub dx: f64,
    pub dy: f64,
    pub n: f64,
    pub a0: f64,
    pub a1: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ocr: Option<f64>,
}

impl Line {
    pub fn bbox(&self) -> Rect {
        [self.x0, self.y0, self.x1, self.y1]
    }
}

/// A drawing on a sheet: its title, scale and extent.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct View {
    pub title: String,
    pub mark: String,
    /// The scale as written ("1/8\" = 1'-0\"").
    pub scale: String,
    /// Points per foot at that scale (None: no scale read).
    pub pt_per_ft: Option<f64>,
    /// Where the scale came from when not under the title ('title block').
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale_from: Option<String>,
    pub tx: f64,
    pub ty: f64,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    /// The title's line (index into `Page::lines`), when it is one of them.
    pub line: Option<usize>,
    pub lines: Vec<usize>,
    /// A plan the reviewer marked (Read a Duct Plan).
    #[serde(skip_serializing_if = "is_false")]
    pub manual: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub from_dxf: bool,
}

/// A plan the reviewer marked on a sheet (Read a Duct Plan): the box dragged round it (sheet points), the scale it is
/// read at, its name. Kept in the review as the classic keeps it (`sheetPlans`: page -> [{ box, ptPerFt, scale, title, t }]).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SheetPlan {
    #[serde(rename = "box")]
    pub bx: [f64; 4],
    pub pt_per_ft: f64,
    pub scale: String,
    pub title: String,
    /// When it was marked (an ISO time).
    pub t: String,
}

/// The plans marked on a set's sheets, by page (1 up).
pub type SheetPlans = BTreeMap<usize, Vec<SheetPlan>>;

/// The plans marked on a set's sheets as a review keeps them, made safe to use (the classic's cleanSheetPlans): pages
/// named by their number, at most 20 plans a page, each with a finite box and a scale of more than 0 and under 200
/// points a foot; None when none is left.
pub fn clean_sheet_plans(v: &Value) -> Option<SheetPlans> {
    let o = v.as_object()?;
    let mut out = SheetPlans::new();
    let num = |x: &Value| -> Option<f64> {
        match x {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => {
                let t = s.trim();
                if t.is_empty() {
                    Some(0.0)
                } else {
                    t.parse::<f64>().ok()
                }
            }
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Value::Null => Some(0.0),
            _ => None,
        }
        .filter(|v| v.is_finite())
    };
    let text = |x: &Value, n: usize| -> String {
        match x {
            Value::String(s) => s.chars().take(n).collect(),
            Value::Null => String::new(),
            Value::Bool(false) => String::new(),
            Value::Number(k) if k.as_f64() == Some(0.0) => String::new(),
            Value::Number(k) => k.to_string().chars().take(n).collect(),
            Value::Bool(true) => "true".chars().take(n).collect(),
            _ => String::new(),
        }
    };
    for (pg, list) in o {
        if pg.is_empty() || !pg.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Some(list) = list.as_array() else { continue };
        let ok: Vec<SheetPlan> = list
            .iter()
            .filter_map(|m| {
                let mo = m.as_object()?;
                let b = mo.get("box")?.as_array()?;
                if b.len() != 4 {
                    return None;
                }
                let bx: Vec<f64> = b.iter().map(num).collect::<Option<Vec<f64>>>()?;
                let ppf = mo.get("ptPerFt").and_then(num).unwrap_or(f64::NAN);
                if !(ppf > 0.0 && ppf < 200.0) {
                    return None;
                }
                let g = |k: &str, n: usize| mo.get(k).map(|x| text(x, n)).unwrap_or_default();
                Some(SheetPlan { bx: [bx[0], bx[1], bx[2], bx[3]], pt_per_ft: ppf, scale: g("scale", 40), title: g("title", 120), t: g("t", usize::MAX) })
            })
            .take(20)
            .collect();
        if let (Ok(n), false) = (pg.parse::<usize>(), ok.is_empty()) {
            out.insert(n, ok);
        }
    }
    (!out.is_empty()).then_some(out)
}

impl View {
    pub fn region(&self) -> Rect {
        [self.x0, self.y0, self.x1, self.y1]
    }
}

/// A sheet as the index reads it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Sheet {
    pub number: String,
    pub title: String,
    /// 'plan', 'schedule', 'legend', 'detail', 'demo', 'controls', 'piping', 'cover', 'other'.
    pub kind: String,
    pub discipline: String,
    pub views: Vec<View>,
    pub text_score: Option<f64>,
    pub tokens: Option<f64>,
    pub linework: bool,
    pub title_box: Option<Rect>,
    pub number_box: Option<Rect>,
    /// A sheet titled as a plan with its schedules and details.
    #[serde(skip_serializing_if = "is_false")]
    pub mixed: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// One page of a set as the plan readers are handed it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Page {
    /// The page number (1 up).
    pub n: usize,
    pub pg: Pg,
    pub words: Vec<Word>,
    pub lines: Vec<Line>,
    pub sheet: Sheet,
    pub fonts: Vec<FontRead>,
    /// A schedule's title on it.
    pub sched_title: bool,
    /// The fonts of its text layer judged broken or only suspect, for OCR to read where they are drawn.
    #[serde(skip)]
    pub layer_fonts: Vec<LayerFontRead>,
    /// The turn its own text told it is drawn at (0 included); None when its text could not tell (a scan, text drawn
    /// as lines): OCR then finds which way is up.
    #[serde(skip)]
    pub text_turn: Option<f64>,
}

/// A font of a page's text layer judged broken (its glyphs set aside) or only suspect (its glyphs kept: their indices
/// into the page's glyphs), and the lines it draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayerFontRead {
    pub name: String,
    pub broken: bool,
    pub glyphs: Vec<usize>,
    pub lines: Vec<LayerLineRead>,
}

/// A line a judged font draws: its text, its box (page points), its letters' size and the angle it runs at.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayerLineRead {
    pub t: String,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub size: f64,
    pub ang: f64,
}

impl Page {
    /// The words of a line.
    pub fn words_of<'a>(&'a self, l: &'a Line) -> impl Iterator<Item = &'a Word> + 'a {
        l.words.iter().filter_map(move |&i| self.words.get(i))
    }
}

/// A size: rect (w x d), round (w = d = the diameter) or flat oval.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Size {
    pub shape: String,
    pub w: f64,
    pub d: f64,
}

/// A face size (w x d inches).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Wd {
    pub w: f64,
    pub d: f64,
}

/// A schedule's column.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Column {
    pub c: usize,
    pub header: String,
    pub key: String,
    #[serde(rename = "type")]
    pub ty: String,
}

/// A schedule's row: its tag, its cells as written and their typed values.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Row {
    pub tag: String,
    pub cells: BTreeMap<String, String>,
    /// Typed values: numbers, sizes ({ shape, w, d }), lists.
    pub values: BTreeMap<String, Value>,
    /// What to check in it. (JS writes each as { key, text }: the cell's key and the words; read here as the words.)
    #[serde(deserialize_with = "flag_texts")]
    pub flags: Vec<String>,
    #[serde(rename = "box")]
    pub bbox: Option<Rect>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A row's flags as words, written either as words or as JS's { key, text }.
fn flag_texts<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let v: Vec<Value> = Vec::deserialize(d)?;
    Ok(v.into_iter().map(|f| match f {
        Value::String(s) => s,
        Value::Object(o) => o.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
        other => other.to_string(),
    }).collect())
}

impl Row {
    /// A typed value as a number.
    pub fn num(&self, key: &str) -> Option<f64> {
        self.values.get(key).and_then(Value::as_f64)
    }
    /// A typed value as a size.
    pub fn size(&self, key: &str) -> Option<Size> {
        self.values.get(key).and_then(|v| serde_json::from_value(v.clone()).ok())
    }
}

/// A schedule read from a ruled table.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Schedule {
    /// 'air_device', 'vav', 'fan', 'rtu', 'heater', 'fcu', 'uv', 'split', 'other'.
    pub kind: String,
    pub title: String,
    pub page: usize,
    pub sheet: String,
    #[serde(rename = "box")]
    pub bbox: Option<Rect>,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    pub notes: Vec<Value>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// An air device type from the air device schedule.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AirType {
    /// 'SA', 'RA', 'EA' (None: an open-ended duct tag).
    pub service: Option<String>,
    #[serde(rename = "type")]
    pub ty: String,
    pub face_in: Option<Wd>,
    /// A round neck's diameter (inches).
    pub neck_in: Option<f64>,
    pub neck: Option<Size>,
    pub max_cfm: Option<f64>,
    pub mfr: String,
    pub model: String,
    pub schedule: String,
    /// "OPEN ENDED DUCT TERMINATIONS": a tag that is no device.
    #[serde(skip_serializing_if = "is_false")]
    pub open_end: bool,
}

/// A plan view the set's reading read (which page, which view, at what scale).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanViewRef {
    pub page: usize,
    pub view: String,
    pub pt_per_ft: Option<f64>,
    pub region: Option<Rect>,
}

/// A set's pages with its schedules and what is drawn from them: what the plan readers need.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SetPages {
    pub set: String,
    /// The engine that wrote it.
    pub engine: String,
    pub page_count: usize,
    pub pages: Vec<Page>,
    pub schedules: Vec<Schedule>,
    pub air_types: BTreeMap<String, AirType>,
    pub vav_tags: Vec<String>,
    pub vav_inlets: BTreeMap<String, Option<f64>>,
    pub vav_hot: BTreeMap<String, f64>,
    pub equip_tags: Vec<String>,
    pub plan_views: Vec<PlanViewRef>,
    pub vd_runouts: bool,
}

impl SetPages {
    pub fn from_json(s: &str) -> serde_json::Result<Self> {
        serde_json::from_str(s)
    }
    pub fn page(&self, n: usize) -> Option<&Page> {
        self.pages.iter().find(|p| p.n == n)
    }
}

/// Air device types from the air device schedule(s) (index.js airTypesOf): a row saying OPEN ENDED is a tag that is no
/// device; a row's service is its service column, else its section's title, else its type's words.
pub fn air_types_of(schedules: &[Schedule]) -> BTreeMap<String, AirType> {
    air_types_in_order(schedules).into_iter().collect()
}

/// The keys of a JS object in the order JS gives them: integer keys ascending first, then the rest in the order they
/// were first put in.
pub fn js_key_order<T>(mut entries: Vec<(String, T)>) -> Vec<(String, T)> {
    let int = |k: &str| (!k.is_empty() && k.len() < 10 && k.bytes().all(|b| b.is_ascii_digit()) && (k == "0" || !k.starts_with('0'))).then(|| k.parse::<u64>().unwrap());
    let mut ints: Vec<(u64, (String, T))> = vec![];
    let mut rest = vec![];
    for e in entries.drain(..) {
        match int(&e.0) {
            Some(n) => ints.push((n, e)),
            None => rest.push(e),
        }
    }
    ints.sort_by_key(|e| e.0);
    ints.into_iter().map(|e| e.1).chain(rest).collect()
}

/// air_types_of in the order the JS engine's object holds them (a tag written again keeps its first place).
pub fn air_types_in_order(schedules: &[Schedule]) -> Vec<(String, AirType)> {
    let mut out: Vec<(String, AirType)> = vec![];
    let mut put = |k: String, v: AirType| match out.iter_mut().find(|e| e.0 == k) {
        Some(e) => e.1 = v,
        None => out.push((k, v)),
    };
    let word = |s: &str, w: &str| {
        let up = s.to_uppercase();
        up.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').any(|t| t == w)
    };
    for s in schedules {
        if s.kind != "air_device" {
            continue;
        }
        for r in &s.rows {
            let all: Vec<&str> = r.cells.values().map(String::as_str).collect();
            let joined = all.join(" ").to_uppercase();
            if open_ended(&joined) {
                put(r.tag.clone(), AirType { service: None, open_end: true, schedule: s.sheet.clone(), ..Default::default() });
                continue;
            }
            let section = ["SUPPLY", "RETURN", "EXHAUST", "TRANSFER"].into_iter().find(|w| word(&s.title, w)).unwrap_or("");
            let cell = |k: &str| r.cells.get(k).filter(|v| !v.is_empty()).cloned();
            let svc = cell("service").or_else(|| (!section.is_empty()).then(|| section.to_string())).or_else(|| cell("type")).unwrap_or_default().to_uppercase();
            let service = if svc.contains("EXHAUST") && !svc.contains("RETURN") {
                "EA"
            } else if svc.contains("RETURN") || svc.contains("TRANSFER") || svc.contains("EXHAUST") {
                "RA"
            } else {
                "SA"
            };
            let face = r.size("face_in");
            let neck = r.size("neck_in");
            put(
                r.tag.clone(),
                AirType {
                    service: Some(service.into()),
                    ty: r.cells.get("type").cloned().unwrap_or_default(),
                    face_in: face.as_ref().map(|f| Wd { w: f.w, d: f.d }),
                    neck_in: neck.as_ref().filter(|n| n.shape == "round").map(|n| n.w),
                    neck,
                    max_cfm: r.num("max_cfm"),
                    mfr: r.cells.get("mfr").cloned().unwrap_or_default(),
                    model: r.cells.get("model").cloned().unwrap_or_default(),
                    schedule: s.sheet.clone(),
                    open_end: false,
                },
            );
        }
    }
    js_key_order(out)
}

/// /OPEN[\s-]*ENDED/i
fn open_ended(up: &str) -> bool {
    let mut rest = up;
    while let Some(i) = rest.find("OPEN") {
        let after = rest[i + 4..].trim_start_matches(|c: char| c.is_whitespace() || c == '-');
        if after.starts_with("ENDED") {
            return true;
        }
        rest = &rest[i + 4..];
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_reads_from_the_js_shape_and_back() {
        let js = r##"{"n":2,"pg":{"n":2,"view":[0,0,100,50],"rotate":90,"userView":[0,0,50,100],"shown":[0,-1,1,0,0,100],
          "fonts":{"f1":{"name":"Helvetica","type":"Type1","missing":true,"t3":false}},
          "glyphs":[{"c":83,"f":"f1","u":"S","x":1,"y":2,"dx":1,"dy":0,"size":12,"adv":7,"sp":false,"oc":null,"ch":"S"}],
          "segs":[{"x1":0,"y1":0,"x2":10,"y2":0,"p":0},{"x1":1,"y1":1,"x2":2,"y2":2}],
          "curves":[],"paths":[{"s":0,"n":1,"c0":0,"nc":0,"closed":false,"paint":"s","w":1.2,"color":"#000000","fill":"#000000","dash":true,"oc":null}],
          "images":[]},
          "words":[{"t":"S","x0":1,"y0":2,"x1":8,"y1":11,"cx":4.5,"cy":6.5,"size":12,"ang":0,"dx":1,"dy":0,"a0":1,"a1":8,"n":2,"f":"f1","gi":[0],"unk":0,"keys":[]}],
          "lines":[{"t":"S","words":[0],"x0":1,"y0":2,"x1":8,"y1":11,"cx":4.5,"cy":6.5,"size":12,"ang":0,"dx":1,"dy":0,"n":2,"a0":1,"a1":8}],
          "sheet":{"number":"M-101","title":"PLAN","kind":"plan","views":[{"title":"PLAN","scale":"1/8\" = 1'-0\"","ptPerFt":9,"x0":0,"y0":0,"x1":100,"y1":50,"line":null,"lines":[]}],"titleBox":[1,2,3,4],"oddField":7}}"##;
        let p: Page = serde_json::from_str(js).unwrap();
        assert_eq!(p.pg.rotate, 90.0);
        assert_eq!(p.pg.segs[1].p, NO_PATH, "a segment with no path");
        assert!(p.pg.path_of(&p.pg.segs[0]).unwrap().dash);
        assert!(p.pg.path_of(&p.pg.segs[1]).is_none());
        assert_eq!(p.sheet.views[0].pt_per_ft, Some(9.0));
        assert_eq!(p.words_of(&p.lines[0]).next().unwrap().t, "S");
        // a field the model does not name is kept
        assert_eq!(p.sheet.extra.get("oddField").and_then(Value::as_f64), Some(7.0));
        let back: Page = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
    }

    #[test]
    fn air_types_take_their_service_from_the_column_the_section_or_the_type() {
        let row = |tag: &str, cells: &[(&str, &str)], values: serde_json::Value| Row {
            tag: tag.into(),
            cells: cells.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            values: serde_json::from_value(values).unwrap(),
            ..Default::default()
        };
        let s = Schedule {
            kind: "air_device".into(),
            title: "RETURN AIR DEVICE".into(),
            sheet: "M-601".into(),
            rows: vec![
                row("A", &[("service", "SUPPLY"), ("type", "DIFFUSER")], serde_json::json!({"face_in":{"shape":"rect","w":24,"d":24},"neck_in":{"shape":"round","w":8,"d":8},"max_cfm":290})),
                row("R", &[("type", "GRILLE")], serde_json::json!({"neck_in":{"shape":"rect","w":22,"d":22}})),
                row("X", &[("type", "OPEN-ENDED DUCT")], serde_json::json!({})),
                row("E", &[("service", "EXHAUST")], serde_json::json!({})),
            ],
            ..Default::default()
        };
        let t = air_types_of(&[s]);
        assert_eq!(t["A"].service.as_deref(), Some("SA"));
        assert_eq!(t["A"].neck_in, Some(8.0));
        assert_eq!(t["A"].face_in, Some(Wd { w: 24.0, d: 24.0 }));
        assert_eq!(t["R"].service.as_deref(), Some("RA"), "the section's title");
        assert_eq!(t["R"].neck_in, None, "a rectangular neck is no round neck");
        assert!(t["X"].open_end && t["X"].service.is_none());
        assert_eq!(t["E"].service.as_deref(), Some("EA"));
    }
}
