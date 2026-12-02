//! A value typed into a cell, checked as the engine checks what it reads (model.js fieldError, sizeArrOf, runSizesFrom,
//! systemOf): a number, a size, a run's sizes along it, a system, a type letter on the air device schedule.

use crate::model::{Field, FieldType, Row};
use almosttakeoff_schedules::schedules::{cell_error, num_of};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub const SYSTEMS: [&str; 5] = ["SA", "RA", "EA", "OA", "TA"];

static RECT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^(\d+(?:\.\d+)?)\s*"?\s*[X×*]\s*(\d+(?:\.\d+)?)\s*"?\s*(FO|OVAL)?$"#).unwrap());
static ROUND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^(\d+(?:\.\d+)?)\s*"?\s*(?:Ø|DIA\.?|ROUND|RD)?$"#).unwrap());

fn n(v: f64) -> Value {
    almosttakeoff_exports::num(v)
}

/// A size typed ("12x10", "12 x 10", "12×10", "10Ø", "10 dia", "24x12 FO") as a design size array, or None.
pub fn size_arr_of(text: &str) -> Option<Value> {
    let t = text.trim().to_uppercase().replace(['“', '”', '″'], "\"");
    if t.is_empty() {
        return None;
    }
    if let Some(m) = RECT.captures(&t) {
        let (w, d): (f64, f64) = (m[1].parse().ok()?, m[2].parse().ok()?);
        if !(w > 0.0 && d > 0.0) {
            return None;
        }
        return Some(if m.get(3).is_some() { json!([n(w.max(d)), n(w.min(d)), "o"]) } else { json!([n(w), n(d)]) });
    }
    let m = ROUND.captures(&t)?;
    let v: f64 = m[1].parse().ok()?;
    (v > 0.0).then(|| json!([n(v)]))
}

/// Groups of equal sizes along a run: (from, to) piece indexes.
fn size_groups(sizes: &[Value]) -> Vec<(usize, usize)> {
    let mut g: Vec<(usize, usize)> = vec![];
    for (i, s) in sizes.iter().enumerate() {
        match g.last_mut() {
            Some(last) if sizes[last.0] == *s => last.1 = i,
            _ => g.push((i, i)),
        }
    }
    g
}

/// A run's new sizes from the text typed: one size for the whole run, one per change along it, or one per piece. ->
/// the sizes, or what is wrong.
pub fn run_sizes_from(text: &str, sizes: &[Value]) -> Result<Vec<Value>, String> {
    let parts: Vec<&str> = text.split(['>', '→', ',']).map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Err("Type a size, e.g. 12x10 or 10Ø".into());
    }
    let mut arrs = vec![];
    for p in &parts {
        match size_arr_of(p) {
            Some(a) => arrs.push(a),
            None => return Err(format!("\"{p}\" is not a size (write 12x10, 10Ø or 24x12 FO)")),
        }
    }
    let n = sizes.len();
    if arrs.len() == 1 {
        return Ok(vec![arrs[0].clone(); n]);
    }
    let groups = size_groups(sizes);
    if arrs.len() == groups.len() {
        let mut out = sizes.to_vec();
        for (k, (from, to)) in groups.iter().enumerate() {
            for v in out.iter_mut().take(to + 1).skip(*from) {
                *v = arrs[k].clone();
            }
        }
        return Ok(out);
    }
    if arrs.len() == n {
        return Ok(arrs);
    }
    if groups.len() == 1 && n == 1 {
        return Err("This run is one size: type one size, e.g. 14x10".into());
    }
    Err(format!(
        "This run has {} along it: type one size for all of it{}{}",
        if groups.len() == 1 { "one size".to_string() } else { format!("{} sizes", groups.len()) },
        if groups.len() > 1 { format!(", or {} (one per change)", groups.len()) } else { String::new() },
        if n != groups.len() { format!(", or {n} (one per piece)") } else { String::new() }
    ))
}

/// A system from words an AI may use ("supply" is SA).
pub fn system_of(text: &str) -> Option<&'static str> {
    let t = text.trim().to_uppercase();
    if let Some(s) = SYSTEMS.iter().find(|s| **s == t) {
        return Some(s);
    }
    for (w, s) in [("SUPPLY", "SA"), ("RETURN", "RA"), ("EXHAUST", "EA"), ("OUTSIDE", "OA"), ("OUTDOOR", "OA"), ("TRANSFER", "TA")] {
        if t.contains(w) {
            return Some(s);
        }
    }
    None
}

