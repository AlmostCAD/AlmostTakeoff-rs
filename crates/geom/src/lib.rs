//! Geometry helpers for reading plans (geom.js): the page's lines in a grid for quick "what is near here" questions,
//! the axis-aligned lines joined into longer ones, and small vector helpers. Points are page points, y up.

use almosttakeoff_model::JsHypot;
use almosttakeoff_model::{Pg, Seg};
use std::collections::{HashMap, HashSet};

/// The page's drawn lines worth reading: stroked lines, and the outlines of filled shapes that are not white masks
/// (#fXfXfX fills); never a letter's strokes OCR read as text.
pub fn drawn_segs(pg: &Pg) -> Vec<Seg> {
    let keep: Vec<bool> = pg.paths.iter().map(|p| p.paint != "f" || !white_mask(&p.fill)).collect();
    pg.segs.iter().filter(|s| keep.get(s.p).copied().unwrap_or(false) && !s.ocr_text).cloned().collect()
}

/// /^#f[0-9a-f]f[0-9a-f]f[0-9a-f]$/i
fn white_mask(c: &str) -> bool {
    let b = c.as_bytes();
    b.len() == 7 && b[0] == b'#' && [1, 3, 5].iter().all(|&i| b[i].eq_ignore_ascii_case(&b'f') && b[i + 1].is_ascii_hexdigit())
}

/// A segment's identity in a set: its ends and its path (the JS engine keeps the objects; here two segments drawn
/// exactly alike by one path are one).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SegKey(u64, u64, u64, u64, usize);
impl SegKey {
    pub fn of(s: &Seg) -> Self {
        SegKey(s.x1.to_bits(), s.y1.to_bits(), s.x2.to_bits(), s.y2.to_bits(), s.p)
    }
}
/// A set of segments by identity.
pub fn seg_set<'a>(segs: impl IntoIterator<Item = &'a Seg>) -> HashSet<SegKey> {
    segs.into_iter().map(SegKey::of).collect()
}

/// A grid over segments: query(x0, y0, x1, y1) -> the indices of the segments whose box meets that box, in the order
/// the JS engine gives them (cell by cell, x then y, each cell in the order the segments were put in).
#[derive(Clone, Debug, Default)]
pub struct SegIndex {
    pub cell: f64,
    boxes: Vec<[f64; 4]>,
    map: HashMap<i64, Vec<usize>>,
}

impl SegIndex {
    pub fn new(segs: &[Seg]) -> Self {
        Self::with_cell(segs, 24.0)
    }
    pub fn with_cell(segs: &[Seg], cell: f64) -> Self {
        let mut map: HashMap<i64, Vec<usize>> = HashMap::new();
        let mut boxes = Vec::with_capacity(segs.len());
        for (i, s) in segs.iter().enumerate() {
            let b = [s.x1.min(s.x2), s.y1.min(s.y2), s.x1.max(s.x2), s.y1.max(s.y2)];
            boxes.push(b);
            if !b.iter().all(|v| v.is_finite()) {
                continue;
            }
            let (x0, x1) = ((b[0] / cell).floor() as i64, (b[2] / cell).floor() as i64);
            let (y0, y1) = ((b[1] / cell).floor() as i64, (b[3] / cell).floor() as i64);
            for gx in x0..=x1 {
                for gy in y0..=y1 {
                    map.entry(gx * 100003 + gy).or_default().push(i);
                }
            }
        }
        SegIndex { cell, boxes, map }
    }

