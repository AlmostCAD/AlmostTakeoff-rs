//! Ask AI and AI Fill in the window (the classic's askAi, aiFill, askAiDialog, aiFillDialog and #aiScoreDialog): the AI
//! on this PC (LM Studio, or a server on the shop's network) reads one row at a time from a picture of its sheet with
//! the row outlined in orange, and answers in a strict JSON form. Its answer is a suggestion: it goes in the row only
//! with Use This Answer (Ask AI) or AI Fill, marked as from the AI, and the row stays to check until the person accepts
//! it. AI Fill asks every row still to check on the sheet shown; Score asks the rows the person corrected (with the
//! engine's reading, never the person's answer) and counts the values it got right, a score kept with the suite's Local
//! AI settings.
//!
//! The window never talks to a server: every question goes to the host (the hub, `almosttakeoff:ai`), which asks LM
//! Studio through its own channel with the settings file every program reads (LAN only), and hands the answer back
//! (`ai_answer`, the words as they come with `ai_chunk`). A window with no such host has no Ask AI.

use crate::app::TakeoffApp;
use almosttakeoff_review::ask::{self, Answer, Crop, Filled, Score, Totals};
use almosttakeoff_review::Row;
use egui::Ui;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Hands a host a question for the AI, or asks it something about the AI's server (the web: `almosttakeoff:ai`, its
/// JSON): `{op: "models"}`, `{op: "ask", id, model, messages, schema, max_tokens}`, `{op: "cancel", id}`, `{op:
/// "server", host, port}`, `{op: "eval", eval}`, `{op: "remember", model}`. The host answers with `ai_answer`.
pub type AiHook = Box<dyn FnMut(Value)>;

/// The AI's server as the host last said: its models (text embedding models left out), how many were left out, where
/// it is, the model the settings name and the one picked last; why it did not answer.
#[derive(Clone, Debug, Default)]
pub struct Server {
    /// The host has answered since it was last asked.
    pub known: bool,
    pub models: Vec<String>,
    pub skipped: usize,
    pub host: String,
    pub port: u16,
    pub served: String,
    pub remembered: String,
    pub error: String,
}

impl Server {
    pub fn status(&self, notice: &str) -> String {
        if !self.known {
            return "Asking which models are loaded…".into();
        }
        ask::status_words(&self.host, self.port, &self.error, notice, self.models.len(), self.skipped)
    }
}

/// The picture a question shows the AI: as a data URL, and as pixels for the window.
pub struct Picture {
    pub data_url: String,
    pub rgba: Vec<u8>,
    pub size: [usize; 2],
    pub crop: Crop,
    pub(crate) texture: Option<egui::TextureHandle>,
}

/// A question on its way: its id (Stop cancels it), the question, the model, the words come so far.
#[derive(Clone, Debug, Default)]
pub struct Asking {
    pub id: String,
    pub question: String,
    pub model: String,
    pub live: String,
}

/// Ask AI's window: the row, its picture, the model, the question typed, the answer that can be used, how the last
/// question ended when it did not finish, the question on its way, the Server… box.
pub struct AskWin {
    pub set: u64,
    pub row: String,
    pub picture: Option<Picture>,
    pub model: String,
    pub question: String,
    pub last: Option<(BTreeMap<String, String>, String, String)>,
    pub notice: String,
    pub asking: Option<Asking>,
    pub server_text: Option<String>,
    pub server_error: Option<String>,
    pub confirm_reset: bool,
}

/// What AI Fill's window does: fill the rows to check, or score the AI on the rows corrected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Fill,
    Score,
}

/// AI Fill under way: the rows (and, scoring, the corrections), the one being asked, what it did so far.
pub struct Run {
    pub mode: Mode,
    pub model: String,
    pub rows: Vec<(String, BTreeMap<String, String>)>,
    pub at: usize,
    pub waiting: Option<String>,
    pub done: Filled,
    pub totals: Totals,
    pub scored: Vec<(String, Score)>,
}

/// AI Fill's window: the sheet, Fill or Score, the model, the Server… box; the run once started.
pub struct FillWin {
    pub set: u64,
    pub sheet: usize,
    pub mode: Mode,
    pub model: String,
    pub server_text: Option<String>,
    pub server_error: Option<String>,
    pub error: Option<String>,
    pub run: Option<Run>,
}

/// The AI Score window: the model, the totals, each value corrected against the AI's, how many rows.
pub struct ScoreWin {
    pub model: String,
    pub totals: Totals,
    pub rows: Vec<(String, Score)>,
    pub n: usize,
    pub set: String,
}

/// The window's AI: the host's hook, its server, the windows open.
#[derive(Default)]
pub struct Ai {
    pub(crate) hook: Option<AiHook>,
    pub server: Server,
    pub ask: Option<AskWin>,
    pub fill: Option<FillWin>,
    pub score: Option<ScoreWin>,
    next: u64,
}

impl Ai {
    fn post(&mut self, v: Value) {
        if let Some(h) = self.hook.as_mut() {
            h(v);
        }
    }

    fn id(&mut self, kind: &str) -> String {
        self.next += 1;
        format!("{kind}-{}", self.next)
    }

    /// Asks the host which models its server has loaded (the answer comes with `ai_answer`).
    fn ask_models(&mut self) {
        self.server.known = false;
        self.post(json!({ "op": "models" }));
    }
}

/// The picture of a row the AI is shown: the sheet round it (a quarter of its size round it, about 1100 pixels across)
/// with the row outlined in orange, as the classic draws it. None when the row has no place on a sheet.
pub fn row_picture(set: &crate::set::Loaded, row: &Row) -> Option<Picture> {
    let n = row.page?;
    let b = row.bx?;
    let sheet = set.sheets.iter().find(|s| s.n == n)?;
    let pb = sheet.box_on_page([b[0], b[1], b[2], b[3]]);
    let rect = rect_px(sheet, pb);
    let crop = ask::crop_for(rect, sheet.width(), sheet.height());
    let pdf = hayro::hayro_syntax::Pdf::new(set.pdf.as_ref().clone()).ok()?;
    let page = pdf.pages().get(n - 1)?;
    let s = crop.scale as f32;
    let settings = hayro::RenderSettings {
        x_scale: s,
        y_scale: s,
        width: Some(crop.width.min(u16::MAX as usize) as u16),
        height: Some(crop.height.min(u16::MAX as usize) as u16),
        x_offset: (crop.x0 * crop.scale) as f32,
        y_offset: (crop.y0 * crop.scale) as f32,
        bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        ..Default::default()
    };
    let pix = hayro::render(page, &hayro::RenderCache::new(), &hayro::hayro_interpret::InterpreterSettings::default(), &settings);
    let size = [pix.width() as usize, pix.height() as usize];
    let mut rgba = pix.data_as_u8_slice().to_vec();
    outline(&mut rgba, size, &crop);
    let png = png(&rgba, size);
    Some(Picture { data_url: format!("data:image/png;base64,{}", almosttakeoff_review::snapshot::base64(&png)), rgba, size, crop, texture: None })
}

