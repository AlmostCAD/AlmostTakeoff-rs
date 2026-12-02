//! The review screen as a person goes through it (the classic's lists, Next to Check, the keys, a click on the sheet,
//! the glyph library taught and forgotten, Read Again), and the row commands the hub's Show me and palette reach.

use crate::{copy, scratch, window_at};
use almosttakeoff_review::{review::count_of, Status};
use almosttakeoff_ui::control::handle;
use egui::Key;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

#[test]
fn the_found_lists_show_every_row_and_a_row_picked_goes_to_its_sheet() {
    let dir = scratch("found");
    let path = copy("pdf/sample-set.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    let (devices, check) = {
        let s = &w.h.state().doc().unwrap().set;
        let l = s.model.list("devices").expect("air devices read on the plan");
        (count_of(&l.rows, s.review()), s.to_check())
    };
    assert!(w.h.get_all_by_label(&format!("To check ({check})")).next().is_some(), "To check heads the lists");
    assert!(w.h.query_by_label("Found on the schedules").is_some() && w.h.query_by_label("Found on the plans").is_some());
    let label = if devices.1 > 0 { format!("Air devices ({}), {} to check", devices.0, devices.1) } else { format!("Air devices ({})", devices.0) };
    w.h.get_all_by_label(&label).next().unwrap().click();
    w.h.run_steps(3);
    assert_eq!(w.h.state().doc().unwrap().list.as_deref(), Some("devices"));
    assert!(w.h.query_all_by_label(&format!("Air devices ({})", devices.0)).count() >= 2, "the list's heading beside its name in the lists");
    // every row of the list in its table (a column each, sortable); the first one picked goes to its sheet, its card
    // (its values and buttons) under the table
    let (id, label, tag) = {
        let r = &w.h.state().doc().unwrap().set.model.list("devices").unwrap().rows[0];
        (r.id.clone(), format!("Air device {}", r.label), r.cells.get("tag").cloned().unwrap_or_else(|| r.label.clone()))
    };
    assert!(w.h.query_by_label(&label).is_none(), "no card before a row is picked");
    w.h.get_all_by_label(&tag).next().unwrap_or_else(|| panic!("{tag} in the table")).click();
    w.h.run_steps(3);
    assert!(w.h.query_by_label(&label).is_some(), "the row's card under the table");
    let d = w.h.state().doc().unwrap();
    assert_eq!(d.picked.as_deref(), Some(id.as_str()));
    assert_eq!(d.selected, 2, "its sheet shown");
    assert_eq!(d.ringing(), Some(id.as_str()));
    // back to To check: the device (read right) is no longer picked
    w.h.get_all_by_label(&format!("To check ({check})")).next().unwrap().click();
    w.h.run_steps(3);
    let d = w.h.state().doc().unwrap();
    assert_eq!((d.list.as_deref(), d.picked.as_deref()), (None, None));
}

