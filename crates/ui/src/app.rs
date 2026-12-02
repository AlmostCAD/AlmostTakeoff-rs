//! The AlmostTakeoff window's state: the sets open (one tab each, Home with the recent sets when none is shown), the set
//! being read on its own thread, what each tab shows, the review's changes (each one step of Undo and Redo, kept
//! beside the set at once), the exports through the Save dialog, and the framework's hooks each frame.

use crate::camera::Camera;
use crate::render::Renderer;
use crate::set::{Export, Loaded, Loading};
use almosttakeoff_fonts::library::GlyphStore;
use almosttakeoff_review::{clear_item, field_error, is_glyph_row, set_item, Patch, Status};
use egui::{TextureHandle, TextureOptions};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::Arc;
use web_time::Instant;

/// The app id: the Wayland app id and the name the window's settings are kept under.
pub const APP_ID: &str = "almosttakeoff";
/// The window's title.
pub const TITLE: &str = "AlmostTakeoff";
/// How long Show rings a row on its sheet.
pub const RING_SECONDS: f32 = 3.0;

/// Picks a set to open (the window's Open dialog).
pub type Picker = Box<dyn FnMut() -> Option<PathBuf>>;
/// Asks where to save: (title, folder, file name, extension) -> the path (the window's Save dialog).
pub type Saver = Box<dyn FnMut(&str, Option<&Path>, &str, &str) -> Option<PathBuf>>;

/// What the reading thread tells (native only: the web reads in steps).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
enum Msg {
    Progress(usize, usize),
    Done(Box<Result<Loaded, String>>),
}

/// A set being read: on a thread of its own (native), or a few sheets a frame (the web, which has no threads).
enum Reading {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Thread(Receiver<Msg>),
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Steps(Box<Option<Loading>>),
}

/// One call of the control channel as it reaches the window: the method, its params, where the answer goes
/// (`{ok: true, result}` or `{ok: false, error}`).
pub struct ControlCall {
    pub method: String,
    pub params: serde_json::Value,
    pub reply: std::sync::mpsc::Sender<serde_json::Value>,
}

impl ControlCall {
    /// A call and the receiver its answer comes on.
    pub fn new(method: &str, params: serde_json::Value) -> (ControlCall, Receiver<serde_json::Value>) {
        let (reply, answer) = channel();
        (ControlCall { method: method.to_string(), params, reply }, answer)
    }
}

/// Told whether any open set's review changed since the host last took it (the web: `almosttakeoff:dirty`).
pub type DirtyHook = Box<dyn FnMut(bool)>;
/// Hands a host the file an export made, (name, bytes), for its Save box (the web: `almosttakeoff:save`).
pub type ExportHook = Box<dyn FnMut(&str, Vec<u8>)>;
/// Asks a host to pick a set and open it (the web: `almosttakeoff:pick`; the host opens it with `open`).
pub type OpenHook = Box<dyn FnMut()>;
/// Asks a host to send a sheet's takeoff on: (to: "almostcam", the sheet's number or "all") - the web: `almosttakeoff:send`.
pub type SendHook = Box<dyn FnMut(&str, &[(&str, String)])>;
/// Hands a host the pictures OCR needs read (the web: `almosttakeoff:ocr`; the hub runs Tesseract and answers with
/// `ocr_answers`).
pub type OcrHook = Box<dyn FnMut(Vec<almosttakeoff_pipeline::ocr::OcrAsk>)>;
/// Tells a host a character the person taught the glyph library (key, Some(character)) or had it forget (key, None):
/// the web, whose library the hub keeps (`almosttakeoff:glyphs`).
pub type GlyphHook = Box<dyn FnMut(&str, Option<&str>)>;
/// Hands a host the glyphs no font names in a set just opened, (fingerprint, font name) each, so it can learn them from
/// the same fonts installed on the PC (the web: `almosttakeoff:fonts`; the host teaches the library what it learned,
/// hands it in with `glyphs` and asks for `set.reread`).
pub type FontsHook = Box<dyn FnMut(&str, Vec<(String, String)>)>;

struct Job {
    name: String,
    path: PathBuf,
    reading: Reading,
    /// Pictures OCR asked the host to read and not answered yet.
    ocr_waiting: usize,
    /// Read Again: the tab (its key) whose set this reading replaces.
    again: Option<u64>,
}

/// How long the web window reads sheets in one frame before it draws again.
const STEP_BUDGET_MS: f64 = 30.0;

/// A fix being typed (the classic's Edit a Row): the row, each of its values (key, label, the text as typed, the text
/// as it opened), Leave it out (as it opened, and now), what is wrong with it.
pub(crate) struct Fixing {
    pub id: String,
    pub values: Vec<(String, String, String, String)>,
    pub omit: bool,
    pub error: Option<String>,
}

/// One open set and what its tab shows.
pub struct Doc {
    /// The tab's key.
    pub key: u64,
    pub set: Loaded,
    /// The page shown (1 up).
    pub selected: usize,
    pub camera: Camera,
    pub(crate) fit_next: bool,
    pub(crate) renderer: Renderer,
    pub(crate) texture: Option<(usize, f32, TextureHandle)>,
    pub(crate) asked: Option<(usize, f32)>,
    pub(crate) fixing: Option<Fixing>,
    /// The row Show went to, and when the ring stops.
    pub(crate) focus: Option<(String, Instant)>,
    /// Show asked for: centre on this row next frame.
    pub(crate) show_next: Option<String>,
    /// The row being looked at (picked in a list, on the sheet, or by Next to Check): Accept, Fix, Leave out, Show and
    /// Use the Reading act on it.
    pub picked: Option<String>,
    /// The list shown on the right (a list's id); None: To check, every row the reading flagged.
    pub list: Option<String>,
    /// Scroll the list to this row in the next frame.
    pub(crate) reveal: Option<String>,
    /// Where the sheet was last drawn in the window.
    pub(crate) view: Option<egui::Rect>,
    /// Read a Duct Plan: the box being dragged, or its name and scale being given.
    pub marking: Option<crate::plans::Marking>,
    /// The menu a right click opened (on the sheet, or on a sheet in the list).
    pub(crate) menu: Option<SheetMenu>,
    /// The sheets sorted into layers, and what a click with layers on named.
    pub layers: crate::layers_view::LayerCache,
    /// The list's table sorted by a column: (the list, the column's key, descending).
    pub sort: Option<(String, String, bool)>,
    /// Only the rows AI control did (Only what AI did).
    pub ai_only: bool,
}

/// The menu a right click opened: on sheet `n`, at a place in the window, over a point of the sheet (sheet points;
/// none from the sheet list).
#[derive(Clone, Debug)]
pub(crate) struct SheetMenu {
    pub n: usize,
    pub at: egui::Pos2,
    pub p: Option<[f64; 2]>,
}

