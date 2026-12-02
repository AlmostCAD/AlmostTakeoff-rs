//! A takeoff from a building model (ifcTakeoff.js): the duct of one level put together into the design takeoff AlmostCAD
//! TAKEOFF builds — duct lines with their plan points, sizes and heights, how each starts and ends (a tap, a tee, a VAV
//! box's inlet or outlet, a unit, a drop to an air device, a riser, a cap), the air devices with their runouts, the VAV
//! boxes, the units, the rooms, the heights the model shows, and its notes.

use crate::geom::V3;
use crate::ifc::{Element, Model, sys_of};
use crate::js::{self, jnum, r3};
use crate::rvtduct::{BoxF, Size};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const SLACK: f64 = 2.0 / 12.0;
const RUNOUT_FT: f64 = 25.0;

/// A level that holds duct: its storey (None: the duct on no level), name, height and how many duct pieces.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub id: Option<u32>,
    pub name: String,
    pub elev: f64,
    pub kind: Option<&'static str>,
    pub ducts: usize,
}

/// The levels that hold duct, lowest first.
pub fn ifc_storeys(model: &Model) -> Vec<Level> {
    let mut count: HashMap<Option<u32>, usize> = HashMap::new();
    for e in &model.elements {
        if e.kind == "segment" {
            *count.entry(e.storey).or_default() += 1;
        }
    }
    let mut list: Vec<Level> = model
        .storeys
        .iter()
        .filter(|s| count.contains_key(&Some(s.id)))
        .map(|s| Level { id: Some(s.id), name: s.name.clone(), elev: s.elev, kind: s.kind, ducts: count[&Some(s.id)] })
        .collect();
    if let Some(&n) = count.get(&None) {
        list.push(Level { id: None, name: "Not on a level".into(), elev: 0.0, kind: None, ducts: n });
    }
    list
}

// ── small vector helpers on plan (2) or model (3) points ──
fn sub(a: &[f64], b: &[f64]) -> Vec<f64> {
    a.iter().zip(b).map(|(x, y)| x - y).collect()
}
fn add(a: &[f64], b: &[f64]) -> Vec<f64> {
    a.iter().zip(b).map(|(x, y)| x + y).collect()
}
fn mul_s(a: &[f64], s: f64) -> Vec<f64> {
    a.iter().map(|x| x * s).collect()
}
fn len(a: &[f64]) -> f64 {
    js::hypot(a)
}
fn unit(a: &[f64]) -> Vec<f64> {
    let l = len(a);
    let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
    a.iter().map(|x| x / l).collect()
}
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn center(b: &BoxF) -> V3 {
    [0, 1, 2].map(|k| (b.min[k] + b.max[k]) / 2.0)
}
fn box_dist(p: &[f64], b: &BoxF) -> f64 {
    js::hypot(&[0, 1, 2].map(|k| 0f64.max(b.min[k] - p[k]).max(p[k] - b.max[k])))
}
fn area_of(s: Option<&Size>) -> f64 {
    match s {
        None => 0.0,
        Some(s) if s.shape == "round" => std::f64::consts::PI * s.w * s.w / 4.0,
        Some(s) => s.w * s.d,
    }
}
fn max_side(s: Option<&Size>) -> f64 {
    s.map(|s| s.w.max(if s.d.is_nan() { 0.0 } else { s.d })).unwrap_or(0.0)
}
fn same_size(a: Option<&Size>, b: Option<&Size>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.shape == b.shape && (a.w - b.w).abs() < 0.3 && (a.d - b.d).abs() < 0.3,
        _ => false,
    }
}
fn collinear(a: Option<&Vec<f64>>, b: Option<&Vec<f64>>, c: &[f64]) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return false };
    let u = sub(b, a);
    let v = sub(c, b);
    let (lu, lv) = (len(&u), len(&v));
    if lu < 1e-6 || lv < 1e-6 {
        return true;
    }
    ((u[0] * v[1] - u[1] * v[0]) / (lu * lv)).abs() < 0.02 && dot(&u, &v) > 0.0
}
fn corner_of(p: &[f64], d: &[f64], q: &[f64], e: &[f64]) -> Option<Vec<f64>> {
    let den = d[0] * e[1] - d[1] * e[0];
    if den.abs() < 1e-6 {
        return None;
    }
    let t = ((q[0] - p[0]) * e[1] - (q[1] - p[1]) * e[0]) / den;
    Some(vec![r3(p[0] + d[0] * t), r3(p[1] + d[1] * t)])
}

/// Inches from a size in a type name: '10 Neck', '12 x 12 Connection'.
fn neck_of(text: &str) -> Option<Vec<f64>> {
    static TWO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)([0-9]+(?:\.[0-9]+)?)\s*(?:"|in)?\s*[x×]\s*([0-9]+(?:\.[0-9]+)?)\s*(?:"|in)?\s*(?:connection|neck)"#).unwrap()
    });
    static ONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)([0-9]+(?:\.[0-9]+)?)\s*(?:"|in)?\s*(?:neck|ø|round)"#).unwrap());
    if let Some(m) = TWO.captures(text) {
        return Some(vec![js::number_of_str(&m[1]), js::number_of_str(&m[2])]);
    }
    ONE.captures(text).map(|r| vec![js::number_of_str(&r[1])])
}
fn face_of(text: &str) -> Option<[f64; 2]> {
    static F: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?i)([0-9]+(?:\.[0-9]+)?)\s*(?:"|in)?\s*[x×]\s*([0-9]+(?:\.[0-9]+)?)\s*(?:"|in)?\s*(?:face)?"#).unwrap());
    F.captures(text).map(|m| [js::number_of_str(&m[1]), js::number_of_str(&m[2])])
}
fn size_out(s: Option<&Size>) -> Value {
    match s {
        None => Value::Null,
        Some(s) if s.shape == "round" => json!([jnum(r3(s.w))]),
        Some(s) if s.shape == "oval" => json!([jnum(r3(s.w)), jnum(r3(s.d)), "o"]),
        Some(s) => json!([jnum(r3(s.w)), jnum(r3(s.d))]),
    }
}
/// A size rounded to the shop's half inch.
fn tidy(s: Option<&Size>) -> Option<Size> {
    s.map(|s| Size { shape: s.shape.clone(), w: js::round(s.w * 2.0) / 2.0, d: js::round(s.d * 2.0) / 2.0 })
}

/// An air device's box cut to its face, centred on its neck's port, when its box is more than 6" bigger than the face.
fn face_box(t: &Element) -> BoxF {
    let b = &t.bbox;
    let Some(f) = face_of(&t.ty) else { return b.clone() };
    let ext = [b.max[0] - b.min[0], b.max[1] - b.min[1]];
    let (fw, fd) = if (ext[0] >= ext[1]) == (f[0] >= f[1]) { (f[0] / 12.0, f[1] / 12.0) } else { (f[1] / 12.0, f[0] / 12.0) };
    if ext[0] <= fw + 0.5 && ext[1] <= fd + 0.5 {
        return b.clone();
    }
    let port = if t.ports.len() == 1 { Some(t.ports[0].p) } else { None };
    let c = match port {
        Some(p) if p[0] >= b.min[0] && p[0] <= b.max[0] && p[1] >= b.min[1] && p[1] <= b.max[1] => p,
        _ => center(b),
    };
    BoxF { min: [c[0] - fw / 2.0, c[1] - fd / 2.0, b.min[2]], max: [c[0] + fw / 2.0, c[1] + fd / 2.0, b.max[2]] }
}

