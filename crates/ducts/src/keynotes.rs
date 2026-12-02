//! Keynotes (keynotes.js): the numbered notes a sheet keys to its plan with hexagon (or circle) tags and arrows - the
//! sheet's KEYNOTES / DRAWING NOTES block, and on the plan the numbered tags and the tips their leaders run to.

use almosttakeoff_model::JsHypot;
use crate::js_round;
use almosttakeoff_geom::{is_dark, SegIndex};
use almosttakeoff_model::{Curve, Line, Path, Pt, Rect, Seg};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::LazyLock;

static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(KEY\s*NOTES|KEYED\s+NOTES|SHEET\s+(KEYED\s+)?NOTES|KEYED\s+SHEET\s+NOTES|(KEYED\s+)?DRAWING\s+NOTES|(KEYED\s+)?PLAN\s+NOTES)\s*:?$").unwrap());
static RING_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\(?(\d{1,2})\)?$").unwrap());
static ENTRY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{1,2})\s+(.+)$").unwrap());

/// The sheet's keynotes, by number (none: empty).
pub fn read_keynotes(lines: &[Line]) -> HashMap<usize, String> {
    let mut out = HashMap::new();
    let Some(hi) = lines.iter().position(|l| HEADER.is_match(l.t.trim())) else { return out };
    let head = &lines[hi];
    let mut col: Vec<Line> = lines.iter().enumerate().filter(|(i, l)| *i != hi && l.cy < head.cy && l.cy > head.cy - 900.0 && l.x0 > head.x0 - 260.0 && l.x0 < head.x1 + 60.0).map(|(_, l)| l.clone()).collect();
    col.sort_by(|a, b| b.cy.total_cmp(&a.cy));
    let mut used: HashSet<usize> = HashSet::new();
    let mut merged: Vec<(usize, Line)> = vec![];
    for (i, l) in col.iter().enumerate() {
        let Some(n) = RING_NUM.captures(l.t.trim()) else {
            merged.push((i, l.clone()));
            continue;
        };
        let size = if l.size != 0.0 { l.size } else { 10.0 };
        let text = col.iter().enumerate().find(|(j, q)| *j != i && !used.contains(j) && (q.cy - l.cy).abs() < 0.6 * size && q.x0 > l.x1 && q.x0 - l.x1 < 6.0 * size);
        match text {
            Some((j, q)) => {
                used.insert(j);
                let mut x = q.clone();
                x.t = format!("{} {}", &n[1], q.t);
                x.x0 = l.x0;
                merged.push((i, x));
            }
            None => merged.push((i, l.clone())),
        }
    }
    let col: Vec<Line> = merged.into_iter().filter(|(i, _)| !used.contains(i)).map(|(_, l)| l).collect();
    let mut cur: Option<(usize, String)> = None;
    let mut last = head.cy;
    let mut num0: Option<f64> = None;
    let sz = |l: &Line| if l.size != 0.0 { l.size } else { 10.0 };
    for l in &col {
        let t = l.t.trim();
        let gap_size = if last == head.cy { sz(l).max(if head.size != 0.0 { head.size } else { 10.0 }) } else { sz(l) };
        if last - l.cy > 3.2 * gap_size {
            break;
        }
        let first = col.first().map(|c| c.size).unwrap_or(l.size);
        if l.size > 1.3 * first && !t.starts_with(|c: char| c.is_ascii_digit()) {
            break;
        }
        if let Some(m) = ENTRY.captures(t).filter(|_| num0.is_none_or(|n| (l.x0 - n).abs() < 6.0)) {
            num0 = Some(l.x0);
            let n: usize = m[1].parse().unwrap();
            cur = Some((n, m[2].to_string()));
            out.insert(n, m[2].to_string());
        } else if let (Some(c), Some(n0)) = (cur.as_mut(), num0) {
            if l.x0 > n0 + 4.0 {
                c.1 = format!("{} {}", c.1, t);
                out.insert(c.0, c.1.clone());
            } else {
                break;
            }
        } else if cur.is_some() {
            break;
        }
        last = l.cy;
    }
    out
}

/// A keynote tag on the plan: its number, where, its size, the tips its leaders run to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KeyedTag {
    pub n: usize,
    pub at: Pt,
    pub r: f64,
    pub tips: Vec<Pt>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub round: bool,
    pub text: Option<String>,
}

