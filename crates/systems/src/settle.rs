//! One plan view's reading settled (exports.js settlePlan with bindNearDevices): runouts that stop short of their air
//! device bound to it, a runout's neck and a VAV box's inlet from the schedules, pieces inside fittings sized by their
//! neighbours, units' outlines and the ducts that run to them, runs turned to start at their source, each run's system
//! (assign_systems), ids by system, longest first.

use almosttakeoff_model::JsHypot;
use crate::{assign_systems, sys_of_tag, DevSys, SysRun, SysWhy};
use almosttakeoff_ducts::graph::{End, Link, Run};
use almosttakeoff_ducts::{Stretch, UnitShape};
use almosttakeoff_model::{AirType, Pt, Size};
use almosttakeoff_planread::PlanView;
use std::collections::{BTreeMap, HashMap, HashSet};

fn drawn_size(w_in: f64) -> Size {
    let w = if w_in > 12.0 { 2.0 * (w_in / 2.0 + 0.5).floor() } else { 4f64.max((w_in + 0.5).floor()) };
    Size { shape: "rect".into(), w, d: w }
}

fn part_of(r: &Run, k: usize) -> Vec<usize> {
    r.parts.get(k).cloned().unwrap_or_else(|| vec![r.stretches[k.min(r.stretches.len().saturating_sub(1))]])
}
fn piece_w(st: &[Stretch], r: &Run, k: usize, at_end: bool) -> f64 {
    let p = part_of(r, k);
    let i = if at_end { p[p.len() - 1] } else { p[0] };
    st.get(i).and_then(|s| s.w_in).unwrap_or(-9.0)
}
fn piece_all(st: &[Stretch], r: &Run, k: usize, w: f64, tol: f64) -> bool {
    part_of(r, k).iter().all(|&i| (st.get(i).and_then(|s| s.w_in).unwrap_or(-99.0) - w).abs() <= tol)
}
fn piece_ft(st: &[Stretch], r: &Run, k: usize, ppf: f64) -> f64 {
    part_of(r, k).iter().map(|&i| st.get(i).map(|s| (s.b[0] - s.a[0]).jhypot(s.b[1] - s.a[1])).unwrap_or(f64::INFINITY)).sum::<f64>() / ppf
}

