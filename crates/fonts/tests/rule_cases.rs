//! A font's own order (fontorder.js letterScore, shapeOf, solveOrder) held to the JS engine call by call
//! (tests/fixtures/rules/fontorder.json, recorded while the JS engine's own unit tests ran on made-up fonts).
#[path = "../../../tests/rule_cases_common.rs"]
mod common;

use almosttakeoff_fonts::fontorder::{letter_score, shape_of, solve_order};
use almosttakeoff_fonts::truetype::GlyphBox;
use common::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

fn gbox(v: &Value) -> Option<GlyphBox> {
    if v.is_null() {
        return None;
    }
    Some(GlyphBox { nc: v["nc"].as_i64().unwrap_or(0) as i32, x0: v["x0"].as_i64().unwrap_or(0) as i32, y0: v["y0"].as_i64().unwrap_or(0) as i32, x1: v["x1"].as_i64().unwrap_or(0) as i32, y1: v["y1"].as_i64().unwrap_or(0) as i32 })
}

#[test]
fn every_font_order_rule_call_gives_what_the_js_engine_gave() {
    let mut t = Tally::default();
    let s = cases("fontorder");
    go(&mut t, &s, "letterScore", &[], |c| {
        let (score, n) = letter_score(c.args[0].as_str()?);
        Some((json!({ "score": score, "n": n }), c.out.clone()))
    });
    go(&mut t, &s, "shapeOf", &[], |c| Some((json!(shape_of(gbox(&c.args[0]).as_ref(), f(&c.args[1], 0.0))), c.out.clone())));
    go(&mut t, &s, "solveOrder", &[], |c| {
        let a = &c.args[0];
        let uses: BTreeMap<u32, usize> = a["uses"].as_array()?.iter().map(|p| (p[0].as_u64().unwrap() as u32, p[1].as_u64().unwrap() as usize)).collect();
        let runs: Vec<Vec<Option<u32>>> = a["runs"].as_array().map(|r| r.iter().map(|run| run.as_array().unwrap().iter().map(|g| g.as_u64().map(|g| g as u32)).collect()).collect()).unwrap_or_default();
        // (the glyphs' boxes and blanks: what the JS test's functions gave on each glyph used)
        if c.ev.is_null() {
            return None;
        }
        let boxes: HashMap<u32, Option<GlyphBox>> = c.ev["box"].as_object().map(|o| o.iter().map(|(k, v)| (k.parse().unwrap(), gbox(v))).collect()).unwrap_or_default();
        let empties: HashMap<u32, bool> = c.ev["empty"].as_object().map(|o| o.iter().map(|(k, v)| (k.parse().unwrap(), v.as_bool() == Some(true))).collect()).unwrap_or_default();
        let k = a["k"].as_i64().map(|k| k as i32);
        let r = solve_order(&uses, &runs, &|g| boxes.get(&g).cloned().flatten(), &|g| empties.get(&g).copied().unwrap_or(false), k);
        let mine = r.map(|o| {
            let mut chars: Vec<(u32, Option<String>)> = o.chars.map(|m| m.into_iter().collect()).unwrap_or_default();
            chars.sort();
            json!({ "k": o.k, "by": o.by, "chars": chars })
        });
        let theirs = if c.out.is_null() {
            Value::Null
        } else {
            let mut chars: Vec<(u32, Option<String>)> = c.out["chars"].as_array().map(|a| a.iter().map(|p| (p[0].as_u64().unwrap() as u32, p[1].as_str().map(String::from))).collect()).unwrap_or_default();
            chars.sort();
            json!({ "k": c.out["k"], "by": c.out["by"], "chars": chars })
        };
        Some((mine.unwrap_or(Value::Null), theirs))
    });
    t.finish(20);
}
