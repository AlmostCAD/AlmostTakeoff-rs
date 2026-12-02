//! The reading with the review applied (model.js reviewed and patchDesign): schedules as edited (rows left out dropped,
//! an edited row's values read again from its cells), the takeoff schedules and air device types from them, and each
//! plan view's design takeoff with its edits - what the sends and the exports read.

use crate::model::sched_row_id;
use crate::review::{trusted, Item, Review};
use crate::values::{run_sizes_from, SYSTEMS};
use almosttakeoff_exports::{design_takeoff, look_flag, num, DesignOpts};
use almosttakeoff_model::air_types_in_order;
use almosttakeoff_pipeline::SetResult;
use almosttakeoff_schedules::schedules::{num_of, read_cells, takeoff_schedules};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

const AI_FLAG: &str = "values from the AI (not checked)";

fn num_cell(t: &str) -> Value {
    num_of(t).map(num).unwrap_or(Value::Null)
}

fn sys_of_service(s: &str) -> Option<&'static str> {
    ["SA", "RA", "EA", "TA", "OA"].into_iter().find(|x| *x == s)
}

fn look_flag_line(f: &str) -> bool {
    let b = f.as_bytes();
    let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    digits > 0 && (f[digits..].starts_with(" duct run needs a look") || f[digits..].starts_with(" duct runs need a look"))
}