/// A box on the page as drawn (PDF points, y up) in the page's points from its top left, y down: what the picture
/// crops by.
pub fn rect_px(sheet: &crate::set::SheetItem, pb: [f64; 4]) -> [f64; 4] {
    [pb[0] - sheet.page[0], sheet.page[3] - pb[3], pb[2] - sheet.page[0], sheet.page[3] - pb[1]]
}

/// The orange outline drawn round the row, dashed (the canvas's strokeRect: from the top left round to the right).
fn outline(rgba: &mut [u8], size: [usize; 2], c: &Crop) {
    let [ox, oy, ow, oh] = c.outline;
    let half = c.line_width / 2.0;
    let period = c.dash[0] + c.dash[1];
    // the four sides, each with where its dashes start along the outline
    let sides = [(ox, oy, 1.0, 0.0, ow, 0.0), (ox + ow, oy, 0.0, 1.0, oh, ow), (ox + ow, oy + oh, -1.0, 0.0, ow, ow + oh), (ox, oy + oh, 0.0, -1.0, oh, 2.0 * ow + oh)];
    for (x0, y0, dx, dy, len, start) in sides {
        let (minx, maxx) = if dx != 0.0 { (x0.min(x0 + dx * len) - half, x0.max(x0 + dx * len) + half) } else { (x0 - half, x0 + half) };
        let (miny, maxy) = if dy != 0.0 { (y0.min(y0 + dy * len) - half, y0.max(y0 + dy * len) + half) } else { (y0 - half, y0 + half) };
        let (ax, bx) = (minx.floor().max(0.0) as usize, (maxx.ceil().max(0.0) as usize).min(size[0]));
        let (ay, by) = (miny.floor().max(0.0) as usize, (maxy.ceil().max(0.0) as usize).min(size[1]));
        for y in ay..by {
            for x in ax..bx {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let along = ((px - x0) * dx + (py - y0) * dy).clamp(0.0, len);
                if (start + along).rem_euclid(period) >= c.dash[0] {
                    continue;
                }
                let i = (y * size[0] + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[ask::OUTLINE[0], ask::OUTLINE[1], ask::OUTLINE[2], 255]);
            }
        }
    }
}

/// RGBA pixels as a PNG file (8-bit RGBA, each row filtered with None, deflated).
pub fn png(rgba: &[u8], size: [usize; 2]) -> Vec<u8> {
    use std::io::Write;
    let [w, h] = size;
    let mut raw = Vec::with_capacity((w * 4 + 1) * h);
    for y in 0..h {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * w * 4..(y + 1) * w * 4]);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    let _ = z.write_all(&raw);
    let data = z.finish().unwrap_or_default();
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut chunk = |kind: &[u8; 4], body: &[u8]| {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let mut crc = flate2::Crc::new();
        crc.update(kind);
        crc.update(body);
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out.extend_from_slice(&crc.sum().to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &data);
    chunk(b"IEND", &[]);
    out
}

impl TakeoffApp {
    /// Where the AI's questions go (the hub): without one the window has no Ask AI and no AI Fill.
    pub fn on_ai(&mut self, hook: AiHook) {
        self.ai.hook = Some(hook);
    }

    /// The window can ask the AI (a host takes its questions).
    pub fn can_ask(&self) -> bool {
        self.ai.hook.is_some()
    }

    /// A question on its way, or AI Fill running.
    pub fn ai_busy(&self) -> bool {
        self.ai.ask.as_ref().is_some_and(|a| a.asking.is_some()) || self.ai.fill.as_ref().is_some_and(|f| f.run.is_some())
    }

    fn doc_by_key_mut(&mut self, key: u64) -> Option<&mut crate::app::Doc> {
        self.docs.iter_mut().find(|d| d.key == key)
    }

    fn doc_by_key(&self, key: u64) -> Option<&crate::app::Doc> {
        self.docs.iter().find(|d| d.key == key)
    }

    /// Ask AI on a row (the one looked at when none is named): its picture made, the server asked for its models and
    /// the window opened. -> why not, in words.
    pub fn ask_ai(&mut self, id: Option<&str>) -> Result<(), String> {
        if !self.can_ask() {
            return Err("Ask AI needs the AlmostCAD desktop app (LM Studio on this PC)".into());
        }
        let d = self.doc().ok_or("Open a drawing set first")?;
        let id = id.map(String::from).or_else(|| d.picked.clone()).ok_or("Pick a row in a list or on the sheet first (or Next to Check, N)")?;
        let row = d.set.row(&id).cloned().ok_or_else(|| format!("There is no row \"{id}\" in the set shown."))?;
        if row.bx.is_none() || row.page.is_none() {
            return Err("This row has no place on its sheet to show the AI".into());
        }
        let picture = row_picture(&d.set, &row).ok_or("The sheet could not be drawn for the AI")?;
        let thread = ask::thread_of(d.set.review(), &row.id);
        let question = thread.last().and_then(|t| t["q"].as_str()).map(String::from).unwrap_or_else(|| ask::default_question(&row));
        let key = d.key;
        self.pick_row(&id, true);
        self.select(row.page.unwrap_or(1));
        self.ai.fill = None;
        self.ai.ask = Some(AskWin { set: key, row: id, picture: Some(picture), model: String::new(), question, last: None, notice: String::new(), asking: None, server_text: None, server_error: None, confirm_reset: false });
        self.ai.ask_models();
        Ok(())
    }

