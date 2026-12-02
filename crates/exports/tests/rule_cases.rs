//! The design-level rules (exports.js: systems across and at fans, a duct's end facing or turning into a unit, tees at
//! elbows, the flex walked back, the necks, the air devices joined to the ducts) held to the JS engine call by call:
//! every call the JS engine made while its own unit tests ran (tests/fixtures/rules/exports.json) made again here.
#[path = "../../../tests/rule_cases_common.rs"]
mod common;

use almosttakeoff_ducts::UnitShape;
use almosttakeoff_exports::{connect_terminals, design_air_type, flex_back, grille_kind, systems_across_fans, systems_at_fans, tees_at_elbows};
use almosttakeoff_model::AirType;
use almosttakeoff_systems::{faces_unit, neck_size, turns_into};
use common::*;
use serde_json::{json, Value};

fn air_types(v: &Value) -> Vec<(String, AirType)> {
    v.as_object().map(|o| o.iter().map(|(k, t)| (k.clone(), de(t))).collect()).unwrap_or_default()
}

#[test]
fn every_design_rule_call_gives_what_the_js_engine_gave() {
    let mut t = Tally::default();
    let ex = cases("exports");
    let nd = cases("notduct");
    go(&mut t, &nd, "notDuctFlags", &[], |c| {
        let list: Vec<almosttakeoff_ducts::notduct::NotDuct> = de(&c.args[0]);
        Some((json!(almosttakeoff_exports::not_duct_flags(&list)), c.out.clone()))
    });
    go(&mut t, &ex, "facesUnit", &[], |c| {
        let u: UnitShape = de(&c.args[2]);
        Some((json!(faces_unit(pt(&c.args[0]), pt(&c.args[1]), &u, f(&c.args[3], 0.0))), c.out.clone()))
    });
    go(&mut t, &ex, "turnsInto", &[], |c| {
        let u: UnitShape = de(&c.args[3]);
        Some((json!(turns_into(pt(&c.args[0]), pt(&c.args[1]), f(&c.args[2], 0.0), &u, f(&c.args[4], 0.0))), c.out.clone()))
    });
    go(&mut t, &ex, "neckSize", &[], |c| {
        let ty: Option<AirType> = if c.args[0].is_null() { None } else { Some(de(&c.args[0])) };
        Some((json(&neck_size(ty.as_ref(), f(&c.args[1], 0.0))), c.out.clone()))
    });
    go(&mut t, &ex, "flexBack", &[], |c| {
        let pts: Vec<[f64; 2]> = c.args[0].as_array().unwrap().iter().map(pt).collect();
        Some((json!(flex_back(&pts, opt_pt(&c.args[1]), f(c.args.get(2).unwrap_or(&Value::Null), 2.0), f(c.args.get(3).unwrap_or(&Value::Null), 0.0))), c.out.clone()))
    });
    go(&mut t, &ex, "teesAtElbows", &[], |c| {
        let mut runs: Vec<Value> = c.args[0].as_array().unwrap().clone();
        tees_at_elbows(&mut runs);
        Some((json!(runs), c.out.clone()))
    });
    // (the JS tests' rename sets the run's system: so does this one)
    let mut ren = |runs: &mut Vec<Value>, i: usize, sys: &str, _why: &str| runs[i]["sys"] = json!(sys);
    go(&mut t, &ex, "systemsAcrossFans", &[], |c| {
        let mut runs: Vec<Value> = c.args[0].as_array().unwrap().clone();
        let mut r = ren;
        systems_across_fans(&mut runs, &mut r);
        let after = c.after.as_ref().map(|a| a[0].clone()).unwrap_or_else(|| c.args[0].clone());
        Some((json!(runs.iter().map(|r| r["sys"].clone()).collect::<Vec<_>>()), json!(after.as_array().unwrap().iter().map(|r| r["sys"].clone()).collect::<Vec<_>>())))
    });
    go(&mut t, &ex, "systemsAtFans", &[], |c| {
        let mut runs: Vec<Value> = c.args[0].as_array().unwrap().clone();
        let fans: Vec<(String, [f64; 2])> = c.args.get(2).and_then(|v| v.as_array()).map(|a| a.iter().map(|x| (x["tag"].as_str().unwrap_or("").to_string(), pt(&x["xy"]))).collect()).unwrap_or_default();
        let mut r = ren;
        systems_at_fans(&mut runs, &mut r, &fans);
        let after = c.after.as_ref().map(|a| a[0].clone()).unwrap_or_else(|| c.args[0].clone());
        Some((json!(runs.iter().map(|r| r["sys"].clone()).collect::<Vec<_>>()), json!(after.as_array().unwrap().iter().map(|r| r["sys"].clone()).collect::<Vec<_>>())))
    });
    let _ = &mut ren;
    go(&mut t, &ex, "connectTerminals", &[], |c| {
        let runs: Vec<Value> = c.args[0].as_array().unwrap().clone();
        let mut terms: Vec<Value> = c.args[1].as_array().unwrap().clone();
        let at = air_types(c.args.get(2).unwrap_or(&Value::Null));
        let o = c.args.get(3).cloned().unwrap_or(Value::Null);
        if !o["grilleType"].is_null() {
            return None;
        }
        let gt = |l: &str| at.iter().find(|(k, _)| k == l).is_none_or(|(_, t)| grille_kind(&design_air_type(t)));
        let (r, collars, runouts) = connect_terminals(&runs, &mut terms, &at, o["vdAll"].as_bool().unwrap_or(false), &gt);
        let mut mine = json!({ "runs": r, "collars": collars, "runouts": runouts });
        let mut theirs = c.out.clone();
        if let Some(a) = &c.after {
            mine["terminals"] = json!(terms);
            theirs["terminals"] = a[1].clone();
        }
        Some((mine, theirs))
    });
    t.finish(60);
}
