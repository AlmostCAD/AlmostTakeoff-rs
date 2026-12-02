//! The takeoff as tables and as CSV (exports.js takeoffTables, takeoffCsv): the sheet index, the schedules, and per
//! plan view its air devices, totals by type, duct runs, duct by size, fittings as drawn, VAV boxes and rooms.

use almosttakeoff_model::JsHypot;
use crate::{js_text, num, pts_of, r1, s_of, truthy};
use almosttakeoff_pipeline::{SetResult, ENGINE_VERSION};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// The order the standard CSV writes a plan's sections in.
pub const PLAN_SECTIONS: [&str; 7] = ["devices", "totals", "runs", "bySize", "fittings", "vavs", "rooms"];

/// A CSV cell: a text a spreadsheet would run as a formula is written with an apostrophe first; quoted when it holds a
/// comma, a quote or a return.
pub fn csv_cell(c: &Value) -> String {
    let mut t = match c {
        Value::Null => String::new(),
        v => js_text(v),
    };
    if let Value::String(s) = c {
        let first = s.chars().next();
        let formula = matches!(first, Some('=' | '+' | '@' | '\t' | '\r'));
        // (a dash before a word: not a number, not dashes only)
        let dash = first == Some('-') && {
            let rest: Vec<char> = s.chars().skip(1).collect();
            !(rest.first().is_some_and(|c| c.is_ascii_digit() || *c == '.') || rest.iter().all(|c| *c == '-'))
        };
        if formula || dash {
            t = format!("'{t}");
        }
    }
    if t.contains(['"', ',', '\n', '\r']) {
        format!("\"{}\"", t.replace('"', "\"\""))
    } else {
        t
    }
}
pub fn csv_row(cells: &[Value]) -> String {
    cells.iter().map(csv_cell).collect::<Vec<_>>().join(",")
}

fn sec(title: &str, lead: Option<&str>, columns: &[(&str, &str)], rows: Vec<Value>) -> Value {
    json!({ "title": title, "lead": lead, "columns": columns.iter().map(|(k, l)| json!({ "key": k, "label": l })).collect::<Vec<_>>(), "rows": rows })
}

/// Entries sorted as JS's Object.entries(o).sort() sorts them (by "key,value" as text).
fn js_sorted(mut e: Vec<(String, Value)>) -> Vec<(String, Value)> {
    let key = |k: &str, v: &Value| format!("{k},{}", js_text(v)).encode_utf16().collect::<Vec<u16>>();
    e.sort_by(|a, b| key(&a.0, &a.1).cmp(&key(&b.0, &b.1)));
    e
}

fn bump(v: &mut Vec<(String, Value)>, k: String, by: f64) {
    match v.iter_mut().find(|e| e.0 == k) {
        Some(e) => e.1 = json!(e.1.as_f64().unwrap_or(0.0) + by),
        None => v.push((k, json!(by))),
    }
}

fn size_word(s: &Value, fo: &str) -> String {
    let a = s.as_array().cloned().unwrap_or_default();
    let t = |i: usize| a.get(i).map(js_text).unwrap_or_else(|| "undefined".into());
    if a.len() == 1 {
        format!("{}Ø", t(0))
    } else if a.get(2).and_then(|v| v.as_str()) == Some("o") {
        format!("{}×{}{fo}", t(0), t(1))
    } else {
        format!("{}×{}", t(0), t(1))
    }
}