fn ring_about(c: Pt, near: &[&Seg], paths: &[Path], curves: &[Curve]) -> Option<(Pt, f64)> {
    let mut pts: Vec<[Pt; 2]> = vec![];
    let mut mids: Vec<Vec<Pt>> = vec![];
    let filled = |p: usize| paths.get(p).is_some_and(|p| p.paint == "f");
    for s in near {
        if filled(s.p) {
            continue;
        }
        let l = (s.x2 - s.x1).jhypot(s.y2 - s.y1);
        if !(0.2..=5.0).contains(&l) {
            continue;
        }
        pts.push([[s.x1, s.y1], [s.x2, s.y2]]);
        mids.push(vec![[(s.x1 + s.x2) / 2.0, (s.y1 + s.y2) / 2.0]]);
    }
    for k in curves {
        let q = k.q;
        if filled(k.p) || (q[0] - c[0]).jhypot(q[1] - c[1]) > 18.0 {
            continue;
        }
        pts.push([[q[0], q[1]], [q[6], q[7]]]);
        let at = |t: f64| {
            let (a, b, d, e) = ((1.0 - t).powi(3), 3.0 * (1.0 - t).powi(2) * t, 3.0 * (1.0 - t) * t * t, t.powi(3));
            [a * q[0] + b * q[2] + d * q[4] + e * q[6], a * q[1] + b * q[3] + d * q[5] + e * q[7]]
        };
        mids.push(vec![at(0.25), at(0.5), at(0.75)]);
    }
    let lens: Vec<f64> = pts.iter().map(|[a, b]| (b[0] - a[0]).jhypot(b[1] - a[1])).collect();
    if pts.len() < 4 {
        return None;
    }
    let mut best: Option<(Pt, f64, f64)> = None;
    let mut dx = -3.0;
    while dx <= 3.001 {
        let mut dy = -3.0;
        while dy <= 3.001 {
            let o = [c[0] + dx, c[1] + dy];
            let mut hist: Vec<(f64, f64)> = vec![];
            for (i, [a, b]) in pts.iter().enumerate() {
                let (d1, d2) = ((a[0] - o[0]).jhypot(a[1] - o[1]), (b[0] - o[0]).jhypot(b[1] - o[1]));
                if (d1 - d2).abs() > 1.0 {
                    continue;
                }
                let d = js_round(d1 + d2) / 2.0;
                if (5.0..=13.0).contains(&d) {
                    match hist.iter_mut().find(|h| h.0 == d) {
                        Some(h) => h.1 += lens[i],
                        None => hist.push((d, lens[i])),
                    }
                }
            }
            let get = |d: f64| hist.iter().find(|h| h.0 == d).map(|h| h.1).unwrap_or(0.0);
            for &(d, n) in &hist {
                let near2 = get(d - 0.5) + n + get(d + 0.5);
                if best.is_none_or(|b| near2 > b.2) {
                    best = Some((o, d, near2));
                }
            }
            dy += 0.25;
        }
        dx += 0.25;
    }
    let (bo, br, _) = best?;
    let on = |p: Pt| ((p[0] - bo[0]).jhypot(p[1] - bo[1]) - br).abs() <= 0.8f64.max(0.1 * br);
    let keep: Vec<(&[Pt; 2], &Vec<Pt>)> = pts.iter().zip(mids.iter()).filter(|(e, m)| e.iter().all(|p| on(*p)) && m.iter().all(|p| on(*p))).collect();
    if keep.len() < 4 {
        return None;
    }
    let all: Vec<Pt> = keep.iter().flat_map(|(e, _)| e.iter().copied()).collect();
    let o = [all.iter().map(|p| p[0]).sum::<f64>() / all.len() as f64, all.iter().map(|p| p[1]).sum::<f64>() / all.len() as f64];
    let r = all.iter().map(|p| (p[0] - o[0]).jhypot(p[1] - o[1])).sum::<f64>() / all.len() as f64;
    if !(5.0..=13.0).contains(&r) {
        return None;
    }
    let mut bins = HashSet::new();
    for (e, m) in &keep {
        for p in m.iter().chain(e.iter()) {
            bins.insert(((((p[1] - o[1]).atan2(p[0] - o[0]) * 180.0 / PI + 360.0) % 360.0) / 30.0).floor() as i64 % 12);
        }
    }
    if bins.len() < 11 {
        return None;
    }
    let across = near.iter().any(|s| {
        let l = (s.x2 - s.x1).jhypot(s.y2 - s.y1);
        if l < 1.4 * r {
            return false;
        }
        let t = (((o[0] - s.x1) * (s.x2 - s.x1) + (o[1] - s.y1) * (s.y2 - s.y1)) / (l * l)).clamp(0.0, 1.0);
        (s.x1 + t * (s.x2 - s.x1) - o[0]).jhypot(s.y1 + t * (s.y2 - s.y1) - o[1]) < 1.0
    });
    (!across).then_some((o, r))
}

