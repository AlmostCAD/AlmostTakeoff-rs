//! A set opened in the window: its sheets as the list shows them (each with the frame it is drawn in), the PDF they
//! are drawn from, the reading, the review's lists and the review itself (kept beside the set, or in the app's data
//! folder when the set's folder cannot be written), and what the window exports from it.

use almosttakeoff_exports::{designs_of, for_almostcad, sheet_design, takeoff_csv, takeoff_tables};
use almosttakeoff_pipeline::{from_set_read_ocr, ocr::{AskOcr, Ocr, OcrAsk, TessWord, Tesseract}, SetResult, ENGINE_VERSION};
use std::collections::HashMap;
use almosttakeoff_review::answers::sheet_choices;
use almosttakeoff_review::automation::pretty;
use almosttakeoff_review::model::build_model_with;
use almosttakeoff_review::{effective, review_path, History, Model, Review, Row, Status};
use almosttakeoff_fonts::{library::GlyphStore, GlyphLib};
use almosttakeoff_takeoff::Format;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

type M = [f64; 6];

fn mul(m: &M, n: &M) -> M {
    [m[0] * n[0] + m[2] * n[1], m[1] * n[0] + m[3] * n[1], m[0] * n[2] + m[2] * n[3], m[1] * n[2] + m[3] * n[3], m[0] * n[4] + m[2] * n[5] + m[4], m[1] * n[4] + m[3] * n[5] + m[5]]
}

fn invert(m: &M) -> M {
    let det = m[0] * m[3] - m[1] * m[2];
    let det = if det == 0.0 { 1.0 } else { det };
    [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det, (m[2] * m[5] - m[3] * m[4]) / det, (m[1] * m[4] - m[0] * m[5]) / det]
}

/// The page shown as a PDF viewer shows it (its /Rotate applied): the matrix from user space and the box.
fn display_frame(user: [f64; 4], rotate: f64) -> (M, [f64; 4]) {
    let [x0, y0, x1, y1] = user;
    match (((rotate.round() as i64) % 360) + 360) % 360 {
        90 => ([0.0, -1.0, 1.0, 0.0, -y0, x1], [0.0, 0.0, y1 - y0, x1 - x0]),
        180 => ([-1.0, 0.0, 0.0, -1.0, x1, y1], [0.0, 0.0, x1 - x0, y1 - y0]),
        270 => ([0.0, 1.0, -1.0, 0.0, y1, -x0], [0.0, 0.0, y1 - y0, x1 - x0]),
        _ => ([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], user),
    }
}

/// A file's name from its path, whichever way its folders are written: the web build is handed a PC's path
/// ("D:\\jobs\\Set.pdf"), which a browser's paths do not split at a backslash.
pub fn file_name_of(path: &Path) -> String {
    let p = path.to_string_lossy();
    p.rsplit(['/', '\\']).next().unwrap_or_default().to_string()
}

/// A sheet as the sheet list shows it, with the frame it is drawn in.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetItem {
    /// The page (1 up).
    pub n: usize,
    pub number: String,
    pub title: String,
    /// 'plan', 'schedule', ...
    pub kind: String,
    /// The page as it is drawn (its /Rotate applied; PDF points, y up): x0, y0, x1, y1.
    pub page: [f64; 4],
    /// From the reading's sheet points (the sheet read upright, a turned drawing turned back) to the page as drawn.
    pub to_page: [f64; 6],
    /// The sheet drawn turned on its page (clockwise degrees; its reading is upright).
    pub turned: f64,
    /// Why no plan view of a plan sheet was read.
    pub plan_why: String,
}

