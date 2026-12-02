//! Reading DXF drawings (dxf.js): the group code / value pairs into the header, the layers and text styles, the
//! blocks, the entities and the layouts. Entities read: LINE, CIRCLE, ARC, ELLIPSE, LWPOLYLINE, POLYLINE (with its
//! VERTEXes), SPLINE, TEXT, MTEXT (formatting codes taken out), ATTRIB / ATTDEF, INSERT (with its attributes),
//! DIMENSION, SOLID, POINT, VIEWPORT, HATCH (its boundary loops), ACAD_TABLE, LEADER and MULTILEADER; others are kept
//! by type with the common fields only.

use almosttakeoff_model::JsHypot;
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

/// JS Number(v) as dxf.js reads a value: a finite number, else 0.
pub fn num(v: &str) -> f64 {
    let t = v.trim();
    if t.is_empty() {
        return 0.0;
    }
    match t.parse::<f64>() {
        Ok(x) if x.is_finite() => x,
        _ => 0.0,
    }
}

fn num_opt(v: Option<&String>) -> f64 {
    v.map(|s| num(s)).unwrap_or(0.0)
}

/// JS parseInt(s, 10): the leading integer, or None.
fn parse_int(s: &str) -> Option<i64> {
    let t = s.trim();
    let (neg, rest) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let d: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if d.is_empty() {
        return None;
    }
    let v: i64 = d.parse().ok()?;
    Some(if neg { -v } else { v })
}

/// The DXF text as (code, value) pairs: a value is its line with trailing white space off; a stray line is skipped.
pub fn dxf_pairs(text: &str) -> Vec<(i64, String)> {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines: Vec<&str> = vec![];
    let mut rest = t;
    loop {
        match rest.find(['\r', '\n']) {
            Some(i) => {
                lines.push(&rest[..i]);
                let skip = if rest[i..].starts_with("\r\n") { 2 } else { 1 };
                rest = &rest[i + skip..];
            }
            None => {
                lines.push(rest);
                break;
            }
        }
    }
    let mut out = vec![];
    let mut i: i64 = 0;
    while (i + 1) < lines.len() as i64 {
        let iu = i as usize;
        match parse_int(lines[iu]) {
            Some(code) => out.push((code, lines[iu + 1].trim_end().to_string())),
            None => {
                i -= 1;
            }
        }
        i += 2;
    }
    out
}

static RE_STACK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\S([^;^#/]*)[\^#/]([^;]*);").unwrap());
static RE_ARG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\[fFHWQTCcAp][^;\\]*;").unwrap());
static RE_SIMPLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\[LlOoKkNn]").unwrap());
static RE_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"%%(\d{3})").unwrap());
static RE_UNI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\U\+([0-9A-Fa-f]{4})").unwrap());

/// MTEXT's text without its formatting: \P new line, \~ space, {\fArial|b0;...} and \H1.2; \C1; \A1; groups, %%c etc.
pub fn mtext_plain(s: &str) -> String {
    let t = s.replace("\\P", "\n").replace("\\~", " ");
    let t = RE_STACK.replace_all(&t, "$1/$2").into_owned();
    let t = RE_ARG.replace_all(&t, "").into_owned();
    let t = RE_SIMPLE.replace_all(&t, "").into_owned();
    let t = t.replace("\\\\", "\\").replace("\\{", "{").replace("\\}", "}");
    let t: String = t.chars().filter(|&c| c != '{' && c != '}').collect();
    special_chars(&t)
}

fn from_char_code(n: u32) -> String {
    char::from_u32(n & 0xffff).map(String::from).unwrap_or_else(|| "\u{fffd}".into())
}

/// DXF's %% codes and \U+nnnn; every diameter character written Ø (U+00D8), as the size labels read it.
pub fn special_chars(s: &str) -> String {
    let t = s.replace("%%c", "\u{d8}").replace("%%C", "\u{d8}").replace("%%d", "\u{b0}").replace("%%D", "\u{b0}").replace("%%p", "\u{b1}").replace("%%P", "\u{b1}");
    let t = ["%%u", "%%U", "%%o", "%%O"].iter().fold(t, |a, k| a.replace(k, ""));
    let t = RE_CODE.replace_all(&t, |c: &regex::Captures| from_char_code(c[1].parse().unwrap_or(0))).into_owned();
    let t = RE_UNI.replace_all(&t, |c: &regex::Captures| from_char_code(u32::from_str_radix(&c[1], 16).unwrap_or(0))).into_owned();
    t.replace(['\u{2300}', '\u{2205}'], "\u{d8}")
}

/// A point.
pub type P2 = [f64; 2];