/// The takeoff as tables: { program, file, sheets, schedules, plans: [{ title, sheet, view, sections }], notes }.
pub fn takeoff_tables(result: &SetResult, file: &str, designs: &[Option<Value>]) -> Value {
    let sheets = json!({
        "columns": ([["page", "Page"], ["sheet", "Sheet"], ["title", "Title"], ["kind", "Kind"], ["text", "Text"]].iter().map(|[k, l]| json!({ "key": k, "label": l })).collect::<Vec<_>>()),
        "rows": result.sheets.iter().map(|s| json!({ "page": s.n, "sheet": s.sheet.number, "title": s.sheet.title, "kind": s.sheet.kind, "text": if s.fonts.iter().any(|f| f.mode == "glyph") { "decoded from glyphs" } else { "text layer" } })).collect::<Vec<_>>(),
    });
    let schedules: Vec<Value> = result
        .schedules
        .iter()
        .map(|s| json!({ "title": s.title, "sheet": s.sheet, "columns": s.columns.iter().map(|c| json!({ "key": c.key, "label": if c.header.is_empty() { &c.key } else { &c.header } })).collect::<Vec<_>>(), "rows": s.rows.iter().map(|r| Value::Object(r.cells.iter().map(|(k, v)| (k.clone(), json!(v))).collect())).collect::<Vec<_>>() }))
        .collect();
    let mut plans: Vec<Value> = vec![];
    for (pi, plan) in result.plans.iter().enumerate() {
        let Some(d) = designs.get(pi).and_then(|d| d.as_ref()) else { continue };
        let terms = d["terminals"].as_array().cloned().unwrap_or_default();
        let or_blank = |v: &Value| if v.is_null() { json!("") } else { v.clone() };
        let or_empty = |v: &Value| if truthy(v) { v.clone() } else { json!("") };
        let devices = sec("AIR DEVICES", Some("tag"), &[("type", "Type"), ("sys", "Service"), ("cfm", "CFM"), ("room", "Room"), ("vav", "VAV"), ("status", "Status"), ("note", "Note")], terms.iter().map(|t| json!({ "tag": t["tag"], "type": t["type"], "sys": t["sys"], "cfm": or_blank(&t["cfm"]), "room": or_empty(&t["room"]), "vav": or_empty(&t["vav"]), "status": t["confidence"], "note": t["flags"].as_array().map(|f| f.iter().map(js_text).collect::<Vec<_>>().join("; ")).unwrap_or_default() })).collect());
        let mut by_type: Vec<(String, Value)> = vec![];
        for t in &terms {
            let ty = if truthy(&t["type"]) { js_text(&t["type"]) } else { "?".into() };
            let cfm = if t["cfm"].is_null() { "?".into() } else { js_text(&t["cfm"]) };
            bump(&mut by_type, format!("{ty}|{cfm}"), 1.0);
        }
        let totals = sec("Totals", None, &[("type", "Type"), ("cfm", "CFM"), ("count", "Count")], js_sorted(by_type).into_iter().map(|(k, n)| { let (ty, cfm) = k.split_once('|').unwrap(); json!({ "type": ty, "cfm": cfm, "count": num(n.as_f64().unwrap()) }) }).collect());
        let mut by_size: Vec<(String, Value)> = vec![];
        let runs_v = d["runs"].as_array().cloned().unwrap_or_default();
        let runs = sec("DUCT RUNS", Some("id"), &[("sys", "System"), ("size", "Size"), ("length", "Length (ft)"), ("from", "From"), ("to", "To"), ("status", "Status")], runs_v.iter().map(|r| {
            let pts = pts_of(&r["pts"]);
            let sizes = r["sizes"].as_array().cloned().unwrap_or_default();
            let mut len = 0.0;
            for k in 0..pts.len().saturating_sub(1) {
                let l = (pts[k + 1][0] - pts[k][0]).jhypot(pts[k + 1][1] - pts[k][1]);
                len += l;
                let s = &sizes[k.min(sizes.len().saturating_sub(1))];
                bump(&mut by_size, format!("{} {}", js_text(&r["sys"]), size_word(s, " FO")), l);
            }
            let mut seen: Vec<String> = vec![];
            for s in &sizes {
                let w = size_word(s, " FO");
                if !seen.contains(&w) {
                    seen.push(w);
                }
            }
            let (st, en) = (&r["start"], &r["end"]);
            let from = format!("{}{}", s_of(&st["k"]), if truthy(&st["on"]) { format!(" {}", js_text(&st["on"])) } else if truthy(&st["tag"]) { format!(" {}", js_text(&st["tag"])) } else { String::new() });
            let to = format!("{}{}", s_of(&en["k"]), if truthy(&en["tag"]) { format!(" {}", js_text(&en["tag"])) } else if truthy(&en["grille"]) { format!(" {}", js_text(&en["grille"])) } else { String::new() });
            json!({ "id": r["id"], "sys": r["sys"], "size": seen.join(" > "), "length": num(r1(len)), "from": from, "to": to, "status": r["confidence"] })
        }).collect());
        let sizes = sec("Duct by size", None, &[("size", "Size"), ("length", "Length (ft)")], js_sorted(by_size).into_iter().map(|(k, v)| json!({ "size": k, "length": num(r1(v.as_f64().unwrap())) })).collect());
        let kept: HashSet<u64> = runs_v.iter().filter_map(|r| r["src"].as_u64()).collect();
        let mut fit: Vec<(String, Value)> = vec![];
        for (i, r) in plan.runs.iter().enumerate() {
            if !kept.contains(&(i as u64)) {
                continue;
            }
            for f in &r.fittings {
                let k = if f.kind == "elbow" { format!("Elbow {}°", js_num_i(crate::round(f.angle.filter(|a| *a != 0.0).unwrap_or(90.0) / 15.0) * 15.0)) } else { "Transition".into() };
                bump(&mut fit, k, 1.0);
            }
        }
        let taps = runs_v.iter().filter(|r| s_of(&r["start"]["k"]) == "tap" || s_of(&r["end"]["k"]) == "tap").count();
        let caps: usize = runs_v.iter().map(|r| (s_of(&r["start"]["k"]) == "cap") as usize + (s_of(&r["end"]["k"]) == "cap") as usize).sum();
        let mut frows: Vec<Value> = js_sorted(fit).into_iter().map(|(k, n)| json!({ "kind": k, "count": num(n.as_f64().unwrap()) })).collect();
        frows.push(json!({ "kind": "Tap / tee", "count": taps }));
        frows.push(json!({ "kind": "End cap", "count": caps }));
        let fittings = sec("Fittings (as drawn)", None, &[("kind", "Kind"), ("count", "Count")], frows);
        let vavs = sec("VAV BOXES", None, &[("tag", "Tag"), ("cfm", "Max CFM"), ("inlet", "Inlet")], d["vavs"].as_array().into_iter().flatten().map(|v| json!({ "tag": v["tag"], "cfm": or_blank(&v["cfm"]), "inlet": or_blank(&v["inlet"]) })).collect());
        let rooms = sec("ROOMS", None, &[("number", "Number"), ("name", "Name")], d["rooms"].as_array().into_iter().flatten().map(|r| json!({ "number": r[0], "name": r[1] })).collect());
        let mut sections = Map::new();
        for (k, v) in [("devices", devices), ("totals", totals), ("runs", runs), ("bySize", sizes), ("fittings", fittings), ("vavs", vavs), ("rooms", rooms)] {
            sections.insert(k.into(), v);
        }
        plans.push(json!({ "title": format!("{} {} ({})", plan.sheet, plan.view, plan.scale), "sheet": plan.sheet, "view": plan.view, "sections": sections }));
    }
    json!({ "program": format!("AlmostTakeoff {ENGINE_VERSION}"), "file": file, "sheets": sheets, "schedules": schedules, "plans": plans, "notes": result.flags })
}

