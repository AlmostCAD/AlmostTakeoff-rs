//! The `almosttakeoff` tool's tested call scripts (the almostcad-ai-almosttakeoff skill's 01 to 06) played on the new
//! engine against a copy of the made-up sample set: open and poll, look, accept / fix / reject / reset with the read
//! counter, send and export (never over a file), read again and close; and what it refuses: relative paths, files
//! that are no drawing set, files outside its folders.
use almosttakeoff_review::{Automation, Roots};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn folder(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/pdf/sample-set.pdf");
    std::fs::copy(src, d.join("Sample Set.pdf")).unwrap();
    std::fs::write(d.join("notes.txt"), "not a set").unwrap();
    d
}
fn ok(a: &mut Automation, p: Value) -> Value {
    a.call(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}
fn refused(a: &mut Automation, p: Value) -> String {
    match a.call(&p) {
        Ok(v) => panic!("{p} should be refused, answered {v}"),
        Err(e) => e,
    }
}
fn open(a: &mut Automation, d: &Path) -> Value {
    let s1 = ok(a, json!({ "action": "open", "path": d.join("Sample Set.pdf").to_string_lossy(), "replace": true }));
    assert_eq!(s1["state"], "reading");
    for _ in 0..12 {
        let s = ok(a, json!({ "action": "state", "wait": 20 }));
        if s["cleared"] == true {
            return s;
        }
    }
    panic!("the set was not read");
}
fn roots(d: &Path) -> Option<Roots> {
    Some(Roots::new(&[d.to_path_buf()], &[d.to_path_buf()]).unwrap())
}

#[test]
fn script_01_open_and_read_then_look_at_what_was_read() {
    let d = folder("s01");
    let mut a = Automation::new(roots(&d));
    let s2 = open(&mut a, &d);
    assert_eq!((s2["name"].as_str(), s2["sheets"].as_u64(), s2["plan_views"].as_u64()), (Some("Sample Set.pdf"), Some(3), Some(1)));
    let s3 = ok(&mut a, json!({ "action": "sheets" }));
    assert_eq!(s3["sheets"].as_array().unwrap().iter().map(|s| s["number"].as_str().unwrap()).collect::<Vec<_>>(), vec!["M-001", "M-101", "M-601"]);
    let s4 = ok(&mut a, json!({ "action": "lists" }));
    let l = &s4["lists"];
    assert_eq!((l[0]["id"].as_str(), l[2]["label"].as_str(), l[3]["id"].as_str(), l[3]["rows"].as_u64(), l[4]["id"].as_str(), l[4]["check"].as_u64()), (Some("s0"), Some("VAV boxes"), Some("devices"), Some(5), Some("runs"), Some(1)));
    let s5 = ok(&mut a, json!({ "action": "plans" }));
    assert_eq!((s5["plans"][0]["sheet"].as_str(), s5["plans"][0]["scale"].as_str(), s5["plans"][0]["group"].as_u64(), s5["groups"][0]["runs"].as_u64()), (Some("M-101"), Some("1/8\" = 1'-0\""), Some(0), Some(8)));
    let s6 = ok(&mut a, json!({ "action": "flags" }));
    assert_eq!((s6["sheets"].as_u64(), s6["flags_total"].as_u64()), (Some(3), Some(1)));
}

#[test]
fn script_02_look_at_a_row_before_deciding() {
    let d = folder("s02");
    let mut a = Automation::new(roots(&d));
    open(&mut a, &d);
    assert_eq!(ok(&mut a, json!({ "action": "to_check" }))["total"], 1);
    let s4 = ok(&mut a, json!({ "action": "rows", "list": "devices", "limit": 2 }));
    assert_eq!((s4["total"].as_u64(), s4["next_offset"].as_u64()), (Some(5), Some(2)));
    let s5 = ok(&mut a, json!({ "action": "row", "id": "p0:t:0" }));
    assert_eq!(s5["editable"].as_array().unwrap().iter().map(|e| e["key"].as_str().unwrap()).collect::<Vec<_>>(), vec!["type", "cfm", "room", "vav"]);
    let s6 = ok(&mut a, json!({ "action": "snapshot", "sheet": "M-101", "max_px": 800 }));
    assert_eq!(s6["page"], 2);
    assert_eq!(s6["mime"], "image/png");
    assert!(s6["image"].as_str().unwrap().starts_with("iVBORw0KGgo"), "a PNG");
    let s7 = ok(&mut a, json!({ "action": "snapshot", "id": "p0:t:0", "max_px": 800 }));
    assert_eq!((s7["page"].as_u64(), s7["sheet"].as_str(), s7["id"].as_str()), (Some(2), Some("M-101"), Some("p0:t:0")));
}

#[test]
fn script_03_accept_fix_leave_out_and_take_back() {
    let d = folder("s03");
    let mut a = Automation::new(roots(&d));
    let s2 = open(&mut a, &d);
    assert_eq!(ok(&mut a, json!({ "action": "accept", "ids": ["s2:VAV-1", "s2:VAV-2"] }))["accepted"], 2);
    let s4 = ok(&mut a, json!({ "action": "fix", "id": "p0:t:0", "values": { "cfm": "321" } }));
    assert_eq!((s4["status"].as_str(), s4["changed"][0].as_str()), (Some("check"), Some("cfm")));
    let s5 = ok(&mut a, json!({ "action": "accept", "ids": ["p0:t:0"] }));
    assert_eq!(s5["accepted"], 0);
    assert!(s5["skipped"][0]["why"].as_str().unwrap().contains("values are from AI"));
    assert!(refused(&mut a, json!({ "action": "fix", "id": "p0:t:1", "values": { "cfm": "plenty" } })).contains("not a number"));
    assert_eq!(ok(&mut a, json!({ "action": "reject", "ids": ["s0:A"] }))["left_out"], 1);
    assert_eq!(ok(&mut a, json!({ "action": "reset", "ids": ["s0:A", "p0:t:0"] }))["reset"], 2);
    assert!(refused(&mut a, json!({ "action": "accept", "ids": ["p0:r:0"] })).contains("pass read"));
    assert_eq!(ok(&mut a, json!({ "action": "accept", "ids": ["p0:r:0"], "read": s2["read"] }))["accepted"], 1);
    assert!(refused(&mut a, json!({ "action": "accept", "ids": ["p0:r:1"], "read": 999 })).contains("read again since"));
    // the review is saved beside the set as it goes: AI's accepts badged AI
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(d.join("Sample Set.pdf.review.json")).unwrap()).unwrap();
    assert_eq!(saved["items"]["s2:VAV-1"]["by"], "ai");
    assert!(saved["items"].get("s0:A").is_none(), "taken back");
    // the person's own work is never overwritten
    let mut person = saved.clone();
    person["items"]["s2:VAV-1"] = json!({ "s": "edited", "cells": { "cooling_cfm_max": "900" }, "t": "x" });
    std::fs::write(d.join("Sample Set.pdf.review.json"), person.to_string()).unwrap();
    let mut b = Automation::new(roots(&d));
    open(&mut b, &d);
    let r = ok(&mut b, json!({ "action": "reject", "ids": ["s2:VAV-1"] }));
    assert_eq!(r["left_out"], 0);
    assert!(r["skipped"][0]["why"].as_str().unwrap().contains("the person already"));
    assert!(refused(&mut b, json!({ "action": "fix", "id": "s2:VAV-1", "values": { "cooling_cfm_max": "1" } })).contains("does not overwrite"));
}

