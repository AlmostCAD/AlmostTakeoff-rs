//! Going through the review's rows as the classic review screen does (its ui/app.js `nextToCheck` and `pickAt`):
//! - `next_to_check`: the next row still to check after the row being looked at, through every list in turn (the
//!   list shown first when nothing is picked), round to the start; backwards too;
//! - `pick_at`: the row a click on a sheet lands on - a duct run when the click is near its line, anything else when
//!   it is inside its box (with a little room) - the list shown first, then the smallest box.
//! Both are held to the classic code itself (tests/fixtures/review-walk.json, written by tools/review-walk.mjs, which
//! runs the two methods cut out of the classic app.js on the made-up sets).

use crate::model::{Model, Row, Status};
use crate::review::{effective, Review};
use almosttakeoff_model::js_hypot;

/// The next row to check after `current` (none: from the start of the list shown, `list`; none shown: the first
/// list), or the one before it when `back`. None when nothing is left to check.
pub fn next_to_check<'a>(model: &'a Model, review: &Review, current: Option<&str>, list: Option<&str>, back: bool) -> Option<&'a Row> {
    let order: Vec<&Row> = model.lists.iter().flat_map(|l| l.rows.iter()).collect();
    let check = |r: &Row| effective(r, review).status == Status::Check;
    if !order.iter().any(|r| check(r)) {
        return None;
    }
    let n = order.len() as i64;
    let mut i = current.and_then(|id| order.iter().position(|r| r.id == id)).map(|i| i as i64).unwrap_or(-1);
    if i < 0 {
        // from the start of the list on show
        let first = list.and_then(|l| order.iter().position(|r| r.list == l)).map(|i| i as i64).unwrap_or(-1);
        i = if first < 0 {
            if back {
                0
            } else {
                n - 1
            }
        } else if back {
            first
        } else {
            first - 1
        };
    }
    (1..=n).map(|k| order[((i + if back { -k } else { k }).rem_euclid(n)) as usize]).find(|r| check(r))
}

/// The row a click at (x, y) on page n lands on (sheet points), `tol` the room around a box or a line (the classic's
/// `max(1.5, 6 / zoom)`): the list shown first, then the smallest box.
pub fn pick_at<'a>(model: &'a Model, list: Option<&str>, n: usize, x: f64, y: f64, tol: f64) -> Option<&'a Row> {
    let near = |r: &Row| -> bool {
        let Some(b) = r.bx else { return false };
        if r.page != Some(n) {
            return false;
        }
        if let Some(line) = r.line.as_ref().filter(|l| l.len() > 1) {
            return line.windows(2).any(|w| {
                let ([ax, ay], [bx, by]) = (w[0], w[1]);
                let (dx, dy) = (bx - ax, by - ay);
                let l = dx * dx + dy * dy;
                let l = if l == 0.0 { 1.0 } else { l };
                let t = (((x - ax) * dx + (y - ay) * dy) / l).clamp(0.0, 1.0);
                js_hypot(x - ax - t * dx, y - ay - t * dy) <= tol * 2.0
            });
        }
        x >= b[0] - tol && x <= b[2] + tol && y >= b[1] - tol && y <= b[3] + tol
    };
    let area = |r: &Row| r.bx.map(|b| (b[2] - b[0]) * (b[3] - b[1])).unwrap_or(0.0);
    let mut hits: Vec<&Row> = model.lists.iter().flat_map(|l| l.rows.iter()).filter(|r| near(r)).collect();
    // (a stable sort, as JS's: the list shown first, then the smaller box)
    hits.sort_by(|a, b| {
        let shown = |r: &Row| if Some(r.list.as_str()) == list { 0 } else { 1 };
        shown(a).cmp(&shown(b)).then(area(a).partial_cmp(&area(b)).unwrap_or(std::cmp::Ordering::Equal))
    });
    hits.first().copied()
}
