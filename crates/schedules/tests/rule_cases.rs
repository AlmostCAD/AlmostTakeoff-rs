//! The schedule readers' small rules (schedules.js numOf, sizeOf, scheduleKind) held to the JS engine call by call
//! (tests/fixtures/rules/schedules.json, recorded while the JS engine's own unit tests ran).
#[path = "../../../tests/rule_cases_common.rs"]
mod common;

use almosttakeoff_schedules::schedules::{num_of, schedule_kind, size_of};
use common::*;
use serde_json::json;

#[test]
fn every_schedule_rule_call_gives_what_the_js_engine_gave() {
    let mut t = Tally::default();
    let s = cases("schedules");
    go(&mut t, &s, "numOf", &[], |c| Some((json!(num_of(c.args[0].as_str()?)), c.out.clone())));
    go(&mut t, &s, "sizeOf", &[], |c| Some((json!(size_of(c.args[0].as_str()?)), c.out.clone())));
    go(&mut t, &s, "scheduleKind", &[], |c| Some((json!(schedule_kind(c.args[0].as_str()?)), c.out.clone())));
    t.finish(40);
}
