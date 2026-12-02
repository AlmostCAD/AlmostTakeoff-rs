//! Duct links and runs on made-up geometry at 1/8" = 1'-0" (9 points a foot), the JS engine's round-4 tests
//! (test/jdtakeoff-ducts4.test.mjs) in Rust: ducts passing over or hidden under a main, offsets, devices round an
//! elbow, round risers, a tee into a transition, a turn symbol at a corner, a runout elbowing into a main, two labels
//! on one line, the view's crop.
use almosttakeoff_ducts::endsymbols::{round_risers, EndSymbol, Riser};
use almosttakeoff_ducts::graph::{chain_runs, link_stretches, offsets_of, Link, LinkOpts, Links};
use almosttakeoff_ducts::{label_stretches, Label, Linework, Stretch};
use almosttakeoff_geom::SegIndex;
use almosttakeoff_model::{Path, Seg};
use almosttakeoff_plan::Device;
use std::collections::HashMap;

const PPF: f64 = 9.0;

fn seg(x1: f64, y1: f64, x2: f64, y2: f64) -> Seg {
    Seg::new(x1, y1, x2, y2)
}

/// A stretch by its ends (the shape the ducts reader gives).
fn st(a: [f64; 2], b: [f64; 2], w_in: f64) -> Stretch {
    let l = (b[0] - a[0]).hypot(b[1] - a[1]);
    let dir = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
    let nrm = [-dir[1], dir[0]];
    Stretch { a, b, dir, nrm, u0: dir[0] * a[0] + dir[1] * a[1], u1: dir[0] * b[0] + dir[1] * b[1], rho: nrm[0] * a[0] + nrm[1] * a[1], theta: dir[1].atan2(dir[0]), w_in: Some(w_in), d_pt: (w_in / 12.0) * PPF, ..Default::default() }
}

fn dev(x0: f64, x1: f64, y0: f64, y1: f64, letter: &str) -> Device {
    Device { x0, x1, y0, y1, cx: (x0 + x1) / 2.0, cy: (y0 + y1) / 2.0, letter: Some(letter.into()), ..Default::default() }
}

struct Run<'a> {
    devices: Vec<Device>,
    duct: Option<&'a Linework<'a>>,
    lines: Option<&'a Linework<'a>>,
    symbols: HashMap<(usize, char), EndSymbol>,
    risers: Vec<Riser>,
    crop: [Option<f64>; 4],
}
impl Default for Run<'_> {
    fn default() -> Self {
        Run { devices: vec![], duct: None, lines: None, symbols: HashMap::new(), risers: vec![], crop: [None; 4] }
    }
}

fn link(stretches: &mut [Stretch], r: Run) -> Links {
    let inlets = HashMap::new();
    let mut boxless = vec![];
    link_stretches(stretches, LinkOpts { devices: &r.devices, vavs: &[], boxless: &mut boxless, vav_inlets: &inlets, duct: r.duct, pt_per_ft: PPF, symbols: &r.symbols, lines: r.lines, risers: &r.risers, crop: r.crop })
}

fn link_of(links: &Links, s: usize, w: char) -> Option<Link> {
    links.links().into_iter().find(|l| (l.from.s == s && l.from.w == w) || l.to.is_some_and(|t| t.s == s && t.w == w)).cloned()
}

#[test]
fn a_runout_drawn_over_a_main_reaches_the_diffuser_beyond_and_does_not_tap_it() {
    let mut s = vec![st([380.4, 800.0], [380.4, 1000.0], 18.0), st([433.5, 900.6], [382.4, 900.6], 8.0)];
    let links = link(&mut s, Run { devices: vec![dev(351.0, 369.0, 891.6, 909.6, "B")], ..Default::default() });
    assert_eq!(link_of(&links, 1, 'b').map(|l| l.kind), Some("device".to_string()));
    assert!(!links.links().iter().any(|x| x.kind == "tap" && x.from.s == 1 && x.stretch == Some(0)));
}