impl SheetItem {
    /// The kind in plain words.
    pub fn kind_word(&self) -> &'static str {
        match self.kind.as_str() {
            "plan" => "Plan",
            "schedule" => "Schedules",
            "legend" => "Legend",
            "detail" => "Details",
            "demo" => "Demolition",
            "piping" => "Piping",
            "controls" => "Controls",
            "cover" => "Cover",
            _ => "Other",
        }
    }

    pub fn width(&self) -> f64 {
        self.page[2] - self.page[0]
    }

    pub fn height(&self) -> f64 {
        self.page[3] - self.page[1]
    }

    /// A point of the reading (sheet points) on the page as drawn.
    pub fn on_page(&self, p: [f64; 2]) -> [f64; 2] {
        let m = &self.to_page;
        [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
    }

    /// A point on the page as drawn back in the reading's sheet points (where a click on the sheet lands).
    pub fn from_page(&self, p: [f64; 2]) -> [f64; 2] {
        let m = invert(&self.to_page);
        [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
    }

    /// A box of the reading on the page as drawn.
    pub fn box_on_page(&self, b: [f64; 4]) -> [f64; 4] {
        let pts = [self.on_page([b[0], b[1]]), self.on_page([b[2], b[1]]), self.on_page([b[0], b[3]]), self.on_page([b[2], b[3]])];
        let xs = pts.iter().map(|p| p[0]);
        let ys = pts.iter().map(|p| p[1]);
        [xs.clone().fold(f64::INFINITY, f64::min), ys.clone().fold(f64::INFINITY, f64::min), xs.fold(f64::NEG_INFINITY, f64::max), ys.fold(f64::NEG_INFINITY, f64::max)]
    }
}

/// What the window exports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Export {
    /// The shown sheet's takeoff as AlmostCAD TAKEOFF opens it (.takeoff.json).
    AlmostCad,
    /// The takeoff list as CSV.
    Csv,
    /// The takeoff as tables, in JSON (what the CSV lists).
    TablesJson,
    /// What changed since an earlier set, as CSV (after Compare With Earlier Set).
    Changes,
}

impl Export {
    pub const ALL: [Export; 3] = [Export::AlmostCad, Export::Csv, Export::TablesJson];

    /// The button's words.
    pub fn word(self) -> &'static str {
        match self {
            Export::AlmostCad => "Export for AlmostCAD",
            Export::Csv => "Export CSV",
            Export::TablesJson => "Export takeoff JSON",
            Export::Changes => "Export Changes CSV",
        }
    }

    /// The file's extension.
    pub fn ext(self) -> &'static str {
        match self {
            Export::Csv | Export::Changes => "csv",
            _ => "json",
        }
    }
}

