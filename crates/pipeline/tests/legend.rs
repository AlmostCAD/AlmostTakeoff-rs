//! The legend's symbols read as templates from a SYMBOL | DESCRIPTION table the reading layer's grid reads, and every
//! place one is drawn on a plan found by its lines - smaller, turned, mirrored, its letters beside it (the JS engine's
//! test/jdtakeoff-legend.test.mjs in Rust, on made-up pages).
use almosttakeoff_ducts::legend::{find_symbols, read_legend, Table};
use almosttakeoff_model::{Curve, Glyph, Page, Path, Pg, Seg, Sheet};
use almosttakeoff_pipeline::legend_table;
use almosttakeoff_schedules::grid::page_tables;
use almosttakeoff_words::{build_words, WordOpts};
use serde_json::json;
use std::f64::consts::PI;

struct B {
    pg: Pg,
}

impl B {
    fn new(view: [f64; 4]) -> B {
        B { pg: Pg { view, ..Default::default() } }
    }
    fn line_w(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, w: f64) {
        let pi = self.pg.paths.len();
        self.pg.paths.push(Path { s: self.pg.segs.len(), n: 1, c0: self.pg.curves.len(), nc: 0, closed: false, paint: "s".into(), w, color: "#000000".into(), ..Default::default() });
        self.pg.segs.push(Seg::with_path(x1, y1, x2, y2, pi));
    }
    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        self.line_w(x1, y1, x2, y2, 0.84);
    }
    fn poly(&mut self, pts: &[[f64; 2]], w: f64) {
        for p in pts.windows(2) {
            self.line_w(p[0][0], p[0][1], p[1][0], p[1][1], w);
        }
    }
    fn circle(&mut self, cx: f64, cy: f64, r: f64) {
        let pi = self.pg.paths.len();
        self.pg.paths.push(Path { s: self.pg.segs.len(), n: 0, c0: self.pg.curves.len(), nc: 4, closed: true, paint: "s".into(), w: 0.84, color: "#000000".into(), ..Default::default() });
        let k = 0.5523 * r;
        for q in [
            [cx + r, cy, cx + r, cy + k, cx + k, cy + r, cx, cy + r],
            [cx, cy + r, cx - k, cy + r, cx - r, cy + k, cx - r, cy],
            [cx - r, cy, cx - r, cy - k, cx - k, cy - r, cx, cy - r],
            [cx, cy - r, cx + k, cy - r, cx + r, cy - k, cx + r, cy],
        ] {
            self.pg.curves.push(Curve { q, p: pi });
        }
    }
    fn text(&mut self, t: &str, x: f64, y: f64, size: f64) {
        let mut ax = x;
        for ch in t.chars() {
            self.pg.glyphs.push(Glyph { c: Some(json!(ch as u32)), f: "F1".into(), u: ch.to_string(), ch: ch.to_string(), x: ax, y, dx: 1.0, dy: 0.0, size, adv: size * 0.6, ..Default::default() });
            ax += size * 0.6;
        }
    }
    fn page(self, kind: &str) -> Page {
        let (words, lines) = build_words(&self.pg.glyphs, WordOpts::default());
        Page { n: 1, pg: self.pg, words, lines, sheet: Sheet { kind: kind.into(), ..Default::default() }, ..Default::default() }
    }
}

/// A fire damper the way a legend draws it: a duct (two long thin walls) with the damper's stem across and a triangle, FD beside.
fn damper_at(b: &mut B, x: f64, y: f64, s: f64, duct: bool, stem: f64, turn: f64) {
    let r = |px: f64, py: f64| [x + (px * turn.cos() - py * turn.sin()) * s, y + (px * turn.sin() + py * turn.cos()) * s];
    let l = |b: &mut B, p: [f64; 2], q: [f64; 2], w: f64| {
        let (a, c) = (r(p[0], p[1]), r(q[0], q[1]));
        b.line_w(a[0], a[1], c[0], c[1], w);
    };
    if duct {
        l(b, [-30.0, -12.0], [30.0, -12.0], 0.24);
        l(b, [-30.0, 12.0], [30.0, 12.0], 0.24);
    }
    l(b, [0.0, -stem / 2.0], [0.0, stem / 2.0], 0.84);
    l(b, [-4.0, stem / 2.0], [4.0, stem / 2.0], 0.84);
    l(b, [4.0, stem / 2.0], [0.0, stem / 2.0 + 7.0], 0.84);
    l(b, [0.0, stem / 2.0 + 7.0], [-4.0, stem / 2.0], 0.84);
    let t = r(6.0, stem / 2.0 + 2.0);
    b.text("FD", t[0], t[1], 8.0 * s);
}

