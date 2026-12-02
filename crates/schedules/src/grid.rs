//! Ruled tables (grid.js): the cells a page's horizontal and vertical lines make, the way pdfplumber's "lines" strategy
//! finds them (edges snapped and joined, their crossings, the smallest closed box from each crossing), and the text in
//! each cell. Edges snap only to the line they run along (within 1.5 pt), and rules under 3 pt apart are one in the
//! cells: a page-wide snap pulled one table's rules onto another's (ground truth 20).

use almosttakeoff_model::{Glyph, Pg, Seg};
use almosttakeoff_words::{build_words, js_sort, WordOpts};
use std::collections::{BTreeMap, HashMap, HashSet};

const SNAP_LINE: f64 = 1.5;
const JOIN: f64 = 3.0;
const MIN_EDGE: f64 = 3.0;
const ISECT: f64 = 3.0;
const SLIVER: f64 = 3.0;

/// An edge: its place across (y for a horizontal, x for a vertical) and its extent along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub c: f64,
    pub a0: f64,
    pub a1: f64,
}

/// A table's cell: the rows and columns it spans, its box, its text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub r0: usize,
    pub r1: usize,
    pub c0: usize,
    pub c1: usize,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub lines: Vec<String>,
    pub text: String,
    pub size: f64,
    /// A cell over several rows: its text row by row.
    pub by_row: Option<BTreeMap<usize, String>>,
}

/// A ruled table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub n_rows: usize,
    pub n_cols: usize,
    pub col_x: Vec<f64>,
    /// The rows' rules, top down.
    pub row_y: Vec<f64>,
    pub cells: Vec<Cell>,
    /// grid[r][c] -> the cell index (-1: none).
    pub grid: Vec<Vec<i64>>,
}

impl Table {
    pub fn cell_at(&self, r: usize, c: usize) -> Option<&Cell> {
        let i = *self.grid.get(r)?.get(c)?;
        if i >= 0 { self.cells.get(i as usize) } else { None }
    }
}

fn nz(v: f64) -> f64 {
    v + 0.0
}

fn snap_edges(list: &mut Vec<Edge>) {
    js_sort(list, |a, b| a.c - b.c);
    struct Cl {
        sum: f64,
        a0: f64,
        a1: f64,
        members: Vec<usize>,
    }
    let mut clusters: Vec<Cl> = vec![];
    let mut active: Vec<usize> = vec![];
    for (ei, e) in list.iter().enumerate() {
        active.retain(|&c| clusters[c].sum / clusters[c].members.len() as f64 >= e.c - SNAP_LINE);
        let mut hit = None;
        let mut best = f64::INFINITY;
        for &c in &active {
            let cl = &clusters[c];
            if e.a0 > cl.a1 + JOIN || e.a1 < cl.a0 - JOIN {
                continue;
            }
            let d = (e.c - cl.sum / cl.members.len() as f64).abs();
            if d <= SNAP_LINE && d < best {
                best = d;
                hit = Some(c);
            }
        }
        match hit {
            Some(c) => {
                let cl = &mut clusters[c];
                cl.members.push(ei);
                cl.sum += e.c;
                cl.a0 = cl.a0.min(e.a0);
                cl.a1 = cl.a1.max(e.a1);
            }
            None => {
                clusters.push(Cl { sum: e.c, a0: e.a0, a1: e.a1, members: vec![ei] });
                active.push(clusters.len() - 1);
            }
        }
    }
    for cl in &clusters {
        let m = cl.sum / cl.members.len() as f64;
        for &e in &cl.members {
            list[e].c = m;
        }
    }
}

