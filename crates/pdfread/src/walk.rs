//! One page read the way the JS engine's pageread.js reads pdf.js's operator list (walked as its canvas draws it:
//! save / restore, the CTM, forms, the text state and matrix, TJ spacing): every glyph with its code, font and place,
//! every drawn line, box and curve, with pen width, colour, dash and optional-content group - all in the page's points
//! AS SHOWN (its /Rotate applied, y up, from the shown sheet's bottom left).

use almosttakeoff_model::JsHypot;
use crate::eval::OpList;
use crate::fontload::LoadedFont;
use crate::frame::{mul, scale_of, shown_frame, IDENT};
use crate::ops::{GsEntry, Op, PathEl, TextItem};
use crate::raster::ImgSrc;
use almosttakeoff_model::{Curve, FontInfo, Glyph, Image, Path, Pg, Seg};
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone)]
struct St {
    ctm: [f64; 6],
    lw: f64,
    color: String,
    fill: String,
    dash: bool,
    /// The dash pattern (dashes and gaps, user space).
    pat: Vec<f64>,
    font: Option<Arc<LoadedFont>>,
    font_name: String,
    font_size: f64,
    font_dir: f64,
    font_matrix: [f64; 6],
    cs: f64,
    ws: f64,
    hs: f64,
    lead: f64,
    rise: f64,
    tm: [f64; 6],
    x: f64,
    y: f64,
    lx: f64,
    ly: f64,
    tr: f64,
}

