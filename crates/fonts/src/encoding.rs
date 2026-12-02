//! The PDF's standard encodings, glyph names to characters and the standard 14 fonts' widths, the way pdf.js reads a
//! simple font with no ToUnicode map (its `_simpleFontToUnicode`, `extractDataStructures`, `getBaseFontMetrics`): what
//! the JS engine calls a font's "live" character, the one pdf.js hands over.

use crate::tables::*;
use std::collections::HashMap;

/// A standard encoding by name (None for one pdf.js does not know).
pub fn encoding(name: &str) -> Option<&'static [&'static str; 256]> {
    match name {
        "WinAnsiEncoding" => Some(&WIN_ANSI_ENCODING),
        "StandardEncoding" => Some(&STANDARD_ENCODING),
        "MacRomanEncoding" => Some(&MAC_ROMAN_ENCODING),
        "SymbolSetEncoding" => Some(&SYMBOL_SET_ENCODING),
        "ZapfDingbatsEncoding" => Some(&ZAPF_DINGBATS_ENCODING),
        _ => None,
    }
}

/// A glyph name's Unicode value from the glyph list.
pub fn glyph_unicode(name: &str) -> Option<u32> {
    GLYPHS_UNICODE.binary_search_by(|(k, _)| (*k).cmp(name)).ok().map(|i| GLYPHS_UNICODE[i].1)
}

/// pdf.js getUnicodeForGlyph: the list, else uniXXXX / uXXXX(XX) in capitals; -1 when the name does not say.
pub fn unicode_for_glyph(name: &str) -> i64 {
    if let Some(u) = glyph_unicode(name) {
        return u as i64;
    }
    if name.is_empty() {
        return -1;
    }
    let b = name.as_bytes();
    if b[0] == b'u' {
        let hex = if name.len() == 7 && b[1] == b'n' && b[2] == b'i' {
            &name[3..]
        } else if (5..=7).contains(&name.len()) {
            &name[1..]
        } else {
            return -1;
        };
        if hex == hex.to_uppercase() {
            if let Some(v) = parse_int_hex(hex) {
                return v;
            }
        }
    }
    -1
}

/// JS parseInt(s, 16): the leading hex digits (None when there are none).
fn parse_int_hex(s: &str) -> Option<i64> {
    let t = s.trim_start();
    let (neg, t) = match t.strip_prefix('-') { Some(r) => (true, r), None => (false, t.strip_prefix('+').unwrap_or(t)) };
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
    let digits: String = t.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    if digits.is_empty() {
        return None;
    }
    let v = i64::from_str_radix(&digits[..digits.len().min(15)], 16).ok()?;
    Some(if neg { -v } else { v })
}

/// pdf.js normalizeFontName: ',' and '_' as '-', no spaces.
pub fn normalize_font_name(name: &str) -> String {
    name.chars().filter(|c| !c.is_whitespace()).map(|c| if c == ',' || c == '_' { '-' } else { c }).collect()
}

/// The standard font a font name stands for (pdf.js getStdFontMap).
pub fn standard_font_name(name: &str) -> Option<&'static str> {
    let n = normalize_font_name(name);
    STD_FONT_MAP.binary_search_by(|(k, _)| (*k).cmp(n.as_str())).ok().map(|i| STD_FONT_MAP[i].1)
}

/// A standard font's widths: (default width for a fixed-pitch font, widths by glyph name), as pdf.js
/// getBaseFontMetrics (the name looked up as is and through the standard map).
pub fn base_font_metrics(name: &str) -> Option<(f64, Option<&'static [(&'static str, u32)]>)> {
    let look = STD_FONT_MAP.binary_search_by(|(k, _)| (*k).cmp(name)).ok().map(|i| STD_FONT_MAP[i].1).unwrap_or(name);
    let i = STD_METRICS.binary_search_by(|(k, _, _)| (*k).cmp(look)).ok()?;
    let (_, fixed, table) = STD_METRICS[i];
    if fixed > 0 { Some((fixed as f64, None)) } else { Some((0.0, Some(table))) }
}

