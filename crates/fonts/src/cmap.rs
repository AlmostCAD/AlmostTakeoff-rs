//! CMaps as a PDF holds them: a ToUnicode map (bfchar / bfrange: code -> text) and a Type0 font's encoding (its
//! codespace ranges split the shown string into codes; cidchar / cidrange give each code its CID). The predefined
//! Identity-H / Identity-V are two bytes a code, CID = code; another predefined CMap is read the same way (an
//! approximation: the CJK CMaps are not shipped).

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Hex(Vec<u8>),
    Num(i64),
    Name(String),
    Word(String),
    ArrOpen,
    ArrClose,
    Str(Vec<u8>),
}

fn tokens(data: &[u8]) -> Vec<Tok> {
    let mut out = vec![];
    let mut i = 0;
    let n = data.len();
    while i < n {
        let c = data[i];
        match c {
            b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | b'\0' => i += 1,
            b'%' => {
                while i < n && data[i] != b'\n' && data[i] != b'\r' {
                    i += 1;
                }
            }
            b'<' if i + 1 < n && data[i + 1] == b'<' => {
                out.push(Tok::Word("<<".into()));
                i += 2;
            }
            b'>' if i + 1 < n && data[i + 1] == b'>' => {
                out.push(Tok::Word(">>".into()));
                i += 2;
            }
            b'<' => {
                i += 1;
                let mut digits = vec![];
                while i < n && data[i] != b'>' {
                    if data[i].is_ascii_hexdigit() {
                        digits.push(data[i]);
                    }
                    i += 1;
                }
                i += 1;
                if digits.len() % 2 == 1 {
                    digits.push(b'0');
                }
                let bytes = digits.chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap_or("00"), 16).unwrap_or(0)).collect();
                out.push(Tok::Hex(bytes));
            }
            b'(' => {
                i += 1;
                let mut depth = 1;
                let mut s = vec![];
                while i < n {
                    let ch = data[i];
                    if ch == b'\\' && i + 1 < n {
                        s.push(data[i + 1]);
                        i += 2;
                        continue;
                    }
                    if ch == b'(' {
                        depth += 1;
                    } else if ch == b')' {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    s.push(ch);
                    i += 1;
                }
                out.push(Tok::Str(s));
            }
            b'[' => {
                out.push(Tok::ArrOpen);
                i += 1;
            }
            b']' => {
                out.push(Tok::ArrClose);
                i += 1;
            }
            b'{' | b'}' => i += 1,
            b'/' => {
                i += 1;
                let st = i;
                while i < n && !is_delim(data[i]) {
                    i += 1;
                }
                out.push(Tok::Name(String::from_utf8_lossy(&data[st..i]).into()));
            }
            _ => {
                let st = i;
                while i < n && !is_delim(data[i]) {
                    i += 1;
                }
                if i == st {
                    i += 1;
                    continue;
                }
                let w = String::from_utf8_lossy(&data[st..i]).to_string();
                match w.parse::<i64>() {
                    Ok(v) => out.push(Tok::Num(v)),
                    Err(_) => out.push(Tok::Word(w)),
                }
            }
        }
    }
    out
}

fn is_delim(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | b'\0' | b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

fn be(b: &[u8]) -> u32 {
    b.iter().fold(0u32, |a, &x| (a << 8) | x as u32)
}

/// A ToUnicode CMap: code -> text (UTF-16BE in the map, as a string here).
#[derive(Clone, Debug, Default)]
pub struct ToUnicode {
    pub map: HashMap<u32, String>,
}

fn utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b.chunks(2).map(|p| if p.len() == 2 { ((p[0] as u16) << 8) | p[1] as u16 } else { p[0] as u16 }).collect();
    String::from_utf16_lossy(&units)
}