/// One entity (the fields its type has; the rest at their defaults).
#[derive(Clone, Debug, Default)]
pub struct Ent {
    pub ty: String,
    pub layer: String,
    pub color: f64,
    pub linetype: String,
    pub lineweight: f64,
    pub paper: f64,
    pub layout: Option<String>,
    pub handle: Option<String>,
    pub owner: Option<String>,
    pub hidden: f64,
    pub true_color: Option<f64>,
    // geometry
    pub a: P2,
    pub b: P2,
    pub p: P2,
    pub c: P2,
    pub r: f64,
    pub a0: f64,
    pub a1: f64,
    pub major: P2,
    pub ratio: f64,
    pub t0: f64,
    pub t1: f64,
    pub pts: Vec<[f64; 3]>,
    pub closed: bool,
    pub width: f64,
    pub ctrl: Vec<P2>,
    pub fit: Vec<P2>,
    pub degree: f64,
    pub flags: f64,
    pub bulge: f64,
    // text
    pub p2: Option<P2>,
    pub h: f64,
    pub text: String,
    pub rot: f64,
    pub wf: f64,
    pub style: String,
    pub halign: f64,
    pub valign: f64,
    pub tag: String,
    pub invisible: bool,
    pub w: f64,
    pub attach: f64,
    pub ls: f64,
    // inserts
    pub block: String,
    pub sx: f64,
    pub sy: f64,
    pub cols: f64,
    pub rows: f64,
    pub dc: f64,
    pub dr: f64,
    pub attribs_follow: bool,
    pub attribs: Vec<Ent>,
    pub measured: f64,
    // viewports
    pub view: P2,
    pub view_h: f64,
    pub twist: f64,
    pub status: f64,
    pub id: f64,
    pub clip_by: Option<String>,
    pub off: bool,
    pub frozen_layers: Vec<String>,
    // hatches, leaders
    pub pattern: String,
    pub solid: bool,
    pub loops: Vec<Vec<P2>>,
    pub arrow: bool,
    pub leaders: Vec<Vec<P2>>,
    /// A MULTILEADER's text place (None: none).
    pub mp: Option<P2>,
}

