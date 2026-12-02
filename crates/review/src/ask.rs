//! Ask AI and AI Fill (the classic's dialogs.js defaultQuestion / answerSchema / scoreAnswer, askstream.js and app.js
//! askAi / #askRow / #aiCells / #aiFillRows / #aiScoreRows, sheetview.js picture): one row asked of a local model at a
//! time - one picture of its sheet with the row outlined in orange, a strict JSON schema for the answer, what the
//! engine read - and the answer kept as a suggestion: values an AI wrote stay "to check" until the person accepts the
//! row. AI Fill asks every row still to check on a sheet; its score asks the rows the person corrected (the engine's
//! reading, never the person's answer) and counts the values it got right. The question itself goes through the host
//! (the hub's LM Studio channel, the suite's settings file, LAN only): nothing here talks to a server.
//! Held to the classic page's own code by `tools/ask-walk.mjs` (`tests/fixtures/ask-walk.json`, `tests/ask.rs`).

use crate::model::{is_glyph_row, Model, Row};
use crate::review::{effective, rows_to_check, set_item, AiMark, Patch, Review};
use crate::values::ai_cells;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// What the model is told it is (askMessages' system message).
pub const SYSTEM: &str = "You read construction drawings for an HVAC sheet metal shop. Answer only from what the picture shows. Keep each value exactly as written on the drawing; give an empty string for a value you cannot read. Never guess a number. Answer in the JSON asked for.";

/// How many tokens an answer may take (the classic's maxTokens).
pub const MAX_TOKENS: u32 = 1500;

/// The earlier questions and answers kept per row (addThread).
pub const THREAD_KEEP: usize = 12;

/// `n` and the word, the word made plural for any other number than one; the number written with commas (countWords).
pub fn count_words(n: usize, one: &str) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{out} {}", if n == 1 { one.to_string() } else { format!("{one}s") })
}

/// The question the AI is asked for a row, by default (defaultQuestion).
pub fn default_question(row: &Row) -> String {
    match row.list.as_str() {
        "devices" => "This is an air device (diffuser or grille) on a mechanical plan, outlined in orange, with its tag nearby: a letter in a diamond, a CFM beside it, maybe TYP n under it. What type letter and CFM does its tag say, and what room is it in?",
        "runs" => "This is a duct run on a mechanical plan, inside the orange outline. What size labels are written along it (like 12x10 or 10Ø), and is it supply (SA), return (RA) or exhaust (EA)?",
        "vavs" => "This is a VAV box tag on a mechanical plan, outlined in orange. What does the tag say?",
        "rooms" => "What room number and room name does the room tag outlined in orange say?",
        "marks" => "This is a mark on a duct on a mechanical plan, inside the orange outline. Is a damper or an access panel marked there (a fire damper: a small triangle with FD; a smoke or fire / smoke damper: the same with SD or FSD; a volume damper: a line across the duct with a small hook; BDD; a motorized damper: MOD; AP; a duct coil or heater: its tag, HC-1 or EDH-1)? Say which, and on which duct.",
        _ if is_glyph_row(row) => "What is the single character in the middle of this picture, outlined in orange? Answer with that one character.",
        _ => "This is one row of a schedule on a mechanical drawing. Read each cell of the row outlined in orange, exactly as written.",
    }
    .to_string()
}

/// The JSON schema of the answer: the row's fields as text, how sure it is, a short note (answerSchema).
pub fn answer_schema(row: &Row) -> Value {
    let mut props = serde_json::Map::new();
    for f in &row.fields {
        props.insert(f.key.clone(), json!({ "type": "string" }));
    }
    let keys: Vec<&str> = row.fields.iter().map(|f| f.key.as_str()).collect();
    json!({
        "type": "object",
        "properties": { "values": { "type": "object", "properties": props, "required": keys, "additionalProperties": false }, "sure": { "type": "boolean" }, "note": { "type": "string" } },
        "required": ["values", "sure", "note"], "additionalProperties": false,
    })
}