/// Reads a page's operator list. view: the page's box (pdf.js page.view), rotate: its /Rotate, n: its number.
pub fn read_ops(list: &OpList, n: usize, view: [f64; 4], rotate: f64) -> (Pg, Vec<ImgSrc>) {
    let (shown, fview) = shown_frame(view, rotate);
    let mut out = Pg { n, view: fview, rotate, user_view: view, shown, ..Default::default() };
    let mut st = St {
        ctm: shown,
        lw: 1.0,
        color: "#000000".into(),
        fill: "#000000".into(),
        dash: false,
        pat: Vec::new(),
        font: None,
        font_name: String::new(),
        font_size: 0.0,
        font_dir: 1.0,
        font_matrix: [0.001, 0.0, 0.0, 0.001, 0.0, 0.0],
        cs: 0.0,
        ws: 0.0,
        hs: 1.0,
        lead: 0.0,
        rise: 0.0,
        tm: IDENT,
        x: 0.0,
        y: 0.0,
        lx: 0.0,
        ly: 0.0,
        tr: 0.0,
    };
    let mut stack: Vec<St> = vec![];
    let mut sources: Vec<ImgSrc> = vec![];
    let mut oc_stack: Vec<Option<String>> = vec![];
    let oc = |s: &Vec<Option<String>>| s.last().cloned().flatten();

    let font_obj = |out: &mut Pg, name: &str| -> Option<Arc<LoadedFont>> {
        let f = list.fonts.get(name).cloned();
        if !out.fonts.contains_key(name) {
            let info = match &f {
                Some(fo) => {
                    let mut extra = std::collections::BTreeMap::new();
                    extra.insert("t3".to_string(), Value::Bool(fo.t3));
                    extra.insert("vertical".to_string(), Value::Bool(fo.vertical));
                    extra.insert("fontMatrix".to_string(), serde_json::json!(fo.font_matrix));
                    FontInfo { name: fo.name.clone(), ty: fo.ty.clone(), missing: fo.missing, extra }
                }
                None => FontInfo { name: String::new(), ty: String::new(), missing: true, extra: Default::default() },
            };
            out.fonts.insert(name.to_string(), info);
        }
        f
    };

    for op in &list.ops {
        match op {
            Op::Save => {
                stack.push(st.clone());
            }
            Op::Restore => {
                if let Some(s) = stack.pop() {
                    st = s;
                }
            }
            Op::Transform(m) => st.ctm = mul(&st.ctm, m),
            Op::FormBegin(m) => {
                stack.push(st.clone());
                if let Some(m) = m {
                    st.ctm = mul(&st.ctm, m);
                }
            }
            Op::FormEnd | Op::EndGroup => {
                if let Some(s) = stack.pop() {
                    st = s;
                }
            }
            Op::BeginGroup => stack.push(st.clone()),
            Op::SetLineWidth(w) => st.lw = *w,
            Op::SetDash(d) => {
                st.dash = !d.is_empty();
                st.pat = d.clone();
            }
            Op::StrokeRgb(c) => st.color = c.clone(),
            Op::FillRgb(c) => st.fill = c.clone(),
            Op::SetGState(list) => {
                for e in list {
                    match e {
                        GsEntry::LineWidth(w) => st.lw = *w,
                        GsEntry::Dash(d) => {
                            st.dash = !d.is_empty();
                            st.pat = d.clone();
                        }
                        GsEntry::Font(name, size) => {
                            st.font_name = name.clone();
                            let fo = font_obj(&mut out, name);
                            st.font_matrix = fo.as_ref().map(|f| f.font_matrix).unwrap_or([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]);
                            st.font = fo;
                            st.font_size = size.abs();
                            st.font_dir = if *size < 0.0 { -1.0 } else { 1.0 };
                        }
                        GsEntry::Other => {}
                    }
                }
            }
            Op::ConstructPath { paint, data } => {
                let Some(paint) = paint.js() else { continue };
                let Some(data) = data else { continue };
                add_path(&mut out, &st, paint, data, oc(&oc_stack));
            }
            Op::BeginText => {
                st.tm = IDENT;
                st.x = 0.0;
                st.lx = 0.0;
                st.y = 0.0;
                st.ly = 0.0;
            }
            Op::SetFont(name, size) => {
                st.font_name = name.clone();
                let fo = font_obj(&mut out, name);
                st.font_matrix = fo.as_ref().map(|f| f.font_matrix).unwrap_or([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]);
                st.font = fo;
                st.font_size = size.abs();
                st.font_dir = if *size < 0.0 { -1.0 } else { 1.0 };
            }
            Op::SetTextMatrix(m) => {
                st.tm = *m;
                st.x = 0.0;
                st.lx = 0.0;
                st.y = 0.0;
                st.ly = 0.0;
            }
            Op::MoveText(a, b) => {
                st.lx += a;
                st.x = st.lx;
                st.ly += b;
                st.y = st.ly;
            }
            Op::SetLeadingMoveText(a, b) => {
                st.lead = *b;
                st.lx += a;
                st.x = st.lx;
                st.ly += b;
                st.y = st.ly;
            }
            Op::SetLeading(v) => st.lead = -v,
            Op::NextLine => {
                st.x = st.lx;
                st.ly += st.lead;
                st.y = st.ly;
            }
            Op::SetCharSpacing(v) => st.cs = *v,
            Op::SetWordSpacing(v) => st.ws = *v,
            Op::SetHScale(v) => st.hs = v / 100.0,
            Op::SetTextRise(v) => st.rise = *v,
            Op::SetTextRenderingMode(v) => st.tr = *v,
            Op::ShowText(items) => show_text(&mut out, &mut st, items, oc(&oc_stack)),
            Op::BeginMarkedContentProps(p) => {
                let cur = oc(&oc_stack);
                oc_stack.push(match p {
                    Some(Some(id)) => (!id.is_empty()).then(|| id.clone()),
                    _ => cur,
                });
            }
            Op::BeginMarkedContent => {
                let cur = oc(&oc_stack);
                oc_stack.push(cur);
            }
            Op::EndMarkedContent => {
                oc_stack.pop();
            }
            Op::PaintImage { src, .. } | Op::PaintInlineImage { src } | Op::PaintImageMask { src, .. } => {
                let m = st.ctm;
                let xs = [m[4], m[0] + m[4], m[2] + m[4], m[0] + m[2] + m[4]];
                let ys = [m[5], m[1] + m[5], m[3] + m[5], m[1] + m[3] + m[5]];
                out.images.push(Image {
                    x0: xs.iter().copied().fold(f64::INFINITY, f64::min),
                    y0: ys.iter().copied().fold(f64::INFINITY, f64::min),
                    x1: xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    y1: ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                });
                sources.push(ImgSrc { m, src: src.clone(), mask: matches!(op, Op::PaintImageMask { .. }), fill: st.fill.clone() });
            }
            _ => {}
        }
    }
    (out, sources)
}