    pub fn len(&self) -> usize {
        self.boxes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    pub fn query(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<usize> {
        let c = self.cell;
        let mut seen = HashSet::new();
        let mut order = Vec::new();
        if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
            return order;
        }
        for gx in ((x0 / c).floor() as i64)..=((x1 / c).floor() as i64) {
            for gy in ((y0 / c).floor() as i64)..=((y1 / c).floor() as i64) {
                if let Some(l) = self.map.get(&(gx * 100003 + gy)) {
                    for &i in l {
                        if seen.insert(i) {
                            order.push(i);
                        }
                    }
                }
            }
        }
        order.retain(|&i| {
            let b = self.boxes[i];
            !(b[2] < x0 || b[0] > x1 || b[3] < y0 || b[1] > y1)
        });
        order
    }
}

pub fn len(s: &Seg) -> f64 {
    (s.x2 - s.x1).jhypot(s.y2 - s.y1)
}

/// The segment's direction in degrees, 0..180.
pub fn ang_deg(s: &Seg) -> f64 {
    ((s.y2 - s.y1).atan2(s.x2 - s.x1).to_degrees() + 360.0) % 180.0
}

/// Distance from a point to a segment.
pub fn dist_to_seg(px: f64, py: f64, s: &Seg) -> f64 {
    let (vx, vy) = (s.x2 - s.x1, s.y2 - s.y1);
    let l2 = vx * vx + vy * vy;
    let t = if l2 > 0.0 { ((px - s.x1) * vx + (py - s.y1) * vy) / l2 } else { 0.0 };
    let t = t.clamp(0.0, 1.0);
    (px - (s.x1 + t * vx)).jhypot(py - (s.y1 + t * vy))
}

/// A horizontal (y) or vertical (x) line of joined pieces: `c` across, `a0..a1` along, `n` pieces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisLine {
    pub c: f64,
    pub a0: f64,
    pub a1: f64,
    pub n: usize,
}

/// Horizontal and vertical lines joined: pieces on one line (within tol across) that touch or overlap (within gap) are
/// one. -> (H: y = c, V: x = c).
pub fn axis_lines(segs: &[Seg], tol: f64, gap: f64, min_len: f64) -> (Vec<AxisLine>, Vec<AxisLine>) {
    let (mut h, mut v) = (vec![], vec![]);
    for s in segs {
        let (dx, dy) = ((s.x2 - s.x1).abs(), (s.y2 - s.y1).abs());
        if dy <= 0.2 && dx >= min_len {
            h.push(AxisLine { c: (s.y1 + s.y2) / 2.0, a0: s.x1.min(s.x2), a1: s.x1.max(s.x2), n: 1 });
        } else if dx <= 0.2 && dy >= min_len {
            v.push(AxisLine { c: (s.x1 + s.x2) / 2.0, a0: s.y1.min(s.y2), a1: s.y1.max(s.y2), n: 1 });
        }
    }
    let join = |mut list: Vec<AxisLine>| {
        list.sort_by(|a, b| a.c.total_cmp(&b.c).then(a.a0.total_cmp(&b.a0)));
        let mut lines = vec![];
        let mut cur: Vec<AxisLine> = vec![];
        let flush = |cur: &mut Vec<AxisLine>, lines: &mut Vec<AxisLine>| {
            if cur.is_empty() {
                return;
            }
            let c = cur.iter().map(|e| e.c).sum::<f64>() / cur.len() as f64;
            cur.sort_by(|a, b| a.a0.total_cmp(&b.a0));
            let mut run: Option<AxisLine> = None;
            for e in cur.iter() {
                match run.as_mut() {
                    Some(r) if e.a0 <= r.a1 + gap => {
                        r.a1 = r.a1.max(e.a1);
                        r.n += 1;
                    }
                    _ => {
                        if let Some(r) = run.take() {
                            lines.push(r);
                        }
                        run = Some(AxisLine { c, a0: e.a0, a1: e.a1, n: 1 });
                    }
                }
            }
            if let Some(r) = run {
                lines.push(r);
            }
            cur.clear();
        };
        for e in list {
            if !cur.is_empty() && e.c - cur[0].c > tol {
                flush(&mut cur, &mut lines);
            }
            cur.push(e);
        }
        flush(&mut cur, &mut lines);
        lines
    };
    (join(h), join(v))
}

/// axis_lines with the JS defaults (tol 0.35, gap 0.6, minLen 0.5).
pub fn axis_lines_default(segs: &[Seg]) -> (Vec<AxisLine>, Vec<AxisLine>) {
    axis_lines(segs, 0.35, 0.6, 0.5)
}

/// Sorted-array lookup: the index of the first value >= v.
pub fn lower_bound<T>(arr: &[T], v: f64, key: impl Fn(&T) -> f64) -> usize {
    let (mut lo, mut hi) = (0, arr.len());
    while lo < hi {
        let m = (lo + hi) >> 1;
        if key(&arr[m]) < v {
            lo = m + 1;
        } else {
            hi = m;
        }
    }
    lo
}

