//! A drawing set read end to end, as the JS engine's readSet (index.js) reads it from the PDF: every page and the
//! set's schedules (the reading layer, setread), the legend sheets' symbols as templates (legend.js), every plan view's
//! rooms, devices, tags, VAV boxes and duct runs (planread) with the legend's symbols found on it, and what the set's
//! notes and sheets tell (the flags, each sheet's reason when no plan view of it was read). OCR is the reading layer's
//! to add: a sheet that needs it is read as its text layer has it.

pub mod ocr;
pub mod spec;

use almosttakeoff_ducts::legend::{find_symbols, read_legend, Cell, Found, Table, Template};
use almosttakeoff_ducts::marks::dampers_in_runouts;
use almosttakeoff_fonts::GlyphLib;
use almosttakeoff_model::{air_types_in_order, AirType, FontRead, Page, Rect, Schedule, SetPages, Sheet};
use almosttakeoff_planread::{default_plan_view, read_plans, titled_as_plan, Frame, PlanView};
use almosttakeoff_schedules::grid::page_tables;
use almosttakeoff_schedules::schedules::takeoff_schedules;
use almosttakeoff_setread::{read_set, SetRead};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub use spec::{duct_spec, Spec};

/// The engine version the JS engine this reads as gives (index.js ENGINE_VERSION).
pub const ENGINE_VERSION: &str = "1.22";

/// A sheet of the set as the reading tells it (readSet's `sheets[n - 1]`).
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetEntry {
    pub n: usize,
    #[serde(flatten)]
    pub sheet: Sheet,
    pub fonts: Vec<FontRead>,
    pub w: f64,
    pub h: f64,
    pub frame: Frame,
    /// Drawn turned on its page and read upright: the turn (clockwise degrees).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turned: Option<f64>,
    /// Its text layer judged (fonts set aside as broken or suspect).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<Value>,
    /// Why no plan view of it was read ('' when one was, or when it is no plan and says so plainly).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub plan_why: String,
    /// How many of its glyphs nothing read.
    pub unknown: usize,
}

/// Where a glyph was first seen: its page, place, size and baseline.
#[derive(Clone, Debug, Default, Serialize)]
pub struct GlyphAt {
    pub page: usize,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub dx: f64,
    pub dy: f64,
}

/// A character across the set: one no font names (by its outline's key), or one the glyph library read.
#[derive(Clone, Debug, Default, Serialize)]
pub struct GlyphNote {
    pub key: String,
    /// The character the library read it as ('' for one nothing read).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub char: String,
    pub count: usize,
    pub sheets: Vec<String>,
    pub font: String,
    pub at: GlyphAt,
}

/// A legend entry as the set's reading lists it.
#[derive(Clone, Debug, Default, Serialize)]
pub struct LegendEntry {
    pub li: usize,
    pub name: String,
    pub page: usize,
    pub sheet: String,
    #[serde(rename = "box")]
    pub bx: Rect,
    pub n: usize,
    pub words: Vec<String>,
}

/// What reading a set gives (readSet's result, less what only the screen uses).
#[derive(Clone, Debug, Default)]
pub struct SetResult {
    pub engine: String,
    pub pages: usize,
    pub sheets: Vec<SheetEntry>,
    pub schedules: Vec<Schedule>,
    /// The takeoff's schedules (schedules.js takeoffSchedules).
    pub takeoff_schedules: Value,
    /// The air device types by letter, in the JS object's key order.
    pub air_types: Vec<(String, AirType)>,
    pub plans: Vec<PlanView>,
    pub flags: Vec<String>,
    pub vd_runouts: bool,
    pub spec: Option<Spec>,
    pub legend: Vec<LegendEntry>,
    /// A plotted DXF's layers by id (the drawing's layer names).
    pub layers: std::collections::HashMap<String, String>,
    /// A plotted DXF's outside references.
    pub xrefs: Vec<String>,
    /// The characters no font of the set names (the person teaches them to the glyph library).
    pub unknown_glyphs: Vec<GlyphNote>,
    /// The characters the glyph library read in this set.
    pub library_glyphs: Vec<GlyphNote>,
    /// Every page as read (what a picture of a sheet is drawn from).
    pub page_models: Vec<Page>,
    /// What OCR read, sheet by sheet (none: no sheet needed it, or the set was read without OCR).
    pub ocr: Vec<OcrNote>,
}

