//! Read a Duct Plan and the sheet in layers, driven as a person drives them: a box dragged round a plan the reading
//! did not read, named and scaled, the set read again with it (kept in the review, its box and scale on the sheet, a
//! note on the set), changed and taken away from the sheet's menu; and the Layers list - Show as layers, a click naming
//! the line under it, a layer hidden, a word marked as another layer and kept - with the caption saying what is shown.

use crate::{copy, drawn, scratch, settle, window_at};
use almosttakeoff_ui::TakeoffApp;
use egui_kittest::kittest::Queryable as _;
use egui_kittest::Harness;

/// The point of the sheet shown at sheet point p, on the screen.
fn screen(h: &Harness<'static, TakeoffApp>, p: [f64; 2]) -> egui::Pos2 {
    let d = h.state().doc().unwrap();
    let sheet = d.set.sheets.iter().find(|s| s.n == d.selected).unwrap();
    d.screen_of(sheet.on_page(p)).expect("the sheet drawn")
}

fn drag(h: &mut Harness<'static, TakeoffApp>, a: egui::Pos2, b: egui::Pos2) {
    h.hover_at(a);
    h.run_steps(1);
    h.drag_at(a);
    h.run_steps(1);
    for k in 1..=6 {
        h.hover_at(a + (b - a) * (k as f32 / 6.0));
        h.run_steps(1);
    }
    h.drop_at(b);
    h.run_steps(3);
}

#[test]
fn a_plan_marked_by_hand_is_read_at_the_scale_given_kept_and_taken_away() {
    let dir = scratch("readplan");
    let path = copy("pdf/sample-set-noscale.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    let h = &mut w.h;
    assert_eq!(h.state().doc().unwrap().set.result.plans.len(), 0, "no scale: no plan read");
    // Read a Duct Plan: the plan sheet shown, a box dragged round its drawing
    h.get_by_label("Read a Duct Plan…").click();
    h.run_steps(3);
    drawn(h);
    assert_eq!(h.state().doc().unwrap().selected, 2, "the plan sheet");
    assert!(h.state().doc().unwrap().marking.is_some());
    let (a, b) = (screen(h, [60.0, 60.0]), screen(h, [2200.0, 1500.0]));
    drag(h, a, b);
    let m = h.state().doc().unwrap().marking.clone().expect("the box asked for its name and scale");
    let bx = m.bx.expect("the box dragged");
    assert!((bx[0] - 60.0).abs() < 4.0 && (bx[3] - 1500.0).abs() < 4.0, "the box as dragged: {bx:?}");
    assert!(h.get_all_by_label("Read a Duct Plan").next().is_some(), "the form's title");
    assert_eq!(m.ppf, 9.0, "no scale read in the box: 1/8\" to start");
    // named, and read
    h.state_mut().doc_mut().unwrap().marking.as_mut().unwrap().title = "HVAC PLAN".into();
    h.run_steps(1);
    h.get_by_label("Read It").click();
    h.run_steps(2);
    settle(h);
    let d = h.state().doc().unwrap();
    assert_eq!(d.set.result.plans.len(), 1, "read as marked");
    let p = &d.set.result.plans[0];
    assert!(p.manual && p.view == "HVAC PLAN" && p.scale == "1/8\" = 1'-0\"", "{} {}", p.view, p.scale);
    assert!(d.set.result.flags[0].starts_with("Read as you marked it (Read a Duct Plan): M-101 HVAC PLAN at 1/8\""), "{}", d.set.result.flags[0]);
    assert!(d.set.model.list("runs").is_some_and(|l| !l.rows.is_empty()), "its duct runs listed");
    let kept = std::fs::read_to_string(almosttakeoff_review::review_path(&path)).unwrap();
    assert!(kept.contains("\"sheetPlans\"") && kept.contains("HVAC PLAN"), "kept in the review");
    assert!(!d.set.history.can_undo(), "no step of Undo");
    assert!(h.state().note.as_deref().is_some_and(|n| n.contains("HVAC PLAN on M-101 read as a duct plan at 1/8\"")));
    // opened again: read the same
    drop(w);
    let mut w = window_at(&path, &dir, false);
    let h = &mut w.h;
    h.state_mut().select(2);
    h.run_steps(2);
    drawn(h);
    assert_eq!(h.state().doc().unwrap().set.result.plans.len(), 1, "the next opening reads it the same");
    // the sheet's menu inside the box: Stop Reading
    let at = screen(h, [1000.0, 800.0]);
    h.hover_at(at);
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: true, modifiers: Default::default() });
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: false, modifiers: Default::default() });
    h.run_steps(3);
    assert!(h.get_all_by_label("Change \"HVAC PLAN\"…").next().is_some(), "the menu offers its change");
    h.get_by_label("Stop Reading \"HVAC PLAN\"").click();
    h.run_steps(2);
    settle(h);
    assert_eq!(h.state().doc().unwrap().set.result.plans.len(), 0, "read as the engine reads it again");
    assert!(!std::fs::read_to_string(almosttakeoff_review::review_path(&path)).unwrap().contains("sheetPlans"));
}

