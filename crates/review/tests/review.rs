//! The review on the made-up sample sets: its rows as the JS review screen builds them (tests/fixtures/<set>.review.json,
//! from ui/model.js), and the review's rules - an accept badged AI, an AI's fix kept to check, the person's work never
//! overwritten, each change one undo step, the review kept beside the set, the takeoff as the review leaves it.
use almosttakeoff_review::{build_model, effective, read_file, review_path, reviewed, set_item, History, Patch, Review, Status};
use serde_json::Value;
use std::path::PathBuf;

const SETS: &[&str] = &["sample-set", "sample-set-r90", "sample-set-r270", "sample-set-rev", "sample-set-noscale", "sample-set-tbscale", "arch-rcp", "layered", "rules-ducts", "rules-tags", "rules-sched", "rules-pens"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn close(a: f64, b: &Value) -> bool {
    b.as_f64().is_some_and(|b| (a - b).abs() < 1e-6)
}

#[test]
fn every_row_is_the_js_review_screens() {
    for name in SETS {
        let r = read_file(&root().join(format!("tests/pdf/{name}.pdf"))).unwrap();
        let m = build_model(&r, &format!("{name}.pdf"));
        let g: Value = serde_json::from_str(&std::fs::read_to_string(root().join(format!("tests/fixtures/{name}.review.json"))).unwrap()).unwrap();
        let gs = g["sheets"].as_array().unwrap();
        assert_eq!(m.sheets.len(), gs.len(), "{name}: sheets");
        for (s, j) in m.sheets.iter().zip(gs) {
            assert_eq!((s.n as u64, s.number.as_str(), s.kind_word.as_str(), s.read), (j["n"].as_u64().unwrap(), j["number"].as_str().unwrap(), j["kindWord"].as_str().unwrap(), j["read"].as_bool().unwrap()), "{name}: sheet");
            assert_eq!((s.chars_read as u64, s.chars_total as u64), (j["chars"]["read"].as_u64().unwrap(), j["chars"]["total"].as_u64().unwrap()), "{name} p{}: characters read", s.n);
        }
        let gl = g["lists"].as_array().unwrap();
        assert_eq!(m.lists.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), gl.iter().map(|l| l["id"].as_str().unwrap()).collect::<Vec<_>>(), "{name}: lists");
        for (l, j) in m.lists.iter().zip(gl) {
            let at = format!("{name} {}", l.id);
            assert_eq!((l.group.as_str(), l.kind.as_str(), l.label.as_str(), l.title.as_str(), l.unit.as_str()), (j["group"].as_str().unwrap(), j["kind"].as_str().unwrap(), j["label"].as_str().unwrap(), j["title"].as_str().unwrap(), j["unit"].as_str().unwrap()), "{at}");
            assert_eq!(l.columns.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), j["columns"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>(), "{at}: columns");
            let jr = j["rows"].as_array().unwrap();
            assert_eq!(l.rows.len(), jr.len(), "{at}: rows");
            for (r, k) in l.rows.iter().zip(jr) {
                let at = format!("{at} {}", r.id);
                assert_eq!(r.id, k["id"].as_str().unwrap(), "{at}");
                assert_eq!(r.label, k["label"].as_str().unwrap(), "{at}: label");
                assert_eq!(r.page.map(|p| p as u64), k["page"].as_u64(), "{at}: page");
                assert_eq!(r.sheet, k["sheet"].as_str().unwrap_or(""), "{at}: sheet");
                assert_eq!(r.plan.map(|p| p as u64), k["plan"].as_u64(), "{at}: plan");
                assert_eq!(r.status0.word(), k["status0"].as_str().unwrap(), "{at}: state as read");
                assert_eq!(r.why, k["why"].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_string()).collect::<Vec<_>>(), "{at}: why");
                let jc: std::collections::BTreeMap<String, String> = k["cells"].as_object().unwrap().iter().map(|(a, b)| (a.clone(), b.as_str().map(String::from).unwrap_or_default())).collect();
                assert_eq!(r.cells, jc, "{at}: cells");
                assert_eq!(r.fields.iter().map(|f| (f.key.clone(), f.ty.word().to_string(), f.rule.clone())).collect::<Vec<_>>(), k["fields"].as_array().unwrap().iter().map(|f| (f["key"].as_str().unwrap().to_string(), f["type"].as_str().unwrap().to_string(), f["rule"].as_str().map(String::from))).collect::<Vec<_>>(), "{at}: fields");
                match r.bx {
                    None => assert!(k["box"].is_null(), "{at}: box"),
                    Some(b) => assert!((0..4).all(|i| close(b[i], &k["box"][i])), "{at}: box {b:?} vs {}", k["box"]),
                }
            }
        }
    }
}

fn sample() -> (almosttakeoff_pipeline::SetResult, almosttakeoff_review::Model) {
    let r = read_file(&root().join("tests/pdf/sample-set.pdf")).unwrap();
    let m = build_model(&r, "sample-set.pdf");
    (r, m)
}

