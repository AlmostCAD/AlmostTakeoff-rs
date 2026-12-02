//! One door to the reader: `read_set(path)` reads a drawing set's file whatever it is. A PDF set is read as it is; a
//! DXF drawing is plotted as a PDF first (each sheet a page, each drawing layer a layer) and read the same way, with
//! what the drawing tells about its sheets (layout names, viewport scales) applied.
//!
//! DWG drawings are not read here (the JS engine's own DWG reader, dwg.js, is not ported): one is refused with what
//! to do instead, save it as a DXF.

use almosttakeoff_fonts::GlyphLib;
pub use almosttakeoff_setread::{read_set as read_bytes, SetRead};
use std::path::Path;

/// What a file is, by its first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Dxf,
    Dwg,
    Unknown,
}

/// What a file is, by its first bytes: a PDF ('%PDF-' in its first kilobyte), a DXF (text that starts with a SECTION,
/// or a binary DXF), a DWG ('AC' and four digits).
pub fn format_of(bytes: &[u8]) -> Format {
    if bytes.len() >= 6 && bytes[0] == b'A' && bytes[1] == b'C' && bytes[2..6].iter().all(u8::is_ascii_digit) {
        return Format::Dwg;
    }
    if almosttakeoff_dxf::is_dxf(bytes) {
        return Format::Dxf;
    }
    if bytes.iter().take(1024).collect::<Vec<_>>().windows(5).any(|w| w.iter().map(|b| **b).eq(*b"%PDF-")) {
        return Format::Pdf;
    }
    Format::Unknown
}

