//! How the straight stretches of duct join (ductgraph.js): end to end in line (a joint, or a transition when the width
//! changes), at an angle (an elbow), into the side of another (a tap), onto an air device or a VAV box; an end that
//! meets nothing is a cap or open. Then the stretches chain into runs - main to branch to runout - each a polyline with
//! a size per piece.

use almosttakeoff_model::JsHypot;
use crate::endsymbols::{EndSymbol, Riser};
use crate::{sgn, Linework, Stretch, DEG};
use almosttakeoff_model::{Pt, Size};
use almosttakeoff_plan::{Device, Vav, VavBoxAt};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

fn is_false(b: &bool) -> bool {
    !*b
}

/// A stretch's end: which stretch, which end ('a' or 'b'), where, outward, and the duct's width.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct End {
    pub s: usize,
    pub w: char,
    pub p: Pt,
    pub out: Pt,
    pub d: f64,
}

impl End {
    pub fn key(&self) -> (usize, char) {
        (self.s, self.w)
    }
}

/// Where a link meets a VAV box.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VavAt {
    pub tag: String,
    pub x: f64,
    pub y: f64,
}

/// A link between stretch ends (or an end and what it meets).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    /// 'joint', 'transition', 'elbow', 'offset', 'tap', 'device', 'vav', 'cap', 'riser', 'open', 'continues', 'vav-end'.
    pub kind: String,
    pub from: End,
    pub to: Option<End>,
    pub at: Pt,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub through: Option<Vec<usize>>,
    /// The main a tap goes into.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stretch: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vav: Option<VavAt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    #[serde(skip)]
    pub reach_e: f64,
    /// A shoe: the way along the main it opens to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shoe: Option<Pt>,
    /// 'above' or 'below': into a duct from over or under it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub over: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<Vec<Pt>>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub elbow: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub fitting: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub stacked: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub corner: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub crop: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub across: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub round: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub up: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 2]>,
    /// 'up' or 'down': one duct changing level at a turn box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rise: Option<String>,
    /// An offset's two ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pts: Option<[Pt; 2]>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub existing: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub tap_existing: bool,
    /// A tap capped because both runs are labelled for other systems (systems.js).
    #[serde(default, skip_serializing_if = "is_false")]
    pub cross_sys: bool,
    /// The unit a run ends on (settled: kind 'unit').
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// A tap capped because both runs are labelled for other systems: the other run (its index among the settled runs).
    #[serde(skip)]
    pub cross_run: Option<usize>,
}

impl Link {
    pub fn new(kind: &str, from: End, to: Option<End>, at: Pt) -> Self {
        Link {
            kind: kind.into(),
            from,
            to,
            at,
            cost: None,
            through: None,
            stretch: None,
            device: None,
            vav: None,
            angle: None,
            reach_e: 0.0,
            shoe: None,
            over: None,
            hidden: false,
            via: None,
            elbow: false,
            fitting: false,
            stacked: false,
            corner: false,
            crop: false,
            across: false,
            round: false,
            up: None,
            size: None,
            rise: None,
            pts: None,
            existing: false,
            tap_existing: false,
            cross_sys: false,
            tag: None,
            cross_run: None,
        }
    }
    fn with_cost(mut self, c: f64) -> Self {
        self.cost = Some(c);
        self
    }
    fn c(&self) -> f64 {
        self.cost.unwrap_or(0.0)
    }
}

fn ends_of(st: &Stretch, i: usize) -> [End; 2] {
    [End { s: i, w: 'a', p: st.a, out: [-st.dir[0], -st.dir[1]], d: st.d_pt }, End { s: i, w: 'b', p: st.b, out: st.dir, d: st.d_pt }]
}

/// Where two lines (point + direction) cross, or None when they are (nearly) parallel.
fn cross(p: Pt, u: Pt, q: Pt, v: Pt) -> Option<Pt> {
    let den = u[0] * v[1] - u[1] * v[0];
    if den.abs() < 1e-6 {
        return None;
    }
    let t = ((q[0] - p[0]) * v[1] - (q[1] - p[1]) * v[0]) / den;
    Some([p[0] + u[0] * t, p[1] + u[1] * t])
}

/// Where a VAV box's tag points: its leader's end when it has one, else the tag itself.
pub fn vav_point(v: &Vav) -> Pt {
    v.lead.unwrap_or([v.x, v.y])
}

/// The VAV boxes among the stretches: for each label, the short stretch nearest it (within 7 feet; 2 from a leader's
/// end) is taken as its casing.
pub fn mark_vavs(stretches: &mut [Stretch], vavs: &mut [Vav], pt_per_ft: f64, inlets: &HashMap<String, Option<f64>>, hot: &HashMap<String, f64>) {
    let ft = pt_per_ft;
    let mut pairs = vec![];
    for (vi, v) in vavs.iter().enumerate() {
        let [px, py] = vav_point(v);
        let reach = if v.lead.is_some() { 2.0 * ft } else { 7.0 * ft };
        let in_in = inlets.get(&v.tag).copied().flatten().unwrap_or(0.0);
        let hot_in = hot.get(&v.tag).copied().unwrap_or(0.0);
        for (si, st) in stretches.iter().enumerate() {
            let l = st.u1 - st.u0;
            if st.vav.is_some() || l > 6.0 * ft || l < 0.8 * ft || st.d_pt < 0.5 * ft {
                continue;
            }
            let big = st.d_pt.max(l);
            if in_in > 0.0 && big < ((in_in - 0.5) / 12.0) * ft {
                continue;
            }
            if in_in > 0.0 && hot_in > 0.0 && big < (0.85 * (in_in + hot_in) / 12.0) * ft {
                continue;
            }
            let (u, r) = (st.dir[0] * px + st.dir[1] * py, st.nrm[0] * px + st.nrm[1] * py);
            let du = if u < st.u0 { st.u0 - u } else if u > st.u1 { u - st.u1 } else { 0.0 };
            let dist = du.jhypot(0f64.max((r - st.rho).abs() - st.d_pt / 2.0));
            if dist > reach {
                continue;
            }
            pairs.push((vi, si, dist));
        }
    }
    pairs.sort_by(|a, b| a.2.total_cmp(&b.2));
    let (mut vd, mut sd) = (HashSet::new(), HashSet::new());
    for (vi, si, _) in pairs {
        if vd.contains(&vi) || sd.contains(&si) {
            continue;
        }
        vd.insert(vi);
        sd.insert(si);
        let st = &mut stretches[si];
        st.vav = Some(vavs[vi].tag.clone());
        if hot.get(&vavs[vi].tag).is_some_and(|h| *h > 0.0) {
            st.vav_dual = true;
        }
        vavs[vi].bx = Some(VavBoxAt { x: (st.a[0] + st.b[0]) / 2.0, y: (st.a[1] + st.b[1]) / 2.0, stretch: Some(si), ..Default::default() });
    }
}

/// (round 8) The pairs of lines lying over a box's casing, along it, unlabelled: the box's own drawing, not ducts.
pub fn drop_over_casings(stretches: Vec<Stretch>, vavs: &mut [Vav], pt_per_ft: f64) -> Vec<Stretch> {
    let mut drop = vec![false; stretches.len()];
    for (ci, c) in stretches.iter().enumerate() {
        if c.vav.is_none() {
            continue;
        }
        for (xi, x) in stretches.iter().enumerate() {
            if xi == ci || x.vav.is_some() || x.label.is_some() || drop[xi] {
                continue;
            }
            if (x.dir[0] * c.dir[0] + x.dir[1] * c.dir[1]).abs() < (5.0 * DEG).cos() {
                continue;
            }
            let (mx, my) = ((x.a[0] + x.b[0]) / 2.0, (x.a[1] + x.b[1]) / 2.0);
            if (c.nrm[0] * mx + c.nrm[1] * my - c.rho).abs() > c.d_pt / 2.0 {
                continue;
            }
            let ua = c.dir[0] * x.a[0] + c.dir[1] * x.a[1];
            let ub = c.dir[0] * x.b[0] + c.dir[1] * x.b[1];
            let slack = 0.3 * pt_per_ft;
            if ua.min(ub) < c.u0 - slack || ua.max(ub) > c.u1 + slack {
                continue;
            }
            drop[xi] = true;
        }
    }
    if !drop.iter().any(|d| *d) {
        return stretches;
    }
    let mut remap = vec![None; stretches.len()];
    let mut keep = vec![];
    for (i, st) in stretches.into_iter().enumerate() {
        if !drop[i] {
            remap[i] = Some(keep.len());
            keep.push(st);
        }
    }
    for v in vavs.iter_mut() {
        if let Some(b) = v.bx.as_mut() {
            if let Some(s) = b.stretch {
                // (JS indexOf of a dropped one: -1)
                b.stretch = remap[s];
                if b.stretch.is_none() {
                    b.extra.insert("stretchDropped".into(), serde_json::Value::Bool(true));
                }
            }
        }
    }
    keep
}

/// What linkStretches is handed beside the stretches.
pub struct LinkOpts<'a> {
    pub devices: &'a [Device],
    /// VAV boxes near an end left over ([] in the plan reading).
    pub vavs: &'a [VavAt],
    /// The plan's VAV labels with no casing found by their controls.
    pub boxless: &'a mut [Vav],
    pub vav_inlets: &'a HashMap<String, Option<f64>>,
    /// The duct pen's lines.
    pub duct: Option<&'a Linework<'a>>,
    pub pt_per_ft: f64,
    pub symbols: &'a HashMap<(usize, char), EndSymbol>,
    /// Every line of the view, with its pens.
    pub lines: Option<&'a Linework<'a>>,
    pub risers: &'a [Riser],
    pub crop: [Option<f64>; 4],
}

/// What linkStretches gives: the links in order, and what each end took.
#[derive(Clone, Debug, Default)]
pub struct Links {
    pub arena: Vec<Link>,
    /// The links, in order (indices into the arena).
    pub order: Vec<usize>,
    pub taken: HashMap<(usize, char), usize>,
    /// Stretches taken as a VAV box's casing that the box's reading undid (JS sets their `vav` to null): the caller
    /// clears them.
    pub cleared: HashSet<usize>,
}

impl Links {
    pub fn links(&self) -> Vec<&Link> {
        self.order.iter().map(|&i| &self.arena[i]).collect()
    }
    pub fn end_link(&self, s: usize, w: char) -> Option<&Link> {
        self.taken.get(&(s, w)).map(|&i| &self.arena[i])
    }
}

fn label_clash(s: &Stretch, t: &Stretch) -> bool {
    s.sys_from.as_deref() == Some("label") && t.sys_from.as_deref() == Some("label") && s.sys.is_some() && t.sys.is_some() && s.sys != t.sys
}

/// Where a ray from p along unit dir first enters an axis box, or None.
fn ray_box(p: Pt, dir: Pt, b: &Device) -> Option<f64> {
    let (mut t0, mut t1) = (0f64, f64::INFINITY);
    for (o, v, lo, hi) in [(p[0], dir[0], b.x0, b.x1), (p[1], dir[1], b.y0, b.y1)] {
        if v.abs() < 1e-9 {
            if o < lo || o > hi {
                return None;
            }
            continue;
        }
        let (mut a, mut c) = ((lo - o) / v, (hi - o) / v);
        if a > c {
            std::mem::swap(&mut a, &mut c);
        }
        t0 = t0.max(a);
        t1 = t1.min(c);
    }
    (t0 <= t1).then_some(t0)
}