#[test]
fn an_accept_counts_as_checked_and_a_fix_stays_to_check_until_the_person_accepts_it() {
    let (_, m) = sample();
    let run = m.row("p0:r:2").unwrap();
    assert_eq!(effective(run, &Review::new("e")).status, Status::Check);
    let mut h = History::new(Review::new("e"));
    h.apply(set_item(&h.review, run, Patch { s: Some("accepted".into()), omit: Some(false), by: Some(Some("ai".into())), ..Default::default() }, "t"));
    assert_eq!(effective(run, &h.review).status, Status::Accepted);
    assert!(h.review.items["p0:r:2"].by_ai(), "badged AI");
    // an AI's values: to check until the person accepts the row; the person's accept takes the AI badge away
    let dev = m.row("p0:t:0").unwrap();
    let cells = [("cfm".to_string(), "321".to_string())].into_iter().collect();
    h.apply(set_item(&h.review, dev, Patch { s: Some("edited".into()), cells: Some(cells), ai: Some(Some(almosttakeoff_review::review::AiMark { model: "AI control".into(), at: "t".into() })), by: Some(Some("ai".into())), ..Default::default() }, "t"));
    let e = effective(dev, &h.review);
    assert_eq!((e.status, e.cells["cfm"].as_str()), (Status::Check, "321"));
    assert_eq!(e.why, vec!["values from the AI: check them, then Accept"]);
    h.apply(set_item(&h.review, dev, Patch { s: Some("accepted".into()), by: Some(None), ..Default::default() }, "t"));
    let e = effective(dev, &h.review);
    assert_eq!(e.status, Status::Accepted, "the person accepted the AI's value");
    assert!(!h.review.items["p0:t:0"].by_ai());
    // each change one undo step, and redo
    assert!(h.undo());
    assert_eq!(effective(dev, &h.review).status, Status::Check);
    assert!(h.undo());
    assert!(h.review.items.get("p0:t:0").is_none());
    assert!(h.redo());
    assert_eq!(effective(dev, &h.review).cells["cfm"], "321");
    assert!(!h.apply(h.review.clone()), "nothing changed: no step");
}

#[test]
fn the_takeoff_and_the_csv_take_the_reviews_values_and_leave_out_what_it_leaves_out() {
    let (r, m) = sample();
    let mut rev = Review::new("e");
    let cells = [("cfm".to_string(), "321".to_string())].into_iter().collect();
    rev = set_item(&rev, m.row("p0:t:0").unwrap(), Patch { s: Some("edited".into()), cells: Some(cells), ..Default::default() }, "t");
    rev = set_item(&rev, m.row("p0:rm:0").unwrap(), Patch { s: Some("edited".into()), omit: Some(true), ..Default::default() }, "t");
    let sizes = [("size".to_string(), "14x10".to_string())].into_iter().collect();
    rev = set_item(&rev, m.row("p0:r:2").unwrap(), Patch { s: Some("edited".into()), cells: Some(sizes), ..Default::default() }, "t");
    let (out, designs) = reviewed(&r, &rev, "sample-set.pdf");
    let d = designs[0].as_ref().unwrap();
    let t = d["terminals"].as_array().unwrap().iter().find(|t| t["src"] == 0).unwrap();
    assert_eq!((t["cfm"].as_f64(), t["confidence"].as_str()), (Some(321.0), Some("confirmed")), "the person's value, checked");
    assert_eq!(d["rooms"].as_array().unwrap().len(), 3, "the room left out");
    let run = d["runs"].as_array().unwrap().iter().find(|x| x["src"] == 2).unwrap();
    assert_eq!(run["sizes"], serde_json::json!([[14, 10]]));
    assert_eq!(run["confidence"], "confirmed");
    assert!(!d["flags"].as_array().unwrap().iter().any(|f| f.as_str().unwrap().contains("needs a look")), "no run left to look at");
    let csv = almosttakeoff_exports::takeoff_csv(&out, "sample-set.pdf", &designs);
    assert!(csv.contains("A-1,A,SA,321,"), "the CSV has the new CFM");
}

#[test]
fn a_review_is_kept_beside_the_set_and_read_back_and_one_of_another_engine_drops_its_runs() {
    assert_eq!(review_path(std::path::Path::new("/jobs/Sample Set.pdf")), PathBuf::from("/jobs/Sample Set.pdf.review.json"));
    let (_, m) = sample();
    let mut rev = Review::new("AlmostTakeoff 1.22");
    rev = set_item(&rev, m.row("s2:VAV-1").unwrap(), Patch { s: Some("accepted".into()), by: Some(Some("ai".into())), ..Default::default() }, "t");
    rev = set_item(&rev, m.row("p0:r:2").unwrap(), Patch { s: Some("accepted".into()), ..Default::default() }, "t");
    let text = serde_json::to_string(&rev).unwrap();
    assert_eq!(Review::clean(&text, "AlmostTakeoff 1.22"), rev);
    let other = Review::clean(&text, "AlmostTakeoff 1.23");
    assert!(other.items.contains_key("s2:VAV-1") && !other.items.contains_key("p0:r:2"));
    assert_eq!(other.stale_runs, Some(1));
    assert_eq!(Review::clean("not json", "e"), Review::new("e"));
}
