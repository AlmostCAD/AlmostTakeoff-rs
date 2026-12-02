//! A page's fonts loaded the way pdf.js loads them for its operator list: each shown code's character (the ToUnicode
//! map, else the encoding's glyph names, else the code itself), its width (the Widths / W arrays, else the standard
//! font's metrics), whether it is a space, and the font's facts as the file holds them (pdffonts.js: RawFont) for the
//! glyph decoding.

use crate::doc::{bytes, name, num, Pdf};
use almosttakeoff_fonts::cmap::{EncodingCMap, ToUnicode};
use almosttakeoff_fonts::encoding::{base_font_metrics, from_char_code, simple_encoding, width_by_name, SimpleEncoding};
use almosttakeoff_fonts::{CidToGid, RawFont};
use lopdf::{Dictionary, Object};
use std::collections::HashMap;
use std::sync::Arc;

/// One glyph as the font shows a code.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownGlyph {
    pub code: u32,
    pub unicode: String,
    /// The width in the font's glyph space (thousandths of the em; a Type3 font's own units).
    pub width: f64,
    pub is_space: bool,
}

/// A font loaded for a page.
#[derive(Debug)]
pub struct LoadedFont {
    pub loaded_name: String,
    /// pdf.js's name for it (the descriptor's FontName, else the BaseFont).
    pub name: String,
    /// 'TrueType', 'Type1', 'CIDFontType2', 'Type3', ...
    pub ty: String,
    pub missing: bool,
    pub t3: bool,
    pub vertical: bool,
    pub font_matrix: [f64; 6],
    pub raw: Arc<RawFont>,
    to_unicode: Option<HashMap<u32, String>>,
    fallback: HashMap<u32, String>,
    simple_unicode: Option<HashMap<u32, String>>,
    cmap: Option<EncodingCMap>,
    widths: HashMap<u32, f64>,
    default_width: f64,
}

impl LoadedFont {
    /// The glyphs a shown string draws.
    pub fn glyphs(&self, s: &[u8]) -> Vec<ShownGlyph> {
        let mut out = vec![];
        match &self.cmap {
            Some(cm) => {
                let mut i = 0;
                while i < s.len() {
                    let (code, len) = cm.read_code(s, i);
                    let is_space = len == 1 && s[i] == 0x20;
                    i += len;
                    let cid = cm.cid(code);
                    out.push(self.glyph(code, cid, is_space));
                }
            }
            None => {
                for &b in s {
                    out.push(self.glyph(b as u32, b as u32, b == 0x20));
                }
            }
        }
        out
    }

    fn glyph(&self, code: u32, width_code: u32, is_space: bool) -> ShownGlyph {
        let width = self.widths.get(&width_code).copied().unwrap_or(self.default_width);
        let mapped = match (&self.to_unicode, &self.simple_unicode) {
            (Some(tu), _) => tu.get(&code).filter(|s| !s.is_empty()).or_else(|| self.fallback.get(&code).filter(|s| !s.is_empty())).cloned(),
            (None, Some(su)) => su.get(&code).filter(|s| !s.is_empty()).cloned(),
            (None, None) => None,
        };
        let unicode = mapped.unwrap_or_else(|| if code == 0 { String::new() } else { from_char_code(code) });
        ShownGlyph { code, unicode, width, is_space }
    }
}

fn nums_of(pdf: &Pdf, o: Option<&Object>) -> Option<Vec<f64>> {
    match o? {
        Object::Array(a) => Some(a.iter().map(|x| num(pdf.resolve(x)).unwrap_or(f64::NAN)).collect()),
        _ => None,
    }
}

fn is_serif(name: &str) -> bool {
    let base = name.split('-').next().unwrap_or(name);
    let low = base.to_lowercase();
    (low.contains("serif") && !low.contains("sans")) || ["times", "georgia", "garamond", "cambria", "bookman", "palatino", "century", "baskerville", "didot", "bodoni", "minion", "constantia"].iter().any(|w| low.contains(w))
}

