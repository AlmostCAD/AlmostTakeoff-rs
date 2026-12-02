//! What AlmostTakeoff hands on (exports.js), from a set read end to end (the pipeline crate):
//! - `design_takeoff`: one plan view as the design takeoff AlmostCAD TAKEOFF reads (runs with plan points in feet and a
//!   size per piece, VAV boxes, air devices, rooms, units, schedules; `sheet` placing it on its PDF page, a sheet shown
//!   turned with its rotation);
//! - `sheet_groups` / `sheet_design`: a sheet's views at one scale as one takeoff, and `for_almostcad`: its air devices
//!   joined to its ducts the way TAKEOFF builds them (what the review sends to AlmostCAD and AlmostCAM);
//! - `engine_job`: the whole set as the takeoff engine's job.json v0;
//! - `takeoff_tables` / `takeoff_csv`: the takeoff list as tables and as CSV.
//!
//! The takeoffs are JSON (serde_json values) in the JS engine's own shape: the files AlmostCAD reads.

mod airtype;
mod connect;
mod csv;
mod design;
mod job;
pub mod layout;
mod sheet;

pub use airtype::{air_mount, design_air_type, grille_kind};
pub use connect::{connect_terminals, flex_back, for_almostcad, square_last_leg, RUNOUT_FLEX_FT};
pub use csv::{csv_cell, csv_row, takeoff_csv, takeoff_tables, PLAN_SECTIONS};
pub use design::{design_origin, design_takeoff, not_duct_flags, sheet_placement, square_turns, systems_across_fans, systems_at_fans, tees_at_elbows, view_on_page, DesignOpts};
pub use job::engine_job;
pub use sheet::{look_flag, sheet_design, sheet_groups, SheetGroup};

use almosttakeoff_model::{Pt, Size};
use serde_json::{json, Value};

/// JS Math.round.
pub(crate) fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}
/// To a tenth (exports.js r1).
pub(crate) fn r1(v: f64) -> f64 {
    round(v * 10.0) / 10.0
}
/// To a hundredth (exports.js r2).
pub(crate) fn r2(v: f64) -> f64 {
    round(v * 100.0) / 100.0
}

/// A number as JSON has it from the JS engine: a whole number without a point, no -0, NaN and infinities null.
pub fn num(v: f64) -> Value {
    if !v.is_finite() {
        return Value::Null;
    }
    if v.fract() == 0.0 && v.abs() < 9.0e15 {
        return Value::from(v as i64);
    }
    json!(v)
}
pub(crate) fn opt_num(v: Option<f64>) -> Value {
    v.map(num).unwrap_or(Value::Null)
}
pub(crate) fn pt_v(p: Pt) -> Value {
    Value::Array(vec![num(p[0]), num(p[1])])
}
pub(crate) fn nums(v: &[f64]) -> Value {
    Value::Array(v.iter().map(|x| num(*x)).collect())
}
/// A point of a JSON value.
pub(crate) fn pt_of(v: &Value) -> Option<Pt> {
    Some([v.get(0)?.as_f64()?, v.get(1)?.as_f64()?])
}
pub(crate) fn pts_of(v: &Value) -> Vec<Pt> {
    v.as_array().map(|a| a.iter().filter_map(pt_of).collect()).unwrap_or_default()
}

/// A number as JS writes it in text (String(v)).
pub fn js_num(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.fract() == 0.0 && v.abs() < 1e21 {
        return format!("{}", v as i128);
    }
    format!("{v}")
}

/// A JSON value as JS writes it in a template string (`${v}`): null as "null", a number as String(v).
pub(crate) fn js_text(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => js_num(n.as_f64().unwrap_or(0.0)),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

/// A size as the design takeoff writes it: [w, d] rect, [w, d, 'o'] flat oval, [dia] round.
pub fn size_arr(s: Option<&Size>) -> Value {
    let Some(s) = s else { return Value::Null };
    match s.shape.as_str() {
        "round" => json!([num(s.w)]),
        "oval" => json!([num(s.w.max(s.d)), num(s.w.min(s.d)), "o"]),
        _ => json!([num(s.w), num(s.d)]),
    }
}

/// A JSON value's string, or "".
pub(crate) fn s_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// JS truthiness of a JSON value.
pub(crate) fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// Takes a key out of an object (JS delete).
pub(crate) fn del(v: &mut Value, k: &str) {
    if let Some(o) = v.as_object_mut() {
        o.remove(k);
    }
}

/// The ASCII word characters of JS regular expressions (\w).
pub(crate) fn is_w(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// A word in text as JS's `(^|[^\w-])(WORD)\b(?!-)` finds it (any of `words`, case-insensitive when asked).
pub(crate) fn has_word(text: &str, words: &[&str], nocase: bool) -> bool {
    let t: Vec<char> = if nocase { text.to_uppercase().chars().collect() } else { text.chars().collect() };
    for w in words {
        let wc: Vec<char> = w.chars().collect();
        let n = wc.len();
        if t.len() < n {
            continue;
        }
        for i in 0..=t.len() - n {
            if t[i..i + n] != wc[..] {
                continue;
            }
            let before_ok = i == 0 || !(is_w(t[i - 1]) || t[i - 1] == '-');
            let after = t.get(i + n).copied();
            let boundary = after.is_none_or(|c| !is_w(c));
            if before_ok && boundary && after != Some('-') {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_words_as_js_writes_them() {
        assert_eq!(num(51.0), json!(51));
        assert_eq!(num(-0.0), json!(0));
        assert_eq!(num(f64::NAN), Value::Null);
        assert_eq!(js_num(1.5), "1.5");
        assert_eq!(js_num(150.0), "150");
        assert_eq!(r2(1.005 * 100.0) , 100.5);
        assert!(has_word("24\"x10\" EA DN", &["DN", "DOWN"], true));
        assert!(!has_word("MAKE-UP AIR", &["UP"], true));
        assert!(!has_word("UP-", &["UP"], true));
        assert!(has_word("DUCT UP TO EF-7", &["UP"], true));
    }
}

/// Every plan view's design takeoff, by plan index (what the review starts from).
pub fn designs_of(result: &almosttakeoff_pipeline::SetResult, file: &str) -> Vec<Option<Value>> {
    let o = DesignOpts { file: file.into(), ..Default::default() };
    result.plans.iter().map(|p| Some(design_takeoff(result, p, &o))).collect()
}

/// Each sheet's takeoff (one per sheet and scale) as AlmostCAD reads it: its views' designs put together, its air
/// devices joined to its ducts (sheet_design, then for_almostcad).
pub fn sheet_takeoffs(result: &almosttakeoff_pipeline::SetResult, designs: &[Option<Value>], file: &str) -> Vec<Option<Value>> {
    sheet_groups(&result.plans)
        .iter()
        .map(|g| {
            let parts: Vec<(&almosttakeoff_planread::PlanView, &Value)> = g.plans.iter().filter_map(|&pi| designs.get(pi).and_then(|d| d.as_ref()).map(|d| (&result.plans[pi], d))).collect();
            sheet_design(&parts, file).map(|d| for_almostcad(&d, &result.air_types))
        })
        .collect()
}
