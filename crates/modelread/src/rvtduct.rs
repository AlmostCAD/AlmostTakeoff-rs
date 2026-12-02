//! Revit ducts at their real size (rvtduct.js): a duct as the hub's Revit reader writes it (the box Revit keeps for it,
//! its connectors as ports, its length, its type's shape) rebuilt from what Revit says it is; and the Width, Height and
//! Diameter Revit saved for it, learned from the file's own ducts.

use crate::geom::{V3, add, cross, len, mul_s, sub, unit};
use crate::js;
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// A duct's size, inches.
#[derive(Clone, Debug, PartialEq)]
pub struct Size {
    pub shape: String,
    pub w: f64,
    pub d: f64,
}

impl Size {
    pub fn new(shape: &str, w: f64, d: f64) -> Self {
        Size { shape: shape.into(), w, d }
    }
}

/// An axis-aligned box, feet.
#[derive(Clone, Debug, PartialEq)]
pub struct BoxF {
    pub min: V3,
    pub max: V3,
}

/// A port: where it is (feet, world), which way it faces, its flow and its name.
#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    pub p: V3,
    pub dir: V3,
    pub flow: Option<String>,
    pub name: String,
}

/// A duct rebuilt: its ends (feet), its size, and from what.
#[derive(Clone, Debug)]
pub struct Rebuilt {
    pub a: V3,
    pub b: V3,
    pub size: Size,
    pub how: &'static str,
}

static RECORD_BOX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)bbox|bounding|turned_box").unwrap());
const ON_BOX: f64 = 0.1;
fn square() -> f64 {
    (0.5 * std::f64::consts::PI / 180.0).cos()
}

/// Its body is the record's box (BodySource says so).
pub fn is_record_box(props: &Map<String, Value>) -> bool {
    let src = props.get("BodySource").filter(|v| js::truthy(v)).map(js::string_of).unwrap_or_default();
    RECORD_BOX.is_match(&src) && props.get("ProfileResolved") != Some(&Value::Bool(true))
}

/// The shape Revit says a duct's type has: its Shape, else its family's name.
pub fn revit_shape(props: &Map<String, Value>, words: &str) -> Option<&'static str> {
    static ROUND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bround duct\b").unwrap());
    static OVAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(flat )?oval duct\b").unwrap());
    static RECT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\brectangular duct\b").unwrap());
    let s = props.get("Shape").filter(|v| !v.is_null()).map(js::string_of).unwrap_or_default().to_uppercase();
    if s.contains("ROUND") || s.contains("CIRC") {
        return Some("round");
    }
    if s.contains("OVAL") {
        return Some("oval");
    }
    if s.contains("RECT") {
        return Some("rect");
    }
    let fam_v = props.get("FamilyName").filter(|v| !v.is_null()).or_else(|| props.get("Family").filter(|v| !v.is_null()));
    let fam = format!("{} {words}", fam_v.map(js::string_of).unwrap_or_default());
    if ROUND.is_match(&fam) {
        return Some("round");
    }
    if OVAL.is_match(&fam) {
        return Some("oval");
    }
    if RECT.is_match(&fam) {
        return Some("rect");
    }
    None
}

/// A port's connector index from the reader's name for it ("Port_2002_1"), or None.
fn index_of(port: &Port) -> Option<u32> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:In|Out)?Port_[0-9]+_([0-9]+)$").unwrap());
    RE.captures(&port.name).and_then(|c| c[1].parse().ok())
}

fn fit_tol(ext: &V3) -> f64 {
    1.0 / 24.0 + 0.002 * js::max(ext.iter().copied())
}

struct Sec {
    w: f64,
    d: f64,
}

