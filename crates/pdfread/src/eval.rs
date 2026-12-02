//! A page's content streams into pdf.js's operator list (its evaluator, the parts the reading needs): operands
//! counted the way its preprocessor counts them, paths gathered, colours made '#rrggbb', fonts loaded (each once a
//! list, a `dependency` op before its first use), text shown as glyphs, forms walked between begin / end with their
//! own resources, pictures listed, optional content named by its group's reference.

use crate::color::{parse_cs, Cs};
use crate::doc::{num, Pdf};
use crate::fontload::{load_font, LoadedFont};
use crate::lex::{Lexer, Obj, Tok};
use crate::ops::{GsEntry, Op, Paint, PathEl, TextItem};
use crate::raster::{inline_key, inline_name, ImgRef};
use lopdf::{Dictionary, Object, ObjectId};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Fonts loaded for a set (one load per font object, as pdf.js keeps them by reference).
#[derive(Default)]
pub struct FontCache {
    by_ref: HashMap<ObjectId, Arc<LoadedFont>>,
    /// Fonts written into a resources dictionary (no object of their own), by where the dictionary is held.
    by_dict: HashMap<usize, Arc<LoadedFont>>,
    inline: usize,
}

/// The operator list of a page and the fonts it loaded (by loaded name).
pub struct OpList {
    pub ops: Vec<Op>,
    pub fonts: BTreeMap<String, Arc<LoadedFont>>,
}

#[derive(Clone)]
struct EvState {
    font: Option<Arc<LoadedFont>>,
    fill_cs: Cs,
    stroke_cs: Cs,
    pattern_fill: Option<Cs>,
    pattern_stroke: Option<Cs>,
}

/// (pdf.js opMap: argument count, variable)
fn spec(cmd: &str) -> Option<(usize, bool)> {
    Some(match cmd {
        "w" | "J" | "j" | "M" | "ri" | "i" | "gs" => (1, false),
        "d" => (2, false),
        "q" | "Q" | "h" | "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "n" | "W" | "W*" | "BT" | "ET" | "T*" | "EMC" | "BX" | "EX" | "BI" | "ID" => (0, false),
        "cm" | "c" | "Tm" | "d1" => (6, false),
        "m" | "l" | "Td" | "TD" | "Tf" | "d0" => (2, false),
        "v" | "y" | "re" => (4, false),
        "Tc" | "Tw" | "Tz" | "TL" | "Tr" | "Ts" | "Tj" | "TJ" | "'" | "CS" | "cs" | "G" | "g" | "sh" | "Do" | "MP" | "BMC" | "EI" => (1, false),
        "\"" | "RG" | "rg" => (3, false),
        "K" | "k" => (4, false),
        "SC" | "sc" => (4, true),
        "SCN" | "scn" => (33, true),
        "DP" | "BDC" => (2, false),
        _ => return None,
    })
}

fn f32r(v: f64) -> f64 {
    v as f32 as f64
}

/// The evaluator.
pub struct Evaluator<'a> {
    pdf: &'a Pdf,
    cache: &'a mut FontCache,
    page: usize,
    ops: Vec<Op>,
    deps: HashSet<String>,
    fonts: BTreeMap<String, Arc<LoadedFont>>,
    images: HashMap<ObjectId, (String, bool, usize)>,
    next_img: usize,
    forms: Vec<ObjectId>,
}

impl<'a> Evaluator<'a> {
    pub fn new(pdf: &'a Pdf, cache: &'a mut FontCache, page: usize) -> Self {
        Evaluator { pdf, cache, page, ops: vec![], deps: HashSet::new(), fonts: BTreeMap::new(), images: HashMap::new(), next_img: 0, forms: vec![] }
    }

    /// The page's list.
    pub fn page_list(mut self) -> OpList {
        let content = self.pdf.page_content(self.page);
        let res = self.pdf.page_resources(self.page);
        let st = EvState { font: None, fill_cs: Cs::Gray, stroke_cs: Cs::Gray, pattern_fill: None, pattern_stroke: None };
        self.stream(&content, res, st);
        let mut ops = self.ops;
        crate::ops::optimize(&mut ops);
        OpList { ops, fonts: self.fonts }
    }

    fn dep(&mut self, id: &str) {
        if self.deps.insert(id.to_string()) {
            self.ops.push(Op::Dependency(id.to_string()));
        }
    }

