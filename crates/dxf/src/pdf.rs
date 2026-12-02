//! A DXF drawing plotted as a PDF drawing set (dxfpdf.js): each sheet one page as [`crate::page`] draws it, every layer
//! drawn an optional-content layer of the PDF under its own name, the text live in Helvetica (WinAnsi), so the set
//! reads as any PDF set does.

use crate::page::{win_ansi_code, DxfPage};
use std::collections::HashMap;
use std::fmt::Write as _;

/// JS Math.round(v * 1000) / 1000 as String(): at most three decimals, no "-0".
pub fn f3(v: f64) -> String {
    let x = v * 1000.0;
    let f = x.floor();
    let r = (if x - f >= 0.5 { f + 1.0 } else { f }) / 1000.0;
    if r == 0.0 { "0".into() } else { format!("{r}") }
}

fn rgb(hex: &str) -> String {
    let s = hex.strip_prefix('#').unwrap_or("");
    if s.len() != 6 || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return "0 0 0".into();
    }
    (0..3).map(|k| f3(u8::from_str_radix(&s[2 * k..2 * k + 2], 16).unwrap() as f64 / 255.0)).collect::<Vec<_>>().join(" ")
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

struct Item {
    k: usize,
    a: [f64; 2],
    c: Option<[f64; 4]>,
    b: [f64; 2],
}

/// One page's drawing as PDF content: its paths by layer (stroked, or filled even-odd), then its text by layer.
pub fn content_of(pg: &DxfPage, mut layer_key: impl FnMut(&str) -> String) -> String {
    let mut out: Vec<String> = vec!["1 J 1 j".into()];
    let mut open: Option<String> = None;
    let mut layer = |oc: &str, out: &mut Vec<String>| {
        let key = layer_key(oc);
        if open.as_deref() == Some(key.as_str()) {
            return;
        }
        if open.is_some() {
            out.push("EMC".into());
        }
        out.push(format!("/OC /{key} BDC"));
        open = Some(key);
    };
    let mut items: HashMap<usize, Vec<Item>> = HashMap::new();
    for s in &pg.segs {
        items.entry(s.p).or_default().push(Item { k: s.k, a: s.a, c: None, b: s.b });
    }
    for c in &pg.curves {
        let q = c.q;
        items.entry(c.p).or_default().push(Item { k: c.k, a: [q[0], q[1]], c: Some([q[2], q[3], q[4], q[5]]), b: [q[6], q[7]] });
    }
    let mut pen: Option<String> = None;
    for (pi, p) in pg.paths.iter().enumerate() {
        let Some(list) = items.get_mut(&pi) else { continue };
        if list.is_empty() {
            continue;
        }
        list.sort_by_key(|x| x.k);
        layer(&p.oc, &mut out);
        let fill = p.paint == "f";
        let want = if fill {
            format!("{} rg", rgb(if p.fill.is_empty() { &p.color } else { &p.fill }))
        } else {
            let d = match &p.dash {
                Some(d) => format!("[{}] 0 d", d.iter().map(|v| f3(*v)).collect::<Vec<_>>().join(" ")),
                None => "[] 0 d".into(),
            };
            format!("{} w {} RG {}", f3(p.w), rgb(&p.color), d)
        };
        if pen.as_deref() != Some(want.as_str()) {
            out.push(want.clone());
            pen = Some(want);
        }
        let mut at: Option<[f64; 2]> = None;
        let mut ops: Vec<String> = vec![];
        for it in list.iter() {
            if at.is_none_or(|a| !near(a, it.a)) {
                if fill && at.is_some() {
                    ops.push("h".into());
                }
                ops.push(format!("{} {} m", f3(it.a[0]), f3(it.a[1])));
            }
            ops.push(match it.c {
                Some(c) => format!("{} {} {} {} {} {} c", f3(c[0]), f3(c[1]), f3(c[2]), f3(c[3]), f3(it.b[0]), f3(it.b[1])),
                None => format!("{} {} l", f3(it.b[0]), f3(it.b[1])),
            });
            at = Some(it.b);
        }
        out.push(ops.join(" "));
        out.push(if fill { "h f*".into() } else { "S".into() });
    }
    let mut fill_pen: Option<String> = None;
    for t in &pg.texts {
        layer(&t.oc, &mut out);
        let col = format!("{} rg", rgb(&t.color));
        if fill_pen.as_deref() != Some(col.as_str()) {
            out.push(col.clone());
            fill_pen = Some(col);
        }
        let mut hex = String::new();
        for ch in t.s.chars() {
            let _ = write!(hex, "{:02X}", win_ansi_code(ch));
        }
        let wf = if t.wf != 0.0 { t.wf } else { 1.0 };
        out.push(format!(
            "BT /F1 1 Tf {} Tz {} {} {} {} {} {} Tm <{hex}> Tj ET",
            f3(wf * 100.0),
            f3(t.dx * t.em),
            f3(t.dy * t.em),
            f3(-t.dy * t.em),
            f3(t.dx * t.em),
            f3(t.x),
            f3(t.y)
        ));
    }
    if open.is_some() {
        out.push("EMC".into());
    }
    out.join("\n")
}

