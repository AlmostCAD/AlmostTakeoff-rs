//! STEP (ISO 10303-21) text: the DATA section's entities with their arguments (ifc.js parseStep, parseArgs).

use std::collections::HashMap;

/// One argument of an entity, as ifc.js reads it.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Num(f64),
    Str(String),
    Ref(u32),
    Enum(String),
    /// `$`
    Null,
    /// `*`
    Star,
    List(Vec<Arg>),
    /// `IFCLABEL('x')`: its type and its value (a one-item list is its item).
    Typed(String, Box<Arg>),
    Binary(String),
}

impl Arg {
    pub fn as_ref(&self) -> Option<u32> {
        match self {
            Arg::Ref(r) => Some(*r),
            _ => None,
        }
    }
    pub fn as_enum(&self) -> Option<&str> {
        match self {
            Arg::Enum(e) => Some(e),
            _ => None,
        }
    }
    pub fn as_list(&self) -> &[Arg] {
        match self {
            Arg::List(l) => l,
            _ => &[],
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Arg::Str(s) => Some(s),
            _ => None,
        }
    }
    /// JS truthiness of the value ifc.js holds.
    pub fn truthy(&self) -> bool {
        match self {
            Arg::Num(n) => *n != 0.0 && !n.is_nan(),
            Arg::Str(s) => !s.is_empty(),
            Arg::Null => false,
            _ => true,
        }
    }
    /// JS Number(v).
    pub fn number(&self) -> f64 {
        match self {
            Arg::Num(n) => *n,
            Arg::Null => 0.0,
            Arg::Str(s) => crate::js::number_of_str(s),
            Arg::List(l) if l.is_empty() => 0.0,
            Arg::List(l) if l.len() == 1 => crate::js::number_of_str(&l[0].js_string()),
            _ => f64::NAN,
        }
    }
    /// JS String(v).
    pub fn js_string(&self) -> String {
        match self {
            Arg::Num(n) => crate::js::num_str(*n),
            Arg::Str(s) => s.clone(),
            Arg::Null => "null".into(),
            Arg::Star => "*".into(),
            Arg::List(l) => l
                .iter()
                .map(|x| match x {
                    Arg::Null => String::new(),
                    x => x.js_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
            _ => "[object Object]".into(),
        }
    }
    /// As JSON, the way ifc.js's value would be written by JSON.stringify.
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::{Value, json};
        match self {
            Arg::Num(n) => crate::js::jnum(*n),
            Arg::Str(s) => Value::String(s.clone()),
            Arg::Ref(r) => json!({ "ref": r }),
            Arg::Enum(e) => json!({ "enum": e }),
            Arg::Null => Value::Null,
            Arg::Star => Value::String("*".into()),
            Arg::List(l) => Value::Array(l.iter().map(Arg::to_json).collect()),
            Arg::Typed(t, v) => json!({ "type": t, "value": v.to_json() }),
            Arg::Binary(b) => json!({ "binary": b }),
        }
    }
}

/// One entity of the DATA section.
#[derive(Clone, Debug)]
pub struct Entity {
    pub id: u32,
    pub ty: String,
    pub args: Vec<Arg>,
}

impl Entity {
    /// Its argument `i` ($ when it has fewer).
    pub fn arg(&self, i: usize) -> &Arg {
        self.args.get(i).unwrap_or(&Arg::Null)
    }
}

/// The entities in the order the file writes them (a second record of one id takes the first one's place).
#[derive(Default, Debug)]
pub struct Step {
    pub list: Vec<Entity>,
    at: HashMap<u32, usize>,
}

impl Step {
    pub fn get(&self, id: u32) -> Option<&Entity> {
        self.at.get(&id).map(|&i| &self.list[i])
    }
    /// The entity an argument refers to.
    pub fn deref(&self, a: &Arg) -> Option<&Entity> {
        a.as_ref().and_then(|r| self.get(r))
    }
    pub fn of_type<'a>(&'a self, ty: &'a str) -> impl Iterator<Item = &'a Entity> + 'a {
        self.list.iter().filter(move |e| e.ty == ty)
    }
    fn set(&mut self, e: Entity) {
        match self.at.get(&e.id) {
            Some(&i) => self.list[i] = e,
            None => {
                self.at.insert(e.id, self.list.len());
                self.list.push(e);
            }
        }
    }
}

