//! VAV boxes on a plan (vavbox.js), found by their controls box: a small rectangle of fine lines at the casing's side
//! (usually across a short heavy bar), or closed boxes of the duct's pen hung on its wall. The rectangle nearest the
//! box's tag, open towards a duct wall within a foot, says which duct is the box and where along it the box sits; the
//! lines across that duct near it say where the casing starts and ends.

use almosttakeoff_model::JsHypot;
use crate::{js_round, sgn, Linework, Stretch, DEG};
use almosttakeoff_geom::SegIndex;
use almosttakeoff_model::{Pt, Seg};
use almosttakeoff_plan::{Vav, VavBoxAt};
use std::collections::HashSet;
use std::f64::consts::PI;

fn len_of(g: &Seg) -> f64 {
    (g.x2 - g.x1).jhypot(g.y2 - g.y1)
}
fn dir_of(g: &Seg) -> Pt {
    let l = len_of(g);
    let l = if l == 0.0 { 1.0 } else { l };
    [(g.x2 - g.x1) / l, (g.y2 - g.y1) / l]
}
fn near(p: Pt, q: Pt, tol: f64) -> bool {
    (p[0] - q[0]).jhypot(p[1] - q[1]) <= tol
}
fn ends(g: &Seg) -> [Pt; 2] {
    [[g.x1, g.y1], [g.x2, g.y2]]
}

/// A controls box: its far side c, size (w across, h along the duct), which way it opens, its middle and its mouth.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Controls {
    pub c: Seg,
    pub w: f64,
    pub h: f64,
    pub out: Pt,
    pub cx: f64,
    pub cy: f64,
    pub mouth: Pt,
    pub hung: bool,
}

