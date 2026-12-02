//! ducts.js: the duct pen, walls, wall pairs, size labels and their leaders, stretches, sizes from labels.

use almosttakeoff_model::JsHypot;
use crate::{js_round, sgn, Band, Label, Linework, Stretch, Wall, DEG};
use almosttakeoff_geom::is_dark;
use almosttakeoff_model::{Line, Pg, Pt, Rect, Seg, Size, Word};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::LazyLock;

/// The lines that draw ducts: the heaviest black linework that carries a good share of the length (else all black).
#[derive(Clone, Debug, Default)]
pub struct DuctPen {
    pub segs: Vec<Seg>,
    pub width: Option<f64>,
    /// The pens that could be the duct's, heaviest first.
    pub cands: Vec<f64>,
    list: Vec<(Seg, f64)>,
    widths: Vec<f64>,
}

impl DuctPen {
    /// A pen's lines.
    pub fn lines_of(&self, w: f64) -> Vec<Seg> {
        self.list.iter().filter(|e| (e.1 - w).abs() < 0.03).map(|e| e.0.clone()).collect()
    }
    /// The lines drawn with pen w or heavier (all, when w is the finest or None).
    pub fn pick(&self, w: Option<f64>) -> (Vec<Seg>, Option<f64>) {
        let min = self.widths.iter().cloned().fold(f64::INFINITY, f64::min);
        let keep: Vec<Seg> = match w {
            Some(w) if w > min => self.list.iter().filter(|e| e.1 >= w - 0.03).map(|e| e.0.clone()).collect(),
            _ => self.list.iter().map(|e| e.0.clone()).collect(),
        };
        (keep, w)
    }
}

pub fn duct_segs(pg: &Pg, region: Rect) -> DuctPen {
    let in_r = |s: &Seg| s.x1.max(s.x2) >= region[0] && s.x1.min(s.x2) <= region[2] && s.y1.max(s.y2) >= region[1] && s.y1.min(s.y2) <= region[3];
    let mut by_w: Vec<(f64, f64, usize)> = vec![]; // width, length, count (insertion order)
    let mut total = 0.0;
    let mut list = vec![];
    let [px0, py0, px1, py1] = pg.view;
    for s in &pg.segs {
        if s.ocr_text {
            continue;
        }
        let Some(p) = pg.paths.get(s.p) else { continue };
        if p.paint != "s" && p.paint != "b" {
            continue;
        }
        if !is_dark(&p.color) || p.dash || !in_r(s) {
            continue;
        }
        let l = (s.x2 - s.x1).jhypot(s.y2 - s.y1);
        if (s.x2 - s.x1).abs() > 0.85 * (px1 - px0) || (s.y2 - s.y1).abs() > 0.85 * (py1 - py0) {
            continue;
        }
        let w = js_round(p.w * 20.0) / 20.0;
        list.push((s.clone(), w));
        if l < 20.0 {
            continue;
        }
        match by_w.iter_mut().find(|e| e.0 == w) {
            Some(e) => {
                e.1 += l;
                e.2 += 1;
            }
            None => by_w.push((w, l, 1)),
        }
        total += l;
    }
    let mut widths: Vec<f64> = by_w.iter().map(|e| e.0).collect();
    widths.sort_by(|a, b| b.total_cmp(a));
    let get = |w: f64| by_w.iter().find(|e| e.0 == w).copied().unwrap();
    let cands: Vec<f64> = widths.iter().copied().filter(|&w| { let (_, l, n) = get(w); (l >= 0.15 * total && n >= 8) || (l >= 0.1 * total && n >= 30) }).collect();
    let mut pen = DuctPen { segs: vec![], width: None, cands: cands.clone(), list, widths };
    let (segs, width) = pen.pick(cands.first().copied());
    pen.segs = segs;
    pen.width = width;
    pen
}

/// A size label's place and size, for penLabelSupport.
#[derive(Clone, Copy, Debug)]
pub struct SizedAt {
    pub cx: f64,
    pub cy: f64,
    pub w: f64,
    pub d: f64,
}

/// How many size labels a pen's lines agree with: two parallel lines of that pen, the label's width (or depth) apart
/// within an inch and a quarter, running past a point within 4 ft of the label.
pub fn pen_label_support(segs: &[Seg], labels: &[SizedAt], pt_per_ft: f64) -> usize {
    let (ppi, reach) = (pt_per_ft / 12.0, 4.0 * pt_per_ft);
    let tol = 1.25 * ppi;
    let (mut h, mut v) = (vec![], vec![]);
    for g in segs {
        if (g.y2 - g.y1).abs() < 0.5 && (g.x2 - g.x1).abs() > 4.0 {
            h.push(((g.y1 + g.y2) / 2.0, g.x1.min(g.x2), g.x1.max(g.x2)));
        } else if (g.x2 - g.x1).abs() < 0.5 && (g.y2 - g.y1).abs() > 4.0 {
            v.push(((g.x1 + g.x2) / 2.0, g.y1.min(g.y2), g.y1.max(g.y2)));
        }
    }
    let mut n = 0;
    for l in labels {
        let want: Vec<f64> = [l.w, l.d].into_iter().filter(|x| *x > 0.0).map(|x| x * ppi).collect();
        let ok = [(&h, l.cx, l.cy), (&v, l.cy, l.cx)].into_iter().any(|(list, along, across)| {
            let ls: Vec<&(f64, f64, f64)> = list.iter().filter(|g| g.1 - reach <= along && g.2 + reach >= along && (g.0 - across).abs() <= reach + 60.0 * ppi).collect();
            for i in 0..ls.len() {
                for j in i + 1..ls.len() {
                    let d = (ls[i].0 - ls[j].0).abs();
                    if !want.iter().any(|w| (d - w).abs() <= tol) {
                        continue;
                    }
                    let (a, b) = (ls[i].1.max(ls[j].1), ls[i].2.min(ls[j].2));
                    if b - a < 3.0 {
                        continue;
                    }
                    let mid = (ls[i].0 + ls[j].0) / 2.0;
                    let d_along = if along < a { a - along } else if along > b { along - b } else { 0.0 };
                    if d_along.jhypot(0f64.max((mid - across).abs() - d / 2.0)) <= reach {
                        return true;
                    }
                }
            }
            false
        });
        if ok {
            n += 1;
        }
    }
    n
}

/// The symbol pen's lines (dark, solid, a step finer than the duct pen: air device boxes, tags, risers' marks).
pub fn symbol_pen_segs(pg: &Pg, region: Rect, duct_pen: f64) -> Vec<Seg> {
    let mut out = vec![];
    for s in &pg.segs {
        if s.ocr_text {
            continue;
        }
        let Some(p) = pg.paths.get(s.p) else { continue };
        if (p.paint != "s" && p.paint != "b") || p.dash {
            continue;
        }
        if p.w >= duct_pen - 0.15 || p.w < 0.6 {
            continue;
        }
        if !is_dark(&p.color) {
            continue;
        }
        if s.x1.max(s.x2) < region[0] || s.x1.min(s.x2) > region[2] || s.y1.max(s.y2) < region[1] || s.y1.min(s.y2) > region[3] {
            continue;
        }
        out.push(s.clone());
    }
    out
}

/// Collinear pieces joined into walls (pieces under minLen are left out).
pub fn walls_of(segs: &[Seg], min_len: f64, rho_tol: f64, gap: f64) -> Vec<Wall> {
    struct It {
        th: f64,
        s: usize,
        l: f64,
    }
    let mut items = vec![];
    for (i, s) in segs.iter().enumerate() {
        let (dx, dy) = (s.x2 - s.x1, s.y2 - s.y1);
        let l = dx.jhypot(dy);
        if l < min_len {
            continue;
        }
        let mut th = dy.atan2(dx);
        if th < 0.0 {
            th += PI;
        }
        if th >= PI - 1e-9 {
            th = 0.0;
        }
        items.push(It { th, s: i, l });
    }
    items.sort_by(|a, b| a.th.total_cmp(&b.th));
    let mut groups: Vec<(f64, Vec<It>)> = vec![];
    for it in items {
        match groups.last_mut() {
            Some(g) if it.th - g.0 <= 0.6 * DEG => g.1.push(it),
            _ => groups.push((it.th, vec![it])),
        }
    }
    if groups.len() > 1 && PI - groups.last().unwrap().0 <= 0.6 * DEG {
        let last = groups.pop().unwrap();
        for mut it in last.1 {
            it.th -= PI;
            groups[0].1.push(it);
        }
    }
    let mut walls = vec![];
    for (_, g) in &groups {
        let th = g.iter().map(|it| it.th * it.l).sum::<f64>() / g.iter().map(|it| it.l).sum::<f64>();
        let d = [th.cos(), th.sin()];
        let n = [-d[1], d[0]];
        let mut rows: Vec<(f64, f64, f64)> = g
            .iter()
            .map(|it| {
                let s = &segs[it.s];
                let (r1, r2) = (s.x1 * n[0] + s.y1 * n[1], s.x2 * n[0] + s.y2 * n[1]);
                let (a1, a2) = (s.x1 * d[0] + s.y1 * d[1], s.x2 * d[0] + s.y2 * d[1]);
                ((r1 + r2) / 2.0, a1.min(a2), a1.max(a2))
            })
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut cur: Vec<(f64, f64, f64)> = vec![];
        let flush = |cur: &mut Vec<(f64, f64, f64)>, walls: &mut Vec<Wall>| {
            if cur.is_empty() {
                return;
            }
            let rho = cur.iter().map(|r| r.0 * (r.2 - r.1)).sum::<f64>() / 1e-9f64.max(cur.iter().map(|r| r.2 - r.1).sum::<f64>());
            cur.sort_by(|a, b| a.1.total_cmp(&b.1));
            let mut run: Option<Wall> = None;
            for r in cur.iter() {
                match run.as_mut() {
                    Some(w) if r.1 <= w.u1 + gap => {
                        w.u1 = w.u1.max(r.2);
                        w.n += 1;
                    }
                    _ => {
                        if let Some(w) = run.take() {
                            walls.push(w);
                        }
                        run = Some(Wall { theta: if th < 0.0 { th + PI } else { th }, rho, u0: r.1, u1: r.2, n: 1, dir: d, nrm: n, len: 0.0 });
                    }
                }
            }
            if let Some(w) = run {
                walls.push(w);
            }
            cur.clear();
        };
        for r in rows {
            if !cur.is_empty() && r.0 - cur[0].0 > rho_tol {
                flush(&mut cur, &mut walls);
            }
            cur.push(r);
        }
        flush(&mut cur, &mut walls);
    }
    for w in walls.iter_mut() {
        w.len = w.u1 - w.u0;
    }
    walls
}

