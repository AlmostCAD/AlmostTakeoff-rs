//! The export rules on made-up runs and devices in feet (the JS engine's jdtakeoff-square, -round10, -round11 and
//! -sheet tests in Rust): turns squared up, a runout's flex, diffusers joined to their ducts, a branch into an elbow
//! made a tee, a sheet's views put together.
use almosttakeoff_exports::{connect_terminals, flex_back, for_almostcad, sheet_design, sheet_groups, square_turns, tees_at_elbows, RUNOUT_FLEX_FT};
use almosttakeoff_model::{AirType, Size, Wd};
use almosttakeoff_planread::{Frame, PlanView};
use serde_json::{json, Value};

fn deg(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees()
}
fn turn(p: &[[f64; 2]]) -> f64 {
    let mut t = deg(p[1], p[2]) - deg(p[0], p[1]);
    while t > 180.0 {
        t -= 360.0;
    }
    while t <= -180.0 {
        t += 360.0;
    }
    t
}
fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn a_hair_off_square_is_laid_on_the_plans_square_with_the_elbow_exactly_90() {
    let p = [[0.0, 0.0], [100.0, 0.3], [100.5, 100.0]];
    let out = square_turns(&p, 1.5, f64::INFINITY);
    assert_eq!(out.len(), 3);
    assert!(near(turn(&out), 90.0, 1e-6), "turn {}", turn(&out));
    assert!(near(deg(out[0], out[1]), 0.0, 1e-6) && near(deg(out[1], out[2]), 90.0, 1e-6));
    for (a, b) in out.iter().zip(&p) {
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 0.5, "nothing moved more than the hair it was off");
    }
}

#[test]
fn a_wing_at_30_degrees_turns_90_and_an_angled_offset_is_kept() {
    let (a, b) = ([0.0, 0.0], [86.6, 50.0]);
    let t = (30.0f64 + 89.5).to_radians();
    let c = [b[0] + 60.0 * t.cos(), b[1] + 60.0 * t.sin()];
    let out = square_turns(&[a, b, c], 1.5, f64::INFINITY);
    assert!(near(turn(&out), 90.0, 1e-6), "turn {}", turn(&out));
    assert!(near(deg(out[0], out[1]), 30.0, 0.01), "the first piece keeps its way");
    let off = [[0.0, 0.0], [100.0, 0.0], [200.0, 26.8]];
    assert!(near(turn(&square_turns(&off, 1.5, f64::INFINITY)), turn(&off), 1e-9), "an angled offset is no near-standard turn");
}

#[test]
fn a_kink_is_made_straight_and_a_run_that_would_move_too_far_or_doubles_a_point_is_left() {
    let k = square_turns(&[[0.0, 0.0], [50.0, 0.0], [100.0, 0.4]], 1.5, f64::INFINITY);
    assert!(near(turn(&k), 0.0, 1e-6));
    assert_eq!(k.len(), 3, "the point is kept (the sizes go piece by piece)");
    let long = [[0.0, 0.0], [1000.0, 24.0], [1000.0, 600.0]];
    assert_eq!(square_turns(&long, 1.5, 3.0), long.to_vec());
    let dup = [[0.0, 0.0], [0.0, 0.0], [100.0, 1.0]];
    assert_eq!(square_turns(&dup, 1.5, f64::INFINITY), dup.to_vec());
}