/// The controls boxes near a point: three fine lines making a rectangle open on one side (or four), each side 0.6 to
/// 2.6 feet.
pub fn controls_boxes_near(x: f64, y: f64, segs: &[Seg], index: &SegIndex, thin: &dyn Fn(&Seg) -> bool, pt_per_ft: f64, reach: f64) -> Vec<Controls> {
    let (r, lo, hi) = (reach * pt_per_ft, 0.6 * pt_per_ft, 2.6 * pt_per_ft);
    struct L {
        th: f64,
        d: Pt,
        n: Pt,
        rho: f64,
        u0: f64,
        u1: f64,
    }
    let mut lines = vec![];
    for i in index.query(x - r, y - r, x + r, y + r) {
        let g = &segs[i];
        if !thin(g) || len_of(g) < 0.3 {
            continue;
        }
        let mut th = (g.y2 - g.y1).atan2(g.x2 - g.x1);
        if th < 0.0 {
            th += PI;
        }
        if th >= PI - 0.5 * DEG {
            th = 0.0;
        }
        let d = [th.cos(), th.sin()];
        let n = [-d[1], d[0]];
        let (u1, u2) = (g.x1 * d[0] + g.y1 * d[1], g.x2 * d[0] + g.y2 * d[1]);
        lines.push(L { th, d, n, rho: g.x1 * n[0] + g.y1 * n[1], u0: u1.min(u2), u1: u1.max(u2) });
    }
    lines.sort_by(|a, b| a.th.total_cmp(&b.th).then(a.rho.total_cmp(&b.rho)).then(a.u0.total_cmp(&b.u0)));
    let mut merged: Vec<L> = vec![];
    for l in lines {
        match merged.iter_mut().find(|q| (q.th - l.th).abs() < 1.5 * DEG && (q.rho - l.rho).abs() < 0.4 && l.u0 <= q.u1 + 2.5 && l.u1 >= q.u0 - 2.5) {
            Some(m) => {
                m.u0 = m.u0.min(l.u0);
                m.u1 = m.u1.max(l.u1);
            }
            None => merged.push(l),
        }
    }
    let uniq: Vec<Seg> = merged
        .iter()
        .filter(|m| m.u1 - m.u0 >= lo && m.u1 - m.u0 <= hi)
        .map(|m| Seg::new(m.d[0] * m.u0 + m.n[0] * m.rho, m.d[1] * m.u0 + m.n[1] * m.rho, m.d[0] * m.u1 + m.n[0] * m.rho, m.d[1] * m.u1 + m.n[1] * m.rho))
        .collect();
    let mut out = vec![];
    for (ci, c) in uniq.iter().enumerate() {
        let dc = dir_of(c);
        let [p, q] = ends(c);
        let legs = |pt: Pt| -> Vec<usize> {
            (0..uniq.len())
                .filter(|&gi| gi != ci && { let dg = dir_of(&uniq[gi]); (dg[0] * dc[0] + dg[1] * dc[1]).abs() < (4.0 * DEG).sin() } && ends(&uniq[gi]).iter().any(|e| near(*e, pt, 0.9)))
                .collect()
        };
        for ai in legs(p) {
            for bi in legs(q) {
                if ai == bi {
                    continue;
                }
                let (a, b) = (&uniq[ai], &uniq[bi]);
                let fa = ends(a).into_iter().find(|e| !near(*e, p, 0.9));
                let fb = ends(b).into_iter().find(|e| !near(*e, q, 0.9));
                let (Some(fa), Some(fb)) = (fa, fb) else { continue };
                let (va, vb) = ([fa[0] - p[0], fa[1] - p[1]], [fb[0] - q[0], fb[1] - q[1]]);
                if va[0] * vb[0] + va[1] * vb[1] <= 0.0 {
                    continue;
                }
                let (la, lb) = (va[0].jhypot(va[1]), vb[0].jhypot(vb[1]));
                if (la - lb).abs() > 1.2f64.max(0.2 * la.max(lb)) {
                    continue;
                }
                let out1 = [(va[0] + vb[0]) / (la + lb), (va[1] + vb[1]) / (la + lb)];
                let n = out1[0].jhypot(out1[1]);
                let n = if n == 0.0 { 1.0 } else { n };
                let (h, w) = (len_of(c), (la + lb) / 2.0);
                out.push(Controls {
                    c: c.clone(),
                    w,
                    h,
                    out: [out1[0] / n, out1[1] / n],
                    cx: (p[0] + q[0]) / 2.0 + (out1[0] / n) * (w / 2.0),
                    cy: (p[1] + q[1]) / 2.0 + (out1[1] / n) * (w / 2.0),
                    mouth: [(fa[0] + fb[0]) / 2.0, (fa[1] + fb[1]) / 2.0],
                    hung: false,
                });
            }
        }
    }
    out
}

/// Where a VAV box sits on its stretch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub tag: String,
    pub vi: usize,
    pub si: usize,
    pub u: f64,
    pub at: Pt,
    pub u0: f64,
    pub u1: f64,
    pub ends: [Pt; 2],
    pub controls: Controls,
}

