//! The window's control channel: what a host (the AlmostCAD hub, its AI control) asks of it, one method and its
//! params in, a JSON answer or a refusal in words out. The web build puts it on the page as `window.almosttakeoff`
//! (`request(method, params)`, `execute(command, params)`); the native window and the tests call [`handle`] itself, so
//! both builds answer through this one dispatch. The methods are in the web crate's CONTROL.md.

use crate::app::TakeoffApp;
use crate::set::Export;
use almosttakeoff_review::automation::{OpenSet, Roots, ACTIONS};
use almosttakeoff_review::{Automation, History, Review};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// The commands `execute` runs (and `commands` lists), with their labels. The review.* ones act on the row being looked
/// at (`params.row`, else the one picked): `commands` names it (`row`), so Show me rings that row's own button.
pub const COMMANDS: [(&str, &str); 34] = [
    ("set.open", "Open…"),
    ("set.reread", "Read Again"),
    ("plan.read", "Read a Duct Plan…"),
    ("set.compare", "Compare With Earlier Set…"),
    ("export.changes", "Export Changes CSV"),
    ("layers.show", "Show as Layers"),
    ("layers.color", "Color by Layer"),
    ("layers.all", "Show All Layers"),
    ("review.next", "Next to Check"),
    ("review.accept", "Accept"),
    ("review.edit", "Fix…"),
    ("review.leave_out", "Leave out"),
    ("review.show", "Show"),
    ("review.reset", "Use the Reading"),
    ("review.ask_ai", "Ask AI…"),
    ("review.ai_fill", "AI Fill…"),
    ("send.almostcad", "Send to AlmostCAD"),
    ("send.almostcam", "Send to AlmostCAM"),
    ("model.almostcad", "Send the level to AlmostCAD"),
    ("model.almostcam", "Send the level to AlmostCAM"),
    ("model.csv", "Save the level's CSV"),
    ("view.home", "Home"),
    ("view.fit", "Fit the sheet"),
    ("view.sheet", "Show a sheet"),
    ("review.undo", "Undo"),
    ("review.redo", "Redo"),
    ("set.close", "Close Set"),
    ("set.prev", "Previous Set"),
    ("set.next", "Next Set"),
    ("set.stop", "Stop Reading"),
    ("export.almostcad", "Export for AlmostCAD"),
    ("export.csv", "Export CSV"),
    ("export.json", "Export takeoff JSON"),
    ("export.layouts", "Export Layouts…"),
];

/// One request. -> its answer, or why not.
pub fn handle(app: &mut TakeoffApp, method: &str, params: &Value) -> Result<Value, String> {
    match method {
        "state" => Ok(state(app)),
        "compare" => compare(app, params),
        "layouts" => {
            app.set_layouts(&params["items"]);
            Ok(json!({ "layouts": app.layouts.kept.len() }))
        }
        "open" => open(app, params),
        "close" => {
            if let Some(i) = model_named(app, params)? {
                let id = model_id(app, i);
                app.close_model(i);
                return Ok(json!({ "closed": id }));
            }
            let i = set_index(app, params)?;
            let id = set_id(app, i);
            app.close(i);
            Ok(json!({ "closed": id }))
        }
        "model_takeoff" => model_takeoff(app, params),
        "save_review" => save_review(app, params),
        "set_review" => set_review(app, params),
        "export" => export(app, params),
        "tool.call" => tool_call(app, params),
        "almostcam_parts" => with_automation(app, |auto| auto.almostcam_parts(params)),
        "commands" => Ok(json!({ "commands": commands(app) })),
        "execute" => execute(app, params["command"].as_str().unwrap_or(""), &params["params"]),
        "ocr_host" => {
            app.set_ocr_host(params["reads"].as_bool() == Some(true), params["missing"].as_str().map(String::from));
            Ok(json!({ "reads": params["reads"].as_bool() == Some(true) }))
        }
        "ocr_answers" => ocr_answers(app, params),
        "ai_answer" => app.ai_answer(params),
        "help_context" => Ok(app.help_context()),
        "ai_chunk" => app.ai_chunk(params),
        "ui.inspect" => Ok(ui_inspect(app)),
        "ui.find" => ui_find(app, params),
        "ui.reveal" => {
            let id = params["row"].as_str().filter(|r| !r.is_empty()).ok_or("ui.reveal needs row: a row's id.")?;
            let d = app.doc_mut().ok_or("No set is shown.")?;
            d.set.row(id).ok_or_else(|| format!("There is no row \"{id}\" in the set shown."))?;
            d.pick(id, false);
            Ok(json!({ "row": id }))
        }
        "glyphs" => {
            let lib = match &params["library"] {
                Value::Object(_) => params["library"].to_string(),
                Value::String(t) => t.clone(),
                _ => return Err("glyphs needs library: the glyph library's JSON (fingerprint -> character).".into()),
            };
            app.set_glyphs(&lib);
            Ok(json!({ "characters": app.glyphs.len() }))
        }
        _ => Err(format!("Unknown method \"{method}\". The methods are: state, open, close, save_review, set_review, export, tool.call, almostcam_parts, model_takeoff, commands, execute, ocr_host, ocr_answers, ai_answer, ai_chunk, help_context, ui.inspect, ui.find, ui.reveal, glyphs.")),
    }
}