impl Doc {
    /// The page drawn into the view and its scale (pixels per PDF point), once its pixels have come.
    pub fn drawn(&self) -> Option<(usize, f32)> {
        self.texture.as_ref().map(|t| (t.0, t.1))
    }

    /// The row being rung, while it is.
    pub fn ringing(&self) -> Option<&str> {
        self.focus.as_ref().filter(|f| f.1 > Instant::now()).map(|f| f.0.as_str())
    }

    /// Where the sheet was last drawn in the window (none before it is drawn).
    pub fn view_rect(&self) -> Option<egui::Rect> {
        self.view
    }

    /// A point of the page as drawn, where it is in the window now (none before the sheet is drawn).
    pub fn screen_of(&self, p: [f64; 2]) -> Option<egui::Pos2> {
        let sheet = self.set.sheets.iter().find(|s| s.n == self.selected)?;
        let view = self.view?;
        Some(self.camera.to_screen(view, sheet.page, p[0], p[1]))
    }

    /// The row looked at: picked, its list shown (To check keeps showing it when it flagged the row), the list scrolled
    /// to it, and shown on its sheet when `show`.
    pub(crate) fn pick(&mut self, id: &str, show: bool) {
        let Some(row) = self.set.row(id) else { return };
        let in_view = match self.list.as_deref() {
            None => row.status0 == almosttakeoff_review::Status::Check,
            Some(l) => l == row.list,
        };
        if !in_view {
            self.list = Some(row.list.clone());
        }
        self.picked = Some(id.to_string());
        self.reveal = Some(id.to_string());
        self.fixing = self.fixing.take().filter(|f| f.id == id);
        if show {
            self.show(id);
        }
    }

    /// Centres the sheet on a row's place, zooms in on it and rings it for a few seconds.
    pub(crate) fn show(&mut self, id: &str) {
        let Some(page) = self.set.row(id).and_then(|r| r.page) else { return };
        self.selected = page;
        self.fit_next = false;
        self.show_next = Some(id.to_string());
        self.focus = Some((id.to_string(), Instant::now() + std::time::Duration::from_secs_f32(RING_SECONDS)));
    }
}

/// A set the window opened once, for Home.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Recent {
    pub path: PathBuf,
    /// When, seconds since 1970.
    pub opened: i64,
}

/// The window's state.
pub struct TakeoffApp {
    pub(crate) ctx: egui::Context,
    job: Option<Job>,
    pub(crate) progress: Option<(usize, usize)>,
    pub(crate) error: Option<String>,
    /// What the last action said (an export written, a review kept elsewhere).
    pub note: Option<String>,
    pub docs: Vec<Doc>,
    /// The set's tab shown (None: Home, or a building model's tab).
    pub active: Option<usize>,
    /// The building models open, a tab each.
    pub models: Vec<crate::models::ModelDoc>,
    /// The building model's tab shown.
    pub shown_model: Option<usize>,
    next_key: u64,
    pub(crate) recent: Vec<Recent>,
    pub(crate) recent_view: craft::ui::shell::RecentView,
    pub(crate) recent_sort: craft::ui::shell::RecentSort,
    data: Option<PathBuf>,
    picker: Option<Picker>,
    saver: Option<Saver>,
    /// The key bindings the window changes (kept, so the runtime builds its keymap once).
    keys: Arc<craft::keymap::Overrides>,
    /// The control channel's calls, answered each frame.
    control: Option<Receiver<ControlCall>>,
    /// Sets the host hands over without the control channel (the web host bridge's `almosttakeoff:open`).
    opens: Option<Receiver<(String, Vec<u8>)>>,
    dirty_hook: Option<DirtyHook>,
    last_dirty: bool,
    /// Where an export goes when the window has no Save dialog of its own (the web: the hub's Save box).
    export_hook: Option<ExportHook>,
    /// What Open asks when the window has no Open dialog of its own (the web: the hub's).
    open_hook: Option<OpenHook>,
    /// Where OCR's pictures go when a host reads them (the web in the hub); none: the window's own Tesseract, if any.
    ocr_hook: Option<OcrHook>,
    /// Where Send to AlmostCAM goes (the hub); none: the window has no such button.
    send_hook: Option<SendHook>,
    /// What Compare With Earlier Set asks when the window has no Open dialog of its own (the web: the hub's).
    pub(crate) compare_hook: Option<crate::compare_view::CompareHook>,
    /// Your own CSV layouts (Export Layouts) and Export CSV's choice of one.
    pub layouts: crate::layouts_view::Layouts,
    /// Where a layout goes to be kept when the host keeps the templates (the web: the hub's library).
    pub(crate) layout_hook: Option<crate::layouts_view::LayoutHook>,
    /// The host said it reads OCR's pictures (`ocr_host`): the hook is used.
    ocr_host: bool,
    /// How a sheet that needs OCR is said to need it where no OCR can run here (the end of the set's note).
    pub(crate) ocr_missing: String,
    /// The window's buttons where they were last drawn: (a key of its own, its name, its place, can it be pressed).
    pub(crate) places: std::collections::BTreeMap<String, (String, egui::Rect, bool)>,
    /// The glyph library the sets are read through (the characters a person taught): the shared file on a PC, what
    /// the host hands over on the web (`glyphs`).
    pub glyphs: GlyphStore,
    glyph_hook: Option<GlyphHook>,
    fonts_hook: Option<FontsHook>,
    /// Ask AI and AI Fill: the host that asks the AI, its server, their windows.
    pub ai: crate::ask_view::Ai,
    /// The commands run lately, newest first, with when (ms): Help's F1 context.
    pub(crate) ran: Vec<(String, u64)>,
    /// The panels where they were last drawn: what F1 names when the pointer is over no button.
    pub(crate) panels: Vec<(crate::sets_view::Panel, egui::Rect)>,
    /// Esc was pressed this frame (seen in the raw input).
    pub(crate) escape: bool,
    /// How a set the host handed over was converted (a DWG: "libredwg", "oda", "builtin"), by its path.
    pub converted: std::collections::HashMap<PathBuf, String>,
}

/// How a sheet that needs OCR is said to need it when no OCR runs here.
#[cfg(not(target_arch = "wasm32"))]
pub const OCR_MISSING: &str = "which needs Tesseract: put it beside AlmostTakeoff (tesseract\\tesseract.exe), or name it in ALMOSTTAKEOFF_TESSERACT";
#[cfg(target_arch = "wasm32")]
pub const OCR_MISSING: &str = "which the web version of AlmostTakeoff cannot run: open the set in AlmostTakeoff in AlmostCAD on a PC";