#[test]
fn a_runouts_hard_pipe_stops_2_ft_short_of_its_diffuser_keeping_a_stick_past_the_mains_wall() {
    assert_eq!(RUNOUT_FLEX_FT, 2.0);
    let fb = |p: &[[f64; 2]], xy: Option<[f64; 2]>, keep: f64| flex_back(p, xy, 2.0, keep);
    assert_eq!(fb(&[[0.0, 0.0], [6.0, 0.0], [6.0, -7.0]], Some([6.0, -7.0]), 0.0), vec![[0.0, 0.0], [6.0, 0.0], [6.0, -5.0]]);
    assert_eq!(fb(&[[0.0, 0.0], [6.0, 0.0], [6.0, -1.0]], Some([6.0, -1.0]), 0.0), vec![[0.0, 0.0], [5.0, 0.0]]);
    assert_eq!(fb(&[[0.0, 0.0], [5.0, 0.0]], Some([8.0, 0.0]), 0.0), vec![[0.0, 0.0], [5.0, 0.0]]);
    assert_eq!(fb(&[[0.0, 0.0], [3.9, 0.0]], Some([3.9, 0.0]), 2.67), vec![[0.0, 0.0], [2.67, 0.0]]);
    assert_eq!(fb(&[[0.0, 0.0], [1.5, 0.0]], Some([1.6, 0.0]), 0.0), vec![[0.0, 0.0]]);
    assert_eq!(fb(&[[0.0, 0.0], [4.0, 0.0]], None, 0.0), vec![[0.0, 0.0], [4.0, 0.0]]);
}

fn run(id: &str, pts: Value, sizes: Value, start: Value, end: Value) -> Value {
    json!({ "id": id, "sys": "SA", "pts": pts, "sizes": sizes, "start": start, "end": end, "confidence": "confirmed", "note": "" })
}
fn diffuser(neck: f64) -> AirType {
    AirType { service: Some("SA".into()), ty: "DIFFUSER".into(), face_in: Some(Wd { w: 24.0, d: 24.0 }), neck_in: Some(neck), neck: Some(Size { shape: "round".into(), w: neck, d: neck }), ..Default::default() }
}
fn types() -> Vec<(String, AirType)> {
    vec![("A".into(), diffuser(6.0)), ("B".into(), diffuser(8.0))]
}
fn no_grille(_: &str) -> bool {
    false
}

#[test]
fn a_runout_made_its_diffusers_feed_is_round_pipe_to_2_ft_short_and_flex_the_rest() {
    let runs = vec![run("SA-1", json!([[0, -20], [0, 20]]), json!([[16, 10]]), json!({ "k": "open" }), json!({ "k": "cap" })), run("SA-2", json!([[0, 0], [10, 0]]), json!([[8]]), json!({ "k": "tap", "on": "SA-1" }), json!({ "k": "drop", "grille": "B-1" }))];
    let mut terminals = vec![json!({ "tag": "B-1", "type": "B", "sys": "SA", "xy": [10, 0] })];
    let (_, _, runouts) = connect_terminals(&runs, &mut terminals, &types(), false, &no_grille);
    assert_eq!(terminals[0]["feed"], json!({ "run": "SA-1", "tap": [0, 0], "path": [[8, 0]] }));
    assert_eq!(runouts.iter().map(|r| r["id"].as_str().unwrap()).collect::<Vec<_>>(), vec!["SA-2"]);
}

#[test]
fn a_round_runout_kept_a_run_ends_2_ft_short_with_the_flex_on_its_end() {
    let runs = vec![
        run("SA-1", json!([[0, -20], [0, 20]]), json!([[18, 10]]), json!({ "k": "open" }), json!({ "k": "cap" })),
        run("SA-9", json!([[5, -20], [5, 20]]), json!([[18]]), json!({ "k": "open" }), json!({ "k": "cap" })),
        run("SA-2", json!([[0, 3], [6.5, 3], [6.5, -4]]), json!([[6], [6]]), json!({ "k": "tap", "on": "SA-1" }), json!({ "k": "drop", "grille": "A-2", "under": "SA-9" })),
    ];
    let mut terminals = vec![json!({ "tag": "A-2", "type": "A", "sys": "SA", "xy": [6.5, -4] })];
    let (out, _, _) = connect_terminals(&runs, &mut terminals, &types(), false, &no_grille);
    let r = out.iter().find(|x| x["id"] == "SA-2").unwrap();
    assert_eq!(r["pts"], json!([[0, 3], [6.5, 3], [6.5, -2]]));
    assert_eq!(terminals[0]["feed"], json!({ "run": "SA-2", "tap": [6.5, -2], "path": [], "atEnd": "end", "flex": true }));
    assert_eq!(r["end"]["k"], "cap");
}

