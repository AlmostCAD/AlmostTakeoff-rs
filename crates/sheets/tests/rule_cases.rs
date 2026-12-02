//! The sheet index's rules (sheets.js kindOf, scaleOf, readSheet) held to the JS engine call by call
//! (tests/fixtures/rules/sheets.json, recorded while the JS engine's own unit tests ran on made-up sheets).
#[path = "../../../tests/rule_cases_common.rs"]
mod common;

use almosttakeoff_model::{Line, Pg, Word};
use almosttakeoff_sheets::{kind_of, read_sheet, scale_of};
use common::*;
use serde_json::{json, Value};

/// JS lines (their word objects) as the port's (indices into the words).
fn lines_in(all: &mut Vec<Word>, v: &Value) -> Vec<Line> {
    let mut out = vec![];
    for l in v.as_array().into_iter().flatten() {
        let mut o = l.as_object().unwrap().clone();
        let ws = o.remove("words").and_then(|w| w.as_array().cloned()).unwrap_or_default();
        let mut line: Line = de(&Value::Object(o));
        line.words = ws
            .iter()
            .filter(|w| !w.is_null())
            .map(|w| {
                let w: Word = de(w);
                all.iter().position(|x| *x == w).unwrap_or_else(|| {
                    all.push(w);
                    all.len() - 1
                })
            })
            .collect();
        out.push(line);
    }
    out
}

#[test]
fn every_sheet_index_rule_call_gives_what_the_js_engine_gave() {
    let mut t = Tally::default();
    let s = cases("sheets");
    go(&mut t, &s, "kindOf", &[], |c| Some((json!(kind_of(c.args[0].as_str()?, c.args.get(1).and_then(|v| v.as_str()).unwrap_or(""))), c.out.clone())));
    go(&mut t, &s, "scaleOf", &[], |c| Some((scale_of(c.args[0].as_str()?).map(|x| json!({ "text": x.text, "ptPerFt": x.pt_per_ft })).unwrap_or(Value::Null), c.out.clone())));
    go(&mut t, &s, "readSheet", &["line", "lines"], |c| {
        let pg: Pg = de(&c.args[0]);
        let mut words: Vec<Word> = de_or(&c.args[1]["words"]);
        let lines = lines_in(&mut words, &c.args[1]["lines"]);
        Some((json(&read_sheet(&pg, &words, &lines)), c.out.clone()))
    });
    t.finish(40);
}
