//! The control channel as the hub drives it (the dispatch both builds answer through, `almosttakeoff_ui::control`):
//! the sample set handed over as bytes with no folder (as on the web), read; a row accepted through the tool's
//! actions (AI control); the CSV exported as bytes; the review taken back as JSON, and handed in again with the set.

use almosttakeoff_review::Status;
use almosttakeoff_ui::control::{from_base64, hand_over, handle};
use almosttakeoff_ui::{install, ControlCall, TakeoffApp};
use egui_kittest::kittest::Queryable as _;
use egui_kittest::Harness;
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

fn b64(b: &[u8]) -> String {
    almosttakeoff_review::snapshot::base64(b)
}

/// The window with no data folder (as on the web), its control channel attached.
fn window() -> (Harness<'static, TakeoffApp>, Sender<ControlCall>) {
    let (calls, inbox) = channel();
    let h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).with_theme(egui::Theme::Light).build_eframe(move |cc| {
        install(&cc.egui_ctx, Arc::new(craft::window::system::NoWindows)).expect("the runtime");
        let mut app = TakeoffApp::new(&cc.egui_ctx, None);
        app.attach_control(inbox);
        app
    });
    (h, calls)
}

/// A call sent as the page sends it, answered within the next frames.
fn ask(h: &mut Harness<'static, TakeoffApp>, calls: &Sender<ControlCall>, method: &str, params: Value) -> Value {
    let (call, answer): (ControlCall, Receiver<Value>) = ControlCall::new(method, params);
    calls.send(call).unwrap();
    for _ in 0..20 {
        h.step();
        if let Ok(a) = answer.try_recv() {
            return a;
        }
    }
    panic!("{method}: no answer");
}

fn result(a: Value) -> Value {
    assert_eq!(a["ok"], json!(true), "{a}");
    a["result"].clone()
}

