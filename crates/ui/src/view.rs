//! A set's tab: its sheets on the left (a list), the sheet picked in the middle with the duct runs read on it (in their
//! systems' colours, their sizes placed clear of each other), and on the right the sheet's schedules as tables and
//! the rows of the set to check, each with Accept, Fix, Leave out and Show.

use crate::app::{Doc, Fixing, TakeoffApp};
use crate::camera::{wheel_factor, Camera};
use crate::render::scale_for;
use crate::set::{Loaded, SheetItem};
use almosttakeoff_review::{FieldType, Row, Status};
use craft::behavior::{ColumnKey, ColumnWidth, DisplayOrder, ItemSource, Selection};
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, ColumnSpec, Props as _, Show as _, ShowCollection as _};
use craft::ui::list::{List, ListRow};
use craft::ui::table::Table;
use egui::{Align2, Color32, FontId, Key, PointerButton, Pos2, Rect, Sense, Stroke, Ui};
use std::borrow::Cow;

/// A duct system's colour on the sheet (data: the shop's colours, the same in every look).
pub fn system_color(sys: &str) -> Color32 {
    match sys {
        "SA" => Color32::from_rgb(0x1f, 0x6f, 0xd1),
        "RA" => Color32::from_rgb(0x2e, 0x9d, 0x4a),
        "EA" => Color32::from_rgb(0xd9, 0x7a, 0x00),
        "OA" => Color32::from_rgb(0x0f, 0x9a, 0xa8),
        "TA" => Color32::from_rgb(0x8a, 0x4f, 0xd0),
        _ => Color32::from_rgb(0x6b, 0x6b, 0x6b),
    }
}

/// A system's name in shop words.
pub fn system_word(sys: &str) -> &'static str {
    match sys {
        "SA" => "Supply",
        "RA" => "Return",
        "EA" => "Exhaust",
        "OA" => "Outside air",
        "TA" => "Transfer",
        _ => "Other",
    }
}

/// A row's state in shop words.
pub fn status_word(s: Status) -> &'static str {
    match s {
        Status::Read => "Read",
        Status::Check => "To check",
        Status::Accepted => "Accepted",
        Status::Edited => "Fixed",
        Status::Omitted => "Left out",
    }
}

/// What a list's rows are, in shop words.
pub fn list_word(list: &str) -> &'static str {
    match list {
        "runs" => "Duct run",
        "devices" => "Air device",
        "vavs" => "VAV box",
        "rooms" => "Room",
        "marks" => "Damper or access",
        "symbols" => "Symbol",
        "changes" => "Change",
        "glyphs" | "library" => "Character",
        _ => "Schedule row",
    }
}

/// The value a Fix changes: a run's sizes, a number, else the first that can change.
pub(crate) fn fix_field(row: &Row) -> Option<&almosttakeoff_review::Field> {
    row.fields.iter().find(|f| matches!(f.ty, FieldType::Sizes | FieldType::Size | FieldType::Num)).or_else(|| row.fields.first())
}

const TITLE: ColumnKey = ColumnKey::new("title");
const KIND: ColumnKey = ColumnKey::new("kind");
const NOTE: ColumnKey = ColumnKey::new("note");
const CHECK: ColumnKey = ColumnKey::new("check");

struct Sheets<'a>(&'a [SheetItem]);

impl DisplayOrder<usize> for Sheets<'_> {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn key(&self, at: usize) -> usize {
        at
    }
    fn index_of(&self, key: &usize) -> Option<usize> {
        (*key < self.0.len()).then_some(*key)
    }
    fn text(&self, at: usize) -> Option<Cow<'_, str>> {
        self.0.get(at).map(|s| Cow::Borrowed(s.number.as_str()))
    }
}

impl ItemSource<usize> for Sheets<'_> {}

/// A schedule's rows as a table's source: the first cell is the row's text.
struct Rows<'a>(&'a [Vec<String>]);

impl DisplayOrder<usize> for Rows<'_> {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn key(&self, at: usize) -> usize {
        at
    }
    fn index_of(&self, key: &usize) -> Option<usize> {
        (*key < self.0.len()).then_some(*key)
    }
    fn text(&self, at: usize) -> Option<Cow<'_, str>> {
        self.0.get(at).and_then(|r| r.first()).map(|c| Cow::Borrowed(c.as_str()))
    }
}

impl ItemSource<usize> for Rows<'_> {}

/// The tab shown.
pub fn show(app: &mut TakeoffApp, ui: &mut Ui) {
    // (the shell measures its body before it shows it: the tab takes the whole body, so its measure is the room, and
    // its panels, which keep their places by id, are laid out once, in the run that shows them)
    if craft::ui::runtime::measure::active(ui.ctx()) {
        ui.allocate_space(ui.available_size());
        return;
    }
    // (the sheet list is as wide as its widest title needs, up to 520: a Notes column takes no room from the Title)
    let want = app.doc().map(|d| sheet_panel_width(ui, d)).unwrap_or(360.0);
    review_keys(app, ui);
    use crate::sets_view::Panel;
    let left = egui::Panel::left("sheets").default_size(want).min_size(want).resizable(true).show(ui, |ui| {
        let top = ui.cursor().min;
        sheet_list(app, ui);
        app.note_panel(Panel::Sets, egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.cursor().min.y)));
        // (what was found, the layers and the notes scroll under the sheets: a sheet's layers can be many)
        egui::ScrollArea::vertical().id_salt("left lists").auto_shrink([false, false]).show(ui, |ui| {
            let top = ui.cursor().min;
            found_lists(app, ui);
            app.note_panel(Panel::Found, egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.cursor().min.y)));
            let top = ui.cursor().min;
            crate::layers_view::layers_panel(app, ui);
            app.note_panel(Panel::Layers, egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.cursor().min.y)));
            let top = ui.cursor().min;
            set_notes(app, ui);
            app.note_panel(Panel::Sets, egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.cursor().min.y)));
        });
    });
    // (the left panel behind its parts: the sheets' panel)
    app.note_panel(Panel::Sets, left.response.rect);
    let right = egui::Panel::right("details").default_size(400.0).min_size(260.0).resizable(true).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("details").show(ui, |ui| {
            schedules(app, ui);
            ui.separator();
            review_list(app, ui);
        });
    });
    app.note_panel(Panel::Rows, right.response.rect);
    let mut act = None;
    let middle = egui::CentralPanel::default().show(ui, |ui| {
        if let Some(d) = app.doc_mut() {
            act = canvas(d, ui);
        }
    });
    app.note_panel(Panel::Sheet, middle.response.rect);
    if act.is_none() {
        act = plan_form(app, ui);
    }
    if act.is_none() {
        act = sheet_menu(app, ui);
    }
    canvas_act(app, act);
}

/// What the sheet, its menu or the plan's form asked for.
pub(crate) enum CanvasAct {
    /// Read a Duct Plan: the box dragged on sheet n (`at`: the plan changed).
    Boxed(usize, [f64; 4], Option<usize>),
    /// The plan's name and scale given: Read It.
    MarkDone,
    /// Read a Duct Plan given up (Esc, Cancel).
    MarkCancel,
    /// Change the plan marked `at` on sheet n.
    Change(usize, usize),
    /// Stop reading the plan marked `at` on sheet n.
    Unmark(usize, usize),
    /// Read a Duct Plan on sheet n.
    ReadHere(usize),
    /// Hide a layer.
    HideLayer(String),
    /// Mark a line or word on sheet n as another layer.
    MarkLayer(usize, almosttakeoff_review::layered::Hit, String),
    /// Every layer shown again.
    ShowAllLayers,
}

fn canvas_act(app: &mut TakeoffApp, act: Option<CanvasAct>) {
    match act {
        Some(CanvasAct::Boxed(n, bx, at)) => app.plan_boxed(n, bx, at),
        Some(CanvasAct::MarkDone) => {
            if let Err(e) = app.mark_plan() {
                if let Some(m) = app.doc_mut().and_then(|d| d.marking.as_mut()) {
                    m.error = Some(e);
                }
            }
        }
        Some(CanvasAct::MarkCancel) => {
            if let Some(d) = app.doc_mut() {
                d.marking = None;
            }
        }
        Some(CanvasAct::Change(n, at)) => app.change_plan(n, at),
        Some(CanvasAct::Unmark(n, at)) => app.unmark_plan(n, at),
        Some(CanvasAct::ReadHere(n)) => app.read_plan_start(Some(n)),
        Some(CanvasAct::HideLayer(id)) => app.set_layer_hidden(Some(&id), true),
        Some(CanvasAct::MarkLayer(n, hit, cls)) => {
            if let Some(d) = app.doc_mut() {
                let said = d.mark_layer(n, &hit, &cls);
                app.note = Some(said);
            }
        }
        Some(CanvasAct::ShowAllLayers) => app.set_layer_hidden(None, false),
        None => {}
    }
}