/// Installs the framework's runtime on the window's context, once, before the app is made. Tests pass
/// `craft::window::system::NoWindows`.
pub fn install(ctx: &egui::Context, windows: Arc<dyn craft::window::system::WindowSystem>) -> Result<(), String> {
    use craft::host::target::ShellInfo;
    // (the browser draws the page's frame and opens no OS windows: no backend, no app id there)
    #[cfg(not(target_arch = "wasm32"))]
    let spec = craft::ui::InstallSpec::new(ShellInfo::default().backend(craft::host::target::Backend::from_env()), windows).app_id(APP_ID);
    #[cfg(target_arch = "wasm32")]
    let spec = craft::ui::InstallSpec::new(ShellInfo::default(), windows);
    let fonts = craft::ui::fonts::UiFonts::new(&craft::ui::fonts::I18nScripts);
    craft::ui::shell::embed::install(ctx, spec, &fonts).map(drop).map_err(|e| format!("the window could not be set up: {e}"))
}

/// The window's key bindings: F6 left to the sheet (it fits the sheet), not the pane move.
fn key_overrides() -> craft::keymap::Overrides {
    use craft::ui::runtime::commands::{CommandSet as _, NavCommand};
    let mut keys = craft::keymap::Overrides::default();
    keys.insert(NavCommand::NextPane.id(), vec![]);
    keys.insert(NavCommand::PreviousPane.id(), vec![]);
    keys
}

/// The frame input the runtime reads each frame. The framework's colours follow the system's light or dark mode, as the
/// window's own panels do (its default, light, left the panels dark and their words light-on-light under a dark system
/// or a dark hub).
fn frame_input(keys: &Arc<craft::keymap::Overrides>) -> craft::ui::runtime::frame::FrameInput {
    use craft::ui::runtime::commands::CommandInput;
    let root = craft::ui::runtime::env::RootEnv::new().mode(craft::theme::ModeChoice::System);
    craft::ui::runtime::frame::FrameInput::new(root).commands(CommandInput::new().overrides(keys.clone()))
}

/// The app's data folder: beside the glyph library's (…/JDCAD/almosttakeoff).
pub fn default_data_dir() -> Option<PathBuf> {
    almosttakeoff_fonts::library::default_path().and_then(|p| p.parent().and_then(Path::parent).map(|d| d.join("almosttakeoff")))
}