/// Steps until state shows the set open.
fn opened(h: &mut Harness<'static, TakeoffApp>, calls: &Sender<ControlCall>) -> Value {
    for _ in 0..600 {
        let st = result(ask(h, calls, "state", json!({})));
        if st["reading"].is_null() && st["sets"].as_array().is_some_and(|s| !s.is_empty()) {
            return st;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the set was not read");
}

#[test]
fn the_hub_opens_a_set_from_bytes_accepts_exports_and_keeps_the_review() {
    let bytes = std::fs::read(crate::fixture("pdf/sample-set.pdf")).unwrap();
    let (mut h, calls) = window();
    // the page hands the file's bytes over as they are (an ArrayBuffer): open takes them by number
    let a = result(ask(&mut h, &calls, "open", json!({ "name": "sample-set.pdf", "handed": hand_over(bytes.clone()) })));
    assert_eq!(a["reading"], json!(true));
    let st = opened(&mut h, &calls);
    let set = &st["sets"][0];
    assert_eq!(set["name"], "sample-set.pdf");
    assert_eq!(set["sheets"], 3);
    assert_eq!(set["dirty"], false, "nothing changed yet");
    assert_eq!(st["shown"], set["id"]);
    assert_eq!(st["documents"][0]["doc"], set["id"], "the sets as the hub's other programs list theirs");
    assert_eq!(st["documents"][0]["active"], true);

    // AI control: the rows to check, then an accept of the flagged run (the tool's own actions)
    let check = result(ask(&mut h, &calls, "tool.call", json!({ "name": "to_check", "args": {} })));
    let item = check["to_check"].as_array().and_then(|i| i.first()).cloned().unwrap_or_else(|| panic!("a row to check: {check}"));
    let id = item["id"].as_str().unwrap().to_string();
    let acc = result(ask(&mut h, &calls, "tool.call", json!({ "name": "accept", "args": { "ids": [id], "read": check["read"] } })));
    assert_eq!(acc["accepted"], 1, "{acc}");
    assert_eq!(acc["to_check_left"], 0);
    {
        let d = h.state().doc().unwrap();
        assert_eq!(d.set.status(d.set.row(&id).unwrap()), Status::Accepted, "accepted in the window too");
    }
    let st = result(ask(&mut h, &calls, "state", json!({})));
    assert_eq!(st["sets"][0]["dirty"], true, "the review changed and no folder kept it");
    assert_eq!(st["dirty"], true);
    // a tool action that writes a file is refused: the window gives AI control no folder
    let refused = ask(&mut h, &calls, "tool.call", json!({ "name": "save", "args": {} }));
    assert_eq!(refused["ok"], json!(false), "{refused}");

    // the CSV, as bytes for the hub's Save box
    let csv = result(ask(&mut h, &calls, "export", json!({ "kind": "csv" })));
    assert_eq!(csv["name"], "sample-set takeoff.csv");
    let text = String::from_utf8(from_base64(csv["base64"].as_str().unwrap()).unwrap()).unwrap();
    assert!(text.starts_with('\u{feff}') && text.contains("VAV-1"), "the takeoff list");
    assert_eq!(csv["bytes"].as_u64().unwrap() as usize, text.len());
    let cad = result(ask(&mut h, &calls, "execute", json!({ "command": "export.almostcad", "params": { "sheet": "M-101" } })));
    assert!(cad["name"].as_str().unwrap().ends_with("M-101.takeoff.json"));

    // the review, for the hub to write beside the set
    let saved = result(ask(&mut h, &calls, "save_review", json!({})));
    assert_eq!(saved["file"], "sample-set.pdf.review.json");
    assert_eq!(saved["review"]["items"][&id]["s"], "accepted");
    let st = result(ask(&mut h, &calls, "state", json!({})));
    assert_eq!(st["dirty"], false, "taken by the hub: clean");

    // closed and handed back with its review: the answer is there
    let closed = result(ask(&mut h, &calls, "close", json!({})));
    assert!(closed["closed"].is_string());
    result(ask(&mut h, &calls, "open", json!({ "name": "sample-set.pdf", "base64": b64(&bytes), "review": saved["text"] })));
    opened(&mut h, &calls);
    let d = h.state().doc().unwrap();
    assert_eq!(d.set.status(d.set.row(&id).unwrap()), Status::Accepted, "the kept answer is read back");
}

#[test]
fn the_dispatch_names_its_methods_and_commands() {
    let (mut h, _calls) = window();
    let app = h.state_mut();
    let e = handle(app, "nonsense", &json!({})).unwrap_err();
    assert!(e.contains("save_review") && e.contains("tool.call"), "{e}");
    assert!(handle(app, "export", &json!({ "kind": "csv" })).is_err(), "no set open");
    assert!(handle(app, "open", &json!({ "name": "x.pdf" })).is_err(), "no bytes");
    assert!(handle(app, "open", &json!({ "name": "x.pdf", "handed": 999_999 })).is_err(), "bytes never handed over");
    assert!(handle(app, "open", &json!({ "name": "x.pdf", "base64": "" })).is_err(), "an empty file");
    let cmds = handle(app, "commands", &json!({})).unwrap();
    let ids: Vec<&str> = cmds["commands"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"export.csv") && ids.contains(&"review.undo"));
    assert!(handle(app, "execute", &json!({ "command": "view.home" })).is_ok());
}

#[test]
fn with_no_dialogs_of_its_own_exports_and_open_go_to_the_host() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let bytes = std::fs::read(crate::fixture("pdf/sample-set.pdf")).unwrap();
    let (mut h, calls) = window();
    let saved: Rc<RefCell<Vec<(String, Vec<u8>)>>> = Rc::default();
    let asked = Rc::new(RefCell::new(0));
    {
        let app = h.state_mut();
        let s = saved.clone();
        app.on_export(Box::new(move |name, data| s.borrow_mut().push((name.to_string(), data))));
        let a = asked.clone();
        app.on_open(Box::new(move || *a.borrow_mut() += 1));
        // Open is offered (the host picks the set) and asks the host
        app.open_dialog();
    }
    assert_eq!(*asked.borrow(), 1, "Open asked the host");
    result(ask(&mut h, &calls, "open", json!({ "name": "sample-set.pdf", "handed": hand_over(bytes) })));
    opened(&mut h, &calls);
    let written = h.state_mut().export(almosttakeoff_ui::set::Export::Csv).unwrap();
    assert!(written.is_none(), "nothing written by the window itself");
    let s = saved.borrow();
    assert_eq!(s.len(), 1, "the export went to the host");
    assert_eq!(s[0].0, "sample-set takeoff.csv");
    let text = String::from_utf8(s[0].1.clone()).unwrap();
    assert!(text.starts_with('\u{feff}') && text.contains("VAV-1"), "the takeoff list");
}

