//! Where a sheet sits in its view: its zoom (screen points per PDF point) and where its top left corner is. The wheel
//! zooms about the pointer, the middle button pans, F6 fits the sheet to the view.

use egui::{Pos2, Rect, Vec2, vec2};

/// The smallest and largest zoom (screen points per PDF point).
pub const MIN_ZOOM: f32 = 0.02;
pub const MAX_ZOOM: f32 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub zoom: f32,
    /// The sheet's top left corner, from the view's top left corner (screen points).
    pub offset: Vec2,
}

impl Default for Camera {
    fn default() -> Self {
        Camera { zoom: 1.0, offset: Vec2::ZERO }
    }
}

impl Camera {
    /// The whole sheet (w × h points) in `view`, centred with a margin.
    pub fn fit(view: Rect, w: f32, h: f32) -> Camera {
        let margin = 6.0;
        let room = (view.size() - Vec2::splat(2.0 * margin)).max(Vec2::splat(1.0));
        let zoom = (room.x / w.max(1.0)).min(room.y / h.max(1.0)).clamp(MIN_ZOOM, MAX_ZOOM);
        let offset = (view.size() - vec2(w, h) * zoom) / 2.0;
        Camera { zoom, offset }
    }

    /// Zooms by `factor` keeping the sheet point under `at` (a screen position) where it is.
    pub fn zoom_at(&mut self, view: Rect, at: Pos2, factor: f32) {
        let z = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let local = at - view.min;
        let sheet = (local - self.offset) / self.zoom;
        self.zoom = z;
        self.offset = local - sheet * z;
    }

    /// This camera's zoom, or more, with a box of the sheet (frame's points: x0, y0, x1, y1) in the middle of the view
    /// taking about a third of it.
    pub fn focus(self, view: Rect, frame: [f64; 4], b: [f64; 4]) -> Camera {
        let (bw, bh) = (((b[2] - b[0]) as f32).max(1.0), ((b[3] - b[1]) as f32).max(1.0));
        let zoom = (view.width() / (3.0 * bw)).min(view.height() / (3.0 * bh)).clamp(self.zoom, MAX_ZOOM.min(self.zoom.max(MIN_ZOOM) * 12.0));
        let centre = vec2(((b[0] + b[2]) / 2.0 - frame[0]) as f32, (frame[3] - (b[1] + b[3]) / 2.0) as f32) * zoom;
        Camera { zoom, offset: view.size() / 2.0 - centre }
    }

    /// Moves the sheet by a screen distance.
    pub fn pan(&mut self, by: Vec2) {
        self.offset += by;
    }

    /// A sheet point (PDF points, y up, in a frame x0, y0, x1, y1) on the screen.
    pub fn to_screen(&self, view: Rect, frame: [f64; 4], x: f64, y: f64) -> Pos2 {
        let sx = ((x - frame[0]) as f32) * self.zoom;
        let sy = ((frame[3] - y) as f32) * self.zoom;
        view.min + self.offset + vec2(sx, sy)
    }

    /// A screen position on the sheet (PDF points, y up).
    pub fn to_sheet(&self, view: Rect, frame: [f64; 4], at: Pos2) -> [f64; 2] {
        let l = (at - view.min - self.offset) / self.zoom;
        [frame[0] + l.x as f64, frame[3] - l.y as f64]
    }

    /// Where the whole sheet (w × h points) is on the screen.
    pub fn sheet_rect(&self, view: Rect, w: f32, h: f32) -> Rect {
        Rect::from_min_size(view.min + self.offset, vec2(w, h) * self.zoom)
    }
}

/// The zoom factor for a wheel turn of `dy` screen points (up zooms in).
pub fn wheel_factor(dy: f32) -> f32 {
    (1.0f32 + 0.0015).powf(dy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn view() -> Rect {
        Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 600.0))
    }

    #[test]
    fn fit_shows_the_whole_sheet_inside_the_view() {
        let c = Camera::fit(view(), 2448.0, 1584.0);
        let r = c.sheet_rect(view(), 2448.0, 1584.0);
        assert!(view().contains_rect(r), "inside");
        assert!(r.width() > 700.0 || r.height() > 500.0, "and as big as it fits");
    }

    #[test]
    fn focus_centres_a_box_and_zooms_in_on_it() {
        let fit = Camera::fit(view(), 2448.0, 1584.0);
        let frame = [0.0, 0.0, 2448.0, 1584.0];
        let c = fit.focus(view(), frame, [1000.0, 700.0, 1100.0, 760.0]);
        assert!(c.zoom > fit.zoom, "zoomed in");
        let mid = c.to_screen(view(), frame, 1050.0, 730.0);
        assert!((mid - view().center()).length() < 0.5, "the box in the middle");
    }

    #[test]
    fn the_wheel_zooms_about_the_pointer() {
        let mut c = Camera::fit(view(), 2448.0, 1584.0);
        let frame = [0.0, 0.0, 2448.0, 1584.0];
        let at = pos2(420.0, 300.0);
        let under = c.to_sheet(view(), frame, at);
        c.zoom_at(view(), at, wheel_factor(120.0));
        assert!(c.zoom > Camera::fit(view(), 2448.0, 1584.0).zoom, "zoomed in");
        let still = c.to_sheet(view(), frame, at);
        assert!((still[0] - under[0]).abs() < 1e-3 && (still[1] - under[1]).abs() < 1e-3, "the point under the pointer stays");
        let before = c.to_screen(view(), frame, 100.0, 100.0);
        c.pan(vec2(30.0, -10.0));
        assert_eq!(c.to_screen(view(), frame, 100.0, 100.0), before + vec2(30.0, -10.0));
        assert!(c.to_screen(view(), frame, 0.0, 1584.0).y < c.to_screen(view(), frame, 0.0, 0.0).y, "y up on the sheet, down on the screen");
    }
}
