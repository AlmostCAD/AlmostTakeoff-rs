//! What the Rust engine hands on, read end to end from each made-up fixture PDF (tests/pdf), against what the JS
//! engine hands on from the same PDF (tests/fixtures/<set>.exports.json, written by tools/dump-fixtures.mjs): each
//! plan view's design takeoff, the sheets grouped for AlmostCAD, each sheet's takeoff as sent (sheetDesign then
//! forAlmostcad: a turned sheet with its rotation), the job.json (its date left out) and the CSV, byte for byte.
use almosttakeoff_exports::{designs_of, engine_job, for_almostcad, sheet_design, sheet_groups, takeoff_csv};
use almosttakeoff_pipeline::read_pdf;
use serde_json::Value;

const SETS: &[&str] = &["sample-set", "sample-set-r90", "sample-set-r270", "sample-set-rev", "sample-set-noscale", "sample-set-tbscale", "arch-rcp", "layered", "rules-ducts", "rules-tags", "rules-sched", "rules-pens"];

fn root() -> String {
    format!("{}/../..", env!("CARGO_MANIFEST_DIR"))
}

/// The first place two JSON values differ (numbers within a millionth), or None.
fn differ(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            ((x - y).abs() > 1e-6 * (1.0 + y.abs())).then(|| format!("{at}: {x} vs {y}"))
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{at}: {} items vs {}: {} vs {}", x.len(), y.len(), a, b));
            }
            x.iter().zip(y).enumerate().find_map(|(i, (p, q))| differ(p, q, &format!("{at}[{i}]")))
        }
        (Value::Object(x), Value::Object(y)) => {
            let (kx, ky): (Vec<&String>, Vec<&String>) = (x.keys().collect(), y.keys().collect());
            if kx != ky {
                return Some(format!("{at}: keys {kx:?} vs {ky:?}"));
            }
            x.iter().find_map(|(k, v)| differ(v, &y[k], &format!("{at}.{k}")))
        }
        _ => (a != b).then(|| format!("{at}: {a} vs {b}")),
    }
}

#[test]
fn designs_sheet_takeoffs_job_and_csv_are_the_js_engines() {
    let mut designs_seen = 0;
    for name in SETS {
        let bytes = std::fs::read(format!("{}/tests/pdf/{name}.pdf", root())).unwrap();
        let r = read_pdf(&bytes, None).unwrap();
        let x: Value = serde_json::from_str(&std::fs::read_to_string(format!("{}/tests/fixtures/{name}.exports.json", root())).unwrap()).unwrap();
        let file = x["file"].as_str().unwrap();
        let designs = designs_of(&r, file);
        let jd = x["designs"].as_array().unwrap();
        assert_eq!(designs.len(), jd.len(), "{name}: designs");
        for (k, (d, j)) in designs.iter().zip(jd).enumerate() {
            designs_seen += 1;
            if let Some(e) = differ(d.as_ref().unwrap(), j, &format!("{name} design {k}")) {
                panic!("{e}");
            }
        }
        let groups = sheet_groups(&r.plans);
        let jg = x["groups"].as_array().unwrap();
        assert_eq!(groups.len(), jg.len(), "{name}: sheet groups");
        for (g, j) in groups.iter().zip(jg) {
            assert_eq!(g.plans.iter().map(|&p| p as u64).collect::<Vec<_>>(), j["plans"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect::<Vec<_>>(), "{name}: a sheet's views");
            assert_eq!((g.page as u64, g.ppf), (j["page"].as_u64().unwrap(), j["ppf"].as_f64().unwrap()));
        }
        for (gi, g) in groups.iter().enumerate() {
            let parts: Vec<_> = g.plans.iter().map(|&pi| (&r.plans[pi], designs[pi].as_ref().unwrap())).collect();
            let sd = sheet_design(&parts, file).unwrap();
            if let Some(e) = differ(&sd, &x["sheetDesigns"][gi], &format!("{name} sheet takeoff {gi}")) {
                panic!("{e}");
            }
            let fj = for_almostcad(&sd, &r.air_types);
            if let Some(e) = differ(&fj, &x["forAlmostcad"][gi], &format!("{name} sent to AlmostCAD {gi}")) {
                panic!("{e}");
            }
        }
        let mut job = engine_job(&r, file, "", &designs);
        job["job"]["created"] = Value::String(String::new());
        if let Some(e) = differ(&job, &x["job"], &format!("{name} job.json")) {
            panic!("{e}");
        }
        let csv = takeoff_csv(&r, file, &designs);
        let jcsv = x["csv"].as_str().unwrap();
        if csv != jcsv {
            let line = csv.split("\r\n").zip(jcsv.split("\r\n")).enumerate().find(|(_, (a, b))| a != b);
            panic!("{name}: the CSV differs at {line:?}");
        }
    }
    assert!(designs_seen >= 6, "the fixtures' plan views were handed on ({designs_seen})");
}

#[test]
fn a_sheet_shown_turned_is_placed_on_its_page_with_its_rotation() {
    // (ground truth 14: the takeoff's origin and x axis on the unrotated PDF page)
    for (name, deg) in [("sample-set", None), ("sample-set-r90", Some(90)), ("sample-set-r270", Some(270))] {
        let bytes = std::fs::read(format!("{}/tests/pdf/{name}.pdf", root())).unwrap();
        let r = read_pdf(&bytes, None).unwrap();
        let d = designs_of(&r, "x.pdf")[0].clone().unwrap();
        assert_eq!(d["sheet"]["rotation_deg"].as_u64(), deg, "{name}");
        assert!(d["sheet"]["origin_pt"].is_array());
    }
}
