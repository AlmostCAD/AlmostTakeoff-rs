//! The open sets as the classic's SETS group has them: Previous Set / Next Set (the arrows after the tabs, Ctrl+PageUp,
//! Ctrl+PageDown) round again at the ends, Close Set (Ctrl+W), a reading stopped (Stop, Esc: the set is not opened),
//! the set's own line above the sheet list; and Help's F1 context: the button under the pointer as its command, else
//! the panel's area, and the commands run lately.

use crate::{copy, drawn, scratch, settle, window_at};
use almosttakeoff_ui::control::handle;
use almosttakeoff_ui::sets_view::set_line;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

#[test]
fn the_sets_keys_step_round_the_tabs_and_close_the_one_shown() {
    let dir = scratch("sets-keys");
    let a = copy("pdf/sample-set.pdf", &dir);
    let b = copy("pdf/arch-rcp.pdf", &dir);
    let mut w = window_at(&a, &dir, false);
    assert!(!w.h.state_mut().step_set(1), "one set: nothing to step to");
    w.h.state_mut().open_path(b);
    settle(&mut w.h);
    assert_eq!(w.h.state().active, Some(1), "the set opened last is shown");
    w.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::PageDown);
    w.h.run_steps(3);
    assert_eq!(w.h.state().active, Some(0), "Ctrl+PageDown: round again to the first");
    w.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::PageUp);
    w.h.run_steps(3);
    assert_eq!(w.h.state().active, Some(1), "Ctrl+PageUp: back to the last");
    w.h.get_by_label("Previous Set").click();
    w.h.run_steps(3);
    assert_eq!(w.h.state().active, Some(0), "the arrow after the tabs");
    // the Ctrl+K rows with their keys
    let cmds = handle(w.h.state_mut(), "commands", &json!({})).unwrap();
    let keys = |id: &str| cmds["commands"].as_array().unwrap().iter().find(|c| c["id"] == id).map(|c| (c["keys"].as_str().unwrap_or("").to_string(), c["enabled"].as_bool().unwrap()));
    assert_eq!(keys("set.prev"), Some(("Ctrl+PageUp".into(), true)));
    assert_eq!(keys("set.next"), Some(("Ctrl+PageDown".into(), true)));
    assert_eq!(keys("set.close"), Some(("Ctrl+W".into(), true)));
    assert_eq!(keys("set.stop"), Some(("Esc".into(), false)), "nothing is being read");
    w.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
    w.h.run_steps(3);
    assert_eq!(w.h.state().docs.len(), 1, "Ctrl+W closed the set shown");
    assert_eq!(w.h.state().docs[0].set.name, "arch-rcp.pdf");
    // the set's own line
    assert!(w.h.query_by_label_contains("arch-rcp · ").is_some(), "the set's line");
    assert_eq!(set_line("Sample Set.pdf", None, 3), "Sample Set · 3 sheets");
    assert_eq!(set_line("Plan.dxf", None, 1), "Plan (DXF) · 1 sheet");
    assert_eq!(set_line("Plan.DWG", Some("libredwg"), 2), "Plan (DWG, converted by LibreDWG) · 2 sheets");
    assert_eq!(set_line("Plan.dwg", Some("oda"), 2), "Plan (DWG, converted by the ODA File Converter) · 2 sheets");
}

#[test]
fn a_reading_stopped_opens_nothing() {
    let dir = scratch("sets-stop");
    let a = copy("pdf/sample-set.pdf", &dir);
    let b = copy("pdf/arch-rcp.pdf", &dir);
    let mut w = window_at(&a, &dir, false);
    // (stopped at once, before a frame takes the reading in: a small set is read in a moment)
    w.h.state_mut().open_path(b);
    assert!(w.h.state().reading().is_some(), "being read");
    let cmds = handle(w.h.state_mut(), "commands", &json!({})).unwrap();
    assert!(cmds["commands"].as_array().unwrap().iter().any(|c| c["id"] == "set.stop" && c["enabled"] == true && c["keys"] == "Esc"), "Stop Reading can run (Esc)");
    handle(w.h.state_mut(), "execute", &json!({ "command": "set.stop" })).unwrap();
    assert!(w.h.state().reading().is_none());
    assert_eq!(w.h.state().note(), Some("Reading arch-rcp.pdf was stopped"));
    for _ in 0..30 {
        w.h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(w.h.state().docs.len(), 1, "the set stopped is not opened");
    // AI control's stop: the program's own
    w.h.state_mut().read_again();
    assert!(handle(w.h.state_mut(), "execute", &json!({ "command": "set.stop" })).is_ok());
    assert_eq!(w.h.state().docs.len(), 1, "a Read Again stopped leaves the set as it was");
    assert!(handle(w.h.state_mut(), "execute", &json!({ "command": "set.stop" })).unwrap_err().contains("No set is being read"));
}

#[test]
fn f1_names_the_button_under_the_pointer_else_the_panels_area() {
    let dir = scratch("sets-f1");
    let a = copy("pdf/sample-set.pdf", &dir);
    let mut w = window_at(&a, &dir, false);
    drawn(&mut w.h);
    // over Next to Check
    let r = w.h.get_by_label("Next to Check").rect();
    w.h.hover_at(r.center());
    w.h.run_steps(2);
    let c = handle(w.h.state_mut(), "help_context", &json!({})).unwrap();
    assert_eq!(c["hover"], json!({ "id": "review.next", "label": "Next to Check" }), "{c}");
    assert_eq!(c["mode"], "set");
    // over the sheet: no button, the panel's area
    let view = w.h.state().doc().unwrap().view_rect().unwrap();
    w.h.hover_at(view.center());
    w.h.run_steps(2);
    let c = handle(w.h.state_mut(), "help_context", &json!({})).unwrap();
    assert!(c["hover"].is_null() && c["area"] == "REVIEW", "{c}");
    // over the sheet list
    let s = w.h.get_by_label("Drawing set").rect();
    w.h.hover_at(s.center());
    w.h.run_steps(2);
    let c = handle(w.h.state_mut(), "help_context", &json!({})).unwrap();
    assert_eq!(c["area"], "READ", "{c}");
    // the commands run lately, newest first
    handle(w.h.state_mut(), "execute", &json!({ "command": "review.next" })).unwrap();
    handle(w.h.state_mut(), "execute", &json!({ "command": "view.fit" })).unwrap();
    let c = handle(w.h.state_mut(), "help_context", &json!({})).unwrap();
    let ids: Vec<&str> = c["recent"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap()).collect();
    assert_eq!(&ids[..2], &["view.fit", "review.next"]);
}