impl SetResult {
    /// An air device type by its letter.
    pub fn air_type(&self, letter: &str) -> Option<&AirType> {
        self.air_types.iter().find(|(k, _)| k == letter).map(|(_, t)| t)
    }
    /// The air device types as a map.
    pub fn air_type_map(&self) -> BTreeMap<String, AirType> {
        self.air_types.iter().cloned().collect()
    }
}

static BARE_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+(\.\d+)?[A-Z]?$").unwrap());

const KIND_WORDS: [(&str, &str); 6] = [("demo", "demolition"), ("detail", "details"), ("controls", "controls"), ("piping", "piping"), ("schedule", "schedules"), ("legend", "legend")];
const LAYER_WHY: [(&str, &str); 4] = [("junk", "characters that do not belong in text"), ("junk-lines", "characters that do not belong in text in many of its lines"), ("latin", "letters that stand for others"), ("none", "no words a drawing uses")];

fn kind_word(k: &str) -> &str {
    KIND_WORDS.iter().find(|(a, _)| *a == k).map(|(_, b)| *b).unwrap_or(k)
}

/// Why no plan view of a sheet was read (index.js planWhy), in words that quote nothing of the drawing.
pub fn plan_why(sheet: &Sheet, read: usize) -> String {
    if read > 0 {
        return String::new();
    }
    let vs = &sheet.views;
    let ppf = |v: &almosttakeoff_model::View| v.pt_per_ft.unwrap_or(0.0);
    if sheet.kind != "plan" {
        let kw = kind_word(&sheet.kind);
        if sheet.kind == "other" {
            return if vs.iter().any(|v| ppf(v) != 0.0) { "its title names no kind of sheet the takeoff knows, and none of its drawings is titled as a plan".into() } else { "its title names no kind of sheet the takeoff knows, and no drawing on it has a scale read".into() };
        }
        let plan_on = vs.iter().any(|v| titled_as_plan(&v.title) || (ppf(v) >= 8.9 && ppf(v) <= 36.1));
        return if plan_on { format!("its title reads as a {kw} sheet's, so the plan on it was not read") } else { String::new() };
    }
    if vs.is_empty() {
        return "no drawing title was found on it, and no scale in its title block".into();
    }
    if !vs.iter().any(|v| ppf(v) != 0.0) {
        return "no scale was read under its drawings' titles, nor in its title block".into();
    }
    if sheet.mixed && !vs.iter().any(|v| ppf(v) != 0.0 && titled_as_plan(&v.title)) {
        return "its title names schedules or details too, and none of its drawings with a scale is titled as a plan".into();
    }
    "its drawings' scales are not a plan's (1/8\" to 1/4\", an enlarged plan to 1/2\")".into()
}

/// A ruled table of the reading layer (grid.js) as the legend reader takes it.
pub fn legend_table(t: &almosttakeoff_schedules::grid::Table) -> Table {
    Table { cells: t.cells.iter().map(|c| Cell { r0: c.r0, r1: c.r1, x0: c.x0, y0: c.y0, x1: c.x1, y1: c.y1, text: c.text.clone() }).collect(), row_y: t.row_y.clone() }
}

fn frame_of(p: &Page) -> Frame {
    let pg = &p.pg;
    let shown = if pg.shown == [0.0; 6] { [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] } else { pg.shown };
    Frame { rotate: pg.rotate, shown, user_view: if pg.user_view == [0.0; 4] { pg.view } else { pg.user_view } }
}

/// Reads a drawing set from its PDF.
pub fn read_pdf(bytes: &[u8], lib: Option<&dyn GlyphLib>) -> Result<SetResult, String> {
    let set = read_set(bytes, lib).map_err(|e| e.to_string())?;
    Ok(from_set_read(set))
}

