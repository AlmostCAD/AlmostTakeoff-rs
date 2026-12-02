//! One plan view as a design takeoff (exports.js designTakeoff and what it uses): the settled runs in feet from the
//! view's corner with a size per piece and how each ends, the VAV boxes, the air devices (and those counted from their
//! tags), the rooms, the units drawn as boxes, the dampers on the runs, the keynotes at the ends, and the flags.

use almosttakeoff_model::JsHypot;
use crate::airtype::{air_mount, design_air_type, type_text};
use crate::sheet::look_flag;
use crate::{del, has_word, js_num, js_text, num, opt_num, pt_of, pt_v, r1, r2, round, s_of, size_arr, truthy};
use almosttakeoff_ducts::graph::{Link, Run};
use almosttakeoff_ducts::notduct::NotDuct;
use almosttakeoff_ducts::{size_label, Stretch, UnitShape};
use almosttakeoff_model::{Pt, Size};
use almosttakeoff_pipeline::{SetResult, ENGINE_VERSION};
use almosttakeoff_planread::PlanView;
use almosttakeoff_systems::{settle_plan, sys_of_tag, sys_word, SettledRun};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::LazyLock;

/// The file, job name and number a takeoff is written with.
#[derive(Clone, Debug, Default)]
pub struct DesignOpts {
    pub file: String,
    pub job: String,
    pub number: String,
}

/// What a mark on a duct is in AlmostCAD's TAKEOFF, by the duct's shape (an accessory in its straight).
fn mark_type(kind: &str, shape: &str) -> Option<&'static str> {
    Some(match (kind, shape) {
        ("vd", "rect") => "damper_sleeve_rect",
        ("vd", "round") => "round_damper",
        ("vd", "oval") => "oval_damper",
        ("fd", _) => "fire_damper",
        ("sd", _) => "smoke_damper",
        ("fsd", _) => "fire_smoke_damper",
        ("md", _) => "motorized_damper",
        ("bdd", _) => "backdraft_damper",
        ("ap", "rect") => "straight_access_door",
        ("ap", "round") => "saddle_access_panel",
        ("ap", "oval") => "access_door",
        ("hc", _) => "duct_coil",
        ("edh", _) => "duct_heater",
        _ => return None,
    })
}
fn mark_word(kind: &str) -> &'static str {
    match kind {
        "vd" => "VD",
        "fd" => "FD",
        "sd" => "SD",
        "fsd" => "FSD",
        "bdd" => "BDD",
        "md" => "MOD",
        "ap" => "AP",
        "hc" => "HC",
        "edh" => "EDH",
        _ => "",
    }
}

fn sys_of_service(s: &str) -> &'static str {
    match s {
        "SA" => "SA",
        "RA" => "RA",
        "EA" => "EA",
        "TA" => "TA",
        "OA" => "OA",
        _ => "SA",
    }
}

/// Where a plan's takeoff 0,0 sits in the engine's own sheet points: its view's corner.
pub fn design_origin(plan: &PlanView) -> Pt {
    [plan.region[0].floor(), plan.region[1].floor()]
}

fn is_identity(m: &[f64; 6]) -> bool {
    *m == [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
}

/// The inverse of an affine matrix [a b c d e f] (pageread.js invertMatrix).
pub fn invert_matrix(m: &[f64; 6]) -> [f64; 6] {
    let det0 = m[0] * m[3] - m[1] * m[2];
    let det = if det0 == 0.0 { 1.0 } else { det0 };
    let z = |v: f64| v + 0.0;
    [z(m[3] / det), z(-m[1] / det), z(-m[2] / det), z(m[0] / det), z((m[2] * m[5] - m[3] * m[4]) / det), z((m[1] * m[4] - m[0] * m[5]) / det)]
}

/// The plan view's region on the page, in the page's own points (the page turned back when it is shown turned).
pub fn view_on_page(plan: &PlanView) -> Option<[f64; 4]> {
    let r = plan.region;
    if !r.iter().all(|v| v.is_finite()) {
        return None;
    }
    let m = plan.frame.shown;
    let inv = if !is_identity(&m) { Some(invert_matrix(&m)) } else { None };
    let pts: Vec<Pt> = [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]].iter().map(|&[x, y]| match inv {
        Some(i) => [i[0] * x + i[2] * y + i[4], i[1] * x + i[3] * y + i[5]],
        None => [x, y],
    }).collect();
    let xs = pts.iter().map(|p| p[0]);
    let ys = pts.iter().map(|p| p[1]);
    Some([xs.clone().fold(f64::INFINITY, f64::min), ys.clone().fold(f64::INFINITY, f64::min), xs.fold(f64::NEG_INFINITY, f64::max), ys.fold(f64::NEG_INFINITY, f64::max)].map(r1))
}

/// Where the takeoff's 0,0 and its x axis sit on the PDF page, for the sheet under it in TAKEOFF (which draws the page
/// unrotated): the origin taken back from the shown frame, and the angle of the plan's x axis on the page (left out at 0).
pub fn sheet_placement(plan: &PlanView, ox: f64, oy: f64) -> Map<String, Value> {
    let m = plan.frame.shown;
    let mut out = Map::new();
    if is_identity(&m) || m == [0.0; 6] {
        out.insert("origin_pt".into(), json!([num(ox), num(oy)]));
        return out;
    }
    let inv = invert_matrix(&m);
    let o = [inv[0] * ox + inv[2] * oy + inv[4], inv[1] * ox + inv[3] * oy + inv[5]].map(|v| round(v * 1000.0) / 1000.0);
    let deg = ((round(inv[1].atan2(inv[0]) * 180.0 / PI) % 360.0) + 360.0) % 360.0;
    out.insert("origin_pt".into(), pt_v(o));
    if deg != 0.0 {
        out.insert("rotation_deg".into(), num(deg));
    }
    out
}

/// A run's points with its turns squared up: a piece within tolDeg of a multiple of 45 degrees laid on it, a turn
/// within tolDeg of 0, 45, 90 or 135 made exactly that; left as drawn when a corner would move more than max_move.
pub fn square_turns(pts: &[Pt], tol_deg: f64, max_move: f64) -> Vec<Pt> {
    let p = pts;
    if p.len() < 2 || p.windows(2).any(|w| (w[1][0] - w[0][0]).jhypot(w[1][1] - w[0][1]) < 1e-6) {
        return pts.to_vec();
    }
    let tol = tol_deg * PI / 180.0;
    let q = PI / 4.0;
    let wrap = |mut a: f64| {
        while a <= -PI {
            a += 2.0 * PI;
        }
        while a > PI {
            a -= 2.0 * PI;
        }
        a
    };
    let n = p.len() - 1;
    let (mut ang, mut mid, mut fixed) = (vec![], vec![], vec![]);
    for i in 0..n {
        let mut a = (p[i + 1][1] - p[i][1]).atan2(p[i + 1][0] - p[i][0]);
        let k = round(a / q);
        let f = (a - k * q).abs() < tol;
        if f {
            a = k * q;
        }
        fixed.push(f);
        ang.push(a);
        mid.push([(p[i][0] + p[i + 1][0]) / 2.0, (p[i][1] + p[i + 1][1]) / 2.0]);
    }
    let mut straight = vec![false; n];
    for i in 1..n {
        let t = wrap(ang[i] - ang[i - 1]);
        let std = [0.0, q, 2.0 * q, 3.0 * q].into_iter().find(|s| (t.abs() - s).abs() < tol);
        straight[i] = std == Some(0.0);
        let Some(std) = std else { continue };
        if fixed[i] {
            continue;
        }
        let sg = if t > 0.0 { 1.0 } else if t < 0.0 { -1.0 } else { 1.0 };
        ang[i] = ang[i - 1] + sg * std;
    }
    let dir: Vec<Pt> = ang.iter().map(|a| [a.cos(), a.sin()]).collect();
    let on_line = |pp: Pt, i: usize, mid: &[Pt]| {
        let (d, m) = (dir[i], mid[i]);
        let s = (pp[0] - m[0]) * d[0] + (pp[1] - m[1]) * d[1];
        [m[0] + s * d[0], m[1] + s * d[1]]
    };
    for i in 1..n {
        if straight[i] && wrap(ang[i] - ang[i - 1]).abs() < 1e-9 {
            mid[i] = on_line(mid[i], i - 1, &mid);
        }
    }
    let mut out = vec![on_line(p[0], 0, &mid)];
    for i in 1..n {
        let (a, b) = (dir[i - 1], dir[i]);
        let cr = a[0] * b[1] - a[1] * b[0];
        if cr.abs() < 1e-9 {
            out.push(on_line(p[i], i, &mid));
            continue;
        }
        let w = [mid[i][0] - mid[i - 1][0], mid[i][1] - mid[i - 1][1]];
        let s = (w[0] * b[1] - w[1] * b[0]) / cr;
        out.push([mid[i - 1][0] + s * a[0], mid[i - 1][1] + s * a[1]]);
    }
    out.push(on_line(p[n], n - 1, &mid));
    if out.iter().zip(p).any(|(a, b)| (a[0] - b[0]).jhypot(a[1] - b[1]) > max_move) {
        return pts.to_vec();
    }
    out
}

