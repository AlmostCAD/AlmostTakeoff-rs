//! Every line and word of each fixture plan page classed in Rust against the JS engine's classifyPage (the
//! fixtures' layer classes, tests/fixtures/<set>.golden.json): how many paths and words each class holds, and how
//! many paths are classed the same. The runs a page is classed by are its views' design takeoffs' (as JS hands
//! classifyPage designTakeoff's), the set read from its PDF for them.
use almosttakeoff_exports::{design_takeoff, DesignOpts};
use almosttakeoff_layers::{classify_page, layer_ids, layer_runs, layer_runs_of_design};
use almosttakeoff_pipeline::read_pdf;
use almosttakeoff_model::SetPages;
use almosttakeoff_planread::read_plans;
use almosttakeoff_systems::settle_plan;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

const SETS: &[&str] = &["sample-set", "sample-set-r90", "sample-set-r270", "sample-set-rev", "sample-set-noscale", "sample-set-tbscale", "arch-rcp", "layered", "rules-ducts", "rules-tags", "rules-sched", "rules-pens"];

fn fixture(name: &str, kind: &str) -> String {
    std::fs::read_to_string(format!("{}/../../tests/fixtures/{name}.{kind}.json", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn every_paths_and_words_class_is_the_js_engines() {
    let ids = layer_ids();
    let mut pages = 0;
    for name in SETS {
        let set = SetPages::from_json(&fixture(name, "pages")).unwrap();
        let golden: Value = serde_json::from_str(&fixture(name, "golden")).unwrap();
        assert_eq!(golden["layers"].as_array().map(|l| l.first().map(|x| x["ids"].as_array().unwrap().len())), Some(golden["layers"].as_array().unwrap().first().map(|_| ids.len())), "{name}: the same class list");
        let vav_rows: HashMap<String, BTreeMap<String, Value>> = set.schedules.iter().filter(|s| s.kind == "vav").flat_map(|s| s.rows.iter().map(|r| (r.tag.clone(), r.values.clone()))).collect();
        let plans = read_plans(&set);
        let r = read_pdf(&std::fs::read(format!("{}/../../tests/pdf/{name}.pdf", env!("CARGO_MANIFEST_DIR"))).unwrap(), None).unwrap();
        assert_eq!(r.plans.len(), plans.len(), "{name}: the PDF's plan views");
        for g in golden["layers"].as_array().unwrap() {
            let n = g["page"].as_u64().unwrap() as usize;
            let page = set.page(n).unwrap();
            let on: Vec<&almosttakeoff_planread::PlanView> = plans.iter().filter(|p| p.page == n).collect();
            let designs: Vec<Value> = r.plans.iter().filter(|p| p.page == n).map(|p| design_takeoff(&r, p, &DesignOpts::default())).collect();
            let runs: Vec<_> = on.iter().zip(&designs).map(|(p, d)| layer_runs_of_design(p, d)).collect();
            // (the settled runs alone read as the designs' save the systems the design gives: kept for the reader)
            let _ = on.iter().map(|p| layer_runs(p, &settle_plan(p, &set.air_types, &vav_rows))).count();
            let tables: Vec<[f64; 4]> = set.schedules.iter().filter(|s| s.page == n).filter_map(|s| s.bbox).collect();
            let c = classify_page(page, &on, &runs, None, &tables);
            pages += 1;
            let gp: Vec<u8> = g["paths"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect();
            let gw: Vec<u8> = g["words"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect();
            assert_eq!(c.paths.len(), gp.len());
            let differ: Vec<String> = c.paths.iter().zip(&gp).enumerate().filter(|(_, (a, b))| a != b).map(|(i, (a, b))| format!("path {i}: {} vs {}", ids[*a as usize], ids[*b as usize])).collect();
            assert!(differ.is_empty(), "{name} p{n}: {} paths classed otherwise: {:?}", differ.len(), &differ[..differ.len().min(10)]);
            let wdiffer: Vec<String> = c.words.iter().zip(&gw).enumerate().filter(|(_, (a, b))| a != b).map(|(i, (a, b))| format!("word {i} {:?}: {} vs {}", page.words[i].t, ids[*a as usize], ids[*b as usize])).collect();
            assert!(wdiffer.is_empty(), "{name} p{n}: {} words classed otherwise: {:?}", wdiffer.len(), &wdiffer[..wdiffer.len().min(10)]);
            let gt = &g["tier"];
            assert_eq!(c.tier, [gt["ocg"].as_u64().unwrap() as usize, gt["engine"].as_u64().unwrap() as usize, gt["style"].as_u64().unwrap() as usize, gt["other"].as_u64().unwrap() as usize], "{name} p{n}: tiers");
        }
    }
    assert!(pages >= 6, "plan pages classed: {pages}");
}
