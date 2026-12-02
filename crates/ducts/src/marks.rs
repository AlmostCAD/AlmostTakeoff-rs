//! Dampers and access panels on a plan's ducts (marks.js): fire / smoke dampers (a hollow triangle on a line across
//! the duct, its word beside it), volume dampers (a hooked line across a duct), their words (VD, BDD, MOD), a coil's or
//! a heater's tag, access panels (their words and leaders). Symbol sizes are those drawn at 1/8" = 1'-0", scaled by
//! ptPerFt / 9. Also: whether the notes ask for a volume damper in every runout.

use almosttakeoff_model::JsHypot;
use crate::ducts::{leader_of_label, TraceOpts};
use crate::{js_round, Linework, Stretch, DEG};
use almosttakeoff_geom::{dist_to_seg, is_dark, SegIndex};
use almosttakeoff_model::{Page, Pg, Pt, Rect, Seg};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

static FD_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(FD|F\.D\.?|FSD|F\.S\.D\.?|FS|SD|S\.D\.?)$").unwrap());
static VD_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(VD|MVD|OBD|BDD)$").unwrap());
static MD_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(MOD|M\.O\.D\.?|MD|M\.D\.?)$").unwrap());
static AP_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(AP|AD|A\.P\.?|A\.D\.?)$").unwrap());
static HC_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(HC|DHC|RHC|HWC)-?\d{1,3}[A-Z]?$").unwrap());
static EDH_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^EDH-?\d{1,3}[A-Z]?$").unwrap());
static FSD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(FSD|F\.S\.D\.?|FS)$").unwrap());
static SDW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(SD|S\.D\.?)$").unwrap());
static DOOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(DOOR|PANEL)S?$").unwrap());
static WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

fn fire_kind(t: Option<&str>) -> &'static str {
    match t {
        Some(t) if FSD.is_match(t) => "fsd",
        Some(t) if SDW.is_match(t) => "sd",
        _ => "fd",
    }
}

/// A damper, access panel or coil found on a duct.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Mark {
    /// 'fd', 'sd', 'fsd', 'vd', 'bdd', 'md', 'ap', 'hc', 'edh'.
    pub kind: String,
    pub at: Pt,
    /// The stretch's id.
    pub stretch: String,
    /// 'label' or 'symbol'.
    pub how: String,
    /// 'confirmed' or 'review'.
    pub conf: String,
    pub text: String,
    #[serde(skip)]
    u: f64,
    #[serde(skip)]
    p: usize,
}

#[derive(Clone, Debug)]
struct PenSeg {
    s: Seg,
    l: f64,
    ux: f64,
    uy: f64,
}

fn pen_segs(pg: &Pg, segs: &[Seg]) -> Vec<PenSeg> {
    let ok: Vec<bool> = pg.paths.iter().map(|p| (p.paint == "s" || p.paint == "b") && !p.dash && p.w >= 0.5 && p.w <= 1.05 && is_dark(&p.color)).collect();
    let mut out = vec![];
    for s in segs {
        if !ok.get(s.p).copied().unwrap_or(false) {
            continue;
        }
        let l = (s.x2 - s.x1).jhypot(s.y2 - s.y1);
        if l < 1.0 {
            continue;
        }
        out.push(PenSeg { s: s.clone(), l, ux: (s.x2 - s.x1) / l, uy: (s.y2 - s.y1) / l });
    }
    out
}

fn near(x: f64, y: f64, px: f64, py: f64, tol: f64) -> bool {
    (x - px).abs() <= tol && (y - py).abs() <= tol
}

/// A hollow triangle.
#[derive(Clone, Debug)]
pub struct Triangle {
    pub v: [Pt; 3],
    pub c: Pt,
    pub side: f64,
}

