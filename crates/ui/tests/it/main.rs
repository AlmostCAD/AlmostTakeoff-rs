//! The window, driven as a person drives it (egui_kittest): the made-up sample set opened in its own tab, its sheets
//! listed, its schedules as tables, a flagged duct run accepted, left out and fixed with Undo and Redo, the answers
//! kept beside the set and there again when it is opened again, the exports written through the Save dialog and read
//! back, Show going to a row, and a sheet drawn turned on its page with its runs on its ducts.
//!
//! Each test works on a copy of the fixture in a folder of its own (the review is written beside the set).

use almosttakeoff_review::Status;
use almosttakeoff_ui::set::Loaded;
use almosttakeoff_ui::{install, Export, TakeoffApp};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

mod ask;
mod control;
mod review;
mod sets;
mod shot;
mod plans;
mod turned;

pub(crate) fn fixture(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests").join(p)
}

/// A folder of the test's own, emptied first (the build folder's, not the system's).
pub(crate) fn scratch(name: &str) -> PathBuf {
    // (Cargo's own folder for integration tests' files, under the build folder)
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("it-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A copy of a fixture in `dir`.
pub(crate) fn copy(fx: &str, dir: &Path) -> PathBuf {
    let to = dir.join(Path::new(fx).file_name().unwrap());
    std::fs::copy(fixture(fx), &to).unwrap();
    to
}

/// Where the scripted Save dialog wrote, by what it was asked.
type Saved = Arc<Mutex<Vec<(String, String)>>>;

pub(crate) struct Window {
    pub h: Harness<'static, TakeoffApp>,
    pub saved: Saved,
}

/// The window with `path` opened and read (the reading runs on its own thread: the window steps until it is done).
/// The Save dialog is scripted: it saves into `dir` under the name offered.
pub(crate) fn window_at(path: &Path, dir: &Path, gpu: bool) -> Window {
    let (path, dir) = (path.to_path_buf(), dir.to_path_buf());
    let saved: Saved = Arc::default();
    let said = saved.clone();
    // (the light look the framework installs: the harness would otherwise switch egui to its dark one under it)
    let builder = Harness::builder().with_size(egui::vec2(1500.0, 950.0)).with_theme(egui::Theme::Light);
    let builder = if gpu { builder.wgpu() } else { builder };
    // (ALMOSTTAKEOFF_TOFU: draw a missing character as a box, to see what egui warns of in a picture)
    let builder = if std::env::var_os("ALMOSTTAKEOFF_TOFU").is_some() { builder.allow_missing_glyphs() } else { builder };
    let data = dir.join("data");
    let mut h = builder.build_eframe(move |cc| {
        install(&cc.egui_ctx, Arc::new(craft::window::system::NoWindows)).expect("the runtime");
        let mut app = TakeoffApp::new(&cc.egui_ctx, Some(data));
        let out = dir.clone();
        app.set_saver(Box::new(move |title, _folder, name, ext| {
            said.lock().unwrap().push((title.to_string(), name.to_string()));
            assert!(name.ends_with(ext), "{name} offered as .{ext}");
            Some(out.join(name))
        }));
        app.open_path(path);
        app
    });
    settle(&mut h);
    Window { h, saved }
}

/// Steps until the reading is done and the sheet shown is drawn.
pub(crate) fn settle(h: &mut Harness<'static, TakeoffApp>) {
    for _ in 0..600 {
        h.step();
        if h.state().reading().is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(h.state().reading().is_none(), "the set was read");
    assert_eq!(h.state().error(), None);
    drawn(h);
}

/// Steps until the sheet shown is drawn.
pub(crate) fn drawn(h: &mut Harness<'static, TakeoffApp>) {
    for _ in 0..200 {
        h.step();
        if h.state().doc().is_some_and(|d| d.drawn().map(|x| x.0) == Some(d.selected)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    h.run_steps(2);
}

fn window(fx: &str, name: &str) -> Window {
    let dir = scratch(name);
    let path = copy(fx, &dir);
    window_at(&path, &dir, false)
}

/// Picks a sheet in the list by its number (the list's is the first of its labels).
pub(crate) fn pick_sheet(h: &mut Harness<'static, TakeoffApp>, number: &str) {
    h.get_all_by_label(number).next().unwrap_or_else(|| panic!("{number} in the sheet list")).click();
    h.run_steps(3);
    drawn(h);
}

fn flagged_run(h: &Harness<'static, TakeoffApp>) -> String {
    let set = &h.state().doc().unwrap().set;
    set.flagged().into_iter().find(|r| r.list == "runs").expect("the reading flagged a run (a size not labeled)").id.clone()
}

fn status(h: &Harness<'static, TakeoffApp>, id: &str) -> Status {
    let set = &h.state().doc().unwrap().set;
    set.status(set.row(id).unwrap())
}

#[test]
fn the_set_opens_in_its_tab_with_its_sheets_listed() {
    for fx in ["pdf/sample-set.pdf", "dxf/sample-set.dxf"] {
        let w = window(fx, &fx.replace('/', "-"));
        let h = &w.h;
        assert_eq!(h.state().docs.len(), 1, "{fx}: one tab");
        assert_eq!(h.state().active, Some(0), "the set's tab shown, not Home");
        assert!(h.get_all_by_label(Path::new(fx).file_name().unwrap().to_str().unwrap()).next().is_some(), "the tab named for the file");
        for number in ["M-001", "M-101", "M-601"] {
            assert!(h.get_all_by_label(number).next().is_some(), "{fx}: {number}");
        }
        assert!(h.get_all_by_label("HVAC - FLOOR PLAN").next().is_some());
        assert_eq!(h.state().recent().len(), 1, "remembered for Home");
    }
}

#[test]
fn home_lists_the_set_opened_and_a_tab_closes() {
    let mut w = window("pdf/sample-set.pdf", "home");
    w.h.get_by_label("Home").click();
    w.h.run_steps(3);
    assert_eq!(w.h.state().active, None, "Home shown");
    assert!(w.h.get_all_by_label("sample-set.pdf").next().is_some(), "the recent set on Home");
    w.h.state_mut().close(0);
    w.h.run_steps(2);
    assert!(w.h.state().docs.is_empty());
}

#[test]
fn the_schedule_sheet_shows_its_schedules_cells() {
    let mut w = window("pdf/sample-set.pdf", "schedules");
    assert!(w.h.query_by_label("101 OFFICE").is_none(), "the legend sheet is shown first: no VAV schedule yet");
    pick_sheet(&mut w.h, "M-601");
    assert_eq!(w.h.state().doc().unwrap().selected, 3);
    for cell in ["101 OFFICE", "1,000", "VAV-2", "103 CONFERENCE", "EF-1", "SQ-1", "22 x 22", "RG-2"] {
        assert!(w.h.get_all_by_label(cell).next().is_some(), "{cell}");
    }
}

#[test]
fn accept_leave_out_undo_and_redo_are_kept_beside_the_set() {
    let dir = scratch("review");
    let path = copy("pdf/sample-set.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    let id = flagged_run(&w.h);
    assert_eq!(status(&w.h, &id), Status::Check);
    assert!(w.h.get_all_by_label("To check (1)").next().is_some());
    w.h.get_by_label("Accept").click();
    w.h.run_steps(3);
    assert_eq!(status(&w.h, &id), Status::Accepted);
    assert!(w.h.get_all_by_label("To check (0)").next().is_some());
    w.h.get_by_label("Undo").click();
    w.h.run_steps(3);
    assert_eq!(status(&w.h, &id), Status::Check, "Undo takes the accept back");
    w.h.get_by_label("Redo").click();
    w.h.run_steps(3);
    assert_eq!(status(&w.h, &id), Status::Accepted, "Redo puts it again");
    w.h.get_by_label("Leave out").click();
    w.h.run_steps(3);
    assert_eq!(status(&w.h, &id), Status::Omitted);
    let kept = dir.join("sample-set.pdf.review.json");
    let text = std::fs::read_to_string(&kept).expect("the review kept beside the set");
    assert!(text.contains(&id) && text.contains("\"omit\": true"), "{text}");
    // opened again: the answer is there
    drop(w);
    let again = window_at(&path, &dir, false);
    assert_eq!(status(&again.h, &id), Status::Omitted, "left out still, after closing and opening again");
}

#[test]
fn a_fix_takes_a_size_and_refuses_what_is_not_one() {
    let mut w = window("pdf/sample-set.pdf", "fix");
    let id = flagged_run(&w.h);
    w.h.get_by_label("Fix").click();
    w.h.run_steps(3);
    // (Fix opens every value of the run: its system, then its sizes)
    let field = w.h.get_all_by_role(egui::accesskit::Role::TextInput).nth(1).expect("the run's sizes, after its system");
    field.focus();
    field.type_text("x");
    w.h.run_steps(2);
    w.h.get_by_label("Save").click();
    w.h.run_steps(3);
    assert!(w.h.query_by_label_contains("is not a size").is_some(), "the size with an x on the end is refused, and why is said");
    assert_ne!(status(&w.h, &id), Status::Edited);
    // a good size goes in
    assert!(w.h.state_mut().fix(&id, "size", "14x10").is_ok());
    w.h.run_steps(2);
    assert_eq!(status(&w.h, &id), Status::Edited);
    let set = &w.h.state().doc().unwrap().set;
    let run = set.runs_on(2).into_iter().find(|r| r.0.id == id).unwrap();
    assert!(run.2.contains("14"), "the run drawn with its fixed size: {}", run.2);
}

#[test]
fn exports_write_what_the_reading_gives_and_read_back() {
    let dir = scratch("exports");
    let path = copy("pdf/sample-set.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    pick_sheet(&mut w.h, "M-101");
    for what in Export::ALL {
        w.h.get_by_label(what.word()).click();
        w.h.run_steps(3);
    }
    let saved = w.saved.lock().unwrap().clone();
    assert_eq!(saved.len(), 3, "a Save dialog for each: {saved:?}");
    let set = &w.h.state().doc().unwrap().set;
    for (what, (_, name)) in Export::ALL.into_iter().zip(&saved) {
        let written = std::fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let expect = set.export(what, 2).unwrap();
        assert_eq!(written, expect, "{name}: the file is what the reading gives");
        if what.ext() == "json" {
            let v: serde_json::Value = serde_json::from_str(&written).expect("JSON that reads back");
            assert_eq!(serde_json::to_value(&v).unwrap(), serde_json::from_str::<serde_json::Value>(&expect).unwrap());
            if what == Export::AlmostCad {
                assert!(v["runs"].as_array().is_some_and(|r| !r.is_empty()), "the sheet's runs, for AlmostCAD");
            }
        } else {
            assert!(written.starts_with('\u{feff}') && written.contains("\r\n"), "CSV as spreadsheets open it");
            assert!(written.contains("VAV-1"), "with the schedules");
        }
    }
    assert!(saved[0].1.contains("M-101") && saved[0].1.ends_with(".takeoff.json"), "the sheet's takeoff named for it: {}", saved[0].1);
}

#[test]
fn show_centres_zooms_and_rings_the_row() {
    let mut w = window("pdf/sample-set.pdf", "show");
    let id = flagged_run(&w.h);
    let fit = { w.h.state().doc().unwrap().camera.zoom };
    w.h.get_by_label("Show").click();
    w.h.run_steps(3);
    let d = w.h.state().doc().unwrap();
    assert_eq!(d.selected, 2, "the run's sheet");
    assert_eq!(d.ringing(), Some(id.as_str()), "rung");
    assert!(d.camera.zoom > fit, "zoomed in on it");
}

#[test]
fn the_wheel_zooms_and_f6_fits() {
    let mut w = window("pdf/sample-set.pdf", "wheel");
    pick_sheet(&mut w.h, "M-101");
    let set = &w.h.state().doc().unwrap().set;
    assert!(set.runs_on(2).len() >= 5, "the plan's duct runs, to draw over it");
    let lengths: Vec<String> = set.model.list("runs").unwrap().rows.iter().filter_map(|r| r.cells.get("len").cloned()).collect();
    assert!(!lengths.is_empty() && lengths.iter().all(|l| l.contains('\'') && l.ends_with('"')), "lengths in feet and inches: {lengths:?}");
    let before = w.h.state().doc().unwrap().camera.zoom;
    w.h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(700.0, 480.0)));
    w.h.run_steps(1);
    w.h.input_mut().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 120.0), modifiers: egui::Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel });
    w.h.run_steps(2);
    assert!(w.h.state().doc().unwrap().camera.zoom > before, "zoomed in at the pointer");
    w.h.key_press(egui::Key::F6);
    w.h.run_steps(2);
    assert!((w.h.state().doc().unwrap().camera.zoom - before).abs() < 1e-3, "F6 fits the sheet again");
}

#[test]
fn a_set_read_without_the_window_is_the_same_set() {
    let dir = scratch("plain");
    let path = copy("pdf/sample-set.pdf", &dir);
    let s = Loaded::read_path(&path, None, &mut |_, _| {}).unwrap();
    assert_eq!(s.sheets.iter().map(|x| x.number.as_str()).collect::<Vec<_>>(), ["M-001", "M-101", "M-601"]);
}