/// A string as JS's `String(x || '')` / `String(x ?? '')` make it: a string as it is, a number as JS writes it, true /
/// false, an object "[object Object]", an array its items joined by commas; nothing (and, with `falsy`, anything false)
/// ''.
fn js_string(v: Option<&Value>, falsy: bool) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => {
            if falsy && !b {
                String::new()
            } else {
                b.to_string()
            }
        }
        Some(Value::Number(n)) => {
            let f = n.as_f64().unwrap_or(0.0);
            if falsy && (f == 0.0 || f.is_nan()) {
                String::new()
            } else {
                crate::model::js_num(f)
            }
        }
        Some(Value::Array(a)) => a.iter().map(|x| if x.is_null() { String::new() } else { js_string(Some(x), false) }).collect::<Vec<_>>().join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

/// JS's truthiness.
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        _ => true,
    }
}

/// A row's earlier questions and answers as chat messages (the last `keep` turns, words only: the picture and the
/// reading go with the new question alone; historyMessages).
pub fn history_messages(thread: &[Value], keep: usize) -> Vec<Value> {
    let mut out = vec![];
    for t in &thread[thread.len().saturating_sub(keep)..] {
        let q = js_string(t.get("q"), true).trim().to_string();
        let a = js_string(t.get("a"), true).trim().to_string();
        if q.is_empty() || a.is_empty() {
            continue;
        }
        out.push(json!({ "role": "user", "content": q.chars().take(2000).collect::<String>() }));
        out.push(json!({ "role": "assistant", "content": a.chars().take(2000).collect::<String>() }));
    }
    out
}

/// A string as JSON writes it.
fn json_text(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// The messages of one question: the system's words, the earlier questions (a follow-up), then the question with what
/// the engine read and the picture (askMessages).
pub fn ask_messages(row: &Row, cells: &BTreeMap<String, String>, question: &str, data_url: &str, thread: &[Value]) -> Vec<Value> {
    // (what was read, as JSON in the row's own field order)
    let read = row.fields.iter().map(|f| format!("{}:{}", json_text(&f.key), json_text(cells.get(&f.key).map(String::as_str).unwrap_or("")))).collect::<Vec<_>>().join(",");
    let keys = row.fields.iter().map(|f| format!("\"{}\" ({})", f.key, f.label)).collect::<Vec<_>>().join(", ");
    let mut out = vec![json!({ "role": "system", "content": SYSTEM })];
    out.extend(history_messages(thread, 6));
    out.push(json!({ "role": "user", "content": [
        { "type": "text", "text": format!("{question}\n\nThe values to give: {keys}.\nWhat the takeoff program read (may be wrong): {{{read}}}") },
        { "type": "image_url", "image_url": { "url": data_url } },
    ] }));
    out
}

/// One string value of a JSON text still being written, complete or cut short (None: the key has not come yet;
/// partialString).
pub fn partial_string(text: &str, key: &str) -> Option<String> {
    let re = Regex::new(&format!(r#""{}"\s*:\s*"((?:[^"\\]|\\.)*)("?)"#, regex::escape(key))).ok()?;
    let m = re.captures(text)?;
    let mut v = m[1].to_string();
    if m[2].is_empty() {
        // a half-written escape at the very end
        static END: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"\\(u[0-9a-fA-F]{0,3})?$").unwrap());
        v = END.replace(&v, "").to_string();
    }
    Some(serde_json::from_str::<String>(&format!("\"{v}\"")).unwrap_or(v))
}

/// What to show while the model writes: the row's fields filled in so far as the finished answer lists them (the
/// model answers by a tool call whose arguments are JSON being written), or its words (liveAnswer).
pub fn live_answer(row: &Row, text: &str, thinking: bool) -> String {
    if text.trim().is_empty() {
        return if thinking { "Thinking…".into() } else { String::new() };
    }
    if !text.trim_start().starts_with(['{', '[']) {
        return text.trim().to_string();
    }
    let mut lines = vec![];
    for f in &row.fields {
        if let Some(v) = partial_string(text, &f.key) {
            lines.push(format!("{}: {}", f.label, if v.trim().is_empty() { "—" } else { v.trim() }));
        }
    }
    if let Some(note) = partial_string(text, "note").filter(|n| !n.is_empty()) {
        lines.push(format!("Note: {note}"));
    }
    static SURE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r#""sure"\s*:\s*(true|false)"#).unwrap());
    if let Some(m) = SURE.captures(text) {
        lines.push(format!("Sure: {}", if &m[1] == "true" { "yes" } else { "no" }));
    }
    lines.join("\n")
}

/// How a thread entry's answer ended, beside its time ('' for a whole answer; endWords).
pub fn end_words(end: &str) -> &'static str {
    match end {
        "stopped" => "stopped",
        "quiet" => "the model went quiet",
        "cut" => "cut short",
        _ => "",
    }
}