/// Where each VAV box sits: for each tag, the controls box nearest it whose open side faces a duct's wall within about a
/// foot (the casing), across its heavy bar; else (0.120.0) a closed box of the duct's pen hung on a casing's wall.
#[allow(clippy::too_many_arguments)]
pub fn place_vav_boxes(stretches: &[Stretch], vavs: &[Vav], lw: &Linework, thin: &dyn Fn(&Seg) -> bool, duct: Option<&Linework>, pt_per_ft: f64, reach: f64) -> Vec<Place> {
    let ft = pt_per_ft;
    let mut places = vec![];
    let mut used: HashSet<(i64, i64)> = HashSet::new();
    struct Offer {
        vi: usize,
        si: usize,
        cb: Controls,
        cost: f64,
        uc: f64,
    }
    let mut offers = vec![];
    for (vi, v) in vavs.iter().enumerate() {
        let [vx, vy] = v.lead.unwrap_or([v.x, v.y]);
        for cb in controls_boxes_near(vx, vy, lw.segs, lw.index, thin, pt_per_ft, reach) {
            let dc = dir_of(&cb.c);
            let o = |x: f64, y: f64| (x - cb.mouth[0]) * cb.out[0] + (y - cb.mouth[1]) * cb.out[1];
            let along = |x: f64, y: f64| (x - cb.mouth[0]) * dc[0] + (y - cb.mouth[1]) * dc[1];
            let mut bar_end: Option<f64> = None;
            let mut bars = vec![];
            if let Some(dl) = duct {
                let r = 1.5 * ft + cb.h;
                for i in dl.index.query(cb.mouth[0] - r, cb.mouth[1] - r, cb.mouth[0] + r, cb.mouth[1] + r) {
                    let g = &dl.segs[i];
                    let l = len_of(g);
                    if l < 0.6 * cb.h || l > 1.35 * cb.h + 1.0 {
                        continue;
                    }
                    let d = dir_of(g);
                    if (d[0] * dc[0] + d[1] * dc[1]).abs() < (4.0 * DEG).cos() {
                        continue;
                    }
                    let (mx, my) = ((g.x1 + g.x2) / 2.0, (g.y1 + g.y2) / 2.0);
                    let oo = o(mx, my);
                    if oo < -0.45 * cb.w || oo > 0.8 * ft || along(mx, my).abs() > 0.35 * cb.h + 1.0 {
                        continue;
                    }
                    bars.push((oo, l));
                }
            }
            for p in &bars {
                for q in &bars {
                    if q.0 - p.0 >= 2.0 && q.0 - p.0 <= 8.0 && (p.1 - q.1).abs() <= 0.25 * p.1.max(q.1) {
                        bar_end = Some(bar_end.unwrap_or(f64::NEG_INFINITY).max(q.0));
                    }
                }
            }
            let Some(be) = bar_end else { continue };
            let base = be.max(0.0);
            for (si, st) in stretches.iter().enumerate() {
                if (st.dir[0] * cb.out[0] + st.dir[1] * cb.out[1]).abs() > (6.0 * DEG).sin() {
                    continue;
                }
                let uc = st.dir[0] * cb.mouth[0] + st.dir[1] * cb.mouth[1];
                let cen = [st.dir[0] * uc + st.nrm[0] * st.rho, st.dir[1] * uc + st.nrm[1] * st.rho];
                let oc = o(cen[0], cen[1]);
                if oc <= base + 0.3 {
                    continue;
                }
                let gap = oc - st.d_pt / 2.0 - base;
                if !(-1.0..=1.0 * ft).contains(&gap) {
                    continue;
                }
                let um = st.dir[0] * cb.cx + st.dir[1] * cb.cy;
                let lap = st.u1.min(um + cb.h / 2.0) - st.u0.max(um - cb.h / 2.0);
                if lap < 0.25 * cb.h {
                    continue;
                }
                let dist = (cb.cx - vx).jhypot(cb.cy - vy);
                offers.push(Offer { vi, si, cb: cb.clone(), cost: dist + 2.0 * gap.max(0.0) - 0.25 * lap * st.d_pt / cb.h.max(1.0), uc: st.u0.max(st.u1.min(um)) });
            }
        }
    }
    offers.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    let mut v_done: HashSet<usize> = HashSet::new();
    let key = |x: f64, y: f64| (js_round(x) as i64, js_round(y) as i64);
    for o in offers {
        let k = key(o.cb.cx, o.cb.cy);
        if v_done.contains(&o.vi) || used.contains(&k) {
            continue;
        }
        v_done.insert(o.vi);
        used.insert(k);
        let st = &stretches[o.si];
        let (u0, u1) = casing_of(st, o.uc, &o.cb, duct, pt_per_ft);
        let p = |u: f64| [st.dir[0] * u + st.nrm[0] * st.rho, st.dir[1] * u + st.nrm[1] * st.rho];
        places.push(Place { tag: vavs[o.vi].tag.clone(), vi: o.vi, si: o.si, u: o.uc, at: p(o.uc), u0, u1, ends: [p(u0), p(u1)], controls: o.cb });
    }
    if let Some(dl) = duct {
        for (vi, v) in vavs.iter().enumerate() {
            if v_done.contains(&vi) {
                continue;
            }
            let [vx, vy] = v.lead.unwrap_or([v.x, v.y]);
            let mut best: Option<(usize, Hung, f64, f64)> = None;
            for r in hung_boxes_near(vx, vy, dl.segs, dl.index, pt_per_ft, reach.min(7.0)) {
                if used.contains(&key(r.cx, r.cy)) {
                    continue;
                }
                for (si, st) in stretches.iter().enumerate() {
                    if (st.dir[0] * r.d[0] + st.dir[1] * r.d[1]).abs() < (4.0 * DEG).cos() {
                        continue;
                    }
                    let rr = st.nrm[0] * r.cx + st.nrm[1] * r.cy;
                    let wall = ((rr - st.rho).abs() - (st.d_pt / 2.0 + r.w / 2.0)).abs();
                    if wall > 1.2 {
                        continue;
                    }
                    let um = st.dir[0] * r.cx + st.dir[1] * r.cy;
                    let lap = st.u1.min(um + r.h / 2.0) - st.u0.max(um - r.h / 2.0);
                    if lap < 0.6 * r.h {
                        continue;
                    }
                    let cost = (r.cx - vx).jhypot(r.cy - vy) + 3.0 * wall;
                    if best.as_ref().is_none_or(|b| cost < b.3) {
                        best = Some((si, r.clone(), um, cost));
                    }
                }
            }
            let Some((si, r, um, _)) = best else { continue };
            v_done.insert(vi);
            used.insert(key(r.cx, r.cy));
            let st = &stretches[si];
            let uc = st.u0.max(st.u1.min(um));
            let cb = Controls { cx: r.cx, cy: r.cy, h: r.h, w: r.w, out: r.out, c: r.c.clone(), hung: true, mouth: [0.0, 0.0] };
            let (u0, u1) = casing_of(st, uc, &cb, duct, pt_per_ft);
            let p = |u: f64| [st.dir[0] * u + st.nrm[0] * st.rho, st.dir[1] * u + st.nrm[1] * st.rho];
            places.push(Place { tag: v.tag.clone(), vi, si, u: uc, at: p(uc), u0, u1, ends: [p(u0), p(u1)], controls: cb });
        }
    }
    places
}