/// A one-page set that is a scan: one grey picture, no text a font names (made up here).
fn scan_pdf() -> Vec<u8> {
    let px = vec![200u8; 64 * 64];
    let content = "q 612 0 0 792 0 0 cm /Im1 Do Q";
    let objs: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /XObject << /Im1 5 0 R >> >> >>".to_vec(),
        [format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()).into_bytes()].concat(),
        [b"<< /Type /XObject /Subtype /Image /Width 64 /Height 64 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length 4096 >>\nstream\n".to_vec(), px, b"\nendstream".to_vec()].concat(),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offs = vec![];
    for (i, o) in objs.iter().enumerate() {
        offs.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n", i + 1).into_bytes());
        pdf.extend(o);
        pdf.extend(b"\nendobj\n");
    }
    let xref = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).into_bytes());
    for o in offs {
        pdf.extend(format!("{o:010} 00000 n \n").into_bytes());
    }
    pdf.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).into_bytes());
    pdf
}

#[test]
fn ocr_read_by_the_host_answers_the_pictures_the_reading_asks_for() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let (mut h, calls) = window();
    let asked: Rc<RefCell<Vec<almosttakeoff_pipeline::ocr::OcrAsk>>> = Rc::default();
    {
        let a = asked.clone();
        h.state_mut().on_ocr(Box::new(move |asks| a.borrow_mut().extend(asks)));
    }
    result(ask(&mut h, &calls, "ocr_host", json!({ "reads": true })));
    result(ask(&mut h, &calls, "open", json!({ "name": "made-up scan.pdf", "handed": hand_over(scan_pdf()) })));
    let mut rounds = 0;
    for _ in 0..400 {
        h.step();
        let st = result(ask(&mut h, &calls, "state", json!({})));
        if st["reading"].is_null() {
            break;
        }
        let pending: Vec<_> = asked.borrow_mut().drain(..).collect();
        if !pending.is_empty() {
            rounds += 1;
            assert_eq!(st["reading"]["ocr_waiting"], pending.len(), "state says how many pictures OCR waits for");
            // the host's answers: Tesseract's TSV of each picture (a grey picture holds no words)
            let answers: Vec<Value> = pending.iter().map(|a| {
                assert!(a.psm == "11" || a.psm == "7");
                assert!(a.pic.pgm().starts_with(b"P5"), "a PGM picture");
                json!({ "key": a.key, "tsv": "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n" })
            }).collect();
            let r = result(ask(&mut h, &calls, "ocr_answers", json!({ "answers": answers })));
            assert_eq!(r["waiting"], 0);
        }
    }
    assert!(rounds >= 1, "the reading asked the host for OCR");
    let d = h.state().doc().expect("the set is open");
    assert_eq!(d.set.sheet_note(1), "Scan, read by OCR", "{:?}", d.set.result.flags);
    assert!(d.set.result.flags.iter().any(|f| f.starts_with("OCR read the text of")), "{:?}", d.set.result.flags);
}

#[test]
fn a_host_that_cannot_read_ocr_leaves_the_sheet_saying_why() {
    let (mut h, calls) = window();
    h.state_mut().on_ocr(Box::new(|_| {}));
    result(ask(&mut h, &calls, "ocr_host", json!({ "reads": true })));
    result(ask(&mut h, &calls, "open", json!({ "name": "made-up scan.pdf", "handed": hand_over(scan_pdf()) })));
    for _ in 0..200 {
        h.step();
        let st = result(ask(&mut h, &calls, "state", json!({})));
        if st["reading"].is_null() {
            break;
        }
        if st["reading"]["ocr_waiting"].as_u64().unwrap_or(0) > 0 {
            result(ask(&mut h, &calls, "ocr_answers", json!({ "answers": [], "error": "this copy of AlmostCAD has no Tesseract" })));
        }
    }
    let d = h.state().doc().expect("the set is open");
    assert_eq!(d.set.sheet_note(1), "OCR could not read it");
    assert!(d.set.result.flags.iter().any(|f| f.contains("this copy of AlmostCAD has no Tesseract")), "{:?}", d.set.result.flags);
}