#[test]
fn a_runout_drawn_hidden_through_a_main_reaches_the_diffuser_and_two_branches_with_collars_stay_taps() {
    let mut s = vec![st([380.4, 700.0], [380.4, 840.0], 18.0), st([436.3, 765.5], [387.1, 765.5], 6.1)];
    let lines: Vec<Seg> = [375.0, 379.0, 383.0].iter().map(|&x| seg(x, 763.2, x, 767.8)).collect();
    let ix = SegIndex::new(&lines);
    let lw = Linework::new(&lines, &ix);
    let links = link(&mut s, Run { devices: vec![dev(351.3, 369.3, 756.5, 774.5, "A")], lines: Some(&lw), ..Default::default() });
    assert_eq!(link_of(&links, 1, 'b').map(|l| l.kind), Some("device".to_string()));
    let mut s2 = vec![st([380.4, 700.0], [380.4, 840.0], 18.0), st([436.3, 765.5], [389.0, 765.5], 6.1), st([330.0, 765.5], [371.8, 765.5], 6.1)];
    let collars: Vec<Seg> = [390.5, 392.0].iter().flat_map(|&x| [seg(x, 763.2, x, 767.8), seg(760.0 - x, 763.2, 760.0 - x, 767.8)]).collect();
    let ix2 = SegIndex::new(&collars);
    let lw2 = Linework::new(&collars, &ix2);
    let r2 = link(&mut s2, Run { lines: Some(&lw2), ..Default::default() });
    assert_eq!(link_of(&r2, 1, 'b').map(|l| l.kind), Some("tap".to_string()));
    assert_eq!(link_of(&r2, 2, 'b').map(|l| l.kind), Some("tap".to_string()));
}

#[test]
fn an_offset_is_one_run_through_it_and_the_pieces_inside_it_are_no_ducts() {
    let mut s = vec![st([1485.5, 1100.0], [1485.5, 1237.1], 22.0), st([1475.4, 1262.5], [1475.4, 1290.7], 22.0), st([1488.9, 1238.4], [1486.1, 1244.4], 14.0)];
    let segs = vec![seg(1476.6, 1238.0, 1467.1, 1258.8), seg(1494.1, 1238.0, 1484.5, 1259.2), seg(1475.0, 1254.5, 1480.4, 1257.0)];
    let ix = SegIndex::new(&segs);
    let lw = Linework::new(&segs, &ix);
    let offs = offsets_of(&s, Some(&lw));
    assert_eq!(offs.len(), 1);
    assert_eq!(offs[0].inner, vec![2], "the piece drawn inside the offset");
    let links = link(&mut s, Run { duct: Some(&lw), ..Default::default() });
    assert_eq!(link_of(&links, 0, 'b').map(|l| l.kind), Some("offset".to_string()));
    let runs = chain_runs(&s, &links);
    assert_eq!(runs.len(), 1, "one run");
    assert_eq!(runs[0].pts.len(), 4, "straight, the jog, straight");
}