fn read_entity(ty: &str, pairs: &[(i64, String)]) -> Ent {
    let mut e = Ent { ty: ty.to_string(), layer: "0".into(), color: 256.0, linetype: "BYLAYER".into(), lineweight: -1.0, ..Default::default() };
    struct Pt {
        x: f64,
        y: f64,
        bulge: Option<f64>,
    }
    let mut pts: Vec<Pt> = vec![];
    let mut fit: Vec<Pt> = vec![];
    let mut xs: HashMap<i64, String> = HashMap::new();
    let mut texts: Vec<&str> = vec![];
    let mut cur = false;
    for (c, v) in pairs {
        let c = *c;
        match c {
            8 => {
                e.layer = v.clone();
                continue;
            }
            62 => {
                e.color = num(v);
                continue;
            }
            6 => {
                e.linetype = v.clone();
                continue;
            }
            370 => {
                e.lineweight = num(v);
                continue;
            }
            67 => {
                e.paper = num(v);
                continue;
            }
            410 => {
                e.layout = Some(v.clone());
                continue;
            }
            5 => {
                e.handle = Some(v.clone());
                continue;
            }
            330 => {
                e.owner = Some(v.clone());
                continue;
            }
            39 | 48 => continue,
            60 => {
                e.hidden = num(v);
                continue;
            }
            420 => {
                e.true_color = Some(num(v));
                continue;
            }
            _ => {}
        }
        if ty == "VIEWPORT" && c == 341 {
            e.frozen_layers.push(v.clone());
            continue;
        }
        if ty == "HATCH" || ty == "MULTILEADER" || ty == "MLEADER" {
            continue;
        }
        if ty == "LEADER" && (c == 10 || c == 20) {
            if c == 10 {
                pts.push(Pt { x: num(v), y: 0.0, bulge: None });
            } else if let Some(p) = pts.last_mut() {
                p.y = num(v);
            }
            continue;
        }
        if ty == "LWPOLYLINE" || ty == "SPLINE" {
            if c == 10 {
                pts.push(Pt { x: num(v), y: 0.0, bulge: None });
                cur = true;
                continue;
            }
            if c == 20 && cur {
                pts.last_mut().unwrap().y = num(v);
                continue;
            }
            if c == 42 && cur && ty == "LWPOLYLINE" {
                pts.last_mut().unwrap().bulge = Some(num(v));
                continue;
            }
            if ty == "SPLINE" && c == 11 {
                fit.push(Pt { x: num(v), y: 0.0, bulge: None });
                continue;
            }
            if ty == "SPLINE" && c == 21 && !fit.is_empty() {
                fit.last_mut().unwrap().y = num(v);
                continue;
            }
        }
        if ty == "MTEXT" && (c == 1 || c == 3) {
            texts.push(v);
            continue;
        }
        xs.entry(c).or_insert_with(|| v.clone());
    }
    let x = |k: i64| num_opt(xs.get(&k));
    let pp = |a: i64, b: i64| [x(a), x(b)];
    let has = |k: i64| xs.contains_key(&k);
    match ty {
        "LINE" => {
            e.a = pp(10, 20);
            e.b = pp(11, 21);
        }
        "POINT" => e.p = pp(10, 20),
        "CIRCLE" => {
            e.c = pp(10, 20);
            e.r = x(40);
        }
        "ARC" => {
            e.c = pp(10, 20);
            e.r = x(40);
            e.a0 = x(50);
            e.a1 = x(51);
        }
        "ELLIPSE" => {
            e.c = pp(10, 20);
            e.major = pp(11, 21);
            e.ratio = if x(40) != 0.0 { x(40) } else { 1.0 };
            e.t0 = x(41);
            e.t1 = if has(42) { x(42) } else { 2.0 * std::f64::consts::PI };
        }
        "LWPOLYLINE" => {
            e.pts = pts.iter().map(|p| [p.x, p.y, p.bulge.unwrap_or(0.0)]).collect();
            e.closed = (x(70) as i64) & 1 == 1;
            e.width = x(43);
        }
        "SPLINE" => {
            e.ctrl = pts.iter().map(|p| [p.x, p.y]).collect();
            e.fit = fit.iter().map(|p| [p.x, p.y]).collect();
            e.closed = (x(70) as i64) & 1 == 1;
            e.degree = if x(71) != 0.0 { x(71) } else { 3.0 };
        }
        "TEXT" | "ATTRIB" | "ATTDEF" => {
            e.p = pp(10, 20);
            e.p2 = has(11).then(|| pp(11, 21));
            e.h = x(40);
            e.text = special_chars(xs.get(&1).map(String::as_str).unwrap_or(""));
            e.rot = x(50);
            e.wf = if has(41) { x(41) } else { 1.0 };
            e.style = xs.get(&7).cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "STANDARD".into());
            e.halign = x(72);
            e.valign = x(if ty == "TEXT" { 73 } else { 74 });
            e.tag = xs.get(&2).cloned().unwrap_or_default();
            if ty != "TEXT" && (x(70) as i64) & 1 != 0 {
                e.invisible = true;
            }
        }
        "MTEXT" => {
            e.p = pp(10, 20);
            e.h = x(40);
            e.w = x(41);
            e.attach = if x(71) != 0.0 { x(71) } else { 1.0 };
            e.style = xs.get(&7).cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "STANDARD".into());
            e.text = mtext_plain(&texts.concat());
            e.ls = if has(44) { if x(44) != 0.0 { x(44) } else { 1.0 } } else { 1.0 };
            e.rot = if has(50) { x(50) } else if has(11) { x(21).atan2(x(11)) * 180.0 / std::f64::consts::PI } else { 0.0 };
        }
        "INSERT" => {
            e.block = xs.get(&2).cloned().unwrap_or_default();
            e.p = pp(10, 20);
            e.sx = if has(41) { x(41) } else { 1.0 };
            e.sy = if has(42) { x(42) } else { 1.0 };
            e.rot = x(50);
            e.cols = if x(70) != 0.0 { x(70) } else { 1.0 };
            e.rows = if x(71) != 0.0 { x(71) } else { 1.0 };
            e.dc = x(44);
            e.dr = x(45);
            e.attribs_follow = x(66) == 1.0;
        }
        "POLYLINE" => {
            e.closed = (x(70) as i64) & 1 == 1;
            e.flags = x(70);
        }
        "VERTEX" => {
            e.p = pp(10, 20);
            e.bulge = x(42);
            e.flags = x(70);
        }
        "DIMENSION" => {
            e.block = xs.get(&2).cloned().unwrap_or_default();
            e.p = pp(10, 20);
            e.text = special_chars(xs.get(&1).map(String::as_str).unwrap_or(""));
            e.measured = x(42);
        }
        "SOLID" | "TRACE" | "3DFACE" => e.pts = vec![[x(10), x(20), 0.0], [x(11), x(21), 0.0], [x(13), x(23), 0.0], [x(12), x(22), 0.0]],
        "VIEWPORT" => {
            e.c = pp(10, 20);
            e.w = x(40);
            e.h = x(41);
            e.id = x(69);
            e.view = pp(12, 22);
            e.view_h = x(45);
            e.twist = x(51);
            e.status = x(68);
            e.flags = x(90);
            let fl = e.flags as i64;
            e.clip_by = if fl & 65536 != 0 { xs.get(&340).cloned().filter(|s| !s.is_empty()) } else { None };
            e.off = fl & 131072 != 0 || e.status == 0.0;
        }
        "HATCH" => {
            let (pattern, solid, loops) = hatch_of(pairs);
            e.pattern = pattern;
            e.solid = solid;
            e.loops = loops;
        }
        "ACAD_TABLE" => {
            e.block = xs.get(&2).cloned().unwrap_or_default();
            e.p = pp(10, 20);
            e.sx = 1.0;
            e.sy = 1.0;
            e.rot = if has(11) { x(21).atan2(x(11)) * 180.0 / std::f64::consts::PI } else { 0.0 };
        }
        "LEADER" => {
            e.pts = pts.iter().map(|p| [p.x, p.y, 0.0]).collect();
            e.arrow = x(71) == 1.0;
        }
        "MULTILEADER" | "MLEADER" => {
            mleader_of(pairs, &mut e);
            e.ty = "MULTILEADER".into();
        }
        _ => {}
    }
    e
}