/// Decode STEP string escapes: '' quotes, \X2\hhhh\X0\ (UTF-16), \X\hh (latin-1), \S\c and \\ a backslash.
fn unescape(s: &str) -> String {
    let t = s.replace("''", "'");
    let c: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let hex = |ch: char| ch.is_ascii_hexdigit();
    while i < c.len() {
        if c[i] != '\\' {
            out.push(c[i]);
            i += 1;
            continue;
        }
        let rest = &c[i..];
        if rest.len() >= 2 && rest[1] == '\\' {
            out.push('\\');
            i += 2;
            continue;
        }
        // \X2\hhhh...\X0\
        if rest.len() >= 4 && rest[1].eq_ignore_ascii_case(&'X') && rest[2] == '2' && rest[3] == '\\' {
            let mut j = 4;
            while j < rest.len() && hex(rest[j]) {
                j += 1;
            }
            if j > 4
                && j + 3 < rest.len()
                && rest[j] == '\\'
                && rest[j + 1].eq_ignore_ascii_case(&'X')
                && rest[j + 2] == '0'
                && rest[j + 3] == '\\'
            {
                let h: String = rest[4..j].iter().collect();
                let units: Vec<u16> = h
                    .as_bytes()
                    .chunks(4)
                    .filter(|ch| ch.len() == 4)
                    .filter_map(|ch| u16::from_str_radix(std::str::from_utf8(ch).ok()?, 16).ok())
                    .collect();
                out.push_str(&String::from_utf16_lossy(&units));
                i += j + 4;
                continue;
            }
        }
        // \X\hh
        if rest.len() >= 5 && rest[1].eq_ignore_ascii_case(&'X') && rest[2] == '\\' && hex(rest[3]) && hex(rest[4]) {
            let h: String = rest[3..5].iter().collect();
            if let Some(ch) = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32) {
                out.push(ch);
            }
            i += 5;
            continue;
        }
        // \S\c
        if rest.len() >= 4 && rest[1] == 'S' && rest[2] == '\\' {
            if let Some(ch) = char::from_u32(rest[3] as u32 + 128) {
                out.push(ch);
            }
            i += 4;
            continue;
        }
        out.push('\\');
        i += 1;
    }
    out
}

struct Args<'a> {
    s: &'a [u8],
    src: &'a str,
    i: usize,
}

impl Args<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && (self.s[self.i] as char).is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn find(&self, b: u8, from: usize) -> Option<usize> {
        self.s.get(from..)?.iter().position(|&c| c == b).map(|k| k + from)
    }
    fn value(&mut self) -> Result<Arg, String> {
        self.ws();
        let Some(&c) = self.s.get(self.i) else { return Err("STEP: the end".into()) };
        match c {
            b'(' => {
                self.i += 1;
                let mut out = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b')') {
                    self.i += 1;
                    return Ok(Arg::List(out));
                }
                loop {
                    out.push(self.value()?);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b')') => {
                            self.i += 1;
                            break;
                        }
                        _ => return Err(format!("STEP: bad list at {}", self.i)),
                    }
                }
                Ok(Arg::List(out))
            }
            b'\'' => {
                let mut j = self.i + 1;
                let mut s = String::new();
                loop {
                    let Some(k) = self.find(b'\'', j) else { return Err("STEP: an open string".into()) };
                    if self.s.get(k + 1) == Some(&b'\'') {
                        s.push_str(&self.src[j..k + 2]);
                        j = k + 2;
                        continue;
                    }
                    s.push_str(&self.src[j..k]);
                    self.i = k + 1;
                    break;
                }
                Ok(Arg::Str(unescape(&s)))
            }
            b'#' => {
                let mut j = self.i + 1;
                while j < self.s.len() && self.s[j].is_ascii_digit() {
                    j += 1;
                }
                let n = self.src[self.i + 1..j].parse::<u32>().map_err(|_| "STEP: a bad reference".to_string())?;
                self.i = j;
                Ok(Arg::Ref(n))
            }
            b'$' => {
                self.i += 1;
                Ok(Arg::Null)
            }
            b'*' => {
                self.i += 1;
                Ok(Arg::Star)
            }
            b'.' => {
                let k = self.find(b'.', self.i + 1).ok_or("STEP: an open enum")?;
                let e = self.src[self.i + 1..k].to_string();
                self.i = k + 1;
                Ok(Arg::Enum(e))
            }
            b'"' => {
                let k = self.find(b'"', self.i + 1).ok_or("STEP: an open binary")?;
                let v = self.src[self.i + 1..k].to_string();
                self.i = k + 1;
                Ok(Arg::Binary(v))
            }
            _ => {
                if let Some(n) = num_at(&self.s[self.i..]) {
                    let t = &self.src[self.i..self.i + n];
                    self.i += n;
                    return Ok(Arg::Num(crate::js::number_of_str(t)));
                }
                // a typed value: NAME(...)
                let st = self.i;
                if self.s[st].is_ascii_alphabetic() {
                    let mut j = st + 1;
                    while j < self.s.len() && (self.s[j].is_ascii_alphanumeric() || self.s[j] == b'_') {
                        j += 1;
                    }
                    let mut k = j;
                    while k < self.s.len() && (self.s[k] as char).is_ascii_whitespace() {
                        k += 1;
                    }
                    if self.s.get(k) == Some(&b'(') {
                        let ty = self.src[st..j].to_ascii_uppercase();
                        self.i = j;
                        self.ws();
                        let inner = self.value()?;
                        let v = match inner {
                            Arg::List(mut l) if l.len() == 1 => l.pop().unwrap(),
                            other => other,
                        };
                        return Ok(Arg::Typed(ty, Box::new(v)));
                    }
                }
                let end = (self.i + 20).min(self.src.len());
                Err(format!("STEP: cannot read \"{}\"", self.src.get(self.i..end).unwrap_or("")))
            }
        }
    }
}