/// The point on a design run nearest p (feet), how far, the half width there and the segment.
pub(crate) struct Near {
    pub at: Pt,
    pub dist: f64,
    pub half: f64,
    pub seg: usize,
}
pub(crate) fn nearest_on_run(r: &Value, p: Pt) -> Option<Near> {
    let pts = crate::pts_of(&r["pts"]);
    let sizes = r["sizes"].as_array().cloned().unwrap_or_default();
    let mut best: Option<Near> = None;
    for i in 0..pts.len().saturating_sub(1) {
        let (a, b) = (pts[i], pts[i + 1]);
        let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = vx * vx + vy * vy;
        let t = if l2 != 0.0 { (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let at = [a[0] + t * vx, a[1] + t * vy];
        let dist = (p[0] - at[0]).jhypot(p[1] - at[1]);
        let sz = sizes.get(i.min(sizes.len().saturating_sub(1))).and_then(|s| s.get(0)).and_then(|v| v.as_f64()).unwrap_or(8.0);
        if best.as_ref().is_none_or(|b| dist < b.dist) {
            best = Some(Near { at: [r2(at[0]), r2(at[1])], dist, half: sz / 24.0, seg: i });
        }
    }
    best
}

fn unit(v: Pt) -> Pt {
    let l = v[0].jhypot(v[1]);
    let l = if l == 0.0 { 1.0 } else { l };
    [v[0] / l, v[1] / l]
}
fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn bbox_of(pts: &[Pt]) -> Value {
    let xs = pts.iter().map(|p| p[0]);
    let ys = pts.iter().map(|p| p[1]);
    json!([num(xs.clone().fold(f64::INFINITY, f64::min)), num(ys.clone().fold(f64::INFINITY, f64::min)), num(xs.fold(f64::NEG_INFINITY, f64::max)), num(ys.fold(f64::NEG_INFINITY, f64::max))])
}

/// A branch whose tap lands on a main's elbow, carrying straight on from one of the elbow's legs, is a tee: the main is
/// cut at the corner, the leg in line with the branch keeps its name, the other is a line of its own ("RA-2b").
pub fn tees_at_elbows(runs: &mut Vec<Value>) {
    let mut ri = 0;
    // (the runs as they were: a part cut off is put in after its main, not looked at itself, as JS's copy of the list)
    let order: Vec<String> = runs.iter().map(|r| s_of(&r["id"]).to_string()).collect();
    while ri < order.len() {
        let rid = order[ri].clone();
        ri += 1;
        for w in ["start", "end"] {
            let Some(r_at) = runs.iter().position(|q| s_of(&q["id"]) == rid) else { break };
            let e = runs[r_at][w].clone();
            let rpts = crate::pts_of(&runs[r_at]["pts"]);
            if s_of(&e["k"]) != "tap" || rpts.len() < 2 {
                continue;
            }
            let on = s_of(&e["on"]).to_string();
            let Some(m_at) = runs.iter().position(|q| s_of(&q["id"]) == on) else { continue };
            if m_at == r_at {
                continue;
            }
            let mpts = crate::pts_of(&runs[m_at]["pts"]);
            if mpts.len() < 3 || runs[m_at]["zs"].as_array().is_some_and(|z| !z.is_empty()) {
                continue;
            }
            let (p, q) = if w == "start" { (rpts[0], rpts[1]) } else { (rpts[rpts.len() - 1], rpts[rpts.len() - 2]) };
            let d = unit([q[0] - p[0], q[1] - p[1]]);
            let msz = runs[m_at]["sizes"].as_array().cloned().unwrap_or_default();
            let mut hit: Option<(usize, bool)> = None;
            for k in 1..mpts.len() - 1 {
                let v = mpts[k];
                let half = [msz.get(k - 1), msz.get(k)].iter().map(|s| s.and_then(|s| s.get(0)).and_then(|x| x.as_f64()).filter(|x| *x != 0.0).unwrap_or(8.0) / 24.0).fold(f64::NEG_INFINITY, f64::max);
                if (p[0] - v[0]).jhypot(p[1] - v[1]) > 0.5f64.max(half) {
                    continue;
                }
                let a = unit([mpts[k - 1][0] - v[0], mpts[k - 1][1] - v[1]]);
                let b = unit([mpts[k + 1][0] - v[0], mpts[k + 1][1] - v[1]]);
                if dot(a, b).abs() > 0.3 {
                    continue;
                }
                if dot(b, d) < -0.985 && dot(a, d).abs() < 0.3 {
                    hit = Some((k, true));
                } else if dot(a, d) < -0.985 && dot(b, d).abs() < 0.3 {
                    hit = Some((k, false));
                }
                if hit.is_some() {
                    break;
                }
            }
            let Some((k, inline_after)) = hit else { continue };
            let mid = s_of(&runs[m_at]["id"]).to_string();
            let mut bid = format!("{mid}b");
            let mut n = 2;
            while runs.iter().any(|q| s_of(&q["id"]) == bid) {
                bid = format!("{mid}b{n}");
                n += 1;
            }
            let before_pts: Vec<Value> = runs[m_at]["pts"].as_array().unwrap()[..=k].to_vec();
            let before_sizes: Vec<Value> = msz[..k.min(msz.len())].to_vec();
            let after_pts: Vec<Value> = runs[m_at]["pts"].as_array().unwrap()[k..].to_vec();
            let after_sizes: Vec<Value> = msz[k.min(msz.len())..].to_vec();
            let mut bm = runs[m_at].clone();
            bm["id"] = json!(bid);
            let (bp, bs, mp, ms) = if inline_after { (before_pts, before_sizes, after_pts, after_sizes) } else { (after_pts, after_sizes, before_pts, before_sizes) };
            bm["pts"] = Value::Array(bp);
            bm["sizes"] = Value::Array(bs);
            runs[m_at]["pts"] = Value::Array(mp);
            runs[m_at]["sizes"] = Value::Array(ms);
            if inline_after {
                bm["end"] = json!({ "k": "tee", "with": [mid, rid] });
                runs[m_at]["start"] = json!({ "k": "tee", "with": [bid, rid] });
            } else {
                bm["start"] = json!({ "k": "tee", "with": [mid, rid] });
                runs[m_at]["end"] = json!({ "k": "tee", "with": [bid, rid] });
            }
            runs[r_at][w] = json!({ "k": "tee", "with": [mid, bid] });
            // (what hung on the main goes with the part it is on)
            let (m_now, b_now) = (runs[m_at].clone(), bm.clone());
            let nearer_b = |p: Pt| {
                let (m, b) = (nearest_on_run(&m_now, p), nearest_on_run(&b_now, p));
                b.is_some_and(|b| m.as_ref().is_none_or(|m| b.dist < m.dist))
            };
            if let Some(all) = runs[m_at]["acc"].as_array().cloned().filter(|a| !a.is_empty()) {
                let (to_b, to_m): (Vec<Value>, Vec<Value>) = all.into_iter().partition(|x| pt_of(&x["xy"]).is_some_and(|p| nearer_b(p)));
                if to_m.is_empty() {
                    del(&mut runs[m_at], "acc");
                } else {
                    runs[m_at]["acc"] = Value::Array(to_m);
                }
                if to_b.is_empty() {
                    del(&mut bm, "acc");
                } else {
                    bm["acc"] = Value::Array(to_b);
                }
            }
            for qi in 0..runs.len() {
                if qi == r_at {
                    continue;
                }
                for qw in ["start", "end"] {
                    if s_of(&runs[qi][qw]["on"]) != mid || s_of(&runs[qi][qw]["k"]) != "tap" {
                        continue;
                    }
                    let qp = crate::pts_of(&runs[qi]["pts"]);
                    let p = if qw == "start" { qp[0] } else { qp[qp.len() - 1] };
                    if nearer_b(p) {
                        runs[qi][qw]["on"] = json!(bid);
                    }
                }
            }
            runs[m_at]["bbox"] = bbox_of(&crate::pts_of(&runs[m_at]["pts"]));
            bm["bbox"] = bbox_of(&crate::pts_of(&bm["pts"]));
            runs.insert(m_at + 1, bm);
        }
    }
}

/// The flags for what was left out as not duct (notduct.js notDuctFlags).
pub fn not_duct_flags(list: &[NotDuct]) -> Vec<String> {
    let mut flags = vec![];
    let examples = |xs: &[&NotDuct]| {
        let mut u: Vec<&str> = vec![];
        for x in xs {
            if !x.text.is_empty() && !u.contains(&x.text.as_str()) {
                u.push(&x.text);
            }
        }
        if u.is_empty() { String::new() } else { format!(" ({})", u.join(", ")) }
    };
    let n = |k: usize, one: &str, many: &str| format!("{k} {}", if k == 1 { one } else { many });
    let pick = |f: &dyn Fn(&NotDuct) -> bool| list.iter().filter(|x| f(x)).collect::<Vec<_>>();
    let by_label = pick(&|x| x.kind == "pipe" && x.why == "label");
    let by_dash = pick(&|x| x.kind == "pipe" && (x.why == "dashed" || x.why == "beside"));
    let boxes = pick(&|x| x.kind == "tag");
    if !by_label.is_empty() {
        flags.push(format!("{} with a pipe size or service{} on {} left out: piping, not duct.", n(by_label.len(), "double line", "double lines"), examples(&by_label), if by_label.len() == 1 { "it" } else { "them" }));
    }
    if !by_dash.is_empty() {
        flags.push(format!("{} with one side dashed and the other solid left out: two pipes, not duct.", n(by_dash.len(), "double line", "double lines")));
    }
    let by_dashes = pick(&|x| x.kind == "pipe" && x.why == "dashes");
    if !by_dashes.is_empty() {
        flags.push(format!("{} only as long as one piece of a line drawn in pieces (a dashed pipe) left out: that line across from another, not duct.", n(by_dashes.len(), "double line", "double lines")));
    }
    let in_line = pick(&|x| x.kind == "pipe" && x.why == "in line");
    if !in_line.is_empty() {
        flags.push(format!("{} in line with a pipe left out: the same pipe past a fitting or a break, not duct.", n(in_line.len(), "double line", "double lines")));
    }
    let walls = pick(&|x| x.kind == "pipe" && x.why == "wall");
    if !walls.is_empty() {
        flags.push(format!("{} made with a labelled duct's wall and a line beyond it left out: not duct.", n(walls.len(), "double line", "double lines")));
    }
    let units = pick(&|x| x.kind == "unit" && x.why != "tagged");
    if !units.is_empty() {
        flags.push(format!("{} with no size, connected to nothing, left out: a unit or a cabinet (a unit ventilator, a fan coil) drawn in the duct's pen, not duct.", n(units.len(), "closed box", "closed boxes")));
    }
    if !boxes.is_empty() {
        flags.push(format!("{} with a room or tag name{} inside left out: {}, not duct.", n(boxes.len(), "small box", "small boxes"), examples(&boxes), if boxes.len() == 1 { "a tag" } else { "tags" }));
    }
    let leads = pick(&|x| x.kind == "leader");
    if !leads.is_empty() {
        flags.push(format!("{} made of two labels' leaders side by side left out: leaders, not duct.", n(leads.len(), "double line", "double lines")));
    }
    flags
}

/// A run's piece k: its stretches (pieces of one size in line are one piece).
fn part_of(raw: &Run, k: usize) -> Vec<usize> {
    match raw.parts.get(k) {
        Some(p) => p.clone(),
        None => raw.stretches.get(k.min(raw.stretches.len().saturating_sub(1))).map(|s| vec![*s]).unwrap_or_default(),
    }
}

/// What a settled run is made of, from its size labels: the material most of them give, each piece's wall, what the
/// labels say it serves.
fn made_of_run(st: &[Stretch], r: &SettledRun, raw: &Run) -> (Option<String>, Vec<Option<String>>, Option<String>) {
    let vote = |f: &dyn Fn(&Stretch) -> Option<String>| {
        let mut v: Vec<(String, usize)> = vec![];
        for &s in &raw.stretches {
            if let Some(m) = st.get(s).and_then(f) {
                match v.iter_mut().find(|e| e.0 == m) {
                    Some(e) => e.1 += 1,
                    None => v.push((m, 1)),
                }
            }
        }
        // (JS Object.entries order: insertion, integer-like keys first; a stable sort by count)
        let mut v = almosttakeoff_model::js_key_order(v);
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v.first().map(|e| e.0.clone())
    };
    let mat = vote(&|s: &Stretch| s.mat.clone().filter(|m| !m.is_empty()));
    let service = vote(&|s: &Stretch| s.service.clone().filter(|m| !m.is_empty()));
    let n = r.sizes.len();
    let sizes: Vec<Size> = if r.flip { r.sizes.iter().rev().cloned().collect() } else { r.sizes.clone() };
    // (a piece with a label of its own: its wall, or none; None - no label)
    let mut walls: Vec<Option<Option<String>>> = (0..n)
        .map(|k| {
            let own: Vec<&Stretch> = part_of(raw, k).iter().filter_map(|&i| st.get(i)).filter(|x| x.label.as_ref().is_some_and(|l| !l.is_empty())).collect();
            if own.is_empty() { None } else { Some(own.iter().find_map(|x| x.wall.clone().filter(|w| !w.is_empty()))) }
        })
        .collect();
    let same = |a: &Size, b: &Size| a.shape == b.shape && a.w == b.w && a.d == b.d;
    let mut changed = true;
    while changed {
        changed = false;
        for k in 0..n {
            if walls[k].is_some() {
                continue;
            }
            let j = [k.wrapping_sub(1), k + 1].into_iter().find(|&x| x < n && walls[x].is_some() && same(&sizes[x], &sizes[k]));
            if let Some(j) = j {
                walls[k] = walls[j].clone();
                changed = true;
            }
        }
    }
    let mut out: Vec<Option<String>> = walls.into_iter().map(|w| w.flatten()).collect();
    if r.flip {
        out.reverse();
    }
    (mat, out, service)
}

/// The plan's marks on the design's runs: by run id, [{ xy, type, mark, kind, flag? }]; and how many sit on no run.
fn marks_on_runs(plan: &PlanView, runs: &[&SettledRun], ft: &dyn Fn(Pt) -> Pt, ppf: f64) -> (HashMap<String, Vec<Value>>, usize) {
    let mut out: HashMap<String, Vec<Value>> = HashMap::new();
    let mut lost = 0;
    for m in &plan.marks {
        let mut best: Option<(&SettledRun, f64, Pt, Option<&Size>)> = None;
        for r in runs {
            for i in 0..r.pts.len().saturating_sub(1) {
                let (a, b) = (r.pts[i], r.pts[i + 1]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let l2 = dx * dx + dy * dy;
                let t = if l2 > 1e-9 { (((m.at[0] - a[0]) * dx + (m.at[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
                let d = (a[0] + dx * t - m.at[0]).jhypot(a[1] + dy * t - m.at[1]);
                let sz = r.sizes.get(i.min(r.sizes.len().saturating_sub(1)));
                let w = match sz {
                    Some(s) if s.shape == "round" => s.w,
                    Some(s) if s.w != 0.0 => s.w,
                    _ => 12.0,
                };
                let half = (w / 12.0) * ppf / 2.0;
                if d <= half + 0.5 * ppf && best.as_ref().is_none_or(|b| d < b.1) {
                    best = Some((r, d, [a[0] + dx * t, a[1] + dy * t], sz));
                }
            }
        }
        let Some((r, _, at, size)) = best else {
            lost += 1;
            continue;
        };
        let shape = match size.map(|s| s.shape.as_str()) {
            Some("round") => "round",
            Some("oval") => "oval",
            _ => "rect",
        };
        let Some(ty) = mark_type(&m.kind, shape) else { continue };
        let mut o = json!({ "xy": pt_v(ft(at)), "type": ty, "mark": if m.text.is_empty() { mark_word(&m.kind) } else { m.text.as_str() }, "kind": m.kind });
        if m.conf == "review" {
            o["flag"] = json!(if m.how == "label" { "the mark was read, its symbol was not: check" } else { "the symbol was read, its mark was not: check" });
        }
        out.entry(r.id.clone()).or_default().push(o);
    }
    (out, lost)
}

const FAN_TAG: &str = r"(?i)^(?:RF|EF|SF|IF|TF|KEF|GEF|TEF|FAN)-?\d";
static FAN_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(FAN_TAG).unwrap());
static FAN_AIR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^([A-Z]+)-?\d").unwrap());

fn fan_air(tag: &str) -> Option<&'static str> {
    let m = FAN_AIR_RE.captures(tag)?;
    match m[1].to_uppercase().as_str() {
        "EF" | "KEF" | "GEF" | "TEF" | "REF" => Some("EA"),
        "RF" => Some("RA"),
        "SF" => Some("SA"),
        _ => None,
    }
}

/// (systemsAcrossFans) An inline fan moves the air, it does not change it: a run ending on a fan (a return, exhaust,
/// supply or inline fan) whose system nothing strong gave takes the system of a run on the fan whose system is sure.
/// rename(runs, run, sys, 'fan') renames it.
pub fn systems_across_fans(runs: &mut Vec<Value>, rename: &mut dyn FnMut(&mut Vec<Value>, usize, &str, &str)) {
    let sure = |q: &Value| !weak(q) || ["riser", "louver"].contains(&s_of(&q["sys_from"]));
    for ri in 0..runs.len() {
        if sure(&runs[ri]) {
            continue;
        }
        for w in ["start", "end"] {
            let e = runs[ri][w].clone();
            if s_of(&e["k"]) != "unit" || !FAN_RE.is_match(&js_text(&e["tag"]).replace("null", "")) {
                continue;
            }
            let m = runs.iter().enumerate().find(|(qi, q)| *qi != ri && sure(q) && ["start", "end"].iter().any(|x| s_of(&q[*x]["k"]) == "unit" && q[*x]["tag"] == e["tag"])).map(|(_, q)| s_of(&q["sys"]).to_string());
            if let Some(m) = m {
                rename(runs, ri, &m, "fan");
                break;
            }
        }
    }
}

/// (systemsAtFans) A run whose system nothing sure gave, ending on a fan of one air or within 3 ft of its tag (fans:
/// tag and place in feet, as the run's points): an exhaust fan's duct is exhaust, a return fan's return, a supply fan's
/// supply. rename(runs, run, sys, 'fan') renames it.
pub fn systems_at_fans(runs: &mut Vec<Value>, rename: &mut dyn FnMut(&mut Vec<Value>, usize, &str, &str), fans: &[(String, Pt)]) {
    for ri in 0..runs.len() {
        if !weak(&runs[ri]) || named_by(&runs[ri]) {
            continue;
        }
        for w in ["start", "end"] {
            let e = runs[ri][w].clone();
            let p = end_pt(&runs[ri], w);
            let k = s_of(&e["k"]);
            let mut sys = if k == "unit" { fan_air(s_of(&e["tag"])) } else { None };
            if sys.is_none() {
                if let Some(p) = p.filter(|_| k == "open" || k == "cap") {
                    sys = fans.iter().filter(|f| fan_air(&f.0).is_some() && dist(f.1, p) <= 3.0).min_by(|a, b| dist(a.1, p).total_cmp(&dist(b.1, p))).and_then(|f| fan_air(&f.0));
                }
            }
            if let Some(sy) = sys {
                rename(runs, ri, sy, "fan");
                break;
            }
        }
    }
}

fn weak(r: &Value) -> bool {
    truthy(&r["_weakSys"])
}
fn named_by(r: &Value) -> bool {
    ["riser", "louver", "fan"].contains(&s_of(&r["sys_from"]))
}

/// A unit's height in the ceiling when the plan does not give it (inches): its kind's, as TAKEOFF draws it.
fn unit_h(t: &str) -> f64 {
    match t {
        "FCU" => 12.0,
        "UV" => 30.0,
        "AHU" => 48.0,
        "ERV" => 20.0,
        "EF" | "SF" | "UH" => 18.0,
        "CUH" => 24.0,
        "SSHP" | "MSHP" => 12.0,
        _ => 18.0,
    }
}

static UNIT_TYPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]+").unwrap());

/// The units drawn as boxes with their tags: one per tag (the biggest box), its ducts on its two ends.
fn units_of(shapes: &[UnitShape], ft: &dyn Fn(Pt) -> Pt, ppf: f64, ends: &[(String, Pt)]) -> Vec<Value> {
    let mut by: Vec<(String, &UnitShape, f64)> = vec![];
    for u in shapes {
        let len = (u.u1 - u.u0) / ppf;
        match by.iter_mut().find(|e| e.0 == u.tag) {
            Some(e) => {
                if len > e.2 {
                    e.1 = u;
                    e.2 = len;
                }
            }
            None => by.push((u.tag.clone(), u, len)),
        }
    }
    let r4 = |v: f64| round(v * 1e4) / 1e4;
    by.into_iter()
        .map(|(_, u, len)| {
            let up = u.tag.to_uppercase();
            let ty = UNIT_TYPE.find(&up).map(|m| m.as_str().to_string()).unwrap_or_else(|| "UNIT".into());
            let mid = [(u.a[0] + u.b[0]) / 2.0, (u.a[1] + u.b[1]) / 2.0];
            let (half, c, tol) = ((u.u1 - u.u0) / 2.0, (u.u0 + u.u1) / 2.0, 0.25 * ppf);
            let (mut long, mut short) = (0, 0);
            for (tag, p) in ends {
                if *tag != u.tag {
                    continue;
                }
                let a = (u.dir[0] * p[0] + u.dir[1] * p[1] - c).abs();
                let r = (u.nrm[0] * p[0] + u.nrm[1] * p[1] - u.rho).abs();
                if r >= u.d_pt / 2.0 - tol && a <= half - tol {
                    long += 1;
                } else if a >= half - tol && a <= half + tol && r <= u.d_pt / 2.0 - tol {
                    short += 1;
                }
            }
            let across = if long > 0 || short > 0 { long > short } else { ty == "FCU" };
            let l = round(len * 12.0);
            let w = round(u.w_in.unwrap_or((u.d_pt / ppf) * 12.0));
            let h = unit_h(&ty);
            if across {
                json!({ "tag": u.tag, "type": ty, "xy": pt_v(ft(mid)), "size": { "l": num(w), "w": num(l), "h": num(h) }, "dir": [num(r4(u.nrm[0])), num(r4(u.nrm[1]))] })
            } else {
                json!({ "tag": u.tag, "type": ty, "xy": pt_v(ft(mid)), "size": { "l": num(l), "w": num(w), "h": num(h) }, "dir": [num(r4(u.dir[0])), num(r4(u.dir[1]))] })
            }
        })
        .collect()
}

/// Each unit with its schedule's cfm, when its tag is on a unit schedule.
fn with_schedule_cfm(units: Vec<Value>, ts: &Value) -> Vec<Value> {
    let mut cfm: HashMap<String, Value> = HashMap::new();
    for r in ts["rtu"].as_array().into_iter().flatten() {
        if r["max_supply_cfm"].is_number() {
            cfm.insert(js_text(&r["tag"]).to_uppercase(), r["max_supply_cfm"].clone());
        }
    }
    for f in ts["fans"].as_array().into_iter().flatten().chain(ts["heaters"].as_array().into_iter().flatten()) {
        let k = js_text(&f["tag"]).to_uppercase();
        if f["cfm"].is_number() && !cfm.contains_key(&k) {
            cfm.insert(k, f["cfm"].clone());
        }
    }
    units
        .into_iter()
        .map(|mut u| {
            if let Some(c) = cfm.get(&js_text(&u["tag"]).to_uppercase()) {
                u["cfm"] = c.clone();
            }
            u
        })
        .collect()
}

static DN: &[&str] = &["DN", "DOWN"];
static PIPE_NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bPIP(E|ES|ING)\b|\b(DT|CHW|HW|CW|HHW|R)[SRL]\b|REFRIGERANT|CONDENSATE|\bGAS\b").unwrap());
static DUCT_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bDUCT").unwrap());
static UP_NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)GOOSE\s*NECK|THRO?U(GH)?\s+(THE\s+)?ROOF|ROOF\s+CAP").unwrap());
static EQ_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[A-Z]{1,4}-\d[A-Z0-9-]*\b").unwrap());
static DUCT_UPDOWN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^Duct (up|down)$").unwrap());
static WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

fn air_of(t: &str) -> Option<&'static str> {
    static SA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bS/A\b|\bSUPPLY\b").unwrap());
    static RA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bR/A\b|\bRETURN\b").unwrap());
    static EA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bE/A\b|\bEXHAUST\b").unwrap());
    static OA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bO/A\b|\bOUTSIDE\s+AIR\b").unwrap());
    if SA.is_match(t) {
        Some("SA")
    } else if RA.is_match(t) {
        Some("RA")
    } else if EA.is_match(t) {
        Some("EA")
    } else if OA.is_match(t) {
        Some("OA")
    } else {
        None
    }
}

/// A design run's end point (its first or last).
fn end_pt(r: &Value, w: &str) -> Option<Pt> {
    let a = r["pts"].as_array()?;
    pt_of(if w == "start" { a.first()? } else { a.last()? })
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).jhypot(a[1] - b[1])
}

/// A plan view as a design takeoff (AlmostCAD TAKEOFF reads it with File > Open Takeoff, or AlmostTakeoff sends it).
pub fn design_takeoff(result: &SetResult, plan: &PlanView, o: &DesignOpts) -> Value {
    let ppf = plan.pt_per_ft.unwrap_or(9.0);
    let ts = &result.takeoff_schedules;
    let vav_rows: HashMap<String, Value> = ts["vav"].as_array().into_iter().flatten().map(|v| (js_text(&v["tag"]), v.clone())).collect();
    let vav_maps: HashMap<String, BTreeMap<String, Value>> = vav_rows.iter().map(|(k, v)| (k.clone(), v.as_object().map(|o| o.iter().map(|(a, b)| (a.clone(), b.clone())).collect()).unwrap_or_default())).collect();
    let air_map = result.air_type_map();
    let s = settle_plan(plan, &air_map, &vav_maps);
    let [ox, oy] = design_origin(plan);
    let ft = |p: Pt| [r2((p[0] - ox) / ppf), r2((p[1] - oy) / ppf)];
    let mut flags: Vec<String> = plan.flags.clone();
    let mut air_types = Map::new();
    for (k, t) in &result.air_types {
        air_types.insert(k.clone(), design_air_type(t));
    }
    let raw = |r: &SettledRun| &plan.runs[r.i];
    let run_with = |si: usize| s.runs.iter().position(|q| raw(q).stretches.contains(&si));
    // (round 7, a renovation) a run whose size labels all say (E) is left out: existing, not new work
    let existing_lbl: Vec<bool> = s
        .runs
        .iter()
        .map(|r| {
            let lab: Vec<&Stretch> = raw(r).stretches.iter().filter_map(|&i| plan.stretches.get(i)).filter(|st| st.label.as_ref().is_some_and(|l| !l.is_empty())).collect();
            !lab.is_empty() && lab.iter().all(|st| st.existing)
        })
        .collect();
    let end_of = |l: &Option<Link>, r: &SettledRun, which: &str| -> Value {
        let Some(l) = l else { return json!({ "k": "open" }) };
        match l.kind.as_str() {
            "tap" => {
                let Some(pi) = l.stretch.and_then(run_with) else { return json!({ "k": "open", "note": "taps into a duct not read" }) };
                if existing_lbl[pi] {
                    return json!({ "k": "open", "existing": true, "tap_existing": true });
                }
                if let Some(flare) = l.shoe {
                    let sz = if which == "start" { r.sizes.first() } else { r.sizes.last() };
                    let shape = sz.map(|s| s.shape.as_str()).filter(|s| !s.is_empty()).unwrap_or("rect");
                    return json!({ "k": "tap", "on": s.runs[pi].id, "jt": { "type": if shape == "rect" { "rect_shoe_tap" } else { "shoe_tap" } }, "flare": [num(r2(flare[0])), num(r2(flare[1]))] });
                }
                json!({ "k": "tap", "on": s.runs[pi].id })
            }
            "device" => {
                let di = l.device;
                let dv = di.and_then(|i| plan.devices.get(i).map(|d| (d, &s.devices[i].0)));
                let at = dv.and_then(|(d, _)| d.letter.as_deref()).and_then(|x| result.air_type(x));
                if let (Some((d, _)), Some(t)) = (dv, at) {
                    if t.open_end {
                        return json!({ "k": "open", "note": format!("Open ended ({} tag{})", d.letter.as_deref().unwrap_or(""), d.cfm.map(|c| format!(": balanced at {} cfm", js_num(c))).unwrap_or_default()) });
                    }
                }
                let under = if l.hidden { l.through.as_ref().and_then(|t| t.first()).and_then(|&si| run_with(si)).map(|i| s.runs[i].id.clone()) } else { None };
                let mut e = json!({ "k": "drop", "grille": dv.map(|d| d.1.clone()).unwrap_or_default() });
                if let Some(u) = under {
                    e["under"] = json!(u);
                }
                if at.is_some_and(|t| air_mount(&type_text(t))) {
                    e["mount"] = json!("end");
                }
                e
            }
            "vav" => {
                let mut e = json!({ "k": if which == "start" { "vav_out" } else { "vav_in" }, "tag": l.vav.as_ref().map(|v| v.tag.clone()).unwrap_or_default() });
                if which == "end" && r.hot_deck {
                    e["deck"] = json!("hot");
                }
                e
            }
            "cap" if l.cross_sys => {
                let p = l.cross_run.and_then(|i| s.runs.get(i));
                json!({ "k": "cap", "note": format!("Meets {} ({}), another system: check", p.map(|p| p.id.as_str()).unwrap_or("undefined"), p.and_then(|p| p.sys.as_deref()).unwrap_or("null")) })
            }
            "cap" => json!({ "k": "cap" }),
            "continues" => json!({ "k": "cap", "note": if l.crop { "Continues off this view (cut by the view's edge)" } else { "Continues off this view (break line)" } }),
            "riser" => {
                let st = plan.stretches.get(l.from.s);
                let mut lbl = st.and_then(|s| s.label.clone()).unwrap_or_default();
                if !has_word(&lbl, DN, true) && !has_word(&lbl, &["UP"], true) && ppf != 0.0 {
                    let reach = (1.2 * st.map(|s| s.d_pt).unwrap_or(0.0)).max(ppf);
                    let mut own: Vec<&almosttakeoff_ducts::Label> = plan.labels.iter().filter(|q| (has_word(&q.text, DN, true) || has_word(&q.text, &["UP"], true)) && q.at.is_some_and(|a| dist(a, l.at) <= reach)).collect();
                    own.sort_by(|a, b| dist(a.at.unwrap(), l.at).total_cmp(&dist(b.at.unwrap(), l.at)));
                    if let Some(q) = own.first() {
                        lbl = q.text.clone();
                    }
                }
                let (dn, upw) = (has_word(&lbl, DN, true), has_word(&lbl, &["UP"], true));
                let up = if dn { false } else if upw { true } else { l.up.unwrap_or(false) };
                let rs: Option<Vec<f64>> = if up && ppf != 0.0 { l.size.map(|z| z.iter().map(|v| round((v / ppf) * 12.0)).collect()) } else { None };
                let rsys = size_label(&lbl).and_then(|z| z.sys);
                let mut e = json!({ "k": if up { "riser" } else { "drop" }, "note": if up { "Duct up" } else { "Duct down" } });
                if !l.round {
                    e["_box"] = json!(true);
                }
                if let Some(rs) = rs.filter(|rs| rs.iter().all(|v| *v >= 4.0)) {
                    e["riser_size"] = crate::nums(&rs);
                }
                if let Some(rs) = rsys {
                    e["_rsys"] = json!(rs);
                }
                e
            }
            "unit" => json!({ "k": "unit", "tag": l.tag.clone().unwrap_or_default() }),
            "open" if l.existing => {
                let mut e = json!({ "k": "open", "existing": true });
                if l.tap_existing {
                    e["tap_existing"] = json!(true);
                }
                e
            }
            _ => json!({ "k": "open" }),
        }
    };
    let fragments = s.runs.iter().filter(|r| r.fragment && r.outline_of.is_none() && r.pts.len() >= 2 && r.len_ft >= 0.5).count();
    let mut outlines: Vec<String> = vec![];
    for r in &s.runs {
        if let Some(o) = &r.outline_of {
            if !outlines.contains(o) {
                outlines.push(o.clone());
            }
        }
    }
    if !outlines.is_empty() {
        flags.push(format!("Double line around {} left out: the unit's outline, not duct.", outlines.join(", ")));
    }
    let boxed: Vec<String> = plan.unit_boxes.iter().cloned().chain(plan.not_duct.iter().filter(|x| x.kind == "unit" && x.why == "tagged" && !x.text.is_empty()).map(|x| x.text.clone())).collect();
    if !boxed.is_empty() {
        let one = boxed.len() == 1;
        flags.push(format!("{} drawn as {} in the duct's pen with {}: left out of the duct runs ({}, not duct).", boxed.join(", "), if one { "a box" } else { "boxes" }, if one { "its tag" } else { "their tags" }, if one { "a unit" } else { "units" }));
    }
    flags.extend(not_duct_flags(&plan.not_duct));
    if plan.picture {
        struct Spot {
            ps: Vec<Pt>,
            cs: Vec<Pt>,
            k: String,
            text: String,
        }
        let mut spots: Vec<Spot> = vec![];
        let size_key = |t: &str| match size_label(t) {
            Some(z) => format!("{}:{}x{}:{}", z.shape, js_num(z.w), if z.d != 0.0 { js_num(z.d) } else { String::new() }, z.sys.unwrap_or_default()),
            None => t.to_string(),
        };
        let near = |a: Pt, b: Pt| dist(a, b) <= 4.0 * ppf;
        for (text, x, y, at) in &plan.free_tags {
            let (p, c, k) = (at.unwrap_or([*x, *y]), [*x, *y], size_key(text));
            match spots.iter_mut().find(|q| q.k == k && (q.ps.iter().any(|&x| near(x, p)) || q.cs.iter().any(|&x| near(x, c)))) {
                Some(sp) => {
                    sp.ps.push(p);
                    sp.cs.push(c);
                    if text.chars().count() > sp.text.chars().count() {
                        sp.text = text.clone();
                    }
                }
                None => spots.push(Spot { ps: vec![p], cs: vec![c], k, text: text.clone() }),
            }
        }
        let mut by_size: Vec<(String, String, usize)> = vec![];
        for sp in &spots {
            let t = WS.replace_all(&sp.text, " ").trim().to_string();
            match by_size.iter_mut().find(|e| e.0 == sp.k) {
                Some(e) => {
                    if t.chars().count() > e.1.chars().count() {
                        e.1 = t;
                    }
                    e.2 += 1;
                }
                None => by_size.push((sp.k.clone(), t, 1)),
            }
        }
        let list = by_size.iter().map(|e| if e.2 > 1 { format!("{} ({})", e.1, e.2) } else { e.1.clone() }).collect::<Vec<_>>().join(", ");
        flags.push(format!("This plan view is drawn as a picture (its lines are pixels; only its text, tags and leaders are lines): its ducts could not be read from it - take them off over the sheet in AlmostCAD TAKEOFF.{}", if list.is_empty() { String::new() } else { format!(" Its size tags: {list}.") }));
    }
    if fragments > 0 {
        flags.push(format!("{fragments} short piece{} of double line (under 2 ft, joined to nothing) left out: not duct, or too little to tell.", if fragments == 1 { "" } else { "s" }));
    }
    let open_pieces = |r: &SettledRun| {
        let n = r.sizes.len();
        let mut open: Vec<bool> = r.raw_sizes.iter().enumerate().map(|(k, x)| x.is_none() && !r.filled.contains(&k)).collect();
        if r.flip {
            open.reverse();
        }
        let len = |k: usize| dist(r.pts[k + 1], r.pts[k]) / ppf;
        let words = |f: f64| {
            let i = round(f * 12.0) as i64;
            format!("{}'-{}\"", i.div_euclid(12), i.rem_euclid(12))
        };
        let wide = |k: usize| r.sizes.get(k).filter(|z| z.w != 0.0).map(|z| format!("{}\" wide, ", js_num(round(z.w)))).unwrap_or_default();
        let list: Vec<String> = open
            .iter()
            .enumerate()
            .filter(|(k, o)| **o && *k < n && k + 1 < r.pts.len())
            .map(|(k, _)| if n > 1 { format!("piece {} of {n}, {}{} long", k + 1, wide(k), words(len(k))) } else { format!("{}{} long", wide(k), words(len(k))) })
            .collect();
        if list.is_empty() { String::new() } else { format!(" ({})", list.join("; ")) }
    };
    let old_runs: Vec<usize> = (0..s.runs.len()).filter(|&i| existing_lbl[i] && !s.runs[i].fragment).collect();
    if !old_runs.is_empty() {
        let tapped = old_runs.iter().any(|&oi| s.runs.iter().enumerate().any(|(qi, q)| !existing_lbl[qi] && [&q.start_l, &q.end_l].iter().any(|l| l.as_ref().is_some_and(|l| l.kind == "tap" && l.stretch.is_some_and(|st| raw(&s.runs[oi]).stretches.contains(&st))))));
        flags.push(format!("{} duct run{} labelled existing ((E)) left out: existing duct, not new work{}.", old_runs.len(), if old_runs.len() == 1 { "" } else { "s" }, if tapped { " - the new ducts off them tap existing duct" } else { "" }));
    }
    let kept: Vec<&SettledRun> = s.runs.iter().enumerate().filter(|(i, r)| !r.fragment && !existing_lbl[*i] && r.pts.len() >= 2 && r.len_ft >= 0.5).map(|(_, r)| r).collect();
    let (marks_by_run, lost) = marks_on_runs(plan, &kept, &ft, ppf);
    if lost > 0 {
        flags.push(format!("{lost} damper / access panel mark{} on no duct that was read: left out.", if lost == 1 { "" } else { "s" }));
    }
    let mut runs: Vec<Value> = kept
        .iter()
        .map(|r| {
            let main_id = r.sys_main.map(|m| s.runs[m].id.clone());
            let sys_flags: Vec<String> = r.sys_flags.iter().map(|f| f.replacen("{main}", main_id.as_deref().unwrap_or("its main"), 1)).collect();
            let conf = if r.no_size || r.cross_sys || !sys_flags.is_empty() { "review" } else { "confirmed" };
            let size_note = if r.no_size {
                format!("size not labeled: taken as drawn{}", open_pieces(r))
            } else if let Some(n) = &r.neck_of {
                format!("its unlabeled end at its {n} device's neck (the air device schedule)")
            } else if let Some(n) = &r.inlet_of {
                format!("its unlabeled end at the {n} inlet (the VAV box schedule)")
            } else {
                String::new()
            };
            let sys_note = if sys_flags.is_empty() { String::new() } else { format!("system: {}", sys_flags.join("; ")) };
            let (mat, walls, service) = made_of_run(&plan.stretches, r, raw(r));
            let mut o = json!({
                "id": r.id, "src": r.i, "sys": r.sys, "_weakSys": r.sys_strong.is_none(), "sys_from": r.sys_why.from,
                "pts": square_turns(&r.pts, 1.5, ppf / 4.0).into_iter().map(|p| pt_v(ft(p))).collect::<Vec<_>>(),
                "sizes": r.sizes.iter().map(|z| size_arr(Some(z))).collect::<Vec<_>>(), "zs": [],
                "start": end_of(&r.start_l, r, "start"), "end": end_of(&r.end_l, r, "end"),
                "note": ([size_note.as_str(), sys_note.as_str()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join("; ")),
                "_sizeNote": size_note, "dtype": null, "source_sheet": plan.sheet, "lane": "C", "confidence": conf,
                "bbox": bbox_of(&r.pts).as_array().unwrap().iter().map(|v| num(r1(v.as_f64().unwrap()))).collect::<Vec<_>>(),
            });
            if r.sys_why.from.is_empty() {
                o["sys_from"] = Value::Null;
            }
            if let Some(m) = main_id {
                o["sys_main"] = json!(m);
            }
            if let Some(m) = mat {
                o["fab"] = json!({ "material": m });
            }
            if walls.iter().any(|w| w.is_some()) {
                o["walls"] = Value::Array(walls.into_iter().map(|w| w.map(Value::String).unwrap_or(Value::Null)).collect());
            }
            if let Some(sv) = service {
                o["scope"] = json!({ "system": sv });
            }
            if let Some(acc) = marks_by_run.get(&r.id) {
                o["acc"] = Value::Array(acc.clone());
            }
            o
        })
        .collect();
    let vavs: Vec<Value> = plan
        .vavs
        .iter()
        .enumerate()
        .map(|(vi, v)| {
            let row = vav_rows.get(&v.tag);
            let at = match &v.bx {
                Some(b) => [b.x, b.y],
                None => v.lead.unwrap_or([v.x, v.y]),
            };
            let is_vav = |l: &Option<Link>| l.as_ref().and_then(|l| l.vav.as_ref()).is_some_and(|x| x.tag == v.tag);
            let inl = s.runs.iter().find(|r| r.vav_role.as_deref() == Some("inlet") && is_vav(&r.end_l));
            let out = s.runs.iter().find(|r| r.vav_role.as_deref() == Some("outlet") && is_vav(&r.start_l));
            let mut dir = [-1.0, 0.0];
            let a = inl.map(|r| r.pts[r.pts.len() - 1]);
            let b = out.map(|r| r.pts[0]);
            if let (Some(a), Some(b)) = (a, b) {
                let l = dist(a, b);
                if l > 1.0 {
                    dir = [r2((b[0] - a[0]) / l), r2((b[1] - a[1]) / l)];
                }
            }
            let cs = v.bx.as_ref().and_then(|b| b.stretch).and_then(|i| plan.stretches.get(i));
            if let (Some(cs), Some(_), Some(_)) = (cs, a, b) {
                let dn = dir[0] * cs.nrm[0] + dir[1] * cs.nrm[1];
                if dn.abs() > (35.0 * PI / 180.0).cos() {
                    let sg = if dn > 0.0 { 1.0 } else if dn < 0.0 { -1.0 } else { 0.0 };
                    dir = [r2(sg * cs.nrm[0]), r2(sg * cs.nrm[1])];
                }
            }
            let hot_in = s.runs.iter().any(|r| r.vav_role.as_deref() == Some("inlet") && r.hot_deck && is_vav(&r.end_l));
            let cold_in = s.runs.iter().any(|r| r.vav_role.as_deref() == Some("inlet") && !r.hot_deck && is_vav(&r.end_l));
            let rv = |k: &str| row.map(|r| r[k].clone()).filter(|x| !x.is_null()).unwrap_or(Value::Null);
            let hot = rv("hot_inlet_dia_in");
            let mut o = json!({ "tag": v.tag, "src": vi, "cfm": rv("cooling_cfm_max"), "min": rv("cooling_cfm_min"), "inlet": rv("inlet_dia_in"), "xy": pt_v(ft(at)), "dir": [num(dir[0]), num(dir[1])], "source_sheet": plan.sheet, "lane": "C", "confidence": if row.is_some() { "confirmed" } else { "review" }, "bbox": v.label.map(|l| Value::Array(l.iter().map(|x| num(r1(*x))).collect())).unwrap_or(Value::Null) });
            if truthy(&hot) {
                o["dual"] = json!(true);
                o["inlet_hot"] = hot.clone();
            }
            if v.existing_inlets {
                if !cold_in {
                    o["inlet_existing"] = json!(true);
                }
                if truthy(&hot) && !hot_in {
                    o["hot_inlet_existing"] = json!(true);
                }
            }
            o
        })
        .collect();
    let old_devices = s.devices.iter().zip(&plan.devices).filter(|(_, d)| d.existing).count() + plan.tags.iter().filter(|t| t.existing).map(|t| t.typ.max(1)).sum::<usize>();
    if old_devices > 0 {
        flags.push(format!("{old_devices} air device{} drawn in a lighter pen than the new ones (no type on the plan) left out: existing, not new work.", if old_devices == 1 { "" } else { "s" }));
    }
    let open_end = |letter: Option<&str>| letter.and_then(|l| result.air_type(l)).is_some_and(|t| t.open_end);
    let mut terminals: Vec<Value> = vec![];
    for (k, d) in plan.devices.iter().enumerate() {
        if d.turn_box || d.existing || open_end(d.letter.as_deref()) {
            continue;
        }
        let (tag, _, vav) = &s.devices[k];
        let t = d.letter.as_deref().and_then(|l| result.air_type(l));
        let sys = match t.and_then(|t| t.service.as_deref()) {
            Some(sv) => sys_of_service(sv),
            None => sys_of_tag(d.letter.as_deref().unwrap_or("")).unwrap_or(if t.is_some() || d.diag == "x" { "SA" } else { "RA" }),
        };
        let ok = d.how.as_deref().is_some_and(|h| !h.is_empty() && h != "size") && d.flags.is_empty() && d.cfm.is_some();
        let mut o = json!({ "tag": tag, "src": k, "type": d.letter.clone().unwrap_or_default(), "sys": sys, "cfm": opt_num(d.cfm), "xy": pt_v(ft([d.cx, d.cy])), "vav": if sys == "SA" { vav.clone().map(Value::String).unwrap_or(Value::Null) } else { Value::Null }, "vd": false, "flags": d.flags, "source_sheet": plan.sheet, "lane": "C", "confidence": if ok { "confirmed" } else { "review" }, "bbox": [num(r1(d.x0)), num(r1(d.y0)), num(r1(d.x1)), num(r1(d.y1))] });
        if let Some(n) = t.and_then(|t| t.neck_in) {
            o["neck"] = num(n);
        }
        if let Some(r) = d.room.as_ref().filter(|r| !r.is_empty()) {
            o["room"] = json!(r);
        }
        if let Some(h) = &d.how {
            o["how"] = json!(h);
        }
        if let Some(w) = d.wall {
            o["wall_at"] = pt_v(ft(w));
        }
        terminals.push(o);
    }
    // an open-ended duct's tag: the run end it points at is open on purpose
    struct OpenEnd {
        letter: String,
        cfm: Option<f64>,
        at: Pt,
        used: bool,
    }
    let mut open_ends: Vec<OpenEnd> = plan.tags.iter().filter(|t| open_end(Some(&t.letter))).map(|t| OpenEnd { letter: t.letter.clone(), cfm: t.cfm, at: ft(t.leader.unwrap_or([t.cx, t.cy])), used: false }).collect();
    for r in runs.iter_mut() {
        for w in ["start", "end"] {
            let k = s_of(&r[w]["k"]).to_string();
            if k != "open" && k != "cap" {
                continue;
            }
            let p = end_pt(r, w).unwrap();
            let best = open_ends.iter().enumerate().filter(|(_, o)| dist(o.at, p) <= 3.0).min_by(|a, b| dist(a.1.at, p).total_cmp(&dist(b.1.at, p))).map(|(i, _)| i);
            let Some(bi) = best else { continue };
            open_ends[bi].used = true;
            let m = &open_ends[bi];
            r[w] = json!({ "k": "open", "note": format!("Open ended ({} tag{})", m.letter, m.cfm.map(|c| format!(": balanced at {} cfm", js_num(c))).unwrap_or_default()) });
        }
    }
    let lost_x = open_ends.iter().filter(|o| !o.used).count();
    if lost_x > 0 {
        flags.push(format!("{lost_x} open-ended duct tag{} ({}) at no duct end that was read: check those ends by hand.", if lost_x == 1 { "" } else { "s" }, open_ends[0].letter));
    }
    for (ti, tg) in plan.tags.iter().enumerate() {
        if open_end(Some(&tg.letter)) || tg.existing {
            continue;
        }
        if tg.devices.len() >= tg.typ {
            continue;
        }
        if !tg.devices.is_empty() {
            flags.push(format!("Tag {}{} says TYP {}; {} found at its leader{}: the others are typical of it elsewhere.", tg.letter, tg.cfm.map(|c| format!(" {}", js_num(c))).unwrap_or_default(), tg.typ, tg.devices.len(), if tg.devices.len() == 1 { "" } else { "s" }));
            continue;
        }
        let missing = tg.typ - tg.devices.len();
        let t = result.air_type(&tg.letter);
        let l = if tg.letter.is_empty() { "U".to_string() } else { tg.letter.clone() };
        for i in 0..missing {
            let mut n = terminals.iter().filter(|x| { let ty = s_of(&x["type"]); (if ty.is_empty() { "U" } else { ty }) == l }).count() + 1;
            while terminals.iter().any(|x| s_of(&x["tag"]) == format!("{l}-{n}")) {
                n += 1;
            }
            let sys = match t.and_then(|t| t.service.as_deref()) {
                Some(sv) => sys_of_service(sv),
                None => sys_of_tag(&tg.letter).unwrap_or("SA"),
            };
            let mut fl = vec!["counted from its tag: the symbol was not found".to_string()];
            if tg.unknown_type {
                fl.push(format!("type {} is not on the air device schedule", tg.letter));
            }
            let mut o = json!({ "tag": format!("{l}-{n}"), "src": format!("tag{ti}.{i}"), "type": tg.letter, "sys": sys, "cfm": opt_num(tg.cfm), "xy": pt_v(ft(tg.leader.unwrap_or([tg.cx, tg.cy]))), "vav": null, "vd": false, "how": "tag", "flags": fl, "source_sheet": plan.sheet, "lane": "C", "confidence": "review", "bbox": [num(r1(tg.cx - tg.r)), num(r1(tg.cy - tg.r)), num(r1(tg.cx + tg.r)), num(r1(tg.cy + tg.r))] });
            if let Some(nk) = t.and_then(|t| t.neck_in) {
                o["neck"] = num(nk);
            }
            terminals.push(o);
        }
    }
    // the air devices left out as existing, listed with their own tags
    let mut existing_terminals: Vec<Value> = vec![];
    let next_u = |terminals: &[Value], ex: &[Value]| {
        let mut n = 1;
        while terminals.iter().chain(ex).any(|x| s_of(&x["tag"]) == format!("U-{n}")) {
            n += 1;
        }
        format!("U-{n}")
    };
    let old_why = "existing: drawn in a lighter pen than the new ones, with no type - left out (Accept puts it in the takeoff)";
    for (k, d) in plan.devices.iter().enumerate() {
        if !d.existing || d.turn_box {
            continue;
        }
        let tag = next_u(&terminals, &existing_terminals);
        let mut o = json!({ "tag": tag, "src": k, "type": d.letter.clone().unwrap_or_default(), "sys": if d.diag == "x" { "SA" } else { "RA" }, "cfm": opt_num(d.cfm), "xy": pt_v(ft([d.cx, d.cy])), "vav": null, "vd": false, "flags": [old_why], "source_sheet": plan.sheet, "lane": "C", "confidence": "review", "existing": true, "bbox": [num(r1(d.x0)), num(r1(d.y0)), num(r1(d.x1)), num(r1(d.y1))] });
        if let Some(r) = d.room.as_ref().filter(|r| !r.is_empty()) {
            o["room"] = json!(r);
        }
        if let Some(h) = &d.how {
            o["how"] = json!(h);
        }
        existing_terminals.push(o);
    }
    for (ti, tg) in plan.tags.iter().enumerate() {
        if !tg.existing {
            continue;
        }
        for i in 0..tg.typ.max(1) {
            let tag = next_u(&terminals, &existing_terminals);
            existing_terminals.push(json!({ "tag": tag, "src": format!("tag{ti}.{i}"), "type": "", "sys": "SA", "cfm": opt_num(tg.cfm), "xy": pt_v(ft(tg.leader.unwrap_or([tg.cx, tg.cy]))), "vav": null, "vd": false, "how": "tag", "flags": [old_why], "source_sheet": plan.sheet, "lane": "C", "confidence": "review", "existing": true, "bbox": [num(r1(tg.cx - tg.r)), num(r1(tg.cy - tg.r)), num(r1(tg.cx + tg.r)), num(r1(tg.cy + tg.r))] }));
        }
    }
    // a grille counted from its tag beside a duct that ends in a box with a slash, or beside a bare end of its system
    for ti in 0..terminals.len() {
        let t = terminals[ti].clone();
        let at0 = result.air_type(s_of(&t["type"]));
        let sidewall = at0.is_some_and(|a| air_mount(&type_text(a)));
        let tsys = s_of(&t["sys"]).to_string();
        if s_of(&t["how"]) != "tag" || (tsys == "SA" && !sidewall) {
            continue;
        }
        let txy = pt_of(&t["xy"]).unwrap();
        let mut best: Option<(usize, &str, Pt, f64, bool)> = None;
        for (ri, r) in runs.iter().enumerate() {
            for w in ["start", "end"] {
                let e = &r[w];
                let k = s_of(&e["k"]);
                let bx = (k == "riser" || k == "drop") && truthy(&e["_box"]);
                let rsys = s_of(&r["sys"]);
                let bare = (k == "cap" || k == "open") && !truthy(&e["note"]) && (weak(r) || rsys == tsys || (tsys == "RA" && rsys == "EA"));
                if !bx && !bare {
                    continue;
                }
                let p = end_pt(r, w).unwrap();
                let dd = dist(p, txy) + if bx { 0.0 } else { 0.5 };
                if dd <= 3.0 && best.as_ref().is_none_or(|b| dd < b.3) {
                    best = Some((ri, w, p, dd, bx));
                }
            }
        }
        let Some((ri, w, p, _, bx)) = best else { continue };
        let ttag = s_of(&t["tag"]).to_string();
        runs[ri][w] = if bx { json!({ "k": "drop", "grille": ttag }) } else { json!({ "k": "drop", "grille": ttag, "mount": "end" }) };
        if weak(&runs[ri]) && s_of(&runs[ri]["sys"]) == "SA" && tsys != "SA" {
            let old = s_of(&runs[ri]["id"]).to_string();
            runs[ri]["sys"] = json!(tsys);
            let mut n = 1;
            while runs.iter().any(|q| s_of(&q["id"]) == format!("{tsys}-{n}")) {
                n += 1;
            }
            let nid = format!("{tsys}-{n}");
            runs[ri]["id"] = json!(nid);
            let sn = s_of(&runs[ri]["_sizeNote"]).to_string();
            let sysn = format!("system: its device ({ttag}, counted from its tag) is {}", sys_word(&tsys));
            runs[ri]["note"] = Value::String([sn.as_str(), sysn.as_str()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join("; "));
            runs[ri]["sys_from"] = json!(if at0.and_then(|a| a.service.as_ref()).is_some() { "device" } else { "tag" });
            for q in runs.iter_mut() {
                for qw in ["start", "end"] {
                    if s_of(&q[qw]["on"]) == old {
                        q[qw]["on"] = json!(nid);
                    }
                }
            }
        }
        let rid = s_of(&runs[ri]["id"]).to_string();
        if bx {
            terminals[ti]["xy"] = pt_v(p);
        }
        terminals[ti]["flags"] = json!([if bx { format!("its symbol: the box with a slash at the end of {rid} (drawn like a riser)") } else { format!("on the end of {rid} (its symbol not found): check") }]);
    }
    // a run whose system nothing strong gave: a riser's label at its end, or a louver its end meets, names its air
    let louvers: Vec<(Pt, String)> = plan.louvers.iter().map(|v| (ft(v.at), v.sys.clone())).collect();
    let rename = |runs: &mut Vec<Value>, ri: usize, sys: &str, why: &str| {
        if s_of(&runs[ri]["sys"]) == sys {
            return;
        }
        let old = s_of(&runs[ri]["id"]).to_string();
        runs[ri]["sys"] = json!(sys);
        let mut n = 1;
        while runs.iter().any(|q| s_of(&q["id"]) == format!("{sys}-{n}")) {
            n += 1;
        }
        let nid = format!("{sys}-{n}");
        runs[ri]["id"] = json!(nid);
        runs[ri]["sys_from"] = json!(why);
        let sn = s_of(&runs[ri]["_sizeNote"]).to_string();
        let what = if why == "fan" { format!("system: {}, by the fan it ends at", sys_word(sys)) } else { format!("system: {} says {}", if why == "riser" { "its riser's label" } else { "the louver it ends at" }, sys_word(sys)) };
        runs[ri]["note"] = Value::String([sn.as_str(), what.as_str()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join("; "));
        for q in runs.iter_mut() {
            for w in ["start", "end"] {
                if s_of(&q[w]["on"]) == old {
                    q[w]["on"] = json!(nid);
                }
            }
        }
    };
    let near_louver = |p: Pt, e: &Value| -> Option<String> {
        let k = s_of(&e["k"]);
        if !(k == "open" || k == "cap" || k == "unit") {
            return None;
        }
        louvers.iter().filter(|v| dist(v.0, p) <= 3.0).min_by(|a, b| dist(a.0, p).total_cmp(&dist(b.0, p))).map(|v| v.1.clone())
    };
    for ri in 0..runs.len() {
        if !weak(&runs[ri]) {
            continue;
        }
        let rs = [&runs[ri]["start"]["_rsys"], &runs[ri]["end"]["_rsys"]].into_iter().find(|v| truthy(v)).map(|v| s_of(v).to_string());
        if let Some(rs) = rs {
            rename(&mut runs, ri, &rs, "riser");
            continue;
        }
        let lv = near_louver(end_pt(&runs[ri], "start").unwrap(), &runs[ri]["start"]).or_else(|| near_louver(end_pt(&runs[ri], "end").unwrap(), &runs[ri]["end"]));
        if let Some(lv) = lv {
            rename(&mut runs, ri, &lv, "louver");
        }
    }
    // an inline fan moves the air: a run ending on a fan whose system nothing strong gave takes the system of a run on
    // the fan whose system is sure
    let mut ren = rename;
    systems_across_fans(&mut runs, &mut ren);
    // a run ending at a fan of one air is that air (by its tag within 3 ft of the end)
    let fans: Vec<(String, Pt)> = plan.equipment.iter().map(|e| (e.tag.clone(), ft([e.x, e.y]))).collect();
    systems_at_fans(&mut runs, &mut ren, &fans);
    let rename = ren;
    // what taps a renamed run (with nothing of its own) follows it
    for _ in 0..3 {
        for ri in 0..runs.len() {
            if !weak(&runs[ri]) || named_by(&runs[ri]) {
                continue;
            }
            let on = [&runs[ri]["start"]["on"], &runs[ri]["end"]["on"]].into_iter().find(|v| truthy(v)).map(|v| s_of(v).to_string());
            let m = on.and_then(|on| runs.iter().find(|q| s_of(&q["id"]) == on)).filter(|m| named_by(m) && m["sys"] != runs[ri]["sys"]).map(|m| (s_of(&m["sys"]).to_string(), s_of(&m["sys_from"]).to_string()));
            if let Some((sy, why)) = m {
                rename(&mut runs, ri, &sy, &why);
            }
        }
    }
    for r in runs.iter_mut() {
        for w in ["start", "end"] {
            del(&mut r[w], "_box");
            del(&mut r[w], "_rsys");
        }
        del(r, "_weakSys");
        del(r, "_sizeNote");
    }
    // the keynotes the plan's tags point at: at a duct's open end or riser, what it says; on a duct, a note on it
    let eq_tags: HashSet<String> = ["fans", "rtu", "heaters"].iter().flat_map(|k| ts[*k].as_array().cloned().unwrap_or_default()).map(|e| js_text(&e["tag"])).collect();
    let mut taken: HashSet<String> = HashSet::new();
    let mut keyed: Vec<&almosttakeoff_ducts::keynotes::KeyedTag> = plan.keyed.iter().collect();
    keyed.sort_by_key(|k| if k.tips.is_empty() { 1 } else { 0 });
    for k in keyed {
        let Some(text) = k.text.as_deref() else { continue };
        if text.is_empty() || (!DUCT_WORD.is_match(text) && PIPE_NOTE.is_match(text)) {
            continue;
        }
        let word = format!("Keynote {}: {}", k.n, WS.replace_all(text, " ").trim());
        let air = air_of(text);
        let bare = k.tips.is_empty();
        let targets: Vec<(Pt, f64)> = if !bare { k.tips.iter().map(|t| (ft(*t), 1.5)).collect() } else { vec![(ft(k.at), k.r / ppf + if k.round { 4.5 } else { 3.0 })] };
        for (q, reach) in targets {
            let mut best: Option<(usize, &str, f64)> = None;
            for (ri, r) in runs.iter().enumerate() {
                for w in ["start", "end"] {
                    let e = &r[w];
                    let ek = s_of(&e["k"]);
                    if ek != "open" && ek != "riser" && ek != "cap" && !(ek == "drop" && e.get("grille").is_none_or(|g| g.is_null())) {
                        continue;
                    }
                    if bare && ((ek == "open" && truthy(&e["existing"])) || taken.contains(&format!("{}:{w}", s_of(&r["id"])))) {
                        continue;
                    }
                    let p = end_pt(r, w).unwrap();
                    let dd = dist(p, q);
                    let score = dd + if air.is_some_and(|a| s_of(&r["sys"]) != a) { 2.0 } else { 0.0 };
                    if dd <= reach && best.as_ref().is_none_or(|b| score < b.2) {
                        best = Some((ri, w, score));
                    }
                }
            }
            if let Some((ri, w, _)) = best {
                let e = runs[ri][w].clone();
                taken.insert(format!("{}:{w}", s_of(&runs[ri]["id"])));
                let up = has_word(text, &["UP"], true) || UP_NOTE.is_match(text);
                let down = !up && has_word(text, DN, true);
                let tag = EQ_TAG.find_iter(text).map(|m| m.as_str().to_string()).find(|t| eq_tags.contains(t));
                let ek = s_of(&e["k"]).to_string();
                let turn = ek == "riser" || ek == "drop";
                if (up || down) && !turn && !(ek == "cap" && truthy(&e["note"])) {
                    let mut n = json!({ "k": "riser", "note": word });
                    if let Some(t) = &tag {
                        n["tag"] = json!(t);
                    }
                    runs[ri][w] = n;
                } else if turn {
                    let note = s_of(&e["note"]);
                    let mut n = e.clone();
                    n["note"] = json!(if !note.is_empty() && !DUCT_UPDOWN.is_match(note) { format!("{note} · {word}") } else { word.clone() });
                    if let Some(t) = &tag {
                        if !truthy(&e["tag"]) {
                            n["tag"] = json!(t);
                        }
                    }
                    runs[ri][w] = n;
                } else if ek == "open" && !truthy(&e["note"]) {
                    runs[ri][w]["note"] = json!(word);
                }
                continue;
            }
            let mut on: Vec<(usize, Near)> = runs.iter().enumerate().filter_map(|(ri, r)| nearest_on_run(r, q).filter(|n| n.dist <= n.half + 1.0).map(|n| (ri, n))).collect();
            on.sort_by(|a, b| a.1.dist.total_cmp(&b.1.dist));
            if let Some((ri, _)) = on.first() {
                let note = s_of(&runs[*ri]["note"]).to_string();
                if !note.contains(&word) {
                    runs[*ri]["note"] = json!(if note.is_empty() { word.clone() } else { format!("{note} · {word}") });
                }
            }
        }
    }
    let rooms: Vec<Value> = plan.rooms.iter().map(|rm| { let f = ft([rm.x, rm.y]); json!([rm.number, rm.name, num(f[0]), num(f[1])]) }).collect();
    let mut unit_shapes: Vec<UnitShape> = plan.unit_shapes.clone();
    for r in s.runs.iter().filter(|r| r.outline_of.is_some()) {
        if let Some(st) = raw(r).stretches.first().and_then(|&i| plan.stretches.get(i)) {
            let mut u = UnitShape::of(r.outline_of.as_deref().unwrap(), st);
            u.beside = false;
            unit_shapes.push(u);
        }
    }
    let unit_ends: Vec<(String, Pt)> = s.runs.iter().flat_map(|r| [(&r.start_l, r.pts.first().copied()), (&r.end_l, r.pts.last().copied())].into_iter().filter_map(|(l, p)| l.as_ref().filter(|l| l.kind == "unit").and_then(|l| Some((l.tag.clone().unwrap_or_default(), p?))))).collect();
    tees_at_elbows(&mut runs);
    let look = runs.iter().filter(|r| s_of(&r["confidence"]) == "review").count();
    if look > 0 {
        flags.push(look_flag(look));
    }
    let scale = plan.scale_read.clone().unwrap_or_else(|| plan.scale.clone());
    let mut sheet = json!({ "name": plan.sheet, "file": o.file, "page": plan.page, "scale": scale, "pt_per_ft": num(ppf) });
    for (k, v) in sheet_placement(plan, ox, oy) {
        sheet[k] = v;
    }
    if let Some(vp) = view_on_page(plan) {
        sheet["view_pt"] = crate::nums(&vp);
    }
    let job = if o.job.is_empty() { format!("{} {}", plan.sheet, plan.view).trim().to_string() } else { o.job.clone() };
    let mut d = json!({
        "job": job, "job_no": o.number, "rev": "", "engine": format!("AlmostTakeoff {ENGINE_VERSION}"),
        "source": format!("{} {} ({})", if o.file.is_empty() { "drawing set" } else { o.file.as_str() }, plan.sheet, plan.view), "ref": "",
        "sheet": sheet, "scope": { "drawing": plan.sheet }, "air_types": air_types, "runs": runs, "vavs": vavs, "terminals": terminals,
        "collars": [], "rooms": rooms, "schedules": if ts.is_null() { json!({}) } else { ts.clone() }, "flags": flags,
    });
    if !existing_terminals.is_empty() {
        d["existing_terminals"] = Value::Array(existing_terminals);
    }
    if !unit_shapes.is_empty() {
        d["units"] = Value::Array(with_schedule_cfm(units_of(&unit_shapes, &ft, ppf, &unit_ends), ts));
    }
    if result.vd_runouts {
        d["vd_runouts"] = json!(true);
    }
    if let Some(sp) = &result.spec {
        let mut o = json!({ "said": sp.said.iter().take(4).cloned().collect::<Vec<_>>() });
        if let Some(c) = sp.clear_inside {
            o["clear_inside"] = json!(c);
        }
        if let Some(l) = sp.liner_in.filter(|l| *l != 0.0) {
            o["liner_in"] = num(l);
        }
        d["spec"] = o;
    }
    if !plan.symbols.is_empty() {
        d["symbols"] = Value::Array(plan.symbols.iter().map(|sy| json!({ "name": sy.name, "at": pt_v(ft(sy.at)), "rot": num(sy.rot), "mirror": sy.mirror, "sure": sy.hit >= sy.n, "words": sy.words })).collect());
    }
    d
}
