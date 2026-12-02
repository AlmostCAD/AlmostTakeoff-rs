//! A DXF drawing's sheets as pages (dxfpage.js): each paper-space layout drawn the way it plots - its own lines and
//! text, every viewport's model space at the viewport's scale and turn, clipped to the viewport (its outline when it
//! has one), the layers frozen in it left out, blocks inserted (nested, arrays, attributes). A drawing with no layouts
//! is one page of its model space at 1/8" = 1'-0".
//!
//! The plot, as most offices plot a mechanical sheet: every colour black, the greys screened, the architecture's layers
//! screened grey. A drawing that gives its lines no weights is plotted with pens by layer: duct heavy, air devices and
//! equipment a step finer, notes, leaders and the background fine. The text is set in Helvetica: its capitals as tall
//! as the drawing's text height, each line as wide as Helvetica makes it, MTEXT wrapped at its width.

use almosttakeoff_model::JsHypot;
use crate::parse::{Dxf, Ent, P2};
use almosttakeoff_fonts::encoding::{base_font_metrics, glyph_unicode, width_by_name};
use almosttakeoff_fonts::tables::WIN_ANSI_ENCODING;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::LazyLock;

const PT_PER_IN: f64 = 72.0;
const DEG: f64 = PI / 180.0;
const CAP: f64 = 0.718;
const SCREEN: &str = "#979797";
const DASH: [f64; 2] = [6.0, 3.0];
const MODEL_PT_PER_FT: f64 = 9.0;

/// Unicode -> the WinAnsi glyph name the PDF's standard font writes it with (the first code a name has).
static WINANSI: LazyLock<HashMap<char, &'static str>> = LazyLock::new(|| {
    let mut m = HashMap::new();
    for code in 32..256 {
        let n = WIN_ANSI_ENCODING[code];
        if n.is_empty() {
            continue;
        }
        if let Some(c) = glyph_unicode(n).and_then(char::from_u32) {
            m.entry(c).or_insert(n);
        }
    }
    m
});

/// The character as the PDF's standard font writes it: itself, or '?' where WinAnsi has none.
pub fn plot_char(ch: char) -> char {
    if ch == '?' || (ch >= ' ' && WINANSI.contains_key(&ch)) { ch } else { '?' }
}

/// A character's advance in Helvetica as a share of the font size.
pub fn adv(ch: char) -> f64 {
    let Some(n) = WINANSI.get(&ch) else { return 0.556 };
    let (_, table) = base_font_metrics("Helvetica").expect("Helvetica's metrics");
    table.and_then(|t| width_by_name(t, n)).map(|w| w / 1000.0).unwrap_or(0.556)
}

/// The WinAnsi code a plotted character is written with (for the PDF's text).
pub fn win_ansi_code(ch: char) -> u8 {
    let Some(n) = WINANSI.get(&ch) else { return b'?' };
    (32..256).find(|&c| WIN_ANSI_ENCODING[c] == *n).map(|c| c as u8).unwrap_or(b'?')
}

/// The DXF colour index -> '#rrggbb'.
pub fn aci_color(i: f64) -> String {
    let n = i.round().abs() as i64;
    let base = match n {
        1 => Some("#ff0000"),
        2 => Some("#ffff00"),
        3 => Some("#00ff00"),
        4 => Some("#00ffff"),
        5 => Some("#0000ff"),
        6 => Some("#ff00ff"),
        7 => Some("#000000"),
        8 => Some("#808080"),
        9 => Some("#c0c0c0"),
        _ => None,
    };
    if let Some(b) = base {
        return b.into();
    }
    if (250..=255).contains(&n) {
        let g = (51.0 + ((n - 250) as f64 * (255.0 - 51.0)) / 5.0 + 0.5).floor() as u8;
        return format!("#{g:02x}{g:02x}{g:02x}");
    }
    if (10..=249).contains(&n) {
        let hue = (((n - 10) / 10) * 15) as f64;
        let shade = ((n - 10) % 10) as usize;
        let val = [1.0, 1.0, 0.8, 0.8, 0.6, 0.6, 0.5, 0.5, 0.3, 0.3][shade];
        let sat = if shade % 2 == 0 { 1.0 } else { 0.5 };
        let f = |k: f64| {
            let kk = (k + hue / 60.0) % 6.0;
            val - val * sat * 0f64.max(kk.min(4.0 - kk).min(1.0))
        };
        let h = |v: f64| format!("{:02x}", (v * 255.0 + 0.5).floor() as u8);
        return format!("#{}{}{}", h(f(5.0)), h(f(3.0)), h(f(1.0)));
    }
    "#000000".into()
}

fn lum(hex: &str) -> f64 {
    let s = hex.trim_start_matches('#');
    if s.len() != 6 {
        return 0.0;
    }
    let p = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or(0) as f64;
    0.299 * p(0) + 0.587 * p(2) + 0.114 * p(4)
}

/// A layer's own name, without the outside reference it came through ("ARCH|A-WALL" -> "A-WALL").
pub fn layer_base(name: &str) -> &str {
    name.rsplit(['|', '$']).next().unwrap_or(name)
}

/// What an optional-content layer's name says it holds (layers.js classOfLayerName).
pub fn class_of_layer_name(name: &str) -> Option<&'static str> {
    static RES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
        [
            (r"WALL", "arch.wall"),
            (r"DOOR", "arch.door"),
            (r"GLAZ|WIND", "arch.window"),
            (r"PIPE|SPRK|MECH-?PIP|REFR|CONDS?\b", "pipe"),
            (r"HVAC-?EQPM|M-EQPM", "equip"),
            (r"HVAC|DUCT|CDFF|DIFF", "duct"),
            (r"FURN|FIXT|EQPM|CASE|PLMB|SANR|APPL", "arch.fixture"),
            (r"GRID|COLS", "grid"),
            (r"DIMS?\b|DIMENSION", "dim"),
            (r"PLUMB", "pipe"),
            (r"TTLB|TITLE|BORDER|FRAME|SHEET", "sheet.titleblock"),
            (r"PATT|HATCH|SOLID|FILL", "hatch"),
            (r"ANNO|TEXT|NOTE|IDEN|SYMB|TAG|LABL", "text.note"),
            (r"^A-|ARCH|FLOR|CLNG|CEIL|STAIR|ROOF|ELEV", "arch.other"),
            (r"^E-|ELEC|LITE|POWR|COMM", "pipe"),
        ]
        .into_iter()
        .map(|(p, c)| (Regex::new(p).unwrap(), c))
        .collect()
    });
    let t = name.to_uppercase();
    if t.is_empty() {
        return None;
    }
    RES.iter().find(|(r, _)| r.is_match(&t)).map(|(_, c)| *c)
}

