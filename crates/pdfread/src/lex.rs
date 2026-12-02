//! A content stream's objects and operators (the PDF lexer, as pdf.js reads one): numbers (doubles), names, strings,
//! arrays, dictionaries, commands, and inline images (BI ... ID data EI: the picture as an object, then EI).

/// A content-stream object.
#[derive(Clone, Debug, PartialEq)]
pub enum Obj {
    Num(f64),
    Bool(bool),
    Null,
    Name(String),
    Str(Vec<u8>),
    Arr(Vec<Obj>),
    Dict(Vec<(String, Obj)>),
    /// An inline picture: its dictionary and its bytes.
    Image(Vec<(String, Obj)>, Vec<u8>),
}

impl Obj {
    pub fn num(&self) -> Option<f64> {
        match self {
            Obj::Num(v) => Some(*v),
            _ => None,
        }
    }
    pub fn name(&self) -> Option<&str> {
        match self {
            Obj::Name(n) => Some(n),
            _ => None,
        }
    }
    pub fn dict_get(&self, k: &str) -> Option<&Obj> {
        match self {
            Obj::Dict(d) | Obj::Image(d, _) => d.iter().find(|(n, _)| n == k).map(|(_, v)| v),
            _ => None,
        }
    }
}

/// A lexed token: an object, or a command.
#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Obj(Obj),
    Cmd(String),
}

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | b'\0')
}
fn is_delim(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

/// The lexer over a content stream's bytes.
pub struct Lexer<'a> {
    s: &'a [u8],
    pub i: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(s: &'a [u8]) -> Self {
        Lexer { s, i: 0 }
    }

    fn skip_ws(&mut self) {
        while self.i < self.s.len() {
            let c = self.s[self.i];
            if is_ws(c) {
                self.i += 1;
            } else if c == b'%' {
                while self.i < self.s.len() && self.s[self.i] != b'\n' && self.s[self.i] != b'\r' {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
    }

    fn number(&mut self) -> f64 {
        // pdf.js getNumber: a sign (doubled signs read as one), digits, one point, digits
        let s = self.s;
        let mut neg = false;
        while self.i < s.len() && (s[self.i] == b'-' || s[self.i] == b'+') {
            if s[self.i] == b'-' {
                neg = true;
            }
            self.i += 1;
        }
        let st = self.i;
        let mut seen_dot = false;
        while self.i < s.len() {
            let c = s[self.i];
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == b'.' && !seen_dot {
                seen_dot = true;
                self.i += 1;
            } else if c == b'.' || c == b'-' {
                // (a second point or a minus inside a number is skipped, as pdf.js does)
                self.i += 1;
            } else {
                break;
            }
        }
        let txt: String = s[st..self.i].iter().filter(|c| c.is_ascii_digit() || **c == b'.').map(|&c| c as char).collect();
        let mut first_dot = true;
        let clean: String = txt.chars().filter(|&c| if c == '.' { let k = first_dot; first_dot = false; k } else { true }).collect();
        let v: f64 = if clean.is_empty() || clean == "." { 0.0 } else { clean.parse().unwrap_or(0.0) };
        if neg { -v } else { v }
    }

    fn name(&mut self) -> String {
        let s = self.s;
        let mut out = vec![];
        while self.i < s.len() && !is_ws(s[self.i]) && !is_delim(s[self.i]) {
            let c = s[self.i];
            if c == b'#' && self.i + 2 < s.len() && s[self.i + 1].is_ascii_hexdigit() && s[self.i + 2].is_ascii_hexdigit() {
                let h = std::str::from_utf8(&s[self.i + 1..self.i + 3]).unwrap_or("00");
                out.push(u8::from_str_radix(h, 16).unwrap_or(0));
                self.i += 3;
            } else {
                out.push(c);
                self.i += 1;
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn literal(&mut self) -> Vec<u8> {
        let s = self.s;
        let mut out = vec![];
        let mut depth = 1;
        while self.i < s.len() {
            let c = s[self.i];
            self.i += 1;
            match c {
                b'(' => {
                    depth += 1;
                    out.push(c);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                }
                b'\\' => {
                    if self.i >= s.len() {
                        break;
                    }
                    let e = s[self.i];
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'\r' => {
                            if self.i < s.len() && s[self.i] == b'\n' {
                                self.i += 1;
                            }
                        }
                        b'\n' => {}
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                if self.i < s.len() && (b'0'..=b'7').contains(&s[self.i]) {
                                    v = v * 8 + (s[self.i] - b'0') as u32;
                                    self.i += 1;
                                } else {
                                    break;
                                }
                            }
                            out.push((v & 0xff) as u8);
                        }
                        _ => out.push(e),
                    }
                }
                _ => out.push(c),
            }
        }
        out
    }

    fn hex(&mut self) -> Vec<u8> {
        let s = self.s;
        let mut digits = vec![];
        while self.i < s.len() && s[self.i] != b'>' {
            if s[self.i].is_ascii_hexdigit() {
                digits.push(s[self.i]);
            }
            self.i += 1;
        }
        self.i += 1;
        if digits.len() % 2 == 1 {
            digits.push(b'0');
        }
        digits.chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap_or("00"), 16).unwrap_or(0)).collect()
    }

    /// The next token, or None at the end.
    pub fn next_tok(&mut self) -> Option<Tok> {
        self.skip_ws();
        let s = self.s;
        if self.i >= s.len() {
            return None;
        }
        let c = s[self.i];
        match c {
            b'0'..=b'9' | b'+' | b'-' | b'.' => Some(Tok::Obj(Obj::Num(self.number()))),
            b'/' => {
                self.i += 1;
                Some(Tok::Obj(Obj::Name(self.name())))
            }
            b'(' => {
                self.i += 1;
                Some(Tok::Obj(Obj::Str(self.literal())))
            }
            b'<' if s.get(self.i + 1) == Some(&b'<') => {
                self.i += 2;
                Some(Tok::Obj(self.dict_body()))
            }
            b'<' => {
                self.i += 1;
                Some(Tok::Obj(Obj::Str(self.hex())))
            }
            b'[' => {
                self.i += 1;
                let mut arr = vec![];
                loop {
                    self.skip_ws();
                    if self.i >= s.len() {
                        break;
                    }
                    if s[self.i] == b']' {
                        self.i += 1;
                        break;
                    }
                    match self.next_tok() {
                        Some(Tok::Obj(o)) => arr.push(o),
                        Some(Tok::Cmd(_)) => {}
                        None => break,
                    }
                }
                Some(Tok::Obj(Obj::Arr(arr)))
            }
            b']' | b'>' | b')' | b'{' | b'}' => {
                self.i += 1;
                self.next_tok()
            }
            _ => {
                let st = self.i;
                while self.i < s.len() && !is_ws(s[self.i]) && !is_delim(s[self.i]) {
                    self.i += 1;
                }
                if self.i == st {
                    self.i += 1;
                    return self.next_tok();
                }
                let w = String::from_utf8_lossy(&s[st..self.i]).into_owned();
                match w.as_str() {
                    "true" => Some(Tok::Obj(Obj::Bool(true))),
                    "false" => Some(Tok::Obj(Obj::Bool(false))),
                    "null" => Some(Tok::Obj(Obj::Null)),
                    "BI" => Some(self.inline_image()),
                    _ => Some(Tok::Cmd(w)),
                }
            }
        }
    }

    fn dict_body(&mut self) -> Obj {
        let mut out = vec![];
        loop {
            self.skip_ws();
            if self.i >= self.s.len() {
                break;
            }
            if self.s[self.i] == b'>' {
                self.i += if self.s.get(self.i + 1) == Some(&b'>') { 2 } else { 1 };
                break;
            }
            match self.next_tok() {
                Some(Tok::Obj(Obj::Name(k))) => {
                    self.skip_ws();
                    if self.i < self.s.len() && self.s[self.i] == b'>' {
                        out.push((k, Obj::Null));
                        continue;
                    }
                    match self.next_tok() {
                        Some(Tok::Obj(v)) => out.push((k, v)),
                        _ => break,
                    }
                }
                Some(_) => {}
                None => break,
            }
        }
        Obj::Dict(out)
    }

    /// BI <dict entries> ID <data> EI: the picture as an object (the EI command follows it).
    fn inline_image(&mut self) -> Tok {
        let mut dict = vec![];
        loop {
            self.skip_ws();
            match self.next_tok() {
                Some(Tok::Cmd(c)) if c == "ID" => break,
                Some(Tok::Obj(Obj::Name(k))) => match self.next_tok() {
                    Some(Tok::Obj(v)) => dict.push((k, v)),
                    Some(Tok::Cmd(c)) if c == "ID" => break,
                    _ => break,
                },
                None => return Tok::Obj(Obj::Image(dict, vec![])),
                _ => {}
            }
        }
        // one white-space byte after ID, then the data up to an EI standing alone
        if self.i < self.s.len() && is_ws(self.s[self.i]) {
            self.i += 1;
        }
        let st = self.i;
        let s = self.s;
        let mut end = s.len();
        let mut j = st;
        while j + 1 < s.len() {
            if s[j] == b'E' && s[j + 1] == b'I' && (j == st || is_ws(s[j - 1])) && (j + 2 >= s.len() || is_ws(s[j + 2]) || is_delim(s[j + 2])) {
                end = j;
                break;
            }
            j += 1;
        }
        let mut data_end = end;
        while data_end > st && is_ws(s[data_end - 1]) {
            data_end -= 1;
        }
        let data = s[st..data_end].to_vec();
        // the EI is left for the reader: it is the command
        self.i = end;
        Tok::Obj(Obj::Image(dict, data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(s: &[u8]) -> Vec<Tok> {
        let mut l = Lexer::new(s);
        let mut out = vec![];
        while let Some(t) = l.next_tok() {
            out.push(t);
        }
        out
    }

    #[test]
    fn reads_operands_and_commands() {
        let t = toks(b"q 1 0 0 -1.5 .5 +3 cm /F1 12 Tf [(A\\(b\\)) -250 <4142>] TJ % note\nQ");
        assert_eq!(t[0], Tok::Cmd("q".into()));
        assert_eq!(t[4], Tok::Obj(Obj::Num(-1.5)));
        assert_eq!(t[5], Tok::Obj(Obj::Num(0.5)));
        assert_eq!(t[7], Tok::Cmd("cm".into()));
        assert_eq!(t[8], Tok::Obj(Obj::Name("F1".into())));
        assert_eq!(t[11], Tok::Obj(Obj::Arr(vec![Obj::Str(b"A(b)".to_vec()), Obj::Num(-250.0), Obj::Str(b"AB".to_vec())])));
        assert_eq!(t.last(), Some(&Tok::Cmd("Q".into())));
    }

    #[test]
    fn an_inline_image_is_one_object_then_ei() {
        let t = toks(b"BI /W 2 /H 1 /BPC 8 /CS /G ID \x00EI\xff EI Q");
        match &t[0] {
            Tok::Obj(Obj::Image(d, data)) => {
                assert_eq!(d.len(), 4);
                assert_eq!(data, &vec![0u8, b'E', b'I', 0xff]);
            }
            o => panic!("{o:?}"),
        }
        assert_eq!(t[1], Tok::Cmd("EI".into()));
        assert_eq!(t[2], Tok::Cmd("Q".into()));
    }
}
