//! A plan sheet's layers as the classic review screen sorts them: the classes and their counts (a parent with its
//! children's), the reviewer's marks laid over (a mark whose line is not the one it names is skipped), what a click
//! lands on with layers hidden or not, the fingerprint a mark keeps and the box the click outlines. The answers are
//! the classic page's own (tests/fixtures/layer-walk.json: tools/layer-walk.mjs runs layersFor's sorting,
//! #applyLayerMarks, #layerFp, #hitBox and layerdraw.js hitLayers on the classic engine's reading of the made-up sets).
use almosttakeoff_review::layered::{apply_marks, fingerprint, hit_box, hit_layers, layered_page, LayerMark, LayersState};
use almosttakeoff_review::read_file;
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn close(a: f64, b: &Value) -> bool {
    b.as_f64().is_some_and(|b| (a - b).abs() < 1e-6)
}

#[test]
fn a_sheets_layers_marks_and_clicks_are_the_classic_pages() {
    let g: Value = serde_json::from_str(&std::fs::read_to_string(root().join("tests/fixtures/layer-walk.json")).unwrap()).unwrap();
    let (mut clicks, mut tries) = (0, 0);
    for s in g["sets"].as_array().unwrap() {
        let name = s["set"].as_str().unwrap();
        let r = read_file(&root().join(format!("tests/pdf/{name}.pdf"))).unwrap();
        for p in s["pages"].as_array().unwrap() {
            let n = p["n"].as_u64().unwrap() as usize;
            let at = format!("{name} p{n}");
            let ocg: std::collections::HashMap<String, String> = p["ocg"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect();
            let mut ld = layered_page(&r, n, &LayersState::default(), Some(&ocg)).expect("a plan sheet");
            let page = r.page_models.iter().find(|x| x.n == n).unwrap();
            let classes = |ld: &almosttakeoff_review::layered::Layered| ld.classes.iter().map(|c| (c.id.to_string(), c.n as u64)).collect::<Vec<_>>();
            let want = |v: &Value| v.as_array().unwrap().iter().map(|c| (c[0].as_str().unwrap().to_string(), c[1].as_u64().unwrap())).collect::<Vec<_>>();
            assert_eq!(classes(&ld), want(&p["classes"]), "{at}: classes");
            let t = &p["tier"];
            assert_eq!(ld.tier.to_vec(), ["ocg", "engine", "style", "other"].iter().map(|k| t[*k].as_u64().unwrap() as usize).collect::<Vec<_>>(), "{at}: tiers");
            for tr in p["tries"].as_array().unwrap() {
                let marks: Vec<LayerMark> = serde_json::from_value(tr["marks"].clone()).unwrap();
                apply_marks(&mut ld, page, &marks);
                assert_eq!(classes(&ld), want(&tr["classes"]), "{at}: classes with the marks");
                assert_eq!(ld.marked as u64, tr["marked"].as_u64().unwrap());
                let changed = |now: &[u8], read: &[u8]| now.iter().zip(read).enumerate().filter(|(_, (a, b))| a != b).map(|(i, (a, _))| (i as u64, almosttakeoff_layers::LAYERS[*a as usize].0.to_string())).collect::<Vec<_>>();
                let wantc = |v: &Value| v.as_array().unwrap().iter().map(|c| (c[0].as_u64().unwrap(), c[1].as_str().unwrap().to_string())).collect::<Vec<_>>();
                assert_eq!(changed(&ld.paths, &ld.read_paths), wantc(&tr["paths"]), "{at}: the lines marked");
                assert_eq!(changed(&ld.words, &ld.read_words), wantc(&tr["words"]), "{at}: the words marked");
                apply_marks(&mut ld, page, &[]);
                tries += 1;
            }
            let hides: Vec<HashSet<String>> = p["hides"].as_array().unwrap().iter().map(|h| h.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()).collect();
            for c in p["clicks"].as_array().unwrap() {
                let f = |k: &str| c[k].as_f64().unwrap();
                let hit = hit_layers(page, &ld, &hides[c["hide"].as_u64().unwrap() as usize], f("x"), f("y"), f("tol"));
                let got = hit.as_ref().map(|h| (h.kind.to_string(), h.i as u64, h.cls.to_string()));
                let want = c["hit"].as_array().map(|h| (h[0].as_str().unwrap().to_string(), h[1].as_u64().unwrap(), h[2].as_str().unwrap().to_string()));
                assert_eq!(got, want, "{at}: a click {c}");
                if let Some(h) = &hit {
                    assert_eq!(fingerprint(page, &ld.boxes, h.kind, h.i), c["fp"].as_str().unwrap(), "{at}: fingerprint {c}");
                    let b = hit_box(page, &ld.boxes, h);
                    match b {
                        None => assert!(c["box"].is_null()),
                        Some(b) => assert!((0..4).all(|i| close(b[i], &c["box"][i])), "{at}: box {b:?} {c}"),
                    }
                }
                clicks += 1;
            }
        }
    }
    assert!(clicks > 3000 && tries >= 6, "every case tried: {clicks} clicks, {tries} marks");
}

#[test]
fn the_layers_state_is_kept_as_the_classic_keeps_it() {
    let v = serde_json::json!({ "on": 1, "colour": "", "hidden": ["text", 3, "arch"], "marks": { "2": [{ "k": "p", "i": 4, "c": "arch.wall", "was": "other", "fp": "1,2,3,4", "t": "t" }, { "k": "x", "i": 1, "c": "a" }, { "k": "w", "i": -1, "c": "a" }], "p3": [{ "k": "p", "i": 1, "c": "a" }] } });
    let st = LayersState::clean(&v);
    assert!(st.on && !st.colour);
    assert_eq!(st.hidden, vec!["text", "arch"]);
    assert_eq!(st.marks.len(), 1);
    assert_eq!(st.marks_on(2).len(), 1);
    assert_eq!(st.marks_on(2)[0].was.as_deref(), Some("other"));
    let back = LayersState::clean(&st.value());
    assert_eq!(back, st, "read back the same");
    let mut s2 = st.clone();
    s2.set_hidden(Some("tag.room"), true);
    s2.set_hidden(Some("arch.wall"), false);
    assert_eq!(s2.hidden, vec!["text", "tag.room"], "showing a child shows its parent");
    s2.set_hidden(None, false);
    assert!(s2.hidden.is_empty());
}
