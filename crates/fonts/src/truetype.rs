//! A small TrueType reader (truetype.js): just what reading a drawing set's dead text needs from an embedded font
//! program (a PDF's FontFile2): the glyph id of each character code (cmap formats 0, 4, 6, 12), the glyph count, the
//! advance widths, the glyph names when the 'post' table carries them, a fingerprint of a glyph's outline (to tell the
//! same glyph in another copy of the font) and its contours and box (to tell what kind of mark it is when nothing names
//! it: fontorder). Never panics on a damaged font: [`read_font`] returns None.

use std::collections::HashMap;

/// A map that keeps the order its keys were first set in (a JS Map).
#[derive(Clone, Debug, Default)]
pub struct OrderedMap {
    pub keys: Vec<u32>,
    pub map: HashMap<u32, u32>,
}
impl OrderedMap {
    pub fn set(&mut self, k: u32, v: u32) {
        if self.map.insert(k, v).is_none() {
            self.keys.push(k);
        }
    }
    pub fn get(&self, k: u32) -> Option<u32> {
        self.map.get(&k).copied()
    }
    pub fn has(&self, k: u32) -> bool {
        self.map.contains_key(&k)
    }
    pub fn len(&self) -> usize {
        self.keys.len()
    }
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
    /// The entries in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.keys.iter().map(move |k| (*k, self.map[k]))
    }
}

/// One cmap subtable.
#[derive(Clone, Debug)]
pub struct Cmap {
    pub platform: u16,
    pub encoding: u16,
    pub format: u16,
    pub map: OrderedMap,
}

/// A glyph's contours and box in thousandths of the em (a composite: its parts' contours together).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphBox {
    pub nc: i32,
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

/// A point of a glyph's contour in font units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContourPt {
    pub x: f64,
    pub y: f64,
    pub on: bool,
}

/// A TrueType font program as read.
#[derive(Clone, Debug)]
pub struct Font {
    pub num_glyphs: u32,
    pub units_per_em: u32,
    pub cmaps: Vec<Cmap>,
    /// The 'post' table's format (1, 2, 2.5, 3...), None without one.
    pub post_format: Option<f64>,
    /// The glyph names by gid (format 1 or 2), None otherwise.
    pub post_names: Option<Vec<String>>,
    pub advances: Vec<u32>,
    pub has_glyf: bool,
    /// OS/2 cap height in thousandths of the em (0 when none).
    pub cap_height: i32,
    pub ascender: i32,
    pub descender: i32,
    data: Vec<u8>,
    loca: Option<(usize, usize)>,
    glyf: Option<(usize, usize)>,
    loc_long: bool,
}

// ── bounds-checked reads (a DataView's RangeError is Err here) ──

struct Dv<'a>(&'a [u8]);
type R<T> = Result<T, ()>;
impl Dv<'_> {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn u8(&self, o: i64) -> R<u8> {
        if o < 0 {
            return Err(());
        }
        self.0.get(o as usize).copied().ok_or(())
    }
    fn i8(&self, o: i64) -> R<i8> {
        Ok(self.u8(o)? as i8)
    }
    fn u16(&self, o: i64) -> R<u16> {
        Ok(((self.u8(o)? as u16) << 8) | self.u8(o + 1)? as u16)
    }
    fn i16(&self, o: i64) -> R<i16> {
        Ok(self.u16(o)? as i16)
    }
    fn u32(&self, o: i64) -> R<u32> {
        Ok(((self.u16(o)? as u32) << 16) | self.u16(o + 2)? as u32)
    }
}

#[derive(Clone, Copy, Debug)]
struct Table {
    offset: i64,
    length: i64,
}

fn table_dir(dv: &Dv) -> Option<HashMap<String, Table>> {
    if dv.len() < 12 {
        return None;
    }
    let ver = dv.u32(0).ok()?;
    // 0x00010000 = TrueType outlines, 'true' = old Apple TrueType; 'OTTO' (CFF) has no glyf and is read for its cmap only
    if ver != 0x0001_0000 && ver != 0x7472_7565 && ver != 0x4f54_544f {
        return None;
    }
    let n = dv.u16(4).ok()? as i64;
    if 12 + n * 16 > dv.len() as i64 {
        return None;
    }
    let mut out = HashMap::new();
    for i in 0..n {
        let o = 12 + i * 16;
        let tag: String = (0..4).map(|k| dv.u8(o + k).unwrap_or(0) as char).collect();
        let offset = dv.u32(o + 8).ok()? as i64;
        let length = dv.u32(o + 12).ok()? as i64;
        if offset + length <= dv.len() as i64 + 3 {
            out.insert(tag, Table { offset, length: length.min(dv.len() as i64 - offset) });
        }
    }
    Some(out)
}