/// What a layer is for the plot: 'duct', 'device', 'equip', 'note', 'arch', 'sheet' (by its name).
pub fn pen_class(name: &str) -> Option<&'static str> {
    static DEV: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"DFF|DIFF|GRIL|GRLL|GRL\b|REGI?S?T?R?\b|REGS|DEVC|TERM|AIRD|LOUV").unwrap());
    static NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"ANNO|IDEN|TEXT|NOTE|\bTAG|-TAG|LABL|LEAD|SYMB|DIMS?\b|NPLT|KEYN").unwrap());
    let t = layer_base(name).to_uppercase();
    if DEV.is_match(&t) {
        return Some("device");
    }
    if NOTE.is_match(&t) {
        return Some("note");
    }
    match class_of_layer_name(&t) {
        Some("duct") => Some("duct"),
        Some("equip") => Some("equip"),
        Some(c) if c.starts_with("arch") => Some("arch"),
        Some("grid" | "dim" | "text.note" | "hatch") => Some("note"),
        Some("sheet.titleblock") => Some("sheet"),
        _ => None,
    }
}

fn class_pen(k: &str) -> f64 {
    match k {
        "duct" => 1.2,
        "device" | "equip" => 0.84,
        "note" | "arch" => 0.24,
        _ => 0.5,
    }
}

/// The plotted colour: black, a grey a plot screens, or the screen for the architecture's layers.
pub fn plot_color(aci: f64, true_color: Option<f64>, layer: &str) -> String {
    let mut grey = None;
    if let Some(tc) = true_color.filter(|v| *v >= 0.0) {
        let t = tc as i64;
        let (r, g, b) = ((t >> 16) & 255, (t >> 8) & 255, t & 255);
        if r.max(g).max(b) - r.min(g).min(b) <= 12 {
            grey = Some(format!("#{r:02x}{g:02x}{b:02x}"));
        }
    } else if aci == 8.0 || aci == 9.0 || (250.0..=255.0).contains(&aci) {
        grey = Some(aci_color(aci));
    }
    if let Some(g) = grey {
        if lum(&g) >= 64.0 && lum(&g) < 250.0 {
            return g;
        }
    }
    if pen_class(layer) == Some("arch") {
        return SCREEN.into();
    }
    "#000000".into()
}

