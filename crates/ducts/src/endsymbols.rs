//! What is drawn at a duct's end (endsymbols.js): a BREAK (the duct continues off the view), a box with a slash or an
//! X (the duct turns up or down: dashed = down), a round or oval end with an X across it; existing duct carrying on or
//! crossing past a new duct's end; the round risers on a view.

use almosttakeoff_model::JsHypot;
use crate::{js_round, sgn, Linework, DEG};
use almosttakeoff_geom::is_dark;
use almosttakeoff_model::{Pt, Rect};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f64::consts::PI;

/// A duct's end: its centreline end, outward direction and width (points).
#[derive(Clone, Copy, Debug)]
pub struct EndAt {
    pub p: Pt,
    pub out: Pt,
    pub d: f64,
}

/// What endSymbol finds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EndSymbol {
    /// 'break' or 'turn'.
    pub kind: String,
    pub up: bool,
    pub sys: Option<String>,
    pub center: Pt,
    #[serde(rename = "box")]
    pub bx: Option<Rect>,
    pub along: Option<f64>,
    /// [across, along] points: a turn drawn smaller than its duct.
    pub size: Option<[f64; 2]>,
}

#[derive(Clone, Copy, Debug)]
struct G {
    u1: f64,
    v1: f64,
    u2: f64,
    v2: f64,
    len: f64,
    dash: bool,
    w: f64,
    dark: bool,
}

fn local(end: &EndAt, lw: &Linework, reach: f64) -> Vec<G> {
    let ([px, py], [ux, uy]) = (end.p, end.out);
    let mut out = vec![];
    for i in lw.index.query(px - reach, py - reach, px + reach, py + reach) {
        let s = &lw.segs[i];
        let p = |x: f64, y: f64| ((x - px) * ux + (y - py) * uy, -(x - px) * uy + (y - py) * ux);
        let ((u1, v1), (u2, v2)) = (p(s.x1, s.y1), p(s.x2, s.y2));
        let path = lw.path(s);
        out.push(G { u1, v1, u2, v2, len: (u2 - u1).jhypot(v2 - v1), dash: path.is_some_and(|p| p.dash), w: path.map(|p| p.w).unwrap_or(1.0), dark: is_dark(path.map(|p| p.color.as_str()).unwrap_or("#000000")) });
    }
    out
}

fn is_break(l: &[G], d: f64, duct_pen: f64) -> bool {
    let fine: Vec<&G> = l.iter().filter(|g| g.w < duct_pen - 0.2 && g.len > 0.2 && g.u1.max(g.u2) > -3.0 && g.u1.min(g.u2) < 3.0).collect();
    let across: Vec<&&G> = fine.iter().filter(|g| (g.u2 - g.u1).abs() < 0.3 && (g.v2 - g.v1).abs() > 0.5).collect();
    if across.is_empty() {
        return false;
    }
    let mut by_u: Vec<(i64, f64)> = vec![];
    for g in across {
        let k = js_round((g.u1 + g.u2) / 2.0 / 0.6) as i64;
        match by_u.iter_mut().find(|e| e.0 == k) {
            Some(e) => e.1 += (g.v2 - g.v1).abs(),
            None => by_u.push((k, (g.v2 - g.v1).abs())),
        }
    }
    for (uk, cover) in by_u {
        if cover < 0.45 * d {
            continue;
        }
        let u0 = uk as f64 * 0.6;
        let zig: Vec<&&G> = fine
            .iter()
            .filter(|g| {
                let (du, dv) = ((g.u2 - g.u1).abs(), (g.v2 - g.v1).abs());
                if g.len > 6.0 || du < 0.6 || dv < 0.3 {
                    return false;
                }
                if ((g.v1 + g.v2) / 2.0).abs() > d / 3.0 + 1.0 {
                    return false;
                }
                (g.u1 - u0).abs() < 3.0 && (g.u2 - u0).abs() < 3.0 && (g.u1 - u0).abs().max((g.u2 - u0).abs()) > 0.8
            })
            .collect();
        if zig.len() < 2 {
            continue;
        }
        let off: Vec<f64> = zig.iter().flat_map(|g| [g.u1 - u0, g.u2 - u0]).collect();
        if off.iter().cloned().fold(f64::NEG_INFINITY, f64::max) < 0.7 || off.iter().cloned().fold(f64::INFINITY, f64::min) > -0.7 {
            continue;
        }
        let ends: Vec<[f64; 4]> = zig.iter().flat_map(|g| [[g.u1, g.v1, g.u2, g.v2], [g.u2, g.v2, g.u1, g.v1]]).collect();
        for i in 0..ends.len() {
            for j in i + 1..ends.len() {
                if (i >> 1) == (j >> 1) || (ends[i][0] - ends[j][0]).jhypot(ends[i][1] - ends[j][1]) >= 0.4 {
                    continue;
                }
                if (ends[i][2] - ends[j][2]).jhypot(ends[i][3] - ends[j][3]) < 0.4 {
                    continue;
                }
                let (a, b) = (ends[i][2] - ends[i][0], ends[j][2] - ends[j][0]);
                if a * b > 0.0 && a.abs().min(b.abs()) > 0.5 {
                    return true;
                }
            }
        }
    }
    false
}