/// walls_of with the JS defaults (minLen 1.2, rhoTol 0.35, gap 1.0).
pub fn walls_default(segs: &[Seg]) -> Vec<Wall> {
    walls_of(segs, 1.2, 0.35, 1.0)
}

fn pt_of(w: &Wall, u: f64, rho: f64) -> Pt {
    [w.dir[0] * u + w.nrm[0] * rho, w.dir[1] * u + w.nrm[1] * rho]
}

/// What pairWalls is told.
#[derive(Clone, Debug, Default)]
pub struct PairOpts<'a> {
    pub min_pt: f64,
    pub max_pt: f64,
    /// 4 by default.
    pub min_overlap: f64,
    /// Lines joined from tiny pieces, counted as rungs beside the walls themselves (a round duct's end).
    pub rung_extra: &'a [Wall],
    /// The symbol pen's walls.
    pub inner: &'a [Wall],
    /// The duct lines (a closed box's way).
    pub segs: &'a [Seg],
}

/// Wall pairs that read as ducts.
pub fn pair_walls(walls: &[Wall], o: &PairOpts) -> Vec<Band> {
    let (min_pt, max_pt) = (o.min_pt, o.max_pt);
    let min_overlap = if o.min_overlap > 0.0 { o.min_overlap } else { 4.0 };
    let segs = o.segs;
    // the duct lines by their ends
    let ek = |x: f64, y: f64| (js_round(x * 2.0) as i64, js_round(y * 2.0) as i64);
    let mut at_end: HashMap<(i64, i64), Vec<Pt>> = HashMap::new();
    for s in segs {
        for (x, y, ox, oy) in [(s.x1, s.y1, s.x2, s.y2), (s.x2, s.y2, s.x1, s.y1)] {
            at_end.entry(ek(x, y)).or_default().push([ox - x, oy - y]);
        }
    }
    let leaving = |b: &Band| {
        let mut n = 0;
        for (u, sg) in [(b.u0, -1.0), (b.u1, 1.0)] {
            for f in &b.faces {
                let (x, y) = (b.dir[0] * u + b.nrm[0] * f.rho, b.dir[1] * u + b.nrm[1] * f.rho);
                for dx in [-0.5, 0.0, 0.5] {
                    for dy in [-0.5, 0.0, 0.5] {
                        for v in at_end.get(&ek(x + dx, y + dy)).into_iter().flatten() {
                            let l = v[0].jhypot(v[1]);
                            if l > 0.3 && (v[0] * b.dir[0] + v[1] * b.dir[1]) * sg / l > 0.6 {
                                n += 1;
                            }
                        }
                    }
                }
            }
        }
        n
    };
    let step = 0.6 * DEG;
    let kpi = js_round(PI / step) as i64;
    let dkey = |k: i64| ((k % kpi) + kpi) % kpi;
    let mut inner_by_dir: HashMap<i64, Vec<&Wall>> = HashMap::new();
    for w in o.inner {
        inner_by_dir.entry(dkey(js_round(w.theta / step) as i64)).or_default().push(w);
    }
    let mut by_dir_keys: Vec<i64> = vec![];
    let mut by_dir: HashMap<i64, Vec<usize>> = HashMap::new();
    for (i, w) in walls.iter().enumerate() {
        if w.len < min_overlap {
            continue;
        }
        let k = js_round(w.theta / step) as i64;
        by_dir.entry(k).or_insert_with(|| {
            by_dir_keys.push(k);
            vec![]
        });
        by_dir.get_mut(&k).unwrap().push(i);
    }
    let mut bands: Vec<Band> = vec![];
    let empty = vec![];
    for &k in &by_dir_keys {
        let list0 = &by_dir[&k];
        let list: Vec<usize> = list0.iter().chain(by_dir.get(&(k + 1)).unwrap_or(&empty)).chain(by_dir.get(&(k - 1)).unwrap_or(&empty)).copied().collect();
        let mut sorted = list.clone();
        sorted.sort_by(|a, b| walls[*a].rho.total_cmp(&walls[*b].rho));
        for &ai in list0 {
            let a = &walls[ai];
            for &bi in &sorted {
                let b = &walls[bi];
                if bi == ai || b.rho <= a.rho {
                    continue;
                }
                let d = b.rho - a.rho;
                if d < min_pt {
                    continue;
                }
                if d > max_pt {
                    break;
                }
                if (b.theta - a.theta).abs() > 1.0 * DEG {
                    continue;
                }
                let (u0, u1) = (a.u0.max(b.u0), a.u1.min(b.u1));
                if u1 - u0 < min_overlap.max(0.35 * d) {
                    continue;
                }
                let mut between = false;
                let mut ladder = 0;
                let mut inside: HashMap<i64, f64> = HashMap::new();
                for &ci in &sorted {
                    if ci == ai || ci == bi {
                        continue;
                    }
                    let c = &walls[ci];
                    if c.rho > a.rho + 0.15 && c.rho < b.rho - 0.15 {
                        let kk = js_round(c.rho / 0.3) as i64;
                        let cov = inside.get(&kk).copied().unwrap_or(0.0) + 0f64.max(c.u1.min(u1) - c.u0.max(u0));
                        inside.insert(kk, cov);
                        if cov > 0.5 * (u1 - u0) {
                            between = true;
                            break;
                        }
                    }
                    for m in [-2.0, -1.0, 2.0, 3.0] {
                        if (c.rho - a.rho - m * d).abs() < 0.25f64.max(0.03 * d) && c.u1.min(u1) - c.u0.max(u0) > 0.5 * (u1 - u0) {
                            ladder += 1;
                        }
                    }
                }
                if between || ladder >= 3 {
                    continue;
                }
                if !o.inner.is_empty() {
                    let hug = 4f64.max(0.15 * d);
                    let (mut near_a, mut near_b): (HashMap<i64, f64>, HashMap<i64, f64>) = (HashMap::new(), HashMap::new());
                    let mut near_a_keys: Vec<i64> = vec![];
                    let mut all = 0.0;
                    for kk in [k - 1, k, k + 1] {
                        for c in inner_by_dir.get(&dkey(kk)).into_iter().flatten() {
                            let flip = c.dir[0] * a.dir[0] + c.dir[1] * a.dir[1] < 0.0;
                            let (cr, cu0, cu1) = if flip { (-c.rho, -c.u1, -c.u0) } else { (c.rho, c.u0, c.u1) };
                            if !(cr > a.rho + 0.6 && cr < b.rho - 0.6) {
                                continue;
                            }
                            let cc = 0f64.max(cu1.min(u1) - cu0.max(u0));
                            all += cc;
                            let (ea, eb) = (cr - a.rho, b.rho - cr);
                            if ea <= hug && ea < eb {
                                let q = js_round(ea * 2.0) as i64;
                                if !near_a.contains_key(&q) {
                                    near_a_keys.push(q);
                                }
                                *near_a.entry(q).or_default() += cc;
                            } else if eb <= hug {
                                let q = js_round(eb * 2.0) as i64;
                                *near_b.entry(q).or_default() += cc;
                            }
                        }
                    }
                    let mut liner = 0.0f64;
                    for q in near_a_keys {
                        let ca = near_a[&q];
                        let cb = [q, q - 1, q + 1].iter().map(|x| near_b.get(x).copied().unwrap_or(0.0)).fold(0.0, f64::max);
                        if ca > 0.4 * (u1 - u0) && cb > 0.4 * (u1 - u0) {
                            liner = liner.max(ca + cb);
                        }
                    }
                    let cov = all - liner;
                    if cov > 0.45 * (u1 - u0) {
                        continue;
                    }
                }
                let rho = (a.rho + b.rho) / 2.0;
                bands.push(Band { theta: a.theta, rho, u0, u1, d, dir: a.dir, nrm: a.nrm, a: pt_of(a, u0, rho), b: pt_of(a, u1, rho), faces: [a.clone(), b.clone()], fi: [ai, bi], ..Default::default() });
            }
        }
    }
    // fit: how far apart a band's walls' ends are, in widths (a wall broken by a tap's opening counts by its pieces)
    let lk = |w: &Wall, dr: i64| (js_round(w.theta / step) as i64, js_round(w.rho / 0.3) as i64 + dr);
    let mut line_of: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, w) in walls.iter().enumerate() {
        line_of.entry(lk(w, 0)).or_default().push(i);
    }
    let reach = |wi: usize, oi: usize, gap: f64| {
        let (w0, o) = (&walls[wi], &walls[oi]);
        let on: Vec<&Wall> = [-1, 0, 1].iter().flat_map(|&dr| line_of.get(&lk(w0, dr)).into_iter().flatten()).map(|&i| &walls[i]).filter(|w| (w.rho - w0.rho).abs() < 0.35 && (w.theta - w0.theta).abs() < step).collect();
        let (mut u0, mut u1) = (w0.u0, w0.u1);
        let mut grew = true;
        while grew {
            grew = false;
            for w in &on {
                if w.u0 < u0 && w.u1 >= u0 - gap && o.u0 <= w.u1.min(u0) + 0.5 && o.u1 >= u0 - 0.5 {
                    u0 = w.u0;
                    grew = true;
                }
                if w.u1 > u1 && w.u0 <= u1 + gap && o.u1 >= w.u0.max(u1) - 0.5 && o.u0 <= u1 + 0.5 {
                    u1 = w.u1;
                    grew = true;
                }
            }
        }
        (u0, u1)
    };
    for b in bands.iter_mut() {
        let g = b.d.max(4.0);
        let (a0, a1) = reach(b.fi[0], b.fi[1], g);
        let (b0, b1) = reach(b.fi[1], b.fi[0], g);
        b.off = (a0 - b0).abs().max((a1 - b1).abs());
        b.fit = b.off / b.d.max(3.0);
    }
    // rungs: lines running across the duct from one wall to the other
    let rung_list: Vec<&Wall> = walls.iter().chain(o.rung_extra.iter()).collect();
    let cell = 24.0;
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let ends_of = |w: &Wall| -> [Pt; 2] { [[w.dir[0] * w.u0 + w.nrm[0] * w.rho, w.dir[1] * w.u0 + w.nrm[1] * w.rho], [w.dir[0] * w.u1 + w.nrm[0] * w.rho, w.dir[1] * w.u1 + w.nrm[1] * w.rho]] };
    for (i, w) in rung_list.iter().enumerate() {
        if w.len > max_pt + 2.0 {
            continue;
        }
        let [p, q] = ends_of(w);
        grid.entry((((p[0] + q[0]) / 2.0 / cell).floor() as i64, (((p[1] + q[1]) / 2.0) / cell).floor() as i64)).or_default().push(i);
    }
    for b in bands.iter_mut() {
        let (fa, fb) = (b.faces[0].rho, b.faces[1].rho);
        let (xs, ys) = ([b.a[0], b.b[0]], [b.a[1], b.b[1]]);
        let pad = b.d / 2.0 + 2.0;
        let mut n = 0;
        b.rung_walls = vec![];
        b.ri = vec![];
        let gx0 = ((xs[0].min(xs[1]) - pad) / cell).floor() as i64;
        let gx1 = ((xs[0].max(xs[1]) + pad) / cell).floor() as i64;
        let gy0 = ((ys[0].min(ys[1]) - pad) / cell).floor() as i64;
        let gy1 = ((ys[0].max(ys[1]) + pad) / cell).floor() as i64;
        let mut gx = gx0;
        while gx <= gx1 && n < 6 {
            let mut gy = gy0;
            while gy <= gy1 && n < 6 {
                for &wi in grid.get(&(gx, gy)).into_iter().flatten() {
                    let w = rung_list[wi];
                    if (w.dir[0] * b.dir[0] + w.dir[1] * b.dir[1]).abs() > (4.0 * DEG).sin() {
                        continue;
                    }
                    if (w.len - b.d).abs() > 1f64.max(0.08 * b.d) {
                        continue;
                    }
                    let [p, q] = ends_of(w);
                    let (rp, rq) = (p[0] * b.nrm[0] + p[1] * b.nrm[1], q[0] * b.nrm[0] + q[1] * b.nrm[1]);
                    let (lo, hi) = (rp.min(rq), rp.max(rq));
                    if (lo - fa).abs() > 0.9 || (hi - fb).abs() > 0.9 {
                        continue;
                    }
                    let u = ((p[0] + q[0]) / 2.0) * b.dir[0] + ((p[1] + q[1]) / 2.0) * b.dir[1];
                    if u < b.u0 - 1.0 || u > b.u1 + 1.0 {
                        continue;
                    }
                    n += 1;
                    b.rung_walls.push(w.clone());
                    b.ri.push(wi);
                }
                gy += 1;
            }
            gx += 1;
        }
        b.rungs = n;
    }
    let well_made = |b: &Band| b.fit <= 0.6 && (b.rungs > 0 || b.off <= 0.4 * (b.u1 - b.u0) + 2.0);
    let sure = |b: &Band| well_made(b) as i32 + (b.rungs > 0) as i32;
    // the gap between two ducts side by side: both its walls are a wall of another duct beyond it
    let mut by_face: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, b) in bands.iter().enumerate() {
        for f in b.fi {
            by_face.entry(f).or_default().push(i);
        }
    }
    let overlaps = |i: usize, j: usize| bands[i].u1.min(bands[j].u1) - bands[i].u0.max(bands[j].u0) > 0.5 * (bands[j].u1 - bands[j].u0);
    let other = |bi: usize, face: usize| if bands[bi].fi[0] == face { bands[bi].fi[1] } else { bands[bi].fi[0] };
    let mut alive = vec![true; bands.len()];
    for tier in [0, 1, 2] {
        let beyond = |bi: usize, face: usize, alive: &[bool]| {
            by_face.get(&face).into_iter().flatten().any(|&ci| {
                alive[ci] && ci != bi && !bands[ci].fi.contains(&other(bi, face)) && overlaps(ci, bi) && !(well_made(&bands[bi]) && !well_made(&bands[ci]) && !(bands[ci].rungs > 0 && bands[bi].rungs == 0)) && sure(&bands[ci]) >= sure(&bands[bi])
            })
        };
        let gone: Vec<usize> = (0..bands.len()).filter(|&i| alive[i] && sure(&bands[i]) == tier && beyond(i, bands[i].fi[0], &alive) && beyond(i, bands[i].fi[1], &alive)).collect();
        for i in gone {
            alive[i] = false;
        }
    }
    let kept: Vec<&Band> = bands.iter().enumerate().filter(|(i, _)| alive[*i]).map(|(_, b)| b).collect();
    let clash = |a: &Band, b: &Band| a.fi.iter().any(|f| b.fi.contains(f)) && a.u1.min(b.u1) - a.u0.max(b.u0) > 0.5 * (a.u1 - a.u0).min(b.u1 - b.u0);
    // the lines across a duct pair like a short duct of their own: by rung wall index -> the kept bands it crosses
    let mut rung_of: HashMap<usize, Vec<usize>> = HashMap::new();
    for (k, b) in kept.iter().enumerate() {
        for &wi in &b.ri {
            rung_of.entry(wi).or_default().push(k);
        }
    }
    let aspect = |b: &Band| (b.u1 - b.u0) / b.d.max(1e-6);
    let runs_on = |bk: usize| {
        let b = kept[bk];
        kept.iter().enumerate().any(|(ck, c)| ck != bk && (c.theta - b.theta).abs() < 1.0 * DEG && (c.rho - b.rho).abs() < 1f64.max(0.15 * b.d) && (c.d - b.d).abs() < 1.5f64.max(0.25 * b.d) && ((c.u0 - b.u1).abs() < 3.0 || (c.u1 - b.u0).abs() < 3.0))
    };
    let box_way = |bk: usize, ok: usize| if runs_on(bk) != runs_on(ok) { runs_on(bk) } else { leaving(kept[bk]) > leaving(kept[ok]) };
    let is_rung = |bk: usize, face: usize| {
        let b = kept[bk];
        rung_of.get(&face).into_iter().flatten().any(|&okk| {
            let o2 = kept[okk];
            okk != bk && !(runs_on(bk) && !runs_on(okk)) && (sure(o2) > sure(b) || (sure(o2) == sure(b) && !(aspect(b) >= 1.5 && aspect(o2) < 1.0) && !(!segs.is_empty() && aspect(b) < 1.5 && aspect(o2) < 1.5 && box_way(bk, okk))))
        })
    };
    let mut out = vec![];
    for (bk, b) in kept.iter().enumerate() {
        if !(well_made(b) || !kept.iter().enumerate().any(|(ok, o2)| ok != bk && well_made(o2) && clash(o2, b))) {
            continue;
        }
        if is_rung(bk, b.fi[0]) && is_rung(bk, b.fi[1]) {
            continue;
        }
        if !(well_made(b) || !(is_rung(bk, b.fi[0]) || is_rung(bk, b.fi[1]))) {
            continue;
        }
        out.push((*b).clone());
    }
    out
}