/// What OCR read on a sheet.
#[derive(Clone, Debug, Default, Serialize)]
pub struct OcrNote {
    pub n: usize,
    /// 'scan', 'lines', or 'broken' (the places of a text layer that does not match the letters drawn).
    pub why: String,
    /// OCR read it.
    pub done: bool,
    /// The words it read, and how many of them under OCR_SURE (readings to check).
    pub words: usize,
    pub low: usize,
    /// Only its title block was read: the takeoff never reads that kind of sheet.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub head: bool,
    /// The turn (degrees) OCR found the sheet reads upright at, when its text could not tell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<f64>,
    /// Why OCR could not read it (empty when there was no OCR reader to ask).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
}

static SCHEDULES_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bSCHEDULES?\b").unwrap());

/// Reads a drawing set from its PDF, its sheets whose text no font names (stroke text, scans, a broken text layer's
/// places) read by OCR.
pub fn read_pdf_ocr(bytes: &[u8], lib: Option<&dyn GlyphLib>, reader: Option<&dyn ocr::Ocr>) -> Result<SetResult, String> {
    let set = read_set(bytes, lib).map_err(|e| e.to_string())?;
    Ok(from_set_read_ocr(bytes, set, reader, None))
}

/// A set the reading layer read from this PDF, its sheets whose text no font names read by OCR (reader None: they are
/// said to need it), read on as [`from_set_read`] reads it. kept: a folder where what OCR read is kept, so the same set
/// is not read again (None: not kept).
pub fn from_set_read_ocr(bytes: &[u8], mut set: SetRead, reader: Option<&dyn ocr::Ocr>, kept: Option<&std::path::Path>) -> SetResult {
    let cache = kept.map(|d| ocr::OcrCache::new(d, bytes));
    let notes = ocr_set(bytes, &mut set, reader, cache.as_ref());
    from_set_read_notes(set, notes)
}

