//! An IFC file (STEP text: IFC2x3, IFC4, IFC 4.3; Revit's own export, or what the hub's Revit reader writes from a .rvt)
//! read into the HVAC model the takeoff is built from (ifc.js readIfc): storeys (an IFC 4.3 facility's parts too),
//! systems, and each duct segment, duct fitting, air device, VAV box, damper and piece of equipment with where it is
//! (feet), its size (inches), its ports and their links, and its properties; and the rooms (IfcSpace) the takeoff names.

use crate::geom::*;
use crate::js;
use crate::rvtduct::{self, BoxF, Port, Size};
use crate::step::{Arg, Entity, Step, parse_step};
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::LazyLock;

/// A level: a building storey (or an IFC 4.3 facility part, or a building / facility / site holding its duct itself).
#[derive(Clone, Debug)]
pub struct Storey {
    pub id: u32,
    pub name: String,
    pub elev: f64,
    /// What it is when not a building storey ("Facility part", "Building" ...).
    pub kind: Option<&'static str>,
}

#[derive(Clone, Debug)]
pub struct System {
    pub id: u32,
    pub name: String,
    pub sys: Option<&'static str>,
}

/// What a duct the Revit reader wrote as its box was rebuilt from.
#[derive(Clone, Debug, PartialEq)]
pub struct Revit {
    /// "ports" | "length" | "size", or None: its box only.
    pub how: Option<&'static str>,
    /// The shape Revit says it is.
    pub shape: Option<&'static str>,
    /// It took Revit's own Width, Height or Diameter.
    pub own: bool,
}

#[derive(Clone, Debug)]
pub struct Element {
    pub id: u32,
    pub ifc: String,
    /// "segment" | "fitting" | "terminal" | "vav" | "damper" | "equipment" (and "space" for a room).
    pub kind: &'static str,
    pub name: String,
    /// Its family and type.
    pub ty: String,
    pub tag: Option<String>,
    pub storey: Option<u32>,
    pub system: Option<String>,
    pub sys: Option<&'static str>,
    pub cfm: Option<f64>,
    pub size: Option<Size>,
    pub bbox: BoxF,
    pub axis: Option<(V3, V3)>,
    pub ports: Vec<Port>,
    pub props: Map<String, Value>,
    pub box_only: bool,
    pub revit: Option<Revit>,
    pub revit_id: Option<String>,
}

/// A model read.
#[derive(Clone, Debug)]
pub struct Model {
    pub schema: String,
    /// Feet per model unit.
    pub unit: f64,
    pub storeys: Vec<Storey>,
    pub systems: Vec<System>,
    pub elements: Vec<Element>,
    /// The rooms (IfcSpace): their number and name, and where they are.
    pub spaces: Vec<Element>,
    /// Element ids whose ports connect.
    pub links: Vec<(u32, u32)>,
    pub warnings: Vec<String>,
}

fn kind_of(ty: &str) -> Option<&'static str> {
    Some(match ty {
        "IFCDUCTSEGMENT" => "segment",
        "IFCDUCTFITTING" => "fitting",
        "IFCAIRTERMINAL" => "terminal",
        "IFCAIRTERMINALBOX" => "vav",
        "IFCDAMPER" => "damper",
        "IFCUNITARYEQUIPMENT" | "IFCFAN" | "IFCAIRTOAIRHEATRECOVERY" | "IFCCOIL" | "IFCHUMIDIFIER" => "equipment",
        "IFCDUCTSILENCER" => "fitting",
        "IFCFILTER" => "equipment",
        "IFCFLOWSEGMENT" => "segment?",
        "IFCFLOWFITTING" => "fitting?",
        "IFCFLOWTERMINAL" => "terminal?",
        "IFCFLOWCONTROLLER" => "damper?",
        "IFCFLOWMOVINGDEVICE" | "IFCENERGYCONVERSIONDEVICE" => "equipment",
        "IFCBUILDINGELEMENTPROXY" | "IFCDISTRIBUTIONFLOWELEMENT" => "proxy?",
        "IFCFLOWTREATMENTDEVICE" => "equipment",
        _ => return None,
    })
}

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}
re!(PIPE, r"(?i)\b(pipe|pipes|piping|conduit|cable tray|plumbing|sprinkler)\b");
re!(K_VAV, r"(?i)AIRTERMINALBOX|VAV|\bVAV\b|TERMINAL UNIT|FAN POWERED");
re!(K_SEG, r"(?i)DUCTSEGMENTTYPE|\bDucts?\b|Duct Segment|Flex Duct");
re!(K_SEG_NOT_FITTINGS, r"(?i)\bDucts?\b Fittings");
re!(K_FITACC, r"(?i)fitting|accessor");
re!(K_FIT, r"(?i)DUCTFITTINGTYPE|Duct Fittings?|Elbow|Tee|Takeoff|Transition|Wye|Cap\b|Union");
re!(K_TERM, r"(?i)AIRTERMINALTYPE|Air Terminals?|Diffuser|Grille|Register|Louver");
re!(K_DAMP, r"(?i)DAMPERTYPE|Damper|Duct Accessor");
re!(K_EQ, r"(?i)Mechanical Equipment|Air Handl|AHU|RTU|Rooftop|Fan\b|Unit Heater|Energy Recovery|ERV|HRV|Furnace|Fan Coil");
re!(T_VAV, r"(?i)\bVAV\b|AIRTERMINALBOX");

/// `/\bDucts?\b(?! Fittings)/i`: a "Duct" or "Ducts" word not followed by " Fittings".
fn duct_word(words: &str) -> bool {
    static W: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bDucts?\b").unwrap());
    for m in W.find_iter(words) {
        // (JS backtracks "Ducts" to "Duct" only where the word ends: "Ducts" has no \b after its "t")
        let rest = &words[m.end()..];
        if !rest.to_ascii_lowercase().starts_with(" fittings") {
            return true;
        }
        let s = &words[m.start()..m.end()];
        if s.len() == 5 {
            // "Ducts Fittings": "Duct" is not a word there ("s" follows)
            continue;
        }
    }
    false
}

/// HVAC system letters from a system's name or type.
pub fn sys_of(text: &str) -> Option<&'static str> {
    re!(SA, r"\bSUPPLY|\bSA\b|SUPPLYAIR");
    re!(RA, r"\bRETURN|\bRA\b|RETURNAIR");
    re!(EA, r"\bEXHAUST|\bEA\b|EXHAUSTAIR");
    re!(OA, r"\bOUTSIDE|\bOUTDOOR|\bOA\b|FRESH");
    let t = js_upper(text);
    if SA.is_match(&t) {
        Some("SA")
    } else if RA.is_match(&t) {
        Some("RA")
    } else if EA.is_match(&t) {
        Some("EA")
    } else if OA.is_match(&t) {
        Some("OA")
    } else {
        None
    }
}

