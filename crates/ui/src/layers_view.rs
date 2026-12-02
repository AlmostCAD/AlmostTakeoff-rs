//! The sheet in layers (the classic's Layers list, layerdraw.js and the layer half of its sheet menu): a plan sheet's
//! lines and words sorted into classes (the review crate's `layered`), the Layers list with a box and a count per
//! class (a parent folds), Show as layers - the sheet drawn from its own lines, a hidden class gone -, Color by layer,
//! a click naming the line or word under it, and a right click hiding its layer or marking it as another (Mark As…,
//! kept in the review's `layers.marks`: the reviewer's word over the engine's). The layers' state is the review's, no
//! step of Undo.

use crate::app::{Doc, TakeoffApp};
use crate::camera::Camera;
use crate::set::SheetItem;
use almosttakeoff_layers::{layer_label, layer_shown, layer_tree, LayerNode, LAYERS};
use almosttakeoff_review::layered::{fingerprint, hit_box, hit_layers, layered_page, Hit, LayerMark, Layered, LayersState};
use egui::{Color32, Pos2, Rect, Stroke, Ui};
use std::collections::{HashMap, HashSet};

/// What a click with layers on named: the line or word, its box (sheet points), the legend symbol it is part of.
#[derive(Clone, Debug)]
pub struct Ident {
    pub n: usize,
    pub hit: Hit,
    pub bx: Option<[f64; 4]>,
    pub symbol: Option<String>,
}

/// The layers of a tab: the sheets sorted (the last three), what a click named, the parents folded shut.
#[derive(Default)]
pub struct LayerCache {
    pub pages: Vec<Layered>,
    pub ident: Option<Ident>,
    pub folded: HashSet<String>,
    /// The PDF's own optional-content layers (id -> name), read once.
    pub(crate) ocg: Option<HashMap<String, String>>,
}

/// The colours of the classes on white paper when Color by layer is on (layerdraw.js LAYER_COLORS).
pub fn layer_color(id: &str) -> Color32 {
    let hex = match id {
        "duct.SA" | "duct" | "tag.size" => "2d6db0",
        "duct.RA" | "device" | "tag.device" => "2f8a4e",
        "duct.EA" => "9a7420",
        "duct.OA" => "2a8f8f",
        "duct.TA" | "tag.room" | "text.dim" | "dim" => "6c5fa8",
        "duct.unread" => "d08a00",
        "equip.vav" | "tag.equip" => "8a6a1e",
        "equip.unit" | "equip" | "tag.leader" | "tag" | "hidden" => "6b7887",
        "tag.keynote" => "9a4a1e",
        "tag.mark" | "symbol" => "b03070",
        "text.title" | "sheet.border" | "heavy" => "1d2833",
        "text.note" | "text.table" | "text" | "sheet.titleblock" | "sheet.table" | "sheet.legend" | "sheet" => "3d4a58",
        "grid.line" | "grid.bubble" | "grid" => "f08a24",
        "arch.wall" => "5a6876",
        "arch.door" => "c48a1e",
        "arch.window" => "4a9ad0",
        "arch.fixture" | "arch.other" | "arch" => "9aa5b1",
        "arch.hidden" => "b0b8c0",
        "hatch.fill" => "e3e7ea",
        "hatch.mask" => "ffffff",
        "hatch.pattern" | "hatch" => "cfd5db",
        "pipe" => "1f4fa0",
        "image" => "c0c8d0",
        _ => "e0533f",
    };
    hex_color(hex).unwrap_or(Color32::RED)
}