/// OCR on the set's pages that need it (the JS reading layer's order): a page whose text no font names read whole (its
/// title block first, its way up found when its text could not tell), a page with a broken or suspect text layer read
/// where that layer is drawn; their words as glyphs, text strokes marked, words and sheet read again, and the set's
/// schedules read again.
fn ocr_set(bytes: &[u8], set: &mut SetRead, reader: Option<&dyn ocr::Ocr>, cache: Option<&ocr::OcrCache>) -> Vec<OcrNote> {
    let mut notes = vec![];
    let n_pages = set.pages.len();
    let plans = set.plans.clone();
    // (the PDF drawn by OCR's renderer, and opened again by the reader for a new sheet's pictures: each only once)
    let mut doc: Option<Option<hayro::hayro_syntax::Pdf>> = None;
    let mut pdf: Option<Option<almosttakeoff_pdfread::PdfSet>> = None;
    for p in set.pages.iter_mut() {
        let need = ocr::needs_ocr(&p.pg);
        let layer = need.is_none() && !p.layer_fonts.is_empty();
        if need.is_none() && !layer {
            continue;
        }
        let why = need.unwrap_or("broken");
        let mut note = OcrNote { n: p.n, why: why.into(), ..Default::default() };
        let Some(ocr_reader) = reader else {
            // (no reader: a scan or stroke text needs OCR; a broken layer's sheet too - a suspect one only, nothing)
            if need.is_some() || p.layer_fonts.iter().any(|f| f.broken) {
                notes.push(note);
            }
            continue;
        };
        let v = p.pg.view;
        let scale = ocr::ocr_scale(v[2] - v[0], v[3] - v[1]);
        let d = doc.get_or_insert_with(|| hayro::hayro_syntax::Pdf::new(bytes.to_vec()).ok());
        let pic = match d.as_ref().and_then(|d| ocr::render_page(d, p.n, &p.pg, scale)) {
            Some(g) => g,
            None => ocr::draw_page(&p.pg, scale, &[]),
        };
        // (text drawn as lines: its strokes a little bolder, as a pen plots them)
        let pic = if why == "lines" { pic.thickened(((scale * 0.35).round() as usize).min(1)) } else { pic };
        let rd = ocr::Reader::new(ocr_reader, cache, p.n);
        if layer {
            match ocr::layer_read(&mut p.pg, &p.layer_fonts.clone(), &pic, &rd) {
                Err(e) => {
                    note.error = e;
                    notes.push(note);
                }
                Ok(l) if !l.read.is_empty() => {
                    note.done = true;
                    note.words = l.words.len();
                    note.low = l.words.iter().filter(|w| w.conf < ocr::OCR_SURE).count();
                    notes.push(note);
                }
                Ok(_) => continue,
            }
        } else {
            // (never the only sheet of a set - there is nothing else to read - nor a sheet with a plan marked on it)
            let marked = plans.get(&p.n).is_some_and(|l| !l.is_empty());
            let opts = ocr::PageOpts { head: n_pages > 1 && !marked, orient: p.text_turn.is_none() };
            match ocr::ocr_page(&mut p.pg, pic, &rd, opts) {
                Err(e) => note.error = e,
                Ok(read) => {
                    note.done = true;
                    note.words = read.read.len();
                    note.low = read.low.len();
                    note.head = read.head;
                    note.turn = (read.turn > 0).then(|| 90.0 * read.turn as f64);
                    let add = ocr::ocr_glyphs(&read.kept, &p.pg.glyphs);
                    p.pg.glyphs.extend(add);
                    if why == "lines" && !read.head {
                        ocr::mark_text_strokes(&mut p.pg, &read.read);
                    }
                }
            }
            notes.push(note);
        }
        let (words, lines) = almosttakeoff_words::build_words(&p.pg.glyphs, almosttakeoff_words::WordOpts::default());
        p.sheet = almosttakeoff_setread::with_plans(almosttakeoff_sheets::read_sheet(&p.pg, &words, &lines), plans.get(&p.n));
        p.sched_title = p.sched_title || lines.iter().any(|l| SCHEDULES_WORD.is_match(&l.t));
        // (a sheet OCR found to be a schedule or legend: the lines its pictures draw, for its ruled tables)
        if !p.pg.images.is_empty() && p.pg.rsegs.is_none() && (p.sheet.kind == "schedule" || p.sheet.kind == "legend" || p.sched_title) {
            let d = pdf.get_or_insert_with(|| almosttakeoff_pdfread::PdfSet::open(bytes).ok());
            if let Some(d) = d.as_mut() {
                if let Some(r) = d.read_page_full(p.n) {
                    p.pg.rsegs = Some(d.raster_segs(&r.images));
                }
            }
        }
        p.words = words;
        p.lines = lines;
    }
    if notes.iter().any(|o| o.done) {
        // the schedules again, as the reading layer orders them: schedule sheets first, then the plan and legend sheets
        let keep = |p: &Page| ["plan", "schedule", "legend"].contains(&p.sheet.kind.as_str()) || (p.sheet.kind == "other" && p.sched_title);
        let mut order: Vec<&Page> = set.pages.iter().filter(|p| keep(p)).collect();
        order.sort_by_key(|p| (p.sheet.kind != "schedule", p.n));
        set.schedules = order.into_iter().filter(|p| !(p.sheet.kind == "plan" && p.pg.segs.len() > 60000)).flat_map(almosttakeoff_setread::page_schedules).collect();
    }
    notes
}