/// A set's id in the answers ("set1").
pub fn set_id(app: &TakeoffApp, i: usize) -> String {
    app.docs.get(i).map(|d| format!("set{}", d.key)).unwrap_or_default()
}

/// A building model's id in the answers ("model3").
pub fn model_id(app: &TakeoffApp, i: usize) -> String {
    app.models.get(i).map(|m| format!("model{}", m.key)).unwrap_or_default()
}

/// The building model a request names (`model`, or `set` naming one: its id or name), else the one shown when no set is.
fn model_named(app: &TakeoffApp, params: &Value) -> Result<Option<usize>, String> {
    let named = params["model"].as_str().or(params["set"].as_str()).map(str::trim).filter(|s| !s.is_empty());
    match named {
        Some(r) => {
            let i = app.models.iter().position(|m| format!("model{}", m.key) == r || m.name() == r);
            if i.is_none() && params["model"].is_string() {
                return Err(format!("No open building model is \"{r}\" (state lists them under models)."));
            }
            Ok(i)
        }
        None => Ok(if app.active.is_none() { app.shown_model } else { None }),
    }
}

/// model_takeoff {model?, level?}: a level's takeoff of a building model (the one shown, the level drawn when none is
/// named), as AlmostCAD TAKEOFF reads it, for the host to send on; with its name and its CSV.
fn model_takeoff(app: &mut TakeoffApp, params: &Value) -> Result<Value, String> {
    let i = model_named(app, params)?.ok_or("No building model is shown: open one first (open an .ifc), or name one (model).")?;
    let m = &app.models[i];
    let level = m.level_of(&params["level"])?;
    let t = &m.takeoffs[level].json;
    let (file, csv) = m.csv(level);
    Ok(json!({
        "model": model_id(app, i), "name": t["job"], "level": m.read.levels[level].name, "path": m.path.display().to_string(),
        "takeoff": t, "csv_name": file, "csv": csv,
        "lines": t["runs"].as_array().map(Vec::len).unwrap_or(0), "devices": t["terminals"].as_array().map(Vec::len).unwrap_or(0),
    }))
}

/// The set a request names (`set`: its id or name), else the one shown.
fn set_index(app: &TakeoffApp, params: &Value) -> Result<usize, String> {
    match params["set"].as_str().filter(|s| !s.is_empty()) {
        Some(r) => app.docs.iter().position(|d| format!("set{}", d.key) == r || d.set.name == r).ok_or_else(|| format!("No open set is \"{r}\" (state lists them).")),
        None => app.active.ok_or_else(|| "No set is shown: open one first (open), or name one (set).".to_string()),
    }
}

/// The window as it is: the sets open (each dirty when its review changed since the host last took it), the one
/// shown and its sheet, the reading under way, what went wrong last.
pub fn state(app: &TakeoffApp) -> Value {
    let sets: Vec<Value> = app
        .docs
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let sheet = d.set.sheets.iter().find(|s| s.n == d.selected);
            json!({
                "id": set_id(app, i),
                "name": d.set.name,
                "path": d.set.path.display().to_string(),
                "active": app.active == Some(i),
                "dirty": d.set.dirty,
                "sheets": d.set.sheets.len(),
                "schedules": d.set.result.schedules.len(),
                "to_check": d.set.to_check(),
                "sheet": sheet.map(|s| json!({ "page": s.n, "number": s.number, "title": s.title, "kind": s.kind })),
                "list": d.list,
                "picked": d.picked,
            })
        })
        .collect();
    let models: Vec<Value> = app
        .models
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let levels: Vec<Value> = (0..m.takeoffs.len())
                .map(|k| {
                    let [lines, devices, vavs, units] = m.counts(k);
                    json!({ "name": m.read.levels[k].name, "lines": lines, "devices": devices, "vavs": vavs, "units": units })
                })
                .collect();
            json!({
                "id": model_id(app, i), "name": m.name(), "path": m.path.display().to_string(), "from": m.read.from,
                "active": app.shown_model == Some(i) && app.active.is_none(), "levels": levels, "level": m.shown, "notes": m.notes,
            })
        })
        .collect();
    // (the same sets as the hub's other programs list theirs: doc, name, dirty, active; a building model is never dirty)
    let mut documents: Vec<Value> = sets.iter().map(|s| json!({ "doc": s["id"], "name": s["name"], "path": s["path"], "dirty": s["dirty"], "active": s["active"] })).collect();
    documents.extend(models.iter().map(|m| json!({ "doc": m["id"], "name": m["name"], "path": m["path"], "dirty": false, "active": m["active"] })));
    let shown = match (app.active, app.shown_model) {
        (Some(i), _) => Some(set_id(app, i)),
        (None, Some(i)) => Some(model_id(app, i)),
        _ => None,
    };
    json!({
        "sets": sets,
        "models": models,
        "documents": documents,
        "shown": shown,
        "dirty": app.docs.iter().any(|d| d.set.dirty),
        "reading": app.reading().map(|name| json!({ "name": name, "done": app.progress.map(|p| p.0), "total": app.progress.map(|p| p.1), "ocr_waiting": app.ocr_waiting() })),
        "error": app.error(),
    })
}