/// A glyph's width in a standard font's table.
pub fn width_by_name(table: &[(&str, u32)], name: &str) -> Option<f64> {
    table.binary_search_by(|(k, _)| (*k).cmp(name)).ok().map(|i| table[i].1 as f64)
}

/// The symbol fonts pdf.js knows by name (getSymbolsFonts).
pub fn is_symbols_font_name(name: &str) -> bool {
    matches!(name, "Dingbats" | "Symbol" | "ZapfDingbats" | "Wingdings" | "Wingdings-Bold" | "Wingdings-Regular")
}

/// How a simple font's codes are named: the encoding pdf.js settles on and the font's Differences.
#[derive(Clone, Debug, Default)]
pub struct SimpleEncoding {
    /// The base encoding's name pdf.js keeps (only MacRoman, MacExpert, WinAnsi; None otherwise).
    pub base_name: Option<String>,
    /// The default encoding (by code).
    pub default: Vec<String>,
    /// Differences (code -> glyph name).
    pub differences: HashMap<u32, String>,
}

/// pdf.js extractDataStructures' choice of encoding for a simple font. encoding_name: the /Encoding name (or the
/// dict's /BaseEncoding); differences: the dict's; ty: 'TrueType', 'Type1', ...; flags: the descriptor's; embedded:
/// a font program is in the file; font_name: its name.
pub fn simple_encoding(encoding_name: Option<&str>, differences: HashMap<u32, String>, ty: &str, flags: u32, embedded: bool, font_name: &str) -> SimpleEncoding {
    let mut base = encoding_name.filter(|n| matches!(*n, "MacRomanEncoding" | "MacExpertEncoding" | "WinAnsiEncoding")).map(String::from);
    let non_embedded = !embedded;
    let sym_name = is_symbols_font_name(font_name);
    if base.is_some() && non_embedded && sym_name {
        base = None;
    }
    let default: &[&str; 256] = if let Some(b) = &base {
        encoding(b).unwrap_or(&STANDARD_ENCODING)
    } else {
        let mut symbolic = flags & 4 != 0;
        let nonsymbolic = flags & 32 != 0;
        if ty == "TrueType" && symbolic && nonsymbolic && !differences.is_empty() {
            symbolic = false;
        }
        let mut e: &[&str; 256] = &STANDARD_ENCODING;
        if ty == "TrueType" && !nonsymbolic {
            e = &WIN_ANSI_ENCODING;
        }
        if symbolic || sym_name {
            e = &MAC_ROMAN_ENCODING;
            if non_embedded {
                let low = font_name.to_lowercase();
                if low.contains("symbol") {
                    e = &SYMBOL_SET_ENCODING;
                } else if low.contains("dingbats") {
                    e = &ZAPF_DINGBATS_ENCODING;
                } else if low.contains("wingdings") {
                    e = &WIN_ANSI_ENCODING;
                }
            }
        }
        e
    };
    SimpleEncoding { base_name: base, default: default.iter().map(|s| s.to_string()).collect(), differences }
}

impl SimpleEncoding {
    /// The glyph name of a code (the differences over the default), "" when none.
    pub fn name_of(&self, code: u32) -> &str {
        if let Some(n) = self.differences.get(&code) {
            if n != ".notdef" {
                return n;
            }
        }
        self.default.get(code as usize).map(String::as_str).unwrap_or("")
    }

    /// pdf.js _simpleFontToUnicode: code -> character, for every code the encoding names.
    pub fn to_unicode(&self) -> HashMap<u32, String> {
        self.to_unicode_forced(false)
    }

