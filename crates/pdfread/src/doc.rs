//! The PDF file (lopdf, MIT): its pages, their inherited boxes, rotation and resources, and objects followed through
//! their references. Everything the reader asks of the file goes through here.

use lopdf::{Dictionary, Document, Object, ObjectId};

/// An opened PDF.
pub struct Pdf {
    pub doc: Document,
    pages: Vec<ObjectId>,
}

/// Why a file did not open.
#[derive(Debug)]
pub struct OpenError(pub String);
impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the PDF did not open: {}", self.0)
    }
}
impl std::error::Error for OpenError {}

/// A number object as a double.
pub fn num(o: &Object) -> Option<f64> {
    match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r as f64),
        _ => None,
    }
}

/// A name object as text.
pub fn name(o: &Object) -> Option<String> {
    match o {
        Object::Name(n) => Some(String::from_utf8_lossy(n).into_owned()),
        _ => None,
    }
}

/// The text of a string object (as bytes).
pub fn bytes(o: &Object) -> Option<&[u8]> {
    match o {
        Object::String(s, _) => Some(s),
        _ => None,
    }
}

impl Pdf {
    pub fn open(data: &[u8]) -> Result<Pdf, OpenError> {
        let doc = Document::load_mem(data).map_err(|e| OpenError(e.to_string()))?;
        let pages = doc.get_pages().into_values().collect();
        Ok(Pdf { doc, pages })
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// A page's object id (n from 1).
    pub fn page_id(&self, n: usize) -> Option<ObjectId> {
        self.pages.get(n.wrapping_sub(1)).copied()
    }

    /// An object followed through its references (a few deep).
    pub fn resolve<'a>(&'a self, mut o: &'a Object) -> &'a Object {
        for _ in 0..16 {
            match o {
                Object::Reference(id) => match self.doc.get_object(*id) {
                    Ok(x) => o = x,
                    Err(_) => return &Object::Null,
                },
                _ => return o,
            }
        }
        o
    }

    /// A dictionary's entry, followed through its references.
    pub fn get<'a>(&'a self, d: &'a Dictionary, k: &str) -> Option<&'a Object> {
        let o = d.get(k.as_bytes()).ok()?;
        match self.resolve(o) {
            Object::Null => None,
            x => Some(x),
        }
    }

    /// A dictionary's entry as a dictionary (a stream's own dictionary too).
    pub fn get_dict<'a>(&'a self, d: &'a Dictionary, k: &str) -> Option<&'a Dictionary> {
        match self.get(d, k)? {
            Object::Dictionary(x) => Some(x),
            Object::Stream(s) => Some(&s.dict),
            _ => None,
        }
    }

    /// A dictionary's entry as a number.
    pub fn get_num(&self, d: &Dictionary, k: &str) -> Option<f64> {
        self.get(d, k).and_then(num)
    }

    /// A dictionary's entry as a name.
    pub fn get_name(&self, d: &Dictionary, k: &str) -> Option<String> {
        self.get(d, k).and_then(name)
    }

    /// A dictionary's entry as an array of numbers.
    pub fn get_nums(&self, d: &Dictionary, k: &str) -> Option<Vec<f64>> {
        match self.get(d, k)? {
            Object::Array(a) => Some(a.iter().map(|x| num(self.resolve(x)).unwrap_or(0.0)).collect()),
            _ => None,
        }
    }

    /// The object an entry refers to (its id), when it is a reference.
    pub fn ref_of(d: &Dictionary, k: &str) -> Option<ObjectId> {
        match d.get(k.as_bytes()).ok()? {
            Object::Reference(id) => Some(*id),
            _ => None,
        }
    }

    /// A stream's bytes, its filters undone (as they are when it has none, or when they do not decode).
    pub fn stream_bytes(&self, o: &Object) -> Option<Vec<u8>> {
        match self.resolve(o) {
            Object::Stream(s) => {
                if s.dict.get(b"Filter").is_err() {
                    return Some(s.content.clone());
                }
                Some(s.decompressed_content().unwrap_or_else(|_| s.content.clone()))
            }
            _ => None,
        }
    }

    /// A page's dictionary.
    pub fn page_dict(&self, n: usize) -> Option<&Dictionary> {
        self.doc.get_object(self.page_id(n)?).ok()?.as_dict().ok()
    }

    /// A page attribute, inherited from the page tree when the page does not say.
    pub fn inherited<'a>(&'a self, page: &'a Dictionary, k: &str) -> Option<&'a Object> {
        let mut d = page;
        for _ in 0..32 {
            if let Some(v) = self.get(d, k) {
                return Some(v);
            }
            d = self.get_dict(d, "Parent")?;
        }
        None
    }

    /// A page's box as pdf.js gives it (`page.view`): the crop box within the media box, normalized; the media box
    /// when the crop box is not a box inside it; [0, 0, 612, 792] when neither is there.
    pub fn page_view(&self, n: usize) -> [f64; 4] {
        let Some(p) = self.page_dict(n) else { return [0.0, 0.0, 612.0, 792.0] };
        let rect = |k: &str| -> Option<[f64; 4]> {
            match self.inherited(p, k)? {
                Object::Array(a) if a.len() == 4 => {
                    let v: Vec<f64> = a.iter().map(|x| num(self.resolve(x)).unwrap_or(f64::NAN)).collect();
                    if v.iter().any(|x| !x.is_finite()) {
                        return None;
                    }
                    Some([v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
                }
                _ => None,
            }
        };
        let media = rect("MediaBox").unwrap_or([0.0, 0.0, 612.0, 792.0]);
        if let Some(crop) = rect("CropBox") {
            if crop != media {
                let b = [crop[0].max(media[0]), crop[1].max(media[1]), crop[2].min(media[2]), crop[3].min(media[3])];
                if b[2] - b[0] > 0.0 && b[3] - b[1] > 0.0 {
                    return b;
                }
            }
        }
        media
    }

    /// A page's /Rotate (a multiple of 90, 0..360; anything else 0).
    pub fn page_rotate(&self, n: usize) -> i64 {
        let Some(p) = self.page_dict(n) else { return 0 };
        let r = self.inherited(p, "Rotate").and_then(num).unwrap_or(0.0);
        if r.fract() != 0.0 || (r as i64) % 90 != 0 {
            return 0;
        }
        (((r as i64) % 360) + 360) % 360
    }

    /// A page's resources (inherited).
    pub fn page_resources(&self, n: usize) -> Option<&Dictionary> {
        let p = self.page_dict(n)?;
        match self.inherited(p, "Resources")? {
            Object::Dictionary(d) => Some(d),
            _ => None,
        }
    }

    /// A page's content: its streams' bytes one after another.
    pub fn page_content(&self, n: usize) -> Vec<u8> {
        let Some(p) = self.page_dict(n) else { return vec![] };
        let Ok(c) = p.get(b"Contents") else { return vec![] };
        let mut out = vec![];
        match self.resolve(c) {
            Object::Array(a) => {
                for x in a {
                    if let Some(b) = self.stream_bytes(x) {
                        out.extend_from_slice(&b);
                        out.push(b'\n');
                    }
                }
            }
            s @ Object::Stream(_) => {
                if let Some(b) = self.stream_bytes(s) {
                    out = b;
                }
            }
            _ => {}
        }
        out
    }
}