type M = [f64; 6];
fn mul(m: &M, n: &M) -> M {
    [m[0] * n[0] + m[2] * n[1], m[1] * n[0] + m[3] * n[1], m[0] * n[2] + m[2] * n[3], m[1] * n[2] + m[3] * n[3], m[0] * n[4] + m[2] * n[5] + m[4], m[1] * n[4] + m[3] * n[5] + m[5]]
}
fn ap(m: &M, x: f64, y: f64) -> P2 {
    [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
}
fn rot(deg: f64) -> M {
    let (c, s) = ((deg * DEG).cos(), (deg * DEG).sin());
    [c, s, -s, c, 0.0, 0.0]
}
fn tr(x: f64, y: f64) -> M {
    [1.0, 0.0, 0.0, 1.0, x, y]
}
fn sc(sx: f64, sy: f64) -> M {
    [sx, 0.0, 0.0, sy, 0.0, 0.0]
}
fn det(m: &M) -> f64 {
    m[0] * m[3] - m[1] * m[2]
}

/// An arc (centre, radius, from / to in radians, counter-clockwise) as cubic Bezier pieces of at most 90 degrees.
fn arc_beziers(cx: f64, cy: f64, r: f64, a0: f64, a1: f64) -> Vec<[f64; 8]> {
    let mut sweep = a1 - a0;
    while sweep <= 0.0 {
        sweep += 2.0 * PI;
    }
    let n = 1f64.max((sweep / (PI / 2.0) - 1e-9).ceil()) as usize;
    (0..n).map(|k| {
        let s = a0 + (sweep * k as f64) / n as f64;
        let e = a0 + (sweep * (k + 1) as f64) / n as f64;
        let h = (4.0 / 3.0) * ((e - s) / 4.0).tan();
        let p0 = [cx + r * s.cos(), cy + r * s.sin()];
        let p3 = [cx + r * e.cos(), cy + r * e.sin()];
        let p1 = [p0[0] - h * r * s.sin(), p0[1] + h * r * s.cos()];
        let p2 = [p3[0] + h * r * e.sin(), p3[1] - h * r * e.cos()];
        [p0[0], p0[1], p1[0], p1[1], p2[0], p2[1], p3[0], p3[1]]
    }).collect()
}

struct Bulge {
    cx: f64,
    cy: f64,
    r: f64,
    a0: f64,
    a1: f64,
    rev: bool,
}

fn bulge_arc(p: &[f64; 3], q: &[f64; 3], b: f64) -> Option<Bulge> {
    if b == 0.0 {
        return None;
    }
    let th = 4.0 * b.atan();
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let l = dx.jhypot(dy);
    if l < 1e-12 {
        return None;
    }
    let r = l / (2.0 * (th.abs() / 2.0).sin());
    let (mx, my) = ((p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0);
    let off = r * (th.abs() / 2.0).cos() * b.signum();
    let (cx, cy) = (mx - (dy / l) * off, my + (dx / l) * off);
    let (mut a0, mut a1) = ((p[1] - cy).atan2(p[0] - cx), (q[1] - cy).atan2(q[0] - cx));
    if b < 0.0 {
        std::mem::swap(&mut a0, &mut a1);
    }
    Some(Bulge { cx, cy, r, a0, a1, rev: b < 0.0 })
}

/// Clips a segment to a rectangle (Liang-Barsky).
pub fn clip_seg(s: [f64; 4], r: Option<[f64; 4]>) -> Option<[f64; 4]> {
    let Some(r) = r else { return Some(s) };
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
    let p = [-dx, dx, -dy, dy];
    let q = [s[0] - r[0], r[2] - s[0], s[1] - r[1], r[3] - s[1]];
    for i in 0..4 {
        if p[i].abs() < 1e-15 {
            if q[i] < 0.0 {
                return None;
            }
            continue;
        }
        let t = q[i] / p[i];
        if p[i] < 0.0 {
            if t > t1 {
                return None;
            }
            if t > t0 {
                t0 = t;
            }
        } else {
            if t < t0 {
                return None;
            }
            if t < t1 {
                t1 = t;
            }
        }
    }
    Some([s[0] + t0 * dx, s[1] + t0 * dy, s[0] + t1 * dx, s[1] + t1 * dy])
}

fn in_poly(x: f64, y: f64, poly: &[P2]) -> bool {
    let mut inside = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let ([xi, yi], [xj, yj]) = (poly[i], poly[j]);
        if (yi > y) != (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// A clip region: a box and (a clipped viewport) its outline.
#[derive(Clone, Debug)]
pub struct Region {
    pub bx: [f64; 4],
    pub poly: Option<Vec<P2>>,
}

fn in_region(x: f64, y: f64, r: Option<&Region>) -> bool {
    let Some(r) = r else { return true };
    let b = r.bx;
    if x < b[0] - 1e-6 || x > b[2] + 1e-6 || y < b[1] - 1e-6 || y > b[3] + 1e-6 {
        return false;
    }
    r.poly.as_ref().is_none_or(|p| in_poly(x, y, p))
}

/// A segment clipped to a region: the pieces inside it.
pub fn clip_to_region(s: [f64; 4], r: Option<&Region>) -> Vec<[f64; 4]> {
    let Some(r) = r else { return vec![s] };
    let Some(c) = clip_seg(s, Some(r.bx)) else { return vec![] };
    let Some(poly) = &r.poly else { return vec![c] };
    let (dx, dy) = (c[2] - c[0], c[3] - c[1]);
    let mut ts = vec![0.0, 1.0];
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let (ex, ey) = (poly[i][0] - poly[j][0], poly[i][1] - poly[j][1]);
        let den = dx * ey - dy * ex;
        if den.abs() >= 1e-12 {
            let t = ((poly[j][0] - c[0]) * ey - (poly[j][1] - c[1]) * ex) / den;
            let u = ((poly[j][0] - c[0]) * dy - (poly[j][1] - c[1]) * dx) / den;
            if t > 0.0 && t < 1.0 && (0.0..=1.0).contains(&u) {
                ts.push(t);
            }
        }
        j = i;
    }
    ts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut out: Vec<(f64, f64)> = vec![];
    for k in 0..ts.len() - 1 {
        let (a, b) = (ts[k], ts[k + 1]);
        if b - a < 1e-9 {
            continue;
        }
        let m = (a + b) / 2.0;
        if !in_poly(c[0] + m * dx, c[1] + m * dy, poly) {
            continue;
        }
        match out.last_mut() {
            Some(l) if l.1 == a => l.1 = b,
            _ => out.push((a, b)),
        }
    }
    out.into_iter().map(|(a, b)| [c[0] + a * dx, c[1] + a * dy, c[0] + b * dx, c[1] + b * dy]).collect()
}

/// A drawn line of a plotted page (k: the order it was drawn in).
#[derive(Clone, Debug)]
pub struct DSeg {
    pub a: P2,
    pub b: P2,
    pub p: usize,
    pub k: usize,
}
/// A drawn curve.
#[derive(Clone, Debug)]
pub struct DCurve {
    pub q: [f64; 8],
    pub p: usize,
    pub k: usize,
}
/// A plotted path's pen.
#[derive(Clone, Debug)]
pub struct DPath {
    pub s: usize,
    pub n: usize,
    pub c0: usize,
    pub nc: usize,
    pub closed: bool,
    pub paint: &'static str,
    pub w: f64,
    pub color: String,
    pub fill: String,
    pub dash: Option<Vec<f64>>,
    pub oc: String,
}
/// A line of plotted text.
#[derive(Clone, Debug)]
pub struct TextRun {
    pub s: String,
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
    pub em: f64,
    pub wf: f64,
    pub color: String,
    pub oc: String,
}
/// A viewport on a plotted sheet.
#[derive(Clone, Debug)]
pub struct Viewport {
    pub bx: [f64; 4],
    pub poly: Option<Vec<P2>>,
    pub pt_per_ft: f64,
    pub twist: f64,
    pub frozen: Vec<String>,
    pub model: bool,
}

/// A plotted sheet.
#[derive(Clone, Debug, Default)]
pub struct DxfPage {
    pub n: usize,
    pub name: String,
    pub view: [f64; 4],
    pub segs: Vec<DSeg>,
    pub curves: Vec<DCurve>,
    pub paths: Vec<DPath>,
    pub texts: Vec<TextRun>,
    pub viewports: Vec<Viewport>,
    k: usize,
}

/// The drawing's sheets, with its outside references and whether it gives its lines weights of their own.
#[derive(Clone, Debug, Default)]
pub struct DxfPages {
    pub pages: Vec<DxfPage>,
    pub xrefs: Vec<String>,
    pub weights: bool,
}

fn has_weights(d: &Dxf) -> bool {
    let mut ws: HashSet<u64> = HashSet::new();
    for l in &d.layers {
        if l.lineweight > 0.0 {
            ws.insert(l.lineweight.to_bits());
        }
    }
    let walk = |list: &[Ent], ws: &mut HashSet<u64>| {
        for e in list {
            if e.lineweight > 0.0 {
                ws.insert(e.lineweight.to_bits());
            }
            if ws.len() >= 2 {
                return;
            }
        }
    };
    walk(&d.entities, &mut ws);
    for b in &d.blocks {
        if ws.len() >= 2 {
            break;
        }
        walk(&b.entities, &mut ws);
    }
    ws.len() >= 2
}

fn wrap(line: &str, width: f64, em: f64, wf: f64) -> Vec<String> {
    let w = |s: &str| s.chars().map(|c| adv(plot_char(c))).sum::<f64>() * em * wf;
    let mut out = vec![];
    let mut cur = String::new();
    for word in line.split(' ') {
        let next = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && w(&next) > width * 1.0001 {
            out.push(std::mem::replace(&mut cur, word.to_string()));
        } else {
            cur = next;
        }
    }
    out.push(cur);
    out
}

#[derive(Clone)]
struct Pen {
    color: String,
    w: f64,
    dash: Option<Vec<f64>>,
    layer: String,
    aci: f64,
    tc: Option<f64>,
    lt: String,
    lw: f64,
}

#[derive(Clone)]
struct ByBlock {
    color: f64,
    true_color: Option<f64>,
    lineweight: f64,
    linetype: Option<String>,
    layer: String,
}

struct Drawer<'a> {
    dxf: &'a Dxf,
    weights: bool,
    lw_default: f64,
    frozen: Option<HashSet<String>>,
}

impl<'a> Drawer<'a> {
    fn lw_pt(&self, lw: f64) -> f64 {
        ((if lw > 0.0 { lw } else { self.lw_default }) / 100.0) * (PT_PER_IN / 25.4)
    }

    fn pen(&self, e: &Ent, bb: Option<&ByBlock>) -> Pen {
        let layer = if e.layer == "0" && bb.is_some_and(|b| !b.layer.is_empty()) { bb.unwrap().layer.clone() } else { e.layer.clone() };
        let l = self.dxf.layer(&layer);
        let mut color = e.color;
        let mut tc = e.true_color;
        if color == 256.0 {
            color = l.map(|l| l.color).unwrap_or(7.0);
            tc = e.true_color.or(l.and_then(|l| l.true_color));
        } else if color == 0.0 {
            color = bb.map(|b| b.color).unwrap_or(7.0);
            tc = bb.and_then(|b| b.true_color);
        }
        let mut lw = e.lineweight;
        if lw == -1.0 {
            lw = l.map(|l| l.lineweight).unwrap_or(-3.0);
        } else if lw == -2.0 {
            lw = bb.map(|b| b.lineweight).unwrap_or(-3.0);
        }
        let w = if self.weights {
            self.lw_pt(lw)
        } else {
            match pen_class(&layer) {
                Some(k) => class_pen(k),
                None => self.lw_pt(-3.0),
            }
        };
        let lt = e.linetype.to_uppercase();
        let ltype = if lt == "BYLAYER" {
            l.map(|l| l.linetype.clone()).unwrap_or_else(|| "CONTINUOUS".into()).to_uppercase()
        } else if lt == "BYBLOCK" {
            bb.and_then(|b| b.linetype.clone()).unwrap_or_else(|| "CONTINUOUS".into()).to_uppercase()
        } else {
            lt
        };
        let lt2 = if ltype == "BYLAYER" || ltype == "BYBLOCK" { "CONTINUOUS".to_string() } else { ltype };
        Pen { color: plot_color(color, tc, &layer), w, dash: (lt2 != "CONTINUOUS").then(|| DASH.to_vec()), layer, aci: color, tc, lt: lt2, lw }
    }

    fn visible(&self, layer: &str) -> bool {
        if let Some(l) = self.dxf.layer(layer) {
            if l.off || l.frozen || !l.plot {
                return false;
            }
        }
        !self.frozen.as_ref().is_some_and(|f| f.contains(layer))
    }

    fn begin(pg: &DxfPage, pn: &Pen) -> DPath {
        DPath { s: pg.segs.len(), n: 0, c0: pg.curves.len(), nc: 0, closed: false, paint: "s", w: pn.w, color: pn.color.clone(), fill: pn.color.clone(), dash: pn.dash.clone(), oc: pn.layer.clone() }
    }
    fn end(pg: &mut DxfPage, mut p: DPath) {
        p.n = pg.segs.len() - p.s;
        p.nc = pg.curves.len() - p.c0;
        if p.n > 0 || p.nc > 0 {
            pg.paths.push(p);
        }
    }
    fn seg(pg: &mut DxfPage, m: &M, clip: Option<&Region>, a: P2, b: P2, pi: usize) {
        let (aa, bb) = (ap(m, a[0], a[1]), ap(m, b[0], b[1]));
        for c in clip_to_region([aa[0], aa[1], bb[0], bb[1]], clip) {
            if c[0] != c[2] || c[1] != c[3] {
                let k = pg.k;
                pg.k += 1;
                pg.segs.push(DSeg { a: [c[0], c[1]], b: [c[2], c[3]], p: pi, k });
            }
        }
    }
    fn bez(pg: &mut DxfPage, m: &M, clip: Option<&Region>, q: &[f64; 8], pi: usize) {
        let pts: Vec<P2> = [0, 2, 4, 6].iter().map(|&k| ap(m, q[k], q[k + 1])).collect();
        if clip.is_some() && !pts.iter().all(|p| in_region(p[0], p[1], clip)) {
            let mut prev = pts[0];
            for k in 1..=8 {
                let t = k as f64 / 8.0;
                let u = 1.0 - t;
                let x = u * u * u * pts[0][0] + 3.0 * u * u * t * pts[1][0] + 3.0 * u * t * t * pts[2][0] + t * t * t * pts[3][0];
                let y = u * u * u * pts[0][1] + 3.0 * u * u * t * pts[1][1] + 3.0 * u * t * t * pts[2][1] + t * t * t * pts[3][1];
                for c in clip_to_region([prev[0], prev[1], x, y], clip) {
                    let kk = pg.k;
                    pg.k += 1;
                    pg.segs.push(DSeg { a: [c[0], c[1]], b: [c[2], c[3]], p: pi, k: kk });
                }
                prev = [x, y];
            }
            return;
        }
        let k = pg.k;
        pg.k += 1;
        pg.curves.push(DCurve { q: [pts[0][0], pts[0][1], pts[1][0], pts[1][1], pts[2][0], pts[2][1], pts[3][0], pts[3][1]], p: pi, k });
    }

    /// One text entity's lines (TEXT by its alignment, MTEXT by its attachment, wrapped).
    fn text(&self, pg: &mut DxfPage, m: &M, clip: Option<&Region>, e: &Ent, s: &str, pn: &Pen) {
        if s.is_empty() {
            return;
        }
        let style = self.dxf.styles.get(&e.style);
        let h = if e.h > 0.0 { e.h } else if let Some(st) = style.filter(|st| st.height > 0.0) { st.height } else { 0.0 };
        if !(h > 0.0) {
            return;
        }
        let mut em = h / CAP;
        let mut wf = if e.wf > 0.0 { e.wf } else if let Some(st) = style.filter(|st| st.width > 0.0) { st.width } else { 1.0 };
        let plain: String = s.chars().map(|c| if c == '\n' { c } else { plot_char(c) }).collect();
        let mut lines: Vec<String> = plain.split('\n').map(String::from).collect();
        if e.ty == "MTEXT" && e.w > 0.0 {
            lines = lines.iter().flat_map(|ln| wrap(ln, e.w, em, wf)).collect();
        }
        let width_of = |ln: &str, em: f64, k: f64| ln.chars().map(adv).sum::<f64>() * em * k;
        let (mut ux, mut uy) = ((e.rot * DEG).cos(), (e.rot * DEG).sin());
        let mut base = e.p;
        let mut offs: Vec<P2> = vec![];
        if e.ty == "MTEXT" {
            let gap = (5.0 / 3.0) * h * (if e.ls != 0.0 { e.ls } else { 1.0 });
            let at = e.attach as i64;
            // (JS's remainder and floor: an attachment of 0 is the top row's left)
            let col = (at - 1) % 3;
            let row = ((at - 1) as f64 / 3.0).floor() as i64;
            let n = lines.len() as f64;
            let first = if row == 0 { -h } else if row == 1 { ((n - 1.0) * gap + h) / 2.0 - h } else { (n - 1.0) * gap };
            for (k, ln) in lines.iter().enumerate() {
                let w = width_of(ln, em, wf);
                offs.push([if col == 1 { -w / 2.0 } else if col == 2 { -w } else { 0.0 }, first - k as f64 * gap]);
            }
        } else {
            let (hh_, vv) = (e.halign as i64, e.valign as i64);
            let ln = lines.first().cloned().unwrap_or_default();
            lines = vec![ln.clone()];
            let w = width_of(&ln, em, wf);
            if (hh_ == 3 || hh_ == 5) && e.p2.is_some() {
                let p2 = e.p2.unwrap();
                let (dx, dy) = (p2[0] - e.p[0], p2[1] - e.p[1]);
                let l = dx.jhypot(dy);
                if l > 1e-9 && w > 0.0 {
                    ux = dx / l;
                    uy = dy / l;
                    if hh_ == 5 {
                        wf = (wf * l) / w;
                    } else {
                        em = (em * l) / w;
                    }
                }
                offs.push([0.0, 0.0]);
            } else {
                if (hh_ != 0 || vv != 0) && e.p2.is_some() {
                    base = e.p2.unwrap();
                }
                let hh = em * CAP;
                offs.push([
                    if hh_ == 1 || hh_ == 4 { -w / 2.0 } else if hh_ == 2 { -w } else { 0.0 },
                    if hh_ == 4 { -hh / 2.0 } else if vv == 1 { 0.29 * hh } else if vv == 2 { -hh / 2.0 } else if vv == 3 { -hh } else { 0.0 },
                ]);
            }
        }
        let d = [m[0] * ux + m[2] * uy, m[1] * ux + m[3] * uy];
        let mut dl = d[0].jhypot(d[1]);
        if dl == 0.0 {
            dl = 1.0;
        }
        let dir = [d[0] / dl, d[1] / dl];
        let scale = det(m).abs().sqrt();
        let em_pt = em * scale;
        for (li, ln) in lines.iter().enumerate() {
            let [ox, oy] = offs[li];
            let (lx, ly) = (base[0] + ux * ox - uy * oy, base[1] + uy * ox + ux * oy);
            let p0 = ap(m, lx, ly);
            let mut along = 0.0;
            let mut run: Option<TextRun> = None;
            let close = |run: &mut Option<TextRun>, pg: &mut DxfPage| {
                if let Some(r) = run.take() {
                    if !r.s.trim().is_empty() {
                        pg.texts.push(r);
                    }
                }
            };
            for ch in ln.chars() {
                let a = adv(ch) * em_pt * wf;
                let (x, y) = (p0[0] + dir[0] * along, p0[1] + dir[1] * along);
                along += a;
                if !in_region(x, y, clip) {
                    close(&mut run, pg);
                    continue;
                }
                let r = run.get_or_insert_with(|| TextRun { s: String::new(), x, y, dx: dir[0], dy: dir[1], em: em_pt, wf, color: pn.color.clone(), oc: pn.layer.clone() });
                r.s.push(ch);
            }
            close(&mut run, pg);
        }
    }

    fn draw(&self, pg: &mut DxfPage, e: &Ent, m: &M, clip: Option<&Region>, bb: Option<&ByBlock>, depth: usize) {
        if e.hidden != 0.0 {
            return;
        }
        let pn = self.pen(e, bb);
        if !self.visible(&pn.layer) {
            return;
        }
        match e.ty.as_str() {
            "LINE" => {
                let p = Self::begin(pg, &pn);
                let pi = pg.paths.len();
                Self::seg(pg, m, clip, e.a, e.b, pi);
                Self::end(pg, p);
            }
            "LWPOLYLINE" | "POLYLINE" => {
                if e.ty == "POLYLINE" && (e.flags as i64) & (16 | 64) != 0 {
                    return;
                }
                let v = &e.pts;
                if v.len() < 2 {
                    return;
                }
                let mut p = Self::begin(pg, &pn);
                let pi = pg.paths.len();
                let nseg = if e.closed { v.len() } else { v.len() - 1 };
                for i in 0..nseg {
                    let (a, b) = (&v[i], &v[(i + 1) % v.len()]);
                    match bulge_arc(a, b, a[2]) {
                        None => Self::seg(pg, m, clip, [a[0], a[1]], [b[0], b[1]], pi),
                        Some(arc) => {
                            let mut bz = arc_beziers(arc.cx, arc.cy, arc.r, arc.a0, arc.a1);
                            if arc.rev {
                                bz.reverse();
                                bz = bz.into_iter().map(|x| [x[6], x[7], x[4], x[5], x[2], x[3], x[0], x[1]]).collect();
                            }
                            for q in &bz {
                                Self::bez(pg, m, clip, q, pi);
                            }
                        }
                    }
                }
                p.closed = e.closed;
                Self::end(pg, p);
            }
            "CIRCLE" => {
                let mut p = Self::begin(pg, &pn);
                let pi = pg.paths.len();
                for q in arc_beziers(e.c[0], e.c[1], e.r, 0.0, 2.0 * PI) {
                    Self::bez(pg, m, clip, &q, pi);
                }
                p.closed = true;
                Self::end(pg, p);
            }
            "ARC" => {
                let p = Self::begin(pg, &pn);
                let pi = pg.paths.len();
                for q in arc_beziers(e.c[0], e.c[1], e.r, e.a0 * DEG, e.a1 * DEG) {
                    Self::bez(pg, m, clip, &q, pi);
                }
                Self::end(pg, p);
            }
            "ELLIPSE" => {
                let p = Self::begin(pg, &pn);
                let pi = pg.paths.len();
                let mm = [e.major[0], e.major[1], -e.major[1] * e.ratio, e.major[0] * e.ratio, e.c[0], e.c[1]];
                let (t0, mut t1) = (e.t0, e.t1);
                if t1 <= t0 {
                    t1 += 2.0 * PI;
                }
                let n = 8f64.max(((t1 - t0) / (2.0 * PI) * 48.0).ceil()) as usize;
                let mut prev = ap(&mm, t0.cos(), t0.sin());
                for k in 1..=n {
                    let t = t0 + ((t1 - t0) * k as f64) / n as f64;
                    let q = ap(&mm, t.cos(), t.sin());
                    Self::seg(pg, m, clip, prev, q, pi);
                    prev = q;
                }
                Self::end(pg, p);
            }
            "SPLINE" => {
                let pts = if e.fit.len() >= 2 { &e.fit } else { &e.ctrl };
                if pts.len() < 2 {
                    return;
                }
                let p = Self::begin(pg, &pn);
                let pi = pg.paths.len();
                for i in 0..pts.len() - 1 {
                    Self::seg(pg, m, clip, pts[i], pts[i + 1], pi);
                }
                Self::end(pg, p);
            }
            "SOLID" | "TRACE" => {
                let mut p = Self::begin(pg, &pn);
                p.paint = "f";
                let pi = pg.paths.len();
                let q: Vec<P2> = e.pts.iter().map(|v| [v[0], v[1]]).collect();
                if q.len() == 4 {
                    for (u, w) in [(q[0], q[1]), (q[1], q[3]), (q[3], q[2]), (q[2], q[0])] {
                        Self::seg(pg, m, clip, u, w, pi);
                    }
                }
                p.closed = true;
                Self::end(pg, p);
            }
            "TEXT" | "ATTRIB" => {
                if !e.invisible {
                    self.text(pg, m, clip, e, &e.text, &pn);
                }
            }
            "MTEXT" => self.text(pg, m, clip, e, &e.text, &pn),
            "LEADER" => {
                if e.pts.len() < 2 {
                    return;
                }
                let p = Self::begin(pg, &pn);
                let pi = pg.paths.len();
                for i in 0..e.pts.len() - 1 {
                    Self::seg(pg, m, clip, [e.pts[i][0], e.pts[i][1]], [e.pts[i + 1][0], e.pts[i + 1][1]], pi);
                }
                Self::end(pg, p);
            }
            "MULTILEADER" => {
                for ln in &e.leaders {
                    let p = Self::begin(pg, &pn);
                    let pi = pg.paths.len();
                    for i in 0..ln.len().saturating_sub(1) {
                        Self::seg(pg, m, clip, ln[i], ln[i + 1], pi);
                    }
                    Self::end(pg, p);
                }
                if let (false, Some(mp)) = (e.text.is_empty(), e.mp) {
                    let t = Ent { ty: "MTEXT".into(), p: mp, h: e.h, rot: e.rot, attach: if e.attach != 0.0 { e.attach } else { 1.0 }, w: e.width, style: e.style.clone(), ls: 1.0, ..Default::default() };
                    self.text(pg, m, clip, &t, &e.text, &pn);
                }
            }
            "ACAD_TABLE" | "INSERT" => {
                if depth > 12 {
                    return;
                }
                if let Some(blk) = self.dxf.block(&e.block) {
                    let inner = ByBlock { color: pn.aci, true_color: pn.tc, lineweight: pn.lw, linetype: Some(pn.lt.clone()), layer: pn.layer.clone() };
                    let rows = if e.rows != 0.0 { e.rows } else { 1.0 } as usize;
                    let cols = if e.cols != 0.0 { e.cols } else { 1.0 } as usize;
                    for r in 0..rows {
                        for c in 0..cols {
                            let local = mul(&tr(e.p[0], e.p[1]), &mul(&rot(e.rot), &mul(&tr(c as f64 * e.dc, r as f64 * e.dr), &mul(&sc(if e.sx != 0.0 { e.sx } else { 1.0 }, if e.sy != 0.0 { e.sy } else { 1.0 }), &tr(-blk.base[0], -blk.base[1])))));
                            let m2 = mul(m, &local);
                            for be in &blk.entities {
                                if be.ty != "ATTDEF" {
                                    self.draw(pg, be, &m2, clip, Some(&inner), depth + 1);
                                }
                            }
                        }
                    }
                }
                for a in &e.attribs {
                    self.draw(pg, a, m, clip, bb, depth + 1);
                }
            }
            "DIMENSION" => {
                if let Some(blk) = self.dxf.block(&e.block) {
                    if depth < 12 {
                        let inner = ByBlock { color: pn.aci, true_color: pn.tc, lineweight: e.lineweight, linetype: None, layer: pn.layer.clone() };
                        for be in &blk.entities {
                            self.draw(pg, be, m, clip, Some(&inner), depth + 1);
                        }
                    }
                }
            }
            "HATCH" => {
                if !e.solid || e.loops.is_empty() {
                    return;
                }
                let mut p = Self::begin(pg, &pn);
                p.paint = "f";
                let pi = pg.paths.len();
                for lp in &e.loops {
                    for i in 0..lp.len() {
                        Self::seg(pg, m, clip, lp[i], lp[(i + 1) % lp.len()], pi);
                    }
                }
                p.closed = true;
                Self::end(pg, p);
            }
            _ => {}
        }
    }
}

/// Points per paper unit: inches unless the drawing says millimetres, centimetres or feet.
pub fn points_per_unit(d: &Dxf) -> f64 {
    let ins = d.hnum("$INSUNITS");
    if d.hnum("$MEASUREMENT") == Some(1.0) || ins == Some(4.0) {
        return PT_PER_IN / 25.4;
    }
    match ins {
        Some(5.0) => PT_PER_IN / 2.54,
        Some(2.0) => PT_PER_IN * 12.0,
        _ => PT_PER_IN,
    }
}

/// The model's units in a foot.
pub fn units_per_foot(d: &Dxf) -> f64 {
    match d.hnum("$INSUNITS") {
        Some(2.0) => 1.0,
        Some(4.0) => 304.8,
        Some(5.0) => 30.48,
        Some(6.0) => 0.3048,
        _ => {
            if d.hnum("$MEASUREMENT") == Some(1.0) { 304.8 } else { 12.0 }
        }
    }
}

fn layout_entities<'a>(d: &'a Dxf, name: &str, block_record: &str) -> Vec<&'a Ent> {
    let blk = d.blocks.iter().find(|b| !b.record.is_empty() && b.record == block_record);
    let active = blk.is_none_or(|b| b.name.eq_ignore_ascii_case("*Paper_Space"));
    let mut own: Vec<&Ent> = d.entities.iter().filter(|e| e.paper == 1.0 && match e.layout.as_deref() { Some(l) if !l.is_empty() => l == name, _ => active }).collect();
    if let Some(b) = blk {
        if !active {
            own.extend(b.entities.iter());
        }
    }
    own
}