/// Links every stretch end to what it meets.
pub fn link_stretches(stretches: &mut [Stretch], o: LinkOpts) -> Links {
    let ft = o.pt_per_ft;
    let offs = offsets_of(stretches, o.duct);
    let inner: HashSet<usize> = offs.iter().flat_map(|x| x.inner.iter().copied()).collect();
    for &k in &inner {
        stretches[k].dropped = true;
    }
    let stretches: &[Stretch] = stretches;
    let ends: Vec<End> = stretches.iter().enumerate().filter(|(i, _)| !inner.contains(i)).flat_map(|(i, st)| ends_of(st, i)).collect();
    let mut arena: Vec<Link> = vec![];
    let mut cands: Vec<usize> = vec![];
    let forced = forced_ends(stretches, &ends, o.symbols, o.devices);
    let mut forced_links = forced.0;
    for of in &offs {
        let e = ends.iter().find(|e| e.s == of.a.0 && e.w == of.a.1);
        let f = ends.iter().find(|e| e.s == of.b.0 && e.w == of.b.1);
        let (Some(e), Some(f)) = (e, f) else { continue };
        if forced_links.iter().any(|l| [Some(l.from), l.to].iter().flatten().any(|x| x.key() == e.key() || x.key() == f.key())) {
            continue;
        }
        let mut l = Link::new("offset", *e, Some(*f), [(e.p[0] + f.p[0]) / 2.0, (e.p[1] + f.p[1]) / 2.0]);
        l.pts = Some([e.p, f.p]);
        forced_links.push(l);
    }
    let inside = |x: &Stretch, q: Pt| {
        let u = x.dir[0] * q[0] + x.dir[1] * q[1];
        u > x.u0 - 1.0 && u < x.u1 + 1.0 && (x.nrm[0] * q[0] + x.nrm[1] * q[1] - x.rho).abs() < x.d_pt / 2.0 - 1.0
    };
    let lines = o.lines;
    let ticks = |e: &End, t0: f64, t1: f64| -> usize {
        let Some(lines) = lines else { return 0 };
        let mut n = 0;
        let q = [e.p[0] + e.out[0] * (t0 + t1) / 2.0, e.p[1] + e.out[1] * (t0 + t1) / 2.0];
        let r = (t1 - t0) / 2.0 + e.d;
        for i in lines.index.query(q[0] - r, q[1] - r, q[0] + r, q[1] + r) {
            let g = &lines.segs[i];
            let (gx, gy) = (g.x2 - g.x1, g.y2 - g.y1);
            let l = gx.jhypot(gy);
            if l < 0.8 * e.d || l > 1.2 * e.d + 1.0 || ((gx * e.out[0] + gy * e.out[1]) / l).abs() > 0.15 {
                continue;
            }
            let (mx, my) = ((g.x1 + g.x2) / 2.0 - e.p[0], (g.y1 + g.y2) / 2.0 - e.p[1]);
            let t = mx * e.out[0] + my * e.out[1];
            let v = mx * -e.out[1] + my * e.out[0];
            if t > t0 + 0.8 && t < t1 - 0.8 && v.abs() < 1.0 {
                n += 1;
            }
        }
        n
    };
    let dashes = |e: &End, t0: f64, t1: f64| -> usize {
        let Some(lines) = lines else { return 0 };
        let mut n = 0;
        let q = [e.p[0] + e.out[0] * (t0 + t1) / 2.0, e.p[1] + e.out[1] * (t0 + t1) / 2.0];
        let r = (t1 - t0) / 2.0 + e.d;
        for i in lines.index.query(q[0] - r, q[1] - r, q[0] + r, q[1] + r) {
            let g = &lines.segs[i];
            let (gx, gy) = (g.x2 - g.x1, g.y2 - g.y1);
            let l = gx.jhypot(gy);
            if l < 0.4 || ((gx * e.out[0] + gy * e.out[1]) / l).abs() < 0.97 {
                continue;
            }
            let (mx, my) = ((g.x1 + g.x2) / 2.0 - e.p[0], (g.y1 + g.y2) / 2.0 - e.p[1]);
            let t = mx * e.out[0] + my * e.out[1];
            let v = mx * -e.out[1] + my * e.out[0];
            if (v.abs() - e.d / 2.0).abs() >= 1f64.max(0.12 * e.d) {
                continue;
            }
            if lines.path(g).is_some_and(|p| p.dash) {
                let a = (g.x1 - e.p[0]) * e.out[0] + (g.y1 - e.p[1]) * e.out[1];
                let b = (g.x2 - e.p[0]) * e.out[0] + (g.y2 - e.p[1]) * e.out[1];
                if a.max(b).min(t1) - a.min(b).max(t0) > 0.5 * (t1 - t0) {
                    n += 2;
                }
                continue;
            }
            if l > 0.8 * (t1 - t0) {
                continue;
            }
            if t > t0 + 0.3 && t < t1 - 0.3 {
                n += 1;
            }
        }
        n
    };
    let solid_over = |e: &End, t0: f64, t1: f64| -> usize {
        let Some(lines) = lines else { return 0 };
        let mut sides: HashSet<i32> = HashSet::new();
        let q = [e.p[0] + e.out[0] * (t0 + t1) / 2.0, e.p[1] + e.out[1] * (t0 + t1) / 2.0];
        let r = (t1 - t0) / 2.0 + e.d;
        for i in lines.index.query(q[0] - r, q[1] - r, q[0] + r, q[1] + r) {
            let g = &lines.segs[i];
            if lines.path(g).is_some_and(|p| p.dash) {
                continue;
            }
            let (gx, gy) = (g.x2 - g.x1, g.y2 - g.y1);
            let l = gx.jhypot(gy);
            if l < 0.8 * (t1 - t0) || ((gx * e.out[0] + gy * e.out[1]) / l).abs() < 0.995 {
                continue;
            }
            let pp: Vec<Pt> = [(g.x1, g.y1), (g.x2, g.y2)].iter().map(|&(x, y)| [(x - e.p[0]) * e.out[0] + (y - e.p[1]) * e.out[1], (x - e.p[0]) * -e.out[1] + (y - e.p[1]) * e.out[0]]).collect();
            let v = (pp[0][1] + pp[1][1]) / 2.0;
            if (v.abs() - e.d / 2.0).abs() >= 1f64.max(0.12 * e.d) {
                continue;
            }
            let (a, b) = (pp[0][0].min(pp[1][0]), pp[0][0].max(pp[1][0]));
            if a <= t0 + 0.1 * (t1 - t0) && b >= t1 - 0.1 * (t1 - t0) {
                sides.insert(sgn(v) as i32);
            }
        }
        sides.len()
    };
    struct Cross {
        covered: f64,
        by: Vec<usize>,
        last: f64,
    }
    let crossings = |e: &End, t1: f64, f: Option<&End>| -> Cross {
        let (mut covered, mut last) = (0.0, 0f64);
        let mut by = vec![];
        for (k, x) in stretches.iter().enumerate() {
            if k == e.s || x.dropped {
                continue;
            }
            let c = x.nrm[0] * e.out[0] + x.nrm[1] * e.out[1];
            if c.abs() < 0.94 {
                continue;
            }
            let tc = (x.rho - (x.nrm[0] * e.p[0] + x.nrm[1] * e.p[1])) / c;
            let half = x.d_pt / 2.0 / c.abs();
            let (lo, hi) = (0f64.max(tc - half), t1.min(tc + half));
            if hi - lo < 0.5 {
                continue;
            }
            let u = x.dir[0] * (e.p[0] + e.out[0] * tc) + x.dir[1] * (e.p[1] + e.out[1] * tc);
            if u < x.u0 - 1.0 || u > x.u1 + 1.0 {
                continue;
            }
            let walled = solid_over(e, tc - half, tc + half) >= 2 || f.is_some_and(|f| solid_over(f, t1 - tc - half, t1 - tc + half) >= 2);
            if !inside(x, e.p) && !f.is_some_and(|f| inside(x, f.p)) && ticks(e, tc - half, tc + half) < 2 && dashes(e, tc - half, tc + half) < 2 && !walled {
                continue;
            }
            covered += hi - lo;
            last = last.max(hi);
            by.push(k);
        }
        Cross { covered, by, last }
    };
    let duct = o.duct;
    let x_crossed = |gi: usize, out: Pt| -> bool {
        let Some(dl) = duct else { return false };
        let g = &dl.segs[gi];
        let (gx, gy) = (g.x2 - g.x1, g.y2 - g.y1);
        let l = gx.jhypot(gy);
        for j in dl.index.query(g.x1.min(g.x2), g.y1.min(g.y2), g.x1.max(g.x2), g.y1.max(g.y2)) {
            if j == gi {
                continue;
            }
            let h = &dl.segs[j];
            let (hx, hy) = (h.x2 - h.x1, h.y2 - h.y1);
            let m = hx.jhypot(hy);
            if m < 0.25 * l {
                continue;
            }
            let ch = ((hx * out[0] + hy * out[1]) / m).abs();
            if !(0.3..=0.95).contains(&ch) {
                continue;
            }
            let den = gx * hy - gy * hx;
            if den.abs() < 0.2 * l * m {
                continue;
            }
            let s = ((h.x1 - g.x1) * hy - (h.y1 - g.y1) * hx) / den;
            let t = ((h.x1 - g.x1) * gy - (h.y1 - g.y1) * gx) / den;
            if s > 0.15 && s < 0.85 && t > 0.15 && t < 0.85 {
                return true;
            }
        }
        false
    };
    #[derive(Clone, Copy)]
    struct Tv {
        t: f64,
        v: f64,
        on_t: bool,
    }
    let wall_runs_on = |e: &End, a: Tv, b: Tv| -> bool {
        let Some(dl) = duct else { return false };
        let r = b.t.abs() + a.t.abs() + e.d + 3.0;
        for j in dl.index.query(e.p[0] - r, e.p[1] - r, e.p[0] + r, e.p[1] + r) {
            let h = &dl.segs[j];
            let pp: Vec<Pt> = [(h.x1, h.y1), (h.x2, h.y2)].iter().map(|&(x, y)| [(x - e.p[0]) * e.out[0] + (y - e.p[1]) * e.out[1], (x - e.p[0]) * -e.out[1] + (y - e.p[1]) * e.out[0]]).collect();
            if (pp[0][1] - a.v).abs() > 1.0 || (pp[1][1] - a.v).abs() > 1.0 {
                continue;
            }
            let (t0, t1) = (pp[0][0].min(pp[1][0]), pp[0][0].max(pp[1][0]));
            if t0 < a.t - 0.5 && t1 > a.t + 1f64.max(0.6 * (b.t - a.t)) {
                return true;
            }
        }
        false
    };
    let shoe_at = |e: &End, t: &Stretch, off: f64| -> Option<Pt> {
        let dl = duct?;
        if (e.out[0] * t.nrm[0] + e.out[1] * t.nrm[1]).abs() < 0.94 {
            return None;
        }
        let wall_r = t.rho + sgn(off) * t.d_pt / 2.0;
        let r = 1.6 * e.d + 3.0;
        for i in dl.index.query(e.p[0] - r, e.p[1] - r, e.p[0] + r, e.p[1] + r) {
            let g = &dl.segs[i];
            let (gx, gy) = (g.x2 - g.x1, g.y2 - g.y1);
            let l = gx.jhypot(gy);
            if l < 0.25 * e.d || l > 2.0 * e.d + 4.0 {
                continue;
            }
            let c = ((gx * e.out[0] + gy * e.out[1]) / l).abs();
            if !(0.3..=0.95).contains(&c) {
                continue;
            }
            let pp: Vec<Tv> = [(g.x1, g.y1), (g.x2, g.y2)]
                .iter()
                .map(|&(x, y)| Tv { t: (x - e.p[0]) * e.out[0] + (y - e.p[1]) * e.out[1], v: (x - e.p[0]) * -e.out[1] + (y - e.p[1]) * e.out[0], on_t: (t.nrm[0] * x + t.nrm[1] * y - wall_r).abs() < 1.5 })
                .collect();
            let (a, b) = if pp[0].on_t { (pp[1], pp[0]) } else { (pp[0], pp[1]) };
            if !b.on_t || a.on_t {
                continue;
            }
            if (a.v.abs() - e.d / 2.0).abs() > 1.5f64.max(0.15 * e.d) || a.t < -1.5 * e.d || a.t > b.t - 0.5 {
                continue;
            }
            if sgn(b.v) != sgn(a.v) || b.v.abs() < a.v.abs() + 0.5 {
                continue;
            }
            if x_crossed(i, e.out) {
                continue;
            }
            if wall_runs_on(e, a, b) {
                continue;
            }
            let side = sgn(b.v);
            let left = [-e.out[1], e.out[0]];
            let s = sgn(left[0] * side * t.dir[0] + left[1] * side * t.dir[1]);
            let along = if s == 0.0 { 1.0 } else { s };
            return Some([t.dir[0] * along, t.dir[1] * along]);
        }
        None
    };
    let between = |e: &End, t1: f64| -> Option<usize> {
        for (k, x) in stretches.iter().enumerate() {
            if k == e.s || x.dropped {
                continue;
            }
            let c = x.nrm[0] * e.out[0] + x.nrm[1] * e.out[1];
            if c.abs() < 0.94 {
                continue;
            }
            let tc = (x.rho - (x.nrm[0] * e.p[0] + x.nrm[1] * e.p[1])) / c;
            if tc < 0.5 || tc > t1 - 0.5 {
                continue;
            }
            let u = x.dir[0] * (e.p[0] + e.out[0] * tc) + x.dir[1] * (e.p[1] + e.out[1] * tc);
            if u >= x.u0 - 1.0 && u <= x.u1 + 1.0 {
                return Some(k);
            }
        }
        None
    };
    let push = |arena: &mut Vec<Link>, cands: &mut Vec<usize>, l: Link| {
        arena.push(l);
        cands.push(arena.len() - 1);
    };
    // in line or at an angle
    for i in 0..ends.len() {
        let e = &ends[i];
        let s = &stretches[e.s];
        for f in &ends[i + 1..] {
            if f.s == e.s {
                continue;
            }
            let t = &stretches[f.s];
            if label_clash(s, t) {
                continue;
            }
            let gap_v = [f.p[0] - e.p[0], f.p[1] - e.p[1]];
            let dist = gap_v[0].jhypot(gap_v[1]);
            let big = e.d.max(f.d);
            if dist > 3.0 * big + 2.0 * ft {
                continue;
            }
            let dot = e.out[0] * f.out[0] + e.out[1] * f.out[1];
            if dot < -(4.0 * DEG).cos() {
                let ahead = gap_v[0] * e.out[0] + gap_v[1] * e.out[1];
                let lateral = (gap_v[0] * -e.out[1] + gap_v[1] * e.out[0]).abs();
                if lateral > (e.d - f.d).abs() / 2.0 + 2f64.max(0.12 * big) {
                    continue;
                }
                let mut through = None;
                let xk = if ahead <= (2.6 * big).max(14.0) && ahead > 1.0 { between(e, ahead) } else { None };
                if let Some(xk) = xk {
                    let x = &stretches[xk];
                    let off_e = x.nrm[0] * e.p[0] + x.nrm[1] * e.p[1] - x.rho;
                    let off_f = x.nrm[0] * f.p[0] + x.nrm[1] * f.p[1] - x.rho;
                    if shoe_at(e, x, off_e).is_some() || shoe_at(f, x, off_f).is_some() {
                        continue;
                    }
                    let c = crossings(e, ahead, Some(f));
                    if !c.by.is_empty() {
                        through = Some(c.by);
                    }
                } else if ahead > (2.6 * big).max(14.0) {
                    let c = crossings(e, ahead, Some(f));
                    if c.by.is_empty() || ahead - c.covered > (1.2 * big).max(8.0) {
                        continue;
                    }
                    through = Some(c.by);
                }
                if ahead < -2.0 {
                    continue;
                }
                let sized_differ = matches!((&s.size, &t.size), (Some(a), Some(b)) if a.w != b.w || a.d != b.d);
                let kind = if (s.d_pt - t.d_pt).abs() > 0.6f64.max(0.06 * big) || sized_differ { "transition" } else { "joint" };
                let mut l = Link::new(kind, *e, Some(*f), [(e.p[0] + f.p[0]) / 2.0, (e.p[1] + f.p[1]) / 2.0]).with_cost(ahead + lateral * 2.0);
                l.through = through;
                push(&mut arena, &mut cands, l);
            } else if dot.abs() < (20.0 * DEG).cos() {
                let Some(x) = cross(e.p, e.out, f.p, f.out) else { continue };
                let te = (x[0] - e.p[0]) * e.out[0] + (x[1] - e.p[1]) * e.out[1];
                let tf = (x[0] - f.p[0]) * f.out[0] + (x[1] - f.p[1]) * f.out[1];
                let reach = 2.8 * big + 6.0;
                if te < -0.6 * e.d || tf < -0.6 * f.d || te > reach || tf > reach {
                    continue;
                }
                if (te < -0.3 * e.d && tf > 0.3 * f.d) || (tf < -0.3 * f.d && te > 0.3 * e.d) {
                    continue;
                }
                let wide = if e.d.max(f.d) / 1e-6f64.max(e.d.min(f.d)) > 1.4 { 8.0 } else { 0.0 };
                let mut l = Link::new("elbow", *e, Some(*f), x).with_cost(te + tf + 4.0 + wide);
                l.angle = Some((-dot).clamp(-1.0, 1.0).acos() / DEG);
                l.reach_e = te.max(tf);
                push(&mut arena, &mut cands, l);
            }
        }
    }
    // a line across an end / an end cap of its own / angled lines ahead
    let mut cap_piece_cache: HashMap<(usize, char), bool> = HashMap::new();
    let mut cap_piece = |e: &End| -> bool {
        if let Some(&c) = cap_piece_cache.get(&e.key()) {
            return c;
        }
        let s = &stretches[e.s];
        let mut across = vec![];
        if let Some(dl) = duct {
            for i in dl.index.query(e.p[0] - e.d, e.p[1] - e.d, e.p[0] + e.d, e.p[1] + e.d) {
                let g = &dl.segs[i];
                let (gx, gy) = (g.x2 - g.x1, g.y2 - g.y1);
                let l = gx.jhypot(gy);
                if l < 0.9 * e.d || l > e.d + 1.5 || ((gx * s.dir[0] + gy * s.dir[1]) / l).abs() > 0.05 {
                    continue;
                }
                let (mx, my) = ((g.x1 + g.x2) / 2.0, (g.y1 + g.y2) / 2.0);
                let u = (mx - e.p[0]) * e.out[0] + (my - e.p[1]) * e.out[1];
                let v = (mx - e.p[0]) * -e.out[1] + (my - e.p[1]) * e.out[0];
                if v.abs() < 0.3 * e.d && u > -2.0 && u < 5.0 {
                    across.push(u);
                }
            }
        }
        let mut us: Vec<f64> = vec![];
        for u in across {
            let r = crate::js_round(u * 10.0) / 10.0;
            if !us.contains(&r) {
                us.push(r);
            }
        }
        us.sort_by(f64::total_cmp);
        let mut kept: Vec<f64> = vec![];
        for (i, &u) in us.iter().enumerate() {
            if i == 0 || u - us[i - 1] > 0.3 {
                kept.push(u);
            }
        }
        let n = kept.len();
        let cap = n >= 2 && kept[n - 1] - kept[n - 2] < 1.3 && kept[n - 2] < 2.0;
        cap_piece_cache.insert(e.key(), cap);
        cap
    };
    let angled_near = |e: &End| -> Vec<(f64, f64)> {
        let mut out = vec![];
        let Some(dl) = duct else { return out };
        for i in dl.index.query(e.p[0] - e.d * 1.5, e.p[1] - e.d * 1.5, e.p[0] + e.d * 1.5, e.p[1] + e.d * 1.5) {
            let g = &dl.segs[i];
            let l = (g.x2 - g.x1).jhypot(g.y2 - g.y1);
            if l < 0.2 {
                continue;
            }
            let c = (((g.x2 - g.x1) * e.out[0] + (g.y2 - g.y1) * e.out[1]) / l).abs();
            if !(0.2..=0.98).contains(&c) {
                continue;
            }
            out.push((i as f64, 0.0));
        }
        out
    };
    let turns_on = |e: &End| -> bool {
        let Some(dl) = duct else { return false };
        let mut n = 0;
        for (i, _) in angled_near(e) {
            let g = &dl.segs[i as usize];
            for (x, y) in [(g.x1, g.y1), (g.x2, g.y2)] {
                let t = (x - e.p[0]) * e.out[0] + (y - e.p[1]) * e.out[1];
                let v = (x - e.p[0]) * -e.out[1] + (y - e.p[1]) * e.out[0];
                if t > 0.3 && t < 1.3 * e.d && v.abs() < 1.3 * e.d {
                    n += 1;
                    break;
                }
            }
        }
        n >= 2
    };
    let turn_side = |e: &End| -> f64 {
        let Some(dl) = duct else { return 0.0 };
        let (mut sv, mut n) = (0.0, 0);
        for (i, _) in angled_near(e) {
            let g = &dl.segs[i as usize];
            for (x, y) in [(g.x1, g.y1), (g.x2, g.y2)] {
                let t = (x - e.p[0]) * e.out[0] + (y - e.p[1]) * e.out[1];
                let v = (x - e.p[0]) * -e.out[1] + (y - e.p[1]) * e.out[0];
                if t > 0.3 && t < 1.3 * e.d && v.abs() < 1.3 * e.d {
                    sv += v;
                    n += 1;
                }
            }
        }
        if n >= 2 && (sv / n as f64).abs() > 0.25 * e.d {
            sgn(sv)
        } else {
            0.0
        }
    };
    // taps: an end that runs into the side of another stretch
    for e in &ends {
        for (k, t) in stretches.iter().enumerate() {
            if k == e.s || t.dropped {
                continue;
            }
            let u = t.dir[0] * e.p[0] + t.dir[1] * e.p[1];
            if u < t.u0 - 0.3 * t.d_pt || u > t.u1 + 0.3 * t.d_pt {
                continue;
            }
            let r = t.nrm[0] * e.p[0] + t.nrm[1] * e.p[1];
            let off = r - t.rho;
            let gap = off.abs() - t.d_pt / 2.0;
            if gap > (1.1 * e.d).max(1.2 * ft) {
                continue;
            }
            let over = gap < -0.4 * e.d - 1.0;
            if over && (gap < -t.d_pt / 2.0 - 1.0 || e.d > t.d_pt - 1.0) {
                continue;
            }
            let toward = [-sgn(off) * t.nrm[0], -sgn(off) * t.nrm[1]];
            if if over { (e.out[0] * t.nrm[0] + e.out[1] * t.nrm[1]).abs() < 0.6 } else { e.out[0] * toward[0] + e.out[1] * toward[1] < 0.6 } {
                continue;
            }
            let shoe = if over { None } else { shoe_at(e, t, off) };
            let t_big = match &t.size {
                Some(z) if z.shape == "rect" => z.w.max(z.d) * ft / 12.0,
                _ => t.d_pt,
            };
            if shoe.is_none() && e.d > t.d_pt.max(t_big) + 1.5 {
                continue;
            }
            if gap > 1.0 && cap_piece(e) {
                continue;
            }
            let at = [t.dir[0] * u + t.nrm[0] * t.rho, t.dir[1] * u + t.nrm[1] * t.rho];
            let s = &stretches[e.s];
            let other_sys = if label_clash(s, t) { 30.0 } else { 0.0 };
            if over {
                let mut l = Link::new("tap", *e, None, at).with_cost(10.0 + gap.abs() + other_sys);
                l.stretch = Some(k);
                l.over = Some("above".into());
                push(&mut arena, &mut cands, l);
                continue;
            }
            let off_end = if u + e.d / 2.0 > t.u1 + 0.5 || u - e.d / 2.0 < t.u0 - 0.5 { 6.0 } else { 0.0 };
            let cost = (if shoe.is_some() { 6.0 } else { 8.0 }) + gap.abs() + if gap > (1.1 * e.d).max(8.0) { 10.0 } else { 0.0 } + off_end + other_sys;
            let mut l = Link::new("tap", *e, None, at).with_cost(cost);
            l.stretch = Some(k);
            l.shoe = shoe;
            push(&mut arena, &mut cands, l);
        }
    }
    // a runout drawn hidden under a duct on to an air device under it
    let devices = o.devices;
    let hidden_to = |e: &End| -> Option<(usize, f64, usize, i32)> {
        let lines = lines?;
        if e.d > ft {
            return None;
        }
        for (k, t) in stretches.iter().enumerate() {
            if k == e.s || t.dropped || t.d_pt < 1.4 * e.d {
                continue;
            }
            let c = t.nrm[0] * e.out[0] + t.nrm[1] * e.out[1];
            if c.abs() < 0.94 {
                continue;
            }
            let off = t.nrm[0] * e.p[0] + t.nrm[1] * e.p[1] - t.rho;
            if (off.abs() - t.d_pt / 2.0).abs() > 2.5 || sgn(off) * c > 0.0 {
                continue;
            }
            let u0 = t.dir[0] * e.p[0] + t.dir[1] * e.p[1];
            if u0 < t.u0 + 1.0 || u0 > t.u1 - 1.0 {
                continue;
            }
            let in_band = |q: Pt| (t.nrm[0] * q[0] + t.nrm[1] * q[1] - t.rho).abs() < t.d_pt / 2.0 - 0.5;
            let fine = |g: &almosttakeoff_model::Seg| {
                let w = lines.path(g).map(|p| p.w);
                let l = (g.x2 - g.x1).jhypot(g.y2 - g.y1);
                w.is_none_or(|w| w < 0.6) && l > 0.2 && l < 8.0
            };
            let mut seen: HashSet<usize> = HashSet::new();
            let mut sides: HashSet<i32> = HashSet::new();
            let mut queue: VecDeque<usize> = VecDeque::new();
            let r0 = e.d + 4.0;
            for i in lines.index.query(e.p[0] - r0, e.p[1] - r0, e.p[0] + r0, e.p[1] + r0) {
                let g = &lines.segs[i];
                if !fine(g) {
                    continue;
                }
                let l = (g.x2 - g.x1).jhypot(g.y2 - g.y1);
                if (((g.x2 - g.x1) * e.out[0] + (g.y2 - g.y1) * e.out[1]) / l).abs() < 0.97 {
                    continue;
                }
                let (mx, my) = ((g.x1 + g.x2) / 2.0 - e.p[0], (g.y1 + g.y2) / 2.0 - e.p[1]);
                let tt = mx * e.out[0] + my * e.out[1];
                let v = mx * -e.out[1] + my * e.out[0];
                if tt > 0.0 && tt < e.d + 4.0 && (v.abs() - e.d / 2.0).abs() < 1.0 {
                    seen.insert(i);
                    sides.insert(sgn(v) as i32);
                    queue.push_back(i);
                }
            }
            if sides.len() < 2 {
                continue;
            }
            let reach = 7.0 * ft;
            while let Some(qi) = queue.pop_front() {
                if seen.len() >= 600 {
                    break;
                }
                let g = &lines.segs[qi];
                for (x, y) in [(g.x1, g.y1), (g.x2, g.y2)] {
                    for j in lines.index.query(x - 4.0, y - 4.0, x + 4.0, y + 4.0) {
                        if seen.contains(&j) {
                            continue;
                        }
                        let h = &lines.segs[j];
                        if !fine(h) {
                            continue;
                        }
                        let m = [(h.x1 + h.x2) / 2.0, (h.y1 + h.y2) / 2.0];
                        if !in_band(m) || (m[0] - e.p[0]).jhypot(m[1] - e.p[1]) > reach {
                            continue;
                        }
                        if (h.x1 - x).jhypot(h.y1 - y).min((h.x2 - x).jhypot(h.y2 - y)) > 4.0 {
                            continue;
                        }
                        seen.insert(j);
                        queue.push_back(j);
                    }
                }
            }
            if seen.len() < 4 {
                continue;
            }
            let (mut lo, mut hi) = (0f64, 0f64);
            for &i in &seen {
                let g = &lines.segs[i];
                let l = (g.x2 - g.x1).jhypot(g.y2 - g.y1);
                if (((g.x2 - g.x1) * t.dir[0] + (g.y2 - g.y1) * t.dir[1]) / l).abs() < 0.97 {
                    continue;
                }
                for q in [[g.x1, g.y1], [g.x2, g.y2]] {
                    let du = t.dir[0] * q[0] + t.dir[1] * q[1] - u0;
                    lo = lo.min(du);
                    hi = hi.max(du);
                }
            }
            let way: i32 = if hi.max(-lo) < 1.5 * e.d { 0 } else if hi > -lo { 1 } else { -1 };
            let span = if way > 0 { hi } else { -lo };
            let mut best: Option<(usize, f64)> = None;
            for (dk, d) in devices.iter().enumerate() {
                if d.turn_box {
                    continue;
                }
                let du = t.dir[0] * d.cx + t.dir[1] * d.cy - u0;
                let dn = t.nrm[0] * d.cx + t.nrm[1] * d.cy - t.rho;
                let half = (d.x1 - d.x0).max(d.y1 - d.y0) / 2.0;
                let hit;
                if way != 0 {
                    let wf = way as f64;
                    if dn.abs() > t.d_pt / 2.0 + half / 2.0 || du * wf < e.d / 2.0 || du * wf > span + half + e.d {
                        continue;
                    }
                    hit = (du * wf - span).abs();
                } else {
                    if du.abs() > half + e.d / 2.0 {
                        continue;
                    }
                    let tt = -sgn(off) * dn + t.d_pt / 2.0;
                    if tt < 0.0 || tt > t.d_pt + 2.0 * half + 4.0 {
                        continue;
                    }
                    hit = du.abs();
                }
                if best.is_none_or(|b| hit < b.1) {
                    best = Some((dk, hit));
                }
            }
            if let Some((dk, hit)) = best {
                return Some((dk, hit, k, way));
            }
        }
        None
    };
    for e in &ends {
        let Some((dk, hit, under, way)) = hidden_to(e) else { continue };
        let d = &devices[dk];
        let mut l = Link::new("device", *e, None, [d.cx, d.cy]).with_cost(10.0 + hit / 8.0);
        l.device = Some(dk);
        l.through = Some(vec![under]);
        l.hidden = true;
        if way != 0 {
            let t = (e.d / 2.0).max(stretches[under].d_pt.min((d.cx - e.p[0]) * e.out[0] + (d.cy - e.p[1]) * e.out[1]));
            l.via = Some(vec![[e.p[0] + e.out[0] * t, e.p[1] + e.out[1] * t]]);
            l.elbow = true;
        }
        push(&mut arena, &mut cands, l);
    }
    // (round 8) a branch leaving a main's side hidden under a duct that runs along over it
    let hidden_leg = |e: &End| -> Option<Link> {
        let dl = duct?;
        let lines = lines?;
        if e.d > 2.0 * ft {
            return None;
        }
        let mut best: Option<Link> = None;
        for (k, t) in stretches.iter().enumerate() {
            if k == e.s || t.dropped {
                continue;
            }
            let c = t.nrm[0] * e.out[0] + t.nrm[1] * e.out[1];
            if c.abs() < 0.94 {
                continue;
            }
            let off = t.nrm[0] * e.p[0] + t.nrm[1] * e.p[1] - t.rho;
            let s = sgn(off);
            if s * c > 0.0 || off.abs() <= t.d_pt / 2.0 {
                continue;
            }
            if off.abs() - t.d_pt / 2.0 > 2.0 * e.d + 2.0 {
                continue;
            }
            let ue = t.dir[0] * e.p[0] + t.dir[1] * e.p[1];
            if ue < t.u0 - e.d || ue > t.u1 + e.d {
                continue;
            }
            let rr0 = 8.0 * ft;
            let mut pieces: Vec<(f64, f64, f64)> = vec![];
            for i in dl.index.query(e.p[0] - rr0, e.p[1] - rr0, e.p[0] + rr0, e.p[1] + rr0) {
                let g = &dl.segs[i];
                let l = (g.x2 - g.x1).jhypot(g.y2 - g.y1);
                if l < 1.0 || (((g.x2 - g.x1) * t.dir[0] + (g.y2 - g.y1) * t.dir[1]) / l).abs() < 0.995 {
                    continue;
                }
                let r = (t.nrm[0] * (g.x1 + g.x2) + t.nrm[1] * (g.y1 + g.y2)) / 2.0 - t.rho;
                if s * r < t.d_pt / 2.0 + 0.5 || s * r > off.abs() - 1.0 {
                    continue;
                }
                let (a, b) = (t.dir[0] * g.x1 + t.dir[1] * g.y1, t.dir[0] * g.x2 + t.dir[1] * g.y2);
                pieces.push((r, a.min(b), a.max(b)));
            }
            pieces.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
            let mut walls: Vec<(f64, f64, f64)> = vec![];
            for p in pieces {
                match walls.iter_mut().find(|x| (x.0 - p.0).abs() < 0.4 && p.1 <= x.2 + 1.5 && p.2 >= x.1 - 1.5) {
                    Some(w) => {
                        w.1 = w.1.min(p.1);
                        w.2 = w.2.max(p.2);
                    }
                    None => walls.push(p),
                }
            }
            for &(wr, wu0, wu1) in &walls {
                for way in [1.0, -1.0] {
                    let near = if way > 0.0 { wu0 - ue } else { ue - wu1 };
                    if near < 0.3 * e.d || near > 2.2 * e.d {
                        continue;
                    }
                    let far = if way > 0.0 { wu1 } else { wu0 };
                    if (far - ue).abs() < 2.0 * e.d {
                        continue;
                    }
                    let ri = wr - s * e.d;
                    if ri.abs() > t.d_pt / 2.0 - 0.5 {
                        continue;
                    }
                    let mid = [t.dir[0] * (wu0 + wu1) / 2.0 + t.nrm[0] * (t.rho + ri), t.dir[1] * (wu0 + wu1) / 2.0 + t.nrm[1] * (t.rho + ri)];
                    let rr = (wu1 - wu0) / 2.0 + 2.0;
                    let mut cov = 0.0;
                    for i in lines.index.query(mid[0] - rr, mid[1] - rr, mid[0] + rr, mid[1] + rr) {
                        let g = &lines.segs[i];
                        let p = lines.path(g);
                        let l = (g.x2 - g.x1).jhypot(g.y2 - g.y1);
                        if l < 0.3 || !(p.is_some_and(|p| p.dash) || p.map(|p| p.w).unwrap_or(0.0) < 0.6) || (((g.x2 - g.x1) * t.dir[0] + (g.y2 - g.y1) * t.dir[1]) / l).abs() < 0.995 {
                            continue;
                        }
                        let r = (t.nrm[0] * (g.x1 + g.x2) + t.nrm[1] * (g.y1 + g.y2)) / 2.0 - t.rho;
                        if (r - ri).abs() > 1f64.max(0.15 * e.d) {
                            continue;
                        }
                        let (a, b) = (t.dir[0] * g.x1 + t.dir[1] * g.y1, t.dir[0] * g.x2 + t.dir[1] * g.y2);
                        cov += 0f64.max(a.max(b).min(wu1) - a.min(b).max(wu0));
                    }
                    if cov < 0.5 * (wu1 - wu0) {
                        continue;
                    }
                    let rc = wr - (s * e.d) / 2.0;
                    for (m, mm) in stretches.iter().enumerate() {
                        if m == k || m == e.s || mm.dropped || (mm.dir[0] * t.nrm[0] + mm.dir[1] * t.nrm[1]).abs() < 0.94 {
                            continue;
                        }
                        let uw = t.dir[0] * (mm.a[0] + mm.b[0]) / 2.0 + t.dir[1] * (mm.a[1] + mm.b[1]) / 2.0 - (way * mm.d_pt) / 2.0;
                        if (far - uw).abs() > 2.0 {
                            continue;
                        }
                        let p = [t.dir[0] * uw + t.nrm[0] * (t.rho + rc), t.dir[1] * uw + t.nrm[1] * (t.rho + rc)];
                        let um = mm.dir[0] * p[0] + mm.dir[1] * p[1];
                        let out_by = 0f64.max(mm.u0 - um).max(um - mm.u1);
                        if out_by > mm.d_pt {
                            continue;
                        }
                        let corner = [t.dir[0] * ue + t.nrm[0] * (t.rho + rc), t.dir[1] * ue + t.nrm[1] * (t.rho + rc)];
                        let cost = 7.0 + (far - uw).abs() + out_by / 4.0;
                        if best.as_ref().is_none_or(|b| cost < b.c()) {
                            let mut l = Link::new("tap", *e, None, p).with_cost(cost);
                            l.stretch = Some(m);
                            l.via = Some(vec![corner]);
                            l.through = Some(vec![k]);
                            l.hidden = true;
                            best = Some(l);
                        }
                    }
                }
            }
        }
        best
    };
    for e in &ends {
        if let Some(h) = hidden_leg(e) {
            push(&mut arena, &mut cands, h);
        }
    }
    // devices: an end on (or at) an air device
    for e in &ends {
        for (k, d) in devices.iter().enumerate() {
            if d.turn_box {
                continue;
            }
            let out = (d.x0 - e.p[0]).max(0.0).max(e.p[0] - d.x1) + (d.y0 - e.p[1]).max(0.0).max(e.p[1] - d.y1);
            let near = 4f64.max(0.4 * e.d);
            if out <= near {
                let mut l = Link::new("device", *e, None, [d.cx, d.cy]).with_cost(12.0 + out);
                l.device = Some(k);
                push(&mut arena, &mut cands, l);
                continue;
            }
            if out <= 2.0 * e.d + 4.0 && e.d <= ft && (d.x1 - d.x0).min(d.y1 - d.y0) >= 1.2 * e.d {
                let c = [d.cx - e.p[0], d.cy - e.p[1]];
                let sd = turn_side(e);
                let lat = c[0] * -e.out[1] + c[1] * e.out[0];
                if c[0] * e.out[0] + c[1] * e.out[1] >= -0.5 * e.d && turns_on(e) && !(sd != 0.0 && lat.abs() > e.d / 2.0 && sgn(lat) != sd) {
                    let mut l = Link::new("device", *e, None, [d.cx, d.cy]).with_cost(12.0 + out);
                    l.device = Some(k);
                    l.elbow = true;
                    push(&mut arena, &mut cands, l);
                    continue;
                }
            }
            if out > 4.0 * ft {
                continue;
            }
            let Some(t_in) = ray_box(e.p, e.out, d) else { continue };
            if t_in > 4.0 * ft {
                continue;
            }
            let x = crossings(e, t_in, None);
            if x.by.is_empty() && t_in <= 2.5 * ft && ticks(e, 0.0, t_in) >= 2 {
                let mut l = Link::new("device", *e, None, [d.cx, d.cy]).with_cost(12.0 + t_in / 2.0);
                l.device = Some(k);
                push(&mut arena, &mut cands, l);
                continue;
            }
            if x.by.is_empty() || t_in - x.covered > 6f64.max(0.8 * e.d) || t_in < x.last - 1.0 {
                continue;
            }
            let mut l = Link::new("device", *e, None, [d.cx, d.cy]).with_cost(12.0 + t_in - x.covered);
            l.device = Some(k);
            l.through = Some(x.by);
            push(&mut arena, &mut cands, l);
        }
    }
    // one duct passing under a narrower one stacked on top of it in plan
    for i in 0..ends.len() {
        let e = &ends[i];
        for f in &ends[i + 1..] {
            if f.s == e.s || (e.d - f.d).abs() > 1.2 {
                continue;
            }
            if e.out[0] * f.out[0] + e.out[1] * f.out[1] > -0.999 {
                continue;
            }
            let g = [f.p[0] - e.p[0], f.p[1] - e.p[1]];
            let ahead = g[0] * e.out[0] + g[1] * e.out[1];
            if ahead < 3.0 * e.d || ahead > 30.0 * ft || (g[0] * -e.out[1] + g[1] * e.out[0]).abs() > 1.5 {
                continue;
            }
            let mut by = vec![];
            let mut covered = 0.0;
            for (k, x) in stretches.iter().enumerate() {
                if k == e.s || k == f.s || x.dropped || x.d_pt > 0.9 * e.d {
                    continue;
                }
                if (x.dir[0] * e.out[0] + x.dir[1] * e.out[1]).abs() < 0.999 {
                    continue;
                }
                let m = [(x.a[0] + x.b[0]) / 2.0 - e.p[0], (x.a[1] + x.b[1]) / 2.0 - e.p[1]];
                if (m[0] * -e.out[1] + m[1] * e.out[0]).abs() > 1.5 {
                    continue;
                }
                let ta = (x.a[0] - e.p[0]) * e.out[0] + (x.a[1] - e.p[1]) * e.out[1];
                let tb = (x.b[0] - e.p[0]) * e.out[0] + (x.b[1] - e.p[1]) * e.out[1];
                let (lo, hi) = (0f64.max(ta.min(tb)), ahead.min(ta.max(tb)));
                if hi - lo < 1.0 {
                    continue;
                }
                covered += hi - lo;
                by.push(k);
            }
            if by.is_empty() || covered < 0.8 * ahead {
                continue;
            }
            let (s, t) = (&stretches[e.s], &stretches[f.s]);
            let kind = if matches!((&s.size, &t.size), (Some(a), Some(b)) if a.w != b.w || a.d != b.d) { "transition" } else { "joint" };
            let mut l = Link::new(kind, *e, Some(*f), [(e.p[0] + f.p[0]) / 2.0, (e.p[1] + f.p[1]) / 2.0]).with_cost(9.0);
            l.through = Some(by);
            l.stacked = true;
            push(&mut arena, &mut cands, l);
        }
    }
    let inf = f64::INFINITY;
    // a narrow end in line with a much wider one, and round an elbow from a duct its own width: the elbow
    let snapshot: Vec<usize> = cands.clone();
    for &ci in &snapshot {
        let c = arena[ci].clone();
        if c.kind != "transition" || c.to.is_none() || c.c() == inf {
            continue;
        }
        let to = c.to.unwrap();
        let (n, w) = if c.from.d < to.d { (c.from, to) } else { (to, c.from) };
        if w.d < 1.4 * n.d {
            continue;
        }
        let alt = snapshot.iter().any(|&ei| {
            let e = &arena[ei];
            e.kind == "elbow" && e.c() != inf && e.c() < c.c() + 10.0 && [Some(e.from), e.to].iter().flatten().any(|x| x.key() == n.key()) && {
                let oth = if e.from.key() == n.key() { e.to.unwrap() } else { e.from };
                (oth.d - n.d).abs() <= 0.1 * n.d + 0.5
            }
        });
        if alt {
            arena[ci].cost = Some(c.c() + 10.0);
        }
    }
    // an elbow onto one of two ends in line with each other: the other duct comes into the side of that fitting (a tee)
    let mut in_line: HashMap<(usize, char), Vec<End>> = HashMap::new();
    for &ci in &cands {
        let c = &arena[ci];
        if (c.kind == "joint" || c.kind == "transition") && c.to.is_some() && !c.stacked {
            let to = c.to.unwrap();
            for (x, z) in [(c.from, to), (to, c.from)] {
                in_line.entry(x.key()).or_default().push(z);
            }
        }
    }
    for ci in cands.clone() {
        let c = arena[ci].clone();
        if c.kind != "elbow" || c.c() == inf {
            continue;
        }
        let to = c.to.unwrap();
        for (x, y) in [(c.from, to), (to, c.from)] {
            let zs = in_line.get(&x.key()).cloned().unwrap_or_default();
            let z = zs.iter().find(|z| {
                let span = (z.p[0] - x.p[0]) * x.out[0] + (z.p[1] - x.p[1]) * x.out[1];
                let g = [y.p[0] - x.p[0], y.p[1] - x.p[1]];
                let t = g[0] * x.out[0] + g[1] * x.out[1];
                let side = (g[0] * -x.out[1] + g[1] * x.out[0]).abs();
                span > 2.0 && y.d <= 0.8 * x.d.min(z.d) && t > -1.0 && t < span + 1.0 && side <= x.d.max(z.d) / 2.0 + y.d + 4.0 && (y.out[0] * x.out[0] + y.out[1] * x.out[1]).abs() < 0.5
            });
            if z.is_none() {
                continue;
            }
            let t = (y.p[0] - x.p[0]) * x.out[0] + (y.p[1] - x.p[1]) * x.out[1];
            arena[ci].cost = Some(inf);
            let mut l = Link::new("tap", y, None, [x.p[0] + x.out[0] * t, x.p[1] + x.out[1] * t]).with_cost(6.0);
            l.stretch = Some(x.s);
            l.fitting = true;
            push(&mut arena, &mut cands, l);
            break;
        }
    }
    // two ends that join each other and both touch the same air device: one duct passing over it
    let mut dev_of: HashMap<(usize, char), HashSet<usize>> = HashMap::new();
    for &ci in &cands {
        let c = &arena[ci];
        if c.kind == "device" {
            dev_of.entry(c.from.key()).or_default().insert(c.device.unwrap());
        }
    }
    for &ci in &cands {
        let c = &arena[ci];
        let Some(to) = c.to else { continue };
        if c.kind != "elbow" && c.kind != "joint" && c.kind != "transition" {
            continue;
        }
        if (c.from.d - to.d).abs() > 1.5 || (c.from.p[0] - to.p[0]).jhypot(c.from.p[1] - to.p[1]) > 1.5 * c.from.d.max(to.d) + 2.0 {
            continue;
        }
        if let (Some(a), Some(b)) = (dev_of.get(&c.from.key()), dev_of.get(&to.key())) {
            if a.iter().any(|k| b.contains(k)) {
                let nc = c.c().min(5.0);
                arena[ci].cost = Some(nc);
            }
        }
    }
    // an end that passes over or under a duct to something beyond it does not tap that duct
    let mut passes: HashSet<((usize, char), usize)> = HashSet::new();
    for &ci in &cands {
        let c = &arena[ci];
        if let Some(th) = &c.through {
            for e in [Some(c.from), c.to].iter().flatten() {
                for &k in th {
                    passes.insert((e.key(), k));
                }
            }
        }
    }
    let shoe_on: HashSet<((usize, char), usize)> = cands.iter().map(|&ci| &arena[ci]).filter(|c| c.kind == "tap" && c.shoe.is_some()).map(|c| (c.from.key(), c.stretch.unwrap())).collect();
    for &ci in &cands {
        let c = &arena[ci];
        let mut kill = c.kind == "tap" && c.shoe.is_none() && passes.contains(&(c.from.key(), c.stretch.unwrap_or(usize::MAX)));
        if let Some(th) = &c.through {
            if [Some(c.from), c.to].iter().flatten().any(|e| th.iter().any(|k| shoe_on.contains(&(e.key(), *k)))) {
                kill = true;
            }
        }
        if kill {
            arena[ci].cost = Some(inf);
        }
    }
    // a link onto a VAV box's casing is the other end's 'vav'
    for &ci in &cands {
        let c = arena[ci].clone();
        let vs = match c.to {
            Some(to) if stretches[to.s].vav.is_some() => Some(to),
            Some(_) if stretches[c.from.s].vav.is_some() => Some(c.from),
            _ => None,
        };
        if c.kind == "tap" && stretches[c.stretch.unwrap()].vav.is_some() {
            let l = &mut arena[ci];
            l.kind = "vav".into();
            l.vav = Some(VavAt { tag: stretches[c.stretch.unwrap()].vav.clone().unwrap(), x: c.at[0], y: c.at[1] });
            l.cost = Some(c.c() + 1.0);
            continue;
        }
        let Some(vs) = vs else { continue };
        if c.kind == "elbow" && (c.reach_e > c.from.d.max(c.to.unwrap().d) || stretches[vs.s].vav_dual) {
            arena[ci].cost = Some(inf);
            continue;
        }
        let other = if Some(vs) == c.to { c.from } else { c.to.unwrap() };
        if stretches[other.s].vav.is_some() {
            continue;
        }
        let l = &mut arena[ci];
        l.kind = "vav".into();
        l.vav = Some(VavAt { tag: stretches[vs.s].vav.clone().unwrap(), x: c.at[0], y: c.at[1] });
        l.from = other;
        l.to = None;
    }
    // greedy: cheapest first, an end takes one link
    let mut sorted = cands.clone();
    sorted.sort_by(|a, b| arena[*a].c().total_cmp(&arena[*b].c()));
    let mut taken: HashMap<(usize, char), usize> = HashMap::new();
    let mut order: Vec<usize> = vec![];
    for l in forced_links {
        arena.push(l);
        let li = arena.len() - 1;
        let c = &arena[li];
        taken.insert(c.from.key(), li);
        if let Some(to) = c.to {
            taken.insert(to.key(), li);
        }
        order.push(li);
    }
    for &ci in &sorted {
        let c = &arena[ci];
        if forced.1.contains(&c.from.key()) && (c.kind != "device" || c.to.is_some()) {
            arena[ci].cost = Some(inf);
        }
    }
    // (JS keys this by the link's device: a hidden tap has none, so after one hidden tap the rest are passed over)
    let mut hidden_dev: HashSet<Option<usize>> = HashSet::new();
    for &ci in &sorted {
        let c = &arena[ci];
        if c.c() == inf {
            continue;
        }
        if taken.contains_key(&c.from.key()) || c.to.is_some_and(|t| taken.contains_key(&t.key())) {
            continue;
        }
        if c.hidden {
            if hidden_dev.contains(&c.device) {
                continue;
            }
            hidden_dev.insert(c.device);
        }
        taken.insert(c.from.key(), ci);
        if let Some(t) = c.to {
            taken.insert(t.key(), ci);
        }
        order.push(ci);
    }
    // a branch into the very end of a duct whose end joins nothing else: the duct turns into the branch there
    for li in order.clone() {
        let c = arena[li].clone();
        if c.kind != "tap" || c.over.is_some() {
            continue;
        }
        let Some(ts) = c.stretch else { continue };
        let t = &stretches[ts];
        let u = t.dir[0] * c.at[0] + t.dir[1] * c.at[1];
        for w in ['a', 'b'] {
            let u_end = if w == 'a' { t.u0 } else { t.u1 };
            if (u - u_end).abs() > 0.6 * t.d_pt {
                continue;
            }
            if taken.contains_key(&(ts, w)) {
                continue;
            }
            let Some(f) = ends.iter().find(|e| e.s == ts && e.w == w) else { continue };
            let dot = f.out[0] * c.from.out[0] + f.out[1] * c.from.out[1];
            if dot.abs() > (60.0 * DEG).cos() {
                continue;
            }
            let l = &mut arena[li];
            l.kind = "elbow".into();
            l.to = Some(*f);
            l.at = [t.dir[0] * u_end + t.nrm[0] * t.rho, t.dir[1] * u_end + t.nrm[1] * t.rho];
            l.angle = Some(90.0);
            l.stretch = None;
            taken.insert((ts, w), li);
            break;
        }
    }
    let mut links = Links { arena, order, taken, cleared: HashSet::new() };
    boxless_vavs(stretches, &ends, &mut links, &mut *o.boxless, o.vav_inlets, ft);
    let Links { mut arena, mut order, mut taken, cleared } = links;
    let vav_of = |i: usize| if cleared.contains(&i) { None } else { stretches[i].vav.as_ref() };
    let add = |arena: &mut Vec<Link>, order: &mut Vec<usize>, taken: &mut HashMap<(usize, char), usize>, l: Link| {
        arena.push(l);
        let li = arena.len() - 1;
        taken.insert(arena[li].from.key(), li);
        order.push(li);
        li
    };
    // a casing's end with nothing in line with it: every free duct end facing it within 2.5 feet joins the box there
    for (si, st) in stretches.iter().enumerate() {
        let Some(tag) = vav_of(si) else { continue };
        for e in ends_of(st, si) {
            if taken.contains_key(&e.key()) {
                continue;
            }
            let mut got = vec![];
            for f in &ends {
                if f.s == si || taken.contains_key(&f.key()) || vav_of(f.s).is_some() {
                    continue;
                }
                let t = &stretches[f.s];
                if label_clash(st, t) {
                    continue;
                }
                if e.out[0] * f.out[0] + e.out[1] * f.out[1] > -(20.0 * DEG).cos() {
                    continue;
                }
                let g = [f.p[0] - e.p[0], f.p[1] - e.p[1]];
                let ahead = g[0] * e.out[0] + g[1] * e.out[1];
                let lateral = (g[0] * -e.out[1] + g[1] * e.out[0]).abs();
                if ahead < -2.0 || ahead > 2.5 * ft || lateral > (e.d + f.d) / 2.0 + 1.0 {
                    continue;
                }
                got.push(*f);
            }
            for f in &got {
                let mut l = Link::new("vav", *f, None, e.p);
                l.vav = Some(VavAt { tag: tag.clone(), x: e.p[0], y: e.p[1] });
                add(&mut arena, &mut order, &mut taken, l);
            }
            if !got.is_empty() {
                arena.push(Link::new("vav-end", e, None, e.p));
                taken.insert(e.key(), arena.len() - 1);
            }
        }
    }
    // (round 8) a box drawn across its ducts: a free duct end facing a long side joins the box
    for (si, st) in stretches.iter().enumerate() {
        let Some(tag) = vav_of(si) else { continue };
        for f in &ends {
            if f.s == si || taken.contains_key(&f.key()) || vav_of(f.s).is_some() {
                continue;
            }
            let facing = f.out[0] * st.nrm[0] + f.out[1] * st.nrm[1];
            if facing.abs() < (15.0 * DEG).cos() {
                continue;
            }
            let u = st.dir[0] * f.p[0] + st.dir[1] * f.p[1];
            if u < st.u0 - 2.0 || u > st.u1 + 2.0 {
                continue;
            }
            let r = st.nrm[0] * f.p[0] + st.nrm[1] * f.p[1] - st.rho;
            if r * facing >= 0.0 {
                continue;
            }
            let gap = r.abs() - st.d_pt / 2.0;
            if gap < -2.0 || gap > 2.0 * ft {
                continue;
            }
            let mut l = Link::new("vav", *f, None, f.p);
            l.vav = Some(VavAt { tag: tag.clone(), x: f.p[0], y: f.p[1] });
            l.across = true;
            add(&mut arena, &mut order, &mut taken, l);
        }
    }
    // what is left: a tee at an elbow's corner, a turn box, an elbow into a duct beside it, a round riser, a VAV box
    // near, a cap line across the end, the view's cropped edge, or open
    for e in &ends {
        if taken.contains_key(&e.key()) {
            continue;
        }
        let mut corner: Option<(End, f64)> = None;
        for f in &ends {
            if f.s == e.s {
                continue;
            }
            let Some(&lfi) = taken.get(&f.key()) else { continue };
            if arena[lfi].kind != "elbow" {
                continue;
            }
            let t = &stretches[f.s];
            if e.out[0] * f.out[0] + e.out[1] * f.out[1] > -(10.0 * DEG).cos() {
                continue;
            }
            let g = [f.p[0] - e.p[0], f.p[1] - e.p[1]];
            let ahead = g[0] * e.out[0] + g[1] * e.out[1];
            let lateral = (g[0] * -e.out[1] + g[1] * e.out[0]).abs();
            if ahead < -1.0 || ahead > 1.3 * e.d.max(t.d_pt) || lateral > t.d_pt / 2.0 {
                continue;
            }
            if corner.is_none_or(|c| ahead < c.1) {
                corner = Some((*f, ahead));
            }
        }
        if let Some((f, _)) = corner {
            let mut l = Link::new("tap", *e, None, f.p);
            l.stretch = Some(f.s);
            l.corner = true;
            add(&mut arena, &mut order, &mut taken, l);
            continue;
        }
        if let Some(sym) = o.symbols.get(&e.key()) {
            if sym.kind == "turn" {
                let mut l = Link::new("riser", *e, None, sym.center);
                l.up = Some(sym.up);
                l.size = sym.size;
                add(&mut arena, &mut order, &mut taken, l);
                continue;
            }
        }
        let side = turn_side(e);
        if side != 0.0 {
            let n = [-e.out[1] * side, e.out[0] * side];
            let mut tb: Option<(usize, f64, f64)> = None;
            for (k, t) in stretches.iter().enumerate() {
                if k == e.s || t.dropped || (t.dir[0] * e.out[0] + t.dir[1] * e.out[1]).abs() < 0.95 {
                    continue;
                }
                if e.d > t.d_pt + 1.0 {
                    continue;
                }
                let off = (t.nrm[0] * e.p[0] + t.nrm[1] * e.p[1]) - t.rho;
                let lat = -off * (t.nrm[0] * n[0] + t.nrm[1] * n[1]);
                let u = t.dir[0] * e.p[0] + t.dir[1] * e.p[1];
                if u < t.u0 - e.d || u > t.u1 + e.d {
                    continue;
                }
                let gap = lat - t.d_pt / 2.0;
                if lat <= 0.0 || gap > 1.5 * e.d + 2.0 || gap < -e.d {
                    continue;
                }
                if tb.is_none_or(|b| gap < b.2) {
                    tb = Some((k, u, gap));
                }
            }
            if let Some((k, u, _)) = tb {
                let t = &stretches[k];
                let mut l = Link::new("tap", *e, None, [t.dir[0] * u + t.nrm[0] * t.rho, t.dir[1] * u + t.nrm[1] * t.rho]);
                l.stretch = Some(k);
                l.elbow = true;
                add(&mut arena, &mut order, &mut taken, l);
                continue;
            }
        }
        let mut rz: Vec<(&Riser, f64, f64)> = o
            .risers
            .iter()
            .map(|z| {
                let g = [z.center[0] - e.p[0], z.center[1] - e.p[1]];
                let ahead = g[0] * e.out[0] + g[1] * e.out[1];
                let side = (g[0] * -e.out[1] + g[1] * e.out[0]).abs();
                (z, ahead, side, g[0].jhypot(g[1]) - z.r)
            })
            .filter(|q| q.1 >= -e.d / 2.0 && q.3 <= (2.5 * e.d).max(1.5 * ft) && (q.2 <= q.0.r || turns_on(e)))
            .map(|q| (q.0, q.2, q.3))
            .collect();
        rz.sort_by(|a, b| a.2.total_cmp(&b.2));
        if let Some(&(z, side, _)) = rz.first() {
            let mut l = Link::new("riser", *e, None, z.center);
            l.up = Some(z.up);
            l.round = true;
            l.elbow = side > z.r;
            add(&mut arena, &mut order, &mut taken, l);
            continue;
        }
        let s = &stretches[e.s];
        let mut vav: Option<&VavAt> = None;
        let mut vd = 7.0 * ft;
        for v in o.vavs {
            let dd = (v.x - e.p[0]).jhypot(v.y - e.p[1]);
            if dd < vd {
                vd = dd;
                vav = Some(v);
            }
        }
        let mut cap = false;
        if let Some(dl) = duct {
            for i in dl.index.query(e.p[0] - e.d, e.p[1] - e.d, e.p[0] + e.d, e.p[1] + e.d) {
                let g = &dl.segs[i];
                let (gx, gy) = (g.x2 - g.x1, g.y2 - g.y1);
                let l = gx.jhypot(gy);
                if l < 0.75 * e.d || l > 1.4 * e.d + 2.0 {
                    continue;
                }
                if ((gx * s.dir[0] + gy * s.dir[1]) / l).abs() > 0.15 {
                    continue;
                }
                let (mx, my) = ((g.x1 + g.x2) / 2.0, (g.y1 + g.y2) / 2.0);
                if (mx - e.p[0]).jhypot(my - e.p[1]) < 3f64.max(0.3 * e.d) {
                    cap = true;
                    break;
                }
            }
        }
        let near_crop = o.crop.iter().enumerate().any(|(k, v)| v.is_some_and(|v| (e.p[k % 2] - v).abs() <= 3f64.max(e.d / 2.0 + 1.5)));
        if !cap && near_crop {
            let mut l = Link::new("continues", *e, None, e.p);
            l.crop = true;
            add(&mut arena, &mut order, &mut taken, l);
            continue;
        }
        let l = match vav {
            Some(v) if !cap => {
                let mut l = Link::new("vav", *e, None, [v.x, v.y]);
                l.vav = Some(v.clone());
                l
            }
            _ => Link::new(if cap { "cap" } else { "open" }, *e, None, e.p),
        };
        add(&mut arena, &mut order, &mut taken, l);
    }
    Links { arena, order, taken, cleared }
}

