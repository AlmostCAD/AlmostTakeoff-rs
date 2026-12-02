//! The plan views of every made-up fixture set read in Rust from the dumped page model, against the JS engine's
//! results (tests/fixtures/<set>.golden.json, written by tools/dump-fixtures.mjs): the same stretches (where, drawn
//! width, size and where it came from, system, VAV casing), the same runs (their points, sizes per piece, how each
//! starts and ends, their fittings), the same links, VAV boxes, labels, marks and keynote tags.
use almosttakeoff_model::SetPages;
use almosttakeoff_planread::read_plans;
use serde_json::Value;

const SETS: &[&str] = &["sample-set", "sample-set-r90", "sample-set-r270", "sample-set-rev", "sample-set-noscale", "sample-set-tbscale", "arch-rcp", "layered", "rules-ducts", "rules-tags", "rules-sched", "rules-pens"];

fn fixture(name: &str, kind: &str) -> String {
    std::fs::read_to_string(format!("{}/../../tests/fixtures/{name}.{kind}.json", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
fn close(a: f64, b: &Value) -> bool {
    b.as_f64().is_some_and(|b| (a - b).abs() < 1e-6)
}
fn pt(a: [f64; 2], b: &Value) -> bool {
    close(a[0], &b[0]) && close(a[1], &b[1])
}
fn size_eq(a: &Option<almosttakeoff_model::Size>, b: &Value) -> bool {
    match a {
        None => b.is_null(),
        Some(z) => b["shape"].as_str() == Some(z.shape.as_str()) && close(z.w, &b["w"]) && close(z.d, &b["d"]),
    }
}

#[test]
fn duct_runs_sizes_and_vav_boxes_are_the_js_engines() {
    let mut views = 0;
    let mut runs_seen = 0;
    for name in SETS {
        let set = SetPages::from_json(&fixture(name, "pages")).unwrap();
        let golden: Value = serde_json::from_str(&fixture(name, "golden")).unwrap();
        let plans = read_plans(&set);
        let gp = golden["plans"].as_array().unwrap();
        assert_eq!(plans.len(), gp.len(), "{name}: plan views read");
        for (p, g) in plans.iter().zip(gp) {
            views += 1;
            let at = format!("{name} {} {}", p.sheet, p.view);
            assert_eq!(p.duct_width, g["ductWidth"].as_f64(), "{at}: the duct pen");
            // labels
            let gl = g["labels"].as_array().unwrap();
            assert_eq!(p.labels.len(), gl.len(), "{at}: size labels");
            for (l, j) in p.labels.iter().zip(gl) {
                assert_eq!(l.text, j["text"].as_str().unwrap(), "{at}: label text");
                assert_eq!(l.at.is_some(), !j["at"].is_null(), "{at}: label {} leader", l.text);
                if let Some(a) = l.at {
                    assert!(pt(a, &j["at"]), "{at}: label {} leader end {a:?} vs {}", l.text, j["at"]);
                }
            }
            // stretches
            let gs = g["stretches"].as_array().unwrap();
            assert_eq!(p.stretches.len(), gs.len(), "{at}: stretches");
            for (s, j) in p.stretches.iter().zip(gs) {
                assert_eq!(s.id, j["id"].as_str().unwrap());
                assert!(pt(s.a, &j["a"]) && pt(s.b, &j["b"]), "{at}: {} ends {:?} {:?} vs {} {}", s.id, s.a, s.b, j["a"], j["b"]);
                assert!(close(s.d_pt, &j["dPt"]), "{at}: {} width", s.id);
                assert!(size_eq(&s.size, &j["size"]), "{at}: {} size {:?} vs {}", s.id, s.size, j["size"]);
                assert_eq!(s.size_from.as_deref(), j["sizeFrom"].as_str(), "{at}: {} size from", s.id);
                assert_eq!(s.sys.as_deref(), j["sys"].as_str(), "{at}: {} system", s.id);
                assert_eq!(s.vav.as_deref(), j["vav"].as_str(), "{at}: {} VAV casing", s.id);
                assert_eq!(s.label.as_deref(), j["label"].as_str(), "{at}: {} label", s.id);
                assert_eq!(s.dropped, j["dropped"].as_bool().unwrap_or(false), "{at}: {} dropped", s.id);
                assert!(size_eq(&s.size_w, &j["sizeW"]), "{at}: {} drawn size", s.id);
            }
            // links
            let gk = g["links"].as_array().unwrap();
            assert_eq!(p.links.len(), gk.len(), "{at}: links");
            for (l, j) in p.links.iter().zip(gk) {
                assert_eq!(l.kind, j["kind"].as_str().unwrap(), "{at}: link kind");
                assert_eq!(l.from.s as u64, j["from"]["s"].as_u64().unwrap(), "{at}: link from");
                assert_eq!(l.from.w.to_string(), j["from"]["w"].as_str().unwrap(), "{at}: link from end");
                assert_eq!(l.to.map(|t| t.s as u64), j["to"]["s"].as_u64(), "{at}: link to");
                assert!(pt(l.at, &j["at"]), "{at}: {} link at {:?} vs {}", l.kind, l.at, j["at"]);
                assert_eq!(l.stretch.map(|s| s as u64), j["stretch"].as_u64(), "{at}: tap's main");
                assert_eq!(l.device.map(|s| s as u64), j["device"].as_u64(), "{at}: link's device");
            }
            // runs
            let gr = g["runs"].as_array().unwrap();
            assert_eq!(p.runs.len(), gr.len(), "{at}: runs");
            for (k, (r, j)) in p.runs.iter().zip(gr).enumerate() {
                runs_seen += 1;
                let rs: Vec<u64> = r.stretches.iter().map(|&s| s as u64).collect();
                let js: Vec<u64> = j["stretches"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
                assert_eq!(rs, js, "{at}: run {k} stretches");
                let jp = j["pts"].as_array().unwrap();
                assert_eq!(r.pts.len(), jp.len(), "{at}: run {k} points");
                for (a, b) in r.pts.iter().zip(jp) {
                    assert!(pt(*a, b), "{at}: run {k} point {a:?} vs {b}");
                }
                let jz = j["sizes"].as_array().unwrap();
                assert_eq!(r.sizes.len(), jz.len(), "{at}: run {k} pieces");
                for (a, b) in r.sizes.iter().zip(jz) {
                    assert!(size_eq(a, b), "{at}: run {k} size {a:?} vs {b}");
                }
                assert_eq!(r.start.as_ref().map(|l| l.kind.as_str()), j["start"]["kind"].as_str(), "{at}: run {k} start");
                assert_eq!(r.end.as_ref().map(|l| l.kind.as_str()), j["end"]["kind"].as_str(), "{at}: run {k} end");
                let fk: Vec<&str> = r.fittings.iter().map(|f| f.kind.as_str()).collect();
                let jf: Vec<&str> = j["fittings"].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap()).collect();
                assert_eq!(fk, jf, "{at}: run {k} fittings");
                assert_eq!(r.parts.len(), j["parts"].as_array().unwrap().len(), "{at}: run {k} parts");
            }
            // VAV boxes
            let gv = g["vavs"].as_array().unwrap();
            assert_eq!(p.vavs.len(), gv.len());
            for (v, j) in p.vavs.iter().zip(gv) {
                assert_eq!(v.bx.is_some(), !j["box"].is_null(), "{at}: {} box", v.tag);
                if let Some(b) = &v.bx {
                    assert!(close(b.x, &j["box"]["x"]) && close(b.y, &j["box"]["y"]), "{at}: {} box at", v.tag);
                    assert_eq!(b.stretch.map(|s| s as u64), j["box"]["stretch"].as_u64(), "{at}: {} casing", v.tag);
                    assert_eq!(b.at.as_deref(), j["box"]["at"].as_str(), "{at}: {} how placed", v.tag);
                }
                assert_eq!(v.lead.is_some(), j.get("lead").is_some_and(|l| !l.is_null()), "{at}: {} leader", v.tag);
            }
            // what was left out, dampers, keynote tags, units
            assert_eq!(p.not_duct.len(), g["notDuct"].as_array().unwrap().len(), "{at}: left out as not duct");
            assert_eq!(p.marks.len(), g["marks"].as_array().unwrap().len(), "{at}: dampers and access panels");
            assert_eq!(p.keyed.len(), g["keyed"].as_array().unwrap().len(), "{at}: keynote tags");
            assert_eq!(p.equipment.len(), g["equipment"].as_array().unwrap().len(), "{at}: units' tags");
            assert_eq!(p.unit_boxes.len(), g["unitBoxes"].as_array().unwrap().len(), "{at}: units' boxes");
            // devices after the duct reading (turn boxes)
            let gd = g["devices"].as_array().unwrap();
            assert_eq!(p.devices.len(), gd.len());
            for (d, j) in p.devices.iter().zip(gd) {
                assert_eq!(d.turn_box, j["turnBox"].as_bool().unwrap_or(false), "{at}: device turn box");
            }
        }
    }
    assert!(views >= 6 && runs_seen >= 40, "the fixtures were read ({views} views, {runs_seen} runs)");
}