/// The takeoff's view of one element of the level.
#[derive(Clone)]
struct El {
    /// Its place in the model's elements.
    src: usize,
    id: u32,
    kind: &'static str,
    ty: String,
    tag: Option<String>,
    sys: Option<&'static str>,
    system: Option<String>,
    cfm: Option<f64>,
    size: Option<Size>,
    bx: BoxF,
    big: Option<BoxF>,
    a: V3,
    b: V3,
    ports: Vec<V3>,
    box_only: bool,
    revit: Option<crate::ifc::Revit>,
}

/// An insertion-ordered set of ids.
#[derive(Default, Clone)]
struct IdSet(Vec<u32>);
impl IdSet {
    fn add(&mut self, id: u32) {
        if !self.0.contains(&id) {
            self.0.push(id);
        }
    }
    fn has(&self, id: u32) -> bool {
        self.0.contains(&id)
    }
}

#[derive(Clone, Copy)]
struct Cont {
    seg: u32,
    end: usize,
    via: Option<u32>,
}

#[derive(Clone)]
struct Branch {
    main: Option<u32>,
    branch: u32,
    branch_end: usize,
    via: Option<u32>,
    on_side: bool,
}

struct Tee {
    feed: u32,
    feed_end: usize,
    outs: Vec<(u32, usize)>,
}

#[derive(Clone, Copy)]
struct Link {
    seg: u32,
    enter: usize,
    via: Option<u32>,
}

/// How a duct line starts or ends.
#[derive(Clone, Debug)]
enum End {
    Tee(Option<Vec<String>>),
    Tap(Option<String>),
    Unit(String),
    Vav(&'static str, String),
    Drop(Option<String>),
    Riser,
    Cap,
}
impl End {
    fn k(&self) -> &'static str {
        match self {
            End::Tee(_) => "tee",
            End::Tap(_) => "tap",
            End::Unit(_) => "unit",
            End::Vav(k, _) => k,
            End::Drop(_) => "drop",
            End::Riser => "riser",
            End::Cap => "cap",
        }
    }
    fn json(&self) -> Value {
        match self {
            End::Tee(Some(w)) => json!({ "k": "tee", "with": w }),
            End::Tee(None) => json!({ "k": "tee" }),
            End::Tap(Some(on)) => json!({ "k": "tap", "on": on }),
            End::Tap(None) => json!({ "k": "cap" }),
            End::Unit(t) => json!({ "k": "unit", "tag": t }),
            End::Vav(k, t) => json!({ "k": k, "tag": t }),
            End::Drop(Some(g)) => json!({ "k": "drop", "grille": g }),
            End::Drop(None) => json!({ "k": "drop" }),
            End::Riser => json!({ "k": "riser" }),
            End::Cap => json!({ "k": "cap" }),
        }
    }
}

struct Run {
    id: String,
    sys: &'static str,
    pts: Vec<Vec<f64>>,
    sizes: Vec<Option<Size>>,
    zs: Vec<f64>,
    start: End,
    end: End,
    chain: usize,
    round: bool,
    length: f64,
}

/// The counts of a level's ducts the Revit reader wrote as boxes (revitCounts).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RevitCounts {
    pub ducts: usize,
    pub real: usize,
    pub box_only: usize,
    pub round: usize,
    pub oval: usize,
    pub fittings: usize,
    pub own: usize,
    pub box_runs: Option<Vec<String>>,
}

impl RevitCounts {
    pub fn json(&self) -> Value {
        let mut o = Map::new();
        o.insert("ducts".into(), json!(self.ducts));
        o.insert("real".into(), json!(self.real));
        o.insert("box".into(), json!(self.box_only));
        o.insert("round".into(), json!(self.round));
        o.insert("oval".into(), json!(self.oval));
        o.insert("fittings".into(), json!(self.fittings));
        if self.own > 0 {
            o.insert("own".into(), json!(self.own));
        }
        if let Some(b) = &self.box_runs {
            o.insert("boxRuns".into(), json!(b));
        }
        Value::Object(o)
    }
}

fn revit_counts(segs: &[&El], els: &[El]) -> Option<RevitCounts> {
    let boxed: Vec<&&El> = segs.iter().filter(|s| s.revit.is_some()).collect();
    if boxed.is_empty() {
        return None;
    }
    let real: Vec<&&&El> = boxed.iter().filter(|s| s.revit.as_ref().unwrap().how.is_some()).collect();
    Some(RevitCounts {
        ducts: boxed.len(),
        real: real.len(),
        box_only: boxed.len() - real.len(),
        round: real.iter().filter(|s| s.revit.as_ref().unwrap().shape == Some("round")).count(),
        oval: real.iter().filter(|s| s.revit.as_ref().unwrap().shape == Some("oval")).count(),
        fittings: els.iter().filter(|e| e.kind == "fitting" && e.box_only).count(),
        own: boxed.iter().filter(|s| s.revit.as_ref().unwrap().own).count(),
        box_runs: None,
    })
}