/// A VAV box whose casing was not found: the change of size nearest its label (within 5 feet) is the box - the run is
/// cut there, the inlet ending at the box and the outlet starting there.
fn boxless_vavs(stretches: &[Stretch], _ends: &[End], links: &mut Links, boxless: &mut [Vav], vav_inlets: &HashMap<String, Option<f64>>, ft: f64) {
    for v in boxless.iter_mut() {
        let order = links.order.clone();
        let on_casing: Vec<usize> = order.iter().copied().filter(|&li| { let l = &links.arena[li]; l.kind == "vav" && l.vav.as_ref().is_some_and(|x| x.tag == v.tag) }).collect();
        let trans = |l: &Link| l.to.is_some() && l.kind == "transition";
        let vbox = v.bx.clone();
        let through = match &vbox {
            Some(b) if b.stretch.is_some() => {
                let mut c: Vec<usize> = order.iter().copied().filter(|&li| { let l = &links.arena[li]; trans(l) && (l.at[0] - b.x).jhypot(l.at[1] - b.y) < 2.5 * ft }).collect();
                c.sort_by(|&a, &bb| { let (la, lb) = (&links.arena[a], &links.arena[bb]); (la.at[0] - b.x).jhypot(la.at[1] - b.y).total_cmp(&(lb.at[0] - b.x).jhypot(lb.at[1] - b.y)) });
                c.first().copied()
            }
            _ => None,
        };
        if vbox.as_ref().is_some_and(|b| b.stretch.is_some()) && on_casing.len() >= 2 && through.is_none() {
            continue;
        }
        let inlet_in = vav_inlets.get(&v.tag).copied().flatten();
        let vp = vav_point(v);
        let mut inlet: Option<usize> = None;
        let mut bi = 7.0 * ft;
        if let Some(inl) = inlet_in.filter(|x| *x > 0.0) {
            for &li in &order {
                let l = &links.arena[li];
                let Some(to) = l.to else { continue };
                if l.kind != "transition" && l.kind != "joint" {
                    continue;
                }
                let (wa, wb) = (stretches[l.from.s].w_in.unwrap_or(f64::NAN), stretches[to.s].w_in.unwrap_or(f64::NAN));
                let nar = ((wa - inl).abs() <= 1.5 && wb > wa + 1.5) || ((wb - inl).abs() <= 1.5 && wa > wb + 1.5);
                if !nar {
                    continue;
                }
                let dd = (l.at[0] - vp[0]).jhypot(l.at[1] - vp[1]);
                if dd < bi {
                    bi = dd;
                    inlet = Some(li);
                }
            }
        }
        if inlet.is_none() && vbox.as_ref().is_some_and(|b| b.stretch.is_none()) {
            continue;
        }
        let mut best = inlet.or(through);
        let mut bd = 5.0 * ft;
        if best.is_none() {
            for &li in &order {
                let l = &links.arena[li];
                if l.to.is_none() || (l.kind != "transition" && l.kind != "joint") {
                    continue;
                }
                let dd = (l.at[0] - vp[0]).jhypot(l.at[1] - vp[1]) + if l.kind == "joint" { 1.5 * ft } else { 0.0 };
                if dd < bd {
                    bd = dd;
                    best = Some(li);
                }
            }
        }
        let Some(best) = best else { continue };
        if let Some(b) = &vbox {
            if b.stretch.is_some() {
                // (the guessed casing is no box)
                links.cleared.insert(b.stretch.unwrap());
                for li in &on_casing {
                    if let Some(p) = links.order.iter().position(|x| x == li) {
                        links.order.remove(p);
                    }
                    let k = links.arena[*li].from.key();
                    links.taken.remove(&k);
                }
            }
        }
        if let Some(p) = links.order.iter().position(|x| *x == best) {
            links.order.remove(p);
        }
        let bl = links.arena[best].clone();
        for e in [Some(bl.from), bl.to].into_iter().flatten() {
            let mut c = Link::new("vav", e, None, bl.at);
            c.vav = Some(VavAt { tag: v.tag.clone(), x: bl.at[0], y: bl.at[1] });
            links.arena.push(c);
            let li = links.arena.len() - 1;
            links.taken.insert(e.key(), li);
            links.order.push(li);
        }
        v.bx = Some(VavBoxAt { x: bl.at[0], y: bl.at[1], stretch: None, at: Some(if Some(best) == inlet { "inlet" } else { "transition" }.into()), ..Default::default() });
    }
}