/// A closed box of the duct's pen (a VAV box's controls hung on its casing's wall).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hung {
    pub cx: f64,
    pub cy: f64,
    pub d: Pt,
    pub h: f64,
    pub w: f64,
    pub out: Pt,
    pub c: Seg,
}

/// (0.120.0) Closed boxes of the duct's pen near a point, 1 to 2.6 ft long and 0.3 to 0.8 ft deep.
pub fn hung_boxes_near(x: f64, y: f64, duct_segs: &[Seg], duct_index: &SegIndex, pt_per_ft: f64, reach: f64) -> Vec<Hung> {
    let r = reach * pt_per_ft;
    let mut lines: Vec<usize> = vec![];
    for i in duct_index.query(x - r, y - r, x + r, y + r) {
        let l = len_of(&duct_segs[i]);
        if l < 0.25 * pt_per_ft || l > 2.7 * pt_per_ft {
            continue;
        }
        lines.push(i);
    }
    let mut out = vec![];
    let mut seen = HashSet::new();
    for &ai in &lines {
        let a = &duct_segs[ai];
        let (da, la) = (dir_of(a), len_of(a));
        if la < 1.0 * pt_per_ft {
            continue;
        }
        for &bi in &lines {
            if bi == ai {
                continue;
            }
            let b = &duct_segs[bi];
            let db = dir_of(b);
            if (da[0] * db[0] + da[1] * db[1]).abs() < (3.0 * DEG).cos() || (len_of(b) - la).abs() > 1.2 {
                continue;
            }
            let n = [-da[1], da[0]];
            let off = (b.x1 - a.x1) * n[0] + (b.y1 - a.y1) * n[1];
            let w = off.abs();
            if w < 0.3 * pt_per_ft || w > 0.8 * pt_per_ft {
                continue;
            }
            let mut ua = [a.x1 * da[0] + a.y1 * da[1], a.x2 * da[0] + a.y2 * da[1]];
            ua.sort_by(f64::total_cmp);
            let mut ub = [b.x1 * da[0] + b.y1 * da[1], b.x2 * da[0] + b.y2 * da[1]];
            ub.sort_by(f64::total_cmp);
            if (ua[0] - ub[0]).abs() > 1.2 || (ua[1] - ub[1]).abs() > 1.2 {
                continue;
            }
            let across = |pt: Pt| lines.iter().any(|&ci| ci != ai && ci != bi && { let c = &duct_segs[ci]; (len_of(c) - w).abs() <= 1.2 && { let dc = dir_of(c); (dc[0] * da[0] + dc[1] * da[1]).abs() < (4.0 * DEG).sin() } && ends(c).iter().any(|e| near(*e, pt, 1.2)) });
            let pa = ends(a);
            if !across(pa[0]) || !across(pa[1]) {
                continue;
            }
            let (cx, cy) = ((a.x1 + a.x2 + b.x1 + b.x2) / 4.0, (a.y1 + a.y2 + b.y1 + b.y2) / 4.0);
            if !seen.insert((js_round(cx) as i64, js_round(cy) as i64)) {
                continue;
            }
            let s = if off == 0.0 { 1.0 } else { sgn(off) };
            out.push(Hung { cx, cy, d: da, h: la, w, out: [n[0] * s, n[1] * s], c: b.clone() });
        }
    }
    out
}

