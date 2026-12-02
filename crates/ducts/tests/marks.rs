//! Dampers on made-up ducts at 1/8" = 1'-0" (the JS engine's test/jdtakeoff-marks.test.mjs in Rust): a fire damper's
//! triangle on a line across one or two ducts, a triangle or a word alone, the hooked volume damper line (only across
//! a duct), a word confirming a symbol, the same marks at 1/4".
use almosttakeoff_ducts::marks::read_marks;
use almosttakeoff_ducts::Stretch;
use almosttakeoff_geom::drawn_segs;
use almosttakeoff_model::{Page, Path, Pg, Seg, Word};

fn pen(w: f64) -> Path {
    Path { paint: "s".into(), w, ..Default::default() }
}
fn seg(x1: f64, y1: f64, x2: f64, y2: f64, p: usize) -> Seg {
    Seg::with_path(x1, y1, x2, y2, p)
}
fn triangle(x: f64, y: f64, side: f64, up: f64) -> Vec<Seg> {
    let h = side * 3f64.sqrt() / 2.0;
    vec![seg(x, y, x - side / 2.0, y + up * h, 0), seg(x - side / 2.0, y + up * h, x + side / 2.0, y + up * h, 0), seg(x + side / 2.0, y + up * h, x, y, 0)]
}
fn word(t: &str, cx: f64, cy: f64) -> Word {
    let size = 8.0;
    Word { t: t.into(), cx, cy, x0: cx - t.len() as f64 * 2.2, x1: cx + t.len() as f64 * 2.2, y0: cy - size / 2.0, y1: cy + size / 2.0, size, ..Default::default() }
}
fn page(segs: Vec<Seg>, words: Vec<Word>) -> Page {
    Page { pg: Pg { view: [0.0, 0.0, 400.0, 300.0], paths: vec![pen(0.84), pen(0.24), pen(1.2)], segs, ..Default::default() }, words, ..Default::default() }
}
fn duct(id: &str, y: f64, w: f64, x0: f64, x1: f64) -> Stretch {
    Stretch { id: id.into(), a: [x0, y], b: [x1, y], d_pt: w, ..Default::default() }
}
fn walls(y: f64, w: f64, x0: f64, x1: f64) -> Vec<Seg> {
    vec![seg(x0, y - w / 2.0, x1, y - w / 2.0, 2), seg(x0, y + w / 2.0, x1, y + w / 2.0, 2)]
}
fn vd_line(x: f64, y: f64, w: f64, over: f64, k: f64) -> Vec<Seg> {
    vec![seg(x, y - w / 2.0 - over, x, y + w / 2.0 + over, 0), seg(x, y + w / 2.0 + over, x + 2.3 * k, y + w / 2.0 + over, 0)]
}
const REGION: [f64; 4] = [-20.0, -40.0, 200.0, 120.0];

fn marks(p: &Page, region: [f64; 4], ppf: f64, st: &[Stretch]) -> Vec<almosttakeoff_ducts::marks::Mark> {
    read_marks(p, &drawn_segs(&p.pg), region, ppf, st)
}

#[test]
fn a_word_and_a_triangle_on_a_line_across_one_duct_is_one_fire_damper() {
    let mut s = walls(0.0, 8.0, 0.0, 100.0);
    s.extend(triangle(50.0, 7.0, 6.0, 1.0));
    s.push(seg(50.0, 7.0, 50.0, -7.0, 0));
    let m = marks(&page(s, vec![word("FD", 60.0, 14.0)]), REGION, 9.0, &[duct("s1", 0.0, 8.0, 0.0, 100.0)]);
    assert_eq!(m.len(), 1);
    assert_eq!((m[0].kind.as_str(), m[0].stretch.as_str(), m[0].how.as_str(), m[0].conf.as_str(), m[0].text.as_str()), ("fd", "s1", "label", "confirmed", "FD"));
    assert!((m[0].at[0] - 50.0).abs() < 0.5 && m[0].at[1].abs() < 0.5);
}

#[test]
fn one_line_across_two_ducts_is_one_fire_damper_on_each() {
    let mut s = walls(0.0, 8.0, 0.0, 100.0);
    s.extend(walls(20.0, 8.0, 0.0, 100.0));
    s.extend(triangle(50.0, 27.0, 6.0, 1.0));
    s.extend(triangle(50.0, -7.0, 6.0, -1.0));
    s.push(seg(50.0, -7.0, 50.0, 27.0, 0));
    let m = marks(&page(s, vec![word("FD", 62.0, 34.0), word("FD", 62.0, -14.0)]), REGION, 9.0, &[duct("s1", 0.0, 8.0, 0.0, 100.0), duct("s2", 20.0, 8.0, 0.0, 100.0)]);
    let mut on: Vec<&str> = m.iter().map(|x| x.stretch.as_str()).collect();
    on.sort();
    assert_eq!(on, vec!["s1", "s2"]);
    assert!(m.iter().all(|x| x.kind == "fd" && x.conf == "confirmed"));
}

