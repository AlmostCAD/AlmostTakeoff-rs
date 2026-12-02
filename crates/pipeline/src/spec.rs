//! The job's duct spec read off the drawings' notes (spec.js): whether the duct sizes shown are clear inside (a lined
//! duct's sheet metal then bigger by its liner on every side) and how thick the duct liner is.

use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

/// What the notes say of the ducts.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Spec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clear_inside: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub liner_in: Option<f64>,
    /// The sentences that said it.
    pub said: Vec<String>,
}

static CLEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:INSIDE CLEAR|CLEAR INSIDE|NET INSIDE|INSIDE (?:FREE |NET )?(?:DIMENSIONS?|SIZES?)|CLEAR (?:INTERNAL |INSIDE |AIRWAY )?(?:DIMENSIONS?|SIZES?)|INTERNAL (?:DIMENSIONS?|SIZES?)|AIRWAY (?:DIMENSIONS?|SIZES?))\b").unwrap());
static OUTSIDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:OUTSIDE|EXTERNAL|OVERALL|SHEET METAL) (?:DIMENSIONS?|SIZES?)\b").unwrap());
static DUCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bDUCT").unwrap());
static SHOWN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:SHOWN|INDICATED|NOTED|ON (?:THE )?(?:PLANS?|DRAWINGS?)|ARE)\b").unwrap());
static LINER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:LINER|LINING|LINED|ACOUSTIC(?:AL)? INSULATION)\b").unwrap());
static INSULATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bINSULATION\b").unwrap());
// a thickness and its unit ("IN" only as a word: its lookahead is checked by hand)
static THICK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?:^|[^\d/.])(\d(?:[- ]\d/\d)?|\d/\d|\d\.\d{1,2})\s*("|''|INCH(?:ES)?|IN\.?)(?:\s*(?:THICK|THK))?"#).unwrap());
static WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
static NOTE_NO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\(?\d{1,2}(?:\.\d{1,2})?\)?\.?\s+").unwrap());
static NEXT_NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{1,2}\.\d{0,2}\s+[A-Z]").unwrap());

/// A thickness as written (1, 1-1/2, 1 1/2, 1/2, 1.5) in inches, or NaN.
fn inches(t: &str) -> f64 {
    let b = t.as_bytes();
    let d = |i: usize| (b[i] - b'0') as f64;
    if b.len() == 1 && b[0].is_ascii_digit() {
        return d(0);
    }
    if b.len() == 5 && b[0].is_ascii_digit() && (b[1] == b'-' || b[1] == b' ') && b[2].is_ascii_digit() && b[3] == b'/' && b[4].is_ascii_digit() {
        return d(0) + d(2) / d(4);
    }
    if b.len() == 3 && b[0].is_ascii_digit() && b[1] == b'/' && b[2].is_ascii_digit() {
        return d(0) / d(2);
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// The notes split into sentences: at a period after three letters, at a semicolon, before the next note's number.
fn sentences(joined: &str) -> Vec<String> {
    let c: Vec<char> = joined.chars().collect();
    let mut out = vec![];
    let mut cur = String::new();
    let mut i = 0;
    while i < c.len() {
        // a period after a word of three letters, then white space
        if c[i] == '.' && i >= 3 && c[i - 3..i].iter().all(|x| x.is_ascii_uppercase()) && c.get(i + 1).is_some_and(|x| x.is_whitespace()) {
            out.push(std::mem::take(&mut cur));
            i += 1;
            while i < c.len() && c[i].is_whitespace() {
                i += 1;
            }
            continue;
        }
        if c[i] == ';' && c.get(i + 1).is_some_and(|x| x.is_whitespace()) {
            out.push(std::mem::take(&mut cur));
            i += 1;
            while i < c.len() && c[i].is_whitespace() {
                i += 1;
            }
            continue;
        }
        if c[i].is_whitespace() {
            let rest: String = c[i + 1..c.len().min(i + 12)].iter().collect();
            if NEXT_NOTE.is_match(&rest) {
                out.push(std::mem::take(&mut cur));
                i += 1;
                continue;
            }
        }
        cur.push(c[i]);
        i += 1;
    }
    out.push(cur);
    out
}

/// What the notes say of the ducts, or None when they say neither.
pub fn duct_spec(texts: &[String]) -> Option<Spec> {
    let joined = texts.join(" ").to_uppercase();
    let mut out = Spec::default();
    for raw in sentences(&joined) {
        let t = WS.replace_all(&raw, " ").trim().to_string();
        let len = t.chars().count();
        if !(12..=400).contains(&len) {
            continue;
        }
        let plain = NOTE_NO.replace(&t, "").to_string();
        if out.clear_inside.is_none() && DUCT.is_match(&t) && SHOWN.is_match(&t) {
            if CLEAR.is_match(&t) {
                out.clear_inside = Some(true);
                out.said.push(plain);
                continue;
            }
            if OUTSIDE.is_match(&t) && !INSULATION.is_match(&t) {
                out.clear_inside = Some(false);
                out.said.push(plain);
                continue;
            }
        }
        if out.liner_in.is_none() && LINER.is_match(&t) && DUCT.is_match(&t) {
            let mut vals = vec![];
            for m in THICK.captures_iter(&t) {
                let unit = m.get(2).unwrap();
                if unit.as_str().starts_with("IN") && !unit.as_str().starts_with("INCH") {
                    // ("IN" is a unit only before white space or the end)
                    if t[unit.end()..].chars().next().is_some_and(|x| !x.is_whitespace()) {
                        continue;
                    }
                }
                let v = inches(&WS.replace_all(&m[1], " "));
                if (0.5..=3.0).contains(&v) {
                    vals.push(v);
                }
            }
            if let Some(v) = vals.first() {
                out.liner_in = Some(*v);
                out.said.push(plain);
            }
        }
    }
    if out.clear_inside.is_none() && out.liner_in.is_none() {
        None
    } else {
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(t: &str) -> Option<Spec> {
        duct_spec(&[t.to_string()])
    }

    #[test]
    fn clear_inside_sizes_and_a_liner_thickness() {
        let s = spec("1. ALL DUCT SIZES SHOWN ARE INSIDE CLEAR DIMENSIONS. 2. LINE SUPPLY DUCT WITH 1\" THICK ACOUSTIC LINER.").unwrap();
        assert_eq!(s.clear_inside, Some(true));
        assert_eq!(s.liner_in, Some(1.0));
        assert_eq!(s.said.len(), 2);
        assert!(s.said[0].starts_with("ALL DUCT SIZES"), "the note's number taken off: {:?}", s.said[0]);
    }

    #[test]
    fn sheet_metal_sizes_and_a_liner_in_fractions() {
        let s = spec("DUCT SIZES INDICATED ARE SHEET METAL SIZES; PROVIDE 1-1/2 INCH DUCT LINING ON RETURN DUCT").unwrap();
        assert_eq!((s.clear_inside, s.liner_in), (Some(false), Some(1.5)));
        assert_eq!(spec("DUCT LINED WITH 1/2\" LINER").unwrap().liner_in, Some(0.5));
    }

    #[test]
    fn notes_that_say_neither_say_nothing() {
        assert_eq!(spec("ALL DUCTWORK SHALL BE GALVANIZED STEEL PER SMACNA."), None);
        // (an insulation's outside dimensions are not the duct's sizes; a 4" liner is no liner)
        assert_eq!(spec("DUCT SIZES SHOWN ARE OUTSIDE DIMENSIONS OF INSULATION"), None);
        assert_eq!(spec("LINE THE DUCT WITH 4\" LINER"), None);
    }
}