#[test]
fn two_sets_of_one_name_from_two_folders_stay_two_sets_and_the_same_path_replaces() {
    let bytes = std::fs::read(crate::fixture("pdf/sample-set.pdf")).unwrap();
    let (mut h, calls) = window();
    for p in ["/jobs/a/Sample Set.pdf", "/jobs/b/Sample Set.pdf", "/jobs/a/Sample Set.pdf"] {
        result(ask(&mut h, &calls, "open", json!({ "name": "Sample Set.pdf", "path": p, "handed": hand_over(bytes.clone()) })));
        opened(&mut h, &calls);
    }
    let st = result(ask(&mut h, &calls, "state", json!({})));
    let paths: Vec<&str> = st["sets"].as_array().unwrap().iter().map(|s| s["path"].as_str().unwrap()).collect();
    assert_eq!(paths.len(), 2, "two sets of one name, each its own: {paths:?}");
    assert!(paths.contains(&"/jobs/a/Sample Set.pdf") && paths.contains(&"/jobs/b/Sample Set.pdf"));
}

#[test]
fn ui_find_gives_the_buttons_where_they_are_drawn() {
    let bytes = std::fs::read(crate::fixture("pdf/sample-set.pdf")).unwrap();
    let (mut h, calls) = window();
    result(ask(&mut h, &calls, "open", json!({ "name": "sample-set.pdf", "handed": hand_over(bytes) })));
    opened(&mut h, &calls);
    h.run();
    let w = result(ask(&mut h, &calls, "ui.inspect", json!({})));
    let (ww, wh) = (w["window"][0].as_f64().unwrap(), w["window"][1].as_f64().unwrap());
    let csv = result(ask(&mut h, &calls, "ui.find", json!({ "name": "Export CSV" })));
    let r = csv["widgets"][0]["rect"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>()).unwrap_or_default();
    assert!(r.len() == 4 && r[2] > 20.0 && r[3] > 10.0 && r[0] + r[2] <= ww && r[1] + r[3] <= wh, "Export CSV is a button inside the window: {csv} in {w}");
    let check = result(ask(&mut h, &calls, "tool.call", json!({ "name": "to_check", "args": {} })));
    let id = check["to_check"][0]["id"].as_str().unwrap().to_string();
    let acc = result(ask(&mut h, &calls, "ui.find", json!({ "name": "Accept", "row": id })));
    let a = acc["widgets"][0]["rect"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>()).unwrap();
    assert_eq!(acc["widgets"][0]["enabled"], true);
    // a real click there accepts the row, as the person (no AI mark)
    let at = egui::pos2((a[0] + a[2] / 2.0) as f32, (a[1] + a[3] / 2.0) as f32);
    h.event(egui::Event::PointerMoved(at));
    h.step();
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
    // (the row is picked too: its list scrolls to it)
    h.run_steps(8);
    let d = h.state().doc().unwrap();
    assert_eq!(d.set.status(d.set.row(&id).unwrap()), Status::Accepted, "the click accepted it");
    let item = serde_json::to_value(d.set.review()).unwrap()["items"][&id].clone();
    assert!(item["ai"].is_null() && item["by"].is_null(), "the person's answer, not AI's: {item}");
    assert!(result(ask(&mut h, &calls, "ui.find", json!({ "name": "Nonsense" })))["widgets"].as_array().unwrap().is_empty());
}