fn js_num_i(v: f64) -> String {
    crate::js_num(v)
}

/// The takeoff list as CSV (the standard layout), CRLF line ends.
pub fn takeoff_csv(result: &SetResult, file: &str, designs: &[Option<Value>]) -> String {
    let t = takeoff_tables(result, file, designs);
    let cols = |s: &Value| s["columns"].as_array().cloned().unwrap_or_default();
    let mut l: Vec<String> = vec![csv_row(&[t["program"].clone(), t["file"].clone()]), String::new(), csv_row(&[json!("SHEETS")])];
    l.push(csv_row(&cols(&t["sheets"]).iter().map(|c| c["label"].clone()).collect::<Vec<_>>()));
    for r in t["sheets"]["rows"].as_array().into_iter().flatten() {
        l.push(csv_row(&cols(&t["sheets"]).iter().map(|c| r[s_of(&c["key"])].clone()).collect::<Vec<_>>()));
    }
    for s in t["schedules"].as_array().into_iter().flatten() {
        l.push(String::new());
        l.push(csv_row(&[json!(format!("{} ({})", js_text(&s["title"]), js_text(&s["sheet"])))]));
        l.push(csv_row(&cols(s).iter().map(|c| c["label"].clone()).collect::<Vec<_>>()));
        for r in s["rows"].as_array().into_iter().flatten() {
            l.push(csv_row(&cols(s).iter().map(|c| r.get(s_of(&c["key"])).filter(|v| !v.is_null()).cloned().unwrap_or(json!(""))).collect::<Vec<_>>()));
        }
    }
    for p in t["plans"].as_array().into_iter().flatten() {
        l.push(String::new());
        l.push(csv_row(&[p["title"].clone()]));
        for k in PLAN_SECTIONS {
            let s = &p["sections"][k];
            let mut head = vec![s["title"].clone()];
            head.extend(cols(s).iter().map(|c| c["label"].clone()));
            l.push(csv_row(&head));
            for r in s["rows"].as_array().into_iter().flatten() {
                let mut row = vec![s["lead"].as_str().map(|ld| r[ld].clone()).unwrap_or(json!(""))];
                row.extend(cols(s).iter().map(|c| r[s_of(&c["key"])].clone()));
                l.push(csv_row(&row));
            }
        }
    }
    if let Some(notes) = t["notes"].as_array().filter(|n| !n.is_empty()) {
        l.push(String::new());
        l.push(csv_row(&[json!("NOTES")]));
        for f in notes {
            l.push(csv_row(std::slice::from_ref(f)));
        }
    }
    l.join("\r\n") + "\r\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_a_spreadsheet_would_run_are_written_as_text() {
        assert_eq!(csv_cell(&json!("=SUM(A1)")), "'=SUM(A1)");
        assert_eq!(csv_cell(&json!("-ROOF")), "'-ROOF");
        assert_eq!(csv_cell(&json!("-3")), "-3");
        assert_eq!(csv_cell(&json!("---")), "---");
        assert_eq!(csv_cell(&json!("6\" DIA")), "\"6\"\" DIA\"");
        assert_eq!(csv_cell(&json!(1.5)), "1.5");
        assert_eq!(csv_cell(&Value::Null), "");
    }
}