/// The plan's name and scale, asked once its box is dragged (the classic's Read a Duct Plan dialog): over the sheet,
/// beside the box.
fn plan_form(app: &mut TakeoffApp, ui: &mut Ui) -> Option<CanvasAct> {
    let d = app.doc_mut()?;
    let view = d.view?;
    let m = d.marking.as_mut()?;
    m.bx?;
    let number = d.set.sheets.iter().find(|s| s.n == m.n).map(|s| s.number.clone()).unwrap_or_else(|| format!("p. {}", m.n));
    let mut act = None;
    let change = m.at.is_some();
    let at = egui::pos2(view.center().x - 220.0, view.min.y + 24.0);
    egui::Area::new(egui::Id::unique(("read a duct plan", d.key))).order(egui::Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(440.0);
            ui.heading(if change { "Change the Duct Plan" } else { "Read a Duct Plan" });
            ui.label(format!("What is inside the box on {number} is read as one duct plan at this scale, in place of any plan read there before."));
            ui.add_space(6.0);
            let mut enter = false;
            egui::Grid::new(("plan form", d.key)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Name");
                let o = ui.add(egui::TextEdit::singleline(&mut m.title).char_limit(120).desired_width(300.0)).on_hover_text("What the takeoff calls this plan");
                enter = o.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.end_row();
                ui.label("Scale");
                let (word, _) = crate::plans::nearest_scale(m.ppf);
                egui::ComboBox::from_id_salt(("plan scale", d.key)).selected_text(word).width(300.0).show_ui(ui, |ui| {
                    for (t, v) in crate::plans::PLAN_SCALES {
                        ui.selectable_value(&mut m.ppf, v, t);
                    }
                });
                ui.end_row();
            });
            ui.weak(if m.read.is_empty() { "No scale was read inside the box: pick the one the plan is drawn at".to_string() } else { format!("The scale read inside the box: {}", m.read) });
            if let Some(e) = &m.error {
                ui.colored_label(ui.visuals().error_fg_color, e.as_str());
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let o = Button::new(if change { "Read It Again" } else { "Read It" }).show(ui);
                if o.clicked() || enter {
                    act = Some(CanvasAct::MarkDone);
                }
                if Button::new("Cancel").show(ui).clicked() {
                    act = Some(CanvasAct::MarkCancel);
                }
            });
        });
    });
    if act.is_none() && ui.input(|i| i.key_pressed(Key::Escape)) {
        act = Some(CanvasAct::MarkCancel);
    }
    act
}

/// The menu a right click opened on the sheet (or on a sheet in the list): a plan marked there changed or taken
/// away, Read a Duct Plan Here.
fn sheet_menu(app: &mut TakeoffApp, ui: &mut Ui) -> Option<CanvasAct> {
    let d = app.doc_mut()?;
    let menu = d.menu.clone()?;
    let plans = d.set.review().plans_on(menu.n);
    let mut act = None;
    let mut close = false;
    let layers_on = d.layers_state().on;
    let hit = d.layers.ident.clone().filter(|i| layers_on && menu.p.is_some() && i.n == menu.n);
    let area = egui::Area::new(egui::Id::unique(("sheet menu", d.key))).order(egui::Order::Foreground).fixed_pos(menu.at).show(ui.ctx(), |ui| {
        egui::Frame::menu(ui.style()).show(ui, |ui| {
            ui.set_min_width(220.0);
            // the line or word under the pointer (layers on): hide its layer, or mark it as another
            if let Some(i) = &hit {
                let label = almosttakeoff_layers::layer_label(i.hit.cls);
                ui.weak(crate::layers_view::ident_words(i));
                if ui.button(format!("Hide {label}")).clicked() {
                    act = Some(CanvasAct::HideLayer(i.hit.cls.to_string()));
                }
                ui.menu_button("Mark As…", |ui| {
                    for (id, l, parent) in almosttakeoff_layers::LAYERS {
                        if id == "other" || parent.is_some() {
                            continue;
                        }
                        let kids: Vec<_> = almosttakeoff_layers::LAYERS.iter().filter(|k| k.2 == Some(id)).collect();
                        if kids.is_empty() {
                            if ui.selectable_label(i.hit.cls == id, l).clicked() {
                                act = Some(CanvasAct::MarkLayer(menu.n, i.hit.clone(), id.to_string()));
                            }
                        } else {
                            ui.menu_button(l, |ui| {
                                for (kid, kl, _) in kids {
                                    if ui.selectable_label(i.hit.cls == *kid, *kl).clicked() {
                                        act = Some(CanvasAct::MarkLayer(menu.n, i.hit.clone(), kid.to_string()));
                                    }
                                }
                            });
                        }
                    }
                });
                ui.separator();
                if ui.button("Show All Layers").clicked() {
                    act = Some(CanvasAct::ShowAllLayers);
                }
                ui.separator();
            }
            for (i, m) in plans.iter().enumerate() {
                let inside = menu.p.is_none_or(|p| p[0] >= m.bx[0] && p[0] <= m.bx[2] && p[1] >= m.bx[1] && p[1] <= m.bx[3]);
                if !inside {
                    continue;
                }
                if ui.button(format!("Change \"{}\"…", m.title)).clicked() {
                    act = Some(CanvasAct::Change(menu.n, i));
                }
                if ui.button(format!("Stop Reading \"{}\"", m.title)).clicked() {
                    act = Some(CanvasAct::Unmark(menu.n, i));
                }
            }
            let word = if menu.p.is_some() { "Read a Duct Plan Here…" } else { "Read a Duct Plan…" };
            if ui.button(word).clicked() {
                act = Some(CanvasAct::ReadHere(menu.n));
            }
        });
    });
    // (a click anywhere else, or Escape, closes it; the click that opened it is not one)
    // (a press on the menu or on one of its submenus, which stand on layers of their own over the window, is no
    // press away)
    let ctx = ui.ctx().clone();
    let away = ui.input(|i| {
        i.pointer.any_pressed()
            && !i.pointer.secondary_pressed()
            && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p) && !ctx.layer_id_at(p).is_some_and(|l| matches!(l.order, egui::Order::Foreground | egui::Order::Tooltip)))
    });
    if act.is_some() || away || ui.input(|i| i.key_pressed(Key::Escape)) {
        close = true;
    }
    if close {
        d.menu = None;
    }
    act
}

/// The sheet list's width: the sheet numbers, the widest title, Kind and (when a sheet has a note) Notes, with the
/// list's padding; at least 360, at most 520.
fn sheet_panel_width(ui: &Ui, d: &crate::app::Doc) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let w = |t: &str| ui.painter().layout_no_wrap(t.to_string(), font.clone(), Color32::BLACK).size().x;
    let sheets = &d.set.sheets;
    let number = sheets.iter().map(|s| w(&s.number)).fold(w("Sheet"), f32::max);
    let title = sheets.iter().map(|s| w(&s.title)).fold(w("Title"), f32::max);
    let notes = sheets.iter().any(|s| !d.set.sheet_note(s.n).is_empty());
    // (a cell's padding as the list draws it, measured on the window: about 60 beside a sheet number, 44 beside a title)
    let total = number + 60.0 + title + 44.0 + 76.0 + 56.0 + if notes { 58.0 } else { 0.0 } + 28.0;
    total.clamp(360.0, 520.0)
}

