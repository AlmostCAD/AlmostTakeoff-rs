//! Lines drawn as pictures (rasterlines.js, ground truth 19). A schedule pasted into a drawing as an object plots as
//! picture tiles under live text: its rules are pixels, its words are text; a scanned schedule has its rules in its
//! pixels too. The long, thin, dark runs of a picture's pixels become lines in the page's points, for the ruled tables
//! only (the page's `rsegs`).
//!
//! The pictures are decoded here: the stream filters lopdf undoes (Flate, LZW, ASCII85, ASCIIHex, RunLength), JPEG
//! (DCT, zune-jpeg) and JPEG 2000 (JPX, hayro-jpeg2000); any bit depth, Decode arrays, indexed colours, soft masks and
//! image masks. CCITT fax and JBIG2 pictures are not decoded (they draw no lines here).

use almosttakeoff_model::JsHypot;
use crate::color::{parse_cs, Cs};
use crate::doc::{num, Pdf};
use almosttakeoff_model::Seg;
use lopdf::{Dictionary, Object, ObjectId, Stream};
use std::collections::HashMap;
use std::sync::Arc;

/// Where a picture's pixels are.
#[derive(Debug)]
pub enum ImgRef {
    /// An image XObject by its object.
    XObject(ObjectId),
    /// An image XObject written into the resources (no object of its own).
    Direct(Box<Stream>),
    /// An inline picture (BI ... ID ... EI): its dictionary (keys and names written out) and bytes as a stream, and its
    /// colour space looked up in the page's resources.
    Inline(Box<Stream>, Option<Cs>),
}

impl PartialEq for ImgRef {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (ImgRef::XObject(a), ImgRef::XObject(b)) => a == b,
            _ => std::ptr::eq(self, other),
        }
    }
}

/// A picture as the page draws it: its matrix (its unit square onto the shown sheet), its pixels, whether it is a mask
/// and the fill a mask paints with.
#[derive(Clone, Debug)]
pub struct ImgSrc {
    pub m: [f64; 6],
    pub src: Arc<ImgRef>,
    pub mask: bool,
    pub fill: String,
}

/// The abbreviations an inline picture may use, written out.
pub fn inline_key(k: &str) -> &str {
    match k {
        "W" => "Width",
        "H" => "Height",
        "BPC" => "BitsPerComponent",
        "CS" => "ColorSpace",
        "D" => "Decode",
        "DP" => "DecodeParms",
        "F" => "Filter",
        "IM" => "ImageMask",
        "I" => "Interpolate",
        "L" => "Length",
        other => other,
    }
}

/// An inline picture's abbreviated names written out (filters and colour spaces).
pub fn inline_name(n: &str) -> &str {
    match n {
        "AHx" => "ASCIIHexDecode",
        "A85" => "ASCII85Decode",
        "LZW" => "LZWDecode",
        "Fl" => "FlateDecode",
        "RL" => "RunLengthDecode",
        "CCF" => "CCITTFaxDecode",
        "DCT" => "DCTDecode",
        "G" => "DeviceGray",
        "RGB" => "DeviceRGB",
        "CMYK" => "DeviceCMYK",
        "I" => "Indexed",
        other => other,
    }
}

const CODECS: [&[u8]; 5] = [b"DCTDecode", b"JPXDecode", b"CCITTFaxDecode", b"JBIG2Decode", b"DCT"];

/// A stream's bytes with its general filters undone, and the picture codec left for last (if any).
fn image_bytes(s: &Stream) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    let filters: Vec<Vec<u8>> = match s.dict.get(b"Filter") {
        Ok(Object::Name(n)) => vec![n.clone()],
        Ok(Object::Array(a)) => a.iter().filter_map(|x| if let Object::Name(n) = x { Some(n.clone()) } else { None }).collect(),
        _ => vec![],
    };
    let codec = filters.last().filter(|f| CODECS.contains(&f.as_slice())).cloned();
    let general: Vec<Vec<u8>> = if codec.is_some() { filters[..filters.len() - 1].to_vec() } else { filters };
    if general.is_empty() {
        return Some((s.content.clone(), codec));
    }
    let mut t = s.clone();
    t.dict.set("Filter", Object::Array(general.into_iter().map(Object::Name).collect()));
    let bytes = t.decompressed_content().ok()?;
    Some((bytes, codec))
}

fn get<'a>(pdf: &'a Pdf, d: &'a Dictionary, k: &str) -> Option<&'a Object> {
    pdf.get(d, k)
}

