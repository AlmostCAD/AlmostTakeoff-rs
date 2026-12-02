//! A view's crop (index.js cropEdges) held to the JS engine call by call (tests/fixtures/rules/index.json).
#[path = "../../../tests/rule_cases_common.rs"]
mod common;

use almosttakeoff_model::Seg;
use almosttakeoff_planread::crop_edges;
use common::*;
use serde_json::json;

#[test]
fn every_crop_rule_call_gives_what_the_js_engine_gave() {
    let mut t = Tally::default();
    let s = cases("index");
    go(&mut t, &s, "cropEdges", &[], |c| {
        let segs: Vec<Seg> = de(&c.args[0]);
        let duct: Vec<Seg> = de_or(&c.args[2]);
        Some((json!(crop_edges(&segs, rect(&c.args[1]), &duct)), c.out.clone()))
    });
    t.finish(3);
}