/// An answer to one row: a value per field (trimmed; '' none), how sure, its note, the model that gave it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Answer {
    pub values: BTreeMap<String, String>,
    pub sure: bool,
    pub note: String,
    pub model: String,
}

/// The parsed answer the host hands back (`r.answer`), when it is one (an object: JS's typeof 'object').
fn answer_obj(r: &Value) -> Option<&Value> {
    r.get("answer").filter(|a| a.is_object() || a.is_array())
}

/// A field's value in an answer (`String(ans.values?.[key] ?? '').trim()`).
fn value_of(ans: &Value, key: &str) -> String {
    js_string(ans.get("values").and_then(|v| v.get(key)), false).trim().to_string()
}

/// The host's answer for a row as AI Fill and the score read it (#askRow): None when there is no answer in the form
/// asked for. `model`: the one asked (the host's `model` wins: the one that answered).
pub fn answer_of(row: &Row, r: &Value, model: &str) -> Option<Answer> {
    let ans = answer_obj(r)?;
    Some(Answer {
        values: row.fields.iter().map(|f| (f.key.clone(), value_of(ans, &f.key))).collect(),
        sure: truthy(ans.get("sure")),
        note: js_string(ans.get("note"), true),
        model: Some(js_string(r.get("model"), true)).filter(|m| !m.is_empty()).unwrap_or_else(|| model.to_string()),
    })
}

/// Ask AI's answer as its thread shows it: each field (— for none), its note, Sure; or, when it did not answer in the
/// form asked for, what it said. -> (the values when there is an answer to use, the words).
pub fn answer_text(row: &Row, r: &Value) -> (Option<BTreeMap<String, String>>, String) {
    let Some(ans) = answer_obj(r) else {
        let raw = js_string(r.get("raw"), true);
        return (None, format!("No answer in the form asked for. It said: {}", if raw.is_empty() { "nothing" } else { &raw }));
    };
    let values: BTreeMap<String, String> = row.fields.iter().map(|f| (f.key.clone(), value_of(ans, &f.key))).collect();
    let mut lines: Vec<String> = row.fields.iter().map(|f| format!("{}: {}", f.label, Some(&values[&f.key]).filter(|v| !v.is_empty()).map(String::as_str).unwrap_or("—"))).collect();
    if truthy(ans.get("note")) {
        lines.push(format!("Note: {}", js_string(ans.get("note"), false)));
    }
    lines.push(format!("Sure: {}", if truthy(ans.get("sure")) { "yes" } else { "no" }));
    (Some(values), lines.join("\n"))
}

/// One field of a score.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Scored {
    pub key: String,
    pub label: String,
    /// What the person corrected it to.
    pub want: String,
    /// What the AI said.
    pub got: String,
    /// right, wrong or blank.
    pub kind: String,
}

/// An answer scored against a row the person corrected: per field the person changed, right (the same, spaces and
/// case aside), blank (the AI gave nothing) or wrong (scoreAnswer).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Score {
    pub right: usize,
    pub wrong: usize,
    pub blank: usize,
    pub fields: Vec<Scored>,
}

