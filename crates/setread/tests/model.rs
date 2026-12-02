//! Every page of the fixture sets against the JS engine's own page objects in full (tests/fixtures/<set>.pages.json,
//! dumped from the JS reader by tools/dump-fixtures.mjs on the plans branch): every glyph (code, character, place,
//! baseline, size, advance), every segment, curve and path (pen, colour, dash, layer), every word and line, the sheet.
//! The reader's own character for a dead font (`u`) is compared too and its differences counted (pdf.js derives it in
//! ways the takeoff never uses: such a font reads by its glyphs).

use almosttakeoff_model::SetPages;
use almosttakeoff_setread::read_set;
use std::path::Path;

const SETS: &[&str] = &["sample-set", "sample-set-r90", "sample-set-r270", "sample-set-rev", "sample-set-noscale", "sample-set-tbscale", "arch-rcp", "layered", "rules-ducts", "rules-tags", "rules-sched", "rules-pens"];

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3 * (1.0 + b.abs().max(a.abs()) * 1e-3)
}

#[test]
fn pages_are_the_js_engines_page_objects() {
    let mut failures: Vec<String> = vec![];
    let mut report = vec![];
    for name in SETS {
        let js_path = root().join("tests/fixtures").join(format!("{name}.pages.json"));
        let Ok(js) = std::fs::read_to_string(&js_path) else { continue };
        let js = SetPages::from_json(&js).unwrap();
        let bytes = std::fs::read(root().join("tests/pdf").join(format!("{name}.pdf"))).unwrap();
        let set = read_set(&bytes, None).unwrap();
        let (mut glyphs, mut segs, mut words, mut u_off) = (0, 0, 0, 0);
        for jp in &js.pages {
            let Some(p) = set.pages.iter().find(|p| p.n == jp.n) else {
                failures.push(format!("{name} p{}: not read", jp.n));
                continue;
            };
            let at = format!("{name} p{}", p.n);
            let (a, b) = (&p.pg, &jp.pg);
            if a.view != b.view || a.rotate != b.rotate || a.user_view != b.user_view || a.shown != b.shown {
                failures.push(format!("{at}: frame {:?} {} {:?} vs JS {:?} {} {:?}", a.view, a.rotate, a.shown, b.view, b.rotate, b.shown));
            }
            if a.glyphs.len() != b.glyphs.len() {
                failures.push(format!("{at}: {} glyphs vs JS {}", a.glyphs.len(), b.glyphs.len()));
            }
            for (k, (g, h)) in a.glyphs.iter().zip(&b.glyphs).enumerate() {
                glyphs += 1;
                let fa = a.fonts.get(&g.f).map(|f| f.name.as_str());
                let fb = b.fonts.get(&h.f).map(|f| f.name.as_str());
                let same = g.c.as_ref().and_then(|v| v.as_f64()) == h.c.as_ref().and_then(|v| v.as_f64()) && g.ch == h.ch && fa == fb && near(g.x, h.x) && near(g.y, h.y) && near(g.dx, h.dx) && near(g.dy, h.dy) && near(g.size, h.size) && near(g.adv, h.adv) && g.sp == h.sp && g.inv == h.inv && g.oc == h.oc && g.key == h.key;
                if !same {
                    failures.push(format!("{at}: glyph {k} {g:?}\n   vs JS {h:?}"));
                    break;
                }
                if g.u != h.u {
                    u_off += 1;
                }
            }
            if a.segs.len() != b.segs.len() || a.curves.len() != b.curves.len() || a.paths.len() != b.paths.len() || a.images.len() != b.images.len() {
                failures.push(format!("{at}: segs/curves/paths/images {}/{}/{}/{} vs JS {}/{}/{}/{}", a.segs.len(), a.curves.len(), a.paths.len(), a.images.len(), b.segs.len(), b.curves.len(), b.paths.len(), b.images.len()));
            }
            for (k, (s, t)) in a.segs.iter().zip(&b.segs).enumerate() {
                segs += 1;
                if !(near(s.x1, t.x1) && near(s.y1, t.y1) && near(s.x2, t.x2) && near(s.y2, t.y2) && s.p == t.p) {
                    failures.push(format!("{at}: seg {k} {s:?} vs JS {t:?}"));
                    break;
                }
            }
            for (k, (c, d)) in a.curves.iter().zip(&b.curves).enumerate() {
                if !(c.q.iter().zip(d.q.iter()).all(|(x, y)| near(*x, *y)) && c.p == d.p) {
                    failures.push(format!("{at}: curve {k} {c:?} vs JS {d:?}"));
                    break;
                }
            }
            for (k, (q, r)) in a.paths.iter().zip(&b.paths).enumerate() {
                if !(q.s == r.s && q.n == r.n && q.c0 == r.c0 && q.nc == r.nc && q.closed == r.closed && q.paint == r.paint && near(q.w, r.w) && q.color == r.color && q.fill == r.fill && q.dash == r.dash && q.oc == r.oc) {
                    failures.push(format!("{at}: path {k} {q:?} vs JS {r:?}"));
                    break;
                }
            }
            for (k, (i, j)) in a.images.iter().zip(&b.images).enumerate() {
                if !(near(i.x0, j.x0) && near(i.y0, j.y0) && near(i.x1, j.x1) && near(i.y1, j.y1)) {
                    failures.push(format!("{at}: image {k} {i:?} vs JS {j:?}"));
                }
            }
            if p.words.len() != jp.words.len() || p.lines.len() != jp.lines.len() {
                failures.push(format!("{at}: {} words / {} lines vs JS {} / {}", p.words.len(), p.lines.len(), jp.words.len(), jp.lines.len()));
            }
            for (k, (w, v)) in p.words.iter().zip(&jp.words).enumerate() {
                words += 1;
                if !(w.t == v.t && near(w.x0, v.x0) && near(w.y0, v.y0) && near(w.x1, v.x1) && near(w.y1, v.y1) && w.ang == v.ang && near(w.a0, v.a0) && near(w.n, v.n) && w.gi == v.gi && w.unk == v.unk) {
                    failures.push(format!("{at}: word {k} {w:?}\n   vs JS {v:?}"));
                    break;
                }
            }
            for (k, (l, m)) in p.lines.iter().zip(&jp.lines).enumerate() {
                if !(l.t == m.t && l.words == m.words && near(l.cx, m.cx) && near(l.cy, m.cy)) {
                    failures.push(format!("{at}: line {k} {:?} {:?} vs JS {:?} {:?}", l.t, l.words, m.t, m.words));
                    break;
                }
            }
            let (s, t) = (&p.sheet, &jp.sheet);
            if s.number != t.number || s.title != t.title || s.kind != t.kind || s.discipline != t.discipline || s.views.len() != t.views.len() || s.title_box != t.title_box && !s.title_box.iter().zip(&t.title_box).all(|(x, y)| x.iter().zip(y).all(|(a, b)| near(*a, *b))) {
                failures.push(format!("{at}: sheet {} {:?} {} {:?} vs JS {} {:?} {} {:?}", s.number, s.title, s.kind, s.title_box, t.number, t.title, t.kind, t.title_box));
            }
            for (v, w) in s.views.iter().zip(&t.views) {
                if !(v.title == w.title && v.mark == w.mark && v.scale == w.scale && v.pt_per_ft == w.pt_per_ft && v.scale_from == w.scale_from && near(v.x0, w.x0) && near(v.y0, w.y0) && near(v.x1, w.x1) && near(v.y1, w.y1) && near(v.tx, w.tx) && near(v.ty, w.ty)) {
                    failures.push(format!("{at}: view {v:?}\n   vs JS {w:?}"));
                }
            }
            if p.sched_title != jp.sched_title {
                failures.push(format!("{at}: schedule title {} vs JS {}", p.sched_title, jp.sched_title));
            }
        }
        report.push(format!("{name}: {glyphs} glyphs, {segs} segments, {words} words compared; the reader's own character differs on {u_off} glyphs"));
    }
    for r in &report {
        println!("{r}");
    }
    assert!(failures.is_empty(), "{} differences from the JS engine's pages:\n{}", failures.len(), failures.join("\n"));
}
