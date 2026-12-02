//! The plan reader run on the dumped fixture pages, against the JS engine's results: the same rooms, air devices
//! (where, their letter, cfm, how they were known, their room), tags and VAV labels.
use almosttakeoff_model::{air_types_in_order, SetPages};
use almosttakeoff_plan::{read_plan, PlanOpts};
use serde_json::Value;

const SETS: &[&str] = &["sample-set", "sample-set-r90", "sample-set-r270", "sample-set-rev", "sample-set-noscale", "sample-set-tbscale", "arch-rcp", "layered", "rules-ducts", "rules-tags", "rules-sched", "rules-pens"];

fn fixture(name: &str, kind: &str) -> String {
    std::fs::read_to_string(format!("{}/../../tests/fixtures/{name}.{kind}.json", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
fn near(a: f64, b: &Value) -> bool {
    b.as_f64().is_some_and(|b| (a - b).abs() < 1e-6)
}
fn opt_str(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}

#[test]
fn rooms_devices_tags_and_vav_labels_are_the_js_engines() {
    let mut plans = 0;
    for name in SETS {
        let set = SetPages::from_json(&fixture(name, "pages")).unwrap();
        let golden: Value = serde_json::from_str(&fixture(name, "golden")).unwrap();
        let types = air_types_in_order(&set.schedules);
        for (k, g) in golden["plans"].as_array().unwrap().iter().enumerate() {
            let pv = &set.plan_views[k];
            let page = set.page(pv.page).unwrap();
            let view = page.sheet.views.iter().find(|v| v.title == pv.view).unwrap();
            let p = read_plan(page, Some(view), &PlanOpts { air_types: &types, vav_tags: &set.vav_tags, pt_per_ft: pv.pt_per_ft });
            plans += 1;
            let at = format!("{name} p{} {}", pv.page, pv.view);
            assert_eq!(p.pt_per_ft, g["ptPerFt"].as_f64(), "{at}: scale");
            let gd = g["devices"].as_array().unwrap();
            assert_eq!(p.devices.len(), gd.len(), "{at}: devices");
            for (d, j) in p.devices.iter().zip(gd) {
                assert!(near(d.cx, &j["cx"]) && near(d.cy, &j["cy"]) && near(d.w, &j["w"]) && near(d.h, &j["h"]), "{at}: device at {},{}", d.cx, d.cy);
                assert_eq!(d.diag, j["diag"].as_str().unwrap(), "{at}: diagonal");
                assert_eq!(d.letter, opt_str(&j["letter"]), "{at}: letter");
                assert_eq!(d.cfm, j["cfm"].as_f64(), "{at}: cfm");
                assert_eq!(d.how, opt_str(&j["how"]), "{at}: how");
                assert_eq!(d.tag, j["tag"].as_u64().map(|v| v as usize), "{at}: its tag");
                assert_eq!(d.neck_in, j["neckIn"].as_f64(), "{at}: neck");
                assert_eq!(d.room, opt_str(&j["room"]), "{at}: room");
                let flags: Vec<String> = j["flags"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).collect();
                assert_eq!(d.flags, flags, "{at}: flags");
            }
            let gt = g["tags"].as_array().unwrap();
            assert_eq!(p.tags.len(), gt.len(), "{at}: tags");
            for (t, j) in p.tags.iter().zip(gt) {
                assert_eq!(t.letter, j["letter"].as_str().unwrap(), "{at}: tag letter");
                assert_eq!(t.cfm, j["cfm"].as_f64(), "{at}: tag cfm");
                assert_eq!(t.typ as u64, j["typ"].as_u64().unwrap(), "{at}: TYP");
                assert!(near(t.cx, &j["cx"]) && near(t.cy, &j["cy"]), "{at}: tag place");
                assert_eq!(t.leader.is_some(), !j["leader"].is_null(), "{at}: tag leader");
                if let Some(l) = t.leader {
                    assert!(near(l[0], &j["leader"][0]) && near(l[1], &j["leader"][1]), "{at}: leader end");
                }
                assert_eq!(t.devices.len(), j["devices"].as_array().unwrap().len(), "{at}: the tag's devices");
                assert_eq!(serde_json::to_value(t.word).unwrap(), j["word"], "{at}: the tag's word");
            }
            let gr = g["rooms"].as_array().unwrap();
            assert_eq!(p.rooms.len(), gr.len(), "{at}: rooms");
            for (r, j) in p.rooms.iter().zip(gr) {
                assert_eq!(r.number, j["number"].as_str().unwrap());
                assert_eq!(r.name, j["name"].as_str().unwrap());
                assert!(near(r.x, &j["x"]) && near(r.y, &j["y"]), "{at}: room place");
            }
            let gv = g["vavs"].as_array().unwrap();
            assert_eq!(p.vavs.len(), gv.len(), "{at}: VAV labels");
            for (v, j) in p.vavs.iter().zip(gv) {
                assert_eq!(v.tag, j["tag"].as_str().unwrap());
                assert!(near(v.x, &j["x"]) && near(v.y, &j["y"]));
            }
        }
    }
    assert!(plans >= 6, "the fixtures' plan views were read ({plans})");
}
