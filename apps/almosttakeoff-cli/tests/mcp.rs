//! The command line driven as an AI app drives it: the MCP server over stdio fed JSON-RPC lines on a copy of the
//! made-up sample set (initialize, tools/list, tools/call open / state / to_check / row / snapshot / accept / fix /
//! export), refusing to start without its folders and refusing files outside them; and `run` answering one request.
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_almosttakeoff-cli")
}

fn folder(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/pdf/sample-set.pdf");
    std::fs::copy(src, d.join("Sample Set.pdf")).unwrap();
    d
}

/// Feeds the server these messages and returns its answers by id (and how many lines it wrote).
fn mcp(roots: &[(&str, &Path)], msgs: &[Value]) -> (std::collections::HashMap<u64, Value>, usize) {
    let mut cmd = Command::new(bin());
    cmd.arg("mcp");
    for (flag, p) in roots {
        cmd.arg(flag).arg(p);
    }
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        for m in msgs {
            writeln!(stdin, "{m}").unwrap();
        }
        writeln!(stdin, "this is not json").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "the server ended badly: {}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let n = lines.len();
    (lines.into_iter().filter_map(|v| v["id"].as_u64().map(|i| (i, v))).collect(), n)
}

fn call(id: u64, args: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": "almosttakeoff", "arguments": args } })
}

/// A tool answer's JSON (its text content).
fn result(v: &Value) -> Value {
    let c = &v["result"]["content"];
    let text = c.as_array().unwrap().iter().find(|x| x["type"] == "text").unwrap()["text"].as_str().unwrap();
    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.into()))
}

#[test]
fn the_server_refuses_to_start_without_both_roots() {
    let d = folder("no-roots");
    for args in [vec!["mcp"], vec!["mcp", "--automation-read-root", d.to_str().unwrap()], vec!["mcp", "--automation-write-root", d.to_str().unwrap()]] {
        let out = Command::new(bin()).args(&args).stdin(Stdio::null()).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("refuses to start without --automation-read-root and --automation-write-root"));
    }
    let out = Command::new(bin()).args(["mcp", "--automation-read-root", "/no/such/folder", "--automation-write-root", d.to_str().unwrap()]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "a root that is no folder");
}