pub fn score_answer(row: &Row, corrected: &BTreeMap<String, String>, values: &BTreeMap<String, String>) -> Score {
    let norm = |v: &str| v.trim().to_lowercase().split_whitespace().collect::<String>();
    let mut out = Score::default();
    for f in &row.fields {
        let Some(want) = corrected.get(&f.key) else { continue };
        let got = values.get(&f.key).cloned().unwrap_or_default();
        let (w, g) = (norm(want), norm(&got));
        let kind = if g.is_empty() {
            out.blank += 1;
            "blank"
        } else if g == w {
            out.right += 1;
            "right"
        } else {
            out.wrong += 1;
            "wrong"
        };
        out.fields.push(Scored { key: f.key.clone(), label: f.label.clone(), want: want.clone(), got, kind: kind.into() });
    }
    out
}

/// The rows AI Fill reads on sheet `n`: those still to check that have a place on it.
pub fn fill_rows<'a>(model: &'a Model, review: &Review, n: usize) -> Vec<&'a Row> {
    rows_to_check(model, review).into_iter().filter(|r| r.page == Some(n) && r.bx.is_some()).collect()
}

/// The rows the person corrected by hand (edited, not by an AI, with a place on a sheet) and their corrections: what
/// the score asks.
pub fn corrected_rows<'a>(model: &'a Model, review: &Review) -> Vec<(&'a Row, BTreeMap<String, String>)> {
    let mut out = vec![];
    for (_, r) in model.rows() {
        let Some(it) = review.items.get(&r.id) else { continue };
        if it.s == "edited" && it.ai.is_none() && r.bx.is_some() {
            if let Some(c) = it.cells.as_ref().filter(|c| !c.is_empty()) {
                out.push((r, c.clone()));
            }
        }
    }
    out
}

/// What AI Fill did: rows filled, rows it gave nothing for, rows it did not answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Filled {
    pub filled: usize,
    pub blank: usize,
    pub skipped: usize,
}

impl Filled {
    /// What it says when it is done, and whether that is an error (#aiFillRows' toast).
    pub fn words(&self) -> (String, bool) {
        let mut rest = vec![];
        if self.blank > 0 {
            rest.push(format!("{} left blank", self.blank));
        }
        if self.skipped > 0 {
            rest.push(format!("{} skipped (no picture or no answer)", self.skipped));
        }
        if self.filled > 0 {
            (format!("Filled {}{}: check them, then Accept", count_words(self.filled, "row"), if rest.is_empty() { String::new() } else { format!(", {}", rest.join(", ")) }), false)
        } else {
            (format!("Nothing filled: {}", if rest.is_empty() { "no rows".to_string() } else { rest.join(", ") }), true)
        }
    }
}

/// One row's answer put in the review (AI Fill's step): its values that pass the checks a typed value passes go in,
/// marked as from the AI (to check until Accept); none: nothing changes. -> the review, and what became of the row
/// (Some(true) filled, Some(false) blank; None: no answer).
pub fn fill_one(review: &Review, row: &Row, answer: Option<&Answer>, letters: &[String], now: &str) -> (Review, Option<bool>) {
    let Some(a) = answer else { return (review.clone(), None) };
    let (cells, _left) = ai_cells(row, &a.values, letters);
    if cells.is_empty() {
        return (review.clone(), Some(false));
    }
    let next = set_item(review, row, Patch { s: Some("edited".into()), cells: Some(cells), omit: Some(false), ai: Some(Some(AiMark { model: a.model.clone(), at: now.into() })), by: Some(None) }, now);
    (next, Some(true))
}

