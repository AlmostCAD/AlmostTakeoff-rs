//! The duct rules (ducts.js, notduct.js, endsymbols.js, keynotes.js, marks.js, ductgraph.js, vavbox.js) held to the JS
//! engine call by call: every call the JS engine made while its own unit tests ran on made-up geometry
//! (tests/fixtures/rules/*.json, tools/rule-cases.mjs) is made again here on the Rust port, and what it gives is
//! compared with what the JS engine gave.
#[path = "../../../tests/rule_cases_common.rs"]
mod common;

use almosttakeoff_ducts::endsymbols::{end_symbol, existing_across, round_risers, EndAt, EndSymbol, Riser};
use almosttakeoff_ducts::graph::{chain_runs, link_stretches, mark_vavs, offsets_of, Link, LinkOpts, Links, VavAt};
use almosttakeoff_ducts::keynotes::{keyed_tags, read_keynotes};
use almosttakeoff_ducts::marks::{dampers_in_runouts, read_marks};
use almosttakeoff_ducts::notduct::{cabinets_of, closed_box, instrument_of, liner_inside, lines_side_by_side, louver_outline, not_duct, one_side_dashed, pipe_label_of, pipe_text, tag_bars, tag_box_of, units_beside, PipeLabel, TextAt};
use almosttakeoff_ducts::vavbox::{controls_boxes_near, cut_casings, hung_boxes_near, place_vav_boxes, Controls, Place};
use almosttakeoff_ducts::{arrow_tip, label_leaders, label_stretches, leader_of_label, leave_out_units, on_leaders, pair_walls, pen_label_support, size_label, size_labels_of, stretches_of, walls_of, Label, Linework, PairOpts, SizedAt, Stretch, TraceOpts, UnitShape, UnitTag, Wall};
use almosttakeoff_geom::SegIndex;
use almosttakeoff_model::{Curve, Line, Page, Path, Seg, Word};
use almosttakeoff_plan::{Device, Vav};
use common::*;
use serde_json::{json, Value};
use std::collections::HashMap;