#[test]
fn almostcam_parts_are_each_sheets_takeoff_with_the_jobs_name_and_the_words_for_nothing() {
    let bytes = std::fs::read(crate::fixture("pdf/sample-set.pdf")).unwrap();
    let (mut h, calls) = window();
    result(ask(&mut h, &calls, "open", json!({ "name": "Sample Set.pdf", "handed": hand_over(bytes) })));
    opened(&mut h, &calls);
    let one = result(ask(&mut h, &calls, "almostcam_parts", json!({ "sheet": "M-101" })));
    assert_eq!(one["all"], false);
    assert_eq!(one["name"], "Sample Set M-101 HVAC - FLOOR PLAN", "the classic page's job name");
    assert_eq!(one["parts"].as_array().unwrap().len(), 1);
    assert!(one["parts"][0]["takeoff"]["runs"].as_array().is_some_and(|r| !r.is_empty()), "the sheet's takeoff as AlmostCAD TAKEOFF opens it");
    let all = result(ask(&mut h, &calls, "almostcam_parts", json!({ "sheet": "all" })));
    assert_eq!(all["all"], true);
    assert_eq!(all["proj"], "Sample Set");
    assert_eq!(all["parts"][0]["prefix"], "M-101", "a job of several sheets names its pieces by their sheet");
    assert!(all["nothing"].as_str().unwrap().starts_with("Nothing to cut"));
    let none = ask(&mut h, &calls, "almostcam_parts", json!({ "sheet": "M-999" }));
    assert_eq!(none["ok"], false, "a sheet with no takeoff is refused in words: {none}");
    let cmds = result(ask(&mut h, &calls, "commands", json!({})));
    let send = cmds["commands"].as_array().unwrap().iter().find(|c| c["id"] == "send.almostcam").cloned().unwrap();
    assert_eq!(send["enabled"], false, "no host to send through: not offered");
}

#[test]
fn a_building_model_opens_in_a_tab_of_its_own_and_its_levels_go_to_the_host() {
    let bytes = std::fs::read(crate::fixture("ifc/made-up-office-01.ifc")).unwrap();
    let gold: Value = serde_json::from_slice(&std::fs::read(crate::fixture("golden/ifc/made-up-office-01.json")).unwrap()).unwrap();
    let (mut h, calls) = window();
    let sent: Arc<std::sync::Mutex<Vec<(String, Vec<(String, String)>)>>> = Default::default();
    let to = sent.clone();
    h.state_mut().on_send(Box::new(move |t, what| to.lock().unwrap().push((t.to_string(), what.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()))));
    let o = result(ask(&mut h, &calls, "open", json!({ "name": "Made-up Office.ifc", "handed": hand_over(bytes), "path": "/jobs/made-up/Made-up Office.ifc" })));
    assert_eq!(o["opened"], true, "{o}");
    let id = o["model"].as_str().unwrap().to_string();
    let st = result(ask(&mut h, &calls, "state", json!({})));
    assert_eq!(st["shown"], json!(id), "the model's tab is shown: {st}");
    assert_eq!(st["models"][0]["from"], "ifc");
    let runs = gold["takeoffs"][0]["takeoff"]["runs"].as_array().unwrap().len();
    assert_eq!(st["models"][0]["levels"][0]["lines"], json!(runs));
    assert!(st["documents"].as_array().unwrap().iter().any(|d| d["doc"] == json!(id) && d["dirty"] == false));
    // the level's takeoff is the reading's (golden-tested against the classic), named after the model and the level
    let t = result(ask(&mut h, &calls, "model_takeoff", json!({ "level": 0 })));
    assert_eq!(t["name"], format!("Made-up Office {}", gold["levels"][0]["name"].as_str().unwrap()));
    assert_eq!(t["takeoff"]["runs"], gold["takeoffs"][0]["takeoff"]["runs"]);
    assert_eq!(t["csv"].as_str().unwrap().trim_start_matches('\u{feff}'), gold["takeoffs"][0]["csv"].as_str().unwrap());
    assert!(handle(h.state_mut(), "model_takeoff", &json!({ "level": "Roof" })).unwrap_err().contains("has no level \"Roof\""));
    // the window's own buttons: To AlmostCAD asks the host to send the level
    h.run();
    let b = result(ask(&mut h, &calls, "ui.find", json!({ "name": "To AlmostCAD" })));
    let r: Vec<f64> = b["widgets"][0]["rect"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap()).collect()).unwrap_or_default();
    assert_eq!(r.len(), 4, "the button is drawn: {b}");
    let at = egui::pos2((r[0] + r[2] / 2.0) as f32, (r[1] + r[3] / 2.0) as f32);
    h.event(egui::Event::PointerMoved(at));
    h.step();
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.run();
    assert_eq!(sent.lock().unwrap().clone(), vec![("almostcad".to_string(), vec![("model".to_string(), id.clone()), ("level".to_string(), "0".to_string())])]);
    let cmds = result(ask(&mut h, &calls, "commands", json!({})));
    let on = |c: &str| cmds["commands"].as_array().unwrap().iter().find(|x| x["id"] == c).map(|x| x["enabled"] == true).unwrap();
    assert!(on("model.almostcam") && on("model.csv") && on("set.close") && !on("export.csv"));
    let csv = result(ask(&mut h, &calls, "execute", json!({ "command": "model.csv", "params": { "level": 0 } })));
    assert!(csv["name"].as_str().unwrap().ends_with(" takeoff.csv") && csv["text"].as_str().unwrap().contains("Duct,"), "{csv}");
    // a Revit file comes as the IFC its reader wrote
    assert!(handle(h.state_mut(), "open", &json!({ "name": "x.rvt", "base64": "AAAA" })).unwrap_err().contains("IFC text"));
    // and the tab closes
    result(ask(&mut h, &calls, "close", json!({ "model": id })));
    let st = result(ask(&mut h, &calls, "state", json!({})));
    assert!(st["models"].as_array().unwrap().is_empty() && st["shown"].is_null(), "{st}");
}