fn sheet_list(app: &mut TakeoffApp, ui: &mut Ui) {
    let Some(d) = app.doc() else { return };
    // the set's own line: its name, a DXF or a DWG and how it was converted, its sheets
    let name = d.set.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| d.set.name.clone());
    let line = crate::sets_view::set_line(&name, app.converted.get(&d.set.path).map(String::as_str), d.set.sheets.len());
    ui.horizontal(|ui| {
        ui.strong("Drawing set");
        ui.label(line).on_hover_text(d.set.path.display().to_string());
    });
    let sheets = &d.set.sheets;
    let at = sheets.iter().position(|s| s.n == d.selected).unwrap_or(0);
    let mut sel = Selection::single(at);
    let notes: Vec<String> = sheets.iter().map(|s| d.set.sheet_note(s.n)).collect();
    // (each sheet's state - read, to check, not read - as a dot beside its count of rows to check)
    let checks: Vec<usize> = sheets.iter().map(|s| d.set.model.rows().filter(|(_, r)| r.page == Some(s.n) && d.set.status(r) == Status::Check).count()).collect();
    let mut columns = vec![
        ColumnSpec::new(ColumnKey::new("number"), "Sheet", ColumnWidth::Content),
        ColumnSpec::new(TITLE, "Title", ColumnWidth::fill(1.0)),
        ColumnSpec::new(KIND, "Kind", ColumnWidth::Fixed(76.0)),
        ColumnSpec::new(CHECK, "Check", ColumnWidth::Fixed(56.0)),
    ];
    // (a narrow Notes column only when a sheet has something to say: a word or two, the note in full as its tip, so the
    // title keeps its room)
    if notes.iter().any(|n| !n.is_empty()) {
        columns.push(ColumnSpec::new(NOTE, "Notes", ColumnWidth::Fixed(58.0)));
    }
    // (a sheet's tip: its title, why no plan view of it was read, the plans marked on it by hand)
    let marked: Vec<usize> = sheets.iter().map(|s| d.set.review().plans_on(s.n).len()).collect();
    let tips: Vec<String> = sheets
        .iter()
        .zip(&marked)
        .map(|(s, k)| {
            let mut tip = vec![format!("{}{}", s.number, if s.title.is_empty() { String::new() } else { format!(" · {}", s.title) })];
            // (how much of its text was read: a sheet not read for the takeoff says so)
            match d.set.model.sheets.iter().find(|m| m.n == s.n) {
                Some(m) if !m.read => tip.push(format!("{}: not read for the takeoff", m.kind_word)),
                Some(m) if m.chars_total > 0 => tip.push(format!("{} of {} {} read", m.chars_read, m.chars_total, if m.chars_total == 1 { "character" } else { "characters" })),
                _ => {}
            }
            if !s.plan_why.is_empty() {
                tip.push(format!("No plan view read: {}. Right-click: Read a Duct Plan…", s.plan_why));
            }
            if *k > 0 {
                tip.push(format!("{k} {} marked by you (Read a Duct Plan)", if *k == 1 { "plan" } else { "plans" }));
            }
            tip.retain(|t| !t.is_empty());
            tip.join("\n")
        })
        .collect();
    let out = List::<usize>::new("Sheets").columns(columns).natural_height(true).selection(Bind::bound(&mut sel)).show_items(ui, &Sheets(sheets), &mut |key, icx| {
        let s = &sheets[*key];
        let k = checks[*key];
        // (a sheet not read for the takeoff: its kind, skipped)
        let title = match d.set.model.sheets.iter().find(|m| m.n == s.n) {
            Some(m) if !m.read => format!("{} (skipped)", m.kind_word),
            _ if s.title.is_empty() => s.kind_word().to_string(),
            _ => s.title.clone(),
        };
        let mut row = ListRow::new(s.number.clone()).cells(icx.cells()).cell(TITLE, title).cell_tip(TITLE, tips[*key].clone()).cell(KIND, s.kind_word()).cell(CHECK, if k > 0 { format!("    {k}") } else { String::new() }).cell_tip(CHECK, if k > 0 { format!("{k} to check") } else { "Nothing to check".to_string() });
        let note = &notes[*key];
        if !note.is_empty() {
            row = row.cell(NOTE, note_word(note)).cell_tip(NOTE, note.clone());
        }
        row
    });
    // the dots: green read, orange to check (or characters not read), grey not read for the takeoff
    let painter = ui.painter();
    for row in &out.shown {
        let Some(s) = d.set.model.sheets.iter().find(|x| sheets.get(row.key).is_some_and(|y| y.n == x.n)) else { continue };
        let Some((_, r)) = row.cells.iter().find(|(k, _)| *k == CHECK) else { continue };
        let k = checks[row.key];
        let color = if !s.read {
            ui.visuals().weak_text_color()
        } else if k > 0 || s.chars_read < s.chars_total {
            Color32::from_rgb(0xd0, 0x8a, 0x00)
        } else {
            Color32::from_rgb(0x2f, 0x8a, 0x4e)
        };
        painter.circle_filled(egui::pos2(r.left() + 10.0, r.center().y), 4.0, color);
    }
    let pick = sel.items.last().copied().filter(|k| *k != at).and_then(|k| sheets.get(k)).map(|s| s.n);
    // a right click on a sheet: its menu (Read a Duct Plan…, a plan marked on it changed or taken away)
    let menu = out.events.iter().find_map(|e| match e {
        craft::ui::contract::CollectionEvent::ContextMenu(r) => sheets.get(r.key).map(|s| (s.n, r.at)),
        _ => None,
    });
    if let Some(n) = pick {
        app.select(n);
    }
    if let (Some((n, at)), Some(d)) = (menu, app.doc_mut()) {
        d.menu = Some(crate::app::SheetMenu { n, at, p: None });
    }
}

/// The set's notes in full, in plain words (what the reading says of the set: OCR, scans, text layers, turned sheets).
fn set_notes(app: &mut TakeoffApp, ui: &mut Ui) {
    let Some(d) = app.doc() else { return };
    let flags = &d.set.result.flags;
    if !flags.is_empty() {
        ui.add_space(8.0);
        ui.separator();
        ui.strong(format!("Notes on this set ({})", flags.len()));
        for f in flags {
            ui.add_space(4.0);
            ui.label(f.as_str());
        }
    }
}

/// A sheet's note in a word for the narrow Notes column (the note in full is its tip).
fn note_word(note: &str) -> &'static str {
    if note.starts_with("Scan") {
        "Scan"
    } else if note.starts_with("Needs OCR") || note.starts_with("OCR could not") {
        "No OCR"
    } else if note.contains("OCR") {
        "OCR"
    } else if note.starts_with("Drawn turned") {
        "Turned"
    } else {
        "Note"
    }
}

fn schedules(app: &mut TakeoffApp, ui: &mut Ui) {
    let Some(d) = app.doc() else { return };
    ui.heading("Schedules on this sheet");
    let mut any = false;
    for (k, s) in d.set.schedules_on(d.selected).enumerate() {
        any = true;
        ui.add_space(4.0);
        ui.strong(if s.title.is_empty() { "Schedule" } else { &s.title });
        let first = s.columns.first().map(|c| c.key.as_str()).unwrap_or("");
        let rows: Vec<Vec<String>> = s
            .rows
            .iter()
            .map(|r| s.columns.iter().map(|c| if c.key == first && !r.tag.is_empty() { r.tag.clone() } else { r.cells.get(&c.key).cloned().unwrap_or_default() }).collect())
            .collect();
        let columns: Vec<ColumnSpec> = s.columns.iter().enumerate().map(|(i, c)| ColumnSpec::new(ColumnKey::index(i as u32), if c.header.is_empty() { c.key.clone() } else { c.header.clone() }, ColumnWidth::Content)).collect();
        // the table as wide as its columns, the panel scrolling sideways when it is narrower
        let font = egui::TextStyle::Body.resolve(ui.style());
        let text_w = |t: &str| ui.painter().layout_no_wrap(t.to_string(), font.clone(), Color32::BLACK).size().x;
        let wide: f32 = s
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| rows.iter().map(|r| text_w(&r[i])).fold(text_w(if c.header.is_empty() { &c.key } else { &c.header }), f32::max) + 28.0)
            .sum();
        egui::ScrollArea::horizontal().id_salt(("schedule", d.key, k)).show(ui, |ui| {
            ui.set_min_width(wide);
            let mut sel: Selection<usize> = Selection::default();
            Table::<usize>::new(format!("{} ({})", if s.title.is_empty() { "Schedule" } else { &s.title }, k + 1), columns).natural_height(true).striped(true).selection(Bind::bound(&mut sel)).show_items(ui, &Rows(&rows), &mut |key, icx| {
                let r = &rows[*key];
                let mut row = ListRow::new(r.first().cloned().unwrap_or_default()).cells(icx.cells());
                for (i, c) in r.iter().enumerate().skip(1) {
                    row = row.cell(ColumnKey::index(i as u32), c.clone());
                }
                row
            });
        });
    }
    if !any {
        ui.weak("No schedules read on this sheet.");
    }
}

enum RowAct {
    Pick(String),
    Accept(String),
    LeaveOut(String),
    StartFix(String),
    Save(String, Vec<(String, String, String)>, bool),
    Cancel,
    Show(String),
    Reset(String),
    Forget(String),
    AskAi(String),
}

