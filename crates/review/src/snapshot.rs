//! A picture of a sheet for the `snapshot` action: the sheet's linework drawn from the page model (lines and curves
//! in their pens, each glyph as a small grey mark where it sits, pictures as their frames), a row outlined in orange.
//! The text is not drawn as letters: the row's cells give its words.

use almosttakeoff_model::JsHypot;
use almosttakeoff_model::{Page, Pt, Rect};
use std::io::Write;

/// A picture: its PNG bytes and size.
pub struct Picture {
    pub png: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, px: vec![255; w * h * 3] }
    }
    fn dot(&mut self, x: i64, y: i64, c: [u8; 3]) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return;
        }
        let i = (y as usize * self.w + x as usize) * 3;
        self.px[i..i + 3].copy_from_slice(&c);
    }
    fn line(&mut self, a: Pt, b: Pt, c: [u8; 3], thick: i64) {
        let n = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil() as i64).clamp(1, 20000);
        for k in 0..=n {
            let t = k as f64 / n as f64;
            let (x, y) = ((a[0] + (b[0] - a[0]) * t).round() as i64, (a[1] + (b[1] - a[1]) * t).round() as i64);
            for dx in 0..thick {
                for dy in 0..thick {
                    self.dot(x + dx - thick / 2, y + dy - thick / 2, c);
                }
            }
        }
    }
    fn fill(&mut self, r: Rect, c: [u8; 3]) {
        for y in r[1].floor() as i64..=r[3].ceil() as i64 {
            for x in r[0].floor() as i64..=r[2].ceil() as i64 {
                self.dot(x, y, c);
            }
        }
    }
    fn rect(&mut self, r: Rect, c: [u8; 3], thick: i64) {
        let (a, b, cc, d) = ([r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]);
        self.line(a, b, c, thick);
        self.line(b, cc, c, thick);
        self.line(cc, d, c, thick);
        self.line(d, a, c, thick);
    }
}

const INK: [u8; 3] = [20, 20, 20];
const GREY: [u8; 3] = [150, 150, 150];
const ORANGE: [u8; 3] = [255, 120, 0];

/// Draws `page` (or the part of it in `area`, sheet points) at most `max_px` on its longer side, `outline` (a box) and
/// `run` (a duct run's points) in orange over it.
pub fn picture(page: &Page, area: Option<Rect>, max_px: usize, outline: Option<Rect>, run: Option<&[Pt]>) -> Picture {
    let v = page.pg.view;
    let a = area.unwrap_or(v);
    // (a row's place looked at with some of the sheet round it)
    let a = if area.is_some() {
        let pad = ((a[2] - a[0]).max(a[3] - a[1]) * 0.6).max(36.0);
        [a[0] - pad, a[1] - pad, a[2] + pad, a[3] + pad]
    } else {
        a
    };
    let (aw, ah) = ((a[2] - a[0]).max(1.0), (a[3] - a[1]).max(1.0));
    let k = max_px as f64 / aw.max(ah);
    let (w, h) = ((aw * k).ceil().max(1.0) as usize, (ah * k).ceil().max(1.0) as usize);
    let mut c = Canvas::new(w, h);
    let to = |p: Pt| -> Pt { [(p[0] - a[0]) * k, (a[3] - p[1]) * k] };
    let pen = |p: usize| page.pg.paths.get(p).map(|x| ((x.w * k).round() as i64).clamp(1, 4)).unwrap_or(1);
    for im in &page.pg.images {
        c.rect([(im.x0 - a[0]) * k, (a[3] - im.y1) * k, (im.x1 - a[0]) * k, (a[3] - im.y0) * k], GREY, 1);
    }
    for s in &page.pg.segs {
        c.line(to([s.x1, s.y1]), to([s.x2, s.y2]), INK, pen(s.p));
    }
    for cv in &page.pg.curves {
        let q = cv.q;
        let mut prev = to([q[0], q[1]]);
        for i in 1..=8 {
            let t = i as f64 / 8.0;
            let u = 1.0 - t;
            let x = u * u * u * q[0] + 3.0 * u * u * t * q[2] + 3.0 * u * t * t * q[4] + t * t * t * q[6];
            let y = u * u * u * q[1] + 3.0 * u * u * t * q[3] + 3.0 * u * t * t * q[5] + t * t * t * q[7];
            let p = to([x, y]);
            c.line(prev, p, INK, pen(cv.p));
            prev = p;
        }
    }
    for g in &page.pg.glyphs {
        if g.ch.trim().is_empty() {
            continue;
        }
        let (s, (dx, dy)) = (g.size.max(1.0), if g.dx != 0.0 || g.dy != 0.0 { (g.dx, g.dy) } else { (1.0, 0.0) });
        let l = dx.jhypot(dy);
        let (ux, uy) = (dx / l, dy / l);
        let corners = [[g.x, g.y], [g.x + ux * 0.5 * s, g.y + uy * 0.5 * s], [g.x + ux * 0.5 * s - uy * 0.7 * s, g.y + uy * 0.5 * s + ux * 0.7 * s], [g.x - uy * 0.7 * s, g.y + ux * 0.7 * s]].map(to);
        let r = [corners.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min), corners.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min), corners.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max), corners.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max)];
        c.fill(r, GREY);
    }
    if let Some(line) = run {
        for p in line.windows(2) {
            c.line(to(p[0]), to(p[1]), ORANGE, 3);
        }
    }
    if let Some(b) = outline {
        let p0 = to([b[0], b[3]]);
        let p1 = to([b[2], b[1]]);
        c.rect([p0[0] - 3.0, p0[1] - 3.0, p1[0] + 3.0, p1[1] + 3.0], ORANGE, 2);
    }
    Picture { png: png(&c), width: w, height: h }
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for b in data {
        c = table[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

fn png(c: &Canvas) -> Vec<u8> {
    let mut raw = Vec::with_capacity(c.h * (c.w * 3 + 1));
    for y in 0..c.h {
        raw.push(0);
        raw.extend_from_slice(&c.px[y * c.w * 3..(y + 1) * c.w * 3]);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&raw).unwrap();
    let idat = z.finish().unwrap();
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = vec![];
    ihdr.extend_from_slice(&(c.w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(c.h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Bytes as base64.
pub fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for ch in data.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= ch.len() {
                s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_crc_as_the_standards_give_them() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn a_sheet_drawn_is_a_png_of_the_size_asked() {
        let mut p = Page::default();
        p.pg.view = [0.0, 0.0, 200.0, 100.0];
        p.pg.segs.push(almosttakeoff_model::Seg::new(10.0, 10.0, 190.0, 90.0));
        let pic = picture(&p, None, 400, Some([10.0, 10.0, 50.0, 50.0]), None);
        assert_eq!((pic.width, pic.height), (400, 200));
        assert_eq!(&pic.png[..8], b"\x89PNG\r\n\x1a\n");
    }
}