fn read_cmap_sub(dv: &Dv, o: i64, end: i64) -> R<(u16, OrderedMap)> {
    let format = dv.u16(o)?;
    let mut map = OrderedMap::default();
    match format {
        0 => {
            let mut c = 0;
            while c < 256 && o + 6 + c < end {
                let g = dv.u8(o + 6 + c)?;
                if g != 0 {
                    map.set(c as u32, g as u32);
                }
                c += 1;
            }
        }
        4 => {
            let seg_x2 = dv.u16(o + 6)? as i64;
            let seg = seg_x2 / 2;
            let ends = o + 14;
            let starts = ends + seg_x2 + 2;
            let deltas = starts + seg_x2;
            let ranges = deltas + seg_x2;
            if ranges + seg_x2 > end {
                return Ok((format, map));
            }
            for s in 0..seg {
                let e = dv.u16(ends + 2 * s)? as i64;
                let st = dv.u16(starts + 2 * s)? as i64;
                let delta = dv.i16(deltas + 2 * s)? as i64;
                let ro = dv.u16(ranges + 2 * s)? as i64;
                if st > e {
                    continue;
                }
                let mut c = st;
                while c <= e && c != 0xffff {
                    let g;
                    if ro == 0 {
                        g = (c + delta) & 0xffff;
                    } else {
                        let at = ranges + 2 * s + ro + 2 * (c - st);
                        if at + 2 > end {
                            c += 1;
                            continue;
                        }
                        let v = dv.u16(at)? as i64;
                        g = if v != 0 { (v + delta) & 0xffff } else { 0 };
                    }
                    if g != 0 {
                        map.set(c as u32, g as u32);
                    }
                    c += 1;
                }
            }
        }
        6 => {
            let first = dv.u16(o + 6)? as i64;
            let count = dv.u16(o + 8)? as i64;
            let mut i = 0;
            while i < count && o + 10 + 2 * i + 2 <= end {
                let g = dv.u16(o + 10 + 2 * i)?;
                if g != 0 {
                    map.set((first + i) as u32, g as u32);
                }
                i += 1;
            }
        }
        12 => {
            let groups = dv.u32(o + 12)? as i64;
            let mut i = 0;
            while i < groups && o + 16 + 12 * i + 12 <= end {
                let q = o + 16 + 12 * i;
                let a = dv.u32(q)? as i64;
                let b = dv.u32(q + 4)? as i64;
                let g0 = dv.u32(q + 8)? as i64;
                i += 1;
                if b < a || b - a > 0x10000 {
                    continue;
                }
                for c in a..=b {
                    if g0 + (c - a) != 0 {
                        map.set(c as u32, (g0 + (c - a)) as u32);
                    }
                }
            }
        }
        _ => {}
    }
    Ok((format, map))
}

fn read_cmaps(dv: &Dv, t: Option<&Table>) -> R<Vec<Cmap>> {
    let Some(t) = t else { return Ok(vec![]) };
    let o = t.offset;
    let end = t.offset + t.length;
    let n = dv.u16(o + 2)? as i64;
    let mut out = vec![];
    let mut i = 0;
    while i < n && o + 4 + 8 * i + 8 <= end {
        let platform = dv.u16(o + 4 + 8 * i)?;
        let encoding = dv.u16(o + 6 + 8 * i)?;
        let sub = o + dv.u32(o + 8 + 8 * i)? as i64;
        i += 1;
        if sub + 4 > end {
            continue;
        }
        // (a damaged subtable: the others still count)
        if let Ok((format, map)) = read_cmap_sub(dv, sub, end) {
            out.push(Cmap { platform, encoding, format, map });
        }
    }
    Ok(out)
}

