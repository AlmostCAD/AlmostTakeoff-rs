//! Reading a drawing set's pages (the JS engine's pageread.js, with pdffonts.js's view of the fonts): a PDF opened with
//! lopdf, each page's content walked the way pdf.js builds its operator list and the JS reader walks it - the CTM,
//! forms (XObjects), the text state, TJ spacing, /Rotate (every point in the page AS SHOWN, y up from its bottom
//! left), line segments with their width, colour and dash, rectangles, curves (kept as cubics; [`flatten`] makes them
//! lines), pictures listed, optional-content groups named.
//!
//! ```no_run
//! let bytes = std::fs::read("set.pdf").unwrap();
//! let mut set = almosttakeoff_pdfread::PdfSet::open(&bytes).unwrap();
//! let (pg, fonts) = set.read_page(1).unwrap();
//! println!("{} glyphs, {} segments, {} fonts", pg.glyphs.len(), pg.segs.len(), fonts.len());
//! ```

pub mod color;
pub mod doc;
pub mod eval;
pub mod fontload;
pub mod frame;
pub mod lex;
pub mod ops;
pub mod raster;
pub mod walk;

use almosttakeoff_fonts::RawFont;
use almosttakeoff_model::Pg;
use std::collections::HashMap;
use std::sync::Arc;

pub use doc::OpenError;
pub use frame::{invert_matrix, shown_frame, to_user_pt, turn_page};

/// A drawing set open for reading: the file and the fonts loaded so far (one load per font object).
pub struct PdfSet {
    pub pdf: doc::Pdf,
    fonts: eval::FontCache,
    views: HashMap<usize, [f64; 4]>,
}

impl PdfSet {
    pub fn open(bytes: &[u8]) -> Result<PdfSet, OpenError> {
        Ok(PdfSet { pdf: doc::Pdf::open(bytes)?, fonts: eval::FontCache::default(), views: HashMap::new() })
    }

    pub fn page_count(&self) -> usize {
        self.pdf.page_count()
    }

    /// Page n's box as its maker wrote it, where the file's numbers lose precision on reading (a plotted DXF's
    /// page: its size to the full double, as pdf.js reads it).
    pub fn set_view(&mut self, n: usize, view: [f64; 4]) {
        self.views.insert(n, view);
    }

    /// Page n (from 1) read: its drawing in the shown frame, and its fonts as the file holds them (by loaded name).
    pub fn read_page(&mut self, n: usize) -> Option<(Pg, HashMap<String, Arc<RawFont>>)> {
        self.read_page_full(n).map(|p| (p.pg, p.fonts))
    }

    /// Page n read, with where its pictures' pixels are (for the lines drawn in them: [`PdfSet::raster_segs`]).
    pub fn read_page_full(&mut self, n: usize) -> Option<PageRead> {
        if n == 0 || n > self.pdf.page_count() {
            return None;
        }
        let view = self.views.get(&n).copied().unwrap_or_else(|| self.pdf.page_view(n));
        let rotate = self.pdf.page_rotate(n) as f64;
        let list = eval::Evaluator::new(&self.pdf, &mut self.fonts, n).page_list();
        let (pg, images) = walk::read_ops(&list, n, view, rotate);
        let fonts = list.fonts.iter().map(|(k, f)| (k.clone(), f.raw.clone())).collect();
        Some(PageRead { pg, fonts, images })
    }

    /// The lines drawn in a page's pictures (rasterlines.js), in its points.
    pub fn raster_segs(&self, images: &[raster::ImgSrc]) -> Vec<almosttakeoff_model::Seg> {
        raster::raster_segs(&self.pdf, images)
    }

    /// The pictures a page draws as dark maps, for OCR (see [`raster::image_darks`]).
    pub fn image_darks(&self, images: &[raster::ImgSrc]) -> Vec<([f64; 6], usize, usize, Vec<u8>)> {
        raster::image_darks(&self.pdf, images, 60e6)
    }

    /// The PDF's optional-content layers: their ids (as the pages name them, '12R') and names.
    pub fn layers(&self) -> HashMap<String, String> {
        let mut out = HashMap::new();
        let doc = &self.pdf.doc;
        let Ok(cat) = doc.catalog() else { return out };
        let Some(ocp) = self.pdf.get_dict(cat, "OCProperties") else { return out };
        if let Some(lopdf::Object::Array(a)) = ocp.get(b"OCGs").ok() {
            for o in a {
                if let lopdf::Object::Reference(id) = o {
                    if let Ok(d) = doc.get_dictionary(*id) {
                        let name = match self.pdf.get(d, "Name") {
                            Some(lopdf::Object::String(s, _)) => decode_text(s),
                            Some(lopdf::Object::Name(n)) => String::from_utf8_lossy(n).into_owned(),
                            _ => String::new(),
                        };
                        let key = if id.1 == 0 { format!("{}R", id.0) } else { format!("{}R{}", id.0, id.1) };
                        out.insert(key, name);
                    }
                }
            }
        }
        out
    }
}

/// A PDF text string: UTF-16 with its byte-order mark, else PDFDocEncoding (read as Latin-1).
fn decode_text(b: &[u8]) -> String {
    if b.len() >= 2 && b[0] == 0xfe && b[1] == 0xff {
        let u: Vec<u16> = b[2..].chunks(2).filter(|p| p.len() == 2).map(|p| ((p[0] as u16) << 8) | p[1] as u16).collect();
        return String::from_utf16_lossy(&u);
    }
    b.iter().map(|&c| c as char).collect()
}

/// A page read: its drawing, its fonts (by loaded name), its pictures' sources (parallel to `pg.images`).
pub struct PageRead {
    pub pg: Pg,
    pub fonts: HashMap<String, Arc<RawFont>>,
    pub images: Vec<raster::ImgSrc>,
}

/// A curve as straight pieces: each cubic cut into `n` chords (the JS engine keeps curves as cubics; plan readers that
/// want lines take these).
pub fn flatten(q: &[f64; 8], n: usize) -> Vec<[f64; 4]> {
    let n = n.max(1);
    let at = |t: f64| {
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        (a * q[0] + b * q[2] + c * q[4] + d * q[6], a * q[1] + b * q[3] + c * q[5] + d * q[7])
    };
    let mut out = vec![];
    let mut prev = (q[0], q[1]);
    for k in 1..=n {
        let p = at(k as f64 / n as f64);
        out.push([prev.0, prev.1, p.0, p.1]);
        prev = p;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flattened_curve_runs_end_to_end() {
        let q = [0.0, 0.0, 0.0, 10.0, 10.0, 10.0, 10.0, 0.0];
        let f = flatten(&q, 8);
        assert_eq!(f.len(), 8);
        assert_eq!(&f[0][..2], &[0.0, 0.0]);
        assert!((f[7][2] - 10.0).abs() < 1e-12 && f[7][3].abs() < 1e-12);
        // the middle bulges up toward the control points
        assert!(f[3][3] > 5.0);
    }
}
