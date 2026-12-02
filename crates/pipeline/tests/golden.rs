//! Every made-up fixture set read end to end in Rust from its PDF (tests/pdf, the reading layer's copies) - no JS page
//! dump in between - against the JS engine's readSet of the same PDF (tests/fixtures/<set>.golden.json and
//! .exports.json, written by tools/dump-fixtures.mjs): the sheet index and why a sheet had no plan read, the flags,
//! the takeoff schedules, the legend, and on every plan view the devices, tags, rooms, VAV boxes, size labels,
//! stretches, links and runs.
use almosttakeoff_pipeline::{read_pdf, SetResult};
use serde_json::Value;

const SETS: &[&str] = &["sample-set", "sample-set-r90", "sample-set-r270", "sample-set-rev", "sample-set-noscale", "sample-set-tbscale", "arch-rcp", "layered", "rules-ducts", "rules-tags", "rules-sched", "rules-pens"];

fn root() -> String {
    format!("{}/../..", env!("CARGO_MANIFEST_DIR"))
}
fn fixture(name: &str, kind: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{}/tests/fixtures/{name}.{kind}.json", root())).unwrap()).unwrap()
}
fn read(name: &str) -> SetResult {
    let bytes = std::fs::read(format!("{}/tests/pdf/{name}.pdf", root())).unwrap();
    read_pdf(&bytes, None).unwrap()
}
fn close(a: f64, b: &Value) -> bool {
    b.as_f64().is_some_and(|b| (a - b).abs() < 1e-6)
}
fn pt(a: [f64; 2], b: &Value) -> bool {
    close(a[0], &b[0]) && close(a[1], &b[1])
}
fn size_eq(a: &Option<almosttakeoff_model::Size>, b: &Value) -> bool {
    match a {
        None => b.is_null(),
        Some(z) => b["shape"].as_str() == Some(z.shape.as_str()) && close(z.w, &b["w"]) && close(z.d, &b["d"]),
    }
}

/// The air types' letters in the order the golden file writes them (JSON.stringify with one space a level: the
/// letters are the lines two spaces in between `"airTypes": {` and the line closing it).
fn air_type_order(name: &str) -> Vec<String> {
    let text = std::fs::read_to_string(format!("{}/tests/fixtures/{name}.golden.json", root())).unwrap();
    let mut out = vec![];
    let mut inside = false;
    for l in text.lines() {
        if l == " \"airTypes\": {" {
            inside = true;
            continue;
        }
        if inside {
            if l.starts_with(" }") {
                break;
            }
            if let Some(rest) = l.strip_prefix("  \"") {
                if let Some(end) = rest.find("\": ") {
                    out.push(serde_json::from_str::<String>(&format!("\"{}\"", &rest[..end])).unwrap());
                }
            }
        }
    }
    out
}

