//! The page as it is SHOWN (pageread.js shownFrame, toUserPt, turnPage): /Rotate turns the page clockwise when shown;
//! every point is read in the shown sheet, y up from its bottom left. `to_user_pt` takes a point back to PDF user space
//! (unrotated), the space a PDF viewer and the takeoff sheet use.

use almosttakeoff_model::Pg;

pub const IDENT: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// m1 x m2 (pdf.js order: m2 applied first).
pub fn mul(m1: &[f64; 6], m2: &[f64; 6]) -> [f64; 6] {
    [
        m1[0] * m2[0] + m1[2] * m2[1],
        m1[1] * m2[0] + m1[3] * m2[1],
        m1[0] * m2[2] + m1[2] * m2[3],
        m1[1] * m2[2] + m1[3] * m2[3],
        m1[0] * m2[4] + m1[2] * m2[5] + m1[4],
        m1[1] * m2[4] + m1[3] * m2[5] + m1[5],
    ]
}

/// The scale a matrix draws at (the square root of its determinant's size).
pub fn scale_of(m: &[f64; 6]) -> f64 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
}

/// No -0 (as the JS `+ 0`).
fn nz(v: f64) -> f64 {
    v + 0.0
}

/// The page as it is shown: (PDF user space -> the shown frame, y up, from the shown sheet's bottom left; the shown
/// view).
pub fn shown_frame(view: [f64; 4], rotate: f64) -> ([f64; 6], [f64; 4]) {
    let [x0, y0, x1, y1] = view;
    let r = (((rotate.round() as i64) % 360) + 360) % 360;
    match r {
        90 => ([0.0, -1.0, 1.0, 0.0, nz(-y0), x1], [0.0, 0.0, y1 - y0, x1 - x0]),
        180 => ([-1.0, 0.0, 0.0, -1.0, x1, y1], [0.0, 0.0, x1 - x0, y1 - y0]),
        270 => ([0.0, 1.0, -1.0, 0.0, y1, nz(-x0)], [0.0, 0.0, y1 - y0, x1 - x0]),
        _ => (IDENT, view),
    }
}

/// The inverse of an affine matrix.
pub fn invert_matrix(m: &[f64; 6]) -> [f64; 6] {
    let mut det = m[0] * m[3] - m[1] * m[2];
    if det == 0.0 {
        det = 1.0;
    }
    [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det, (m[2] * m[5] - m[3] * m[4]) / det, (m[1] * m[4] - m[0] * m[5]) / det].map(nz)
}

/// A point of a page read here (the shown frame) back in PDF user space (unrotated).
pub fn to_user_pt(pg: &Pg, x: f64, y: f64) -> [f64; 2] {
    let m = invert_matrix(&pg.shown);
    [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
}

/// A sheet drawn turned on its page read the right way up: every point of the page turned `deg` (90, 180 or 270)
/// further, the way /Rotate turns a page when shown. -> the matrix that took the old points to the new ones.
pub fn turn_page(pg: &mut Pg, deg: f64) -> Option<[f64; 6]> {
    let turn = ((((deg / 90.0).round() as i64 * 90) % 360) + 360) % 360;
    if turn == 0 {
        return None;
    }
    let rot = ((pg.rotate as i64 + turn) % 360) as f64;
    let base = if pg.user_view != [0.0; 4] { pg.user_view } else { pg.view };
    let (fm, fview) = shown_frame(base, rot);
    let d = mul(&fm, &invert_matrix(&pg.shown));
    let p = |x: f64, y: f64| [d[0] * x + d[2] * y + d[4], d[1] * x + d[3] * y + d[5]];
    for g in pg.glyphs.iter_mut() {
        [g.x, g.y] = p(g.x, g.y);
        let (dx, dy) = (d[0] * g.dx + d[2] * g.dy, d[1] * g.dx + d[3] * g.dy);
        g.dx = nz(dx);
        g.dy = nz(dy);
    }
    let rsegs = pg.rsegs.iter_mut().flatten();
    for s in pg.segs.iter_mut().chain(rsegs) {
        [s.x1, s.y1] = p(s.x1, s.y1);
        [s.x2, s.y2] = p(s.x2, s.y2);
    }
    for c in pg.curves.iter_mut() {
        for k in (0..8).step_by(2) {
            [c.q[k], c.q[k + 1]] = p(c.q[k], c.q[k + 1]);
        }
    }
    for im in pg.images.iter_mut() {
        let pts = [p(im.x0, im.y0), p(im.x1, im.y0), p(im.x0, im.y1), p(im.x1, im.y1)];
        im.x0 = pts.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min);
        im.x1 = pts.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max);
        im.y0 = pts.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min);
        im.y1 = pts.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
    }
    pg.view = fview;
    pg.rotate = rot;
    pg.shown = fm;
    pg.turn = Some(((pg.turn.unwrap_or(0.0) as i64 + turn) % 360) as f64);
    Some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_turned_90_shows_landscape_and_maps_back() {
        // a portrait page 612 x 792 turned 90: shown 792 wide, 612 high
        let (m, view) = shown_frame([0.0, 0.0, 612.0, 792.0], 90.0);
        assert_eq!(view, [0.0, 0.0, 792.0, 612.0]);
        // the page's top left (0, 792) is the shown sheet's top right... and its bottom left (0, 0) the shown top left
        let at = |x: f64, y: f64| [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
        assert_eq!(at(0.0, 0.0), [0.0, 612.0]);
        assert_eq!(at(612.0, 792.0), [792.0, 0.0]);
        let pg = Pg { shown: m, ..Default::default() };
        let back = to_user_pt(&pg, 0.0, 612.0);
        assert!(back[0].abs() < 1e-9 && back[1].abs() < 1e-9);
    }

    #[test]
    fn every_turn_keeps_the_sheet_inside_its_view() {
        for r in [0.0, 90.0, 180.0, 270.0] {
            let (m, view) = shown_frame([0.0, 0.0, 612.0, 792.0], r);
            for (x, y) in [(0.0, 0.0), (612.0, 0.0), (0.0, 792.0), (612.0, 792.0), (100.0, 300.0)] {
                let p = [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
                assert!(p[0] >= view[0] - 1e-9 && p[0] <= view[2] + 1e-9 && p[1] >= view[1] - 1e-9 && p[1] <= view[3] + 1e-9, "{r}: {p:?}");
            }
        }
    }
}
