//! The plan rules (tags.js, plan.js, symbols.js) held to the JS engine call by call: every call the JS engine made
//! while its own unit tests ran (tests/fixtures/rules/*.json, tools/rule-cases.mjs) made again on the Rust port.
#[path = "../../../tests/rule_cases_common.rs"]
mod common;

use almosttakeoff_geom::SegIndex;
use almosttakeoff_model::{Line, Path, Seg, Word};
use almosttakeoff_plan::symbols::{find_round_devices, RoundSize};
use almosttakeoff_plan::tags::{drop_open_end_by_size, find_cfm_labels, find_tags, find_type_tags, link_tags};
use almosttakeoff_plan::plan::find_rooms;
use almosttakeoff_plan::{Device, Tag, TypeInfo};
use common::*;
use serde_json::{json, Value};
use std::collections::HashSet;

fn words(v: &Value) -> Vec<Word> {
    de_or(v)
}
/// A JS word or line object as an index into the words (the same object: the same fields).
fn index_of(all: &[Word], w: &Value) -> Option<usize> {
    let w: Word = de(w);
    all.iter().position(|x| *x == w)
}
/// JS lines (their word objects) as the port's lines (indices into the words; words not in the list added).
fn lines_in(all: &mut Vec<Word>, v: &Value) -> Vec<Line> {
    let mut out = vec![];
    for l in v.as_array().into_iter().flatten() {
        let mut o = l.as_object().unwrap().clone();
        let ws = o.remove("words").and_then(|w| w.as_array().cloned()).unwrap_or_default();
        let mut line: Line = de(&Value::Object(o));
        line.words = ws
            .iter()
            .filter(|w| !w.is_null())
            .map(|w| {
                index_of(all, w).unwrap_or_else(|| {
                    all.push(de(w));
                    all.len() - 1
                })
            })
            .collect();
        out.push(line);
    }
    out
}
fn letters(v: &Value) -> (HashSet<String>, Vec<String>) {
    let order: Vec<String> = de_or(v);
    (order.iter().cloned().collect(), order)
}
fn taken(all: &[Word], v: &Value) -> HashSet<usize> {
    v.as_array().into_iter().flatten().filter_map(|w| index_of(all, w)).collect()
}
fn region(v: &Value) -> Option<[f64; 4]> {
    v.as_array().filter(|a| a.len() == 4).map(|_| rect(v))
}
fn types(v: &Value) -> Vec<(String, TypeInfo)> {
    v.as_object()
        .map(|o| {
            o.iter()
                .map(|(k, t)| {
                    let face = t["facePt"].as_array().map(|_| pt(&t["facePt"]));
                    (k.clone(), TypeInfo { service: t["service"].as_str().map(String::from), face_pt: face, neck_in: t["neckIn"].as_f64(), wall_pt: de_or(&t["wallPt"]), open_end: t["openEnd"].as_bool().unwrap_or(false) })
                })
                .collect()
        })
        .unwrap_or_default()
}
/// A tag as JS gives it, its word pointers left out (the port keeps indices).
const TAG_SKIP: &[&str] = &["word", "cfmWord", "typWord", "devices"];

#[test]
fn every_plan_rule_call_gives_what_the_js_engine_gave() {
    let mut t = Tally::default();
    let tg = cases("tags");
    let pl = cases("plan");
    let sy = cases("symbols");

    go(&mut t, &tg, "findTags", TAG_SKIP, |c| {
        let ws = words(&c.args[0]);
        let sg: Vec<Seg> = de_or(&c.args[1]);
        let ix = SegIndex::new(&sg);
        let o = c.args.get(3).cloned().unwrap_or(Value::Null);
        let (l, _) = letters(&o["letters"]);
        Some((json(&find_tags(&ws, &sg, &ix, &l, region(&o["region"]))), c.out.clone()))
    });
    go(&mut t, &tg, "findTypeTags", TAG_SKIP, |c| {
        let mut ws = words(&c.args[0]);
        let sg: Vec<Seg> = de_or(&c.args[1]);
        let ix = SegIndex::new(&sg);
        let o = c.args.get(3).cloned().unwrap_or(Value::Null);
        let (l, order) = letters(&o["letters"]);
        let tk = taken(&ws, &o["taken"]);
        let paths: Option<Vec<Path>> = if o["paths"].is_null() { None } else { Some(de(&o["paths"])) };
        let lines = if o["lines"].is_null() { None } else { Some(lines_in(&mut ws, &o["lines"])) };
        Some((json(&find_type_tags(&ws, &sg, &ix, &l, &order, region(&o["region"]), &tk, paths.as_deref(), lines.as_deref())), c.out.clone()))
    });
    go(&mut t, &tg, "findCfmLabels", TAG_SKIP, |c| {
        let mut ws = words(&c.args[0]);
        let lines = lines_in(&mut ws, &c.args[1]);
        let o = c.args.get(2).cloned().unwrap_or(Value::Null);
        let (l, _) = letters(&o["letters"]);
        let tk = taken(&ws, &o["taken"]);
        Some((json(&find_cfm_labels(&ws, &lines, &l, region(&o["region"]), &tk, f(&o["reachFt"], 4.0))), c.out.clone()))
    });
    go(&mut t, &tg, "linkTags", TAG_SKIP, |c| {
        let mut tags: Vec<Tag> = c.args[0].as_array().unwrap().iter().map(|x| {
            let mut x = x.clone();
            for k in ["word", "cfmWord", "typWord", "devices"] {
                x.as_object_mut().unwrap().remove(k);
            }
            de::<Tag>(&x)
        }).collect();
        let mut devs: Vec<Device> = de(&c.args[1]);
        let ty = types(&c.args[2]);
        let o = c.args.get(3).cloned().unwrap_or(Value::Null);
        if !o["reach"].is_null() || !o["typReach"].is_null() {
            return None;
        }
        link_tags(&mut tags, &mut devs, &ty, o["ptPerFt"].as_f64());
        Some((json!({ "devices": devs, "tags": tags }), c.out.clone()))
    });
    go(&mut t, &tg, "dropOpenEndBySize", &[], |c| {
        let devs: Vec<Device> = de(&c.args[0]);
        Some((json(&drop_open_end_by_size(devs, &types(&c.args[1]))), c.out.clone()))
    });
    go(&mut t, &pl, "findRooms", &["word"], |c| {
        let mut ws = words(&c.args[0]);
        let lines = lines_in(&mut ws, &c.args[1]);
        let sg: Vec<Seg> = de_or(&c.args[2]);
        let ix = SegIndex::new(&sg);
        let o = c.args.get(5).cloned().unwrap_or(Value::Null);
        let tk = taken(&ws, &o["taken"]);
        let not: HashSet<String> = de_or::<Vec<String>>(&o["notNames"]).into_iter().collect();
        Some((json(&find_rooms(&ws, &lines, &sg, &ix, region(&c.args[4]), &tk, &not)), c.out.clone()))
    });
    go(&mut t, &sy, "findRoundDevices", &[], |c| {
        let sg: Vec<Seg> = de_or(&c.args[0]);
        let ix = SegIndex::new(&sg);
        let sizes: Vec<RoundSize> = c.args[1].as_array().unwrap().iter().map(|z| if z.is_number() { RoundSize { dia: z.as_f64().unwrap(), face: true } } else { RoundSize { dia: f(&z["dia"], 0.0), face: z["face"].as_bool().unwrap_or(true) } }).collect();
        Some((json(&find_round_devices(&sg, &sizes, Some(&ix))), c.out.clone()))
    });
    t.finish(40);
}