#[derive(Clone, Debug, Default)]
struct Fam {
    span: f64,
    dash: bool,
    c: f64,
    umin: f64,
    umax: f64,
    vmin: f64,
    vmax: f64,
    parts: Vec<[f64; 2]>,
    drawn: f64,
    gaps: usize,
}

#[derive(Clone, Copy)]
struct Diag {
    g: G,
    sign: f64,
    umin: f64,
    umax: f64,
}

fn diags(l: &[G], d: f64, lo: f64, hi: f64) -> Vec<Diag> {
    let mut out = vec![];
    for g in l {
        let (du, dv) = (g.u2 - g.u1, g.v2 - g.v1);
        if g.len < 0.12 * d {
            continue;
        }
        let a = dv.atan2(du).abs() / DEG;
        let ang = a.min(180.0 - a);
        if ang < lo || ang > hi {
            continue;
        }
        let (umin, umax) = (g.u1.min(g.u2), g.u1.max(g.u2));
        if umin < -1.35 * d - 1.0 || umax > 1.35 * d + 1.0 {
            continue;
        }
        if g.v1.abs().max(g.v2.abs()) > d / 2.0 + 1.2 {
            continue;
        }
        let s = sgn(du * dv);
        out.push(Diag { g: *g, sign: if s == 0.0 { 1.0 } else { s }, umin, umax });
    }
    out
}

fn fam(diag: &[Diag], sign: f64, min_span: f64) -> Option<Fam> {
    let gs: Vec<&Diag> = diag.iter().filter(|g| g.sign == sign).collect();
    if gs.is_empty() {
        return None;
    }
    let mut items: Vec<(&Diag, f64)> = gs.iter().map(|g| (*g, ((g.g.v1 - sign * g.g.u1) + (g.g.v2 - sign * g.g.u2)) / 2.0)).collect();
    items.sort_by(|p, q| p.1.total_cmp(&q.1));
    let mut by_c: Vec<Fam> = vec![];
    let mut last = f64::NEG_INFINITY;
    for (g, c) in items {
        if c - last > 1.5 || by_c.is_empty() {
            by_c.push(Fam { c, umin: f64::INFINITY, umax: f64::NEG_INFINITY, vmin: f64::INFINITY, vmax: f64::NEG_INFINITY, ..Default::default() });
        }
        last = c;
        let f = by_c.last_mut().unwrap();
        f.vmin = f.vmin.min(g.g.v1).min(g.g.v2);
        f.vmax = f.vmax.max(g.g.v1).max(g.g.v2);
        f.span = f.vmax - f.vmin;
        f.dash = f.dash || g.g.dash;
        f.umin = f.umin.min(g.umin);
        f.umax = f.umax.max(g.umax);
        f.parts.push([g.umin, g.umax]);
        f.drawn += g.g.len;
    }
    for f in by_c.iter_mut() {
        f.parts.sort_by(|p, q| p[0].total_cmp(&q[0]));
        let mut reach = f.parts[0][1];
        for q in &f.parts[1..] {
            if q[0] > reach + 0.5 {
                f.gaps += 1;
            }
            reach = reach.max(q[1]);
        }
    }
    let mut v = by_c;
    v.sort_by(|a, b| b.span.total_cmp(&a.span));
    let best = v.into_iter().next()?;
    (best.span >= min_span).then_some(best)
}