fn join_edges(list: &[Edge]) -> Vec<Edge> {
    let mut groups: Vec<(f64, Vec<Edge>)> = vec![];
    let mut at: HashMap<u64, usize> = HashMap::new();
    for e in list {
        let k = nz(e.c).to_bits();
        let i = *at.entry(k).or_insert_with(|| {
            groups.push((e.c, vec![]));
            groups.len() - 1
        });
        groups[i].1.push(*e);
    }
    let mut out = vec![];
    for (v, mut l) in groups {
        js_sort(&mut l, |a, b| a.a0 - b.a0);
        let mut cur: Option<Edge> = None;
        for e in l {
            match &mut cur {
                Some(c) if e.a0 <= c.a1 + JOIN => c.a1 = c.a1.max(e.a1),
                _ => {
                    if let Some(c) = cur.take() {
                        out.push(c);
                    }
                    cur = Some(Edge { c: v, a0: e.a0, a1: e.a1 });
                }
            }
        }
        if let Some(c) = cur {
            out.push(c);
        }
    }
    out.into_iter().filter(|e| e.a1 - e.a0 >= MIN_EDGE).collect()
}

/// The page's horizontal and vertical lines, snapped and joined: its drawn lines and the lines read from its pictures
/// (rsegs). region: a box to keep.
pub fn edges_of(pg: &Pg, region: Option<[f64; 4]>) -> (Vec<Edge>, Vec<Edge>) {
    let mut h = vec![];
    let mut v = vec![];
    let in_r = |x: f64, y: f64| region.is_none_or(|r| x >= r[0] - 1.0 && x <= r[2] + 1.0 && y >= r[1] - 1.0 && y <= r[3] + 1.0);
    let rsegs: &[Seg] = pg.rsegs.as_deref().unwrap_or(&[]);
    for s in pg.segs.iter().chain(rsegs.iter()) {
        let (dx, dy) = ((s.x2 - s.x1).abs(), (s.y2 - s.y1).abs());
        if !in_r(s.x1, s.y1) && !in_r(s.x2, s.y2) {
            continue;
        }
        if dy <= 0.5 && dx >= 1.0 {
            h.push(Edge { c: (s.y1 + s.y2) / 2.0, a0: s.x1.min(s.x2), a1: s.x1.max(s.x2) });
        } else if dx <= 0.5 && dy >= 1.0 {
            v.push(Edge { c: (s.x1 + s.x2) / 2.0, a0: s.y1.min(s.y2), a1: s.y1.max(s.y2) });
        }
    }
    snap_edges(&mut h);
    snap_edges(&mut v);
    (join_edges(&h), join_edges(&v))
}

