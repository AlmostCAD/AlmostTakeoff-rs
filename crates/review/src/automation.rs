//! The `almosttakeoff` tool's actions on the new engine (the JS app's ui/automation.js): open and read sets, look at
//! sheets, lists and rows, accept / fix / leave out / take back rows as AI control, send a sheet's takeoff and export.
//! What an AI may change is the rule of the review: an accept counts as checked and is badged AI; a fix stays to check
//! (badged AI) until the person accepts it; the person's own work is never touched, a character is the person's to
//! teach, and reset takes back only what AI did. Files are read and written only inside the roots it is given.

use crate::answers::{self, find_list, find_sheet, sheet_choices, sheet_key, Choice};
use crate::model::{build_model, is_glyph_row, Model, Row, Status};
use crate::review::{ai_count, clear_item, count_of, effective, is_run_id, now_iso, review_path, set_item, AiMark, History, Patch, Review};
use crate::reviewed::reviewed;
use crate::snapshot;
use crate::values::ai_cells;
use almosttakeoff_exports::{for_almostcad, sheet_design, takeoff_csv};
use almosttakeoff_fonts::library::GlyphStore;
use almosttakeoff_fonts::GlyphLib;
use almosttakeoff_pipeline::{from_set_read, SetResult, ENGINE_VERSION};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
// (the browser's clock on the web, where std's panics)
use web_time::{Duration, Instant};

/// The actions the tool takes (the JS tool's, in its order).
pub const ACTIONS: [&str; 21] = ["state", "open", "read", "stop", "close", "switch", "sheets", "lists", "plans", "rows", "row", "to_check", "flags", "snapshot", "accept", "reject", "fix", "reset", "send", "export", "save"];
/// What it says while a set is read.
pub const READING_WORDS: &str = "AlmostTakeoff is reading the set. Call state with wait: 20 again.";
const NO_SET_WORDS: &str = "No drawing set is open. Call open with the absolute path of a drawing set (PDF) on this PC.";
const IDS_MAX: usize = 200;
const MATCH_MAX: usize = 1000;
const AI_NAME: &str = "AI control";

/// The folders AlmostTakeoff may read and write in (an AI's reach on this PC).
#[derive(Clone, Debug, Default)]
pub struct Roots {
    pub read: Vec<PathBuf>,
    pub write: Vec<PathBuf>,
}

fn canon(p: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(p).ok()
}

impl Roots {
    /// The roots, each made absolute and real (a folder that does not exist is refused).
    pub fn new(read: &[PathBuf], write: &[PathBuf]) -> Result<Roots, String> {
        let real = |ps: &[PathBuf], what: &str| -> Result<Vec<PathBuf>, String> {
            ps.iter().map(|p| canon(p).filter(|c| c.is_dir()).ok_or_else(|| format!("{what} {} is no folder on this PC", p.display()))).collect()
        };
        Ok(Roots { read: real(read, "--automation-read-root")?, write: real(write, "--automation-write-root")? })
    }
    fn list(ps: &[PathBuf]) -> String {
        ps.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")
    }
    /// A file it may read: its real path.
    pub fn may_read(&self, p: &Path) -> Result<PathBuf, String> {
        let c = canon(p).ok_or_else(|| format!("There is no file {}.", p.display()))?;
        if self.read.iter().any(|r| c.starts_with(r)) {
            Ok(c)
        } else {
            Err(format!("{} is outside the folders AlmostTakeoff may read ({}).", p.display(), Roots::list(&self.read)))
        }
    }
    /// A file it may write (it may not exist yet): its real path.
    pub fn may_write(&self, p: &Path) -> Result<PathBuf, String> {
        let name = p.file_name().ok_or_else(|| format!("{} names no file.", p.display()))?;
        let dir = p.parent().and_then(canon).ok_or_else(|| format!("The folder of {} does not exist.", p.display()))?;
        let c = dir.join(name);
        if let Ok(meta) = std::fs::symlink_metadata(&c) {
            if meta.file_type().is_symlink() {
                return Err(format!("{} is a link: AlmostTakeoff writes no file through a link.", p.display()));
            }
        }
        if self.write.iter().any(|r| c.starts_with(r)) {
            Ok(c)
        } else {
            Err(format!("{} is outside the folders AlmostTakeoff may write ({}).", p.display(), Roots::list(&self.write)))
        }
    }
}

/// A set open for review.
pub struct OpenSet {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub result: SetResult,
    pub model: Model,
    pub history: History,
    /// Goes up each time the set is read.
    pub read: u64,
    /// Why the review could not be saved beside the set, when it could not.
    pub unsaved: Option<String>,
}

impl OpenSet {
    pub fn review(&self) -> &Review {
        &self.history.review
    }
    fn reviewed(&self) -> (SetResult, Vec<Option<Value>>) {
        reviewed(&self.result, self.review(), &self.name)
    }
    fn unchecked(&self) -> usize {
        self.model.lists.iter().map(|l| count_of(&l.rows, self.review()).1).sum()
    }
}

struct Job {
    kind: &'static str,
    path: PathBuf,
    handle: JoinHandle<Result<SetResult, String>>,
    stopped: bool,
}

/// AlmostTakeoff driven through its tool's actions.
pub struct Automation {
    roots: Option<Roots>,
    pub sets: Vec<OpenSet>,
    active: Option<usize>,
    job: Option<Job>,
    last: Option<String>,
    next_id: usize,
    library: Option<GlyphStore>,
}