/// A picture's dark / light map (1 = dark), its width and height; None when its pixels cannot be had or nothing is
/// dark. mask: an image mask (painted with a dark fill only).
fn dark_map(pdf: &Pdf, s: &Stream, cs_given: Option<&Cs>, mask: bool, fill_dark: bool) -> Option<(usize, usize, Vec<u8>)> {
    let d = &s.dict;
    let w = get(pdf, d, "Width").and_then(num).unwrap_or(0.0) as usize;
    let h = get(pdf, d, "Height").and_then(num).unwrap_or(0.0) as usize;
    if w == 0 || h == 0 {
        return None;
    }
    let (bytes, codec) = image_bytes(s)?;
    let decode: Option<Vec<f64>> = pdf.get_nums(d, "Decode");
    let mut out = vec![0u8; w * h];
    let mut dark = 0usize;
    if mask {
        if !fill_dark {
            return None;
        }
        // one bit a pixel, rows padded to whole bytes; 0 paints (Decode [1 0]: 1 paints)
        let inv = decode.as_ref().is_some_and(|v| v.len() >= 2 && v[0] > v[1]);
        let row = w.div_ceil(8);
        if bytes.len() < row * h {
            return None;
        }
        for y in 0..h {
            for x in 0..w {
                let bit = bytes[y * row + (x >> 3)] & (128 >> (x & 7)) != 0;
                if bit == inv {
                    out[y * w + x] = 1;
                    dark += 1;
                }
            }
        }
        return (dark > 0).then_some((w, h, out));
    }
    // the colour space
    let cs = match cs_given {
        Some(c) => c.clone(),
        None => get(pdf, d, "ColorSpace").and_then(|o| parse_cs(pdf, o, None, 0)).unwrap_or(Cs::Gray),
    };
    // the alpha a soft mask gives (0..255), by pixel
    let alpha: Option<Vec<u8>> = get(pdf, d, "SMask").and_then(|o| match o {
        Object::Stream(sm) => smask_alpha(pdf, sm, w, h),
        _ => None,
    });
    let luma = |r: f64, g: f64, b: f64| clamp8(r) as f64 * 0.3 + clamp8(g) as f64 * 0.59 + clamp8(b) as f64 * 0.11;
    let mut set = |i: usize, rgb: [f64; 3]| {
        let a = alpha.as_ref().map(|a| a.get(i).copied().unwrap_or(255)).unwrap_or(255);
        if a > 127 && luma(rgb[0], rgb[1], rgb[2]) < 128.0 {
            out[i] = 1;
            dark += 1;
        }
    };
    match codec.as_deref() {
        Some(b"DCTDecode") | Some(b"DCT") => {
            use zune_jpeg::zune_core::bytestream::ZCursor;
            use zune_jpeg::zune_core::colorspace::ColorSpace;
            use zune_jpeg::zune_core::options::DecoderOptions;
            let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
            let mut dec = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes.as_slice()), opts);
            let px = dec.decode().ok()?;
            let info = dec.info()?;
            let (jw, jh) = (info.width as usize, info.height as usize);
            if jw != w || jh != h || px.len() < w * h * 3 {
                return None;
            }
            for i in 0..w * h {
                set(i, [px[3 * i] as f64, px[3 * i + 1] as f64, px[3 * i + 2] as f64]);
            }
        }
        Some(b"JPXDecode") => {
            let img = hayro_jpeg2000::Image::new(&bytes, &hayro_jpeg2000::DecodeSettings::default()).ok()?;
            let (jw, jh) = (img.width() as usize, img.height() as usize);
            let base = img.color_space().num_channels() as usize;
            let alpha_ch = img.has_alpha();
            let nc = base + usize::from(alpha_ch);
            let px = img.decode().ok()?;
            if jw != w || jh != h || nc == 0 || px.len() < w * h * nc {
                return None;
            }
            for i in 0..w * h {
                let p = &px[i * nc..(i + 1) * nc];
                let rgb = match base {
                    1 | 2 => [p[0] as f64; 3],
                    4 => {
                        let c = |k: usize| p[k] as f64 / 255.0;
                        Cs::Cmyk.rgb(&[c(0), c(1), c(2), c(3)])
                    }
                    _ => [p[0] as f64, p[1] as f64, p[2] as f64],
                };
                let a_ok = !alpha_ch || p[nc - 1] > 127;
                if a_ok {
                    set(i, rgb);
                }
            }
        }
        Some(_) => return None, // CCITT fax, JBIG2: not decoded here
        None => {
            let bpc = get(pdf, d, "BitsPerComponent").and_then(num).unwrap_or(8.0) as usize;
            if ![1, 2, 4, 8, 16].contains(&bpc) {
                return None;
            }
            let nc = cs.comps();
            let row_bits = w * nc * bpc;
            let row = row_bits.div_ceil(8);
            if bytes.len() < row * h {
                return None;
            }
            let max = ((1u32 << bpc) - 1) as f64;
            let indexed = matches!(cs, Cs::Indexed { .. });
            // the Decode array maps each sample's range onto the colour space's
            let dflt: Vec<f64> = if indexed { vec![0.0, max] } else { (0..nc).flat_map(|_| [0.0, 1.0]).collect() };
            let dec = decode.filter(|v| v.len() >= 2 * nc).unwrap_or(dflt);
            let sample = |y: usize, k: usize| -> u32 {
                let bit = y * row * 8 + k * bpc;
                if bpc == 16 {
                    let b = bit / 8;
                    ((bytes[b] as u32) << 8) | bytes[b + 1] as u32
                } else if bpc == 8 {
                    bytes[bit / 8] as u32
                } else {
                    let byte = bytes[bit / 8] as u32;
                    let shift = 8 - bpc - (bit % 8);
                    (byte >> shift) & ((1 << bpc) - 1)
                }
            };
            let mut comps = vec![0f64; nc];
            for y in 0..h {
                for x in 0..w {
                    for (k, c) in comps.iter_mut().enumerate() {
                        let v = sample(y, x * nc + k) as f64;
                        let (lo, hi) = (dec[2 * k], dec[2 * k + 1]);
                        *c = if indexed { (lo + v * (hi - lo) / max).round() } else { lo + v * (hi - lo) / max };
                    }
                    let [r, g, b] = cs.rgb(&comps);
                    set(y * w + x, [r, g, b]);
                }
            }
        }
    }
    (dark > 0).then_some((w, h, out))
}

