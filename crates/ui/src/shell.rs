//! The window in the framework's shell: the title bar (Home, a tab per open set), the toolbar (Open, the exports,
//! Undo, Redo, Fit), the status line (the reading's progress, what the last action said) and the body: Home with the
//! recent sets, or the set's tab.

use crate::app::TakeoffApp;
use crate::set::Export;
use craft::behavior::IconId;
use craft::ui::bars::{Bar, BarKind};
use craft::ui::buttons::{Button, IconButton, SplitButton};
use craft::ui::contract::Entry;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::runtime::env::WindowKey;
use craft::ui::shell::{AppShell, RecentFile, Slot, StartAction, StartScreen, TitleBar};
use craft::ui::tabs::{DocumentTab, DocumentTabs, DocumentTabsEvent};

/// The window, one pass.
pub fn show(app: &mut TakeoffApp, ui: &mut egui::Ui) {
    // (the shell lays a slot out more than once a pass: labels that take the pointer would meet their own ids)
    ui.style_mut().interaction.selectable_labels = false;
    AppShell::new(WindowKey::main())
        .title_bar(|ui, _, app: &mut TakeoffApp| title_bar(app, ui))
        .top(Slot::new("tools"), |ui, _, app: &mut TakeoffApp| toolbar(app, ui))
        .status(true, |ui, _, app: &mut TakeoffApp| status(app, ui))
        .body(|ui, _, app: &mut TakeoffApp| match (app.active, app.shown_model) {
            (Some(_), _) => crate::view::show(app, ui),
            (None, Some(_)) => crate::model_view::show(app, ui),
            (None, None) => home(app, ui),
        })
        .show(ui, app);
    // Export Layouts' window and Export CSV's choice of layout, over the window
    crate::layouts_view::show(app, ui);
    // Ask AI, AI Fill and the AI Score, over the window
    crate::ask_view::show(app, ui);
}

/// Home and a tab per open set.
fn title_bar(app: &mut TakeoffApp, ui: &mut egui::Ui) {
    TitleBar::new().show(ui, |ui, _| {
        let o = IconButton::new(IconId::new("home")).label("Home").selected(app.active.is_none() && app.shown_model.is_none()).show(ui);
        app.place("title Home", "Home", o.response.rect, true);
        if o.clicked() {
            app.active = None;
            app.shown_model = None;
        }
        // the sets, then the building models
        let mut tabs: Vec<DocumentTab<u64>> = app.docs.iter().map(|d| DocumentTab::new(d.key, d.set.name.clone()).closable(true).tooltip(d.set.path.display().to_string())).collect();
        tabs.extend(app.models.iter().map(|m| DocumentTab::new(m.key, m.name().to_string()).closable(true).tooltip(format!("{} (building model)", m.path.display()))));
        let mut strip = DocumentTabs::new("Drawing sets", &tabs);
        if let Some(d) = app.doc() {
            strip = strip.selected(d.key);
        } else if let Some(m) = app.model() {
            strip = strip.selected(m.key);
        }
        let out = strip.show(ui);
        // Previous Set / Next Set (Ctrl+PageUp / Ctrl+PageDown), round again at the ends
        let more = app.tab_count() > 1;
        let o = IconButton::new(IconId::new("chevron-left")).label("Previous Set").enabled(more).show(ui);
        app.place("title Previous Set", "Previous Set", o.response.rect, more);
        if o.clicked() {
            app.run_noted("set.prev");
            app.step_set(-1);
        }
        let o = IconButton::new(IconId::new("chevron-right")).label("Next Set").enabled(more).show(ui);
        app.place("title Next Set", "Next Set", o.response.rect, more);
        if o.clicked() {
            app.run_noted("set.next");
            app.step_set(1);
        }
        for e in out.events {
            match e {
                DocumentTabsEvent::Selected(k) | DocumentTabsEvent::Picked(k) => {
                    if let Some(i) = app.docs.iter().position(|d| d.key == k) {
                        app.active = Some(i);
                        app.shown_model = None;
                    } else if let Some(i) = app.models.iter().position(|m| m.key == k) {
                        app.show_model(i);
                    }
                }
                DocumentTabsEvent::CloseRequested(k) => {
                    if let Some(i) = app.docs.iter().position(|d| d.key == k) {
                        app.close(i);
                    } else if let Some(i) = app.models.iter().position(|m| m.key == k) {
                        app.close_model(i);
                    }
                }
                _ => {}
            }
        }
    });
}