#[test]
fn a_diffuser_round_a_runouts_elbow_a_riser_round_an_elbow_and_no_elbow_to_a_grille_from_a_main() {
    let mut s = vec![st([1430.5, 1356.3], [1499.8, 1356.3], 6.0)];
    let arc = vec![seg(1499.8, 1358.5, 1501.5, 1359.5), seg(1501.5, 1359.5, 1502.5, 1361.5), seg(1499.8, 1354.1, 1503.0, 1355.2), seg(1503.0, 1355.2, 1504.7, 1358.0)];
    let ix = SegIndex::new(&arc);
    let lw = Linework::new(&arc, &ix);
    let links = link(&mut s, Run { devices: vec![dev(1495.2, 1513.2, 1364.5, 1382.5, "A")], duct: Some(&lw), ..Default::default() });
    let l = link_of(&links, 0, 'b').unwrap();
    assert_eq!(l.kind, "device");
    assert!(l.elbow, "reached round the elbow");
    let mut s2 = vec![st([485.1, 868.1], [485.1, 246.7], 12.0)];
    let arc2 = vec![seg(480.6, 246.7, 479.5, 244.0), seg(479.5, 244.0, 477.0, 242.0), seg(489.6, 246.7, 487.5, 241.0), seg(487.5, 241.0, 484.0, 238.0)];
    let ix2 = SegIndex::new(&arc2);
    let lw2 = Linework::new(&arc2, &ix2);
    let r2 = link(&mut s2, Run { duct: Some(&lw2), risers: vec![Riser { center: [460.0, 240.4], r: 10.5, up: true, sys: "SA".into() }], ..Default::default() });
    assert_eq!(link_of(&r2, 0, 'b').map(|l| l.kind), Some("riser".to_string()));
    let mut s3 = vec![st([1317.5, 416.2], [1417.2, 416.2], 28.0)];
    let arc3 = vec![seg(1317.5, 410.0, 1315.0, 408.0), seg(1315.0, 408.0, 1313.0, 405.0)];
    let ix3 = SegIndex::new(&arc3);
    let lw3 = Linework::new(&arc3, &ix3);
    let r3 = link(&mut s3, Run { devices: vec![dev(1286.0, 1304.0, 395.0, 413.0, "D")], duct: Some(&lw3), ..Default::default() });
    assert_ne!(link_of(&r3, 0, 'a').map(|l| l.kind), Some("device".to_string()));
}

#[test]
fn a_round_riser_is_a_duct_pen_circle_with_an_x_and_dashed_it_goes_down() {
    let paths = vec![Path { w: 1.2, ..Default::default() }, Path { w: 0.84, ..Default::default() }];
    let circle = |c: [f64; 2], r: f64, dashed: bool| {
        let mut out = vec![];
        for k in 0..96 {
            if dashed && k % 2 == 1 {
                continue;
            }
            let (a0, a1) = ((k as f64 / 96.0) * std::f64::consts::TAU, ((k + 1) as f64 / 96.0) * std::f64::consts::TAU);
            out.push(Seg::with_path(c[0] + r * a0.cos(), c[1] + r * a0.sin(), c[0] + r * a1.cos(), c[1] + r * a1.sin(), 0));
        }
        out
    };
    let x = |c: [f64; 2], r: f64| vec![Seg::with_path(c[0] - r * 0.7, c[1] - r * 0.7, c[0] + r * 0.7, c[1] + r * 0.7, 1), Seg::with_path(c[0] - r * 0.7, c[1] + r * 0.7, c[0] + r * 0.7, c[1] - r * 0.7, 1)];
    let mut segs = circle([100.0, 100.0], 10.5, false);
    segs.extend(x([100.0, 100.0], 10.5));
    segs.extend(circle([300.0, 100.0], 10.5, true));
    segs.extend(x([300.0, 100.0], 10.5));
    let ix = SegIndex::new(&segs);
    let lw = Linework::with_paths(&segs, &ix, &paths);
    let rs = round_risers(&lw, [0.0, 0.0, 500.0, 500.0], 1.2);
    assert_eq!(rs.len(), 2);
    let a = rs.iter().find(|z| z.center[0] < 200.0).unwrap();
    let b = rs.iter().find(|z| z.center[0] > 200.0).unwrap();
    assert!(a.up && !b.up, "solid up, dashed down");
    assert_eq!(a.sys, "SA");
}

#[test]
fn a_branch_into_a_transitions_side_is_a_tee_off_it() {
    let mut s = vec![st([662.2, 144.8], [662.2, 208.9], 22.0), st([662.2, 230.5], [662.2, 449.9], 18.0), st([622.1, 214.6], [651.0, 214.6], 12.0)];
    let links = link(&mut s, Run::default());
    assert_eq!(link_of(&links, 0, 'b').map(|l| l.kind), Some("transition".to_string()));
    assert_eq!(link_of(&links, 2, 'b').map(|l| l.kind), Some("tap".to_string()));
}