#[test]
fn a_diffuser_beside_its_main_is_fed_off_the_main_never_off_the_next_diffusers_runout() {
    let mut ra = run("RA-1", json!([[5, -5], [5, 5]]), json!([[14, 14]]), json!({ "k": "open" }), json!({ "k": "cap" }));
    ra["sys"] = json!("RA");
    let runs = vec![run("SA-5", json!([[0, -20], [0, 20]]), json!([[16, 10]]), json!({ "k": "open" }), json!({ "k": "cap" })), ra, run("SA-20", json!([[0, 0], [9, 0]]), json!([[8]]), json!({ "k": "tap", "on": "SA-5" }), json!({ "k": "drop", "grille": "B-6" }))];
    let mut terminals = vec![json!({ "tag": "B-6", "type": "B", "sys": "SA", "xy": [9, 0] }), json!({ "tag": "A-2", "type": "A", "sys": "SA", "xy": [2, 1.2] })];
    connect_terminals(&runs, &mut terminals, &types(), false, &no_grille);
    assert_eq!(terminals[0]["feed"]["run"], "SA-20");
    assert_eq!(terminals[1]["feed"]["run"], "SA-5", "A-2 on the main ({})", terminals[1]["feed"]);
    assert_eq!(terminals[1]["feed"]["tap"], json!([0, 1.2]));
}

#[test]
fn a_branch_into_a_mains_elbow_straight_on_from_one_leg_makes_a_tee_of_three_lines() {
    let mut main = run("RA-2", json!([[45, 110], [40, 110], [40, 150]]), json!([[28, 28], [28, 18]]), json!({ "k": "riser", "note": "Duct up" }), json!({ "k": "cap" }));
    main["acc"] = json!([{ "xy": [43, 110], "type": "damper_sleeve_rect", "mark": "VD" }, { "xy": [40, 140], "type": "fire_damper", "mark": "FD" }]);
    let mut runs = vec![
        main,
        run("RA-1", json!([[40.02, 110.02], [40, 70]]), json!([[28, 18]]), json!({ "k": "tap", "on": "RA-2" }), json!({ "k": "drop", "grille": "D-1" })),
        run("RA-3", json!([[43, 110], [43, 104]]), json!([[8, 8]]), json!({ "k": "tap", "on": "RA-2" }), json!({ "k": "cap" })),
        run("RA-4", json!([[40, 130], [34, 130]]), json!([[8, 8]]), json!({ "k": "tap", "on": "RA-2" }), json!({ "k": "cap" })),
    ];
    tees_at_elbows(&mut runs);
    let by = |id: &str| runs.iter().find(|r| r["id"] == id).unwrap().clone();
    let mut ids: Vec<&str> = runs.iter().map(|r| r["id"].as_str().unwrap()).collect();
    ids.sort();
    assert_eq!(ids, vec!["RA-1", "RA-2", "RA-2b", "RA-3", "RA-4"]);
    assert_eq!(by("RA-2")["pts"], json!([[40, 110], [40, 150]]));
    assert_eq!(by("RA-2")["sizes"], json!([[28, 18]]));
    assert_eq!(by("RA-2b")["pts"], json!([[45, 110], [40, 110]]));
    assert_eq!(by("RA-2b")["sizes"], json!([[28, 28]]));
    assert_eq!((by("RA-2b")["start"]["k"].clone(), by("RA-2")["end"]["k"].clone()), (json!("riser"), json!("cap")));
    assert_eq!(by("RA-1")["start"], json!({ "k": "tee", "with": ["RA-2", "RA-2b"] }));
    assert_eq!(by("RA-2")["start"], json!({ "k": "tee", "with": ["RA-2b", "RA-1"] }));
    assert_eq!(by("RA-2b")["end"], json!({ "k": "tee", "with": ["RA-2", "RA-1"] }));
    assert_eq!(by("RA-3")["start"]["on"], "RA-2b");
    assert_eq!(by("RA-4")["start"]["on"], "RA-2");
    assert_eq!(by("RA-2b")["acc"].as_array().unwrap().iter().map(|a| a["mark"].clone()).collect::<Vec<_>>(), vec![json!("VD")]);
    assert_eq!(by("RA-2")["acc"].as_array().unwrap().iter().map(|a| a["mark"].clone()).collect::<Vec<_>>(), vec![json!("FD")]);
    assert_eq!(by("RA-2b")["bbox"], json!([40, 110, 45, 110]));
}