fn runs_past(l: &[G], f: &Fam, sign: f64, d: f64, lo: f64, hi: f64) -> bool {
    l.iter().any(|g| {
        let (du, dv) = (g.u2 - g.u1, g.v2 - g.v1);
        let s = sgn(du * dv);
        if g.len < 1.0 || (if s == 0.0 { 1.0 } else { s }) != sign {
            return false;
        }
        let ang = dv.atan2(du).abs() / DEG;
        if ang.min(180.0 - ang) < lo || ang.min(180.0 - ang) > hi {
            return false;
        }
        let c = ((g.v1 - sign * g.u1) + (g.v2 - sign * g.u2)) / 2.0;
        (c - f.c).abs() < 1.2 && g.v1.abs().max(g.v2.abs()) > d / 2.0 + 1.5
    })
}

struct Turn {
    x: bool,
    dashed: bool,
    uc: f64,
    across: Option<f64>,
    along: Option<f64>,
}

fn edge_cover(l: &[G], u: f64, d: f64) -> f64 {
    l.iter().filter(|g| (g.u2 - g.u1).abs() < 0.4 && ((g.u1 + g.u2) / 2.0 - u).abs() < 1.2 && (g.v2 - g.v1).abs() > 0.3 && g.v1.abs().max(g.v2.abs()) <= d / 2.0 + 1.5).map(|g| (g.v2 - g.v1).abs()).sum()
}

fn square_box(l: &[G], d: f64) -> Option<Turn> {
    let diag = diags(l, d, 25.0, 65.0);
    if diag.is_empty() {
        return None;
    }
    let fits = |f: &Option<Fam>| f.as_ref().is_some_and(|f| f.umax - f.umin >= 0.7 * d && f.umax - f.umin <= 1.35 * d + 1.0);
    let (a, b) = (fam(&diag, 1.0, 0.75 * d), fam(&diag, -1.0, 0.75 * d));
    let fs: Vec<&Fam> = [&a, &b].into_iter().filter(|f| fits(f)).map(|f| f.as_ref().unwrap()).collect();
    if fs.is_empty() {
        return None;
    }
    for (f, sign) in [(&a, 1.0), (&b, -1.0)] {
        if !fits(f) {
            continue;
        }
        if runs_past(l, f.as_ref().unwrap(), sign, d, 30.0, 60.0) {
            return None;
        }
    }
    let umin = fs.iter().map(|f| f.umin).fold(f64::INFINITY, f64::min);
    let umax = fs.iter().map(|f| f.umax).fold(f64::NEG_INFINITY, f64::max);
    if !(edge_cover(l, umin, d) >= 0.6 * d || edge_cover(l, umax, d) >= 0.6 * d) {
        return None;
    }
    let dashed = fs.iter().any(|f| f.dash || f.gaps >= 1);
    Some(Turn { x: fs.len() == 2, dashed, uc: (umin + umax) / 2.0, across: None, along: None })
}