fn outline_of(e: Option<&Ent>) -> Option<Vec<P2>> {
    let e = e?;
    if e.ty == "CIRCLE" {
        return Some((0..48).map(|k| [e.c[0] + e.r * (k as f64 * 2.0 * PI / 48.0).cos(), e.c[1] + e.r * (k as f64 * 2.0 * PI / 48.0).sin()]).collect());
    }
    if (e.ty == "LWPOLYLINE" || e.ty == "POLYLINE") && e.pts.len() >= 3 {
        let mut out = vec![];
        for i in 0..e.pts.len() {
            let (a, b) = (&e.pts[i], &e.pts[(i + 1) % e.pts.len()]);
            out.push([a[0], a[1]]);
            let Some(arc) = bulge_arc(a, b, a[2]) else { continue };
            let (s, mut en) = (arc.a0, arc.a1);
            while en <= s {
                en += 2.0 * PI;
            }
            let n = 2f64.max(((en - s) / (PI / 18.0)).ceil()) as usize;
            let mut pts: Vec<P2> = (1..n).map(|k| {
                let t = s + ((en - s) * k as f64) / n as f64;
                [arc.cx + arc.r * t.cos(), arc.cy + arc.r * t.sin()]
            }).collect();
            if arc.rev {
                pts.reverse();
            }
            out.extend(pts);
        }
        return Some(out);
    }
    None
}