/// The casing along its stretch -> (u0, u1).
pub fn casing_of(st: &Stretch, uc: f64, cb: &Controls, duct: Option<&Linework>, pt_per_ft: f64) -> (f64, f64) {
    let ft = pt_per_ft;
    if st.u1 - st.u0 <= 4.5 * ft {
        return (st.u0, st.u1);
    }
    let mut across = vec![];
    if let Some(dl) = duct {
        let (x0, x1) = (st.a[0].min(st.b[0]) - st.d_pt, st.a[0].max(st.b[0]) + st.d_pt);
        let (y0, y1) = (st.a[1].min(st.b[1]) - st.d_pt, st.a[1].max(st.b[1]) + st.d_pt);
        for i in dl.index.query(x0, y0, x1, y1) {
            let g = &dl.segs[i];
            let l = len_of(g);
            if (l - st.d_pt).abs() > 1f64.max(0.2 * st.d_pt) {
                continue;
            }
            let d = dir_of(g);
            if (d[0] * st.dir[0] + d[1] * st.dir[1]).abs() > (5.0 * DEG).sin() {
                continue;
            }
            let (mx, my) = ((g.x1 + g.x2) / 2.0, (g.y1 + g.y2) / 2.0);
            if (st.nrm[0] * mx + st.nrm[1] * my - st.rho).abs() > 0.25 * st.d_pt {
                continue;
            }
            let u = st.dir[0] * mx + st.dir[1] * my;
            if u > st.u0 + 0.2 && u < st.u1 - 0.2 {
                across.push(u);
            }
        }
    }
    across.sort_by(f64::total_cmp);
    let half = cb.h / 2.0;
    if uc - st.u0 <= 2.5 * ft || st.u1 - uc <= 2.5 * ft {
        let from_a = uc - st.u0 <= st.u1 - uc;
        let e = if from_a { st.u0 } else { st.u1 };
        let mut dists: Vec<f64> = across.iter().map(|u| (u - e).abs()).filter(|x| *x >= (uc - e).abs()).collect();
        dists.sort_by(f64::total_cmp);
        let mut reach: Option<f64> = None;
        for x in dists {
            let stop = match reach {
                None => x > 4.0 * ft,
                Some(r) => x - r > 1.0 * ft || x > 4.5 * ft,
            };
            if stop {
                break;
            }
            reach = Some(x);
        }
        let far = match reach {
            Some(r) => if from_a { e + r } else { e - r },
            None => if from_a { uc + half } else { uc - half },
        };
        return if from_a { (st.u0, far) } else { (far, st.u1) };
    }
    let below: Vec<f64> = across.iter().copied().filter(|&u| u <= uc - half + 0.5 && u >= uc - half - 1.5 * ft).collect();
    let above: Vec<f64> = across.iter().copied().filter(|&u| u >= uc + half - 0.5 && u <= uc + half + 1.5 * ft).collect();
    let lo = if below.is_empty() { uc - half } else { below.iter().cloned().fold(f64::NEG_INFINITY, f64::max) };
    let hi = if above.is_empty() { uc + half } else { above.iter().cloned().fold(f64::INFINITY, f64::min) };
    (lo, hi)
}