/// What is wrong with a value typed for a field (None when it is fine). letters: the set's air device types.
pub fn field_error(f: &Field, text: &str, row: &Row, letters: &[String]) -> Option<String> {
    let t = text.trim();
    if let Some(rule) = &f.rule {
        if let Some(e) = cell_error(rule, t, &f.label) {
            return Some(e);
        }
    }
    if f.ty == FieldType::Num && !t.is_empty() && t != "-" && t != "--" {
        let parts: Vec<Option<f64>> = t.split('/').map(num_of).collect();
        if parts.iter().any(|v| v.is_none()) {
            return Some(format!("{}: \"{t}\" is not a number", f.label));
        }
        if parts.iter().any(|v| v.unwrap() < 0.0) {
            return Some(format!("{}: {t} is below zero", f.label));
        }
    }
    if f.ty == FieldType::Letter && !t.is_empty() && !letters.is_empty() && !letters.iter().any(|l| *l == t.to_uppercase()) {
        let mut ls = letters.to_vec();
        ls.sort();
        return Some(format!("{}: \"{t}\" is on no air device schedule of the set ({})", f.label, ls.join(", ")));
    }
    if f.ty == FieldType::Size && !t.is_empty() && f.rule.is_none() && size_arr_of(t).is_none() {
        return Some(format!("{}: \"{t}\" is not a size (write 24 x 24, 8\" DIA or 10Ø)", f.label));
    }
    if f.ty == FieldType::Sizes {
        if let Err(e) = run_sizes_from(t, row.sizes.as_deref().unwrap_or(&[])) {
            return Some(e);
        }
    }
    if f.ty == FieldType::Char && t.is_empty() {
        return Some("Type the character it is".into());
    }
    if f.ty == FieldType::Char && t.chars().count() > 2 {
        return Some("Type the one character it is (or two, for a ligature)".into());
    }
    None
}

/// The cells an AI's values make of a row, and what was refused (with why) (app.js aiCells).
pub fn ai_cells(row: &Row, values: &BTreeMap<String, String>, letters: &[String]) -> (BTreeMap<String, String>, Vec<String>) {
    let (mut cells, mut left) = (BTreeMap::new(), vec![]);
    for f in &row.fields {
        let mut v = values.get(&f.key).map(|s| s.trim().to_string()).unwrap_or_default();
        if v.is_empty() {
            continue;
        }
        if f.ty == FieldType::Sys {
            match system_of(&v) {
                Some(s) => {
                    cells.insert(f.key.clone(), s.to_string());
                }
                None => left.push(format!("{}: \"{v}\" is no system", f.label)),
            }
            continue;
        }
        if f.ty == FieldType::Char {
            v = v.chars().take(2).collect();
        }
        match field_error(f, &v, row, letters) {
            Some(e) => left.push(e),
            None => {
                cells.insert(f.key.clone(), v);
            }
        }
    }
    (cells, left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_typed_the_ways_the_shop_writes_them() {
        assert_eq!(size_arr_of("12x10"), Some(json!([12, 10])));
        assert_eq!(size_arr_of("12\" x 10\""), Some(json!([12, 10])));
        assert_eq!(size_arr_of("10Ø"), Some(json!([10])));
        assert_eq!(size_arr_of("8 dia"), Some(json!([8])));
        assert_eq!(size_arr_of("12x24 FO"), Some(json!([24, 12, "o"])));
        assert_eq!(size_arr_of("-12x10"), None);
        assert_eq!(size_arr_of("12x10x8"), None);
    }

    #[test]
    fn a_runs_sizes_one_for_all_one_per_change_or_one_per_piece() {
        let s = vec![json!([12, 10]), json!([12, 10]), json!([8])];
        assert_eq!(run_sizes_from("14x10", &s).unwrap(), vec![json!([14, 10]); 3]);
        assert_eq!(run_sizes_from("14x10 > 10Ø", &s).unwrap(), vec![json!([14, 10]), json!([14, 10]), json!([10])]);
        assert_eq!(run_sizes_from("14x10, 12x10, 6Ø", &s).unwrap(), vec![json!([14, 10]), json!([12, 10]), json!([6])]);
        assert!(run_sizes_from("plenty", &s).unwrap_err().contains("is not a size"));
        assert!(run_sizes_from("1x1 > 2x2 > 3x3 > 4x4", &s).unwrap_err().contains("2 sizes along it"));
    }

    #[test]
    fn systems_in_the_words_an_ai_may_use() {
        assert_eq!(system_of("supply air"), Some("SA"));
        assert_eq!(system_of("ea"), Some("EA"));
        assert_eq!(system_of("outdoor"), Some("OA"));
        assert_eq!(system_of("steam"), None);
    }
}
