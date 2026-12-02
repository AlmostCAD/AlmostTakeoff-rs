//! The whole set as the takeoff engine's job.json v0 (exports.js engineJob): its sheets, the equipment its schedules
//! list, and from each plan view's design its rooms, air devices and duct runs (one entry per size along a run).

use almosttakeoff_model::JsHypot;
use crate::{js_text, num, pt_of, r1, r2, s_of, truthy};
use almosttakeoff_pipeline::{SetResult, ENGINE_VERSION};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Shortest duct run piece handed over (in): shorter is fitting slop and is left out (standards.json).
const SHORTEST_RUN_IN: f64 = 6.0;

/// Today's date (UTC) as yyyy-mm-dd.
fn today() -> String {
    let secs = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let z = secs.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

fn or_null(v: &Value) -> Value {
    if v.is_null() { Value::Null } else { v.clone() }
}

/// The set as job.json v0. designs: each plan view's design takeoff (by plan index; None: left out of the takeoff).
pub fn engine_job(result: &SetResult, file: &str, name: &str, designs: &[Option<Value>]) -> Value {
    let sheets: Vec<Value> = result
        .sheets
        .iter()
        .map(|s| {
            let id = if s.sheet.number.is_empty() { format!("p{}", s.n) } else { s.sheet.number.clone() };
            let scale = s.sheet.views.iter().find(|v| !v.scale.is_empty()).map(|v| v.scale.clone()).unwrap_or_default();
            json!({ "id": id, "page": s.n, "kind": s.sheet.kind, "title": s.sheet.title, "scale": scale, "text_gate_score": s.sheet.text_score.map(|v| num(r2(v))).unwrap_or(Value::Null), "lanes_used": ["A", "C"] })
        })
        .collect();
    let ts = &result.takeoff_schedules;
    let rows = |k: &str| ts[k].as_array().cloned().unwrap_or_default();
    let mut equipment: Vec<Value> = vec![];
    for v in rows("vav") {
        let mut o = json!({ "tag": v["tag"], "type": "VAV", "serves": if truthy(&v["space_served"]) { v["space_served"].clone() } else { json!("") }, "supply_cfm": or_null(&v["cooling_cfm_max"]), "min_cfm": or_null(&v["cooling_cfm_min"]), "inlet_in": or_null(&v["inlet_dia_in"]), "source_sheet": v["source_sheet"], "lane": "A", "confidence": v["confidence"] });
        if truthy(&v["hot_inlet_dia_in"]) {
            o["dual"] = json!(true);
            o["inlet_hot_in"] = v["hot_inlet_dia_in"].clone();
        }
        equipment.push(o);
    }
    let first_word = |t: &Value, or: &str| {
        let s = js_text(t);
        let w = s.split('-').next().unwrap_or("").to_string();
        if w.is_empty() { or.to_string() } else { w }
    };
    for r in rows("rtu") {
        let ty = match s_of(&r["kind"]) {
            "fcu" => "FCU",
            "uv" => "UV",
            _ => "RTU",
        };
        let serves = [&r["area_served"], &r["space_served"]].into_iter().find(|v| truthy(v)).cloned().unwrap_or(json!(""));
        equipment.push(json!({ "tag": r["tag"], "type": ty, "serves": serves, "supply_cfm": or_null(&r["max_supply_cfm"]), "oa_cfm": or_null(&r["min_oa_cfm"]), "source_sheet": r["source_sheet"], "lane": "A", "confidence": r["confidence"] }));
    }
    for (k, or) in [("fans", "FAN"), ("heaters", "UH")] {
        for f in rows(k) {
            equipment.push(json!({ "tag": f["tag"], "type": first_word(&f["tag"], or), "serves": if truthy(&f["space_served"]) { f["space_served"].clone() } else { json!("") }, "supply_cfm": or_null(&f["cfm"]), "source_sheet": f["source_sheet"], "lane": "A", "confidence": f["confidence"] }));
        }
    }
    let (mut rooms, mut terminals, mut duct_runs) = (vec![], vec![], vec![]);
    for (pi, plan) in result.plans.iter().enumerate() {
        let Some(d) = designs.get(pi).and_then(|d| d.as_ref()) else { continue };
        let room_box: HashMap<String, [f64; 4]> = plan.rooms.iter().map(|rm| (format!("{}|{}", rm.number, rm.name), rm.tag_box)).collect();
        for rm in d["rooms"].as_array().into_iter().flatten() {
            let (number, nm) = (js_text(&rm[0]), js_text(&rm[1]));
            let bbox: Vec<Value> = room_box.get(&format!("{number}|{nm}")).map(|b| b.iter().map(|v| num(r1(*v))).collect()).unwrap_or_default();
            rooms.push(json!({ "number": rm[0], "name": rm[1], "source_sheet": plan.sheet, "lane": "A", "confidence": "confirmed", "bbox": bbox }));
        }
        for t in d["terminals"].as_array().into_iter().flatten() {
            let sys = s_of(&t["sys"]);
            let ty = result.air_type(s_of(&t["type"])).map(|a| a.ty.clone()).filter(|x| !x.is_empty()).unwrap_or_else(|| if sys == "SA" { "DIFFUSER".into() } else { "GRILLE".into() });
            terminals.push(json!({ "tag": format!("{}:{}", plan.sheet, s_of(&t["tag"])), "type": ty, "symbol": t["type"], "service": match sys { "SA" => "SUPPLY", "EA" => "EXHAUST", _ => "RETURN" }, "cfm": t["cfm"], "room": if truthy(&t["room"]) { t["room"].clone() } else { json!("") }, "neck": or_null(&t["neck"]), "source_sheet": plan.sheet, "lane": "C", "confidence": t["confidence"], "bbox": t["bbox"] }));
        }
        for r in d["runs"].as_array().into_iter().flatten() {
            let sizes = r["sizes"].as_array().cloned().unwrap_or_default();
            let pts: Vec<Value> = r["pts"].as_array().cloned().unwrap_or_default();
            let mut k0 = 0;
            for k in 1..=sizes.len() {
                if k < sizes.len() && sizes[k] == sizes[k0] {
                    continue;
                }
                let s = &sizes[k0];
                let sa = s.as_array().cloned().unwrap_or_default();
                let sh = if sa.len() == 1 { "round" } else if sa.get(2).and_then(|v| v.as_str()) == Some("o") { "oval" } else { "rect" };
                let piece: Vec<Value> = pts[k0.min(pts.len())..(k + 1).min(pts.len())].to_vec();
                let pp: Vec<[f64; 2]> = piece.iter().filter_map(pt_of).collect();
                let len_in: f64 = pp.windows(2).map(|w| (w[1][0] - w[0][0]).jhypot(w[1][1] - w[0][1])).sum::<f64>() * 12.0;
                if len_in < SHORTEST_RUN_IN {
                    k0 = k;
                    continue;
                }
                let txt = |i: usize| js_text(&sa[i]);
                let id = format!("{}:{}{}", plan.sheet, s_of(&r["id"]), if k0 > 0 || k < sizes.len() { format!(".{}", k0 + 1) } else { String::new() });
                let end = |e: &Value| [&e["tag"], &e["on"]].into_iter().find(|v| truthy(v)).cloned().unwrap_or(json!(""));
                duct_runs.push(json!({
                    "id": id, "service": r["sys"], "shape": if sh == "oval" { "rect" } else { sh },
                    "size": if sh == "round" { txt(0) } else { format!("{}x{}", txt(0), txt(1)) }, "polyline_ft": piece,
                    "from": end(&r["start"]), "to": end(&r["end"]), "note": if sh == "oval" { json!(format!("flat oval {}x{} sent as rectangular", txt(0), txt(1))) } else { r["note"].clone() },
                    "source_sheet": plan.sheet, "lane": "C", "confidence": r["confidence"], "bbox": r["bbox"],
                }));
                k0 = k;
            }
        }
    }
    let stem = if file.len() >= 4 && file[file.len() - 4..].eq_ignore_ascii_case(".pdf") { &file[..file.len() - 4] } else { file };
    let job_name = if !name.is_empty() { name } else if !stem.is_empty() { stem } else { "Takeoff" };
    json!({
        "job": { "name": job_name, "source_files": if file.is_empty() { vec![] } else { vec![file] }, "created": today(), "engine_version": ENGINE_VERSION },
        "sheets": sheets, "equipment": equipment, "rooms": rooms, "terminals": terminals, "duct_runs": duct_runs,
        "notes": result.flags.iter().map(|t| json!({ "text": t })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn today_is_a_date() {
        let t = super::today();
        assert_eq!(t.len(), 10);
        assert!(t.starts_with("20") && &t[4..5] == "-" && &t[7..8] == "-");
    }
}