#[test]
fn the_sheet_in_layers_names_a_line_hides_a_layer_and_keeps_a_mark() {
    let dir = scratch("layers");
    let path = copy("pdf/sample-set.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    let h = &mut w.h;
    h.state_mut().select(2);
    h.run_steps(2);
    drawn(h);
    h.get_by_label("Show as layers").click();
    h.run_steps(3);
    let d = h.state().doc().unwrap();
    assert!(d.layers_state().on, "kept in the review");
    let ld = d.layers.pages.iter().find(|l| l.n == 2).expect("the sheet sorted into layers").clone();
    assert!(h.get_all_by_label("Ductwork").next().is_some(), "the class tree");
    // a click on a word names it
    let page = d.set.result.page_models.iter().find(|p| p.n == 2).unwrap();
    let wi = page.words.iter().position(|w| w.t == "M-101").or(Some(0)).unwrap();
    let word = page.words[wi].clone();
    let at = screen(h, [word.cx, word.cy]);
    h.hover_at(at);
    h.run_steps(1);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(3);
    let id = h.state().doc().unwrap().layers.ident.clone().expect("the click named what is there");
    assert_eq!((id.hit.kind, id.hit.i), ("word", wi));
    let cap = almosttakeoff_ui::view::caption_of(h.state().doc().unwrap(), h.state().doc().unwrap().set.sheets.iter().find(|s| s.n == 2).unwrap(), true);
    assert!(cap.starts_with("M-101 · ") && cap.contains("(a word; right-click to mark it)"), "{cap}");
    // marked as a room tag: kept, and the count follows
    let rooms_before = ld.classes.iter().find(|c| c.id == "tag.room").map(|c| c.n).unwrap_or(0);
    let said = h.state_mut().doc_mut().unwrap().mark_layer(2, &id.hit, "tag.room");
    assert_eq!(said, "Marked as Room tags");
    let d = h.state().doc().unwrap();
    let after = d.layers.pages.iter().find(|l| l.n == 2).unwrap();
    if id.hit.cls != "tag.room" {
        assert_eq!(after.classes.iter().find(|c| c.id == "tag.room").map(|c| c.n).unwrap_or(0), rooms_before + 1);
    }
    let kept = std::fs::read_to_string(almosttakeoff_review::review_path(&path)).unwrap();
    assert!(kept.contains("\"layers\"") && kept.contains("\"marks\""), "the mark kept in the review");
    // a layer hidden and shown again
    h.state_mut().set_layer_hidden(Some("text"), true);
    h.run_steps(2);
    assert!(h.state().doc().unwrap().layers_state().hidden.contains(&"text".to_string()));
    h.get_by_label("Show All").scroll_to_me();
    h.run_steps(3);
    h.get_by_label("Show All").click();
    h.run_steps(2);
    assert!(h.state().doc().unwrap().layers_state().hidden.is_empty());
    // the schedule shown, outlined: the caption says how to outline a row
    h.state_mut().select(3);
    h.run_steps(2);
    let sched = h.state().doc().unwrap().set.model.lists.iter().find(|l| l.group == "schedules" && l.page == Some(3)).map(|l| l.id.clone()).expect("a schedule on M-601");
    h.state_mut().doc_mut().unwrap().list = Some(sched);
    h.run_steps(2);
    let d = h.state().doc().unwrap();
    let cap = almosttakeoff_ui::view::caption_of(d, d.set.sheets.iter().find(|s| s.n == 3).unwrap(), false);
    assert!(cap.starts_with("M-601 · ") && cap.ends_with(": pick a row to outline it"), "{cap}");
}

#[test]
fn an_earlier_set_compared_lists_its_changes_kept_through_read_again_and_exported() {
    let dir = scratch("compare");
    let path = copy("pdf/sample-set-rev.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    let earlier = std::fs::read(crate::fixture("pdf/sample-set.pdf")).unwrap();
    let said = w.h.state_mut().compare_bytes("sample-set.pdf", &earlier).unwrap();
    assert_eq!(said, "Since sample-set.pdf: 3 new, 1 gone, 1 resized, 2 changed");
    w.h.run_steps(3);
    let d = w.h.state().doc().unwrap();
    assert_eq!(d.list.as_deref(), Some("changes"), "the Changes list shown");
    let list = d.set.model.list("changes").unwrap();
    assert_eq!(list.rows.len(), 7);
    assert!(w.h.get_all_by_label("Changes (7), 7 to check").next().is_some(), "listed with what was found");
    let first = list.rows[0].id.clone();
    w.h.state_mut().accept(&first);
    w.h.run_steps(2);
    // Read Again keeps the compare and the accept
    w.h.state_mut().read_again();
    settle(&mut w.h);
    let d = w.h.state().doc().unwrap();
    assert_eq!(d.set.model.list("changes").map(|l| l.rows.len()), Some(7), "kept through Read Again");
    assert_eq!(d.set.status(d.set.row(&first).unwrap()), almosttakeoff_review::Status::Accepted);
    // Export Changes CSV
    w.h.get_by_label("Export Changes CSV").click();
    w.h.run_steps(2);
    let csv = std::fs::read_to_string(dir.join("sample-set-rev changes.csv")).unwrap();
    assert!(csv.starts_with("\u{feff}Change,What,Sheet,View,Details\r\n"), "{csv}");
    assert!(csv.contains("Resized,Duct line,M-101,"), "{csv}");
}

#[test]
fn a_layout_of_your_own_is_made_kept_and_chosen_for_export_csv() {
    let dir = scratch("layouts");
    let path = copy("pdf/sample-set.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    let h = &mut w.h;
    h.state_mut().layouts.folder = Some(dir.join("Takeoff Exports"));
    h.get_by_label("Export Layouts…").click();
    h.run_steps(3);
    h.get_by_label("New Layout…").click();
    h.run_steps(3);
    assert!(h.get_all_by_label("PREVIEW").next().is_some(), "the editor with its preview");
    {
        let e = h.state_mut().layouts.editing.as_mut().unwrap();
        e.name = "Estimate sheet".into();
        e.lines = "[Job Name] ESTIMATE".into();
        for s in e.layout.sections.iter_mut() {
            s.on = s.key == "runs";
        }
    }
    h.run_steps(2);
    h.get_by_label("Save Layout").click();
    h.run_steps(3);
    assert!(dir.join("Takeoff Exports").join("Estimate sheet.actemplate").exists(), "kept as an export template");
    assert_eq!(h.state().layouts.kept.len(), 1);
    // Export CSV asks which layout, with its fill-ins
    h.state_mut().export_csv();
    h.run_steps(3);
    let c = h.state().layouts.choosing.clone().expect("the layout asked");
    assert_eq!(c.file, "", "Standard first");
    h.state_mut().layouts.choosing = Some(almosttakeoff_ui::layouts_view::Choosing { file: "Estimate sheet.actemplate".into(), values: vec![("Job Name".into(), "Sample Job".into())] });
    h.run_steps(2);
    h.get_by_label("Export").click();
    h.run_steps(3);
    let csv = std::fs::read_to_string(dir.join("Sample Job takeoff.csv")).unwrap();
    assert!(csv.starts_with("\u{feff}Sample Job ESTIMATE\r\n"), "{csv}");
    assert!(csv.contains("DUCT RUNS") && !csv.contains("AIR DEVICES"), "only the runs");
}

#[test]
fn a_list_is_a_table_sorted_by_its_columns_and_what_ai_did_is_shown_alone() {
    let dir = scratch("table");
    let path = copy("pdf/sample-set.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    let h = &mut w.h;
    assert!(h.get_all_by_label("Check").next().is_some(), "the sheet list's count of rows to check");
    h.state_mut().doc_mut().unwrap().list = Some("devices".into());
    h.run_steps(3);
    let (label, key) = {
        let l = h.state().doc().unwrap().set.model.list("devices").unwrap();
        let c = l.columns.iter().find(|c| c.key == "cfm").expect("a CFM column");
        (c.label.clone(), c.key.clone())
    };
    h.get_all_by_label(&label).next().unwrap().click();
    h.run_steps(3);
    assert_eq!(h.state().doc().unwrap().sort, Some(("devices".into(), key.clone(), false)), "sorted by CFM, up");
    h.get_all_by_label(&label).next().unwrap().click();
    h.run_steps(3);
    assert_eq!(h.state().doc().unwrap().sort, Some(("devices".into(), key.clone(), true)), "and down");
    let d = h.state().doc().unwrap();
    let l = d.set.model.list("devices").unwrap();
    let rows = almosttakeoff_ui::view::table_rows(l, d.set.review(), false, d.selected, Some((&key, true)));
    let cfm: Vec<f64> = rows.iter().filter_map(|r| r.cells.get("cfm").and_then(|c| c.parse::<f64>().ok())).collect();
    assert!(cfm.windows(2).all(|p| p[0] >= p[1]), "the most air first: {cfm:?}");
    // a row AI control accepted: Done by AI lists it, and Only what AI did shows it alone
    let id = l.rows[0].id.clone();
    {
        let d = h.state_mut().doc_mut().unwrap();
        let row = d.set.row(&id).unwrap().clone();
        let next = almosttakeoff_review::set_item(d.set.review(), &row, almosttakeoff_review::Patch { s: Some("accepted".into()), by: Some(Some("ai".into())), ..Default::default() }, "t");
        d.set.history.apply(next);
        d.list = None;
    }
    h.run_steps(3);
    h.get_all_by_label("Air devices (1 AI)").next().expect("Done by AI").click();
    h.run_steps(3);
    let d = h.state().doc().unwrap();
    assert!(d.ai_only && d.list.as_deref() == Some("devices"));
    let l = d.set.model.list("devices").unwrap();
    assert_eq!(almosttakeoff_ui::view::table_rows(l, d.set.review(), true, d.selected, None).iter().map(|r| r.id.clone()).collect::<Vec<_>>(), vec![id]);
    assert!(h.get_all_by_label("Only what AI did").next().is_some());
}