/// Bytes from base64 (standard alphabet, padding optional).
pub fn from_base64(text: &str) -> Result<Vec<u8>, String> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let clean: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        for (k, &c) in chunk.iter().enumerate() {
            n |= val(c).ok_or("bytes: not base64")? << (18 - 6 * k);
        }
        let take = match chunk.len() {
            4 => 3,
            3 => 2,
            2 => 1,
            _ => return Err("bytes: base64 cut short".into()),
        };
        out.extend(&n.to_be_bytes()[1..1 + take]);
    }
    Ok(out)
}

/// How many sets' bytes may wait handed over at once (a call the page gave up on leaves its bytes behind: the oldest go).
const HANDED_MAX: usize = 4;

static HANDED: Mutex<Vec<(u64, Vec<u8>)>> = Mutex::new(Vec::new());
static HANDED_NEXT: AtomicU64 = AtomicU64::new(1);

/// A file's bytes handed to the window as they are, not through JSON (the web page's `request("open", {bytes})` with
/// an ArrayBuffer or a typed array). -> the number `open` takes them by (`handed`).
pub fn hand_over(bytes: Vec<u8>) -> u64 {
    let n = HANDED_NEXT.fetch_add(1, Ordering::Relaxed);
    let mut h = HANDED.lock().unwrap_or_else(|e| e.into_inner());
    h.push((n, bytes));
    let over = h.len().saturating_sub(HANDED_MAX);
    h.drain(..over);
    n
}

/// The bytes handed over under `n`, taken (once).
fn take_handed(n: u64) -> Option<Vec<u8>> {
    let mut h = HANDED.lock().unwrap_or_else(|e| e.into_inner());
    let i = h.iter().position(|(k, _)| *k == n)?;
    Some(h.remove(i).1)
}