/// The casings cut out of their ducts: a casing that is the whole stretch is marked as the box; one that is part of a
/// longer double line is cut out of it. Each placed VAV gets its box ({ x, y, stretch, at: 'controls' }).
pub fn cut_casings(stretches: Vec<Stretch>, vavs: &mut [Vav], places: &[Place]) -> Vec<Stretch> {
    let mut out: Vec<Stretch> = vec![];
    let piece = |st: &Stretch, u0: f64, u1: f64| {
        let mut x = st.clone();
        x.u0 = u0;
        x.u1 = u1;
        x.a = [st.dir[0] * u0 + st.nrm[0] * st.rho, st.dir[1] * u0 + st.nrm[1] * st.rho];
        x.b = [st.dir[0] * u1 + st.nrm[0] * st.rho, st.dir[1] * u1 + st.nrm[1] * st.rho];
        x
    };
    for (si, st) in stretches.into_iter().enumerate() {
        let qs: Vec<&Place> = places.iter().filter(|q| q.si == si).collect();
        if qs.is_empty() {
            out.push(st);
            continue;
        }
        let min = 2f64.max(0.25 * st.d_pt);
        let mut at = qs.iter().map(|q| q.u0).fold(st.u0, f64::min);
        let end = qs.iter().map(|q| q.u1).fold(st.u1, f64::max);
        let mut sorted = qs.clone();
        sorted.sort_by(|a, b| a.u0.total_cmp(&b.u0));
        for q in sorted {
            let mut u0 = q.u0.max(at);
            let mut u1 = q.u1.max(u0);
            if u0 - at < min {
                u0 = at;
            }
            if end - u1 < min {
                u1 = end;
            }
            if u1 - u0 < 0.5 {
                continue;
            }
            if u0 > at {
                out.push(piece(&st, at, u0));
            }
            let mut casing = piece(&st, u0, u1);
            casing.vav = Some(q.tag.clone());
            casing.size = None;
            casing.label = None;
            casing.size_from = None;
            let ci = out.len();
            let (bx, by) = ((casing.a[0] + casing.b[0]) / 2.0, (casing.a[1] + casing.b[1]) / 2.0);
            out.push(casing);
            vavs[q.vi].bx = Some(VavBoxAt { x: bx, y: by, stretch: Some(ci), at: Some("controls".into()), ..Default::default() });
            at = u1;
        }
        if at < end {
            if at == st.u0 && end == st.u1 {
                out.push(st);
            } else {
                out.push(piece(&st, at, end));
            }
        }
    }
    out
}
