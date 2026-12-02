//! Compare With Earlier Set: what changed between a made-up set and its revision (and back, and between unlike
//! sets, and a set with itself) - the sheets, the schedules' rows and cells, each plan view's duct lines, VAV boxes
//! and air devices matched by place - the Changes list the review screen builds from it (each row's id, words and
//! place) and Export Changes CSV's text. The answers are the classic's own (tests/fixtures/compare-walk.json:
//! tools/compare-walk.mjs runs engine/compare.js compareSets and changesCsv, and ui/model.js changesList).
use almosttakeoff_review::compare::{changes_csv, changes_list, compare_sets};
use almosttakeoff_review::read_file;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn close(a: f64, b: &Value) -> bool {
    b.as_f64().is_some_and(|b| (a - b).abs() < 1e-6)
}

#[test]
fn an_earlier_set_compared_with_its_revision_says_what_the_classic_says() {
    let g: Value = serde_json::from_str(&std::fs::read_to_string(root().join("tests/fixtures/compare-walk.json")).unwrap()).unwrap();
    let mut sets = HashMap::new();
    let mut read = |name: &str| sets.entry(name.to_string()).or_insert_with(|| read_file(&root().join(format!("tests/pdf/{name}.pdf"))).unwrap()).clone();
    let mut seen = 0;
    for p in g["pairs"].as_array().unwrap() {
        let (a, b) = (p["before"].as_str().unwrap(), p["after"].as_str().unwrap());
        let (before, after) = (read(a), read(b));
        let (changes, counts) = compare_sets(&before, &after);
        let at = format!("{a} -> {b}");
        let gc = p["changes"].as_array().unwrap();
        let words = |v: &[almosttakeoff_review::compare::Change]| v.iter().map(|c| format!("{} {} {}", c.group, c.kind, c.what)).collect::<Vec<_>>();
        assert_eq!(words(&changes), gc.iter().map(|c| format!("{} {} {}", c["group"].as_str().unwrap(), c["kind"].as_str().unwrap(), c["what"].as_str().unwrap())).collect::<Vec<_>>(), "{at}: the changes");
        for (c, j) in changes.iter().zip(gc) {
            assert_eq!((c.id.as_str(), c.sheet.as_str(), c.page.map(|n| n as u64), c.old, c.view.as_str()), (j["id"].as_str().unwrap(), j["sheet"].as_str().unwrap(), j["page"].as_u64(), j["old"].as_bool().unwrap(), j["view"].as_str().unwrap()), "{at}: {}", c.what);
            match c.bx {
                None => assert!(j["box"].is_null(), "{at}: {} has no box", c.what),
                Some(bx) => assert!((0..4).all(|i| close(bx[i], &j["box"][i])), "{at}: {} at {bx:?} vs {}", c.what, j["box"]),
            }
            seen += 1;
        }
        let k = &p["counts"];
        assert_eq!([counts.added, counts.removed, counts.resized, counts.changed, counts.moved], ["added", "removed", "resized", "changed", "moved"].map(|x| k[x].as_u64().unwrap() as usize), "{at}: counts");
        // the Changes list and the CSV
        let list = changes_list(&changes, &format!("{a}.pdf"));
        let gl = &p["list"];
        assert_eq!(list.title, gl["title"].as_str().unwrap());
        assert_eq!(list.page.map(|n| n as u64), gl["page"].as_u64());
        assert_eq!(list.sheets, gl["sheets"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect::<Vec<_>>());
        for (r, j) in list.rows.iter().zip(gl["rows"].as_array().unwrap()) {
            assert_eq!((r.id.as_str(), r.label.as_str(), r.page.map(|n| n as u64), r.where_.as_str()), (j["id"].as_str().unwrap(), j["label"].as_str().unwrap(), j["page"].as_u64(), j["where"].as_str().unwrap()), "{at}: a Changes row");
            let jc: std::collections::BTreeMap<String, String> = j["cells"].as_object().unwrap().iter().map(|(x, y)| (x.clone(), y.as_str().unwrap().to_string())).collect();
            assert_eq!(r.cells, jc);
        }
        assert_eq!(list.rows.len(), gl["rows"].as_array().unwrap().len());
        assert_eq!(changes_csv(&changes), p["csv"].as_str().unwrap(), "{at}: the CSV");
    }
    assert!(seen >= 20, "every pair compared ({seen} changes)");
}