/// open {name, bytes (handed over: `handed`) | base64 | bytes: [numbers], review?: the review file's text or its JSON}:
/// the set is read (on the web a few sheets a frame); state tells when it is open.
fn open(app: &mut TakeoffApp, params: &Value) -> Result<Value, String> {
    let name = params["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("drawing set.pdf").to_string();
    if almosttakeoff_modelread::is_model_file(&name) {
        return open_model(app, &name, params);
    }
    let bytes = match (&params["handed"], &params["base64"], &params["bytes"]) {
        (Value::Number(n), _, _) => n.as_u64().and_then(take_handed).ok_or("The bytes handed over are gone: hand them over again.")?,
        (_, Value::String(b), _) => from_base64(b)?,
        (_, _, Value::String(b)) => from_base64(b)?,
        (_, _, Value::Array(a)) => a.iter().map(|v| v.as_u64().filter(|n| *n < 256).map(|n| n as u8).ok_or("bytes: numbers 0 to 255")).collect::<Result<_, _>>()?,
        _ => return Err("open needs name and the file's bytes (an ArrayBuffer or Uint8Array on the page, base64, or bytes as numbers).".into()),
    };
    if bytes.is_empty() {
        return Err(format!("{name}: the file is empty."));
    }
    let review = match &params["review"] {
        Value::String(t) if !t.trim().is_empty() => Some(t.clone()),
        Value::Object(_) => Some(params["review"].to_string()),
        _ => None,
    };
    // the same set already open (by its path when the host gives one, else by its name) is replaced by what the host hands
    // over now; two sets of one name from two folders stay two sets
    let path = PathBuf::from(params["path"].as_str().filter(|p| !p.is_empty()).unwrap_or(&name));
    let by_path = params["path"].as_str().is_some_and(|p| !p.is_empty());
    if let Some(i) = app.docs.iter().position(|d| if by_path { d.set.path == path } else { d.set.name == name && d.set.path.parent().is_none_or(|p| p.as_os_str().is_empty()) }) {
        app.close(i);
    }
    if let Some(by) = params["converted"].as_str().filter(|b| !b.is_empty()) {
        app.converted.insert(path.clone(), by.to_string());
    }
    app.open_bytes(path, bytes, review);
    if let Some(e) = app.error() {
        return Err(e.to_string());
    }
    Ok(json!({ "reading": true, "name": name, "note": "The set is being read: state shows it under sets when it is open." }))
}

/// open {name: "<model>.ifc" | "<model>.rvt", ifc?, params?, note?, path?, bytes...}: a building model, read at once.
/// A .rvt comes as the IFC text the hub's Revit reader wrote (`ifc`), with the parameters Revit saved and the reader's
/// note; an .ifc as its bytes (or its text as `ifc`).
fn open_model(app: &mut TakeoffApp, name: &str, params: &Value) -> Result<Value, String> {
    let text = match &params["ifc"] {
        Value::String(t) => t.clone(),
        _ if name.to_ascii_lowercase().ends_with(".rvt") => {
            return Err(format!("{name}: a Revit file comes as the IFC text the hub's Revit reader wrote for it (ifc), with its parameters (params)."));
        }
        _ => {
            let bytes = match (&params["handed"], &params["base64"], &params["bytes"]) {
                (Value::Number(n), _, _) => n.as_u64().and_then(take_handed).ok_or("The bytes handed over are gone: hand them over again.")?,
                (_, Value::String(b), _) => from_base64(b)?,
                (_, _, Value::String(b)) => from_base64(b)?,
                (_, _, Value::Array(a)) => a.iter().map(|v| v.as_u64().filter(|n| *n < 256).map(|n| n as u8).ok_or("bytes: numbers 0 to 255")).collect::<Result<_, _>>()?,
                _ => return Err("open needs name and the file's bytes (or a model's IFC text as ifc).".into()),
            };
            String::from_utf8_lossy(&bytes).into_owned()
        }
    };
    let path = PathBuf::from(params["path"].as_str().filter(|p| !p.is_empty()).unwrap_or(name));
    let p = params["params"].is_object().then_some(&params["params"]);
    let i = app.open_model(path, &text, p, params["note"].as_str())?;
    let m = &app.models[i];
    let levels: Vec<Value> = (0..m.takeoffs.len()).map(|k| json!({ "name": m.read.levels[k].name, "lines": m.counts(k)[0] })).collect();
    Ok(json!({ "opened": true, "model": model_id(app, i), "name": m.name(), "from": m.read.from, "levels": levels }))
}

/// save_review {set?}: the review as the file beside the set holds it, for the host to write there; the set is no
/// longer dirty.
fn save_review(app: &mut TakeoffApp, params: &Value) -> Result<Value, String> {
    let i = set_index(app, params)?;
    let id = set_id(app, i);
    let d = &mut app.docs[i];
    let text = d.set.review_text();
    d.set.dirty = false;
    Ok(json!({ "set": id, "name": d.set.name, "file": format!("{}.review.json", d.set.name), "review": serde_json::from_str::<Value>(&text).unwrap_or(Value::Null), "text": text }))
}

/// set_review {set?, review}: the review kept beside a set (its text or JSON), for a set the host opened by message:
/// it becomes the set's review (no undo step), as it would have with open {review}.
fn set_review(app: &mut TakeoffApp, params: &Value) -> Result<Value, String> {
    let i = set_index(app, params)?;
    let text = match &params["review"] {
        Value::String(t) => t.clone(),
        Value::Object(_) => params["review"].to_string(),
        _ => return Err("set_review needs review: the review file's text or its JSON.".into()),
    };
    let d = &mut app.docs[i];
    d.set.history = History::new(Review::clean(&text, &crate::set::engine()));
    d.set.dirty = false;
    Ok(json!({ "set": set_id(app, i), "items": app.docs[i].set.review().items.len(), "to_check": app.docs[i].set.to_check() }))
}

/// export {kind: almostcad | csv | json, set?, sheet? (a sheet number; the one shown by default)}: the file's bytes
/// (base64) and the name to offer in the host's Save box.
fn export(app: &mut TakeoffApp, params: &Value) -> Result<Value, String> {
    let what = match params["kind"].as_str().unwrap_or("") {
        "almostcad" | "takeoff" | "takeoff_json" => Export::AlmostCad,
        "csv" => Export::Csv,
        "json" | "tables" => Export::TablesJson,
        "changes" => Export::Changes,
        k => return Err(format!("export needs kind: almostcad, csv, json or changes (not \"{k}\").")),
    };
    let i = set_index(app, params)?;
    let d = &app.docs[i];
    let page = match params["sheet"].as_str() {
        Some(n) => d.set.sheets.iter().find(|s| s.number == n).map(|s| s.n).ok_or_else(|| format!("The set has no sheet {n}."))?,
        None => d.selected,
    };
    let text = d.set.export(what, page)?;
    // (a DXF drawing's takeoff for AlmostCAD: the PDF its sheets were plotted as goes along, to lie beside it)
    let sheet_pdf = (what == Export::AlmostCad).then(|| d.set.sheet_pdf_name()).flatten().map(|name| json!({ "name": name, "base64": b64(&d.set.pdf) }));
    Ok(json!({
        "sheet_pdf": sheet_pdf,
        "name": d.set.export_name(what, page),
        "mime": if matches!(what, Export::Csv | Export::Changes) { "text/csv" } else { "application/json" },
        "base64": b64(text.as_bytes()),
        "bytes": text.len(),
    }))
}

fn b64(b: &[u8]) -> String {
    almosttakeoff_review::snapshot::base64(b)
}

/// The window's sets lent to the review crate's `Automation` for one call (moved, not copied, and taken back after, with
/// what the call changed: a set it closed is closed, the one it shows is shown).
fn with_automation(app: &mut TakeoffApp, call: impl FnOnce(&mut Automation) -> Result<Value, String>) -> Result<Value, String> {
    let mut auto = Automation::new(Some(Roots::default()));
    for d in app.docs.iter_mut() {
        let id = format!("set{}", d.key);
        auto.sets.push(OpenSet {
            id,
            path: d.set.path.clone(),
            name: d.set.name.clone(),
            result: std::mem::take(&mut d.set.result),
            model: std::mem::take(&mut d.set.model),
            history: std::mem::replace(&mut d.set.history, History::new(Review::new(""))),
            read: 1,
            unsaved: None,
        });
    }
    if let Some(i) = app.active {
        let _ = auto.call(&json!({ "action": "switch", "set": set_id(app, i) }));
    }
    let answer = call(&mut auto);
    let shown = auto.current().map(|s| s.id.clone());
    let mut back: Vec<OpenSet> = std::mem::take(&mut auto.sets);
    let mut closed = vec![];
    for (i, d) in app.docs.iter_mut().enumerate() {
        let id = format!("set{}", d.key);
        match back.iter().position(|s| s.id == id) {
            Some(k) => {
                let s = back.swap_remove(k);
                d.set.result = s.result;
                d.set.model = s.model;
                let before = std::mem::replace(&mut d.set.history, s.history);
                if before.review != d.set.history.review {
                    d.set.save_review();
                }
            }
            None => closed.push(i),
        }
    }
    for i in closed.into_iter().rev() {
        app.close(i);
    }
    if let Some(id) = shown {
        if let Some(i) = app.docs.iter().position(|d| format!("set{}", d.key) == id) {
            app.active = Some(i);
        }
    }
    answer
}

/// tool.call {name, args}: an action of the `almosttakeoff` tool (the review crate's `Automation`, the command-line
/// tool's 21 actions) on the sets open in the window. `name` is the action (or `args.action` names it). The window
/// gives it no folders: what reads or writes files (open by path, read, save, send, export to a path) is refused,
/// and the host opens, saves and exports through the methods above.
fn tool_call(app: &mut TakeoffApp, params: &Value) -> Result<Value, String> {
    let mut args = if params["args"].is_object() { params["args"].clone() } else { json!({}) };
    if let Some(name) = params["name"].as_str().filter(|n| ACTIONS.contains(n)) {
        args["action"] = json!(name);
    }
    with_automation(app, |auto| auto.call(&args))
}

/// ocr_answers {answers: [{key, tsv}], error?}: the host's OCR of the pictures the reading asked for (Tesseract's TSV of
/// each); `error`: it could not read (the reading goes on without, its notes saying why).
fn ocr_answers(app: &mut TakeoffApp, params: &Value) -> Result<Value, String> {
    let answers: Vec<(String, Vec<almosttakeoff_pipeline::ocr::TessWord>)> = params["answers"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| Some((x["key"].as_str()?.to_string(), almosttakeoff_pipeline::ocr::parse_tsv(x["tsv"].as_str().unwrap_or(""))))).collect())
        .unwrap_or_default();
    let error = params["error"].as_str().filter(|e| !e.trim().is_empty());
    let waiting = app.ocr_answers(answers, error)?;
    Ok(json!({ "waiting": waiting }))
}