    fn font_named(&mut self, res: Option<&Dictionary>, fname: &str) -> Option<Arc<LoadedFont>> {
        let pdf = self.pdf;
        let fonts = res.and_then(|r| pdf.get_dict(r, "Font"));
        let entry = fonts.and_then(|f| f.get(fname.as_bytes()).ok());
        match entry {
            Some(Object::Reference(id)) => {
                if let Some(f) = self.cache.by_ref.get(id) {
                    return Some(f.clone());
                }
                let d = match pdf.doc.get_object(*id).map(|o| pdf.resolve(o)).unwrap_or(&Object::Null) {
                    Object::Dictionary(d) => d,
                    _ => return None,
                };
                let f = Arc::new(load_font(pdf, d, &format!("f{}_{}", id.0, id.1)));
                self.cache.by_ref.insert(*id, f.clone());
                Some(f)
            }
            Some(Object::Dictionary(d)) => {
                // (one load per font, as pdf.js keeps an inline font by its dictionary)
                let at = d as *const Dictionary as usize;
                if let Some(f) = self.cache.by_dict.get(&at) {
                    return Some(f.clone());
                }
                self.cache.inline += 1;
                let f = Arc::new(load_font(pdf, d, &format!("fi{}", self.cache.inline)));
                self.cache.by_dict.insert(at, f.clone());
                Some(f)
            }
            _ => {
                // (pdf.js reads a font that is not there as a standard one)
                let key = (0u32, 0u16);
                if let Some(f) = self.cache.by_ref.get(&key) {
                    return Some(f.clone());
                }
                let mut d = Dictionary::new();
                d.set("Type", Object::Name(b"Font".to_vec()));
                d.set("Subtype", Object::Name(b"Type1".to_vec()));
                d.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
                let f = Arc::new(load_font(pdf, &d, "ffallback"));
                self.cache.by_ref.insert(key, f.clone());
                Some(f)
            }
        }
    }

    fn set_font(&mut self, f: &Arc<LoadedFont>) {
        self.fonts.insert(f.loaded_name.clone(), f.clone());
        let id = f.loaded_name.clone();
        self.dep(&id);
    }

