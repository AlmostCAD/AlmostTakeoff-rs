//! The Rust reading against the JS engine's own (the oracle: tools/golden.mjs ran the JS reader on the made-up
//! fixtures and wrote tests/golden/<set>.json). Same sheet numbers and titles, same schedule cells, the same words in
//! the same order and places, segment counts within a small tolerance, the same fonts read the same way.
//!
//! The fixtures (made up: Demo Shop / Sample Project) are copied from the JS engine's test/fixtures/jdtakeoff into
//! tests/pdf.
//!
//! sample-set.dxf (tests/dxf) is a made-up DXF drawing of the same set: plotted as the JS engine plots it, then read.
//! Its paths' layers are compared by the drawing's layer names (the PDF's object numbers are the plot's own).
//!
//! raster-table.pdf plots its schedule's rules as pictures: they are read from the decoded pixels (raster.rs) as the
//! JS engine's rasterlines.js reads them.

use almosttakeoff_setread::read_set;
use serde_json::Value;

const SETS: &[&str] = &["sample-set.dxf", "sample-set", "sample-set-r90", "sample-set-r270", "sample-set-rev", "sample-set-noscale", "sample-set-tbscale", "glyph-set", "order-set", "raster-table", "layered", "arch-rcp", "rules-ducts", "rules-tags", "rules-sched", "rules-pens"];