    /// AI Fill: its window opened on the sheet shown (the server asked for its models). -> why not, in words.
    pub fn ai_fill(&mut self) -> Result<(), String> {
        if !self.can_ask() {
            return Err("AI Fill needs the AlmostCAD desktop app (LM Studio on this PC)".into());
        }
        let d = self.doc().ok_or("Open a drawing set first")?;
        let (key, sheet) = (d.key, d.selected);
        let to_check = ask::fill_rows(&d.set.model, d.set.review(), sheet).len();
        let corrected = ask::corrected_rows(&d.set.model, d.set.review()).len();
        self.ai.ask = None;
        self.ai.fill = Some(FillWin { set: key, sheet, mode: if to_check == 0 && corrected > 0 { Mode::Score } else { Mode::Fill }, model: String::new(), server_text: None, server_error: None, error: None, run: None });
        self.ai.ask_models();
        Ok(())
    }

    /// The host's answer (`ai_answer`): the server's models, an answer to a question, a server changed, a score kept.
    pub fn ai_answer(&mut self, p: &Value) -> Result<Value, String> {
        match p["op"].as_str().unwrap_or("") {
            "models" => {
                let all: Vec<String> = p["models"].as_array().map(|a| a.iter().filter_map(|m| m.as_str().or_else(|| m["id"].as_str()).map(String::from)).collect()).unwrap_or_default();
                let models: Vec<String> = all.iter().filter(|m| ask::offered(m)).cloned().collect();
                let sv = &mut self.ai.server;
                sv.known = true;
                sv.skipped = all.len() - models.len();
                sv.models = models;
                sv.host = p["host"].as_str().filter(|h| *h != "127.0.0.1").unwrap_or("").to_string();
                sv.port = p["port"].as_u64().map(|v| v as u16).unwrap_or(1234);
                sv.served = p["model"].as_str().unwrap_or("").to_string();
                sv.remembered = p["remembered"].as_str().unwrap_or(&sv.remembered).to_string();
                sv.error = p["error"].as_str().unwrap_or("").to_string();
                let (models, served, remembered) = (sv.models.clone(), sv.served.clone(), sv.remembered.clone());
                if let Some(a) = self.ai.ask.as_mut() {
                    if !models.contains(&a.model) {
                        a.model = ask::pick_model(&models, &served, &remembered, true);
                    }
                }
                if let Some(f) = self.ai.fill.as_mut() {
                    if !models.contains(&f.model) {
                        f.model = ask::pick_model(&models, &served, &remembered, false);
                    }
                }
                Ok(json!({ "models": models.len() }))
            }
            "ask" => {
                let id = p["id"].as_str().unwrap_or("").to_string();
                if self.ai.ask.as_ref().is_some_and(|a| a.asking.as_ref().is_some_and(|q| q.id == id)) {
                    self.ask_answered(p);
                    return Ok(json!({ "taken": id }));
                }
                if self.ai.fill.as_ref().is_some_and(|f| f.run.as_ref().is_some_and(|r| r.waiting.as_deref() == Some(id.as_str()))) {
                    self.fill_answered(p);
                    return Ok(json!({ "taken": id }));
                }
                // (an answer to a question stopped, or of a window closed: dropped)
                Ok(json!({ "taken": Value::Null }))
            }
            "server" => {
                let error = p["error"].as_str().map(String::from);
                if let Some(e) = error {
                    if let Some(a) = self.ai.ask.as_mut() {
                        a.server_error = Some(e.clone());
                    }
                    if let Some(f) = self.ai.fill.as_mut() {
                        f.server_error = Some(e);
                    }
                } else {
                    if let Some(a) = self.ai.ask.as_mut() {
                        a.server_text = None;
                    }
                    if let Some(f) = self.ai.fill.as_mut() {
                        f.server_text = None;
                    }
                    self.ai.ask_models();
                }
                Ok(json!({ "server": true }))
            }
            "eval" => {
                self.note = Some(match p["error"].as_str() {
                    Some(e) => e.to_string(),
                    None => "The score is kept with the Local AI settings (Preferences > Local AI)".into(),
                });
                Ok(json!({ "eval": true }))
            }
            other => Err(format!("ai_answer needs op: models, ask, server or eval (not \"{other}\").")),
        }
    }

    /// The words of an answer as the model writes them (`ai_chunk {id, text, thinking}`).
    pub fn ai_chunk(&mut self, p: &Value) -> Result<Value, String> {
        let id = p["id"].as_str().unwrap_or("");
        let Some(a) = self.ai.ask.as_ref() else { return Ok(json!({ "taken": false })) };
        let Some(row) = self.doc_by_key(a.set).and_then(|d| d.set.row(&a.row)).cloned() else { return Ok(json!({ "taken": false })) };
        let a = self.ai.ask.as_mut().unwrap();
        match a.asking.as_mut().filter(|q| q.id == id) {
            Some(q) => {
                q.live = ask::live_answer(&row, p["text"].as_str().unwrap_or(""), p["thinking"].as_bool() == Some(true));
                Ok(json!({ "taken": true }))
            }
            None => Ok(json!({ "taken": false })),
        }
    }

    /// Ask AI's question asked: what the engine read (as corrected so far), the row's earlier questions with it.
    fn ask_now(&mut self) {
        let Some(a) = self.ai.ask.as_ref() else { return };
        if a.asking.is_some() {
            return;
        }
        if a.model.is_empty() {
            let sv = &mut self.ai.server;
            if sv.known && sv.models.is_empty() && sv.error.is_empty() {
                sv.error = "no model is loaded in LM Studio".into();
            }
            if sv.error.is_empty() {
                self.ai.ask.as_mut().unwrap().notice = "Load a model in LM Studio first".into();
            }
            return;
        }
        let Some(d) = self.doc_by_key(a.set) else { return };
        let Some(row) = d.set.row(&a.row) else { return };
        let Some(pic) = a.picture.as_ref() else { return };
        let question = if a.question.trim().is_empty() { ask::default_question(row) } else { a.question.trim().to_string() };
        let messages = ask::ask_messages(row, &ask::read_now(row, d.set.review()), &question, &pic.data_url, &ask::thread_of(d.set.review(), &row.id));
        let schema = ask::answer_schema(row);
        let model = a.model.clone();
        let id = self.ai.id("ask");
        if self.ai.server.remembered != model {
            self.ai.server.remembered = model.clone();
            self.ai.post(json!({ "op": "remember", "model": model }));
        }
        self.ai.post(json!({ "op": "ask", "id": id, "model": model, "messages": messages, "schema": schema, "max_tokens": ask::MAX_TOKENS }));
        let a = self.ai.ask.as_mut().unwrap();
        a.question = question.clone();
        a.notice.clear();
        a.last = None;
        a.asking = Some(Asking { id, question, model, live: String::new() });
    }