/// ui.inspect: the window's size in its points (`window`: [width, height]), to scale ui.find's places to the page.
fn ui_inspect(app: &TakeoffApp) -> Value {
    let r = app.ctx.content_rect();
    json!({ "window": [r.width(), r.height()] })
}

/// ui.find {name, row?}: the window's buttons whose name is `name` (or starts with it; no case), in reading order:
/// [{name, rect: [left, top, width, height] in the window's points, enabled}]. row: only that row's (an item id).
fn ui_find(app: &TakeoffApp, params: &Value) -> Result<Value, String> {
    let want = params["name"].as_str().unwrap_or("").trim().trim_end_matches('…').to_lowercase();
    if want.is_empty() {
        return Err("ui.find needs name: a button's name.".into());
    }
    let row = params["row"].as_str().unwrap_or("");
    let mut found: Vec<(&String, &(String, egui::Rect, bool))> = app
        .places
        .iter()
        .filter(|(k, (n, _, _))| {
            let n = n.trim_end_matches('…').to_lowercase();
            (n == want || n.starts_with(&format!("{want} "))) && (row.is_empty() || k.ends_with(&format!(" {row}")))
        })
        .collect();
    found.sort_by(|a, b| (a.1 .1.top(), a.1 .1.left()).partial_cmp(&(b.1 .1.top(), b.1 .1.left())).unwrap_or(std::cmp::Ordering::Equal));
    Ok(json!({ "widgets": found.iter().map(|(_, (n, r, on))| json!({ "name": n, "rect": [r.left(), r.top(), r.width(), r.height()], "enabled": on })).collect::<Vec<_>>() }))
}