/// The ruled tables a set of edges makes (cells without their text: [`fill_text`]). Tables bigger than `max_area` of
/// the page are the sheet's frame and are dropped.
pub fn find_tables(h: &[Edge], v: &[Edge], page: Option<[f64; 4]>, max_area: f64) -> Vec<Table> {
    // crossings, worked top-down (t = -y) the way pdfplumber does
    #[derive(Clone)]
    struct P {
        x: f64,
        t: f64,
        h: HashSet<usize>,
        v: HashSet<usize>,
    }
    let key = |x: f64, t: f64| (nz(x).to_bits(), nz(t).to_bits());
    let mut pts: Vec<P> = vec![];
    let mut pt_at: HashMap<(u64, u64), usize> = HashMap::new();
    let mut vs: Vec<(usize, Edge)> = v.iter().copied().enumerate().collect();
    js_sort(&mut vs, |a, b| a.1.c - b.1.c);
    let xs: Vec<f64> = vs.iter().map(|e| e.1.c).collect();
    let lower = |val: f64| xs.partition_point(|&x| x < val);
    for (hi, he) in h.iter().enumerate() {
        let mut i = lower(he.a0 - ISECT);
        while i < vs.len() && vs[i].1.c <= he.a1 + ISECT {
            let (vi, ve) = vs[i];
            i += 1;
            if he.c < ve.a0 - ISECT || he.c > ve.a1 + ISECT {
                continue;
            }
            let t = nz(-he.c);
            let k = key(ve.c, t);
            let pi = *pt_at.entry(k).or_insert_with(|| {
                pts.push(P { x: ve.c, t, h: HashSet::new(), v: HashSet::new() });
                pts.len() - 1
            });
            pts[pi].h.insert(hi);
            pts[pi].v.insert(vi);
        }
    }
    let mut by_x: Vec<(u64, Vec<usize>)> = vec![];
    let mut by_t: Vec<(u64, Vec<usize>)> = vec![];
    let mut bx_at: HashMap<u64, usize> = HashMap::new();
    let mut bt_at: HashMap<u64, usize> = HashMap::new();
    for (i, p) in pts.iter().enumerate() {
        let kx = nz(p.x).to_bits();
        let j = *bx_at.entry(kx).or_insert_with(|| {
            by_x.push((kx, vec![]));
            by_x.len() - 1
        });
        by_x[j].1.push(i);
        let kt = nz(p.t).to_bits();
        let j = *bt_at.entry(kt).or_insert_with(|| {
            by_t.push((kt, vec![]));
            by_t.len() - 1
        });
        by_t[j].1.push(i);
    }
    for (_, l) in by_x.iter_mut() {
        js_sort(l, |&a, &b| pts[a].t - pts[b].t);
    }
    for (_, l) in by_t.iter_mut() {
        js_sort(l, |&a, &b| pts[a].x - pts[b].x);
    }
    let share = |a: &HashSet<usize>, b: &HashSet<usize>| a.iter().any(|e| b.contains(e));
    // the smallest closed box from each crossing (its top left corner)
    #[derive(Clone, Copy)]
    struct C {
        x0: f64,
        t0: f64,
        x1: f64,
        t1: f64,
    }
    let mut cells: Vec<C> = vec![];
    for p in &pts {
        let col = &by_x[bx_at[&nz(p.x).to_bits()]].1;
        let row = &by_t[bt_at[&nz(p.t).to_bits()]].1;
        let below: Vec<usize> = col.iter().copied().filter(|&q| pts[q].t > p.t).collect();
        let right: Vec<usize> = row.iter().copied().filter(|&q| pts[q].x > p.x).collect();
        let mut found = None;
        'b: for &b in &below {
            if !share(&p.v, &pts[b].v) {
                continue;
            }
            for &r in &right {
                if !share(&p.h, &pts[r].h) {
                    continue;
                }
                if let Some(&br) = pt_at.get(&key(pts[r].x, pts[b].t)) {
                    if share(&pts[br].v, &pts[r].v) && share(&pts[br].h, &pts[b].h) {
                        found = Some(C { x0: p.x, t0: p.t, x1: pts[r].x, t1: pts[b].t });
                        break 'b;
                    }
                }
            }
        }
        if let Some(f) = found {
            cells.push(f);
        }
    }
    // tables: cells that share corners
    let mut parent: Vec<usize> = (0..cells.len()).collect();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut corner: HashMap<(u64, u64), usize> = HashMap::new();
    for (i, c) in cells.iter().enumerate() {
        for k in [key(c.x0, c.t0), key(c.x1, c.t0), key(c.x0, c.t1), key(c.x1, c.t1)] {
            match corner.get(&k) {
                Some(&o) => {
                    let (a, b) = (find(&mut parent, i), find(&mut parent, o));
                    parent[a] = b;
                }
                None => {
                    corner.insert(k, i);
                }
            }
        }
    }
    let mut groups: Vec<(usize, Vec<C>)> = vec![];
    let mut g_at: HashMap<usize, usize> = HashMap::new();
    for (i, c) in cells.iter().enumerate() {
        let r = find(&mut parent, i);
        let j = *g_at.entry(r).or_insert_with(|| {
            groups.push((r, vec![]));
            groups.len() - 1
        });
        groups[j].1.push(*c);
    }
    let page_area = page.map(|p| (p[2] - p[0]) * (p[3] - p[1])).unwrap_or(f64::INFINITY);
    let mut tables = vec![];
    for (_, cells_of) in groups {
        let x0 = cells_of.iter().map(|c| c.x0).fold(f64::INFINITY, f64::min);
        let x1 = cells_of.iter().map(|c| c.x1).fold(f64::NEG_INFINITY, f64::max);
        let t0 = cells_of.iter().map(|c| c.t0).fold(f64::INFINITY, f64::min);
        let t1 = cells_of.iter().map(|c| c.t1).fold(f64::NEG_INFINITY, f64::max);
        if (x1 - x0) * (t1 - t0) > max_area * page_area {
            continue; // the sheet's frame
        }
        let squash = |vals: Vec<f64>| -> Vec<f64> {
            let mut keep: Vec<f64> = vec![];
            for v in vals {
                if keep.last().is_none_or(|&l| v - l >= SLIVER) {
                    keep.push(v);
                }
            }
            keep
        };
        let uniq = |mut vals: Vec<f64>| -> Vec<f64> {
            let mut seen = HashSet::new();
            vals.retain(|v| seen.insert(nz(*v).to_bits()));
            js_sort(&mut vals, |a, b| a - b);
            vals
        };
        let col_x = squash(uniq(cells_of.iter().flat_map(|c| [c.x0, c.x1]).collect()));
        let row_t = squash(uniq(cells_of.iter().flat_map(|c| [c.t0, c.t1]).collect()));
        let canon = |keep: &[f64], v: f64| -> f64 {
            let mut k = keep[0];
            for &q in keep {
                if q <= v + 1e-9 {
                    k = q;
                } else {
                    break;
                }
            }
            k
        };
        if col_x.is_empty() || row_t.is_empty() {
            continue;
        }
        let mut list: Vec<C> = vec![];
        let mut seen = HashSet::new();
        for c in &cells_of {
            let d = C { x0: canon(&col_x, c.x0), x1: canon(&col_x, c.x1), t0: canon(&row_t, c.t0), t1: canon(&row_t, c.t1) };
            let k = (d.x0.to_bits(), d.x1.to_bits(), d.t0.to_bits(), d.t1.to_bits());
            if d.x1 > d.x0 && d.t1 > d.t0 && seen.insert(k) {
                list.push(d);
            }
        }
        if col_x.len() < 2 || row_t.len() < 2 || list.is_empty() {
            continue;
        }
        let (n_cols, n_rows) = (col_x.len() - 1, row_t.len() - 1);
        let mut grid = vec![vec![-1i64; n_cols]; n_rows];
        js_sort(&mut list, |a, b| {
            let d = a.t0 - b.t0;
            if d != 0.0 && !d.is_nan() { d } else { a.x0 - b.x0 }
        });
        let idx_of = |keep: &[f64], v: f64| keep.iter().position(|&q| q == v).unwrap_or(usize::MAX);
        let mut out: Vec<Cell> = vec![];
        for c in list {
            let cell = Cell { r0: idx_of(&row_t, c.t0), r1: idx_of(&row_t, c.t1), c0: idx_of(&col_x, c.x0), c1: idx_of(&col_x, c.x1), x0: c.x0, x1: c.x1, y0: nz(-c.t1), y1: nz(-c.t0), ..Default::default() };
            let i = out.len() as i64;
            for r in cell.r0..cell.r1.min(n_rows) {
                for k in cell.c0..cell.c1.min(n_cols) {
                    if grid[r][k] < 0 {
                        grid[r][k] = i;
                    }
                }
            }
            out.push(cell);
        }
        tables.push(Table { x0: col_x[0], x1: col_x[n_cols], y0: nz(-row_t[n_rows]), y1: nz(-row_t[0]), n_rows, n_cols, col_x, row_y: row_t.iter().map(|t| nz(-t)).collect(), cells: out, grid });
    }
    js_sort(&mut tables, |a, b| {
        let d = b.y1 - a.y1;
        if d != 0.0 && !d.is_nan() { d } else { a.x0 - b.x0 }
    });
    tables
}