fn hex_color(h: &str) -> Option<Color32> {
    let h = h.trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

impl Doc {
    /// The layers' state the review keeps.
    pub fn layers_state(&self) -> LayersState {
        LayersState::of(self.set.review())
    }

    /// Plan sheet n sorted into its layers (sorted now when it was not; none: no plan view was read on it).
    pub fn layered(&mut self, n: usize) -> Option<&Layered> {
        if !self.layers.pages.iter().any(|l| l.n == n) {
            if self.layers.ocg.is_none() {
                self.layers.ocg = Some(almosttakeoff_pdfread::PdfSet::open(&self.set.pdf).map(|p| p.layers()).unwrap_or_default());
            }
            let st = self.layers_state();
            let ld = layered_page(&self.set.result, n, &st, self.layers.ocg.as_ref())?;
            self.layers.pages.push(ld);
            while self.layers.pages.len() > 3 {
                self.layers.pages.remove(0);
            }
        }
        self.layers.pages.iter().find(|l| l.n == n)
    }

    /// The layers' state changed: kept in the review (no step of Undo), the sheets sorted again with its marks.
    pub(crate) fn set_layers(&mut self, f: impl FnOnce(&mut LayersState)) {
        let mut st = self.layers_state();
        f(&mut st);
        self.set.history.keep("layers", Some(st.value()));
        self.set.save_review();
        for ld in self.layers.pages.iter_mut() {
            if let Some(page) = self.set.result.page_models.iter().find(|p| p.n == ld.n) {
                almosttakeoff_review::layered::apply_marks(ld, page, st.marks_on(ld.n));
            }
        }
    }

    /// A click on the sheet with layers on: what is drawn there is named (and marked in the Layers list).
    pub(crate) fn identify_at(&mut self, n: usize, x: f64, y: f64) {
        let st = self.layers_state();
        if !st.on {
            self.layers.ident = None;
            return;
        }
        let tol = (5.0 / self.camera.zoom.max(0.01) as f64).max(1.5);
        let hidden = st.hidden_set();
        let Some(ld) = self.layered(n).cloned() else {
            self.layers.ident = None;
            return;
        };
        let Some(page) = self.set.result.page_models.iter().find(|p| p.n == n) else { return };
        self.layers.ident = hit_layers(page, &ld, &hidden, x, y, tol).map(|hit| {
            let bx = hit_box(page, &ld.boxes, &hit);
            let symbol = ld.symbols.iter().find(|(_, b)| x >= b[0] - 1.0 && x <= b[2] + 1.0 && y >= b[1] - 1.0 && y <= b[3] + 1.0).map(|s| s.0.clone());
            Ident { n, hit, bx, symbol }
        });
    }

    /// The reviewer's word: the line or word `hit` on sheet n is of layer `cls` (kept in the review, the sheet drawn again).
    pub fn mark_layer(&mut self, n: usize, hit: &Hit, cls: &str) -> String {
        let Some(ld) = self.layered(n).cloned() else { return String::new() };
        let Some(page) = self.set.result.page_models.iter().find(|p| p.n == n) else { return String::new() };
        let k = if hit.kind == "word" { "w" } else { "p" };
        let read = if hit.kind == "word" { ld.read_words.get(hit.i) } else { ld.read_paths.get(hit.i) };
        let was = read.and_then(|ci| LAYERS.get(*ci as usize)).map(|l| l.0.to_string());
        let fp = fingerprint(page, &ld.boxes, hit.kind, hit.i);
        let mark = LayerMark { k: k.into(), i: hit.i, c: cls.into(), was: was.clone(), fp, t: crate::app::now_text() };
        self.set_layers(|st| {
            let list = st.marks.entry(n.to_string()).or_default();
            list.retain(|m| !(m.k == k && m.i == hit.i));
            if was.as_deref() != Some(cls) {
                list.push(mark);
            }
            if list.is_empty() {
                st.marks.remove(&n.to_string());
            }
        });
        if let Some(id) = self.layers.ident.as_mut().filter(|i| i.n == n && i.hit.kind == hit.kind && i.hit.i == hit.i) {
            id.hit.cls = LAYERS.iter().find(|l| l.0 == cls).map(|l| l.0).unwrap_or("other");
        }
        format!("Marked as {}", layer_label(cls))
    }
}

impl TakeoffApp {
    /// Show as layers on or off.
    pub fn set_layers_on(&mut self, on: bool) {
        if let Some(d) = self.doc_mut() {
            d.set_layers(|st| st.on = on);
            if !on {
                d.layers.ident = None;
            }
        }
    }

    /// Color by layer on or off.
    pub fn set_layers_colour(&mut self, colour: bool) {
        if let Some(d) = self.doc_mut() {
            d.set_layers(|st| st.colour = colour);
        }
    }

    /// Hides (or shows) layer `id` on every sheet (None: every layer shown again).
    pub fn set_layer_hidden(&mut self, id: Option<&str>, hidden: bool) {
        if let Some(d) = self.doc_mut() {
            d.set_layers(|st| st.set_hidden(id, hidden));
        }
    }
}

/// The Layers list (a plan sheet): Show as layers, Color by layer, the class tree with a box and a count each, Show All.
pub fn layers_panel(app: &mut TakeoffApp, ui: &mut Ui) {
    let Some(d) = app.doc_mut() else { return };
    let st = d.layers_state();
    let n = d.selected;
    let on_plan = d.set.plans_on(n) > 0;
    if !on_plan && !st.on {
        return;
    }
    let number = d.set.sheets.iter().find(|s| s.n == n).map(|s| s.number.clone()).unwrap_or_default();
    ui.add_space(6.0);
    ui.separator();
    ui.horizontal(|ui| {
        ui.strong("Layers");
        ui.weak(if on_plan { number } else { "plan sheets only".into() });
    });
    enum Act {
        On(bool),
        Colour(bool),
        Hide(String, bool),
        Fold(String),
        All,
    }
    let mut act = None;
    // (where the boxes and Show All were drawn, for Show me)
    let mut places: Vec<(&'static str, egui::Rect, bool)> = vec![];
    ui.horizontal_wrapped(|ui| {
        let mut on = st.on;
        let o = ui.checkbox(&mut on, "Show as layers").on_hover_text("Draw the sheet from its own lines, a layer at a time: a hidden layer goes from the sheet");
        places.push(("Show as Layers", o.rect, true));
        if o.changed() {
            act = Some(Act::On(on));
        }
        let mut colour = st.colour;
        let o = ui.add_enabled(st.on, egui::Checkbox::new(&mut colour, "Color by layer")).on_hover_text("Color every line and word by its layer");
        places.push(("Color by Layer", o.rect, st.on));
        if o.changed() {
            act = Some(Act::Colour(colour));
        }
    });
    if on_plan {
        if !st.on {
            ui.weak("Turn on Show as layers to sort this sheet into its layers.");
        } else if let Some(ld) = d.layered(n).cloned() {
            let hidden = st.hidden_set();
            let ident = d.layers.ident.as_ref().filter(|i| i.n == n).map(|i| i.hit.cls);
            let folded = d.layers.folded.clone();
            let classes: Vec<(String, usize)> = ld.classes.iter().map(|c| (c.id.to_string(), c.n)).collect();
            let tree = layer_tree(&classes);
            fn walk(ui: &mut Ui, nodes: &[LayerNode], depth: usize, hidden: &HashSet<String>, folded: &HashSet<String>, ident: Option<&str>, act: &mut Option<Act>) {
                for c in nodes {
                    if c.n == 0 {
                        continue;
                    }
                    let kids = c.children.iter().any(|k| k.n > 0);
                    ui.horizontal(|ui| {
                        ui.add_space(depth as f32 * 14.0);
                        if kids {
                            let shut = folded.contains(&c.id);
                            if ui.small_button(if shut { "+" } else { "-" }).on_hover_text(if shut { "Show its layers" } else { "Fold its layers" }).clicked() {
                                *act = Some(Act::Fold(c.id.clone()));
                            }
                        } else {
                            ui.add_space(18.0);
                        }
                        let shown = layer_shown(&c.id, hidden);
                        let mut on = shown;
                        // (a child of a hidden parent shows as off and greyed: the parent's box brings it back)
                        let enabled = hidden.contains(&c.id) || shown;
                        let marked = ident == Some(c.id.as_str()) || (kids && folded.contains(&c.id) && ident.is_some_and(|i| i.starts_with(&format!("{}.", c.id))));
                        let label = egui::RichText::new(&c.label);
                        let label = if marked { label.strong().color(ui.visuals().selection.stroke.color) } else { label };
                        if ui.add_enabled(enabled, egui::Checkbox::new(&mut on, label)).on_hover_text(format!("{}: {} on this sheet", c.label, c.n)).changed() {
                            *act = Some(Act::Hide(c.id.clone(), !on));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.weak(c.n.to_string());
                        });
                    });
                    if kids && !folded.contains(&c.id) {
                        walk(ui, &c.children, depth + 1, hidden, folded, ident, act);
                    }
                }
            }
            walk(ui, &tree, 0, &hidden, &folded, ident, &mut act);
            ui.horizontal_wrapped(|ui| {
                let o = ui.button("Show All").on_hover_text("Show every layer again");
                places.push(("Show All Layers", o.rect, true));
                if o.clicked() {
                    act = Some(Act::All);
                }
                let t = ld.tier;
                ui.weak(format!("{} by what was read · {} by pen and shape{}", t[1], t[2], if t[0] > 0 { format!(" · {} by the PDF's layers", t[0]) } else { String::new() }));
            });
        } else {
            ui.weak("This sheet could not be sorted into layers.");
        }
    }
    for (name, rect, on) in places {
        if ui.clip_rect().intersects(rect) {
            app.place(format!("layers {name}"), name, rect, on);
        }
    }
    match act {
        Some(Act::On(on)) => app.set_layers_on(on),
        Some(Act::Colour(c)) => app.set_layers_colour(c),
        Some(Act::Hide(id, h)) => app.set_layer_hidden(Some(&id), h),
        Some(Act::Fold(id)) => {
            if let Some(d) = app.doc_mut() {
                if !d.layers.folded.remove(&id) {
                    d.layers.folded.insert(id);
                }
            }
        }
        Some(Act::All) => app.set_layer_hidden(None, false),
        None => {}
    }
}

/// Draws the sheet from its own lines and words (layers on): a hidden class is not drawn, Color by layer colours each
/// by its class; a part of the sheet out of the view is skipped.
pub fn draw_layers(painter: &egui::Painter, d: &mut Doc, sheet: &SheetItem, view: Rect, cam: Camera) {
    let st = d.layers_state();
    let Some(ld) = d.layered(sheet.n).cloned() else { return };
    let Some(page) = d.set.result.page_models.iter().find(|p| p.n == sheet.n) else { return };
    let hidden = st.hidden_set();
    let frame = sheet.page;
    let to = |x: f64, y: f64| -> Pos2 {
        let q = sheet.on_page([x, y]);
        cam.to_screen(view, frame, q[0], q[1])
    };
    let visible = |b: [f64; 4]| {
        let r = Rect::from_two_pos(to(b[0], b[1]), to(b[2], b[3]));
        r.expand(2.0).intersects(view)
    };
    let zoom = cam.zoom.max(0.01);
    let pg = &page.pg;
    let shown_ci = |ci: u8| layer_shown(LAYERS.get(ci as usize).map(|l| l.0).unwrap_or("other"), &hidden);
    let colour_of = |ci: u8| layer_color(LAYERS.get(ci as usize).map(|l| l.0).unwrap_or("other"));
    let white = |h: &str| h.len() == 7 && h[1..].to_ascii_lowercase().chars().enumerate().all(|(i, c)| i % 2 == 1 || c == 'f');
    let mut shapes: Vec<egui::Shape> = vec![];
    for (pi, p) in pg.paths.iter().enumerate() {
        let ci = ld.paths.get(pi).copied().unwrap_or(0);
        if !shown_ci(ci) || (p.n == 0 && p.nc == 0) {
            continue;
        }
        if let Some(b) = ld.boxes.get(pi).copied().flatten() {
            if !visible(b) {
                continue;
            }
        }
        let col = st.colour.then(|| colour_of(ci));
        // the lines as polylines (a piece starting where the last ended goes on), then the curves
        let mut runs: Vec<Vec<Pos2>> = vec![];
        let mut last: Option<[f64; 2]> = None;
        for s in pg.segs.get(p.s..(p.s + p.n).min(pg.segs.len())).unwrap_or(&[]) {
            if last != Some([s.x1, s.y1]) {
                runs.push(vec![to(s.x1, s.y1)]);
            }
            if let Some(r) = runs.last_mut() {
                r.push(to(s.x2, s.y2));
            }
            last = Some([s.x2, s.y2]);
        }
        let curves: Vec<[Pos2; 4]> = pg.curves.get(p.c0..(p.c0 + p.nc).min(pg.curves.len())).unwrap_or(&[]).iter().map(|c| [to(c.q[0], c.q[1]), to(c.q[2], c.q[3]), to(c.q[4], c.q[5]), to(c.q[6], c.q[7])]).collect();
        if p.paint == "f" || p.paint == "b" {
            let fill = match col {
                Some(c) if !white(&p.fill) => c,
                _ => hex_color(&p.fill).unwrap_or(Color32::BLACK),
            };
            // the outline's pieces in the order drawn (its curves flattened), each a closed ring
            let rings = fill_rings(&runs, &curves);
            match rings.as_slice() {
                [one] if one.len() >= 3 && is_convex(one) => shapes.push(egui::Shape::convex_polygon(one.clone(), fill, Stroke::NONE)),
                _ => {
                    // (any other outline - a notch, an L, a ring with a hole - filled exactly, row by row of the screen)
                    let m = fill_mesh(&rings, fill, view);
                    if !m.is_empty() {
                        shapes.push(egui::Shape::mesh(m));
                    }
                }
            }
        }
        if p.paint == "s" || p.paint == "b" {
            let color = col.unwrap_or_else(|| hex_color(&p.color).unwrap_or(Color32::BLACK));
            let stroke = Stroke::new((p.w as f32 * zoom).max(0.6), color);
            let (dashes, gaps) = dash_pattern(&p.pat, zoom);
            for r in runs {
                if !dashes.is_empty() {
                    // the dashes as drawn: the path's own pattern, to scale
                    egui::Shape::dashed_line_many_with_offset(&r, stroke, &dashes, &gaps, 0.0, &mut shapes);
                } else if p.dash {
                    // (a dashed line whose pattern is not known: a dash of four widths, a gap of three, the classic's)
                    let lw = stroke.width;
                    shapes.extend(egui::Shape::dashed_line(&r, stroke, (4.0 * lw).max(2.0), (3.0 * lw).max(1.5)));
                } else {
                    shapes.push(egui::Shape::line(r, stroke));
                }
            }
            for c in curves {
                shapes.push(egui::epaint::CubicBezierShape::from_points_stroke(c, false, Color32::TRANSPARENT, stroke).into());
            }
        }
    }
    painter.extend(shapes);
    // the words along their baselines, each in the window's face nearest its own font (fixed-width or not), squeezed or
    // spread to the width it takes on the sheet
    for (wi, w) in page.words.iter().enumerate() {
        let ci = ld.words.get(wi).copied().unwrap_or(0);
        if !shown_ci(ci) || w.t.is_empty() || !visible([w.x0, w.y0.min(w.y1), w.x1, w.y0.max(w.y1)]) {
            continue;
        }
        let size = (w.size.max(1.0) as f32 * zoom).max(1.0);
        if size < 2.5 {
            continue;
        }
        let g0 = w.gi.first().and_then(|i| pg.glyphs.get(*i));
        let origin = match g0 {
            Some(g) => to(g.x, g.y),
            None => to(w.x0, w.y0),
        };
        // (the sheet's angle as drawn: the turn of the page's frame taken in)
        let a = w.ang.to_radians();
        let along = to(w.x0 + a.cos(), w.y0 + a.sin()) - to(w.x0, w.y0);
        let angle = along.y.atan2(along.x);
        let color = if st.colour { colour_of(ci) } else { Color32::BLACK };
        let font_name = pg.fonts.get(&w.f).map(|f| f.name.as_str()).unwrap_or(w.f.as_str());
        let family = if fixed_width(font_name) { egui::FontFamily::Monospace } else { egui::FontFamily::Proportional };
        let natural = painter.layout_no_wrap(w.t.clone(), egui::FontId::new(size, family.clone()), color);
        // the width it takes on the sheet, along its baseline
        let width = {
            let (p0, p1) = (to(w.x0, w.y0), to(w.x0 + (w.a1 - w.a0) * a.cos(), w.y0 + (w.a1 - w.a0) * a.sin()));
            (p1 - p0).length()
        };
        let galley = squeezed(painter, &w.t, size, family, color, natural, width);
        let up = egui::vec2(angle.sin(), -angle.cos()) * (size * 0.95);
        let at = origin + up;
        painter.add(egui::epaint::TextShape::new(at, galley, color).with_angle(angle));
    }
    // pictures: a faint box where each sits
    if shown_ci(almosttakeoff_review::layered::class_index("image")) {
        for im in &pg.images {
            let r = Rect::from_two_pos(to(im.x0, im.y0), to(im.x1, im.y1));
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, layer_color("image")), egui::StrokeKind::Middle);
        }
    }
}