fn ek(x: f64, y: f64) -> (i64, i64) {
    (js_round(x) as i64, js_round(y) as i64)
}

/// The keynote tags on a plan view: a number in a hexagon or a circle, and the tips of the arrows its leaders run to.
pub fn keyed_tags(lines: &[Line], segs: &[Seg], index: &SegIndex, paths: &[Path], curves: &[Curve], region: Rect) -> Vec<KeyedTag> {
    let in_r = |x: f64, y: f64| x >= region[0] && x <= region[2] && y >= region[1] && y <= region[3];
    let mut out: Vec<KeyedTag> = vec![];
    for (li, l) in lines.iter().enumerate() {
        let Some(tm) = RING_NUM.captures(l.t.trim()) else { continue };
        if !in_r(l.cx, l.cy) {
            continue;
        }
        let n: usize = tm[1].parse().unwrap();
        let c = [l.cx, l.cy];
        let near: Vec<&Seg> = index.query(c[0] - 18.0, c[1] - 18.0, c[0] + 18.0, c[1] + 18.0).into_iter().map(|i| &segs[i]).collect();
        let sides: Vec<&&Seg> = near
            .iter()
            .filter(|s| {
                let l = (s.x2 - s.x1).jhypot(s.y2 - s.y1);
                let (d1, d2) = ((s.x1 - c[0]).jhypot(s.y1 - c[1]), (s.x2 - c[0]).jhypot(s.y2 - c[1]));
                l > 3.0 && l < 16.0 && d1 > 4.0 && d1 < 16.0 && d2 > 4.0 && d2 < 16.0 && (d1 - d2).abs() < 0.25 * d1.max(d2)
            })
            .collect();
        let ang: Vec<f64> = sides.iter().map(|s| ((s.y2 - s.y1).atan2(s.x2 - s.x1) * 180.0 / PI + 180.0) % 180.0).collect();
        let dirs: HashSet<i64> = ang.iter().map(|a| (js_round(a / 5.0) * 5.0) as i64 % 180).collect();
        let lens: Vec<f64> = sides.iter().map(|s| (s.x2 - s.x1).jhypot(s.y2 - s.y1)).collect();
        let mut groups: Vec<f64> = vec![];
        for &a in &ang {
            if !groups.iter().any(|g| (g - a).abs().min(180.0 - (g - a).abs()) < 6.0) {
                groups.push(a);
            }
        }
        let sep = |g: f64, h: f64| (g - h).abs().min(180.0 - (g - h).abs());
        let sixty = groups.len() == 3 && groups.iter().enumerate().all(|(i, g)| groups.iter().enumerate().all(|(j, h)| i == j || (sep(*g, *h) - 60.0).abs() < 6.0));
        let maxl = lens.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let minl = lens.iter().cloned().fold(f64::INFINITY, f64::min);
        if sides.len() < 5 || sides.len() > 8 || !sixty || maxl > 1.35 * minl || dirs.is_empty() {
            let size = if l.size != 0.0 { l.size } else { 10.0 };
            let listed = lines.iter().enumerate().any(|(qi, q)| qi != li && (q.cy - l.cy).abs() < 0.6 * size && q.x0 > l.cx && q.x0 - l.cx < 3.0 * size && q.t.trim().chars().count() > 15);
            let ring = if listed { None } else { ring_about(c, &near, paths, curves) };
            if let Some((at, r)) = ring {
                out.push(KeyedTag { n, at, r, tips: vec![], round: true, text: None });
            }
            continue;
        }
        let r = sides.iter().map(|s| (s.x1 - c[0]).jhypot(s.y1 - c[1]) + (s.x2 - c[0]).jhypot(s.y2 - c[1])).sum::<f64>() / (2.0 * sides.len() as f64);
        out.push(KeyedTag { n, at: c, r, tips: vec![], round: false, text: None });
    }
    if out.is_empty() {
        return out;
    }
    // the arrowheads: small filled shapes of three or four corners
    let mut heads: Vec<(Pt, Vec<Pt>)> = vec![];
    let mut by_path: Vec<(usize, Vec<&Seg>)> = vec![];
    for s in segs {
        match by_path.iter_mut().find(|e| e.0 == s.p) {
            Some(e) => e.1.push(s),
            None => by_path.push((s.p, vec![s])),
        }
    }
    for (pi, ss) in &by_path {
        let Some(p) = paths.get(*pi) else { continue };
        if (p.paint != "f" && p.paint != "b") || ss.len() < 3 || ss.len() > 4 {
            continue;
        }
        let vs: Vec<Pt> = ss.iter().map(|s| [s.x1, s.y1]).collect();
        let (xs, ys): (Vec<f64>, Vec<f64>) = vs.iter().map(|v| (v[0], v[1])).unzip();
        let mx = |v: &[f64]| v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let mn = |v: &[f64]| v.iter().cloned().fold(f64::INFINITY, f64::min);
        let size = (mx(&xs) - mn(&xs)).max(mx(&ys) - mn(&ys));
        if !(3.0..=22.0).contains(&size) || !in_r(xs[0], ys[0]) {
            continue;
        }
        let far: Vec<f64> = vs.iter().map(|v| vs.iter().map(|w| (v[0] - w[0]).jhypot(v[1] - w[1])).sum()).collect();
        let fm = mx(&far);
        let k = far.iter().position(|f| *f == fm).unwrap();
        heads.push((vs[k], vs.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, v)| *v).collect()));
    }
    let mut ends: HashMap<(i64, i64), Vec<Pt>> = HashMap::new();
    for s in segs {
        if (s.x2 - s.x1).jhypot(s.y2 - s.y1) < 0.5 {
            continue;
        }
        for (a, b) in [([s.x1, s.y1], [s.x2, s.y2]), ([s.x2, s.y2], [s.x1, s.y1])] {
            for dx in -1..=1 {
                for dy in -1..=1 {
                    ends.entry(ek(a[0] + dx as f64, a[1] + dy as f64)).or_default().push(b);
                }
            }
        }
    }
    let radial = |o: &KeyedTag, at: Pt, outp: Pt| {
        let (u, v) = ([at[0] - o.at[0], at[1] - o.at[1]], [outp[0] - at[0], outp[1] - at[1]]);
        let (lu, lv) = (u[0].jhypot(u[1]), v[0].jhypot(v[1]));
        lu > 0.5 && lv > 0.5 && (lu - o.r).abs() <= 2.0 && (u[0] * v[0] + u[1] * v[1]) / (lu * lv) > 0.7
    };
    for (tip, base) in &heads {
        let start = [base.iter().map(|v| v[0]).sum::<f64>() / base.len() as f64, base.iter().map(|v| v[1]).sum::<f64>() / base.len() as f64];
        let mut hit: Option<usize> = None;
        for (p0, prev0) in [(start, *tip), (*tip, start)] {
            let (mut p, mut prev) = (p0, prev0);
            for _ in 0..6 {
                if hit.is_some() {
                    break;
                }
                let mut cands: Vec<Pt> = ends.get(&ek(p[0], p[1])).cloned().unwrap_or_default().into_iter().filter(|q| (q[0] - prev[0]).jhypot(q[1] - prev[1]) > 0.5 && (q[0] - p[0]).jhypot(q[1] - p[1]) > 0.5).filter(|q| !base.iter().any(|b| (q[0] - b[0]).jhypot(q[1] - b[1]) < 1.0)).collect();
                cands.sort_by(|a, b| (b[0] - p[0]).jhypot(b[1] - p[1]).total_cmp(&(a[0] - p[0]).jhypot(a[1] - p[1])));
                if cands.is_empty() {
                    break;
                }
                let is_hit = |q: Pt| out.iter().position(|o| (q[0] - o.at[0]).jhypot(q[1] - o.at[1]) <= o.r + 3.0 && (!o.round || radial(o, q, p)));
                let reach = cands.iter().copied().find(|q| is_hit(*q).is_some());
                let next = reach.unwrap_or(cands[0]);
                hit = is_hit(next);
                prev = p;
                p = next;
            }
            if hit.is_some() {
                break;
            }
        }
        if let Some(h) = hit {
            out[h].tips.push(*tip);
        }
    }
    for oi in 0..out.len() {
        if !out[oi].tips.is_empty() {
            continue;
        }
        let o = out[oi].clone();
        for i in index.query(o.at[0] - o.r - 3.0, o.at[1] - o.r - 3.0, o.at[0] + o.r + 3.0, o.at[1] + o.r + 3.0) {
            let s = &segs[i];
            let (d1, d2) = ((s.x1 - o.at[0]).jhypot(s.y1 - o.at[1]), (s.x2 - o.at[0]).jhypot(s.y2 - o.at[1]));
            let (a, b) = if d1 < d2 { ([s.x1, s.y1], [s.x2, s.y2]) } else { ([s.x2, s.y2], [s.x1, s.y1]) };
            let (da, db) = (d1.min(d2), d1.max(d2));
            if da < o.r - 2.0 || da > o.r + 2.5 || db < o.r + 6.0 || (b[0] - a[0]).jhypot(b[1] - a[1]) < 5.0 {
                continue;
            }
            let path = paths.get(s.p);
            if path.map(|p| p.w).unwrap_or(0.0) > 1.0 || !is_dark(path.map(|p| p.color.as_str()).unwrap_or("#000000")) {
                continue;
            }
            if o.round {
                continue;
            }
            if out.iter().enumerate().any(|(qi, q)| qi != oi && (b[0] - q.at[0]).jhypot(b[1] - q.at[1]) <= q.r + 3.0) {
                continue;
            }
            let (mut prev, mut p) = (a, b);
            for _ in 0..5 {
                let next = ends.get(&ek(p[0], p[1])).cloned().unwrap_or_default().into_iter().filter(|q| (q[0] - prev[0]).jhypot(q[1] - prev[1]) > 0.5 && (q[0] - p[0]).jhypot(q[1] - p[1]) > 0.5).find(|q| {
                    let (u, v) = ([p[0] - prev[0], p[1] - prev[1]], [q[0] - p[0], q[1] - p[1]]);
                    (u[0] * v[0] + u[1] * v[1]) / (u[0].jhypot(u[1]) * v[0].jhypot(v[1])) > 0.3
                });
                let Some(nx) = next else { break };
                prev = p;
                p = nx;
            }
            if !out[oi].tips.iter().any(|t| (t[0] - p[0]).jhypot(t[1] - p[1]) < 2.0) {
                out[oi].tips.push(p);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(t: &str, x0: f64, cy: f64) -> Line {
        Line { t: t.into(), x0, x1: x0 + 6.0 * t.len() as f64, cx: x0 + 3.0 * t.len() as f64, y0: cy - 4.0, y1: cy + 4.0, cy, size: 8.0, ..Default::default() }
    }

    #[test]
    fn a_keynotes_block_reads_its_entries_and_their_continuations() {
        let lines = vec![line("KEYNOTES:", 100.0, 500.0), line("1 RUN 6\" DUCT UP", 100.0, 488.0), line("THROUGH THE ROOF.", 112.0, 478.0), line("2 PROVIDE ACCESS DOOR.", 100.0, 468.0), line("FAR AWAY TEXT", 100.0, 100.0)];
        let k = read_keynotes(&lines);
        assert_eq!(k.get(&1).map(String::as_str), Some("RUN 6\" DUCT UP THROUGH THE ROOF."));
        assert_eq!(k.get(&2).map(String::as_str), Some("PROVIDE ACCESS DOOR."));
        assert_eq!(k.len(), 2);
        assert!(read_keynotes(&lines[1..]).is_empty(), "no header, no keynotes");
    }

    #[test]
    fn a_number_in_a_hexagon_is_a_keynote_tag_with_its_leader() {
        let c = [200.0, 200.0];
        let r = 8.0;
        let mut segs = vec![];
        for k in 0..6 {
            let (a0, a1) = ((k as f64) * PI / 3.0, ((k + 1) as f64) * PI / 3.0);
            segs.push(Seg::with_path(c[0] + r * a0.cos(), c[1] + r * a0.sin(), c[0] + r * a1.cos(), c[1] + r * a1.sin(), 0));
        }
        segs.push(Seg::with_path(c[0] + r, c[1], c[0] + 40.0, c[1], 1));
        let paths = vec![Path { w: 0.5, ..Default::default() }, Path { w: 0.5, ..Default::default() }];
        let ix = SegIndex::new(&segs);
        let mut l = line("3", 197.0, 200.0);
        l.cx = 200.0;
        let k = keyed_tags(&[l], &segs, &ix, &paths, &[], [0.0, 0.0, 400.0, 400.0]);
        assert_eq!(k.len(), 1);
        assert_eq!(k[0].n, 3);
        assert!(!k[0].round);
        assert_eq!(k[0].tips, vec![[240.0, 200.0]]);
    }
}