fn segs(v: &Value) -> Vec<Seg> {
    de_or(v)
}
/// JS stretches as the port holds them: a band's faces two at a time (a JS test may hand a band the pieces of a dashed
/// side as faces of its own), each wall known by its place (JS knows a wall by its object: the port by its index).
fn st_json(v: &Value) -> Value {
    let mut v = v.clone();
    if let Some(bands) = v.get_mut("bands").and_then(|b| b.as_array_mut()) {
        let mut out = vec![];
        for b in bands.iter() {
            let faces = b["faces"].as_array().cloned().unwrap_or_default();
            if faces.len() == 2 || faces.is_empty() {
                out.push(b.clone());
                continue;
            }
            for pair in faces.chunks(2) {
                let mut nb = b.clone();
                nb["faces"] = json!([pair[0], pair.get(1).unwrap_or(&pair[0])]);
                out.push(nb);
            }
        }
        *bands = out;
    }
    v
}
fn with_fi(mut st: Stretch, ids: &mut Vec<Wall>) -> Stretch {
    for b in st.bands.iter_mut() {
        for k in 0..2 {
            let w = &b.faces[k];
            let i = ids.iter().position(|x| x == w).unwrap_or_else(|| {
                ids.push(w.clone());
                ids.len() - 1
            });
            b.fi[k] = i;
        }
    }
    st
}
fn one(v: &Value) -> Stretch {
    with_fi(de(&st_json(v)), &mut vec![])
}
fn stretches(v: &Value) -> Vec<Stretch> {
    let mut ids = vec![];
    v.as_array().map(|a| a.iter().map(|s| with_fi(de(&st_json(s)), &mut ids)).collect()).unwrap_or_default()
}
/// JS lines carry their word objects: the words listed apart, each line pointing at its own.
fn lines_words(v: &Value) -> (Vec<Word>, Vec<Line>) {
    let mut words = vec![];
    let mut lines = vec![];
    for l in v.as_array().unwrap() {
        let mut o = l.as_object().unwrap().clone();
        let ws = o.remove("words").and_then(|w| w.as_array().cloned()).unwrap_or_default();
        let mut idx = vec![];
        for w in ws {
            idx.push(words.len());
            words.push(de::<Word>(&w));
        }
        let mut line: Line = de(&Value::Object(o));
        line.words = idx;
        lines.push(line);
    }
    (words, lines)
}
fn texts(v: &Value) -> Vec<TextAt> {
    v.as_array().unwrap().iter().map(|l| TextAt { t: l["t"].as_str().unwrap_or("").into(), cx: f(&l["cx"], 0.0), cy: f(&l["cy"], 0.0) }).collect()
}
fn unit_tags(v: &Value) -> Vec<UnitTag> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|l| UnitTag {
            t: l["t"].as_str().unwrap_or("").into(),
            cx: f(&l["cx"], 0.0),
            cy: f(&l["cy"], 0.0),
            size: f(&l["size"], 0.0),
            x0: f(&l["x0"], 0.0),
            y0: f(&l["y0"], 0.0),
            x1: f(&l["x1"], 0.0),
            y1: f(&l["y1"], 0.0),
            ang: f(&l["ang"], 0.0),
            ocr: l["ocr"].as_f64(),
            at: opt_pt(&l["at"]),
        })
        .collect()
}
/// JS VAV labels as the port's: the word they point at left out (the port keeps an index).
fn vav_labels(v: &Value) -> Vec<Vav> {
    v.as_array().map(|a| a.iter().map(|x| {
        let mut x = x.clone();
        x.as_object_mut().unwrap().remove("word");
        de(&x)
    }).collect()).unwrap_or_default()
}
/// JS paths as the port's: a dash pattern as whether it has one.
fn path_list(v: &Value) -> Vec<Path> {
    v.as_array().map(|a| a.iter().map(|x| {
        let mut x = x.clone();
        let d = x["dash"].clone();
        x["dash"] = json!(d.as_array().is_some_and(|a| !a.is_empty()) || d.as_bool() == Some(true));
        de(&x)
    }).collect()).unwrap_or_default()
}
fn ctrl(c: &Controls) -> Value {
    json!({ "c": c.c, "w": c.w, "h": c.h, "out": c.out, "cx": c.cx, "cy": c.cy, "mouth": c.mouth, "hung": c.hung })
}
fn place(p: &Place) -> Value {
    json!({ "tag": p.tag, "vi": p.vi, "si": p.si, "u": p.u, "at": p.at, "u0": p.u0, "u1": p.u1, "ends": p.ends, "controls": ctrl(&p.controls) })
}
fn place_of(v: &Value) -> Place {
    let c = &v["controls"];
    Place {
        tag: v["tag"].as_str().unwrap_or("").into(),
        vi: v["vi"].as_u64().unwrap_or(0) as usize,
        si: v["si"].as_u64().unwrap_or(0) as usize,
        u: f(&v["u"], 0.0),
        at: pt(&v["at"]),
        u0: f(&v["u0"], 0.0),
        u1: f(&v["u1"], 0.0),
        ends: [pt(&v["ends"][0]), pt(&v["ends"][1])],
        controls: Controls { c: de_or(&c["c"]), w: f(&c["w"], 0.0), h: f(&c["h"], 0.0), out: opt_pt(&c["out"]).unwrap_or_default(), cx: f(&c["cx"], 0.0), cy: f(&c["cy"], 0.0), mouth: opt_pt(&c["mouth"]).unwrap_or_default(), hung: c["hung"].as_bool().unwrap_or(false) },
    }
}
/// A JS SegIndex handed in is built over the segs handed beside it.
fn same_segs(a: &[Seg], b: &Value) -> bool {
    let b: Vec<Seg> = de_or(b);
    a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.x1 == y.x1 && x.y1 == y.y1 && x.x2 == y.x2 && x.y2 == y.y2)
}
fn seg_set(all: &[Seg], idx: impl IntoIterator<Item = usize>) -> Value {
    let mut v: Vec<Value> = idx.into_iter().map(|i| json!([all[i].x1, all[i].y1, all[i].x2, all[i].y2])).collect();
    v.sort_by(|a, b| a.to_string().cmp(&b.to_string()));
    Value::Array(v)
}
fn js_seg_set(v: &Value) -> Value {
    let mut out: Vec<Value> = v.as_array().unwrap().iter().map(|g| json!([g["x1"], g["y1"], g["x2"], g["y2"]])).collect();
    out.sort_by(|a, b| a.to_string().cmp(&b.to_string()));
    Value::Array(out)
}
/// A JS link as the port reads one: the ends a JS test may name by stretch and end only, the flags JS leaves out when
/// false, a shoe's flare.
fn link_json(l: &Value) -> Value {
    let mut l = l.clone();
    for k in ["from", "to"] {
        if let Some(e) = l.get_mut(k).and_then(|e| e.as_object_mut()) {
            for (f, d) in [("w", json!("a")), ("p", json!([0.0, 0.0])), ("out", json!([0.0, 0.0])), ("d", json!(0.0))] {
                e.entry(f).or_insert(d);
            }
        }
    }
    if let Some(o) = l.as_object_mut() {
        if let Some(fl) = o.get("shoe").and_then(|s| s.get("flare")).cloned() {
            o.insert("shoe".into(), fl);
        }
        o.entry("at").or_insert(json!([0.0, 0.0]));
    }
    l
}
fn link_list(v: &Value) -> Vec<Link> {
    v.as_array().map(|a| a.iter().map(|l| de(&link_json(l))).collect()).unwrap_or_default()
}
/// A JS links list as the Rust port's Links: each link owns the ends it names.
fn links_of(v: &Value) -> Links {
    let arena: Vec<Link> = link_list(v);
    let mut taken = HashMap::new();
    for (i, l) in arena.iter().enumerate() {
        taken.entry((l.from.s, l.from.w)).or_insert(i);
        if let Some(t) = &l.to {
            taken.entry((t.s, t.w)).or_insert(i);
        }
    }
    Links { order: (0..arena.len()).collect(), arena, taken, ..Default::default() }
}