/// A count as the windows write one (1,234).
pub fn num(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The counts in a few words: "8 of 9 ducts at their Revit size, 1 from its box only".
pub fn revit_line(c: &RevitCounts) -> String {
    if c.ducts == 0 {
        return String::new();
    }
    let who = if c.real == c.ducts {
        match c.ducts {
            1 => "the duct".to_string(),
            2 => "both ducts".to_string(),
            n => format!("all {} ducts", num(n)),
        }
    } else {
        format!("{} of {} ducts", num(c.real), num(c.ducts))
    };
    let its = if c.real == 1 { "its" } else { "their" };
    let bx = if c.box_only > 0 {
        format!(", {} from {} box only", num(c.box_only), if c.box_only == 1 { "its" } else { "their" })
    } else {
        String::new()
    };
    format!("{who} at {its} Revit size{bx}")
}

/// The note for a Revit file's fittings, written as boxes.
pub const REVIT_FITTINGS: &str =
    "The file has its fittings as boxes: they only join the duct lines here, and AlmostCAD puts in fittings of its own from the duct.";
/// The note for the ducts that took Revit's own size.
pub fn own_size_words(n: usize) -> String {
    format!("Sizes read from Revit's own Width, Height and Diameter on {} {}.", num(n), if n == 1 { "duct" } else { "ducts" })
}

/// What the counts say, in the notes.
pub fn revit_words(c: &RevitCounts) -> Vec<String> {
    let mut out = Vec::new();
    if c.real > 0 {
        let one = c.real == 1;
        let who = if c.real == c.ducts {
            match c.ducts {
                1 => "The duct".to_string(),
                2 => "Both ducts".to_string(),
                n => format!("All {} ducts", num(n)),
            }
        } else {
            format!("{} of the {} ducts", num(c.real), num(c.ducts))
        };
        let shapes = if one {
            if c.round > 0 {
                "round".to_string()
            } else if c.oval > 0 {
                "flat oval".to_string()
            } else {
                String::new()
            }
        } else {
            let mut v = Vec::new();
            if c.round > 0 {
                v.push(format!("{} round", num(c.round)));
            }
            if c.oval > 0 {
                v.push(format!("{} flat oval", num(c.oval)));
            }
            v.join(" and ")
        };
        out.push(format!(
            "{who} came in at {} Revit size, worked out from {} connectors and the box Revit keeps for {}{}.",
            if one { "its" } else { "their" },
            if one { "its" } else { "their" },
            if one { "it" } else { "each" },
            if shapes.is_empty() { String::new() } else { format!(" ({shapes}, as Revit says)") }
        ));
    }
    if c.own > 0 {
        out.push(own_size_words(c.own));
    }
    if c.box_only > 0 {
        let one = c.box_only == 1;
        let lines = match &c.box_runs {
            Some(b) if !b.is_empty() => {
                if b.len() > 1 {
                    format!(" ({} and {})", b[..b.len() - 1].join(", "), b[b.len() - 1])
                } else {
                    format!(" ({})", b[0])
                }
            }
            _ => String::new(),
        };
        out.push(format!(
            "{} {} came in from {} box only{lines}: the file places neither of {} connectors and gives no length or size for {}. A box is right only for a duct square to the building: check {} size and which way {}.",
            num(c.box_only),
            if one { "duct" } else { "ducts" },
            if one { "its" } else { "their" },
            if one { "its" } else { "their" },
            if one { "it" } else { "them" },
            if one { "its" } else { "their" },
            if one { "it runs" } else { "they run" },
        ));
    }
    if c.fittings > 0 {
        out.push(REVIT_FITTINGS.to_string());
    }
    out
}

/// The level's takeoff, with its Revit counts (when the level has ducts the Revit reader wrote as boxes).
pub struct Takeoff {
    pub json: Value,
    pub revit: Option<RevitCounts>,
}

/// A level's takeoff (feet). `storey`: the level's id (None: the first level; Some(None): the duct on no level).
/// Like the classic reader, a box read square across that the fittings on it show is round is made round in the model
/// too (a later level's takeoff sees it so).
pub fn takeoff_from_ifc(model: &mut Model, storey: Option<Option<u32>>, name: &str, file: &str) -> Result<Takeoff, String> {
    let levels = ifc_storeys(model);
    let lv = match storey {
        None => levels.first(),
        Some(id) => levels.iter().find(|s| s.id == id).or(levels.first()),
    }
    .cloned()
    .ok_or("This model has no duct")?;
    let elev = lv.elev;
    let on_level = |e: &Element| {
        e.storey == lv.id || (e.storey.is_none() && lv.id.is_some() && e.bbox.min[2] >= elev - 1.0 && e.bbox.min[2] < elev + 30.0)
    };
    let els: Vec<El> = model
        .elements
        .iter()
        .enumerate()
        .filter(|(_, e)| on_level(e))
        .map(|(i, e)| {
            let (a, b) = e.axis.unwrap_or(([f64::NAN; 3], [f64::NAN; 3]));
            let (bx, big) = if e.kind == "terminal" { (face_box(e), Some(e.bbox.clone())) } else { (e.bbox.clone(), None) };
            El {
                src: i,
                id: e.id,
                kind: e.kind,
                ty: e.ty.clone(),
                tag: e.tag.clone(),
                sys: e.sys,
                system: e.system.clone(),
                cfm: e.cfm,
                size: e.size.clone(),
                bx,
                big,
                a,
                b,
                ports: e.ports.iter().map(|p| p.p).collect(),
                box_only: e.box_only,
                revit: e.revit.clone(),
            }
        })
        .collect();
    let mut els = els;
    let pos: HashMap<u32, usize> = els.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
    let segs: Vec<usize> = (0..els.len()).filter(|&i| els[i].kind == "segment" && e_len(&els[i]) > 1e-3).collect();
    let others: Vec<usize> = (0..els.len()).filter(|&i| els[i].kind != "segment").collect();
    let seg_set: HashSet<u32> = segs.iter().map(|&i| els[i].id).collect();
    let by_id = |id: u32| pos.get(&id).copied();

    // ── who touches whom
    let mut nbr: HashMap<u32, IdSet> = els.iter().map(|e| (e.id, IdSet::default())).collect();
    let link = |nbr: &mut HashMap<u32, IdSet>, a: u32, b: u32| {
        if a != b && nbr.contains_key(&a) && nbr.contains_key(&b) {
            nbr.get_mut(&a).unwrap().add(b);
            nbr.get_mut(&b).unwrap().add(a);
        }
    };
    for &(a, b) in &model.links {
        link(&mut nbr, a, b);
    }
    let over = |p: &V3, b: &BoxF, m: f64| {
        p[0] >= b.min[0] - m
            && p[0] <= b.max[0] + m
            && p[1] >= b.min[1] - m
            && p[1] <= b.max[1] + m
            && p[2] - b.max[2] >= -SLACK
            && p[2] - b.max[2] <= 3.0
    };
    let runout_like = |s: Option<&El>| match s {
        None => true,
        Some(s) => match &s.size {
            Some(z) if z.shape == "round" => true,
            Some(z) if z.shape == "rect" => (z.w - z.d).abs() <= 1.0 && z.w <= 16.0,
            _ => false,
        },
    };
    let above = |p: &V3, o: &El, s: Option<&El>| {
        o.kind == "terminal"
            && match &o.big {
                Some(big) => over(p, &o.bx, 0.0) || (runout_like(s) && over(p, big, 0.5)),
                None => over(p, &o.bx, 0.5),
            }
    };
    for &si in &segs {
        let s = &els[si];
        for p in [s.a, s.b] {
            for &oi in &others {
                let o = &els[oi];
                if box_dist(&p, &o.bx) <= SLACK || above(&p, o, Some(s)) {
                    link(&mut nbr, s.id, o.id);
                }
            }
            for &ti in &segs {
                let t = &els[ti];
                if ti != si && [t.a, t.b].iter().any(|q| len(&sub(&p, q)) <= SLACK) {
                    link(&mut nbr, s.id, t.id);
                }
            }
        }
    }
    // a takeoff joined to a damper whose other port joins a duct
    for &(a, b) in &model.links {
        for (d, f) in [(a, b), (b, a)] {
            if by_id(d).map(|i| els[i].kind) != Some("damper") || by_id(f).map(|i| els[i].kind) != Some("fitting") {
                continue;
            }
            for &(x, y) in &model.links {
                if x == d || y == d {
                    let other = if x == d { y } else { x };
                    if seg_set.contains(&other) {
                        link(&mut nbr, other, f);
                    }
                }
            }
        }
    }
    // a fitting on a duct's side
    for &oi in &others {
        let o = &els[oi];
        if o.kind != "fitting" {
            continue;
        }
        let c = center(&o.bx);
        let half = js::max([0, 1, 2].map(|k| o.bx.max[k] - o.bx.min[k])) / 2.0;
        for &si in &segs {
            let s = &els[si];
            if !nbr[&o.id].has(s.id) && dist_to_axis(&c, s) <= max_side(s.size.as_ref()) / 24.0 + half + SLACK {
                link(&mut nbr, s.id, o.id);
            }
        }
    }
    let end_to = |els: &[El], s: &El, o: &El| -> Option<usize> {
        let ports: Option<&Vec<V3>> = if o.kind == "fitting" && o.box_only && o.ports.len() >= 2 { Some(&o.ports) } else { None };
        let d: Vec<f64> = [s.a, s.b]
            .iter()
            .map(|p| {
                if above(p, o, Some(s)) {
                    0.0
                } else if let Some(ps) = ports {
                    js::min(ps.iter().map(|q| len(&sub(p, q))))
                } else if o.kind != "segment" {
                    box_dist(p, &o.bx)
                } else {
                    js::min([o.a, o.b].iter().map(|q| len(&sub(p, q))))
                }
            })
            .collect();
        let _ = els;
        let k = if d[0] <= d[1] { 0 } else { 1 };
        if d[k] > (SLACK * 3.0).max(0.75) {
            return None;
        }
        Some(k)
    };

    // a duct read as a box, square across: round when the fittings on it are round ones
    static ROUNDISH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bround\b|spiral|flex").unwrap());
    for &si in &segs {
        let s = &els[si];
        let Some(z) = &s.size else { continue };
        if z.shape != "rect" || (z.w - z.d).abs() > 1.0 || s.revit.as_ref().is_some_and(|r| r.shape.is_some()) {
            continue;
        }
        let round = nbr[&s.id].0.iter().filter_map(|id| by_id(*id)).any(|oi| {
            let o = &els[oi];
            (o.kind == "fitting" || o.kind == "segment") && ROUNDISH.is_match(&o.ty)
        }) || ROUNDISH.is_match(&s.ty);
        if round {
            let v = js::round((z.w + z.d) / 2.0 * 2.0) / 2.0;
            let ns = Size::new("round", v, v);
            let src = s.src;
            els[si].size = Some(ns.clone());
            model.elements[src].size = Some(ns);
        }
    }

    // ── joins at each duct end
    let mut at: HashMap<u32, [Vec<usize>; 2]> = segs.iter().map(|&i| (els[i].id, [vec![], vec![]])).collect();
    let mut port_linked: HashMap<u32, IdSet> = HashMap::new();
    for &(a, b) in &model.links {
        for (f, s) in [(a, b), (b, a)] {
            port_linked.entry(f).or_default().add(s);
        }
    }
    let via_damper = |f: u32, sid: u32| -> Option<usize> {
        port_linked.get(&f)?.0.iter().filter_map(|id| by_id(*id)).find(|&di| {
            els[di].kind == "damper" && port_linked.get(&els[di].id).is_some_and(|s| s.has(sid))
        })
    };
    let mut side_of: HashMap<u32, u32> = HashMap::new();
    let seg_of = |id: u32| -> Option<usize> { by_id(id).filter(|&i| seg_set.contains(&els[i].id)) };
    for &si in &segs {
        let sid = els[si].id;
        let ns = nbr[&sid].0.clone();
        for oid in ns {
            let Some(oi) = by_id(oid) else { continue };
            let o = &els[oi];
            let lk = if o.kind == "fitting" { port_linked.get(&o.id) } else { None };
            let dmp = match lk {
                Some(l) if !l.has(sid) => via_damper(o.id, sid),
                _ => None,
            };
            if lk.is_some_and(|l| !l.has(sid)) && dmp.is_none() {
                let c = center(&o.bx);
                let better = match side_of.get(&o.id).and_then(|w| seg_of(*w)) {
                    None => true,
                    Some(wi) => dist_to_axis(&c, &els[si]) < dist_to_axis(&c, &els[wi]),
                };
                if side_of.get(&o.id).is_none() || better {
                    side_of.insert(o.id, sid);
                }
                continue;
            }
            let target = dmp.map(|d| &els[d]).unwrap_or(o);
            match end_to(&els, &els[si], target) {
                None => {
                    if o.kind == "fitting" {
                        side_of.insert(o.id, sid);
                    }
                }
                Some(k) => at.get_mut(&sid).unwrap()[k].push(oi),
            }
        }
    }

    // ── how a duct line carries on
    let mut cont: HashMap<(u32, usize), Cont> = HashMap::new();
    let mut branches: Vec<Branch> = Vec::new();
    let mut tees: Vec<Tee> = Vec::new();
    let join = |cont: &mut HashMap<(u32, usize), Cont>, a: u32, ka: usize, b: u32, kb: usize, via: Option<u32>| -> bool {
        if a == b || cont.contains_key(&(a, ka)) || cont.contains_key(&(b, kb)) {
            return false;
        }
        cont.insert((a, ka), Cont { seg: b, end: kb, via });
        cont.insert((b, kb), Cont { seg: a, end: ka, via });
        true
    };
    let end_dir = |s: &El, k: usize| -> Vec<f64> { if k == 0 { unit(&sub(&s.a, &s.b)) } else { unit(&sub(&s.b, &s.a)) } };
    let fittings: Vec<usize> = others.iter().copied().filter(|&i| els[i].kind == "fitting" || els[i].kind == "damper").collect();
    let from_source = |start: u32, not: u32| -> bool {
        let mut seen: HashSet<u32> = [not, start].into_iter().collect();
        let mut queue = vec![start];
        let mut i = 0;
        while i < queue.len() && seen.len() < 60 {
            for &id in nbr.get(&queue[i]).map(|s| s.0.as_slice()).unwrap_or(&[]) {
                if seen.contains(&id) {
                    continue;
                }
                seen.insert(id);
                let Some(oi) = by_id(id) else { continue };
                let k = els[oi].kind;
                if k == "vav" || k == "equipment" {
                    return true;
                }
                if k == "segment" || k == "fitting" || k == "damper" {
                    queue.push(id);
                }
            }
            i += 1;
        }
        false
    };
    let box_gap = |a: &BoxF, b: &BoxF| js::hypot(&[0, 1, 2].map(|k| 0f64.max(a.min[k] - b.max[k]).max(b.min[k] - a.max[k])));
    let line_dist = |p: &V3, s: &El| {
        let ab = sub(&s.b, &s.a);
        let dd = dot(&ab, &ab);
        let t = dot(&sub(p, &s.a), &ab) / if dd == 0.0 { 1.0 } else { dd };
        len(&sub(p, &add(&s.a, &mul_s(&ab, t))))
    };
    for &fi in &fittings {
        let f = &els[fi];
        let Some(lk) = port_linked.get(&f.id) else { continue };
        if lk.0.len() != 1 || side_of.contains_key(&f.id) {
            continue;
        }
        let mut cand = IdSet::default();
        for (oi, o) in els.iter().enumerate() {
            if o.id == f.id || lk.has(o.id) || !(o.kind == "segment" || o.kind == "fitting") || box_gap(&o.bx, &f.bx) > SLACK {
                continue;
            }
            if o.kind == "segment" {
                cand.add(els[oi].id);
            } else {
                for &id in port_linked.get(&o.id).map(|s| s.0.as_slice()).unwrap_or(&[]) {
                    if seg_set.contains(&id) && !lk.has(id) {
                        cand.add(id);
                    }
                }
            }
        }
        let c = center(&f.bx);
        let mut best: Option<(u32, f64)> = None;
        for &id in &cand.0 {
            let d = line_dist(&c, &els[pos[&id]]);
            if best.is_none_or(|b| d < b.1) {
                best = Some((id, d));
            }
        }
        if let Some((id, _)) = best {
            side_of.insert(f.id, id);
        }
    }
    let area = |id: u32| area_of(els[pos[&id]].size.as_ref());
    for &fi in &fittings {
        let fid = els[fi].id;
        let lk = port_linked.get(&fid);
        let mut att: Vec<(u32, usize)> = Vec::new();
        for &si in &segs {
            let sid = els[si].id;
            for k in 0..2 {
                if at[&sid][k].contains(&fi)
                    && (lk.is_none_or(|l| l.has(sid)) || (side_of.contains_key(&fid) && via_damper(fid, sid).is_some()))
                {
                    att.push((sid, k));
                }
            }
        }
        if att.len() == 2 {
            join(&mut cont, att[0].0, att[0].1, att[1].0, att[1].1, Some(fid));
        } else if att.len() >= 3 {
            let ed = |x: &(u32, usize)| end_dir(&els[pos[&x.0]], x.1);
            let stem = if att.len() == 3 {
                att.iter().copied().find(|x| att.iter().filter(|y| *y != x).all(|y| dot(&ed(y), &ed(x)).abs() < 0.35))
            } else {
                None
            };
            let same_sizes = att.iter().all(|x| (area(x.0) - area(att[0].0)).abs() <= 1.0);
            let fed_stem = stem.is_some_and(|st| {
                same_sizes && from_source(st.0, fid) && !att.iter().any(|x| *x != st && from_source(x.0, fid))
            });
            let big = if fed_stem {
                stem.unwrap()
            } else {
                att.iter().copied().fold(att[0], |a, x| if area(x.0) > area(a.0) + 1.0 { x } else { a })
            };
            let rest: Vec<(u32, usize)> = att.iter().copied().filter(|x| *x != big).collect();
            let d_big = ed(&big);
            let square = rest.iter().all(|x| dot(&ed(x), &d_big).abs() < 0.35 && (fed_stem || area(x.0) < area(big.0) - 1.0));
            if square && rest.len() == 2 {
                tees.push(Tee { feed: big.0, feed_end: big.1, outs: rest.clone() });
            } else {
                let mut best: Option<(f64, usize, usize)> = None;
                for i in 0..att.len() {
                    for j in i + 1..att.len() {
                        let opp = -dot(&ed(&att[i]), &ed(&att[j]));
                        let a = area(att[i].0).min(area(att[j].0));
                        let sc = opp * 1e6 + a;
                        if best.is_none_or(|b| sc > b.0) {
                            best = Some((sc, i, j));
                        }
                    }
                }
                let (_, bi, bj) = best.unwrap();
                join(&mut cont, att[bi].0, att[bi].1, att[bj].0, att[bj].1, Some(fid));
                for (i, x) in att.iter().enumerate() {
                    if i != bi && i != bj {
                        branches.push(Branch { main: Some(att[bi].0), branch: x.0, branch_end: x.1, via: Some(fid), on_side: false });
                    }
                }
            }
        } else if att.len() == 1 && side_of.contains_key(&fid) {
            branches.push(Branch { main: side_of.get(&fid).copied(), branch: att[0].0, branch_end: att[0].1, via: Some(fid), on_side: true });
        }
    }
    // duct ends meeting with no fitting between
    for &si in &segs {
        let sid = els[si].id;
        for k in 0..2 {
            if cont.contains_key(&(sid, k)) {
                continue;
            }
            let list = at[&sid][k].clone();
            let t = list.iter().copied().find(|&oi| {
                let o = &els[oi];
                o.kind == "segment" && seg_set.contains(&o.id) && {
                    let kt = end_to(&els, o, &els[si]);
                    !kt.is_some_and(|kt| cont.contains_key(&(o.id, kt)))
                }
            });
            if let Some(ti) = t {
                if let Some(kt) = end_to(&els, &els[ti], &els[si]) {
                    let tid = els[ti].id;
                    join(&mut cont, sid, k, tid, kt, None);
                }
            }
        }
    }
    // a duct's end on another duct's side with no fitting: a branch (a spin-in)
    for &si in &segs {
        let sid = els[si].id;
        for k in 0..2 {
            if cont.contains_key(&(sid, k)) || branches.iter().any(|b| b.branch == sid && b.branch_end == k) {
                continue;
            }
            let p = if k == 0 { els[si].a } else { els[si].b };
            let host = segs.iter().copied().find(|&ti| {
                ti != si && dist_to_axis(&p, &els[ti]) <= SLACK.max(max_side(els[ti].size.as_ref()) / 24.0 + SLACK)
            });
            if let Some(ti) = host {
                branches.push(Branch { main: Some(els[ti].id), branch: sid, branch_end: k, via: None, on_side: true });
            }
        }
    }

    // ── duct lines
    let mut used: HashSet<u32> = HashSet::new();
    let mut chains: Vec<Vec<Link>> = Vec::new();
    for &si in &segs {
        let sid = els[si].id;
        if used.contains(&sid) {
            continue;
        }
        let (mut cur, mut from) = (sid, 0usize);
        let mut seen: HashSet<u32> = [cur].into_iter().collect();
        while let Some(nx) = cont.get(&(cur, from)) {
            if seen.contains(&nx.seg) {
                break;
            }
            seen.insert(nx.seg);
            cur = nx.seg;
            from = 1 - nx.end;
        }
        let mut chain = Vec::new();
        let (mut k, mut via) = (from, None);
        let mut walked: HashSet<u32> = HashSet::new();
        loop {
            if walked.contains(&cur) || used.contains(&cur) {
                break;
            }
            walked.insert(cur);
            used.insert(cur);
            chain.push(Link { seg: cur, enter: k, via });
            let Some(nx) = cont.get(&(cur, 1 - k)).copied() else { break };
            if walked.contains(&nx.seg) {
                break;
            }
            via = nx.via;
            cur = nx.seg;
            k = nx.end;
        }
        chains.push(chain);
    }

    let el_of = |id: u32| &els[pos[&id]];
    let dev_at = |sid: u32, k: usize| -> Vec<usize> {
        at[&sid][k].iter().copied().filter(|&i| matches!(els[i].kind, "terminal" | "vav" | "equipment")).collect()
    };
    let mut chain_of: HashMap<u32, usize> = HashMap::new();
    for (i, c) in chains.iter().enumerate() {
        for x in c {
            chain_of.insert(x.seg, i);
        }
    }
    let start_end = |c: &[Link]| (c[0].seg, c[0].enter);
    let last_end = |c: &[Link]| (c[c.len() - 1].seg, 1 - c[c.len() - 1].enter);
    let mut branch_of: HashMap<(u32, usize), Branch> = HashMap::new();
    for b in &branches {
        branch_of.insert((b.branch, b.branch_end), b.clone());
    }
    let mut tee_out: HashMap<(u32, usize), usize> = HashMap::new();
    let mut tee_feed: HashMap<(u32, usize), usize> = HashMap::new();
    for (ti, t) in tees.iter().enumerate() {
        tee_feed.insert((t.feed, t.feed_end), ti);
        for o in &t.outs {
            tee_out.insert(*o, ti);
        }
    }
    let is_round = |id: u32| el_of(id).size.as_ref().is_some_and(|s| s.shape == "round");
    let fed = |e: (u32, usize)| -> u8 {
        let d = dev_at(e.0, e.1);
        if d.iter().any(|&i| els[i].kind == "vav") && !is_round(e.0) {
            return 5;
        }
        if tee_out.contains_key(&e) {
            return 4;
        }
        if branch_of.contains_key(&e) {
            return 3;
        }
        if d.iter().any(|&i| els[i].kind == "equipment") {
            return 2;
        }
        if d.iter().any(|&i| els[i].kind == "vav") && !is_round(e.0) {
            return 2;
        }
        0
    };
    for c in chains.iter_mut() {
        if fed(last_end(c)) > fed(start_end(c)) {
            let n = c.len();
            let rev: Vec<Link> =
                (0..n).map(|j| Link { seg: c[n - 1 - j].seg, enter: 1 - c[n - 1 - j].enter, via: if j == 0 { None } else { c[n - j].via } }).collect();
            *c = rev;
        }
    }

    // ── names: by system, the biggest lines first
    let sys_of_chain = |c: &[Link]| -> &'static str {
        c.iter().find_map(|x| el_of(x.seg).sys).or_else(|| {
            sys_of(&c.iter().map(|x| el_of(x.seg).system.clone().unwrap_or_default()).collect::<Vec<_>>().join(" "))
        }).unwrap_or("SA")
    };
    let seg_len = |id: u32| {
        let s = el_of(id);
        len(&sub(&s.b, &s.a))
    };
    let mut order: Vec<(usize, f64, f64)> = chains
        .iter()
        .enumerate()
        .map(|(i, c)| (i, js::max(c.iter().map(|x| area_of(el_of(x.seg).size.as_ref()))), c.iter().map(|x| seg_len(x.seg)).sum::<f64>()))
        .collect();
    order.sort_by(|a, b| {
        let d = b.1 - a.1;
        let d = if d != 0.0 && !d.is_nan() { d } else { b.2 - a.2 };
        d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut counters: HashMap<&str, usize> = HashMap::new();
    let mut id_of: HashMap<usize, String> = HashMap::new();
    for (i, _, _) in &order {
        let sy = sys_of_chain(&chains[*i]);
        let n = counters.entry(sy).or_default();
        *n += 1;
        id_of.insert(*i, format!("{sy}-{n}"));
    }

    // ── devices
    let terms: Vec<usize> = others.iter().copied().filter(|&i| els[i].kind == "terminal").collect();
    let vav_els: Vec<usize> = others.iter().copied().filter(|&i| els[i].kind == "vav").collect();
    let units: Vec<usize> = others.iter().copied().filter(|&i| els[i].kind == "equipment").collect();
    let letters: Vec<char> = "ABCDEFGHJKLMNPQRSTUVWXYZ".chars().collect();
    let mut type_key: Vec<(String, String)> = Vec::new();
    let mut air_types = Map::new();
    let mut tagged: HashMap<u32, String> = HashMap::new();
    let mut n = 0;
    static RETURN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)return").unwrap());
    static EXHAUST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)exhaust").unwrap());
    static LOUVER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)louver").unwrap());
    static PLAIN_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^[0-9]+(\.[0-9]+)?"?$"#).unwrap());
    let key_of = |tk: &Vec<(String, String)>, ty: &str| tk.iter().find(|(t, _)| t == ty).map(|(_, l)| l.clone());
    for &ti in &terms {
        let t = &els[ti];
        if key_of(&type_key, &t.ty).is_none() {
            let l = letters.get(type_key.len()).map(|c| c.to_string()).unwrap_or_else(|| format!("T{}", type_key.len() + 1));
            type_key.push((t.ty.clone(), l.clone()));
            let service = if RETURN.is_match(&t.ty) || t.sys == Some("RA") {
                "RETURN"
            } else if EXHAUST.is_match(&t.ty) || t.sys == Some("EA") {
                "EXHAUST"
            } else if LOUVER.is_match(&t.ty) {
                "OUTSIDE"
            } else {
                "SUPPLY"
            };
            let mut o = Map::new();
            o.insert("type".into(), json!(t.ty));
            o.insert("service".into(), json!(service));
            if let Some(nk) = neck_of(&t.ty) {
                o.insert("neck_in".into(), if nk.len() == 1 { jnum(nk[0]) } else { Value::Array(nk.iter().map(|v| jnum(*v)).collect()) });
            }
            if let Some(f) = face_of(&t.ty) {
                o.insert("face_in".into(), json!([jnum(f[0]), jnum(f[1])]));
            }
            o.insert("text".into(), json!(t.ty));
            air_types.insert(l, Value::Object(o));
        }
        let tag = match &t.tag {
            Some(g) if !PLAIN_NUM.is_match(g) => g.clone(),
            _ => {
                n += 1;
                format!("{}-{n}", key_of(&type_key, &t.ty).unwrap())
            }
        };
        tagged.insert(t.id, tag);
    }
    static LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)[A-Z]").unwrap());
    static FAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)fan").unwrap());
    static AHU: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)air handl|ahu").unwrap());
    let vav_tag: HashMap<u32, String> = vav_els
        .iter()
        .enumerate()
        .map(|(i, &vi)| {
            let v = &els[vi];
            (v.id, v.tag.clone().filter(|t| LETTER.is_match(t)).unwrap_or_else(|| format!("VAV-{}", i + 1)))
        })
        .collect();
    let unit_kind = |ty: &str| if FAN.is_match(ty) { "FAN" } else if AHU.is_match(ty) { "AHU" } else { "UNIT" };
    let unit_tag: HashMap<u32, String> = units
        .iter()
        .enumerate()
        .map(|(i, &ui)| {
            let u = &els[ui];
            let pre = match unit_kind(&u.ty) {
                "FAN" => "EF",
                "AHU" => "AHU",
                _ => "UNIT",
            };
            (u.id, u.tag.clone().filter(|t| LETTER.is_match(t)).unwrap_or_else(|| format!("{pre}-{}", i + 1)))
        })
        .collect();

    // ── runs
    let plan = |p: &[f64]| vec![r3(p[0]), r3(p[1])];
    let upright = |s: &El| unit(&sub(&s.b, &s.a))[2].abs() > 0.9;
    let z_of = |s: &El| r3((s.a[2] + s.b[2]) / 2.0 - elev);
    let mut runs: Vec<Run> = Vec::new();
    for (i, c) in chains.iter().enumerate() {
        let first = c[0];
        let p0 = if first.enter == 0 { el_of(first.seg).a } else { el_of(first.seg).b };
        let mut pts: Vec<Vec<f64>> = vec![plan(&p0)];
        let mut sizes: Vec<Option<Size>> = Vec::new();
        let mut zs: Vec<f64> = Vec::new();
        for x in c {
            let s = el_of(x.seg);
            if upright(s) {
                continue;
            }
            let (a, b) = if x.enter == 0 { (s.a, s.b) } else { (s.b, s.a) };
            let prev = pts[pts.len() - 1].clone();
            let pa = plan(&a);
            if !sizes.is_empty() && len(&sub(&pa, &prev)) > 0.05 {
                let before = if pts.len() >= 2 { pts[pts.len() - 2].clone() } else { prev.clone() };
                let last_dir = unit(&sub(&prev, &before));
                let dir_b = unit(&sub(&plan(&b), &pa));
                let cr = corner_of(&prev, &last_dir, &pa, &dir_b);
                if let Some(cr) = cr {
                    if (last_dir[0] * dir_b[1] - last_dir[1] * dir_b[0]).abs() > 0.2 {
                        let l = pts.len() - 1;
                        pts[l] = cr;
                    }
                }
            }
            let sz = tidy(s.size.as_ref());
            let pb = plan(&b);
            if !sizes.is_empty()
                && same_size(sizes[sizes.len() - 1].as_ref(), sz.as_ref())
                && (zs[zs.len() - 1] - z_of(s)).abs() < 0.02
                && collinear(pts.get(pts.len().wrapping_sub(2)), pts.last(), &pb)
            {
                let l = pts.len() - 1;
                pts[l] = pb;
                continue;
            }
            if sizes.is_empty() {
                pts[0] = pa;
            }
            pts.push(pb);
            sizes.push(sz);
            zs.push(z_of(s));
        }
        if sizes.is_empty() {
            let s = el_of(c[0].seg);
            let p = plan(&s.a);
            pts = vec![p.clone(), vec![r3(p[0] + 0.01), p[1]]];
            sizes.push(tidy(s.size.as_ref()));
            zs.push(z_of(s));
        }
        // a branch off a takeoff on its main's side: its end carried on to the main's side
        let last_i = pts.len() - 1;
        for (e, at0) in [(start_end(c), 0usize), (last_end(c), last_i)] {
            let Some(b) = branch_of.get(&e) else { continue };
            if b.via.is_none() || !b.on_side {
                continue;
            }
            let Some(mi) = b.main.and_then(seg_of) else { continue };
            if pts.len() < 2 {
                continue;
            }
            let m = &els[mi];
            let p = pts[at0].clone();
            let q = pts[if at0 == 0 { 1 } else { pts.len() - 2 }].clone();
            let u = unit(&sub(&p, &q));
            let ma = plan(&m.a);
            let md = unit(&sub(&plan(&m.b), &ma));
            let sin = (md[0] * u[1] - md[1] * u[0]).abs();
            if sin < 0.5 {
                continue;
            }
            let dist = (md[0] * (p[1] - ma[1]) - md[1] * (p[0] - ma[0])).abs();
            let mw = m.size.as_ref().map(|s| s.w).filter(|w| *w != 0.0 && !w.is_nan()).unwrap_or(0.0);
            let t = (dist - mw / 24.0) / sin;
            if t > 0.01 && t <= 2.0 {
                pts[at0] = plan(&add(&p, &mul_s(&u, t)));
            }
        }
        let id = id_of[&i].clone();
        let sys = sys_of_chain(c);
        let end_of_chain = |e: (u32, usize), start: bool| -> End {
            if let Some(&ti) = tee_feed.get(&e) {
                // (resolved below, once every line has its name)
                let _ = ti;
                return End::Tee(Some(vec![]));
            }
            if tee_out.contains_key(&e) {
                return End::Tee(None);
            }
            if branch_of.contains_key(&e) {
                return End::Tap(None);
            }
            let d = dev_at(e.0, e.1);
            if let Some(&u) = d.iter().find(|&&i| els[i].kind == "equipment") {
                return End::Unit(unit_tag[&els[u].id].clone());
            }
            if let Some(&v) = d.iter().find(|&&i| els[i].kind == "vav") {
                return End::Vav(if is_round(e.0) { "vav_in" } else { "vav_out" }, vav_tag[&els[v].id].clone());
            }
            if let Some(&t) = d.iter().find(|&&i| els[i].kind == "terminal") {
                return End::Drop(tagged.get(&els[t].id).cloned());
            }
            let up = el_of(if start { c[0].seg } else { c[c.len() - 1].seg });
            if upright(up) {
                let z = if start { zs[0] } else { zs[zs.len() - 1] };
                return if up.a[2].max(up.b[2]) - elev > z + 0.5 { End::Riser } else { End::Drop(None) };
            }
            End::Cap
        };
        let start = end_of_chain(start_end(c), true);
        let end = end_of_chain(last_end(c), false);
        let round = sizes.iter().all(|s| s.as_ref().is_some_and(|s| s.shape == "round"));
        let length = c.iter().map(|x| seg_len(x.seg)).sum();
        runs.push(Run { id, sys, pts, sizes, zs, start, end, chain: i, round, length });
    }
    // the ends that name other lines
    let chain_run = |seg: u32| chain_of.get(&seg).and_then(|ci| id_of.get(ci)).cloned();
    for r in runs.iter_mut() {
        let c = &chains[r.chain];
        for (e, which) in [(start_end(c), 0), (last_end(c), 1)] {
            let slot = if which == 0 { &mut r.start } else { &mut r.end };
            match slot {
                End::Tee(Some(w)) => {
                    let t = &tees[tee_feed[&e]];
                    *w = t.outs.iter().filter_map(|o| chain_run(o.0)).collect();
                }
                End::Tap(_) => {
                    let b = &branch_of[&e];
                    let on = b.main.and_then(chain_run);
                    *slot = if on.is_some() { End::Tap(on) } else { End::Cap };
                }
                _ => {}
            }
        }
    }

    // runouts: a short round line tapped on a duct and ending at one air device is that device's feed
    let mut feeds: HashMap<u32, (String, Vec<f64>, Vec<Vec<f64>>)> = HashMap::new();
    let mut keep: Vec<Run> = Vec::new();
    for r in runs {
        let t = match &r.end {
            End::Drop(Some(g)) => terms.iter().copied().find(|&ti| tagged.get(&els[ti].id) == Some(g)),
            _ => None,
        };
        if let (Some(ti), End::Tap(Some(on))) = (t, &r.start) {
            if r.round && r.length <= RUNOUT_FT {
                let cc = center(&els[ti].bx);
                let last = &r.pts[r.pts.len() - 1];
                let over = js::hypot(&[last[0] - cc[0], last[1] - cc[1]]) < 0.5;
                let path: Vec<Vec<f64>> = r.pts[1..if over { r.pts.len() - 1 } else { r.pts.len() }].to_vec();
                feeds.insert(els[ti].id, (on.clone(), r.pts[0].clone(), path));
                continue;
            }
        }
        keep.push(r);
    }
    let pj = |p: &[f64]| json!([jnum(p[0]), jnum(p[1])]);
    let mut terminals_out = Vec::new();
    for &ti in &terms {
        let t = &els[ti];
        let c = center(&t.bx);
        let l = key_of(&type_key, &t.ty).unwrap();
        let service = air_types[&l]["service"].as_str().unwrap_or("SUPPLY");
        let sy = match service {
            "RETURN" => "RA",
            "EXHAUST" => "EA",
            "OUTSIDE" => "OA",
            _ => "SA",
        };
        let fd = feeds.get(&t.id);
        let tg = tagged[&t.id].clone();
        let ducted = keep.iter().any(|r| [&r.start, &r.end].iter().any(|e| matches!(e, End::Drop(Some(g)) if *g == tg)))
            || nbr[&t.id].0.iter().any(|id| by_id(*id).is_some_and(|i| els[i].kind == "segment" || els[i].kind == "fitting"));
        let mut o = Map::new();
        o.insert("tag".into(), json!(tg));
        o.insert("type".into(), json!(l));
        o.insert("sys".into(), json!(sy));
        o.insert("xy".into(), pj(&plan(&c)));
        if let Some(cfm) = t.cfm.filter(|v| *v != 0.0) {
            o.insert("cfm".into(), jnum(cfm));
        }
        if let Some((run, tap, path)) = fd {
            if keep.iter().any(|r| r.id == *run) {
                o.insert("feed".into(), json!({ "run": run, "tap": pj(tap), "path": path.iter().map(|p| pj(p)).collect::<Vec<_>>() }));
            }
        }
        if sy != "SA" && fd.is_none() && !ducted {
            o.insert("plenum".into(), json!(true));
        }
        terminals_out.push(Value::Object(o));
    }
    static INCH_Q: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"([0-9]+)\s*""#).unwrap());
    let vavs: Vec<Value> = vav_els
        .iter()
        .map(|&vi| {
            let v = &els[vi];
            let c = center(&v.bx);
            let tag = vav_tag[&v.id].clone();
            let in_r = keep.iter().find(|r| matches!(&r.end, End::Vav("vav_in", t) if *t == tag));
            let dir = match in_r {
                Some(r) => unit(&sub(&plan(&c), &r.pts[r.pts.len() - 1])),
                None => vec![-1.0, 0.0],
            };
            let neck0 = neck_of(&v.ty).map(|n| n[0]);
            let inlet = match in_r {
                Some(r) => {
                    let si = match r.sizes.last().and_then(|s| s.as_ref()) {
                        Some(s) if s.shape == "round" => Some(r3(s.w)).filter(|w| *w != 0.0 && !w.is_nan()),
                        _ => None,
                    };
                    si.or(neck0)
                }
                None => neck0.or_else(|| INCH_Q.captures(&v.ty).map(|m| js::number_of_str(&m[1])).filter(|_| true)),
            };
            let mut o = Map::new();
            o.insert("tag".into(), json!(tag));
            o.insert("xy".into(), pj(&plan(&c)));
            o.insert("dir".into(), json!([jnum(r3(dir[0])), jnum(r3(dir[1]))]));
            if let Some(i) = inlet.filter(|i| *i != 0.0 && !i.is_nan()) {
                o.insert("inlet".into(), jnum(i));
            }
            o.insert("z".into(), jnum(r3(c[2] - elev)));
            o.insert("fixed_z".into(), json!(true));
            if let Some(cfm) = v.cfm.filter(|v| *v != 0.0) {
                o.insert("cfm".into(), jnum(cfm));
            }
            Value::Object(o)
        })
        .collect();
    let units_out: Vec<Value> = units
        .iter()
        .map(|&ui| {
            let u = &els[ui];
            let c = center(&u.bx);
            let sz: V3 = [0, 1, 2].map(|k| (u.bx.max[k] - u.bx.min[k]) * 12.0);
            let mut o = Map::new();
            o.insert("tag".into(), json!(unit_tag[&u.id]));
            o.insert("type".into(), json!(unit_kind(&u.ty)));
            o.insert("xy".into(), pj(&plan(&c)));
            o.insert("z".into(), jnum(r3(u.bx.min[2] - elev)));
            o.insert("size".into(), json!({ "l": jnum(r3(sz[0])), "w": jnum(r3(sz[1])), "h": jnum(r3(sz[2])) }));
            if let Some(cfm) = u.cfm.filter(|v| *v != 0.0) {
                o.insert("cfm".into(), jnum(cfm));
            }
            o.insert("serves".into(), json!(""));
            Value::Object(o)
        })
        .collect();
    // the heights the model shows: its ceiling where most air devices' faces are, its structure just over the highest piece
    let mut faces: Vec<f64> = terms.iter().filter(|&&i| face_of(&els[i].ty).is_some()).map(|&i| els[i].bx.min[2] - elev).collect();
    faces.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let ceil = (!faces.is_empty()).then(|| r3(faces[faces.len() >> 1]));
    let tops: Vec<f64> = els
        .iter()
        .filter(|e| matches!(e.kind, "segment" | "fitting" | "vav" | "equipment"))
        .map(|e| e.bx.max[2] - elev)
        .collect();
    let mut ups: Vec<f64> = model.storeys.iter().map(|x| x.elev - elev).filter(|v| *v > 1.0).collect();
    ups.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let next_up = ups.first().copied();
    let mut joist = (!tops.is_empty()).then(|| ((js::max(tops.iter().copied()) + 1.0 / 12.0) * 12.0 - 1e-6).ceil() / 12.0);
    if let (Some(j), Some(nu)) = (joist, next_up) {
        joist = Some(j.min(nu));
    }
    // the rooms on the level (IfcSpace): its number (Revit: its Name) and its name (its LongName)
    let rooms: Vec<Value> = model
        .spaces
        .iter()
        .filter(|r| on_level(r))
        .filter_map(|r| {
            let number = r.props.get("RoomNumber").filter(|v| !v.is_null()).map(js::string_of).unwrap_or_else(|| r.name.clone());
            let name = r.props.get("RoomName").filter(|v| !v.is_null()).map(js::string_of).unwrap_or_else(|| r.ty.clone());
            let c = center(&r.bbox);
            (!number.is_empty()).then(|| json!([number, name, jnum(r3(c[0])), jnum(r3(c[1]))]))
        })
        .collect();
    let mut flags: Vec<String> = Vec::new();
    let lost = segs.len() - chains.iter().map(Vec::len).sum::<usize>();
    if lost > 0 {
        flags.push(format!("{lost} duct pieces were not joined to a duct line."));
    }
    let seg_refs: Vec<&El> = segs.iter().map(|&i| &els[i]).collect();
    let mut revit = revit_counts(&seg_refs, &els);
    if let Some(rc) = revit.as_mut() {
        rc.box_runs = Some(
            keep.iter()
                .filter(|r| chains[r.chain].iter().any(|x| el_of(x.seg).revit.as_ref().is_some_and(|v| v.how.is_none())))
                .map(|r| r.id.clone())
                .collect(),
        );
        flags.extend(revit_words(rc));
    } else if model.elements.iter().any(|e| e.box_only) {
        flags.push("Some shapes in this model were read as boxes (a Revit file read directly): sizes are from the boxes; check odd fittings.".into());
    }
    flags.extend(model.warnings.iter().cloned());
    let mut levels = Map::new();
    for s in &model.storeys {
        levels.insert(s.name.clone(), jnum(r3(s.elev)));
    }
    let mut out = Map::new();
    out.insert("job".into(), json!(if name.is_empty() { lv.name.clone() } else { name.to_string() }));
    out.insert("job_no".into(), json!(""));
    out.insert("rev".into(), json!(""));
    out.insert("engine".into(), json!("AlmostTakeoff IFC 1.0"));
    out.insert("source".into(), json!(file));
    out.insert("ref".into(), json!(lv.name));
    out.insert("levels".into(), Value::Object(levels));
    if ceil.is_some() || joist.is_some() {
        let mut z = Map::new();
        if let Some(c) = ceil {
            z.insert("ceil".into(), jnum(c));
        }
        if let Some(j) = joist {
            if ceil.is_none_or(|c| j > c) {
                z.insert("joist".into(), jnum(r3(j)));
            }
        }
        out.insert("z".into(), Value::Object(z));
    }
    out.insert("air_types".into(), Value::Object(air_types));
    let runs_json: Vec<Value> = keep
        .iter()
        .map(|r| {
            json!({
                "id": r.id, "sys": r.sys,
                "pts": r.pts.iter().map(|p| pj(p)).collect::<Vec<_>>(),
                "sizes": r.sizes.iter().map(|s| size_out(s.as_ref())).collect::<Vec<_>>(),
                "zs": r.zs.iter().map(|z| jnum(*z)).collect::<Vec<_>>(),
                "start": r.start.json(), "end": r.end.json(), "fixed_z": true,
            })
        })
        .collect();
    out.insert("runs".into(), Value::Array(runs_json));
    out.insert("vavs".into(), Value::Array(vavs));
    out.insert("terminals".into(), Value::Array(terminals_out));
    out.insert("units".into(), Value::Array(units_out));
    out.insert("rooms".into(), Value::Array(rooms));
    out.insert("flags".into(), json!(flags));
    let mut ifc = Map::new();
    ifc.insert("elements".into(), json!(els.len()));
    ifc.insert("ducts".into(), json!(segs.len()));
    ifc.insert("lines".into(), json!(keep.len()));
    ifc.insert("runouts".into(), json!(feeds.len()));
    if let Some(rc) = &revit {
        ifc.insert("revit".into(), rc.json());
    }
    out.insert("ifc".into(), Value::Object(ifc));
    let _ = End::k;
    Ok(Takeoff { json: Value::Object(out), revit })
}