fn closed_box(l: &[G], d: f64) -> Option<Turn> {
    let diag = diags(l, d, 20.0, 80.0);
    if diag.is_empty() {
        return None;
    }
    let fits = |f: &Fam| {
        let along = f.umax - f.umin;
        along >= 0.25 * f.span - 1.0 && along <= 1.6 * f.span + 1.0 && along <= 1.35 * d + 1.0 && (f.span >= 0.75 * d || along >= 0.5 * f.span)
    };
    let (a, b) = (fam(&diag, 1.0, 0.4 * d), fam(&diag, -1.0, 0.4 * d));
    let mut fs: Vec<&Fam> = [&a, &b].into_iter().flatten().filter(|f| fits(f)).collect();
    if fs.is_empty() {
        return None;
    }
    if fs.iter().any(|f| f.span >= 0.75 * d) {
        fs.retain(|f| f.span >= 0.75 * d);
    } else if fs.len() == 2 && ((fs[0].vmin - fs[1].vmin).abs() > 1.5 || (fs[0].vmax - fs[1].vmax).abs() > 1.5 || (fs[0].umin - fs[1].umin).abs() > 1.5 || (fs[0].umax - fs[1].umax).abs() > 1.5) {
        return None;
    }
    for (f, sign) in [(&a, 1.0), (&b, -1.0)] {
        let Some(f) = f else { continue };
        if !fs.iter().any(|x| std::ptr::eq(*x, f)) {
            continue;
        }
        if runs_past(l, f, sign, d, 20.0, 80.0) {
            return None;
        }
    }
    let umin = fs.iter().map(|f| f.umin).fold(f64::INFINITY, f64::min);
    let umax = fs.iter().map(|f| f.umax).fold(f64::NEG_INFINITY, f64::max);
    let vmin = fs.iter().map(|f| f.vmin).fold(f64::INFINITY, f64::min);
    let vmax = fs.iter().map(|f| f.vmax).fold(f64::NEG_INFINITY, f64::max);
    let (across, along) = (vmax - vmin, umax - umin);
    if umax < -(2f64.max(0.2 * d)) {
        return None;
    }
    let edge = |u: f64| edge_cover(l, u, d) >= 0.6 * across;
    let side = |v: f64| {
        let mut got = 0.0;
        for g in l {
            if (g.v2 - g.v1).abs() >= 0.4 || ((g.v1 + g.v2) / 2.0 - v).abs() >= 1.2 {
                continue;
            }
            got += 0f64.max(umax.min(g.u1.max(g.u2)) - umin.max(g.u1.min(g.u2)));
        }
        got >= 0.6 * along
    };
    if ((vmin + vmax) / 2.0).abs() > 0.15 * d + 1.0 || !edge(umin) || !edge(umax) || !side(vmin) || !side(vmax) {
        return None;
    }
    if fs.iter().any(|f| f.drawn < 0.45 * f.span.jhypot(f.umax - f.umin)) {
        return None;
    }
    let dashed = fs.iter().any(|f| f.dash || f.gaps >= 1);
    Some(Turn { x: fs.len() == 2, dashed, uc: (umin + umax) / 2.0, across: Some(across), along: Some(along) })
}

fn turn_box(l: &[G], d: f64) -> Option<Turn> {
    if let Some(mut sq) = square_box(l, d) {
        sq.across = Some(d);
        return Some(sq);
    }
    closed_box(l, d)
}

fn gapped(pieces: &[&G], seeds: &[&G]) -> bool {
    let dir = |g: &G| {
        let (du, dv) = (g.u2 - g.u1, g.v2 - g.v1);
        let l = du.jhypot(dv);
        let l = if l == 0.0 { 1.0 } else { l };
        if du < 0.0 || (du == 0.0 && dv < 0.0) {
            [-du / l, -dv / l]
        } else {
            [du / l, dv / l]
        }
    };
    for s in seeds {
        let t = dir(s);
        let off = |g: &G| -t[1] * g.u1 + t[0] * g.v1;
        let o0 = off(s);
        let mut line: Vec<[f64; 2]> = pieces
            .iter()
            .filter(|g| {
                let q = dir(g);
                (q[0] * t[1] - q[1] * t[0]).abs() <= 0.08 && (off(g) - o0).abs() <= 1.0
            })
            .map(|g| {
                let (a, b) = (t[0] * g.u1 + t[1] * g.v1, t[0] * g.u2 + t[1] * g.v2);
                [a.min(b), a.max(b)]
            })
            .collect();
        line.sort_by(|p, q| p[0].total_cmp(&q[0]));
        if line.len() < 2 {
            continue;
        }
        let mut reach = line[0][1];
        for q in &line[1..] {
            if q[0] > reach + 0.5 {
                return true;
            }
            reach = reach.max(q[1]);
        }
    }
    false
}