fn legend_page() -> Page {
    let mut b = B::new([0.0, 0.0, 1000.0, 800.0]);
    b.poly(&[[100.0, 500.0], [400.0, 500.0], [400.0, 700.0], [100.0, 700.0], [100.0, 500.0]], 0.5);
    b.line_w(220.0, 500.0, 220.0, 700.0, 0.5);
    b.line_w(100.0, 680.0, 400.0, 680.0, 0.5);
    b.text("SYMBOL", 130.0, 686.0, 8.0);
    b.text("DESCRIPTION", 250.0, 686.0, 8.0);
    damper_at(&mut b, 160.0, 628.0, 1.0, true, 40.0, 0.0);
    b.text("DUCTWORK - FIRE DAMPER", 230.0, 640.0, 8.0);
    b.circle(160.0, 560.0, 9.0);
    b.text("T", 157.0, 557.0, 8.0);
    for i in 0..6 {
        let x = 170.0 + i as f64 * 6.0;
        b.line_w(x, 560.0, x + 3.0, 560.0, 0.48);
    }
    b.text("THERMOSTAT", 230.0, 560.0, 8.0);
    b.page("legend")
}

fn tables(p: &Page) -> Vec<Table> {
    page_tables(&p.pg, None).iter().map(legend_table).collect()
}

#[test]
fn the_entries_their_drawings_not_the_tables_rules_and_their_letters() {
    let page = legend_page();
    let legend = read_legend(&page, &tables(&page));
    assert_eq!(legend.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["DUCTWORK - FIRE DAMPER", "THERMOSTAT"]);
    let fd = &legend[0];
    assert_eq!(fd.words, vec!["FD"]);
    assert!(fd.items.len() >= 6, "the damper's lines and the duct's ({})", fd.items.len());
    assert!(!fd.items.iter().any(|it| it.l > 80.0), "no table rule in it");
    assert_eq!(legend[1].words, vec!["T"]);
    assert!(legend[1].items.iter().any(|it| it.k == 'c'), "the circle is curves");
}

#[test]
fn fire_dampers_drawn_smaller_turned_mirrored_are_found_by_the_triangle_and_the_letters() {
    let lp = legend_page();
    let legend = read_legend(&lp, &tables(&lp));
    let mut b = B::new([0.0, 0.0, 1200.0, 900.0]);
    let places = [[200.0, 200.0, 0.0], [400.0, 200.0, PI / 2.0], [600.0, 200.0, PI], [200.0, 500.0, PI / 4.0], [800.0, 500.0, 0.0]];
    for [x, y, turn] in places {
        damper_at(&mut b, x, y, 0.7, false, 30.0, turn);
        b.line_w(x - 40.0, y - 10.0, x + 40.0, y - 10.0, 1.2);
        b.line_w(x - 40.0, y + 10.0, x + 40.0, y + 10.0, 1.2);
    }
    b.line(900.0, 700.0, 908.0, 700.0);
    b.line(908.0, 700.0, 904.0, 707.0);
    b.line(904.0, 707.0, 900.0, 700.0);
    b.text("FD", 1000.0, 100.0, 8.0);
    for [x, y] in [[300.0, 700.0], [500.0, 700.0]] {
        b.circle(x, y, 9.0);
        b.text("T", x - 3.0, y - 3.0, 8.0);
    }
    b.circle(700.0, 700.0, 9.0);
    let page = b.page("plan");
    let found = find_symbols(&page, &legend, None, Some(1.2));
    let fds: Vec<_> = found.iter().filter(|f| f.name == "DUCTWORK - FIRE DAMPER").collect();
    assert_eq!(fds.len(), 5, "five dampers: {:?}", fds.iter().map(|f| (f.at, f.hit, f.n)).collect::<Vec<_>>());
    for [x, y, _] in places {
        assert!(fds.iter().any(|f| (f.at[0] - x).abs() < 15.0 && (f.at[1] - y).abs() < 15.0), "one at {x},{y}");
    }
    assert!(fds.iter().all(|f| f.scale > 0.45 && f.scale < 0.8 && f.words.iter().any(|w| w == "FD")), "at the plan's size, with their letters");
    assert_eq!(found.iter().filter(|f| f.name == "THERMOSTAT").count(), 2, "two thermostats, not the plain circle");
    assert!(!found.iter().any(|f| (f.at[0] - 700.0).abs() < 12.0 && (f.at[1] - 700.0).abs() < 12.0), "the plain circle is nothing");
}

#[test]
fn a_region_keeps_the_search_to_the_view() {
    let lp = legend_page();
    let legend = read_legend(&lp, &tables(&lp));
    let mut b = B::new([0.0, 0.0, 1200.0, 900.0]);
    for [x, y] in [[300.0, 700.0], [900.0, 700.0]] {
        b.circle(x, y, 9.0);
        b.text("T", x - 3.0, y - 3.0, 8.0);
    }
    let page = b.page("plan");
    assert_eq!(find_symbols(&page, &legend, Some([0.0, 0.0, 600.0, 900.0]), None).len(), 1);
    assert_eq!(find_symbols(&page, &legend, None, None).len(), 2);
}