fn find_triangles(pen: &[PenSeg], idx: &SegIndex, side: f64) -> Vec<Triangle> {
    let (lo, hi, tol) = (0.8 * side, 1.25 * side, 0.45);
    let mut keys: Vec<(i64, i64)> = vec![];
    let mut found: HashMap<(i64, i64), Triangle> = HashMap::new();
    for (ai, a) in pen.iter().enumerate() {
        if a.l < lo || a.l > hi {
            continue;
        }
        for (vx, vy, px, py) in [(a.s.x1, a.s.y1, a.s.x2, a.s.y2), (a.s.x2, a.s.y2, a.s.x1, a.s.y1)] {
            for bi in idx.query(vx - tol, vy - tol, vx + tol, vy + tol) {
                let b = &pen[bi];
                if bi == ai || b.l < lo || b.l > hi || (b.l - a.l).abs() > 0.12 * a.l + 0.3 {
                    continue;
                }
                let (qx, qy) = if near(b.s.x1, b.s.y1, vx, vy, tol) {
                    (b.s.x2, b.s.y2)
                } else if near(b.s.x2, b.s.y2, vx, vy, tol) {
                    (b.s.x1, b.s.y1)
                } else {
                    continue;
                };
                if ((qx - px).jhypot(qy - py) - a.l).abs() > 0.12 * a.l + 0.3 {
                    continue;
                }
                let mut closed = false;
                for ci in idx.query(px.min(qx) - tol, py.min(qy) - tol, px.max(qx) + tol, py.max(qy) + tol) {
                    if ci == ai || ci == bi {
                        continue;
                    }
                    let c = &pen[ci].s;
                    if (near(c.x1, c.y1, px, py, tol) && near(c.x2, c.y2, qx, qy, tol)) || (near(c.x2, c.y2, px, py, tol) && near(c.x1, c.y1, qx, qy, tol)) {
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    continue;
                }
                let c = [(vx + px + qx) / 3.0, (vy + py + qy) / 3.0];
                let key = (js_round(c[0]) as i64, js_round(c[1]) as i64);
                if let std::collections::hash_map::Entry::Vacant(e) = found.entry(key) {
                    keys.push(key);
                    e.insert(Triangle { v: [[vx, vy], [px, py], [qx, qy]], c, side: a.l });
                }
            }
        }
    }
    keys.into_iter().map(|k| found.remove(&k).unwrap()).collect()
}

fn triangle_line(tri: &Triangle, pen: &[PenSeg], idx: &SegIndex, side: f64) -> Option<(Pt, Pt)> {
    let mut best: Option<(Pt, Pt, f64)> = None;
    for v in tri.v {
        let (ax, ay) = (v[0] - tri.c[0], v[1] - tri.c[1]);
        let al = ax.jhypot(ay);
        let u = [ax / al, ay / al];
        for gi in idx.query(v[0] - 0.6, v[1] - 0.6, v[0] + 0.6, v[1] + 0.6) {
            let g = &pen[gi];
            if (g.ux * u[1] - g.uy * u[0]).abs() > (12.0 * DEG).sin() {
                continue;
            }
            if dist_to_seg(v[0], v[1], &g.s) > 0.5 {
                continue;
            }
            let t1 = (g.s.x1 - v[0]) * u[0] + (g.s.y1 - v[1]) * u[1];
            let t2 = (g.s.x2 - v[0]) * u[0] + (g.s.y2 - v[1]) * u[1];
            if t1.min(t2) < -0.6 {
                continue;
            }
            let mut tmax = t1.max(t2);
            for _ in 0..4 {
                let (ex, ey) = (v[0] + u[0] * tmax, v[1] + u[1] * tmax);
                let mut nxt = None;
                for hi in idx.query(ex - 0.5, ey - 0.5, ex + 0.5, ey + 0.5) {
                    let h = &pen[hi];
                    if hi == gi || (h.ux * u[1] - h.uy * u[0]).abs() > (4.0 * DEG).sin() {
                        continue;
                    }
                    let s1 = (h.s.x1 - v[0]) * u[0] + (h.s.y1 - v[1]) * u[1];
                    let s2 = (h.s.x2 - v[0]) * u[0] + (h.s.y2 - v[1]) * u[1];
                    let far = s1.max(s2);
                    if far > tmax + 0.3 && s1.min(s2) <= tmax + 0.5 && dist_to_seg(ex, ey, &h.s) < 0.5 {
                        nxt = Some(far);
                        break;
                    }
                }
                let Some(n) = nxt else { break };
                tmax = n;
            }
            if tmax >= 2.5 * (side / 6.0) && best.is_none_or(|b| tmax > b.2) {
                best = Some((v, [v[0] + u[0] * tmax, v[1] + u[1] * tmax], tmax));
            }
        }
    }
    best.map(|b| (b.0, b.1))
}

struct P {
    id: String,
    a: Pt,
    l: f64,
    ex: f64,
    ey: f64,
    w: f64,
}

fn prep(stretches: &[Stretch]) -> Vec<P> {
    stretches
        .iter()
        .enumerate()
        .map(|(i, st)| {
            let (dx, dy) = (st.b[0] - st.a[0], st.b[1] - st.a[1]);
            let l = dx.jhypot(dy);
            P { id: if st.id.is_empty() { format!("s{}", i + 1) } else { st.id.clone() }, a: st.a, l, ex: if l != 0.0 { dx / l } else { 1.0 }, ey: if l != 0.0 { dy / l } else { 0.0 }, w: st.d_pt }
        })
        .collect()
}

struct Hit {
    p: usize,
    u: f64,
    t: f64,
    pt: Pt,
}

fn crossing(ps: &[P], pi: usize, p: Pt, q: Pt) -> Option<Hit> {
    let pp = &ps[pi];
    let (min_sin, reach) = ((60.0 * DEG).sin(), 1.5);
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let lg = dx.jhypot(dy);
    if lg == 0.0 || pp.l == 0.0 {
        return None;
    }
    let (dux, duy) = (dx / lg, dy / lg);
    let cross = dux * pp.ey - duy * pp.ex;
    if cross.abs() < min_sin {
        return None;
    }
    let (rx, ry) = (pp.a[0] - p[0], pp.a[1] - p[1]);
    let t = (rx * pp.ey - ry * pp.ex) / cross;
    let u = (rx * duy - ry * dux) / cross;
    if u < -1.0 || u > pp.l + 1.0 {
        return None;
    }
    let half = pp.w / 2.0 / cross.abs();
    if t - half < -reach || t + half > lg + reach {
        return None;
    }
    let uu = u.clamp(0.0, pp.l);
    Some(Hit { p: pi, u: uu, t, pt: [pp.a[0] + pp.ex * uu, pp.a[1] + pp.ey * uu] })
}

fn nearest_stretch(ps: &[P], x: f64, y: f64, reach: f64) -> Option<Hit> {
    let mut best: Option<(Hit, f64)> = None;
    for (pi, p) in ps.iter().enumerate() {
        let u = ((x - p.a[0]) * p.ex + (y - p.a[1]) * p.ey).clamp(0.0, p.l);
        let pt = [p.a[0] + p.ex * u, p.a[1] + p.ey * u];
        let d = (x - pt[0]).jhypot(y - pt[1]);
        if d <= reach + p.w / 2.0 && best.as_ref().is_none_or(|b| d < b.1) {
            best = Some((Hit { p: pi, u, t: 0.0, pt }, d));
        }
    }
    best.map(|b| b.0)
}

fn upper(t: &str) -> String {
    WS.replace_all(&t.to_uppercase(), " ").trim().to_string()
}

struct MarkWord {
    kind: &'static str,
    text: String,
    x: f64,
    y: f64,
    bx: Rect,
    ang: f64,
}

fn mark_words(page: &Page, region: Rect) -> Vec<MarkWord> {
    let in_r = |cx: f64, cy: f64| cx >= region[0] && cx <= region[2] && cy >= region[1] && cy <= region[3];
    let mut out = vec![];
    for w in &page.words {
        if !in_r(w.cx, w.cy) {
            continue;
        }
        let t = upper(&w.t);
        let kind = if FD_WORD.is_match(&t) {
            Some("fd")
        } else if VD_WORD.is_match(&t) {
            Some(if t == "BDD" { "bdd" } else { "vd" })
        } else if MD_WORD.is_match(&t) {
            Some("md")
        } else if AP_WORD.is_match(&t) {
            Some("ap")
        } else if HC_WORD.is_match(&t) {
            Some("hc")
        } else if EDH_WORD.is_match(&t) {
            Some("edh")
        } else {
            None
        };
        if let Some(kind) = kind {
            out.push(MarkWord { kind, text: t, x: w.cx, y: w.cy, bx: w.bbox(), ang: w.ang });
        }
    }
    for l in &page.lines {
        let ws: Vec<&almosttakeoff_model::Word> = page.words_of(l).collect();
        for i in 0..ws.len().saturating_sub(1) {
            if upper(&ws[i].t) != "ACCESS" || !DOOR.is_match(&upper(&ws[i + 1].t)) {
                continue;
            }
            let (a, b) = (ws[i], ws[i + 1]);
            let bx = [a.x0.min(b.x0), a.y0.min(b.y0), a.x1.max(b.x1), a.y1.max(b.y1)];
            let (cx, cy) = ((bx[0] + bx[2]) / 2.0, (bx[1] + bx[3]) / 2.0);
            if !in_r(cx, cy) {
                continue;
            }
            out.push(MarkWord { kind: "ap", text: format!("ACCESS {}", upper(&b.t)), x: cx, y: cy, bx, ang: l.ang });
        }
    }
    out
}

fn find_vd_lines(pen: &[PenSeg], idx: &SegIndex, ps: &[P], s: f64, tri_verts: &[Pt]) -> Vec<Hit> {
    let mut out = vec![];
    let cell = 24.0;
    let mut grid: HashMap<i64, Vec<usize>> = HashMap::new();
    for (pi, p) in ps.iter().enumerate() {
        let b = [p.a[0] + p.ex * p.l, p.a[1] + p.ey * p.l];
        let (x0, x1) = (p.a[0].min(b[0]) - p.w - 6.0, p.a[0].max(b[0]) + p.w + 6.0);
        let (y0, y1) = (p.a[1].min(b[1]) - p.w - 6.0, p.a[1].max(b[1]) + p.w + 6.0);
        for gx in (x0 / cell).floor() as i64..=(x1 / cell).floor() as i64 {
            for gy in (y0 / cell).floor() as i64..=(y1 / cell).floor() as i64 {
                grid.entry(gx * 100003 + gy).or_default().push(pi);
            }
        }
    }
    let near_tri = |x: f64, y: f64| tri_verts.iter().any(|t| (t[0] - x).abs() < 0.8 && (t[1] - y).abs() < 0.8);
    for (gi, g) in pen.iter().enumerate() {
        if g.l < 3.0 * s || g.l > 80.0 * s {
            continue;
        }
        let (mx, my) = ((g.s.x1 + g.s.x2) / 2.0, (g.s.y1 + g.s.y2) / 2.0);
        let Some(cands) = grid.get(&((mx / cell).floor() as i64 * 100003 + (my / cell).floor() as i64)) else { continue };
        for &pi in cands {
            let p = &ps[pi];
            if p.w == 0.0 {
                continue;
            }
            let over = g.l - p.w;
            if over < 3.0 * s || over > 12.0 * s {
                continue;
            }
            let cross = g.ux * p.ey - g.uy * p.ex;
            if cross.abs() < (80.0 * DEG).sin() {
                continue;
            }
            let lat = (mx - p.a[0]) * -p.ey + (my - p.a[1]) * p.ex;
            let u = (mx - p.a[0]) * p.ex + (my - p.a[1]) * p.ey;
            if lat.abs() > 1.5 || u < -1.5 || u > p.l + 1.5 {
                continue;
            }
            if near_tri(g.s.x1, g.s.y1) || near_tri(g.s.x2, g.s.y2) {
                continue;
            }
            let mut hooked = false;
            for (ex, ey) in [(g.s.x1, g.s.y1), (g.s.x2, g.s.y2)] {
                for hi in idx.query(ex - 0.45, ey - 0.45, ex + 0.45, ey + 0.45) {
                    let h = &pen[hi];
                    if hi == gi || h.l < 1.7 * s || h.l > 2.9 * s {
                        continue;
                    }
                    if (h.ux * g.ux + h.uy * g.uy).abs() > (10.0 * DEG).sin() {
                        continue;
                    }
                    if near(h.s.x1, h.s.y1, ex, ey, 0.45) || near(h.s.x2, h.s.y2, ex, ey, 0.45) {
                        hooked = true;
                        break;
                    }
                }
                if hooked {
                    break;
                }
            }
            if hooked {
                let uu = u.clamp(0.0, p.l);
                out.push(Hit { p: pi, u: uu, t: 0.0, pt: [p.a[0] + p.ex * uu, p.a[1] + p.ey * uu] });
            }
        }
    }
    out
}

/// Reads the dampers and access panels of one plan view. segs: the view's drawn lines (readPlan's).
pub fn read_marks(page: &Page, segs: &[Seg], region: Rect, pt_per_ft: f64, stretches: &[Stretch]) -> Vec<Mark> {
    if pt_per_ft == 0.0 || stretches.is_empty() {
        return vec![];
    }
    let pg = &page.pg;
    let s = pt_per_ft / 9.0;
    let ps = prep(stretches);
    let pen = pen_segs(pg, segs);
    let pen_plain: Vec<Seg> = pen.iter().map(|g| g.s.clone()).collect();
    let idx = SegIndex::new(&pen_plain);
    let in_r = |p: Pt| p[0] >= region[0] && p[0] <= region[2] && p[1] >= region[1] && p[1] <= region[3];
    let words = mark_words(page, region);
    let mut marks: Vec<Mark> = vec![];
    let add = |marks: &mut Vec<Mark>, kind: &str, hit: &Hit, how: &str, conf: &str, text: &str| {
        marks.push(Mark { kind: kind.into(), at: hit.pt, stretch: ps[hit.p].id.clone(), how: how.into(), conf: conf.into(), text: text.into(), u: hit.u, p: hit.p });
    };
    let reach3 = 3.0 * pt_per_ft;
    let tris: Vec<Triangle> = find_triangles(&pen, &idx, 6.0 * s).into_iter().filter(|t| t.c[0] >= region[0] - 20.0 && t.c[0] <= region[2] + 20.0 && t.c[1] >= region[1] - 20.0 && t.c[1] <= region[3] + 20.0).collect();
    let fd_words: Vec<&MarkWord> = words.iter().filter(|w| w.kind == "fd").collect();
    let tri_lines: Vec<(&Triangle, (Pt, Pt))> = tris.iter().filter_map(|t| triangle_line(t, &pen, &idx, 6.0 * s).map(|l| (t, l))).collect();
    let mut pairs = vec![];
    for (wi, w) in fd_words.iter().enumerate() {
        for (ti, e) in tri_lines.iter().enumerate() {
            let d = (w.x - e.0.c[0]).jhypot(w.y - e.0.c[1]);
            if d <= reach3 {
                pairs.push((wi, ti, d));
            }
        }
    }
    pairs.sort_by(|a, b| a.2.total_cmp(&b.2));
    let (mut w_done, mut t_done) = (HashSet::new(), HashSet::new());
    let mut word_of: HashMap<usize, usize> = HashMap::new();
    for (wi, ti, _) in pairs {
        if w_done.contains(&wi) || t_done.contains(&ti) {
            continue;
        }
        w_done.insert(wi);
        t_done.insert(ti);
        word_of.insert(ti, wi);
    }
    for (ti, e) in tri_lines.iter().enumerate() {
        let wi = word_of.get(&ti).copied();
        let w = wi.map(|i| fd_words[i]);
        let mut hits: Vec<Hit> = (0..ps.len()).filter_map(|pi| crossing(&ps, pi, e.1 .0, e.1 .1)).collect();
        hits.sort_by(|a, b| a.t.total_cmp(&b.t));
        let mut kept: Vec<Hit> = vec![];
        for h in hits {
            if !kept.iter().any(|k| (k.pt[0] - h.pt[0]).jhypot(k.pt[1] - h.pt[1]) < 0.5 * ps[k.p].w.min(ps[h.p].w)) {
                kept.push(h);
            }
        }
        for h in &kept {
            if in_r(h.pt) {
                add(&mut marks, fire_kind(w.map(|w| w.text.as_str())), h, if w.is_some() { "label" } else { "symbol" }, if w.is_some() { "confirmed" } else { "review" }, w.map(|w| w.text.as_str()).unwrap_or(""));
            }
        }
        if kept.is_empty() {
            if let Some(wi) = wi {
                w_done.remove(&wi);
            }
        }
    }
    for (wi, w) in fd_words.iter().enumerate() {
        if w_done.contains(&wi) {
            continue;
        }
        if let Some(h) = nearest_stretch(&ps, w.x, w.y, reach3) {
            if in_r(h.pt) {
                add(&mut marks, fire_kind(Some(&w.text)), &h, "label", "review", &w.text);
            }
        }
    }
    let tri_verts: Vec<Pt> = tris.iter().flat_map(|t| t.v).collect();
    for h in find_vd_lines(&pen, &idx, &ps, s, &tri_verts) {
        if in_r(h.pt) {
            add(&mut marks, "vd", &h, "symbol", "confirmed", "");
        }
    }
    let dedupe = |marks: &mut Vec<Mark>| {
        let mut out: Vec<Mark> = vec![];
        for m in marks.drain(..) {
            let twin = out.iter_mut().find(|o| o.kind == m.kind && (if o.stretch == m.stretch { (o.u - m.u).abs() } else { (o.at[0] - m.at[0]).jhypot(o.at[1] - m.at[1]) }) < 0.5 * ps[o.p].w.min(ps[m.p].w));
            let Some(twin) = twin else {
                out.push(m);
                continue;
            };
            if m.conf == "confirmed" && twin.conf != "confirmed" {
                twin.at = m.at;
                twin.how = m.how.clone();
                twin.conf = m.conf.clone();
                twin.u = m.u;
            }
            if twin.text.is_empty() && !m.text.is_empty() {
                twin.text = m.text.clone();
            }
        }
        *marks = out;
    };
    dedupe(&mut marks);
    for w in words.iter().filter(|x| ["vd", "bdd", "md", "hc", "edh"].contains(&x.kind)) {
        let Some(h) = nearest_stretch(&ps, w.x, w.y, reach3) else { continue };
        if !in_r(h.pt) {
            continue;
        }
        if let Some(sym) = marks.iter_mut().find(|m| m.kind == w.kind && m.text.is_empty() && (m.at[0] - w.x).jhypot(m.at[1] - w.y) <= reach3 + ps[m.p].w / 2.0) {
            sym.text = w.text.clone();
            sym.how = "label".into();
            sym.conf = "confirmed".into();
            continue;
        }
        add(&mut marks, w.kind, &h, "label", "review", &w.text);
    }
    let thin = |g: &Seg| pg.paths.get(g.p).is_some_and(|p| (p.paint == "s" || p.paint == "b") && !p.dash && p.w <= 0.4 && is_dark(&p.color));
    let lindex = SegIndex::new(segs);
    let lw = Linework::new(segs, &lindex);
    for w in words.iter().filter(|x| x.kind == "ap") {
        let end = leader_of_label(w.bx, &lw, &thin, &TraceOpts { ang: w.ang, pad: 8.0, ..Default::default() });
        if let Some(on) = end.and_then(|e| nearest_stretch(&ps, e[0], e[1], 3.0)) {
            if in_r(on.pt) {
                add(&mut marks, "ap", &on, "label", "confirmed", &w.text);
                continue;
            }
        }
        let h = end.and_then(|e| nearest_stretch(&ps, e[0], e[1], reach3)).or_else(|| nearest_stretch(&ps, w.x, w.y, reach3));
        if let Some(h) = h {
            if in_r(h.pt) {
                add(&mut marks, "ap", &h, "label", "review", &w.text);
            }
        }
    }
    dedupe(&mut marks);
    marks
}

static DAMPER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:(?:MANUAL |BALANCING |OPPOSED BLADE )?(?:VOLUME|BALANCING) DAMPERS?|OPPOSED BLADE DAMPERS?|(?:MVD|MBD|VD)S?)\b").unwrap());
static RUNOUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bRUN ?OUTS?\b|\bBRANCH(?:ES)?\b|\bTAKE ?OFFS?\b|\bDIFFUSER (?:DROPS?|CONNECTIONS?|NECKS?)\b").unwrap());
static NOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:NOT|NO|NEITHER|WITHOUT|OMIT|OMITTED|EXCLUDING)\b").unwrap());
static NO_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bNO\.? ?\d+").unwrap());
static DASHES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[-\x{2010}-\x{2015}_/]").unwrap());
static SENT1: LazyLock<Regex> = LazyLock::new(|| Regex::new(r";\s+").unwrap());
static NOTE_NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s\d{1,2}\.\s+[A-Z]").unwrap());
static WORD_STOP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Z]{3}\.\s+").unwrap());