    /// An answer that did not finish goes in the row's thread as far as it got, marked how it ended. -> it was kept.
    fn keep_partial(&mut self, end: &str) -> bool {
        let Some(a) = self.ai.ask.as_ref() else { return false };
        let Some(q) = a.asking.clone() else { return false };
        if q.live.is_empty() || q.live == "Thinking…" {
            return false;
        }
        let (key, row) = (a.set, a.row.clone());
        self.keep_thread(key, &row, ask::thread_entry(&q.question, &q.live, &q.model, &crate::app::now_text(), Some(end)));
        true
    }

    fn keep_thread(&mut self, key: u64, row: &str, entry: Value) {
        if let Some(d) = self.doc_by_key_mut(key) {
            let t = ask::add_thread(d.set.review(), row, entry);
            d.set.history.keep("threads", Some(t));
            d.set.save_review();
        }
    }

    fn ask_answered(&mut self, p: &Value) {
        let Some(a) = self.ai.ask.as_ref() else { return };
        let (key, row_id) = (a.set, a.row.clone());
        let Some(q) = a.asking.clone() else { return };
        let Some(row) = self.doc_by_key(key).and_then(|d| d.set.row(&row_id)).cloned() else { return };
        if let Some(e) = p["error"].as_str() {
            // the host could not ask (LM Studio not answering): said under Model, the question stays typed
            self.ai.server.error = e.to_string();
            self.ai.ask.as_mut().unwrap().asking = None;
            return;
        }
        let ended = p["ended"].as_str().unwrap_or("done");
        if ended != "done" {
            // the model went quiet, or LM Studio hung up: what came is kept
            let raw = p["raw"].as_str().unwrap_or("");
            if !raw.is_empty() && q.live.is_empty() {
                self.ai.ask.as_mut().unwrap().asking.as_mut().unwrap().live = ask::live_answer(&row, raw, false);
            }
            let kept = self.keep_partial(match ended {
                "idle" => "quiet",
                "cut" => "cut",
                _ => "stopped",
            });
            let secs = p["idleSec"].as_f64().unwrap_or(0.0).round() as usize;
            let a = self.ai.ask.as_mut().unwrap();
            a.asking = None;
            a.last = None;
            if ended == "stopped" {
                self.note = Some("Ask AI stopped".into());
            } else {
                a.notice = if ended == "idle" {
                    format!("{} went quiet: nothing came from it for {}{}", q.model, ask::count_words(secs, "second"), if kept { ". What it wrote so far is kept above" } else { ". It may still be loading in LM Studio" })
                } else {
                    format!("LM Studio stopped answering in the middle{}", if kept { ": what it wrote so far is kept above" } else { "" })
                };
            }
            return;
        }
        let (values, text) = ask::answer_text(&row, p);
        let model = p["model"].as_str().filter(|m| !m.is_empty()).unwrap_or(&q.model).to_string();
        let at = crate::app::now_text();
        self.keep_thread(key, &row_id, ask::thread_entry(&q.question, &text, &model, &at, None));
        self.ai.server.error.clear();
        let a = self.ai.ask.as_mut().unwrap();
        a.asking = None;
        a.last = values.map(|v| (v, model, at));
    }

    /// Stop (or Esc): the question on its way cancelled; what came so far stays in the thread, marked stopped. AI Fill:
    /// the rows done so far are kept.
    pub fn ai_stop(&mut self) {
        if let Some(q) = self.ai.ask.as_ref().and_then(|a| a.asking.clone()) {
            self.ai.post(json!({ "op": "cancel", "id": q.id }));
            self.keep_partial("stopped");
            self.ai.ask.as_mut().unwrap().asking = None;
            self.note = Some("Ask AI stopped".into());
            return;
        }
        if let Some(run) = self.ai.fill.as_mut().and_then(|f| f.run.take()) {
            if let Some(id) = run.waiting {
                self.ai.post(json!({ "op": "cancel", "id": id }));
            }
            self.ai.fill = None;
            self.note = Some(if run.mode == Mode::Fill { "AI Fill stopped: the rows done so far are kept".into() } else { "Scoring stopped".into() });
        }
    }

    /// Use This Answer: the answer's values that read go in the row, marked as from the AI (to check until Accept).
    fn use_answer(&mut self) {
        let Some(a) = self.ai.ask.take() else { return };
        let Some((values, model, at)) = a.last.clone() else { return };
        let Some(d) = self.doc_by_key_mut(a.set) else { return };
        let Some(row) = d.set.row(&a.row).cloned() else { return };
        let letters: Vec<String> = d.set.result.air_types.iter().map(|(k, _)| k.clone()).collect();
        let (next, left) = ask::use_answer(d.set.review(), &row, &values, &model, &at, &letters, &crate::app::now_text());
        let Some(next) = next else {
            self.note = Some(format!("The answer has no value to use{}", if left.is_empty() { String::new() } else { format!(": {}", left.join("; ")) }));
            return;
        };
        if d.set.history.apply(next) {
            d.set.save_review();
        }
        self.note = Some(if left.is_empty() { "The AI's answer is in the row: check it, then Accept".into() } else { format!("The AI's answer is in the row, but for what does not read ({}): check it, then Accept", left.join("; ")) });
    }

    /// Start Over: the row's earlier questions and answers forgotten (the next question goes to the AI on its own).
    fn start_over(&mut self) {
        let Some(a) = self.ai.ask.as_mut() else { return };
        a.confirm_reset = false;
        a.last = None;
        let (key, row) = (a.set, a.row.clone());
        self.ai.server.error.clear();
        if let Some(d) = self.doc_by_key_mut(key) {
            let t = ask::clear_thread(d.set.review(), &row);
            d.set.history.keep("threads", Some(t));
            d.set.save_review();
        }
        self.note = Some("Started over: the earlier questions and answers are forgotten".into());
    }