fn js_upper(s: &str) -> String {
    s.to_uppercase()
}

/// A Revit size text -> inches: 24"x12", 24x12, 10"ø, 600x300 (mm when the file is), 30x14 oval.
pub fn parse_size_text(s: &str, mm: bool) -> Option<Size> {
    re!(INCH_MARK, r#"[0-9]\s*""#);
    re!(ROUND, r#"^([0-9]+(?:\.[0-9]+)?)\s*(?:"|in|mm)?\s*[øØ⌀]|^[øØ⌀]\s*([0-9]+(?:\.[0-9]+)?)"#);
    re!(RECT, r#"(?i)^([0-9]+(?:\.[0-9]+)?)\s*(?:"|in|mm)?\s*[x×X]\s*([0-9]+(?:\.[0-9]+)?)\s*(?:"|in|mm)?(\s*(?:oval|fo|flat oval))?"#);
    let t = s.replace('″', "\"");
    let t = t.trim();
    if t.is_empty() {
        return None;
    }
    let k = if mm && !INCH_MARK.is_match(t) { 1.0 / 25.4 } else { 1.0 };
    if let Some(c) = ROUND.captures(t) {
        let v: f64 = c.get(1).or(c.get(2)).unwrap().as_str().parse().unwrap_or(f64::NAN) * k;
        return Some(Size::new("round", v, v));
    }
    if let Some(c) = RECT.captures(t) {
        let w: f64 = c[1].parse().unwrap_or(f64::NAN);
        let d: f64 = c[2].parse().unwrap_or(f64::NAN);
        return Some(Size::new(if c.get(3).is_some() { "oval" } else { "rect" }, w * k, d * k));
    }
    None
}

/// A property's or quantity's value (single, enumerated's first, a quantity's), typed values and enumerations unwrapped.
pub fn prop_value(p: &Entity) -> Value {
    let v: Value = if p.ty == "IFCPROPERTYSINGLEVALUE" {
        p.arg(2).to_json()
    } else if p.ty == "IFCPROPERTYENUMERATEDVALUE" {
        match p.arg(2) {
            Arg::List(l) => l.first().map(Arg::to_json).unwrap_or(Value::Null),
            _ => Value::Null,
        }
    } else if p.ty.starts_with("IFCQUANTITY") {
        p.arg(3).to_json()
    } else {
        Value::Null
    };
    let mut v = v;
    if let Value::Object(o) = &v {
        if let Some(x) = o.get("value") {
            v = x.clone();
        }
    }
    if let Value::Object(o) = &v {
        if let Some(x) = o.get("enum") {
            v = x.clone();
        }
    }
    v
}

/// A box-only duct's way from its two ports: their points apart along one of the box's sides.
fn port_axis(ports: Option<&Vec<Port>>, bx: &BoxF) -> Option<(V3, V3, usize)> {
    let ports = ports?;
    if ports.len() != 2 {
        return None;
    }
    let (p, q) = (ports[0].p, ports[1].p);
    let d: V3 = [0, 1, 2].map(|k| (q[k] - p[k]).abs());
    let l = js::hypot(&d);
    if !(l > 1e-3) {
        return None;
    }
    let m = js::max(d);
    let k = d.iter().position(|v| *v == m)?;
    if (0..3).any(|j| j != k && d[j] > 0.1 * l) {
        return None;
    }
    if (p[k].min(q[k]) - bx.min[k]).abs() > 0.1 || (p[k].max(q[k]) - bx.max[k]).abs() > 0.1 {
        return None;
    }
    Some((p, q, k))
}

const LEVELS: [&str; 6] = ["IFCBUILDINGSTOREY", "IFCFACILITYPART", "IFCROADPART", "IFCRAILWAYPART", "IFCBRIDGEPART", "IFCMARINEPART"];
const HOLDERS: [&str; 7] = ["IFCBUILDING", "IFCFACILITY", "IFCROAD", "IFCRAILWAY", "IFCBRIDGE", "IFCMARINEFACILITY", "IFCSITE"];
fn level_word(ty: &str) -> Option<&'static str> {
    Some(match ty {
        "IFCFACILITYPART" => "Facility part",
        "IFCROADPART" => "Road part",
        "IFCRAILWAYPART" => "Railway part",
        "IFCBRIDGEPART" => "Bridge part",
        "IFCMARINEPART" => "Marine part",
        "IFCBUILDING" => "Building",
        "IFCFACILITY" => "Facility",
        "IFCROAD" => "Road",
        "IFCRAILWAY" => "Railway",
        "IFCBRIDGE" => "Bridge",
        "IFCMARINEFACILITY" => "Marine facility",
        "IFCSITE" => "Site",
        _ => return None,
    })
}

/// A map whose keys keep the order they were first set in (a JS Map).
struct Ordered<K, V> {
    keys: Vec<K>,
    map: HashMap<K, V>,
}
impl<K: std::hash::Hash + Eq + Clone, V> Ordered<K, V> {
    fn new() -> Self {
        Ordered { keys: Vec::new(), map: HashMap::new() }
    }
    fn set(&mut self, k: K, v: V) {
        if !self.map.contains_key(&k) {
            self.keys.push(k.clone());
        }
        self.map.insert(k, v);
    }
    fn get(&self, k: &K) -> Option<&V> {
        self.map.get(k)
    }
    fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.keys.iter().map(|k| (k, &self.map[k]))
    }
}

struct Reader<'a> {
    e: &'a Step,
    unit: f64,
    angle_k: f64,
    memo: HashMap<u32, M4>,
}

/// One extruded solid of a body, world feet.
struct Solid {
    a: V3,
    b: V3,
    x: f64,
    y: f64,
    x_dir: V3,
    shape: &'static str,
    corners: Vec<V3>,
}