#[test]
fn script_04_send_a_sheet_export_and_save() {
    let d = folder("s04");
    let mut a = Automation::new(roots(&d));
    open(&mut a, &d);
    let s3 = ok(&mut a, json!({ "action": "send", "to": "takeoff", "sheet": "M-101" }));
    assert_eq!((s3["sent"].as_str(), s3["file"].as_str(), s3["still_to_check"].as_u64()), (Some("takeoff"), Some("Sample Set M-101 HVAC - FLOOR PLAN.takeoff.json"), Some(1)));
    let t: Value = serde_json::from_str(&std::fs::read_to_string(d.join("Sample Set M-101 HVAC - FLOOR PLAN.takeoff.json")).unwrap()).unwrap();
    assert_eq!(t["sheet"]["name"], "M-101");
    assert!(t["runouts"].is_array(), "the air devices joined to the ducts as AlmostCAD TAKEOFF builds them");
    let csv = d.join("Sample Set.csv");
    let s5 = ok(&mut a, json!({ "action": "export", "format": "csv", "path": csv.to_string_lossy() }));
    assert_eq!((s5["written"].as_str(), s5["still_to_check"].as_u64()), (Some("Sample Set.csv"), Some(1)));
    assert!(std::fs::read_to_string(&csv).unwrap().starts_with("\u{feff}AlmostTakeoff 1.22,Sample Set.pdf\r\n"));
    assert!(refused(&mut a, json!({ "action": "export", "format": "csv", "path": csv.to_string_lossy() })).contains("already exists: pass overwrite: true"));
    assert_eq!(ok(&mut a, json!({ "action": "export", "format": "csv", "path": csv.to_string_lossy(), "overwrite": true }))["written"], "Sample Set.csv");
    assert_eq!(ok(&mut a, json!({ "action": "export", "format": "takeoff_json", "sheet": "M-101", "path": d.join("M-101.takeoff.json").to_string_lossy() }))["written"], "M-101.takeoff.json");
    assert_eq!(ok(&mut a, json!({ "action": "save" }))["saved"], true);
    assert!(refused(&mut a, json!({ "action": "send", "to": "almostcam", "sheet": "M-101" })).contains("not in this AlmostTakeoff yet"));
}