    /// AI Fill's Start: the rows read one at a time, from the first.
    fn fill_start(&mut self) {
        let Some(f) = self.ai.fill.as_ref() else { return };
        let Some(d) = self.doc_by_key(f.set) else { return };
        let rows: Vec<(String, BTreeMap<String, String>)> = match f.mode {
            Mode::Fill => ask::fill_rows(&d.set.model, d.set.review(), f.sheet).into_iter().map(|r| (r.id.clone(), BTreeMap::new())).collect(),
            Mode::Score => ask::corrected_rows(&d.set.model, d.set.review()).into_iter().map(|(r, c)| (r.id.clone(), c)).collect(),
        };
        let f = self.ai.fill.as_mut().unwrap();
        if f.model.is_empty() {
            f.error = Some("Load a model in LM Studio first".into());
            return;
        }
        if rows.is_empty() {
            f.error = Some("Nothing to fill or score".into());
            return;
        }
        let model = f.model.clone();
        f.error = None;
        f.run = Some(Run { mode: f.mode, model: model.clone(), rows, at: 0, waiting: None, done: Filled::default(), totals: Totals::default(), scored: vec![] });
        if self.ai.server.remembered != model {
            self.ai.server.remembered = model.clone();
            self.ai.post(json!({ "op": "remember", "model": model }));
        }
        self.fill_next();
    }

    /// The next row of AI Fill asked (its sheet shown), or the run ended.
    fn fill_next(&mut self) {
        loop {
            let Some(f) = self.ai.fill.as_ref() else { return };
            let Some(run) = f.run.as_ref() else { return };
            let key = f.set;
            if run.at >= run.rows.len() {
                self.fill_done();
                return;
            }
            let (id, cells) = run.rows[run.at].clone();
            let (mode, model) = (run.mode, run.model.clone());
            let Some(d) = self.doc_by_key(key) else {
                self.ai.fill = None;
                return;
            };
            let row = d.set.row(&id).cloned();
            let pic = row.as_ref().and_then(|r| row_picture(&d.set, r));
            // (Fill reads the row as corrected so far; Score the engine's reading alone, never the person's answer)
            let asked = match (&row, pic) {
                (Some(row), Some(pic)) => {
                    let read = if mode == Mode::Fill { ask::read_now(row, d.set.review()) } else { row.cells.clone() };
                    Some((ask::ask_messages(row, &read, &ask::default_question(row), &pic.data_url, &[]), ask::answer_schema(row), row.page.unwrap_or(1)))
                }
                _ => None,
            };
            let selected = d.selected;
            let Some((messages, schema, page)) = asked else {
                // no picture: skipped (scored as left blank)
                let s = row_score(row.as_ref(), &cells, &BTreeMap::new());
                let run = self.ai.fill.as_mut().unwrap().run.as_mut().unwrap();
                match mode {
                    Mode::Fill => run.done.skipped += 1,
                    Mode::Score => {
                        run.totals.add(&s);
                        run.scored.push((id, s));
                    }
                }
                run.at += 1;
                continue;
            };
            if selected != page && self.active.is_some_and(|i| self.docs[i].key == key) {
                self.select(page);
            }
            let qid = self.ai.id("fill");
            self.ai.post(json!({ "op": "ask", "id": qid, "model": model, "messages": messages, "schema": schema, "max_tokens": ask::MAX_TOKENS }));
            self.ai.fill.as_mut().unwrap().run.as_mut().unwrap().waiting = Some(qid);
            return;
        }
    }

    fn fill_answered(&mut self, p: &Value) {
        let Some(f) = self.ai.fill.as_ref() else { return };
        let key = f.set;
        let Some(run) = f.run.as_ref() else { return };
        let (id, cells) = run.rows[run.at].clone();
        let (mode, model) = (run.mode, run.model.clone());
        if let Some(e) = p["error"].as_str() {
            // LM Studio stopped answering: the rows done so far are kept
            self.ai.fill = None;
            self.note = Some(format!("AI Fill could not go on: {e}"));
            return;
        }
        // (the set by its own field: the run is borrowed beside it)
        let Some(d) = self.docs.iter_mut().find(|d| d.key == key) else {
            self.ai.fill = None;
            return;
        };
        let row = d.set.row(&id).cloned();
        let answer: Option<Answer> = row.as_ref().filter(|_| p["ended"].as_str().unwrap_or("done") == "done").and_then(|r| ask::answer_of(r, p, &model));
        let run = self.ai.fill.as_mut().unwrap().run.as_mut().unwrap();
        run.waiting = None;
        match mode {
            Mode::Fill => {
                if let Some(row) = row {
                    let letters: Vec<String> = d.set.result.air_types.iter().map(|(k, _)| k.clone()).collect();
                    let (next, what) = ask::fill_one(d.set.review(), &row, answer.as_ref(), &letters, &crate::app::now_text());
                    match what {
                        None => run.done.skipped += 1,
                        Some(false) => run.done.blank += 1,
                        Some(true) => {
                            run.done.filled += 1;
                            if d.set.history.apply(next) {
                                d.set.save_review();
                            }
                        }
                    }
                } else {
                    run.done.skipped += 1;
                }
            }
            Mode::Score => {
                let s = row_score(row.as_ref(), &cells, &answer.map(|a| a.values).unwrap_or_default());
                run.totals.add(&s);
                run.scored.push((id, s));
            }
        }
        run.at += 1;
        self.fill_next();
    }

    fn fill_done(&mut self) {
        let Some(mut f) = self.ai.fill.take() else { return };
        let Some(run) = f.run.take() else { return };
        match run.mode {
            Mode::Fill => {
                let (words, _) = run.done.words();
                self.note = Some(words);
            }
            Mode::Score => {
                let labels: BTreeMap<String, String> = self.doc_by_key(f.set).map(|d| run.scored.iter().filter_map(|(id, _)| d.set.row(id).map(|r| (id.clone(), r.label.clone()))).collect()).unwrap_or_default();
                let set = self.doc_by_key(f.set).map(|d| d.set.name.clone()).unwrap_or_default();
                let n = run.scored.len();
                self.ai.score = Some(ScoreWin { model: run.model, totals: run.totals, rows: run.scored.into_iter().map(|(id, s)| (labels.get(&id).cloned().unwrap_or(id), s)).collect(), n, set });
                // the score went through every sheet: back to the one that was open
                if self.active.is_some_and(|i| self.docs[i].key == f.set) {
                    self.select(f.sheet);
                }
            }
        }
    }

