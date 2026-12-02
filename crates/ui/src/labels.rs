//! Where the duct runs' size labels go on the screen: along their run, beside it, never over another label. A label
//! that finds no free place along its run is left out until the sheet is zoomed in far enough for it to fit.

use egui::{Pos2, Rect, Vec2};

/// The places tried along a run, as shares of its length, in order.
const ALONG: [f32; 7] = [0.5, 0.35, 0.65, 0.2, 0.8, 0.08, 0.92];

/// A point at a share `t` of a polyline's length, with the direction of the piece it is on.
fn at_share(pts: &[Pos2], t: f32) -> Option<(Pos2, Vec2)> {
    let lens: Vec<f32> = pts.windows(2).map(|w| (w[1] - w[0]).length()).collect();
    let total: f32 = lens.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let mut want = t * total;
    for (i, l) in lens.iter().enumerate() {
        if want <= *l || i + 1 == lens.len() {
            let d = (pts[i + 1] - pts[i]) / l.max(1e-6);
            return Some((pts[i] + d * want.min(*l), d));
        }
        want -= l;
    }
    None
}

/// Places labels of the given sizes, one per run (screen points), apart from each other and from `keep_clear`.
/// -> for each label, its rectangle, or None where it is left out.
pub fn place(runs: &[(Vec<Pos2>, Vec2)], gap: f32, keep_clear: &[Rect]) -> Vec<Option<Rect>> {
    let mut taken: Vec<Rect> = keep_clear.to_vec();
    let mut out = vec![None; runs.len()];
    // the longest runs first: they have the most room to move along
    let mut order: Vec<usize> = (0..runs.len()).collect();
    let length = |pts: &[Pos2]| pts.windows(2).map(|w| (w[1] - w[0]).length()).sum::<f32>();
    order.sort_by(|&a, &b| length(&runs[b].0).total_cmp(&length(&runs[a].0)));
    for i in order {
        let (pts, size) = &runs[i];
        'found: for t in ALONG {
            let Some((p, d)) = at_share(pts, t) else { break };
            let n = Vec2::new(-d.y, d.x);
            // above or below a level run, left or right of an upright one
            for side in [1.0, -1.0] {
                let off = n * side * (gap + if d.x.abs() >= d.y.abs() { size.y / 2.0 } else { size.x / 2.0 });
                let c = p + off;
                let r = Rect::from_center_size(c, *size);
                if taken.iter().all(|t| !t.intersects(r)) {
                    taken.push(r);
                    out[i] = Some(r);
                    break 'found;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn labels_never_overlap_and_crowded_ones_wait() {
        let size = Vec2::new(60.0, 14.0);
        // two long parallel runs close together, and a short stub under them
        let runs = vec![
            (vec![pos2(0.0, 100.0), pos2(400.0, 100.0)], size),
            (vec![pos2(0.0, 108.0), pos2(400.0, 108.0)], size),
            (vec![pos2(195.0, 104.0), pos2(205.0, 104.0)], size),
        ];
        let placed = place(&runs, 3.0, &[]);
        let rects: Vec<Rect> = placed.iter().flatten().copied().collect();
        assert!(rects.len() >= 2, "the long runs find room along them");
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                assert!(!a.intersects(*b), "{a:?} over {b:?}");
            }
        }
        let alone = place(&runs[2..], 3.0, &[]);
        assert!(alone[0].is_some(), "on its own the stub has room");
        let kept = place(&runs[..1], 3.0, &[Rect::from_min_max(pos2(-50.0, 0.0), pos2(500.0, 200.0))]);
        assert!(kept[0].is_none(), "nothing goes over a place kept clear");
    }
}