/// The links the end symbols settle: (links, the ends that link to a device only).
fn forced_ends(stretches: &[Stretch], ends: &[End], symbols: &HashMap<(usize, char), EndSymbol>, devices: &[Device]) -> (Vec<Link>, HashSet<(usize, char)>) {
    let mut links = vec![];
    let mut device_only = HashSet::new();
    let mut turns: Vec<(End, &EndSymbol)> = vec![];
    for e in ends {
        let Some(sym) = symbols.get(&e.key()) else { continue };
        if sym.kind == "break" {
            links.push(Link::new("continues", *e, None, e.p));
        } else if sym.kind == "turn" {
            turns.push((*e, sym));
        }
    }
    let mut done = HashSet::new();
    for i in 0..turns.len() {
        if done.contains(&i) {
            continue;
        }
        let (ae, asym) = turns[i];
        let j = (i + 1..turns.len()).find(|&k| !done.contains(&k) && turns[k].0.s != ae.s && (turns[k].1.center[0] - asym.center[0]).jhypot(turns[k].1.center[1] - asym.center[1]) < 2.0);
        let Some(j) = j else { continue };
        let (be, _) = turns[j];
        done.insert(i);
        done.insert(j);
        let dot = ae.out[0] * be.out[0] + ae.out[1] * be.out[1];
        let (s, t) = (&stretches[ae.s], &stretches[be.s]);
        let in_line = dot < -(20.0 * DEG).cos();
        let kind = if in_line { if (s.d_pt - t.d_pt).abs() > 0.6 { "transition" } else { "joint" } } else { "elbow" };
        let mut l = Link::new(kind, ae, Some(be), asym.center);
        l.rise = Some(if asym.up { "up" } else { "down" }.into());
        l.angle = Some(if in_line { 0.0 } else { (-dot).clamp(-1.0, 1.0).acos() / DEG });
        links.push(l);
    }
    for i in 0..turns.len() {
        if done.contains(&i) {
            continue;
        }
        let (e, sym) = turns[i];
        let [x, y] = sym.center;
        let used: HashSet<(usize, char)> = links.iter().flat_map(|l: &Link| [Some(l.from), l.to]).flatten().map(|e| e.key()).collect();
        let mut fs: Vec<&End> = ends
            .iter()
            .filter(|f| f.s != e.s && !used.contains(&f.key()) && (f.out[0] * e.out[0] + f.out[1] * e.out[1]).abs() < 0.5 && (f.p[0] - x).jhypot(f.p[1] - y) <= 0.75 * e.d.max(f.d) + 1.0 && (x - f.p[0]) * f.out[0] + (y - f.p[1]) * f.out[1] > -1.0)
            .collect();
        fs.sort_by(|a, b| (a.p[0] - x).jhypot(a.p[1] - y).total_cmp(&(b.p[0] - x).jhypot(b.p[1] - y)));
        if let Some(f) = fs.first() {
            let mut l = Link::new("elbow", e, Some(**f), [x, y]);
            l.rise = Some(if sym.up { "up" } else { "down" }.into());
            l.angle = Some(90.0);
            links.push(l);
            done.insert(i);
            continue;
        }
        let mut best: Option<(usize, f64, f64)> = None;
        for (k, t) in stretches.iter().enumerate() {
            if k == e.s || t.vav.is_some() {
                continue;
            }
            if (t.dir[0] * e.out[0] + t.dir[1] * e.out[1]).abs() > 0.97 && (t.nrm[0] * x + t.nrm[1] * y - t.rho).abs() < 1.0 {
                continue;
            }
            let (u, r) = (t.dir[0] * x + t.dir[1] * y, t.nrm[0] * x + t.nrm[1] * y);
            if (r - t.rho).abs() > t.d_pt / 2.0 + 1.0 {
                continue;
            }
            let beyond = if u < t.u0 { t.u0 - u } else if u > t.u1 { u - t.u1 } else { 0.0 };
            if beyond > 1.0 {
                let runs_on = stretches.iter().enumerate().any(|(k2, t2)| {
                    let c = t2.dir[0] * t.dir[0] + t2.dir[1] * t.dir[1];
                    k2 != k && k2 != e.s && c.abs() > 0.999 && (t2.rho * c - t.rho).abs() < 1.5 && (t2.d_pt - t.d_pt).abs() < 0.35 * t.d_pt && ((u > t.u1 && t2.u0 * sgn(c) >= u - 1.0) || (u < t.u0 && t2.u1 * sgn(c) <= u + 1.0)) && (u - if u > t.u1 { t.u1 } else { t.u0 }).abs() < 3.0 * t.d_pt
                });
                if !runs_on {
                    continue;
                }
            }
            if t.d_pt < 0.9 * e.d {
                continue;
            }
            let cost = beyond + (r - t.rho).abs();
            if best.is_none_or(|b| cost < b.2) {
                best = Some((k, u, cost));
            }
        }
        if let Some((k, u, _)) = best {
            let t = &stretches[k];
            let mut l = Link::new("tap", e, None, [t.dir[0] * u + t.nrm[0] * t.rho, t.dir[1] * u + t.nrm[1] * t.rho]);
            l.stretch = Some(k);
            l.over = Some(if sym.up { "below" } else { "above" }.into());
            links.push(l);
            done.insert(i);
            continue;
        }
        if devices.iter().any(|d| x >= d.x0 - 1.0 && x <= d.x1 + 1.0 && y >= d.y0 - 1.0 && y <= d.y1 + 1.0 && d.letter.is_some()) {
            device_only.insert(e.key());
            continue;
        }
        let mut l = Link::new("riser", e, None, sym.center);
        l.up = Some(sym.up);
        l.size = sym.size;
        links.push(l);
    }
    (links, device_only)
}