fn turn_oval(l: &[G], d: f64, duct_pen: f64) -> Option<(f64, bool)> {
    let arcs: Vec<&G> = l.iter().filter(|g| g.w >= duct_pen - 0.15 && g.len < 3.5 && g.len > 0.05 && (g.u2 - g.u1).abs() > 0.05 && (g.v2 - g.v1).abs() > 0.05).collect();
    let near: Vec<&&G> = arcs.iter().filter(|g| { let (u, v) = ((g.u1 + g.u2) / 2.0, (g.v1 + g.v2) / 2.0); u > -1.5 * d && u < 1.5 * d && v.abs() < d / 2.0 + 2.0 }).collect();
    if near.len() < 10 {
        return None;
    }
    let us: Vec<f64> = near.iter().flat_map(|g| [g.u1, g.u2]).collect();
    let vs: Vec<f64> = near.iter().flat_map(|g| [g.v1, g.v2]).collect();
    let mn = |v: &[f64]| v.iter().cloned().fold(f64::INFINITY, f64::min);
    let mx = |v: &[f64]| v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let (umin, umax, vmin, vmax) = (mn(&us), mx(&us), mn(&vs), mx(&vs));
    if vmax - vmin < 0.8 * d || vmax - vmin > d + 3.0 {
        return None;
    }
    if umax - umin < 0.45 * d || umax - umin > 1.5 * d {
        return None;
    }
    if !near.iter().any(|g| g.v1 > d / 2.0 - 2.5) || !near.iter().any(|g| g.v1 < -d / 2.0 + 2.5) {
        return None;
    }
    let half = umax - umin < 0.75 * d;
    let cross: Vec<&G> = l
        .iter()
        .filter(|g| g.w < duct_pen - 0.15 && g.len > 0.25 * d && g.u1.min(g.u2) >= umin - if half { d / 2.0 } else { 0.0 } - 1.0 && g.u1.max(g.u2) <= umax + 1.0 && g.v1.min(g.v2) >= vmin - 1.0 && g.v1.max(g.v2) <= vmax + 1.0 && (g.v2 - g.v1).abs() > 0.15 * d && (g.u2 - g.u1).abs() > 0.15 * d)
        .collect();
    if cross.len() < 2 {
        return None;
    }
    let past = l.iter().any(|g| {
        g.w < duct_pen - 0.15
            && g.len > 0.25 * d
            && (g.v1.min(g.v2) < vmin - 3.0 || g.v1.max(g.v2) > vmax + 3.0)
            && cross.iter().any(|c| {
                let a = (c.v2 - c.v1) / (c.u2 - c.u1);
                let du = g.u2 - g.u1;
                let b = (g.v2 - g.v1) / if du == 0.0 { 1e-9 } else { du };
                (a - b).abs() < 0.05 && ((c.v1 - a * c.u1) - (g.v1 - b * g.u1)).abs() < 0.6
            })
    });
    if past {
        return None;
    }
    Some((if half { umin } else { (umin + umax) / 2.0 }, cross.iter().any(|g| g.dash) || gapped(&cross, &cross)))
}

/// The symbol at one end of a duct, or None.
pub fn end_symbol(end: &EndAt, lw: &Linework, duct_pen: f64) -> Option<EndSymbol> {
    let d = end.d;
    let l = local(end, lw, 1.5 * d + 6.0);
    if is_break(&l, d, duct_pen) {
        return Some(EndSymbol { kind: "break".into(), ..Default::default() });
    }
    let t = match turn_box(&l, d) {
        Some(t) => t,
        None => {
            let (uc, dashed) = turn_oval(&l, d, duct_pen)?;
            Turn { x: true, dashed, uc, across: None, along: None }
        }
    };
    let center = [end.p[0] + end.out[0] * t.uc, end.p[1] + end.out[1] * t.uc];
    let h = d / 2.0;
    Some(EndSymbol {
        kind: "turn".into(),
        up: !t.dashed,
        sys: Some(if t.x { "SA" } else { "RA" }.into()),
        center,
        bx: Some([center[0] - h, center[1] - h, center[0] + h, center[1] + h]),
        along: t.along.filter(|a| *a != 0.0),
        size: match (t.across, t.along) {
            (Some(ac), al) if ac != 0.0 && ac < 0.85 * d => Some([ac, al.unwrap_or(f64::NAN)]),
            _ => None,
        },
    })
}