#[test]
fn the_sheet_index_flags_schedules_and_legend_are_the_js_engines() {
    for name in SETS {
        let r = read(name);
        let g = fixture(name, "golden");
        let x = fixture(name, "exports");
        let gs = g["sheets"].as_array().unwrap();
        assert_eq!(r.pages, gs.len(), "{name}: pages");
        assert_eq!(r.sheets.len(), gs.len(), "{name}: sheets");
        for (s, j) in r.sheets.iter().zip(gs) {
            assert_eq!(s.n as u64, j["n"].as_u64().unwrap());
            assert_eq!(s.sheet.number, j["number"].as_str().unwrap(), "{name} p{}: number", s.n);
            assert_eq!(s.sheet.title, j["title"].as_str().unwrap(), "{name} p{}: title", s.n);
            assert_eq!(s.sheet.kind, j["kind"].as_str().unwrap(), "{name} p{}: kind", s.n);
            let jv = j["views"].as_array().unwrap();
            assert_eq!(s.sheet.views.len(), jv.len(), "{name} p{}: views", s.n);
            for (v, k) in s.sheet.views.iter().zip(jv) {
                assert_eq!(v.title, k["title"].as_str().unwrap_or(""), "{name} p{}: view title", s.n);
                assert_eq!(v.scale, k["scale"].as_str().unwrap_or(""), "{name} p{}: view scale", s.n);
                assert_eq!(v.pt_per_ft, k["ptPerFt"].as_f64(), "{name} p{}: view scale", s.n);
            }
        }
        for (s, j) in r.sheets.iter().zip(x["sheets"].as_array().unwrap()) {
            assert_eq!(s.plan_why, j["planWhy"].as_str().unwrap(), "{name} p{}: why no plan was read", s.n);
            assert_eq!(s.turned.unwrap_or(0.0), j["turned"].as_f64().unwrap(), "{name} p{}: turned", s.n);
            assert!(close(s.w, &j["w"]) && close(s.h, &j["h"]), "{name} p{}: size", s.n);
            let f = &j["frame"];
            assert_eq!(s.frame.rotate, f["rotate"].as_f64().unwrap(), "{name} p{}: rotate", s.n);
            for k in 0..6 {
                assert!(close(s.frame.shown[k], &f["shown"][k]), "{name} p{}: shown frame {:?} vs {}", s.n, s.frame.shown, f["shown"]);
            }
            for k in 0..4 {
                assert!(close(s.frame.user_view[k], &f["userView"][k]), "{name} p{}: user view", s.n);
            }
        }
        let gf: Vec<&str> = g["flags"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(r.flags, gf, "{name}: flags");
        assert_eq!(r.takeoff_schedules, x["takeoffSchedules"], "{name}: the takeoff schedules");
        assert_eq!(r.vd_runouts, x["vdRunouts"].as_bool().unwrap(), "{name}: a damper in every runout");
        assert_eq!(r.spec.is_some(), !x["spec"].is_null(), "{name}: the duct spec");
        assert_eq!(r.legend.len(), g["legend"].as_array().unwrap().len(), "{name}: the legend's entries");
        // (in the order JS's object holds them: read off the golden's text, a parsed map sorts its keys)
        assert_eq!(r.air_types.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), air_type_order(name), "{name}: air types");
    }
}