/// Points along an arc (degrees, counter-clockwise from a0 to a1; ccw false runs the other way), one every 10 degrees
/// or less.
pub fn arc_points(cx: f64, cy: f64, r: f64, a0: f64, a1: f64, ccw: bool) -> Vec<P2> {
    let (s, mut e) = if ccw { (a0, a1) } else { (-a0, -a1) };
    while e <= s {
        e += 360.0;
    }
    let n = 2f64.max(((e - s) / 10.0).ceil()) as usize;
    (0..=n).map(|k| {
        let t = ((s + ((e - s) * k as f64) / n as f64) * std::f64::consts::PI) / 180.0;
        if ccw { [cx + r * t.cos(), cy + r * t.sin()] } else { [cx + r * (-t).cos(), cy + r * (-t).sin()] }
    }).collect()
}

/// A polyline's points with its bulges turned into arcs (a hatch's outline: a polygon).
pub fn bulged_points(vs: &[[f64; 3]], closed: bool) -> Vec<P2> {
    let mut out = vec![];
    if vs.is_empty() {
        return out;
    }
    let n = if closed { vs.len() } else { vs.len() - 1 };
    for i in 0..n {
        let p = vs[i];
        let q = vs[(i + 1) % vs.len()];
        out.push([p[0], p[1]]);
        let b = p[2];
        if b == 0.0 {
            continue;
        }
        let th = 4.0 * b.atan();
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let l = dx.jhypot(dy);
        if l < 1e-12 {
            continue;
        }
        let r = l / (2.0 * (th.abs() / 2.0).sin());
        let off = r * (th.abs() / 2.0).cos() * b.signum();
        let cx = (p[0] + q[0]) / 2.0 - (dy / l) * off;
        let cy = (p[1] + q[1]) / 2.0 + (dx / l) * off;
        let a0 = (p[1] - cy).atan2(p[0] - cx) * 180.0 / std::f64::consts::PI;
        let a1 = (q[1] - cy).atan2(q[0] - cx) * 180.0 / std::f64::consts::PI;
        let arc = arc_points(cx, cy, r, a0, a1, b > 0.0);
        if arc.len() > 2 {
            out.extend_from_slice(&arc[1..arc.len() - 1]);
        }
    }
    if !closed {
        let l = vs[vs.len() - 1];
        out.push([l[0], l[1]]);
    }
    out
}