#[test]
fn a_triangle_alone_is_a_symbol_to_review_and_a_word_alone_takes_the_nearest_duct_within_3_ft() {
    let mut s = walls(0.0, 8.0, 0.0, 100.0);
    s.extend(triangle(50.0, 7.0, 6.0, 1.0));
    s.push(seg(50.0, 7.0, 50.0, -7.0, 0));
    let sym = marks(&page(s, vec![]), REGION, 9.0, &[duct("s1", 0.0, 8.0, 0.0, 100.0)]);
    assert_eq!(sym.iter().map(|m| (m.kind.as_str(), m.how.as_str(), m.conf.as_str())).collect::<Vec<_>>(), vec![("fd", "symbol", "review")]);
    let lab = marks(&page(walls(0.0, 8.0, 0.0, 100.0), vec![word("F.D.", 30.0, 15.0)]), REGION, 9.0, &[duct("s1", 0.0, 8.0, 0.0, 100.0), duct("s2", 60.0, 8.0, 0.0, 100.0)]);
    assert_eq!(lab.iter().map(|m| (m.kind.as_str(), m.stretch.as_str(), m.how.as_str())).collect::<Vec<_>>(), vec![("fd", "s1", "label")]);
    let far = marks(&page(walls(0.0, 8.0, 0.0, 100.0), vec![word("FD", 30.0, 90.0)]), REGION, 9.0, &[duct("s1", 0.0, 8.0, 0.0, 100.0)]);
    assert!(far.is_empty(), "a word more than 3 ft from any duct is on none");
}

#[test]
fn a_hooked_line_across_a_duct_is_one_volume_damper_and_not_along_it_or_off_it() {
    let mut s = walls(0.0, 8.0, 0.0, 100.0);
    s.extend(vd_line(30.0, 0.0, 8.0, 3.0, 1.0));
    let d = [duct("s1", 0.0, 8.0, 0.0, 100.0)];
    let m = marks(&page(s.clone(), vec![]), REGION, 9.0, &d);
    assert_eq!(m.len(), 1);
    assert_eq!((m[0].kind.as_str(), m[0].how.as_str(), m[0].conf.as_str()), ("vd", "symbol", "confirmed"));
    let mut twice = s.clone();
    twice.extend(vd_line(30.0, 0.0, 8.0, 3.0, 1.0));
    assert_eq!(marks(&page(twice, vec![]), REGION, 9.0, &d).len(), 1, "drawn twice is one");
    let mut along = walls(0.0, 8.0, 0.0, 100.0);
    along.extend([seg(20.0, 0.0, 34.0, 0.0, 0), seg(34.0, 0.0, 34.0, 2.3, 0)]);
    assert!(marks(&page(along, vec![]), REGION, 9.0, &d).is_empty(), "along the duct");
    let mut off = walls(0.0, 8.0, 0.0, 100.0);
    off.extend(vd_line(30.0, 9.0, 8.0, 3.0, 1.0));
    assert!(marks(&page(off, vec![]), REGION, 9.0, &d).is_empty(), "not centred on it");
    let with_word = marks(&page(s, vec![word("MVD", 36.0, 12.0)]), REGION, 9.0, &d);
    assert_eq!(with_word.iter().map(|m| (m.kind.as_str(), m.how.as_str(), m.text.as_str())).collect::<Vec<_>>(), vec![("vd", "label", "MVD")]);
}

#[test]
fn at_a_quarter_inch_scale_the_symbols_scale() {
    let st = [duct("s1", 0.0, 16.0, 0.0, 200.0), duct("s2", 40.0, 16.0, 0.0, 200.0)];
    let mut s = walls(0.0, 16.0, 0.0, 200.0);
    s.extend(walls(40.0, 16.0, 0.0, 200.0));
    s.extend(triangle(50.0, 14.0, 12.0, 1.0));
    s.push(seg(50.0, 14.0, 50.0, -14.0, 0));
    s.extend(vd_line(120.0, 0.0, 16.0, 6.0, 2.0));
    let region = [-20.0, -60.0, 300.0, 120.0];
    let mut got: Vec<(String, String)> = marks(&page(s, vec![word("FD", 66.0, 28.0)]), region, 18.0, &st).into_iter().map(|m| (m.kind, m.stretch)).collect();
    got.sort();
    assert_eq!(got, vec![("fd".to_string(), "s1".to_string()), ("vd".to_string(), "s1".to_string())]);
    let mut small = walls(0.0, 16.0, 0.0, 200.0);
    small.extend(vd_line(120.0, 0.0, 16.0, 3.0, 1.0));
    assert!(marks(&page(small, vec![]), region, 18.0, &st[..1]).is_empty(), "the 1/8\" symbol is none at 1/4\"");
}