#[test]
fn script_05_what_it_refuses() {
    let d = folder("s05");
    let other = folder("s05-outside");
    let mut a = Automation::new(roots(&d));
    assert!(refused(&mut a, json!({ "action": "open", "path": "Sample Set.pdf" })).contains("must be absolute"));
    assert!(refused(&mut a, json!({ "action": "open", "path": d.join("notes.txt").to_string_lossy() })).contains("is not a drawing set"));
    assert!(refused(&mut a, json!({ "action": "open", "path": d.join("Gone.pdf").to_string_lossy() })).contains("There is no file"));
    assert!(refused(&mut a, json!({ "action": "open", "path": other.join("Sample Set.pdf").to_string_lossy() })).contains("outside the folders AlmostTakeoff may read"));
    open(&mut a, &d);
    assert!(refused(&mut a, json!({ "action": "export", "format": "csv", "path": other.join("x.csv").to_string_lossy() })).contains("outside the folders AlmostTakeoff may write"));
    assert!(refused(&mut a, json!({ "action": "accept" })).contains("needs ids"));
    assert!(refused(&mut a, json!({ "action": "dance" })).contains("Unknown action"));
}

#[test]
fn script_06_read_again_stop_and_close() {
    let d = folder("s06");
    let mut a = Automation::new(roots(&d));
    let s2 = open(&mut a, &d);
    assert_eq!(ok(&mut a, json!({ "action": "accept", "ids": ["s2:VAV-1"] }))["accepted"], 1);
    assert_eq!(ok(&mut a, json!({ "action": "read" }))["state"], "reading");
    let mut s5 = Value::Null;
    for _ in 0..12 {
        s5 = ok(&mut a, json!({ "action": "state", "wait": 20 }));
        if s5["cleared"] == true {
            break;
        }
    }
    assert_eq!(s5["by_ai"], 1, "the accepted row is still there");
    assert_eq!(s5["read"].as_u64(), s2["read"].as_u64().map(|r| r + 1), "the counter went up");
    assert_eq!(ok(&mut a, json!({ "action": "stop" }))["stopped"], false);
    assert_eq!(ok(&mut a, json!({ "action": "close" }))["closed"], true);
    assert_eq!(ok(&mut a, json!({ "action": "state" }))["open"], false);
    // its review stays on disk and comes back with the set
    let mut b = Automation::new(roots(&d));
    assert_eq!(open(&mut b, &d)["by_ai"], 1);
}
