//! Read a Duct Plan: plans the reviewer marked on a set's sheets (a box and its scale, kept in the review's
//! `sheetPlans`) read as the classic engine reads them - the sheets' views (the marked box put among them, the engine's
//! views inside it giving way), the plan views read (each marked one read at the scale given, its box kept), the
//! set's note saying so, and every row the review screen lists from that reading. The answers are the classic's own
//! (tests/fixtures/marked-plans.json: tools/marked-plans.mjs runs the classic readSet with sheetPlans and buildModel
//! on the made-up sets).
use almosttakeoff_review::{build_model, read_file_plans, remap_plan_items, Review};
use serde_json::Value;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn close(a: f64, b: &Value) -> bool {
    b.as_f64().is_some_and(|b| (a - b).abs() < 1e-6)
}

#[test]
fn plans_marked_by_hand_read_as_the_classic_reads_them() {
    let g: Value = serde_json::from_str(&std::fs::read_to_string(root().join("tests/fixtures/marked-plans.json")).unwrap()).unwrap();
    let mut rows_seen = 0;
    for c in g["cases"].as_array().unwrap() {
        let name = c["set"].as_str().unwrap();
        let plans = almosttakeoff_model::clean_sheet_plans(&c["sheetPlans"]).unwrap();
        let r = read_file_plans(&root().join(format!("tests/pdf/{name}.pdf")), None, plans.clone()).unwrap();
        let at = format!("{name} {}", c["sheetPlans"]);
        // the sheets and their views
        let gs = c["sheets"].as_array().unwrap();
        assert_eq!(r.sheets.len(), gs.len(), "{at}: sheets");
        for (s, j) in r.sheets.iter().zip(gs) {
            assert_eq!((s.sheet.number.as_str(), s.sheet.kind.as_str(), s.plan_why.as_str()), (j["number"].as_str().unwrap(), j["kind"].as_str().unwrap(), j["planWhy"].as_str().unwrap()), "{at} p{}", s.n);
            let jv = j["views"].as_array().unwrap();
            assert_eq!(s.sheet.views.len(), jv.len(), "{at} p{}: views", s.n);
            for (v, k) in s.sheet.views.iter().zip(jv) {
                assert_eq!((v.title.as_str(), v.scale.as_str(), v.pt_per_ft, v.manual), (k["title"].as_str().unwrap_or(""), k["scale"].as_str().unwrap_or(""), k["ptPerFt"].as_f64(), k["manual"].as_bool().unwrap()), "{at} p{}: view", s.n);
                if v.manual {
                    assert!([v.x0, v.y0, v.x1, v.y1].iter().enumerate().all(|(i, x)| close(*x, &k["box"][i])), "{at} p{}: the marked box", s.n);
                }
            }
        }
        // the plan views read
        let gp = c["plans"].as_array().unwrap();
        assert_eq!(r.plans.len(), gp.len(), "{at}: plans");
        for (p, j) in r.plans.iter().zip(gp) {
            assert_eq!((p.page as u64, p.view.as_str(), p.scale.as_str(), p.manual), (j["page"].as_u64().unwrap(), j["view"]["title"].as_str().unwrap(), j["view"]["scale"].as_str().unwrap(), j["view"]["manual"].as_bool().unwrap()), "{at}: plan");
            match p.bx {
                None => assert!(j["view"]["box"].is_null(), "{at}: no box"),
                Some(b) => assert!((0..4).all(|i| close(b[i], &j["view"]["box"][i])), "{at}: box"),
            }
            assert!((0..4).all(|i| close(p.region[i], &j["region"][i])), "{at}: region {:?} vs {}", p.region, j["region"]);
            assert_eq!((p.runs.len(), p.devices.len(), p.rooms.len(), p.vavs.len()), (j["runs"].as_u64().unwrap() as usize, j["devices"].as_u64().unwrap() as usize, j["rooms"].as_u64().unwrap() as usize, j["vavs"].as_u64().unwrap() as usize), "{at}: what the plan read");
        }
        let flags: Vec<&str> = c["flags"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
        assert_eq!(r.flags, flags, "{at}: the set's notes");
        // the rows the review screen lists
        let m = build_model(&r, &format!("{name}.pdf"));
        let gl = c["model"]["lists"].as_array().unwrap();
        assert_eq!(m.lists.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), gl.iter().map(|l| l["id"].as_str().unwrap()).collect::<Vec<_>>(), "{at}: lists");
        for (l, j) in m.lists.iter().zip(gl) {
            let jr = j["rows"].as_array().unwrap();
            assert_eq!(l.rows.len(), jr.len(), "{at} {}: rows", l.id);
            for (row, k) in l.rows.iter().zip(jr) {
                let at = format!("{at} {}", row.id);
                assert_eq!(row.id, k["id"].as_str().unwrap(), "{at}");
                assert_eq!(row.label, k["label"].as_str().unwrap(), "{at}: label");
                assert_eq!(row.status0.word(), k["status0"].as_str().unwrap(), "{at}: state");
                assert_eq!(row.why, k["why"].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_string()).collect::<Vec<_>>(), "{at}: why");
                let jc: std::collections::BTreeMap<String, String> = k["cells"].as_object().unwrap().iter().map(|(a, b)| (a.clone(), b.as_str().map(String::from).unwrap_or_default())).collect();
                assert_eq!(row.cells, jc, "{at}: cells");
                match row.bx {
                    None => assert!(k["box"].is_null(), "{at}: box"),
                    Some(b) => assert!((0..4).all(|i| close(b[i], &k["box"][i])), "{at}: box"),
                }
                rows_seen += 1;
            }
        }
    }
    assert!(rows_seen > 100, "every case read ({rows_seen} rows)");
}