#[test]
fn next_to_check_goes_to_the_row_the_keys_accept_it_and_use_the_reading_takes_it_back() {
    let dir = scratch("next");
    let path = copy("pdf/sample-set.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    let flagged = w.h.state().doc().unwrap().set.flagged()[0].id.clone();
    w.h.key_press(Key::N);
    w.h.run_steps(3);
    let d = w.h.state().doc().unwrap();
    assert_eq!(d.picked.as_deref(), Some(flagged.as_str()), "N goes to the row to check");
    assert_eq!(d.ringing(), Some(flagged.as_str()), "and shows it on its sheet");
    w.h.key_press(Key::A);
    w.h.run_steps(3);
    let set = &w.h.state().doc().unwrap().set;
    assert_eq!(set.status(set.row(&flagged).unwrap()), Status::Accepted, "A accepts the row looked at");
    assert_eq!(w.h.state().note(), Some("That was the last one to check"));
    w.h.get_by_label("Use the Reading").click();
    w.h.run_steps(3);
    let set = &w.h.state().doc().unwrap().set;
    assert_eq!(set.status(set.row(&flagged).unwrap()), Status::Check, "Use the Reading: as the reading gave it");
    // F2 opens its value to type
    w.h.key_press(Key::F2);
    w.h.run_steps(3);
    assert!(w.h.query_by_label("Save").is_some(), "Fix opened on the row looked at");
}

#[test]
fn a_click_on_the_sheet_picks_the_row_it_lands_on() {
    let dir = scratch("click");
    let path = copy("pdf/sample-set.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    let flagged = w.h.state().doc().unwrap().set.flagged()[0].id.clone();
    w.h.state_mut().row_command("show", Some(&flagged)).unwrap();
    w.h.run_steps(4);
    // the run's middle on the screen (the first piece of its line), nothing picked
    let screen = {
        let d = w.h.state().doc().unwrap();
        let sheet = d.set.sheets.iter().find(|s| s.n == d.selected).unwrap();
        let line = d.set.row(&flagged).unwrap().line.clone().unwrap();
        d.screen_of(sheet.on_page([(line[0][0] + line[1][0]) / 2.0, (line[0][1] + line[1][1]) / 2.0])).expect("the sheet drawn")
    };
    w.h.state_mut().docs[0].picked = None;
    w.h.run_steps(2);
    w.h.hover_at(screen);
    w.h.run_steps(1);
    w.h.drag_at(screen);
    w.h.run_steps(1);
    w.h.drop_at(screen);
    w.h.run_steps(3);
    assert_eq!(w.h.state().doc().unwrap().picked.as_deref(), Some(flagged.as_str()), "the click on the run picks it");
}

#[test]
fn the_row_commands_act_on_the_row_looked_at_and_name_it_for_show_me() {
    let dir = scratch("rowcmds");
    let path = copy("pdf/sample-set.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    let app = w.h.state_mut();
    let cmds = handle(app, "commands", &json!({})).unwrap();
    let accept = cmds["commands"].as_array().unwrap().iter().find(|c| c["id"] == "review.accept").unwrap().clone();
    assert_eq!((accept["enabled"].as_bool(), accept["keys"].as_str(), accept.get("row")), (Some(false), Some("A"), None), "nothing picked yet");
    assert!(handle(app, "execute", &json!({ "command": "review.accept" })).unwrap_err().contains("No row is picked"));
    let ran = handle(app, "execute", &json!({ "command": "review.next" })).unwrap();
    let id = ran["row"].as_str().unwrap().to_string();
    let cmds = handle(app, "commands", &json!({})).unwrap();
    let by = |k: &str| cmds["commands"].as_array().unwrap().iter().find(|c| c["id"] == k).unwrap().clone();
    assert_eq!(by("review.accept")["row"], json!(id), "the row it acts on, for Show me");
    assert_eq!(by("review.accept")["enabled"], json!(true));
    assert_eq!(by("review.edit")["label"], json!("Fix…"));
    w.h.run_steps(3);
    // Show me: that row's own Accept, where it is drawn
    let found = handle(w.h.state_mut(), "ui.find", &json!({ "name": "Accept", "row": id })).unwrap();
    let rect = found["widgets"][0]["rect"].clone();
    assert!(rect.is_array(), "the row's Accept found: {found}");
    let fix = handle(w.h.state_mut(), "ui.find", &json!({ "name": "Fix…", "row": id })).unwrap();
    assert_eq!(fix["widgets"].as_array().map(Vec::len), Some(1), "Fix… finds the row's Fix: {fix}");
    let app = w.h.state_mut();
    handle(app, "execute", &json!({ "command": "review.leave_out" })).unwrap();
    assert_eq!(app.doc().unwrap().set.status(app.doc().unwrap().set.row(&id).unwrap()), Status::Omitted);
    handle(app, "execute", &json!({ "command": "review.accept", "params": { "row": id } })).unwrap();
    assert_eq!(app.doc().unwrap().set.status(app.doc().unwrap().set.row(&id).unwrap()), Status::Accepted, "Accept puts a row left out back");
    assert!(handle(app, "execute", &json!({ "command": "review.next" })).unwrap_err().contains("Nothing left to check"));
    // ui.reveal picks a row and scrolls its list to it
    let dev = app.doc().unwrap().set.model.list("devices").unwrap().rows.last().unwrap().id.clone();
    handle(app, "ui.reveal", &json!({ "row": dev })).unwrap();
    assert_eq!(app.doc().unwrap().list.as_deref(), Some("devices"), "its own list shown");
    w.h.run_steps(4);
    let show = handle(w.h.state_mut(), "ui.find", &json!({ "name": "Show", "row": dev })).unwrap();
    assert_eq!(show["widgets"].as_array().map(Vec::len), Some(1), "scrolled to: {show}");
}

#[test]
fn a_character_taught_is_read_again_through_the_library_and_forgotten_is_not() {
    let dir = scratch("glyphs");
    let path = copy("pdf/glyph-set.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    let id = {
        let s = &w.h.state().doc().unwrap().set;
        assert!(s.model.list("library").is_none());
        s.model.list("glyphs").expect("a character no font names").rows[0].id.clone()
    };
    assert!(w.h.query_by_label("Characters").is_some());
    assert!(w.h.query_by_label("Not read (1), 1 to check").is_some(), "listed under Characters");
    // Accept alone teaches nothing: a character is typed first
    w.h.state_mut().row_command("accept", Some(&id)).unwrap();
    assert_eq!(w.h.state().note(), Some("A character is learned, not accepted: type the character it is (Fix)"));
    w.h.state_mut().fix(&id, "char", "Σ").unwrap();
    let key = id.strip_prefix("g:").unwrap().to_string();
    let lib = dir.join("jdtakeoff").join("glyphs.json");
    let file: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&lib).expect("the library written")).unwrap();
    assert_eq!(file, json!({ key.clone(): "Σ" }));
    w.h.get_by_label("Read Again").click();
    crate::settle(&mut w.h);
    let (lid, words) = {
        let s = &w.h.state().doc().unwrap().set;
        assert!(s.model.list("glyphs").is_none(), "nothing left to teach");
        let l = s.model.list("library").expect("read from the library");
        (l.rows[0].id.clone(), s.result.page_models.iter().any(|p| p.words.iter().any(|w| w.t.contains('Σ'))))
    };
    assert!(words, "the set reads it");
    assert_eq!(lid, format!("gl:{key}"));
    w.h.state_mut().pick_row(&lid, false);
    w.h.run_steps(2);
    w.h.get_by_label("Forget").click();
    w.h.run_steps(2);
    crate::settle(&mut w.h);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&lib).unwrap()).unwrap(), json!({}));
    let s = &w.h.state().doc().unwrap().set;
    assert!(s.model.list("glyphs").is_some() && s.model.list("library").is_none(), "to teach again");
}

#[test]
fn a_plan_sheet_with_no_runs_says_why_in_full_inside_the_sheets_view() {
    let dir = scratch("nowhy");
    let path = copy("pdf/sample-set-noscale.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    // a narrow window: the sentence is longer than the sheet's view is wide
    w.h.set_size(egui::vec2(1040.0, 760.0));
    crate::pick_sheet(&mut w.h, "M-101");
    w.h.run_steps(3);
    let said = "No duct runs on this sheet: no drawing title was found on it, and no scale in its title block";
    let node = w.h.get_by_label(said);
    let r = node.rect();
    let view = w.h.state().doc().unwrap().view_rect().expect("the sheet drawn");
    assert!(r.width() > 40.0 && r.min.x >= view.min.x && r.max.x <= view.max.x + 0.5 && r.max.y <= view.max.y, "the whole sentence inside the sheet's view: {r:?} in {view:?}");
    assert!(r.height() > 22.0, "wrapped onto more than one line in a narrow view: {r:?}");
}