    /// The Server… box's text taken: the server kept for every program (the host writes the settings file).
    fn set_server(&mut self, text: &str) -> Result<(), String> {
        let (host, port) = ask::parse_server(text)?;
        self.ai.post(json!({ "op": "server", "host": host, "port": port }));
        Ok(())
    }
}

/// When a question was asked, as the thread shows it: "2026-11-30 21:35 UTC" (an ISO time; anything else as it is).
pub fn when_words(iso: &str) -> String {
    match (iso.get(..10), iso.get(11..16)) {
        (Some(d), Some(t)) if iso.as_bytes().get(10) == Some(&b'T') => format!("{d} {t} UTC"),
        _ => iso.to_string(),
    }
}

/// A corrected row scored (a row gone: nothing scored).
fn row_score(row: Option<&Row>, cells: &BTreeMap<String, String>, values: &BTreeMap<String, String>) -> Score {
    row.map(|r| ask::score_answer(r, cells, values)).unwrap_or_default()
}

/// A button of the AI's windows, its place kept for Show me and the tests (`ui.find`).
fn btn(ui: &mut Ui, placed: &mut Vec<(&'static str, egui::Rect)>, name: &'static str) -> egui::Response {
    let r = ui.button(name);
    placed.push((name, r.rect));
    r
}

/// The model's list: a choice of the loaded models, or "No model to ask".
fn model_choice(ui: &mut Ui, salt: &str, models: &[String], model: &mut String) {
    let shown = if models.is_empty() { "No model to ask".to_string() } else { model.clone() };
    egui::ComboBox::from_id_salt(salt).selected_text(shown).width(320.0).show_ui(ui, |ui| {
        for m in models {
            ui.selectable_value(model, m.clone(), m);
        }
    });
}

/// The Server… box: "port" or "machine:port", OK / Cancel. -> Some(Some(text)) taken, Some(None) cancelled.
fn server_box(ui: &mut Ui, placed: &mut Vec<(&'static str, egui::Rect)>, text: &mut String, error: Option<&str>) -> Option<Option<String>> {
    let mut out = None;
    ui.separator();
    ui.strong("AI Server");
    ui.label("The port of LM Studio's server on this PC (Developer tab), or machine:port for a server on the shop's network (e.g. 192.168.1.20:1234)");
    let o = ui.add(egui::TextEdit::singleline(text).desired_width(300.0));
    let enter = o.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if let Some(e) = error {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
    ui.horizontal(|ui| {
        if btn(ui, placed, "OK").clicked() || enter {
            out = Some(Some(text.clone()));
        }
        if btn(ui, placed, "Cancel").clicked() {
            out = Some(None);
        }
    });
    out
}

/// Ask AI's, AI Fill's and the AI Score's windows, over the window.
pub fn show(app: &mut TakeoffApp, ui: &mut Ui) {
    ask_window(app, ui);
    fill_window(app, ui);
    score_window(app, ui);
}

impl TakeoffApp {
    /// Esc stops a question on its way (or AI Fill); with none, it closes the AI's window open (as Cancel / Close). Taken
    /// before the window is laid out (the shell's own keys come after).
    pub(crate) fn ai_keys(&mut self) {
        let app = self;
        if (app.ai.ask.is_none() && app.ai.fill.is_none() && app.ai.score.is_none()) || !app.escape {
            return;
        }
        app.escape = false;
        if app.ai_busy() {
            app.ai_stop();
        } else if app.ai.ask.as_ref().is_some_and(|a| a.server_text.is_none() && !a.confirm_reset) {
            app.ai.ask = None;
        } else if app.ai.fill.as_ref().is_some_and(|f| f.server_text.is_none()) {
            app.ai.fill = None;
        } else if app.ai.score.is_some() {
            app.ai.score = None;
        }
    }
}

fn ask_window(app: &mut TakeoffApp, ui: &mut Ui) {
    let mut placed: Vec<(&'static str, egui::Rect)> = vec![];
    let Some(a) = app.ai.ask.as_ref() else { return };
    let Some(d) = app.doc_by_key(a.set) else {
        app.ai.ask = None;
        return;
    };
    let Some(row) = d.set.row(&a.row).cloned() else {
        app.ai.ask = None;
        return;
    };
    let thread = ask::thread_of(d.set.review(), &row.id);
    let where_ = if row.where_.is_empty() { row.sheet.clone() } else { row.where_.clone() };
    enum Act {
        Ask,
        Use,
        Reset,
        ResetYes,
        ResetNo,
        Server,
        ServerDone(Option<String>),
        Stop,
        Cancel,
    }
    let mut act = None;
    let models = app.ai.server.models.clone();
    let status = app.ai.server.status(&a.notice);
    let has_error = !app.ai.server.error.is_empty();
    let a = app.ai.ask.as_mut().unwrap();
    if let Some(p) = a.picture.as_mut() {
        if p.texture.is_none() {
            let img = egui::ColorImage::from_rgba_premultiplied(p.size, &p.rgba);
            p.texture = Some(ui.ctx().load_texture("ask ai picture", img, egui::TextureOptions::LINEAR));
        }
    }
    let mut open = true;
    egui::Window::new("Ask AI").id(egui::Id::unique("ask ai")).open(&mut open).collapsible(false).resizable(false).default_width(560.0).show(ui.ctx(), |ui| {
        ui.set_width(560.0);
        ui.horizontal_wrapped(|ui| {
            ui.strong(&row.label);
            ui.label(format!("- {where_}"));
        });
        ui.weak("The answer fills the row only when you use it, and the row stays marked to check until you Accept it.");
        ui.add_space(4.0);
        match a.picture.as_ref().and_then(|p| p.texture.as_ref().map(|t| (t, p.size))) {
            Some((t, size)) => {
                let w = 540.0_f32.min(size[0] as f32);
                let h = (w * size[1] as f32 / size[0].max(1) as f32).min(300.0);
                let w = h * size[0] as f32 / size[1].max(1) as f32;
                ui.add(egui::Image::new((t.id(), egui::vec2(w, h))));
                ui.weak("What the AI is shown: the part outlined in orange");
            }
            None => {
                ui.weak("No picture of the sheet");
            }
        }
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(180.0).id_salt("ask ai thread").stick_to_bottom(true).show(ui, |ui| {
            if thread.is_empty() {
                ui.weak("No answers yet. The AI only reads this one row; it never counts.");
            }
            for t in &thread {
                let when = when_words(t["at"].as_str().unwrap_or(""));
                let when = when.as_str();
                ui.horizontal(|ui| {
                    ui.strong("You");
                    ui.weak(when);
                });
                ui.label(t["q"].as_str().unwrap_or(""));
                ui.horizontal(|ui| {
                    ui.strong(t["model"].as_str().filter(|m| !m.is_empty()).unwrap_or("AI"));
                    let end = ask::end_words(t["end"].as_str().unwrap_or(""));
                    ui.weak(if end.is_empty() { when.to_string() } else { format!("{when} · {end}") });
                });
                ui.label(t["a"].as_str().unwrap_or(""));
            }
            if let Some(q) = &a.asking {
                ui.horizontal(|ui| {
                    ui.strong("You");
                });
                ui.label(&q.question);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.strong(&q.model);
                });
                ui.label(if q.live.is_empty() { "…" } else { q.live.as_str() });
            }
        });
        ui.add_space(4.0);
        egui::Grid::new("ask ai form").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Model");
            ui.vertical(|ui| {
                model_choice(ui, "ask ai model", &models, &mut a.model);
                if has_error {
                    ui.colored_label(ui.visuals().warn_fg_color, &status);
                } else {
                    ui.weak(&status);
                }
            });
            ui.end_row();
            ui.label("Your question");
            ui.add_enabled(a.asking.is_none(), egui::TextEdit::multiline(&mut a.question).desired_rows(3).desired_width(400.0));
            ui.end_row();
        });
        if a.confirm_reset {
            let n = thread.len();
            ui.label(format!("Forget {} for {}? The next question goes to the AI on its own.", if n == 1 { "the earlier question and answer".to_string() } else { format!("the {n} earlier questions and answers") }, row.label));
            ui.horizontal(|ui| {
                if btn(ui, &mut placed, "Start Over").clicked() {
                    act = Some(Act::ResetYes);
                }
                if btn(ui, &mut placed, "Keep Them").clicked() {
                    act = Some(Act::ResetNo);
                }
            });
        }
        if let Some(text) = a.server_text.as_mut() {
            if let Some(r) = server_box(ui, &mut placed, text, a.server_error.as_deref()) {
                act = Some(Act::ServerDone(r));
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if a.asking.is_some() {
                ui.spinner();
                ui.label(format!("Asking {} on this PC…", a.asking.as_ref().map(|q| q.model.as_str()).unwrap_or("")));
                if btn(ui, &mut placed, "Stop").on_hover_text("Stop the question (Esc): what it wrote so far is kept").clicked() {
                    act = Some(Act::Stop);
                }
                return;
            }
            if a.last.is_some() {
                if btn(ui, &mut placed, "Use This Answer").clicked() {
                    act = Some(Act::Use);
                }
                if btn(ui, &mut placed, "Ask Again").clicked() {
                    act = Some(Act::Ask);
                }
            } else if btn(ui, &mut placed, "Ask").clicked() {
                act = Some(Act::Ask);
            }
            if !thread.is_empty() && btn(ui, &mut placed, "Start Over").on_hover_text("Forget the earlier questions and answers for this row").clicked() {
                act = Some(Act::Reset);
            }
            if btn(ui, &mut placed, "Server…").on_hover_text("Where the AI server answers: a port on this PC, or machine:port on the shop's network").clicked() {
                act = Some(Act::Server);
            }
            if btn(ui, &mut placed, "Cancel").clicked() {
                act = Some(Act::Cancel);
            }
        });
    });
    for (name, rect) in placed {
        app.place(format!("ai {name}"), name, rect, true);
    }
    if !open && act.is_none() {
        act = Some(Act::Cancel);
    }
    match act {
        Some(Act::Ask) => app.ask_now(),
        Some(Act::Use) => app.use_answer(),
        Some(Act::Reset) => app.ai.ask.as_mut().unwrap().confirm_reset = true,
        Some(Act::ResetYes) => app.start_over(),
        Some(Act::ResetNo) => app.ai.ask.as_mut().unwrap().confirm_reset = false,
        Some(Act::Server) => {
            let sv = &app.ai.server;
            let text = if sv.host.is_empty() { sv.port.to_string() } else { format!("{}:{}", sv.host, sv.port) };
            let a = app.ai.ask.as_mut().unwrap();
            a.server_text = Some(text);
            a.server_error = None;
        }
        Some(Act::ServerDone(None)) => app.ai.ask.as_mut().unwrap().server_text = None,
        Some(Act::ServerDone(Some(t))) => {
            if let Err(e) = app.set_server(&t) {
                app.ai.ask.as_mut().unwrap().server_error = Some(e);
            }
        }
        Some(Act::Stop) => app.ai_stop(),
        Some(Act::Cancel) => {
            if app.ai_busy() {
                app.ai_stop();
            }
            app.ai.ask = None;
        }
        None => {}
    }
}