/// Open, Read Again, Next to Check, the exports, Undo, Redo and Fit.
fn toolbar(app: &mut TakeoffApp, ui: &mut egui::Ui) {
    let open = app.doc().is_some();
    let (undo, redo) = app.doc().map(|d| (d.set.history.can_undo(), d.set.history.can_redo())).unwrap_or((false, false));
    let mut pick = None;
    let picker = app.has_picker();
    let sends = app.can_send();
    // (each button's place kept for Show me: the last layout of the pass is the one shown)
    let mut places: Vec<(&'static str, egui::Rect, bool)> = vec![];
    Bar::new("Tools", BarKind::Tool).show(ui, |ui, _| {
        let o = Button::new("Open…").icon(IconId::new("folder-open")).enabled(picker).show(ui);
        places.push(("Open…", o.response.rect, picker));
        if o.clicked() {
            pick = Some(Act::Open);
        }
        let again = open && app.reading().is_none();
        let o = Button::new("Read Again").enabled(again).tooltip("Read the set again (a character just taught is read on every sheet)").show(ui);
        places.push(("Read Again", o.response.rect, again));
        if o.clicked() {
            pick = Some(Act::Again);
        }
        let o = Button::new("Read a Duct Plan…").enabled(again).tooltip("Drag a box around a duct plan on the sheet and give its scale: it is read as a duct plan").show(ui);
        places.push(("Read a Duct Plan…", o.response.rect, again));
        if o.clicked() {
            pick = Some(Act::Plan);
        }
        let cmp = again && app.can_compare();
        let o = Button::new("Compare With Earlier Set…").enabled(cmp).tooltip("Read an earlier set of the job and list what changed since it (an addendum, a reissue)").show(ui);
        places.push(("Compare With Earlier Set…", o.response.rect, cmp));
        if o.clicked() {
            pick = Some(Act::Compare);
        }
        let next = app.doc().is_some_and(|d| d.set.to_check() > 0);
        let o = Button::new("Next to Check").enabled(next).tooltip("The next row to check, on its sheet (N; Shift+N the one before)").show(ui);
        places.push(("Next to Check", o.response.rect, next));
        if o.clicked() {
            pick = Some(Act::Next);
        }
        if app.can_ask() {
            // the AI on this PC reads the row looked at from a picture of its sheet, or every row to check on the sheet
            let row = app.doc().is_some_and(|d| d.picked.as_deref().and_then(|id| d.set.row(id)).is_some_and(|r| r.bx.is_some() && r.page.is_some()));
            let o = Button::new("Ask AI…").enabled(row && !app.ai_busy()).tooltip("Ask the AI on this PC to read the row from the sheet: its answer is a suggestion you check").show(ui);
            places.push(("Ask AI…", o.response.rect, row));
            if o.clicked() {
                pick = Some(Act::AskAi);
            }
            let o = Button::new("AI Fill…").enabled(open && !app.ai_busy()).tooltip("The AI on this PC reads every row still to check on this sheet, or is scored on the rows you corrected").show(ui);
            places.push(("AI Fill…", o.response.rect, open));
            if o.clicked() {
                pick = Some(Act::AiFill);
            }
        }
        for what in Export::ALL {
            let o = Button::new(what.word()).enabled(open).show(ui);
            places.push((what.word(), o.response.rect, open));
            if o.clicked() {
                pick = Some(if what == Export::Csv { Act::Csv } else { Act::Export(what) });
            }
        }
        let o = Button::new("Export Layouts…").tooltip("Your own CSV layouts: the lines at the top, the sections and columns you want, in your order").show(ui);
        places.push(("Export Layouts…", o.response.rect, true));
        if o.clicked() {
            pick = Some(Act::Layouts);
        }
        let changes = app.doc().is_some_and(|d| d.set.changes.as_ref().is_some_and(|c| !c.changes.is_empty()));
        if changes {
            let o = Button::new("Export Changes CSV").tooltip("What changed since the earlier set, as a CSV").show(ui);
            places.push(("Export Changes CSV", o.response.rect, true));
            if o.clicked() {
                pick = Some(Act::Export(Export::Changes));
            }
        }
        if sends {
            // the sheet shown, to AlmostCAD TAKEOFF (a sheet with a plan view read)
            let plan = app.doc().is_some_and(|d| d.set.plans_on(d.selected) > 0);
            let o = Button::new("Send to AlmostCAD").enabled(plan).tooltip("Send the sheet shown to AlmostCAD TAKEOFF, which builds it in 3D and checks it").show(ui);
            places.push(("Send to AlmostCAD", o.response.rect, plan));
            if o.clicked() {
                pick = Some(Act::SendCad);
            }
            // the sheet shown, or every sheet (the arrow's menu)
            let entries = [Entry::new(0u8, "This sheet"), Entry::new(1u8, "All sheets")];
            let o = SplitButton::new("Send to AlmostCAM", &entries).enabled(open).show(ui);
            places.push(("Send to AlmostCAM", o.response.rect, open));
            if o.response.clicked() || o.chosen == Some(0) {
                pick = Some(Act::Send(false));
            } else if o.chosen == Some(1) {
                pick = Some(Act::Send(true));
            }
        }
        let o = Button::new("Undo").icon(IconId::new("undo")).enabled(undo).show(ui);
        places.push(("Undo", o.response.rect, undo));
        if o.clicked() {
            pick = Some(Act::Undo);
        }
        let o = Button::new("Redo").icon(IconId::new("redo")).enabled(redo).show(ui);
        places.push(("Redo", o.response.rect, redo));
        if o.clicked() {
            pick = Some(Act::Redo);
        }
        let o = Button::new("Fit").enabled(open).tooltip("Fit the sheet to the view (F6)").show(ui);
        places.push(("Fit", o.response.rect, open));
        places.push(("Fit the sheet", o.response.rect, open));
        if o.clicked() {
            pick = Some(Act::Fit);
        }
    });
    for (name, rect, on) in places {
        app.place(format!("tool {name}"), name, rect, on);
    }
    match pick {
        Some(Act::Open) => app.open_dialog(),
        Some(Act::Again) => app.read_again(),
        Some(Act::Plan) => app.read_plan_start(None),
        Some(Act::Compare) => app.compare_dialog(),
        Some(Act::Csv) => app.export_csv(),
        Some(Act::Layouts) => app.open_layouts(),
        Some(Act::Next) => {
            app.next_check(false);
        }
        Some(Act::AskAi) => {
            if let Err(e) = app.ask_ai(None) {
                app.note = Some(e);
            }
        }
        Some(Act::AiFill) => {
            if let Err(e) = app.ai_fill() {
                app.note = Some(e);
            }
        }
        Some(Act::Export(what)) => app.run_export(what),
        Some(Act::Send(all)) => app.send_almostcam(all),
        Some(Act::SendCad) => app.send_almostcad(),
        Some(Act::Undo) => app.undo(),
        Some(Act::Redo) => app.redo(),
        Some(Act::Fit) => {
            if let Some(d) = app.doc_mut() {
                d.fit_next = true;
            }
        }
        None => {}
    }
}

enum Act {
    Open,
    Again,
    Plan,
    Compare,
    Csv,
    Layouts,
    Next,
    AskAi,
    AiFill,
    Export(Export),
    Send(bool),
    SendCad,
    Undo,
    Redo,
    Fit,
}

/// The reading's progress, the set's counts, what the last action said.
fn status(app: &mut TakeoffApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        if let Some(name) = app.reading().map(String::from) {
            ui.spinner();
            ui.label(match app.progress {
                Some((d, t)) if t > 0 => format!("Reading {name}: sheet {} of {t}", d.min(t)),
                _ => format!("Reading {name}…"),
            });
            // Stop (Esc): the set is not opened (a Read Again leaves the set as it was)
            let o = Button::new("Stop").tooltip("Stop reading the set (Esc)").show(ui);
            app.place("status Stop", "Stop", o.response.rect, true);
            if o.clicked() {
                app.run_noted("set.stop");
                app.stop_reading();
            }
        } else if let Some(d) = app.doc() {
            let s = &d.set;
            let runs = s.model.list("runs").map(|l| l.rows.len()).unwrap_or(0);
            let check = s.to_check();
            ui.label(format!(
                "{} sheets, {} schedules, {runs} duct runs; {}",
                s.sheets.len(),
                s.result.schedules.len(),
                if check == 0 { "nothing left to check".to_string() } else { format!("{check} to check") }
            ));
        } else if let Some(m) = app.model() {
            let lines: usize = (0..m.takeoffs.len()).map(|i| m.counts(i)[0]).sum();
            let n = m.takeoffs.len();
            ui.label(format!("Building model: {n} {} with duct, {lines} duct {}", if n == 1 { "level" } else { "levels" }, if lines == 1 { "line" } else { "lines" }));
        }
        if let Some(e) = app.error() {
            ui.colored_label(ui.visuals().error_fg_color, format!("Could not open {e}"));
        }
        if let Some(n) = app.note() {
            ui.weak(n);
        }
    });
}

/// Home: Open and the recent sets.
fn home(app: &mut TakeoffApp, ui: &mut egui::Ui) {
    let files: Vec<RecentFile> = app
        .recent
        .iter()
        .map(|r| RecentFile::new(r.path.clone(), crate::set::file_name_of(&r.path)).opened(r.opened))
        .collect();
    let (mut view, mut sort) = (app.recent_view, app.recent_sort);
    let out = StartScreen::new(Bind::bound(&mut view), Bind::bound(&mut sort), &files).offers_new(false).drop_hint("Open a drawing set (a PDF, or a DXF drawing) or a building model (IFC)").show(ui);
    app.recent_view = view;
    app.recent_sort = sort;
    for a in out.actions {
        match a {
            StartAction::Open => app.open_dialog(),
            StartAction::OpenRecent(p) => app.open_path(p),
            StartAction::RemoveRecent(p) => app.forget_recent(Some(&p)),
            StartAction::ClearRecent => app.forget_recent(None),
            _ => {}
        }
    }
}