fn e_len(e: &El) -> f64 {
    len(&sub(&e.b, &e.a))
}

/// Distance from a point to a duct's center line, between its ends (Infinity at its ends: not its side).
fn dist_to_axis(p: &[f64], s: &El) -> f64 {
    let ab = sub(&s.b, &s.a);
    let dd = dot(&ab, &ab);
    let t = (dot(&sub(p, &s.a), &ab) / if dd == 0.0 { 1.0 } else { dd }).clamp(0.0, 1.0);
    if t <= 0.02 || t >= 0.98 {
        return f64::INFINITY;
    }
    len(&sub(p, &add(&s.a, &mul_s(&ab, t))))
}

/// The Revit counts of a whole model (the Building Model window's first line): its ducts the Revit reader wrote as boxes.
pub fn model_revit_counts(model: &Model) -> Option<RevitCounts> {
    let boxed: Vec<&Element> = model.elements.iter().filter(|e| e.kind == "segment" && e.revit.is_some()).collect();
    if boxed.is_empty() {
        return None;
    }
    let real: Vec<&&Element> = boxed.iter().filter(|s| s.revit.as_ref().unwrap().how.is_some()).collect();
    Some(RevitCounts {
        ducts: boxed.len(),
        real: real.len(),
        box_only: boxed.len() - real.len(),
        round: real.iter().filter(|s| s.revit.as_ref().unwrap().shape == Some("round")).count(),
        oval: real.iter().filter(|s| s.revit.as_ref().unwrap().shape == Some("oval")).count(),
        fittings: model.elements.iter().filter(|e| e.kind == "fitting" && e.box_only).count(),
        own: boxed.iter().filter(|s| s.revit.as_ref().unwrap().own).count(),
        box_runs: None,
    })
}
