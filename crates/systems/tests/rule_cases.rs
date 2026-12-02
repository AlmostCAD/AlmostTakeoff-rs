//! The systems rules (systems.js) held to the JS engine call by call: every call the JS engine made while its own unit
//! tests ran (tests/fixtures/rules/systems.json, tools/rule-cases.mjs) made again on the Rust port.
#[path = "../../../tests/rule_cases_common.rs"]
mod common;

use almosttakeoff_ducts::graph::Link;
use almosttakeoff_systems::{assign_systems, sys_of_tag, DevSys, SysRun};
use common::*;
use serde_json::{json, Value};
use std::collections::HashMap;

/// A JS link as the port's (a test may write only its kind and the end it is at).
fn link(v: &Value) -> Option<Link> {
    if v.is_null() {
        return None;
    }
    let mut v = v.clone();
    let o = v.as_object_mut().unwrap();
    for k in ["from", "to"] {
        if let Some(e) = o.get_mut(k).and_then(|e| e.as_object_mut()) {
            for (f, d) in [("s", json!(0)), ("w", json!("a")), ("p", json!([0.0, 0.0])), ("out", json!([0.0, 0.0])), ("d", json!(0.0))] {
                e.entry(f).or_insert(d);
            }
        }
    }
    if o.get("from").is_none_or(|f| f.is_null()) {
        o.insert("from".into(), json!({ "s": 0, "w": "a", "p": [0.0, 0.0], "out": [0.0, 0.0], "d": 0.0 }));
    }
    o.entry("at").or_insert(json!([0.0, 0.0]));
    if let Some(fl) = o.get("shoe").and_then(|s| s.get("flare")).cloned() {
        o.insert("shoe".into(), fl);
    }
    Some(de(&v))
}

#[test]
fn every_systems_rule_call_gives_what_the_js_engine_gave() {
    let mut t = Tally::default();
    let sy = cases("systems");
    go(&mut t, &sy, "sysOfTag", &[], |c| Some((json!(sys_of_tag(c.args[0].as_str()?)), c.out.clone())));
    go(&mut t, &sy, "assignSystems", &[], |c| {
        let runs_js = c.args[0].as_array()?;
        let ev = &c.ev;
        if ev.is_null() && c.fns {
            return None;
        }
        // (a run is known by its i, else its place)
        let id = |r: &Value, k: usize| r["i"].as_u64().map(|i| i as usize).unwrap_or(k);
        let pos: HashMap<usize, usize> = runs_js.iter().enumerate().map(|(k, r)| (id(r, k), k)).collect();
        let _ = &pos;
        let mut runs: Vec<SysRun> = runs_js
            .iter()
            .map(|r| SysRun {
                sys_l: r["sysL"].as_str().map(String::from),
                sys_c: r["sysC"].as_str().map(String::from),
                start_l: link(&r["startL"]),
                end_l: link(&r["endL"]),
                stretches: de_or(&r["raw"]["stretches"]),
                sys: r["sys"].as_str().map(String::from),
                ..Default::default()
            })
            .collect();
        // (runOfStretch holds the run objects themselves: known here by being the same)
        let ros: HashMap<usize, usize> = c.args[1]["runOfStretch"].as_array().map(|a| a.iter().filter_map(|p| Some((p[0].as_u64()? as usize, runs_js.iter().position(|r| *r == p[1])?))).collect()).unwrap_or_default();
        let devs: Vec<Option<DevSys>> = ev["devSys"].as_array().map(|a| a.iter().map(|d| d["sys"].as_str().map(|s| DevSys { sys: s.into(), how: d["how"].as_str().unwrap_or("").into(), tag: d["tag"].as_str().map(String::from) })).collect()).unwrap_or_else(|| vec![None; runs.len()]);
        let vl: Vec<bool> = ev["vavLike"].as_array().map(|a| a.iter().map(|v| v.as_bool() == Some(true)).collect()).unwrap_or_else(|| vec![false; runs.len()]);
        assign_systems(&mut runs, &ros, &|i| devs[i].clone(), &|i| vl[i]);
        let after = c.after.as_ref().map(|a| a[0].clone()).unwrap_or_else(|| c.args[0].clone());
        let mine: Vec<Value> = runs.iter().map(|r| json!({ "sys": r.sys, "sysStrong": r.sys_strong, "sysMain": r.sys_main, "sysFlags": r.sys_flags, "parent": r.parent, "crossSys": r.cross_sys, "from": r.sys_why.from, "mainHow": r.sys_why.main_how })).collect();
        let after_runs = after.as_array().unwrap().clone();
        // (a run pointed at: by its id, its i, else by being the same)
        let at = |v: &Value| {
            if v.is_null() {
                return Value::Null;
            }
            let by_id = v["id"].as_str().and_then(|x| runs_js.iter().position(|r| r["id"].as_str() == Some(x)));
            json!(by_id.or_else(|| v["i"].as_u64().and_then(|i| pos.get(&(i as usize)).copied())).or_else(|| after_runs.iter().position(|r| r == v)).or_else(|| runs_js.iter().position(|r| r == v)))
        };
        let theirs: Vec<Value> = after.as_array().unwrap().iter().map(|r| json!({ "sys": r["sys"], "sysStrong": r["sysStrong"], "sysMain": at(&r["sysMain"]), "sysFlags": r["sysFlags"], "parent": at(&r["parent"]), "crossSys": r["crossSys"].as_bool().unwrap_or(false), "from": r["sysWhy"]["from"], "mainHow": r["sysWhy"]["mainHow"] })).collect();
        Some((json!(mine), json!(theirs)))
    });
    t.finish(40);
}