/// The flags of what OCR read and could not read (index.js, after the text layer's and the turned sheets').
fn ocr_flags(sheets: &[SheetEntry], notes: &[OcrNote]) -> Vec<String> {
    let name = |n: usize| sheets.iter().find(|s| s.n == n).map(|s| if s.sheet.number.is_empty() { format!("p{n}") } else { s.sheet.number.clone() }).unwrap_or_else(|| format!("p{n}"));
    let ocr_why = |w: &str| match w {
        "scan" => "a scan",
        "lines" => "text drawn as lines",
        "outlines" => "text drawn as outlines",
        _ => "text no font names",
    };
    let mut flags = vec![];
    let read: Vec<&OcrNote> = notes.iter().filter(|o| o.done && !o.head && o.why != "broken").collect();
    if !read.is_empty() {
        let (words, low): (usize, usize) = read.iter().fold((0, 0), |a, o| (a.0 + o.words, a.1 + o.low));
        let mut why: Vec<&str> = vec![];
        for o in &read {
            if !why.contains(&ocr_why(&o.why)) {
                why.push(ocr_why(&o.why));
            }
        }
        flags.push(format!("OCR read the text of {} ({}): {words} word{}{}.", read.iter().map(|o| name(o.n)).collect::<Vec<_>>().join(", "), why.join(", "), if words == 1 { "" } else { "s" }, if low > 0 { format!(", {low} of them under {}% sure - what uses them is to check", ocr::OCR_SURE) } else { String::new() }));
    }
    let heads: Vec<String> = notes.iter().filter(|o| o.done && o.head).map(|o| format!("{} ({})", name(o.n), kind_word(&sheets.iter().find(|s| s.n == o.n).map(|s| s.sheet.kind.clone()).unwrap_or_default()))).collect();
    if !heads.is_empty() {
        flags.push(format!("OCR read only the title block of {}: the takeoff does not read {}.", heads.join(", "), if heads.len() == 1 { "that kind of sheet" } else { "those kinds of sheet" }));
    }
    let scans: Vec<String> = read.iter().filter(|o| o.why == "scan").map(|o| name(o.n)).collect();
    if !scans.is_empty() {
        let one = scans.len() == 1;
        flags.push(format!("{} {}: {} words are read - the sheet number and title, and on a plan view the room names and numbers - and {} schedules, their rules read from the picture. Air devices and duct runs are found from a drawing's lines, which a scanned picture does not have: take those off by hand, or ask for the vector PDF.", scans.join(", "), if one { "is a scan" } else { "are scans" }, if one { "its" } else { "their" }, if one { "its" } else { "their" }));
    }
    let failed: Vec<String> = notes.iter().filter(|o| !o.done && !o.error.is_empty() && o.why != "broken").map(|o| name(o.n)).collect();
    if !failed.is_empty() {
        flags.push(format!("OCR could not read {}: {}.", failed.join(", "), notes.iter().find(|o| !o.error.is_empty()).map(|o| o.error.clone()).unwrap_or_default()));
    }
    let lined: Vec<String> = notes.iter().filter(|o| !o.done && o.error.is_empty() && o.why != "broken").map(|o| name(o.n)).collect();
    if !lined.is_empty() {
        flags.push(format!("Text no font names on {} (a scan, or text drawn as lines): those sheets need OCR, which runs in the AlmostTakeoff tab.", lined.join(", ")));
    }
    flags
}

/// A set read by the reading layer, read on: its legend, its plan views, its flags.
pub fn from_set_read(set: SetRead) -> SetResult {
    from_set_read_notes(set, vec![])
}