/// Ask AI's Use This Answer: the answer's values that pass the checks in the row, marked as from the AI. -> the review,
/// the values left out (with why); None when no value is left to use.
pub fn use_answer(review: &Review, row: &Row, values: &BTreeMap<String, String>, model: &str, at: &str, letters: &[String], now: &str) -> (Option<Review>, Vec<String>) {
    let (cells, left) = ai_cells(row, values, letters);
    if cells.is_empty() {
        return (None, left);
    }
    (Some(set_item(review, row, Patch { s: Some("edited".into()), cells: Some(cells), omit: Some(false), ai: Some(Some(AiMark { model: model.into(), at: at.into() })), by: Some(None) }, now)), left)
}

/// The score over the rows corrected: the totals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Totals {
    pub right: usize,
    pub wrong: usize,
    pub blank: usize,
}

impl Totals {
    pub fn add(&mut self, s: &Score) {
        self.right += s.right;
        self.wrong += s.wrong;
        self.blank += s.blank;
    }
    pub fn all(&self) -> usize {
        self.right + self.wrong + self.blank
    }
    /// The AI Score window's head and its line under it (#aiScoreDialog).
    pub fn words(&self, model: &str, rows: usize) -> (String, String) {
        (
            format!("{model} read {} of {} right", self.right, count_words(self.all(), "corrected value")),
            format!("{} wrong, {} left blank, on {} you corrected. When most come out right, AI Fill is worth running on your sets; when they do not, keep checking row by row or try another model.", count_words(self.wrong, "value"), count_words(self.blank, "value"), count_words(rows, "row")),
        )
    }
    /// The score kept with the Local AI settings (Keep This Score: ai.json's `eval`).
    pub fn eval(&self, model: &str, at: &str, set: &str) -> Value {
        json!({ "model": model, "right": self.right, "total": self.all(), "blank": self.blank, "at": at, "set": set })
    }
}

/// The row's questions and answers so far (the review's `threads`).
pub fn thread_of(review: &Review, id: &str) -> Vec<Value> {
    review.extra.get("threads").and_then(|t| t.get(id)).and_then(|t| t.as_array()).cloned().unwrap_or_default()
}

/// The review's `threads` with one more question and answer for row `id` (the last twelve kept; addThread). The
/// row's status is not changed by it.
pub fn add_thread(review: &Review, id: &str, entry: Value) -> Value {
    let mut all = review.extra.get("threads").and_then(|t| t.as_object()).cloned().unwrap_or_default();
    let mut list = all.get(id).and_then(|t| t.as_array()).cloned().unwrap_or_default();
    list.push(entry);
    let from = list.len().saturating_sub(THREAD_KEEP);
    all.insert(id.into(), Value::Array(list.split_off(from)));
    Value::Object(all)
}

/// The review's `threads` with row `id`'s conversation forgotten (Start Over; clearThread).
pub fn clear_thread(review: &Review, id: &str) -> Value {
    let mut all = review.extra.get("threads").and_then(|t| t.as_object()).cloned().unwrap_or_default();
    all.remove(id);
    Value::Object(all)
}

/// A thread entry: the question, the answer's words, the model, when, and how it ended when it did not finish.
pub fn thread_entry(q: &str, a: &str, model: &str, at: &str, end: Option<&str>) -> Value {
    let mut e = json!({ "q": q, "a": a, "model": model, "at": at });
    if let Some(end) = end {
        e["end"] = json!(end);
    }
    e
}

/// The picture of a row the AI is shown: what of the sheet it takes (page pixels at scale 1, the sheet as drawn, y
/// down), the scale it is drawn at, its size, and the orange outline drawn round the row (sheetview.js picture).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Crop {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub scale: f64,
    pub width: usize,
    pub height: usize,
    /// The outline in the picture's pixels: left, top, width, height.
    pub outline: [f64; 4],
    pub line_width: f64,
    /// The outline's dash and gap.
    pub dash: [f64; 2],
}

/// The orange the row is outlined in (the question says "outlined in orange").
pub const OUTLINE: [u8; 3] = [0xf0, 0x8a, 0x24];