fn absolute(p: &str) -> bool {
    let b = p.as_bytes();
    Path::new(p).is_absolute() || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')) || p.starts_with("\\\\") || p.starts_with('/')
}
fn base_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
fn stem(name: &str) -> String {
    let lower = name.to_lowercase();
    for ext in [".pdf", ".dxf", ".dwg"] {
        if lower.ends_with(ext) {
            return name[..name.len() - 4].to_string();
        }
    }
    name.to_string()
}

/// Reads a set's file: a PDF, or a DXF drawing plotted first.
pub fn read_file(path: &Path) -> Result<SetResult, String> {
    read_file_with(path, None)
}

/// Reads a set's file through the glyph library (its taught characters read the glyphs no font names).
/// Sheets whose text no font names (a scan, text drawn as lines) are read by OCR when Tesseract is here (beside the
/// program, or named by ALMOSTTAKEOFF_TESSERACT, or on the PATH); else the set's flags say they need it.
/// The plans marked on the set's sheets (Read a Duct Plan) are read as marked: those its review beside it keeps.
pub fn read_file_with(path: &Path, lib: Option<&GlyphStore>) -> Result<SetResult, String> {
    read_file_plans(path, lib, crate::review::kept_plans(path))
}

/// Reads a set's file as [`read_file_with`] does, with these plans marked on its sheets (Read a Duct Plan).
pub fn read_file_plans(path: &Path, lib: Option<&GlyphStore>, plans: almosttakeoff_model::SheetPlans) -> Result<SetResult, String> {
    let fail = |e: almosttakeoff_takeoff::ReadError| format!("The drawing set could not be read: {e}");
    let bytes = std::fs::read(path).map_err(|e| fail(almosttakeoff_takeoff::ReadError::Io(e)))?;
    let set = almosttakeoff_takeoff::read_set_plans(&bytes, lib.map(|l| l as &dyn GlyphLib), plans).map_err(fail)?;
    if !set.pages.iter().any(|p| almosttakeoff_pipeline::ocr::needs_ocr(&p.pg).is_some() || !p.layer_fonts.is_empty()) {
        return Ok(from_set_read(set));
    }
    let tesseract = almosttakeoff_pipeline::ocr::Tesseract::find();
    Ok(almosttakeoff_pipeline::from_set_read_ocr(&bytes, set, tesseract.as_ref().map(|t| t as &dyn almosttakeoff_pipeline::ocr::Ocr), None))
}

impl Automation {
    /// roots: the folders it may read and write (None: anywhere, for a person's own command line).
    pub fn new(roots: Option<Roots>) -> Automation {
        Automation { roots, sets: vec![], active: None, job: None, last: None, next_id: 1, library: None }
    }

    /// Reads every set through this glyph library (the person teaches it; an AI never does).
    pub fn with_library(mut self, store: GlyphStore) -> Automation {
        self.library = Some(store);
        self
    }

    /// The glyph library the sets are read through.
    pub fn library(&self) -> Option<&GlyphStore> {
        self.library.as_ref()
    }

    /// The person teaches a character row (its id from the "Characters" list): the library learns it and the set is
    /// read again through it. -> the set's state
    pub fn teach(&mut self, id: &str, ch: &str) -> Result<Value, String> {
        self.glyph_change(id, Some(ch))
    }

    /// The person forgets what the library read a character as (a row of the "From the library" list): the set is
    /// read again without it. -> the set's state
    pub fn forget(&mut self, id: &str) -> Result<Value, String> {
        self.glyph_change(id, None)
    }

    fn glyph_change(&mut self, id: &str, ch: Option<&str>) -> Result<Value, String> {
        self.settle();
        self.access()?;
        let s = self.current().unwrap();
        let row = s.model.row(id).ok_or_else(|| format!("There is no item \"{id}\". rows and to_check give ids."))?.clone();
        let path = s.path.clone();
        let store = self.library.as_mut().ok_or("No glyph library is open: a character is taught to the library the sets are read through.")?;
        let key = match ch {
            Some(c) => crate::library::teach(store, &row, c)?,
            None => crate::library::forget(store, &row)?,
        };
        let result = read_file_with(&path, self.library.as_ref())?;
        self.take("read", &path, result);
        let mut st = self.state(&json!({}))?;
        st[if ch.is_some() { "taught" } else { "forgot" }] = json!(key);
        Ok(st)
    }

    /// The set on show.
    pub fn current(&self) -> Option<&OpenSet> {
        self.active.and_then(|i| self.sets.get(i))
    }
    fn current_mut(&mut self) -> Option<&mut OpenSet> {
        self.active.and_then(|i| self.sets.get_mut(i))
    }

    fn may_read(&self, p: &Path) -> Result<PathBuf, String> {
        match &self.roots {
            Some(r) => r.may_read(p),
            None => canon(p).ok_or_else(|| format!("There is no file {}.", p.display())),
        }
    }
    fn may_write(&self, p: &Path) -> Result<PathBuf, String> {
        match &self.roots {
            Some(r) => r.may_write(p),
            None => {
                let dir = p.parent().and_then(canon).ok_or_else(|| format!("The folder of {} does not exist.", p.display()))?;
                Ok(dir.join(p.file_name().unwrap_or_default()))
            }
        }
    }

