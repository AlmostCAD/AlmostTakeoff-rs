//! The notes' duct spec (spec.js ductSpec) held to the JS engine call by call (tests/fixtures/rules/spec.json).
#[path = "../../../tests/rule_cases_common.rs"]
mod common;

use almosttakeoff_pipeline::duct_spec;
use common::*;

#[test]
fn every_spec_rule_call_gives_what_the_js_engine_gave() {
    let mut t = Tally::default();
    let s = cases("spec");
    go(&mut t, &s, "ductSpec", &[], |c| {
        let texts: Vec<String> = de(&c.args[0]);
        Some((json(&duct_spec(&texts)), c.out.clone()))
    });
    t.finish(3);
}