/// A set read on (from_set_read), with what OCR read and could not read on its sheets.
fn from_set_read_notes(set: SetRead, notes: Vec<OcrNote>) -> SetResult {
    let SetRead { pages, schedules, layers, xrefs, .. } = set;
    let n_pages = pages.len();
    let sheets: Vec<SheetEntry> = pages
        .iter()
        .map(|p| SheetEntry { n: p.n, sheet: p.sheet.clone(), fonts: p.fonts.clone(), w: p.pg.view[2] - p.pg.view[0], h: p.pg.view[3] - p.pg.view[1], frame: frame_of(p), turned: p.pg.turn.filter(|t| *t != 0.0), layer: p.pg.layer.clone(), plan_why: String::new(), unknown: p.pg.glyphs.iter().filter(|g| g.ch == "\u{fffd}").count() })
        .collect();
    let (unknown_glyphs, library_glyphs) = glyph_notes(&pages);
    let page_models = pages.clone();
    let keep = |p: &Page| ["plan", "schedule", "legend"].contains(&p.sheet.kind.as_str()) || (p.sheet.kind == "other" && p.sched_title);
    let kept: Vec<Page> = pages.into_iter().filter(keep).collect();
    let air_types = air_types_in_order(&schedules);
    let vav_rows: Vec<&almosttakeoff_model::Row> = schedules.iter().filter(|s| s.kind == "vav").flat_map(|s| s.rows.iter()).collect();
    let num = |r: &almosttakeoff_model::Row, k: &str| r.values.get(k).and_then(|v| v.as_f64());
    let set_pages = SetPages {
        set: String::new(),
        engine: ENGINE_VERSION.into(),
        page_count: n_pages,
        air_types: air_types.iter().cloned().collect(),
        vav_tags: vav_rows.iter().map(|r| r.tag.clone()).collect(),
        vav_inlets: vav_rows.iter().map(|r| (r.tag.clone(), num(r, "inlet_dia_in"))).collect(),
        vav_hot: vav_rows.iter().filter_map(|r| num(r, "hot_inlet_dia_in").filter(|v| *v > 0.0).map(|v| (r.tag.clone(), v))).collect(),
        equip_tags: schedules.iter().filter(|s| ["fan", "rtu", "heater", "fcu", "uv", "split"].contains(&s.kind.as_str())).flat_map(|s| s.rows.iter().map(|r| r.tag.clone())).filter(|t| !BARE_NUMBER.is_match(t.trim())).collect(),
        plan_views: vec![],
        vd_runouts: false,
        pages: kept,
        schedules,
    };
    // the legend sheets' symbols as templates
    let mut legend: Vec<(Template, usize, String)> = vec![];
    for p in set_pages.pages.iter().filter(|p| p.sheet.kind == "legend") {
        let tables: Vec<Table> = page_tables(&p.pg, None).iter().map(legend_table).collect();
        for mut e in read_legend(p, &tables) {
            e.li = legend.len();
            legend.push((e, p.n, p.sheet.number.clone()));
        }
    }
    let mut plans = read_plans(&set_pages);
    // the legend's symbols drawn on each view: the page searched once, over all its plan views together (the duct pen
    // its first view read), each view taking the finds inside it
    if !legend.is_empty() {
        let templates: Vec<Template> = legend.iter().map(|e| e.0.clone()).collect();
        let mut by_page: BTreeMap<usize, Vec<Found>> = BTreeMap::new();
        for i in 0..plans.len() {
            let n = plans[i].page;
            if !by_page.contains_key(&n) {
                let page = set_pages.page(n).unwrap();
                let boxes: Vec<Rect> = page.sheet.views.iter().filter(|v| default_plan_view(page, v)).map(|v| [v.x0, v.y0, v.x1, v.y1]).collect();
                let region = [boxes.iter().map(|r| r[0]).fold(f64::INFINITY, f64::min), boxes.iter().map(|r| r[1]).fold(f64::INFINITY, f64::min), boxes.iter().map(|r| r[2]).fold(f64::NEG_INFINITY, f64::max), boxes.iter().map(|r| r[3]).fold(f64::NEG_INFINITY, f64::max)];
                by_page.insert(n, find_symbols(page, &templates, Some(region), plans[i].duct_width));
            }
            let r = plans[i].region;
            plans[i].symbols = by_page[&n].iter().filter(|f| f.at[0] >= r[0] && f.at[0] <= r[2] && f.at[1] >= r[1] && f.at[1] <= r[3]).cloned().collect();
        }
    }
    let mut sheets = sheets;
    for s in sheets.iter_mut() {
        s.plan_why = if notes.iter().any(|o| o.n == s.n && o.done && o.head) && s.sheet.kind != "plan" && !plans.iter().any(|p| p.page == s.n) {
            format!("OCR read its title block alone: the title reads as a {} sheet's, so the rest of it was not read", kind_word(&s.sheet.kind))
        } else {
            plan_why(&s.sheet, plans.iter().filter(|p| p.page == s.n).count())
        };
    }
    // what the set's notes and sheets tell: first, the plans read as the reviewer marked them (Read a Duct Plan)
    let mut flags: Vec<String> = vec![];
    let marked: Vec<String> = plans.iter().filter(|pl| pl.manual).map(|pl| format!("{} {} at {}", if pl.sheet.is_empty() { format!("p{}", pl.page) } else { pl.sheet.clone() }, pl.view, pl.scale)).collect();
    if !marked.is_empty() {
        flags.push(format!("Read as you marked {} (Read a Duct Plan): {}.", if marked.len() == 1 { "it" } else { "them" }, marked.join("; ")));
    }
    let texts: Vec<String> = set_pages.pages.iter().map(|p| p.lines.iter().map(|l| l.t.as_str()).collect::<Vec<_>>().join(" ")).collect();
    let vd_runouts = dampers_in_runouts(&texts);
    if vd_runouts {
        flags.push("The notes ask for a volume damper in every runout: each diffuser's runout gets one.".into());
    }
    let spec = duct_spec(&texts);
    if let Some(sp) = &spec {
        match sp.clear_inside {
            Some(true) => flags.push("The notes say the duct sizes shown are clear inside: in AlmostCAD a lined duct is made bigger by its liner on every side.".into()),
            Some(false) => flags.push("The notes say the duct sizes shown are sheet metal sizes: a lined duct is made as drawn.".into()),
            None => {}
        }
        if let Some(l) = sp.liner_in {
            flags.push(format!("The notes give the duct liner as {}\" thick.", js_num(l)));
        }
    }
    if !set_pages.schedules.iter().any(|s| s.kind == "air_device") {
        flags.push("No air device schedule was found: devices are counted by their tags only.".into());
    }
    let name = |s: &SheetEntry| if s.sheet.number.is_empty() { format!("p{}", s.n) } else { s.sheet.number.clone() };
    let from_block: Vec<&SheetEntry> = sheets.iter().filter(|s| s.sheet.views.iter().any(|v| v.scale_from.as_deref() == Some("title block"))).collect();
    if !from_block.is_empty() {
        let list: Vec<String> = from_block.iter().map(|s| format!("{} ({})", name(s), s.sheet.views.iter().find(|v| v.scale_from.as_deref().is_some_and(|x| !x.is_empty())).map(|v| v.scale.as_str()).unwrap_or(""))).collect();
        flags.push(format!("{}: no scale is written under the drawing, so {} read at the title block's scale.", list.join(", "), if from_block.len() == 1 { "it was" } else { "they were" }));
    }
    // a plotted DXF: the drawings it points at and does not hold (the JS engine says to bind them "in" the program;
    // here into the DWG, the program named only with its file type)
    let mut outside: Vec<String> = vec![];
    for x in &xrefs {
        let b = x.rsplit(['/', '\\']).next().unwrap_or(x).to_string();
        if !outside.contains(&b) {
            outside.push(b);
        }
    }
    if !outside.is_empty() {
        let one = outside.len() == 1;
        flags.push(format!("The drawing points at {} it does not hold ({}): what {} - often the plan itself, the architecture or the title block - is not on these sheets. Bind them into the AutoCAD DWG, or open them as DXF too.", if one { "another drawing".to_string() } else { format!("{} other drawings", outside.len()) }, outside.join(", "), if one { "it holds" } else { "they hold" }));
    }
    let wrong = |f: &FontRead| f.extra.get("wrongMap").and_then(|v| v.as_bool()).unwrap_or(false);
    let dead = sheets.iter().filter(|s| s.fonts.iter().any(|f| f.mode == "glyph" && !wrong(f))).count();
    if dead > 0 {
        flags.push(format!("{dead} sheet{} had text with no character map: read from the fonts' glyphs.", if dead == 1 { "" } else { "s" }));
    }
    let wrong_maps: Vec<String> = sheets.iter().filter(|s| s.fonts.iter().any(wrong)).map(name).collect();
    if !wrong_maps.is_empty() {
        flags.push(format!("{}: the character map of {} text does not match the letters drawn: read from the fonts' own glyphs.", wrong_maps.join(", "), if wrong_maps.len() == 1 { "its" } else { "their" }));
    }
    for s in &sheets {
        let Some(layer) = &s.layer else { continue };
        let read: Vec<&str> = layer["read"].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).collect()).unwrap_or_default();
        let fl: Vec<&Value> = layer["fonts"].as_array().map(|a| a.iter().filter(|f| f["broken"].as_bool() == Some(true) || f["name"].as_str().is_some_and(|n| read.contains(&n))).collect()).unwrap_or_default();
        if fl.is_empty() {
            continue;
        }
        let mut why: Vec<String> = vec![];
        for f in &fl {
            let w = f["why"].as_str().unwrap_or("");
            let w = LAYER_WHY.iter().find(|(a, _)| *a == w).map(|(_, b)| b.to_string()).unwrap_or_else(|| w.to_string());
            if !why.contains(&w) {
                why.push(w);
            }
        }
        let inv = if fl.iter().all(|f| f["inv"].as_bool() == Some(true)) { "invisible text layer" } else { "text layer" };
        let by = match notes.iter().find(|o| o.n == s.n) {
            Some(o) if o.done && o.why == "broken" => format!("its places read by OCR: {} word{}{}", o.words, if o.words == 1 { "" } else { "s" }, if o.low > 0 { format!(", {} of them under {}% sure - what uses them is to check", o.low, ocr::OCR_SURE) } else { String::new() }),
            Some(o) if o.done => "the sheet read by OCR".into(),
            Some(o) if !o.error.is_empty() => format!("OCR could not read it ({})", o.error),
            _ => "it needs OCR, which runs in the AlmostTakeoff tab".into(),
        };
        flags.push(format!("{}: its {inv} does not match the letters drawn ({}): set aside, {by}.", name(s), why.join("; ")));
    }
    for (t, word) in [(90.0, "its text running up the page"), (180.0, "upside down"), (270.0, "its text running down the page")] {
        let at: Vec<String> = sheets.iter().filter(|s| s.turned == Some(t)).map(name).collect();
        if !at.is_empty() {
            flags.push(format!("{} {} drawn turned on the page ({word}): read the right way up.", at.join(", "), if at.len() == 1 { "is" } else { "are" }));
        }
    }
    flags.extend(ocr_flags(&sheets, &notes));
    let SetPages { pages: kept, schedules, .. } = set_pages;
    drop(kept);
    SetResult {
        engine: ENGINE_VERSION.into(),
        pages: n_pages,
        sheets,
        takeoff_schedules: takeoff_schedules(&schedules),
        schedules,
        air_types,
        plans,
        flags,
        vd_runouts,
        spec,
        legend: legend.into_iter().map(|(e, page, sheet)| LegendEntry { li: e.li, name: e.name, page, sheet, bx: e.bx, n: e.n, words: e.words }).collect(),
        layers,
        xrefs,
        unknown_glyphs,
        library_glyphs,
        page_models,
        ocr: notes,
    }
}