/// A soft mask's alpha by pixel of the picture (nearest pixel when it is another size).
fn smask_alpha(pdf: &Pdf, sm: &Stream, w: usize, h: usize) -> Option<Vec<u8>> {
    let d = &sm.dict;
    let mw = get(pdf, d, "Width").and_then(num).unwrap_or(0.0) as usize;
    let mh = get(pdf, d, "Height").and_then(num).unwrap_or(0.0) as usize;
    let bpc = get(pdf, d, "BitsPerComponent").and_then(num).unwrap_or(8.0) as usize;
    if mw == 0 || mh == 0 || bpc != 8 {
        return None;
    }
    let (bytes, codec) = image_bytes(sm)?;
    if codec.is_some() || bytes.len() < mw * mh {
        return None;
    }
    Some((0..w * h).map(|i| {
        let (x, y) = (i % w, i / w);
        bytes[(y * mh / h) * mw + x * mw / w]
    }).collect())
}

/// A Uint8 store (the decoded pixels pdf.js hands over): rounded, clamped.
fn clamp8(v: f64) -> u8 {
    if v.is_nan() { 0 } else { v.round().clamp(0.0, 255.0) as u8 }
}

/// The thin dark lines of a dark map, along its rows and down its columns: runs of `min_px` or more (a run at the
/// picture's edge counts at any length: tiles cut lines), the same run on consecutive rows taken together as one line
/// as thick as they are, kept when no thicker than `max_px`. -> [[x0, y0, x1, y1]] in pixels (y down).
pub fn thin_lines(dark: &[u8], w: usize, h: usize, min_px: usize, max_px: usize) -> Vec<[f64; 4]> {
    #[derive(Clone, Copy)]
    struct Band {
        s: usize,
        e: usize,
        i0: usize,
        i1: usize,
    }
    let mut out = vec![];
    let thin = |b: &Band| b.i1 - b.i0 + 1 <= max_px;
    // where a line lies across its thickness: its middle - or the picture's edge when the edge cuts it
    let across = |b: &Band, n: usize| -> f64 {
        if b.i0 == 0 { 0.0 } else if b.i1 == n - 1 { n as f64 } else { (b.i0 + b.i1 + 1) as f64 / 2.0 }
    };
    let sweep = |n: usize, len: usize, at: &dyn Fn(usize, usize) -> bool, emit: &mut dyn FnMut(Band)| {
        let mut open: Vec<Band> = vec![];
        for i in 0..n {
            let mut runs: Vec<(usize, usize)> = vec![];
            let mut k = 0;
            while k < len {
                if !at(i, k) {
                    k += 1;
                    continue;
                }
                let s = k;
                while k < len && at(i, k) {
                    k += 1;
                }
                if k - s >= min_px || s == 0 || k == len {
                    runs.push((s, k));
                }
            }
            let mut next = vec![];
            let mut used = vec![false; runs.len()];
            for mut b in open.drain(..) {
                let hit = (0..runs.len()).find(|&r| !used[r] && runs[r].0.abs_diff(b.s) <= 1 && runs[r].1.abs_diff(b.e) <= 1);
                match hit {
                    Some(r) => {
                        used[r] = true;
                        b.i1 = i;
                        next.push(b);
                    }
                    None => emit(b),
                }
            }
            for (j, r) in runs.iter().enumerate() {
                if !used[j] {
                    next.push(Band { s: r.0, e: r.1, i0: i, i1: i });
                }
            }
            open = next;
        }
        for b in open {
            emit(b);
        }
    };
    sweep(h, w, &|y, x| dark[y * w + x] != 0, &mut |b| {
        if !thin(&b) || (b.e - b.s < min_px && b.s != 0 && b.e != w) {
            return;
        }
        let y = across(&b, h);
        out.push([b.s as f64, y, b.e as f64, y]);
    });
    sweep(w, h, &|x, y| dark[y * w + x] != 0, &mut |b| {
        if !thin(&b) || (b.e - b.s < min_px && b.s != 0 && b.e != h) {
            return;
        }
        let x = across(&b, w);
        out.push([x, b.s as f64, x, b.e as f64]);
    });
    out
}