/// A 64-bit FNV-1a of the set's bytes: its review's name in the app's data folder.
pub fn set_hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The engine string a review names the reading it was made on with (the review crate's: a review of another
/// engine's reading drops its duct runs' items).
pub fn engine() -> String {
    format!("AlmostTakeoff {ENGINE_VERSION}")
}

/// The OCR program the window reads scans and stroke text with: Tesseract beside the program, named by
/// ALMOSTTAKEOFF_TESSERACT or on the PATH. None in a browser (no program to run there): the set's flags then say which
/// sheets need OCR.
fn ocr_reader() -> Option<Tesseract> {
    #[cfg(target_arch = "wasm32")]
    return None;
    #[cfg(not(target_arch = "wasm32"))]
    Tesseract::find()
}

/// A set being read a sheet at a time: on the web the window reads a few sheets a frame (no threads there).
pub struct Loading {
    name: String,
    path: PathBuf,
    fallback: Option<PathBuf>,
    /// The review handed in with the set (the web: the hub keeps it beside the set).
    review: Option<String>,
    /// Where OCR keeps what it read (the app's data folder's `ocr`), when there is one.
    ocr_dir: Option<PathBuf>,
    /// Being read a sheet at a time; then read (`opened`).
    opening: Option<almosttakeoff_takeoff::Opening<'static>>,
    opened: Option<almosttakeoff_takeoff::Opened>,
    /// OCR asked of a host (the web window: the hub runs Tesseract): what it answered so far, by picture.
    answers: HashMap<String, Vec<TessWord>>,
    /// Why the host's OCR could not read (every read not answered fails with these words).
    ocr_failed: Option<String>,
    /// The rounds of asking so far.
    rounds: usize,
    /// The set read on with the host's answers, once a round asked for nothing more.
    result: Option<SetResult>,
    /// How a sheet that needs OCR is said to need it when no OCR runs here (the end of the set's note).
    missing: String,
    /// The file's own bytes when they are not the PDF the sheets are drawn from (a DXF): kept for Read Again.
    source: Option<Arc<Vec<u8>>>,
}

/// The end of the reading's note for sheets that need OCR, written for the program that read them before (the words
/// the window puts there say where OCR runs, or cannot, for this one).
const OCR_RUNS_THERE: &str = "which runs in the AlmostTakeoff tab";

/// The most rounds of asking a host for OCR (each round asks what the last one's answers led to: a page's title block,
/// its way up, its tiles, its cells...): more means something keeps asking anew, and the reading goes on without.
pub const OCR_ROUNDS_MAX: usize = 16;

impl Loading {
    /// A set's bytes opened (nothing read yet). path: where it is (its name only, on the web); data: the app's data
    /// folder; review: the review's text kept with the set, when the caller has it.
    pub fn new(path: &Path, bytes: Vec<u8>, data: Option<&Path>, review: Option<String>) -> Result<Loading, String> {
        Loading::new_with(path, bytes, data, review, None)
    }

    /// The same, read through a glyph library (the characters a person taught read the glyphs no font names).
    pub fn new_with(path: &Path, bytes: Vec<u8>, data: Option<&Path>, review: Option<String>, lib: Option<&'static GlyphStore>) -> Result<Loading, String> {
        let name = file_name_of(path);
        let fallback = data.map(|d| d.join("reviews").join(format!("{}.review.json", set_hash(&bytes))));
        let source = (!bytes.starts_with(b"%PDF")).then(|| Arc::new(bytes.clone()));
        // the review kept for the set (handed in, else beside it, else in the data folder): the plans marked on its
        // sheets (Read a Duct Plan) are read as marked
        let review = review.or_else(|| [Some(review_path(path)), fallback.clone()].into_iter().flatten().find_map(|p| std::fs::read_to_string(p).ok()));
        let plans = review.as_deref().map(almosttakeoff_review::plans_in).unwrap_or_default();
        let opening = almosttakeoff_takeoff::Opening::with_plans(bytes, lib.map(|l| l as &dyn GlyphLib), plans).map_err(|e| e.to_string())?;
        Ok(Loading { name, path: path.to_path_buf(), fallback, review, ocr_dir: data.map(|d| d.join("ocr")), opening: Some(opening), opened: None, answers: HashMap::new(), ocr_failed: None, rounds: 0, result: None, missing: crate::app::OCR_MISSING.into(), source })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// How a sheet that needs OCR is said to need it when no OCR runs here ("which needs ..."): the end of the note.
    pub fn ocr_missing(mut self, words: &str) -> Loading {
        self.missing = words.to_string();
        self
    }

    pub fn total(&self) -> usize {
        self.opening.as_ref().map(|o| o.total()).unwrap_or_else(|| self.opened.as_ref().map(|o| o.read.pages.len()).unwrap_or(0))
    }

    /// Reads one more sheet. -> (done, total), or None when every sheet is read.
    pub fn step(&mut self) -> Option<(usize, usize)> {
        if let Some(o) = self.opening.as_mut() {
            if let Some(p) = o.step() {
                return Some(p);
            }
        }
        self.read_through();
        None
    }

    /// Every sheet read (the sheets not read yet, read now).
    fn read_through(&mut self) {
        if let Some(o) = self.opening.take() {
            self.opened = Some(o.finish());
        }
    }

    /// One round of OCR asked of a host: the set read on with the answers so far. -> the pictures the reading still needs
    /// read (none: the set is read, and `finish` gives it). Called again once those are answered (`ocr_answered`).
    pub fn ocr_asks(&mut self) -> Vec<OcrAsk> {
        self.read_through();
        if self.result.is_some() {
            return vec![];
        }
        if self.rounds >= OCR_ROUNDS_MAX && self.ocr_failed.is_none() {
            self.ocr_failed = Some("OCR kept asking for more: the reading went on without it".into());
        }
        let Some(o) = self.opened.as_ref() else { return vec![] };
        let ask = AskOcr::new(&self.answers, self.ocr_failed.clone());
        let result = from_set_read_ocr(&o.pdf, o.read.clone(), Some(&ask as &dyn Ocr), None);
        let asked = ask.asked();
        self.rounds += 1;
        if asked.is_empty() {
            self.result = Some(result);
        }
        asked
    }

    /// The host's answers: each picture's words, by its key (`OcrAsk::key`).
    pub fn ocr_answered(&mut self, answers: impl IntoIterator<Item = (String, Vec<TessWord>)>) {
        self.answers.extend(answers);
    }

    /// The host could not read: the next round reads on without OCR, its notes saying why.
    pub fn ocr_failed(&mut self, why: &str) {
        self.ocr_failed = Some(why.to_string());
    }

    /// How many rounds of asking so far.
    pub fn ocr_rounds(&self) -> usize {
        self.rounds
    }

    /// The set read on: its plans, the review's lists, its review (the one handed in, else the one kept beside it or
    /// in the data folder).
    pub fn finish(mut self) -> Loaded {
        self.read_through();
        let Loading { name, path, fallback, review, ocr_dir, opened, result: asked, missing, source, .. } = self;
        let opened = opened.expect("the set read through");
        let mut sheets: Vec<SheetItem> = opened.read.pages.iter().map(|p| {
            let user = if p.pg.user_view == [0.0; 4] { p.pg.view } else { p.pg.user_view };
            let shown = if p.pg.shown == [0.0; 6] { [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] } else { p.pg.shown };
            // (a sheet read upright from a turned drawing counts the turn into its rotate: the page's own is less it)
            let (dm, page) = display_frame(user, p.pg.rotate - p.pg.turn.unwrap_or(0.0));
            SheetItem {
                n: p.n,
                number: if p.sheet.number.is_empty() { format!("p. {}", p.n) } else { p.sheet.number.clone() },
                title: p.sheet.title.clone(),
                kind: p.sheet.kind.clone(),
                page,
                to_page: mul(&dm, &invert(&shown)),
                turned: p.pg.turn.unwrap_or(0.0),
                plan_why: String::new(),
            }
        }).collect();
        // (read on with a host's OCR already, or now: with Tesseract when it is here)
        let mut result = match asked {
            Some(r) => r,
            None => from_set_read_ocr(&opened.pdf, opened.read, ocr_reader().as_ref().map(|t| t as &dyn Ocr), ocr_dir.as_deref()),
        };
        for f in result.flags.iter_mut() {
            if f.contains(OCR_RUNS_THERE) {
                *f = f.replace(OCR_RUNS_THERE, &missing);
            }
        }
        for s in sheets.iter_mut() {
            if let Some(e) = result.sheets.iter().find(|e| e.n == s.n) {
                s.plan_why = e.plan_why.clone();
                // (a sheet only OCR could name: its number, title and kind as OCR read them)
                if s.number.starts_with("p. ") && !e.sheet.number.is_empty() {
                    (s.number, s.title, s.kind) = (e.sheet.number.clone(), e.sheet.title.clone(), e.sheet.kind.clone());
                }
            }
        }
        let designs = designs_of(&result, &name);
        let model = build_model_with(&result, &designs);
        let review = review.map(|t| Review::clean(&t, &engine())).unwrap_or_else(|| Review::new(&engine()));
        let pdf = Arc::new(opened.pdf);
        let source = source.unwrap_or_else(|| pdf.clone());
        Loaded { name, path, format: opened.format, pdf, source, sheets, result, designs, model, history: History::new(review), fallback, unsaved: None, dirty: false, changes: None }
    }
}

/// A set read and ready to show.
pub struct Loaded {
    /// The file's name.
    pub name: String,
    pub path: PathBuf,
    pub format: Format,
    /// The PDF the sheets are drawn from (a DXF's plot).
    pub pdf: Arc<Vec<u8>>,
    /// The file as it was opened (the PDF itself, or the DXF): what Read Again reads.
    pub source: Arc<Vec<u8>>,
    pub sheets: Vec<SheetItem>,
    pub result: SetResult,
    /// Each plan view's design takeoff as read.
    pub designs: Vec<Option<Value>>,
    /// The review's lists.
    pub model: Model,
    /// The review and its undo and redo.
    pub history: History,
    /// Where the review is kept in the app's data folder, when the set's folder is not used.
    fallback: Option<PathBuf>,
    /// Why the review could not be kept, when it could not.
    pub unsaved: Option<String>,
    /// The review changed since it was last kept (the web: until the hub takes it with save_review).
    pub dirty: bool,
    /// What changed since an earlier set (Compare With Earlier Set).
    pub changes: Option<crate::compare_view::Compared>,
}

impl Loaded {
    /// A file's bytes read: `progress(done, total)` after each sheet. data: the app's data folder (its reviews).
    pub fn read(path: &Path, bytes: Vec<u8>, data: Option<&Path>, progress: &mut dyn FnMut(usize, usize)) -> Result<Loaded, String> {
        let mut l = Loading::new(path, bytes, data, None)?;
        progress(0, l.total());
        while let Some((d, t)) = l.step() {
            progress(d, t);
        }
        Ok(l.finish())
    }

    /// A file read from the disk.
    pub fn read_path(path: &Path, data: Option<&Path>, progress: &mut dyn FnMut(usize, usize)) -> Result<Loaded, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("the file could not be read: {e}"))?;
        Loaded::read(path, bytes, data, progress)
    }

    pub fn review(&self) -> &Review {
        &self.history.review
    }

    /// The review as the file beside the set holds it ("<file>.review.json").
    pub fn review_text(&self) -> String {
        pretty(&serde_json::to_value(self.review()).unwrap_or(Value::Null))
    }

    /// Keeps the review: beside the set ("<file>.review.json"), else in the app's data folder. A set with no folder
    /// (opened from bytes), and every set on the web (no files there), keeps it nowhere: it stays dirty until the host
    /// takes it (`save_review`).
    pub fn save_review(&mut self) {
        if cfg!(target_arch = "wasm32") || (self.path.parent().is_none_or(|p| p.as_os_str().is_empty()) && self.fallback.is_none()) {
            self.dirty = true;
            return;
        }
        let text = self.review_text();
        let beside = review_path(&self.path);
        match std::fs::write(&beside, &text) {
            Ok(()) => {
                self.unsaved = None;
                self.dirty = false;
            }
            Err(e) => {
                let Some(f) = &self.fallback else {
                    self.unsaved = Some(format!("the review could not be kept beside the set: {e}"));
                    self.dirty = true;
                    return;
                };
                let done = f.parent().map(std::fs::create_dir_all).transpose().and_then(|_| std::fs::write(f, &text));
                self.dirty = done.is_err();
                self.unsaved = done.err().map(|e2| format!("the review could not be kept: {e}; {e2}"));
            }
        }
    }

    /// A sheet's note in a few words, for the sheet list: what OCR did or could not do on it, a sheet drawn turned on
    /// its page ('' when there is nothing to say). The set's notes (`result.flags`) say it in full.
    pub fn sheet_note(&self, n: usize) -> String {
        let mut words: Vec<&str> = vec![];
        if let Some(o) = self.result.ocr.iter().find(|o| o.n == n) {
            words.push(match (o.done, o.why.as_str()) {
                (true, "scan") => "Scan, read by OCR",
                (true, "broken") => "Text layer read by OCR",
                (true, _) if o.head => "Title block read by OCR",
                (true, _) => "Read by OCR",
                (false, _) if !o.error.is_empty() => "OCR could not read it",
                (false, "scan") => "Scan: needs OCR",
                (false, _) => "Needs OCR",
            });
        }
        if self.result.sheets.iter().any(|e| e.n == n && e.turned.is_some_and(|t| t != 0.0)) {
            words.push("Drawn turned");
        }
        words.join(", ")
    }

    /// A row's status as the review leaves it.
    pub fn status(&self, row: &Row) -> Status {
        effective(row, self.review()).status
    }

    /// The rows the reading put to check, whatever the review made of them since (the review list).
    pub fn flagged(&self) -> Vec<&Row> {
        self.model.rows().filter(|(_, r)| r.status0 == Status::Check).map(|(_, r)| r).collect()
    }

    /// How many rows are still to check.
    pub fn to_check(&self) -> usize {
        self.model.rows().filter(|(_, r)| self.status(r) == Status::Check).count()
    }

    pub fn row(&self, id: &str) -> Option<&Row> {
        self.model.row(id)
    }

    /// The schedules on page n.
    pub fn schedules_on(&self, n: usize) -> impl Iterator<Item = &almosttakeoff_model::Schedule> {
        self.result.schedules.iter().filter(move |s| s.page == n)
    }

    /// How many plan views were read on page n.
    pub fn plans_on(&self, n: usize) -> usize {
        self.result.plans.iter().filter(|p| p.page == n).count()
    }

    /// The duct runs on page n as the review leaves them: (row, system, sizes in words, left out).
    pub fn runs_on(&self, n: usize) -> Vec<(&Row, String, String, bool)> {
        self.model
            .rows()
            .filter(|(l, r)| l.id == "runs" && r.page == Some(n) && r.line.as_ref().is_some_and(|p| p.len() >= 2))
            .map(|(_, r)| {
                let e = effective(r, self.review());
                let cell = |k: &str| e.cells.get(k).cloned().unwrap_or_default();
                (r, cell("sys"), cell("size"), e.status == Status::Omitted)
            })
            .collect()
    }

    /// The reading with the review applied (what the exports read).
    pub fn reviewed(&self) -> (SetResult, Vec<Option<Value>>) {
        almosttakeoff_review::reviewed(&self.result, self.review(), &self.name)
    }

    /// A DXF drawing's sheets plotted as a PDF, as they go along with its takeoff (AlmostCAD TAKEOFF lays the takeoff
    /// on them): "<drawing> (from DXF).pdf", written beside the takeoff. None for a PDF set (its own file is the sheet).
    pub fn sheet_pdf_name(&self) -> Option<String> {
        (self.format == Format::Dxf).then(|| format!("{} (from DXF).pdf", self.name.rsplit_once('.').map(|(a, _)| a).unwrap_or(&self.name)))
    }

    /// The file name an export is offered under.
    pub fn export_name(&self, what: Export, page: usize) -> String {
        let stem = self.name.rsplit_once('.').map(|(a, _)| a).unwrap_or(&self.name).to_string();
        match what {
            Export::AlmostCad => {
                let sheet = self.sheets.iter().find(|s| s.n == page).map(|s| s.number.clone()).unwrap_or_default();
                format!("{stem} {sheet}.takeoff.json")
            }
            Export::Csv => format!("{stem} takeoff.csv"),
            Export::TablesJson => format!("{stem} takeoff.json"),
            Export::Changes => format!("{stem} changes.csv"),
        }
    }

    /// What an export writes. AlmostCAD's: the takeoff of the sheet on page `page` (its plan views put together),
    /// or of the first sheet with one. -> the file's text.
    pub fn export(&self, what: Export, page: usize) -> Result<String, String> {
        if what == Export::Changes {
            return self.changes.as_ref().filter(|c| !c.changes.is_empty()).map(|c| c.csv()).ok_or_else(|| "Compare the set with an earlier one first: there are no changes to export.".to_string());
        }
        let (r, designs) = self.reviewed();
        match what {
            Export::Changes => Err("Compare the set with an earlier one first.".into()),
            Export::Csv => Ok(format!("\u{feff}{}", takeoff_csv(&r, &self.name, &designs))),
            Export::TablesJson => Ok(pretty(&takeoff_tables(&r, &self.name, &designs))),
            Export::AlmostCad => {
                let choices = sheet_choices(&self.result, &designs);
                let g = choices.iter().find(|c| c.page == page).or_else(|| choices.first()).ok_or("No plan view was read in this set, so there is no takeoff for AlmostCAD.")?;
                let parts: Vec<(&almosttakeoff_planread::PlanView, &Value)> = g.plans.iter().filter_map(|&pi| designs.get(pi).and_then(|d| d.as_ref()).map(|d| (&self.result.plans[pi], d))).collect();
                let design = sheet_design(&parts, &self.name).ok_or("Nothing to send: no duct run or air device of that sheet is in the takeoff.")?;
                let mut json = for_almostcad(&design, &self.result.air_types);
                // (a DXF's takeoff lies on the PDF its sheets were plotted as: that file goes beside it, named here)
                if let (Some(pdf), Some(sheet)) = (self.sheet_pdf_name(), json.get_mut("sheet").and_then(Value::as_object_mut)) {
                    sheet.insert("file".into(), Value::String(pdf));
                }
                Ok(pretty(&json))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_reading_goes_back_onto_its_page() {
        // a sheet turned a quarter on an upright page: the reading's frame is the page turned
        let user = [0.0, 0.0, 1584.0, 2448.0];
        let (dm, page) = display_frame(user, 0.0);
        let (shown, view) = display_frame(user, 90.0);
        assert_eq!(page, user);
        assert_eq!(view, [0.0, 0.0, 2448.0, 1584.0], "read across");
        let s = SheetItem { n: 1, number: String::new(), title: String::new(), kind: String::new(), page, to_page: mul(&dm, &invert(&shown)), turned: 90.0, plan_why: String::new() };
        // the point (100, 50) of the user space, read at shown(100, 50), lands back at (100, 50)
        let read = [shown[0] * 100.0 + shown[2] * 50.0 + shown[4], shown[1] * 100.0 + shown[3] * 50.0 + shown[5]];
        let back = s.on_page(read);
        assert!((back[0] - 100.0).abs() < 1e-9 && (back[1] - 50.0).abs() < 1e-9, "{back:?}");
        assert_eq!(set_hash(b"abc"), set_hash(b"abc"));
        assert_ne!(set_hash(b"abc"), set_hash(b"abd"));
    }

    #[test]
    fn a_scanned_sheet_is_read_by_ocr_or_said_to_need_it() {
        // a page that is one grey picture: a scan with no text a font names
        let px = vec![255u8; 64 * 64];
        let content = "q 612 0 0 792 0 0 cm /Im1 Do Q";
        let objs: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /XObject << /Im1 5 0 R >> >> >>".to_vec(),
            [format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()).into_bytes()].concat(),
            [b"<< /Type /XObject /Subtype /Image /Width 64 /Height 64 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length 4096 >>\nstream\n".to_vec(), px, b"\nendstream".to_vec()].concat(),
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offs = vec![];
        for (i, o) in objs.iter().enumerate() {
            offs.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n", i + 1).into_bytes());
            pdf.extend(o);
            pdf.extend(b"\nendobj\n");
        }
        let xref = pdf.len();
        pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).into_bytes());
        for o in offs {
            pdf.extend(format!("{o:010} 00000 n \n").into_bytes());
        }
        pdf.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).into_bytes());
        let l = Loaded::read(Path::new("made-up-scan.pdf"), pdf, None, &mut |_, _| {}).unwrap();
        assert_eq!(l.result.ocr.len(), 1, "the scan went to OCR");
        assert_eq!(l.result.ocr[0].why, "scan");
        if Tesseract::find().is_some() {
            assert!(l.result.ocr[0].error.is_empty(), "read: {:?}", l.result.ocr[0].error);
        } else {
            assert!(l.result.flags.iter().any(|f| f.contains("need OCR")), "{:?}", l.result.flags);
        }
    }
}