/// The keys of the commands that have one.
fn keys_of(id: &str) -> &'static str {
    match id {
        "review.next" => "N",
        "review.accept" => "A",
        "review.edit" => "F2",
        "view.fit" => "F6",
        "set.prev" => "Ctrl+PageUp",
        "set.next" => "Ctrl+PageDown",
        "set.close" => "Ctrl+W",
        "set.stop" => "Esc",
        _ => "",
    }
}

/// The commands, and whether each can run now; a row command names the row it acts on (`row`).
fn commands(app: &TakeoffApp) -> Vec<Value> {
    let open = app.doc().is_some();
    let (undo, redo) = app.doc().map(|d| (d.set.history.can_undo(), d.set.history.can_redo())).unwrap_or((false, false));
    let picked = app.doc().and_then(|d| d.picked.as_deref().and_then(|id| d.set.row(id)).map(|r| (r, almosttakeoff_review::effective(r, d.set.review()))));
    COMMANDS
        .iter()
        .map(|(id, label)| {
            let enabled = match *id {
                "set.reread" | "plan.read" => open && app.reading().is_none(),
                "set.compare" => open && app.reading().is_none() && app.can_compare(),
                "export.layouts" => true,
                "export.changes" => app.doc().is_some_and(|d| d.set.changes.as_ref().is_some_and(|c| !c.changes.is_empty())),
                "layers.show" => app.doc().is_some_and(|d| d.set.plans_on(d.selected) > 0 || d.layers_state().on),
                "layers.color" | "layers.all" => app.doc().is_some_and(|d| d.layers_state().on),
                "review.next" => app.doc().is_some_and(|d| d.set.to_check() > 0),
                "review.accept" => picked.as_ref().is_some_and(|(_, e)| e.status != almosttakeoff_review::Status::Accepted),
                "review.edit" => picked.as_ref().is_some_and(|(r, _)| crate::view::fix_field(r).is_some()),
                "review.leave_out" => picked.as_ref().is_some_and(|(_, e)| e.status != almosttakeoff_review::Status::Omitted),
                "review.show" => picked.as_ref().is_some_and(|(r, _)| r.page.is_some()),
                "review.reset" => picked.as_ref().is_some_and(|(_, e)| e.item.is_some()),
                "review.ask_ai" => app.can_ask() && !app.ai_busy() && picked.as_ref().is_some_and(|(r, _)| r.bx.is_some() && r.page.is_some()),
                "review.ai_fill" => open && app.can_ask() && !app.ai_busy(),
                "view.home" => true,
                "set.open" => app.has_picker(),
                "send.almostcam" => open && app.can_send(),
                "send.almostcad" => app.can_send() && app.doc().is_some_and(|d| d.set.plans_on(d.selected) > 0),
                "model.almostcad" | "model.almostcam" => app.model().is_some() && app.can_send(),
                "model.csv" => app.model().is_some(),
                "set.close" => open || app.model().is_some(),
                "set.prev" | "set.next" => app.tab_count() > 1,
                "set.stop" => app.reading().is_some(),
                "review.undo" => undo,
                "review.redo" => redo,
                _ => open,
            };
            let mut c = json!({ "id": id, "label": label, "enabled": enabled });
            if !keys_of(id).is_empty() {
                c["keys"] = json!(keys_of(id));
            }
            if id.starts_with("review.") && *id != "review.next" && *id != "review.ai_fill" {
                if let Some((r, _)) = &picked {
                    c["row"] = json!(r.id);
                }
            }
            c
        })
        .collect()
}