    fn to_unicode_forced(&self, force_glyphs: bool) -> HashMap<u32, String> {
        let mut enc: Vec<String> = self.default.clone();
        for (&code, name) in &self.differences {
            if name == ".notdef" {
                continue;
            }
            let i = code as usize;
            if i >= enc.len() {
                enc.resize(i + 1, String::new());
            }
            enc[i] = name.clone();
        }
        let mut out = HashMap::new();
        for (charcode, glyph_name) in enc.iter().enumerate() {
            if glyph_name.is_empty() {
                continue;
            }
            if let Some(u) = glyph_unicode(glyph_name) {
                out.insert(charcode as u32, from_char_code(u));
                continue;
            }
            let b = glyph_name.as_bytes();
            let mut code: f64 = 0.0;
            match b[0] {
                b'G' if glyph_name.len() == 3 => code = parse_int_hex(&glyph_name[1..]).map(|v| v as f64).unwrap_or(f64::NAN),
                b'g' if glyph_name.len() == 5 => code = parse_int_hex(&glyph_name[1..]).map(|v| v as f64).unwrap_or(f64::NAN),
                b'C' | b'c' if (3..=4).contains(&glyph_name.len()) => {
                    let code_str = &glyph_name[1..];
                    if force_glyphs {
                        code = parse_int_hex(code_str).map(|v| v as f64).unwrap_or(f64::NAN);
                    } else {
                        code = code_str.parse::<f64>().unwrap_or(f64::NAN);
                        if code.is_nan() && parse_int_hex(code_str).is_some() {
                            return self.to_unicode_forced(true);
                        }
                    }
                }
                b'u' => {
                    let u = unicode_for_glyph(glyph_name);
                    if u != -1 {
                        code = u as f64;
                    }
                }
                _ => {
                    if matches!(glyph_name.as_str(), "f_h" | "f_t" | "T_h") {
                        out.insert(charcode as u32, glyph_name.replace('_', ""));
                        continue;
                    }
                }
            }
            if code > 0.0 && code <= 1_114_111.0 && code.fract() == 0.0 {
                if self.base_name.is_some() && code == charcode as f64 {
                    if let Some(be) = self.base_name.as_deref().and_then(encoding) {
                        let n = be[charcode.min(255)];
                        if !n.is_empty() {
                            out.insert(charcode as u32, glyph_unicode(n).map(from_char_code).unwrap_or_else(|| "\u{0}".into()));
                            continue;
                        }
                    }
                }
                out.insert(charcode as u32, char::from_u32(code as u32).map(String::from).unwrap_or_default());
            }
        }
        out
    }
}

/// JS String.fromCharCode of one value (a UTF-16 unit: values over 0xFFFF are cut to 16 bits; a lone surrogate reads
/// as U+FFFD here, Rust strings hold none).
pub fn from_char_code(u: u32) -> String {
    let v = u & 0xffff;
    char::from_u32(v).map(String::from).unwrap_or_else(|| "\u{fffd}".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_as_characters() {
        assert_eq!(glyph_unicode("A"), Some(0x41));
        assert_eq!(glyph_unicode("Oslash"), Some(0xd8));
        assert_eq!(unicode_for_glyph("uni00B0"), 0xb0);
        assert_eq!(unicode_for_glyph("u1F600"), 0x1f600);
        assert_eq!(unicode_for_glyph("nothing"), -1);
    }

    #[test]
    fn helvetica_has_its_widths_and_arial_takes_them() {
        let (_, t) = base_font_metrics("Helvetica").unwrap();
        assert_eq!(width_by_name(t.unwrap(), "space"), Some(278.0));
        assert_eq!(standard_font_name("Arial,Bold"), Some("Helvetica-Bold"));
        let (w, t) = base_font_metrics("Courier").unwrap();
        assert!(t.is_none() && w == 600.0);
    }

    #[test]
    fn a_win_ansi_font_names_its_codes_and_differences_win() {
        let mut d = HashMap::new();
        d.insert(65u32, "B".to_string());
        let e = simple_encoding(Some("WinAnsiEncoding"), d, "TrueType", 4, true, "X");
        let u = e.to_unicode();
        assert_eq!(u[&66], "B");
        assert_eq!(u[&65], "B", "Differences over the base");
        assert_eq!(u[&0xb0], "°");
    }
}