/// What the click named, in words: "<layer> · a line" (or "a word", and the legend symbol it is part of).
pub fn ident_words(i: &Ident) -> String {
    let what = if i.hit.kind == "word" { "a word" } else { "a line" };
    match &i.symbol {
        Some(s) => format!("{} · {what} of the legend's {s}", layer_label(i.hit.cls)),
        None => format!("{} · {what}", layer_label(i.hit.cls)),
    }
}

/// A dash pattern as drawn (points) at the view's scale: its dashes and gaps (an odd count goes round twice, as a
/// PDF's does). Empty when solid or not known.
pub fn dash_pattern(pat: &[f64], zoom: f32) -> (Vec<f32>, Vec<f32>) {
    if pat.is_empty() || pat.iter().all(|d| *d <= 0.0) {
        return (vec![], vec![]);
    }
    let full: Vec<f64> = if pat.len() % 2 == 1 { pat.iter().chain(pat.iter()).copied().collect() } else { pat.to_vec() };
    // (a dash of no length is a dot: drawn a hair long; a gap never shorter than a hair either)
    let dashes = full.iter().step_by(2).map(|d| (*d as f32 * zoom).max(0.5)).collect();
    let gaps = full.iter().skip(1).step_by(2).map(|g| (*g as f32 * zoom).max(0.5)).collect();
    (dashes, gaps)
}