/// Sizes and systems carried along: a stretch with no label of its own takes the size of the labelled stretch it joins
/// (in line or round an elbow, same drawn width) and the system of anything it joins.
pub fn carry_sizes(stretches: &mut [Stretch], links: &[&Link]) {
    let n = stretches.len();
    let mut adj: Vec<Vec<usize>> = vec![vec![]; n];
    for l in links {
        let Some(to) = l.to else { continue };
        if l.kind == "joint" || l.kind == "elbow" || l.kind == "transition" {
            adj[l.from.s].push(to.s);
            adj[to.s].push(l.from.s);
        }
    }
    let mut q: VecDeque<usize> = VecDeque::new();
    for (i, s) in stretches.iter_mut().enumerate() {
        if s.size.is_some() {
            s.size_from = Some("label".into());
            q.push_back(i);
        }
    }
    while let Some(i) = q.pop_front() {
        for &j in &adj[i].clone() {
            let (si, tj) = (&stretches[i], &stretches[j]);
            let off = match (tj.w_in, si.w_in) {
                (Some(a), Some(b)) => (a - b).abs() > 1.25,
                _ => (tj.d_pt - si.d_pt).abs() > 0.8f64.max(0.08 * tj.d_pt),
            };
            if tj.size.is_some() || off {
                continue;
            }
            let z = si.size.clone();
            stretches[j].size = z;
            stretches[j].size_from = Some("carried".into());
            q.push_back(j);
        }
    }
    let mut q3: VecDeque<usize> = (0..n).filter(|&i| stretches[i].size.is_some()).collect();
    while let Some(i) = q3.pop_front() {
        let src: Size = stretches[i].size.clone().or(stretches[i].size_w.clone()).unwrap();
        for l in links {
            let Some(to) = l.to else { continue };
            if l.kind != "transition" && l.kind != "joint" {
                continue;
            }
            let j = if l.from.s == i { to.s } else if to.s == i { l.from.s } else { continue };
            let t = &stretches[j];
            let Some(w_in) = t.w_in else { continue };
            if t.size.is_some() || t.size_w.is_some() || t.vav.is_some() {
                continue;
            }
            let w = if w_in > 12.0 { 2.0 * crate::js_round(w_in / 2.0) } else { 4f64.max(crate::js_round(w_in)) };
            stretches[j].size_w = Some(if src.shape == "round" { Size { shape: "round".into(), w, d: w } } else { Size { shape: src.shape.clone(), w, d: src.d } });
            q3.push_back(j);
        }
    }
    let mut s_adj: Vec<Vec<usize>> = vec![vec![]; n];
    for l in links {
        let b = match (l.to, l.kind.as_str()) {
            (Some(t), _) => Some(t.s),
            (None, "tap") => l.stretch,
            _ => None,
        };
        let Some(b) = b else { continue };
        s_adj[l.from.s].push(b);
        s_adj[b].push(l.from.s);
    }
    let mut q2: VecDeque<usize> = (0..n).filter(|&i| stretches[i].sys.is_some()).collect();
    while let Some(i) = q2.pop_front() {
        for &j in &s_adj[i].clone() {
            if stretches[j].sys.is_none() {
                stretches[j].sys = stretches[i].sys.clone();
                q2.push_back(j);
            }
        }
    }
}