/// Why a set could not be read.
#[derive(Debug)]
pub enum ReadError {
    /// The file could not be read from the disk.
    Io(std::io::Error),
    /// A DWG drawing: not read by this reader.
    Dwg,
    /// Neither a PDF nor a DXF.
    Unknown,
    /// The PDF (or the DXF's plot) would not open, or the DXF had nothing to plot.
    Open(String),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadError::Io(e) => write!(f, "the file could not be read: {e}"),
            ReadError::Dwg => write!(f, "it is a DWG drawing: this reader reads PDF sets and DXF drawings, so save the drawing as a DXF (ASCII) and open that"),
            ReadError::Unknown => write!(f, "it is neither a PDF drawing set nor a DXF drawing"),
            ReadError::Open(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ReadError {}

/// A file's bytes read as a set (see [`read_set`]).
pub fn read_set_bytes(bytes: &[u8], lib: Option<&dyn GlyphLib>) -> Result<SetRead, ReadError> {
    match format_of(bytes) {
        Format::Dwg => Err(ReadError::Dwg),
        Format::Unknown => Err(ReadError::Unknown),
        Format::Pdf | Format::Dxf => read_bytes(bytes, lib).map_err(|e| ReadError::Open(e.0)),
    }
}

/// A file's bytes read as a set with the plans the reviewer marked on its sheets (Read a Duct Plan).
pub fn read_set_plans(bytes: &[u8], lib: Option<&dyn GlyphLib>, plans: almosttakeoff_model::SheetPlans) -> Result<SetRead, ReadError> {
    match format_of(bytes) {
        Format::Dwg => Err(ReadError::Dwg),
        Format::Unknown => Err(ReadError::Unknown),
        Format::Pdf | Format::Dxf => {
            let mut r = almosttakeoff_setread::SetReading::with_plans(bytes, lib, plans).map_err(|e| ReadError::Open(e.0))?;
            while r.step().is_some() {}
            Ok(r.finish())
        }
    }
}

/// A set opened for showing: the PDF its sheets are drawn from (a DXF's plot, for a drawing) and the set as read.
pub struct Opened {
    pub format: Format,
    /// The PDF the pages are: the file itself, or the DXF drawing plotted.
    pub pdf: Vec<u8>,
    pub read: SetRead,
}

/// A file's bytes opened: read as [`read_set_bytes`] reads them, `progress(done, total)` told after each sheet, with
/// the PDF its pages are drawn from.
pub fn open_bytes(bytes: Vec<u8>, lib: Option<&dyn GlyphLib>, progress: &mut dyn FnMut(usize, usize)) -> Result<Opened, ReadError> {
    let mut o = Opening::new(bytes, lib)?;
    progress(0, o.total());
    while let Some((d, t)) = o.step() {
        progress(d, t);
    }
    Ok(o.finish())
}

/// A set being opened a sheet at a time ([`open_bytes`] in steps, for a window that reads between its frames).
pub struct Opening<'l> {
    format: Format,
    pdf: Vec<u8>,
    reading: almosttakeoff_setread::SetReading<'l>,
}

impl<'l> Opening<'l> {
    /// The file's bytes checked and opened (a DXF plotted): nothing is read yet.
    pub fn new(bytes: Vec<u8>, lib: Option<&'l dyn GlyphLib>) -> Result<Opening<'l>, ReadError> {
        Opening::with_plans(bytes, lib, Default::default())
    }

    /// The same, the plans the reviewer marked on its sheets (Read a Duct Plan) read as he marked them.
    pub fn with_plans(bytes: Vec<u8>, lib: Option<&'l dyn GlyphLib>, plans: almosttakeoff_model::SheetPlans) -> Result<Opening<'l>, ReadError> {
        let format = format_of(&bytes);
        match format {
            Format::Dwg => Err(ReadError::Dwg),
            Format::Unknown => Err(ReadError::Unknown),
            Format::Pdf | Format::Dxf => {
                let reading = almosttakeoff_setread::SetReading::with_plans(&bytes, lib, plans).map_err(|e| ReadError::Open(e.0))?;
                // (the plot is the same every time: the pages drawn are the pages read)
                let pdf = if format == Format::Dxf { almosttakeoff_dxf::dxf_to_pdf(&bytes).map_err(|e| ReadError::Open(e.to_string()))?.bytes } else { bytes };
                Ok(Opening { format, pdf, reading })
            }
        }
    }

    /// The sheets to read.
    pub fn total(&self) -> usize {
        self.reading.total()
    }

    /// Reads one more sheet. -> (done, total), or None when every sheet is read.
    pub fn step(&mut self) -> Option<(usize, usize)> {
        self.reading.step()
    }

    /// The set as read.
    pub fn finish(self) -> Opened {
        Opened { format: self.format, pdf: self.pdf, read: self.reading.finish() }
    }
}

/// A file opened (see [`open_bytes`]).
pub fn open(path: impl AsRef<Path>, lib: Option<&dyn GlyphLib>, progress: &mut dyn FnMut(usize, usize)) -> Result<Opened, ReadError> {
    let bytes = std::fs::read(path).map_err(ReadError::Io)?;
    open_bytes(bytes, lib, progress)
}

/// A drawing set's file read: every sheet, its words, its sheet index and its schedules. lib: the glyph library the
/// set's unnamed glyphs are read through (None: none).
pub fn read_set(path: impl AsRef<Path>, lib: Option<&dyn GlyphLib>) -> Result<SetRead, ReadError> {
    let bytes = std::fs::read(path).map_err(ReadError::Io)?;
    read_set_bytes(&bytes, lib)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(p: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests").join(p)
    }

    #[test]
    fn a_pdf_and_a_dxf_of_the_same_set_read_the_same_index() {
        let pdf = read_set(fixture("pdf/sample-set.pdf"), None).unwrap();
        let dxf = read_set(fixture("dxf/sample-set.dxf"), None).unwrap();
        let index = |s: &SetRead| s.pages.iter().map(|p| (p.sheet.number.clone(), p.sheet.kind.clone())).collect::<Vec<_>>();
        assert_eq!(index(&pdf), index(&dxf));
        let titles = |s: &SetRead| s.schedules.iter().map(|x| x.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(&pdf), titles(&dxf));
        assert!(dxf.layers.values().any(|n| n == "M-HVAC-DUCT"), "the drawing's layers named");
    }

    #[test]
    fn opening_tells_each_sheet_and_hands_on_the_pdf_drawn() {
        let mut told = vec![];
        let o = open(fixture("dxf/sample-set.dxf"), None, &mut |d, t| told.push((d, t))).unwrap();
        assert_eq!(o.format, Format::Dxf);
        assert!(o.pdf.starts_with(b"%PDF-"), "the plot, to draw the sheets from");
        assert_eq!(told.first(), Some(&(0, 3)));
        assert_eq!(told.last(), Some(&(3, 3)));
        assert!(told.windows(2).all(|w| w[1].0 > w[0].0), "the count only goes up");
    }

    #[test]
    fn a_dwg_is_refused_with_what_to_do() {
        let Err(e) = read_set_bytes(b"AC1032\0\0\0\0", None) else { panic!("a DWG read") };
        assert!(matches!(e, ReadError::Dwg));
        assert!(e.to_string().contains("save the drawing as a DXF"));
        assert!(matches!(read_set_bytes(b"hello", None), Err(ReadError::Unknown)));
        assert!(matches!(read_set(fixture("pdf/no-such.pdf"), None), Err(ReadError::Io(_))));
    }
}
