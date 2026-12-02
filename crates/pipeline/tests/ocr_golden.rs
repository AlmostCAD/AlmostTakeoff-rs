//! The OCR helpers against what the JavaScript engine answers for the same made-up inputs (tests/fixtures/ocr.golden.json,
//! written by tools/dump-ocr-golden.mjs): which way up a reading reads (pickTurn, turnsToRead, turnWords), the title
//! block's box and whether its reading says the sheet is one the takeoff never reads (headBox, headSkips), and the keys
//! readings are kept under (ocrKey).
use almosttakeoff_model::Pg;
use almosttakeoff_pipeline::ocr::{head_box, head_skips, ocr_key, pick_turn, turn_words, turns_to_read, KeyOf, OcrWord};
use serde_json::Value;

fn golden() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/ocr.golden.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn words(v: &Value) -> Vec<OcrWord> {
    serde_json::from_value(v.clone()).unwrap()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[test]
fn which_way_up_a_reading_reads_as_the_js_engine_says() {
    let g = golden();
    let d: Vec<f64> = g["d90"].as_array().unwrap().iter().map(f).collect();
    let d: [f64; 6] = d.try_into().unwrap();
    for (name, r) in g["readings"].as_object().unwrap() {
        let ws = words(&r["words"]);
        let t = pick_turn(&ws);
        assert_eq!(t as u64, r["pickTurn"].as_u64().unwrap(), "{name}: pickTurn");
        let more: Vec<u64> = turns_to_read(&ws).into_iter().map(|q| q as u64).collect();
        let want: Vec<u64> = r["turnsToRead"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        assert_eq!(more, want, "{name}: turnsToRead");
        let got = turn_words(ws, t, (t > 0).then_some(d));
        let want = words(&r["turnWords"]);
        assert_eq!(got.len(), want.len(), "{name}: turnWords");
        for (a, b) in got.iter().zip(&want) {
            assert_eq!((a.t.as_str(), a.dx, a.dy), (b.t.as_str(), b.dx, b.dy), "{name}");
            for (x, y) in [(a.x0, b.x0), (a.y0, b.y0), (a.x1, b.x1), (a.y1, b.y1)] {
                assert!((x - y).abs() < 1e-9, "{name}: {a:?} {b:?}");
            }
        }
    }
}

#[test]
fn the_title_block_read_first_as_the_js_engine_reads_it() {
    let g = golden();
    let view: Vec<f64> = g["view"].as_array().unwrap().iter().map(f).collect();
    let pg = Pg { n: 1, view: view.clone().try_into().unwrap(), ..Default::default() };
    let hb: Vec<f64> = g["headBox"].as_array().unwrap().iter().map(f).collect();
    let mine = head_box(&pg);
    for (a, b) in mine.iter().zip(&hb) {
        assert!((a - b).abs() < 1e-9, "{mine:?} {hb:?}");
    }
    for (name, h) in g["heads"].as_object().unwrap() {
        assert_eq!(head_skips(&pg, &words(&h["words"])), h["skips"].as_bool().unwrap(), "{name}");
    }
}

#[test]
fn readings_are_kept_under_the_js_engines_keys() {
    let g = golden();
    for k in g["keys"].as_array().unwrap() {
        let n = k["n"].as_u64().unwrap() as usize;
        let regions: Option<Vec<Vec<f64>>> = k.get("regions").map(|r| r.as_array().unwrap().iter().map(|q| q.as_array().unwrap().iter().map(f).collect()).collect());
        let head: Option<[f64; 4]> = k.get("head").map(|b| b.as_array().unwrap().iter().map(f).collect::<Vec<_>>().try_into().unwrap());
        let what = match (&regions, head) {
            (Some(r), _) => KeyOf::Regions(r),
            (None, Some(b)) => KeyOf::Head(b),
            _ => KeyOf::Page,
        };
        assert_eq!(ocr_key(k["format"].as_str().unwrap(), k["setHash"].as_str().unwrap(), n, &what), k["key"].as_str().unwrap(), "{k}");
    }
}