/// A duct size label read: shape, sizes, and what the label says beside them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SizeLabel {
    pub shape: String,
    pub w: f64,
    pub d: f64,
    pub sys: Option<String>,
    pub mat: Option<String>,
    pub wall: Option<String>,
    pub deck: Option<String>,
    pub service: Option<String>,
    pub existing: bool,
}

impl SizeLabel {
    pub fn size(&self) -> Size {
        Size { shape: self.shape.clone(), w: self.w, d: self.d }
    }
}

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}
re!(GRILLE_FACE, r"\b(RG|SR|EG|TG|SG|GRILLES?|REGISTERS?|LOUVERS?|LVR|DIFFUSERS?)\b");
re!(SYS_RE, r"\b(SA|RA|EA|OA|TA|SUPPLY|RETURN|EXHAUST)\b");
re!(DECK_RE, r"\b(CD|HD|COLD DECK|HOT DECK)\b");
re!(SVC_RE, r"\b(FLUE|BREECHING|CAI|C\.A\.I\.|COMBUSTION AIR)\b");
re!(EXIST_RE, r"\((?:E|EX|EXIST|EXISTING)\)|\bEXISTING\b");
re!(RECT_RE, r#"^(\d{1,2}(?:\.\d)?)\s*"?\s*[X×]\s*(\d{1,2}(?:\.\d)?)\s*"?"#);
re!(OVAL_RE, r#"^(\d{1,2})\s*"?\s*/\s*(\d{1,2})\s*"?"#);
re!(ROUND_RE, r#"^(\d{1,2}(?:\.\d)?)\s*"?\s*(?:[ØøΦ]|ROUND\b|RND\b|DIA\b)"#);
re!(SPLIT_RE, r"[\s\-/,]+");
re!(WS_RE, r"\s+");
re!(SIZE_WORD, r#"(?i)^\d{1,2}(?:\.\d)?\s*"?\s*[X×/]\s*\d|^\d{1,2}(?:\.\d)?\s*"?\s*(?:[ØøΦ]|ROUND\b|RND\b|DIA\b)"#);
re!(SYS_WORD_RE, r"(?i)^(SA|RA|EA|OA|TA|CD|HD|SUPPLY|RETURN|EXHAUST)([-\x{2010}-\x{2015}](AL|ALUM|SS|GALV|DW|LINED))*$");
re!(NUM12, r"^\d{1,2}$");
re!(RING_TEXT, r"^\(?\d{1,2}[A-Z]?\)?$");

/// What a duct's label says it is made of, in the words right after its size.
fn made_of(rest: &str) -> (Option<String>, Option<String>) {
    let (mut mat, mut wall): (Option<String>, Option<String>) = (None, None);
    for w in SPLIT_RE.split(rest).filter(|w| !w.is_empty()) {
        if ["SA", "RA", "EA", "OA", "TA", "SUPPLY", "RETURN", "EXHAUST", "CD", "HD"].contains(&w) {
            continue;
        }
        let m = match w {
            "AL" | "ALUM" | "ALUMINUM" => Some("aluminum"),
            "SS" | "STAINLESS" => Some("stainless"),
            "GALV" | "GALVANIZED" => Some("galvanized"),
            _ => None,
        };
        if let Some(m) = m {
            mat.get_or_insert_with(|| m.into());
            continue;
        }
        match w {
            "DW" => {
                wall.get_or_insert_with(|| "double".into());
                continue;
            }
            "LINED" | "LND" => {
                wall.get_or_insert_with(|| "lined".into());
                continue;
            }
            "INSULATED" | "INSUL" => continue,
            _ => {}
        }
        break;
    }
    (mat, wall)
}

/// A duct size label: 12"x10", 22"/18" (flat oval), 12"Ø, 8"x8" RA -> its shape, sizes, system... or None.
pub fn size_label(text: &str) -> Option<SizeLabel> {
    let up = text.to_uppercase();
    let t0: String = up.chars().map(|c| match c {
        '\u{201c}' | '\u{201d}' | '\u{2033}' => '"',
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
        c => c,
    }).collect();
    let t = WS_RE.replace_all(&t0, " ").trim().to_string();
    if GRILLE_FACE.is_match(&t) {
        return None;
    }
    let sys = SYS_RE.captures(&t).map(|c| c[1].to_string());
    let deck_w = if sys.is_none() { DECK_RE.captures(&t).map(|c| c[1].to_string()) } else { None };
    let deck = deck_w.as_ref().map(|d| if d.starts_with("CD") || d.starts_with("COLD") { "cold" } else { "hot" }.to_string());
    let svc_w = if sys.is_none() && deck_w.is_none() { SVC_RE.captures(&t).map(|c| c[1].to_string()) } else { None };
    let service = svc_w.as_ref().map(|s| if s == "FLUE" || s == "BREECHING" { "Boiler flue" } else { "Boiler combustion air" }.to_string());
    let sys_n = match (&sys, &deck, &service) {
        (Some(s), _, _) => Some(match s.as_str() {
            "SUPPLY" => "SA".into(),
            "RETURN" => "RA".into(),
            "EXHAUST" => "EA".into(),
            s => s.to_string(),
        }),
        (None, Some(_), _) => Some("SA".into()),
        (None, None, Some(s)) => Some(if s == "Boiler flue" { "EA" } else { "OA" }.into()),
        _ => None,
    };
    let existing = EXIST_RE.is_match(&t);
    let mk = |shape: &str, w: f64, d: f64, mlen: usize| {
        let (mat, wall) = made_of(&t[mlen..]);
        SizeLabel { shape: shape.into(), w, d, sys: sys_n.clone(), mat, wall, deck: deck.clone(), service: service.clone(), existing }
    };
    if let Some(m) = RECT_RE.captures(&t) {
        return Some(mk("rect", m[1].parse().unwrap(), m[2].parse().unwrap(), m[0].len()));
    }
    if let Some(m) = OVAL_RE.captures(&t) {
        let (a, b): (f64, f64) = (m[1].parse().unwrap(), m[2].parse().unwrap());
        if !(a < b && [2.0, 4.0, 8.0, 16.0, 32.0, 64.0].contains(&b)) {
            return Some(mk("oval", a, b, m[0].len()));
        }
    }
    if let Some(m) = ROUND_RE.captures(&t) {
        let v: f64 = m[1].parse().unwrap();
        return Some(mk("round", v, v, m[0].len()));
    }
    None
}

/// A unit's tag line for leaveOutUnits: its text, middle, size and where its leader ends.
#[derive(Clone, Debug, Default)]
pub struct UnitTag {
    pub t: String,
    pub cx: f64,
    pub cy: f64,
    pub size: f64,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub ang: f64,
    pub ocr: Option<f64>,
    pub at: Option<Pt>,
}

/// A unit drawn where a stretch was: its tag and its box.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UnitShape {
    pub tag: String,
    pub a: Pt,
    pub b: Pt,
    pub dir: Pt,
    pub nrm: Pt,
    pub u0: f64,
    pub u1: f64,
    pub rho: f64,
    pub d_pt: f64,
    pub w_in: Option<f64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub beside: bool,
}

impl UnitShape {
    pub fn of(tag: &str, st: &Stretch) -> Self {
        UnitShape { tag: tag.into(), a: st.a, b: st.b, dir: st.dir, nrm: st.nrm, u0: st.u0, u1: st.u1, rho: st.rho, d_pt: st.d_pt, w_in: st.w_in, beside: false }
    }
}

/// A unit drawn in the duct's pen as a box pairs its sides like a wide duct: an unsized stretch with a unit's tag
/// inside it (or a tag whose leader ends inside it) is the unit - left out, with the narrow pieces within a foot of it.
pub fn leave_out_units(stretches: Vec<Stretch>, tags: &[UnitTag], pt_per_ft: f64, found: &mut Vec<String>, shapes: &mut Vec<UnitShape>) -> Vec<Stretch> {
    if tags.is_empty() {
        return stretches;
    }
    let mut boxes: Vec<Stretch> = vec![];
    let mut kept = vec![];
    for st in stretches {
        if (st.size.is_some() && !st.size_by_depth) || st.vav.is_some() {
            kept.push(st);
            continue;
        }
        let unit = tags.iter().find(|l| {
            let (u, r) = (st.dir[0] * l.cx + st.dir[1] * l.cy, st.nrm[0] * l.cx + st.nrm[1] * l.cy);
            if u > st.u0 && u < st.u1 && (r - st.rho).abs() < st.d_pt / 2.0 - 0.5 * l.size {
                return true;
            }
            let Some(at) = l.at else { return false };
            let (ua, ra) = (st.dir[0] * at[0] + st.dir[1] * at[1], st.nrm[0] * at[0] + st.nrm[1] * at[1]);
            ua > st.u0 - 1.0 && ua < st.u1 + 1.0 && (ra - st.rho).abs() < st.d_pt / 2.0 + 1.0
        });
        match unit {
            Some(u) => {
                let t = u.t.trim().to_string();
                if !found.contains(&t) {
                    found.push(t.clone());
                }
                shapes.push(UnitShape::of(&t, &st));
                boxes.push(st);
            }
            None => kept.push(st),
        }
    }
    if boxes.is_empty() {
        return kept;
    }
    let within = |p: Pt, b: &Stretch| {
        let (u, r) = (b.dir[0] * p[0] + b.dir[1] * p[1], b.nrm[0] * p[0] + b.nrm[1] * p[1]);
        u >= b.u0 - pt_per_ft && u <= b.u1 + pt_per_ft && (r - b.rho).abs() <= b.d_pt / 2.0 + pt_per_ft
    };
    kept.into_iter().filter(|st| st.size.is_some() || st.vav.is_some() || !boxes.iter().any(|b| within(st.a, b) && within(st.b, b))).collect()
}

/// The size labels among a view's lines, each with where it is and, when a leader leaves it, where the leader ends.
/// A line holding two sizes gives two labels. thin: a segment a leader may be drawn with.
pub fn size_labels_of(lines: &[Line], words: &[Word], region: Option<Rect>, lw: Option<&Linework>, thin: &dyn Fn(&Seg) -> bool) -> Vec<Label> {
    let mut out = vec![];
    let in_r = |l: &Line| region.is_none_or(|r| l.cx >= r[0] && l.cx <= r[2] && l.cy >= r[1] && l.cy <= r[3]);
    for l0 in lines {
        if !in_r(l0) {
            continue;
        }
        let ws_all: Vec<&Word> = l0.words.iter().filter_map(|&i| words.get(i)).collect();
        let (lt, ws, lbox) = if size_label(&l0.t).is_some() {
            (l0.t.clone(), ws_all.clone(), [l0.x0, l0.y0, l0.x1, l0.y1])
        } else {
            let rest = &ws_all.get(1..).unwrap_or(&[]);
            let joined = rest.iter().map(|w| w.t.as_str()).collect::<Vec<_>>().join(" ");
            if !(ws_all.len() >= 2 && NUM12.is_match(&ws_all[0].t) && SIZE_WORD.is_match(&rest[0].t) && size_label(&joined).is_some()) {
                continue;
            }
            let bx = [rest.iter().map(|w| w.x0).fold(f64::INFINITY, f64::min), rest.iter().map(|w| w.y0).fold(f64::INFINITY, f64::min), rest.iter().map(|w| w.x1).fold(f64::NEG_INFINITY, f64::max), rest.iter().map(|w| w.y1).fold(f64::NEG_INFINITY, f64::max)];
            (joined, rest.to_vec(), bx)
        };
        let mut groups: Vec<Vec<&Word>> = vec![];
        for w in &ws {
            let starts = SIZE_WORD.is_match(&w.t) && groups.last().is_some_and(|g| g.iter().any(|x| SIZE_WORD.is_match(&x.t)));
            if groups.is_empty() || starts {
                groups.push(vec![w]);
            } else {
                groups.last_mut().unwrap().push(w);
            }
        }
        let clean = |g: &Vec<&Word>| size_label(&g[0].t).is_some() && g[1..].iter().all(|w| SYS_WORD_RE.is_match(&w.t));
        let parts: Vec<(String, [f64; 4])> = if groups.len() > 1 && groups.iter().all(clean) {
            groups
                .iter()
                .map(|g| {
                    (
                        g.iter().map(|w| w.t.as_str()).collect::<Vec<_>>().join(" "),
                        [g.iter().map(|w| w.x0).fold(f64::INFINITY, f64::min), g.iter().map(|w| w.y0).fold(f64::INFINITY, f64::min), g.iter().map(|w| w.x1).fold(f64::NEG_INFINITY, f64::max), g.iter().map(|w| w.y1).fold(f64::NEG_INFINITY, f64::max)],
                    )
                })
                .collect()
        } else {
            vec![(lt.clone(), lbox)]
        };
        for (t, bx) in parts {
            let pad = if l0.ocr.is_none() { 5.0 } else { 5f64.max(0.7 * l0.size) };
            let at = lw.and_then(|lw| leader_of_label(bx, lw, thin, &TraceOpts { ang: l0.ang, pad, ..Default::default() }));
            out.push(Label { text: t, x: (bx[0] + bx[2]) / 2.0, y: (bx[1] + bx[3]) / 2.0, ang: l0.ang, size: l0.size, bx, at });
        }
    }
    out
}

/// How a leader is traced.
#[derive(Clone, Debug)]
pub struct TraceOpts {
    pub pad: f64,
    pub max_hops: usize,
    pub min_len: f64,
    pub ang: f64,
    pub all: bool,
    pub ring: bool,
    pub bend: bool,
}
impl Default for TraceOpts {
    fn default() -> Self {
        TraceOpts { pad: 5.0, max_hops: 3, min_len: 2.0, ang: 0.0, all: false, ring: false, bend: false }
    }
}

/// A label's leader: a thin line leaving the label's box (not lying along it), followed end to end -> its far end.
pub fn leader_of_label(bx: Rect, lw: &Linework, thin: &dyn Fn(&Seg) -> bool, o: &TraceOpts) -> Option<Pt> {
    trace_leader(bx, lw, thin, o).and_then(|t| t.0)
}

/// The leaders of a view's labels, whatever pen they are drawn in (indices into the linework's segments).
pub fn label_leaders(lines: &[Line], lw: &Linework, region: Option<Rect>) -> Vec<usize> {
    let mut out: Vec<usize> = vec![];
    let mut seen = HashSet::new();
    for l in lines {
        if region.is_some_and(|r| !(l.cx >= r[0] && l.cx <= r[2] && l.cy >= r[1] && l.cy <= r[3])) {
            continue;
        }
        let t = l.t.trim();
        if t.is_empty() {
            continue;
        }
        let ring = RING_TEXT.is_match(t);
        let size = if l.size != 0.0 { l.size } else { 6.0 };
        let pad = if ring { 5f64.max(1.6 * size) } else if l.ocr.is_none() { 5.0 } else { 5f64.max(0.7 * l.size) };
        if let Some((_, used)) = trace_leader([l.x0, l.y0, l.x1, l.y1], lw, &|_| true, &TraceOpts { ang: l.ang, pad, ring, bend: true, ..Default::default() }) {
            for g in used {
                if seen.insert(g) {
                    out.push(g);
                }
            }
        }
    }
    out
}

/// Where a label's leader ends, whatever pen it is drawn in.
pub fn any_leader_end(bx: Rect, ang: f64, lw: &Linework) -> Option<Pt> {
    trace_leader(bx, lw, &|_| true, &TraceOpts { ang, pad: 5.0, ..Default::default() }).and_then(|t| t.0)
}

/// A stretch whose two walls are both leaders for most of its length: two labels' leaders side by side, not a duct.
pub fn on_leaders(st: &Stretch, leader_segs: &[&Seg], tol: f64, share: f64, unlabeled: bool) -> bool {
    let l = (st.b[0] - st.a[0]).jhypot(st.b[1] - st.a[1]);
    if !(l > 0.0) || leader_segs.is_empty() {
        return false;
    }
    let half = st.d_pt / 2.0;
    let mut cover: [Vec<[f64; 2]>; 2] = [vec![], vec![]];
    for g in leader_segs {
        let (gx, gy) = (g.x2 - g.x1, g.y2 - g.y1);
        let gl = gx.jhypot(gy);
        if gl < 1.0 || ((gx * st.dir[0] + gy * st.dir[1]) / gl).abs() < 0.99 {
            continue;
        }
        let t1 = (g.x1 - st.a[0]) * st.dir[0] + (g.y1 - st.a[1]) * st.dir[1];
        let t2 = (g.x2 - st.a[0]) * st.dir[0] + (g.y2 - st.a[1]) * st.dir[1];
        let (lo, hi) = (0f64.max(t1.min(t2)), l.min(t1.max(t2)));
        if !(hi > lo) || (t2 - t1).abs() < 1e-9 {
            continue;
        }
        let o1 = (g.x1 - st.a[0]) * st.nrm[0] + (g.y1 - st.a[1]) * st.nrm[1];
        let o2 = (g.x2 - st.a[0]) * st.nrm[0] + (g.y2 - st.a[1]) * st.nrm[1];
        let o_at = |t: f64| o1 + ((o2 - o1) * (t - t1)) / (t2 - t1);
        let (p, q) = (o_at(lo), o_at(hi));
        if (p - half).abs() <= tol && (q - half).abs() <= tol {
            cover[0].push([lo, hi]);
        } else if (p + half).abs() <= tol && (q + half).abs() <= tol {
            cover[1].push([lo, hi]);
        }
    }
    let covered = |iv: &mut Vec<[f64; 2]>| {
        iv.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut sum = 0.0;
        let mut cur: Option<[f64; 2]> = None;
        for &[lo, hi] in iv.iter() {
            match cur.as_mut() {
                Some(c) if lo <= c[1] => c[1] = c[1].max(hi),
                _ => {
                    if let Some(c) = cur {
                        sum += c[1] - c[0];
                    }
                    cur = Some([lo, hi]);
                }
            }
        }
        sum + cur.map(|c| c[1] - c[0]).unwrap_or(0.0)
    };
    let [mut a, mut b] = cover;
    let (c0, c1) = (covered(&mut a), covered(&mut b));
    if c0 >= share * l && c1 >= share * l {
        return true;
    }
    unlabeled && c0.max(c1) >= 0.8 * l && c0.min(c1) >= 0.4 * l
}

struct Start {
    g: usize,
    l: f64,
    end: Pt,
    o: f64,
    v: f64,
}

/// leaderOfLabel's work -> (its far end, at an arrowhead's tip; its segments).
pub fn trace_leader(bx: Rect, lw: &Linework, thin: &dyn Fn(&Seg) -> bool, o: &TraceOpts) -> Option<(Option<Pt>, Vec<usize>)> {
    let [x0, y0, x1, y1] = bx;
    let pad = o.pad;
    let segs = lw.segs;
    let index = lw.index;
    let near = |x: f64, y: f64| x >= x0 - pad && x <= x1 + pad && y >= y0 - pad && y <= y1 + pad;
    let across = ((((o.ang % 180.0) + 180.0) % 180.0) - 90.0).abs() < if o.ring { 5.0 } else { 1.0 };
    let off = |x: f64, y: f64| if across { (x - (x0 + x1) / 2.0).abs() } else { (y - (y0 + y1) / 2.0).abs() };
    let over = |x: f64, y: f64| if across { 0f64.max(y0 - y).max(y - y1) } else { 0f64.max(x0 - x).max(x - x1) };
    let shapes = lw.small_shapes();
    let mut start: Option<Start> = None;
    let mut starts: Vec<Start> = vec![];
    for i in index.query(x0 - pad, y0 - pad, x1 + pad, y1 + pad) {
        let g = &segs[i];
        if !thin(g) || shapes.contains(&g.p) {
            continue;
        }
        let l = (g.x2 - g.x1).jhypot(g.y2 - g.y1);
        if l < o.min_len {
            continue;
        }
        let (a, b) = (near(g.x1, g.y1), near(g.x2, g.y2));
        if a == b {
            continue;
        }
        let end = if a { [g.x2, g.y2] } else { [g.x1, g.y1] };
        let oo = if a { off(g.x1, g.y1) } else { off(g.x2, g.y2) };
        let v = if a { over(g.x1, g.y1) } else { over(g.x2, g.y2) };
        starts.push(Start { g: i, l, end, o: oo, v });
        let better = match &start {
            None => true,
            Some(s) => oo < s.o - 0.5 || ((oo - s.o).abs() <= 0.5 && (v < s.v - 0.5 || ((v - s.v).abs() <= 0.5 && l > s.l))),
        };
        if better {
            start = Some(Start { g: i, l, end, o: oo, v });
        }
    }
    let start = start?;
    let follow = |st: &Start| -> Option<(Pt, Vec<usize>)> {
        let mut used = vec![st.g];
        let [mut x, mut y] = st.end;
        let mut run = st.l;
        let g0 = &segs[st.g];
        let from = if near(g0.x1, g0.y1) { [g0.x1, g0.y1] } else { [g0.x2, g0.y2] };
        let mut dir = [(st.end[0] - from[0]) / st.l, (st.end[1] - from[1]) / st.l];
        let mut bent = false;
        for hop in 0..o.max_hops + 8 {
            let mut next: Option<(usize, Pt, Pt)> = None;
            let mut late: Option<(usize, Pt, Pt)> = None;
            let mut meet = 0;
            for i in index.query(x - 1.0, y - 1.0, x + 1.0, y + 1.0) {
                let g = &segs[i];
                let l = (g.x2 - g.x1).jhypot(g.y2 - g.y1);
                if used.contains(&i) || !thin(g) || l < 0.8 || shapes.contains(&g.p) {
                    continue;
                }
                let end = if (g.x1 - x).jhypot(g.y1 - y) < 0.8 {
                    [g.x2, g.y2]
                } else if (g.x2 - x).jhypot(g.y2 - y) < 0.8 {
                    [g.x1, g.y1]
                } else {
                    continue;
                };
                meet += 1;
                let d2 = [(end[0] - x) / l, (end[1] - y) / l];
                let c = d2[0] * dir[0] + d2[1] * dir[1];
                let straight = c > (3.0 * DEG).cos();
                if !straight && (run >= 24.0 || hop >= o.max_hops) {
                    if o.bend && !bent && c < (15.0 * DEG).cos() && c > (75.0 * DEG).cos() {
                        late = Some((i, end, d2));
                    }
                    continue;
                }
                next = Some((i, end, d2));
                break;
            }
            if next.is_none() && late.is_some() && meet == 1 {
                next = late;
                bent = true;
            }
            let Some((i, end, d2)) = next else { break };
            dir = d2;
            used.push(i);
            run += (end[0] - x).jhypot(end[1] - y);
            [x, y] = end;
        }
        if near(x, y) {
            return None;
        }
        Some((arrow_tip([x, y], dir, lw, 12.0, 4.0).unwrap_or([x, y]), used))
    };
    if o.all {
        let best = follow(&start);
        let mut used: Vec<usize> = best.as_ref().map(|b| b.1.clone()).unwrap_or_default();
        for st in &starts {
            if st.g == start.g && st.end == start.end {
                continue;
            }
            if let Some((_, u)) = follow(st) {
                for g in u {
                    if !used.contains(&g) {
                        used.push(g);
                    }
                }
            }
        }
        return match best {
            Some((at, _)) => Some((Some(at), used)),
            None if !used.is_empty() => Some((None, used)),
            None => None,
        };
    }
    follow(&start).map(|(at, used)| (Some(at), used))
}

/// The tip of an arrowhead at a leader's end, or None: a small shape of its own lying wholly ahead of the end coming to
/// a point on the leader's line 2.5 points or more ahead. A dot drawn round the end lies half behind it: no arrowhead.
pub fn arrow_tip(p: Pt, dir: Pt, lw: &Linework, len: f64, half: f64) -> Option<Pt> {
    let counts = lw.path_counts();
    let [px, py] = p;
    let tl = |x: f64, y: f64| ((x - px) * dir[0] + (y - py) * dir[1], ((x - px) * dir[1] - (y - py) * dir[0]).abs());
    let mut shapes: Vec<(usize, usize, bool, Option<(f64, f64)>)> = vec![];
    for i in lw.index.query(px - len - 2.0, py - len - 2.0, px + len + 2.0, py + len + 2.0) {
        let g = &lw.segs[i];
        let k = match shapes.iter().position(|e| e.0 == g.p) {
            Some(k) => k,
            None => {
                shapes.push((g.p, 0, true, None));
                shapes.len() - 1
            }
        };
        let e = &mut shapes[k];
        e.1 += 1;
        for (t, l) in [tl(g.x1, g.y1), tl(g.x2, g.y2)] {
            if t < -0.75 || t > len || l > half {
                e.2 = false;
            } else if e.3.is_none_or(|tip| t > tip.0) {
                e.3 = Some((t, l));
            }
        }
    }
    let mut best: Option<f64> = None;
    for (pid, n, ok, tip) in shapes {
        let Some(tip) = tip else { continue };
        if !ok || n < 2 || Some(&n) != counts.get(&pid) || tip.0 < 2.5 || tip.1 > 1.2 {
            continue;
        }
        if best.is_none_or(|b| tip.0 > b) {
            best = Some(tip.0);
        }
    }
    best.map(|b| [px + b * dir[0], py + b * dir[1]])
}

/// Straight stretches: collinear bands of one width joined across short gaps.
pub fn stretches_of(bands: &[Band], pt_per_ft: Option<f64>, lw: Option<&Linework>) -> Vec<Stretch> {
    let mut sorted: Vec<usize> = (0..bands.len()).collect();
    sorted.sort_by(|&a, &b| bands[a].theta.total_cmp(&bands[b].theta).then(bands[a].rho.total_cmp(&bands[b].rho)).then(bands[a].u0.total_cmp(&bands[b].u0)));
    let d_tol = |d: f64| match pt_per_ft {
        Some(p) if p != 0.0 => 0.3f64.max((1.25 / 12.0) * p),
        _ => 0.6f64.max(0.1 * d),
    };
    let flare = |b: &Band, x: &Band, t: f64| -> bool {
        let Some(lw) = lw else { return false };
        let p = [b.dir[0] * t + b.nrm[0] * b.rho, b.dir[1] * t + b.nrm[1] * b.rho];
        let r = x.d / 2.0 + 2.0 * b.d + 3.0;
        for i in lw.index.query(p[0] - r, p[1] - r, p[0] + r, p[1] + r) {
            let g = &lw.segs[i];
            let (gx, gy) = (g.x2 - g.x1, g.y2 - g.y1);
            let l = gx.jhypot(gy);
            if l < 0.25 * b.d || l > 2.0 * b.d + 4.0 {
                continue;
            }
            let k = ((gx * b.dir[0] + gy * b.dir[1]) / l).abs();
            if !(0.3..=0.95).contains(&k) {
                continue;
            }
            let ends: Vec<(f64, f64)> = [(g.x1, g.y1), (g.x2, g.y2)].iter().map(|&(px, py)| (x.nrm[0] * px + x.nrm[1] * py - x.rho, b.nrm[0] * px + b.nrm[1] * py - b.rho)).collect();
            for (a, bb) in [(ends[0], ends[1]), (ends[1], ends[0])] {
                let (aw, av, bw, bv) = (a.0, a.1, bb.0, bb.1);
                if (bw.abs() - x.d / 2.0).abs() > 1.5 || aw.abs() < x.d / 2.0 + 0.5 {
                    continue;
                }
                if sgn(aw) != sgn(bw) {
                    continue;
                }
                if (av.abs() - b.d / 2.0).abs() > 1.5f64.max(0.15 * b.d) || bv.abs() < av.abs() + 0.5 || sgn(av) != sgn(bv) {
                    continue;
                }
                return true;
            }
        }
        false
    };
    let across = |b: &Band, g0: f64, g1: f64| -> bool {
        if g1 - g0 < 1.0 {
            return false;
        }
        for x in bands {
            let c = x.nrm[0] * b.dir[0] + x.nrm[1] * b.dir[1];
            if c.abs() < (12.0 * DEG).cos() {
                continue;
            }
            let t = (x.rho - b.rho * (x.nrm[0] * b.nrm[0] + x.nrm[1] * b.nrm[1])) / c;
            let half = x.d / 2.0 / c.abs();
            if t - half < g0 - 1.5 || t + half > g1 + 1.5 || 2.0 * half < 0.4 * (g1 - g0) {
                continue;
            }
            let p = [b.dir[0] * t + b.nrm[0] * b.rho, b.dir[1] * t + b.nrm[1] * b.rho];
            let u = x.dir[0] * p[0] + x.dir[1] * p[1];
            if x.u0 <= u - b.d / 2.0 - 0.5 && x.u1 >= u + b.d / 2.0 + 0.5 && flare(b, x, t) {
                return true;
            }
        }
        false
    };
    let mut used = vec![false; bands.len()];
    let mut out = vec![];
    for &bi in &sorted {
        if used[bi] {
            continue;
        }
        used[bi] = true;
        let b = &bands[bi];
        let mut group = vec![bi];
        let (mut u0, mut u1) = (b.u0, b.u1);
        let mut grown = true;
        while grown {
            grown = false;
            for &ci in &sorted {
                if used[ci] {
                    continue;
                }
                let c = &bands[ci];
                if (c.theta - b.theta).abs() > 0.8 * DEG || (c.rho - b.rho).abs() > 0.6f64.max(0.12 * b.d) || (c.d - b.d).abs() > d_tol(b.d) {
                    continue;
                }
                if c.u0 > u1 + (2.0 * b.d).max(6.0) || c.u1 < u0 - (2.0 * b.d).max(6.0) {
                    continue;
                }
                if (c.u0 > u1 && across(b, u1, c.u0)) || (c.u1 < u0 && across(b, c.u1, u0)) {
                    continue;
                }
                used[ci] = true;
                group.push(ci);
                u0 = u0.min(c.u0);
                u1 = u1.max(c.u1);
                grown = true;
            }
        }
        let tl: f64 = group.iter().map(|&g| bands[g].u1 - bands[g].u0).sum();
        let d_pt = group.iter().map(|&g| bands[g].d * (bands[g].u1 - bands[g].u0)).sum::<f64>() / tl;
        let rho = group.iter().map(|&g| bands[g].rho * (bands[g].u1 - bands[g].u0)).sum::<f64>() / tl;
        out.push(Stretch {
            theta: b.theta,
            rho,
            u0,
            u1,
            dir: b.dir,
            nrm: b.nrm,
            d_pt,
            w_in: pt_per_ft.filter(|p| *p != 0.0).map(|p| (d_pt / p) * 12.0),
            a: [b.dir[0] * u0 + b.nrm[0] * rho, b.dir[1] * u0 + b.nrm[1] * rho],
            b: [b.dir[0] * u1 + b.nrm[0] * rho, b.dir[1] * u1 + b.nrm[1] * rho],
            bands: group.iter().map(|&g| bands[g].clone()).collect(),
            ..Default::default()
        });
    }
    out
}

/// Distance from a point to a stretch's centreline, how far across, and where along it (0..1).
pub fn to_stretch(st: &Stretch, x: f64, y: f64) -> (f64, f64, f64) {
    let (u, r) = (st.dir[0] * x + st.dir[1] * y, st.nrm[0] * x + st.nrm[1] * y);
    let t = (u - st.u0) / 1e-9f64.max(st.u1 - st.u0);
    let du = if u < st.u0 { st.u0 - u } else if u > st.u1 { u - st.u1 } else { 0.0 };
    (du.jhypot(r - st.rho), (r - st.rho).abs(), t)
}

/// (round 7) Whether a view's ducts are drawn at another scale than its title says, from their size labels -> the
/// factor the view's points per foot is out by, or None.
pub fn scale_from_labels(stretches: &[Stretch], labels: &[Label], pt_per_ft: Option<f64>) -> Option<f64> {
    let ppf = pt_per_ft.filter(|p| *p != 0.0)?;
    if stretches.is_empty() {
        return None;
    }
    let rs = [0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.75, 1.0, 4.0 / 3.0, 1.5, 2.0, 3.0, 4.0];
    let mut votes = vec![0usize; rs.len()];
    let mut said = 0;
    for l in labels {
        let Some(sz) = size_label(&l.text) else { continue };
        if sz.w == 0.0 {
            continue;
        }
        let pts: Vec<Pt> = match l.at {
            Some(at) => vec![at, [l.x, l.y]],
            None => vec![[l.x, l.y]],
        };
        let mut best: Option<(usize, f64)> = None;
        for (si, st) in stretches.iter().enumerate() {
            for (k, p) in pts.iter().enumerate() {
                let q = to_stretch(st, p[0], p[1]);
                let lsz = if l.size != 0.0 { l.size } else { 9.0 };
                let reach = if k == 0 && l.at.is_some() { st.d_pt / 2.0 + 4.0 } else { st.d_pt / 2.0 + 3.2 * lsz };
                if q.0 <= reach && best.is_none_or(|b| q.0 < b.1) {
                    best = Some((si, q.0));
                }
            }
        }
        let Some((si, _)) = best else { continue };
        said += 1;
        let w_pt = (sz.w / 12.0) * ppf;
        for (k, r) in rs.iter().enumerate() {
            if (stretches[si].d_pt - r * w_pt).abs() <= 1f64.max(0.07 * r * w_pt) {
                votes[k] += 1;
            }
        }
    }
    let one = votes[5];
    let mut top: Option<(f64, usize)> = None;
    for (k, &r) in rs.iter().enumerate() {
        if r != 1.0 && top.is_none_or(|t| votes[k] > t.1) {
            top = Some((r, votes[k]));
        }
    }
    let (r, n) = top?;
    if n < 2 || n < 3 * one || (n as f64) < 0.6 * said as f64 {
        return None;
    }
    Some(r)
}

/// Each stretch's size from the labels: the size text nearest it whose plan width agrees with the drawn width. A
/// stretch two labels of one plan width and different depths both fit is cut between them.
pub fn label_stretches(mut stretches: Vec<Stretch>, labels: &[Label], pt_per_ft: Option<f64>) -> Vec<Stretch> {
    struct Pair {
        li: usize,
        si: usize,
        c: f64,
        sz: SizeLabel,
        u: f64,
        agree: f64,
    }
    let mut pairs = vec![];
    let tol = |w: f64| 1.4f64.max(0.07 * w);
    for (li, l) in labels.iter().enumerate() {
        let Some(sz) = size_label(&l.text) else { continue };
        let lsz = if l.size != 0.0 { l.size } else { 9.0 };
        for (si, st) in stretches.iter().enumerate() {
            let pts: Vec<Pt> = match l.at {
                Some(at) => vec![at, [l.x, l.y]],
                None => vec![[l.x, l.y]],
            };
            for (k, p) in pts.iter().enumerate() {
                let (dist, acr, _) = to_stretch(st, p[0], p[1]);
                let lead = k == 0 && l.at.is_some();
                let reach = if lead { st.d_pt / 2.0 + 4.0 } else { st.d_pt / 2.0 + 3.2 * lsz };
                if dist > reach {
                    continue;
                }
                let agree = match st.w_in {
                    None => 1.0,
                    Some(w) if (sz.w - w).abs() <= tol(sz.w) => 1.0,
                    Some(w) if (sz.d - w).abs() <= tol(sz.d) => 0.5,
                    _ => 0.0,
                };
                if agree == 0.0 {
                    continue;
                }
                if agree != 1.0 && !lead && acr > st.d_pt / 2.0 + 0.6 * lsz {
                    continue;
                }
                let la = (l.ang * DEG) % PI;
                let along = (la - st.theta).abs() < 5.0 * DEG || ((la - st.theta).abs() - PI).abs() < 5.0 * DEG;
                let u = st.dir[0] * p[0] + st.dir[1] * p[1];
                let c = dist / ((if agree == 1.0 { 1.0 } else { 0.25 }) * (if along { 1.4 } else { 1.0 })) + if lead { 0.0 } else { 2.0 };
                pairs.push(Pair { li, si, c, sz: sz.clone(), u, agree });
            }
        }
    }
    pairs.sort_by(|a, b| a.c.total_cmp(&b.c));
    let mut l_done: HashSet<usize> = HashSet::new();
    let mut s_done: HashMap<usize, usize> = HashMap::new(); // stretch -> pair index
    let mut second = vec![];
    for (pi, p) in pairs.iter().enumerate() {
        if l_done.contains(&p.li) {
            continue;
        }
        if s_done.contains_key(&p.si) {
            second.push(pi);
            continue;
        }
        l_done.insert(p.li);
        s_done.insert(p.si, pi);
        let st = &mut stretches[p.si];
        st.size = Some(p.sz.size());
        st.label = Some(labels[p.li].text.clone());
        st.li = Some(p.li);
        if p.agree != 1.0 {
            st.size_by_depth = true;
        }
        if let Some(s) = &p.sz.sys {
            st.sys = Some(s.clone());
            st.sys_from = Some("label".into());
        }
        if let Some(m) = &p.sz.mat {
            st.mat = Some(m.clone());
        }
        if let Some(d) = &p.sz.deck {
            st.deck = Some(d.clone());
        }
        if p.sz.existing {
            st.existing = true;
        }
        if let Some(w) = &p.sz.wall {
            st.wall = Some(w.clone());
        }
        if let Some(s) = &p.sz.service {
            st.service = Some(s.clone());
        }
    }
    let ft = pt_per_ft.filter(|p| *p != 0.0).unwrap_or(9.0);
    let mut more_keys: Vec<usize> = vec![];
    let mut more: HashMap<usize, Vec<usize>> = HashMap::new();
    for &pi in &second {
        let p = &pairs[pi];
        if l_done.contains(&p.li) || p.agree != 1.0 {
            continue;
        }
        let st = &stretches[p.si];
        let Some(sz) = &st.size else { continue };
        if sz.shape != p.sz.shape || sz.w != p.sz.w {
            continue;
        }
        if p.u < st.u0 - 2.0 || p.u > st.u1 + 2.0 {
            continue;
        }
        if !more.contains_key(&p.si) {
            more_keys.push(p.si);
        }
        more.entry(p.si).or_default().push(pi);
    }
    let mut splits: HashMap<usize, Vec<usize>> = HashMap::new();
    for si in more_keys {
        let list = &more[&si];
        let st = &stretches[si];
        let first = s_done[&si];
        let same = |a: &Pair, b: &Pair| a.sz.d == b.sz.d && a.sz.sys.clone().or(st.sys.clone()) == b.sz.sys.clone().or(st.sys.clone());
        let mut all = vec![first];
        let mut seen_li = HashSet::new();
        for &pi in list {
            if seen_li.insert(pairs[pi].li) {
                all.push(pi);
            }
        }
        all.sort_by(|a, b| pairs[*a].u.total_cmp(&pairs[*b].u));
        let mut keep: Vec<usize> = vec![];
        for pi in all {
            if let Some(&prev) = keep.last() {
                if same(&pairs[prev], &pairs[pi]) || (pairs[pi].u - pairs[prev].u).abs() < 2.0 * ft {
                    if pi == first {
                        *keep.last_mut().unwrap() = pi;
                    }
                    continue;
                }
            }
            keep.push(pi);
        }
        if keep.len() < 2 || !keep.contains(&first) {
            continue;
        }
        for &pi in &keep {
            l_done.insert(pairs[pi].li);
        }
        splits.insert(si, keep);
    }
    if splits.is_empty() {
        return stretches;
    }
    let mut out = vec![];
    for (si, st) in stretches.into_iter().enumerate() {
        let Some(keep) = splits.get(&si) else {
            out.push(st);
            continue;
        };
        let mut cuts = vec![];
        for i in 0..keep.len() - 1 {
            let (lo, hi) = (pairs[keep[i]].u, pairs[keep[i + 1]].u);
            let mid = (lo + hi) / 2.0;
            let (mut cut, mut best) = (mid, f64::INFINITY);
            for b in &st.bands {
                for w in &b.rung_walls {
                    let m = [(w.dir[0] * (w.u0 + w.u1)) / 2.0 + w.nrm[0] * w.rho, (w.dir[1] * (w.u0 + w.u1)) / 2.0 + w.nrm[1] * w.rho];
                    let u = st.dir[0] * m[0] + st.dir[1] * m[1];
                    if u <= lo + 2.0 || u >= hi - 2.0 {
                        continue;
                    }
                    if (u - mid).abs() < best {
                        best = (u - mid).abs();
                        cut = u;
                    }
                }
            }
            cuts.push((st.u0 + 1.0).max((st.u1 - 1.0).min(cut)));
        }
        let mut edges = vec![st.u0];
        edges.extend(cuts);
        edges.push(st.u1);
        for (i, &pi) in keep.iter().enumerate() {
            let (u0, u1) = (edges[i], edges[i + 1]);
            if u1 - u0 < 1.0 {
                continue;
            }
            let q = &pairs[pi];
            let mut x = st.clone();
            x.u0 = u0;
            x.u1 = u1;
            x.a = [st.dir[0] * u0 + st.nrm[0] * st.rho, st.dir[1] * u0 + st.nrm[1] * st.rho];
            x.b = [st.dir[0] * u1 + st.nrm[0] * st.rho, st.dir[1] * u1 + st.nrm[1] * st.rho];
            x.size = Some(q.sz.size());
            x.label = Some(labels[q.li].text.clone());
            if let Some(s) = &q.sz.sys {
                x.sys = Some(s.clone());
                x.sys_from = Some("label".into());
            }
            x.mat = q.sz.mat.clone();
            x.wall = q.sz.wall.clone();
            x.deck = q.sz.deck.clone();
            x.service = q.sz.service.clone();
            out.push(x);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use almosttakeoff_geom::SegIndex;

    fn s(x1: f64, y1: f64, x2: f64, y2: f64) -> Seg {
        Seg::new(x1, y1, x2, y2)
    }
    fn bands_of(segs: &[Seg]) -> Vec<Band> {
        pair_walls(&walls_default(segs), &PairOpts { min_pt: 2.6, max_pt: 48.0, segs, ..Default::default() })
    }
    fn vertical(bands: &[Band]) -> Vec<[f64; 2]> {
        bands
            .iter()
            .filter(|b| (b.theta.abs() - PI / 2.0).abs() < 0.01)
            .map(|b| {
                let mut v = [js_round(b.faces[0].rho.abs() * 10.0) / 10.0, js_round(b.faces[1].rho.abs() * 10.0) / 10.0];
                v.sort_by(f64::total_cmp);
                v
            })
            .collect()
    }

    #[test]
    fn size_labels_read_every_shape_and_what_the_label_says() {
        let z = size_label("12\"x10\" RA").unwrap();
        assert_eq!((z.shape.as_str(), z.w, z.d, z.sys.as_deref()), ("rect", 12.0, 10.0, Some("RA")));
        let z = size_label("22\"/18\"").unwrap();
        assert_eq!((z.shape.as_str(), z.w, z.d), ("oval", 22.0, 18.0));
        assert!(size_label("3/4\"").is_none(), "a fraction is no flat oval");
        let z = size_label("10\"Ø").unwrap();
        assert_eq!((z.shape.as_str(), z.w), ("round", 10.0));
        let z = size_label("24X12 SA-AL-DW").unwrap();
        assert_eq!((z.mat.as_deref(), z.wall.as_deref()), (Some("aluminum"), Some("double")));
        let z = size_label("18\"x14\" CD (E)").unwrap();
        assert_eq!((z.deck.as_deref(), z.sys.as_deref(), z.existing), (Some("cold"), Some("SA"), true));
        let z = size_label("4\"Ø FLUE").unwrap();
        assert_eq!((z.service.as_deref(), z.sys.as_deref()), (Some("Boiler flue"), Some("EA")));
        assert!(size_label("44X32 RG").is_none(), "a grille's face is no duct size");
        assert!(size_label("OFFICE").is_none());
    }

    #[test]
    fn the_gap_beside_a_ducts_end_does_not_undo_the_duct() {
        let segs = [s(0.0, 0.0, 0.0, 80.0), s(12.0, 0.0, 12.0, 30.0), s(40.0, 16.0, 40.0, 46.0)];
        let pairs = vertical(&bands_of(&segs));
        assert!(pairs.iter().any(|p| p[0] == 0.0 && p[1] == 12.0), "the duct stays ({pairs:?})");
    }

    #[test]
    fn a_wall_broken_by_a_taps_opening_is_one_wall() {
        let segs = [s(0.0, 0.0, 0.0, 100.0), s(12.0, 0.0, 12.0, 40.0), s(12.0, 50.0, 12.0, 100.0), s(0.0, 0.0, 12.0, 0.0), s(0.0, 100.0, 12.0, 100.0)];
        let bands: Vec<Band> = bands_of(&segs).into_iter().filter(|b| (b.theta.abs() - PI / 2.0).abs() < 0.01).collect();
        assert!(!bands.is_empty() && bands.iter().all(|b| b.fit < 0.01 && b.off < 0.01), "well-made pairs");
    }

    #[test]
    fn ducts_packed_side_by_side_are_ducts_but_a_ladder_is_not() {
        let xs = [470.0, 480.6, 490.8, 501.4, 503.4, 512.3];
        let segs: Vec<Seg> = xs.iter().map(|&x| s(x, 0.0, x, 120.0)).collect();
        let pairs = vertical(&bands_of(&segs));
        assert!(pairs.iter().any(|p| (p[0] - 490.8).abs() < 0.2 && (p[1] - 501.4).abs() < 0.2), "the 14\" duct ({pairs:?})");
        let treads: Vec<Seg> = [0.0, 10.0, 20.0, 30.0, 40.0, 50.0].iter().map(|&x| s(x, 0.0, x, 120.0)).collect();
        let tp = vertical(&bands_of(&treads));
        assert!(!tp.iter().any(|p| p[0] == 20.0 || p[0] == 30.0), "no pairs in the middle of the treads ({tp:?})");
    }

    #[test]
    fn a_label_sizes_the_stretch_it_agrees_with_and_a_leader_points_at_it() {
        // two ducts at 9 pt/ft: 12" (9 pt) and 8" (6 pt) wide, a "12x8" label between them nearer the narrow one
        let segs = [s(0.0, 0.0, 100.0, 0.0), s(0.0, 9.0, 100.0, 9.0), s(0.0, 30.0, 100.0, 30.0), s(0.0, 36.0, 100.0, 36.0)];
        let bands = bands_of(&segs);
        let st = stretches_of(&bands, Some(9.0), None);
        assert_eq!(st.len(), 2);
        let labels = vec![Label { text: "12\"x8\"".into(), x: 50.0, y: 22.0, size: 6.0, ..Default::default() }];
        let st = label_stretches(st, &labels, Some(9.0));
        let wide = st.iter().find(|s| s.d_pt > 8.0).unwrap();
        let narrow = st.iter().find(|s| s.d_pt < 8.0).unwrap();
        assert_eq!(wide.size.as_ref().map(|z| z.w), Some(12.0), "the duct drawn 12\" wide takes it");
        assert!(narrow.size.is_none());
        // a leader from a label far off, ending on the narrow duct with a dot: an 8" round there
        let mut lsegs = vec![s(200.0, 33.0, 200.0, 80.0)];
        lsegs.push(s(195.0, 80.0, 205.0, 80.0));
        let ix = SegIndex::new(&lsegs);
        let lw = Linework::new(&lsegs, &ix);
        let at = leader_of_label([190.0, 80.0, 210.0, 86.0], &lw, &|_| true, &TraceOpts::default());
        assert_eq!(at, Some([200.0, 33.0]));
    }

    #[test]
    fn a_line_of_two_sizes_is_two_labels() {
        let w = |t: &str, x0: f64| Word { t: t.into(), x0, x1: x0 + 20.0, y0: 0.0, y1: 6.0, cx: x0 + 10.0, cy: 3.0, size: 6.0, ..Default::default() };
        let words = vec![w("14\"x12\"", 0.0), w("12\"x12\"", 30.0)];
        let line = Line { t: "14\"x12\" 12\"x12\"".into(), words: vec![0, 1], x0: 0.0, x1: 50.0, y0: 0.0, y1: 6.0, cx: 25.0, cy: 3.0, size: 6.0, ..Default::default() };
        let ls = size_labels_of(&[line], &words, None, None, &|_| true);
        assert_eq!(ls.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), vec!["14\"x12\"", "12\"x12\""]);
    }
}