/// A font fixed-width by its name (the window draws its words in its fixed-width face).
pub fn fixed_width(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["courier", "mono", "consol", "lucida console", "fixed"].iter().any(|k| n.contains(k))
}

/// A word laid out to `width` on the screen: its letters spaced closer or wider so it takes the width it takes on the
/// sheet (a word of one letter as it is).
fn squeezed(painter: &egui::Painter, text: &str, size: f32, family: egui::FontFamily, color: Color32, natural: std::sync::Arc<egui::Galley>, width: f32) -> std::sync::Arc<egui::Galley> {
    let n = text.chars().count();
    if n < 2 || width <= 0.0 || (natural.size().x - width).abs() < 0.5 {
        return natural;
    }
    // (the spacing goes between the letters: one fewer than there are)
    let spacing = (width - natural.size().x) / (n - 1) as f32;
    let mut job = egui::text::LayoutJob::default();
    job.append(text, 0.0, egui::TextFormat { font_id: egui::FontId::new(size, family), color, extra_letter_spacing: spacing, ..Default::default() });
    painter.layout_job(job)
}

/// A filled path's outline as closed rings: each run of its lines, each curve flattened (a curve that starts where
/// the ring before it ended goes on in it).
pub fn fill_rings(runs: &[Vec<Pos2>], curves: &[[Pos2; 4]]) -> Vec<Vec<Pos2>> {
    let mut rings: Vec<Vec<Pos2>> = runs.iter().filter(|r| r.len() >= 2).cloned().collect();
    for c in curves {
        let pts: Vec<Pos2> = (0..=12).map(|i| {
            let t = i as f32 / 12.0;
            let u = 1.0 - t;
            let p = c[0].to_vec2() * (u * u * u) + c[1].to_vec2() * (3.0 * u * u * t) + c[2].to_vec2() * (3.0 * u * t * t) + c[3].to_vec2() * (t * t * t);
            p.to_pos2()
        }).collect();
        match rings.last_mut() {
            Some(r) if r.last().is_some_and(|l| (*l - c[0]).length() < 0.01) => r.extend_from_slice(&pts[1..]),
            _ => rings.push(pts),
        }
    }
    rings
}