#[test]
fn a_tap_on_a_straight_or_into_a_corner_square_to_both_legs_stays_a_tap() {
    let main = || run("SA-1", json!([[0, 0], [20, 0], [20, 30]]), json!([[24, 12], [24, 12]]), json!({ "k": "open" }), json!({ "k": "cap" }));
    for branch in [run("SA-2", json!([[10, 0], [10, 8]]), json!([[8, 8]]), json!({ "k": "tap", "on": "SA-1" }), json!({ "k": "cap" })), run("SA-3", json!([[20, 0], [26, -6]]), json!([[8, 8]]), json!({ "k": "tap", "on": "SA-1" }), json!({ "k": "cap" }))] {
        let mut runs = vec![main(), branch];
        tees_at_elbows(&mut runs);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[1]["start"]["k"], "tap");
    }
}

fn plan(title: &str, region: [f64; 4], page: usize, ppf: f64) -> PlanView {
    PlanView { page, sheet: "M-101".into(), sheet_title: "HVAC - FLOOR PLAN - AREAS A AND B".into(), pt_per_ft: Some(ppf), region, frame: Frame { shown: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], ..Default::default() }, view: title.into(), scale: if ppf == 9.0 { "1/8\" = 1'-0\"".into() } else { "1/4\" = 1'-0\"".into() }, ..Default::default() }
}
fn design(p: &PlanView, runs: Vec<Value>) -> Value {
    let first = runs.first().map(|r| r["id"].clone()).unwrap_or(Value::Null);
    json!({
        "job": format!("{} {}", p.sheet, p.view), "job_no": "", "rev": "", "engine": "test", "source": "set.pdf", "ref": "",
        "sheet": { "name": p.sheet, "file": "set.pdf", "page": p.page, "scale": p.scale, "origin_pt": [p.region[0].floor(), p.region[1].floor()], "pt_per_ft": p.pt_per_ft, "view_pt": p.region },
        "scope": { "drawing": p.sheet }, "air_types": { "A": { "kind": "diffuser" } }, "runs": runs, "vavs": [], "collars": [], "rooms": [["101", "OFFICE", 2, 3]],
        "schedules": { "vav": [] }, "flags": ["2 short pieces left out.", "1 duct run needs a look (a size not labeled, or carried from a neighbor)."],
        "terminals": [{ "tag": "A-1", "xy": [5, 5], "run": first }],
    })
}
fn srun(id: &str, pts: Value) -> Value {
    json!({ "id": id, "sys": id.split('-').next().unwrap(), "pts": pts, "sizes": [[12, 10]], "zs": [], "start": { "k": "cap" }, "end": { "k": "cap" }, "confidence": "confirmed" })
}