fn now_secs() -> i64 {
    web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// The time now as ISO 8601 (UTC, to the second): when a review item was made (the browser's clock on the web).
pub fn now_text() -> String {
    let secs = now_secs();
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

impl TakeoffApp {
    /// A window with no set open. data: the app's data folder (its recent sets, the reviews it cannot keep beside
    /// their sets); None keeps nothing.
    pub fn new(ctx: &egui::Context, data: Option<PathBuf>) -> TakeoffApp {
        let recent = data.as_ref().and_then(|d| std::fs::read_to_string(d.join("recent.json")).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        TakeoffApp {
            ctx: ctx.clone(),
            job: None,
            progress: None,
            error: None,
            note: None,
            docs: vec![],
            active: None,
            next_key: 1,
            recent,
            recent_view: craft::ui::shell::RecentView::default(),
            recent_sort: craft::ui::shell::RecentSort::default(),
            data: data.clone(),
            picker: None,
            saver: None,
            keys: Arc::new(key_overrides()),
            control: None,
            opens: None,
            dirty_hook: None,
            last_dirty: false,
            export_hook: None,
            open_hook: None,
            compare_hook: None,
            layouts: Default::default(),
            layout_hook: None,
            ocr_hook: None,
            send_hook: None,
            ocr_host: false,
            models: Vec::new(),
            shown_model: None,
            ocr_missing: OCR_MISSING.to_string(),
            places: Default::default(),
            glyphs: data.as_ref().and_then(|d| d.parent()).map(|p| GlyphStore::open(p.join("jdtakeoff").join("glyphs.json"))).unwrap_or_default(),
            glyph_hook: None,
            fonts_hook: None,
            ai: Default::default(),
            ran: Vec::new(),
            panels: Vec::new(),
            escape: false,
            converted: Default::default(),
        }
    }

    /// A set opened with glyphs no font names asks `hook` (set id, [(fingerprint, font)]) once, to learn them from the
    /// fonts installed on the PC.
    pub fn on_fonts(&mut self, hook: FontsHook) {
        self.fonts_hook = Some(hook);
    }

    /// A taught or forgotten character goes to `hook` too (a host that keeps the glyph library).
    pub fn on_glyphs(&mut self, hook: GlyphHook) {
        self.glyph_hook = Some(hook);
    }

    /// The glyph library the host keeps (the web: the hub's), from its JSON (fingerprint -> character): the sets read
    /// from now on are read through it.
    pub fn set_glyphs(&mut self, library: &str) {
        self.glyphs = GlyphStore::from_json(library);
    }

    /// The library as a reading takes it (a copy that lives as long as the program: a few bytes a reading), none when
    /// it is empty.
    pub(crate) fn reading_library(&self) -> Option<&'static GlyphStore> {
        (!self.glyphs.is_empty()).then(|| &*Box::leak(Box::new(self.glyphs.clone())))
    }

    /// Gives the window its Open dialog.
    pub fn set_picker(&mut self, picker: Picker) {
        self.picker = Some(picker);
    }

    /// Hands the window the control channel's calls (each answered in the next frame through `control::handle`).
    pub fn attach_control(&mut self, calls: Receiver<ControlCall>) {
        self.control = Some(calls);
    }

    /// Hands the window the sets a host opens by message: (name, bytes).
    pub fn attach_opens(&mut self, opens: Receiver<(String, Vec<u8>)>) {
        self.opens = Some(opens);
    }

    /// Exports go to `hook` (name, bytes) when the window has no Save dialog: the host saves them where the person says.
    pub fn on_export(&mut self, hook: ExportHook) {
        self.export_hook = Some(hook);
    }

    /// Open asks `hook` when the window has no Open dialog: the host picks a set and opens it.
    pub fn on_open(&mut self, hook: OpenHook) {
        self.open_hook = Some(hook);
    }

    /// OCR's pictures can go to `hook` (a host that runs Tesseract), once the host says it reads them (`set_ocr_host`);
    /// its answers come back through `ocr_answers`. A set is then read a few sheets a frame (as on the web), so the
    /// window can wait for them.
    pub fn on_ocr(&mut self, hook: OcrHook) {
        self.ocr_hook = Some(hook);
    }

    /// Send to AlmostCAM goes to `hook` (to, and what goes: the sheet's number or "all"; a building model's level):
    /// the window shows the buttons.
    pub fn on_send(&mut self, hook: SendHook) {
        self.send_hook = Some(hook);
    }

    pub(crate) fn can_send(&self) -> bool {
        self.send_hook.is_some()
    }

    /// Asks the host to send the sheet shown (or "all") to AlmostCAM.
    pub fn send_almostcam(&mut self, all: bool) {
        let sheet = if all { "all".to_string() } else { self.doc().and_then(|d| d.set.sheets.iter().find(|s| s.n == d.selected)).map(|s| s.number.clone()).unwrap_or_default() };
        if let Some(h) = self.send_hook.as_mut() {
            h("almostcam", &[("sheet", sheet)]);
        }
    }

    /// Asks the host to send the sheet shown to AlmostCAD TAKEOFF (its takeoff as `export almostcad` gives it).
    pub fn send_almostcad(&mut self) {
        let sheet = self.doc().and_then(|d| d.set.sheets.iter().find(|s| s.n == d.selected)).map(|s| s.number.clone()).unwrap_or_default();
        if let Some(h) = self.send_hook.as_mut() {
            h("almostcad", &[("sheet", sheet)]);
        }
    }

    /// The host says whether it reads OCR's pictures; `missing`: how a sheet that needs OCR is said to need it when it
    /// does not (None: the window's own words).
    pub fn set_ocr_host(&mut self, reads: bool, missing: Option<String>) {
        self.ocr_host = reads;
        if let Some(m) = missing.filter(|m| !m.trim().is_empty()) {
            self.ocr_missing = m;
        }
    }

    /// Records where a button was drawn this pass, under `key` (one of its own), for the host's Show me (`ui.find`).
    pub(crate) fn place(&mut self, key: impl Into<String>, name: &str, rect: egui::Rect, enabled: bool) {
        self.places.insert(key.into(), (name.to_string(), rect, enabled));
    }

    /// The host's OCR answers: each picture's words by its key; `failed`: it could not read (the reading goes on
    /// without, its notes saying why).
    pub fn ocr_answers(&mut self, answers: Vec<(String, Vec<almosttakeoff_pipeline::ocr::TessWord>)>, failed: Option<&str>) -> Result<usize, String> {
        let Some(job) = self.job.as_mut() else { return Err("No set is being read.".into()) };
        let Reading::Steps(l) = &mut job.reading else { return Err("This set is not waiting for OCR.".into()) };
        let Some(loading) = l.as_mut().as_mut() else { return Err("This set is not waiting for OCR.".into()) };
        let n = answers.len();
        loading.ocr_answered(answers);
        if let Some(why) = failed {
            loading.ocr_failed(why);
            job.ocr_waiting = 0;
        } else {
            job.ocr_waiting = job.ocr_waiting.saturating_sub(n);
        }
        self.ctx.request_repaint();
        Ok(job.ocr_waiting)
    }

    /// OCR is asked of the host.
    fn asks_ocr(&self) -> bool {
        self.ocr_host && self.ocr_hook.is_some()
    }

    /// Pictures OCR is waiting for from the host (0: none).
    pub fn ocr_waiting(&self) -> usize {
        self.job.as_ref().map(|j| j.ocr_waiting).unwrap_or(0)
    }

    /// Tells `hook` whenever any open set's review changes from kept to not kept, or back.
    pub fn on_dirty(&mut self, hook: DirtyHook) {
        self.dirty_hook = Some(hook);
    }

    /// Answers the control channel's calls waiting.
    fn answer_calls(&mut self) {
        let opened: Vec<(String, Vec<u8>)> = self.opens.as_ref().map(|o| o.try_iter().collect()).unwrap_or_default();
        for (name, bytes) in opened {
            if let Some(i) = self.docs.iter().position(|d| d.set.name == name) {
                self.close(i);
            }
            self.open_bytes(PathBuf::from(name), bytes, None);
        }
        let calls: Vec<ControlCall> = self.control.as_ref().map(|c| c.try_iter().collect()).unwrap_or_default();
        for c in calls {
            let answer = match crate::control::handle(self, &c.method, &c.params) {
                Ok(result) => serde_json::json!({ "ok": true, "result": result }),
                Err(error) => serde_json::json!({ "ok": false, "error": error }),
            };
            let _ = c.reply.send(answer);
        }
        let dirty = self.docs.iter().any(|d| d.set.dirty);
        if dirty != self.last_dirty {
            self.last_dirty = dirty;
            if let Some(h) = self.dirty_hook.as_mut() {
                h(dirty);
            }
        }
    }

    /// Gives the window its Save dialog.
    pub fn set_saver(&mut self, saver: Saver) {
        self.saver = Some(saver);
    }

    /// Opens a set (a PDF or a DXF) from the disk: read on a thread, the window told after each sheet. A set already
    /// open is shown.
    pub fn open_path(&mut self, path: PathBuf) {
        if let Some(i) = self.docs.iter().position(|d| d.set.path == path) {
            self.active = Some(i);
            self.shown_model = None;
            return;
        }
        if let Some(i) = self.models.iter().position(|m| m.path == path) {
            self.show_model(i);
            return;
        }
        let name = crate::set::file_name_of(&path);
        match std::fs::read(&path) {
            Ok(bytes) => self.open_bytes(path, bytes, None),
            Err(e) => self.error = Some(format!("{name}: the file could not be read: {e}")),
        }
    }

    /// Opens a set from its bytes (the web: the hub hands them over). path: where it is, or only its name; review:
    /// the review's text kept with the set (`<file>.review.json`), when the caller has it.
    pub fn open_bytes(&mut self, path: PathBuf, bytes: Vec<u8>, review: Option<String>) {
        self.read_bytes(path, bytes, review, None);
    }

    /// Read Again: the set shown read anew from its file's bytes, through the glyph library as it is now (a character
    /// just taught is read on every sheet), its review kept; the tab stays open meanwhile and takes the new reading.
    pub fn read_again(&mut self) {
        if self.job.is_some() {
            return;
        }
        let Some(d) = self.doc() else { return };
        let (path, bytes, review, key) = (d.set.path.clone(), d.set.source.as_ref().clone(), d.set.review_text(), d.key);
        self.read_bytes(path, bytes, Some(review), Some(key));
    }

    fn read_bytes(&mut self, path: PathBuf, bytes: Vec<u8>, review: Option<String>, again: Option<u64>) {
        let name = crate::set::file_name_of(&path);
        self.error = None;
        if almosttakeoff_modelread::is_model_file(&name) {
            if name.to_ascii_lowercase().ends_with(".rvt") {
                self.error = Some(format!("{name}: a Revit file opens in AlmostTakeoff in AlmostCAD, whose Revit reader reads it"));
                return;
            }
            let _ = self.open_model(path, &String::from_utf8_lossy(&bytes), None, None);
            return;
        }
        self.progress = Some((0, 0));
        // (in steps between frames: on the web, which has no threads, and wherever a host reads OCR's pictures)
        let steps = cfg!(target_arch = "wasm32") || self.asks_ocr();
        if steps {
            match Loading::new_with(&path, bytes, self.data.as_deref(), review, self.reading_library()).map(|l| l.ocr_missing(&self.ocr_missing)) {
                Ok(l) => self.job = Some(Job { name, path, reading: Reading::Steps(Box::new(Some(l))), ocr_waiting: 0, again }),
                Err(e) => {
                    self.progress = None;
                    self.error = Some(format!("{name}: {e}"));
                }
            }
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let reading = {
            let (tx, rx) = channel();
            let ctx = self.ctx.clone();
            let (at, data, missing, lib) = (path.clone(), self.data.clone(), self.ocr_missing.clone(), self.reading_library());
            std::thread::Builder::new()
                .name("reading the set".into())
                .spawn(move || {
                    let done = Loading::new_with(&at, bytes, data.as_deref(), review, lib).map(|l| l.ocr_missing(&missing)).map(|mut l| {
                        while let Some((d, t)) = l.step() {
                            let _ = tx.send(Msg::Progress(d, t));
                            ctx.request_repaint();
                        }
                        l.finish()
                    });
                    let _ = tx.send(Msg::Done(Box::new(done)));
                    ctx.request_repaint();
                })
                .expect("a thread to read the set on");
            Reading::Thread(rx)
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.job = Some(Job { name, path, reading, ocr_waiting: 0, again });
        }
    }

    /// Opens a building model from its IFC text (a .rvt: the text the hub's Revit reader wrote, with the parameters
    /// and the note it handed over). The same model open already (by its path) is read again in its tab.
    pub fn open_model(&mut self, path: PathBuf, text: &str, params: Option<&serde_json::Value>, note: Option<&str>) -> Result<usize, String> {
        let name = crate::set::file_name_of(&path);
        self.error = None;
        let read = match almosttakeoff_modelread::read_model_file(&name, text, params, note) {
            Ok(r) => r,
            Err(e) => {
                let e = match e.strip_prefix(&format!("{name} ")) {
                    Some(rest) => format!("{name}: it {rest}"),
                    None => e,
                };
                self.error = Some(e.clone());
                return Err(e);
            }
        };
        let i = match self.models.iter().position(|m| m.path == path) {
            Some(i) => {
                let key = self.models[i].key;
                self.models[i] = crate::models::ModelDoc::new(key, path.clone(), read);
                i
            }
            None => {
                let key = self.next_key;
                self.next_key += 1;
                self.models.push(crate::models::ModelDoc::new(key, path.clone(), read));
                self.models.len() - 1
            }
        };
        self.show_model(i);
        self.remember(&path);
        Ok(i)
    }

    /// Shows building model i's tab.
    pub fn show_model(&mut self, i: usize) {
        if i < self.models.len() {
            self.shown_model = Some(i);
            self.active = None;
        }
    }

    /// The building model shown.
    pub fn model(&self) -> Option<&crate::models::ModelDoc> {
        self.shown_model.and_then(|i| self.models.get(i))
    }

    /// Closes building model i's tab.
    pub fn close_model(&mut self, i: usize) {
        if i < self.models.len() {
            self.models.remove(i);
            self.shown_model = match self.shown_model {
                Some(a) if a == i => None,
                Some(a) if a > i => Some(a - 1),
                a => a,
            };
        }
    }

    /// Asks the host to send a level of the model shown to AlmostCAD TAKEOFF ("almostcad") or AlmostCAM ("almostcam").
    pub fn send_model_level(&mut self, to: &str, level: usize) {
        let Some(m) = self.model() else { return };
        let id = format!("model{}", m.key);
        if let Some(h) = self.send_hook.as_mut() {
            h(to, &[("model", id), ("level", level.to_string())]);
        }
    }

    /// Writes a level of the model shown as a CSV where the Save dialog says (the web: the hub's Save box).
    pub fn save_model_csv(&mut self, level: usize) -> Result<Option<PathBuf>, String> {
        let Some(m) = self.model() else { return Err("No building model is shown".into()) };
        let (name, text) = m.csv(level);
        let folder = m.path.parent().map(Path::to_path_buf).filter(|p| !p.as_os_str().is_empty());
        if self.saver.is_none() {
            if let Some(hand) = self.export_hook.as_mut() {
                hand(&name, text.into_bytes());
                self.note = Some(format!("{name}: choose where it goes"));
                return Ok(None);
            }
        }
        let Some(saver) = self.saver.as_mut() else { return Err("This window has no Save dialog".into()) };
        let Some(path) = saver("Export CSV", folder.as_deref(), &name, "csv") else { return Ok(None) };
        std::fs::write(&path, text).map_err(|e| format!("{} was not written: {e}", path.display()))?;
        self.note = Some(format!("Wrote {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        Ok(Some(path))
    }

    /// What Compare With Earlier Set asks of a host to pick the earlier set (the web).
    pub fn on_compare(&mut self, hook: crate::compare_view::CompareHook) {
        self.compare_hook = Some(hook);
    }

    /// A file picked with the window's Open dialog (none: no dialog, or cancelled).
    pub(crate) fn pick_path(&mut self) -> Option<PathBuf> {
        self.picker.as_mut().and_then(|p| p())
    }

    /// Asks for a set with the Open dialog and opens it.
    pub fn open_dialog(&mut self) {
        if let Some(picker) = self.picker.as_mut() {
            if let Some(path) = picker() {
                self.open_path(path);
            }
        } else if let Some(ask) = self.open_hook.as_mut() {
            ask();
        }
    }

    pub(crate) fn has_saver(&self) -> bool {
        self.saver.is_some()
    }

    pub(crate) fn can_compare(&self) -> bool {
        self.picker.is_some() || self.compare_hook.is_some()
    }

    pub(crate) fn has_picker(&self) -> bool {
        self.picker.is_some() || self.open_hook.is_some()
    }

    /// The reading under way dropped (Stop): the set is not opened.
    pub(crate) fn stop_job(&mut self) {
        self.job = None;
        self.progress = None;
    }

    /// Whether a set is being read, and its name.
    pub fn reading(&self) -> Option<&str> {
        self.job.as_ref().map(|j| j.name.as_str())
    }

    /// What went wrong opening the last set.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// What the last action said.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// The tab shown.
    pub fn doc(&self) -> Option<&Doc> {
        self.active.and_then(|i| self.docs.get(i))
    }

    pub fn doc_mut(&mut self) -> Option<&mut Doc> {
        self.active.and_then(|i| self.docs.get_mut(i))
    }

    /// The recent sets, newest first.
    pub fn recent(&self) -> &[Recent] {
        &self.recent
    }

    /// Shows page n of the tab shown.
    pub fn select(&mut self, n: usize) {
        if let Some(d) = self.doc_mut() {
            if d.selected != n {
                d.selected = n;
                d.fit_next = true;
            }
        }
    }

    /// Closes tab i.
    pub fn close(&mut self, i: usize) {
        if i < self.docs.len() {
            self.docs.remove(i);
            self.active = match self.active {
                Some(a) if a == i => (!self.docs.is_empty()).then(|| i.min(self.docs.len() - 1)),
                Some(a) if a > i => Some(a - 1),
                a => a,
            };
        }
    }

    fn remember(&mut self, path: &Path) {
        self.recent.retain(|r| r.path != path);
        self.recent.insert(0, Recent { path: path.to_path_buf(), opened: now_secs() });
        self.recent.truncate(20);
        self.save_recent();
    }

    pub(crate) fn forget_recent(&mut self, path: Option<&Path>) {
        match path {
            Some(p) => self.recent.retain(|r| r.path != p),
            None => self.recent.clear(),
        }
        self.save_recent();
    }

    fn save_recent(&self) {
        if let Some(d) = &self.data {
            let _ = std::fs::create_dir_all(d);
            let _ = std::fs::write(d.join("recent.json"), serde_json::to_string_pretty(&self.recent).unwrap_or_default());
        }
    }

    /// Takes what the reading thread told, and the pages drawn.
    fn poll(&mut self) {
        let mut done = None;
        let mut no_hook: Option<OcrHook> = None;
        let ocr_hook = if self.ocr_host { &mut self.ocr_hook } else { &mut no_hook };
        let waiting = self.job.as_ref().map(|j| j.ocr_waiting).unwrap_or(0);
        let mut asked = None;
        match self.job.as_mut().map(|j| &mut j.reading) {
            Some(Reading::Thread(rx)) => {
                for m in rx.try_iter() {
                    match m {
                        Msg::Progress(d, t) => self.progress = Some((d, t)),
                        Msg::Done(r) => done = Some(*r),
                    }
                }
            }
            Some(Reading::Steps(l)) => {
                // a few sheets, then the frame is drawn (the progress line moves) and the next frame reads on
                let until = web_time::Instant::now() + std::time::Duration::from_secs_f64(STEP_BUDGET_MS / 1000.0);
                let mut finished = false;
                if let Some(loading) = l.as_mut().as_mut() {
                    loop {
                        match loading.step() {
                            Some(p) => self.progress = Some(p),
                            None => {
                                finished = true;
                                break;
                            }
                        }
                        if web_time::Instant::now() >= until {
                            break;
                        }
                    }
                }
                if finished {
                    match ocr_hook.as_mut() {
                        // read on with the host's OCR: ask, wait for its answers (a call wakes the window), ask again
                        Some(hand) if waiting == 0 => {
                            let asks = l.as_mut().as_mut().map(|x| x.ocr_asks()).unwrap_or_default();
                            if asks.is_empty() {
                                done = l.take().map(|x| Ok(x.finish()));
                            } else {
                                asked = Some(asks.len());
                                hand(asks);
                            }
                        }
                        Some(_) => {}
                        None => done = l.take().map(|x| Ok(x.finish())),
                    }
                }
                if !finished || done.is_some() {
                    self.ctx.request_repaint();
                }
            }
            None => {}
        }
        if let (Some(n), Some(job)) = (asked, self.job.as_mut()) {
            job.ocr_waiting = n;
        }
        if let Some(r) = done {
            let job = self.job.take().expect("the job that finished");
            self.progress = None;
            match r {
                Ok(mut set) if job.again.is_some_and(|k| self.docs.iter().any(|d| d.key == k)) => {
                    // Read Again: the tab takes the new reading, on the sheet it shows, the row looked at kept when it is there
                    let d = self.docs.iter_mut().find(|d| Some(d.key) == job.again).expect("the tab read again");
                    // (a plan marked or taken away moves the others' numbers: the checks follow their views)
                    let moved = almosttakeoff_review::remap_plan_items(set.review(), &d.set.result.plans, &set.result.plans);
                    if moved != *set.review() {
                        set.history = almosttakeoff_review::History::new(moved);
                        set.save_review();
                    }
                    // (the compare made before stays with the set: its Changes list again)
                    if let Some(c) = d.set.changes.take() {
                        set.model.put_list(almosttakeoff_review::compare::changes_list(&c.changes, &c.file));
                        set.changes = Some(c);
                    }
                    d.marking = None;
                    d.menu = None;
                    let folded = std::mem::take(&mut d.layers.folded);
                    d.layers = crate::layers_view::LayerCache { folded, ..Default::default() };
                    if !set.sheets.iter().any(|s| s.n == d.selected) {
                        d.selected = set.sheets.first().map(|s| s.n).unwrap_or(1);
                        d.fit_next = true;
                    }
                    if d.picked.as_deref().is_some_and(|id| set.row(id).is_none()) {
                        d.picked = None;
                    }
                    if d.list.as_deref().is_some_and(|l| set.model.list(l).is_none()) {
                        d.list = None;
                    }
                    d.fixing = None;
                    d.set = set;
                    let ctx = self.ctx.clone();
                    d.renderer = Renderer::new(d.set.pdf.clone(), move || ctx.request_repaint());
                    (d.texture, d.asked) = (None, None);
                }
                Ok(set) => {
                    let ctx = self.ctx.clone();
                    let renderer = Renderer::new(set.pdf.clone(), move || ctx.request_repaint());
                    let selected = set.sheets.first().map(|s| s.n).unwrap_or(1);
                    let key = self.next_key;
                    self.next_key += 1;
                    // glyphs no font names: the host may learn them from the same fonts on the PC (once, not on Read Again)
                    if let Some(h) = self.fonts_hook.as_mut().filter(|_| !set.result.unknown_glyphs.is_empty()) {
                        h(&format!("set{key}"), set.result.unknown_glyphs.iter().map(|g| (g.key.clone(), g.font.clone())).collect());
                    }
                    self.docs.push(Doc { key, set, selected, camera: Camera::default(), fit_next: true, renderer, texture: None, asked: None, fixing: None, focus: None, show_next: None, picked: None, list: None, reveal: None, view: None, marking: None, menu: None, layers: Default::default(), sort: None, ai_only: false });
                    self.active = Some(self.docs.len() - 1);
                    self.shown_model = None;
                    self.remember(&job.path);
                }
                Err(e) => self.error = Some(format!("{}: {e}", job.name)),
            }
        }
        for d in self.docs.iter_mut() {
            for p in d.renderer.take() {
                let img = egui::ColorImage::from_rgba_premultiplied(p.size, &p.rgba);
                let tex = self.ctx.load_texture(format!("sheet {}", d.key), img, TextureOptions::LINEAR);
                d.texture = Some((p.page, p.scale, tex));
            }
        }
    }

    /// A change to the review of the tab shown: one undo step, kept at once.
    fn change(&mut self, f: impl FnOnce(&Loaded) -> Option<almosttakeoff_review::Review>) {
        let Some(d) = self.doc_mut() else { return };
        let Some(next) = f(&d.set) else { return };
        if d.set.history.apply(next) {
            d.set.save_review();
        }
        let unsaved = d.set.unsaved.clone();
        if unsaved.is_some() {
            self.note = unsaved;
        }
    }

    /// Accepts a row as read. A row that was to check goes on to the next one to check (the last one says so). A
    /// character is learned, not accepted: Accept stands for the one typed with Fix, which the glyph library learns.
    pub fn accept(&mut self, id: &str) {
        let Some(d) = self.doc() else { return };
        let Some(row) = d.set.row(id).cloned() else { return };
        let e = almosttakeoff_review::effective(&row, d.set.review());
        let was = e.status;
        let mut learned = None;
        if is_glyph_row(&row) {
            let ch = e.cells.get("char").map(|c| c.trim().to_string()).unwrap_or_default();
            if ch.is_empty() {
                self.note = Some("A character is learned, not accepted: type the character it is (Fix)".into());
                return;
            }
            if row.cells.get("char").map(String::as_str) != Some(ch.as_str()) {
                if let Err(e) = self.teach(&row, &ch) {
                    self.note = Some(e);
                    return;
                }
                learned = Some(format!("\"{ch}\" learned: Read Again reads it on every sheet"));
            }
        }
        self.change(|s| {
            let row = s.row(id)?;
            Some(set_item(s.review(), row, Patch { s: Some("accepted".into()), omit: Some(false), ai: Some(None), by: Some(None), ..Default::default() }, &now_text()))
        });
        let more = was == Status::Check && self.doc().is_some_and(|d| d.set.to_check() > 0);
        if more {
            self.next_check(false);
        }
        let last = (was == Status::Check && !more).then(|| "That was the last one to check".to_string());
        let said: Vec<String> = [learned, last].into_iter().flatten().collect();
        if !said.is_empty() {
            self.note = Some(said.join(". "));
        }
    }

    /// The row being looked at: picked in its list (the list shown changes to its own unless To check shows it), shown on
    /// its sheet when `show`, and the list scrolled to it.
    pub fn pick_row(&mut self, id: &str, show: bool) {
        if let Some(d) = self.doc_mut() {
            d.pick(id, show);
        }
    }

    /// Next to Check (N; back: Shift+N): the next row still to check after the one looked at, through every list, shown
    /// on its sheet. -> false when nothing is left to check (and it says so).
    pub fn next_check(&mut self, back: bool) -> bool {
        let Some(d) = self.doc() else { return false };
        let next = almosttakeoff_review::next_to_check(&d.set.model, d.set.review(), d.picked.as_deref(), d.list.as_deref(), back).map(|r| r.id.clone());
        match next {
            Some(id) => {
                self.pick_row(&id, true);
                true
            }
            None => {
                self.note = Some("Nothing left to check: every row was read right or checked".into());
                false
            }
        }
    }

    /// The row above (-1) or below (1) the one looked at in the list shown (i64::MIN / MAX: the first / last row; none
    /// picked: the first going down, the last going up), picked and shown on its sheet (the classic's arrow keys).
    pub fn step_row(&mut self, by: i64) {
        let Some(d) = self.doc() else { return };
        let order: Vec<&str> = match d.list.as_deref().and_then(|l| d.set.model.list(l)) {
            Some(l) => l.rows.iter().map(|r| r.id.as_str()).collect(),
            None => d.set.flagged().into_iter().map(|r| r.id.as_str()).collect(),
        };
        if order.is_empty() {
            return;
        }
        let last = order.len() as i64 - 1;
        let at = d.picked.as_deref().and_then(|id| order.iter().position(|x| *x == id)).map(|i| i as i64);
        let to = match (by, at) {
            (i64::MAX, _) => last,
            (i64::MIN, _) => 0,
            (b, None) => if b > 0 { 0 } else { last },
            (b, Some(i)) => (i + b).clamp(0, last),
        };
        let id = order[to as usize].to_string();
        if d.picked.as_deref() != Some(id.as_str()) {
            self.pick_row(&id, true);
        }
    }

    /// Use the Reading: a row's answers taken back (its fix, accept or leave out forgotten), as the reading gave it.
    pub fn reset_row(&mut self, id: &str) {
        self.change(|s| {
            let row = s.row(id)?;
            s.review().items.contains_key(id).then(|| clear_item(s.review(), row))
        });
    }

    /// Teaches the glyph library what a character row is (kept in the library's file on a PC, told to the host on the web).
    fn teach(&mut self, row: &almosttakeoff_review::Row, ch: &str) -> Result<(), String> {
        let key = almosttakeoff_review::library::teach(&mut self.glyphs, row, ch).map_err(|e| format!("The glyph library was not changed: {e}"))?;
        if let Some(h) = self.glyph_hook.as_mut() {
            h(&key, Some(ch.trim()));
        }
        Ok(())
    }

    /// Forget: a character the glyph library read (taught wrong) taken out of it; its rows' answers go too and the set is
    /// read again, where it shows as not read.
    pub fn forget_glyph(&mut self, id: &str) {
        let Some(row) = self.doc().and_then(|d| d.set.row(id)).cloned() else { return };
        let key = match almosttakeoff_review::library::forget(&mut self.glyphs, &row) {
            Ok(k) => k,
            Err(e) => {
                self.note = Some(format!("The glyph library was not changed: {e}"));
                return;
            }
        };
        if let Some(h) = self.glyph_hook.as_mut() {
            h(&key, None);
        }
        let ch = row.cells.get("char").cloned().unwrap_or_default();
        self.change(|s| {
            let mut r = s.review().clone();
            for k in [format!("g:{key}"), format!("gl:{key}")] {
                r.items.remove(&k);
            }
            Some(r)
        });
        self.note = Some(format!("\"{ch}\" forgotten: the set is read again"));
        self.read_again();
    }

    /// One of the row commands on the row being looked at (`id`, else the one picked): accept, edit (Fix: its value
    /// opened to type), leave_out, show, reset. -> why not.
    pub fn row_command(&mut self, what: &str, id: Option<&str>) -> Result<(), String> {
        let d = self.doc().ok_or("No set is shown: open one first.")?;
        let id = match id.filter(|i| !i.is_empty()) {
            Some(i) => i.to_string(),
            None => d.picked.clone().ok_or("No row is picked: pick one in a list or on the sheet, or press Next to Check (N).")?,
        };
        let row = d.set.row(&id).ok_or_else(|| format!("There is no row \"{id}\" in this set."))?.clone();
        if d.picked.as_deref() != Some(id.as_str()) {
            self.pick_row(&id, false);
        }
        match what {
            "accept" => self.accept(&id),
            "leave_out" => self.leave_out(&id),
            "show" => {
                if row.page.is_none() {
                    return Err(format!("{} is on no sheet of this set.", row.label));
                }
                self.show_row(&id);
            }
            "reset" => self.reset_row(&id),
            "ask_ai" => self.ask_ai(Some(&id))?,
            "edit" => {
                crate::view::fix_field(&row).ok_or_else(|| format!("{} has no value to fix.", row.label))?;
                let d = self.doc_mut().expect("the set shown");
                let e = almosttakeoff_review::effective(&row, d.set.review());
                let values = row.fields.iter().map(|f| {
                    let t = e.cells.get(&f.key).cloned().unwrap_or_default();
                    (f.key.clone(), f.label.clone(), t.clone(), t)
                }).collect();
                d.fixing = Some(Fixing { id, values, omit: e.status == Status::Omitted, error: None });
            }
            _ => return Err(format!("Unknown row command \"{what}\".")),
        }
        Ok(())
    }

    /// Leaves a row out of the takeoff (Accept or Fix puts it back).
    pub fn leave_out(&mut self, id: &str) {
        self.change(|s| {
            let row = s.row(id)?;
            Some(set_item(s.review(), row, Patch { s: Some("edited".into()), omit: Some(true), by: Some(None), ..Default::default() }, &now_text()))
        });
    }

    /// Fixes one value of a row (a character's is taught to the glyph library). -> what is wrong with the text, when it
    /// will not do.
    pub fn fix(&mut self, id: &str, key: &str, text: &str) -> Result<(), String> {
        let Some(d) = self.doc() else { return Err("No set is open".into()) };
        let s = &d.set;
        let row = s.row(id).ok_or("That row is no longer in the list")?.clone();
        let row = &row;
        let field = row.fields.iter().find(|f| f.key == key).ok_or("That value cannot be changed")?;
        let letters: Vec<String> = s.result.air_types.iter().map(|(k, _)| k.clone()).collect();
        let t = text.trim();
        if t.is_empty() {
            return Err("Type the value it should be".into());
        }
        if let Some(e) = field_error(field, t, row, &letters) {
            return Err(e);
        }
        if is_glyph_row(row) && key == "char" {
            self.teach(row, t)?;
            self.note = Some(format!("\"{t}\" learned: Read Again reads it on every sheet"));
        }
        let cells: BTreeMap<String, String> = [(key.to_string(), t.to_string())].into_iter().collect();
        self.change(|s| {
            let row = s.row(id)?;
            Some(set_item(s.review(), row, Patch { s: Some("edited".into()), cells: Some(cells), omit: Some(false), ai: Some(None), by: Some(None) }, &now_text()))
        });
        Ok(())
    }

    /// Saves a fix of every value of a row at once (the classic's Edit a Row): a value changed is checked as Fix checks
    /// one (a value left as it opened is not checked again: the reading stands; a character always is, and is taught),
    /// and the row takes them all, left out or not. -> what is wrong, when something will not do.
    pub fn fix_row(&mut self, id: &str, values: &[(String, String, String)], omit: bool) -> Result<(), String> {
        let Some(d) = self.doc() else { return Err("No set is open".into()) };
        let s = &d.set;
        let row = s.row(id).ok_or("That row is no longer in the list")?.clone();
        let letters: Vec<String> = s.result.air_types.iter().map(|(k, _)| k.clone()).collect();
        let mut cells = BTreeMap::new();
        let mut taught = None;
        for (key, text, was) in values {
            let field = row.fields.iter().find(|f| f.key == *key).ok_or("That value cannot be changed")?;
            let t = text.trim();
            if t != was.trim() || field.ty == almosttakeoff_review::FieldType::Char {
                if let Some(e) = field_error(field, t, &row, &letters) {
                    return Err(format!("{}: {e}", field.label));
                }
            }
            if field.ty == almosttakeoff_review::FieldType::Char && is_glyph_row(&row) && !t.is_empty() {
                taught = Some(t.to_string());
            }
            cells.insert(key.clone(), t.to_string());
        }
        if let Some(t) = &taught {
            self.teach(&row, t)?;
            self.note = Some(format!("\"{t}\" learned: Read Again reads it on every sheet"));
        }
        let omit = omit && !is_glyph_row(&row);
        self.change(|s| {
            let row = s.row(id)?;
            Some(set_item(s.review(), row, Patch { s: Some("edited".into()), cells: Some(cells), omit: Some(omit), ai: Some(None), by: Some(None) }, &now_text()))
        });
        Ok(())
    }

    pub fn undo(&mut self) {
        if let Some(d) = self.doc_mut() {
            if d.set.history.undo() {
                d.set.save_review();
            }
        }
    }

    pub fn redo(&mut self) {
        if let Some(d) = self.doc_mut() {
            if d.set.history.redo() {
                d.set.save_review();
            }
        }
    }

    /// Centres the sheet on a row's place, zooms in on it and rings it for a few seconds.
    pub fn show_row(&mut self, id: &str) {
        if let Some(d) = self.doc_mut() {
            d.show(id);
        }
    }

    /// Writes an export of the tab shown where the Save dialog says. -> where it was written.
    pub fn export(&mut self, what: Export) -> Result<Option<PathBuf>, String> {
        let Some(d) = self.doc() else { return Err("No set is open".into()) };
        let text = d.set.export(what, d.selected)?;
        let name = d.set.export_name(what, d.selected);
        self.write_export(what.word(), &name, what.ext(), text)
    }

    /// A file an export made, written where the Save dialog says (the web: handed to the host's Save box).
    pub(crate) fn write_export(&mut self, title: &str, name: &str, ext: &str, text: String) -> Result<Option<PathBuf>, String> {
        let name = name.to_string();
        let folder = self.doc().and_then(|d| d.set.path.parent().map(Path::to_path_buf));
        if self.saver.is_none() {
            if let Some(hand) = self.export_hook.as_mut() {
                hand(&name, text.into_bytes());
                self.note = Some(format!("{name}: choose where it goes"));
                return Ok(None);
            }
        }
        let Some(saver) = self.saver.as_mut() else { return Err("This window has no Save dialog".into()) };
        let Some(path) = saver(title, folder.as_deref(), &name, ext) else { return Ok(None) };
        std::fs::write(&path, text).map_err(|e| format!("{} was not written: {e}", path.display()))?;
        self.note = Some(format!("Wrote {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        Ok(Some(path))
    }

    pub(crate) fn run_export(&mut self, what: Export) {
        if let Err(e) = self.export(what) {
            self.note = Some(e);
        }
    }
}

impl eframe::App for TakeoffApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // (Esc seen before the shell takes its own keys: it stops a reading or a question, or closes the AI's window)
        self.escape |= raw.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Escape, pressed: true, repeat: false, .. }));
        let keys = &self.keys;
        craft::ui::shell::embed::before_input(ctx, |_output| frame_input(keys));
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        self.answer_calls();
        // a set dropped on the window opens; the set keys (Ctrl+PageUp / PageDown, Ctrl+W, Esc while reading)
        self.take_drops(ctx);
        // (Esc as the frame's input has it too, where no raw input hook runs)
        self.escape |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
        self.set_keys(ctx);
        self.ai_keys();
        self.escape = false;
        // the ring of Show fades by itself: a frame when it ends
        if let Some(until) = self.doc().and_then(|d| d.focus.as_ref()).map(|f| f.1) {
            let left = until.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                ctx.request_repaint_after(left);
            }
        }
        craft::ui::shell::embed::logic(ctx, || craft::ui::shell::embed::CloseDecision::Close);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // (the window's own frame: native only, the browser draws the page's)
        #[cfg(not(target_arch = "wasm32"))]
        craft::ui::shell::embed::before_ui(ui.ctx(), frame);
        #[cfg(target_arch = "wasm32")]
        let _ = frame;
        self.places.clear();
        self.panels.clear();
        crate::shell::show(self, ui);
    }
}