/// The characters no font names and those the glyph library read, across the set's pages in page order (readSet's
/// unknownGlyphs and libraryGlyphs): each with how often, on which sheets, in which font, where first.
pub fn glyph_notes(pages: &[Page]) -> (Vec<GlyphNote>, Vec<GlyphNote>) {
    let (mut unk, mut lib): (Vec<GlyphNote>, Vec<GlyphNote>) = (vec![], vec![]);
    let mut order: Vec<&Page> = pages.iter().collect();
    order.sort_by_key(|p| p.n);
    for p in order {
        let sheet = if p.sheet.number.is_empty() { format!("p{}", p.n) } else { p.sheet.number.clone() };
        let font = |f: &str| p.pg.fonts.get(f).map(|x| x.name.clone()).unwrap_or_default();
        // (per page first, as readSet's notes are, then into the set's)
        let (mut pu, mut pl): (Vec<GlyphNote>, Vec<GlyphNote>) = (vec![], vec![]);
        for g in &p.pg.glyphs {
            let at = GlyphAt { page: p.n, x: g.x, y: g.y, size: g.size, dx: g.dx, dy: g.dy };
            if let Some(k) = g.lib.as_ref().filter(|_| g.ch != "\u{fffd}") {
                match pl.iter_mut().find(|u| &u.key == k) {
                    Some(u) => u.count += 1,
                    None => pl.push(GlyphNote { key: k.clone(), char: g.ch.clone(), count: 1, sheets: vec![], font: font(&g.f), at }),
                }
                continue;
            }
            let Some(k) = g.key.as_ref().filter(|_| g.ch == "\u{fffd}") else { continue };
            match pu.iter_mut().find(|u| &u.key == k) {
                Some(u) => u.count += 1,
                None => pu.push(GlyphNote { key: k.clone(), char: String::new(), count: 1, sheets: vec![], font: font(&g.f), at }),
            }
        }
        for (into, from) in [(&mut lib, pl), (&mut unk, pu)] {
            for v in from {
                match into.iter_mut().find(|u| u.key == v.key) {
                    Some(u) => {
                        u.count += v.count;
                        if !u.sheets.contains(&sheet) {
                            u.sheets.push(sheet.clone());
                        }
                    }
                    None => into.push(GlyphNote { sheets: vec![sheet.clone()], ..v }),
                }
            }
        }
    }
    (unk, lib)
}

/// A number as JS writes it (an integer with no point).
pub fn js_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}