#[test]
fn the_review_keeps_the_plans_marked_and_its_checks_follow_their_views() {
    let r0 = almosttakeoff_review::read_file(&root().join("tests/pdf/rules-ducts.pdf")).unwrap();
    let mut rev = Review::new("e");
    rev.items.insert("p0:r:1".into(), almosttakeoff_review::Item { s: "accepted".into(), ..Default::default() });
    rev.items.insert("s1:VAV-1".into(), almosttakeoff_review::Item { s: "accepted".into(), ..Default::default() });
    let plan = almosttakeoff_model::SheetPlan { bx: [1300.0, 0.0, 2600.0, 1600.0], pt_per_ft: 18.0, scale: "1/4\" = 1'-0\"".into(), title: "RIGHT".into(), t: "t".into() };
    let marked = rev.with_plans_on(3, vec![plan.clone()]);
    // kept as the classic keeps it, read back the same, and taken away again
    let text = serde_json::to_string(&marked).unwrap();
    assert!(text.contains("\"sheetPlans\":{\"3\":[{\"box\":[1300.0,0.0,2600.0,1600.0],\"ptPerFt\":18.0"), "{text}");
    assert_eq!(Review::clean(&text, "e").plans_on(3), vec![plan]);
    assert_eq!(almosttakeoff_review::plans_in(&text).len(), 1);
    assert!(marked.with_plans_on(3, vec![]).extra.get("sheetPlans").is_none());
    // a plan marked before the one read moves its number: the check of its runs follows it, the schedule's stays
    let r1 = read_file_plans(&root().join("tests/pdf/rules-ducts.pdf"), None, almosttakeoff_model::clean_sheet_plans(&serde_json::json!({ "1": [{ "box": [100, 100, 900, 700], "ptPerFt": 9 }] })).unwrap()).unwrap();
    assert_eq!(r1.plans.len(), r0.plans.len() + 1);
    let moved = remap_plan_items(&rev, &r0.plans, &r1.plans);
    assert!(moved.items.contains_key("p1:r:1") && !moved.items.contains_key("p0:r:1"), "{:?}", moved.items.keys());
    assert!(moved.items.contains_key("s1:VAV-1"));
    // and back: the marked plan's view gone, its checks with it
    let back = remap_plan_items(&moved, &r1.plans, &r0.plans);
    assert_eq!(back.items.keys().collect::<Vec<_>>(), rev.items.keys().collect::<Vec<_>>());
    assert_eq!(remap_plan_items(&rev, &r0.plans, &r0.plans), rev, "nothing moved: the review as it was");
}