#[test]
fn an_ai_app_reads_the_sample_set_and_reviews_it_over_mcp() {
    let d = folder("mcp-review");
    let outside = folder("mcp-outside");
    let set = d.join("Sample Set.pdf");
    let msgs = vec![
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        call(3, json!({ "action": "open", "path": set })),
        call(4, json!({ "action": "state", "wait": 20 })),
        call(5, json!({ "action": "to_check" })),
        call(6, json!({ "action": "row", "id": "p0:t:0" })),
        call(7, json!({ "action": "snapshot", "id": "p0:t:0", "max_px": 600 })),
        call(8, json!({ "action": "accept", "ids": ["s2:VAV-1"] })),
        call(9, json!({ "action": "fix", "id": "p0:t:0", "values": { "cfm": "321" } })),
        call(10, json!({ "action": "fix", "id": "p0:t:1", "values": { "cfm": "plenty" } })),
        call(11, json!({ "action": "export", "format": "csv", "path": d.join("Sample Set.csv") })),
        call(12, json!({ "action": "export", "format": "csv", "path": outside.join("x.csv") })),
        call(13, json!({ "action": "open", "path": outside.join("Sample Set.pdf") })),
        call(14, json!({ "action": "accept", "idss": ["s0:A"] })),
        json!({ "jsonrpc": "2.0", "id": 15, "method": "tools/call", "params": { "name": "takeoff", "arguments": {} } }),
        json!({ "jsonrpc": "2.0", "id": 16, "method": "no/such/method" }),
        json!({ "jsonrpc": "2.0", "id": 17, "method": "ping" }),
    ];
    let (a, lines) = mcp(&[("--automation-read-root", &d), ("--automation-write-root", &d)], &msgs);
    assert_eq!(lines, 18, "an answer a request, none for the notification, a parse error for the bad line");
    assert_eq!(a[&1]["result"]["serverInfo"]["name"], "almosttakeoff");
    assert_eq!(a[&1]["result"]["protocolVersion"], "2025-06-18");
    let tools = a[&2]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "almosttakeoff");
    assert_eq!(tools[0]["inputSchema"]["properties"]["action"]["enum"].as_array().unwrap().len(), 21);
    let mut props: Vec<&str> = tools[0]["inputSchema"]["properties"].as_object().unwrap().keys().map(|k| k.as_str()).collect();
    props.sort();
    let mut args = vec!["action", "path", "set", "replace", "wait", "offset", "limit", "sheet", "page", "list", "plan", "status", "full", "id", "ids", "all_matching", "values", "read", "box", "max_px", "to", "group", "format", "overwrite"];
    args.sort();
    assert_eq!(props, args, "the arguments AlmostCAD's tool takes");
    assert_eq!(result(&a[&3])["state"], "reading");
    let st = result(&a[&4]);
    assert_eq!((st["cleared"].as_bool(), st["name"].as_str(), st["sheets"].as_u64(), st["plan_views"].as_u64()), (Some(true), Some("Sample Set.pdf"), Some(3), Some(1)));
    assert_eq!(result(&a[&5])["total"], 1);
    assert_eq!(result(&a[&6])["editable"][1]["key"], "cfm");
    let snap = &a[&7]["result"]["content"];
    assert_eq!((snap[0]["type"].as_str(), snap[0]["mimeType"].as_str()), (Some("image"), Some("image/png")));
    assert_eq!(result(&a[&7])["id"], "p0:t:0");
    assert_eq!(result(&a[&8])["accepted"], 1);
    assert_eq!(result(&a[&9])["status"], "check");
    assert_eq!(a[&10]["result"]["isError"], true);
    assert!(result(&a[&10]).as_str().unwrap().contains("not a number"));
    assert_eq!(result(&a[&11])["written"], "Sample Set.csv");
    assert!(result(&a[&12]).as_str().unwrap().contains("outside the folders AlmostTakeoff may write"));
    assert!(result(&a[&13]).as_str().unwrap().contains("outside the folders AlmostTakeoff may read"));
    assert!(result(&a[&14]).as_str().unwrap().contains("unknown argument \"idss\" (did you mean \"ids\"?)"));
    assert!(result(&a[&15]).as_str().unwrap().contains("Unknown tool"));
    assert_eq!(a[&16]["error"]["code"], -32601);
    assert_eq!(a[&17]["result"], json!({}));
    assert!(!outside.join("x.csv").exists(), "nothing written outside its folders");
    // the review it left beside the set: AI's accept badged AI, its fix kept to check
    let rev: Value = serde_json::from_str(&std::fs::read_to_string(d.join("Sample Set.pdf.review.json")).unwrap()).unwrap();
    assert_eq!(rev["items"]["s2:VAV-1"]["by"], "ai");
    assert_eq!(rev["items"]["p0:t:0"]["cells"]["cfm"], "321");
    assert_eq!(rev["items"]["p0:t:0"]["ai"]["model"], "AI control");
}

#[test]
fn run_answers_a_request_on_a_set() {
    let d = folder("run");
    let set = d.join("Sample Set.pdf");
    let out = Command::new(bin()).args(["run", set.to_str().unwrap(), r#"[{"action": "to_check"}, {"action": "accept", "ids": ["s2:VAV-2"]}, {"action": "dance"}]"#]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "one request refused");
    let lines: Vec<Value> = String::from_utf8(out.stdout).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["result"]["total"], 1);
    assert_eq!(lines[1]["result"]["accepted"], 1);
    assert_eq!(lines[2]["ok"], false);
    assert!(d.join("Sample Set.pdf.review.json").exists(), "the review kept beside the set");
}
