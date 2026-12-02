//! Air device types as the design takeoff and AlmostCAD TAKEOFF have them (exports.js designAirType, and the kind
//! AlmostCAD's job.js parseAirType gives a type: a grille or a diffuser).

use crate::opt_num;
use almosttakeoff_model::AirType;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

static MOUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:\b|\b[A-Z])(?:3[0-5]\d|27\d)\s*F[LS]?\b|SIDE\s*-?\s*WALL|\bS/W\b|DUCT\s*-?\s*MOUNT").unwrap());
static GRILLE_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)grille|register|return|transfer").unwrap());
static DIFFUSER_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bdiffuser\b").unwrap());
static NOT_BY_LOOK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)LINEAR|SLOT|PLAQUE|LOUVER\s*FACE|CEILING").unwrap());
static OVAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)^(\d+(?:\.\d+)?)\s*"?\s*/\s*(\d+(?:\.\d+)?)"#).unwrap());
static RECT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^(\d+(?:\.\d+)?)\s*"?\s*[xX×]\s*(\d+(?:\.\d+)?)"#).unwrap());
static ROUND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)^(\d+(?:\.\d+)?)\s*"?\s*(?:Ø|ø|dia\.?|DIA\.?|rd)"#).unwrap());
static ANY_RECT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(\d+(?:\.\d+)?)\s*"?\s*[xX×]\s*(\d+(?:\.\d+)?)"#).unwrap());
static WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

/// A sidewall grille or register (one mounted on a duct's side or end, its face standing up), not one in a ceiling.
pub fn air_mount(text: &str) -> bool {
    MOUNT.is_match(text)
}

/// A face written as the schedule writes it ("24 x 24", "6\" DIA"): (shape, w, d).
fn face_of(t: &str) -> Option<(&'static str, f64, f64)> {
    let t = WS.replace_all(&t.replace(['“', '”', '″'], "\""), " ").to_string();
    if let Some(m) = OVAL.captures(&t) {
        let (a, b): (f64, f64) = (m[1].parse().ok()?, m[2].parse().ok()?);
        return Some(("oval", a.max(b), a.min(b)));
    }
    if let Some(m) = RECT.captures(&t) {
        return Some(("rect", m[1].parse().ok()?, m[2].parse().ok()?));
    }
    if let Some(m) = ROUND.captures(&t) {
        let v: f64 = m[1].parse().ok()?;
        return Some(("round", v, v));
    }
    let m = ANY_RECT.captures(&t)?;
    Some(("rect", m[1].parse().ok()?, m[2].parse().ok()?))
}

/// A supply device that is a grille or register by its schedule row (made for a duct's side, or a wide low face).
fn grille_by_look(face: &str, text: &str) -> bool {
    if NOT_BY_LOOK.is_match(text) {
        return false;
    }
    if air_mount(text) {
        return true;
    }
    let Some((shape, w, d)) = face_of(face) else { return false };
    if shape == "round" {
        return false;
    }
    let (lo, hi) = (w.min(d), w.max(d));
    lo <= 10.0 && hi >= 1.5 * lo
}

/// Whether AlmostCAD TAKEOFF takes a design air type (designAirType's shape) for a grille.
pub fn grille_kind(t: &Value) -> bool {
    let s = |k: &str| t[k].as_str().unwrap_or("").to_string();
    if GRILLE_WORD.is_match(&format!("{} {}", js_str(&t["type"]), js_str(&t["service"]))) {
        return true;
    }
    if DIFFUSER_WORD.is_match(&s("type")) {
        return false;
    }
    let face = if t["face_in"].as_str().is_some_and(|x| !x.is_empty()) { s("face_in") } else { s("face") };
    grille_by_look(&face, &format!("{} {} {} {}", s("mfr"), s("model"), s("type"), s("text")))
}

/// A value as a JS template string writes it (undefined as "undefined").
fn js_str(v: &Value) -> String {
    match v {
        Value::Null => "undefined".into(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// An air device type as the design (and AlmostCAD TAKEOFF) has it, from the schedule's.
pub fn design_air_type(t: &AirType) -> Value {
    let service = match t.service.as_deref() {
        Some("SA") => "SUPPLY",
        Some("EA") => "EXHAUST",
        _ => "RETURN",
    };
    let face = t.face_in.as_ref().map(|f| format!("{} x {}", crate::js_num(f.w), crate::js_num(f.d))).unwrap_or_default();
    let neck = t.neck.as_ref().map(|n| if n.shape == "round" { format!("{}\" DIA", crate::js_num(n.w)) } else { format!("{} x {}", crate::js_num(n.w), crate::js_num(n.d)) }).unwrap_or_default();
    json!({ "service": service, "type": t.ty, "face_in": face, "neck_in": neck, "max_cfm": opt_num(t.max_cfm), "mfr": t.mfr, "model": t.model })
}

/// The strings of an air type as JS's Object.values(type).filter(string).join(' ') gives them.
pub(crate) fn type_text(t: &AirType) -> String {
    let mut v: Vec<&str> = vec![];
    if let Some(s) = &t.service {
        v.push(s);
    }
    v.extend([t.ty.as_str(), t.mfr.as_str(), t.model.as_str(), t.schedule.as_str()]);
    v.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grilles_by_their_words_their_mount_or_their_look() {
        assert!(grille_kind(&json!({ "service": "RETURN", "type": "GRILLE", "face_in": "24 x 24" })));
        assert!(!grille_kind(&json!({ "service": "SUPPLY", "type": "DIFFUSER", "face_in": "24 x 24" })));
        assert!(grille_kind(&json!({ "service": "SUPPLY", "type": "", "face_in": "18 x 6" })), "a wide, low face");
        assert!(grille_kind(&json!({ "service": "SUPPLY", "type": "", "model": "S301FL", "face_in": "24 x 24" })), "a sidewall model");
        assert!(!grille_kind(&json!({ "service": "SUPPLY", "type": "LINEAR", "face_in": "48 x 4" })));
        assert!(air_mount("SIDEWALL") && air_mount("DUCT MOUNT") && !air_mount("LAY-IN"));
    }
}