fn section_in(ext: &V3, u: &V3, l: f64, shape: Option<&str>, tol: f64) -> Option<Sec> {
    let r: V3 = [0, 1, 2].map(|k| ext[k] - l * u[k].abs());
    if u[2].abs() > 0.98 {
        return None;
    }
    let across = unit(&[-u[1], u[0], 0.0]);
    let up = cross(&across, u);
    if shape == Some("round") {
        let s: V3 = u.map(|c| (1.0 - c * c).max(0.0).sqrt());
        let dd = (s[0] * r[0] + s[1] * r[1] + s[2] * r[2]) / (s[0].powi(2) + s[1].powi(2) + s[2].powi(2));
        if !(dd > 0.0) || (0..3).any(|k| (s[k] * dd - r[k]).abs() > tol) {
            return None;
        }
        return Some(Sec { w: dd, d: dd });
    }
    let a = across.map(f64::abs);
    let b = up.map(f64::abs);
    let aa = a[0] * a[0] + a[1] * a[1] + a[2] * a[2];
    let bb = b[0] * b[0] + b[1] * b[1] + b[2] * b[2];
    let ab = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let ar = a[0] * r[0] + a[1] * r[1] + a[2] * r[2];
    let br = b[0] * r[0] + b[1] * r[1] + b[2] * r[2];
    let det = aa * bb - ab * ab;
    if det.abs() < 1e-12 {
        return None;
    }
    let w = (ar * bb - br * ab) / det;
    let d = (aa * br - ab * ar) / det;
    if !(w > 0.0) || !(d > 0.0) || (0..3).any(|k| (a[k] * w + b[k] * d - r[k]).abs() > tol) {
        return None;
    }
    Some(Sec { w, d })
}

/// A duct along model axis k: its box's two sides across are its section.
fn square_section(ext: &V3, k: usize) -> Sec {
    if k == 2 {
        return Sec { w: ext[0], d: ext[1] };
    }
    let j = if k == 0 { 1 } else { 0 };
    Sec { w: ext[j], d: ext[2] }
}

fn size_of(sec: &Sec, shape: Option<&str>) -> Size {
    if shape == Some("round") {
        let dd = (sec.w + sec.d) / 2.0 * 12.0;
        return Size::new("round", dd, dd);
    }
    Size::new(if shape == Some("oval") { "oval" } else { "rect" }, sec.w * 12.0, sec.d * 12.0)
}

fn between(p: &V3, q: &V3, bx: &BoxF, ext: &V3, shape: Option<&str>, tol: f64) -> Option<(V3, V3, Size)> {
    let d = sub(q, p);
    let l = len(&d);
    if !(l > 1e-3) {
        return None;
    }
    let u = mul_s(&d, 1.0 / l);
    let k = (0..3).fold(0, |m, j| if u[j].abs() > u[m].abs() { j } else { m });
    if u[k].abs() >= square() {
        if (p[k].min(q[k]) - bx.min[k]).abs() > ON_BOX || (p[k].max(q[k]) - bx.max[k]).abs() > ON_BOX {
            return None;
        }
        return Some((*p, *q, size_of(&square_section(ext, k), shape)));
    }
    section_in(ext, &u, l, shape, tol).map(|sec| (*p, *q, size_of(&sec, shape)))
}