/// A list's name as the Found lists and the list's heading say it.
pub fn found_word(l: &almosttakeoff_review::List) -> String {
    match l.id.as_str() {
        "devices" => "Air devices".into(),
        "runs" => "Duct runs".into(),
        "marks" => "Dampers & access".into(),
        "vavs" => "VAV boxes".into(),
        "rooms" => "Rooms".into(),
        "symbols" => "Legend symbols".into(),
        "glyphs" => "Not read".into(),
        "changes" => "Changes".into(),
        "library" => "From the library".into(),
        _ if l.label.is_empty() => l.title.clone(),
        _ => l.label.clone(),
    }
}

/// What was found, list by list, under the sheets (the classic's Found on the schedules / Found on the plans /
/// Characters): each with its rows in the takeoff and how many are to check; a click shows the list on the right.
/// To check, first, shows every row the reading flagged.
fn found_lists(app: &mut TakeoffApp, ui: &mut Ui) {
    let Some(d) = app.doc() else { return };
    let s = &d.set;
    let review = s.review();
    let mut pick: Option<Option<String>> = None;
    ui.add_space(6.0);
    ui.separator();
    let check = s.to_check();
    if ui.selectable_label(d.list.is_none(), format!("To check ({check})")).clicked() {
        pick = Some(None);
    }
    for (group, head) in [("changes", "Changes"), ("schedules", "Found on the schedules"), ("plans", "Found on the plans"), ("text", "Characters")] {
        let lists: Vec<&almosttakeoff_review::List> = s.model.lists.iter().filter(|l| l.group == group).collect();
        if lists.is_empty() {
            if group == "plans" {
                ui.add_space(4.0);
                ui.strong(head);
                ui.weak(if s.result.plans.is_empty() { "no plan view read" } else { "nothing found on the plan views read" });
            }
            continue;
        }
        ui.add_space(4.0);
        ui.strong(head);
        for l in lists {
            let (total, k) = almosttakeoff_review::review::count_of(&l.rows, review);
            let text = if k > 0 { format!("{} ({total}), {k} to check", found_word(l)) } else { format!("{} ({total})", found_word(l)) };
            let o = ui.selectable_label(d.list.as_deref() == Some(l.id.as_str()), text).on_hover_text(format!("{}: {}", l.title, l.sheets.join(", ")));
            if o.clicked() {
                pick = Some(Some(l.id.clone()));
            }
        }
    }
    // what an AI app did through AI control, list by list (a click shows that list with only those rows)
    let by_ai: Vec<(String, String, usize)> = s.model.lists.iter().map(|l| (l.id.clone(), found_word(l), l.rows.iter().filter(|r| review.item(&r.id).is_some_and(|it| it.from_ai())).count())).filter(|x| x.2 > 0).collect();
    let mut ai_pick = None;
    if !by_ai.is_empty() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.strong("Done by AI");
            ui.weak("AI control, Ask AI, AI Fill");
        });
        for (id, word, n) in &by_ai {
            let on = d.list.as_deref() == Some(id.as_str()) && d.ai_only;
            if ui.selectable_label(on, format!("{word} ({n} AI)")).on_hover_text(format!("{n} done by AI: by AI control, or values Ask AI or AI Fill put in. Accept or edit a row yourself and its AI tag goes.")).clicked() {
                ai_pick = Some(id.clone());
            }
        }
    }
    if let (Some(id), Some(d)) = (ai_pick, app.doc_mut()) {
        d.list = Some(id);
        d.ai_only = true;
        d.picked = None;
        d.fixing = None;
        return;
    }
    if let (Some(list), Some(d)) = (pick, app.doc_mut()) {
        d.ai_only = false;
        // (the row looked at stays picked when the list shown holds it)
        let keep = d.picked.as_deref().and_then(|id| d.set.row(id)).is_some_and(|r| match list.as_deref() {
            None => r.status0 == Status::Check,
            Some(l) => r.list == l,
        });
        if !keep {
            d.picked = None;
            d.fixing = None;
        }
        d.list = list;
    }
}

/// A cell's value for sorting (the classic's sortValue): a length in feet and inches as inches, a duct size by its
/// area, a number as itself, anything else its text in lower case.
pub fn sort_value(cell: &str) -> Result<f64, String> {
    let t = cell.trim();
    if let Some((f, i)) = t.strip_suffix('"').and_then(|x| x.split_once("'-")) {
        if let (Ok(f), Ok(i)) = (f.parse::<f64>(), i.parse::<f64>()) {
            return Ok(f * 12.0 + i);
        }
    }
    let lead: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    if let Ok(a) = lead.parse::<f64>() {
        let rest = &t[lead.len()..];
        if let Some(r) = rest.strip_prefix('Ø') {
            let _ = r;
            return Ok(std::f64::consts::PI / 4.0 * a * a);
        }
        if let Some(r) = rest.strip_prefix('×').or_else(|| rest.strip_prefix('x')) {
            let b: String = r.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            if let Ok(b) = b.parse::<f64>() {
                return Ok(a * b);
            }
        }
    }
    match t.replace(',', "").parse::<f64>() {
        Ok(n) if !t.is_empty() => Ok(n),
        _ => Err(t.to_lowercase()),
    }
}

/// Two texts in the order a person reads them: their numbers by value ("A-2" before "A-10").
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = x.peek().copied().filter(char::is_ascii_digit) {
                    na.push(c);
                    x.next();
                }
                let mut nb = String::new();
                while let Some(c) = y.peek().copied().filter(char::is_ascii_digit) {
                    nb.push(c);
                    y.next();
                }
                let o = na.parse::<u128>().unwrap_or(0).cmp(&nb.parse::<u128>().unwrap_or(0));
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            (Some(p), Some(q)) => {
                let o = p.cmp(&q);
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// The rows of a list as the table shows them: only what AI did (when asked), the sheet shown's rows first in a list
/// over several sheets, then sorted by the column picked (`sort`: key, descending).
pub fn table_rows<'a>(list: &'a almosttakeoff_review::List, review: &almosttakeoff_review::Review, ai_only: bool, here: usize, sort: Option<(&str, bool)>) -> Vec<&'a Row> {
    let mut rows: Vec<(usize, &Row, almosttakeoff_review::review::Effective)> = list.rows.iter().enumerate().map(|(i, r)| (i, r, almosttakeoff_review::effective(r, review))).collect();
    if ai_only {
        rows.retain(|x| x.2.item.is_some_and(|it| it.from_ai()));
    }
    match sort {
        None if list.sheets.len() > 1 => rows.sort_by_key(|x| (x.1.page != Some(here), x.0)),
        None => {}
        Some((k, desc)) => rows.sort_by(|a, b| {
            let (x, y) = (sort_value(a.2.cells.get(k).map(String::as_str).unwrap_or("")), sort_value(b.2.cells.get(k).map(String::as_str).unwrap_or("")));
            let o = match (&x, &y) {
                (Ok(p), Ok(q)) => p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal),
                _ => natural(&x.clone().map(|v| almosttakeoff_review::model::js_num(v)).unwrap_or_else(|e| e), &y.clone().map(|v| almosttakeoff_review::model::js_num(v)).unwrap_or_else(|e| e)),
            };
            let o = o.then(a.0.cmp(&b.0));
            if desc {
                o.reverse()
            } else {
                o
            }
        }),
    }
    rows.into_iter().map(|x| x.1).collect()
}