fn luma_hex(c: &str) -> f64 {
    let s = c.trim_start_matches('#');
    if s.len() < 6 {
        return 0.0;
    }
    let p = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or(0) as f64;
    p(0) * 0.3 + p(2) * 0.59 + p(4) * 0.11
}

/// The lines drawn in a page's pictures, in its points (the shown frame): lines at least `min_pt` long, no thicker
/// than `max_pt`; at most `budget` pixels read; a picture coarser than 2 pt a pixel draws none.
/// The pictures a page draws as dark maps for OCR (a scan's pixels): each with its matrix (its unit square onto the
/// shown sheet), its width and height in pixels and one byte a pixel (not 0: dark). Pictures past `budget` pixels in
/// all are left out.
pub fn image_darks(pdf: &Pdf, images: &[ImgSrc], budget: f64) -> Vec<([f64; 6], usize, usize, Vec<u8>)> {
    let mut out = vec![];
    let mut spent = 0f64;
    for im in images {
        let (stream, cs): (Option<&Stream>, Option<&Cs>) = match im.src.as_ref() {
            ImgRef::XObject(id) => (pdf.doc.get_object(*id).ok().and_then(|o| o.as_stream().ok()), None),
            ImgRef::Direct(s) => (Some(s.as_ref()), None),
            ImgRef::Inline(s, cs) => (Some(s.as_ref()), cs.as_ref()),
        };
        let Some(s) = stream else { continue };
        let w = s.dict.get(b"Width").ok().and_then(num).unwrap_or(0.0) as usize;
        let h = s.dict.get(b"Height").ok().and_then(num).unwrap_or(0.0) as usize;
        if w == 0 || h == 0 || spent + (w * h) as f64 > budget {
            continue;
        }
        spent += (w * h) as f64;
        let fill_dark = if im.mask { luma_hex(&im.fill) < 128.0 } else { true };
        if let Some((dw, dh, dark)) = dark_map(pdf, s, cs, im.mask, fill_dark) {
            out.push((im.m, dw, dh, dark));
        }
    }
    out
}

pub fn raster_segs(pdf: &Pdf, images: &[ImgSrc]) -> Vec<Seg> {
    raster_segs_with(pdf, images, 6.0, 2.5, 4e8)
}