/// Existing duct carrying on past a new duct's end (round 7): two solid lighter lines along the duct, one each side
/// of its centreline, starting at the end (within 4") and running on 6" at least, as far apart as a duct.
pub fn existing_at(end: &EndAt, lw: &Linework, duct_pen: f64, pt_per_ft: f64) -> bool {
    let d = end.d;
    let l = local(end, lw, (1.5 * d).max(pt_per_ft) + pt_per_ft);
    let (near, on) = ((4.0 / 12.0) * pt_per_ft, (6.0 / 12.0) * pt_per_ft);
    let walls: Vec<(f64, f64)> = l
        .iter()
        .filter(|g| {
            if g.dash || g.w >= duct_pen - 0.2 {
                return false;
            }
            let du = (g.u2 - g.u1).abs();
            if du < on || (g.v2 - g.v1).abs() > 0.05 * du {
                return false;
            }
            let (u0, u1) = (g.u1.min(g.u2), g.u1.max(g.u2));
            u0 >= -near && u0 <= near && u1 >= on
        })
        .map(|g| ((g.v1 + g.v2) / 2.0, g.u1.max(g.u2)))
        .collect();
    let (min_gap, max_gap) = ((4.0 / 12.0) * pt_per_ft, 2.0 * d + pt_per_ft);
    for a in &walls {
        if a.0 <= 0.0 {
            continue;
        }
        for b in &walls {
            if b.0 >= 0.0 {
                continue;
            }
            let gap = a.0 - b.0;
            if gap < min_gap || gap > max_gap || (a.0 + b.0).abs() > 0.5 * gap {
                continue;
            }
            if a.1.min(b.1) >= on {
                return true;
            }
        }
    }
    false
}

/// (round 9) An existing duct crossing a new duct's way at its end: two solid lighter black lines square to the duct,
/// the end between them or at most 4" short of the nearer, that one across the duct's whole width and on past it.
pub fn existing_across(end: &EndAt, lw: &Linework, duct_pen: f64, pt_per_ft: f64) -> bool {
    let d = end.d;
    let l = local(end, lw, 2.0 * d + 2.0 * pt_per_ft);
    let near = (4.0 / 12.0) * pt_per_ft;
    let half = d / 2.0;
    let mut across: Vec<(f64, f64, f64)> = vec![];
    for g in &l {
        if g.dash || !g.dark || g.w >= duct_pen - 0.2 || g.w < 0.3 {
            continue;
        }
        let (du, dv) = ((g.u2 - g.u1).abs(), (g.v2 - g.v1).abs());
        if dv < 2.0 || du > (6.0 * PI / 180.0).tan() * dv {
            continue;
        }
        across.push(((g.u1 + g.u2) / 2.0, g.v1.min(g.v2), g.v1.max(g.v2)));
    }
    across.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut lines: Vec<(f64, f64, f64)> = vec![];
    for g in across {
        match lines.iter_mut().find(|x| (x.0 - g.0).abs() < 0.4 && g.1 <= x.2 + 1.5 && g.2 >= x.1 - 1.5) {
            Some(x) => {
                x.1 = x.1.min(g.1);
                x.2 = x.2.max(g.2);
            }
            None => lines.push(g),
        }
    }
    let covers = |l: &(f64, f64, f64), k: f64| l.2.min(half) - l.1.max(-half) >= k * d;
    let (min_gap, max_gap) = ((4.0 / 12.0) * pt_per_ft, 2.0 * d + pt_per_ft);
    for a in &lines {
        if a.0 > near || a.1 > -half - 1.0 || a.2 < half + 1.0 {
            continue;
        }
        for b in &lines {
            let gap = b.0 - a.0;
            if gap < min_gap || gap > max_gap || b.0 < 0.0 || !covers(b, 0.5) {
                continue;
            }
            return true;
        }
    }
    false
}

/// A round riser on the view.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Riser {
    pub center: Pt,
    pub r: f64,
    pub up: bool,
    pub sys: String,
}

