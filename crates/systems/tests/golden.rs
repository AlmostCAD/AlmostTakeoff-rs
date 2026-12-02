//! Every fixture plan view's runs settled in Rust against the JS engine's settlePlan: the same system for each run and
//! why, the same ids, VAV roles, filled sizes, ends, parents and turned runs.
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
fn every_runs_system_id_and_vav_role_are_the_js_engines() {
    let mut seen = 0;
    for name in SETS {
        let set = SetPages::from_json(&fixture(name, "pages")).unwrap();
        let golden: Value = serde_json::from_str(&fixture(name, "golden")).unwrap();
        let vav_rows: HashMap<String, BTreeMap<String, Value>> = set.schedules.iter().filter(|s| s.kind == "vav").flat_map(|s| s.rows.iter().map(|r| (r.tag.clone(), r.values.clone()))).collect();
        for (p, g) in read_plans(&set).iter().zip(golden["plans"].as_array().unwrap()) {
            let s = settle_plan(p, &set.air_types, &vav_rows);
            let gs = g["settled"].as_array().unwrap();
            assert_eq!(s.runs.len(), gs.len(), "{name}: settled runs");
            for (r, j) in s.runs.iter().zip(gs) {
                seen += 1;
                let at = format!("{name} run {}", r.i);
                assert_eq!(r.sys.as_deref(), j["sys"].as_str(), "{at}: system");
                assert_eq!(r.sys_why.from, j["sysWhy"].as_str().unwrap(), "{at}: why");
                assert_eq!(r.id, j["id"].as_str().unwrap(), "{at}: id");
                assert_eq!(r.vav_role.as_deref(), j["vavRole"].as_str(), "{at}: VAV role");
                assert_eq!(r.flip, j["flip"].as_bool().unwrap(), "{at}: turned round");
                assert_eq!(r.no_size, j["unsized"].as_bool().unwrap(), "{at}: unsized");
                assert_eq!(r.fragment, j["fragment"].as_bool().unwrap(), "{at}: fragment");
                assert_eq!(r.parent.map(|p| p as u64), j["parent"].as_u64(), "{at}: parent");
                assert_eq!(r.start_l.as_ref().map(|l| l.kind.as_str()), j["start"].as_str(), "{at}: start");
                assert_eq!(r.end_l.as_ref().map(|l| l.kind.as_str()), j["end"].as_str(), "{at}: end");
                assert!((r.len_ft - j["lenFt"].as_f64().unwrap()).abs() < 1e-6, "{at}: length");
                let js = j["sizes"].as_array().unwrap();
                assert_eq!(r.sizes.len(), js.len(), "{at}: pieces");
                for (a, b) in r.sizes.iter().zip(js) {
                    assert_eq!((a.shape.as_str(), a.w, a.d), (b["shape"].as_str().unwrap(), b["w"].as_f64().unwrap(), b["d"].as_f64().unwrap()), "{at}: size");
                }
                assert_eq!(r.sys_flags.len(), j["sysFlags"].as_array().unwrap().len(), "{at}: system flags");
            }
        }
    }
    assert!(seen >= 40, "runs settled: {seen}");
}
