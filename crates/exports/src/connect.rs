//! The air devices joined to the ducts the way AlmostCAD's TAKEOFF builds them (exports.js connectTerminals and
//! forAlmostcad): a diffuser fed by a runout off its branch and flex to its neck; a grille dropped to from its duct, or on a
//! collar in the duct over it.

use almosttakeoff_model::JsHypot;
use crate::airtype::grille_kind;
use crate::design::nearest_on_run;
use crate::{pt_of, pt_v, pts_of, r2, s_of, truthy};
use almosttakeoff_model::{AirType, Pt, Size};
use almosttakeoff_systems::settle::seg_gap;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::LazyLock;

/// How much flex goes into a diffuser at a runout's end, in feet.
pub const RUNOUT_FLEX_FT: f64 = 2.0;

static GRILLE_TYPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)grille|register|return|transfer").unwrap());
static ON_ITS_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"on its end$").unwrap());

fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).jhypot(a[1] - b[1])
}
fn path_len(p: &[Pt]) -> f64 {
    p.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// A runout's last leg square to the one before it (feet): the corner moved along the leg before it (a foot at most).
pub fn square_last_leg(tap: Pt, path: &[Pt]) -> Vec<Pt> {
    let n = path.len();
    if n < 2 {
        return path.to_vec();
    }
    let (p, c, e) = (if n >= 3 { path[n - 3] } else { tap }, path[n - 2], path[n - 1]);
    let (dx, dy) = (c[0] - p[0], c[1] - p[1]);
    let l = dx.jhypot(dy);
    if !(l > 1e-6) {
        return path.to_vec();
    }
    let d = [dx / l, dy / l];
    let s = (e[0] - p[0]) * d[0] + (e[1] - p[1]) * d[1];
    let c2 = [p[0] + d[0] * s, p[1] + d[1] * s];
    if s <= 0.25 || dist(c2, c) > 1.0 || dist(e, c2) < 0.25 {
        return path.to_vec();
    }
    let mut out = path.to_vec();
    out[n - 2] = c2;
    out
}

/// A runout's hard pipe ending `flex_ft` short of its diffuser (feet), keeping `keep_ft` of its length.
pub fn flex_back(pts: &[Pt], xy: Option<Pt>, flex_ft: f64, keep_ft: f64) -> Vec<Pt> {
    let Some(xy) = xy else { return pts.to_vec() };
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let end = pts[pts.len() - 1];
    let cut = (flex_ft - dist(end, xy)).min(path_len(pts) - keep_ft);
    if !(cut > 0.01) {
        return pts.to_vec();
    }
    let mut out = pts.to_vec();
    let mut left = cut;
    while out.len() > 1 {
        let (b, a) = (out[out.len() - 1], out[out.len() - 2]);
        let l = dist(a, b);
        if l > left + 1e-6 {
            let t = (l - left) / l;
            let k = out.len() - 1;
            out[k] = [r2(a[0] + (b[0] - a[0]) * t), r2(a[1] + (b[1] - a[1]) * t)];
            return out;
        }
        left -= l;
        out.pop();
    }
    out
}

/// A design run's points and sizes turned round, its ends swapped.
fn turned(r: &Value) -> Value {
    let mut o = r.clone();
    let rev = |v: &Value| Value::Array(v.as_array().map(|a| a.iter().rev().cloned().collect()).unwrap_or_default());
    o["pts"] = rev(&r["pts"]);
    o["sizes"] = rev(&r["sizes"]);
    o["start"] = r["end"].clone();
    o["end"] = r["start"].clone();
    o
}

/// Whether a design run's plan path crosses another run's (not where it taps its own branch).
fn crosses_run(r: &Value, runs: &[Value]) -> bool {
    let rp = pts_of(&r["pts"]);
    let tap_at = if s_of(&r["start"]["k"]) == "tap" { rp.first().copied() } else { None };
    for o in runs {
        if o["id"] == r["id"] {
            continue;
        }
        let op = pts_of(&o["pts"]);
        for i in 0..rp.len().saturating_sub(1) {
            for j in 0..op.len().saturating_sub(1) {
                if seg_gap(rp[i], rp[i + 1], op[j], op[j + 1]) > 0.0 {
                    continue;
                }
                if o["id"] == r["start"]["on"] && i == 0 {
                    continue;
                }
                let (a, b) = (op[j], op[j + 1]);
                let near_end = |p: Option<Pt>| p.is_some_and(|p| seg_gap(p, p, a, b) < 0.75);
                if i == 0 && near_end(tap_at) {
                    continue;
                }
                if i == rp.len() - 2 && near_end(rp.last().copied()) && !(s_of(&r["end"]["k"]) == "drop" && r["end"]["under"] == o["id"]) {
                    continue;
                }
                return true;
            }
        }
    }
    false
}

/// A device's neck (its type's): its size, or a round neck's diameter.
fn neck_of(t: Option<&AirType>) -> Option<Size> {
    let t = t?;
    t.neck.clone().or_else(|| t.neck_in.filter(|n| *n > 0.0).map(|n| Size { shape: "round".into(), w: n, d: n }))
}

fn push_flag(t: &mut Value, f: String) {
    let mut fl = t["flags"].as_array().cloned().unwrap_or_default();
    fl.push(Value::String(f));
    t["flags"] = Value::Array(fl);
}

/// The air devices joined to the ducts (the design's runs and terminals, feet; the terminals are changed):
/// -> (runs, collars, runouts).
pub fn connect_terminals(runs: &[Value], terminals: &mut [Value], air_types: &[(String, AirType)], vd_all: bool, grille_type: &dyn Fn(&str) -> bool) -> (Vec<Value>, Vec<Value>, Vec<Value>) {
    let type_of = |t: &Value| air_types.iter().find(|(k, _)| k == s_of(&t["type"])).map(|(_, v)| v);
    let is_grille = |t: &Value| s_of(&t["sys"]) != "SA" || GRILLE_TYPE.is_match(type_of(t).map(|x| x.ty.as_str()).unwrap_or("")) || (t["wall_at"].is_array() && grille_type(s_of(&t["type"])));
    let ids: HashSet<String> = runs.iter().map(|r| s_of(&r["id"]).to_string()).collect();
    let mut parents: HashSet<String> = HashSet::new();
    for r in runs {
        for e in [&r["start"], &r["end"]] {
            if s_of(&e["k"]) == "tap" && truthy(&e["on"]) {
                parents.insert(s_of(&e["on"]).to_string());
            }
        }
    }
    let by_tag = |terminals: &[Value], tag: &Value| terminals.iter().position(|t| !tag.is_null() && t["tag"] == *tag);
    let (mut out, mut runouts, mut collars) = (vec![], vec![], vec![]);
    let mut reached: HashSet<String> = HashSet::new();
    let mut transfer: HashSet<usize> = HashSet::new();
    let mut own_damper: HashSet<String> = HashSet::new();
    let capped = |r: &Value, tag: &str, why: &str| {
        let mut o = r.clone();
        o["end"] = json!({ "k": "cap", "note": format!("{tag} {why}") });
        o
    };
    let stick_ft = |r: &Value| {
        let m = if s_of(&r["start"]["k"]) == "tap" { runs.iter().find(|q| q["id"] == r["start"]["on"]) } else { None };
        m.and_then(|m| nearest_on_run(m, pt_of(&r["pts"][0])?)).map(|n| n.half).unwrap_or(0.0) + 2.0
    };
    for (ri, r) in runs.iter().enumerate() {
        if s_of(&r["start"]["k"]) != "drop" || s_of(&r["end"]["k"]) != "drop" {
            continue;
        }
        let (a, b) = (by_tag(terminals, &r["start"]["grille"]), by_tag(terminals, &r["end"]["grille"]));
        if let (Some(a), Some(b)) = (a, b) {
            if is_grille(&terminals[a]) && is_grille(&terminals[b]) {
                reached.insert(s_of(&terminals[a]["tag"]).into());
                reached.insert(s_of(&terminals[b]["tag"]).into());
                transfer.insert(ri);
            }
        }
    }
    for (ri, r0) in runs.iter().enumerate() {
        if transfer.contains(&ri) {
            out.push(if s_of(&r0["start"]["k"]) == "drop" { r0.clone() } else { turned(r0) });
            continue;
        }
        let dev = |e: &Value| s_of(&e["k"]) == "drop" && e.get("grille").is_some_and(|g| !g.is_null());
        let mut r = if dev(&r0["start"]) && !dev(&r0["end"]) { turned(r0) } else { r0.clone() };
        let ti = if dev(&r["end"]) { by_tag(terminals, &r["end"]["grille"]) } else { None };
        let Some(ti) = ti else {
            out.push(r);
            continue;
        };
        let tag = s_of(&terminals[ti]["tag"]).to_string();
        let again = reached.contains(&tag);
        reached.insert(tag.clone());
        if is_grille(&terminals[ti]) {
            if again {
                out.push(capped(&r, &tag, "reached by another run too"));
                continue;
            }
            let sk = s_of(&r["start"]["k"]);
            if sk == "vav_out" || sk == "vav_in" {
                collars.push(json!({ "grille": tag, "run": r["id"], "xy": r["pts"].as_array().unwrap().last().unwrap() }));
                out.push(capped(&r, &tag, "on its end"));
            } else {
                out.push(turned(&r));
            }
            continue;
        }
        if again || truthy(&terminals[ti]["feed"]) {
            out.push(capped(&r, &tag, "reached by another run too"));
            continue;
        }
        let neck = neck_of(type_of(&terminals[ti]));
        let sizes = r["sizes"].as_array().cloned().unwrap_or_default();
        let one = sizes.iter().all(|z| *z == sizes[0]);
        let z: Vec<Value> = sizes.first().and_then(|z| z.as_array().cloned()).unwrap_or_default();
        let zf = |k: usize| z.get(k).and_then(|v| v.as_f64()).unwrap_or(f64::NAN);
        let neck_sized = neck.as_ref().is_some_and(|n| if n.shape == "round" { z.len() == 1 && (zf(0) - n.w).abs() <= 0.5 } else { z.len() == 2 && ((zf(0) == n.w && zf(1) == n.d) || (zf(0) == n.d && zf(1) == n.w)) });
        let txy = pt_of(&terminals[ti]["xy"]);
        let pts = pts_of(&r["pts"]);
        if s_of(&r["start"]["k"]) == "tap" && ids.contains(s_of(&r["start"]["on"])) && one && neck_sized && s_of(&r["confidence"]) == "confirmed" && !parents.contains(s_of(&r["id"])) && !crosses_run(&r, runs) {
            let mut path = vec![pts[0]];
            path.extend(square_last_leg(pts[0], &pts[1..]));
            let kept = flex_back(&path, txy, RUNOUT_FLEX_FT, stick_ft(&r));
            let t = &mut terminals[ti];
            let mut feed = json!({ "run": r["start"]["on"], "tap": pt_v(pts[0]), "path": kept[1..].iter().map(|p| pt_v(*p)).collect::<Vec<_>>() });
            if kept.len() < 2 {
                feed["flex"] = json!(true);
            }
            t["feed"] = feed;
            t["runout"] = r["id"].clone();
            let acc = r["acc"].as_array().cloned().unwrap_or_default();
            if acc.iter().any(|a| s_of(&a["kind"]) == "vd") {
                t["vd"] = json!(true);
            }
            let other: Vec<&Value> = acc.iter().filter(|a| s_of(&a["kind"]) != "vd").collect();
            if !other.is_empty() {
                push_flag(t, format!("{} marked on its runout {}: add it by hand (the runout is its feed)", other.iter().map(|a| s_of(&a["mark"])).collect::<Vec<_>>().join(", "), s_of(&r["id"])));
                t["confidence"] = json!("review");
            }
            runouts.push(r);
            continue;
        }
        if s_of(&r["start"]["k"]) == "tap" && one && neck_sized && neck.as_ref().is_some_and(|n| n.shape == "round") {
            let kept = flex_back(&pts, txy, RUNOUT_FLEX_FT, stick_ft(&r));
            if kept.len() >= 2 && path_len(&kept) >= 1.0 {
                r["pts"] = Value::Array(kept.iter().map(|p| pt_v(*p)).collect());
                if !r["bbox"].is_null() {
                    let xs = kept.iter().map(|p| p[0]);
                    let ys = kept.iter().map(|p| p[1]);
                    r["bbox"] = json!([crate::num(xs.clone().fold(f64::INFINITY, f64::min)), crate::num(ys.clone().fold(f64::INFINITY, f64::min)), crate::num(xs.fold(f64::NEG_INFINITY, f64::max)), crate::num(ys.fold(f64::NEG_INFINITY, f64::max))]);
                }
            }
            let last = r["pts"].as_array().unwrap().last().unwrap().clone();
            terminals[ti]["feed"] = json!({ "run": r["id"], "tap": last, "path": [], "atEnd": "end", "flex": true });
            if r["acc"].as_array().is_some_and(|a| a.iter().any(|a| s_of(&a["kind"]) == "vd")) {
                own_damper.insert(tag.clone());
            }
            out.push(capped(&r, &tag, "on its end"));
            continue;
        }
        let last = r["pts"].as_array().unwrap().last().unwrap().clone();
        terminals[ti]["feed"] = json!({ "run": r["id"], "tap": last, "path": [] });
        out.push(capped(&r, &tag, "on its end"));
    }
    // the runs a diffuser hangs on the end of (its runout, kept a run)
    let feeds_at_end: HashSet<String> = terminals
        .iter()
        .filter(|t| truthy(&t["feed"]["run"]) && (truthy(&t["feed"]["atEnd"]) || out.iter().any(|r| r["id"] == t["feed"]["run"] && s_of(&r["end"]["k"]) == "cap" && ON_ITS_END.is_match(s_of(&r["end"]["note"])))))
        .map(|t| s_of(&t["feed"]["run"]).to_string())
        .collect();
    for ti in 0..terminals.len() {
        let t = terminals[ti].clone();
        let tag = s_of(&t["tag"]).to_string();
        if reached.contains(&tag) || truthy(&t["feed"]) {
            continue;
        }
        let Some(xy) = pt_of(&t["xy"]) else { continue };
        if type_of(&t).is_none() && !truthy(&t["type"]) {
            let mut under: Option<(usize, crate::design::Near)> = None;
            for (ri, r) in out.iter().enumerate() {
                if let Some(q) = nearest_on_run(r, xy) {
                    if q.dist <= q.half + 0.25 && under.as_ref().is_none_or(|u| q.dist < u.1.dist) {
                        under = Some((ri, q));
                    }
                }
            }
            if let Some((ri, q)) = under {
                collars.push(json!({ "grille": tag, "run": out[ri]["id"], "xy": pt_v(q.at) }));
                let tm = &mut terminals[ti];
                tm["sys"] = out[ri]["sys"].clone();
                push_flag(tm, format!("untagged, under {}: on a collar there, check", s_of(&out[ri]["id"])));
                tm["confidence"] = json!("review");
                continue;
            }
        }
        let grille = is_grille(&t);
        let mut best: Option<(usize, crate::design::Near)> = None;
        for (ri, r) in out.iter().enumerate() {
            if r["sys"] != t["sys"] {
                continue;
            }
            if !grille && feeds_at_end.contains(s_of(&r["id"])) {
                continue;
            }
            let Some(q) = nearest_on_run(r, xy) else { continue };
            if let Some(b) = &best {
                if (q.dist - b.1.dist).abs() < 0.25 {
                    if q.half < b.1.half {
                        best = Some((ri, q));
                    }
                    continue;
                }
            }
            if best.as_ref().is_none_or(|b| q.dist - q.half < b.1.dist - b.1.half) {
                best = Some((ri, q));
            }
        }
        let Some((bi, q)) = best else { continue };
        let br = &out[bi];
        let mut side: Option<(f64,)> = None;
        if let Some(w) = pt_of(&t["wall_at"]).filter(|_| grille_type(s_of(&t["type"]))) {
            let bp = pts_of(&br["pts"]);
            let cr = match (bp.get(q.seg), bp.get(q.seg + 1)) {
                (Some(a), Some(b)) => (b[0] - a[0]) * (w[1] - q.at[1]) - (b[1] - a[1]) * (w[0] - q.at[0]),
                _ => 0.0,
            };
            if cr.abs() > 1e-6 {
                side = Some((if cr > 0.0 { 1.0 } else { -1.0 },));
            }
        }
        let collar = |side: Option<(f64,)>| {
            let mut c = json!({ "grille": tag, "run": br["id"], "xy": pt_v(q.at) });
            if let Some((s,)) = side {
                c["mount"] = json!("side");
                c["side"] = crate::num(s);
            }
            c
        };
        if grille && q.dist <= q.half + 1.0 {
            collars.push(collar(side));
        } else if grille && q.dist <= q.half + 3.0 {
            collars.push(collar(side));
            let tm = &mut terminals[ti];
            push_flag(tm, format!("on {} beside it (a short neck to the duct): check", s_of(&br["id"])));
            tm["confidence"] = json!("review");
        } else if !grille && q.dist - q.half <= 4.0 {
            let id = br["id"].clone();
            let tm = &mut terminals[ti];
            tm["feed"] = json!({ "run": id, "tap": pt_v(q.at), "path": [] });
            push_flag(tm, format!("fed from {}, the nearest supply duct: no runout to it was read", s_of(&id)));
            tm["confidence"] = json!("review");
        }
    }
    if vd_all {
        for ti in 0..terminals.len() {
            let t = terminals[ti].clone();
            if truthy(&t["feed"]) && !is_grille(&t) && !truthy(&t["vd"]) && !own_damper.contains(s_of(&t["tag"])) {
                terminals[ti]["vd"] = json!(true);
                push_flag(&mut terminals[ti], "volume damper: the notes ask for one in every runout".into());
            }
        }
    }
    (out, collars, runouts)
}

/// A design takeoff the way AlmostCAD's TAKEOFF builds one: its air devices joined to its ducts (runouts become the
/// diffusers' feeds, listed under `runouts`; grilles are dropped to or on collars). Sent to AlmostCAD and AlmostCAM.
pub fn for_almostcad(design: &Value, air_types: &[(String, AirType)]) -> Value {
    let mut terminals: Vec<Value> = design["terminals"].as_array().cloned().unwrap_or_default();
    for t in terminals.iter_mut() {
        if !t["flags"].is_array() {
            t["flags"] = json!([]);
        }
    }
    let types = design["air_types"].clone();
    let grille_type = |letter: &str| types.get(letter).is_none_or(|t| t.is_null() || grille_kind(t));
    let runs = design["runs"].as_array().cloned().unwrap_or_default();
    let (runs, collars, runouts) = connect_terminals(&runs, &mut terminals, air_types, truthy(&design["vd_runouts"]), &grille_type);
    let mut d = design.clone();
    d["runs"] = Value::Array(runs);
    d["terminals"] = Value::Array(terminals);
    let mut all = design["collars"].as_array().cloned().unwrap_or_default();
    all.extend(collars);
    d["collars"] = Value::Array(all);
    d["runouts"] = Value::Array(runouts);
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flex_back_walks_the_pipe_back_two_feet_short_of_the_diffuser() {
        let p = flex_back(&[[0.0, 0.0], [10.0, 0.0]], Some([10.0, 0.0]), 2.0, 0.0);
        assert_eq!(p, vec![[0.0, 0.0], [8.0, 0.0]]);
        // an end already that far off stays; the pipe keeps what it must
        assert_eq!(flex_back(&[[0.0, 0.0], [10.0, 0.0]], Some([13.0, 0.0]), 2.0, 0.0), vec![[0.0, 0.0], [10.0, 0.0]]);
        assert_eq!(flex_back(&[[0.0, 0.0], [3.0, 0.0]], Some([3.0, 0.0]), 2.0, 2.5), vec![[0.0, 0.0], [2.5, 0.0]]);
    }

    #[test]
    fn the_last_leg_squared_to_the_one_before_it() {
        let p = square_last_leg([0.0, 0.0], &[[5.0, 0.0], [5.3, 4.0]]);
        assert_eq!(p, vec![[5.3, 0.0], [5.3, 4.0]]);
    }
}
