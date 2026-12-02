//! DXF drawings as drawing sets (the JS engine's dxf.js, dxfpage.js and dxfpdf.js): an ASCII DXF read, each of its
//! sheets plotted as a page, the pages written as a PDF with one optional-content layer per drawing layer, the text
//! live in Helvetica. The set reader then reads that PDF as it reads any set.
//!
//! DWG drawings (dwg.js, the engine's own DWG reader) are not here: a DWG has to be saved as a DXF first.

pub mod page;
pub mod parse;
pub mod pdf;

pub use page::{class_of_layer_name, dxf_pages, layer_base, pen_class, plot_char, DxfPage, DxfPages, Viewport};
pub use parse::{parse_dxf, Dxf, Ent};

use regex::Regex;
use std::sync::LazyLock;

const BINARY: &str = "AutoCAD Binary DXF";

/// The first bytes as text (Latin-1: a DXF's group codes are ASCII).
fn head(bytes: &[u8], n: usize) -> String {
    bytes.iter().take(n).map(|&b| b as char).collect()
}

static STARTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:\x{EF}\x{BB}\x{BF})?\s*(?:999\s*\r?\n[^\r\n]*\r?\n\s*)*0\s*\r?\n\s*SECTION\b").unwrap());

/// A DXF drawing: text that starts with a SECTION (after comments), or AutoCAD's binary DXF.
pub fn is_dxf(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    let t = head(bytes, 4096);
    t.starts_with(BINARY) || STARTS.is_match(&t)
}

/// Why a drawing could not be plotted.
#[derive(Debug, Clone, PartialEq)]
pub enum DxfError {
    Binary,
    Empty,
}

impl std::fmt::Display for DxfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DxfError::Binary => write!(f, "this is a binary DXF: save the drawing as an ASCII DXF and open that"),
            DxfError::Empty => write!(f, "the drawing has nothing to plot: no sheet (layout) with anything on it, and nothing in its model space"),
        }
    }
}

impl std::error::Error for DxfError {}

/// The DXF's text: UTF-8 from the 2007 DXF format (AC1021) on, before that the code page it names ($DWGCODEPAGE,
/// ANSI_1252 when it names none).
pub fn dxf_text(bytes: &[u8]) -> Result<String, DxfError> {
    static VER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$ACADVER\s*\r?\n\s*1\s*\r?\n\s*AC(\d{4})").unwrap());
    static CP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\$DWGCODEPAGE\s*\r?\n\s*3\s*\r?\n\s*ANSI_(\d{3,4})").unwrap());
    let t = head(bytes, 65536);
    if t.starts_with(BINARY) {
        return Err(DxfError::Binary);
    }
    let old = VER.captures(&t).is_some_and(|c| c[1].parse::<u32>().is_ok_and(|v| v < 1021));
    if !old {
        return Ok(encoding_rs::UTF_8.decode_with_bom_removal(bytes).0.into_owned());
    }
    let cp = CP.captures(&t).map(|c| c[1].to_string()).unwrap_or_else(|| "1252".into());
    let enc = encoding_rs::Encoding::for_label(format!("windows-{cp}").as_bytes()).unwrap_or(encoding_rs::WINDOWS_1252);
    Ok(enc.decode_without_bom_handling(bytes).0.into_owned())
}

/// A plotted sheet's viewport, in its page's points.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetView {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub pt_per_ft: f64,
    /// The model plotted on its own (a drawing with no sheets).
    pub model: bool,
}

/// A plotted sheet: its layout's name, its page's exact size, its viewports.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetOf {
    pub name: String,
    pub view: [f64; 4],
    pub views: Vec<SheetView>,
}

/// The DXF plotted as a PDF.
#[derive(Clone, Debug)]
pub struct DxfPdf {
    pub bytes: Vec<u8>,
    pub pages: Vec<SheetOf>,
    /// The drawings it points at (its outside references).
    pub xrefs: Vec<String>,
    /// The drawing gives its lines weights of its own (else they are plotted with pens by layer).
    pub weights: bool,
    /// The drawing's layers drawn, in the order the PDF's layers are.
    pub layers: Vec<String>,
}

/// A drawing already read, plotted as a PDF.
pub fn plot_dxf(d: &Dxf) -> Result<DxfPdf, DxfError> {
    let pages = dxf_pages(d);
    if pages.pages.is_empty() {
        return Err(DxfError::Empty);
    }
    let (bytes, layers) = pdf::write_pdf(&pages.pages);
    let out = pages.pages.iter().map(|pg| SheetOf {
        name: pg.name.clone(),
        view: [0.0, 0.0, 1f64.max(pg.view[2] - pg.view[0]), 1f64.max(pg.view[3] - pg.view[1])],
        views: pg.viewports.iter().map(|v| SheetView { x0: v.bx[0], y0: v.bx[1], x1: v.bx[2], y1: v.bx[3], pt_per_ft: v.pt_per_ft, model: v.model }).collect(),
    }).collect();
    Ok(DxfPdf { bytes, pages: out, xrefs: pages.xrefs, weights: pages.weights, layers })
}

/// A DXF file's bytes plotted as a PDF.
pub fn dxf_to_pdf(bytes: &[u8]) -> Result<DxfPdf, DxfError> {
    plot_dxf(&parse_dxf(&dxf_text(bytes)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_dxf() {
        assert!(is_dxf(b"999\ncomment\n  0\r\nSECTION\r\n"));
        assert!(is_dxf(b"\xEF\xBB\xBF  0\nSECTION\n"));
        assert!(!is_dxf(b"%PDF-1.7\n"));
        assert_eq!(dxf_text(b"AutoCAD Binary DXF\r\n\x1a\0"), Err(DxfError::Binary));
        let old = b"  9\n$ACADVER\n  1\nAC1015\n  9\n$DWGCODEPAGE\n  3\nANSI_1252\n  1\n\xD8 12\n";
        assert!(dxf_text(old).unwrap().contains("\u{d8} 12"));
    }
}