/// The crop of a sheet `w` × `h` (points) round `rect` (the row's box in page points from the top left): a quarter of
/// its size round it (`pad`), about `px` across and at most `max_px` high, never finer than 12 pixels a point.
pub fn crop(rect: [f64; 4], w: f64, h: f64, pad: f64, px: f64, max_px: f64) -> Crop {
    let (bw, bh) = (rect[2] - rect[0], rect[3] - rect[1]);
    let pad_px = bw.max(bh) * pad + 6.0;
    let x0 = (rect[0] - pad_px).max(0.0);
    let y0 = (rect[1] - pad_px).max(0.0);
    let x1 = (rect[2] + pad_px).min(w);
    let y1 = (rect[3] + pad_px).min(h);
    let s = (px / (x1 - x0).max(1.0)).min(max_px / (y1 - y0).max(1.0)).min(12.0);
    let width = (((x1 - x0) * s).round() as usize).max(1);
    let height = (((y1 - y0) * s).round() as usize).max(1);
    let lw = (width as f64 / 400.0).round().max(2.0);
    let g = 3.0;
    Crop { x0, y0, x1, y1, scale: s, width, height, outline: [(rect[0] - x0) * s - g, (rect[1] - y0) * s - g, bw * s + 2.0 * g, bh * s + 2.0 * g], line_width: lw, dash: [7.0 * lw / 2.0, 4.0 * lw / 2.0] }
}

/// The crop Ask AI and AI Fill take (the classic's defaults).
pub fn crop_for(rect: [f64; 4], w: f64, h: f64) -> Crop {
    crop(rect, w, h, 0.25, 1100.0, 1600.0)
}

/// The row's values as the review has them now (the engine's reading as corrected so far).
pub fn read_now(row: &Row, review: &Review) -> BTreeMap<String, String> {
    effective(row, review).cells
}

/// A text embedding model cannot read a picture: not offered (the classic's filter).
pub fn offered(id: &str) -> bool {
    !id.to_lowercase().contains("embed")
}

/// A model that reads pictures, by its name (the classic's `vision`): picked first when nothing else is.
pub fn reads_pictures(id: &str) -> bool {
    static A: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)qwen.*vl|vl.*qwen").unwrap());
    static B: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)\bvl\b|vision|llava|pixtral|minicpm-?v|gemma-?3").unwrap());
    A.is_match(id) || B.is_match(id)
}

/// The model a question goes to: the one the settings name when it is loaded, else the one picked last, else (Ask AI)
/// one that reads pictures, else the first.
pub fn pick_model(models: &[String], served: &str, remembered: &str, vision_first: bool) -> String {
    models
        .iter()
        .find(|m| !served.is_empty() && *m == served)
        .or_else(|| models.iter().find(|m| !remembered.is_empty() && *m == remembered))
        .or_else(|| if vision_first { models.iter().find(|m| reads_pictures(m)) } else { None })
        .or_else(|| models.first())
        .cloned()
        .unwrap_or_default()
}

/// Where the AI server is, in words ("LM Studio on this PC, port 1234" / "the AI server at SHOP-PC:1234").
pub fn server_words(host: &str, port: u16) -> String {
    if host.is_empty() {
        format!("LM Studio on this PC, port {port}")
    } else {
        format!("the AI server at {host}:{port}")
    }
}

/// The status line under Model: why the server did not answer, how the last question ended, or where it is and how
/// many models it has (and the text embedding models left out).
pub fn status_words(host: &str, port: u16, error: &str, notice: &str, models: usize, skipped: usize) -> String {
    if !error.is_empty() {
        return format!("{} did not answer: {error}. Start its server (LM Studio's Developer tab) with the worker model loaded, e.g. Qwen3.5-9B.", if host.is_empty() { "LM Studio" } else { "The AI server" });
    }
    if !notice.is_empty() {
        return notice.to_string();
    }
    let left = if skipped > 0 { format!(" ({} left out: {} read a picture)", count_words(skipped, "text embedding model"), if skipped == 1 { "it cannot" } else { "they cannot" }) } else { String::new() };
    format!("{}: {}{left}", server_words(host, port), count_words(models, "model"))
}