#[test]
fn a_turn_symbol_at_a_corner_is_one_duct_turning_and_changing_level() {
    let mut s = vec![st([473.3, 384.4], [504.4, 384.4], 10.0), st([507.2, 144.8], [507.2, 380.3], 10.0)];
    let symbols = HashMap::from([((0, 'b'), EndSymbol { kind: "turn".into(), up: false, sys: Some("SA".into()), center: [507.2, 384.4], ..Default::default() })]);
    let links = link(&mut s, Run { symbols, ..Default::default() });
    let l = link_of(&links, 0, 'b').unwrap();
    assert_eq!(l.kind, "elbow");
    assert_eq!(l.rise.as_deref(), Some("down"));
}

#[test]
fn a_runout_ending_in_an_elbow_toward_the_main_beside_it_taps_the_main() {
    let mut s = vec![st([400.0, 260.0], [700.0, 260.0], 26.0), st([470.0, 242.0], [544.0, 242.0], 8.0)];
    let arc = vec![seg(544.0, 245.0, 546.5, 246.0), seg(546.5, 246.0, 548.0, 248.5), seg(544.0, 239.0, 549.0, 240.5), seg(549.0, 240.5, 551.5, 244.0)];
    let ix = SegIndex::new(&arc);
    let lw = Linework::new(&arc, &ix);
    let links = link(&mut s, Run { duct: Some(&lw), ..Default::default() });
    let l = link_of(&links, 1, 'b').unwrap();
    assert_eq!(l.kind, "tap");
    assert_eq!(l.stretch, Some(0));
    let runs = chain_runs(&s, &links);
    let r = runs.iter().find(|q| q.parts.iter().flatten().any(|&i| i == 1)).unwrap();
    assert!(r.pts.len() >= 3, "the run turns at its elbow into the main");
}

#[test]
fn a_supply_running_on_in_line_into_a_return_each_labelled_is_cut_between_the_labels() {
    let mut one = st([536.8, 1265.7], [683.2, 1265.7], 12.0);
    one.bands = vec![];
    let labels = vec![
        Label { text: "12\"x20\" SA".into(), x: 518.0, y: 1299.0, size: 12.5, at: Some([556.0, 1265.7]), ..Default::default() },
        Label { text: "12\"x14\" SA".into(), x: 518.0, y: 1299.0, size: 12.5, at: Some([594.7, 1265.7]), ..Default::default() },
        Label { text: "12\"x20\" RA".into(), x: 739.0, y: 1266.0, size: 12.5, at: Some([680.4, 1264.0]), ..Default::default() },
    ];
    let out = label_stretches(vec![one], &labels, Some(PPF));
    let got: Vec<String> = out.iter().map(|s| format!("{}x{} {}", s.size.as_ref().unwrap().w, s.size.as_ref().unwrap().d, s.sys.as_deref().unwrap_or(""))).collect();
    assert_eq!(got, vec!["12x20 SA", "12x14 SA", "12x20 RA"]);
}

#[test]
fn a_duct_ending_at_the_views_crop_runs_on_past_it() {
    let mut s = vec![st([105.0, 300.0], [105.0, 141.5], 10.0)];
    let links = link(&mut s, Run { crop: [None, Some(141.0), None, None], ..Default::default() });
    assert_eq!(link_of(&links, 0, 'b').map(|l| l.kind), Some("continues".to_string()));
    let mut s2 = vec![st([105.0, 300.0], [105.0, 141.5], 10.0)];
    let links2 = link(&mut s2, Run::default());
    assert_eq!(link_of(&links2, 0, 'b').map(|l| l.kind), Some("open".to_string()), "no crop: an open end");
}