/// Do the notes ask for a volume damper in every runout / branch?
pub fn dampers_in_runouts(texts: &[String]) -> bool {
    let joined = texts.join(" ").to_uppercase();
    // sentences: at a period after a word of three letters, at a semicolon, or before the number of the next note
    let mut cuts: Vec<(usize, usize)> = vec![]; // (end of sentence, start of next)
    for m in WORD_STOP.find_iter(&joined) {
        cuts.push((m.start() + 3, m.end()));
    }
    for m in SENT1.find_iter(&joined) {
        cuts.push((m.start(), m.end()));
    }
    for m in NOTE_NUM.find_iter(&joined) {
        cuts.push((m.start(), m.start() + 1));
    }
    cuts.sort();
    let mut sentences = vec![];
    let mut at = 0;
    for (e, s) in cuts {
        if e < at {
            continue;
        }
        sentences.push(&joined[at..e]);
        at = s;
    }
    sentences.push(&joined[at.min(joined.len())..]);
    for raw in sentences {
        let t1 = DASHES.replace_all(raw, " ");
        let t = WS.replace_all(&t1, " ").trim().to_string();
        if !DAMPER.is_match(&t) || !RUNOUT.is_match(&t) || NOT.is_match(&NO_NUM.replace_all(&t, "")) {
            continue;
        }
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_asking_for_dampers_in_runouts_are_read() {
        assert!(dampers_in_runouts(&["1. PROVIDE MANUAL VOLUME DAMPERS IN ALL RUN-OUTS TO DIFFUSERS.".into()]));
        assert!(dampers_in_runouts(&["ALL BRANCH DUCTS SHALL HAVE VOLUME DAMPERS".into()]));
        assert!(!dampers_in_runouts(&["DO NOT PROVIDE VOLUME DAMPERS IN RUNOUTS".into()]));
        assert!(!dampers_in_runouts(&["PROVIDE FIRE DAMPERS AT ALL RATED WALLS".into()]));
    }
}