/// A server typed by a person, "port" or "machine:port" -> (machine, '' for this PC; port), or why not. Only this PC or
/// the shop's own network (localai.js parseServer, isLanHost).
pub fn parse_server(text: &str) -> Result<(String, u16), String> {
    let s = text.trim();
    if s.is_empty() {
        return Err("Type the port of LM Studio's server on this PC, or machine:port for one on the shop's network".into());
    }
    let at = s.rfind(':').filter(|&i| i > 0);
    let host = at.map(|i| s[..i].trim()).unwrap_or("");
    let p = at.map(|i| &s[i + 1..]).unwrap_or(s).trim();
    let port = p.parse::<u32>().ok().filter(|p| (1..65536).contains(p)).ok_or("The port is a whole number from 1 to 65535")?;
    if !host.is_empty() && !is_lan_host(host) {
        return Err("The machine is a name or an address on the shop's network (SHOP-PC or 192.168.1.20); nothing out on the internet".into());
    }
    let h = host.to_lowercase();
    let host = if host.is_empty() || h == "127.0.0.1" || h == "localhost" { String::new() } else { host.to_string() };
    Ok((host, port as u16))
}

/// This PC or the shop's own network: loopback, a private IPv4 address, a link-local one, or a plain machine name.
pub fn is_lan_host(host: &str) -> bool {
    let h = host.trim().to_lowercase();
    if h.is_empty() || h.len() > 253 {
        return false;
    }
    if h == "localhost" || h == "::1" || h == "[::1]" {
        return true;
    }
    static IP: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$").unwrap());
    if let Some(m) = IP.captures(&h) {
        let n: Vec<u32> = (1..=4).map(|i| m[i].parse().unwrap_or(999)).collect();
        if n.iter().any(|x| *x > 255) {
            return false;
        }
        let (a, b) = (n[0], n[1]);
        return a == 127 || a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168) || (a == 169 && b == 254);
    }
    static NAME: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9-]{0,62})(\.(local|lan|home|internal))?$").unwrap());
    NAME.is_match(&h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_in_words() {
        assert_eq!(count_words(1, "row"), "1 row");
        assert_eq!(count_words(0, "row"), "0 rows");
        assert_eq!(count_words(12345, "value"), "12,345 values");
    }

    #[test]
    fn servers_stay_on_the_shops_network() {
        assert_eq!(parse_server("1234"), Ok((String::new(), 1234)));
        assert_eq!(parse_server(" SHOP-PC:1235 "), Ok(("SHOP-PC".into(), 1235)));
        assert_eq!(parse_server("192.168.1.20:1234"), Ok(("192.168.1.20".into(), 1234)));
        assert_eq!(parse_server("localhost:4321"), Ok((String::new(), 4321)));
        assert!(parse_server("8.8.8.8:1234").unwrap_err().contains("nothing out on the internet"));
        assert!(parse_server("models.example.com:443").is_err());
        assert!(parse_server("70000").unwrap_err().contains("1 to 65535"));
        assert!(parse_server("").is_err());
        assert!(is_lan_host("172.20.0.4") && !is_lan_host("172.32.0.4") && is_lan_host("shop.local") && !is_lan_host("shop.com"));
    }

    #[test]
    fn the_model_asked() {
        let m = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(pick_model(&m(&["a", "b"]), "b", "a", true), "b");
        assert_eq!(pick_model(&m(&["a", "b"]), "", "b", true), "b");
        assert_eq!(pick_model(&m(&["text-model", "qwen3-vl-8b"]), "", "", true), "qwen3-vl-8b");
        assert_eq!(pick_model(&m(&["text-model", "qwen3-vl-8b"]), "", "", false), "text-model");
        assert_eq!(pick_model(&[], "", "", true), "");
        assert!(!offered("text-embedding-nomic") && offered("qwen/qwen3.5-9b"));
    }
}
