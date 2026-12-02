//! Going through the rows as the classic review screen does: Next to Check from every row (and from none, with each
//! list shown), forwards and back, under three reviews (nothing checked, every second row to check accepted, all of
//! them), and a click near every row's box and run on its sheet, with and without its list shown, zoomed out and in.
//! The answers are the classic page's own (tests/fixtures/review-walk.json: tools/review-walk.mjs runs nextToCheck and
//! pickAt cut out of the classic app.js on the classic engine's reading of the made-up sets).
use almosttakeoff_review::{build_model, next_to_check, pick_at, read_file, Review};
use serde_json::Value;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn next_to_check_and_a_click_on_the_sheet_go_where_the_classic_page_goes() {
    let g: Value = serde_json::from_str(&std::fs::read_to_string(root().join("tests/fixtures/review-walk.json")).unwrap()).unwrap();
    let (mut nexts, mut picks) = (0, 0);
    for s in g["sets"].as_array().unwrap() {
        let name = s["set"].as_str().unwrap();
        let r = read_file(&root().join(format!("tests/pdf/{name}.pdf"))).unwrap();
        let m = build_model(&r, &format!("{name}.pdf"));
        let reviews: Vec<Review> = s["reviews"].as_array().unwrap().iter().map(|v| Review::clean(&v.to_string(), "test")).collect();
        for c in s["next"].as_array().unwrap() {
            let review = &reviews[c["review"].as_u64().unwrap() as usize];
            let got = next_to_check(&m, review, c["row"].as_str(), c["list"].as_str(), c["back"].as_bool().unwrap()).map(|r| r.id.as_str());
            assert_eq!(got, c["picked"].as_str(), "{name}: next to check {c}");
            nexts += 1;
        }
        for c in s["pick"].as_array().unwrap() {
            let f = |k: &str| c[k].as_f64().unwrap();
            let got = pick_at(&m, c["list"].as_str(), c["n"].as_u64().unwrap() as usize, f("x"), f("y"), f("tol")).map(|r| r.id.as_str());
            assert_eq!(got, c["picked"].as_str(), "{name}: a click {c}");
            picks += 1;
        }
    }
    assert!(nexts > 5000 && picks > 3000, "every case tried: {nexts} next, {picks} clicks");
}