fn golden(name: &str) -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden").join(format!("{name}.json"));
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn pdf(name: &str) -> Option<Vec<u8>> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let p = if name.ends_with(".dxf") { root.join("dxf").join(name) } else { root.join("pdf").join(format!("{name}.pdf")) };
    std::fs::read(p).ok()
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn every_fixture_reads_as_the_js_engine_reads_it() {
    let mut report = vec![];
    let mut failures = vec![];
    for name in SETS {
        let Some(bytes) = pdf(name) else {
            eprintln!("{name}: the fixture is not on this machine, skipped");
            continue;
        };
        let g = golden(name);
        let set = read_set(&bytes, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        let gp = g["pages"].as_array().unwrap();
        let dxf = name.ends_with(".dxf");
        let oc_of = |oc: Option<&str>| -> Option<String> { if dxf { Some(oc.and_then(|k| set.layers.get(k)).cloned().unwrap_or_default()) } else { oc.map(String::from) } };
        assert_eq!(set.pages.len(), gp.len(), "{name}: pages");
        let (mut words_same, mut words_all, mut seg_off, mut pos_off) = (0usize, 0usize, 0i64, 0usize);
        for (p, j) in set.pages.iter().zip(gp) {
            let at = format!("{name} p{}", p.n);
            // the sheet
            if p.sheet.number != s(&j["sheet"]["number"]) {
                failures.push(format!("{at}: number {:?} vs JS {:?}", p.sheet.number, s(&j["sheet"]["number"])));
            }
            if p.sheet.title != s(&j["sheet"]["title"]) {
                failures.push(format!("{at}: title {:?} vs JS {:?}", p.sheet.title, s(&j["sheet"]["title"])));
            }
            for k in ["numberFrom", "kindFrom"] {
                let mine = p.sheet.extra.get(k).and_then(Value::as_str).unwrap_or("");
                if mine != s(&j["sheet"][k]) {
                    failures.push(format!("{at}: {k} {mine:?} vs JS {:?}", s(&j["sheet"][k])));
                }
            }
            if p.sheet.kind != s(&j["sheet"]["kind"]) {
                failures.push(format!("{at}: kind {:?} vs JS {:?}", p.sheet.kind, s(&j["sheet"]["kind"])));
            }
            let jv = j["sheet"]["views"].as_array().unwrap();
            let views: Vec<(String, String, bool)> = p.sheet.views.iter().map(|v| (v.title.clone(), v.scale.clone(), v.from_dxf)).collect();
            let jviews: Vec<(String, String, bool)> = jv.iter().map(|v| (s(&v["title"]), s(&v["scale"]), v["fromDxf"].as_bool().unwrap_or(false))).collect();
            if views != jviews {
                failures.push(format!("{at}: views {views:?} vs JS {jviews:?}"));
            } else {
                for (v, w) in p.sheet.views.iter().zip(jv) {
                    let b = w["box"].as_array().unwrap();
                    let mine = [v.x0, v.y0, v.x1, v.y1];
                    if !(0..4).all(|k| close(mine[k], b[k].as_f64().unwrap_or(f64::NAN), 0.2)) {
                        failures.push(format!("{at}: view {:?} area {mine:?} vs JS {b:?}", v.title));
                    }
                }
            }
            // the frame
            let jview: Vec<f64> = j["view"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            if !(0..4).all(|k| close(p.pg.view[k], jview[k], 0.1)) || p.pg.rotate != j["rotate"].as_f64().unwrap_or(0.0) {
                failures.push(format!("{at}: shown view {:?} / {} vs JS {jview:?} / {}", p.pg.view, p.pg.rotate, j["rotate"]));
            }
            // the fonts and how each read
            let fonts: Vec<(String, String, usize)> = p.fonts.iter().filter(|f| f.glyphs > 0).map(|f| (f.name.clone(), f.mode.clone(), f.glyphs)).collect();
            let mut jfonts: Vec<(String, String, usize)> = j["fonts"].as_array().unwrap().iter().filter(|f| f["glyphs"].as_u64().unwrap_or(0) > 0).map(|f| (s(&f["name"]), s(&f["mode"]), f["glyphs"].as_u64().unwrap() as usize)).collect();
            let mut mine = fonts.clone();
            mine.sort();
            jfonts.sort();
            if mine != jfonts {
                failures.push(format!("{at}: fonts {mine:?} vs JS {jfonts:?}"));
            }
            // the words, in order and in place
            let jw = j["words"].as_array().unwrap();
            let mine_t: Vec<&str> = p.words.iter().map(|w| w.t.as_str()).collect();
            let js_t: Vec<String> = jw.iter().map(|w| s(&w["t"])).collect();
            words_all += js_t.len();
            words_same += mine_t.iter().zip(js_t.iter()).filter(|(a, b)| **a == b.as_str()).count();
            if mine_t != js_t.iter().map(String::as_str).collect::<Vec<_>>() {
                failures.push(format!("{at}: words differ\n  rust {mine_t:?}\n  js   {js_t:?}"));
            } else {
                for (w, jw) in p.words.iter().zip(jw) {
                    let b = [jw["x0"].as_f64().unwrap(), jw["y0"].as_f64().unwrap(), jw["x1"].as_f64().unwrap(), jw["y1"].as_f64().unwrap()];
                    if !(close(w.x0, b[0], 0.11) && close(w.y0, b[1], 0.11) && close(w.x1, b[2], 0.11) && close(w.y1, b[3], 0.11)) {
                        pos_off += 1;
                        if pos_off <= 5 {
                            failures.push(format!("{at}: word {:?} at {:?} vs JS {b:?}", w.t, [w.x0, w.y0, w.x1, w.y1]));
                        }
                    }
                }
            }
            let jl: Vec<String> = j["lines"].as_array().unwrap().iter().map(&s).collect();
            let ml: Vec<String> = p.lines.iter().map(|l| l.t.clone()).collect();
            if ml != jl {
                failures.push(format!("{at}: lines differ\n  rust {ml:?}\n  js   {jl:?}"));
            }
            // the linework: counts within 1% (and 2), the first segments and paths in place
            let c = &j["counts"];
            for (what, mine, js) in [("segs", p.pg.segs.len(), c["segs"].as_u64().unwrap()), ("curves", p.pg.curves.len(), c["curves"].as_u64().unwrap()), ("paths", p.pg.paths.len(), c["paths"].as_u64().unwrap()), ("glyphs", p.pg.glyphs.len(), c["glyphs"].as_u64().unwrap()), ("images", p.pg.images.len(), c["images"].as_u64().unwrap())] {
                let d = mine as i64 - js as i64;
                if what == "segs" {
                    seg_off += d.abs();
                }
                if d.unsigned_abs() as f64 > 2f64.max(0.01 * js as f64) {
                    failures.push(format!("{at}: {what} {mine} vs JS {js}"));
                }
            }
            for (k, js) in j["segs"].as_array().unwrap().iter().enumerate() {
                let Some(sg) = p.pg.segs.get(k) else { break };
                let q: Vec<f64> = js.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
                if !(close(sg.x1, q[0], 0.06) && close(sg.y1, q[1], 0.06) && close(sg.x2, q[2], 0.06) && close(sg.y2, q[3], 0.06)) {
                    failures.push(format!("{at}: seg {k} {:?} vs JS {q:?}", [sg.x1, sg.y1, sg.x2, sg.y2]));
                    break;
                }
            }
            for (k, js) in j["paths"].as_array().unwrap().iter().enumerate() {
                let Some(pa) = p.pg.paths.get(k) else { break };
                let same = pa.n as u64 == js["n"].as_u64().unwrap() && pa.nc as u64 == js["nc"].as_u64().unwrap() && pa.paint == s(&js["paint"]) && close(pa.w, js["w"].as_f64().unwrap(), 0.0011) && pa.color == s(&js["color"]) && pa.fill == s(&js["fill"]) && pa.dash == js["dash"].as_bool().unwrap() && pa.closed == js["closed"].as_bool().unwrap() && oc_of(pa.oc.as_deref()).as_deref() == js["oc"].as_str();
                if !same {
                    failures.push(format!("{at}: path {k} {pa:?} vs JS {js}"));
                    break;
                }
            }
            for (k, js) in j["glyphs"].as_array().unwrap().iter().enumerate() {
                let Some(gl) = p.pg.glyphs.get(k) else { break };
                let same = gl.c.as_ref().and_then(Value::as_u64) == js["c"].as_u64() && gl.ch == s(&js["ch"]) && close(gl.x, js["x"].as_f64().unwrap(), 0.06) && close(gl.y, js["y"].as_f64().unwrap(), 0.06) && close(gl.size, js["size"].as_f64().unwrap(), 0.06) && close(gl.adv, js["adv"].as_f64().unwrap(), 0.06);
                if !same {
                    failures.push(format!("{at}: glyph {k} {:?} {:?} at ({}, {}) vs JS {js}", gl.c, gl.ch, gl.x, gl.y));
                    break;
                }
            }
        }
        // the schedules: titles, kinds, columns and every row's cells
        let js_sched = g["schedules"].as_array().unwrap();
        if set.schedules.len() != js_sched.len() {
            failures.push(format!("{name}: {} schedules vs JS {}", set.schedules.len(), js_sched.len()));
        }
        let mut cells_same = 0;
        let mut cells_all = 0;
        for (sc, js) in set.schedules.iter().zip(js_sched) {
            let at = format!("{name} schedule {:?}", sc.title);
            if sc.title != s(&js["title"]) || sc.kind != s(&js["kind"]) || sc.page as u64 != js["page"].as_u64().unwrap() || sc.sheet != s(&js["sheet"]) {
                failures.push(format!("{at}: {} {} p{} {} vs JS {} {} p{} {}", sc.title, sc.kind, sc.page, sc.sheet, js["title"], js["kind"], js["page"], js["sheet"]));
            }
            let cols: Vec<(String, String, String)> = sc.columns.iter().map(|c| (c.header.clone(), c.key.clone(), c.ty.clone())).collect();
            let jcols: Vec<(String, String, String)> = js["columns"].as_array().unwrap().iter().map(|c| (s(&c["header"]), s(&c["key"]), s(&c["type"]))).collect();
            if cols != jcols {
                failures.push(format!("{at}: columns {cols:?} vs JS {jcols:?}"));
            }
            let jrows = js["rows"].as_array().unwrap();
            if sc.rows.len() != jrows.len() {
                failures.push(format!("{at}: {} rows vs JS {}", sc.rows.len(), jrows.len()));
            }
            for (r, jr) in sc.rows.iter().zip(jrows) {
                let jc: std::collections::BTreeMap<String, String> = jr["cells"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), s(v))).collect();
                cells_all += jc.len();
                cells_same += jc.iter().filter(|(k, v)| r.cells.get(*k) == Some(v)).count();
                if r.tag != s(&jr["tag"]) || r.cells != jc {
                    failures.push(format!("{at}: row {} {:?} vs JS {} {jc:?}", r.tag, r.cells, jr["tag"]));
                }
                let jf: Vec<String> = jr["flags"].as_array().unwrap().iter().map(&s).collect();
                if r.flags != jf {
                    failures.push(format!("{at}: row {} flags {:?} vs JS {jf:?}", r.tag, r.flags));
                }
            }
            let jn: Vec<String> = js["notes"].as_array().unwrap().iter().map(&s).collect();
            let mn: Vec<String> = sc.notes.iter().map(&s).collect();
            if mn != jn {
                failures.push(format!("{at}: notes {mn:?} vs JS {jn:?}"));
            }
        }
        report.push(format!("{name}: {} pages, {} words ({words_same} same, {pos_off} off in place), segs off by {seg_off}; {} schedules ({cells_same} of {cells_all} cells the same)", set.pages.len(), words_all, set.schedules.len()));
    }
    for r in &report {
        println!("{r}");
    }
    if !failures.is_empty() {
        panic!("{} differences from the JS engine:\n{}", failures.len(), failures.join("\n"));
    }
}