/// A PDF text string for a name: UTF-16BE with its byte-order mark, as hex.
fn hex_text(s: &str) -> String {
    let mut h = String::from("FEFF");
    for u in s.encode_utf16() {
        let _ = write!(h, "{u:04X}");
    }
    h
}

/// The sheets written as one PDF: the catalog (with the layers), the pages, Helvetica, a layer object per drawing
/// layer in the order first drawn, each page's content uncompressed. Returns the PDF and the layers' names in order.
pub fn write_pdf(pages: &[DxfPage]) -> (Vec<u8>, Vec<String>) {
    let mut ocgs: Vec<String> = vec![];
    let mut contents: Vec<(String, Vec<usize>)> = vec![];
    for pg in pages {
        let mut used: Vec<usize> = vec![];
        let c = content_of(pg, |oc| {
            let i = match ocgs.iter().position(|n| n == oc) {
                Some(i) => i,
                None => {
                    ocgs.push(oc.to_string());
                    ocgs.len() - 1
                }
            };
            if !used.contains(&i) {
                used.push(i);
            }
            format!("L{i}")
        });
        contents.push((c, used));
    }
    // objects: 1 catalog, 2 pages, 3 the font, then the layers, then per page its page and its content
    let ocg_obj = |i: usize| 4 + i;
    let page_obj = |k: usize| 4 + ocgs.len() + 2 * k;
    let mut objs: Vec<Vec<u8>> = vec![];
    let refs = |list: &mut dyn Iterator<Item = usize>| list.map(|o| format!("{o} 0 R")).collect::<Vec<_>>().join(" ");
    let mut cat = String::from("<< /Type /Catalog /Pages 2 0 R");
    if !ocgs.is_empty() {
        let r = refs(&mut (0..ocgs.len()).map(ocg_obj));
        let _ = write!(cat, " /OCProperties << /OCGs [{r}] /D << /Name (Layers) /Order [{r}] /ON [{r}] >> >>");
    }
    cat.push_str(" >>");
    objs.push(cat.into_bytes());
    objs.push(format!("<< /Type /Pages /Kids [{}] /Count {} >>", refs(&mut (0..pages.len()).map(page_obj)), pages.len()).into_bytes());
    objs.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    for n in &ocgs {
        objs.push(format!("<< /Type /OCG /Name <{}> >>", hex_text(n)).into_bytes());
    }
    for (k, pg) in pages.iter().enumerate() {
        let [x0, y0, x1, y1] = pg.view;
        let (w, h) = (1f64.max(x1 - x0), 1f64.max(y1 - y0));
        let (c, used) = &contents[k];
        let mut res = String::from("<< /Font << /F1 3 0 R >>");
        if !used.is_empty() {
            res.push_str(" /Properties <<");
            for &i in used {
                let _ = write!(res, " /L{i} {} 0 R", ocg_obj(i));
            }
            res.push_str(" >>");
        }
        res.push_str(" >>");
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {} 0 R /Resources {res} >>", page_obj(k) + 1).into_bytes());
        let mut s = format!("<< /Length {} >>\nstream\n", c.len()).into_bytes();
        s.extend_from_slice(c.as_bytes());
        s.extend_from_slice(b"\nendstream");
        objs.push(s);
    }
    let mut out: Vec<u8> = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offs = vec![];
    for (i, o) in objs.iter().enumerate() {
        offs.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let mut x = format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1);
    for o in offs {
        let _ = write!(x, "{o:010} 00000 n \n");
    }
    let _ = write!(x, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1);
    out.extend_from_slice(x.as_bytes());
    (out, ocgs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_the_plot_writes_them() {
        assert_eq!(f3(1.0), "1");
        assert_eq!(f3(-0.0001), "0");
        assert_eq!(f3(2.0005), "2.001");
        assert_eq!(f3(-1.5 / 1000.0), "-0.001", "half rounds up, as JS does");
        assert_eq!(f3(-0.0005), "0");
        assert_eq!(f3(612.5), "612.5");
        assert_eq!(rgb("#979797"), "0.592 0.592 0.592");
        assert_eq!(hex_text("Aé"), "FEFF004100E9");
    }
}