/// The least distance between segments ab and cd (0 when they cross).
pub fn seg_gap(a: Pt, b: Pt, c: Pt, d: Pt) -> f64 {
    let cr = |o: Pt, p: Pt, q: Pt| (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0]);
    let sg = |v: f64| if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 };
    if sg(cr(a, b, c)) * sg(cr(a, b, d)) < 0.0 && sg(cr(c, d, a)) * sg(cr(c, d, b)) < 0.0 {
        return 0.0;
    }
    let pt = |p: Pt, u: Pt, v: Pt| {
        let (vx, vy) = (v[0] - u[0], v[1] - u[1]);
        let l2 = vx * vx + vy * vy;
        let t = if l2 != 0.0 { (((p[0] - u[0]) * vx + (p[1] - u[1]) * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
        (p[0] - u[0] - t * vx).jhypot(p[1] - u[1] - t * vy)
    };
    pt(a, c, d).min(pt(b, c, d)).min(pt(c, a, b)).min(pt(d, a, b))
}

fn neck_of(t: Option<&AirType>) -> Option<Size> {
    let t = t?;
    t.neck.clone().or_else(|| t.neck_in.filter(|n| *n > 0.0).map(|n| Size { shape: "round".into(), w: n, d: n }))
}

/// A device's neck as a runout drawn w_in wide meets it, the drawn side first; else None.
pub fn neck_size(t: Option<&AirType>, w_in: f64) -> Option<Size> {
    let n = neck_of(t)?;
    if !(w_in > 0.0) {
        return None;
    }
    if n.shape == "round" {
        return ((n.w - w_in).abs() <= 1.0).then(|| Size { shape: "round".into(), w: n.w, d: n.w });
    }
    if (n.w - w_in).abs() <= 1.0 {
        return Some(Size { shape: "rect".into(), w: n.w, d: n.d });
    }
    if (n.d - w_in).abs() <= 1.0 {
        return Some(Size { shape: "rect".into(), w: n.d, d: n.w });
    }
    None
}

fn on_unit_box(p: Pt, u: &UnitShape, tol: f64) -> bool {
    let (a, r) = (u.dir[0] * p[0] + u.dir[1] * p[1], u.nrm[0] * p[0] + u.nrm[1] * p[1]);
    a >= u.u0 - tol && a <= u.u1 + tol && (r - u.rho).abs() <= u.d_pt / 2.0 + tol
}

pub fn faces_unit(p: Pt, q: Pt, u: &UnitShape, reach: f64) -> bool {
    let l = (p[0] - q[0]).jhypot(p[1] - q[1]);
    if l < 1e-6 {
        return false;
    }
    let o = [(p[0] - q[0]) / l, (p[1] - q[1]) / l];
    let c = (o[0] * u.dir[0] + o[1] * u.dir[1]).abs();
    if c > (10f64).to_radians().sin() && c < (10f64).to_radians().cos() {
        return false;
    }
    let mut t = 1.0;
    while t <= reach {
        if on_unit_box([p[0] + o[0] * t, p[1] + o[1] * t], u, 0.0) {
            return true;
        }
        t += 1.0;
    }
    false
}

pub fn turns_into(p: Pt, q: Pt, w: f64, u: &UnitShape, reach: f64) -> bool {
    let l = (p[0] - q[0]).jhypot(p[1] - q[1]);
    if l < 1e-6 {
        return false;
    }
    let o = [(p[0] - q[0]) / l, (p[1] - q[1]) / l];
    let cs: Vec<Pt> = [(u.u0, u.rho - u.d_pt / 2.0), (u.u0, u.rho + u.d_pt / 2.0), (u.u1, u.rho + u.d_pt / 2.0), (u.u1, u.rho - u.d_pt / 2.0)].iter().map(|&(a, r)| [u.dir[0] * a + u.nrm[0] * r, u.dir[1] * a + u.nrm[1] * r]).collect();
    let (a, r) = (u.dir[0] * p[0] + u.dir[1] * p[1], u.nrm[0] * p[0] + u.nrm[1] * p[1]);
    let ca = u.u1.min(u.u0.max(a));
    let cr = (u.rho + u.d_pt / 2.0).min((u.rho - u.d_pt / 2.0).max(r));
    let n = [u.dir[0] * ca + u.nrm[0] * cr, u.dir[1] * ca + u.nrm[1] * cr];
    let t = (n[0] - p[0]) * o[0] + (n[1] - p[1]) * o[1];
    let side = (-(n[0] - p[0]) * o[1] + (n[1] - p[1]) * o[0]).abs();
    if t < -w / 2.0 || t > w || side > reach || side < w / 2.0 {
        return false;
    }
    let sides: Vec<i32> = cs.iter().map(|c| { let v = -(c[0] - p[0]) * o[1] + (c[1] - p[1]) * o[0]; if v > 0.0 { 1 } else if v < 0.0 { -1 } else { 0 } }).collect();
    sides.iter().all(|s| *s == sides[0])
}

/// A plan view's run settled.
#[derive(Clone, Debug, Default)]
pub struct SettledRun {
    pub i: usize,
    pub id: String,
    pub sys_l: Option<String>,
    pub sys_c: Option<String>,
    pub len_ft: f64,
    pub pts: Vec<Pt>,
    pub sizes: Vec<Size>,
    pub start_l: Option<Link>,
    pub end_l: Option<Link>,
    pub no_size: bool,
    pub filled: HashSet<usize>,
    pub neck_of: Option<String>,
    pub fragment: bool,
    pub outline_of: Option<String>,
    pub inlet_of: Option<String>,
    pub vav_role: Option<String>,
    pub hot_deck: bool,
    pub flip: bool,
    pub sys: Option<String>,
    pub sys_strong: Option<String>,
    pub sys_main: Option<usize>,
    pub sys_why: SysWhy,
    pub sys_flags: Vec<String>,
    pub parent: Option<usize>,
    pub cross_sys: bool,
    /// The raw run's sizes (None: unsized).
    pub raw_sizes: Vec<Option<Size>>,
}

/// A plan view settled.
#[derive(Clone, Debug, Default)]
pub struct Settled {
    pub runs: Vec<SettledRun>,
    /// Each device's tag (letter + number), its run, its VAV.
    pub devices: Vec<(String, Option<usize>, Option<String>)>,
}

fn link_kind(l: &Option<Link>) -> &str {
    l.as_ref().map(|l| l.kind.as_str()).unwrap_or("")
}

/// A runout that stops short of its air device: its open or capped end becomes that device's.
pub fn bind_near_devices(plan: &PlanView, runs: &mut [SettledRun], raw: &[Run], air_types: &BTreeMap<String, AirType>) {
    let ppf = plan.pt_per_ft.unwrap_or(9.0);
    let st = &plan.stretches;
    let r3 = 3.0 * ppf;
    let mut busy: HashSet<usize> = HashSet::new();
    for r in runs.iter() {
        for l in [&r.start_l, &r.end_l].into_iter().flatten() {
            if l.kind == "device" {
                busy.extend(l.device);
            }
        }
    }
    struct Offer {
        r: usize,
        end: bool,
        di: usize,
        dist: f64,
        at: Pt,
        from: End,
    }
    let mut offers = vec![];
    for (ri, r) in runs.iter().enumerate() {
        let rw = &raw[r.i];
        let n = rw.sizes.len();
        for end in [true, false] {
            let l = if end { &r.end_l } else { &r.start_l };
            let Some(l) = l else { continue };
            if l.kind != "open" && l.kind != "cap" {
                continue;
            }
            let k = if end { n - 1 } else { 0 };
            if rw.sizes[k].is_some() {
                continue;
            }
            let w_in = piece_w(st, rw, k, end);
            if !(w_in > 0.0) {
                continue;
            }
            let np = r.pts.len();
            let (p, q) = if end { (r.pts[np - 1], r.pts.get(np.wrapping_sub(2)).copied()) } else { (r.pts[0], r.pts.get(1).copied()) };
            let Some(q) = q else { continue };
            let ll = (p[0] - q[0]).jhypot(p[1] - q[1]);
            let ll = if ll == 0.0 { 1.0 } else { ll };
            let dir = [(p[0] - q[0]) / ll, (p[1] - q[1]) / ll];
            let mut near: Vec<(usize, f64)> = vec![];
            let own: HashSet<usize> = rw.stretches.iter().copied().collect();
            for (di, d) in plan.devices.iter().enumerate() {
                let Some(letter) = &d.letter else { continue };
                if neck_size(air_types.get(letter), w_in).is_none() || busy.contains(&di) {
                    continue;
                }
                let c = [d.x0.max(p[0].min(d.x1)), d.y0.max(p[1].min(d.y1))];
                let dist = (c[0] - p[0]).jhypot(c[1] - p[1]);
                if dist > r3 {
                    continue;
                }
                let to_c = [d.cx - p[0], d.cy - p[1]];
                let lc = to_c[0].jhypot(to_c[1]);
                let lc = if lc == 0.0 { 1.0 } else { lc };
                if dist > 0.0 && (to_c[0] * dir[0] + to_c[1] * dir[1]) / lc < (50f64).to_radians().cos() {
                    continue;
                }
                if st.iter().enumerate().any(|(oi, o)| !own.contains(&oi) && seg_gap(p, c, o.a, o.b) < o.d_pt / 2.0) {
                    continue;
                }
                near.push((di, dist));
            }
            near.sort_by(|a, b| a.1.total_cmp(&b.1));
            if near.is_empty() {
                continue;
            }
            if near.len() > 1 && near[1].1 - near[0].1 < 0.5 * ppf {
                continue;
            }
            offers.push(Offer { r: ri, end, di: near[0].0, dist: near[0].1, at: p, from: l.from });
        }
    }
    offers.sort_by(|a, b| a.dist.total_cmp(&b.dist));
    for o in offers {
        if busy.contains(&o.di) {
            continue;
        }
        busy.insert(o.di);
        let mut link = Link::new("device", o.from, None, o.at);
        link.device = Some(o.di);
        if o.end {
            runs[o.r].end_l = Some(link);
        } else {
            runs[o.r].start_l = Some(link);
        }
    }
}

/// Settles a plan view: air types by letter, the VAV box schedule's rows (tag -> values).
pub fn settle_plan(plan: &PlanView, air_types: &BTreeMap<String, AirType>, vav_rows: &HashMap<String, BTreeMap<String, serde_json::Value>>) -> Settled {
    let ppf = plan.pt_per_ft.unwrap_or(9.0);
    let st = &plan.stretches;
    let raw = &plan.runs;
    let mut runs: Vec<SettledRun> = raw
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let vote = |own: bool| {
                let mut v: Vec<(String, usize)> = vec![];
                for &s in &r.stretches {
                    let Some(x) = st.get(s) else { continue };
                    let Some(sys) = &x.sys else { continue };
                    if (x.sys_from.as_deref() == Some("label")) != own {
                        continue;
                    }
                    match v.iter_mut().find(|e| e.0 == *sys) {
                        Some(e) => e.1 += 1,
                        None => v.push((sys.clone(), 1)),
                    }
                }
                v.sort_by(|a, b| b.1.cmp(&a.1));
                v.first().map(|e| e.0.clone())
            };
            let len_pt: f64 = r.pts.windows(2).map(|w| (w[1][0] - w[0][0]).jhypot(w[1][1] - w[0][1])).sum();
            let sizes: Vec<Size> = r
                .sizes
                .iter()
                .enumerate()
                .map(|(k, sz)| {
                    let s0 = part_of(r, k).first().and_then(|&i| st.get(i));
                    sz.clone().or_else(|| s0.and_then(|s| s.size_w.clone())).unwrap_or_else(|| drawn_size(s0.and_then(|s| s.w_in).filter(|w| *w != 0.0).unwrap_or(8.0)))
                })
                .collect();
            SettledRun { i, sys_l: vote(true), sys_c: vote(false), len_ft: len_pt / ppf, pts: r.pts.clone(), sizes, start_l: r.start.clone(), end_l: r.end.clone(), no_size: r.sizes.iter().any(|x| x.is_none()), raw_sizes: r.sizes.clone(), ..Default::default() }
        })
        .collect();
    let dev_of = |l: &Option<Link>| l.as_ref().filter(|l| l.kind == "device").and_then(|l| l.device);
    bind_near_devices(plan, &mut runs, raw, air_types);
    // a runout with no size label ending on an air device takes the device's neck
    for r in runs.iter_mut() {
        if !r.no_size {
            continue;
        }
        let rw = &raw[r.i];
        let n = rw.sizes.len();
        let mut filled: HashSet<usize> = HashSet::new();
        for (l, from, step) in [(r.end_l.clone(), n as isize - 1, -1isize), (r.start_l.clone(), 0, 1)] {
            let Some(d) = dev_of(&l).map(|i| &plan.devices[i]) else { continue };
            let t = d.letter.as_ref().and_then(|x| air_types.get(x));
            if neck_of(t).is_none() {
                continue;
            }
            let mut k = from;
            while k >= 0 && (k as usize) < n && rw.sizes[k as usize].is_none() && !filled.contains(&(k as usize)) {
                let ku = k as usize;
                let Some(z) = neck_size(t, piece_w(st, rw, ku, false)) else { break };
                if !piece_all(st, rw, ku, z.w, 1.0) {
                    break;
                }
                r.sizes[ku] = z;
                filled.insert(ku);
                r.neck_of = d.letter.clone();
                k += step;
            }
        }
        if !filled.is_empty() {
            r.no_size = rw.sizes.iter().enumerate().any(|(k, x)| x.is_none() && !filled.contains(&k));
            r.filled = filled;
        }
    }
    // a piece of double line joined to nothing and under 2 feet: no duct to take off; a unit's outline
    for r in runs.iter_mut() {
        let rw = &raw[r.i];
        let loose = |l: &Option<Link>| l.as_ref().is_none_or(|l| l.kind == "open" || l.kind == "cap" || l.kind == "riser");
        let riser = link_kind(&r.start_l) == "riser" || link_kind(&r.end_l) == "riser";
        let sized = rw.sizes.iter().any(|x| x.is_some());
        r.fragment = loose(&r.start_l) && loose(&r.end_l) && r.len_ft < if riser { 3.0 } else { 2.0 } && !sized;
        if loose(&r.start_l) && loose(&r.end_l) && r.len_ft < 8.0 && !sized {
            let gap = |x: f64, y: f64| rw.pts.windows(2).map(|w| seg_gap([x, y], [x, y], w[0], w[1])).fold(f64::INFINITY, f64::min);
            let mut ts: Vec<(usize, f64)> = plan.equipment.iter().enumerate().map(|(k, e)| (k, gap(e.x, e.y) - e.size)).collect();
            ts.sort_by(|a, b| a.1.total_cmp(&b.1));
            let w_in = rw.stretches.first().and_then(|&i| st.get(i)).and_then(|s| s.w_in).unwrap_or(0.0);
            let near = ts.iter().find(|x| x.1 < 1.5 * ppf).copied().or_else(|| ts.first().copied().filter(|t0| t0.1 < 3.0 * ppf && r.len_ft >= 1.5 && r.len_ft <= 5.0 && w_in >= 16.0));
            if let Some((k, _)) = near {
                r.fragment = true;
                r.outline_of = Some(plan.equipment[k].tag.clone());
            }
        }
    }
    // a duct's capped or open end on a unit's outline: the duct runs to that unit
    let outlines: Vec<(usize, String)> = runs.iter().filter_map(|r| r.outline_of.clone().map(|t| (r.i, t))).collect();
    let unit_link = |tag: &str, from: Option<End>, at: Pt| {
        let mut l = Link::new("unit", from.unwrap_or(End { s: usize::MAX, w: 'a', p: at, out: [0.0, 0.0], d: 0.0 }), None, at);
        l.tag = Some(tag.to_string());
        l
    };
    for ri in 0..runs.len() {
        if runs[ri].outline_of.is_some() {
            continue;
        }
        for side in 0..2 {
            let l = if side == 0 { runs[ri].start_l.clone() } else { runs[ri].end_l.clone() };
            let rw = &raw[runs[ri].i];
            let into = l.as_ref().filter(|l| l.kind == "tap").and_then(|l| outlines.iter().find(|(qi, _)| raw[*qi].stretches.contains(&l.stretch.unwrap_or(usize::MAX))));
            let set = |runs: &mut Vec<SettledRun>, nl: Link| if side == 0 { runs[ri].start_l = Some(nl) } else { runs[ri].end_l = Some(nl) };
            if let Some((_, tag)) = into {
                let l = l.as_ref().unwrap();
                set(&mut runs, unit_link(tag, Some(l.from), l.at));
                continue;
            }
            if l.as_ref().is_some_and(|l| l.kind != "open" && l.kind != "cap") {
                continue;
            }
            let p = if side == 0 { rw.pts[0] } else { rw.pts[rw.pts.len() - 1] };
            let o = outlines.iter().find(|(qi, _)| raw[*qi].pts.windows(2).any(|w| seg_gap(p, p, w[0], w[1]) < 0.6 * ppf));
            if let Some((_, tag)) = o {
                set(&mut runs, unit_link(tag, l.as_ref().map(|l| l.from), p));
                continue;
            }
            if let Some(sh) = plan.unit_shapes.iter().find(|u| on_unit_box(p, u, 0.75 * ppf)) {
                set(&mut runs, unit_link(&sh.tag, l.as_ref().map(|l| l.from), p));
                continue;
            }
            let n = rw.pts.len();
            let q = if side == 0 { rw.pts.get(1) } else { rw.pts.get(n.wrapping_sub(2)) };
            if let Some(q) = q {
                if let Some(ahead) = plan.unit_shapes.iter().find(|u| faces_unit(p, *q, u, 2.0 * ppf)) {
                    set(&mut runs, unit_link(&ahead.tag, l.as_ref().map(|l| l.from), p));
                }
            }
        }
    }
    // (round 9) a duct stopping just past a unit's corner, the unit beside its way: it elbows into the unit
    for ri in 0..runs.len() {
        if runs[ri].outline_of.is_some() {
            continue;
        }
        for side in 0..2 {
            let l = if side == 0 { runs[ri].start_l.clone() } else { runs[ri].end_l.clone() };
            if l.as_ref().is_some_and(|l| l.kind != "open" && l.kind != "cap") {
                continue;
            }
            let rw = &raw[runs[ri].i];
            let n = rw.pts.len();
            if n < 2 {
                continue;
            }
            let (p, q) = if side == 0 { (rw.pts[0], rw.pts[1]) } else { (rw.pts[n - 1], rw.pts[n - 2]) };
            let ids = &rw.stretches;
            let w_pt = (if side == 0 { ids.first() } else { ids.last() }).and_then(|&i| st.get(i)).map(|s| s.d_pt).filter(|d| *d != 0.0).unwrap_or(ppf);
            let other = if side == 0 { runs[ri].end_l.clone() } else { runs[ri].start_l.clone() };
            let turn_to = plan.unit_shapes.iter().find(|u| !(other.as_ref().is_some_and(|o| o.kind == "unit" && o.tag.as_deref() == Some(u.tag.as_str()))) && turns_into(p, q, w_pt, u, 2.0 * ppf));
            if let Some(u) = turn_to {
                let nl = unit_link(&u.tag, l.as_ref().map(|l| l.from), p);
                if side == 0 {
                    runs[ri].start_l = Some(nl);
                } else {
                    runs[ri].end_l = Some(nl);
                }
            }
        }
    }
    // a piece inside a fitting: a short unlabelled piece between two sized pieces takes the nearer one's size
    for r in runs.iter_mut() {
        let rw = &raw[r.i];
        let n = rw.sizes.len();
        let mut filled = r.filled.clone();
        let mut any = false;
        let w_of = |k: usize| piece_w(st, rw, k, false);
        let len_of = |k: usize| piece_ft(st, rw, k, ppf);
        for k in 1..n.saturating_sub(1) {
            let sized = |k: usize, f: &HashSet<usize>| rw.sizes[k].is_some() || f.contains(&k);
            if sized(k, &filled) || !sized(k - 1, &filled) || !sized(k + 1, &filled) || len_of(k) > 2f64.max((1.25 * w_of(k - 1).max(w_of(k + 1))) / 12.0) {
                continue;
            }
            let lo = w_of(k - 1).min(w_of(k + 1)) - 2.0;
            let hi = w_of(k - 1).max(w_of(k + 1)) + 2.0;
            if (w_of(k) < lo || w_of(k) > hi) && len_of(k) > (1.25 * w_of(k)) / 12.0 {
                continue;
            }
            let nb = if (w_of(k - 1) - w_of(k)).abs() <= (w_of(k + 1) - w_of(k)).abs() { k - 1 } else { k + 1 };
            r.sizes[k] = r.sizes[nb].clone();
            filled.insert(k);
            any = true;
        }
        for (l, k, nb) in [(r.start_l.clone(), 0usize, 1usize), (r.end_l.clone(), n.wrapping_sub(1), n.wrapping_sub(2))] {
            let sized = |k: usize, f: &HashSet<usize>| rw.sizes[k].is_some() || f.contains(&k);
            if n < 2 || !l.as_ref().is_some_and(|l| l.kind == "tap" || l.kind == "device") || sized(k, &filled) || !sized(nb, &filled) || len_of(k) > 2.0 {
                continue;
            }
            r.sizes[k] = r.sizes[nb].clone();
            filled.insert(k);
            any = true;
        }
        if any {
            r.no_size = rw.sizes.iter().enumerate().any(|(k, x)| x.is_none() && !filled.contains(&k));
            r.filled = filled;
        }
    }
    // a VAV box's inlet ends at the box, its outlet starts there
    let mut at_vav: Vec<(String, Vec<(usize, bool)>)> = vec![];
    for (ri, r) in runs.iter().enumerate() {
        for (l, is_start) in [(&r.start_l, true), (&r.end_l, false)] {
            let Some(l) = l else { continue };
            if l.kind != "vav" {
                continue;
            }
            let tag = l.vav.as_ref().map(|v| v.tag.clone()).unwrap_or_default();
            match at_vav.iter_mut().find(|e| e.0 == tag) {
                Some(e) => e.1.push((ri, is_start)),
                None => at_vav.push((tag, vec![(ri, is_start)])),
            }
        }
    }
    for (tag, list) in at_vav {
        let row = vav_rows.get(&tag);
        let inlet_in = row.and_then(|r| r.get("inlet_dia_in")).and_then(|v| v.as_f64());
        let hot_in = row.and_then(|r| r.get("hot_inlet_dia_in")).and_then(|v| v.as_f64());
        let end_size = |runs: &[SettledRun], (ri, is_start): (usize, bool)| -> Option<Size> {
            let r = &runs[ri];
            if is_start { r.sizes.first().cloned() } else { r.sizes.last().cloned() }
        };
        let score_for = |runs: &[SettledRun], want: Option<f64>, e: (usize, bool)| {
            let s = end_size(runs, e);
            (if s.as_ref().is_some_and(|s| s.shape == "round") { 1.0 } else { 0.0 }) + if want.is_some_and(|w| s.as_ref().is_some_and(|s| (s.w - w).abs() <= 1.0)) { 3.0 } else { 0.0 } - s.map(|s| s.w * s.d / 1000.0).unwrap_or(0.0)
        };
        let deck_of = |e: (usize, bool)| raw[runs[e.0].i].stretches.iter().find_map(|&i| st.get(i).and_then(|s| s.deck.clone()));
        let end_shape = |runs: &[SettledRun], e: (usize, bool)| end_size(runs, e).map(|s| s.shape);
        let lone = list.len() == 1 && if hot_in.is_some_and(|h| h != 0.0) { end_shape(&runs, list[0]).as_deref() == Some("round") || deck_of(list[0]).is_some() } else { score_for(&runs, inlet_in, list[0]) >= 0.5 };
        let mut inlet = if list.len() > 1 || lone {
            let mut s = list.clone();
            s.sort_by(|a, b| score_for(&runs, inlet_in, *b).total_cmp(&score_for(&runs, inlet_in, *a)));
            Some(s[0])
        } else {
            None
        };
        let mut hot_inlet = None;
        if let (Some(h), Some(inl)) = (hot_in.filter(|h| *h != 0.0), inlet) {
            if list.len() >= 2 {
                let mut others: Vec<(usize, bool)> = list.iter().copied().filter(|e| *e != inl).collect();
                others.sort_by(|a, b| score_for(&runs, Some(h), *b).total_cmp(&score_for(&runs, Some(h), *a)));
                if let Some(&best) = others.first() {
                    let sh = score_for(&runs, Some(h), best);
                    if sh >= 1.0 && (list.len() >= 3 || sh >= 3.0) {
                        hot_inlet = Some(best);
                    }
                }
                if let Some(hi) = hot_inlet {
                    if deck_of(inl).as_deref() == Some("hot") || deck_of(hi).as_deref() == Some("cold") {
                        inlet = Some(hi);
                        hot_inlet = Some(inl);
                    }
                }
            }
        }
        for e in list {
            let want_end = Some(e) == inlet || Some(e) == hot_inlet;
            let want = if Some(e) == hot_inlet { hot_in } else { inlet_in };
            let (ri, is_start) = e;
            if want_end && want.is_some_and(|w| w > 0.0) && runs[ri].no_size {
                let w = want.unwrap();
                let rw = &raw[runs[ri].i];
                let n = rw.sizes.len();
                let mut filled = runs[ri].filled.clone();
                let (from, step) = if !is_start { (n as isize - 1, -1isize) } else { (0, 1) };
                let mut any = false;
                let mut k = from;
                while k >= 0 && (k as usize) < n && rw.sizes[k as usize].is_none() && !filled.contains(&(k as usize)) && piece_all(st, rw, k as usize, w, 1.0) {
                    runs[ri].sizes[k as usize] = Size { shape: "round".into(), w, d: w };
                    filled.insert(k as usize);
                    any = true;
                    k += step;
                }
                if any {
                    runs[ri].inlet_of = Some(tag.clone());
                    runs[ri].no_size = rw.sizes.iter().enumerate().any(|(k, x)| x.is_none() && !filled.contains(&k));
                    runs[ri].filled = filled;
                }
            }
            if !is_start != want_end {
                let r = &mut runs[ri];
                r.pts.reverse();
                r.sizes.reverse();
                r.flip = !r.flip;
                std::mem::swap(&mut r.start_l, &mut r.end_l);
            }
            runs[ri].vav_role = Some(if want_end { "inlet" } else { "outlet" }.into());
            if Some(e) == hot_inlet {
                runs[ri].hot_deck = true;
            }
        }
    }
    // each run's system, for its whole network of taps at once
    let mut run_of_stretch: HashMap<usize, usize> = HashMap::new();
    for (ri, r) in runs.iter().enumerate() {
        for &s in &raw[r.i].stretches {
            run_of_stretch.insert(s, ri);
        }
    }
    let mut srs: Vec<SysRun> = runs.iter().map(|r| SysRun { sys_l: r.sys_l.clone(), sys_c: r.sys_c.clone(), start_l: r.start_l.clone(), end_l: r.end_l.clone(), stretches: raw[r.i].stretches.clone(), ..Default::default() }).collect();
    let dev_sys = |ri: usize| -> Option<DevSys> {
        let r = &runs[ri];
        let d = dev_of(&r.end_l).or_else(|| dev_of(&r.start_l)).map(|i| &plan.devices[i])?;
        let t = d.letter.as_ref().and_then(|l| air_types.get(l));
        if let Some(s) = t.and_then(|t| t.service.clone()) {
            let sys = if ["SA", "RA", "EA", "TA", "OA"].contains(&s.as_str()) { s } else { "SA".into() };
            return Some(DevSys { sys, how: "device".into(), tag: None });
        }
        if let Some(ts) = d.letter.as_deref().and_then(sys_of_tag) {
            return Some(DevSys { sys: ts.into(), how: "tag".into(), tag: d.letter.clone() });
        }
        Some(DevSys { sys: if d.diag == "x" { "SA" } else { "RA" }.into(), how: "symbol".into(), tag: None })
    };
    let vav_like = |ri: usize| link_kind(&runs[ri].start_l) == "vav" || link_kind(&runs[ri].end_l) == "vav";
    assign_systems(&mut srs, &run_of_stretch, &dev_sys, &vav_like);
    for (r, s) in runs.iter_mut().zip(srs) {
        r.sys = s.sys;
        r.sys_strong = s.sys_strong;
        r.sys_main = s.sys_main.map(|m| m);
        r.sys_why = s.sys_why;
        r.sys_flags = s.sys_flags;
        r.parent = s.parent;
        r.cross_sys = s.cross_sys;
        r.start_l = s.start_l;
        r.end_l = s.end_l;
    }
    // ids: by system, longest (the mains) first
    let mut order: Vec<usize> = (0..runs.len()).collect();
    order.sort_by(|&a, &b| runs[b].len_ft.total_cmp(&runs[a].len_ft));
    let mut by_sys: HashMap<String, usize> = HashMap::new();
    for ri in order {
        let s = runs[ri].sys.clone().unwrap_or_default();
        let n = by_sys.entry(s.clone()).or_insert(0);
        *n += 1;
        runs[ri].id = format!("{s}-{n}");
    }
    // devices: a tag each, its run and its VAV up the tree
    let mut n_by: HashMap<String, usize> = HashMap::new();
    let mut devices: Vec<(String, Option<usize>, Option<String>)> = plan
        .devices
        .iter()
        .map(|d| {
            let l = d.letter.clone().unwrap_or_else(|| "U".into());
            let n = n_by.entry(l.clone()).or_insert(0);
            *n += 1;
            (format!("{l}-{n}"), None, None)
        })
        .collect();
    for (ri, r) in runs.iter().enumerate() {
        for l in [&r.start_l, &r.end_l] {
            let Some(di) = dev_of(l) else { continue };
            devices[di].1 = Some(ri);
            let mut q = Some(ri);
            let mut guard = 0;
            while let Some(qi) = q {
                if guard >= 20 {
                    break;
                }
                guard += 1;
                let v = [&runs[qi].start_l, &runs[qi].end_l].into_iter().flatten().find(|x| x.kind == "vav");
                if let Some(v) = v {
                    devices[di].2 = v.vav.as_ref().map(|x| x.tag.clone());
                    break;
                }
                q = runs[qi].parent;
            }
        }
    }
    Settled { runs, devices }
}