impl ToUnicode {
    /// Parses a ToUnicode stream (bfchar and bfrange).
    pub fn parse(data: &[u8]) -> ToUnicode {
        let t = tokens(data);
        let mut map = HashMap::new();
        let mut i = 0;
        while i < t.len() {
            match &t[i] {
                Tok::Word(w) if w == "beginbfchar" => {
                    i += 1;
                    while i + 1 < t.len() && t[i] != Tok::Word("endbfchar".into()) {
                        if let (Tok::Hex(src), dst) = (&t[i], &t[i + 1]) {
                            let v = match dst {
                                Tok::Hex(d) => utf16(d),
                                Tok::Name(nm) => crate::encoding::glyph_unicode(nm).and_then(char::from_u32).map(String::from).unwrap_or_default(),
                                Tok::Num(n) => char::from_u32(*n as u32).map(String::from).unwrap_or_default(),
                                _ => String::new(),
                            };
                            map.insert(be(src), v);
                        }
                        i += 2;
                    }
                }
                Tok::Word(w) if w == "beginbfrange" => {
                    i += 1;
                    while i + 2 < t.len() && t[i] != Tok::Word("endbfrange".into()) {
                        let (Tok::Hex(lo), Tok::Hex(hi)) = (&t[i], &t[i + 1]) else {
                            i += 1;
                            continue;
                        };
                        let (lo, hi) = (be(lo), be(hi));
                        match &t[i + 2] {
                            Tok::Hex(d) => {
                                // the destination's last unit counts up through the range
                                let mut units: Vec<u16> = d.chunks(2).map(|p| if p.len() == 2 { ((p[0] as u16) << 8) | p[1] as u16 } else { p[0] as u16 }).collect();
                                if units.is_empty() {
                                    units.push(0);
                                }
                                let last = units.len() - 1;
                                let base = units[last] as u32;
                                if hi >= lo && hi - lo <= 0x10000 {
                                    for (k, code) in (lo..=hi).enumerate() {
                                        units[last] = ((base + k as u32) & 0xffff) as u16;
                                        map.insert(code, String::from_utf16_lossy(&units));
                                    }
                                }
                                i += 3;
                            }
                            Tok::ArrOpen => {
                                let mut j = i + 3;
                                let mut code = lo;
                                while j < t.len() && t[j] != Tok::ArrClose {
                                    if let Tok::Hex(d) = &t[j] {
                                        if code <= hi {
                                            map.insert(code, utf16(d));
                                        }
                                        code += 1;
                                    }
                                    j += 1;
                                }
                                i = j + 1;
                            }
                            _ => i += 3,
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
        ToUnicode { map }
    }
}

/// A Type0 font's encoding CMap: how the shown bytes split into codes and each code's CID.
#[derive(Clone, Debug, Default)]
pub struct EncodingCMap {
    /// codespace ranges by byte length (1..4): [(lo, hi)].
    pub codespace: [Vec<(u32, u32)>; 4],
    /// code -> CID ranges [(lo, hi, cid of lo)] (none: CID = code).
    pub cids: Vec<(u32, u32, u32)>,
    pub identity: bool,
    pub vertical: bool,
}

impl EncodingCMap {
    /// Identity-H / Identity-V (and any other predefined name, read as two bytes a code).
    pub fn identity(vertical: bool) -> EncodingCMap {
        let mut c = EncodingCMap { identity: true, vertical, ..Default::default() };
        c.codespace[1].push((0, 0xffff));
        c
    }

    /// Parses an embedded CMap stream (codespacerange, cidrange, cidchar; WMode).
    pub fn parse(data: &[u8]) -> EncodingCMap {
        let t = tokens(data);
        let mut c = EncodingCMap::default();
        let mut i = 0;
        while i < t.len() {
            match &t[i] {
                Tok::Name(n) if n == "WMode" => {
                    if let Some(Tok::Num(v)) = t.get(i + 1) {
                        c.vertical = *v == 1;
                    }
                }
                Tok::Word(w) if w == "begincodespacerange" => {
                    i += 1;
                    while i + 1 < t.len() && t[i] != Tok::Word("endcodespacerange".into()) {
                        if let (Tok::Hex(lo), Tok::Hex(hi)) = (&t[i], &t[i + 1]) {
                            let n = lo.len().clamp(1, 4);
                            c.codespace[n - 1].push((be(lo), be(hi)));
                        }
                        i += 2;
                    }
                }
                Tok::Word(w) if w == "begincidrange" => {
                    i += 1;
                    while i + 2 < t.len() && t[i] != Tok::Word("endcidrange".into()) {
                        if let (Tok::Hex(lo), Tok::Hex(hi), Tok::Num(cid)) = (&t[i], &t[i + 1], &t[i + 2]) {
                            c.cids.push((be(lo), be(hi), *cid as u32));
                        }
                        i += 3;
                    }
                }
                Tok::Word(w) if w == "begincidchar" => {
                    i += 1;
                    while i + 1 < t.len() && t[i] != Tok::Word("endcidchar".into()) {
                        if let (Tok::Hex(src), Tok::Num(cid)) = (&t[i], &t[i + 1]) {
                            let s = be(src);
                            c.cids.push((s, s, *cid as u32));
                        }
                        i += 2;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        if c.codespace.iter().all(Vec::is_empty) {
            c.codespace[1].push((0, 0xffff));
        }
        c
    }

    /// pdf.js readCharCode: the code at `at` and its length in bytes (no codespace fits: code 0, one byte).
    pub fn read_code(&self, s: &[u8], at: usize) -> (u32, usize) {
        let mut c: u32 = 0;
        for n in 0..4 {
            let Some(&b) = s.get(at + n) else { break };
            c = (c << 8) | b as u32;
            if self.codespace[n].iter().any(|&(lo, hi)| c >= lo && c <= hi) {
                return (c, n + 1);
            }
        }
        (0, 1)
    }

    /// A code's CID.
    pub fn cid(&self, code: u32) -> u32 {
        if self.cids.is_empty() {
            return code;
        }
        for &(lo, hi, cid) in &self.cids {
            if code >= lo && code <= hi {
                return cid + (code - lo);
            }
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_to_unicode_map_reads_chars_and_ranges() {
        let m = ToUnicode::parse(b"/CIDInit /ProcSet findresource begin 2 beginbfchar <01> <0041> <02> <00D8> endbfchar 1 beginbfrange <10> <12> <0030> endbfrange 1 beginbfrange <20> <21> [<0058> <0059>] endbfrange end");
        assert_eq!(m.map[&1], "A");
        assert_eq!(m.map[&2], "Ø");
        assert_eq!(m.map[&0x11], "1");
        assert_eq!(m.map[&0x21], "Y");
    }

    #[test]
    fn identity_reads_two_bytes_a_code() {
        let c = EncodingCMap::identity(false);
        assert_eq!(c.read_code(&[0, 5, 1, 2], 0), (5, 2));
        assert_eq!(c.read_code(&[0, 5, 1, 2], 2), (0x102, 2));
        let e = EncodingCMap::parse(b"begincodespacerange <00> <80> <8140> <FFFF> endcodespacerange 1 begincidrange <8140> <817f> 633 endcidrange");
        assert_eq!(e.read_code(&[0x41], 0), (0x41, 1));
        assert_eq!(e.read_code(&[0x81, 0x41], 0), (0x8141, 2));
        assert_eq!(e.cid(0x8141), 634);
    }
}