#[test]
fn every_plan_views_devices_and_duct_runs_are_the_js_engines() {
    let (mut views, mut runs_seen) = (0, 0);
    for name in SETS {
        let r = read(name);
        let g = fixture(name, "golden");
        let gp = g["plans"].as_array().unwrap();
        assert_eq!(r.plans.len(), gp.len(), "{name}: plan views read");
        for (p, g) in r.plans.iter().zip(gp) {
            views += 1;
            let at = format!("{name} {} {}", p.sheet, p.view);
            assert_eq!(p.view, g["view"]["title"].as_str().unwrap(), "{at}: the view");
            assert_eq!(p.mark, g["view"]["mark"].as_str().unwrap_or(""), "{at}: the view's mark");
            assert_eq!(p.pt_per_ft, g["ptPerFt"].as_f64(), "{at}: scale");
            for k in 0..4 {
                assert!(close(p.region[k], &g["region"][k]), "{at}: region {:?} vs {}", p.region, g["region"]);
            }
            assert_eq!(p.duct_width, g["ductWidth"].as_f64(), "{at}: the duct pen");
            // the plan readers' finds
            let gd = g["devices"].as_array().unwrap();
            assert_eq!(p.devices.len(), gd.len(), "{at}: devices");
            for (d, j) in p.devices.iter().zip(gd) {
                assert!(close(d.cx, &j["cx"]) && close(d.cy, &j["cy"]), "{at}: device at");
                assert_eq!(d.letter.as_deref(), j["letter"].as_str(), "{at}: device type");
                assert_eq!(d.cfm, j["cfm"].as_f64(), "{at}: device cfm");
                assert_eq!(d.diag, j["diag"].as_str().unwrap(), "{at}: device symbol");
                assert_eq!(d.room.as_deref(), j["room"].as_str(), "{at}: device room");
            }
            let gt = g["tags"].as_array().unwrap();
            assert_eq!(p.tags.len(), gt.len(), "{at}: tags");
            for (t, j) in p.tags.iter().zip(gt) {
                assert_eq!(t.letter, j["letter"].as_str().unwrap(), "{at}: tag");
                assert_eq!(t.cfm, j["cfm"].as_f64(), "{at}: tag cfm");
                assert_eq!(t.typ as u64, j["typ"].as_u64().unwrap(), "{at}: tag TYP");
            }
            let gr = g["rooms"].as_array().unwrap();
            assert_eq!(p.rooms.iter().map(|r| (r.number.as_str(), r.name.as_str())).collect::<Vec<_>>(), gr.iter().map(|r| (r["number"].as_str().unwrap(), r["name"].as_str().unwrap())).collect::<Vec<_>>(), "{at}: rooms");
            let gl = g["labels"].as_array().unwrap();
            assert_eq!(p.labels.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), gl.iter().map(|l| l["text"].as_str().unwrap()).collect::<Vec<_>>(), "{at}: size labels");
            for (l, j) in p.labels.iter().zip(gl) {
                assert_eq!(l.at.is_some(), !j["at"].is_null(), "{at}: label {} leader", l.text);
                if let Some(a) = l.at {
                    assert!(pt(a, &j["at"]), "{at}: label {} leader end", l.text);
                }
            }
            let gs = g["stretches"].as_array().unwrap();
            assert_eq!(p.stretches.len(), gs.len(), "{at}: stretches");
            for (s, j) in p.stretches.iter().zip(gs) {
                assert!(pt(s.a, &j["a"]) && pt(s.b, &j["b"]), "{at}: {} ends", s.id);
                assert!(close(s.d_pt, &j["dPt"]), "{at}: {} width", s.id);
                assert!(size_eq(&s.size, &j["size"]), "{at}: {} size", s.id);
                assert_eq!(s.sys.as_deref(), j["sys"].as_str(), "{at}: {} system", s.id);
                assert_eq!(s.vav.as_deref(), j["vav"].as_str(), "{at}: {} VAV casing", s.id);
            }
            let gk = g["links"].as_array().unwrap();
            assert_eq!(p.links.iter().map(|l| l.kind.as_str()).collect::<Vec<_>>(), gk.iter().map(|l| l["kind"].as_str().unwrap()).collect::<Vec<_>>(), "{at}: links");
            for (l, j) in p.links.iter().zip(gk) {
                assert!(pt(l.at, &j["at"]), "{at}: {} link at", l.kind);
            }
            let grs = g["runs"].as_array().unwrap();
            assert_eq!(p.runs.len(), grs.len(), "{at}: runs");
            for (k, (r, j)) in p.runs.iter().zip(grs).enumerate() {
                runs_seen += 1;
                assert_eq!(r.stretches.iter().map(|&s| s as u64).collect::<Vec<_>>(), j["stretches"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect::<Vec<_>>(), "{at}: run {k}");
                assert_eq!(r.pts.len(), j["pts"].as_array().unwrap().len(), "{at}: run {k} points");
                for (a, b) in r.pts.iter().zip(j["pts"].as_array().unwrap()) {
                    assert!(pt(*a, b), "{at}: run {k} point");
                }
                for (a, b) in r.sizes.iter().zip(j["sizes"].as_array().unwrap()) {
                    assert!(size_eq(a, b), "{at}: run {k} size");
                }
                assert_eq!(r.start.as_ref().map(|l| l.kind.as_str()), j["start"]["kind"].as_str(), "{at}: run {k} start");
                assert_eq!(r.end.as_ref().map(|l| l.kind.as_str()), j["end"]["kind"].as_str(), "{at}: run {k} end");
                assert_eq!(r.fittings.iter().map(|f| f.kind.as_str()).collect::<Vec<_>>(), j["fittings"].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap()).collect::<Vec<_>>(), "{at}: run {k} fittings");
            }
            let gv = g["vavs"].as_array().unwrap();
            assert_eq!(p.vavs.len(), gv.len(), "{at}: VAV boxes");
            for (v, j) in p.vavs.iter().zip(gv) {
                assert_eq!(v.tag, j["tag"].as_str().unwrap());
                assert_eq!(v.bx.as_ref().map(|b| (b.x, b.y)), j["box"].as_object().map(|b| (b["x"].as_f64().unwrap(), b["y"].as_f64().unwrap())), "{at}: {} box", v.tag);
            }
            assert_eq!(p.symbols.len(), g["symbols"].as_array().unwrap().len(), "{at}: the legend's symbols");
            assert_eq!(p.marks.len(), g["marks"].as_array().unwrap().len(), "{at}: marks");
            assert_eq!(p.keyed.len(), g["keyed"].as_array().unwrap().len(), "{at}: keynote tags");
            assert_eq!(p.not_duct.len(), g["notDuct"].as_array().unwrap().len(), "{at}: not duct");
        }
    }
    assert!(views >= 6 && runs_seen >= 40, "the fixtures were read ({views} views, {runs_seen} runs)");
}