/// A ring with every turn the same way (a box, a triangle, a disc).
pub fn is_convex(ring: &[Pos2]) -> bool {
    let n = ring.len();
    let mut sign = 0.0_f32;
    for i in 0..n {
        let (a, b, c) = (ring[i], ring[(i + 1) % n], ring[(i + 2) % n]);
        let z = (b - a).x * (c - b).y - (b - a).y * (c - b).x;
        if z.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = z.signum();
        } else if z.signum() != sign {
            return false;
        }
    }
    true
}

/// A filled outline of any shape (rings that notch in, cross or hold holes) as a mesh, exactly to the screen's rows: on
/// each row the spans inside it by the nonzero rule (as a PDF fills), one quad each. Only the part in `clip` is made.
pub fn fill_mesh(rings: &[Vec<Pos2>], color: Color32, clip: Rect) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let edges: Vec<(Pos2, Pos2)> = rings.iter().filter(|r| r.len() >= 3).flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()]))).filter(|(a, b)| a.y != b.y).collect();
    if edges.is_empty() {
        return mesh;
    }
    let top = edges.iter().map(|(a, b)| a.y.min(b.y)).fold(f32::INFINITY, f32::min).max(clip.top());
    let bottom = edges.iter().map(|(a, b)| a.y.max(b.y)).fold(f32::NEG_INFINITY, f32::max).min(clip.bottom());
    let (left, right) = (clip.left(), clip.right());
    let mut y = top.floor();
    let mut cross: Vec<(f32, i32)> = vec![];
    while y < bottom {
        // (each row of the screen, sampled at its middle)
        let sy = y + 0.5;
        cross.clear();
        for (a, b) in &edges {
            let (lo, hi) = if a.y < b.y { (a, b) } else { (b, a) };
            if sy >= lo.y && sy < hi.y {
                let x = lo.x + (sy - lo.y) * (hi.x - lo.x) / (hi.y - lo.y);
                cross.push((x, if a.y < b.y { 1 } else { -1 }));
            }
        }
        cross.sort_by(|p, q| p.0.total_cmp(&q.0));
        let mut wind = 0;
        for k in 0..cross.len() {
            wind += cross[k].1;
            if wind != 0 && k + 1 < cross.len() {
                let (x0, x1) = (cross[k].0.max(left), cross[k + 1].0.min(right));
                if x1 > x0 {
                    mesh.add_colored_rect(Rect::from_min_max(Pos2::new(x0, y.max(top)), Pos2::new(x1, (y + 1.0).min(bottom))), color);
                }
            }
        }
        y += 1.0;
    }
    mesh
}