    /// One call of the tool: { action, ... } -> its answer, or the refusal in words.
    pub fn call(&mut self, p: &Value) -> Result<Value, String> {
        let empty = json!({});
        let p = if p.is_object() { p } else { &empty };
        let action = match &p["action"] {
            Value::Null => "state".to_string(),
            Value::String(s) if s.is_empty() => "state".to_string(),
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if !ACTIONS.contains(&action.as_str()) {
            return Err(format!("Unknown action \"{action}\". The actions are: {}.", ACTIONS.join(", ")));
        }
        self.settle();
        match action.as_str() {
            "state" => self.state(p),
            "stop" => Ok(self.stop()),
            "open" => self.open(p),
            "read" => self.read_again(),
            "close" => self.close(p),
            "switch" => self.switch(p),
            "save" => self.save(),
            _ => {
                self.access()?;
                let s = self.current().unwrap();
                match action.as_str() {
                    "sheets" => answers::sheets_answer(&s.model, p),
                    "lists" => Ok(with_read(answers::lists_answer(&s.model, s.review()), s.read)),
                    "plans" => Ok(answers::plans_answer(&s.result, &s.reviewed().1)),
                    "rows" => answers::rows_answer(&s.model, s.review(), p).map(|a| with_read(a, s.read)),
                    "row" => answers::row_answer(&s.model, s.review(), p["id"].as_str().unwrap_or("")).map(|a| with_read(a, s.read)),
                    "to_check" => answers::to_check_answer(&s.model, s.review(), p).map(|a| with_read(a, s.read)),
                    "flags" => Ok(answers::flags_answer(&s.result, &s.model, s.review())),
                    "snapshot" => self.snapshot(p),
                    "accept" | "reject" | "reset" => self.decide(&action, p),
                    "fix" => self.fix(p),
                    "send" => self.send(p),
                    "export" => self.export(p),
                    _ => Err(format!("Unknown action \"{action}\".")),
                }
            }
        }
    }

    /// Whether there is a set to answer about.
    fn access(&self) -> Result<(), String> {
        if self.job.as_ref().is_some_and(|j| !j.stopped) {
            return Err(READING_WORDS.into());
        }
        if self.current().is_none() {
            return Err(NO_SET_WORDS.into());
        }
        Ok(())
    }

    /// A reading that ended: its set opened (or read again), or why not.
    fn settle(&mut self) {
        if !self.job.as_ref().is_some_and(|j| j.handle.is_finished()) {
            return;
        }
        let job = self.job.take().unwrap();
        let got = job.handle.join().unwrap_or_else(|_| Err("The reading stopped on an error.".into()));
        if job.stopped {
            self.last = Some("The reading was stopped.".into());
            return;
        }
        match got {
            Err(e) => self.last = Some(e.chars().take(300).collect()),
            Ok(result) => {
                self.last = None;
                self.take(job.kind, &job.path, result);
            }
        }
    }

    /// A set read: a new tab (open), or the open set's reading replaced (read: the review stays).
    fn take(&mut self, kind: &str, path: &Path, result: SetResult) {
        let name = base_name(path);
        if kind == "read" {
            if let Some(i) = self.sets.iter().position(|s| s.path == path) {
                let s = &mut self.sets[i];
                s.model = build_model(&result, &name);
                s.result = result;
                s.read += 1;
                self.active = Some(i);
                return;
            }
        }
        let review = match std::fs::read_to_string(review_path(path)) {
            Ok(t) if self.may_read(&review_path(path)).is_ok() => Review::clean(&t, &format!("AlmostTakeoff {ENGINE_VERSION}")),
            _ => Review::new(&format!("AlmostTakeoff {ENGINE_VERSION}")),
        };
        let model = build_model(&result, &name);
        let id = format!("set{}", self.next_id);
        self.next_id += 1;
        self.sets.push(OpenSet { id, path: path.to_path_buf(), name, result, model, history: History::new(review), read: 1, unsaved: None });
        self.active = Some(self.sets.len() - 1);
    }

    /// Opens a set and reads it now (the command line: no polling).
    pub fn open_now(&mut self, path: &str) -> Result<Value, String> {
        let real = self.check_set_path(path)?;
        if let Some(i) = self.sets.iter().position(|s| s.path == real) {
            self.active = Some(i);
        } else {
            let result = read_file_with(&real, self.library.as_ref())?;
            self.take("open", &real, result);
        }
        self.state(&json!({}))
    }

    fn check_set_path(&self, path: &str) -> Result<PathBuf, String> {
        if path.is_empty() {
            return Err("open needs path: the absolute path of a drawing set (PDF, DXF or DWG) on this PC.".into());
        }
        if !absolute(path) {
            return Err(format!("path must be absolute: \"{path}\" (the full path of the drawing set on this PC)."));
        }
        let p = Path::new(path);
        let lower = path.to_lowercase();
        if !(lower.ends_with(".pdf") || lower.ends_with(".dxf") || lower.ends_with(".dwg")) {
            return Err(format!("{} is not a drawing set (a PDF, DXF or DWG).", base_name(p)));
        }
        let real = self.may_read(p)?;
        if !real.is_file() {
            return Err(format!("There is no file {}.", p.display()));
        }
        if lower.ends_with(".dwg") {
            return Err(format!("{} is a DWG drawing: this reader reads PDF sets and DXF drawings, so save the drawing as a DXF (ASCII) and open that.", base_name(p)));
        }
        Ok(real)
    }

    fn sets_list(&self) -> Vec<Value> {
        self.sets
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let mut o = json!({ "id": s.id, "name": s.name, "path": s.path.display().to_string() });
                if Some(i) == self.active {
                    o["active"] = json!(true);
                }
                o
            })
            .collect()
    }

    fn state(&mut self, p: &Value) -> Result<Value, String> {
        let wait = (p["wait"].as_f64().unwrap_or(0.0).max(0.0) * 1000.0).min(25_000.0) as u64;
        let t0 = Instant::now();
        while wait > 0 && self.job.is_some() && t0.elapsed() < Duration::from_millis(wait) {
            std::thread::sleep(Duration::from_millis(100));
            self.settle();
        }
        self.settle();
        if self.job.as_ref().is_some_and(|j| !j.stopped) {
            return Ok(json!({ "state": "reading", "message": READING_WORDS }));
        }
        let sets = self.sets_list();
        let last = self.last.clone();
        let Some(s) = self.current() else {
            let mut o = json!({ "open": false, "next": NO_SET_WORDS });
            if !sets.is_empty() {
                o["sets"] = json!(sets);
            }
            if let Some(e) = last {
                o["last"] = json!({ "ok": false, "error": e });
            }
            return Ok(o);
        };
        let (rows, check, ai) = s.model.lists.iter().fold((0, 0, 0), |a, l| { let (t, c) = count_of(&l.rows, s.review()); (a.0 + t, a.1 + c, a.2 + ai_count(&l.rows, s.review())) });
        let mut o = json!({
            "open": true, "cleared": true, "name": s.name, "read": s.read, "sheets": s.model.sheets.len(), "schedules": s.result.schedules.len(), "plan_views": s.result.plans.len(),
            "rows": rows, "to_check": check, "by_ai": ai, "sets": sets,
            "next": if check > 0 { "to_check lists the rows still to check; snapshot shows a sheet or a row." } else { "Nothing is left to check. send or export takes it on." },
        });
        if let Some(e) = last {
            o["last"] = json!({ "ok": false, "error": e });
        }
        if let Some(u) = &s.unsaved {
            o["unsaved"] = json!(u);
        }
        Ok(o)
    }

    fn open(&mut self, p: &Value) -> Result<Value, String> {
        if self.job.as_ref().is_some_and(|j| !j.stopped) {
            return Err(READING_WORDS.into());
        }
        let real = self.check_set_path(p["path"].as_str().unwrap_or(""))?;
        if let Some(i) = self.sets.iter().position(|s| s.path == real) {
            self.active = Some(i);
            return self.state(&json!({}));
        }
        let path = real.clone();
        let lib = self.library.clone();
        self.last = None;
        self.job = Some(Job { kind: "open", path: real, handle: std::thread::spawn(move || read_file_with(&path, lib.as_ref())), stopped: false });
        Ok(json!({ "state": "reading", "message": READING_WORDS }))
    }

    fn read_again(&mut self) -> Result<Value, String> {
        self.access()?;
        if cfg!(target_arch = "wasm32") {
            // (no threads in a browser: the window there reads a set again when its host opens it again)
            return Err("This AlmostTakeoff reads a set again when it is opened again.".into());
        }
        let path = self.current().unwrap().path.clone();
        let p2 = path.clone();
        let lib = self.library.clone();
        self.last = None;
        self.job = Some(Job { kind: "read", path, handle: std::thread::spawn(move || read_file_with(&p2, lib.as_ref())), stopped: false });
        Ok(json!({ "state": "reading", "message": READING_WORDS }))
    }

    fn stop(&mut self) -> Value {
        match self.job.as_mut() {
            Some(j) if !j.stopped => {
                j.stopped = true;
                json!({ "stopped": true, "message": "Stopping: the reading ends at its next step. Call state." })
            }
            _ => json!({ "stopped": false, "message": "AI control is not reading a drawing set now." }),
        }
    }

    /// An open set by its id, path or name.
    fn set_of(&self, r: &str) -> Result<usize, String> {
        let r = r.trim();
        let words = || self.sets.iter().map(|x| format!("{} \"{}\" ({})", x.id, x.name, x.path.display())).collect::<Vec<_>>().join("; ");
        if let Some(i) = self.sets.iter().position(|s| s.id == r || s.path == Path::new(r) || canon(Path::new(r)).is_some_and(|c| c == s.path)) {
            return Ok(i);
        }
        let by: Vec<usize> = (0..self.sets.len()).filter(|&i| self.sets[i].name.eq_ignore_ascii_case(r)).collect();
        if by.len() > 1 {
            return Err(format!("{} open sets are named \"{r}\": {}. Give its id or its path.", by.len(), by.iter().map(|&i| format!("{} ({})", self.sets[i].id, self.sets[i].path.display())).collect::<Vec<_>>().join(", ")));
        }
        by.first().copied().ok_or_else(|| format!("No open set is \"{r}\". The open sets: {}. Give an id, a path or a name from state's sets.", if self.sets.is_empty() { "none".into() } else { words() }))
    }

    fn close(&mut self, p: &Value) -> Result<Value, String> {
        let r = p["set"].as_str().or(p["path"].as_str()).unwrap_or("").trim().to_string();
        let i = if r.is_empty() {
            self.access()?;
            self.active.unwrap()
        } else {
            self.set_of(&r)?
        };
        let _ = self.save_set(i);
        let s = self.sets.remove(i);
        self.active = if self.sets.is_empty() { None } else { Some(self.active.unwrap_or(0).min(self.sets.len() - 1)) };
        if r.is_empty() {
            self.active = if self.sets.is_empty() { None } else { Some(self.sets.len() - 1) };
        }
        self.last = None;
        Ok(json!({ "closed": true, "name": s.name, "path": s.path.display().to_string(), "message": format!("{} is closed; what was checked is saved with it.", s.name), "sets": self.sets_list() }))
    }

    fn switch(&mut self, p: &Value) -> Result<Value, String> {
        let r = p["set"].as_str().or(p["path"].as_str()).unwrap_or("").trim().to_string();
        if r.is_empty() {
            return Err(format!("switch needs set: an open set's id, path or name (state lists them under sets: {}).", if self.sets.is_empty() { "none open".into() } else { self.sets.iter().map(|s| s.id.clone()).collect::<Vec<_>>().join(", ") }));
        }
        self.active = Some(self.set_of(&r)?);
        self.state(&json!({}))
    }

    /// Writes set i's review beside it.
    fn save_set(&mut self, i: usize) -> Result<PathBuf, String> {
        let s = &self.sets[i];
        let target = review_path(&s.path);
        let text = serde_json::to_string_pretty(s.review()).unwrap();
        let r = self.may_write(&target).and_then(|real| std::fs::write(&real, text).map(|_| real).map_err(|e| format!("The review was not written: {e}")));
        self.sets[i].unsaved = r.as_ref().err().cloned();
        r
    }

    fn save(&mut self) -> Result<Value, String> {
        self.access()?;
        let i = self.active.unwrap();
        let path = self.save_set(i)?;
        Ok(json!({ "saved": true, "file": base_name(&path), "message": "The review is saved on disk." }))
    }

    fn snapshot(&self, p: &Value) -> Result<Value, String> {
        let s = self.current().unwrap();
        let (row, n): (Option<&Row>, usize) = if let Some(id) = p["id"].as_str().filter(|x| !x.is_empty()) {
            let r = s.model.row(id).ok_or_else(|| format!("There is no item \"{id}\". rows and to_check give ids."))?;
            (Some(r), r.page.ok_or("That item is on a sheet the open set does not have.")?)
        } else {
            let sheet = find_sheet(&s.model, p["sheet"].as_str(), p["page"].as_u64().map(|v| v as usize));
            match sheet {
                Some(sh) => (None, sh.n),
                None if p["sheet"].is_string() || p["page"].is_number() => return Err(format!("There is no sheet \"{}\". sheets lists them.", p["sheet"].as_str().map(String::from).unwrap_or_else(|| p["page"].to_string()))),
                None => return Err("snapshot needs id (a row), sheet (its number, \"M-101\") or page (1 is the first).".into()),
            }
        };
        let page = s.result.page_models.iter().find(|pg| pg.n == n).ok_or("That item is on a sheet the open set does not have.")?;
        let bx = match &p["box"] {
            Value::Null => None,
            Value::Array(a) if a.len() == 4 && a.iter().all(|v| v.as_f64().is_some_and(f64::is_finite)) => {
                let v: Vec<f64> = a.iter().map(|x| x.as_f64().unwrap()).collect();
                Some([v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
            }
            _ => return Err("box must be [x0, y0, x1, y1] in sheet points.".into()),
        };
        let px = (p["max_px"].as_f64().unwrap_or(1100.0).floor() as i64).clamp(200, 1600) as usize;
        let target = bx.or(row.and_then(|r| r.bx));
        let pic = snapshot::picture(page, target, px, if bx.is_none() { row.and_then(|r| r.bx) } else { None }, row.and_then(|r| r.line.as_deref()));
        let sheet = s.model.sheets.iter().find(|sh| sh.n == n).map(|sh| sh.number.clone());
        let mut o = json!({ "image": snapshot::base64(&pic.png), "mime": "image/png", "width": pic.width, "height": pic.height, "page": n, "sheet": sheet });
        if let Some(t) = target {
            o["box"] = json!(t.map(|v| (v * 10.0).round() / 10.0));
        }
        if let Some(r) = row {
            o["id"] = json!(r.id);
        }
        Ok(o)
    }

    /// The rows an accept / reject / reset names: by ids, or by what matches -> (rows, ids not found).
    fn target(&self, p: &Value, verb: &str) -> Result<(Vec<String>, Vec<String>), String> {
        let s = self.current().unwrap();
        if p["all_matching"].as_bool() == Some(true) {
            if verb == "reset" {
                return Err("reset takes ids.".into());
            }
            let l = p["list"].as_str().filter(|x| !x.is_empty()).ok_or_else(|| format!("{verb} with all_matching needs list (a list id from lists)."))?;
            let list = find_list(&s.model, l).ok_or_else(|| format!("There is no list \"{l}\". lists gives the ids."))?;
            let sheet = p["sheet"].as_str().unwrap_or("");
            let key = sheet_key(sheet);
            if !key.is_empty() && find_sheet(&s.model, Some(sheet), None).is_none() {
                return Err(format!("There is no sheet \"{sheet}\". sheets lists them."));
            }
            let status = Status::of_word(p["status"].as_str().unwrap_or("check")).unwrap_or(Status::Check);
            let rows: Vec<String> = list.rows.iter().filter(|r| (key.is_empty() || sheet_key(&r.sheet) == key) && effective(r, s.review()).status == status).map(|r| r.id.clone()).collect();
            if rows.len() > MATCH_MAX {
                return Err(format!("{} rows match: at most {MATCH_MAX} at a time. Narrow it with sheet.", rows.len()));
            }
            return Ok((rows, vec![]));
        }
        let ids: Vec<String> = p["ids"].as_array().map(|a| a.iter().map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).collect()).unwrap_or_default();
        if ids.is_empty() {
            return Err(format!("{verb} needs ids (item ids from rows or to_check), or all_matching: true with list."));
        }
        if ids.len() > IDS_MAX {
            return Err(format!("At most {IDS_MAX} ids at a time."));
        }
        self.check_read(p, &ids)?;
        let (rows, missing): (Vec<String>, Vec<String>) = ids.into_iter().partition(|id| s.model.row(id).is_some());
        Ok((rows, missing))
    }

    /// Run ids change when the set is read again: the counter says which reading the ids came from.
    fn check_read(&self, p: &Value, ids: &[String]) -> Result<(), String> {
        let s = self.current().unwrap();
        match &p["read"] {
            Value::Null => {
                if ids.iter().any(|id| is_run_id(id)) {
                    return Err(format!("Duct run ids change each time the set is read: pass read (now {}) from the answer the ids came from.", s.read));
                }
            }
            v => {
                if v.as_f64() != Some(s.read as f64) {
                    return Err(format!("The set was read again since those ids were given (read is {} now, you gave {}). Get the ids again with rows or to_check.", s.read, v));
                }
            }
        }
        Ok(())
    }

    /// Saves the review as it goes (a review that cannot be written stays in memory, and state says why).
    fn changed(&mut self) {
        if let Some(i) = self.active {
            let _ = self.save_set(i);
        }
    }

    fn decide(&mut self, verb: &str, p: &Value) -> Result<Value, String> {
        let (ids, missing) = self.target(p, verb)?;
        let s = self.current_mut().unwrap();
        let mut review = s.review().clone();
        let mut done = 0;
        let mut skipped: Vec<Value> = missing.iter().map(|id| json!({ "id": id, "why": "there is no such item" })).collect();
        let now = now_iso();
        for id in &ids {
            let row = s.model.row(id).unwrap();
            let it = review.items.get(id).cloned();
            let e = effective(row, &review).status;
            let mut skip = |why: &str| skipped.push(json!({ "id": id, "why": why }));
            if is_glyph_row(row) || row.list == "changes" {
                skip(if row.list == "changes" { "a change since the earlier set: the person decides" } else { "a character is learned by the person, not by AI" });
                continue;
            }
            if it.as_ref().is_some_and(|i| !i.by_ai()) {
                skip("the person already checked, edited or left it out");
                continue;
            }
            match verb {
                "reset" => {
                    if it.is_none() {
                        skip("nothing was done to it");
                        continue;
                    }
                    review = clear_item(&review, row);
                }
                "accept" => {
                    if it.as_ref().is_some_and(|i| i.ai.is_some()) {
                        skip("its values are from AI: the person accepts those");
                        continue;
                    }
                    if it.is_none() && e == Status::Omitted {
                        skip("left out as existing work: the person decides");
                        continue;
                    }
                    if it.as_ref().is_some_and(|i| i.s == "accepted" && !i.omit) {
                        skip("already accepted by AI");
                        continue;
                    }
                    review = set_item(&review, row, Patch { s: Some("accepted".into()), omit: Some(false), by: Some(Some("ai".into())), ..Default::default() }, &now);
                }
                _ => {
                    if it.as_ref().is_some_and(|i| i.omit) {
                        skip("already left out by AI");
                        continue;
                    }
                    if it.is_none() && e == Status::Omitted {
                        skip("already left out");
                        continue;
                    }
                    review = set_item(&review, row, Patch { s: Some("edited".into()), omit: Some(true), by: Some(Some("ai".into())), ..Default::default() }, &now);
                }
            }
            done += 1;
        }
        // (one undo step for the whole call)
        s.history.apply(review);
        let left = s.unchecked();
        let read = s.read;
        if done > 0 {
            self.changed();
        }
        let key = match verb {
            "accept" => "accepted",
            "reject" => "left_out",
            _ => "reset",
        };
        let total = skipped.len();
        let mut o = json!({ "skipped": skipped.into_iter().take(20).collect::<Vec<_>>(), "skipped_total": total, "to_check_left": left, "read": read });
        o[key] = json!(done);
        Ok(o)
    }

    fn fix(&mut self, p: &Value) -> Result<Value, String> {
        let id = p["id"].as_str().filter(|x| !x.is_empty()).ok_or("fix needs id (an item id from rows or to_check) and values {key: text}; row gives the keys that can be changed.")?.to_string();
        let values: BTreeMap<String, String> = match p["values"].as_object() {
            Some(o) if !o.is_empty() => o.iter().map(|(k, v)| (k.clone(), v.as_str().map(String::from).unwrap_or_else(|| v.to_string()))).collect(),
            _ => return Err("fix needs values: {key: text}; row gives the keys that can be changed.".into()),
        };
        self.check_read(p, std::slice::from_ref(&id))?;
        let s = self.current_mut().unwrap();
        let row = s.model.row(&id).ok_or_else(|| format!("There is no item \"{id}\". rows and to_check give ids."))?.clone();
        if is_glyph_row(&row) || row.list == "changes" {
            return Err(if row.list == "changes" { "A change since the earlier set is the person's to decide.".into() } else { "A character is learned by the person, not by AI.".into() });
        }
        if s.review().items.get(&id).is_some_and(|i| !i.by_ai()) {
            return Err("The person already checked, edited or left out this row: AI control does not overwrite that.".into());
        }
        if row.fields.is_empty() {
            return Err("Nothing on this row can be changed (row lists what can).".into());
        }
        let keys: Vec<&str> = row.fields.iter().map(|f| f.key.as_str()).collect();
        let letters: Vec<String> = s.result.air_types.iter().map(|(k, _)| k.clone()).collect();
        let (cells, left) = ai_cells(&row, &values, &letters);
        let mut why: Vec<String> = values.keys().filter(|k| !keys.contains(&k.as_str())).map(|k| format!("{k}: no such value on this row ({})", keys.join(", "))).collect();
        why.extend(left);
        if cells.is_empty() {
            return Err(format!("Nothing was changed: {}.", if why.is_empty() { "no value given".into() } else { why.join("; ") }));
        }
        let changed: Vec<String> = cells.keys().cloned().collect();
        let now = now_iso();
        let next = set_item(s.review(), &row, Patch { s: Some("edited".into()), cells: Some(cells), omit: Some(false), ai: Some(Some(AiMark { model: AI_NAME.into(), at: now.clone() })), by: Some(Some("ai".into())) }, &now);
        s.history.apply(next);
        let read = s.read;
        self.changed();
        Ok(json!({ "id": id, "changed": changed, "left": why, "status": "check", "note": "It stays to check and marked AI until the person accepts it; it goes out as not yet checked.", "read": read }))
    }

    /// The sheet takeoff a send names.
    fn group(&self, p: &Value, allow_all: bool, choices: &[Choice]) -> Result<Option<Choice>, String> {
        let sheet = p["sheet"].as_str().unwrap_or("");
        if allow_all && sheet.eq_ignore_ascii_case("all") {
            return Ok(None);
        }
        if choices.is_empty() {
            return Err("No plan view was read in this set, so there is no takeoff to send. plans lists the plan views.".into());
        }
        let mut pick: Vec<&Choice> = choices.iter().collect();
        if !sheet.is_empty() {
            pick.retain(|c| sheet_key(&c.sheet) == sheet_key(sheet));
            if pick.is_empty() {
                return Err(format!("There is no takeoff for sheet \"{sheet}\". plans lists them (sheet and group)."));
            }
        }
        if let Some(g) = p["group"].as_u64() {
            pick.retain(|c| c.i as u64 == g);
            if pick.is_empty() {
                return Err(format!("There is no takeoff group {g}{}. plans lists them.", if sheet.is_empty() { String::new() } else { format!(" on sheet {sheet}") }));
            }
        }
        if pick.len() > 1 {
            return Err(format!("{} {} takeoffs: pass sheet{} (plans lists them: {}).", if sheet.is_empty() { "The set has".to_string() } else { format!("Sheet {sheet} has") }, pick.len(), if sheet.is_empty() { "" } else { " and group" }, pick.iter().take(6).map(|c| format!("{} group {}", c.sheet, c.i)).collect::<Vec<_>>().join(", ")));
        }
        Ok(Some(pick[0].clone()))
    }

    /// A name for what is sent: the set and the sheet ("Sample Set M-101 HVAC - FLOOR PLAN").
    fn send_name(s: &OpenSet, g: &Choice) -> String {
        let plan = &s.result.plans[g.plans[0]];
        let title = if g.plans.len() > 1 { if plan.sheet_title.is_empty() { g.plans.iter().map(|&pi| s.result.plans[pi].view.clone()).collect::<Vec<_>>().join(" + ") } else { plan.sheet_title.clone() } } else { plan.view.clone() };
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        format!("{} {}{}", stem(&s.name), plan.sheet, if title.is_empty() { String::new() } else { format!(" {title}") }).split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// A sheet's takeoff as the review leaves it, as AlmostCAD TAKEOFF opens it (None: nothing to send).
    fn takeoff_json(s: &OpenSet, g: &Choice) -> Option<Value> {
        let (_, designs) = s.reviewed();
        let parts: Vec<(&almosttakeoff_planread::PlanView, &Value)> = g.plans.iter().filter_map(|&pi| designs[pi].as_ref().map(|d| (&s.result.plans[pi], d))).collect();
        let design = sheet_design(&parts, &s.name)?;
        let bare = design["runs"].as_array().is_none_or(|a| a.is_empty()) && design["terminals"].as_array().is_none_or(|a| a.is_empty());
        if bare && design["sheet"].is_null() {
            return None;
        }
        Some(for_almostcad(&design, &s.result.air_types))
    }

    /// What goes to AlmostCAM for `sheet` (a sheet's number, with `group` when it is two takeoffs; "all": every sheet
    /// with duct runs left in the takeoff), as the classic AlmostTakeoff makes it: each sheet's takeoff as AlmostCAD TAKEOFF
    /// opens it (the program that turns it into AlmostCAM's job items is the hub's: the same one TAKEOFF sends with), the
    /// prefix each of its pieces is named with when the job is several sheets (the sheet, and its view's mark or its
    /// number when the sheet is two takeoffs), the job's name, and the words when there is nothing to cut.
    /// -> { name, all, proj?, parts: [{ sheet, prefix, takeoff }], nothing }
    pub fn almostcam_parts(&mut self, p: &Value) -> Result<Value, String> {
        self.access()?;
        let s = self.current().unwrap();
        let (_, designs) = s.reviewed();
        let choices = sheet_choices(&s.result, &designs);
        let pick = self.group(p, true, &choices)?;
        let all = pick.is_none();
        let groups: Vec<&Choice> = match &pick {
            Some(g) => vec![g],
            None => choices.iter().collect(),
        };
        // the sheets with duct runs left in the takeoff (one with none is skipped: nothing of it to cut)
        let with_runs: Vec<(&Choice, Value)> = groups
            .into_iter()
            .filter_map(|g| {
                let parts: Vec<(&almosttakeoff_planread::PlanView, &Value)> = g.plans.iter().filter_map(|&pi| designs[pi].as_ref().map(|d| (&s.result.plans[pi], d))).collect();
                let d = sheet_design(&parts, &s.name)?;
                d["runs"].as_array().is_some_and(|a| !a.is_empty()).then_some((g, d))
            })
            .collect();
        let sheet_of = |g: &Choice| s.result.plans[g.plans[0]].sheet.clone();
        let mark_of = |g: &Choice| s.result.plans[g.plans[0]].mark.clone();
        let parts: Vec<Value> = with_runs
            .iter()
            .map(|(g, d)| {
                let sheet = sheet_of(g);
                let same: Vec<&Choice> = with_runs.iter().map(|x| x.0).filter(|x| sheet_of(x) == sheet).collect();
                let prefix = if same.len() > 1 {
                    let mark = mark_of(g);
                    let unique = !mark.is_empty() && same.iter().all(|k| std::ptr::eq(*k, *g) || mark_of(k) != mark);
                    format!("{sheet} {}", if unique { mark } else { (same.iter().position(|k| std::ptr::eq(*k, *g)).unwrap_or(0) + 1).to_string() })
                } else {
                    sheet.clone()
                };
                json!({ "sheet": sheet, "prefix": prefix, "takeoff": for_almostcad(d, &s.result.air_types) })
            })
            .collect();
        let name = match &pick {
            Some(g) => Self::send_name(s, g),
            None => stem(&s.name),
        };
        let nothing = if all { "Nothing to cut: no duct run of any plan view is in the takeoff".to_string() } else { format!("Nothing to cut: no duct run of {name} is in the takeoff") };
        let mut o = json!({ "name": name, "all": all, "parts": parts, "nothing": nothing });
        if all {
            o["proj"] = json!(stem(&s.name));
        }
        Ok(o)
    }

    fn send(&mut self, p: &Value) -> Result<Value, String> {
        match p["to"].as_str() {
            Some("takeoff") => {}
            Some("almostcam") => return Err("Sending to AlmostCAM is not in this AlmostTakeoff yet: send the sheet to takeoff (or export takeoff_json) and take it on to AlmostCAM from AlmostCAD TAKEOFF.".into()),
            _ => return Err("send needs to: \"takeoff\" (AlmostCAD TAKEOFF) or \"almostcam\".".into()),
        }
        let s = self.current().unwrap();
        let choices = sheet_choices(&s.result, &s.reviewed().1);
        let g = self.group(p, false, &choices)?.unwrap();
        let name = Self::send_name(s, &g);
        let json = Self::takeoff_json(s, &g).ok_or_else(|| format!("Nothing to send to AlmostCAD: no duct run of {name} is in the takeoff"))?;
        let file = s.path.with_file_name(format!("{name}.takeoff.json"));
        let real = self.may_write(&file).map_err(|e| format!("Not sent to AlmostCAD: {e}"))?;
        std::fs::write(&real, pretty(&json)).map_err(|e| format!("Not sent to AlmostCAD: the takeoff was not written: {e}"))?;
        Ok(json!({ "sent": "takeoff", "name": name, "file": base_name(&real), "still_to_check": s.unchecked(), "note": "Rows still to check, and values from AI, go out as not yet checked. The takeoff file is beside the set: AlmostCAD TAKEOFF opens it (File > Open Takeoff)." }))
    }

    fn export(&mut self, p: &Value) -> Result<Value, String> {
        let format = p["format"].as_str().unwrap_or("");
        if !["csv", "takeoff_json", "job_json"].contains(&format) {
            return Err("export needs format: csv, takeoff_json or job_json.".into());
        }
        let path = p["path"].as_str().unwrap_or("");
        if path.is_empty() || !absolute(path) {
            return Err("export needs path: the absolute path of the file to write (C:\\...\\name.csv or .json).".into());
        }
        let lower = path.to_lowercase();
        if (format == "csv" && !lower.ends_with(".csv")) || (format != "csv" && !lower.ends_with(".json")) {
            return Err(format!("A {format} file is named .{}.", if format == "csv" { "csv" } else { "json" }));
        }
        let s = self.current().unwrap();
        let data = match format {
            "csv" => {
                let (r, designs) = s.reviewed();
                format!("\u{feff}{}", takeoff_csv(&r, &s.name, &designs))
            }
            "takeoff_json" => {
                let choices = sheet_choices(&s.result, &s.reviewed().1);
                let g = self.group(p, false, &choices)?.unwrap();
                pretty(&Self::takeoff_json(s, &g).ok_or("Nothing to write: no duct run or air device of that sheet is in the takeoff.")?)
            }
            _ => return Err("The AlmostCAM job (job_json) is not in this AlmostTakeoff yet: export takeoff_json and take it on from AlmostCAD TAKEOFF.".into()),
        };
        let real = self.may_write(Path::new(path)).map_err(|e| format!("The file was not written: {e}"))?;
        if real.exists() && p["overwrite"].as_bool() != Some(true) {
            return Err(format!("{} already exists: pass overwrite: true to replace it, or name another file.", base_name(&real)));
        }
        std::fs::write(&real, &data).map_err(|e| format!("The file was not written: {e}"))?;
        Ok(json!({ "written": base_name(&real), "bytes": data.len(), "still_to_check": s.unchecked() }))
    }
}

fn with_read(mut v: Value, read: u64) -> Value {
    v["read"] = json!(read);
    v
}

/// JSON as the JS engine writes its files (one space a level).
pub fn pretty(v: &Value) -> String {
    let mut buf = vec![];
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(b" "));
    serde::Serialize::serialize(v, &mut ser).unwrap();
    String::from_utf8(buf).unwrap()
}

/// What reviewing a set alone needs, without the tool: its model and review (the window uses these).
pub fn rows_of<'a>(model: &'a Model, review: &Review, status: Status) -> Vec<&'a Row> {
    model.rows().filter(|(_, r)| effective(r, review).status == status).map(|(_, r)| r).collect()
}