impl Reader<'_> {
    fn get(&self, a: &Arg) -> Option<&Entity> {
        self.e.deref(a)
    }
    fn pt(&self, a: &Arg) -> V3 {
        match self.get(a) {
            Some(e) => {
                let l = e.arg(0).as_list();
                [0, 1, 2].map(|k| l.get(k).map(Arg::number).unwrap_or(0.0))
            }
            None => [0.0; 3],
        }
    }
    fn dir_of(&self, a: &Arg, d: V3) -> V3 {
        match self.get(a) {
            Some(e) => {
                let l = e.arg(0).as_list();
                norm([0, 1, 2].map(|k| l.get(k).map(Arg::number).unwrap_or(0.0)))
            }
            None => d,
        }
    }
    fn axis2(&self, a: &Arg) -> M4 {
        let Some(e) = self.get(a) else { return I4 };
        let o = self.pt(e.arg(0));
        if e.ty == "IFCAXIS2PLACEMENT2D" {
            let x = self.dir_of(e.arg(1), [1.0, 0.0, 0.0]);
            return [x[0], x[1], 0.0, 0.0, -x[1], x[0], 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, o[0], o[1], 0.0, 1.0];
        }
        let z = self.dir_of(e.arg(1), [0.0, 0.0, 1.0]);
        let mut x = self.dir_of(e.arg(2), if z[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] });
        if !e.arg(2).truthy() {
            x = if dot(&z, &[1.0, 0.0, 0.0]).abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        }
        let xz = dot(&x, &z);
        x = norm([0, 1, 2].map(|k| x[k] - z[k] * xz));
        let y = cross(&z, &x);
        [x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, z[0], z[1], z[2], 0.0, o[0], o[1], o[2], 1.0]
    }
    fn placement(&mut self, a: &Arg, depth: usize) -> M4 {
        let Some(e) = self.get(a) else { return I4 };
        if depth > 64 {
            return I4;
        }
        if let Some(m) = self.memo.get(&e.id) {
            return *m;
        }
        let (id, ty, a0, a1) = (e.id, e.ty.clone(), e.arg(0).clone(), e.arg(1).clone());
        let mut m = I4;
        if ty == "IFCLOCALPLACEMENT" {
            let parent = if a0.truthy() { self.placement(&a0, depth + 1) } else { I4 };
            m = mul4(&parent, &self.axis2(&a1));
        }
        self.memo.insert(id, m);
        m
    }
    fn scaled(&self, p: V3) -> V3 {
        p.map(|v| v * self.unit)
    }

    fn solids(&self, reps: &[Arg], m: &M4) -> Vec<Solid> {
        let mut out = Vec::new();
        for r in reps {
            let Some(shape_rep) = self.get(r) else { continue };
            for r2 in shape_rep.arg(3).as_list() {
                self.walk(r2, m, 0, &mut out);
            }
        }
        out
    }
    fn walk(&self, r: &Arg, mm2: &M4, depth: usize, out: &mut Vec<Solid>) {
        let Some(it) = self.get(r) else { return };
        if depth > 8 {
            return;
        }
        match it.ty.as_str() {
            "IFCEXTRUDEDAREASOLID" => {
                let prof = self.get(it.arg(0));
                let pm = mul4(mm2, &self.axis2(it.arg(1)));
                let d = self.dir_of(it.arg(2), [0.0, 0.0, 1.0]);
                let dv = it.arg(3).number();
                let depth_v = if dv.is_nan() { 0.0 } else { dv };
                let mut pr: Option<(&'static str, f64, f64, M4)> = None;
                if let Some(p) = prof {
                    match p.ty.as_str() {
                        "IFCRECTANGLEPROFILEDEF" | "IFCROUNDEDRECTANGLEPROFILEDEF" | "IFCRECTANGLEHOLLOWPROFILEDEF" => {
                            pr = Some(("rect", p.arg(3).number(), p.arg(4).number(), self.axis2(p.arg(2))))
                        }
                        "IFCCIRCLEPROFILEDEF" | "IFCCIRCLEHOLLOWPROFILEDEF" => {
                            let r0 = p.arg(3).number();
                            pr = Some(("round", 2.0 * r0, 2.0 * r0, self.axis2(p.arg(2))))
                        }
                        "IFCARBITRARYCLOSEDPROFILEDEF" => {
                            let poly = self.get(p.arg(2));
                            let pts2: Vec<V3> = match poly {
                                Some(pl) if pl.ty == "IFCPOLYLINE" => pl.arg(0).as_list().iter().map(|r2| self.pt(r2)).collect(),
                                _ => vec![],
                            };
                            if !pts2.is_empty() {
                                let xs = pts2.iter().map(|p| p[0]);
                                let ys = pts2.iter().map(|p| p[1]);
                                let (x0, x1) = (js::min(xs.clone()), js::max(xs));
                                let (y0, y1) = (js::min(ys.clone()), js::max(ys));
                                let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                                pr = Some((
                                    "rect",
                                    x1 - x0,
                                    y1 - y0,
                                    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, cx, cy, 0.0, 1.0],
                                ));
                            }
                        }
                        _ => {}
                    }
                }
                if let Some((shape, x, y, pos)) = pr {
                    let base = mul4(&pm, &pos);
                    let a = apply4(&base, &[0.0; 3]);
                    let dw = dir4(&pm, &d);
                    let b = [0, 1, 2].map(|k| a[k] + dw[k] * depth_v);
                    let mut corners = Vec::new();
                    for sx in [-0.5, 0.5] {
                        for sy in [-0.5, 0.5] {
                            let c0 = apply4(&base, &[sx * x, sy * y, 0.0]);
                            corners.push(self.scaled(c0));
                            corners.push([0, 1, 2].map(|k| (c0[k] + dw[k] * depth_v) * self.unit));
                        }
                    }
                    out.push(Solid {
                        a: self.scaled(a),
                        b: self.scaled(b),
                        x: x * self.unit,
                        y: y * self.unit,
                        x_dir: norm(dir4(&base, &[1.0, 0.0, 0.0])),
                        shape,
                        corners,
                    });
                }
            }
            "IFCMAPPEDITEM" => {
                let map = self.get(it.arg(0));
                let op = self.get(it.arg(1));
                let mut mt = I4;
                if let Some(op) = op {
                    let o = self.pt(op.arg(2));
                    let x = self.dir_of(op.arg(0), [1.0, 0.0, 0.0]);
                    let y = self.dir_of(op.arg(1), [0.0, 1.0, 0.0]);
                    let z = if op.arg(4).truthy() { self.dir_of(op.arg(4), cross(&x, &y)) } else { cross(&x, &y) };
                    let s0 = op.arg(3).number();
                    let s = if s0 == 0.0 || s0.is_nan() { 1.0 } else { s0 };
                    mt = [x[0] * s, x[1] * s, x[2] * s, 0.0, y[0] * s, y[1] * s, y[2] * s, 0.0, z[0] * s, z[1] * s, z[2] * s, 0.0, o[0], o[1], o[2], 1.0];
                }
                let origin = map.map(|m| self.axis2(m.arg(0))).unwrap_or(I4);
                let repr = map.and_then(|m| self.get(m.arg(1)));
                if let Some(repr) = repr {
                    let mm = mul4(&mul4(mm2, &mt), &origin);
                    for r2 in repr.arg(3).as_list() {
                        self.walk(r2, &mm, depth + 1, out);
                    }
                }
            }
            "IFCBOOLEANRESULT" | "IFCBOOLEANCLIPPINGRESULT" => self.walk(it.arg(1), mm2, depth + 1, out),
            _ => {}
        }
    }

    fn revolved_points(&self, e: &Entity) -> Vec<V3> {
        let prof = self.get(e.arg(0));
        let pos = self.axis2(e.arg(1));
        let ax = self.get(e.arg(2));
        let a = ax.map(|x| self.pt(x.arg(0))).unwrap_or([0.0; 3]);
        let d = ax.map(|x| self.dir_of(x.arg(1), [0.0, 1.0, 0.0])).unwrap_or([0.0, 1.0, 0.0]);
        let a3 = e.arg(3).number();
        let ang = (if a3.is_nan() { 0.0 } else { a3 }) * self.angle_k;
        let mut p2: Vec<[f64; 2]> = Vec::new();
        if let Some(p) = prof {
            match p.ty.as_str() {
                "IFCRECTANGLEPROFILEDEF" | "IFCROUNDEDRECTANGLEPROFILEDEF" | "IFCRECTANGLEHOLLOWPROFILEDEF" => {
                    let x = p.arg(3).number() / 2.0;
                    let y = p.arg(4).number() / 2.0;
                    p2 = vec![[-x, -y], [x, -y], [x, y], [-x, y]];
                }
                "IFCCIRCLEPROFILEDEF" | "IFCCIRCLEHOLLOWPROFILEDEF" => {
                    let r0 = p.arg(3).number();
                    for k in 0..8 {
                        let t = k as f64 * std::f64::consts::PI / 4.0;
                        p2.push([r0 * t.cos(), r0 * t.sin()]);
                    }
                }
                "IFCARBITRARYCLOSEDPROFILEDEF" => {
                    if let Some(pl) = self.get(p.arg(2)).filter(|pl| pl.ty == "IFCPOLYLINE") {
                        p2 = pl.arg(0).as_list().iter().map(|r2| {
                            let q = self.pt(r2);
                            [q[0], q[1]]
                        }).collect();
                    }
                }
                _ => {}
            }
        }
        let pp = match prof {
            Some(p) if p.ty.ends_with("PROFILEDEF") && p.ty != "IFCARBITRARYCLOSEDPROFILEDEF" => self.axis2(p.arg(2)),
            _ => I4,
        };
        let n = ((ang.abs() / (std::f64::consts::PI / 8.0)).ceil()).max(2.0) as usize;
        let mut out = Vec::new();
        for q2 in p2 {
            let pp3 = apply4(&pp, &[q2[0], q2[1], 0.0]);
            let v = sub(&pp3, &a);
            let along = dot(&d, &v);
            let dv = cross(&d, &v);
            for k in 0..=n {
                let t = ang * k as f64 / n as f64;
                let (c, s) = (t.cos(), t.sin());
                out.push(apply4(&pos, &[0, 1, 2].map(|j| a[j] + v[j] * c + dv[j] * s + d[j] * along * (1.0 - c))));
            }
        }
        out
    }

    fn body_points(&self, reps: &[Arg], m: &M4) -> Vec<V3> {
        re!(SKIP, r"CONTEXT|STYLE|OWNERHISTORY|PRESENTATIONLAYER|COLOUR|MATERIAL");
        let mut pts = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut stack: Vec<(Arg, usize)> = Vec::new();
        // (depth first, in the order ifc.js visits them)
        fn visit(rd: &Reader, a: &Arg, depth: usize, m: &M4, seen: &mut std::collections::HashSet<u32>, pts: &mut Vec<V3>) {
            let Some(e) = rd.get(a) else { return };
            if depth > 12 || seen.contains(&e.id) {
                return;
            }
            seen.insert(e.id);
            if SKIP.is_match(&e.ty) {
                return;
            }
            match e.ty.as_str() {
                "IFCCARTESIANPOINT" => pts.push(rd.scaled(apply4(m, &rd.pt(a)))),
                "IFCREVOLVEDAREASOLID" => {
                    for q in rd.revolved_points(e) {
                        pts.push(rd.scaled(apply4(m, &q)));
                    }
                }
                "IFCBOUNDINGBOX" => {
                    let c = rd.pt(e.arg(0));
                    let (x, y, z) = (e.arg(1).number(), e.arg(2).number(), e.arg(3).number());
                    for dx in [0.0, x] {
                        for dy in [0.0, y] {
                            for dz in [0.0, z] {
                                pts.push(rd.scaled(apply4(m, &[c[0] + dx, c[1] + dy, c[2] + dz])));
                            }
                        }
                    }
                }
                _ => {
                    for a in &e.args {
                        match a {
                            Arg::Ref(_) => visit(rd, a, depth + 1, m, seen, pts),
                            Arg::List(l) => {
                                for x in l {
                                    if let Arg::Ref(_) = x {
                                        visit(rd, x, depth + 1, m, seen, pts);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        stack.clear();
        for r in reps {
            visit(self, r, 0, m, &mut seen, &mut pts);
        }
        pts
    }
}

fn norm(v: V3) -> V3 {
    let l = js::hypot(&v);
    let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
    v.map(|x| x / l)
}

fn round3(v: f64) -> f64 {
    js::round(v * 1000.0) / 1000.0
}

/// A property by name, when set (not null).
fn prop<'a>(p: &'a Map<String, Value>, k: &str) -> Option<&'a Value> {
    p.get(k).filter(|v| !v.is_null())
}
/// `a || b || ...`: the first truthy one.
fn first_truthy<'a>(p: &'a Map<String, Value>, ks: &[&str]) -> Option<&'a Value> {
    ks.iter().find_map(|k| p.get(*k).filter(|v| js::truthy(v)))
}

/// Read an IFC file (and the Revit parameters the hub's reader handed with it).
pub fn read_ifc(text: &str, params: Option<&Value>) -> Result<Model, String> {
    let e = parse_step(text)?;
    let mut warnings = Vec::new();
    re!(SCHEMA, r"(?i)FILE_SCHEMA\s*\(\s*\(\s*'([^']+)'");
    let schema = SCHEMA.captures(text).map(|c| c[1].to_string()).unwrap_or_default();
    let get = |a: &Arg| e.deref(a);

    // units
    let mut unit = 3.280839895;
    for u in e.of_type("IFCUNITASSIGNMENT") {
        for r in u.arg(0).as_list() {
            let Some(x) = get(r) else { continue };
            if x.ty == "IFCSIUNIT" && x.arg(1).as_enum() == Some("LENGTHUNIT") {
                let pre = match x.arg(2).as_enum() {
                    Some("MILLI") => 1e-3,
                    Some("CENTI") => 1e-2,
                    Some("DECI") => 1e-1,
                    Some("KILO") => 1e3,
                    _ => 1.0,
                };
                unit = 3.280839895 * pre;
            }
            if x.ty == "IFCCONVERSIONBASEDUNIT" && x.arg(1).as_enum() == Some("LENGTHUNIT") {
                let nm = if x.arg(2).truthy() { x.arg(2).js_string().to_uppercase() } else { String::new() };
                if nm.contains("FOOT") || nm.contains("FEET") {
                    unit = 1.0;
                } else if nm.contains("INCH") {
                    unit = 1.0 / 12.0;
                } else if let Some(v) = measure_of(&e, x.arg(3)) {
                    unit = 3.280839895 * v;
                }
            }
        }
    }
    let mm = (unit - 0.00328084).abs() < 1e-6;
    let mut angle_k = 1.0;
    for u in e.of_type("IFCUNITASSIGNMENT") {
        for r in u.arg(0).as_list() {
            let Some(x) = get(r) else { continue };
            if x.ty == "IFCCONVERSIONBASEDUNIT" && x.arg(1).as_enum() == Some("PLANEANGLEUNIT") {
                let v = measure_of(&e, x.arg(3));
                let name = if x.arg(2).truthy() { x.arg(2).js_string() } else { String::new() };
                angle_k = match v {
                    Some(v) if v > 0.0 => v,
                    _ => {
                        if name.to_uppercase().contains("DEG") {
                            std::f64::consts::PI / 180.0
                        } else {
                            1.0
                        }
                    }
                };
            }
        }
    }
    let mut rd = Reader { e: &e, unit, angle_k, memo: HashMap::new() };

    // storeys
    let mut storey_of: HashMap<u32, u32> = HashMap::new();
    let mut held_by: Ordered<u32, u32> = Ordered::new();
    let mut holders: Ordered<u32, &Entity> = Ordered::new();
    let mut tops: Ordered<u32, &Entity> = Ordered::new();
    for rel in e.of_type("IFCRELCONTAINEDINSPATIALSTRUCTURE") {
        let Some(s) = get(rel.arg(5)) else { continue };
        if LEVELS.contains(&s.ty.as_str()) {
            holders.set(s.id, s);
            for r in rel.arg(4).as_list() {
                if let Some(id) = r.as_ref() {
                    storey_of.insert(id, s.id);
                }
            }
        } else if HOLDERS.contains(&s.ty.as_str()) {
            tops.set(s.id, s);
            for r in rel.arg(4).as_list() {
                if let Some(id) = r.as_ref() {
                    held_by.set(id, s.id);
                }
            }
        }
    }
    for s in e.of_type("IFCBUILDINGSTOREY") {
        holders.set(s.id, s);
    }
    if holders.keys.is_empty() {
        let tl: Vec<(u32, &Entity)> = tops.iter().map(|(k, v)| (*k, *v)).collect();
        for (id, s) in tl {
            holders.set(id, s);
            for (el, h) in held_by.iter() {
                if *h == id {
                    storey_of.insert(*el, id);
                }
            }
        }
    }
    let hl: Vec<&Entity> = holders.iter().map(|(_, s)| *s).collect();
    let mut storeys: Vec<Storey> = hl
        .into_iter()
        .map(|s| {
            let name = if s.arg(2).truthy() {
                s.arg(2).js_string()
            } else if s.arg(7).truthy() {
                s.arg(7).js_string()
            } else {
                format!("{} {}", level_word(&s.ty).unwrap_or("Level"), s.id)
            };
            let own = if s.ty == "IFCBUILDINGSTOREY" { s.arg(9).number() } else { 0.0 };
            let z = if own != 0.0 && !own.is_nan() { own } else { apply4(&rd.placement(s.arg(5), 0), &[0.0; 3])[2] };
            Storey { id: s.id, name, elev: z * unit, kind: if s.ty != "IFCBUILDINGSTOREY" { level_word(&s.ty) } else { None } }
        })
        .collect();
    storeys.sort_by(|a, b| a.elev.partial_cmp(&b.elev).unwrap_or(std::cmp::Ordering::Equal).then(a.id.cmp(&b.id)));

    // properties
    let pset_values = |pset: Option<&Entity>| -> Map<String, Value> {
        let mut o = Map::new();
        let Some(pset) = pset else { return o };
        let list = match pset.ty.as_str() {
            "IFCPROPERTYSET" => pset.arg(4).as_list(),
            "IFCELEMENTQUANTITY" => pset.arg(5).as_list(),
            _ => &[],
        };
        for r in list {
            let Some(p) = get(r) else { continue };
            let name = if p.arg(0).truthy() { p.arg(0).js_string() } else { String::new() };
            let v = prop_value(p);
            if !name.is_empty() && !v.is_null() && !o.contains_key(&name) {
                o.insert(name, v);
            }
        }
        o
    };
    let mut props: HashMap<u32, Map<String, Value>> = HashMap::new();
    for rel in e.of_type("IFCRELDEFINESBYPROPERTIES") {
        let vals = pset_values(get(rel.arg(5)));
        for r in rel.arg(4).as_list() {
            let Some(id) = r.as_ref() else { continue };
            let mut m = vals.clone();
            if let Some(was) = props.get(&id) {
                for (k, v) in was {
                    m.insert(k.clone(), v.clone());
                }
            }
            props.insert(id, m);
        }
    }
    let mut type_of: HashMap<u32, &Entity> = HashMap::new();
    for rel in e.of_type("IFCRELDEFINESBYTYPE") {
        let Some(t) = get(rel.arg(5)) else { continue };
        for r in rel.arg(4).as_list() {
            if let Some(id) = r.as_ref() {
                type_of.insert(id, t);
            }
        }
    }
    let type_props = |t: Option<&Entity>| -> Map<String, Value> {
        let mut o = Map::new();
        if let Some(t) = t {
            for r in t.arg(5).as_list() {
                for (k, v) in pset_values(get(r)) {
                    o.insert(k, v);
                }
            }
        }
        o
    };

    // systems
    let mut systems = Vec::new();
    let mut system_of: HashMap<u32, (String, Option<&'static str>)> = HashMap::new();
    for rel in e.of_type("IFCRELASSIGNSTOGROUP") {
        let Some(g) = get(rel.arg(6)) else { continue };
        if !g.ty.ends_with("SYSTEM") {
            continue;
        }
        let name = if g.arg(2).truthy() {
            g.arg(2).js_string()
        } else if g.arg(4).truthy() {
            g.arg(4).js_string()
        } else {
            String::new()
        };
        let pre = if g.ty == "IFCDISTRIBUTIONSYSTEM" { g.arg(6).as_enum().unwrap_or("") } else { "" };
        let a4 = if g.arg(4).truthy() { g.arg(4).js_string() } else { String::new() };
        let sys = sys_of(&format!("{name} {pre} {a4}"));
        systems.push(System { id: g.id, name: name.clone(), sys });
        for r in rel.arg(4).as_list() {
            if let Some(id) = r.as_ref() {
                system_of.entry(id).or_insert_with(|| (name.clone(), sys));
            }
        }
    }

    // ports
    let mut port_owner: Ordered<Option<u32>, Option<u32>> = Ordered::new();
    for rel in e.of_type("IFCRELNESTS") {
        let host = get(rel.arg(4)).map(|h| h.id);
        for r in rel.arg(5).as_list() {
            if get(r).is_some_and(|p| p.ty == "IFCDISTRIBUTIONPORT") {
                port_owner.set(r.as_ref(), host);
            }
        }
    }
    for rel in e.of_type("IFCRELCONNECTSPORTTOELEMENT") {
        port_owner.set(rel.arg(4).as_ref(), rel.arg(5).as_ref());
    }
    let mut links = Vec::new();
    for rel in e.of_type("IFCRELCONNECTSPORTS") {
        let a = port_owner.get(&rel.arg(4).as_ref()).copied().flatten();
        let b = port_owner.get(&rel.arg(5).as_ref()).copied().flatten();
        if let (Some(a), Some(b)) = (a, b) {
            if a != b && a != 0 && b != 0 {
                links.push((a, b));
            }
        }
    }
    let mut ports_of: HashMap<u32, Vec<Port>> = HashMap::new();
    let owners: Vec<(Option<u32>, Option<u32>)> = port_owner.iter().map(|(k, v)| (*k, *v)).collect();
    for (pid, owner) in owners {
        let Some(p) = pid.and_then(|id| e.get(id)) else { continue };
        if !p.arg(5).truthy() {
            continue;
        }
        let m = rd.placement(p.arg(5), 0);
        let port = Port {
            p: rd.scaled(apply4(&m, &[0.0; 3])),
            dir: norm(dir4(&m, &[0.0, 0.0, 1.0])),
            flow: p.arg(7).as_enum().filter(|s| !s.is_empty()).map(str::to_string),
            name: p.arg(2).as_str().unwrap_or("").to_string(),
        };
        // (a port whose owner is not known stays with no element)
        if let Some(o) = owner {
            ports_of.entry(o).or_default().push(port);
        }
    }

    // (a room hangs on its storey by IfcRelAggregates, not IfcRelContainedInSpatialStructure)
    let mut space_storey: HashMap<u32, u32> = HashMap::new();
    for rel in e.of_type("IFCRELAGGREGATES") {
        let Some(s) = get(rel.arg(4)) else { continue };
        if !LEVELS.contains(&s.ty.as_str()) {
            continue;
        }
        for r in rel.arg(5).as_list() {
            if let Some(id) = r.as_ref() {
                space_storey.insert(id, s.id);
            }
        }
    }
    let mut elements = Vec::new();
    let mut spaces = Vec::new();
    let ents: Vec<&Entity> = e.list.iter().collect();
    for ent in ents {
        if ent.ty == "IFCSPACE" {
            // a room: its number and name, and its box
            let own = props.get(&ent.id).cloned().unwrap_or_default();
            let m = rd.placement(ent.arg(5), 0);
            let reps: Vec<Arg> = get(ent.arg(6)).map(|r| r.arg(2).as_list().to_vec()).unwrap_or_default();
            let bx = body_box(&rd, &reps, &m);
            spaces.push(Element {
                id: ent.id,
                ifc: ent.ty.clone(),
                kind: "space",
                name: if ent.arg(2).truthy() { ent.arg(2).js_string() } else { String::new() },
                // (its long name: the room's name; its name is its number)
                ty: if ent.arg(7).truthy() { ent.arg(7).js_string() } else { String::new() },
                tag: None,
                storey: storey_of.get(&ent.id).or(space_storey.get(&ent.id)).copied(),
                system: None,
                sys: None,
                cfm: None,
                size: None,
                bbox: bx,
                axis: None,
                ports: vec![],
                props: own,
                box_only: false,
                revit: None,
                revit_id: None,
            });
            continue;
        }
        let Some(mut kind) = kind_of(&ent.ty) else { continue };
        let t = type_of.get(&ent.id).copied();
        let own = props.get(&ent.id).cloned().unwrap_or_default();
        let mut all = type_props(t);
        for (k, v) in own {
            all.insert(k, v);
        }
        let s_or = |a: &Arg| if a.truthy() { a.js_string() } else { String::new() };
        let name = s_or(ent.arg(2));
        let obj_type = s_or(ent.arg(4));
        let tname = t.map(|t| s_or(t.arg(2))).unwrap_or_default();
        let family = first_truthy(&all, &["Family", "FamilyName", "Family Name"]).map(js::string_of).unwrap_or_default();
        let type_name = first_truthy(&all, &["Type", "TypeName", "Type Name"])
            .map(js::string_of)
            .unwrap_or_else(|| tname.clone());
        let fam_type = if let Some(v) = all.get("Family and Type").filter(|v| js::truthy(v)) {
            js::string_of(v)
        } else if !family.is_empty() {
            format!("{family}: {type_name}")
        } else if !obj_type.is_empty() {
            obj_type.clone()
        } else if !tname.is_empty() {
            tname.clone()
        } else {
            name.clone()
        };
        let cat = first_truthy(&all, &["Category"]).map(js::string_of).unwrap_or_default();
        let words = format!("{name} {obj_type} {tname} {fam_type} {cat} {}", t.map(|t| t.ty.as_str()).unwrap_or(""));
        if PIPE.is_match(&words) {
            continue;
        }
        if kind.ends_with('?') {
            kind = if K_VAV.is_match(&words) {
                "vav"
            } else if (K_SEG.is_match(&words) && (duct_word(&words) || seg_other(&words))) && !K_FITACC.is_match(&words) {
                "segment"
            } else if K_FIT.is_match(&words) {
                "fitting"
            } else if K_TERM.is_match(&words) {
                "terminal"
            } else if K_DAMP.is_match(&words) {
                "damper"
            } else if K_EQ.is_match(&words) {
                "equipment"
            } else {
                continue;
            };
        }
        let _ = &K_SEG_NOT_FITTINGS;
        if kind == "terminal" && T_VAV.is_match(&words) {
            kind = "vav";
        }
        let m = rd.placement(ent.arg(5), 0);
        let reps: Vec<Arg> = get(ent.arg(6)).map(|r| r.arg(2).as_list().to_vec()).unwrap_or_default();
        let sol = rd.solids(&reps, &m);
        let mut pts = rd.body_points(&reps, &m);
        for s in &sol {
            pts.extend(s.corners.iter().copied());
        }
        if pts.is_empty() {
            pts.push(rd.scaled(apply4(&m, &[0.0; 3])));
        }
        let bx = BoxF {
            min: [0, 1, 2].map(|k| js::min(pts.iter().map(|p| p[k]))),
            max: [0, 1, 2].map(|k| js::max(pts.iter().map(|p| p[k]))),
        };
        let box_only = rvtduct::is_record_box(&all);
        let size_text = prop(&all, "Size").or_else(|| prop(&all, "Overall Size"));
        let mut size = size_text.and_then(|v| if js::truthy(v) { parse_size_text(&js::string_of(v), mm) } else { None });
        let inch = |v: Option<&Value>| {
            let n = js::plus(v);
            if n.is_finite() { n * unit * 12.0 } else { f64::NAN }
        };
        if size.is_none() {
            let (w, hh, dia) = (inch(all.get("Width")), inch(all.get("Height")), inch(all.get("Diameter")));
            if dia > 0.0 {
                size = Some(Size::new("round", dia, dia));
            } else if w > 0.0 && hh > 0.0 {
                size = Some(Size::new("rect", w, hh));
            }
        }
        let mut axis = None;
        let mut revit = None;
        if kind == "segment" {
            let s = if !box_only { sol.iter().find(|x| js::hypot(&sub(&x.b, &x.a)) > 1e-3) } else { None };
            let said = if box_only { rvtduct::revit_shape(&all, &format!("{name} {obj_type}")) } else { None };
            if box_only && size.is_none() {
                let nw = inch(all.get("NominalDiameterOrWidth"));
                let nh = inch(all.get("NominalHeight"));
                if nw > 0.0 {
                    size = Some(if said == Some("round") || !(nh > 0.0) {
                        Size::new("round", nw, nw)
                    } else {
                        Size::new(if said == Some("oval") { "oval" } else { "rect" }, nw, nh)
                    });
                }
            }
            let own_size = size.clone();
            let length = js::plus(all.get("Length"));
            let real = if box_only {
                rvtduct::rebuild_duct(
                    &bx,
                    ports_of.get(&ent.id).map(Vec::as_slice).unwrap_or(&[]),
                    (length > 0.0).then_some(length * unit),
                    own_size.as_ref(),
                    said,
                )
            } else {
                None
            };
            if box_only {
                revit = Some(Revit { how: real.as_ref().map(|r| r.how), shape: said, own: false });
            }
            if let Some(r) = &real {
                axis = Some((r.a, r.b));
                if size.is_none() {
                    size = Some(r.size.clone());
                }
            } else if let Some(s) = s {
                axis = Some((s.a, s.b));
                if size.is_none() {
                    let along = norm(sub(&s.b, &s.a));
                    let flat_x = s.x_dir[2].abs() < 0.7 || along[2].abs() > 0.7;
                    size = Some(if s.shape == "round" {
                        Size::new("round", s.x * 12.0, s.x * 12.0)
                    } else if flat_x {
                        Size::new("rect", s.x * 12.0, s.y * 12.0)
                    } else {
                        Size::new("rect", s.y * 12.0, s.x * 12.0)
                    });
                }
            } else if let Some((pa, pb, k)) = port_axis(ports_of.get(&ent.id), &bx) {
                axis = Some((pa, pb));
                if size.is_none() {
                    let ext: V3 = [0, 1, 2].map(|j| bx.max[j] - bx.min[j]);
                    let o: Vec<usize> = (0..3).filter(|&j| j != k).collect();
                    size = Some(if k == 2 {
                        Size::new("rect", ext[o[0]] * 12.0, ext[o[1]] * 12.0)
                    } else {
                        Size::new("rect", ext[if o[0] == 2 { o[1] } else { o[0] }] * 12.0, ext[2] * 12.0)
                    });
                }
            } else {
                let ext: V3 = [0, 1, 2].map(|j| bx.max[j] - bx.min[j]);
                let mx = js::max(ext);
                let k = ext.iter().position(|v| *v == mx).unwrap_or(usize::MAX);
                let c: V3 = [0, 1, 2].map(|j| (bx.min[j] + bx.max[j]) / 2.0);
                let (mut a, mut b) = (c, c);
                if k < 3 {
                    a[k] = bx.min[k];
                    b[k] = bx.max[k];
                }
                axis = Some((a, b));
                if size.is_none() {
                    let o: Vec<usize> = (0..3).filter(|&j| j != k).collect();
                    let at = |i: usize| o.get(i).map(|&j| ext[j]).unwrap_or(f64::NAN);
                    size = Some(if k == 2 {
                        Size::new("rect", at(0) * 12.0, at(1) * 12.0)
                    } else {
                        let w = if o.first() == Some(&2) { at(1) } else { at(0) };
                        Size::new("rect", w * 12.0, ext[2] * 12.0)
                    });
                }
            }
            if box_only && real.is_none() && own_size.is_none() {
                if let (Some(sz), Some(sd)) = (&size, said) {
                    if sd != "rect" {
                        size = Some(if sd == "round" {
                            let v = (sz.w + sz.d) / 2.0;
                            Size::new("round", v, v)
                        } else {
                            Size { shape: "oval".into(), ..sz.clone() }
                        });
                    }
                }
            }
        }
        let size = size.map(|s| Size { w: round3(s.w), d: round3(s.d), ..s });
        let sys_in = system_of.get(&ent.id);
        let sys_name = prop(&all, "System Name")
            .or_else(|| prop(&all, "System Classification"))
            .or_else(|| prop(&all, "System Type"))
            .map(js::string_of)
            .or_else(|| sys_in.map(|s| s.0.clone()))
            .unwrap_or_default();
        let cfm_raw = prop(&all, "Flow").or_else(|| prop(&all, "Air Flow")).or_else(|| prop(&all, "Airflow")).or_else(|| prop(&all, "Actual Flow"));
        let mut cfm = f64::NAN;
        match cfm_raw {
            Some(Value::String(s)) => {
                let n = js::parse_float(&s.replace(',', ""));
                if n.is_finite() {
                    cfm = if Regex::new(r"(?i)L/s").unwrap().is_match(s) {
                        n * 2.11888
                    } else if Regex::new(r"(?i)m3|m³").unwrap().is_match(s) {
                        n * 2118.88
                    } else {
                        n
                    };
                }
            }
            Some(Value::Number(n)) => {
                let n = n.as_f64().unwrap_or(f64::NAN);
                if n.is_finite() {
                    cfm = if unit == 1.0 { n } else { n * 2118.88 };
                }
            }
            _ => {}
        }
        let tag = prop(&all, "Mark").map(js::string_of).unwrap_or_default().trim().to_string();
        let revit_id = if box_only && kind == "segment" {
            let t7 = match ent.arg(7) {
                Arg::Null => String::new(),
                a => a.js_string(),
            };
            (!t7.is_empty() && t7.bytes().all(|c| c.is_ascii_digit())).then_some(t7)
        } else {
            None
        };
        elements.push(Element {
            id: ent.id,
            ifc: ent.ty.clone(),
            kind,
            name,
            ty: fam_type,
            tag: (!tag.is_empty()).then_some(tag),
            storey: storey_of.get(&ent.id).copied(),
            system: (!sys_name.is_empty()).then(|| sys_name.clone()),
            sys: sys_of(&sys_name).or(sys_in.and_then(|s| s.1)),
            cfm: (cfm > 0.0).then(|| js::round(cfm)),
            size,
            bbox: bx,
            axis,
            ports: ports_of.get(&ent.id).cloned().unwrap_or_default(),
            props: all,
            box_only,
            revit,
            revit_id,
        });
    }
    if let Some(Value::Object(p)) = params {
        own_sizes(&mut elements, p, unit);
    }
    if !elements.iter().any(|e| e.kind == "segment") {
        warnings.push("No duct segments in this model".to_string());
    }
    Ok(Model { schema, unit, storeys, systems, elements, spaces, links, warnings })
}

/// `\bDucts?\b(?! Fittings)` matched some other way ("DUCTSEGMENTTYPE", "Duct Segment", "Flex Duct").
fn seg_other(words: &str) -> bool {
    re!(OTHER, r"(?i)DUCTSEGMENTTYPE|Duct Segment|Flex Duct");
    OTHER.is_match(words)
}

/// A conversion's measure: its value component as a number.
fn measure_of(e: &Step, a: &Arg) -> Option<f64> {
    let mw = e.deref(a)?;
    let v = match mw.arg(0) {
        Arg::Typed(_, v) => match v.as_ref() {
            Arg::Num(n) => Some(*n),
            _ => None,
        },
        Arg::Num(n) => Some(*n),
        _ => None,
    };
    v.filter(|v| v.is_finite())
}

/// A body's box from all its points (a room's).
fn body_box(rd: &Reader, reps: &[Arg], m: &M4) -> BoxF {
    let sol = rd.solids(reps, m);
    let mut pts = rd.body_points(reps, m);
    for s in &sol {
        pts.extend(s.corners.iter().copied());
    }
    if pts.is_empty() {
        pts.push(rd.scaled(apply4(m, &[0.0; 3])));
    }
    BoxF {
        min: [0, 1, 2].map(|k| js::min(pts.iter().map(|p| p[k]))),
        max: [0, 1, 2].map(|k| js::max(pts.iter().map(|p| p[k]))),
    }
}

/// The ducts the Revit reader wrote as boxes take Revit's own size, learned from this file's ducts rebuilt from their
/// connectors. -> how many took their size
pub fn own_sizes(elements: &mut [Element], params: &Map<String, Value>, unit: f64) -> usize {
    let idx: Vec<usize> = (0..elements.len())
        .filter(|&i| {
            let e = &elements[i];
            e.kind == "segment" && e.box_only && e.revit_id.as_ref().is_some_and(|id| params.get(id).is_some_and(Value::is_array))
        })
        .collect();
    if idx.is_empty() {
        return 0;
    }
    let lens: Vec<HashMap<String, f64>> = idx.iter().map(|&i| rvtduct::param_lengths(&params[elements[i].revit_id.as_ref().unwrap()])).collect();
    let samples: Vec<rvtduct::Sample> = idx
        .iter()
        .zip(&lens)
        .filter(|(i, _)| elements[**i].revit.as_ref().is_some_and(|r| r.how == Some("ports")) && elements[**i].size.is_some())
        .map(|(i, l)| {
            let s = elements[*i].size.as_ref().unwrap();
            rvtduct::Sample { shape: s.shape.clone(), w: s.w, d: s.d, lengths: l }
        })
        .collect();
    let Some(learned) = rvtduct::learn_size_params(&samples) else { return 0 };
    let mut n = 0;
    for (k, &i) in idx.iter().enumerate() {
        let said = elements[i].revit.as_ref().and_then(|r| r.shape);
        let Some(own) = rvtduct::own_size_of(&lens[k], &learned, said) else { continue };
        let shape = said.or(if own.shape == "round" { Some("round") } else { None });
        let e = &mut elements[i];
        let length = js::plus(e.props.get("Length"));
        let real = rvtduct::rebuild_duct(&e.bbox, &e.ports, (length > 0.0).then_some(length * unit), Some(&own), shape);
        if let Some(r) = &real {
            e.axis = Some((r.a, r.b));
        }
        e.size = Some(Size { shape: own.shape.clone(), w: round3(own.w), d: round3(own.d) });
        let how = match &real {
            Some(r) => Some(r.how),
            None => e.revit.as_ref().and_then(|r| r.how),
        };
        e.revit = Some(Revit { how, shape: shape.or(said), own: true });
        n += 1;
    }
    n
}
