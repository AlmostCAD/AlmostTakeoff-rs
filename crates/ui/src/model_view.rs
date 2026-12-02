//! A building model's tab: what it was read from, its levels with what each has (duct lines, air devices, VAV boxes,
//! units) and their buttons (To AlmostCAD, To AlmostCAM through the hub; CSV), the level picked drawn from above (each
//! duct line piece by piece at its width in its system's colour, the boxes, units and air devices' faces, each runout
//! thin from its tap to its device; north up; each piece names itself under the pointer), and the notes.

use crate::app::TakeoffApp;
use crate::view::system_color;
use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::Value;

enum Act {
    Show(usize),
    Send(&'static str, usize),
    Csv(usize),
}

/// The tab shown.
pub fn show(app: &mut TakeoffApp, ui: &mut Ui) {
    if craft::ui::runtime::measure::active(ui.ctx()) {
        ui.allocate_space(ui.available_size());
        return;
    }
    let Some(m) = app.model() else { return };
    let sends = app.can_send();
    let notes = m.notes.clone();
    let mut act = None;
    let mut places: Vec<(String, &'static str, Rect, bool)> = Vec::new();
    if !notes.is_empty() {
        egui::Panel::right("model notes").default_size(340.0).min_size(240.0).resizable(true).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("model notes").show(ui, |ui| {
                ui.strong("Notes");
                for n in &notes {
                    ui.horizontal_top(|ui| {
                        ui.label("•");
                        ui.add(egui::Label::new(n).wrap());
                    });
                }
            });
        });
    }
    egui::CentralPanel::default().show(ui, |ui| {
        let Some(m) = app.model() else { return };
        let mut intro = m.intro.clone();
        intro.push_str(if sends {
            " Send a level to AlmostCAD to build it in 3D and check it there."
        } else {
            " Save a level's takeoff as a CSV; in AlmostCAD, send it to AlmostCAD TAKEOFF or AlmostCAM."
        });
        ui.add(egui::Label::new(intro).wrap());
        ui.add_space(6.0);
        egui::Grid::new("model levels").striped(true).num_columns(6).spacing(vec2(14.0, 4.0)).show(ui, |ui| {
            for h in ["Level", "Duct lines", "Air devices", "VAV boxes", "Units", ""] {
                ui.strong(h);
            }
            ui.end_row();
            for i in 0..m.takeoffs.len() {
                let name = m.level_name(i);
                let r = ui.selectable_label(i == m.shown, &name).on_hover_text(format!("Draw {} below", m.read.levels[i].name));
                if r.clicked() {
                    act = Some(Act::Show(i));
                }
                for n in m.counts(i) {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(n.to_string()));
                }
                ui.horizontal(|ui| {
                    if sends {
                        for (word, to) in [("To AlmostCAD", "almostcad"), ("To AlmostCAM", "almostcam")] {
                            let o = Button::new(word).show(ui);
                            places.push((format!("model {word} {name}"), word, o.response.rect, true));
                            if o.clicked() {
                                act = Some(Act::Send(to, i));
                            }
                        }
                    }
                    let o = Button::new("CSV").tooltip("Save the level's takeoff as a CSV").show(ui);
                    places.push((format!("model CSV {name}"), "CSV", o.response.rect, true));
                    if o.clicked() {
                        act = Some(Act::Csv(i));
                    }
                });
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        let t = &m.takeoffs[m.shown].json;
        legend(ui, t);
        let room = ui.available_size();
        let (rect, resp) = ui.allocate_exact_size(vec2(room.x, room.y.max(240.0)), Sense::hover());
        plan(ui, rect, &resp, t);
    });
    for (key, name, rect, on) in places {
        app.place(key, name, rect, on);
    }
    match act {
        Some(Act::Show(i)) => {
            if let Some(m) = app.shown_model.and_then(|k| app.models.get_mut(k)) {
                m.shown = i;
            }
        }
        Some(Act::Send(to, i)) => app.send_model_level(to, i),
        Some(Act::Csv(i)) => {
            if let Err(e) = app.save_model_csv(i) {
                app.note = Some(e);
            }
        }
        None => {}
    }
}

/// A system's colour on the drawing: supply, return, exhaust; anything else dim (as the classic draws them).
fn color_of(ui: &Ui, sys: &str) -> Color32 {
    match sys {
        "SA" | "RA" | "EA" => system_color(sys),
        _ => ui.visuals().weak_text_color(),
    }
}

/// The systems the level's drawing shows, each with its colour.
fn legend(ui: &mut Ui, t: &Value) {
    let mut seen: Vec<&str> = Vec::new();
    let key = |s: &str| match s {
        "SA" | "RA" | "EA" => s.to_string(),
        _ => "other".to_string(),
    };
    let mut keys: Vec<String> = Vec::new();
    for r in t["runs"].as_array().into_iter().flatten().chain(t["terminals"].as_array().into_iter().flatten()) {
        keys.push(key(r["sys"].as_str().unwrap_or("")));
    }
    for k in ["SA", "RA", "EA", "other"] {
        if keys.iter().any(|x| x == k) {
            seen.push(k);
        }
    }
    let plenum = t["terminals"].as_array().into_iter().flatten().any(|d| d["plenum"] == Value::Bool(true));
    ui.horizontal(|ui| {
        for k in seen {
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.5, color_of(ui, k));
            ui.label(match k {
                "SA" => "Supply",
                "RA" => "Return",
                "EA" => "Exhaust",
                _ => "Outside air or transfer",
            });
            ui.add_space(8.0);
        }
        if plenum {
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            let c = ui.visuals().weak_text_color();
            dashed_rect(ui.painter(), r.shrink(1.0), Stroke::new(1.0, c));
            ui.label("Open to the plenum");
        }
    });
}

fn dashed_rect(p: &egui::Painter, r: Rect, s: Stroke) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    p.extend(egui::Shape::dashed_line(&pts, s, 3.0, 2.0));
}