pub fn raster_segs_with(pdf: &Pdf, images: &[ImgSrc], min_pt: f64, max_pt: f64, budget: f64) -> Vec<Seg> {
    let mut segs = vec![];
    let mut done: HashMap<ObjectId, (Vec<[f64; 4]>, usize, usize)> = HashMap::new();
    let mut spent = 0f64;
    for im in images {
        let m = im.m;
        // only pictures square to the sheet (a turned plot turns them a quarter)
        let straight = m[1].abs() < 1e-6 * m[0].abs() + 1e-9 && m[2].abs() < 1e-6 * m[3].abs() + 1e-9;
        let quarter = m[0].abs() < 1e-6 * m[1].abs() + 1e-9 && m[3].abs() < 1e-6 * m[2].abs() + 1e-9;
        if !straight && !quarter {
            continue;
        }
        let key = match im.src.as_ref() {
            ImgRef::XObject(id) => Some(*id),
            _ => None,
        };
        let got = match key.and_then(|k| done.get(&k)) {
            Some(g) => g.clone(),
            None => {
                let (stream, cs): (Option<&Stream>, Option<&Cs>) = match im.src.as_ref() {
                    ImgRef::XObject(id) => (pdf.doc.get_object(*id).ok().and_then(|o| o.as_stream().ok()), None),
                    ImgRef::Direct(s) => (Some(s.as_ref()), None),
                    ImgRef::Inline(s, cs) => (Some(s.as_ref()), cs.as_ref()),
                };
                let mut g = (vec![], 0, 0);
                if let Some(s) = stream {
                    let w = s.dict.get(b"Width").ok().and_then(num).unwrap_or(0.0) as usize;
                    let h = s.dict.get(b"Height").ok().and_then(num).unwrap_or(0.0) as usize;
                    g.1 = w;
                    g.2 = h;
                    // a pixel's size in points
                    let px_pt = (m[0].jhypot(m[1]) / w.max(1) as f64).max(m[2].jhypot(m[3]) / h.max(1) as f64);
                    if w > 0 && h > 0 && px_pt <= 2.0 && spent + (w * h) as f64 <= budget {
                        spent += (w * h) as f64;
                        let fill_dark = if im.mask { luma_hex(&im.fill) < 128.0 } else { true };
                        if let Some((dw, dh, dark)) = dark_map(pdf, s, cs, im.mask, fill_dark) {
                            let min_px = 3f64.max((min_pt / px_pt).round()) as usize;
                            let max_px = 1f64.max((max_pt / px_pt).round()) as usize;
                            g = (thin_lines(&dark, dw, dh, min_px, max_px), dw, dh);
                        }
                    }
                }
                if let Some(k) = key {
                    done.insert(k, g.clone());
                }
                g
            }
        };
        let (lines, w, h) = got;
        for [x0, y0, x1, y1] in lines {
            let p = |x: f64, y: f64| {
                let (u, v) = (x / w as f64, 1.0 - y / h as f64);
                (m[0] * u + m[2] * v + m[4], m[1] * u + m[3] * v + m[5])
            };
            let (a, b) = p(x0, y0);
            let (c, d) = p(x1, y1);
            segs.push(Seg::new(a, b, c, d));
        }
    }
    segs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ruled_picture_gives_its_thin_lines_and_not_its_blocks() {
        // 40 x 30 pixels: a 2-px rule across at row 10, a 1-px rule down at column 20, a 10 x 10 blot
        let (w, h) = (40, 30);
        let mut d = vec![0u8; w * h];
        for x in 0..w {
            d[10 * w + x] = 1;
            d[11 * w + x] = 1;
        }
        for y in 0..h {
            d[y * w + 20] = 1;
        }
        for y in 18..28 {
            for x in 2..12 {
                d[y * w + x] = 1;
            }
        }
        let ls = thin_lines(&d, w, h, 20, 3);
        assert!(ls.iter().any(|l| l[1] == 11.0 && l[3] == 11.0 && l[0] == 0.0 && l[2] == 40.0), "the rule across, at its middle: {ls:?}");
        assert!(ls.iter().any(|l| l[0] == 20.5 && l[2] == 20.5), "the rule down");
        assert!(!ls.iter().any(|l| l[1] > 17.0 && l[1] < 29.0 && l[3] > 17.0 && l[3] < 29.0 && (l[2] - l[0]) < 12.0 && l[0] >= 2.0), "the blot is no line");
    }

    #[test]
    fn a_line_cut_by_the_edge_lies_on_the_edge() {
        let (w, h) = (30, 10);
        let mut d = vec![0u8; w * h];
        for x in 0..w {
            d[x] = 1;
        }
        let ls = thin_lines(&d, w, h, 20, 3);
        assert!(ls.iter().any(|l| l[1] == 0.0 && l[3] == 0.0));
    }
}