/// An offset: two ends in line, facing, side by side, with angled duct lines between them.
#[derive(Clone, Debug, PartialEq)]
pub struct Offset {
    pub a: (usize, char),
    pub b: (usize, char),
    pub inner: Vec<usize>,
}

/// The offsets: two ends of about one width in line, facing, side by side by more than a joint allows and up to three
/// widths apart, with angled duct lines between them.
pub fn offsets_of(stretches: &[Stretch], duct: Option<&Linework>) -> Vec<Offset> {
    let ends: Vec<End> = stretches.iter().enumerate().flat_map(|(i, st)| ends_of(st, i)).collect();
    let mut out = vec![];
    let mut used: HashSet<(usize, char)> = HashSet::new();
    let in_quad = |q: Pt, p: &[Pt; 4], pad: f64| {
        for i in 0..4 {
            let (a, b, c) = (p[i], p[(i + 1) % 4], p[(i + 2) % 4]);
            let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
            let l = ex.jhypot(ey);
            let l = if l == 0.0 { 1.0 } else { l };
            let side = |pp: Pt| (ex * (pp[1] - a[1]) - ey * (pp[0] - a[0])) / l;
            if side(q) * sgn(side(c)) < -pad {
                return false;
            }
        }
        true
    };
    for e in &ends {
        for f in &ends {
            if f.s == e.s || used.contains(&e.key()) || used.contains(&f.key()) {
                continue;
            }
            if e.out[0] * f.out[0] + e.out[1] * f.out[1] > -(4.0 * DEG).cos() {
                continue;
            }
            let (s, t) = (&stretches[e.s], &stretches[f.s]);
            if label_clash(s, t) {
                continue;
            }
            let big = e.d.max(f.d);
            if (e.d - f.d).abs() > 1.5f64.max(0.15 * big) {
                continue;
            }
            let g = [f.p[0] - e.p[0], f.p[1] - e.p[1]];
            let ahead = g[0] * e.out[0] + g[1] * e.out[1];
            let side = g[0] * -e.out[1] + g[1] * e.out[0];
            if ahead < 0.2 * big || ahead > 3.0 * big + 6.0 {
                continue;
            }
            if side.abs() <= 2f64.max(0.12 * big) || side.abs() > 3.0 * big + 2.0 {
                continue;
            }
            let wide = side.abs() > 1.5 * big + 2.0;
            let n = [-e.out[1], e.out[0]];
            let p = [
                [e.p[0] + n[0] * e.d / 2.0, e.p[1] + n[1] * e.d / 2.0],
                [f.p[0] + n[0] * f.d / 2.0, f.p[1] + n[1] * f.d / 2.0],
                [f.p[0] - n[0] * f.d / 2.0, f.p[1] - n[1] * f.d / 2.0],
                [e.p[0] - n[0] * e.d / 2.0, e.p[1] - n[1] * e.d / 2.0],
            ];
            let mut angled = 0;
            if let Some(dl) = duct {
                let xs = p.map(|q| q[0]);
                let ys = p.map(|q| q[1]);
                let mn = |v: [f64; 4]| v.iter().cloned().fold(f64::INFINITY, f64::min);
                let mx = |v: [f64; 4]| v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                for i in dl.index.query(mn(xs) - 1.0, mn(ys) - 1.0, mx(xs) + 1.0, mx(ys) + 1.0) {
                    let sg = &dl.segs[i];
                    let l = (sg.x2 - sg.x1).jhypot(sg.y2 - sg.y1);
                    if l < 2.0 {
                        continue;
                    }
                    let c = (((sg.x2 - sg.x1) * e.out[0] + (sg.y2 - sg.y1) * e.out[1]) / l).abs();
                    if !(0.26..=0.97).contains(&c) {
                        continue;
                    }
                    if in_quad([sg.x1, sg.y1], &p, 1.5) && in_quad([sg.x2, sg.y2], &p, 1.5) {
                        angled += 1;
                    }
                }
            }
            if angled < if wide { 6 } else { 2 } {
                continue;
            }
            let inner: Vec<usize> = stretches.iter().enumerate().filter(|(k, st)| *k != e.s && *k != f.s && in_quad(st.a, &p, 2.0) && in_quad(st.b, &p, 2.0)).map(|(k, _)| k).collect();
            used.insert(e.key());
            used.insert(f.key());
            out.push(Offset { a: e.key(), b: f.key(), inner });
        }
    }
    out
}