/// The round risers on a view: a circle in the duct's pen with an X or one slash of the symbol pen across it.
pub fn round_risers(lw: &Linework, region: Rect, duct_pen: f64) -> Vec<Riser> {
    let w_of = |s: &almosttakeoff_model::Seg| lw.path(s).map(|p| p.w).unwrap_or(1.0);
    let in_r = |s: &almosttakeoff_model::Seg| s.x1 >= region[0] && s.x1 <= region[2] && s.y1 >= region[1] && s.y1 <= region[3];
    struct D {
        l: f64,
        m: Pt,
        dir: Pt,
    }
    let mut diag = vec![];
    for s in lw.segs {
        let w = w_of(s);
        if w >= duct_pen - 0.15 || w < 0.5 || !in_r(s) {
            continue;
        }
        let (dx, dy) = (s.x2 - s.x1, s.y2 - s.y1);
        let l = dx.jhypot(dy);
        if !(6.0..=60.0).contains(&l) {
            continue;
        }
        let a = dy.atan2(dx).abs() / DEG;
        let fold = if a > 90.0 { 180.0 - a } else { a };
        if !(30.0..=60.0).contains(&fold) {
            continue;
        }
        diag.push(D { l, m: [(s.x1 + s.x2) / 2.0, (s.y1 + s.y2) / 2.0], dir: [dx / l, dy / l] });
    }
    let mut out = vec![];
    let mut seen: Vec<Pt> = vec![];
    for (gi, g) in diag.iter().enumerate() {
        if seen.iter().any(|c| (c[0] - g.m[0]).jhypot(c[1] - g.m[1]) < 3.0) {
            continue;
        }
        let other = diag.iter().enumerate().find(|(hi, h)| *hi != gi && (h.m[0] - g.m[0]).jhypot(h.m[1] - g.m[1]) < 1.5 && (h.l - g.l).abs() < 0.2 * g.l && (h.dir[0] * g.dir[0] + h.dir[1] * g.dir[1]).abs() < 0.35).map(|x| x.1);
        let c = match other {
            Some(o) => [(g.m[0] + o.m[0]) / 2.0, (g.m[1] + o.m[1]) / 2.0],
            None => g.m,
        };
        let r = g.l / 2.0 / 0.98;
        let mut bins = [0u8; 36];
        let (mut pieces, mut len, mut rsum) = (0, 0.0, 0.0);
        for i in lw.index.query(c[0] - r * 1.4, c[1] - r * 1.4, c[0] + r * 1.4, c[1] + r * 1.4) {
            let s = &lw.segs[i];
            if w_of(s) < duct_pen - 0.15 {
                continue;
            }
            let l = (s.x2 - s.x1).jhypot(s.y2 - s.y1);
            if l > 2.5f64.max(0.35 * r) {
                continue;
            }
            let m = [(s.x1 + s.x2) / 2.0 - c[0], (s.y1 + s.y2) / 2.0 - c[1]];
            let rr = m[0].jhypot(m[1]);
            if rr < 0.8 * r || rr > 1.25 * r {
                continue;
            }
            if l > 0.1 && ((m[0] * (s.x2 - s.x1) + m[1] * (s.y2 - s.y1)) / (rr * l)).abs() > 0.5 {
                continue;
            }
            pieces += 1;
            len += l;
            rsum += rr;
            let k = ((((m[1].atan2(m[0]) / DEG) + 360.0) % 360.0) / 10.0).floor() as usize;
            bins[k.min(35)] = 1;
        }
        let cover: u32 = bins.iter().map(|&b| b as u32).sum();
        if pieces < 10 || cover < 30 {
            continue;
        }
        let rr = rsum / pieces as f64;
        let dashed = len < 0.8 * 2.0 * PI * rr;
        seen.push(c);
        out.push(Riser { center: c, r: rr, up: !dashed, sys: if other.is_some() { "SA" } else { "RA" }.into() });
    }
    out
}

/// The symbols at every stretch end, by end key "{index}{a|b}".
pub type SymbolMap = HashMap<String, EndSymbol>;
