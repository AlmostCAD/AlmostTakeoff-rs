//! Ask AI and AI Fill in the window, with the hub's answers made up here (no model runs): the picture of a row cropped
//! where the classic crops it (tests/fixtures/ask-walk.json, on sheets drawn turned too) with its orange outline; the
//! row's Ask AI (its button, and the right click's) asking the host for its models and then the question, the words
//! shown as they come, the answer in the row's thread, Use This Answer putting its values in the row - to check until
//! Accept, listed under Done by AI and Only what AI did -, Stop keeping what came; AI Fill over the sheet's rows to
//! check one picture at a time, stopped part way with Esc; the score on the rows corrected, kept with Keep This Score.

use crate::{copy, drawn, scratch, window_at, Window};
use almosttakeoff_review::Status;
use almosttakeoff_ui::ask_view::{png, rect_px, row_picture};
use almosttakeoff_ui::control::handle;
use almosttakeoff_ui::set::Loaded;
use egui_kittest::kittest::Queryable as _;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

type Posted = Arc<Mutex<Vec<Value>>>;

/// The window on a copy of the sample set, its questions for the AI kept as the host would get them.
fn window(name: &str) -> (Window, Posted) {
    let dir = scratch(name);
    let path = copy("pdf/sample-set.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    let posted: Posted = Arc::default();
    let p = posted.clone();
    w.h.state_mut().on_ai(Box::new(move |v| p.lock().unwrap().push(v)));
    w.h.run_steps(2);
    (w, posted)
}

/// A value of its kind for every field of a row: a type the set's schedule lists, a number, a size, a system.
fn good_values(w: &Window, row: &almosttakeoff_review::Row) -> Value {
    let letter = w.h.state().doc().unwrap().set.result.air_types.iter().map(|(k, _)| k.clone()).next().unwrap_or_else(|| "A".into());
    let values: serde_json::Map<String, Value> = row.fields.iter().map(|f| {
        use almosttakeoff_review::FieldType::*;
        let v = match f.ty {
            Num => "250".to_string(),
            Sys => "supply".into(),
            Letter => letter.clone(),
            Size | Sizes => "12x10".into(),
            Char => "Q".into(),
            Text => "MADE UP".into(),
        };
        (f.key.clone(), json!(v))
    }).collect();
    Value::Object(values)
}

fn last(posted: &Posted, op: &str) -> Option<Value> {
    posted.lock().unwrap().iter().rev().find(|v| v["op"] == op).cloned()
}

/// Steps the window until `done` (at most a few seconds of frames).
fn until(w: &mut Window, done: impl Fn(&Window) -> bool) {
    for _ in 0..200 {
        if done(w) {
            return;
        }
        w.h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn answer(w: &mut Window, params: Value) -> Value {
    let r = handle(w.h.state_mut(), "ai_answer", &params).expect("ai_answer taken");
    w.h.run_steps(3);
    r
}

/// The host's models: an embedding model (left out) and a picture reader.
fn models(w: &mut Window) {
    answer(w, json!({ "op": "models", "models": ["text-embedding-made-up", "qwen3-vl-8b-made-up"], "host": "127.0.0.1", "port": 1234, "model": "" }));
}

/// A row to check with a place on its sheet, looked at.
fn row_to_check(w: &mut Window) -> String {
    let id = {
        let d = w.h.state().doc().unwrap();
        d.set.flagged().into_iter().find(|r| r.bx.is_some() && r.page.is_some() && almosttakeoff_review::effective(r, d.set.review()).status == Status::Check).expect("a row to check on a sheet").id.clone()
    };
    w.h.state_mut().pick_row(&id, true);
    w.h.run_steps(3);
    drawn(&mut w.h);
    id
}

#[test]
fn the_picture_is_cropped_where_the_classic_crops_it_and_outlined_in_orange() {
    let g: Value = serde_json::from_str(&std::fs::read_to_string(crate::fixture("fixtures/ask-walk.json")).unwrap()).unwrap();
    let mut n = 0;
    for name in ["sample-set", "sample-set-r90", "sample-set-r270", "rules-tags", "rules-ducts"] {
        let s = g["sets"].as_array().unwrap().iter().find(|s| s["set"] == name).unwrap();
        let set = Loaded::read_path(&crate::fixture(&format!("pdf/{name}.pdf")), None, &mut |_, _| {}).unwrap();
        for c in s["cases"].as_array().unwrap() {
            let Some(cr) = c["crop"].as_object() else { continue };
            let row = set.row(c["row"].as_str().unwrap()).unwrap();
            let sheet = set.sheets.iter().find(|x| Some(x.n) == row.page).unwrap();
            let b = row.bx.unwrap();
            let r = rect_px(sheet, sheet.box_on_page([b[0], b[1], b[2], b[3]]));
            let want: Vec<f64> = cr["rect"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            assert!(r.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-6), "{name} {}: the row's place on the page {r:?} {want:?}", row.id);
            assert!((sheet.width() - cr["W"].as_f64().unwrap()).abs() < 1e-6 && (sheet.height() - cr["H"].as_f64().unwrap()).abs() < 1e-6, "{name}: the page as shown");
            if n % 7 == 0 {
                // the picture itself: the size the classic draws, white paper, the orange outline on it, a PNG
                let p = row_picture(&set, row).unwrap();
                assert_eq!((p.size[0] as u64, p.size[1] as u64), (cr["width"].as_u64().unwrap(), cr["height"].as_u64().unwrap()), "{name} {}: the picture's size", row.id);
                let px = |i: usize| &p.rgba[i * 4..i * 4 + 4];
                let orange = (0..p.size[0] * p.size[1]).filter(|&i| px(i) == [0xf0, 0x8a, 0x24, 255]).count();
                let o = p.crop.outline;
                assert!(orange as f64 > (o[2] + o[3]) * p.crop.line_width * 0.4, "{name} {}: the outline is drawn ({orange} orange pixels)", row.id);
                assert!(p.data_url.starts_with("data:image/png;base64,iVBORw0KGgo"), "a PNG");
            }
            n += 1;
        }
    }
    assert!(n > 60, "{n} rows");
    // a PNG as a reader takes it: the signature, the head, the end
    let f = png(&[255, 0, 0, 255, 0, 0, 255, 255], [2, 1]);
    assert_eq!(&f[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    assert_eq!(&f[12..16], b"IHDR");
    assert_eq!(&f[f.len() - 8..f.len() - 4], b"IEND");
}

#[test]
fn ask_ai_asks_the_host_and_its_answer_waits_for_accept() {
    let (mut w, posted) = window("ask-ai");
    let id = row_to_check(&mut w);
    // (the toolbar's: the row's card has one too)
    w.h.get_all_by_label("Ask AI…").next().unwrap().click();
    w.h.run_steps(3);
    assert!(last(&posted, "models").is_some(), "the host is asked for its models first");
    models(&mut w);
    assert!(w.h.query_by_label_contains("LM Studio on this PC, port 1234: 1 model (1 text embedding model left out: it cannot read a picture)").is_some(), "the server in words");
    let asked = posted.lock().unwrap().iter().filter(|v| v["op"] == "ask").count();
    w.h.get_by_label("Ask").click();
    until(&mut w, |_| posted.lock().unwrap().iter().filter(|v| v["op"] == "ask").count() > asked);
    let q = last(&posted, "ask").expect("the question goes to the host");
    assert_eq!(q["model"], "qwen3-vl-8b-made-up", "the model that reads pictures");
    assert_eq!(q["messages"][0]["role"], "system");
    let user = &q["messages"][1]["content"];
    assert!(user[1]["image_url"]["url"].as_str().unwrap().starts_with("data:image/png;base64,"), "the picture goes with it");
    assert!(user[0]["text"].as_str().unwrap().contains("What the takeoff program read (may be wrong)"));
    assert_eq!(q["schema"]["required"], json!(["values", "sure", "note"]));
    assert_eq!(last(&posted, "remember").unwrap()["model"], "qwen3-vl-8b-made-up", "the model asked is kept for next time");
    let qid = q["id"].as_str().unwrap().to_string();
    let row = w.h.state().doc().unwrap().set.row(&id).unwrap().clone();
    let key = row.fields[0].key.clone();
    // the words as they come
    handle(w.h.state_mut(), "ai_chunk", &json!({ "id": qid, "text": format!("{{\"values\":{{\"{key}\":\"12x1"), "thinking": false })).unwrap();
    w.h.run_steps(3);
    assert!(w.h.query_by_label_contains(&format!("{}: 12x1", row.fields[0].label)).is_some(), "the answer shown as it is written");
    // the answer
    let values = good_values(&w, &row);
    answer(&mut w, json!({ "op": "ask", "id": qid, "answer": { "values": values, "sure": true, "note": "read off the tag" }, "raw": "", "model": "qwen3-vl-8b-made-up", "ended": "done" }));
    let d = w.h.state().doc().unwrap();
    let thread = almosttakeoff_review::ask::thread_of(d.set.review(), &id);
    assert_eq!(thread.len(), 1, "the question and answer kept with the row");
    assert!(thread[0]["a"].as_str().unwrap().contains("Note: read off the tag\nSure: yes"));
    assert_eq!(almosttakeoff_review::effective(&row, d.set.review()).status, Status::Check, "an answer alone changes nothing");
    w.h.get_by_label("Use This Answer").click();
    until(&mut w, |w| w.h.state().ai.ask.is_none());
    let d = w.h.state().doc().unwrap();
    let e = almosttakeoff_review::effective(&row, d.set.review());
    assert_eq!(e.status, Status::Check, "values from the AI stay to check");
    assert_eq!(e.why, vec!["values from the AI: check them, then Accept".to_string()]);
    assert_eq!(e.item.unwrap().ai.as_ref().unwrap().model, "qwen3-vl-8b-made-up");
    assert!(w.h.state().note().unwrap_or("").starts_with("The AI's answer is in the row"), "{:?}", w.h.state().note());
    assert!(w.h.state().ai.ask.is_none(), "the window closed");
    // Done by AI lists it, Only what AI did shows it
    // (the count Done by AI shows for the list, and the rows Only what AI did leaves; the list's line itself may be
    // scrolled out of the left panel)
    let l = d.set.model.list(&row.list).unwrap();
    assert_eq!(l.rows.iter().filter(|r| d.set.review().item(&r.id).is_some_and(|it| it.from_ai())).count(), 1, "Done by AI counts it");
    assert_eq!(almosttakeoff_ui::view::table_rows(l, d.set.review(), true, d.selected, None).iter().map(|r| r.id.clone()).collect::<Vec<_>>(), vec![id.clone()]);
    // the person's Accept: no longer AI's
    w.h.state_mut().accept(&id);
    w.h.run_steps(2);
    let d = w.h.state().doc().unwrap();
    assert!(!d.set.review().item(&id).unwrap().from_ai());
    // the answers are kept beside the set with the thread
    let kept = std::fs::read_to_string(almosttakeoff_review::review_path(&d.set.path)).unwrap();
    assert!(kept.contains("\"threads\""), "the thread is kept with the review");
}

#[test]
fn ask_ai_from_the_right_click_stopped_keeps_what_came_and_a_server_off_the_network_is_refused() {
    let (mut w, posted) = window("ask-ai-stop");
    let id = row_to_check(&mut w);
    // the right click on the row's card
    let label = {
        let d = w.h.state().doc().unwrap();
        let r = d.set.row(&id).unwrap();
        format!("{} {}", almosttakeoff_ui::view::list_word(&r.list), r.label)
    };
    let before: Vec<egui::Rect> = w.h.get_all_by_label("Ask AI…").map(|n| n.rect()).collect();
    w.h.get_by_label(&label).click_secondary();
    w.h.run_steps(3);
    // (the menu's: the one that was not there before the right click)
    w.h.get_all_by_label("Ask AI…").find(|n| !before.contains(&n.rect())).expect("the right click's Ask AI…").click();
    w.h.run_steps(3);
    assert!(w.h.state().ai.ask.as_ref().is_some_and(|a| a.row == id), "the right click's Ask AI");
    models(&mut w);
    // Server…: an address out on the internet is refused; one on the shop's network goes to the host
    w.h.get_by_label("Server…").click();
    w.h.run_steps(3);
    w.h.state_mut().ai.ask.as_mut().unwrap().server_text = Some("8.8.8.8:1234".into());
    w.h.run_steps(2);
    w.h.get_by_label("OK").click();
    w.h.run_steps(3);
    assert!(w.h.state().ai.ask.as_ref().unwrap().server_error.as_deref().unwrap_or("").contains("nothing out on the internet"));
    assert!(last(&posted, "server").is_none(), "nothing sent");
    w.h.state_mut().ai.ask.as_mut().unwrap().server_text = Some("SHOP-PC:1235".into());
    w.h.run_steps(2);
    w.h.get_by_label("OK").click();
    w.h.run_steps(3);
    assert_eq!(last(&posted, "server").unwrap(), json!({ "op": "server", "host": "SHOP-PC", "port": 1235 }));
    answer(&mut w, json!({ "op": "server" }));
    assert_eq!(posted.lock().unwrap().iter().filter(|v| v["op"] == "models").count(), 2, "the models asked again from the new server");
    models(&mut w);
    // a question stopped part way: what came is kept, marked stopped
    let asked = posted.lock().unwrap().iter().filter(|v| v["op"] == "ask").count();
    w.h.get_by_label("Ask").click();
    until(&mut w, |_| posted.lock().unwrap().iter().filter(|v| v["op"] == "ask").count() > asked);
    let qid = last(&posted, "ask").unwrap()["id"].as_str().unwrap().to_string();
    handle(w.h.state_mut(), "ai_chunk", &json!({ "id": qid, "text": "The tag says", "thinking": false })).unwrap();
    w.h.run_steps(2);
    w.h.key_press(egui::Key::Escape);
    until(&mut w, |w| w.h.state().ai.ask.as_ref().is_some_and(|a| a.asking.is_none()));
    let ops: Vec<String> = posted.lock().unwrap().iter().map(|v| format!("{} {}", v["op"], v["id"])).collect();
    let asking = w.h.state().ai.ask.as_ref().map(|a| a.asking.as_ref().map(|q| q.id.clone()));
    assert_eq!(last(&posted, "cancel").unwrap_or_else(|| panic!("Esc cancels the question at the host: the host saw {ops:?}; asking now {asking:?}; note {:?}", w.h.state().note()))["id"], json!(qid));
    let t = almosttakeoff_review::ask::thread_of(w.h.state().doc().unwrap().set.review(), &id);
    assert_eq!((t[0]["a"].as_str(), t[0]["end"].as_str()), (Some("The tag says"), Some("stopped")));
    assert_eq!(w.h.state().note(), Some("Ask AI stopped"));
    // the answer arriving after the stop is dropped
    let r = answer(&mut w, json!({ "op": "ask", "id": qid, "answer": { "values": {}, "sure": false, "note": "" }, "ended": "done" }));
    assert!(r["taken"].is_null());
    // a model that went quiet: said under Model
    let asked = posted.lock().unwrap().iter().filter(|v| v["op"] == "ask").count();
    w.h.get_by_label("Ask").click();
    until(&mut w, |_| posted.lock().unwrap().iter().filter(|v| v["op"] == "ask").count() > asked);
    let qid = last(&posted, "ask").unwrap()["id"].as_str().unwrap().to_string();
    answer(&mut w, json!({ "op": "ask", "id": qid, "answer": null, "raw": "", "ended": "idle", "idleSec": 2 }));
    assert!(w.h.query_by_label_contains("went quiet: nothing came from it for 2 seconds. It may still be loading in LM Studio").is_some());
    // Start Over forgets the thread, once asked
    w.h.get_by_label("Start Over").click();
    w.h.run_steps(3);
    // (the question's own Start Over, drawn above the buttons)
    w.h.get_all_by_label("Start Over").next().unwrap().click();
    w.h.run_steps(3);
    assert!(almosttakeoff_review::ask::thread_of(w.h.state().doc().unwrap().set.review(), &id).is_empty());
}

#[test]
fn ai_fill_fills_the_sheets_rows_to_check_and_esc_stops_it_part_way() {
    let (mut w, posted) = window("ai-fill");
    // (a sheet with rows to check that have a place on it, shown)
    let n = {
        let d = w.h.state().doc().unwrap();
        d.set.sheets.iter().map(|s| s.n).find(|n| !almosttakeoff_review::ask::fill_rows(&d.set.model, d.set.review(), *n).is_empty()).expect("a sheet with rows to check")
    };
    w.h.state_mut().select(n);
    w.h.run_steps(3);
    let rows: Vec<String> = {
        let d = w.h.state().doc().unwrap();
        almosttakeoff_review::ask::fill_rows(&d.set.model, d.set.review(), n).iter().map(|r| r.id.clone()).collect()
    };
    assert!(!rows.is_empty(), "the sheet shown has rows to check");
    w.h.get_by_label("AI Fill…").click();
    w.h.run_steps(3);
    models(&mut w);
    assert!(w.h.query_by_label_contains(&format!("Fill the {} still to check on this sheet", almosttakeoff_review::ask::count_words(rows.len(), "row"))).is_some());
    let asked = posted.lock().unwrap().iter().filter(|v| v["op"] == "ask").count();
    w.h.get_by_label("Start").click();
    until(&mut w, |_| posted.lock().unwrap().iter().filter(|v| v["op"] == "ask").count() > asked);
    for (i, id) in rows.iter().enumerate() {
        let q = last(&posted, "ask").unwrap();
        let row = w.h.state().doc().unwrap().set.row(id).unwrap().clone();
        assert!(q["messages"][1]["content"][0]["text"].as_str().unwrap().starts_with(&almosttakeoff_review::ask::default_question(&row)), "row {i} asked with its own question");
        // (the first left blank when there are more, the rest a value that reads)
        let v = if i == 0 && rows.len() > 1 { json!({}) } else { good_values(&w, &row) };
        answer(&mut w, json!({ "op": "ask", "id": q["id"], "answer": { "values": v, "sure": true, "note": "" }, "model": "qwen3-vl-8b-made-up", "ended": "done" }));
    }
    let d = w.h.state().doc().unwrap();
    let filled = rows.iter().filter(|id| d.set.review().item(id).is_some_and(|it| it.ai.is_some())).count();
    let states: Vec<String> = rows.iter().map(|id| format!("{id} {:?}", d.set.review().item(id))).collect();
    let ops: Vec<String> = posted.lock().unwrap().iter().map(|v| format!("{} {}", v["op"], v["id"])).collect();
    assert!(filled >= 1, "rows filled: {states:?}; the host saw {ops:?}; note {:?}", w.h.state().note());
    assert!(w.h.state().note().unwrap_or("").starts_with("Filled "), "{:?}", w.h.state().note());
    assert_eq!(w.h.state().note().unwrap_or("").contains("1 left blank"), rows.len() > 1, "{:?}", w.h.state().note());
    assert!(w.h.state().ai.fill.is_none(), "done");
    // again: every row still to check, stopped with Esc while a row is asked (after the first when there are more)
    w.h.get_by_label("AI Fill…").click();
    w.h.run_steps(3);
    models(&mut w);
    let asked = posted.lock().unwrap().iter().filter(|v| v["op"] == "ask").count();
    w.h.get_by_label("Start").click();
    until(&mut w, |_| posted.lock().unwrap().iter().filter(|v| v["op"] == "ask").count() > asked);
    if rows.len() > 1 {
        let q = last(&posted, "ask").unwrap();
        answer(&mut w, json!({ "op": "ask", "id": q["id"], "answer": null, "raw": "words", "ended": "done" }));
    }
    assert!(w.h.state().ai.fill.as_ref().is_some_and(|f| f.run.is_some()), "a row is being asked");
    w.h.key_press(egui::Key::Escape);
    until(&mut w, |w| w.h.state().ai.fill.is_none());
    assert_eq!(w.h.state().note(), Some("AI Fill stopped: the rows done so far are kept"));
    assert_eq!(last(&posted, "cancel").unwrap()["id"], last(&posted, "ask").unwrap()["id"]);
}

#[test]
fn the_score_asks_the_rows_corrected_with_the_engines_reading_and_is_kept() {
    let (mut w, posted) = window("ai-score");
    let id = row_to_check(&mut w);
    let row = w.h.state().doc().unwrap().set.row(&id).unwrap().clone();
    let f = row.fields.iter().find(|f| f.ty == almosttakeoff_review::FieldType::Sizes || f.ty == almosttakeoff_review::FieldType::Num || f.ty == almosttakeoff_review::FieldType::Text).expect("a field to correct").clone();
    let fixed = if f.ty == almosttakeoff_review::FieldType::Num { "315" } else { "14x10" };
    let values: Vec<(String, String, String)> = row.fields.iter().map(|x| (x.key.clone(), if x.key == f.key { fixed.to_string() } else { row.cells.get(&x.key).cloned().unwrap_or_default() }, row.cells.get(&x.key).cloned().unwrap_or_default())).collect();
    w.h.state_mut().fix_row(&id, &values, false).unwrap();
    w.h.run_steps(2);
    w.h.get_by_label("AI Fill…").click();
    w.h.run_steps(3);
    models(&mut w);
    w.h.state_mut().ai.fill.as_mut().unwrap().mode = almosttakeoff_ui::ask_view::Mode::Score;
    w.h.run_steps(2);
    let asked = posted.lock().unwrap().iter().filter(|v| v["op"] == "ask").count();
    w.h.get_by_label("Start").click();
    until(&mut w, |_| posted.lock().unwrap().iter().filter(|v| v["op"] == "ask").count() > asked);
    let q = last(&posted, "ask").unwrap();
    let text = q["messages"][1]["content"][0]["text"].as_str().unwrap();
    assert!(!text.contains(&format!("\"{}\":\"{fixed}\"", f.key)), "the person's answer never goes to the AI: {text}");
    answer(&mut w, json!({ "op": "ask", "id": q["id"], "answer": { "values": { f.key.clone(): format!(" {} ", fixed.to_uppercase()) }, "sure": true, "note": "" }, "model": "qwen3-vl-8b-made-up", "ended": "done" }));
    let s = w.h.state().ai.score.as_ref().expect("the AI Score window");
    assert_eq!((s.totals.right, s.totals.all()), (1, 1));
    assert!(w.h.query_by_label_contains("qwen3-vl-8b-made-up read 1 of 1 corrected value right").is_some());
    w.h.get_by_label("Keep This Score").click();
    w.h.run_steps(3);
    let ev = last(&posted, "eval").unwrap();
    assert_eq!((ev["eval"]["right"].as_u64(), ev["eval"]["total"].as_u64(), ev["eval"]["model"].as_str()), (Some(1), Some(1), Some("qwen3-vl-8b-made-up")));
    answer(&mut w, json!({ "op": "eval" }));
    assert_eq!(w.h.state().note(), Some("The score is kept with the Local AI settings (Preferences > Local AI)"));
}

#[test]
fn without_a_host_there_is_no_ask_ai() {
    let dir = scratch("ask-none");
    let path = copy("pdf/sample-set.pdf", &dir);
    let mut w = window_at(&path, &dir, false);
    assert!(w.h.query_by_label("Ask AI…").is_none() && w.h.query_by_label("AI Fill…").is_none(), "no buttons");
    assert_eq!(w.h.state_mut().ai_fill().unwrap_err(), "AI Fill needs the AlmostCAD desktop app (LM Studio on this PC)");
}