/// A HATCH's boundary loops in their order: each a polygon (a polyline loop with its bulges, or edges: lines, arcs,
/// ellipses, a spline by its control points). -> (pattern, solid, loops)
fn hatch_of(pairs: &[(i64, String)]) -> (String, bool, Vec<Vec<P2>>) {
    let mut pattern = String::new();
    let mut solid = false;
    let mut loops = vec![];
    let mut i = 0usize;
    let len = pairs.len();
    let at = |i: usize, c: i64| i < len && pairs[i].0 == c;
    let val = |i: &mut usize, c: i64| -> f64 {
        while *i < len && pairs[*i].0 != c {
            *i += 1;
        }
        if *i < len {
            let v = num(&pairs[*i].1);
            *i += 1;
            v
        } else {
            0.0
        }
    };
    while i < len {
        let (c, v) = (&pairs[i].0, &pairs[i].1);
        if *c == 2 && pattern.is_empty() {
            pattern = v.clone();
        }
        if *c == 70 {
            solid = num(v) == 1.0;
        }
        if *c == 91 {
            i += 1;
            break;
        }
        i += 1;
    }
    let n_loops = if i >= 1 && i - 1 < len { num(&pairs[i - 1].1) as i64 } else { 0 };
    let mut l = 0;
    while l < n_loops && i < len {
        l += 1;
        let flag = val(&mut i, 92) as i64;
        if flag & 2 != 0 {
            let mut bulge = 0.0;
            while i < len && pairs[i].0 != 93 {
                if at(i, 72) {
                    bulge = num(&pairs[i].1);
                }
                i += 1;
            }
            let n = val(&mut i, 93) as i64;
            let mut vs = vec![];
            let mut k = 0;
            while k < n && i < len {
                k += 1;
                let x = val(&mut i, 10);
                let y = val(&mut i, 20);
                let b = if bulge != 0.0 && at(i, 42) {
                    let b = num(&pairs[i].1);
                    i += 1;
                    b
                } else {
                    0.0
                };
                vs.push([x, y, b]);
            }
            if vs.len() >= 2 {
                loops.push(bulged_points(&vs, true));
            }
        } else {
            let n = val(&mut i, 93) as i64;
            let mut pts: Vec<P2> = vec![];
            let mut k = 0;
            while k < n && i < len {
                k += 1;
                let t = val(&mut i, 72) as i64;
                if t == 1 {
                    let (x0, y0, x1, y1) = (val(&mut i, 10), val(&mut i, 20), val(&mut i, 11), val(&mut i, 21));
                    if pts.is_empty() {
                        pts.push([x0, y0]);
                    }
                    pts.push([x1, y1]);
                } else if t == 2 {
                    let (cx, cy, r, a0, a1) = (val(&mut i, 10), val(&mut i, 20), val(&mut i, 40), val(&mut i, 50), val(&mut i, 51));
                    let ccw = if at(i, 73) {
                        let v = num(&pairs[i].1) != 0.0;
                        i += 1;
                        v
                    } else {
                        true
                    };
                    let arc = arc_points(cx, cy, r, if ccw { a0 } else { 360.0 - a0 }, if ccw { a1 } else { 360.0 - a1 }, ccw);
                    if pts.is_empty() {
                        pts.extend(arc);
                    } else {
                        pts.extend_from_slice(&arc[1..]);
                    }
                } else if t == 3 {
                    let (cx, cy, mx, my, ratio, a0, a1) = (val(&mut i, 10), val(&mut i, 20), val(&mut i, 11), val(&mut i, 21), val(&mut i, 40), val(&mut i, 50), val(&mut i, 51));
                    let ccw = if at(i, 73) {
                        let v = num(&pairs[i].1) != 0.0;
                        i += 1;
                        v
                    } else {
                        true
                    };
                    let rr = mx.jhypot(my);
                    let rot = my.atan2(mx);
                    let (mut s, mut e) = (a0 * std::f64::consts::PI / 180.0, a1 * std::f64::consts::PI / 180.0);
                    if !ccw {
                        (s, e) = (-s, -e);
                    }
                    while e <= s {
                        e += 2.0 * std::f64::consts::PI;
                    }
                    let nn = 4f64.max(((e - s) * 180.0 / std::f64::consts::PI / 10.0).ceil()) as usize;
                    let start = if pts.is_empty() { 0 } else { 1 };
                    for q in start..=nn {
                        let u = s + ((e - s) * q as f64) / nn as f64;
                        let uu = if ccw { u } else { -u };
                        let (x, y) = (rr * uu.cos(), rr * ratio * uu.sin());
                        pts.push([cx + x * rot.cos() - y * rot.sin(), cy + x * rot.sin() + y * rot.cos()]);
                    }
                } else if t == 4 {
                    val(&mut i, 94);
                    let nk = val(&mut i, 95) as i64;
                    let nc = val(&mut i, 96) as i64;
                    for _ in 0..nk {
                        val(&mut i, 40);
                    }
                    for _ in 0..nc {
                        let x = val(&mut i, 10);
                        let y = val(&mut i, 20);
                        pts.push([x, y]);
                    }
                }
            }
            if pts.len() >= 3 {
                loops.push(pts);
            }
        }
        // the source boundary objects this loop came from
        while i < len && pairs[i].0 != 97 && pairs[i].0 != 92 && pairs[i].0 != 75 {
            i += 1;
        }
        if at(i, 97) {
            let k = num(&pairs[i].1) as i64;
            i += 1;
            let mut q = 0;
            while q < k && at(i, 330) {
                i += 1;
                q += 1;
            }
        }
    }
    (pattern, solid, loops)
}