/// execute {command, params}: runs one of the window's commands. An export answers as `export` does (the host saves
/// the bytes).
pub fn execute(app: &mut TakeoffApp, command: &str, params: &Value) -> Result<Value, String> {
    // (Help's F1 context: the commands run lately)
    if COMMANDS.iter().any(|(id, _)| *id == command) {
        app.run_noted(command);
    }
    match command {
        "set.open" => app.open_dialog(),
        "set.reread" => {
            if let Some(name) = params["set"].as_str().filter(|s| !s.is_empty()) {
                let i = set_index(app, &json!({ "set": name }))?;
                app.active = Some(i);
                app.shown_model = None;
            }
            app.doc().ok_or("No set is shown.")?;
            if app.reading().is_some() {
                return Err("A set is being read: Read Again when it is done.".into());
            }
            app.read_again();
        }
        "plan.read" => return read_plan(app, params),
        "set.compare" => {
            app.doc().ok_or("No set is shown.")?;
            if !app.can_compare() {
                return Err("Compare With Earlier Set needs a file picked: hand the earlier set over with compare.".into());
            }
            app.compare_dialog();
        }
        "layers.show" | "layers.color" | "layers.all" => {
            let st = app.doc().ok_or("No set is shown.")?.layers_state();
            match command {
                "layers.show" => app.set_layers_on(params["on"].as_bool().unwrap_or(!st.on)),
                "layers.color" => app.set_layers_colour(params["on"].as_bool().unwrap_or(!st.colour)),
                _ => app.set_layer_hidden(None, false),
            }
        }
        "review.next" => {
            app.doc().ok_or("No set is shown.")?;
            if !app.next_check(params["back"].as_bool() == Some(true)) {
                return Err("Nothing left to check: every row was read right or checked.".into());
            }
            return Ok(json!({ "ran": command, "row": app.doc().and_then(|d| d.picked.clone()) }));
        }
        "review.accept" | "review.edit" | "review.leave_out" | "review.show" | "review.reset" => {
            let what = command.trim_start_matches("review.");
            app.row_command(what, params["row"].as_str())?;
            return Ok(json!({ "ran": command, "row": app.doc().and_then(|d| d.picked.clone()) }));
        }
        "review.ask_ai" => {
            app.ask_ai(params["row"].as_str())?;
            return Ok(json!({ "ran": command, "row": app.doc().and_then(|d| d.picked.clone()) }));
        }
        "review.ai_fill" => app.ai_fill()?,
        "send.almostcam" => app.send_almostcam(params["sheet"].as_str() == Some("all")),
        "send.almostcad" => {
            if !app.can_send() {
                return Err("Sending a sheet on needs AlmostCAD: this window is not in the hub.".into());
            }
            if let Some(n) = params["sheet"].as_str() {
                execute(app, "view.sheet", &json!({ "sheet": n }))?;
            }
            let d = app.doc().ok_or("No set is shown.")?;
            if d.set.plans_on(d.selected) == 0 {
                return Err("The sheet shown has no plan view read: there is no takeoff to send.".into());
            }
            app.send_almostcad();
        }
        "model.almostcad" | "model.almostcam" | "model.csv" => {
            let m = app.model().ok_or("No building model is shown.")?;
            let level = m.level_of(&params["level"])?;
            match command {
                "model.csv" => {
                    let (name, text) = m.csv(level);
                    if app.has_saver() {
                        app.save_model_csv(level)?;
                    } else {
                        return Ok(json!({ "ran": command, "name": name, "text": text }));
                    }
                }
                c => {
                    if !app.can_send() {
                        return Err("Sending a level on needs AlmostCAD: this window is not in the hub.".into());
                    }
                    app.send_model_level(c.trim_start_matches("model."), level);
                }
            }
        }
        "view.home" => {
            app.active = None;
            app.shown_model = None;
        }
        "view.fit" => app.doc_mut().ok_or("No set is shown.")?.fit_next = true,
        "view.sheet" => {
            let number = params["sheet"].as_str().ok_or("view.sheet needs sheet: a sheet number.")?;
            let n = app.doc().and_then(|d| d.set.sheets.iter().find(|s| s.number == number)).map(|s| s.n).ok_or_else(|| format!("The set shown has no sheet {number}."))?;
            app.select(n);
        }
        "review.undo" => app.undo(),
        "review.redo" => app.redo(),
        "set.close" => {
            if !app.close_shown() {
                return Err("No set is shown.".into());
            }
        }
        "set.prev" | "set.next" => {
            if !app.step_set(if command == "set.prev" { -1 } else { 1 }) {
                return Err("Open a second drawing set first.".into());
            }
        }
        "set.stop" => {
            if !app.stop_reading() {
                return Err("No set is being read.".into());
            }
        }
        "export.layouts" => app.open_layouts(),
        "export.csv" if params["kind"].is_null() && params["sheet"].is_null() && !app.layouts.kept.is_empty() => {
            // (with layouts of your own, Export CSV asks which one first, as its button does)
            app.doc().ok_or("No set is shown.")?;
            app.export_csv();
        }
        "export.almostcad" | "export.csv" | "export.json" | "export.changes" => {
            let kind = command.trim_start_matches("export.");
            return export(app, &json!({ "kind": kind, "sheet": params["sheet"] }));
        }
        _ => return Err(format!("Unknown command \"{command}\" (commands lists them).")),
    }
    Ok(json!({ "ran": command }))
}