fn read_post_names(dv: &Dv, t: Option<&Table>, num_glyphs: u32, std_names: &[&str]) -> R<(Option<f64>, Option<Vec<String>>)> {
    let Some(t) = t else { return Ok((None, None)) };
    let o = t.offset;
    let end = t.offset + t.length;
    let format = dv.u32(o)? as f64 / 65536.0;
    if format != 2.0 {
        let names = if format == 1.0 { Some(std_names[..(258.min(num_glyphs as usize)).min(std_names.len())].iter().map(|s| s.to_string()).collect()) } else { None };
        return Ok((Some(format), names));
    }
    let n = dv.u16(o + 32)? as i64;
    let mut idx = vec![];
    let mut i = 0;
    while i < n && o + 34 + 2 * i + 2 <= end {
        idx.push(dv.u16(o + 34 + 2 * i)? as usize);
        i += 1;
    }
    let mut pascal: Vec<String> = vec![];
    let mut p = o + 34 + 2 * n;
    while p < end {
        let len = dv.u8(p)? as i64;
        let mut s = String::new();
        let mut k = 1;
        while k <= len && p + k < end {
            s.push(dv.u8(p + k)? as char);
            k += 1;
        }
        pascal.push(s);
        p += 1 + len;
    }
    let names = idx.iter().map(|&k| if k < 258 { std_names.get(k).map(|s| s.to_string()).unwrap_or_default() } else { pascal.get(k - 258).cloned().unwrap_or_default() }).collect();
    Ok((Some(format), Some(names)))
}

fn read_advances(dv: &Dv, tables: &HashMap<String, Table>, num_glyphs: u32) -> R<Vec<u32>> {
    let (Some(hhea), Some(hmtx)) = (tables.get("hhea"), tables.get("hmtx")) else { return Ok(vec![]) };
    let n_long = dv.u16(hhea.offset + 34)? as u32;
    let mut out = vec![0u32; num_glyphs as usize];
    let mut last = 0u32;
    for g in 0..num_glyphs {
        if g < n_long {
            let at = hmtx.offset + 4 * g as i64;
            if at + 2 > hmtx.offset + hmtx.length {
                break;
            }
            last = dv.u16(at)? as u32;
        }
        out[g as usize] = last;
    }
    Ok(out)
}