#[test]
fn a_sheet_is_one_group_and_a_view_at_another_scale_a_group_of_its_own() {
    let ps = [plan("AREA A", [0.0, 40.0, 900.0, 1500.0], 3, 9.0), plan("AREA B", [900.0, 40.0, 1800.0, 1500.0], 3, 9.0), plan("ENLARGED", [0.0, 40.0, 600.0, 600.0], 4, 18.0), plan("PLAN", [0.0, 40.0, 600.0, 600.0], 4, 9.0), plan("DETAIL PLAN", [600.0, 40.0, 1200.0, 600.0], 4, 18.0)];
    assert_eq!(sheet_groups(&ps).iter().map(|g| (g.page, g.ppf, g.plans.clone())).collect::<Vec<_>>(), vec![(3, 9.0, vec![0, 1]), (4, 18.0, vec![2, 4]), (4, 9.0, vec![3])]);
}

#[test]
fn a_sheets_views_where_they_are_drawn_names_numbered_on_references_kept_notes_said_with_the_view() {
    let (a, b) = (plan("AREA A", [0.0, 40.4, 900.0, 1500.0], 3, 9.0), plan("AREA B", [900.6, 40.0, 1800.0, 1500.0], 3, 9.0));
    let mut a2 = srun("SA-2", json!([[5, 1], [5, 8]]));
    a2["start"] = json!({ "k": "tap", "on": "SA-1" });
    a2["note"] = json!("taps SA-1");
    let da = design(&a, vec![srun("SA-1", json!([[1, 1], [10, 1]])), a2.clone()]);
    a2["confidence"] = json!("review");
    a2["pts"] = json!([[8, 2], [8, 9]]);
    let db = design(&b, vec![srun("SA-1", json!([[2, 2], [20, 2]])), a2, srun("RA-1", json!([[0, 0], [3, 0]]))]);
    let s = sheet_design(&[(&a, &da), (&b, &db)], "set.pdf").unwrap();
    assert_eq!(s["job"], "M-101 HVAC - FLOOR PLAN - AREAS A AND B");
    assert_eq!(s["runs"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap()).collect::<Vec<_>>(), vec!["SA-1", "SA-2", "SA-3", "SA-4", "RA-1"]);
    assert_eq!(s["runs"][3]["start"], json!({ "k": "tap", "on": "SA-3" }));
    assert_eq!(s["runs"][3]["note"], "taps SA-3");
    assert_eq!(s["runs"][2]["pts"], json!([[102, 2], [120, 2]]));
    assert_eq!(s["runs"][0]["pts"], json!([[1, 1], [10, 1]]));
    assert_eq!(s["rooms"], json!([["101", "OFFICE", 2, 3], ["101", "OFFICE", 102, 3]]));
    assert_eq!(s["terminals"].as_array().unwrap().iter().map(|t| (t["tag"].clone(), t["xy"].clone(), t["run"].clone())).collect::<Vec<_>>(), vec![(json!("A-1"), json!([5, 5]), json!("SA-1")), (json!("A-2"), json!([105, 5]), json!("SA-3"))]);
    assert_eq!(s["sheet"]["origin_pt"], json!([0, 40]));
    assert!(s["sheet"].get("view_pt").is_none());
    assert_eq!(s["sheet"]["pt_per_ft"].as_f64(), Some(9.0));
    assert_eq!(s["flags"], json!(["AREA A: 2 short pieces left out.", "AREA B: 2 short pieces left out.", "1 duct run needs a look (a size not labeled, or carried from a neighbor)."]));
    assert_eq!(s["air_types"], da["air_types"]);
    assert_eq!(for_almostcad(&s, &[])["runs"].as_array().unwrap().len(), 5);
}

#[test]
fn one_view_is_its_own_design_with_the_whole_sheet_under_it() {
    let a = plan("AREA A", [0.0, 40.0, 900.0, 1500.0], 3, 9.0);
    let da = design(&a, vec![srun("SA-1", json!([[1, 1], [10, 1]]))]);
    let s = sheet_design(&[(&a, &da)], "").unwrap();
    assert_eq!(s["job"], da["job"]);
    assert_eq!(s["runs"], da["runs"]);
    assert!(s["sheet"].get("view_pt").is_none());
    assert_eq!(da["sheet"]["view_pt"].as_array().unwrap().len(), 4, "the design itself is left as it was");
}
