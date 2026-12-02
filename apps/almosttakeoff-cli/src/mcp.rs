//! The MCP server over stdio: JSON-RPC 2.0, one message a line. initialize, tools/list (the `almosttakeoff` tool),
//! tools/call (its answer as MCP content: a snapshot as an image and its details, every other answer as JSON text; a
//! refusal as text with isError), ping. An argument the tool does not take is refused before anything is done.

use almosttakeoff_review::Automation;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::sync::LazyLock;

/// The tool as AlmostCAD offers it (the same name and arguments).
pub static TOOL: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("tool.json")).unwrap());

const INSTRUCTIONS: &str = "AlmostTakeoff reads HVAC drawing sets (PDF or DXF) into a sheet index, schedules and, on the plan views, air devices, duct runs, VAV boxes and rooms. Use the almosttakeoff tool: open a set by its absolute path (inside the folders this server was given), poll state with wait: 20 until it is read, then to_check, row and snapshot before you accept, fix or reject rows. What you change is marked AI and stays the person's to check.";

/// The tool's arguments in the order its schema lists them (the order AlmostCAD's refusals name them in).
pub const ARGS: [&str; 24] = ["action", "path", "set", "replace", "wait", "offset", "limit", "sheet", "page", "list", "plan", "status", "full", "id", "ids", "all_matching", "values", "read", "box", "max_px", "to", "group", "format", "overwrite"];

/// An argument the tool does not take, in the words AlmostCAD's bridge uses (argcheck.js unknownArgs; None: all known).
pub fn unknown_args(args: &Value) -> Option<String> {
    let bad: Vec<&String> = args.as_object()?.keys().filter(|k| !ARGS.contains(&k.as_str())).collect();
    if bad.is_empty() {
        return None;
    }
    let hints: Vec<String> = bad
        .iter()
        .map(|k| match closest(k, &ARGS) {
            Some(c) => format!("\"{k}\" (did you mean \"{c}\"?)"),
            None => format!("\"{k}\""),
        })
        .collect();
    Some(format!("almosttakeoff: {} {}. Nothing was done. almosttakeoff takes: {}", if bad.len() == 1 { "unknown argument" } else { "unknown arguments" }, hints.join(", "), ARGS.join(", ")))
}

fn distance(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The known key a wrong one most likely meant (a spelling slip, or one inside the other) (argcheck.js closest).
fn closest<'a>(key: &str, known: &[&'a str]) -> Option<&'a str> {
    let k: String = key.to_lowercase().chars().map(|c| if c == '-' || c.is_whitespace() { '_' } else { c }).collect();
    let kc: Vec<char> = k.chars().collect();
    let (mut best, mut best_d) = (None, f64::INFINITY);
    for w in known {
        let lw = w.to_lowercase();
        if lw == k {
            return Some(w);
        }
        let d = distance(&kc, &lw.chars().collect::<Vec<_>>()) as f64;
        let inside = lw.chars().count() >= 3 && (k.contains(&lw) || lw.contains(&k));
        let score = if inside { d.min(1.5) } else { d };
        if score < best_d {
            best_d = score;
            best = Some(*w);
        }
    }
    let limit = 1.5f64.max(3f64.min((kc.len() / 4) as f64));
    if best_d <= limit { best } else { None }
}

/// A tool answer as MCP content.
pub fn content(r: Result<Value, String>) -> Value {
    match r {
        Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
        Ok(mut v) => {
            if let Some(img) = v.get("image").and_then(|i| i.as_str()).map(String::from) {
                let mime = v["mime"].as_str().unwrap_or("image/png").to_string();
                let o = v.as_object_mut().unwrap();
                o.remove("image");
                o.remove("mime");
                return json!({ "content": [{ "type": "image", "data": img, "mimeType": mime }, { "type": "text", "text": v.to_string() }] });
            }
            json!({ "content": [{ "type": "text", "text": almosttakeoff_review::automation::pretty(&v) }] })
        }
    }
}

/// The answer to one message (None for a notification).
pub fn answer(auto: &mut Automation, msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg["method"].as_str().unwrap_or("");
    let reply = |result: Value| json!({ "jsonrpc": "2.0", "id": id, "result": result });
    let error = |code: i64, message: String| json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } });
    let is_note = id.is_none() || method.starts_with("notifications/");
    let out = match method {
        "initialize" => reply(json!({
            "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "almosttakeoff", "version": env!("CARGO_PKG_VERSION") },
            "instructions": INSTRUCTIONS,
        })),
        "ping" => reply(json!({})),
        "tools/list" => reply(json!({ "tools": [TOOL.clone()] })),
        "tools/call" => {
            let name = msg["params"]["name"].as_str().unwrap_or("");
            let args = msg["params"].get("arguments").cloned().unwrap_or_else(|| json!({}));
            if name != "almosttakeoff" {
                reply(json!({ "content": [{ "type": "text", "text": format!("Unknown tool \"{name}\"") }], "isError": true }))
            } else if let Some(u) = unknown_args(&args) {
                reply(json!({ "content": [{ "type": "text", "text": u }], "isError": true }))
            } else {
                reply(content(auto.call(&args)))
            }
        }
        _ if is_note => return None,
        m => error(-32601, format!("Method not found: {m}")),
    };
    if is_note { None } else { Some(out) }
}

/// Serves MCP on the lines of `input`, answering on `output`, until the input ends. -> the exit code.
pub fn serve(mut auto: Automation, input: impl BufRead, mut output: impl Write) -> i32 {
    for line in input.lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let out = match serde_json::from_str::<Value>(&line) {
            Ok(msg) if msg.is_object() => answer(&mut auto, &msg),
            Ok(Value::Array(batch)) => {
                let all: Vec<Value> = batch.iter().filter_map(|m| answer(&mut auto, m)).collect();
                (!all.is_empty()).then(|| Value::Array(all))
            }
            _ => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error: one JSON-RPC message a line" } })),
        };
        if let Some(o) = out {
            if writeln!(output, "{o}").and_then(|_| output.flush()).is_err() {
                break;
            }
        }
    }
    0
}