/// The rows of a list as a table of its columns and a state each, sortable by a click on a column's head; a click on a
/// row picks it (and shows it on its sheet).
fn list_table(app: &mut TakeoffApp, ui: &mut Ui, list_id: &str) {
    let Some(d) = app.doc() else { return };
    let s = &d.set;
    let Some(l) = s.model.list(list_id) else { return };
    let review = s.review();
    let sort = d.sort.as_ref().filter(|x| x.0 == list_id).map(|x| (x.1.as_str(), x.2));
    let rows = table_rows(l, review, d.ai_only, d.selected, sort);
    let state = ColumnKey::new("state");
    let mut columns: Vec<ColumnSpec> = l.columns.iter().enumerate().map(|(i, c)| {
        let spec = ColumnSpec::new(ColumnKey::index(i as u32), c.label.clone(), if i == 0 { ColumnWidth::Content } else { ColumnWidth::fill(1.0) }).sortable();
        if c.num { spec.numeric() } else { spec }
    }).collect();
    columns.push(ColumnSpec::new(state.clone(), "State", ColumnWidth::Fixed(92.0)).sortable());
    let keys: Vec<String> = l.columns.iter().map(|c| c.key.clone()).collect();
    let texts: Vec<(String, Vec<String>, String)> = rows.iter().map(|r| {
        let e = almosttakeoff_review::effective(r, review);
        let ai = e.item.is_some_and(|it| it.from_ai());
        (r.id.clone(), keys.iter().map(|k| e.cells.get(k).cloned().unwrap_or_default()).collect(), format!("{}{}", status_word(e.status), if ai { " · AI" } else { "" }))
    }).collect();
    let at = texts.iter().position(|t| Some(t.0.as_str()) == d.picked.as_deref());
    let mut sel = match at {
        Some(i) => Selection::single(i),
        None => Selection::default(),
    };
    let sorted = sort.map(|(k, desc)| {
        let key = if k == "state" { state.clone() } else { keys.iter().position(|x| x == k).map(|i| ColumnKey::index(i as u32)).unwrap_or(state.clone()) };
        if desc { craft::ui::contract::ColumnSort::descending(key) } else { craft::ui::contract::ColumnSort::ascending(key) }
    });
    struct TableRows<'a>(&'a [(String, Vec<String>, String)]);
    impl DisplayOrder<usize> for TableRows<'_> {
        fn len(&self) -> usize {
            self.0.len()
        }
        fn key(&self, at: usize) -> usize {
            at
        }
        fn index_of(&self, key: &usize) -> Option<usize> {
            (*key < self.0.len()).then_some(*key)
        }
        fn text(&self, at: usize) -> Option<Cow<'_, str>> {
            self.0.get(at).and_then(|r| r.1.first()).map(|c| Cow::Borrowed(c.as_str()))
        }
    }
    impl ItemSource<usize> for TableRows<'_> {}
    let out = Table::<usize>::new(format!("{} rows", found_word(l)), columns).natural_height(true).striped(true).sort(sorted).empty(if d.ai_only { "AI control has done nothing in this list now (or you took it over)." } else { "Nothing in this list." }).selection(Bind::bound(&mut sel)).show_items(ui, &TableRows(&texts), &mut |key, icx| {
        let t = &texts[*key];
        let mut row = ListRow::new(t.1.first().cloned().unwrap_or_default()).cells(icx.cells());
        for (i, c) in t.1.iter().enumerate().skip(1) {
            row = row.cell(ColumnKey::index(i as u32), c.clone()).cell_tip(ColumnKey::index(i as u32), c.clone());
        }
        row.cell(ColumnKey::new("state"), t.2.clone())
    });
    let mut new_sort: Option<(String, bool)> = None;
    for e in &out.events {
        if let craft::ui::contract::CollectionEvent::Column(craft::ui::contract::ColumnEvent::Sort { key, descending, .. }) = e {
            let k = if *key == state { "state".to_string() } else { (0..keys.len()).find(|i| ColumnKey::index(*i as u32) == *key).map(|i| keys[i].clone()).unwrap_or_default() };
            new_sort = Some((k, *descending));
        }
    }
    let picked = sel.items.last().copied().filter(|k| Some(*k) != at).and_then(|k| texts.get(k)).map(|t| t.0.clone());
    if let Some(d) = app.doc_mut() {
        if let Some((k, desc)) = new_sort {
            d.sort = Some((list_id.to_string(), k, desc));
        }
    }
    if let Some(id) = picked {
        app.pick_row(&id, true);
    }
}

