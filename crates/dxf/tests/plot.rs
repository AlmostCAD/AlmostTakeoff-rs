//! The plot against the JS engine's (tools/golden.mjs wrote tests/golden/sample-set.dxf.plot.json from dxfpage.js on
//! the made-up drawing tests/dxf/sample-set.dxf): every sheet's size, every line and curve in the order drawn, every
//! pen, every text run with its place, size and layer, the viewports, and the PDF's layers in the order first drawn.

use almosttakeoff_dxf::{dxf_pages, dxf_text, parse_dxf, plot_dxf};
use serde_json::Value;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests")
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()
}

fn same(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 2e-6 * 1f64.max(y.abs()))
}

#[test]
fn the_drawing_plots_as_the_js_engine_plots_it() {
    let bytes = std::fs::read(root().join("dxf/sample-set.dxf")).expect("the made-up drawing");
    let g: Value = serde_json::from_str(&std::fs::read_to_string(root().join("golden/sample-set.dxf.plot.json")).unwrap()).unwrap();
    let d = parse_dxf(&dxf_text(&bytes).unwrap());
    let pages = dxf_pages(&d);
    let gp = g["pages"].as_array().unwrap();
    assert_eq!(pages.pages.len(), gp.len(), "sheets");
    assert_eq!(pages.weights, g["weights"].as_bool().unwrap(), "lines with weights of their own");
    let mut bad = vec![];
    for (pg, j) in pages.pages.iter().zip(gp) {
        let at = &pg.name;
        assert_eq!(pg.name, j["name"].as_str().unwrap());
        if !same(&pg.view, &nums(&j["view"])) {
            bad.push(format!("{at}: view {:?} vs JS {}", pg.view, j["view"]));
        }
        let js = j["segs"].as_array().unwrap();
        if pg.segs.len() != js.len() {
            bad.push(format!("{at}: {} lines vs JS {}", pg.segs.len(), js.len()));
        }
        for (k, (s, q)) in pg.segs.iter().zip(js).enumerate() {
            if !same(&[s.a[0], s.a[1], s.b[0], s.b[1], s.p as f64, s.k as f64], &nums(q)) {
                bad.push(format!("{at}: line {k} {s:?} vs JS {q}"));
                break;
            }
        }
        let jc = j["curves"].as_array().unwrap();
        if pg.curves.len() != jc.len() {
            bad.push(format!("{at}: {} curves vs JS {}", pg.curves.len(), jc.len()));
        }
        for (k, (c, q)) in pg.curves.iter().zip(jc).enumerate() {
            let mut v = c.q.to_vec();
            v.extend([c.p as f64, c.k as f64]);
            if !same(&v, &nums(q)) {
                bad.push(format!("{at}: curve {k} {c:?} vs JS {q}"));
                break;
            }
        }
        let jpa = j["paths"].as_array().unwrap();
        if pg.paths.len() != jpa.len() {
            bad.push(format!("{at}: {} paths vs JS {}", pg.paths.len(), jpa.len()));
        }
        for (k, (p, q)) in pg.paths.iter().zip(jpa).enumerate() {
            let dash = q["dash"].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>());
            let ok = p.s as u64 == q["s"].as_u64().unwrap() && p.n as u64 == q["n"].as_u64().unwrap() && p.c0 as u64 == q["c0"].as_u64().unwrap() && p.nc as u64 == q["nc"].as_u64().unwrap() && p.closed == q["closed"].as_bool().unwrap() && p.paint == q["paint"].as_str().unwrap() && same(&[p.w], &[q["w"].as_f64().unwrap()]) && p.color == q["color"].as_str().unwrap() && p.fill == q["fill"].as_str().unwrap() && p.dash == dash && p.oc == q["oc"].as_str().unwrap();
            if !ok {
                bad.push(format!("{at}: path {k} {p:?} vs JS {q}"));
                break;
            }
        }
        let jt = j["texts"].as_array().unwrap();
        let mine: Vec<&str> = pg.texts.iter().map(|t| t.s.as_str()).collect();
        let theirs: Vec<&str> = jt.iter().map(|t| t["s"].as_str().unwrap()).collect();
        if mine != theirs {
            bad.push(format!("{at}: text\n  rust {mine:?}\n  js   {theirs:?}"));
        } else {
            for (t, q) in pg.texts.iter().zip(jt) {
                let n = |k: &str| q[k].as_f64().unwrap();
                if !same(&[t.x, t.y, t.dx, t.dy, t.em, t.wf], &[n("x"), n("y"), n("dx"), n("dy"), n("em"), n("wf")]) || t.color != q["color"].as_str().unwrap() || t.oc != q["oc"].as_str().unwrap() {
                    bad.push(format!("{at}: text {:?} {t:?} vs JS {q}", t.s));
                    break;
                }
            }
        }
        let jv = j["viewports"].as_array().unwrap();
        if pg.viewports.len() != jv.len() {
            bad.push(format!("{at}: {} viewports vs JS {}", pg.viewports.len(), jv.len()));
        }
        for (v, q) in pg.viewports.iter().zip(jv) {
            if !same(&v.bx, &nums(&q["box"])) || !same(&[v.pt_per_ft], &[q["ptPerFt"].as_f64().unwrap()]) || v.model != q["model"].as_bool().unwrap() {
                bad.push(format!("{at}: viewport {v:?} vs JS {q}"));
            }
        }
    }
    let plot = plot_dxf(&d).unwrap();
    let layers: Vec<&str> = g["layers"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    if plot.layers != layers {
        bad.push(format!("layers {:?} vs JS {layers:?}", plot.layers));
    }
    assert!(bad.is_empty(), "{} differences from the JS plot:\n{}", bad.len(), bad.join("\n"));
    assert!(plot.bytes.starts_with(b"%PDF-"), "a PDF");
}