/// compare {name, bytes | base64 | handed}: the earlier set of the job handed over (the host's file picked for Compare
/// With Earlier Set), read and compared with the set shown. -> { said, changes, counts }
fn compare(app: &mut TakeoffApp, params: &Value) -> Result<Value, String> {
    let name = params["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("earlier set.pdf").to_string();
    let bytes = match (&params["handed"], &params["base64"], &params["bytes"]) {
        (Value::Number(n), _, _) => n.as_u64().and_then(take_handed).ok_or("The bytes handed over are gone: hand them over again.")?,
        (_, Value::String(b), _) => from_base64(b)?,
        (_, _, Value::String(b)) => from_base64(b)?,
        (_, _, Value::Array(a)) => a.iter().map(|v| v.as_u64().filter(|n| *n < 256).map(|n| n as u8).ok_or("bytes: numbers 0 to 255")).collect::<Result<_, _>>()?,
        _ => return Err("compare needs name and the earlier set's bytes.".into()),
    };
    if let Some(s) = params["set"].as_str().filter(|s| !s.is_empty()) {
        let i = set_index(app, &json!({ "set": s }))?;
        app.active = Some(i);
        app.shown_model = None;
    }
    let said = app.compare_bytes(&name, &bytes)?;
    let d = app.doc().ok_or("No set is shown.")?;
    let c = d.set.changes.as_ref().ok_or("Nothing was compared.")?;
    Ok(json!({
        "said": said,
        "changes": c.changes.iter().map(|x| json!({ "group": x.group, "kind": x.kind, "sheet": x.sheet, "view": x.view, "what": x.what })).collect::<Vec<_>>(),
        "counts": { "added": c.counts.added, "removed": c.counts.removed, "resized": c.counts.resized, "changed": c.counts.changed, "moved": c.counts.moved },
    }))
}

/// plan.read {sheet?, box?, scale?, title?, plan?, stop?}: Read a Duct Plan. With no box: the sheet (the sheet's
/// number; none: the one Read a Duct Plan starts on) shown and the next drag on it draws the box. With a box (sheet
/// points, [x0, y0, x1, y1]) and its scale (as the list writes it, "1/4\" = 1'-0\"", or points per foot): marked and the
/// set read again. plan (the index of a plan marked on the sheet) with a box changes that plan; with stop: true, it is
/// no longer read as marked.
fn read_plan(app: &mut TakeoffApp, params: &Value) -> Result<Value, String> {
    let d = app.doc().ok_or("No set is shown.")?;
    if app.reading().is_some() {
        return Err("A set is being read: Read a Duct Plan when it is done.".into());
    }
    let n = match params["sheet"].as_str().filter(|s| !s.is_empty()) {
        Some(number) => d.set.sheets.iter().find(|s| s.number == number).map(|s| s.n).ok_or_else(|| format!("The set shown has no sheet {number}."))?,
        None => app.plan_sheet().ok_or("The set shown has no sheets.")?,
    };
    let at = params["plan"].as_u64().map(|i| i as usize);
    if params["stop"].as_bool() == Some(true) {
        let i = at.ok_or("plan.read with stop needs plan: the index of the plan marked on the sheet.")?;
        if i >= d.set.review().plans_on(n).len() {
            return Err(format!("Sheet {} has no plan {i} marked.", params["sheet"].as_str().unwrap_or("")));
        }
        app.unmark_plan(n, i);
        return Ok(json!({ "ran": "plan.read", "stopped": i }));
    }
    let Some(b) = params["box"].as_array().filter(|b| b.len() == 4 && b.iter().all(|x| x.as_f64().is_some_and(f64::is_finite))) else {
        app.read_plan_start(Some(n));
        return Ok(json!({ "ran": "plan.read", "drag": true }));
    };
    let bx = [b[0].as_f64().unwrap(), b[1].as_f64().unwrap(), b[2].as_f64().unwrap(), b[3].as_f64().unwrap()];
    let bx = [bx[0].min(bx[2]), bx[1].min(bx[3]), bx[0].max(bx[2]), bx[1].max(bx[3])];
    app.plan_boxed(n, bx, at);
    let ppf = match &params["scale"] {
        Value::Number(v) => v.as_f64(),
        Value::String(t) => crate::plans::PLAN_SCALES.iter().find(|(w, _)| w.replace(' ', "") == t.replace(' ', "")).map(|(_, v)| *v),
        _ => None,
    };
    if let Some(m) = app.doc_mut().and_then(|d| d.marking.as_mut()) {
        if let Some(v) = ppf {
            m.ppf = crate::plans::nearest_scale(v).1;
        } else if !params["scale"].is_null() {
            return Err(format!("A plan is read at one of these scales: {}.", crate::plans::PLAN_SCALES.iter().map(|(w, _)| *w).collect::<Vec<_>>().join(", ")));
        }
        if let Some(t) = params["title"].as_str() {
            m.title = t.to_string();
        }
    }
    app.mark_plan()?;
    Ok(json!({ "ran": "plan.read", "reading": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_reads_back() {
        let data: Vec<u8> = (0..=255).collect();
        assert_eq!(from_base64(&b64(&data)).unwrap(), data);
        assert_eq!(from_base64("TWFu").unwrap(), b"Man");
        assert_eq!(from_base64("TWE=").unwrap(), b"Ma");
        assert!(from_base64("T").is_err());
        assert!(from_base64("@@@@").is_err());
    }

    #[test]
    fn bytes_handed_over_are_taken_once_and_the_oldest_give_way() {
        let a = hand_over(vec![1, 2, 3]);
        let b = hand_over(vec![4]);
        assert_ne!(a, b);
        assert_eq!(take_handed(b), Some(vec![4]));
        assert_eq!(take_handed(b), None, "taken once");
        let later: Vec<u64> = (0..HANDED_MAX).map(|k| hand_over(vec![k as u8])).collect();
        assert_eq!(take_handed(a), None, "the oldest went when more waited than the window keeps");
        assert!(later.iter().all(|k| take_handed(*k).is_some()));
    }
}