#[cfg(test)]
mod drawn_tests {
    use super::*;

    fn area(m: &egui::Mesh) -> f32 {
        // (each quad's four corners)
        m.vertices.chunks(4).map(|q| {
            let r = Rect::from_points(&q.iter().map(|v| v.pos).collect::<Vec<_>>());
            r.width() * r.height()
        }).sum()
    }

    fn ring(pts: &[(f32, f32)]) -> Vec<Pos2> {
        pts.iter().map(|(x, y)| Pos2::new(*x, *y)).collect()
    }

    #[test]
    fn a_fill_of_any_shape_is_filled_exactly() {
        let clip = Rect::from_min_max(Pos2::new(-1000.0, -1000.0), Pos2::new(1000.0, 1000.0));
        // an L: 100 x 100 with a 60 x 60 notch (area 6,400)
        let l = ring(&[(0.0, 0.0), (100.0, 0.0), (100.0, 40.0), (40.0, 40.0), (40.0, 100.0), (0.0, 100.0)]);
        assert!(!is_convex(&l));
        let a = area(&fill_mesh(&[l], Color32::BLACK, clip));
        assert!((a - 6400.0).abs() < 1.0, "the L's area {a}");
        // a box with a box-shaped hole drawn the other way round (nonzero: the hole stays empty)
        let outer = ring(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]);
        let hole = ring(&[(25.0, 25.0), (25.0, 75.0), (75.0, 75.0), (75.0, 25.0)]);
        assert!(is_convex(&outer));
        let a = area(&fill_mesh(&[outer.clone(), hole], Color32::BLACK, clip));
        assert!((a - 7500.0).abs() < 1.0, "the ring's area {a}");
        // only what is on the screen is made
        let half = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(50.0, 1000.0));
        let a = area(&fill_mesh(&[outer], Color32::BLACK, half));
        assert!((a - 5000.0).abs() < 1.0, "half of it on the screen {a}");
        // a star (it crosses itself): its five points and its middle, as a PDF fills it
        let star: Vec<Pos2> = (0..5).map(|i| {
            let t = (i as f32 * 144.0 - 90.0).to_radians();
            Pos2::new(100.0 * t.cos(), 100.0 * t.sin())
        }).collect();
        let a = area(&fill_mesh(&[star], Color32::BLACK, clip));
        assert!((a - 11226.0).abs() < 150.0, "the star's area {a}");
    }

    #[test]
    fn a_curved_outline_is_flattened_into_its_ring() {
        let runs = vec![vec![Pos2::new(0.0, 0.0), Pos2::new(100.0, 0.0)]];
        let curves = [[Pos2::new(100.0, 0.0), Pos2::new(100.0, 55.0), Pos2::new(55.0, 100.0), Pos2::new(0.0, 100.0)]];
        let rings = fill_rings(&runs, &curves);
        assert_eq!(rings.len(), 1, "the curve goes on from the line");
        assert_eq!(rings[0].len(), 2 + 12);
    }

    #[test]
    fn dashes_as_drawn_to_the_views_scale() {
        assert_eq!(dash_pattern(&[6.0, 3.0], 2.0), (vec![12.0], vec![6.0]));
        assert_eq!(dash_pattern(&[4.0], 1.0), (vec![4.0], vec![4.0]), "one number: a dash and a gap of it");
        assert_eq!(dash_pattern(&[3.0, 2.0, 1.0], 1.0), (vec![3.0, 1.0, 2.0], vec![2.0, 3.0, 1.0]), "an odd pattern goes round twice");
        assert_eq!(dash_pattern(&[0.0, 2.0], 1.0), (vec![0.5], vec![2.0]), "a dot drawn a hair long");
        assert_eq!(dash_pattern(&[], 1.0), (vec![], vec![]));
        assert_eq!(dash_pattern(&[0.0, 0.0], 1.0), (vec![], vec![]), "no pattern at all: solid");
        assert!(fixed_width("ABCDEF+CourierNewPSMT") && !fixed_width("ArialNarrow"));
    }

    #[test]
    fn a_word_takes_the_width_it_takes_on_the_sheet() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter().clone();
            let natural = painter.layout_no_wrap("SUPPLY".into(), egui::FontId::proportional(12.0), Color32::BLACK);
            for want in [natural.size().x * 0.7, natural.size().x * 1.3] {
                let g = squeezed(&painter, "SUPPLY", 12.0, egui::FontFamily::Proportional, Color32::BLACK, natural.clone(), want);
                assert!((g.size().x - want).abs() < 2.0, "{} for {want}", g.size().x);
            }
        });
        // (the font atlas drawn for the test: nothing shows it)
        out.textures_delta.clear();
        ctx.tex_manager().write().take_delta().clear();
    }
}