/// A MULTILEADER's text and lines from its context data.
fn mleader_of(pairs: &[(i64, String)], e: &mut Ent) {
    e.attach = 1.0;
    let mut depth = 0;
    let mut in_text = false;
    let mut leader: Option<Vec<Vec<P2>>> = None;
    let mut line: Option<Vec<P2>> = None;
    let (mut dog, mut dog_len, mut last): (Option<P2>, f64, Option<P2>) = (None, 0.0, None);
    let xy = |i: usize| -> P2 { [num(&pairs[i].1), if i + 1 < pairs.len() && pairs[i + 1].0 == pairs[i].0 + 10 { num(&pairs[i + 1].1) } else { 0.0 }] };
    for i in 0..pairs.len() {
        let (c, v) = (pairs[i].0, &pairs[i].1);
        if c == 300 && v.contains("CONTEXT_DATA{") {
            depth = 1;
            continue;
        }
        if c == 302 && v.contains("LEADER{") {
            leader = Some(vec![]);
            last = None;
            dog = None;
            dog_len = 0.0;
            continue;
        }
        if c == 304 && v.contains("LEADER_LINE{") {
            line = Some(vec![]);
            continue;
        }
        if c == 305 && line.is_some() {
            if let Some(l) = leader.as_mut() {
                l.push(line.take().unwrap());
            }
            line = None;
            continue;
        }
        if c == 303 && leader.is_some() {
            let lines = leader.take().unwrap();
            let lines = if lines.is_empty() { vec![vec![]] } else { lines };
            for ln in lines {
                let mut pts = ln.clone();
                if let Some(la) = last {
                    if pts.is_empty() || (pts[pts.len() - 1][0] - la[0]).jhypot(pts[pts.len() - 1][1] - la[1]) > 1e-9 {
                        pts.push(la);
                    }
                    if let Some(d) = dog {
                        if dog_len > 0.0 {
                            pts.push([la[0] + d[0] * dog_len, la[1] + d[1] * dog_len]);
                        }
                    }
                }
                if pts.len() >= 2 {
                    e.leaders.push(pts);
                }
            }
            continue;
        }
        if c == 301 {
            depth = 0;
            continue;
        }
        if depth == 0 {
            continue;
        }
        if let Some(l) = line.as_mut() {
            if c == 10 {
                l.push(xy(i));
            }
            continue;
        }
        if leader.is_some() {
            if c == 10 {
                last = Some(xy(i));
            } else if c == 11 {
                dog = Some(xy(i));
            } else if c == 40 {
                dog_len = num(v);
            }
            continue;
        }
        if c == 304 && !in_text {
            e.text = mtext_plain(v);
            in_text = true;
            continue;
        }
        if c == 12 {
            e.mp = Some(xy(i));
        } else if c == 13 {
            let d = xy(i);
            if d[0].jhypot(d[1]) > 1e-12 {
                e.rot = d[1].atan2(d[0]) * 180.0 / std::f64::consts::PI;
            }
        } else if c == 41 && e.h == 0.0 {
            e.h = num(v);
        } else if c == 43 {
            e.width = num(v);
        } else if c == 171 {
            e.attach = if num(v) != 0.0 { num(v) } else { 1.0 };
        }
    }
}

fn next0(pairs: &[(i64, String)], i: usize) -> usize {
    let mut k = i + 1;
    while k < pairs.len() && pairs[k].0 != 0 {
        k += 1;
    }
    k
}

/// A section's entities: a POLYLINE's VERTEXes and an INSERT's ATTRIBs (when its 66 says they follow) gathered under
/// it, up to SEQEND.
fn read_entities(pairs: &[(i64, String)]) -> Vec<Ent> {
    let mut out = vec![];
    let mut i = 0;
    while i < pairs.len() {
        if pairs[i].0 != 0 {
            i += 1;
            continue;
        }
        let ty = pairs[i].1.clone();
        let mut j = next0(pairs, i);
        let mut e = read_entity(&ty, &pairs[i + 1..j]);
        i = j;
        if ty == "POLYLINE" || (ty == "INSERT" && e.attribs_follow) {
            let want = if ty == "POLYLINE" { "VERTEX" } else { "ATTRIB" };
            let mut kids = vec![];
            while i < pairs.len() && pairs[i].0 == 0 && pairs[i].1 == want {
                j = next0(pairs, i);
                kids.push(read_entity(want, &pairs[i + 1..j]));
                i = j;
            }
            if i < pairs.len() && pairs[i].0 == 0 && pairs[i].1 == "SEQEND" {
                i = next0(pairs, i);
            }
            if ty == "POLYLINE" {
                e.pts = kids.iter().filter(|v| (v.flags as i64) & 16 == 0).map(|v| [v.p[0], v.p[1], v.bulge]).collect();
            } else {
                e.attribs = kids;
            }
        }
        out.push(e);
    }
    out
}

/// A header variable's value.
#[derive(Clone, Debug, PartialEq)]
pub enum HVal {
    Num(f64),
    Str(String),
    Pt(Vec<f64>),
}

/// A layer record.
#[derive(Clone, Debug)]
pub struct Layer {
    pub name: String,
    pub color: f64,
    pub true_color: Option<f64>,
    pub off: bool,
    pub frozen: bool,
    pub plot: bool,
    pub linetype: String,
    pub lineweight: f64,
    pub handle: String,
}

/// A text style record.
#[derive(Clone, Debug)]
pub struct Style {
    pub name: String,
    pub font: String,
    pub width: f64,
    pub height: f64,
}

/// A block.
#[derive(Clone, Debug)]
pub struct Block {
    pub name: String,
    pub base: P2,
    pub layout: Option<String>,
    pub handle: String,
    pub record: String,
    pub xref: Option<String>,
    pub entities: Vec<Ent>,
}

/// A layout (a paper-space sheet).
#[derive(Clone, Debug)]
pub struct Layout {
    pub name: String,
    pub order: f64,
    pub block_record: String,
    pub handle: String,
    pub limits: Option<[f64; 4]>,
}

