//! Every dumped fixture page reads into the model, and the air device types drawn from its schedules here are the JS
//! engine's.
use almosttakeoff_model::{air_types_of, AirType, SetPages};
use std::collections::BTreeMap;

const SETS: &[&str] = &["sample-set", "sample-set-r90", "sample-set-r270", "sample-set-rev", "sample-set-noscale", "sample-set-tbscale", "arch-rcp", "layered", "rules-ducts", "rules-tags", "rules-sched", "rules-pens"];

fn fixture(name: &str, kind: &str) -> String {
    let p = format!("{}/../../tests/fixtures/{name}.{kind}.json", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

#[test]
fn every_fixture_reads_and_its_air_types_are_the_js_engines() {
    for name in SETS {
        let set = SetPages::from_json(&fixture(name, "pages")).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(set.pages.len(), set.page_count, "{name}: every page dumped");
        for p in &set.pages {
            for l in &p.lines {
                assert!(l.words.iter().all(|&i| i < p.words.len()), "{name} p{}: a line's words are the page's", p.n);
            }
            for s in &p.pg.segs {
                assert!(s.p < p.pg.paths.len(), "{name} p{}: every drawn segment has its path", p.n);
            }
        }
        let golden: serde_json::Value = serde_json::from_str(&fixture(name, "golden")).unwrap();
        let js: BTreeMap<String, AirType> = serde_json::from_value(golden["airTypes"].clone()).unwrap();
        assert_eq!(air_types_of(&set.schedules), js, "{name}: air types");
        assert_eq!(set.air_types, js, "{name}: the dump's own air types");
        // round trip: what the model writes reads back the same
        let again = SetPages::from_json(&serde_json::to_string(&set).unwrap()).unwrap();
        assert_eq!(again, set, "{name}: round trip");
    }
}

#[test]
fn a_turned_set_reads_in_the_shown_frame() {
    let flat = SetPages::from_json(&fixture("sample-set", "pages")).unwrap();
    let r90 = SetPages::from_json(&fixture("sample-set-r90", "pages")).unwrap();
    let (a, b) = (flat.page(2).unwrap(), r90.page(2).unwrap());
    assert_eq!(b.pg.rotate, 90.0);
    // the shown sheet is the same size either way; the PDF's own box is turned
    assert!((a.pg.view[2] - b.pg.view[2]).abs() < 1.0 && (a.pg.view[3] - b.pg.view[3]).abs() < 1.0);
    assert!((b.pg.user_view[2] - b.pg.view[3]).abs() < 1.0, "the PDF page is portrait under a landscape sheet");
    assert_eq!(a.sheet.number, b.sheet.number);
}