#[test]
fn a_set_handed_over_with_a_pcs_path_shows_its_file_name_on_its_tab() {
    let bytes = std::fs::read(crate::fixture("pdf/sample-set.pdf")).unwrap();
    let (mut h, calls) = window();
    // (the hub hands over the path as the PC writes it: a browser's paths do not split it at a backslash)
    result(ask(&mut h, &calls, "open", json!({ "name": "Sample Set.pdf", "path": "D:\\jobs\\pcq\\Sample Set.pdf", "handed": hand_over(bytes) })));
    let st = opened(&mut h, &calls);
    assert_eq!(st["sets"][0]["name"], "Sample Set.pdf", "{st}");
    assert_eq!(st["sets"][0]["path"], "D:\\jobs\\pcq\\Sample Set.pdf");
    h.run_steps(3);
    assert!(h.query_all_by_label("Sample Set.pdf").next().is_some(), "the tab says the file's name");
    assert!(h.query_all_by_label_contains("D:\\jobs").next().is_none(), "no label on the window writes the path (the tab's tooltip does)");
    let csv = result(ask(&mut h, &calls, "export", json!({ "kind": "csv" })));
    assert!(csv["name"].as_str().unwrap().starts_with("Sample Set"), "an export is named for the file: {}", csv["name"]);
}

#[test]
fn a_dxf_drawings_takeoff_goes_to_almostcad_with_the_pdf_its_sheets_were_plotted_as() {
    let bytes = std::fs::read(crate::fixture("dxf/sample-set.dxf")).unwrap();
    let (mut h, calls) = window();
    result(ask(&mut h, &calls, "open", json!({ "name": "sample-set.dxf", "handed": hand_over(bytes) })));
    opened(&mut h, &calls);
    let cad = result(ask(&mut h, &calls, "export", json!({ "kind": "almostcad", "sheet": "M-101" })));
    let pdf = &cad["sheet_pdf"];
    assert_eq!(pdf["name"], "sample-set (from DXF).pdf", "{cad}");
    let plotted = from_base64(pdf["base64"].as_str().unwrap()).unwrap();
    assert!(plotted.starts_with(b"%PDF-"), "the plotted sheets");
    let json: Value = serde_json::from_slice(&from_base64(cad["base64"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(json["sheet"]["file"], "sample-set (from DXF).pdf", "the takeoff names the sheet it lies on");
    // a PDF set sends no other sheet: its own file is it
    let bytes = std::fs::read(crate::fixture("pdf/sample-set.pdf")).unwrap();
    result(ask(&mut h, &calls, "open", json!({ "name": "sample-set.pdf", "handed": hand_over(bytes) })));
    for _ in 0..600 {
        let st = result(ask(&mut h, &calls, "state", json!({})));
        if st["reading"].is_null() && st["sets"].as_array().is_some_and(|s| s.len() == 2) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let cad = result(ask(&mut h, &calls, "export", json!({ "kind": "almostcad", "sheet": "M-101" })));
    assert!(cad["sheet_pdf"].is_null());
}