fn review_list(app: &mut TakeoffApp, ui: &mut Ui) {
    let shown_id = app.doc().and_then(|d| d.list.clone()).filter(|l| app.doc().is_some_and(|d| d.set.model.list(l).is_some()));
    // a list shown: Only what AI did, and its rows as a sortable table over the row looked at
    if let Some(l) = shown_id.as_deref() {
        let Some(d) = app.doc() else { return };
        let list = d.set.model.list(l).unwrap();
        let (total, k) = almosttakeoff_review::review::count_of(&list.rows, d.set.review());
        ui.heading(format!("{} ({total})", found_word(list)));
        ui.weak(format!("{} · {}", list.sheets.join(", "), if k > 0 { format!("{k} to check. Pick a row to see it on its sheet.") } else { "Nothing to check here. Pick a row to see it on its sheet.".to_string() }));
        let n_ai = list.rows.iter().filter(|r| d.set.review().item(&r.id).is_some_and(|it| it.from_ai())).count();
        if n_ai > 0 || d.ai_only {
            let mut on = d.ai_only;
            let changed = ui.horizontal(|ui| {
                let c = ui.checkbox(&mut on, "Only what AI did").on_hover_text("Show only the rows AI did: AI control checked, left out or changed them, or Ask AI or AI Fill put values in. Accept or edit one yourself and it leaves this view").changed();
                ui.weak(format!("{n_ai} AI"));
                c
            }).inner;
            if changed {
                if let Some(d) = app.doc_mut() {
                    d.ai_only = on;
                }
            }
        }
        list_table(app, ui, l);
        ui.add_space(6.0);
    }
    let Some(d) = app.doc() else { return };
    let s = &d.set;
    let shown = d.list.as_deref().and_then(|l| s.model.list(l));
    let rows: Vec<&Row> = match shown {
        // (the row looked at, its card under the table)
        Some(l) => l.rows.iter().filter(|r| d.picked.as_deref() == Some(r.id.as_str())).collect(),
        None => s.flagged(),
    };
    if shown.is_none() {
        ui.heading(format!("To check ({})", s.to_check()));
    }
    if rows.is_empty() {
        if shown.is_none() {
            ui.weak("The reading flagged nothing to check.");
        }
        return;
    }
    let mut act = None;
    let mut places: Vec<(String, &'static str, Rect, bool)> = vec![];
    let mut fixing = d.fixing.as_ref().map(|f| (f.id.clone(), f.values.clone(), f.omit, f.error.clone()));
    let picked = d.picked.clone();
    let reveal = d.reveal.clone();
    let mut revealed = false;
    let (can_ask, busy) = (app.can_ask(), app.ai_busy());
    for row in rows {
        let e = almosttakeoff_review::effective(row, s.review());
        let is_picked = picked.as_deref() == Some(row.id.as_str());
        ui.separator();
        let mut frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(4, 2)).corner_radius(3.0);
        if is_picked {
            frame = frame.fill(ui.visuals().selection.bg_fill.gamma_multiply(0.35)).stroke(Stroke::new(1.0, ui.visuals().selection.stroke.color));
        }
        let block = frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                let o = ui.selectable_label(is_picked, egui::RichText::new(format!("{} {}", list_word(&row.list), row.label)).strong());
                if o.clicked() {
                    act = Some(RowAct::Pick(row.id.clone()));
                }
                // a right click: the row's commands (the classic list's menu)
                o.context_menu(|ui| {
                    if ui.add_enabled(e.status != Status::Accepted, egui::Button::new("Accept")).clicked() {
                        act = Some(RowAct::Accept(row.id.clone()));
                        ui.close();
                    }
                    if fix_field(row).is_some() && ui.button("Fix…").clicked() {
                        act = Some(RowAct::StartFix(row.id.clone()));
                        ui.close();
                    }
                    if can_ask && row.bx.is_some() && row.page.is_some() && ui.add_enabled(!busy, egui::Button::new("Ask AI…")).clicked() {
                        act = Some(RowAct::AskAi(row.id.clone()));
                        ui.close();
                    }
                    if row.page.is_some() && ui.button("Show").clicked() {
                        act = Some(RowAct::Show(row.id.clone()));
                        ui.close();
                    }
                    if e.item.is_some() && ui.button("Use the Reading").clicked() {
                        act = Some(RowAct::Reset(row.id.clone()));
                        ui.close();
                    }
                });
                ui.weak(&row.sheet);
                let tone = match e.status {
                    Status::Check => ui.visuals().warn_fg_color,
                    Status::Omitted => ui.visuals().weak_text_color(),
                    _ => ui.visuals().text_color(),
                };
                ui.colored_label(tone, status_word(e.status));
            });
            let cells: Vec<String> = row.fields.iter().filter_map(|f| e.cells.get(&f.key).filter(|v| !v.is_empty()).map(|v| format!("{}: {v}", f.label))).collect();
            let more: Vec<String> = ["len", "from", "to", "cfm", "room"].iter().filter(|k| !row.fields.iter().any(|f| f.key == **k)).filter_map(|k| e.cells.get(*k).filter(|v| !v.is_empty()).map(|v| format!("{}: {v}", k_word(k)))).collect();
            let all: Vec<String> = cells.into_iter().chain(more).collect();
            if !all.is_empty() {
                ui.label(all.join(", "));
            }
            for w in &e.why {
                ui.label(format!("Why: {w}"));
            }
            match &mut fixing {
                Some((id, values, omit, error)) if *id == row.id => {
                    // every value of the row, each with what the reading gave when it was changed, and Leave it out
                    egui::Grid::new(("fix", row.id.as_str())).num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                        for (key, label, text, _) in values.iter_mut() {
                            ui.label(format!("{label}:"));
                            ui.text_edit_singleline(text).on_hover_text(fix_hint(row, key));
                            ui.end_row();
                        }
                    });
                    if !almosttakeoff_review::is_glyph_row(row) {
                        ui.checkbox(omit, "Leave it out of the takeoff (not really there, or not new work)");
                    }
                    ui.horizontal(|ui| {
                        if Button::new("Save").show(ui).clicked() {
                            act = Some(RowAct::Save(id.clone(), values.iter().map(|(k, _, t, w)| (k.clone(), t.clone(), w.clone())).collect(), *omit));
                        }
                        if Button::new("Cancel").show(ui).clicked() {
                            act = Some(RowAct::Cancel);
                        }
                    });
                    if let Some(er) = error {
                        ui.colored_label(ui.visuals().error_fg_color, er.as_str());
                    }
                }
                _ => {
                    ui.horizontal_wrapped(|ui| {
                        let on = e.status != Status::Accepted;
                        let o = Button::new("Accept").enabled(on).tooltip("The row is right as it reads (A)").show(ui);
                        places.push((row.id.clone(), "Accept", o.response.rect, on));
                        if o.clicked() {
                            act = Some(RowAct::Accept(row.id.clone()));
                        }
                        if fix_field(row).is_some() {
                            let o = Button::new("Fix").tooltip("Change what was read (F2)").show(ui);
                            places.push((row.id.clone(), "Fix", o.response.rect, true));
                            if o.clicked() {
                                act = Some(RowAct::StartFix(row.id.clone()));
                            }
                        }
                        if can_ask && row.bx.is_some() && row.page.is_some() {
                            let o = Button::new("Ask AI…").enabled(!busy).tooltip("Ask the AI on this PC to read it from the sheet").show(ui);
                            places.push((row.id.clone(), "Ask AI…", o.response.rect, !busy));
                            if o.clicked() {
                                act = Some(RowAct::AskAi(row.id.clone()));
                            }
                        }
                        let on = e.status != Status::Omitted;
                        let o = Button::new("Leave out").enabled(on).tooltip("Leave the row out of the takeoff").show(ui);
                        places.push((row.id.clone(), "Leave out", o.response.rect, on));
                        if o.clicked() {
                            act = Some(RowAct::LeaveOut(row.id.clone()));
                        }
                        if row.page.is_some() {
                            let o = Button::new("Show").tooltip("Show it on its sheet").show(ui);
                            places.push((row.id.clone(), "Show", o.response.rect, true));
                            if o.clicked() {
                                act = Some(RowAct::Show(row.id.clone()));
                            }
                        }
                        if e.item.is_some() {
                            let o = Button::new("Use the Reading").tooltip("Take your answer back: the row as the reading gave it").show(ui);
                            places.push((row.id.clone(), "Use the Reading", o.response.rect, true));
                            if o.clicked() {
                                act = Some(RowAct::Reset(row.id.clone()));
                            }
                        }
                        if row.list == "library" {
                            let o = Button::new("Forget").tooltip("The glyph library was taught this character wrong: forget it and read the set again").show(ui);
                            places.push((row.id.clone(), "Forget", o.response.rect, true));
                            if o.clicked() {
                                act = Some(RowAct::Forget(row.id.clone()));
                            }
                        }
                    });
                }
            }
        });
        if reveal.as_deref() == Some(row.id.as_str()) {
            block.response.scroll_to_me(Some(egui::Align::Center));
            revealed = true;
        }
    }
    for (id, name, rect, on) in places {
        // (only where it can be seen: the panel scrolls)
        if ui.clip_rect().intersects(rect) {
            app.place(format!("{name} {id}"), name, rect, on);
        }
    }
    // the text typed goes back to the tab
    if let Some(d) = app.doc_mut() {
        if let Some((id, values, omit, error)) = fixing {
            d.fixing = Some(Fixing { id, values, omit, error });
        }
        if revealed {
            d.reveal = None;
        }
    }
    match act {
        Some(RowAct::Pick(id)) => app.pick_row(&id, true),
        Some(RowAct::Accept(id)) => {
            app.pick_row(&id, false);
            app.accept(&id);
        }
        Some(RowAct::LeaveOut(id)) => {
            app.pick_row(&id, false);
            app.leave_out(&id);
        }
        Some(RowAct::StartFix(id)) => {
            let _ = app.row_command("edit", Some(&id));
        }
        Some(RowAct::Save(id, values, omit)) => match app.fix_row(&id, &values, omit) {
            Ok(()) => {
                if let Some(d) = app.doc_mut() {
                    d.fixing = None;
                }
            }
            Err(er) => {
                if let Some(f) = app.doc_mut().and_then(|d| d.fixing.as_mut()) {
                    f.error = Some(er);
                }
            }
        },
        Some(RowAct::Cancel) => {
            if let Some(d) = app.doc_mut() {
                d.fixing = None;
            }
        }
        Some(RowAct::Show(id)) => app.pick_row(&id, true),
        Some(RowAct::Reset(id)) => {
            app.pick_row(&id, false);
            app.reset_row(&id);
        }
        Some(RowAct::Forget(id)) => app.forget_glyph(&id),
        Some(RowAct::AskAi(id)) => {
            if let Err(e) = app.ask_ai(Some(&id)) {
                app.note = Some(e);
            }
        }
        None => {}
    }
}

/// The review's keys, when no text is being typed: N Next to Check (Shift+N the one before), A Accept and F2 Fix on the
/// row looked at; the arrows, Home and End go through the list shown, Enter shows the row on its sheet, Escape lets go of it.
fn review_keys(app: &mut TakeoffApp, ui: &Ui) {
    // (Ask AI's and AI Fill's windows take the keys while they are open: Esc stops a question there)
    if app.doc().is_none() || ui.ctx().egui_wants_keyboard_input() || app.ai.ask.is_some() || app.ai.fill.is_some() || app.ai.score.is_some() {
        return;
    }
    let step = ui.input(|i| {
        if i.modifiers.any() {
            None
        } else if i.key_pressed(Key::ArrowDown) {
            Some(1)
        } else if i.key_pressed(Key::ArrowUp) {
            Some(-1)
        } else if i.key_pressed(Key::Home) {
            Some(i64::MIN)
        } else if i.key_pressed(Key::End) {
            Some(i64::MAX)
        } else {
            None
        }
    });
    if let Some(by) = step {
        app.step_row(by);
        return;
    }
    let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter) && !i.modifiers.any(), i.key_pressed(Key::Escape)));
    if let Some(d) = app.doc_mut() {
        if enter && d.fixing.is_none() {
            if let Some(id) = d.picked.clone() {
                d.show(&id);
                return;
            }
        }
        if escape && d.picked.is_some() && d.fixing.is_none() {
            d.picked = None;
            return;
        }
    }
    let (n, back, a, f2) = ui.input(|i| {
        let plain = !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command;
        (plain && !i.modifiers.shift && i.key_pressed(Key::N), plain && i.modifiers.shift && i.key_pressed(Key::N), plain && !i.modifiers.shift && i.key_pressed(Key::A) && !i.events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::A, repeat: true, .. })), i.key_pressed(Key::F2))
    });
    if n || back {
        app.next_check(back);
    } else if a {
        let _ = app.row_command("accept", None);
    } else if f2 {
        let _ = app.row_command("edit", None);
    }
}

/// What a value's box says when pointed at: what the reading gave, and how to write it.
fn fix_hint(row: &Row, key: &str) -> String {
    let f = row.fields.iter().find(|f| f.key == key);
    let mut parts = vec![format!("Read: {}", row.cells.get(key).filter(|v| !v.is_empty()).map(String::as_str).unwrap_or("nothing"))];
    match f.map(|f| f.ty) {
        Some(FieldType::Sizes) => parts.push("One size for the whole run, or one per change along it: 12x10 > 10x8".into()),
        Some(FieldType::Char) => parts.push("Learned for every set: Read Again reads it on every sheet".into()),
        _ => {
            if let Some(h) = f.and_then(|f| f.hint.as_ref()) {
                parts.push(h.clone());
            }
        }
    }
    parts.join(" · ")
}

fn k_word(k: &str) -> &'static str {
    match k {
        "len" => "Length",
        "from" => "From",
        "to" => "To",
        "cfm" => "CFM",
        "room" => "Room",
        _ => "",
    }
}