fn xy(v: &Value) -> Option<[f64; 2]> {
    Some([v.get(0)?.as_f64()?, v.get(1)?.as_f64()?])
}

fn size_text(s: &Value) -> String {
    let Some(a) = s.as_array() else { return String::new() };
    let n = |v: &Value| v.as_f64().map(almosttakeoff_modelread::js::num_str).unwrap_or_default();
    if a.len() == 1 {
        return format!("{}Ø", n(&a[0]));
    }
    format!("{}x{}{}", n(&a[0]), a.get(1).map(n).unwrap_or_default(), if a.get(2).and_then(Value::as_str) == Some("o") { " FO" } else { "" })
}

/// The level's takeoff drawn from above into `rect`, north up, fitted (the classic's modelPlan).
fn plan(ui: &Ui, rect: Rect, resp: &egui::Response, t: &Value) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
    let arr = |k: &str| t[k].as_array().cloned().unwrap_or_default();
    let (runs, terms, vavs, units) = (arr("runs"), arr("terminals"), arr("vavs"), arr("units"));
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut grow = |x: f64, y: f64, r: f64| {
        x0 = x0.min(x - r);
        x1 = x1.max(x + r);
        y0 = y0.min(-y - r);
        y1 = y1.max(-y + r);
    };
    for r in &runs {
        for p in r["pts"].as_array().into_iter().flatten().filter_map(xy) {
            grow(p[0], p[1], 1.0);
        }
    }
    for d in terms.iter().chain(&vavs) {
        if let Some(p) = xy(&d["xy"]) {
            grow(p[0], p[1], 1.5);
        }
    }
    for u in &units {
        if let Some(p) = xy(&u["xy"]) {
            let l = u["size"]["l"].as_f64().unwrap_or(24.0);
            let w = u["size"]["w"].as_f64().unwrap_or(24.0);
            grow(p[0], p[1], l.max(w) / 24.0);
        }
    }
    if !x0.is_finite() {
        (x0, y0, x1, y1) = (0.0, 0.0, 10.0, 10.0);
    }
    let pad = (0.03 * (x1 - x0).max(y1 - y0)).max(2.0);
    let (vx, vy, vw, vh) = (x0 - pad, y0 - pad, x1 - x0 + 2.0 * pad, y1 - y0 + 2.0 * pad);
    let k = (rect.width() as f64 / vw).min(rect.height() as f64 / vh);
    let (ox, oy) = (rect.center().x as f64 - k * (vx + vw / 2.0), rect.center().y as f64 - k * (vy + vh / 2.0));
    // feet (y north) -> the screen
    let to = |x: f64, y: f64| pos2((ox + k * x) as f32, (oy + k * -y) as f32);
    let px = |ft: f64| (k * ft) as f32;
    let text = ui.visuals().text_color();
    let faint = ui.visuals().weak_text_color();
    let panel = ui.visuals().panel_fill;
    let mut tips: Vec<(Rect, Option<(Pos2, Pos2, f32)>, String)> = Vec::new();
    for u in &units {
        let Some(p) = xy(&u["xy"]) else { continue };
        let (w, d) = (u["size"]["l"].as_f64().unwrap_or(24.0) / 12.0, u["size"]["w"].as_f64().unwrap_or(24.0) / 12.0);
        let r = Rect::from_center_size(to(p[0], p[1]), vec2(px(w), px(d)));
        painter.rect(r, 0.0, ui.visuals().faint_bg_color, Stroke::new(1.0, faint), StrokeKind::Middle);
        let what = match u["type"].as_str() {
            Some("AHU") => "air handler",
            Some("FAN") => "fan",
            _ => "unit",
        };
        tips.push((r, None, format!("{} ({what})", u["tag"].as_str().unwrap_or(""))));
    }
    for r in &runs {
        let pts: Vec<[f64; 2]> = r["pts"].as_array().into_iter().flatten().filter_map(xy).collect();
        let sizes = r["sizes"].as_array().cloned().unwrap_or_default();
        let c = color_of(ui, r["sys"].as_str().unwrap_or(""));
        for i in 0..pts.len().saturating_sub(1) {
            let s = sizes.get(i.min(sizes.len().saturating_sub(1))).cloned().unwrap_or(Value::Null);
            let w = s.get(0).and_then(Value::as_f64).map(|v| v / 12.0).unwrap_or(0.5).max(0.25);
            let (a, b) = (to(pts[i][0], pts[i][1]), to(pts[i + 1][0], pts[i + 1][1]));
            let sw = px(w).max(1.0);
            painter.line_segment([a, b], Stroke::new(sw, c.gamma_multiply(0.9)));
            tips.push((Rect::from_two_pos(a, b).expand(sw / 2.0 + 3.0), Some((a, b, sw / 2.0 + 3.0)), format!("{} {}", r["id"].as_str().unwrap_or(""), size_text(&s))));
        }
    }
    for d in &terms {
        let Some(f) = d.get("feed") else { continue };
        let mut line: Vec<Pos2> = Vec::new();
        line.extend(xy(&f["tap"]).map(|p| to(p[0], p[1])));
        line.extend(f["path"].as_array().into_iter().flatten().filter_map(xy).map(|p| to(p[0], p[1])));
        line.extend(xy(&d["xy"]).map(|p| to(p[0], p[1])));
        painter.extend(egui::Shape::dashed_line(&line, Stroke::new(1.0, faint), 3.0, 2.0));
    }
    for v in &vavs {
        let Some(p) = xy(&v["xy"]) else { continue };
        let dir = xy(&v["dir"]).unwrap_or([-1.0, 0.0]);
        let ang = dir[1].atan2(dir[0]);
        let (c, s) = (ang.cos(), ang.sin());
        // a 2'-6" by 1'-6" box turned the way its air goes
        let corner = |u: f64, w: f64| to(p[0] + u * c - w * s, p[1] + u * s + w * c);
        let quad = vec![corner(-1.25, -0.75), corner(1.25, -0.75), corner(1.25, 0.75), corner(-1.25, 0.75)];
        let bb = Rect::from_points(&quad);
        painter.add(egui::Shape::convex_polygon(quad, panel, Stroke::new(1.0, text)));
        let inlet = v["inlet"].as_f64().map(|i| format!(" ({}\" inlet)", almosttakeoff_modelread::js::num_str(i))).unwrap_or_default();
        tips.push((bb, None, format!("{}{inlet}", v["tag"].as_str().unwrap_or(""))));
    }
    for d in &terms {
        let Some(p) = xy(&d["xy"]) else { continue };
        let face = t["air_types"][d["type"].as_str().unwrap_or("")]["face_in"].as_array().cloned();
        let (w, h) = match face.as_deref() {
            Some([a, b, ..]) => (a.as_f64().unwrap_or(24.0) / 12.0, b.as_f64().unwrap_or(24.0) / 12.0),
            _ => (2.0, 2.0),
        };
        let r = Rect::from_center_size(to(p[0], p[1]), vec2(px(w).max(3.0), px(h).max(3.0)));
        let c = color_of(ui, d["sys"].as_str().unwrap_or(""));
        let plenum = d["plenum"] == Value::Bool(true);
        painter.rect_filled(r, 0.0, panel);
        if plenum {
            dashed_rect(&painter, r, Stroke::new(1.0, c));
        } else {
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, c), StrokeKind::Middle);
        }
        tips.push((r.expand(2.0), None, format!("{}{}", d["tag"].as_str().unwrap_or(""), if plenum { " (open to the plenum)" } else { "" })));
    }
    // the piece under the pointer names itself (the topmost: the last drawn)
    if let Some(at) = resp.hover_pos() {
        let hit = tips.iter().rev().find(|(r, seg, _)| {
            r.contains(at)
                && match seg {
                    Some((a, b, d)) => egui::emath::Rect::from_two_pos(*a, *b).expand(*d).contains(at) && seg_dist(at, *a, *b) <= *d,
                    None => true,
                }
        });
        if let Some((_, _, tip)) = hit {
            resp.clone().on_hover_text_at_pointer(tip.clone());
        }
    }
}

fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let l2 = ab.length_sq();
    let t = if l2 == 0.0 { 0.0 } else { ((p - a).dot(ab) / l2).clamp(0.0, 1.0) };
    (p - (a + ab * t)).length()
}