/// `[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?` at the start: its length.
fn num_at(s: &[u8]) -> Option<usize> {
    let mut i = 0;
    if matches!(s.first(), Some(b'-' | b'+')) {
        i += 1;
    }
    let d0 = i;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    if i > d0 {
        if s.get(i) == Some(&b'.') {
            i += 1;
            while i < s.len() && s[i].is_ascii_digit() {
                i += 1;
            }
        }
    } else if s.get(i) == Some(&b'.') && s.get(i + 1).is_some_and(|c| c.is_ascii_digit()) {
        i += 1;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
        }
    } else {
        return None;
    }
    if matches!(s.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(s.get(j), Some(b'-' | b'+')) {
            j += 1;
        }
        let e0 = j;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        if j > e0 {
            i = j;
        }
    }
    Some(i)
}

/// One entity's argument list.
pub fn parse_args(src: &str) -> Result<Arg, String> {
    let mut a = Args { s: src.as_bytes(), src, i: 0 };
    a.value()
}

/// The DATA section's entities. Comments are skipped; a record may span lines; a record that cannot be read is left out.
pub fn parse_step(text: &str) -> Result<Step, String> {
    let at = find_data(text).ok_or("Not an IFC file: no DATA section")?;
    let body = strip_comments(&text[at..]);
    let b = body.as_bytes();
    let mut out = Step::default();
    let Some(first) = body.find(';') else { return Ok(out) };
    let mut i = first + 1;
    let mut start = i;
    let mut in_str = false;
    while i < b.len() {
        let c = b[i];
        if c == b'\'' {
            if in_str && b.get(i + 1) == Some(&b'\'') {
                i += 2;
                continue;
            }
            in_str = !in_str;
            i += 1;
            continue;
        }
        if in_str || c != b';' {
            i += 1;
            continue;
        }
        let rec = body[start..i].trim();
        start = i + 1;
        i += 1;
        match record(rec) {
            Some((id, ty, args)) => {
                if let Ok(Arg::List(args)) = parse_args(args) {
                    out.set(Entity { id, ty, args });
                } else if let Ok(other) = parse_args(args) {
                    // (a record whose arguments are not a list: ifc.js keeps the value itself)
                    out.set(Entity { id, ty, args: vec![other] });
                }
            }
            None => {
                if rec.len() >= 6 && rec[..6].eq_ignore_ascii_case("ENDSEC") {
                    break;
                }
            }
        }
    }
    Ok(out)
}

/// `\bDATA\s*;`
fn find_data(text: &str) -> Option<usize> {
    let b = text.as_bytes();
    let mut from = 0;
    while let Some(k) = text[from..].find("DATA").map(|k| k + from) {
        let word_before = k > 0 && (b[k - 1].is_ascii_alphanumeric() || b[k - 1] == b'_');
        let mut j = k + 4;
        while j < b.len() && (b[j] as char).is_whitespace() {
            j += 1;
        }
        if !word_before && b.get(j) == Some(&b';') {
            return Some(k);
        }
        from = k + 4;
    }
    None
}

fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(k) = rest.find("/*") {
        out.push_str(&rest[..k]);
        match rest[k + 2..].find("*/") {
            Some(e) => rest = &rest[k + 2 + e + 2..],
            None => {
                rest = &rest[k..];
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `^#(\d+)\s*=\s*([A-Z][A-Z0-9_]*)\s*(\(.*\))$`
fn record(rec: &str) -> Option<(u32, String, &str)> {
    let b = rec.as_bytes();
    if b.first() != Some(&b'#') {
        return None;
    }
    let mut i = 1;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let id: u32 = rec[1..i].parse().ok()?;
    while i < b.len() && (b[i] as char).is_whitespace() {
        i += 1;
    }
    if b.get(i) != Some(&b'=') {
        return None;
    }
    i += 1;
    while i < b.len() && (b[i] as char).is_whitespace() {
        i += 1;
    }
    let t0 = i;
    if !b.get(i)?.is_ascii_alphabetic() {
        return None;
    }
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
        i += 1;
    }
    let ty = rec[t0..i].to_ascii_uppercase();
    while i < b.len() && (b[i] as char).is_whitespace() {
        i += 1;
    }
    if b.get(i) != Some(&b'(') || b.last() != Some(&b')') {
        return None;
    }
    Some((id, ty, &rec[i..]))
}