/// A fitting on a run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fitting {
    pub kind: String,
    pub at: Pt,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<Option<Size>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<Option<Size>>,
}

/// A run: stretches chained main to branch to runout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub stretches: Vec<usize>,
    pub parts: Vec<Vec<usize>>,
    pub pts: Vec<Pt>,
    pub sizes: Vec<Option<Size>>,
    pub start: Option<Link>,
    pub end: Option<Link>,
    pub fittings: Vec<Fitting>,
    pub trimmed: Vec<usize>,
}

const CHAIN: [&str; 4] = ["joint", "transition", "elbow", "offset"];

/// Stretches chained into runs: in-line joints, transitions and elbows continue a run; a tap, a device, a VAV box, a
/// cap or an open end finishes it. Each run starts at its source end (a tap into its main, a VAV outlet).
pub fn chain_runs(stretches: &[Stretch], links: &Links) -> Vec<Run> {
    let arena = &links.arena;
    let end_link = |s: usize, w: char| links.taken.get(&(s, w)).copied();
    let cont = |s: usize, w: char| -> Option<(usize, End)> {
        let li = end_link(s, w)?;
        let l = &arena[li];
        let to = l.to?;
        if !CHAIN.contains(&l.kind.as_str()) {
            return None;
        }
        let other = if l.from.s == s && l.from.w == w { to } else { l.from };
        Some((li, other))
    };
    #[derive(Clone)]
    struct Item {
        s: usize,
        in_w: char,
        out_w: char,
        next: Option<usize>,
        end_link: Option<usize>,
    }
    let mut seen: HashSet<usize> = HashSet::new();
    let walk = |s0: usize, w0: char, seen: &mut HashSet<usize>| -> Vec<Item> {
        let mut items: Vec<Item> = vec![];
        let (mut s, mut w) = (s0, w0);
        let mut guard = 0;
        while !seen.contains(&s) && guard < 10000 {
            guard += 1;
            seen.insert(s);
            let out = if w == 'a' { 'b' } else { 'a' };
            items.push(Item { s, in_w: w, out_w: out, next: None, end_link: None });
            match cont(s, out) {
                Some((li, other)) if !seen.contains(&other.s) => {
                    items.last_mut().unwrap().next = Some(li);
                    s = other.s;
                    w = other.w;
                }
                _ => {
                    items.last_mut().unwrap().end_link = end_link(s, out);
                    break;
                }
            }
        }
        items
    };
    for (s, st) in stretches.iter().enumerate() {
        if st.vav.is_some() || st.dropped {
            seen.insert(s);
        }
    }
    let mut starts = vec![];
    for (s, st) in stretches.iter().enumerate() {
        if st.vav.is_some() {
            continue;
        }
        for w in ['a', 'b'] {
            if cont(s, w).is_none() {
                starts.push((s, w));
            }
        }
    }
    let mut runs: Vec<(Vec<Item>, Option<usize>)> = vec![];
    for (s, w) in starts {
        if seen.contains(&s) {
            continue;
        }
        let items = walk(s, w, &mut seen);
        if !items.is_empty() {
            runs.push((items, end_link(s, w)));
        }
    }
    for s in 0..stretches.len() {
        if !seen.contains(&s) {
            let items = walk(s, 'a', &mut seen);
            if !items.is_empty() {
                runs.push((items, end_link(s, 'a')));
            }
        }
    }
    let rank = |l: Option<usize>| match l.map(|i| arena[i].kind.as_str()) {
        None => 3,
        Some("tap") | Some("riser") => 0,
        Some("vav") => 1,
        Some("open") => 2,
        _ => 4,
    };
    let mut out = vec![];
    for (items0, start0) in runs {
        let mut items = items0.clone();
        let mut start_i = start0;
        let mut end_i = items.last().unwrap().end_link;
        if rank(end_i) < rank(start_i) {
            let nexts: Vec<usize> = items0.iter().filter_map(|it| it.next).rev().collect();
            items = items0.iter().rev().map(|it| Item { s: it.s, in_w: it.out_w, out_w: it.in_w, next: None, end_link: None }).collect();
            for (k, it) in items.iter_mut().enumerate() {
                it.next = nexts.get(k).copied();
            }
            std::mem::swap(&mut start_i, &mut end_i);
        }
        let start_link: Option<&Link> = start_i.map(|i| &arena[i]);
        let end_l: Option<&Link> = end_i.map(|i| &arena[i]);
        let mut pts: Vec<Pt> = vec![];
        let mut sizes: Vec<Option<Size>> = vec![];
        let mut parts: Vec<Vec<usize>> = vec![];
        let mut fittings: Vec<Fitting> = vec![];
        let st0 = &stretches[items[0].s];
        let sk = |l: Option<&Link>, ks: &[&str]| l.is_some_and(|l| ks.contains(&l.kind.as_str()));
        let p0 = if sk(start_link, &["tap", "device", "riser"]) { start_link.unwrap().at } else { st0.end(items[0].in_w) };
        pts.push(p0);
        if let Some(sl) = start_link {
            for v in sl.via.clone().unwrap_or_default().iter().rev() {
                pts.push(*v);
                sizes.push(st0.size.clone());
                parts.push(vec![items[0].s]);
            }
        }
        if sk(start_link, &["device", "riser", "tap"]) && start_link.unwrap().elbow {
            pts.push(st0.end(items[0].in_w));
            sizes.push(st0.size.clone());
            parts.push(vec![items[0].s]);
        }
        for k in 1..items.len() {
            let st = &stretches[items[k].s];
            let prev = &items[k - 1];
            let l = &arena[prev.next.unwrap()];
            let ps = stretches[prev.s].size.clone();
            parts.push(vec![prev.s]);
            if l.kind == "elbow" {
                pts.push(l.at);
                sizes.push(ps);
                fittings.push(Fitting { kind: "elbow".into(), at: l.at, angle: Some(crate::js_round(l.angle.unwrap_or(0.0))), from: None, to: None });
            } else if l.kind == "offset" {
                let lp = l.pts.unwrap();
                let (p, q) = if l.from.s == prev.s { (lp[0], lp[1]) } else { (lp[1], lp[0]) };
                pts.push(p);
                pts.push(q);
                sizes.push(ps.clone());
                sizes.push(ps);
                parts.push(vec![prev.s]);
                fittings.push(Fitting { kind: "offset".into(), at: l.at, angle: None, from: None, to: None });
            } else {
                pts.push(l.at);
                sizes.push(ps.clone());
                if l.kind == "transition" {
                    fittings.push(Fitting { kind: "transition".into(), at: l.at, angle: None, from: Some(ps), to: Some(st.size.clone()) });
                }
            }
        }
        let last = items.last().unwrap();
        let stl = &stretches[last.s];
        let p_end = match end_l {
            Some(l) if l.kind == "device" || l.kind == "riser" || (l.kind == "tap" && (l.over.is_some() || l.elbow)) => l.at,
            _ => stl.end(last.out_w),
        };
        if sk(end_l, &["device", "riser", "tap"]) && end_l.unwrap().elbow {
            pts.push(stl.end(last.out_w));
            sizes.push(stl.size.clone());
            parts.push(vec![last.s]);
        }
        if let Some(el) = end_l {
            for v in el.via.clone().unwrap_or_default() {
                pts.push(v);
                sizes.push(stl.size.clone());
                parts.push(vec![last.s]);
            }
        }
        pts.push(p_end);
        sizes.push(stl.size.clone());
        parts.push(vec![last.s]);
        // straight joints of one size leave a point on the line: drop it
        let mut i = pts.len() as isize - 2;
        while i > 0 {
            let iu = i as usize;
            let (a, b, c) = (pts[iu - 1], pts[iu], pts[iu + 1]);
            let cross_v = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
            let len_v = (b[0] - a[0]).jhypot(b[1] - a[1]) * (c[0] - b[0]).jhypot(c[1] - b[1]);
            let same = match (&sizes[iu - 1], &sizes[iu]) {
                (None, None) => true,
                (Some(x), Some(y)) => x.shape == y.shape && x.w == y.w && x.d == y.d,
                _ => false,
            };
            if len_v > 0.0 && cross_v.abs() / len_v < 0.01 && same {
                pts.remove(iu);
                sizes.remove(iu);
                let moved = parts.remove(iu);
                parts[iu - 1].extend(moved);
            }
            i -= 1;
        }
        let scrap_at = |end: bool, pts: &[Pt], sizes: &[Option<Size>], parts: &[Vec<usize>]| -> bool {
            let k = if end { sizes.len() as isize - 1 } else { 0 };
            let nb = if end { k - 1 } else { 1 };
            let l = if end { end_l } else { start_link };
            if sizes.len() < 2 || l.is_some_and(|l| l.kind != "open" && l.kind != "cap") || sizes[k as usize].is_some() || sizes[nb as usize].is_none() {
                return false;
            }
            let joint = if end { pts[pts.len() - 2] } else { pts[1] };
            if fittings.iter().any(|f| f.kind == "transition" && (f.at[0] - joint[0]).jhypot(f.at[1] - joint[1]) < 1.0) {
                return false;
            }
            let (k, nb) = (k as usize, nb as usize);
            let len: f64 = parts[k].iter().map(|&i| (stretches[i].b[0] - stretches[i].a[0]).jhypot(stretches[i].b[1] - stretches[i].a[1])).sum();
            let s0 = &stretches[parts[k][0]];
            len <= 2.0 * (s0.d_pt / 1e-6f64.max(s0.w_in.unwrap_or(f64::NAN) / 12.0)) && s0.d_pt <= 0.6 * stretches[parts[nb][0]].d_pt
        };
        let mut trimmed = vec![];
        if scrap_at(true, &pts, &sizes, &parts) {
            pts.pop();
            sizes.pop();
            trimmed.extend(parts.pop().unwrap());
        }
        if scrap_at(false, &pts, &sizes, &parts) {
            pts.remove(0);
            sizes.remove(0);
            trimmed.extend(parts.remove(0));
        }
        out.push(Run {
            stretches: items.iter().map(|it| it.s).filter(|s| !trimmed.contains(s)).collect(),
            parts,
            pts,
            sizes,
            start: start_link.cloned(),
            end: end_l.cloned(),
            fittings,
            trimmed,
        });
    }
    out
}
