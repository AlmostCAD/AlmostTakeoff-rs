//! Air device symbols on a plan (symbols.js), geometry first: a diffuser or grille is drawn as its face to scale - a
//! box of the schedule's face size (24 x 24 at 1/8" = 1'-0" is 18 points) - with an X across it (supply) or one
//! diagonal (return, exhaust, transfer), often a circle for a round neck. No model, no template: boxes of the sizes the
//! schedule names, checked for their diagonals.

use almosttakeoff_model::JsHypot;
use crate::Device;
use almosttakeoff_geom::{coverage, SegIndex};
use almosttakeoff_model::{Pt, Seg};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

fn sign(v: f64) -> i32 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

#[derive(Clone, Copy, Debug)]
struct End {
    h: bool,
    x: f64,
    y: f64,
    d: i32,
}

#[derive(Clone, Copy, Debug)]
struct Corner {
    x: f64,
    y: f64,
}

const C: f64 = 4.0;
fn gk(x: f64, y: f64) -> i64 {
    (x / C).floor() as i64 * 100003 + (y / C).floor() as i64
}

/// A bare box found (before it is read).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxFound {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// Boxes of the given sizes (points; [w, h] pairs, both ways round): two opposite corners where a horizontal and a
/// vertical line end together, one box size apart, and all four sides drawn (pieces on the side's line count
/// together). tol: share of the size a side may be off (0.08); cover: share of each side that must be drawn (0.65).
pub fn find_boxes(segs: &[Seg], sizes: &[[f64; 2]], tol: f64, cover: f64, index: Option<&SegIndex>) -> Vec<BoxFound> {
    let own;
    let idx = match index {
        Some(i) => i,
        None => {
            own = SegIndex::new(segs);
            &own
        }
    };
    let mut ends = vec![];
    for s in segs {
        let (dx, dy) = (s.x2 - s.x1, s.y2 - s.y1);
        if dy.abs() <= 0.2 && dx.abs() >= 0.8 {
            ends.push(End { h: true, x: s.x1, y: s.y1, d: sign(dx) });
            ends.push(End { h: true, x: s.x2, y: s.y2, d: -sign(dx) });
        } else if dx.abs() <= 0.2 && dy.abs() >= 0.8 {
            ends.push(End { h: false, x: s.x1, y: s.y1, d: sign(dy) });
            ends.push(End { h: false, x: s.x2, y: s.y2, d: -sign(dy) });
        }
    }
    let mut grid: HashMap<i64, Vec<End>> = HashMap::new();
    for e in &ends {
        if !e.h {
            grid.entry(gk(e.x, e.y)).or_default().push(*e);
        }
    }
    // quadrant "hd,vd" -> corners, in the order found
    let mut corners: HashMap<(i32, i32), Vec<Corner>> = HashMap::new();
    let mut seen_c = HashSet::new();
    for e in &ends {
        if !e.h {
            continue;
        }
        for ix in -1..=1 {
            for iy in -1..=1 {
                let Some(l) = grid.get(&gk(e.x + ix as f64 * C, e.y + iy as f64 * C)) else { continue };
                for v in l {
                    if (v.x - e.x).abs() > 0.8 || (v.y - e.y).abs() > 0.8 {
                        continue;
                    }
                    let q = (e.d, v.d);
                    let key = (q, js_round(v.x * 4.0) as i64, js_round(e.y * 4.0) as i64);
                    if !seen_c.insert(key) {
                        continue;
                    }
                    corners.entry(q).or_default().push(Corner { x: v.x, y: e.y });
                }
            }
        }
    }
    let cgrid = |list: Option<&Vec<Corner>>| {
        let mut m: HashMap<i64, Vec<Corner>> = HashMap::new();
        for c in list.into_iter().flatten() {
            m.entry(gk(c.x, c.y)).or_default().push(*c);
        }
        m
    };
    let tr = cgrid(corners.get(&(-1, -1)));
    let br = cgrid(corners.get(&(-1, 1)));
    let near = |m: &HashMap<i64, Vec<Corner>>, x: f64, y: f64, tx: f64, ty: f64| {
        let mut out = vec![];
        for ix in -1..=1 {
            for iy in -1..=1 {
                if let Some(l) = m.get(&gk(x + ix as f64 * C, y + iy as f64 * C)) {
                    for c in l {
                        if (c.x - x).abs() <= tx && (c.y - y).abs() <= ty {
                            out.push(*c);
                        }
                    }
                }
            }
        }
        out
    };
    let side = |horiz: bool, at: f64, a0: f64, a1: f64| {
        let ids = if horiz { idx.query(a0 - 0.5, at - 0.5, a1 + 0.5, at + 0.5) } else { idx.query(at - 0.5, a0 - 0.5, at + 0.5, a1 + 0.5) };
        let mut iv = vec![];
        for i in ids {
            let s = &segs[i];
            if horiz {
                if (s.y1 - at).abs() <= 0.5 && (s.y2 - at).abs() <= 0.5 {
                    iv.push([s.x1.min(s.x2), s.x1.max(s.x2)]);
                }
            } else if (s.x1 - at).abs() <= 0.5 && (s.x2 - at).abs() <= 0.5 {
                iv.push([s.y1.min(s.y2), s.y1.max(s.y2)]);
            }
        }
        coverage(&iv, a0, a1)
    };
    let mut want = vec![];
    for &[w, h] in sizes {
        want.push([w, h]);
        if (w - h).abs() > 0.5 {
            want.push([h, w]);
        }
    }
    let mut out = vec![];
    let mut seen = HashSet::new();
    let mut try_box = |x0: f64, y0: f64, x1: f64, y1: f64, out: &mut Vec<BoxFound>| {
        let key = (js_round(x0) as i64, js_round(y0) as i64, js_round(x1) as i64, js_round(y1) as i64);
        if !seen.insert(key) {
            return;
        }
        if side(true, y0, x0, x1) < cover || side(true, y1, x0, x1) < cover || side(false, x0, y0, y1) < cover || side(false, x1, y0, y1) < cover {
            return;
        }
        out.push(BoxFound { x0, y0, x1, y1 });
    };
    let empty = vec![];
    for [w, h] in want {
        let (tw, th) = (0.8f64.max(tol * w), 0.8f64.max(tol * h));
        for c in corners.get(&(1, 1)).unwrap_or(&empty) {
            for o in near(&tr, c.x + w, c.y + h, tw, th) {
                try_box(c.x, c.y, o.x, o.y, &mut out);
            }
        }
        for c in corners.get(&(1, -1)).unwrap_or(&empty) {
            for o in near(&br, c.x + w, c.y - h, tw, th) {
                try_box(c.x, o.y, o.x, c.y, &mut out);
            }
        }
    }
    out
}

fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// What is drawn inside a box: its diagonals ('x' both, 'one' one, 'none'), a round neck (the diameter of the ring of
/// short pieces around its middle, points), and how well it reads as an air device (score 0..1).
pub fn read_box(b: &BoxFound, segs: &[Seg], index: &SegIndex) -> Device {
    let ids = index.query(b.x0 - 0.5, b.y0 - 0.5, b.x1 + 0.5, b.y1 + 0.5);
    let BoxFound { x0, y0, x1, y1 } = *b;
    let (w, h) = (x1 - x0, y1 - y0);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (mut d1, mut d2, mut ring) = (vec![], vec![], vec![]);
    let l1 = w.jhypot(h);
    let inside = |x: f64, y: f64| x >= x0 - 0.6 && x <= x1 + 0.6 && y >= y0 - 0.6 && y <= y1 + 0.6;
    let off1 = |x: f64, y: f64| ((x - x0) * h - (y - y0) * w).abs() / l1;
    let off2 = |x: f64, y: f64| ((x - x0) * -h - (y - y1) * w).abs() / l1;
    let along1 = |x: f64, y: f64| ((x - x0) * w + (y - y0) * h) / (l1 * l1);
    let along2 = |x: f64, y: f64| ((x - x0) * w - (y - y1) * h) / (l1 * l1);
    for i in ids {
        let s = &segs[i];
        if !inside(s.x1, s.y1) || !inside(s.x2, s.y2) {
            continue;
        }
        let slen = (s.x2 - s.x1).jhypot(s.y2 - s.y1);
        if off1(s.x1, s.y1) < 0.8 && off1(s.x2, s.y2) < 0.8 && slen > 0.5 {
            let (a, c) = (along1(s.x1, s.y1), along1(s.x2, s.y2));
            d1.push([a.min(c), a.max(c)]);
        } else if off2(s.x1, s.y1) < 0.8 && off2(s.x2, s.y2) < 0.8 && slen > 0.5 {
            let (a, c) = (along2(s.x1, s.y1), along2(s.x2, s.y2));
            d2.push([a.min(c), a.max(c)]);
        } else if slen <= 3.0 {
            for (px, py) in [(s.x1, s.y1), (s.x2, s.y2)] {
                ring.push(((px - cx).jhypot(py - cy), (py - cy).atan2(px - cx)));
            }
        }
    }
    let (c1, c2) = (coverage(&d1, 0.0, 1.0), coverage(&d2, 0.0, 1.0));
    let diag = if c1 >= 0.3 && c2 >= 0.3 {
        "x"
    } else if c1.max(c2) >= 0.45 && c1.min(c2) < 0.15 {
        "one"
    } else {
        "none"
    };
    let mut neck_pt = None;
    if ring.len() >= 10 {
        let (lo, hi) = (1.2, 0.42 * w.min(h));
        let mut counts = vec![];
        let mut r = lo;
        while r <= hi {
            counts.push((r, ring.iter().filter(|(d, _)| (d - r).abs() <= 0.3).count()));
            r += 0.25;
        }
        let max = counts.iter().map(|c| c.1).max().unwrap_or(0);
        for &(r, n) in &counts {
            if (n as f64) < 8f64.max(0.6 * max as f64) {
                continue;
            }
            let mut nearc: Vec<&(f64, usize)> = counts.iter().filter(|(q, _)| (q - r).abs() <= 0.5).collect();
            nearc.sort_by(|a, b| b.1.cmp(&a.1));
            let near0 = nearc[0].0;
            let pts: Vec<&(f64, f64)> = ring.iter().filter(|(d, _)| (d - near0).abs() <= 0.3).collect();
            let oct: HashSet<i64> = pts.iter().map(|(_, a)| (((a + PI) / (2.0 * PI)) * 8.0).floor() as i64 % 8).collect();
            if oct.len() >= 5 {
                neck_pt = Some(2.0 * (pts.iter().map(|(d, _)| d).sum::<f64>() / pts.len() as f64));
                break;
            }
        }
    }
    let score = match diag {
        "x" => 0.6 + 0.4 * (1f64).min((c1 + c2) / 1.2),
        "one" => 0.5 + 0.5 * c1.max(c2),
        _ => 0.0,
    };
    Device { x0, y0, x1, y1, cx, cy, w, h, diag: diag.into(), c1, c2, neck_pt, score, ..Default::default() }
}

