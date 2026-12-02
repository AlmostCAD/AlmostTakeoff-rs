//! Ask AI and AI Fill held to the classic page's own code (tests/fixtures/ask-walk.json: tools/ask-walk.mjs runs
//! askstream.js and what it cuts out of dialogs.js, app.js and sheetview.js on the classic engine's reading of the
//! made-up sets, with made-up answers): for the first rows of every list, the question, the answer's schema, the
//! messages sent (a follow-up's earlier questions too), the words shown while the answer is written, the values an AI
//! may put in the row, the answer made into the thread's words and the row's values, the score against a person's
//! corrections and the picture's crop with its outline; on every sheet with rows to check, AI Fill from nothing
//! reviewed and from earlier AI answers (the review it leaves and what it says) and the score over the rows corrected.
use almosttakeoff_review::ask::*;
use almosttakeoff_review::{build_model, read_file, Review};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn map(v: &Value) -> BTreeMap<String, String> {
    v.as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), x.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn ask_ai_and_ai_fill_do_what_the_classic_page_does() {
    let g: Value = serde_json::from_str(&std::fs::read_to_string(root().join("tests/fixtures/ask-walk.json")).unwrap()).unwrap();
    for h in g["history"].as_array().unwrap() {
        let t = h["thread"].as_array().unwrap();
        assert_eq!(Value::from(history_messages(t, 6)), h["keep6"], "history {t:?}");
        assert_eq!(Value::from(history_messages(t, 2)), h["keep2"], "history (two kept) {t:?}");
    }
    for e in g["ends"].as_array().unwrap() {
        assert_eq!(end_words(e["end"].as_str().unwrap()), e["words"].as_str().unwrap());
    }
    for p in g["partial"].as_array().unwrap() {
        assert_eq!(partial_string(p["json"].as_str().unwrap(), p["key"].as_str().unwrap()).map(Value::from).unwrap_or(Value::Null), p["got"], "partial {p}");
    }
    let (mut rows, mut lives, mut gates, mut crops, mut fills, mut scored) = (0, 0, 0, 0, 0, 0);
    for s in g["sets"].as_array().unwrap() {
        let name = s["set"].as_str().unwrap();
        let r = read_file(&root().join(format!("tests/pdf/{name}.pdf"))).unwrap();
        let m = build_model(&r, &format!("{name}.pdf"));
        let letters: Vec<String> = r.air_types.iter().map(|(k, _)| k.clone()).collect();
        for c in s["cases"].as_array().unwrap() {
            let id = c["row"].as_str().unwrap();
            let row = m.row(id).unwrap_or_else(|| panic!("{name}: no row {id}"));
            assert_eq!(default_question(row), c["question"].as_str().unwrap(), "{name} {id}: the question");
            assert_eq!(answer_schema(row), c["schema"], "{name} {id}: the schema");
            let cells = map(&c["cells"]);
            let msgs = ask_messages(row, &cells, c["question"].as_str().unwrap(), "data:image/png;base64,QUJD", c["thread"].as_array().unwrap());
            assert_eq!(Value::from(msgs), c["messages"], "{name} {id}: the messages");
            for l in c["live"].as_array().unwrap() {
                assert_eq!(live_answer(row, l["text"].as_str().unwrap(), l["thinking"].as_bool().unwrap()), l["got"].as_str().unwrap(), "{name} {id}: while written {l}");
                lives += 1;
            }
            for x in c["gate"].as_array().unwrap() {
                let (cells, left) = almosttakeoff_review::ai_cells(row, &map(&x["values"]), &letters);
                assert_eq!((json!(cells), json!(left)), (x["got"]["cells"].clone(), x["got"]["left"].clone()), "{name} {id}: the gate {x}");
                gates += 1;
            }
            for t in c["told"].as_array().unwrap() {
                let (values, text) = answer_text(row, &t["r"]);
                assert_eq!(text, t["got"]["text"].as_str().unwrap(), "{name} {id}: the thread's words {t}");
                // (with no answer the classic still makes every value '': nothing to use)
                let blank: BTreeMap<String, String> = row.fields.iter().map(|f| (f.key.clone(), String::new())).collect();
                assert_eq!(json!(values.unwrap_or(blank)), json!(map(&t["got"]["values"])), "{name} {id}: the values {t}");
                let a = answer_of(row, &t["r"], t["model"].as_str().unwrap());
                match (&a, t["row"].is_null()) {
                    (None, true) => {}
                    (Some(a), false) => {
                        assert_eq!(json!(a.values), t["row"]["values"], "{name} {id}: #askRow's values");
                        assert_eq!((a.sure, a.note.as_str(), a.model.as_str()), (t["row"]["sure"].as_bool().unwrap(), t["row"]["note"].as_str().unwrap(), t["row"]["model"].as_str().unwrap()), "{name} {id}: #askRow");
                    }
                    _ => panic!("{name} {id}: #askRow's answer {t} -> {a:?}"),
                }
            }
            let corrected = map(&c["corrected"]);
            for x in c["scored"].as_array().unwrap() {
                let sc = score_answer(row, &corrected, &map(&x["values"]));
                assert_eq!(serde_json::to_value(&sc).unwrap(), x["got"], "{name} {id}: the score {x}");
            }
            if let Some(cr) = c["crop"].as_object() {
                let f = |v: &Value| v.as_f64().unwrap();
                let rect: Vec<f64> = cr["rect"].as_array().unwrap().iter().map(f).collect();
                let (w, h) = (f(&cr["W"]), f(&cr["H"]));
                for (got, want) in [(crop_for([rect[0], rect[1], rect[2], rect[3]], w, h), &cr["drawn"]), (crop([rect[0], rect[1], rect[2], rect[3]], w, h, 0.5, 300.0, 200.0), &cr["small"]["drawn"])] {
                    let (tw, th, tr) = if std::ptr::eq(want, &cr["drawn"]) { (&cr["width"], &cr["height"], &cr["transform"]) } else { (&cr["small"]["width"], &cr["small"]["height"], &cr["small"]["transform"]) };
                    assert_eq!((got.width as u64, got.height as u64), (tw.as_u64().unwrap(), th.as_u64().unwrap()), "{name} {id}: the picture's size");
                    let t = tr.as_array().unwrap();
                    assert!(close(-got.x0 * got.scale, f(&t[4])) && close(-got.y0 * got.scale, f(&t[5])), "{name} {id}: the crop {got:?} {tr}");
                    let d = &want[0];
                    let o: Vec<f64> = d["rect"].as_array().unwrap().iter().map(f).collect();
                    assert!(got.outline.iter().zip(&o).all(|(a, b)| close(*a, *b)), "{name} {id}: the outline {got:?} {d}");
                    assert!(close(got.line_width, f(&d["lineWidth"])) && close(got.dash[0], f(&d["dash"][0])) && close(got.dash[1], f(&d["dash"][1])), "{name} {id}: the outline's pen {d}");
                    assert_eq!(d["color"], "#f08a24");
                }
                crops += 1;
            }
            rows += 1;
        }
        for fl in s["fills"].as_array().unwrap() {
            let n = fl["sheet"].as_u64().unwrap() as usize;
            let mut review = Review::clean(&fl["from"].to_string(), "test");
            let got: Vec<&str> = fill_rows(&m, &review, n).iter().map(|r| r.id.as_str()).collect();
            let want: Vec<&str> = fl["rows"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            assert_eq!(got, want, "{name} sheet {n}: AI Fill's rows");
            let mut done = Filled::default();
            for (i, id) in want.iter().enumerate() {
                let row = m.row(id).unwrap();
                let a = &fl["answers"][i];
                let ans = (!a.is_null()).then(|| answer_of(row, &json!({ "answer": a, "model": a["model"] }), "fill-model").unwrap());
                let (next, what) = fill_one(&review, row, ans.as_ref(), &letters, "");
                review = next;
                match what {
                    None => done.skipped += 1,
                    Some(false) => done.blank += 1,
                    Some(true) => done.filled += 1,
                }
            }
            let items: Value = serde_json::to_value(&review.items).unwrap();
            let mut items = items.as_object().unwrap().clone();
            for it in items.values_mut() {
                it.as_object_mut().unwrap().remove("t");
            }
            assert_eq!(Value::Object(items), fl["items"], "{name} sheet {n}: the review AI Fill leaves");
            let (words, error) = done.words();
            assert_eq!((words.as_str(), error), (fl["toasts"][0]["text"].as_str().unwrap(), fl["toasts"][0]["kind"] == "error"), "{name} sheet {n}: what AI Fill says");
            // the score: the rows corrected, asked with the engine's reading
            let sc = &fl["score"];
            let corr = Review::clean(&sc["review"].to_string(), "test");
            let pairs = corrected_rows(&m, &corr);
            assert_eq!(json!(pairs.iter().map(|(r, c)| json!([r.id, c])).collect::<Vec<_>>()), sc["pairs"], "{name} sheet {n}: the rows corrected");
            let mut total = Totals::default();
            for (k, (row, cells)) in pairs.iter().enumerate() {
                let values = map(&sc["rows"][k]["values"]);
                let s1 = score_answer(row, cells, &values);
                assert_eq!(serde_json::to_value(&s1).unwrap(), sc["rows"][k]["s"], "{name} sheet {n}: the score of {}", row.id);
                total.add(&s1);
                scored += 1;
            }
            assert_eq!(json!({ "right": total.right, "wrong": total.wrong, "blank": total.blank }), sc["total"], "{name} sheet {n}: the score's totals");
            fills += 1;
        }
        let th = &s["thread"];
        let id = th["row"].as_str().unwrap();
        let mut review = Review::new("test");
        for i in 0..14 {
            let t = add_thread(&review, id, thread_entry(&format!("q{i}"), &format!("a{i}"), "m", &format!("t{i}"), None));
            review.extra.insert("threads".into(), t);
        }
        let kept: Vec<Value> = thread_of(&review, id).iter().map(|t| t["q"].clone()).collect();
        assert_eq!(Value::from(kept), th["kept"], "{name}: the last twelve questions kept");
        assert_eq!(clear_thread(&review, id), th["cleared"], "{name}: Start Over");
    }
    assert!(rows > 100 && lives > 2000 && gates > 400 && crops > 100 && fills > 15 && scored > 20, "every case tried: {rows} rows, {lives} words while written, {gates} gates, {crops} crops, {fills} fills, {scored} scores");
}

