//! Every field of every plan view the Rust readers give, against the JS engine's (tests/fixtures/<set>.golden.json),
//! not only the fields the golden test names: each value in both is compared, numbers to a millionth of a point, and
//! every difference is listed (a field only one side has is left out: the two keep some working fields of their own).
use almosttakeoff_model::SetPages;
use almosttakeoff_planread::read_plans;
use serde_json::Value;

fn fixture(name: &str, kind: &str) -> String {
    std::fs::read_to_string(format!("{}/../../tests/fixtures/{name}.{kind}.json", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn sets() -> Vec<String> {
    let mut v: Vec<String> = ["sample-set", "sample-set-r90", "sample-set-r270", "sample-set-rev", "sample-set-noscale", "sample-set-tbscale", "arch-rcp", "layered"].iter().map(|s| s.to_string()).collect();
    v.extend(std::fs::read_to_string(format!("{}/../../tests/fixtures/rule-sets.txt", env!("CARGO_MANIFEST_DIR"))).unwrap().split_whitespace().map(String::from));
    v
}

/// JS's own fields the Rust side keeps otherwise (pointers back into the page, working state) and fields only one keeps.
const SKIP: &[&str] = &["word", "cfmWord", "typWord", "words", "line", "lines", "bands", "faces", "rungWalls", "segs", "used", "settled", "symbols", "frame", "index", "view"];

fn diff(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    if out.len() > 400 {
        return;
    }
    match (a, b) {
        // (a shoe: its flare's way, which JS keeps as { flare })
        (Value::Array(_), Value::Object(y)) if y.len() == 1 && y.contains_key("flare") => diff(path, a, &y["flare"], out),
        (Value::Object(x), Value::Object(y)) => {
            if y.contains_key("$word") || y.contains_key("$line") || y.contains_key("$device") {
                return;
            }
            for (k, v) in y {
                if SKIP.contains(&k.as_str()) || k.starts_with('_') {
                    continue;
                }
                if let Some(u) = x.get(k) {
                    diff(&format!("{path}.{k}"), u, v, out);
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                out.push(format!("{path}: {} items vs JS {}", x.len(), y.len()));
                return;
            }
            for (i, (u, v)) in x.iter().zip(y).enumerate() {
                diff(&format!("{path}[{i}]"), u, v, out);
            }
        }
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            if (x - y).abs() > 1e-6 * (1.0 + y.abs()) {
                out.push(format!("{path}: {x} vs JS {y}"));
            }
        }
        // (a field JS leaves null or false the Rust side may leave out of its own default)
        (Value::Null, Value::Bool(false)) | (Value::Bool(false), Value::Null) => {}
        _ => {
            if a != b && !(a.is_null() && (b.as_array().is_some_and(|v| v.is_empty()) || b.as_str() == Some(""))) {
                out.push(format!("{path}: {} vs JS {}", short(a), short(b)));
            }
        }
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 160 { format!("{}...", &s[..160]) } else { s }
}

#[test]
fn every_field_of_every_plan_view_is_the_js_engines() {
    let mut all = Vec::new();
    for name in sets() {
        let set = SetPages::from_json(&fixture(&name, "pages")).unwrap();
        let golden: Value = serde_json::from_str(&fixture(&name, "golden")).unwrap();
        let plans = read_plans(&set);
        for (p, g) in plans.iter().zip(golden["plans"].as_array().unwrap()) {
            let mine = serde_json::to_value(p).unwrap();
            let mut out = Vec::new();
            diff(&format!("{name} {}", p.sheet), &mine, g, &mut out);
            all.extend(out);
        }
    }
    assert!(all.is_empty(), "{} differences:\n{}", all.len(), all.join("\n"));
}
