//! Shared by the crates' rule_cases tests: the calls the JS engine made while its own unit tests ran (made-up geometry,
//! tests/fixtures/rules/<module>.json, gathered by tools/rule-cases.mjs), read back, and a field-by-field comparison
//! of what the Rust port gives with what the JS engine gave.
#![allow(dead_code)]
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// One recorded call: the JS test file it came from, its arguments as handed in, what it returned, its arguments after.
pub struct Case {
    pub test: String,
    pub args: Vec<Value>,
    pub out: Value,
    pub after: Option<Vec<Value>>,
    /// Some argument is a function the JS test handed in (it cannot be handed to the Rust port as it is).
    pub fns: bool,
    /// What such a function gave where the call uses it (null when not recorded).
    pub ev: Value,
}

/// The recorded calls of one JS module, by function.
pub fn cases(module: &str) -> Map<String, Value> {
    let p = format!("{}/../../tests/fixtures/rules/{module}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

pub fn of(all: &Map<String, Value>, f: &str) -> Vec<Case> {
    all.get(f)
        .and_then(|v| v.as_array())
        .map(|v| {
            v.iter()
                .map(|c| Case {
                    test: c["test"].as_str().unwrap_or("").to_string(),
                    args: c["args"].as_array().unwrap().iter().map(plain).collect(),
                    out: plain(&c["out"]),
                    after: c["after"].as_array().map(|a| a.iter().map(plain).collect()),
                    fns: has_fn(&c["args"]),
                    ev: c.get("eval").cloned().unwrap_or(Value::Null),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The recording's markers back to plain JSON: undefined and functions and grid indexes as null, a Map as its pairs,
/// a Set as its items, a class instance as its fields, NaN / Infinity as null.
pub fn plain(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            if o.contains_key("__u") || o.contains_key("__fn") || o.contains_key("__index") || o.contains_key("__num") || o.contains_key("__cycle") || o.contains_key("__weak") {
                return Value::Null;
            }
            if let Some(m) = o.get("__map") {
                return Value::Array(m.as_array().unwrap().iter().map(plain).collect());
            }
            if let Some(s) = o.get("__set") {
                return Value::Array(s.as_array().unwrap().iter().map(plain).collect());
            }
            Value::Object(o.iter().filter(|(k, _)| k.as_str() != "__class").map(|(k, v)| (k.clone(), plain(v))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(plain).collect()),
        _ => v.clone(),
    }
}

/// Is an argument a function the JS test handed in (not a default)? Such a case is not replayed.
pub fn has_fn(raw: &Value) -> bool {
    match raw {
        Value::Object(o) => o.contains_key("__fn") || o.values().any(has_fn),
        Value::Array(a) => a.iter().any(has_fn),
        _ => false,
    }
}

pub fn de<T: DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{e}: {}", short(v)))
}
pub fn de_or<T: DeserializeOwned + Default>(v: &Value) -> T {
    if v.is_null() {
        T::default()
    } else {
        de(v)
    }
}
pub fn f(v: &Value, d: f64) -> f64 {
    v.as_f64().unwrap_or(d)
}
pub fn pt(v: &Value) -> [f64; 2] {
    [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()]
}
pub fn opt_pt(v: &Value) -> Option<[f64; 2]> {
    v.as_array().filter(|a| a.len() == 2).map(|_| pt(v))
}
pub fn rect(v: &Value) -> [f64; 4] {
    [v[0].as_f64().unwrap(), v[1].as_f64().unwrap(), v[2].as_f64().unwrap(), v[3].as_f64().unwrap()]
}

pub fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 200 {
        format!("{}...", &s[..200])
    } else {
        s
    }
}

/// Every difference between what Rust gave (a) and JS gave (b): the fields both have, numbers to a millionth.
pub fn diff(path: &str, a: &Value, b: &Value, skip: &[&str], out: &mut Vec<String>) {
    if out.len() > 40 {
        return;
    }
    match (a, b) {
        // (a shoe: its flare's way, which JS keeps as { flare })
        (Value::Array(_), Value::Object(y)) if y.len() == 1 && y.contains_key("flare") => diff(path, a, &y["flare"], skip, out),
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in y {
                if skip.contains(&k.as_str()) || k.starts_with('_') {
                    continue;
                }
                if let Some(u) = x.get(k) {
                    diff(&format!("{path}.{k}"), u, v, skip, out);
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                out.push(format!("{path}: {} items vs JS {}  [{} vs JS {}]", x.len(), y.len(), short(a), short(b)));
                return;
            }
            for (i, (u, v)) in x.iter().zip(y).enumerate() {
                diff(&format!("{path}[{i}]"), u, v, skip, out);
            }
        }
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            if (x - y).abs() > 1e-6 * (1.0 + y.abs()) {
                out.push(format!("{path}: {x} vs JS {y}"));
            }
        }
        (Value::Null, Value::Bool(false)) | (Value::Bool(false), Value::Null) => {}
        _ => {
            if a != b && !(a.is_null() && (b.as_array().is_some_and(|v| v.is_empty()) || b.as_str() == Some(""))) && !(b.is_null() && a.as_array().is_some_and(|v| v.is_empty())) {
                out.push(format!("{path}: {} vs JS {}", short(a), short(b)));
            }
        }
    }
}

/// The tally of one function's cases: how many ran, were left out (an argument Rust cannot be handed), differed.
#[derive(Default)]
pub struct Tally {
    pub lines: Vec<String>,
    pub ran: usize,
    pub skipped: usize,
    pub failed: Vec<String>,
}

impl Tally {
    pub fn check(&mut self, f: &str, k: usize, c: &Case, mine: &Value, theirs: &Value, skip: &[&str]) {
        self.ran += 1;
        let mut out = vec![];
        diff(&format!("{f}#{k} ({})", c.test), mine, theirs, skip, &mut out);
        self.failed.extend(out);
    }
    pub fn line(&mut self, f: &str, ran: usize, skipped: usize) {
        self.lines.push(format!("{f}: {ran} ran, {skipped} left out"));
    }
    /// Fails with every difference; prints what ran.
    pub fn finish(self, min_ran: usize) {
        println!("{}", self.lines.join("\n"));
        assert!(self.failed.is_empty(), "{} differences from the JS engine:\n{}", self.failed.len(), self.failed.join("\n"));
        assert!(self.ran >= min_ran, "only {} cases ran", self.ran);
    }
}

/// A JS object as a plain JSON object (the Rust side serialized), for diff.
pub fn json<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap()
}

pub fn obj(v: &Value) -> &Map<String, Value> {
    v.as_object().unwrap()
}

/// Replays one function's cases: `run` gives (what Rust gave, what JS gave) or None when the case cannot be handed to
/// the Rust port; a panic in the port is a difference.
pub fn go(t: &mut Tally, all: &Map<String, Value>, name: &str, skip: &[&str], run: impl Fn(&Case) -> Option<(Value, Value)>) {
    let (mut ran, mut left) = (0, 0);
    for (k, c) in of(all, name).iter().enumerate() {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(c))) {
            Ok(Some((mine, theirs))) => {
                ran += 1;
                t.check(name, k, c, &mine, &theirs, skip);
            }
            Ok(None) => left += 1,
            Err(e) => {
                ran += 1;
                t.ran += 1;
                let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                t.failed.push(format!("{name}#{k} ({}): the port panicked: {msg}", c.test));
            }
        }
    }
    t.skipped += left;
    t.line(name, ran, left);
}