fn add_path(out: &mut Pg, st: &St, paint: &str, data: &[PathEl], oc: Option<String>) {
    let m = st.ctm;
    let p = |x: f32, y: f32| {
        let (x, y) = (x as f64, y as f64);
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    };
    let pi = out.paths.len();
    let mut path = Path { s: out.segs.len(), n: 0, c0: out.curves.len(), nc: 0, closed: false, paint: paint.into(), w: st.lw * scale_of(&m), color: st.color.clone(), fill: st.fill.clone(), dash: st.dash, oc, pat: st.pat.iter().map(|d| d.abs() * scale_of(&m)).collect() };
    let (mut cx, mut cy, mut sx, mut sy) = (0.0, 0.0, 0.0, 0.0);
    let mut started = false;
    for el in data {
        match *el {
            PathEl::MoveTo(x, y) => {
                (cx, cy) = p(x, y);
                (sx, sy) = (cx, cy);
                started = true;
            }
            PathEl::LineTo(x, y) => {
                let (x, y) = p(x, y);
                if started && (x != cx || y != cy) {
                    out.segs.push(Seg::with_path(cx, cy, x, y, pi));
                }
                (cx, cy) = (x, y);
            }
            PathEl::CurveTo(x1, y1, x2, y2, x3, y3) => {
                let (a, b) = p(x1, y1);
                let (c, d) = p(x2, y2);
                let (e, f) = p(x3, y3);
                out.curves.push(Curve { q: [cx, cy, a, b, c, d, e, f], p: pi });
                (cx, cy) = (e, f);
            }
            PathEl::Close => {
                if started && (cx != sx || cy != sy) {
                    out.segs.push(Seg::with_path(cx, cy, sx, sy, pi));
                }
                path.closed = true;
                (cx, cy) = (sx, sy);
            }
        }
    }
    path.n = out.segs.len() - path.s;
    path.nc = out.curves.len() - path.c0;
    if path.n > 0 || path.nc > 0 {
        out.paths.push(path);
    }
}

fn show_text(out: &mut Pg, st: &mut St, items: &[TextItem], oc: Option<String>) {
    if st.font.is_none() || st.font_size == 0.0 {
        return;
    }
    let size = st.font_size;
    let fm = st.font_matrix;
    let adv = size * fm[0];
    let hs = st.hs * st.font_dir;
    let m = mul(&st.ctm, &st.tm);
    // the baseline direction and the size of the em in page points
    let (bx, by) = (m[0] * hs, m[1] * hs);
    let mut bl = bx.jhypot(by);
    if bl == 0.0 {
        bl = 1.0;
    }
    let (dx, dy) = (bx / bl, by / bl);
    let em = size * m[2].jhypot(m[3]);
    let mut x = 0.0;
    for it in items {
        match it {
            TextItem::Adjust(v) => {
                x -= (v * size) / 1000.0;
            }
            TextItem::Glyph { code, unicode, width, is_space } => {
                let spacing = (if *is_space { st.ws } else { 0.0 }) + st.cs;
                let w = width * adv;
                let tx = st.x + x * hs;
                let ty = st.y + st.rise;
                let px = m[0] * tx + m[2] * ty + m[4];
                let py = m[1] * tx + m[3] * ty + m[5];
                let cw = w + spacing * st.font_dir;
                out.glyphs.push(Glyph {
                    c: Some(Value::from(*code)),
                    f: st.font_name.clone(),
                    u: unicode.clone(),
                    x: px,
                    y: py,
                    dx,
                    dy,
                    size: em,
                    adv: w * bl,
                    sp: *is_space,
                    oc: oc.clone(),
                    inv: st.tr == 3.0 || st.tr == 7.0,
                    ..Default::default()
                });
                x += cw;
            }
        }
    }
    st.x += x * hs;
}