/// The duct rebuilt from its box and its connectors (or its length, or its own size), in the shape Revit says.
pub fn rebuild_duct(bx: &BoxF, ports: &[Port], length: Option<f64>, size: Option<&Size>, shape: Option<&str>) -> Option<Rebuilt> {
    let ext: V3 = [0, 1, 2].map(|k| bx.max[k] - bx.min[k]);
    if ext.iter().any(|v| !(*v > 0.0)) {
        return None;
    }
    let c: V3 = [0, 1, 2].map(|k| (bx.min[k] + bx.max[k]) / 2.0);
    let tol = fit_tol(&ext);
    let in_box = |p: &V3| (0..3).all(|k| p[k] >= bx.min[k] - ON_BOX && p[k] <= bx.max[k] + ON_BOX);
    let placed: Vec<&Port> = ports.iter().filter(|x| x.p.iter().all(|v| v.is_finite()) && in_box(&x.p)).collect();
    let named: Vec<&Port> = placed.iter().copied().filter(|x| index_of(x).is_some()).collect();
    let ends: Vec<&Port> = if !named.is_empty() {
        let mut e: Vec<&Port> = named.into_iter().filter(|x| index_of(x).unwrap() <= 1).collect();
        e.sort_by_key(|x| index_of(x).unwrap());
        e
    } else {
        placed
    };
    let done = |r: (V3, V3, Size), how: &'static str| Rebuilt { a: r.0, b: r.1, size: size.cloned().unwrap_or(r.2), how };
    if ends.len() >= 2 {
        let mut best: Option<(usize, usize, f64)> = None;
        for i in 0..ends.len() {
            for j in i + 1..ends.len() {
                let l = len(&sub(&ends[j].p, &ends[i].p));
                if best.is_none_or(|b| l > b.2) {
                    best = Some((i, j, l));
                }
            }
        }
        let (i, j, _) = best.unwrap();
        let (p, q) = (ends[i].p, ends[j].p);
        let mid = mul_s(&add(&p, &q), 0.5);
        if len(&sub(&mid, &c)) <= tol {
            if let Some(r) = between(&p, &q, bx, &ext, shape, tol) {
                return Some(done(r, "ports"));
            }
        }
    }
    let tries: Vec<&Port> = if ends.len() >= 2 { ends.clone() } else { ends.iter().take(1).copied().collect() };
    for x in tries {
        let far = sub(&mul_s(&c, 2.0), &x.p);
        let r = if index_of(x) == Some(1) {
            between(&far, &x.p, bx, &ext, shape, tol)
        } else {
            between(&x.p, &far, bx, &ext, shape, tol)
        };
        if let Some(r) = r {
            return Some(done(r, "ports"));
        }
    }
    let along = |k: usize| {
        let mut a = c;
        let mut b = c;
        a[k] = bx.min[k];
        b[k] = bx.max[k];
        (a, b, size_of(&square_section(&ext, k), shape))
    };
    if let Some(l) = length.filter(|l| *l > 0.0) {
        let ks: Vec<usize> = (0..3).filter(|&k| (ext[k] - l).abs() <= tol.max(0.05)).collect();
        if ks.len() == 1 {
            return Some(done(along(ks[0]), "length"));
        }
    }
    if let Some(s) = size.filter(|s| s.w > 0.0) {
        let w = s.w / 12.0;
        let d = (if s.d != 0.0 && !s.d.is_nan() { s.d } else { s.w }) / 12.0;
        let near = |x: f64, y: f64| (x - y).abs() <= tol.max(0.05);
        let ks: Vec<usize> = (0..3)
            .filter(|&k| {
                let o: Vec<usize> = (0..3).filter(|&m| m != k).collect();
                let (i, j) = (o[0], o[1]);
                (near(ext[i], w) && near(ext[j], d)) || (near(ext[i], d) && near(ext[j], w))
            })
            .collect();
        if ks.len() == 1 {
            return Some(done(along(ks[0]), "size"));
        }
    }
    None
}

// ── Revit's own sizes ──

/// Within this of the rebuilt size, inches, a parameter is that size.
pub const SIZE_TOL: f64 = 1.0 / 32.0;
const MIN_SAMPLES: usize = 2;

fn length_in(x: &Value) -> Option<f64> {
    if x.get("storage_type").and_then(Value::as_str) != Some("Double") {
        return None;
    }
    let si = x.get("si_value").and_then(Value::as_f64)?;
    let unit_ok = match x.get("si_unit") {
        None | Some(Value::Null) => true,
        Some(v) => v.as_str() == Some("m"),
    };
    (si.is_finite() && unit_ok).then_some(si / 0.0254)
}

/// A duct's length parameters by their id, in inches: the element's own, else its type's.
pub fn param_lengths(entries: &Value) -> HashMap<String, f64> {
    let mut out = HashMap::new();
    let mut own = HashSet::new();
    for x in entries.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let Some(v) = length_in(x) else { continue };
        let Some(pid) = x.get("parameter_id").filter(|v| !v.is_null()) else { continue };
        let id = js::string_of(pid);
        let inst = x.get("level").and_then(Value::as_str) == Some("instance");
        if out.contains_key(&id) && (own.contains(&id) || !inst) {
            continue;
        }
        out.insert(id.clone(), v);
        if inst {
            own.insert(id);
        }
    }
    out
}