/// A DXF drawing read.
#[derive(Clone, Debug, Default)]
pub struct Dxf {
    pub header: HashMap<String, HVal>,
    pub layers: Vec<Layer>,
    pub styles: HashMap<String, Style>,
    pub blocks: Vec<Block>,
    pub entities: Vec<Ent>,
    pub layouts: Vec<Layout>,
}

impl Dxf {
    pub fn layer(&self, name: &str) -> Option<&Layer> {
        self.layers.iter().find(|l| l.name == name)
    }
    pub fn block(&self, name: &str) -> Option<&Block> {
        self.blocks.iter().find(|b| b.name == name)
    }
    pub fn hnum(&self, k: &str) -> Option<f64> {
        match self.header.get(k) {
            Some(HVal::Num(v)) => Some(*v),
            _ => None,
        }
    }
    pub fn hpt(&self, k: &str) -> Option<&[f64]> {
        match self.header.get(k) {
            Some(HVal::Pt(v)) => Some(v),
            _ => None,
        }
    }
}

fn sections_of(pairs: &[(i64, String)]) -> HashMap<String, (usize, usize)> {
    let mut out = HashMap::new();
    let mut i = 0;
    while i < pairs.len() {
        if pairs[i].0 == 0 && pairs[i].1 == "SECTION" && pairs.get(i + 1).is_some_and(|p| p.0 == 2) {
            let name = pairs[i + 1].1.clone();
            let mut j = i + 2;
            while j < pairs.len() && !(pairs[j].0 == 0 && pairs[j].1 == "ENDSEC") {
                j += 1;
            }
            out.insert(name, (i + 2, j));
            i = j;
        }
        i += 1;
    }
    out
}

fn read_header(pairs: &[(i64, String)]) -> HashMap<String, HVal> {
    let mut h: HashMap<String, HVal> = HashMap::new();
    let mut name: Option<String> = None;
    for (c, v) in pairs {
        if *c == 9 {
            name = Some(v.clone());
            continue;
        }
        let Some(n) = &name else { continue };
        if *c == 10 {
            h.insert(n.clone(), HVal::Pt(vec![num(v)]));
        } else if (*c == 20 || *c == 30) && matches!(h.get(n), Some(HVal::Pt(_))) {
            if let Some(HVal::Pt(p)) = h.get_mut(n) {
                p.push(num(v));
            }
        } else if !h.contains_key(n) {
            h.insert(n.clone(), if matches!(*c, 1 | 2 | 3 | 7) { HVal::Str(v.clone()) } else { HVal::Num(num(v)) });
        }
    }
    h
}

fn first_fields(ps: &[(i64, String)]) -> HashMap<i64, String> {
    let mut f = HashMap::new();
    for (c, v) in ps {
        f.entry(*c).or_insert_with(|| v.clone());
    }
    f
}

fn read_tables(pairs: &[(i64, String)]) -> (Vec<Layer>, HashMap<String, Style>) {
    let mut layers: Vec<Layer> = vec![];
    let mut styles = HashMap::new();
    let mut i = 0;
    while i < pairs.len() {
        if pairs[i].0 != 0 || (pairs[i].1 != "LAYER" && pairs[i].1 != "STYLE") {
            i += 1;
            continue;
        }
        let ty = pairs[i].1.clone();
        let mut j = i + 1;
        while j < pairs.len() && pairs[j].0 != 0 {
            j += 1;
        }
        let f = first_fields(&pairs[i + 1..j]);
        if ty == "LAYER" {
            if let Some(name) = f.get(&2) {
                let color = num_opt(f.get(&62));
                let l = Layer {
                    name: name.clone(),
                    color: if color.abs() != 0.0 { color.abs() } else { 7.0 },
                    true_color: f.get(&420).map(|v| num(v)),
                    off: color < 0.0,
                    frozen: (num_opt(f.get(&70)) as i64) & 1 == 1,
                    plot: !(f.get(&290).is_some() && num_opt(f.get(&290)) == 0.0) && !name.eq_ignore_ascii_case("defpoints"),
                    linetype: f.get(&6).cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "CONTINUOUS".into()),
                    lineweight: if f.contains_key(&370) { num_opt(f.get(&370)) } else { -3.0 },
                    handle: f.get(&5).cloned().unwrap_or_default(),
                };
                // (a Map keeps the first place of a name set again, with the new value)
                match layers.iter_mut().find(|x| x.name == l.name) {
                    Some(x) => *x = l,
                    None => layers.push(l),
                }
            }
        } else if let Some(name) = f.get(&2) {
            styles.insert(name.clone(), Style { name: name.clone(), font: f.get(&3).cloned().unwrap_or_default(), width: if f.contains_key(&41) { num_opt(f.get(&41)) } else { 1.0 }, height: num_opt(f.get(&40)) });
        }
        i = j;
    }
    (layers, styles)
}