/// Loads a font dictionary (`loaded_name` the reader's own id for it).
pub fn load_font(pdf: &Pdf, dict: &Dictionary, loaded_name: &str) -> LoadedFont {
    let subtype = pdf.get_name(dict, "Subtype").unwrap_or_default();
    let base_font = pdf.get_name(dict, "BaseFont").unwrap_or_default();
    let composite = subtype == "Type0";
    let t3 = subtype == "Type3";
    // the descendant (a Type0 font's CIDFont) holds the descriptor and widths
    let desc_dict: &Dictionary = if composite {
        match pdf.get(dict, "DescendantFonts") {
            Some(Object::Array(a)) if !a.is_empty() => match pdf.resolve(&a[0]) {
                Object::Dictionary(d) => d,
                _ => dict,
            },
            _ => dict,
        }
    } else {
        dict
    };
    let descendant_name = if composite { pdf.get_name(desc_dict, "BaseFont") } else { None };
    let descendant_subtype = if composite { pdf.get_name(desc_dict, "Subtype") } else { None };
    let fd = pdf.get_dict(desc_dict, "FontDescriptor");
    let flags = fd.and_then(|f| pdf.get_num(f, "Flags")).unwrap_or(0.0) as u32;
    // the program
    let mut program = None;
    let mut program_kind = None;
    if let Some(fd) = fd {
        for k in ["FontFile2", "FontFile3", "FontFile"] {
            if let Some(o) = pdf.get(fd, k) {
                program_kind = Some(k.to_string());
                program = pdf.stream_bytes(o);
                break;
            }
        }
    }
    let embedded = program.is_some();
    // the name pdf.js gives it
    let name_used = {
        let lookup_base = if composite { descendant_name.clone().unwrap_or_default() } else { base_font.clone() };
        match fd.and_then(|f| pdf.get(f, "FontName")).and_then(|o| name(o).or_else(|| bytes(o).map(|b| String::from_utf8_lossy(b).into_owned()))) {
            Some(fname) if !t3 => {
                if fname != lookup_base && !lookup_base.is_empty() && lookup_base.starts_with(&fname) { lookup_base } else { fname }
            }
            _ => {
                if fd.is_none() && !t3 {
                    lookup_base.replace([',', '_'], "-")
                } else {
                    lookup_base
                }
            }
        }
    };
    let ty = if composite { descendant_subtype.clone().unwrap_or_else(|| "CIDFontType2".into()) } else { subtype.clone() };
    // the raw facts (pdffonts.js)
    let enc_obj = pdf.get(dict, "Encoding");
    let encoding_label = match enc_obj {
        Some(Object::Name(n)) => String::from_utf8_lossy(n).into_owned(),
        Some(Object::Dictionary(d)) => {
            if d.get(b"Differences").is_ok() { "differences".into() } else { pdf.get_name(d, "BaseEncoding").unwrap_or_default() }
        }
        _ => String::new(),
    };
    let cid_to_gid = if composite {
        match pdf.get(desc_dict, "CIDToGIDMap") {
            Some(Object::Name(n)) if n == b"Identity" => CidToGid::Identity,
            Some(Object::Name(_)) => CidToGid::Identity,
            Some(s @ Object::Stream(_)) => match pdf.stream_bytes(s) {
                Some(b) => CidToGid::Map(b.chunks(2).filter(|p| p.len() == 2).map(|p| ((p[0] as u16) << 8) | p[1] as u16).collect()),
                None => CidToGid::Identity,
            },
            _ => CidToGid::Identity,
        }
    } else {
        CidToGid::None
    };
    let mut names = vec![base_font.clone()];
    if let Some(dn) = &descendant_name {
        if !dn.is_empty() && !names.contains(dn) {
            names.push(dn.clone());
        }
    }
    let to_unicode_obj = dict.get(b"ToUnicode").ok();
    let raw = Arc::new(RawFont {
        name: base_font.clone(),
        names,
        subtype: subtype.clone(),
        cid: composite,
        to_unicode: to_unicode_obj.is_some(),
        encoding: encoding_label,
        symbolic: flags & 4 != 0,
        program: program.clone(),
        program_kind,
        cid_to_gid,
        descendant: descendant_subtype.clone(),
    });
    // the ToUnicode map
    let to_unicode = to_unicode_obj.and_then(|o| pdf.stream_bytes(o)).map(|b| ToUnicode::parse(&b).map).filter(|m| !m.is_empty());
    // the encoding (simple fonts) and the codes' names
    let mut simple: Option<SimpleEncoding> = None;
    let mut cmap = None;
    let mut vertical = false;
    if composite {
        let cm = match enc_obj {
            Some(Object::Name(n)) => {
                let nm = String::from_utf8_lossy(n);
                EncodingCMap::identity(nm.ends_with("-V"))
            }
            Some(s @ Object::Stream(_)) => pdf.stream_bytes(s).map(|b| EncodingCMap::parse(&b)).unwrap_or_else(|| EncodingCMap::identity(false)),
            _ => EncodingCMap::identity(false),
        };
        vertical = cm.vertical;
        cmap = Some(cm);
    } else {
        let (base_name, diffs) = match enc_obj {
            Some(Object::Name(n)) => (Some(String::from_utf8_lossy(n).into_owned()), HashMap::new()),
            Some(Object::Dictionary(d)) => {
                let mut diffs = HashMap::new();
                if let Some(Object::Array(a)) = pdf.get(d, "Differences") {
                    let mut idx = 0u32;
                    for e in a {
                        match pdf.resolve(e) {
                            o @ (Object::Integer(_) | Object::Real(_)) => idx = num(o).unwrap_or(0.0) as u32,
                            Object::Name(n) => {
                                diffs.insert(idx, String::from_utf8_lossy(n).into_owned());
                                idx += 1;
                            }
                            _ => {}
                        }
                    }
                }
                (pdf.get_name(d, "BaseEncoding"), diffs)
            }
            _ => (None, HashMap::new()),
        };
        simple = Some(simple_encoding(base_name.as_deref(), diffs, &ty, if fd.is_some() { flags } else if almosttakeoff_fonts::encoding::is_symbols_font_name(name_used.split('-').next().unwrap_or("")) { 4 } else { 32 }, embedded, &name_used));
    }
    let has_encoding = simple.as_ref().is_some_and(|s| s.base_name.is_some() || !s.differences.is_empty());
    let simple_unicode = simple.as_ref().map(|s| s.to_unicode());
    let fallback = if to_unicode.is_some() && has_encoding { simple_unicode.clone().unwrap_or_default() } else { HashMap::new() };
    // widths
    let mut widths = HashMap::new();
    let mut default_width = 0.0;
    if composite {
        default_width = pdf.get_num(desc_dict, "DW").unwrap_or(1000.0);
        if let Some(Object::Array(w)) = pdf.get(desc_dict, "W") {
            let w: Vec<&Object> = w.iter().map(|x| pdf.resolve(x)).collect();
            let mut i = 0;
            while i < w.len() {
                let Some(start) = num(w[i]) else { break };
                match w.get(i + 1) {
                    Some(Object::Array(list)) => {
                        for (k, x) in list.iter().enumerate() {
                            if let Some(v) = num(pdf.resolve(x)) {
                                widths.insert(start as u32 + k as u32, v);
                            }
                        }
                        i += 2;
                    }
                    Some(o) => {
                        let (Some(end), Some(v)) = (num(o), w.get(i + 2).and_then(|x| num(x))) else { break };
                        let (a, b) = (start as u32, end as u32);
                        if b >= a && b - a <= 0x10000 {
                            for c in a..=b {
                                widths.insert(c, v);
                            }
                        }
                        i += 3;
                    }
                    None => break,
                }
            }
        }
    } else if let Some(ws) = nums_of(pdf, pdf.get(dict, "Widths")) {
        let first = pdf.get_num(dict, "FirstChar").unwrap_or(0.0) as u32;
        for (k, v) in ws.iter().enumerate() {
            if v.is_finite() {
                widths.insert(first + k as u32, *v);
            }
        }
        default_width = fd.and_then(|f| pdf.get_num(f, "MissingWidth")).unwrap_or(0.0);
    } else if !t3 {
        // a standard font's metrics, by the glyph names of its codes
        let metrics_name = if base_font.is_empty() { name_used.clone() } else { base_font.replace([',', '_'], "-") };
        let found = base_font_metrics(&metrics_name).or_else(|| base_font_metrics(if is_serif(&metrics_name) { "Times-Roman" } else { "Helvetica" }));
        if let Some((dw, table)) = found {
            default_width = dw;
            if let (Some(table), Some(enc)) = (table, &simple) {
                for code in 0..256u32 {
                    let diff = enc.differences.get(&code).and_then(|n| width_by_name(table, n));
                    let base = enc.default.get(code as usize).and_then(|n| width_by_name(table, n));
                    if let Some(w) = diff.or(base) {
                        widths.insert(code, w);
                    }
                }
            }
        }
    }
    let font_matrix = if t3 {
        nums_of(pdf, pdf.get(dict, "FontMatrix")).filter(|v| v.len() == 6 && v.iter().all(|x| x.is_finite())).map(|v| [v[0], v[1], v[2], v[3], v[4], v[5]]).unwrap_or([0.001, 0.0, 0.0, 0.001, 0.0, 0.0])
    } else {
        [0.001, 0.0, 0.0, 0.001, 0.0, 0.0]
    };
    LoadedFont {
        loaded_name: loaded_name.to_string(),
        name: name_used,
        ty,
        missing: !embedded,
        t3,
        vertical,
        font_matrix,
        raw,
        to_unicode,
        fallback,
        simple_unicode: if composite { None } else { simple_unicode },
        cmap,
        widths,
        default_width,
    }
}