/// A seg predicate the JS test handed in, as what it gave on each seg (eval: [bool]), or every seg when not recorded.
fn thin_of(c: &Case, segs: &[Seg]) -> Option<Vec<Seg>> {
    match c.ev["thin"].as_array() {
        Some(a) => Some(segs.iter().zip(a).filter(|(_, t)| t.as_bool() == Some(true)).map(|(g, _)| g.clone()).collect()),
        None if c.fns => None,
        None => Some(segs.to_vec()),
    }
}
/// An equipment-tag test the JS test handed in, as what it gave on each line's text.
fn equip_of(c: &Case, lines: &Value) -> Option<HashMap<String, bool>> {
    match c.ev["equip"].as_array() {
        Some(a) => Some(lines.as_array().unwrap().iter().zip(a).map(|(l, e)| (l["t"].as_str().unwrap_or("").to_string(), e.as_bool() == Some(true))).collect()),
        None if c.fns => None,
        None => Some(HashMap::new()),
    }
}

#[test]
fn every_duct_rule_call_gives_what_the_js_engine_gave() {
    let mut t = Tally::default();
    let du = cases("ducts");
    let nd = cases("notduct");
    let es = cases("endsymbols");
    let kn = cases("keynotes");
    let mk = cases("marks");
    let dg = cases("ductgraph");
    let vb = cases("vavbox");
    let st_skip: &[&str] = &["bands", "id", "flags", "li", "label"];

    // ---- ducts.js
    go(&mut t, &du, "sizeLabel", &[], |c| {
        let l = size_label(c.args[0].as_str()?);
        Some((l.map(|l| json!({ "shape": l.shape, "w": l.w, "d": l.d, "sys": l.sys, "mat": l.mat, "wall": l.wall, "deck": l.deck, "service": l.service, "existing": l.existing })).unwrap_or(Value::Null), c.out.clone()))
    });
    go(&mut t, &du, "wallsOf", &[], |c| {
        let o = &c.args.get(1).cloned().unwrap_or(Value::Null);
        let w = walls_of(&segs(&c.args[0]), f(&o["minLen"], 1.2), f(&o["rhoTol"], 0.35), f(&o["gap"], 1.0));
        Some((json(&w), c.out.clone()))
    });
    go(&mut t, &du, "pairWalls", &["fi", "ri"], |c| {
        let walls: Vec<Wall> = de(&c.args[0]);
        let o = &c.args[1];
        // (JS takes the rung lines whole, the walls by default; the port the walls and lines beside them)
        let rung: Vec<Wall> = de_or(&o["rungWalls"]);
        let extra: Vec<Wall> = if o["rungWalls"].is_null() {
            vec![]
        } else if rung.len() >= walls.len() && rung[..walls.len()] == walls[..] {
            rung[walls.len()..].to_vec()
        } else {
            return None;
        };
        let inner: Vec<Wall> = de_or(&o["inner"]);
        let sg = segs(&o["segs"]);
        let b = pair_walls(&walls, &PairOpts { min_pt: f(&o["minPt"], 0.0), max_pt: f(&o["maxPt"], f64::INFINITY), min_overlap: f(&o["minOverlap"], 4.0), rung_extra: &extra, inner: &inner, segs: &sg });
        Some((json(&b), c.out.clone()))
    });
    go(&mut t, &du, "stretchesOf", st_skip, |c| {
        let bands: Vec<almosttakeoff_ducts::Band> = de(&c.args[0]);
        let o = &c.args[1];
        let sg = segs(&o["segs"]);
        let ix = SegIndex::new(&sg);
        let lw = Linework::new(&sg, &ix);
        let s = stretches_of(&bands, o["ptPerFt"].as_f64(), if o["segs"].is_null() { None } else { Some(&lw) });
        Some((json(&s), c.out.clone()))
    });
    go(&mut t, &du, "labelStretches", &["bands"], |c| {
        let labels: Vec<Label> = de(&c.args[1]);
        let s = label_stretches(stretches(&c.args[0]), &labels, c.args[2]["ptPerFt"].as_f64());
        Some((json(&s), c.out.clone()))
    });
    go(&mut t, &du, "sizeLabelsOf", &["words", "line"], |c| {
        let (words, lines) = lines_words(&c.args[0]);
        let o = c.args.get(1).cloned().unwrap_or(Value::Null);
        let sg = segs(&o["segs"]);
        let thin = thin_of(c, &sg)?;
        let ix = SegIndex::new(&sg);
        let lw = Linework::new(&sg, &ix);
        let r = size_labels_of(&lines, &words, o["region"].as_array().map(|_| rect(&o["region"])), if o["segs"].is_null() { None } else { Some(&lw) }, &|g| thin.contains(g));
        Some((json(&r), c.out.clone()))
    });
    go(&mut t, &du, "leaderOfLabel", &[], |c| {
        let sg = segs(&c.args[1]);
        let thin = thin_of(c, &sg)?;
        let ix = SegIndex::new(&sg);
        let lw = Linework::new(&sg, &ix);
        let o = c.args.get(4).cloned().unwrap_or(Value::Null);
        let d = TraceOpts::default();
        let to = TraceOpts { pad: f(&o["pad"], d.pad), max_hops: o["maxHops"].as_u64().map(|v| v as usize).unwrap_or(d.max_hops), min_len: f(&o["minLen"], d.min_len), ang: f(&o["ang"], 0.0), all: o["all"].as_bool().unwrap_or(false), ring: o["ring"].as_bool().unwrap_or(false), bend: o["bend"].as_bool().unwrap_or(false) };
        Some((json(&leader_of_label(rect(&c.args[0]), &lw, &|g| thin.contains(g), &to)), c.out.clone()))
    });
    go(&mut t, &du, "arrowTip", &[], |c| {
        let sg = segs(&c.args[2]);
        let ix = SegIndex::new(&sg);
        let lw = Linework::new(&sg, &ix);
        let o = c.args.get(4).cloned().unwrap_or(Value::Null);
        Some((json(&arrow_tip(pt(&c.args[0]), pt(&c.args[1]), &lw, f(&o["len"], 12.0), f(&o["half"], 4.0))), c.out.clone()))
    });
    go(&mut t, &du, "labelLeaders", &[], |c| {
        let (_, lines) = lines_words(&c.args[0]);
        let sg = segs(&c.args[1]);
        let ix = SegIndex::new(&sg);
        let lw = Linework::new(&sg, &ix);
        let r = c.args.get(3).filter(|v| v.is_array()).map(rect);
        Some((seg_set(&sg, label_leaders(&lines, &lw, r)), js_seg_set(&c.out)))
    });
    go(&mut t, &du, "onLeaders", &[], |c| {
        let st: Stretch = one(&c.args[0]);
        let sg = segs(&c.args[1]);
        let refs: Vec<&Seg> = sg.iter().collect();
        let o = c.args.get(2).cloned().unwrap_or(Value::Null);
        Some((json!(on_leaders(&st, &refs, f(&o["tol"], 1.5), f(&o["share"], 0.6), o["unlabeled"].as_bool().unwrap_or(false))), c.out.clone()))
    });
    go(&mut t, &du, "penLabelSupport", &[], |c| {
        let labels: Vec<SizedAt> = c.args[1].as_array().unwrap().iter().map(|l| SizedAt { cx: f(&l["cx"], 0.0), cy: f(&l["cy"], 0.0), w: f(&l["w"], 0.0), d: f(&l["d"], 0.0) }).collect();
        Some((json!(pen_label_support(&segs(&c.args[0]), &labels, f(&c.args[2], 9.0))), c.out.clone()))
    });
    go(&mut t, &du, "leaveOutUnits", &["bands"], |c| {
        let mut found = vec![];
        let mut shapes: Vec<UnitShape> = vec![];
        let kept = leave_out_units(stretches(&c.args[0]), &unit_tags(&c.args[1]), f(&c.args[2], 9.0), &mut found, &mut shapes);
        let mut mine = json!({ "kept": kept });
        let mut theirs = json!({ "kept": c.out });
        if let Some(a) = &c.after {
            if a.len() > 3 && !a[3].is_null() {
                mine["found"] = json!(found);
                theirs["found"] = a[3].clone();
            }
            if a.len() > 4 && !a[4].is_null() {
                mine["shapes"] = json(&shapes);
                theirs["shapes"] = a[4].clone();
            }
        }
        Some((mine, theirs))
    });

    go(&mut t, &du, "ductSegs", &[], |c| {
        let pg: almosttakeoff_model::Pg = de(&c.args[0]);
        let r = almosttakeoff_ducts::duct_segs(&pg, if c.args[1].is_array() { rect(&c.args[1]) } else { pg.view });
        Some((json!({ "segs": r.segs, "width": r.width, "cands": r.cands }), c.out.clone()))
    });

    // ---- notduct.js
    go(&mut t, &nd, "pipeText", &[], |c| Some((json!(pipe_text(c.args[0].as_str()?)), c.out.clone())));
    go(&mut t, &nd, "linesSideBySide", &[], |c| Some((json!(lines_side_by_side(&one(&c.args[0]))), c.out.clone())));
    go(&mut t, &nd, "oneSideDashed", &[], |c| Some((json!(one_side_dashed(&one(&c.args[0]))), c.out.clone())));
    go(&mut t, &nd, "closedBox", &[], |c| Some((json!(closed_box(&one(&c.args[0]))), c.out.clone())));
    go(&mut t, &nd, "louverOutline", &[], |c| {
        let at: Vec<[f64; 2]> = c.args[1].as_array().unwrap().iter().map(pt).collect();
        Some((json!(louver_outline(&one(&c.args[0]), &at)), c.out.clone()))
    });
    go(&mut t, &nd, "linerInside", &[], |c| {
        let st: Stretch = one(&c.args[0]);
        let mut all = stretches(&c.args[1]);
        let si = match all.iter().position(|x| x.a == st.a && x.b == st.b && x.d_pt == st.d_pt && x.bands.len() == st.bands.len()) {
            Some(i) => i,
            None => {
                all.push(st);
                all.len() - 1
            }
        };
        Some((json!(liner_inside(si, &all)), c.out.clone()))
    });
    go(&mut t, &nd, "tagBoxOf", &[], |c| {
        let eq = equip_of(c, &c.args[1])?;
        Some((json!(tag_box_of(&one(&c.args[0]), &texts(&c.args[1]), f(&c.args[2], 9.0), &|t| eq.get(t).copied().unwrap_or(false))), c.out.clone()))
    });
    go(&mut t, &nd, "pipeLabelOf", &[], |c| {
        let labels: Vec<PipeLabel> = c.args[1].as_array().unwrap().iter().map(|x| PipeLabel { t: x["l"]["t"].as_str().unwrap_or("").into(), cx: f(&x["l"]["cx"], 0.0), cy: f(&x["l"]["cy"], 0.0), size: f(&x["l"]["size"], 0.0), at: opt_pt(&x["at"]) }).collect();
        Some((json!(pipe_label_of(&one(&c.args[0]), &labels, f(c.args.get(2).unwrap_or(&Value::Null), 9.0))), c.out.clone()))
    });
    go(&mut t, &nd, "instrumentOf", &[], |c| {
        let inst: Vec<(String, Option<[f64; 2]>)> = c.args[1].as_array().unwrap().iter().map(|x| (x["l"]["t"].as_str().unwrap_or("").to_string(), opt_pt(&x["at"]))).collect();
        Some((json!(instrument_of(&one(&c.args[0]), &inst, f(&c.args[2], 9.0))), c.out.clone()))
    });
    go(&mut t, &nd, "unitsBeside", &["bands"], |c| {
        let mut found = vec![];
        let mut shapes: Vec<UnitShape> = vec![];
        let kept = units_beside(stretches(&c.args[0]), &unit_tags(&c.args[1]), f(&c.args[2], 9.0), &mut found, &mut shapes);
        let mut mine = json!({ "kept": kept });
        let mut theirs = json!({ "kept": c.out });
        if let Some(a) = &c.after {
            if a.len() > 3 && !a[3].is_null() {
                mine["found"] = json!(found);
                theirs["found"] = a[3].clone();
            }
            if a.len() > 4 && !a[4].is_null() {
                mine["shapes"] = json(&shapes);
                theirs["shapes"] = a[4].clone();
            }
        }
        Some((mine, theirs))
    });
    go(&mut t, &nd, "cabinetsOf", &[], |c| {
        let st = stretches(&c.args[0]);
        let links: Vec<Link> = link_list(&c.args[1]);
        let refs: Vec<&Link> = links.iter().collect();
        let out = cabinets_of(&st, &refs, f(&c.args[2], 9.0));
        Some((json!(out), c.out.clone()))
    });
    go(&mut t, &nd, "notDuct", &["bands"], |c| {
        let o = &c.args[1];
        let eq = equip_of(c, &o["lines"])?;
        let pl: Vec<PipeLabel> = o["pipeLbls"].as_array().map(|a| a.iter().map(|x| PipeLabel { t: x["l"]["t"].as_str().unwrap_or("").into(), cx: f(&x["l"]["cx"], 0.0), cy: f(&x["l"]["cy"], 0.0), size: f(&x["l"]["size"], 0.0), at: opt_pt(&x["at"]) }).collect()).unwrap_or_default();
        let il: Vec<(String, Option<[f64; 2]>)> = o["instLbls"].as_array().map(|a| a.iter().map(|x| (x["l"]["t"].as_str().unwrap_or("").to_string(), opt_pt(&x["at"]))).collect()).unwrap_or_default();
        let lines = o["lines"].as_array().map(|_| texts(&o["lines"])).unwrap_or_default();
        let walls: Option<Vec<Wall>> = if o["walls"].is_null() { None } else { Some(de(&o["walls"])) };
        // (with the view's walls handed in, a face is known by its place among them)
        let mut ids = walls.clone().unwrap_or_default();
        let st: Vec<Stretch> = c.args[0].as_array().unwrap().iter().map(|s| with_fi(de(&st_json(s)), &mut ids)).collect();
        // (a face that is none of the walls handed in: the port knows a face only as one of them)
        if walls.as_ref().is_some_and(|w| ids.len() > w.len()) {
            return None;
        }
        let (keep, out) = not_duct(st, &pl, &il, &lines, f(&o["ptPerFt"], 9.0), &|t| eq.get(t).copied().unwrap_or(false), walls.as_deref());
        Some((json!({ "keep": keep, "out": out }), c.out.clone()))
    });
    go(&mut t, &nd, "tagBars", &[], |c| {
        let (_, lines) = lines_words(&c.args[0]);
        let refs: Vec<&Line> = lines.iter().collect();
        let sg = segs(&c.args[1]);
        Some((seg_set(&sg, tag_bars(&refs, &sg)), js_seg_set(&c.out)))
    });

    // ---- endsymbols.js
    let end_of = |v: &Value| EndAt { p: pt(&v["p"]), out: pt(&v["out"]), d: f(&v["d"], 0.0) };
    go(&mut t, &es, "endSymbol", &[], |c| {
        let ctx = &c.args[1];
        let sg = segs(&ctx["segs"]);
        let ix = SegIndex::new(&sg);
        let paths: Vec<Path> = path_list(&ctx["paths"]);
        let lw = if ctx["paths"].is_null() { Linework::new(&sg, &ix) } else { Linework::with_paths(&sg, &ix, &paths) };
        let o = c.args.get(2).cloned().unwrap_or(Value::Null);
        let r: Option<EndSymbol> = end_symbol(&end_of(&c.args[0]), &lw, f(&o["ductPen"], 1.2));
        Some((json(&r), c.out.clone()))
    });
    go(&mut t, &es, "existingAcross", &[], |c| {
        let ctx = &c.args[1];
        let sg = segs(&ctx["segs"]);
        let ix = SegIndex::new(&sg);
        let paths: Vec<Path> = path_list(&ctx["paths"]);
        let lw = if ctx["paths"].is_null() { Linework::new(&sg, &ix) } else { Linework::with_paths(&sg, &ix, &paths) };
        let o = c.args.get(2).cloned().unwrap_or(Value::Null);
        Some((json!(existing_across(&end_of(&c.args[0]), &lw, f(&o["ductPen"], 1.2), f(&o["ptPerFt"], 9.0))), c.out.clone()))
    });
    go(&mut t, &es, "roundRisers", &[], |c| {
        let ctx = &c.args[0];
        let sg = segs(&ctx["segs"]);
        let ix = SegIndex::new(&sg);
        let paths: Vec<Path> = path_list(&ctx["paths"]);
        let lw = if ctx["paths"].is_null() { Linework::new(&sg, &ix) } else { Linework::with_paths(&sg, &ix, &paths) };
        let o = c.args.get(2).cloned().unwrap_or(Value::Null);
        let r: Vec<Riser> = round_risers(&lw, rect(&c.args[1]), f(&o["ductPen"], 1.2));
        Some((json(&r), c.out.clone()))
    });

    // ---- keynotes.js
    go(&mut t, &kn, "readKeynotes", &[], |c| {
        let (_, lines) = lines_words(&c.args[0]);
        let mut m: Vec<(usize, String)> = read_keynotes(&lines).into_iter().collect();
        m.sort();
        let mut theirs: Vec<(usize, String)> = c.out.as_array().unwrap().iter().map(|p| (p[0].as_u64().unwrap() as usize, p[1].as_str().unwrap().to_string())).collect();
        theirs.sort();
        Some((json!(m), json!(theirs)))
    });
    go(&mut t, &kn, "keyedTags", &[], |c| {
        let (_, lines) = lines_words(&c.args[0]);
        let ctx = &c.args[1];
        let sg = segs(&ctx["segs"]);
        let ix = SegIndex::new(&sg);
        let paths: Vec<Path> = path_list(&ctx["paths"]);
        let curves: Vec<Curve> = de_or(&ctx["curves"]);
        Some((json(&keyed_tags(&lines, &sg, &ix, &paths, &curves, rect(&c.args[2]))), c.out.clone()))
    });

    // ---- marks.js
    go(&mut t, &mk, "dampersInRunouts", &[], |c| {
        let texts: Vec<String> = de(&c.args[0]);
        Some((json!(dampers_in_runouts(&texts)), c.out.clone()))
    });
    go(&mut t, &mk, "readMarks", &[], |c| {
        let mut p = c.args[0].clone();
        let (words, lines) = lines_words(&p["lines"]);
        // (the page's own words: the lines' words are the same objects)
        let all_words: Vec<Word> = de_or(&p["words"]);
        let lines: Vec<Line> = lines
            .into_iter()
            .map(|mut l| {
                l.words = l.words.iter().filter_map(|&i| all_words.iter().position(|w| *w == words[i])).collect();
                l
            })
            .collect();
        p["lines"] = json!([]);
        let mut page: Page = de(&p);
        page.lines = lines;
        let plan = &c.args[1];
        let region = if plan["region"].is_array() { rect(&plan["region"]) } else { page.pg.view };
        // (a plan that kept no lines: the page's drawn lines about its region, as JS takes then)
        let sg = if plan["segs"].is_null() {
            let pad = 30.0;
            almosttakeoff_geom::drawn_segs(&page.pg).into_iter().filter(|g| g.x1.max(g.x2) >= region[0] - pad && g.x1.min(g.x2) <= region[2] + pad && g.y1.max(g.y2) >= region[1] - pad && g.y1.min(g.y2) <= region[3] + pad).collect()
        } else {
            segs(&plan["segs"])
        };
        let o = &c.args[2];
        let st = stretches(&o["stretches"]);
        let r = read_marks(&page, &sg, region, f(&o["ptPerFt"], 0.0), &st);
        Some((json(&r), c.out.clone()))
    });

    // ---- ductgraph.js
    go(&mut t, &dg, "linkStretches", &["bands", "flags", "id"], |c| {
        let mut st = stretches(&c.args[0]);
        let o = &c.args[1];
        let devices: Vec<Device> = de_or(&o["devices"]);
        let vavs: Vec<VavAt> = de_or(&o["vavs"]);
        let mut boxless: Vec<Vav> = vav_labels(&o["boxless"]);
        let inlets: HashMap<String, Option<f64>> = o["vavInlets"].as_array().map(|a| a.iter().map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_f64())).collect()).unwrap_or_default();
        let symbols: HashMap<(usize, char), EndSymbol> = o["symbols"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|p| {
                        let k = p[0].as_str().unwrap();
                        let (s, w) = k.split_at(k.len() - 1);
                        ((s.parse().unwrap(), w.chars().next().unwrap()), de(&p[1]))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let risers: Vec<Riser> = de_or(&o["risers"]);
        let sg = segs(&o["segs"]);
        let ix = SegIndex::new(&sg);
        let duct = Linework::new(&sg, &ix);
        let lsg = segs(&o["lines"]["segs"]);
        let lix = SegIndex::new(&lsg);
        let lpaths: Vec<Path> = path_list(&o["lines"]["paths"]);
        let lines = if o["lines"]["paths"].is_null() { Linework::new(&lsg, &lix) } else { Linework::with_paths(&lsg, &lix, &lpaths) };
        let crop = o["crop"].as_array().map(|a| [a[0].as_f64(), a[1].as_f64(), a[2].as_f64(), a[3].as_f64()]).unwrap_or([None; 4]);
        let links = link_stretches(
            &mut st,
            LinkOpts { devices: &devices, vavs: &vavs, boxless: &mut boxless, vav_inlets: &inlets, duct: if o["segs"].is_null() { None } else { Some(&duct) }, pt_per_ft: f(&o["ptPerFt"], 9.0), symbols: &symbols, lines: if o["lines"].is_null() { None } else { Some(&lines) }, risers: &risers, crop },
        );
        for &s in &links.cleared {
            st[s].vav = None;
        }
        let ls: Vec<&Link> = links.links();
        let mut mine = json!({ "links": ls });
        let mut theirs = json!({ "links": c.out["links"] });
        if let Some(a) = &c.after {
            mine["stretches"] = json(&st);
            theirs["stretches"] = a[0].clone();
        }
        Some((mine, theirs))
    });
    go(&mut t, &dg, "chainRuns", &["parts", "trimmed"], |c| {
        let st = stretches(&c.args[0]);
        let links = links_of(&c.args[1]);
        Some((json(&chain_runs(&st, &links)), c.out.clone()))
    });
    go(&mut t, &dg, "offsetsOf", &[], |c| {
        let st = stretches(&c.args[0]);
        let sg = segs(&c.args[2]);
        let ix = SegIndex::new(&sg);
        let lw = Linework::new(&sg, &ix);
        let r = offsets_of(&st, if c.args[2].is_null() { None } else { Some(&lw) });
        let mine: Vec<Value> = r.iter().map(|o| json!({ "a": { "s": o.a.0, "w": o.a.1.to_string() }, "b": { "s": o.b.0, "w": o.b.1.to_string() }, "inner": o.inner })).collect();
        Some((json!(mine), c.out.clone()))
    });
    go(&mut t, &dg, "markVavs", &["bands", "word"], |c| {
        let mut st = stretches(&c.args[0]);
        let mut vavs: Vec<Vav> = vav_labels(&c.args[1]);
        let o = c.args.get(2).cloned().unwrap_or(Value::Null);
        let inlets: HashMap<String, Option<f64>> = o["inlets"].as_array().map(|a| a.iter().map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_f64())).collect()).unwrap_or_default();
        let hot: HashMap<String, f64> = o["hot"].as_array().map(|a| a.iter().map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_f64().unwrap())).collect()).unwrap_or_default();
        mark_vavs(&mut st, &mut vavs, f(&o["ptPerFt"], 9.0), &inlets, &hot);
        let a = c.after.clone().unwrap_or_else(|| c.args.clone());
        Some((json!({ "stretches": st, "vavs": vavs }), json!({ "stretches": a[0], "vavs": a[1] })))
    });

    // ---- vavbox.js
    go(&mut t, &vb, "placeVavBoxes", &[], |c| {
        let st = stretches(&c.args[0]);
        let vavs: Vec<Vav> = vav_labels(&c.args[1]);
        let o = &c.args[2];
        let sg = segs(&o["segs"]);
        let thin = thin_of(c, &sg)?;
        let ix = SegIndex::new(&sg);
        let lw = Linework::new(&sg, &ix);
        let dsg = segs(&o["ductSegs"]);
        let dix = SegIndex::new(&dsg);
        let dlw = Linework::new(&dsg, &dix);
        let r = place_vav_boxes(&st, &vavs, &lw, &|g| thin.contains(g), Some(&dlw), f(&o["ptPerFt"], 9.0), f(&o["reach"], 10.0));
        Some((json!(r.iter().map(place).collect::<Vec<_>>()), c.out.clone()))
    });
    go(&mut t, &vb, "hungBoxesNear", &[], |c| {
        let sg = segs(&c.args[2]);
        let ix = SegIndex::new(&sg);
        let o = c.args.get(4).cloned().unwrap_or(Value::Null);
        let r = hung_boxes_near(f(&c.args[0], 0.0), f(&c.args[1], 0.0), &sg, &ix, f(&o["ptPerFt"], 9.0), f(&o["reach"], 4.0));
        let mine: Vec<Value> = r.iter().map(|h| json!({ "cx": h.cx, "cy": h.cy, "d": h.d, "h": h.h, "w": h.w, "out": h.out, "c": h.c })).collect();
        Some((json!(mine), c.out.clone()))
    });
    go(&mut t, &vb, "controlsBoxesNear", &[], |c| {
        let sg = segs(&c.args[2]);
        let thin = thin_of(c, &sg)?;
        let ix = SegIndex::new(&sg);
        let o = c.args.get(5).cloned().unwrap_or(Value::Null);
        let r = controls_boxes_near(f(&c.args[0], 0.0), f(&c.args[1], 0.0), &sg, &ix, &|g| thin.contains(g), f(&o["ptPerFt"], 9.0), f(&o["reach"], 10.0));
        Some((json!(r.iter().map(ctrl).collect::<Vec<_>>()), c.out.clone()))
    });
    go(&mut t, &vb, "cutCasings", &["bands"], |c| {
        let mut vavs: Vec<Vav> = vav_labels(&c.args[1]);
        let places: Vec<Place> = c.args[2].as_array().unwrap().iter().map(place_of).collect();
        let r = cut_casings(stretches(&c.args[0]), &mut vavs, &places);
        let mut mine = json!({ "stretches": r });
        let mut theirs = json!({ "stretches": c.out });
        if let Some(a) = &c.after {
            mine["vavs"] = json(&vavs);
            theirs["vavs"] = a[1].clone();
        }
        Some((mine, theirs))
    });
    let _ = same_segs;
    t.finish(300);
}