/// FNV-1a over a string: a short fingerprint (8 hex digits).
pub fn fnv(s: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for u in s.encode_utf16() {
        h ^= u as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

/// JS Math.round.
fn js_round(v: f64) -> i64 {
    (v + 0.5).floor() as i64
}

/// Reads a TrueType font program. std_names: the standard Macintosh glyph names (to read a 'post' table of format 1
/// or 2). -> the font, or None.
pub fn read_font(bytes: &[u8], std_names: &[&str]) -> Option<Font> {
    let dv = Dv(bytes);
    let tables = table_dir(&dv)?;
    let r = (|| -> R<Font> {
        let num_glyphs = match tables.get("maxp") { Some(t) => dv.u16(t.offset + 4)? as u32, None => 0 };
        let units_per_em = match tables.get("head") {
            Some(t) => match dv.u16(t.offset + 18)? as u32 { 0 => 1000, v => v },
            None => 1000,
        };
        let loc_long = match tables.get("head") { Some(t) => dv.i16(t.offset + 50)? == 1, None => false };
        let cmaps = read_cmaps(&dv, tables.get("cmap"))?;
        let (post_format, post_names) = read_post_names(&dv, tables.get("post"), num_glyphs, std_names)?;
        let advances = read_advances(&dv, &tables, num_glyphs)?;
        let loca = tables.get("loca").map(|t| (t.offset as usize, t.length.max(0) as usize));
        let glyf = tables.get("glyf").map(|t| (t.offset as usize, t.length.max(0) as usize));
        let (ascender, descender) = match tables.get("hhea") {
            Some(h) => (dv.i16(h.offset + 4)? as i32, dv.i16(h.offset + 6)? as i32),
            None => (js_round(units_per_em as f64 * 0.8) as i32, -js_round(units_per_em as f64 * 0.2) as i32),
        };
        let cap_height = match tables.get("OS/2") {
            Some(os2) if os2.length >= 90 && dv.u16(os2.offset)? >= 2 => js_round((dv.i16(os2.offset + 88)? as f64 * 1000.0) / units_per_em as f64) as i32,
            _ => 0,
        };
        Ok(Font {
            num_glyphs,
            units_per_em,
            cmaps,
            post_format,
            post_names,
            advances,
            has_glyf: loca.is_some() && glyf.is_some(),
            cap_height,
            ascender,
            descender,
            data: bytes.to_vec(),
            loca,
            glyf,
            loc_long,
        })
    })();
    r.ok()
}

impl Font {
    fn dv(&self) -> Dv<'_> {
        Dv(&self.data)
    }

    fn glyph_range(&self, g: i64) -> Option<(i64, i64)> {
        let (loca, _) = self.loca?;
        let (glyf, _) = self.glyf?;
        if g < 0 || g >= self.num_glyphs as i64 {
            return None;
        }
        let dv = self.dv();
        let loca = loca as i64;
        let (a, b) = if self.loc_long {
            (dv.u32(loca + 4 * g).ok()? as i64, dv.u32(loca + 4 * g + 4).ok()? as i64)
        } else {
            (dv.u16(loca + 2 * g).ok()? as i64 * 2, dv.u16(loca + 2 * g + 2).ok()? as i64 * 2)
        };
        if b < a || glyf as i64 + b > self.data.len() as i64 {
            return None;
        }
        Some((glyf as i64 + a, glyf as i64 + b))
    }

    fn q(&self, v: f64) -> i64 {
        js_round((v * 1000.0) / self.units_per_em as f64)
    }

    /// A glyph's own bytes in the 'glyf' table (None past the font).
    pub fn glyph_data(&self, g: u32) -> Option<&[u8]> {
        let (a, b) = self.glyph_range(g as i64)?;
        self.data.get(a as usize..b as usize)
    }

    /// Whether a glyph has no outline (or is past the font).
    pub fn glyph_empty(&self, g: u32) -> bool {
        match self.glyph_range(g as i64) {
            Some((a, b)) => a == b,
            None => true,
        }
    }

    /// A simple glyph's points: (ends, xs, ys, flags) from its header at a (b = its end).
    fn simple_points(&self, a: i64, b: i64, nc: i64) -> R<(Vec<i64>, Vec<i64>, Vec<i64>, Vec<u8>)> {
        let dv = self.dv();
        let mut p = a + 10;
        let mut ends = vec![];
        for _ in 0..nc {
            ends.push(dv.u16(p)? as i64);
            p += 2;
        }
        let n_pts = if nc > 0 { ends[nc as usize - 1] + 1 } else { 0 };
        let ins_len = dv.u16(p)? as i64;
        p += 2 + ins_len;
        let mut flags: Vec<u8> = vec![];
        while (flags.len() as i64) < n_pts && p < b {
            let f = dv.u8(p)?;
            p += 1;
            flags.push(f);
            if f & 8 != 0 {
                let rep = dv.u8(p)?;
                p += 1;
                for _ in 0..rep {
                    flags.push(f);
                }
            }
        }
        let fl = |i: usize| flags.get(i).copied().unwrap_or(0);
        let mut xs = vec![];
        let mut x = 0i64;
        for i in 0..n_pts as usize {
            let f = fl(i);
            if f & 2 != 0 {
                let d = dv.u8(p)? as i64;
                p += 1;
                x += if f & 16 != 0 { d } else { -d };
            } else if f & 16 == 0 {
                x += dv.i16(p)? as i64;
                p += 2;
            }
            xs.push(x);
        }
        let mut ys = vec![];
        let mut y = 0i64;
        for i in 0..n_pts as usize {
            let f = fl(i);
            if f & 4 != 0 {
                let d = dv.u8(p)? as i64;
                p += 1;
                y += if f & 32 != 0 { d } else { -d };
            } else if f & 32 == 0 {
                y += dv.i16(p)? as i64;
                p += 2;
            }
            ys.push(y);
        }
        let flags = (0..n_pts as usize).map(fl).collect();
        Ok((ends, xs, ys, flags))
    }

    fn outline_key_at(&self, g: i64, depth: u32) -> R<Option<String>> {
        let Some((a, b)) = self.glyph_range(g) else { return Ok(None) };
        if b == a {
            return Ok(Some("empty".into()));
        }
        let dv = self.dv();
        let nc = dv.i16(a)? as i64;
        let (x_min, y_min, x_max, y_max) = (dv.i16(a + 2)? as f64, dv.i16(a + 4)? as f64, dv.i16(a + 6)? as f64, dv.i16(a + 8)? as f64);
        if nc < 0 {
            // a composite: its parts (their own keys) and where they sit
            if depth > 4 {
                return Ok(None);
            }
            let mut p = a + 10;
            let mut parts = vec![];
            let mut guard = 0;
            while guard < 64 && p + 4 <= b {
                guard += 1;
                let flags = dv.u16(p)?;
                let gi = dv.u16(p + 2)? as i64;
                p += 4;
                let (dx, dy);
                if flags & 1 != 0 {
                    dx = dv.i16(p)? as f64;
                    dy = dv.i16(p + 2)? as f64;
                    p += 4;
                } else {
                    dx = dv.i8(p)? as f64;
                    dy = dv.i8(p + 1)? as f64;
                    p += 2;
                }
                if flags & 8 != 0 {
                    p += 2;
                } else if flags & 0x40 != 0 {
                    p += 4;
                } else if flags & 0x80 != 0 {
                    p += 8;
                }
                let k = self.outline_key_at(gi, depth + 1)?;
                parts.push(format!("{}@{},{}", k.as_deref().unwrap_or("null"), self.q(dx), self.q(dy)));
                if flags & 0x20 == 0 {
                    break;
                }
            }
            return Ok(Some(fnv(&format!("c|{}", parts.join(";")))));
        }
        // a simple glyph: its contours' points (on / off the curve), in thousandths of the em
        let (ends, xs, ys, flags) = self.simple_points(a, b, nc)?;
        let mut s = format!(
            "s|{}|{},{},{},{}|{}|",
            nc,
            self.q(x_min),
            self.q(y_min),
            self.q(x_max),
            self.q(y_max),
            ends.iter().map(|e| e.to_string()).collect::<Vec<_>>().join(",")
        );
        for i in 0..xs.len() {
            s.push_str(&format!("{},{}{};", self.q(xs[i] as f64), self.q(ys[i] as f64), if flags[i] & 1 != 0 { "" } else { "~" }));
        }
        Ok(Some(fnv(&s)))
    }

    /// The fingerprint of a glyph's outline ("empty" for a blank glyph), None when it cannot be read.
    pub fn outline_key(&self, g: u32) -> Option<String> {
        self.outline_key_at(g as i64, 0).ok().flatten()
    }

    fn glyph_box_at(&self, g: i64, depth: u32) -> R<Option<GlyphBox>> {
        let Some((a, b)) = self.glyph_range(g) else { return Ok(None) };
        if b == a {
            return Ok(Some(GlyphBox { nc: 0, x0: 0, y0: 0, x1: 0, y1: 0 }));
        }
        let dv = self.dv();
        let nc = dv.i16(a)? as i32;
        let mut bx = GlyphBox {
            nc,
            x0: self.q(dv.i16(a + 2)? as f64) as i32,
            y0: self.q(dv.i16(a + 4)? as f64) as i32,
            x1: self.q(dv.i16(a + 6)? as f64) as i32,
            y1: self.q(dv.i16(a + 8)? as f64) as i32,
        };
        if nc >= 0 || depth > 4 {
            return Ok(Some(bx));
        }
        // a composite: the box its header gives, the contours of its parts
        let mut p = a + 10;
        let mut n = 0;
        let mut guard = 0;
        while guard < 64 && p + 4 <= b {
            guard += 1;
            let flags = dv.u16(p)?;
            let gi = dv.u16(p + 2)? as i64;
            p += 4 + if flags & 1 != 0 { 4 } else { 2 };
            if flags & 8 != 0 {
                p += 2;
            } else if flags & 0x40 != 0 {
                p += 4;
            } else if flags & 0x80 != 0 {
                p += 8;
            }
            n += self.glyph_box_at(gi, depth + 1)?.map(|b| b.nc).unwrap_or(0);
            if flags & 0x20 == 0 {
                break;
            }
        }
        bx.nc = n;
        Ok(Some(bx))
    }

    /// A glyph's contours and box in thousandths of the em.
    pub fn glyph_box(&self, g: u32) -> Option<GlyphBox> {
        self.glyph_box_at(g as i64, 0).ok().flatten()
    }

    fn contours_at(&self, g: i64, depth: u32) -> R<Vec<Vec<ContourPt>>> {
        let Some((a, b)) = self.glyph_range(g) else { return Ok(vec![]) };
        if b == a {
            return Ok(vec![]);
        }
        let dv = self.dv();
        let nc = dv.i16(a)? as i64;
        if nc < 0 {
            if depth > 4 {
                return Ok(vec![]);
            }
            let mut p = a + 10;
            let mut out = vec![];
            let mut guard = 0;
            while guard < 64 && p + 4 <= b {
                guard += 1;
                let flags = dv.u16(p)?;
                let gi = dv.u16(p + 2)? as i64;
                p += 4;
                let (mut dx, mut dy) = (0.0, 0.0);
                if flags & 1 != 0 {
                    if flags & 2 != 0 {
                        dx = dv.i16(p)? as f64;
                        dy = dv.i16(p + 2)? as f64;
                    }
                    p += 4;
                } else {
                    if flags & 2 != 0 {
                        dx = dv.i8(p)? as f64;
                        dy = dv.i8(p + 1)? as f64;
                    }
                    p += 2;
                }
                let f2 = |o: i64| -> R<f64> { Ok(dv.i16(o)? as f64 / 16384.0) };
                let mut m = [1.0, 0.0, 0.0, 1.0];
                if flags & 8 != 0 {
                    let k = f2(p)?;
                    m = [k, 0.0, 0.0, k];
                    p += 2;
                } else if flags & 0x40 != 0 {
                    m = [f2(p)?, 0.0, 0.0, f2(p + 2)?];
                    p += 4;
                } else if flags & 0x80 != 0 {
                    m = [f2(p)?, f2(p + 2)?, f2(p + 4)?, f2(p + 6)?];
                    p += 8;
                }
                for c in self.contours_at(gi, depth + 1)? {
                    out.push(c.iter().map(|q| ContourPt { x: m[0] * q.x + m[2] * q.y + dx, y: m[1] * q.x + m[3] * q.y + dy, on: q.on }).collect());
                }
                if flags & 0x20 == 0 {
                    break;
                }
            }
            return Ok(out);
        }
        let (ends, xs, ys, flags) = self.simple_points(a, b, nc)?;
        let mut out = vec![];
        let mut s0 = 0usize;
        for &e in &ends {
            let mut c = vec![];
            let mut i = s0;
            while i as i64 <= e && i < xs.len() {
                c.push(ContourPt { x: xs[i] as f64, y: ys[i] as f64, on: flags[i] & 1 != 0 });
                i += 1;
            }
            if !c.is_empty() {
                out.push(c);
            }
            s0 = e as usize + 1;
        }
        Ok(out)
    }

    /// A glyph's contours in font units (composites put together).
    pub fn glyph_contours(&self, g: u32) -> Vec<Vec<ContourPt>> {
        self.contours_at(g as i64, 0).unwrap_or_default()
    }

    /// The cmap subtable of a platform and encoding.
    pub fn cmap(&self, platform: u16, encoding: u16) -> Option<&Cmap> {
        self.cmaps.iter().find(|c| c.platform == platform && c.encoding == encoding)
    }
}

/// The glyph id of each character code of a simple (one-byte) TrueType font as a PDF shows it: the (1,0) Macintosh
/// cmap, else the (3,0) symbol cmap (codes at 0xF000 + code, or the bare code), else the (3,1) Unicode cmap.
pub fn simple_code_to_gid(font: &Font) -> OrderedMap {
    let mut out = OrderedMap::default();
    let mac = font.cmap(1, 0);
    let sym = font.cmap(3, 0);
    let uni = font.cmap(3, 1);
    if let Some(mac) = mac {
        for (c, g) in mac.map.iter() {
            if c < 256 && !out.has(c) {
                out.set(c, g);
            }
        }
    }
    if let Some(sym) = sym {
        for (c, g) in sym.map.iter() {
            let code: i64 = if (0xf000..=0xf0ff).contains(&c) { c as i64 - 0xf000 } else if c < 256 { c as i64 } else { -1 };
            if code >= 0 && !out.has(code as u32) {
                out.set(code as u32, g);
            }
        }
    }
    if out.is_empty() {
        if let Some(uni) = uni {
            for (c, g) in uni.map.iter() {
                if c < 256 && !out.has(c) {
                    out.set(c, g);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junk_is_no_font() {
        assert!(read_font(b"not a font at all", &[]).is_none());
        assert!(read_font(&[0, 1, 0, 0, 0, 200, 0, 0, 0, 0, 0, 0], &[]).is_none(), "more tables than bytes");
    }

    #[test]
    fn fnv_matches_the_js_fingerprint() {
        // FNV-1a 32 of "" and "a" (the published test vectors)
        assert_eq!(fnv(""), "811c9dc5");
        assert_eq!(fnv("a"), "e40c292c");
    }
}