fn read_blocks(pairs: &[(i64, String)]) -> Vec<Block> {
    let mut blocks: Vec<Block> = vec![];
    let mut i = 0;
    while i < pairs.len() {
        if !(pairs[i].0 == 0 && pairs[i].1 == "BLOCK") {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < pairs.len() && pairs[j].0 != 0 {
            j += 1;
        }
        let head = first_fields(&pairs[i + 1..j]);
        let mut k = j;
        while k < pairs.len() && !(pairs[k].0 == 0 && pairs[k].1 == "ENDBLK") {
            k += 1;
        }
        let name = head.get(&2).or(head.get(&3)).cloned().unwrap_or_default();
        let xref = if (num_opt(head.get(&70)) as i64) & 4 != 0 { Some(head.get(&1).cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| name.clone())) } else { None };
        let b = Block {
            name: name.clone(),
            base: [num_opt(head.get(&10)), num_opt(head.get(&20))],
            layout: head.get(&410).cloned().filter(|s| !s.is_empty()),
            handle: head.get(&5).cloned().unwrap_or_default(),
            record: head.get(&330).cloned().unwrap_or_default(),
            xref,
            entities: read_entities(&pairs[j..k]),
        };
        match blocks.iter_mut().find(|x| x.name == name) {
            Some(x) => *x = b,
            None => blocks.push(b),
        }
        i = k + 1;
    }
    blocks
}

fn read_layouts(pairs: &[(i64, String)]) -> Vec<Layout> {
    let mut out = vec![];
    let mut i = 0;
    while i < pairs.len() {
        if !(pairs[i].0 == 0 && pairs[i].1 == "LAYOUT") {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < pairs.len() && pairs[j].0 != 0 {
            j += 1;
        }
        let all = &pairs[i + 1..j];
        let f = first_fields(all);
        let k = all.iter().position(|(c, v)| *c == 100 && v == "AcDbLayout");
        let tail = match k {
            Some(k) => &all[k..],
            None => all,
        };
        let pick = |code: i64| tail.iter().find(|(c, _)| *c == code).map(|(_, v)| v.clone());
        out.push(Layout {
            name: pick(1).filter(|s| !s.is_empty()).or_else(|| f.get(&1).cloned()).unwrap_or_default(),
            order: num(&pick(71).unwrap_or_default()),
            block_record: pick(330).unwrap_or_default(),
            handle: f.get(&5).cloned().unwrap_or_default(),
            limits: Some([num(&pick(10).unwrap_or_default()), num(&pick(20).unwrap_or_default()), num(&pick(11).unwrap_or_default()), num(&pick(21).unwrap_or_default())]),
        });
        i = j;
    }
    out.sort_by(|a, b| a.order.partial_cmp(&b.order).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// A DXF drawing's text -> what it holds.
pub fn parse_dxf(text: &str) -> Dxf {
    let pairs = dxf_pairs(text);
    let s = sections_of(&pairs);
    let sec = |n: &str| s.get(n).map(|&(a, b)| &pairs[a..b]).unwrap_or(&[]);
    let (layers, styles) = read_tables(sec("TABLES"));
    Dxf { header: read_header(sec("HEADER")), layers, styles, blocks: read_blocks(sec("BLOCKS")), entities: read_entities(sec("ENTITIES")), layouts: read_layouts(sec("OBJECTS")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_mtext_and_codes() {
        assert_eq!(dxf_pairs("0\r\nSECTION\r\n2\r\nHEADER\r\n"), vec![(0, "SECTION".to_string()), (2, "HEADER".to_string())]);
        assert_eq!(mtext_plain("{\\fArial|b1;16\"x12\"}\\PSA %%c"), "16\"x12\"\nSA Ø");
        assert_eq!(mtext_plain("\\S1/2;\" DIA"), "1/2\" DIA");
        assert_eq!(special_chars("10\"%%C"), "10\"Ø");
        assert_eq!(special_chars("90%%d"), "90°");
    }

    #[test]
    fn a_small_drawing_reads() {
        let t = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nM-DUCT\n10\n0\n20\n0\n11\n12\n21\n0\n0\nLWPOLYLINE\n8\nA\n90\n2\n70\n1\n10\n1\n20\n2\n42\n0.5\n10\n3\n20\n4\n0\nENDSEC\n0\nEOF\n";
        let d = parse_dxf(t);
        assert_eq!(d.entities.len(), 2);
        assert_eq!(d.entities[0].layer, "M-DUCT");
        assert_eq!(d.entities[0].b, [12.0, 0.0]);
        assert_eq!(d.entities[1].pts, vec![[1.0, 2.0, 0.5], [3.0, 4.0, 0.0]]);
        assert!(d.entities[1].closed);
    }
}