/// The sheet: drawn, zoomed and panned, with the duct runs over it. -> what Read a Duct Plan's box or the sheet's menu
/// asked for.
fn canvas(d: &mut Doc, ui: &mut Ui) -> Option<CanvasAct> {
    let (view, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let painter = ui.painter_at(view);
    painter.rect_filled(view, 0.0, ui.visuals().faint_bg_color);
    let sheet = d.set.sheets.iter().find(|s| s.n == d.selected).cloned()?;
    let mut act = None;
    // Read a Duct Plan: the next left drag draws the box (sheet points), Esc cancels
    let boxing = d.marking.as_ref().is_some_and(|m| m.bx.is_none() && m.n == sheet.n);
    if d.marking.as_ref().is_some_and(|m| m.n != sheet.n) {
        d.marking = None;
    }
    d.view = Some(view);
    let (w, h) = (sheet.width() as f32, sheet.height() as f32);
    if d.fit_next || ui.input(|i| i.key_pressed(Key::F6)) {
        d.camera = Camera::fit(view, w, h);
        d.fit_next = false;
    }
    // Show: centred on the row, zoomed so it takes about a third of the view
    if let Some(id) = d.show_next.take() {
        if let Some(b) = row_box(&d.set, &sheet, &id) {
            d.camera = Camera::fit(view, w, h).focus(view, sheet.page, b);
        }
    }
    if resp.hovered() {
        let (dy, at) = ui.input(|i| {
            let wheel: f32 = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                        egui::MouseWheelUnit::Point => delta.y,
                        egui::MouseWheelUnit::Line => delta.y * 40.0,
                        egui::MouseWheelUnit::Page => delta.y * 400.0,
                    }),
                    _ => None,
                })
                .sum();
            (wheel + i.zoom_delta().ln() * 400.0, i.pointer.hover_pos())
        });
        if dy != 0.0 {
            if let Some(at) = at {
                d.camera.zoom_at(view, at, wheel_factor(dy));
            }
        }
    }
    let sheet_at = |cam: &Camera, at: Pos2| sheet.from_page(cam.to_sheet(view, sheet.page, at));
    if boxing {
        if resp.drag_started_by(PointerButton::Primary) {
            let from = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
            if let (Some(m), Some(at)) = (d.marking.as_mut(), from) {
                m.start = Some(sheet_at(&d.camera, at));
                m.now = m.start;
            }
        }
        if resp.dragged_by(PointerButton::Primary) {
            if let (Some(m), Some(at)) = (d.marking.as_mut(), resp.interact_pointer_pos()) {
                m.now = Some(sheet_at(&d.camera, at));
            }
        }
        if resp.drag_stopped_by(PointerButton::Primary) {
            if let Some(m) = d.marking.as_mut() {
                if let (Some(a), Some(b)) = (m.start, m.now) {
                    let bx = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
                    // (a box too small to hold a plan: a slip, drag again)
                    if bx[2] - bx[0] > 8.0 && bx[3] - bx[1] > 8.0 {
                        act = Some(CanvasAct::Boxed(sheet.n, bx, m.at));
                    }
                }
                m.start = None;
                m.now = None;
            }
        }
        if resp.dragged_by(PointerButton::Middle) {
            d.camera.pan(resp.drag_delta());
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) || resp.secondary_clicked() {
            act = Some(CanvasAct::MarkCancel);
        }
    } else if resp.dragged_by(PointerButton::Middle) || resp.dragged_by(PointerButton::Primary) {
        d.camera.pan(resp.drag_delta());
    }
    let layers_on = d.layers_state().on && d.set.plans_on(sheet.n) > 0;
    // a right click: the sheet's menu there (with layers on, for the line or word under it too)
    if !boxing && resp.secondary_clicked() {
        if let Some(at) = resp.interact_pointer_pos() {
            let p = sheet_at(&d.camera, at);
            if layers_on {
                d.identify_at(sheet.n, p[0], p[1]);
            }
            d.menu = Some(crate::app::SheetMenu { n: sheet.n, at, p: Some(p) });
        }
    }
    // a click picks the row it lands on (a run near its line, anything else inside its box: the list shown first), or
    // lets go of the one picked
    if resp.clicked() && !boxing {
        if let Some(at) = resp.interact_pointer_pos() {
            let p = sheet.from_page(d.camera.to_sheet(view, sheet.page, at));
            let tol = (6.0 / d.camera.zoom as f64).max(1.5);
            match almosttakeoff_review::pick_at(&d.set.model, d.list.as_deref(), sheet.n, p[0], p[1], tol).map(|r| r.id.clone()) {
                Some(id) => d.pick(&id, false),
                None => {
                    d.picked = None;
                    d.fixing = None;
                }
            }
            // (with layers on, what is drawn there is named)
            if layers_on {
                d.identify_at(sheet.n, p[0], p[1]);
            } else {
                d.layers.ident = None;
            }
        }
    }
    // the sheet's pixels, drawn as fine as the zoom needs
    // (no bigger than the GPU takes in one picture: a texture's side is capped by the device)
    let max_side = ui.input(|i| i.max_texture_side).max(256) as f32;
    let want = scale_for(d.camera.zoom * ui.ctx().pixels_per_point(), w, h).min(max_side / w.max(h).max(1.0));
    let page_rect = d.camera.sheet_rect(view, w, h);
    let current = d.texture.as_ref().filter(|t| t.0 == sheet.n);
    if current.is_none_or(|t| t.1 != want) && d.asked != Some((sheet.n, want)) {
        d.renderer.ask(sheet.n, want);
        d.asked = Some((sheet.n, want));
    }
    let tex = current.map(|t| t.2.id());
    painter.rect_filled(page_rect, 0.0, Color32::WHITE);
    if layers_on {
        // Show as layers: the sheet drawn from its own lines and words, a hidden layer gone
        let cam = d.camera;
        crate::layers_view::draw_layers(&painter, d, &sheet, view, cam);
    } else if let Some(tex) = tex {
        painter.image(tex, page_rect, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    }
    painter.rect_stroke(page_rect, 0.0, Stroke::new(1.0, ui.visuals().weak_text_color()), egui::StrokeKind::Outside);
    // the duct runs read on it, in their systems' colours, with their sizes placed clear of each other
    let frame = sheet.page;
    let cam = d.camera;
    let width = (cam.zoom * 6.0).clamp(2.0, 14.0);
    let ring = d.ringing().map(String::from);
    let runs = d.set.runs_on(sheet.n);
    let font = FontId::proportional((cam.zoom * 9.0).clamp(10.0, 16.0));
    let mut lines: Vec<(Vec<Pos2>, egui::Vec2)> = vec![];
    let mut texts = vec![];
    for (row, sys, size, out) in &runs {
        let color = system_color(sys);
        let pts: Vec<Pos2> = row.line.iter().flatten().map(|p| { let q = sheet.on_page(*p); cam.to_screen(view, frame, q[0], q[1]) }).collect();
        let stroke = if *out { Stroke::new(width * 0.5, color.gamma_multiply(0.35)) } else { Stroke::new(width, color.gamma_multiply(0.75)) };
        painter.add(egui::Shape::line(pts.clone(), stroke));
        if !size.is_empty() && !*out {
            let galley = painter.layout_no_wrap(format!("{sys} {size}"), font.clone(), color);
            lines.push((pts, galley.size()));
            texts.push(galley);
        }
    }
    let legend_area = Rect::from_min_max(egui::pos2(view.max.x - 140.0, view.min.y), egui::pos2(view.max.x, view.min.y + 110.0));
    for (r, g) in crate::labels::place(&lines, width / 2.0 + 2.0, &[legend_area]).into_iter().zip(texts) {
        if let Some(r) = r {
            painter.rect_filled(r.expand(1.0), 2.0, Color32::from_white_alpha(200));
            painter.galley(r.min, g, Color32::PLACEHOLDER);
        }
    }
    // the row looked at, outlined: a run by its centreline (its box would only trace its own outer legs), anything else
    // by its box
    let picked_row = d.picked.as_deref().filter(|id| ring.as_deref() != Some(*id)).and_then(|id| d.set.row(id)).filter(|r| r.page == Some(sheet.n));
    if let Some(line) = picked_row.and_then(|r| r.line.as_ref()).filter(|l| l.len() >= 2) {
        let pts: Vec<Pos2> = line.iter().map(|p| { let q = sheet.on_page(*p); cam.to_screen(view, frame, q[0], q[1]) }).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(width + 4.0, ui.visuals().selection.stroke.color.gamma_multiply(0.6))));
    } else if let Some(b) = picked_row.and_then(|r| row_box(&d.set, &sheet, &r.id)) {
        let r = Rect::from_two_pos(cam.to_screen(view, frame, b[0], b[1]), cam.to_screen(view, frame, b[2], b[3])).expand(5.0);
        painter.rect_stroke(r, 3.0, Stroke::new(2.0, ui.visuals().selection.stroke.color), egui::StrokeKind::Outside);
    }
    // the schedule on show, outlined on its sheet; the line or word a click named in the layers
    let accent = ui.visuals().selection.stroke.color;
    if let Some(b) = d.list.as_deref().and_then(|l| d.set.model.list(l)).filter(|l| l.group == "schedules" && l.page == Some(sheet.n)).and_then(|l| l.bx) {
        let b = sheet.box_on_page(b);
        let r = Rect::from_two_pos(cam.to_screen(view, frame, b[0], b[1]), cam.to_screen(view, frame, b[2], b[3])).expand(4.0);
        painter.rect_stroke(r, 3.0, Stroke::new(2.0, accent.gamma_multiply(0.8)), egui::StrokeKind::Outside);
    }
    if let Some(b) = d.layers.ident.as_ref().filter(|i| i.n == sheet.n && layers_on).and_then(|i| i.bx) {
        let b = sheet.box_on_page(b);
        let r = Rect::from_two_pos(cam.to_screen(view, frame, b[0], b[1]), cam.to_screen(view, frame, b[2], b[3])).expand(3.0);
        painter.rect_stroke(r, 2.0, Stroke::new(2.0, accent), egui::StrokeKind::Outside);
    }
    // the row Show went to, ringed for a few seconds
    if let Some(b) = ring.as_deref().and_then(|id| row_box(&d.set, &sheet, id)) {
        let r = Rect::from_two_pos(cam.to_screen(view, frame, b[0], b[1]), cam.to_screen(view, frame, b[2], b[3])).expand(8.0);
        painter.rect_stroke(r, 4.0, Stroke::new(3.0, ui.visuals().selection.stroke.color), egui::StrokeKind::Outside);
    }
    // what the plans read tells of this sheet
    if sheet.kind == "plan" && d.set.plans_on(sheet.n) == 0 {
        let why = if sheet.plan_why.is_empty() { "no plan view was read".to_string() } else { sheet.plan_why.clone() };
        // (a label of its own over the sheet, wrapped to the view's width: the whole sentence is read, never cut at the
        // panel's edge; the legend's corner kept clear)
        let room = Rect::from_min_max(view.min + egui::vec2(12.0, 12.0), egui::pos2((view.max.x - 152.0).max(view.min.x + 120.0), view.max.y - 12.0));
        let warn = ui.visuals().warn_fg_color;
        ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
            ui.add(egui::Label::new(egui::RichText::new(format!("No duct runs on this sheet: {why}")).size(14.0).color(warn)).wrap());
        });
    }
    let mut systems: Vec<&str> = runs.iter().map(|r| r.1.as_str()).collect();
    systems.sort_unstable();
    systems.dedup();
    for (k, sys) in systems.iter().enumerate() {
        let at = egui::pos2(view.max.x - 12.0, view.min.y + 14.0 + 18.0 * k as f32);
        painter.text(at, Align2::RIGHT_TOP, format!("{} ({sys})", system_word(sys)), FontId::proportional(13.0), system_color(sys));
    }
    // the caption: the sheet's number, and the row outlined, what a click named, or the schedule on show
    let caption = caption_of(d, &sheet, layers_on);
    {
        let g = painter.layout(caption, FontId::proportional(13.0), ui.visuals().text_color(), (view.width() - 24.0).max(80.0));
        let at = egui::pos2(view.min.x + 10.0, view.max.y - g.size().y - 10.0);
        painter.rect_filled(Rect::from_min_size(at, g.size()).expand(5.0), 4.0, ui.visuals().window_fill.gamma_multiply(0.92));
        painter.galley(at, g, Color32::PLACEHOLDER);
    }
    // the plans marked by hand (Read a Duct Plan): a dashed box each, with its name and scale
    let screen_box = |b: [f64; 4]| {
        let b = sheet.box_on_page(b);
        Rect::from_two_pos(cam.to_screen(view, frame, b[0], b[1]), cam.to_screen(view, frame, b[2], b[3]))
    };
    let blue = Color32::from_rgb(0x1f, 0x6f, 0xd1);
    for m in d.set.review().plans_on(sheet.n) {
        let r = screen_box(m.bx);
        dashed_rect(&painter, r, Stroke::new(2.0, blue));
        let text = format!("{} · {}", m.title, m.scale);
        let g = painter.layout_no_wrap(text, FontId::proportional(13.0), blue);
        let at = egui::pos2(r.min.x + 4.0, r.min.y + 4.0);
        painter.rect_filled(Rect::from_min_size(at, g.size()).expand(2.0), 2.0, Color32::from_white_alpha(220));
        painter.galley(at, g, blue);
    }
    // the box being dragged, or the one being named
    if let Some(m) = d.marking.as_ref().filter(|m| m.n == sheet.n) {
        let b = m.bx.or_else(|| Some([m.start?[0], m.start?[1], m.now?[0], m.now?[1]]).map(|b| [b[0].min(b[2]), b[1].min(b[3]), b[0].max(b[2]), b[1].max(b[3])]));
        if let Some(b) = b {
            let r = screen_box(b);
            painter.rect_filled(r, 0.0, blue.gamma_multiply(0.08));
            dashed_rect(&painter, r, Stroke::new(2.0, blue));
        }
        if m.bx.is_none() {
            let hint = format!("{} · Drag a box around the duct plan (its drawing, not the title block) · Esc cancels", sheet.number);
            let g = painter.layout_no_wrap(hint, FontId::proportional(14.0), ui.visuals().strong_text_color());
            let at = egui::pos2(view.center().x - g.size().x / 2.0, view.min.y + 12.0);
            painter.rect_filled(Rect::from_min_size(at, g.size()).expand(6.0), 4.0, ui.visuals().window_fill);
            painter.galley(at, g, Color32::PLACEHOLDER);
        }
    }
    act
}