#[test]
fn a_turned_set_reads_the_same_sheets_upright() {
    let (Some(flat), Some(r90), Some(r270)) = (pdf("sample-set"), pdf("sample-set-r90"), pdf("sample-set-r270")) else { return };
    let a = read_set(&flat, None).unwrap();
    for b in [read_set(&r90, None).unwrap(), read_set(&r270, None).unwrap()] {
        for (p, q) in a.pages.iter().zip(&b.pages) {
            assert_eq!(p.sheet.number, q.sheet.number);
            assert_eq!(p.sheet.title, q.sheet.title);
            assert!(q.pg.rotate != 0.0, "the PDF page is turned");
            // every glyph inside the shown sheet, y up
            for g in &q.pg.glyphs {
                assert!(g.x >= q.pg.view[0] - 1.0 && g.x <= q.pg.view[2] + 1.0 && g.y >= q.pg.view[1] - 1.0 && g.y <= q.pg.view[3] + 1.0);
            }
        }
        assert_eq!(a.schedules.len(), b.schedules.len());
    }
}

#[test]
fn a_shifted_font_reads_by_the_shift_its_text_proves() {
    let Some(bytes) = pdf("order-set") else { return };
    let set = read_set(&bytes, None).unwrap();
    let p1 = &set.pages[0];
    assert_eq!(p1.sheet.number, "M101", "read again once the number font's order was told on page 2");
    let shifted: Vec<_> = p1.fonts.iter().filter(|f| f.extra.contains_key("order")).collect();
    assert!(shifted.iter().any(|f| f.extra["order"]["k"] == 1 && f.extra["order"]["by"] == "letters"));
    assert!(shifted.iter().any(|f| f.extra["order"]["k"] == -2));
}

#[test]
fn a_glyph_nothing_names_is_reported_not_invented() {
    let Some(bytes) = pdf("glyph-set") else { return };
    let set = read_set(&bytes, None).unwrap();
    let p = &set.pages[0];
    let unknown: Vec<_> = p.pg.glyphs.iter().filter(|g| g.ch == "\u{fffd}").collect();
    assert!(!unknown.is_empty(), "the set has a glyph past the standard order");
    assert!(unknown.iter().all(|g| g.key.is_some()), "each kept with its outline fingerprint for the review");
}