fn fill_window(app: &mut TakeoffApp, ui: &mut Ui) {
    let mut placed: Vec<(&'static str, egui::Rect)> = vec![];
    let Some(f) = app.ai.fill.as_ref() else { return };
    let Some(d) = app.doc_by_key(f.set) else {
        app.ai.fill = None;
        return;
    };
    let to_check = ask::fill_rows(&d.set.model, d.set.review(), f.sheet).len();
    let corrected = ask::corrected_rows(&d.set.model, d.set.review()).len();
    let sheet = d.set.sheets.iter().find(|s| s.n == f.sheet).map(|s| if s.number.is_empty() { format!("p. {}", s.n) } else { s.number.clone() }).unwrap_or_else(|| "This set".into());
    let progress = f.run.as_ref().map(|r| {
        let label = r.rows.get(r.at).and_then(|(id, _)| d.set.row(id)).map(|x| x.label.clone()).unwrap_or_default();
        format!("{}: {label} ({} of {})…", if r.mode == Mode::Fill { "AI Fill" } else { "Scoring" }, (r.at + 1).min(r.rows.len()), r.rows.len())
    });
    let models = app.ai.server.models.clone();
    let status = app.ai.server.status("");
    let has_error = !app.ai.server.error.is_empty();
    enum Act {
        Start,
        Server,
        ServerDone(Option<String>),
        Stop,
        Cancel,
    }
    let mut act = None;
    let f = app.ai.fill.as_mut().unwrap();
    if to_check == 0 && f.mode == Mode::Fill && corrected > 0 && f.run.is_none() {
        f.mode = Mode::Score;
    }
    let mut open = true;
    egui::Window::new("AI Fill").id(egui::Id::unique("ai fill")).open(&mut open).collapsible(false).resizable(false).default_width(560.0).show(ui.ctx(), |ui| {
        ui.set_width(560.0);
        ui.strong(&sheet);
        ui.weak("The AI reads one row at a time from a picture of the sheet and never counts. What it fills in stays marked to check until you Accept it.");
        ui.add_space(4.0);
        let running = f.run.is_some();
        ui.add_enabled_ui(!running && to_check > 0, |ui| {
            ui.radio_value(&mut f.mode, Mode::Fill, if to_check > 0 { format!("Fill the {} still to check on this sheet", ask::count_words(to_check, "row")) } else { "Nothing to check on this sheet".into() });
        });
        ui.add_enabled_ui(!running && corrected > 0, |ui| {
            ui.radio_value(&mut f.mode, Mode::Score, if corrected > 0 { format!("Score it on the {} you corrected yourself (every sheet)", ask::count_words(corrected, "row")) } else { "Score it on the rows you corrected (none yet: correct a row with Fix first)".into() });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Model");
            ui.vertical(|ui| {
                ui.add_enabled_ui(!running, |ui| model_choice(ui, "ai fill model", &models, &mut f.model));
                if has_error {
                    ui.colored_label(ui.visuals().warn_fg_color, &status);
                } else {
                    ui.weak(&status);
                }
            });
        });
        if let Some(e) = &f.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        if let Some(text) = f.server_text.as_mut() {
            if let Some(r) = server_box(ui, &mut placed, text, f.server_error.as_deref()) {
                act = Some(Act::ServerDone(r));
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if let Some(p) = &progress {
                ui.spinner();
                ui.label(p);
                if btn(ui, &mut placed, "Stop").on_hover_text("Stop AI Fill (Esc): the rows done so far are kept").clicked() {
                    act = Some(Act::Stop);
                }
                return;
            }
            if btn(ui, &mut placed, "Start").clicked() {
                act = Some(Act::Start);
            }
            if btn(ui, &mut placed, "Server…").clicked() {
                act = Some(Act::Server);
            }
            if btn(ui, &mut placed, "Cancel").clicked() {
                act = Some(Act::Cancel);
            }
        });
    });
    for (name, rect) in placed {
        app.place(format!("ai {name}"), name, rect, true);
    }
    if !open && act.is_none() {
        act = Some(Act::Cancel);
    }
    match act {
        Some(Act::Start) => {
            let f = app.ai.fill.as_mut().unwrap();
            if f.mode == Mode::Fill && to_check == 0 && corrected == 0 {
                f.error = Some("Nothing to fill or score".into());
            } else {
                app.fill_start();
            }
        }
        Some(Act::Server) => {
            let sv = &app.ai.server;
            let text = if sv.host.is_empty() { sv.port.to_string() } else { format!("{}:{}", sv.host, sv.port) };
            let f = app.ai.fill.as_mut().unwrap();
            f.server_text = Some(text);
            f.server_error = None;
        }
        Some(Act::ServerDone(None)) => app.ai.fill.as_mut().unwrap().server_text = None,
        Some(Act::ServerDone(Some(t))) => {
            if let Err(e) = app.set_server(&t) {
                app.ai.fill.as_mut().unwrap().server_error = Some(e);
            }
        }
        Some(Act::Stop) => app.ai_stop(),
        Some(Act::Cancel) => {
            if app.ai_busy() {
                app.ai_stop();
            }
            app.ai.fill = None;
        }
        None => {}
    }
}

fn score_window(app: &mut TakeoffApp, ui: &mut Ui) {
    let mut placed: Vec<(&'static str, egui::Rect)> = vec![];
    let Some(s) = app.ai.score.as_ref() else { return };
    let (head, line) = s.totals.words(&s.model, s.n);
    let mut act = None;
    let mut open = true;
    egui::Window::new("AI Score").id(egui::Id::unique("ai score")).open(&mut open).collapsible(false).resizable(true).default_width(560.0).show(ui.ctx(), |ui| {
        ui.strong(&head);
        ui.weak(&line);
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(320.0).id_salt("ai score rows").show(ui, |ui| {
            egui::Grid::new("ai score grid").num_columns(4).spacing([10.0, 4.0]).striped(true).show(ui, |ui| {
                for (label, sc) in &s.rows {
                    for f in &sc.fields {
                        ui.label(match f.kind.as_str() {
                            "right" => "Right",
                            "blank" => "Blank",
                            _ => "Wrong",
                        });
                        ui.label(format!("{label} · {}", f.label));
                        ui.label(format!("you: {}", f.want));
                        ui.label(if f.kind == "blank" { "AI: nothing".to_string() } else { format!("AI: {}", f.got) });
                        ui.end_row();
                    }
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if btn(ui, &mut placed, "Keep This Score").on_hover_text("Kept with the Local AI settings (Preferences > Local AI)").clicked() {
                act = Some(true);
            }
            if btn(ui, &mut placed, "Close").clicked() {
                act = Some(false);
            }
        });
    });
    for (name, rect) in placed {
        app.place(format!("ai {name}"), name, rect, true);
    }
    if !open && act.is_none() {
        act = Some(false);
    }
    match act {
        Some(true) => {
            let s = app.ai.score.take().unwrap();
            let ev = s.totals.eval(&s.model, &crate::app::now_text(), &s.set);
            app.ai.post(json!({ "op": "eval", "eval": ev }));
        }
        Some(false) => app.ai.score = None,
        None => {}
    }
}