    /// The optional content an /OC entry or a BDC's properties name: Some(id) ('12R'), or None for one with no id.
    fn oc_props(&self, props: &Object, res: Option<&Dictionary>) -> Option<Option<String>> {
        let pdf = self.pdf;
        let (obj_id, d): (Option<ObjectId>, &Dictionary) = match props {
            Object::Name(n) => {
                let p = res.and_then(|r| pdf.get_dict(r, "Properties"))?;
                match p.get(n).ok()? {
                    Object::Reference(id) => match pdf.doc.get_object(*id).map(|o| pdf.resolve(o)).unwrap_or(&Object::Null) {
                        Object::Dictionary(d) => (Some(*id), d),
                        _ => return None,
                    },
                    Object::Dictionary(d) => (None, d),
                    _ => return None,
                }
            }
            Object::Reference(id) => match pdf.resolve(props) {
                Object::Dictionary(d) => (Some(*id), d),
                _ => return None,
            },
            Object::Dictionary(d) => (None, d),
            _ => return None,
        };
        let ref_str = |id: ObjectId| if id.1 == 0 { format!("{}R", id.0) } else { format!("{}R{}", id.0, id.1) };
        match pdf.get_name(d, "Type").as_deref() {
            Some("OCG") => Some(obj_id.map(ref_str)),
            Some("OCMD") => {
                if let Some(Object::Array(_)) = pdf.get(d, "VE") {
                    return Some(None);
                }
                match d.get(b"OCGs").ok() {
                    Some(Object::Array(a)) => Some(Some(a.iter().filter_map(|x| if let Object::Reference(id) = x { Some(ref_str(*id)) } else { None }).collect::<Vec<_>>().join("+"))),
                    Some(Object::Reference(id)) => Some(Some(ref_str(*id))),
                    Some(Object::Dictionary(_)) => Some(None),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn lex_to_lopdf(o: &Obj) -> Object {
        match o {
            Obj::Num(v) => Object::Real(*v as _),
            Obj::Bool(b) => Object::Boolean(*b),
            Obj::Null => Object::Null,
            Obj::Name(n) => Object::Name(n.as_bytes().to_vec()),
            Obj::Str(s) => Object::String(s.clone(), lopdf::StringFormat::Literal),
            Obj::Arr(a) => Object::Array(a.iter().map(Self::lex_to_lopdf).collect()),
            Obj::Dict(d) | Obj::Image(d, _) => {
                let mut x = Dictionary::new();
                for (k, v) in d {
                    x.set(k.as_bytes().to_vec(), Self::lex_to_lopdf(v));
                }
                Object::Dictionary(x)
            }
        }
    }

    /// An inline picture as a stream (its abbreviated keys and names written out) with its colour space.
    fn inline_image(pdf: &Pdf, d: &[(String, Obj)], data: &[u8], res: Option<&Dictionary>) -> ImgRef {
        fn expand(o: &Obj) -> Obj {
            match o {
                Obj::Name(n) => Obj::Name(inline_name(n).to_string()),
                Obj::Arr(a) => Obj::Arr(a.iter().map(expand).collect()),
                other => other.clone(),
            }
        }
        let mut dict = Dictionary::new();
        let mut cs_obj = None;
        for (k, v) in d {
            let key = inline_key(k);
            let val = Self::lex_to_lopdf(&expand(v));
            if key == "ColorSpace" {
                cs_obj = Some(val.clone());
            }
            dict.set(key.as_bytes().to_vec(), val);
        }
        let cs = cs_obj.and_then(|o| parse_cs(pdf, &o, res, 0));
        ImgRef::Inline(Box::new(lopdf::Stream::new(dict, data.to_vec())), cs)
    }

    fn text(&self, st: &EvState, s: &[u8]) -> Vec<TextItem> {
        let Some(f) = &st.font else { return vec![] };
        f.glyphs(s).into_iter().map(|g| TextItem::Glyph { code: g.code, unicode: g.unicode, width: g.width, is_space: g.is_space }).collect()
    }

    fn stream(&mut self, content: &[u8], res: Option<&Dictionary>, init: EvState) {
        let pdf = self.pdf;
        let mut lx = Lexer::new(content);
        let mut args: Vec<Obj> = vec![];
        let mut non_processed: Vec<Obj> = vec![];
        let mut st = init;
        let mut stack: Vec<EvState> = vec![];
        let mut marked = 0usize;
        let mut path: Vec<PathEl> = vec![];
        let (mut cx, mut cy) = (0.0f64, 0.0f64);
        while let Some(tok) = lx.next_tok() {
            let cmd = match tok {
                Tok::Obj(Obj::Null) => continue,
                Tok::Obj(o) => {
                    args.push(o);
                    if args.len() > 33 {
                        // (pdf.js gives the rest of the stream up)
                        break;
                    }
                    continue;
                }
                Tok::Cmd(c) => c,
            };
            let Some((n_args, variable)) = spec(&cmd) else { continue };
            if !variable {
                if args.len() != n_args {
                    while args.len() > n_args {
                        non_processed.push(args.remove(0));
                    }
                    while args.len() < n_args && !non_processed.is_empty() {
                        args.insert(0, non_processed.pop().unwrap());
                    }
                }
                if args.len() < n_args {
                    args.clear();
                    continue;
                }
            }
            let a = std::mem::take(&mut args);
            let n = |i: usize| a.get(i).and_then(Obj::num);
            let all_nums = || !a.is_empty() && a.iter().all(|x| x.num().is_some());
            let nums = || a.iter().filter_map(Obj::num).collect::<Vec<f64>>();
            match cmd.as_str() {
                "q" => {
                    stack.push(st.clone());
                    self.ops.push(Op::Save);
                }
                "Q" => {
                    if let Some(s) = stack.pop() {
                        st = s;
                    }
                    self.ops.push(Op::Restore);
                }
                "cm" => {
                    let v = nums();
                    if v.len() == 6 {
                        self.ops.push(Op::Transform([v[0], v[1], v[2], v[3], v[4], v[5]]));
                    }
                }
                "w" => {
                    if let Some(v) = n(0) {
                        self.ops.push(Op::SetLineWidth(v.abs()));
                    }
                }
                "d" => match (a.first(), a.get(1).and_then(Obj::num)) {
                    (Some(Obj::Arr(arr)), Some(_)) => self.ops.push(Op::SetDash(arr.iter().filter_map(|x| x.num()).collect())),
                    _ => {}
                },
                "J" | "j" | "M" | "ri" | "i" | "W" | "W*" | "d0" | "d1" => self.ops.push(Op::Other("state")),
                "gs" => {
                    let Some(nm) = a.first().and_then(Obj::name) else { continue };
                    let Some(gs) = res.and_then(|r| pdf.get_dict(r, "ExtGState")).and_then(|e| pdf.get_dict(e, nm)) else { continue };
                    let mut list = vec![];
                    for (k, v) in gs.iter() {
                        let v = pdf.resolve(v);
                        match k.as_slice() {
                            b"LW" => list.push(GsEntry::LineWidth(num(v).unwrap_or(1.0))),
                            b"D" => {
                                let pattern = match v {
                                    Object::Array(x) => match x.first().map(|y| pdf.resolve(y)) {
                                        Some(Object::Array(arr)) => arr.iter().filter_map(|y| num(pdf.resolve(y))).collect(),
                                        _ => vec![],
                                    },
                                    _ => vec![],
                                };
                                list.push(GsEntry::Dash(pattern));
                            }
                            b"Font" => {
                                if let Object::Array(x) = v {
                                    let size = x.get(1).map(|y| pdf.resolve(y)).and_then(num).unwrap_or(0.0);
                                    if let Some(Object::Reference(id)) = x.first() {
                                        let f = match self.cache.by_ref.get(id) {
                                            Some(f) => f.clone(),
                                            None => match pdf.doc.get_object(*id).map(|o| pdf.resolve(o)).unwrap_or(&Object::Null) {
                                                Object::Dictionary(d) => {
                                                    let f = Arc::new(load_font(pdf, d, &format!("f{}_{}", id.0, id.1)));
                                                    self.cache.by_ref.insert(*id, f.clone());
                                                    f
                                                }
                                                _ => continue,
                                            },
                                        };
                                        self.set_font(&f);
                                        st.font = Some(f.clone());
                                        list.push(GsEntry::Font(f.loaded_name.clone(), size));
                                    }
                                }
                            }
                            b"LC" | b"LJ" | b"ML" | b"RI" | b"FL" | b"CA" | b"ca" | b"BM" | b"SMask" | b"TR" => list.push(GsEntry::Other),
                            _ => {}
                        }
                    }
                    if !list.is_empty() {
                        self.ops.push(Op::SetGState(list));
                    }
                }
                // ── paths ──
                "m" => {
                    if let (Some(x), Some(y)) = (n(0), n(1)) {
                        path.push(PathEl::MoveTo(x as f32, y as f32));
                        (cx, cy) = (x, y);
                    }
                }
                "l" => {
                    if let (Some(x), Some(y)) = (n(0), n(1)) {
                        path.push(PathEl::LineTo(x as f32, y as f32));
                        (cx, cy) = (x, y);
                    }
                }
                "c" => {
                    let v = nums();
                    if v.len() == 6 {
                        path.push(PathEl::CurveTo(v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32, v[4] as f32, v[5] as f32));
                        (cx, cy) = (v[4], v[5]);
                    }
                }
                "v" => {
                    let v = nums();
                    if v.len() == 4 {
                        path.push(PathEl::CurveTo(cx as f32, cy as f32, v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32));
                        (cx, cy) = (v[2], v[3]);
                    }
                }
                "y" => {
                    let v = nums();
                    if v.len() == 4 {
                        path.push(PathEl::CurveTo(v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32, v[2] as f32, v[3] as f32));
                        (cx, cy) = (v[2], v[3]);
                    }
                }
                "h" => path.push(PathEl::Close),
                "re" => {
                    let v = nums();
                    if v.len() == 4 {
                        let (x, y, w, h) = (v[0], v[1], v[2], v[3]);
                        let (xw, yh) = (x + w, y + h);
                        (cx, cy) = (x, y);
                        if w == 0.0 || h == 0.0 {
                            path.extend([PathEl::MoveTo(x as f32, y as f32), PathEl::LineTo(xw as f32, yh as f32), PathEl::Close]);
                        } else {
                            path.extend([PathEl::MoveTo(x as f32, y as f32), PathEl::LineTo(xw as f32, y as f32), PathEl::LineTo(xw as f32, yh as f32), PathEl::LineTo(x as f32, yh as f32), PathEl::Close]);
                        }
                    }
                }
                "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "n" => {
                    let paint = match cmd.as_str() {
                        "S" => Paint::Stroke,
                        "s" => Paint::CloseStroke,
                        "f" | "F" => Paint::Fill,
                        "f*" => Paint::EoFill,
                        "B" => Paint::FillStroke,
                        "B*" => Paint::EoFillStroke,
                        "b" => Paint::CloseFillStroke,
                        "b*" => Paint::CloseEoFillStroke,
                        _ => Paint::EndPath,
                    };
                    if matches!(paint, Paint::CloseStroke | Paint::CloseFillStroke | Paint::CloseEoFillStroke) {
                        path.push(PathEl::Close);
                    }
                    let data = if path.is_empty() { None } else { Some(std::mem::take(&mut path)) };
                    self.ops.push(Op::ConstructPath { paint, data });
                }
                // ── colour ──
                "CS" | "cs" => {
                    if let Some(o) = a.first() {
                        let cs = parse_cs(pdf, &Self::lex_to_lopdf(o), res, 0).unwrap_or(Cs::Gray);
                        if cmd == "cs" {
                            st.fill_cs = cs.clone();
                            st.pattern_fill = Some(cs);
                        } else {
                            st.stroke_cs = cs.clone();
                            st.pattern_stroke = Some(cs);
                        }
                    }
                }
                "G" | "g" | "RG" | "rg" | "K" | "k" => {
                    if !all_nums() {
                        continue;
                    }
                    let cs = match cmd.as_str() {
                        "G" | "g" => Cs::Gray,
                        "RG" | "rg" => Cs::Rgb,
                        _ => Cs::Cmyk,
                    };
                    let hex = cs.hex(&nums());
                    if cmd.chars().next().unwrap().is_ascii_uppercase() {
                        st.stroke_cs = cs.clone();
                        st.pattern_stroke = Some(cs);
                        self.ops.push(Op::StrokeRgb(hex));
                    } else {
                        st.fill_cs = cs.clone();
                        st.pattern_fill = Some(cs);
                        self.ops.push(Op::FillRgb(hex));
                    }
                }
                "SC" | "sc" => {
                    if !all_nums() {
                        continue;
                    }
                    if cmd == "SC" {
                        let hex = st.stroke_cs.hex(&nums());
                        self.ops.push(Op::StrokeRgb(hex));
                    } else {
                        let hex = st.fill_cs.hex(&nums());
                        self.ops.push(Op::FillRgb(hex));
                    }
                }
                "SCN" | "scn" => {
                    let cs = if cmd == "SCN" { st.pattern_stroke.clone() } else { st.pattern_fill.clone() };
                    let hex = match cs {
                        None => {
                            if all_nums() { Some(Cs::Gray.hex(&nums())) } else { None }
                        }
                        Some(Cs::Pattern) => None,
                        Some(cs) => {
                            if all_nums() {
                                Some(cs.hex(&nums()))
                            } else {
                                continue;
                            }
                        }
                    };
                    match (hex, cmd.as_str()) {
                        (Some(h), "SCN") => self.ops.push(Op::StrokeRgb(h)),
                        (Some(h), _) => self.ops.push(Op::FillRgb(h)),
                        (None, _) => self.ops.push(Op::Other("pattern")),
                    }
                }
                "sh" => self.ops.push(Op::Other("sh")),
                // ── text ──
                "BT" => self.ops.push(Op::BeginText),
                "ET" => self.ops.push(Op::EndText),
                "Tc" => self.ops.push(Op::SetCharSpacing(n(0).unwrap_or(0.0))),
                "Tw" => self.ops.push(Op::SetWordSpacing(n(0).unwrap_or(0.0))),
                "Tz" => self.ops.push(Op::SetHScale(n(0).unwrap_or(100.0))),
                "TL" => self.ops.push(Op::SetLeading(n(0).unwrap_or(0.0))),
                "Ts" => self.ops.push(Op::SetTextRise(n(0).unwrap_or(0.0))),
                "Tr" => self.ops.push(Op::SetTextRenderingMode(n(0).unwrap_or(0.0))),
                "Td" => self.ops.push(Op::MoveText(n(0).unwrap_or(0.0), n(1).unwrap_or(0.0))),
                "TD" => self.ops.push(Op::SetLeadingMoveText(n(0).unwrap_or(0.0), n(1).unwrap_or(0.0))),
                "T*" => self.ops.push(Op::NextLine),
                "Tm" => {
                    let v = nums();
                    if v.len() == 6 {
                        self.ops.push(Op::SetTextMatrix([f32r(v[0]), f32r(v[1]), f32r(v[2]), f32r(v[3]), f32r(v[4]), f32r(v[5])]));
                    }
                }
                "Tf" => {
                    let fname = a.first().and_then(Obj::name).unwrap_or("").to_string();
                    let size = n(1).unwrap_or(0.0);
                    if let Some(f) = self.font_named(res, &fname) {
                        self.set_font(&f);
                        let ln = f.loaded_name.clone();
                        st.font = Some(f);
                        self.ops.push(Op::SetFont(ln, size));
                    }
                }
                "Tj" | "'" | "\"" | "TJ" => {
                    if st.font.is_none() {
                        continue;
                    }
                    match cmd.as_str() {
                        "Tj" => {
                            let s = match a.first() {
                                Some(Obj::Str(s)) => s.clone(),
                                _ => vec![],
                            };
                            let t = self.text(&st, &s);
                            self.ops.push(Op::ShowText(t));
                        }
                        "'" => {
                            self.ops.push(Op::NextLine);
                            let s = match a.first() {
                                Some(Obj::Str(s)) => s.clone(),
                                _ => vec![],
                            };
                            let t = self.text(&st, &s);
                            self.ops.push(Op::ShowText(t));
                        }
                        "\"" => {
                            self.ops.push(Op::NextLine);
                            self.ops.push(Op::SetWordSpacing(n(0).unwrap_or(0.0)));
                            self.ops.push(Op::SetCharSpacing(n(1).unwrap_or(0.0)));
                            let s = match a.get(2) {
                                Some(Obj::Str(s)) => s.clone(),
                                _ => vec![],
                            };
                            let t = self.text(&st, &s);
                            self.ops.push(Op::ShowText(t));
                        }
                        _ => {
                            let mut items = vec![];
                            if let Some(Obj::Arr(arr)) = a.first() {
                                for x in arr {
                                    match x {
                                        Obj::Str(s) => items.extend(self.text(&st, s)),
                                        Obj::Num(v) => items.push(TextItem::Adjust(*v)),
                                        _ => {}
                                    }
                                }
                            }
                            self.ops.push(Op::ShowText(items));
                        }
                    }
                }
                // ── marked content ──
                "BMC" => {
                    marked += 1;
                    self.ops.push(Op::BeginMarkedContent);
                }
                "BDC" => {
                    marked += 1;
                    match a.first() {
                        Some(Obj::Name(tag)) if tag == "OC" => {
                            let props = a.get(1).map(Self::lex_to_lopdf).unwrap_or(Object::Null);
                            let oc = self.oc_props(&props, res).unwrap_or(None);
                            self.ops.push(Op::BeginMarkedContentProps(Some(oc)));
                        }
                        Some(Obj::Name(_)) => self.ops.push(Op::BeginMarkedContentProps(None)),
                        _ => self.ops.push(Op::BeginMarkedContentProps(Some(None))),
                    }
                }
                "EMC" => {
                    if marked == 0 {
                        continue;
                    }
                    marked -= 1;
                    self.ops.push(Op::EndMarkedContent);
                }
                "MP" | "DP" | "BX" | "EX" | "BI" | "ID" => {}
                // ── pictures and forms ──
                "EI" => {
                    if let Some(Obj::Image(d, data)) = a.first() {
                        let get = |k1: &str, k2: &str| d.iter().find(|(k, _)| k == k1 || k == k2).map(|(_, v)| v);
                        let w = get("W", "Width").and_then(Obj::num).unwrap_or(0.0);
                        let h = get("H", "Height").and_then(Obj::num).unwrap_or(0.0);
                        let mask = matches!(get("IM", "ImageMask"), Some(Obj::Bool(true)));
                        let smask = get("SMask", "SMask").is_some() || get("Mask", "Mask").is_some();
                        let src = Arc::new(Self::inline_image(pdf, d, data, res));
                        if mask {
                            self.next_img += 1;
                            self.ops.push(Op::PaintImageMask { ident: self.next_img, src });
                        } else if w + h < 200.0 && !smask {
                            self.ops.push(Op::PaintInlineImage { src });
                        } else {
                            self.next_img += 1;
                            let id = format!("img_p{}_{}", self.page, self.next_img);
                            self.dep(&id);
                            self.ops.push(Op::PaintImage { id, w, h, src });
                        }
                    }
                }
                "Do" => {
                    let Some(xname) = a.first().and_then(Obj::name) else { continue };
                    let Some(xobjs) = res.and_then(|r| pdf.get_dict(r, "XObject")) else { continue };
                    let Ok(raw) = xobjs.get(xname.as_bytes()) else { continue };
                    let id = match raw {
                        Object::Reference(id) => Some(*id),
                        _ => None,
                    };
                    let Object::Stream(xs) = pdf.resolve(raw) else { continue };
                    let sub = pdf.get_name(&xs.dict, "Subtype").unwrap_or_default();
                    if sub == "Form" {
                        if let Some(id) = id {
                            if self.forms.contains(&id) || self.forms.len() > 24 {
                                continue;
                            }
                            self.forms.push(id);
                        }
                        let oc = xs.dict.get(b"OC").ok().map(|o| self.oc_props(o, res).unwrap_or(None));
                        if let Some(oc) = &oc {
                            self.ops.push(Op::BeginMarkedContentProps(Some(oc.clone())));
                        }
                        let group = xs.dict.get(b"Group").is_ok();
                        if group {
                            self.ops.push(Op::BeginGroup);
                        }
                        let m = pdf.get_nums(&xs.dict, "Matrix").filter(|v| v.len() == 6).map(|v| [v[0], v[1], v[2], v[3], v[4], v[5]]);
                        self.ops.push(Op::FormBegin(m));
                        let content = pdf.stream_bytes(raw).unwrap_or_default();
                        let form_res = pdf.get_dict(&xs.dict, "Resources").or(res);
                        self.stream(&content, form_res, st.clone());
                        self.ops.push(Op::FormEnd);
                        if group {
                            self.ops.push(Op::EndGroup);
                        }
                        if oc.is_some() {
                            self.ops.push(Op::EndMarkedContent);
                        }
                        if id.is_some() {
                            self.forms.pop();
                        }
                    } else if sub == "Image" {
                        let mask = matches!(pdf.get(&xs.dict, "ImageMask"), Some(Object::Boolean(true)));
                        let oc = xs.dict.get(b"OC").ok().map(|o| self.oc_props(o, res).unwrap_or(None));
                        let key = id.unwrap_or((u32::MAX, 0));
                        let known = self.images.get(&key).cloned();
                        let (img_id, is_mask, ident) = match known {
                            Some(k) => k,
                            None => {
                                self.next_img += 1;
                                let k = (format!("img_p{}_{}", self.page, self.next_img), mask, self.next_img);
                                if id.is_some() {
                                    self.images.insert(key, k.clone());
                                }
                                k
                            }
                        };
                        if let Some(oc) = &oc {
                            self.ops.push(Op::BeginMarkedContentProps(Some(oc.clone())));
                        }
                        let src = Arc::new(match id {
                            Some(id) => ImgRef::XObject(id),
                            None => ImgRef::Direct(Box::new(xs.clone())),
                        });
                        if is_mask {
                            self.ops.push(Op::PaintImageMask { ident, src });
                        } else {
                            let w = pdf.get_num(&xs.dict, "Width").unwrap_or(0.0);
                            let h = pdf.get_num(&xs.dict, "Height").unwrap_or(0.0);
                            self.dep(&img_id);
                            self.ops.push(Op::PaintImage { id: img_id, w, h, src });
                        }
                        if oc.is_some() {
                            self.ops.push(Op::EndMarkedContent);
                        }
                    }
                }
                _ => {}
            }
        }
        // pdf.js closes what the stream left open: marked content, then saved states
        for _ in 0..marked {
            self.ops.push(Op::EndMarkedContent);
        }
        for _ in 0..stack.len() {
            self.ops.push(Op::Restore);
        }
    }
}