fn line_text(gs: &[Glyph]) -> (Vec<String>, f64) {
    let (_, lines) = build_words(gs, WordOpts::default());
    let size = lines.iter().map(|l| l.size).fold(f64::NEG_INFINITY, f64::max);
    (lines.iter().map(|l| l.t.trim().to_string()).filter(|t| !t.is_empty()).collect(), size)
}

fn squeeze(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Puts the page's text into the tables' cells: each glyph in the cell its middle falls in, read as lines.
pub fn fill_text(tables: &mut [Table], glyphs: &[Glyph]) {
    for tb in tables.iter_mut() {
        let mut per: Vec<Vec<usize>> = vec![vec![]; tb.cells.len()];
        let mut row_of: HashMap<usize, usize> = HashMap::new();
        for (gi, g) in glyphs.iter().enumerate() {
            let mx = g.x + (g.dx * g.adv) / 2.0 - g.dy * 0.3 * g.size;
            let my = g.y + (g.dy * g.adv) / 2.0 + g.dx * 0.3 * g.size;
            if mx < tb.x0 || mx > tb.x1 || my < tb.y0 || my > tb.y1 {
                continue;
            }
            let mut c = 0;
            while c + 1 < tb.n_cols && mx > tb.col_x[c + 1] {
                c += 1;
            }
            let mut r = 0;
            while r + 1 < tb.n_rows && my < tb.row_y[r + 1] {
                r += 1;
            }
            let i = tb.grid.get(r).and_then(|row| row.get(c)).copied().unwrap_or(-1);
            if i >= 0 {
                per[i as usize].push(gi);
                row_of.insert(gi, r);
            }
        }
        for (i, gs) in per.iter().enumerate() {
            if gs.is_empty() {
                continue;
            }
            let own: Vec<Glyph> = gs.iter().map(|&k| glyphs[k].clone()).collect();
            let (lines, size) = line_text(&own);
            let cell = &mut tb.cells[i];
            cell.text = squeeze(&lines.join(" "));
            cell.lines = lines;
            cell.size = size;
            // a cell over several rows: its text row by row too
            if cell.r1 > cell.r0 + 1 {
                let mut by = BTreeMap::new();
                for r in cell.r0..cell.r1 {
                    let rg: Vec<Glyph> = gs.iter().filter(|k| row_of.get(k) == Some(&r)).map(|&k| glyphs[k].clone()).collect();
                    if !rg.is_empty() {
                        let (ls, _) = line_text(&rg);
                        by.insert(r, squeeze(&ls.join(" ")));
                    }
                }
                cell.by_row = Some(by);
            }
        }
    }
}

/// The ruled tables of a page with their text.
pub fn page_tables(pg: &Pg, region: Option<[f64; 4]>) -> Vec<Table> {
    let (h, v) = edges_of(pg, region);
    let mut t = find_tables(&h, &v, Some(pg.view), 0.45);
    fill_text(&mut t, &pg.glyphs);
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use almosttakeoff_model::Seg;

    fn grid_page(rows: usize, cols: usize, w: f64, h: f64) -> Pg {
        let mut segs = vec![];
        for r in 0..=rows {
            let y = 500.0 - r as f64 * h;
            segs.push(Seg::with_path(100.0, y, 100.0 + cols as f64 * w, y, 0));
        }
        for c in 0..=cols {
            let x = 100.0 + c as f64 * w;
            segs.push(Seg::with_path(x, 500.0, x, 500.0 - rows as f64 * h, 0));
        }
        Pg { view: [0.0, 0.0, 1224.0, 792.0], segs, ..Default::default() }
    }

    #[test]
    fn ruled_lines_make_cells() {
        let pg = grid_page(3, 4, 60.0, 20.0);
        let t = page_tables(&pg, None);
        assert_eq!(t.len(), 1);
        assert_eq!((t[0].n_rows, t[0].n_cols), (3, 4));
        assert_eq!(t[0].cells.len(), 12);
        assert!(t[0].row_y[0] > t[0].row_y[1], "rows run top down");
    }

    #[test]
    fn a_rule_drawn_a_hair_off_is_one_rule_and_a_merged_cell_spans() {
        let mut pg = grid_page(2, 3, 60.0, 20.0);
        // the middle rule drawn twice, 1 pt apart
        pg.segs.push(Seg::with_path(100.0, 481.0, 280.0, 481.0, 0));
        let t = page_tables(&pg, None);
        assert_eq!(t[0].n_rows, 2, "no sliver row");
        // a head cell over all three columns: drop the first row's inner rules
        let mut pg = grid_page(2, 3, 60.0, 20.0);
        pg.segs.retain(|s| !(s.x1 == s.x2 && (s.x1 == 160.0 || s.x1 == 220.0)));
        pg.segs.push(Seg::with_path(160.0, 480.0, 160.0, 460.0, 0));
        pg.segs.push(Seg::with_path(220.0, 480.0, 220.0, 460.0, 0));
        let t = page_tables(&pg, None);
        let head = t[0].cell_at(0, 0).unwrap();
        assert_eq!((head.c0, head.c1), (0, 3));
    }
}