/// A round air device's size to look for: a face (square or round) or a round neck, in points.
#[derive(Clone, Copy, Debug)]
pub struct RoundSize {
    pub dia: f64,
    pub face: bool,
}

/// Round air devices (round 7): an X with a ring round it of a face size the schedule names and a ring inside it (one
/// ring with an X is a round duct turning).
pub fn find_round_devices(segs: &[Seg], sizes_pt: &[RoundSize], index: Option<&SegIndex>) -> Vec<Device> {
    let sizes: Vec<RoundSize> = sizes_pt.iter().filter(|z| z.dia > 2.0).copied().collect();
    if sizes.is_empty() {
        return vec![];
    }
    let own;
    let index = match index {
        Some(i) => i,
        None => {
            own = SegIndex::new(segs);
            &own
        }
    };
    let max_r = 0.62 * sizes.iter().map(|z| z.dia).fold(f64::NEG_INFINITY, f64::max);
    let (mut ups, mut downs) = (vec![], vec![]);
    for s in segs {
        let (dx, dy) = (s.x2 - s.x1, s.y2 - s.y1);
        let l = dx.jhypot(dy);
        if !(1.0..=2.2 * max_r).contains(&l) {
            continue;
        }
        if (dx.abs() - dy.abs()).abs() / l > 0.12 {
            continue;
        }
        if sign(dx) == sign(dy) {
            ups.push(s.clone());
        } else {
            downs.push(s.clone());
        }
    }
    if ups.is_empty() || downs.is_empty() {
        return vec![];
    }
    let near = |s: &Seg, x: f64, y: f64| {
        let (dx, dy) = (s.x2 - s.x1, s.y2 - s.y1);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 { (((x - s.x1) * dx + (y - s.y1) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
        (s.x1 + dx * t - x).jhypot(s.y1 + dy * t - y)
    };
    let far = |s: &Seg, x: f64, y: f64| (s.x1 - x).jhypot(s.y1 - y).max((s.x2 - x).jhypot(s.y2 - y));
    let d_index = SegIndex::new(&downs);
    let mut mids: Vec<Pt> = vec![];
    for u in &ups {
        let (x0, x1, y0, y1) = (u.x1.min(u.x2), u.x1.max(u.x2), u.y1.min(u.y2), u.y1.max(u.y2));
        for i in d_index.query(x0 - max_r, y0 - max_r, x1 + max_r, y1 + max_r) {
            let d = &downs[i];
            let (ax, ay, bx, by) = (u.x2 - u.x1, u.y2 - u.y1, d.x2 - d.x1, d.y2 - d.y1);
            let den = ax * by - ay * bx;
            if den.abs() < 1e-9 {
                continue;
            }
            let t = ((d.x1 - u.x1) * by - (d.y1 - u.y1) * bx) / den;
            let (x, y) = (u.x1 + ax * t, u.y1 + ay * t);
            if near(u, x, y) > 0.45 * max_r || near(d, x, y) > 0.45 * max_r || far(u, x, y) > max_r || far(d, x, y) > max_r {
                continue;
            }
            if !mids.iter().any(|m| (m[0] - x).jhypot(m[1] - y) < 1.5) {
                mids.push([x, y]);
            }
        }
    }
    let strokes: Vec<Seg> = ups.iter().chain(downs.iter()).cloned().collect();
    let s_index = SegIndex::new(&strokes);
    let arms = |m: Pt| {
        let mut ways = HashSet::new();
        for i in s_index.query(m[0] - max_r, m[1] - max_r, m[0] + max_r, m[1] + max_r) {
            let s = &strokes[i];
            let (dx, dy) = (s.x2 - s.x1, s.y2 - s.y1);
            let l = dx.jhypot(dy);
            if ((m[0] - s.x1) * dy - (m[1] - s.y1) * dx).abs() / l > 0.8 {
                continue;
            }
            if near(s, m[0], m[1]) > 0.45 * max_r || far(s, m[0], m[1]) > max_r {
                continue;
            }
            for (px, py) in [(s.x1, s.y1), (s.x2, s.y2)] {
                if (px - m[0]).jhypot(py - m[1]) < 1.0 {
                    continue;
                }
                ways.insert((px > m[0]) as i32 + if py > m[1] { 2 } else { 0 });
            }
        }
        ways.len()
    };
    let mut out = vec![];
    for m in mids {
        let n_arms = arms(m);
        if n_arms < 3 {
            continue;
        }
        let mut ring = vec![];
        for i in index.query(m[0] - max_r - 1.0, m[1] - max_r - 1.0, m[0] + max_r + 1.0, m[1] + max_r + 1.0) {
            let s = &segs[i];
            if (s.x2 - s.x1).jhypot(s.y2 - s.y1) > 3f64.max(0.35 * max_r) {
                continue;
            }
            for (px, py) in [(s.x1, s.y1), (s.x2, s.y2)] {
                let r = (px - m[0]).jhypot(py - m[1]);
                if r < 1.5 || r > max_r + 0.5 {
                    continue;
                }
                ring.push((r, ((((py - m[1]).atan2(px - m[0]) + PI) / (2.0 * PI)) * 8.0).floor() as i64 % 8));
            }
        }
        let mut rings: Vec<f64> = vec![];
        let mut r = 2.0;
        while r <= max_r {
            let pts: Vec<&(f64, i64)> = ring.iter().filter(|(d, _)| (d - r).abs() <= 0.35).collect();
            if pts.len() >= 6 {
                let oct: HashSet<i64> = pts.iter().map(|(_, o)| *o).collect();
                let opposite = (0..4).filter(|o| oct.contains(o) && oct.contains(&(o + 4))).count();
                if oct.len() >= 5 || (oct.len() >= 4 && opposite >= 2) {
                    let mean = pts.iter().map(|(d, _)| d).sum::<f64>() / pts.len() as f64;
                    if !rings.iter().any(|q| (q - mean).abs() < 1.0) {
                        rings.push(mean);
                    }
                }
            }
            r += 0.25;
        }
        if rings.is_empty() {
            continue;
        }
        let mut faces: Vec<(f64, f64)> = rings
            .iter()
            .map(|&r| (r, sizes.iter().filter(|z| z.face).map(|z| (2.0 * r - z.dia).abs() / z.dia).fold(f64::INFINITY, f64::min)))
            .filter(|(_, e)| *e <= 0.12)
            .collect();
        faces.sort_by(|p, q| p.1.total_cmp(&q.1));
        let Some(&face) = faces.first() else { continue };
        if !rings.iter().any(|&r| r < 0.8 * face.0) {
            continue;
        }
        let rr = face.0;
        out.push(Device {
            x0: m[0] - rr,
            y0: m[1] - rr,
            x1: m[0] + rr,
            y1: m[1] + rr,
            cx: m[0],
            cy: m[1],
            w: 2.0 * rr,
            h: 2.0 * rr,
            diag: "x".into(),
            c1: 1.0,
            c2: 1.0,
            neck_pt: None,
            score: 0.6 + 0.1 * n_arms as f64 - 0.5 * face.1,
            round: true,
            ..Default::default()
        });
    }
    out.sort_by(|p, q| q.score.total_cmp(&p.score));
    let mut kept: Vec<Device> = vec![];
    for d in out {
        if !kept.iter().any(|k| (k.cx - d.cx).jhypot(k.cy - d.cy) < 0.5 * k.w.max(d.w)) {
            kept.push(d);
        }
    }
    kept
}

/// Registers and grilles on a duct's side (round 7): a small box against one of the duct's walls, as long along the
/// wall as the register is wide and a few inches deep - no X, no diagonal. Axis-aligned.
pub fn find_wall_grilles(segs: &[Seg], lens_pt: &[f64], ppf: f64, index: Option<&SegIndex>) -> Vec<Device> {
    let mut lens: Vec<f64> = vec![];
    for &l in lens_pt {
        if l > 2.0 {
            let v = js_round(l * 4.0) / 4.0;
            if !lens.contains(&v) {
                lens.push(v);
            }
        }
    }
    if lens.is_empty() || ppf.is_nan() || ppf <= 0.0 {
        return vec![];
    }
    let own;
    let idx = match index {
        Some(i) => i,
        None => {
            own = SegIndex::new(segs);
            &own
        }
    };
    let inch = ppf / 12.0;
    let span = |horiz: bool, s: &Seg| if horiz { [s.x1.min(s.x2), s.x1.max(s.x2)] } else { [s.y1.min(s.y2), s.y1.max(s.y2)] };
    let on_line = |horiz: bool, s: &Seg, at: f64| if horiz { (s.y1 - at).abs() <= 0.6 && (s.y2 - at).abs() <= 0.6 } else { (s.x1 - at).abs() <= 0.6 && (s.x2 - at).abs() <= 0.6 };
    let near = |horiz: bool, at: f64, a0: f64, a1: f64, tol: f64| -> Vec<&Seg> {
        let ids = if horiz { idx.query(a0, at - tol, a1, at + tol) } else { idx.query(at - tol, a0, at + tol, a1) };
        ids.into_iter().map(|i| &segs[i]).collect()
    };
    let covered = |horiz: bool, at: f64, a0: f64, a1: f64| {
        let iv: Vec<[f64; 2]> = near(horiz, at, a0 - 0.5, a1 + 0.5, 0.6).into_iter().filter(|s| on_line(horiz, s, at)).map(|s| span(horiz, s)).collect();
        coverage(&iv, a0, a1)
    };
    let long_line = |horiz: bool, s: &Seg, a0: f64, a1: f64| {
        let [lo, hi] = span(horiz, s);
        let l = a1 - a0;
        hi - lo >= 2.0 * l && lo <= a0 - 0.25 * l && hi >= a1 + 0.25 * l
    };
    let mut out = vec![];
    let mut seen = HashSet::new();
    for s in segs {
        let (dx, dy) = (s.x2 - s.x1, s.y2 - s.y1);
        let horiz = dy.abs() <= 0.3 && dx.abs() > 2.0;
        if !horiz && !(dx.abs() <= 0.3 && dy.abs() > 2.0) {
            continue;
        }
        let [a0, a1] = span(horiz, s);
        let l = a1 - a0;
        if !lens.iter().any(|&q| (l - q).abs() <= 0.75f64.max(0.1 * q)) {
            continue;
        }
        let at = if horiz { (s.y1 + s.y2) / 2.0 } else { (s.x1 + s.x2) / 2.0 };
        if near(horiz, at, a0, a1, 0.6).into_iter().any(|w| on_line(horiz, w, at) && long_line(horiz, w, a0, a1)) {
            continue;
        }
        let (d_lo, d_hi) = (1f64.max(inch), (8.0 * inch).min(0.6 * l));
        let mut walls: Vec<f64> = vec![];
        for w in near(horiz, at, a0, a1, d_hi + 0.6) {
            if if horiz { (w.y2 - w.y1).abs() > 0.3 } else { (w.x2 - w.x1).abs() > 0.3 } {
                continue;
            }
            let wat = if horiz { (w.y1 + w.y2) / 2.0 } else { (w.x1 + w.x2) / 2.0 };
            let d = (wat - at).abs();
            if d >= d_lo && d <= d_hi && long_line(horiz, w, a0, a1) {
                let v = js_round(wat * 4.0) / 4.0;
                if !walls.contains(&v) {
                    walls.push(v);
                }
            }
        }
        for wat in walls {
            let (lo, hi) = (at.min(wat), at.max(wat));
            if covered(!horiz, a0, lo, hi) < 0.65 || covered(!horiz, a1, lo, hi) < 0.65 {
                continue;
            }
            let (x0, y0, x1, y1) = if horiz { (a0, lo, a1, hi) } else { (lo, a0, hi, a1) };
            let key = (js_round(x0) as i64, js_round(y0) as i64, js_round(x1) as i64, js_round(y1) as i64);
            if !seen.insert(key) {
                continue;
            }
            let mid = (a0 + a1) / 2.0;
            out.push(Device {
                x0,
                y0,
                x1,
                y1,
                cx: (x0 + x1) / 2.0,
                cy: (y0 + y1) / 2.0,
                w: x1 - x0,
                h: y1 - y0,
                diag: "none".into(),
                score: 0.55,
                wall: Some(if horiz { [mid, wat] } else { [wat, mid] }),
                ..Default::default()
            });
        }
    }
    out
}

/// Air device symbols in a set of lines: boxes of the face sizes (points) that carry a diagonal; one symbol per place.
pub fn find_air_devices(segs: &[Seg], face_sizes_pt: &[[f64; 2]]) -> Vec<Device> {
    let index = SegIndex::new(segs);
    let mut boxes: Vec<Device> = find_boxes(segs, face_sizes_pt, 0.08, 0.65, Some(&index)).iter().map(|b| read_box(b, segs, &index)).filter(|b| b.diag != "none").collect();
    boxes.sort_by(|a, b| b.score.total_cmp(&a.score).then((b.w * b.h).total_cmp(&(a.w * a.h))));
    let mut kept: Vec<Device> = vec![];
    for b in boxes {
        if kept.iter().any(|k| (k.cx - b.cx).abs() < 0.5 * k.w.min(b.w) && (k.cy - b.cy).abs() < 0.5 * k.h.min(b.h)) {
            continue;
        }
        kept.push(b);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Seg> {
        vec![Seg::new(x0, y0, x1, y0), Seg::new(x1, y0, x1, y1), Seg::new(x1, y1, x0, y1), Seg::new(x0, y1, x0, y0)]
    }

    #[test]
    fn a_face_with_an_x_is_a_supply_device_and_one_diagonal_a_return() {
        let mut segs = rect(100.0, 100.0, 118.0, 118.0);
        segs.push(Seg::new(100.0, 100.0, 118.0, 118.0));
        segs.push(Seg::new(100.0, 118.0, 118.0, 100.0));
        segs.extend(rect(200.0, 100.0, 218.0, 118.0));
        segs.push(Seg::new(200.0, 100.0, 218.0, 118.0));
        // a box of another size is no device
        segs.extend(rect(300.0, 100.0, 330.0, 130.0));
        segs.push(Seg::new(300.0, 100.0, 330.0, 130.0));
        let d = find_air_devices(&segs, &[[18.0, 18.0]]);
        assert_eq!(d.len(), 2);
        let x = d.iter().find(|d| d.cx < 150.0).unwrap();
        let one = d.iter().find(|d| d.cx > 150.0).unwrap();
        assert_eq!(x.diag, "x");
        assert_eq!(one.diag, "one");
        // both drawn whole read fully (symbols.js: an X from 0.6 up, one diagonal from 0.5 up; the diagonal's length
        // worked out as JS's Math.hypot works it out leaves the one-diagonal score an ulp under 1, as in JS)
        assert_eq!(x.score, 1.0);
        assert!((one.score - 1.0).abs() < 1e-12, "{}", one.score);
    }

    #[test]
    fn a_box_with_no_diagonal_is_no_device() {
        let segs = rect(0.0, 0.0, 18.0, 18.0);
        assert!(find_air_devices(&segs, &[[18.0, 18.0]]).is_empty());
        assert_eq!(find_boxes(&segs, &[[18.0, 18.0]], 0.08, 0.65, None).len(), 1, "the box is there");
    }

    #[test]
    fn a_register_on_a_ducts_wall_is_found_by_its_length() {
        // a duct's wall (a long line) and a 10" x 2" box against it (at 9 pt/ft: 7.5 x 1.5 pt)
        let mut segs = vec![Seg::new(0.0, 50.0, 200.0, 50.0)];
        segs.push(Seg::new(100.0, 51.5, 107.5, 51.5));
        segs.push(Seg::new(100.0, 50.0, 100.0, 51.5));
        segs.push(Seg::new(107.5, 50.0, 107.5, 51.5));
        let d = find_wall_grilles(&segs, &[7.5], 9.0, None);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].wall, Some([103.75, 50.0]));
        assert!(find_wall_grilles(&segs, &[20.0], 9.0, None).is_empty(), "not of a listed width");
    }
}