fn extents_of(d: &Dxf, list: &[&Ent]) -> Option<[f64; 4]> {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    fn add(b: &mut [f64; 4], p: P2) {
        if p[0].is_finite() && p[1].is_finite() {
            b[0] = b[0].min(p[0]);
            b[1] = b[1].min(p[1]);
            b[2] = b[2].max(p[0]);
            b[3] = b[3].max(p[1]);
        }
    }
    fn walk(d: &Dxf, e: &Ent, m: &M, depth: usize, b: &mut [f64; 4]) {
        if let Some(l) = d.layer(&e.layer) {
            if l.off || l.frozen || !l.plot {
                return;
            }
        }
        match e.ty.as_str() {
            "LINE" => {
                add(b, ap(m, e.a[0], e.a[1]));
                add(b, ap(m, e.b[0], e.b[1]));
            }
            "LWPOLYLINE" | "POLYLINE" | "SOLID" | "TRACE" | "LEADER" => {
                for p in &e.pts {
                    add(b, ap(m, p[0], p[1]));
                }
            }
            "CIRCLE" | "ARC" => {
                add(b, ap(m, e.c[0] - e.r, e.c[1] - e.r));
                add(b, ap(m, e.c[0] + e.r, e.c[1] + e.r));
            }
            "TEXT" | "MTEXT" | "ATTRIB" => add(b, ap(m, e.p[0], e.p[1])),
            "MULTILEADER" => {
                for ln in &e.leaders {
                    for p in ln {
                        add(b, ap(m, p[0], p[1]));
                    }
                }
                if let Some(p) = e.mp {
                    add(b, ap(m, p[0], p[1]));
                }
            }
            "HATCH" => {
                for lp in &e.loops {
                    for p in lp {
                        add(b, ap(m, p[0], p[1]));
                    }
                }
            }
            "VIEWPORT" => {
                if e.id != 1.0 && !e.off {
                    add(b, ap(m, e.c[0] - e.w / 2.0, e.c[1] - e.h / 2.0));
                    add(b, ap(m, e.c[0] + e.w / 2.0, e.c[1] + e.h / 2.0));
                }
            }
            "ACAD_TABLE" | "INSERT" => {
                let blk = d.block(&e.block);
                match blk {
                    Some(blk) if depth <= 8 => {
                        let local = mul(&tr(e.p[0], e.p[1]), &mul(&rot(e.rot), &mul(&sc(if e.sx != 0.0 { e.sx } else { 1.0 }, if e.sy != 0.0 { e.sy } else { 1.0 }), &tr(-blk.base[0], -blk.base[1]))));
                        let m2 = mul(m, &local);
                        for be in &blk.entities {
                            walk(d, be, &m2, depth + 1, b);
                        }
                    }
                    _ => add(b, ap(m, e.p[0], e.p[1])),
                }
            }
            _ => {}
        }
    }
    for e in list {
        walk(d, e, &[1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 0, &mut b);
    }
    (b[2] > b[0] && b[3] > b[1]).then_some(b)
}

/// The drawing's sheets as pages: one per paper-space layout with anything on it, each the size of its limits when
/// what it holds lies on them, else of what it holds; with none, one page of the model space at 1/8" = 1'-0".
pub fn dxf_pages(d: &Dxf) -> DxfPages {
    let ppu = points_per_unit(d);
    let upf = units_per_foot(d);
    let weights = has_weights(d);
    let model: Vec<&Ent> = d.entities.iter().filter(|e| e.paper != 1.0).collect();
    let layer_by_handle: HashMap<&str, &str> = d.layers.iter().filter(|l| !l.handle.is_empty()).map(|l| (l.handle.as_str(), l.name.as_str())).collect();
    let mut out: Vec<DxfPage> = vec![];
    let mut sheets: Vec<(String, String, Option<[f64; 4]>)> = d.layouts.iter().filter(|l| !l.name.is_empty() && !l.name.eq_ignore_ascii_case("model")).map(|l| (l.name.clone(), l.block_record.clone(), l.limits)).collect();
    if d.layouts.is_empty() && d.entities.iter().any(|e| e.paper == 1.0) {
        let lim = match (d.hpt("$PLIMMIN"), d.hpt("$PLIMMAX")) {
            (Some(a), Some(b)) if a.len() >= 2 && b.len() >= 2 => Some([a[0], a[1], b[0], b[1]]),
            _ => None,
        };
        sheets.push(("Paper space".into(), String::new(), lim));
    }
    let drawer = |frozen: Option<HashSet<String>>| Drawer { dxf: d, weights, lw_default: d.hnum("$LWDEFAULT").filter(|v| *v > 0.0).unwrap_or(25.0), frozen };
    for (name, rec, lim) in &sheets {
        let paper = layout_entities(d, name, rec);
        if paper.is_empty() {
            continue;
        }
        let Some(ext) = extents_of(d, &paper) else { continue };
        let on_limits = lim.is_some_and(|l| l[2] > l[0] && l[3] > l[1] && ext[0] >= l[0] - 0.05 * (l[2] - l[0]) && ext[2] <= l[2] + 0.05 * (l[2] - l[0]) && ext[1] >= l[1] - 0.05 * (l[3] - l[1]) && ext[3] <= l[3] + 0.05 * (l[3] - l[1]));
        let [x0, y0, x1, y1] = if on_limits { lim.unwrap() } else { ext };
        let mut pg = DxfPage { n: out.len() + 1, name: name.clone(), view: [0.0, 0.0, (x1 - x0) * ppu, (y1 - y0) * ppu], ..Default::default() };
        let mut dr = drawer(None);
        let p = mul(&sc(ppu, ppu), &tr(-x0, -y0));
        let by_handle: HashMap<&str, &Ent> = paper.iter().filter_map(|e| e.handle.as_deref().map(|h| (h, *e))).collect();
        for e in &paper {
            if e.ty == "VIEWPORT" {
                if e.id == 1.0 || e.view_h == 0.0 || e.off {
                    continue;
                }
                let s = e.h / e.view_h;
                let v = mul(&tr(e.c[0], e.c[1]), &mul(&sc(s, s), &mul(&rot(-e.twist), &tr(-e.view[0], -e.view[1]))));
                let mm = mul(&p, &v);
                let c0 = ap(&p, e.c[0] - e.w / 2.0, e.c[1] - e.h / 2.0);
                let c1 = ap(&p, e.c[0] + e.w / 2.0, e.c[1] + e.h / 2.0);
                let bx = [c0[0].min(c1[0]), c0[1].min(c1[1]), c0[0].max(c1[0]), c0[1].max(c1[1])];
                let outline = e.clip_by.as_deref().and_then(|h| outline_of(by_handle.get(h).copied()));
                let poly = outline.map(|o| o.iter().map(|q| ap(&p, q[0], q[1])).collect::<Vec<_>>());
                let clip = Region { bx, poly: poly.clone() };
                let frozen: HashSet<String> = e.frozen_layers.iter().filter_map(|h| layer_by_handle.get(h.as_str()).map(|s| s.to_string())).collect();
                let mut fl: Vec<String> = vec![];
                for h in &e.frozen_layers {
                    if let Some(n) = layer_by_handle.get(h.as_str()) {
                        if !fl.contains(&n.to_string()) {
                            fl.push(n.to_string());
                        }
                    }
                }
                pg.viewports.push(Viewport { bx, poly, pt_per_ft: s * ppu * upf, twist: e.twist, frozen: fl, model: false });
                dr.frozen = if frozen.is_empty() { None } else { Some(frozen) };
                for me in &model {
                    dr.draw(&mut pg, me, &mm, Some(&clip), None, 0);
                }
                dr.frozen = None;
                continue;
            }
            dr.draw(&mut pg, e, &p, None, None, 0);
        }
        out.push(pg);
    }
    if out.is_empty() && !model.is_empty() {
        if let Some(ext) = extents_of(d, &model) {
            let k = MODEL_PT_PER_FT / upf;
            let pad = (0.1 * (ext[2] - ext[0]).max(ext[3] - ext[1]) * k + 36.0) / k;
            let [x0, y0, x1, y1] = [ext[0] - pad, ext[1] - pad, ext[2] + pad, ext[3] + pad];
            let view = [0.0, 0.0, (x1 - x0) * k, (y1 - y0) * k];
            let mut pg = DxfPage { n: 1, name: "Model".into(), view, ..Default::default() };
            pg.viewports.push(Viewport { bx: view, poly: None, pt_per_ft: MODEL_PT_PER_FT, twist: 0.0, frozen: vec![], model: true });
            let dr = drawer(None);
            let p = mul(&sc(k, k), &tr(-x0, -y0));
            for e in &model {
                dr.draw(&mut pg, e, &p, None, None, 0);
            }
            out.push(pg);
        }
    }
    DxfPages { pages: out, xrefs: d.blocks.iter().filter_map(|b| b.xref.clone()).collect(), weights }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_pens_and_clips() {
        assert_eq!(aci_color(1.0), "#ff0000");
        assert_eq!(aci_color(250.0), "#333333");
        assert_eq!(plot_color(1.0, None, "M-DUCT"), "#000000", "every colour plots black");
        assert_eq!(plot_color(7.0, None, "A-WALL"), SCREEN, "the architecture screened");
        assert_eq!(pen_class("M-HVAC-DUCT"), Some("duct"));
        assert_eq!(pen_class("M-HVAC-DIFF"), Some("device"));
        assert_eq!(pen_class("XREF|A-WALL"), Some("arch"));
        assert_eq!(clip_seg([-5.0, 5.0, 15.0, 5.0], Some([0.0, 0.0, 10.0, 10.0])), Some([0.0, 5.0, 10.0, 5.0]));
        assert!(clip_seg([-5.0, 20.0, 15.0, 20.0], Some([0.0, 0.0, 10.0, 10.0])).is_none());
        assert_eq!(plot_char('Ø'), 'Ø');
        assert_eq!(plot_char('Σ'), '?', "no such letter in the standard font's encoding");
        assert!((adv('A') - 0.667).abs() < 1e-9);
    }
}
