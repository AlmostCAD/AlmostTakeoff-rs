//! What `send` to takeoff writes is what the new AlmostCAD's takeoff.import reads (its shape kept in
//! tests/contracts/almostcad-takeoff-import.json): every sheet takeoff of every made-up fixture set, read the way the
//! importer reads it, builds each run - two or more points in feet, a size per segment in inches ([w, d] or [dia],
//! numbers only), all round or all rectangular, heights in feet or none, a tap naming a run that is there.
use almosttakeoff_exports::{designs_of, sheet_takeoffs};
use almosttakeoff_pipeline::read_pdf;
use serde_json::Value;

const SETS: &[&str] = &["sample-set", "sample-set-r90", "sample-set-r270", "sample-set-rev", "sample-set-noscale", "sample-set-tbscale", "arch-rcp", "layered", "rules-ducts", "rules-tags", "rules-sched", "rules-pens"];

fn root() -> String {
    format!("{}/../..", env!("CARGO_MANIFEST_DIR"))
}

/// The designs a takeoff file gives the importer: its design arrays by the names it looks for, else the file itself
/// when it has runs.
fn designs_in(v: &Value, names: &[String]) -> Vec<Value> {
    names.iter().find_map(|k| v.get(k).and_then(Value::as_array).filter(|a| !a.is_empty()).cloned()).or_else(|| v.get("runs").map(|_| vec![v.clone()])).unwrap_or_default()
}

/// Why the importer would not build each run of a design as AlmostTakeoff meant it (none: all is read as meant).
fn problems(d: &Value) -> Vec<String> {
    let mut out = vec![];
    let runs = d["runs"].as_array().cloned().unwrap_or_default();
    let ids: Vec<&str> = runs.iter().filter_map(|r| r["id"].as_str()).collect();
    for r in &runs {
        let id = r["id"].as_str().unwrap_or("run");
        let pts = r["pts"].as_array().cloned().unwrap_or_default();
        let good_pts = pts.iter().all(|p| p.as_array().is_some_and(|a| a.len() >= 2 && a[0].is_number() && a[1].is_number()));
        if pts.len() < 2 || !good_pts {
            out.push(format!("{id}: points"));
            continue;
        }
        let sizes = r["sizes"].as_array().cloned().unwrap_or_default();
        if sizes.len() != pts.len() - 1 {
            out.push(format!("{id}: {} sizes for {} segments", sizes.len(), pts.len() - 1));
        }
        for s in &sizes {
            let a = s.as_array().cloned().unwrap_or_default();
            let nums = a.iter().filter(|x| x.is_number()).count();
            if nums == 0 || nums > 2 {
                out.push(format!("{id}: size {s} is no [w, d] or [dia]"));
            } else if nums != a.len() {
                out.push(format!("{id}: size {s} carries more than numbers (a flat oval is read as rectangular)"));
            }
        }
        let round: Vec<bool> = sizes.iter().map(|s| s.as_array().map(|a| a.iter().filter(|x| x.is_number()).count() == 1).unwrap_or(false)).collect();
        if round.iter().any(|r| *r != round[0]) {
            out.push(format!("{id}: round and rectangular in one run"));
        }
        if let Some(zs) = r.get("zs").and_then(Value::as_array) {
            if !zs.iter().all(Value::is_number) {
                out.push(format!("{id}: heights"));
            }
        }
        for end in ["start", "end"] {
            if r[end]["k"] == "tap" && !r[end]["on"].as_str().is_some_and(|on| ids.contains(&on)) {
                out.push(format!("{id}: its {end} taps a run the takeoff does not hold"));
            }
        }
    }
    out
}

#[test]
fn every_sheet_takeoff_sent_is_read_by_the_importer_as_meant() {
    let contract: Value = serde_json::from_str(&std::fs::read_to_string(format!("{}/tests/contracts/almostcad-takeoff-import.json", root())).unwrap()).unwrap();
    let names: Vec<String> = contract["designs_from"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    let mut runs = 0;
    for name in SETS {
        let r = read_pdf(&std::fs::read(format!("{}/tests/pdf/{name}.pdf", root())).unwrap(), None).unwrap();
        let designs = designs_of(&r, &format!("{name}.pdf"));
        for sent in sheet_takeoffs(&r, &designs, &format!("{name}.pdf")).into_iter().flatten() {
            // (the file send writes is one design: the importer reads it as itself)
            let got = designs_in(&sent, &names);
            assert_eq!(got.len(), 1, "{name}: one design");
            assert_eq!(got[0], sent);
            assert!(problems(&got[0]).is_empty(), "{name}: {:?}", problems(&got[0]));
            runs += got[0]["runs"].as_array().unwrap().len();
        }
    }
    assert!(runs >= 40, "the fixtures' runs were sent ({runs})");
}

#[test]
fn the_check_finds_what_the_importer_would_read_otherwise() {
    let bad: Value = serde_json::json!({ "runs": [
        { "id": "SA-1", "pts": [[0, 0], [10, 0], [10, 5]], "sizes": [[12, 10], [8]], "start": { "k": "tap", "on": "SA-9" } },
        { "id": "SA-2", "pts": [[0, 0]], "sizes": [[8]] },
        { "id": "SA-3", "pts": [[0, 0], [4, 0]], "sizes": [[24, 12, "o"]] },
    ] });
    let p = problems(&bad);
    assert!(p.iter().any(|x| x.contains("round and rectangular")));
    assert!(p.iter().any(|x| x.contains("taps a run the takeoff does not hold")));
    assert!(p.iter().any(|x| x.starts_with("SA-2: points")));
    assert!(p.iter().any(|x| x.contains("flat oval")));
}