/// A duct the learning goes by: its rebuilt shape and size, and its length parameters.
pub struct Sample<'a> {
    pub shape: String,
    pub w: f64,
    pub d: f64,
    pub lengths: &'a HashMap<String, f64>,
}

/// Which parameter ids are the Width, Height and Diameter.
#[derive(Clone, Debug, PartialEq)]
pub struct Learned {
    pub width: Option<String>,
    pub height: Option<String>,
    pub diameter: Option<String>,
    pub diameter_on_rect: bool,
}

fn matching(samples: &[&Sample], of: impl Fn(&Sample) -> f64) -> Vec<String> {
    let mut hits: HashMap<String, usize> = HashMap::new();
    let mut bad = HashSet::new();
    for s in samples {
        let want = of(s);
        for (id, v) in s.lengths {
            if (v - want).abs() <= SIZE_TOL {
                *hits.entry(id.clone()).or_default() += 1;
            } else {
                bad.insert(id.clone());
            }
        }
    }
    let mut v: Vec<(String, usize)> = hits.into_iter().filter(|(id, n)| *n >= MIN_SAMPLES && !bad.contains(id)).collect();
    v.sort_by(|p, q| q.1.cmp(&p.1).then_with(|| js::number_of_str(&p.0).total_cmp(&js::number_of_str(&q.0))));
    v.into_iter().map(|(id, _)| id).collect()
}

pub fn learn_size_params(samples: &[Sample]) -> Option<Learned> {
    let flat: Vec<&Sample> = samples.iter().filter(|s| (s.shape == "rect" || s.shape == "oval") && !s.lengths.is_empty()).collect();
    let round: Vec<&Sample> = samples.iter().filter(|s| s.shape == "round" && !s.lengths.is_empty()).collect();
    let mut width = matching(&flat, |s| s.w);
    let mut height = matching(&flat, |s| s.d);
    let both: HashSet<String> = width.iter().filter(|id| height.contains(id)).cloned().collect();
    width.retain(|id| !both.contains(id));
    height.retain(|id| !both.contains(id));
    let dia = matching(&round, |s| s.w);
    let on_flat: HashSet<&String> = flat.iter().flat_map(|s| s.lengths.keys()).collect();
    let alone: Vec<&String> = dia.iter().filter(|id| !on_flat.contains(id)).collect();
    let diameter = if !alone.is_empty() { Some(alone[0].clone()) } else { dia.first().cloned() };
    let mut out = Learned {
        width: width.first().cloned(),
        height: height.first().cloned(),
        diameter_on_rect: diameter.as_ref().is_some_and(|d| on_flat.contains(d)),
        diameter,
    };
    let wh = out.width.is_some() && out.height.is_some();
    if !wh {
        out.width = None;
        out.height = None;
    }
    (wh || out.diameter.is_some()).then_some(out)
}

/// A duct's size as Revit says it: its Width and Height, else (with a Diameter and no Width / Height) round.
pub fn own_size_of(lengths: &HashMap<String, f64>, learned: &Learned, said: Option<&str>) -> Option<Size> {
    let get = |id: &Option<String>| id.as_ref().and_then(|i| lengths.get(i)).copied();
    let w = get(&learned.width);
    let h = get(&learned.height);
    if let (Some(w), Some(h)) = (w, h) {
        if w > 0.0 && h > 0.0 {
            return Some(Size::new(if said == Some("oval") { "oval" } else { "rect" }, w, h));
        }
    }
    if let Some(dd) = get(&learned.diameter) {
        if dd > 0.0 && said != Some("rect") && said != Some("oval") && (!learned.diameter_on_rect || said == Some("round")) {
            return Some(Size::new("round", dd, dd));
        }
    }
    None
}
