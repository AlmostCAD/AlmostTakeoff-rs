//! Lengths and duct sizes as the shop writes them: feet and inches (23'-4"), 12×10, 10Ø, 24×12 FO.

use serde_json::Value;

/// Feet and inches to the nearest inch: 23'-4".
pub fn feet_inches(ft: f64) -> String {
    let inch = (ft.max(0.0) * 12.0).round() as i64;
    format!("{}'-{}\"", inch / 12, inch % 12)
}

/// A length in PDF points at a scale (points per foot) in feet and inches.
pub fn points_feet(pt: f64, pt_per_ft: f64) -> Option<String> {
    (pt_per_ft > 0.0).then(|| feet_inches(pt / pt_per_ft))
}

fn n(v: &Value) -> String {
    match v.as_f64() {
        Some(x) if x.fract() == 0.0 => format!("{}", x as i64),
        Some(x) => format!("{x}"),
        None => v.as_str().unwrap_or("").to_string(),
    }
}

/// A design size ([w, d] / [dia] / [w, d, 'o']) as the shop writes it.
pub fn size_words(a: &Value) -> String {
    let Some(a) = a.as_array() else { return String::new() };
    match a.len() {
        0 => String::new(),
        1 => format!("{}Ø", n(&a[0])),
        _ => format!("{}×{}{}", n(&a[0]), n(&a[1]), if a.get(2).and_then(Value::as_str) == Some("o") { " FO" } else { "" }),
    }
}

/// A run's sizes, one entry per change along it: "12×10 > 10×8 > 8Ø".
pub fn sizes_words(sizes: &[Value]) -> String {
    let mut out: Vec<String> = vec![];
    for s in sizes {
        let w = size_words(s);
        if !w.is_empty() && out.last() != Some(&w) {
            out.push(w);
        }
    }
    out.join(" > ")
}

/// A size typed by hand ("12x10", "12 x 10", "12×10", 12"x10", "10Ø", "10 dia", "24x12 FO") as [w, d] / [dia] /
/// [w, d, oval], or None. The whole text must be the size.
pub fn size_arr_of(text: &str) -> Option<(f64, Option<f64>, bool)> {
    let t = text.trim().to_uppercase().replace(['“', '”', '″'], "\"");
    if t.is_empty() {
        return None;
    }
    let num = |s: &str| s.trim().trim_end_matches('"').trim().parse::<f64>().ok().filter(|v| *v > 0.0);
    if let Some((a, b)) = t.split_once(['X', '×', '*']) {
        let (b, oval) = match b.trim().strip_suffix("FO").or_else(|| b.trim().strip_suffix("OVAL")) {
            Some(rest) => (rest, true),
            None => (b, false),
        };
        let (w, d) = (num(a)?, num(b)?);
        return Some(if oval { (w.max(d), Some(w.min(d)), true) } else { (w, Some(d), false) });
    }
    let t = t.trim_end_matches('.');
    let body = ["Ø", "DIA", "ROUND", "RD"].iter().find_map(|s| t.strip_suffix(s)).unwrap_or(t);
    num(body).map(|d| (d, None, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lengths_and_sizes_read_as_the_shop_writes_them() {
        assert_eq!(feet_inches(17.75), "17'-9\"");
        assert_eq!(feet_inches(0.99), "1'-0\"", "eleven and seven-eighths inches round up to a foot");
        assert_eq!(points_feet(90.0, 9.0).as_deref(), Some("10'-0\""));
        assert_eq!(points_feet(90.0, 0.0), None, "no scale, no length");
        assert_eq!(sizes_words(&[json!([12, 10]), json!([12, 10]), json!([8])]), "12×10 > 8Ø");
        assert_eq!(size_words(&json!([24, 12, "o"])), "24×12 FO");
        assert_eq!(size_arr_of("12 x 10"), Some((12.0, Some(10.0), false)));
        assert_eq!(size_arr_of("10\" dia"), Some((10.0, None, false)));
        assert_eq!(size_arr_of("12x24 FO"), Some((24.0, Some(12.0), true)));
        assert_eq!(size_arr_of("12x10x8"), None);
        assert_eq!(size_arr_of("twelve"), None);
    }
}