/// A design object's src as its row id has it (a number, or "tag3.0" for a device counted from its tag).
fn src_key(v: &Value) -> String {
    match v {
        Value::Number(n) => crate::model::js_num(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

/// Marks a design object checked (the person vouched) or from the AI (not checked).
fn vouch(o: &mut Value, i: Option<&Item>) {
    let Some(i) = i else { return };
    if trusted(i) {
        o["confidence"] = json!("confirmed");
        if o["flags"].is_array() {
            o["flags"] = json!([]);
        }
    } else if i.ai.is_some() {
        o["confidence"] = json!("review");
        if let Some(f) = o["flags"].as_array_mut() {
            f.push(json!(AI_FLAG));
        }
    }
}

fn cell<'a>(i: Option<&'a Item>, k: &str) -> Option<&'a String> {
    i.and_then(|i| i.cells.as_ref()).and_then(|c| c.get(k))
}

/// A design takeoff with the review's edits of plan view `pi`: devices, runs (and their marks), VAV boxes and rooms.
fn patch_design(d: &Value, pi: usize, items: &BTreeMap<String, Item>, result: &SetResult) -> Value {
    let it = |kind: &str, src: &Value| items.get(&format!("p{pi}:{kind}:{}", src_key(src)));
    let mut out = d.clone();
    let flags: Vec<Value> = d["flags"].as_array().cloned().unwrap_or_default().into_iter().filter(|f| !look_flag_line(f.as_str().unwrap_or(""))).collect();
    let empty = vec![];
    let mut terms: Vec<(Value, Option<&Item>)> = d["terminals"].as_array().unwrap_or(&empty).iter().filter(|t| !it("t", &t["src"]).is_some_and(|i| i.omit)).map(|t| (t.clone(), it("t", &t["src"]))).collect();
    for t in d["existing_terminals"].as_array().unwrap_or(&empty) {
        if let Some(i) = it("te", &t["src"]).filter(|i| !i.omit) {
            terms.push((t.clone(), Some(i)));
        }
    }
    out["terminals"] = Value::Array(
        terms
            .into_iter()
            .map(|(t, i)| {
                let Some(item) = i else { return t };
                let mut o = t.clone();
                if o["existing"].as_bool() == Some(true) {
                    if let Some(m) = o.as_object_mut() {
                        m.remove("existing");
                    }
                    let f: Vec<Value> = o["flags"].as_array().cloned().unwrap_or_default().into_iter().filter(|f| !f.as_str().unwrap_or("").starts_with("existing: ")).collect();
                    o["flags"] = Value::Array(f);
                }
                if let Some(ty) = cell(i, "type") {
                    let ty = ty.trim().to_uppercase();
                    o["type"] = json!(ty);
                    if let Some(at) = result.air_type(&ty) {
                        if let Some(s) = at.service.as_deref().and_then(sys_of_service) {
                            o["sys"] = json!(s);
                        }
                        match at.neck_in {
                            Some(n) => o["neck"] = num(n),
                            None => {
                                if let Some(m) = o.as_object_mut() {
                                    m.remove("neck");
                                }
                            }
                        }
                    }
                    if o["sys"].as_str() != Some("SA") {
                        o["vav"] = Value::Null;
                    }
                }
                if let Some(c) = cell(i, "cfm") {
                    o["cfm"] = num_cell(c);
                }
                if let Some(r) = cell(i, "room") {
                    if r.trim().is_empty() {
                        if let Some(m) = o.as_object_mut() {
                            m.remove("room");
                        }
                    } else {
                        o["room"] = json!(r.trim());
                    }
                }
                if let Some(v) = cell(i, "vav") {
                    o["vav"] = if v.trim().is_empty() { Value::Null } else { json!(v.trim()) };
                }
                vouch(&mut o, Some(item));
                o
            })
            .collect(),
    );
    if let Some(m) = out.as_object_mut() {
        m.remove("existing_terminals");
    }
    let runs = d["runs"].as_array().unwrap_or(&empty);
    let gone: Vec<String> = runs.iter().filter(|r| it("r", &r["src"]).is_some_and(|i| i.omit)).map(|r| r["id"].as_str().unwrap_or("").to_string()).collect();
    out["runs"] = Value::Array(
        runs.iter()
            .filter(|r| !gone.iter().any(|g| r["id"].as_str() == Some(g)))
            .map(|r| {
                let i = it("r", &r["src"]);
                let mut o = r.clone();
                if i.is_some() {
                    if let Some(s) = cell(i, "sys").filter(|s| SYSTEMS.contains(&s.as_str())) {
                        o["sys"] = json!(s);
                    }
                    if let Some(sz) = cell(i, "size") {
                        if let Ok(s) = run_sizes_from(sz, r["sizes"].as_array().unwrap_or(&empty)) {
                            o["sizes"] = Value::Array(s);
                            o["note"] = json!("");
                        }
                    }
                    vouch(&mut o, i);
                }
                for end in ["start", "end"] {
                    if o[end]["k"].as_str() == Some("tap") && gone.iter().any(|g| o[end]["on"].as_str() == Some(g)) {
                        let on = o[end]["on"].as_str().unwrap_or("").to_string();
                        o[end] = json!({ "k": "open", "note": format!("taps into {on}, left out") });
                    }
                }
                if let Some(acc) = r["acc"].as_array().filter(|a| !a.is_empty()) {
                    let src = src_key(&r["src"]);
                    let kept: Vec<Value> = acc
                        .iter()
                        .enumerate()
                        .filter_map(|(k, a)| {
                            let ai = items.get(&format!("p{pi}:a:{src}.{k}"));
                            if ai.is_some_and(|x| x.omit) {
                                return None;
                            }
                            let mut a = a.clone();
                            if ai.is_some_and(trusted) && a.get("flag").is_some() {
                                a.as_object_mut().unwrap().remove("flag");
                            }
                            Some(a)
                        })
                        .collect();
                    if kept.is_empty() {
                        o.as_object_mut().unwrap().remove("acc");
                    } else {
                        o["acc"] = Value::Array(kept);
                    }
                }
                o
            })
            .collect(),
    );
    out["vavs"] = Value::Array(
        d["vavs"].as_array().unwrap_or(&empty).iter().filter(|v| !it("v", &v["src"]).is_some_and(|i| i.omit)).map(|v| {
            let i = it("v", &v["src"]);
            let mut o = v.clone();
            if i.is_none() {
                return o;
            }
            for (cellk, key) in [("max", "cfm"), ("min", "min"), ("inlet", "inlet")] {
                if let Some(c) = cell(i, cellk) {
                    o[key] = num_cell(c);
                }
            }
            vouch(&mut o, i);
            o
        }).collect(),
    );
    out["rooms"] = Value::Array(
        d["rooms"].as_array().unwrap_or(&empty).iter().enumerate().filter_map(|(ri, rm)| {
            let i = items.get(&format!("p{pi}:rm:{ri}"));
            let Some(item) = i else { return Some(rm.clone()) };
            if item.omit {
                return None;
            }
            let number = cell(i, "number").cloned().unwrap_or_else(|| rm[0].as_str().unwrap_or("").to_string());
            let name = cell(i, "name").cloned().unwrap_or_else(|| rm[1].as_str().unwrap_or("").to_string());
            Some(json!([number.trim(), name.trim(), rm[2], rm[3]]))
        }).collect(),
    );
    let mut flags = flags;
    let look = out["runs"].as_array().unwrap().iter().filter(|r| r["confidence"].as_str() == Some("review")).count();
    if look > 0 {
        flags.push(json!(look_flag(look)));
    }
    out["flags"] = Value::Array(flags);
    out
}

/// The reading with the review applied: (the reading as reviewed, each plan view's design takeoff).
pub fn reviewed(result: &SetResult, review: &Review, file: &str) -> (SetResult, Vec<Option<Value>>) {
    let items = &review.items;
    let mut out = result.clone();
    for (si, s) in out.schedules.iter_mut().enumerate() {
        let first = s.columns.first().map(|c| c.key.clone()).unwrap_or_else(|| "tag".into());
        let mut seen = HashMap::new();
        let mut rows = vec![];
        for (ri, r) in s.rows.iter().enumerate() {
            let id = sched_row_id(si, &r.tag, ri, &mut seen);
            let Some(i) = items.get(&id) else {
                rows.push(r.clone());
                continue;
            };
            if i.omit {
                continue;
            }
            let mut cells = r.cells.clone();
            if let Some(c) = &i.cells {
                cells.extend(c.clone());
            }
            let (values, flags) = read_cells(&s.columns, &cells);
            let typed = i.cells.as_ref().and_then(|c| c.get(&first)).map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
            let mut nr = r.clone();
            nr.tag = typed.unwrap_or_else(|| r.tag.clone());
            nr.cells = cells;
            nr.values = values;
            nr.flags = if trusted(i) {
                vec![]
            } else if i.ai.is_some() {
                let mut f = flags;
                f.push(AI_FLAG.into());
                f
            } else {
                flags
            };
            rows.push(nr);
        }
        s.rows = rows;
    }
    out.air_types = air_types_in_order(&out.schedules);
    out.takeoff_schedules = takeoff_schedules(&out.schedules);
    let o = DesignOpts { file: file.into(), ..Default::default() };
    let designs = out.plans.iter().enumerate().map(|(pi, plan)| Some(patch_design(&design_takeoff(&out, plan, &o), pi, items, &out))).collect();
    (out, designs)
}