/// How much of the stretch a0..a1 the intervals cover (0..1).
pub fn coverage(intervals: &[[f64; 2]], a0: f64, a1: f64) -> f64 {
    let l = a1 - a0;
    if l <= 0.0 || l.is_nan() {
        return 0.0;
    }
    let mut iv: Vec<[f64; 2]> = intervals.iter().map(|[s, e]| [a0.max(*s), a1.min(*e)]).filter(|[s, e]| e > s).collect();
    iv.sort_by(|p, q| p[0].total_cmp(&q[0]));
    let (mut covered, mut end) = (0.0, a0);
    for [s, e] in iv {
        if e <= end {
            continue;
        }
        covered += e - s.max(end);
        end = e;
    }
    covered / l
}

/// JS `Math.round`: halves round up (toward +inf).
pub fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// The median of a list the JS way: `sorted[len >> 1]` (the upper middle of an even list).
pub fn upper_median(v: &[f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    Some(s[s.len() >> 1])
}

/// Luminance of '#rrggbb' (0.299 r + 0.587 g + 0.114 b), None when not that form.
pub fn lum(c: &str) -> Option<f64> {
    let b = c.as_bytes();
    if b.len() != 7 || b[0] != b'#' || !b[1..].iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let h = |i: usize| u8::from_str_radix(&c[i..i + 2], 16).unwrap() as f64;
    Some(0.299 * h(1) + 0.587 * h(3) + 0.114 * h(5))
}

/// A colour drawn dark (black, not the screened grey of the architecture): luminance under 64, or not '#rrggbb'.
pub fn is_dark(c: &str) -> bool {
    lum(c).is_none_or(|l| l < 64.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_index_finds_what_meets_a_box_and_nothing_else() {
        let segs = vec![Seg::new(0.0, 0.0, 100.0, 0.0), Seg::new(50.0, 50.0, 60.0, 60.0), Seg::new(-30.0, -30.0, -20.0, -20.0), Seg::new(500.0, 0.0, 500.0, 300.0)];
        let ix = SegIndex::new(&segs);
        let mut near = ix.query(40.0, -1.0, 55.0, 55.0);
        near.sort();
        assert_eq!(near, vec![0, 1]);
        assert_eq!(ix.query(-25.0, -25.0, -24.0, -24.0), vec![2], "below zero too");
        assert_eq!(ix.query(499.0, 150.0, 501.0, 151.0), vec![3], "a long line in every cell along it");
        assert!(ix.query(200.0, 200.0, 210.0, 210.0).is_empty());
    }

    #[test]
    fn distance_to_a_segment_is_to_its_nearest_point() {
        let s = Seg::new(0.0, 0.0, 10.0, 0.0);
        assert!((dist_to_seg(5.0, 3.0, &s) - 3.0).abs() < 1e-12);
        assert!((dist_to_seg(13.0, 4.0, &s) - 5.0).abs() < 1e-12, "past its end: to the end");
        assert_eq!(ang_deg(&Seg::new(0.0, 0.0, -1.0, 0.0)), 0.0, "a direction, not a heading");
    }

    #[test]
    fn pieces_on_one_line_join_where_they_touch() {
        let segs = vec![Seg::new(0.0, 10.0, 5.0, 10.0), Seg::new(5.3, 10.1, 9.0, 10.1), Seg::new(20.0, 10.0, 25.0, 10.0), Seg::new(3.0, 0.0, 3.0, 4.0)];
        let (h, v) = axis_lines_default(&segs);
        assert_eq!(h.len(), 2, "a gap of 11 is two lines");
        assert_eq!(h[0].n, 2);
        assert!(h[0].a1 >= 9.0 && h[0].a0 <= 0.0);
        assert_eq!(v.len(), 1);
    }

    #[test]
    fn coverage_counts_overlaps_once() {
        assert!((coverage(&[[0.0, 5.0], [3.0, 8.0], [20.0, 30.0]], 0.0, 10.0) - 0.8).abs() < 1e-12);
        assert_eq!(coverage(&[], 0.0, 10.0), 0.0);
        assert_eq!(lower_bound(&[1.0, 2.0, 2.0, 5.0], 2.0, |x| *x), 1);
    }

    #[test]
    fn white_masks_are_not_drawn() {
        assert!(white_mask("#ffffff") && white_mask("#FeFaFf"));
        assert!(!white_mask("#000000") && !white_mask("#e0ffff"));
        assert!(is_dark("#000000") && !is_dark("#979797") && is_dark("black"));
        assert_eq!(js_round(-2.5), -2.0);
    }
}