/// The caption under the sheet (the classic's #caption): the sheet's number and its title, or the row outlined (and
/// what a click in the layers named), or what a click named, or the schedule shown with how to outline a row.
pub fn caption_of(d: &Doc, sheet: &SheetItem, layers_on: bool) -> String {
    let hit = d.layers.ident.as_ref().filter(|i| i.n == sheet.n && layers_on).map(|i| {
        let what = if i.hit.kind == "word" { "a word" } else { "a line" };
        format!("{}{} ({what}; right-click to mark it)", almosttakeoff_layers::layer_label(i.hit.cls), i.symbol.as_ref().map(|s| format!(": {s}")).unwrap_or_default())
    });
    let row = d.picked.as_deref().and_then(|id| d.set.row(id)).filter(|r| r.page == Some(sheet.n));
    let list = d.list.as_deref().and_then(|l| d.set.model.list(l));
    let what = if let Some(r) = row {
        format!("{} outlined{}", r.label, hit.map(|h| format!(" · {h}")).unwrap_or_default())
    } else if let Some(h) = hit {
        h
    } else if let Some(l) = list.filter(|l| l.group == "schedules" && l.page == Some(sheet.n)) {
        format!("{}: pick a row to outline it", l.title)
    } else {
        sheet.title.clone()
    };
    if what.is_empty() {
        sheet.number.clone()
    } else {
        format!("{} · {what}", sheet.number)
    }
}

/// A dashed rectangle.
fn dashed_rect(painter: &egui::Painter, r: Rect, stroke: Stroke) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    painter.extend(egui::Shape::dashed_line(&pts, stroke, 8.0, 5.0));
}

/// A row's place on the page as drawn (its box, or its run's extent).
pub fn row_box(set: &Loaded, sheet: &SheetItem, id: &str) -> Option<[f64; 4]> {
    let row = set.row(id)?;
    let b = row.bx.or_else(|| {
        let l = row.line.as_ref()?;
        let xs = l.iter().map(|p| p[0]);
        let ys = l.iter().map(|p| p[1]);
        Some([xs.clone().fold(f64::INFINITY, f64::min), ys.clone().fold(f64::INFINITY, f64::min), xs.fold(f64::NEG_INFINITY, f64::max), ys.fold(f64::NEG_INFINITY, f64::max)])
    })?;
    Some(sheet.box_on_page(b))
}
