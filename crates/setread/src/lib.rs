//! A drawing set read as the JS engine's setread.js reads it (OCR and the lines read from pictures left out): each page
//! read once into glyphs and linework, its fonts decoded, its text layer judged (a broken font set aside, a sheet drawn
//! turned read upright), its words and its sheet found; a page read before a font of its own told its order on a later
//! page read again; then the set's schedules from the ruled tables of its schedule, legend and plan sheets (index.js),
//! a schedule's sections under one head inheriting its headers and title (ground truth 20).
//!
//! A DXF drawing is plotted as a PDF first (almosttakeoff-dxf, as dxfpdf.js plots it) and read as any set, with what
//! the drawing tells about each sheet that its plot does not show the reader applied to the sheet (index.js dxfSheet).

use almosttakeoff_model::JsHypot;
use almosttakeoff_fonts::{decode_glyphs, make_decoders, DecodeCache, GlyphLib};
use almosttakeoff_dxf::{is_dxf, pen_class, SheetOf};
use almosttakeoff_model::{FontRead, LayerFontRead, LayerLineRead, Page, Pg, Schedule, Sheet, SheetPlans, View};
use almosttakeoff_pdfread::frame::mul;
use almosttakeoff_pdfread::{turn_page, OpenError, PageRead, PdfSet};
use almosttakeoff_schedules::grid::{page_tables, Table};
use almosttakeoff_schedules::schedules::{headers_of, read_schedule, Heads};
use almosttakeoff_sheets::{read_sheet, scale_text};
use almosttakeoff_words::textlayer::{layer_fonts, text_turn};
use almosttakeoff_words::{build_words, js_sort, WordOpts};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

/// A set open for reading.
pub struct SetReader<'l> {
    pdf: PdfSet,
    cache: DecodeCache,
    lib: Option<&'l dyn GlyphLib>,
    pending_on: BTreeMap<usize, Vec<String>>,
    pages: HashMap<usize, Page>,
    dxf: Option<DxfSet>,
    /// The plans the reviewer marked on sheets (Read a Duct Plan), put among their sheets' views.
    plans: SheetPlans,
}

/// What a plotted DXF drawing tells beyond its plot: each sheet's layout and viewports, its layers' names.
struct DxfSet {
    sheets: Vec<SheetOf>,
    layers: HashMap<String, String>,
    xrefs: Vec<String>,
}

static SCHEDULES_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bSCHEDULES?\s*$").unwrap());
static SCHEDULES_ANY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bSCHEDULES?\b").unwrap());

impl<'l> SetReader<'l> {
    pub fn open(bytes: &[u8], lib: Option<&'l dyn GlyphLib>) -> Result<Self, OpenError> {
        if is_dxf(bytes) {
            let plot = almosttakeoff_dxf::dxf_to_pdf(bytes).map_err(|e| OpenError(e.to_string()))?;
            let mut pdf = PdfSet::open(&plot.bytes)?;
            for (k, sh) in plot.pages.iter().enumerate() {
                pdf.set_view(k + 1, sh.view);
            }
            let layers = pdf.layers();
            let dxf = DxfSet { sheets: plot.pages, layers, xrefs: plot.xrefs };
            return Ok(SetReader { pdf, cache: DecodeCache::default(), lib, pending_on: BTreeMap::new(), pages: HashMap::new(), dxf: Some(dxf), plans: SheetPlans::new() });
        }
        Ok(SetReader { pdf: PdfSet::open(bytes)?, cache: DecodeCache::default(), lib, pending_on: BTreeMap::new(), pages: HashMap::new(), dxf: None, plans: SheetPlans::new() })
    }

    /// The plans the reviewer marked on the set's sheets (Read a Duct Plan): each sheet's read with them among its
    /// views, read at the scale he gave (setread.js's sheetPlans).
    pub fn with_plans(mut self, plans: SheetPlans) -> Self {
        self.plans = plans;
        self
    }

    /// The set's optional-content layers: their ids as the paths name them ('12R') and their names (a plotted DXF's:
    /// the drawing's layers). Empty for a PDF set: its layers are the plan readers' (layers.js).
    pub fn layers(&self) -> HashMap<String, String> {
        match &self.dxf {
            Some(d) => d.layers.clone(),
            None => HashMap::new(),
        }
    }

    /// A plotted DXF's outside references (the drawings it points at).
    pub fn xrefs(&self) -> Vec<String> {
        self.dxf.as_ref().map(|d| d.xrefs.clone()).unwrap_or_default()
    }

    pub fn page_count(&self) -> usize {
        self.pdf.page_count()
    }

    /// Page n read (cached).
    pub fn page(&mut self, n: usize) -> Option<&Page> {
        if !self.pages.contains_key(&n) {
            let p = self.read(n)?;
            self.pages.insert(n, p);
        }
        self.pages.get(&n)
    }

    /// Lets go of a page's reading.
    pub fn forget(&mut self, n: usize) {
        self.pages.remove(&n);
    }

    /// The pages read by the Mac order where a font of theirs proved an order of its own on a later page.
    pub fn rereads(&self) -> Vec<usize> {
        self.pending_on.iter().filter(|(_, keys)| keys.iter().any(|k| self.cache.orders.get(k).is_some_and(|e| e.k.is_some_and(|k| k != 0)))).map(|(n, _)| *n).collect()
    }

    fn read(&mut self, n: usize) -> Option<Page> {
        let PageRead { mut pg, fonts: raw, mut images } = self.pdf.read_page_full(n)?;
        let decoders = make_decoders(&pg, &raw, self.lib, &mut self.cache, true);
        let pending: Vec<String> = decoders.values().filter_map(|d| d.pending.clone()).collect();
        if pending.is_empty() {
            self.pending_on.remove(&n);
        } else {
            self.pending_on.insert(n, pending);
        }
        decode_glyphs(&mut pg, &decoders, self.lib);
        // the page's text layer judged: a broken font is set aside (its places are OCR's, not read here)
        let mut layer = layer_fonts(&pg, &decoders);
        let skip: HashSet<usize> = layer.iter().filter(|f| f.broken && f.inv).flat_map(|f| f.glyphs.iter().copied()).collect();
        let told = text_turn(&pg, &skip);
        if let Some((turn, _, _)) = told {
            if turn != 0.0 {
                if let Some(d) = turn_page(&mut pg, turn) {
                    for im in images.iter_mut() {
                        im.m = mul(&d, &im.m);
                    }
                }
                layer = layer_fonts(&pg, &decoders);
            }
        }
        let gone: HashSet<usize> = layer.iter().filter(|f| f.broken).flat_map(|f| f.glyphs.iter().copied()).collect();
        // (kept for OCR: each judged font's lines, and a suspect font's glyphs as they are numbered once the broken go)
        let mut gone_sorted: Vec<usize> = gone.iter().copied().collect();
        gone_sorted.sort_unstable();
        let kept_at = |i: usize| i - gone_sorted.partition_point(|g| *g < i);
        let layer_read: Vec<LayerFontRead> = layer
            .iter()
            .map(|f| LayerFontRead {
                name: f.name.clone(),
                broken: f.broken,
                glyphs: if f.broken { vec![] } else { f.glyphs.iter().map(|&i| kept_at(i)).collect() },
                lines: f.lines.iter().map(|l| LayerLineRead { t: l.t.clone(), x0: l.x0, y0: l.y0, x1: l.x1, y1: l.y1, size: l.size, ang: l.ang }).collect(),
            })
            .collect();
        if !gone.is_empty() {
            let mut i = 0;
            pg.glyphs.retain(|_| {
                let keep = !gone.contains(&i);
                i += 1;
                keep
            });
        }
        if !layer.is_empty() {
            pg.layer = Some(json!({ "fonts": layer.iter().map(|f| json!({ "name": f.name, "inv": f.inv, "why": f.why, "broken": f.broken })).collect::<Vec<_>>(), "read": [] }));
        }
        // the lines a page draws in its pictures (a schedule pasted in as a picture, a scan), for its ruled tables only:
        // read on a scan, and below on a schedule or legend sheet or a sheet that titles a schedule
        if !images.is_empty() && looks_scanned(&pg) {
            pg.rsegs = Some(self.pdf.raster_segs(&images));
        }
        let (words, lines) = build_words(&pg.glyphs, WordOpts::default());
        let mut sheet = with_plans(read_sheet(&pg, &words, &lines), self.plans.get(&n));
        let titles = titles_schedule(&lines.iter().map(|l| (l.t.as_str(), l.size)).collect::<Vec<_>>());
        if !images.is_empty() && pg.rsegs.is_none() && (sheet.kind == "schedule" || sheet.kind == "legend" || titles) {
            pg.rsegs = Some(self.pdf.raster_segs(&images));
        }
        let sched_title = titles || lines.iter().any(|l| SCHEDULES_ANY.is_match(&l.t));
        if let Some(d) = &self.dxf {
            if let Some(dp) = d.sheets.get(n - 1) {
                dxf_sheet(&mut sheet, &pg, dp, |oc| oc.and_then(|k| d.layers.get(k)).map(String::as_str).unwrap_or(""));
            }
        }
        let fonts = decoders.values().map(|d| {
            let mut extra = BTreeMap::new();
            if let Some((k, by)) = d.order {
                extra.insert("order".into(), json!({ "k": k, "by": by }));
            }
            if d.wrong_map {
                extra.insert("wrongMap".into(), Value::Bool(true));
            }
            FontRead { name: d.name.clone(), mode: d.mode.into(), score: Some(d.score), glyphs: d.glyphs, extra }
        }).collect();
        Some(Page { n, pg, words, lines, sheet, fonts, sched_title, layer_fonts: layer_read, text_turn: told.map(|t| t.0) })
    }
}

/// A sheet read with the plans marked on it put among its views (sheets.js applySheetPlans); as read when none is.
pub fn with_plans(sheet: Sheet, plans: Option<&Vec<almosttakeoff_model::SheetPlan>>) -> Sheet {
    match plans.filter(|l| !l.is_empty()) {
        Some(l) => almosttakeoff_sheets::apply_sheet_plans(&sheet, &l.iter().map(|m| (m.bx, m.pt_per_ft, m.scale.clone(), m.title.clone())).collect::<Vec<_>>()),
        None => sheet,
    }
}

/// What a DXF drawing tells about a sheet its plot does not show the reader (index.js dxfSheet): the layout's name for
/// a sheet with no number of its own (its title block an outside reference), its viewports at their exact scales for a
/// sheet whose views have no scale written (or the model plotted on its own), and a sheet of no kind whose views show
/// more than 600 points of the drawing's duct layers is a plan. layer_of(oc) -> the drawing's layer name.
pub fn dxf_sheet<'a>(sh: &mut Sheet, pg: &Pg, dp: &SheetOf, layer_of: impl Fn(Option<&str>) -> &'a str) {
    let truthy = |v: Option<f64>| v.is_some_and(|x| x != 0.0 && !x.is_nan());
    if sh.number.is_empty() && !dp.name.is_empty() && !dp.name.eq_ignore_ascii_case("model") {
        sh.number = dp.name.clone();
        sh.extra.insert("numberFrom".into(), json!("layout"));
    }
    if !sh.views.iter().any(|v| truthy(v.pt_per_ft)) && !dp.views.is_empty() {
        let many = dp.views.len() > 1;
        sh.views = dp.views.iter().enumerate().map(|(k, v)| View {
            title: if v.model { "Model".into() } else { format!("{}{}", if dp.name.is_empty() { "Sheet" } else { &dp.name }, if many { format!(" viewport {}", k + 1) } else { String::new() }) },
            mark: String::new(),
            scale: scale_text(v.pt_per_ft),
            pt_per_ft: Some(v.pt_per_ft),
            tx: (v.x0 + v.x1) / 2.0,
            ty: v.y0,
            x0: v.x0,
            y0: v.y0,
            x1: v.x1,
            y1: v.y1,
            line: None,
            lines: vec![],
            from_dxf: true,
            ..Default::default()
        }).collect();
    }
    if sh.kind == "other" || sh.kind == "cover" {
        let vs: Vec<&View> = sh.views.iter().filter(|v| truthy(v.pt_per_ft)).collect();
        let mut duct = 0.0;
        for s in &pg.segs {
            let Some(path) = pg.paths.get(s.p) else { continue };
            if pen_class(layer_of(path.oc.as_deref())) != Some("duct") {
                continue;
            }
            let (mx, my) = ((s.x1 + s.x2) / 2.0, (s.y1 + s.y2) / 2.0);
            if vs.iter().any(|v| mx >= v.x0 && mx <= v.x1 && my >= v.y0 && my <= v.y1) {
                duct += (s.x2 - s.x1).jhypot(s.y2 - s.y1);
            }
        }
        if duct > 600.0 {
            sh.kind = "plan".into();
            sh.extra.insert("kindFrom".into(), json!("layers"));
        }
    }
}

/// A page that is a picture over half of it or more with hardly any text (ocr.js needsOcr's 'scan').
fn looks_scanned(pg: &almosttakeoff_model::Pg) -> bool {
    let [x0, y0, x1, y1] = pg.view;
    let (w, h) = ((x1 - x0).max(1e-9), (y1 - y0).max(1e-9));
    let readable = pg.glyphs.iter().filter(|g| !g.ch.is_empty() && g.ch != "\u{fffd}" && !g.ch.trim().is_empty()).count();
    let area: f64 = pg.images.iter().map(|b| (b.x1.min(x1) - b.x0.max(x0)).max(0.0) * (b.y1.min(y1) - b.y0.max(y0)).max(0.0)).sum();
    area >= 0.5 * w * h && readable < 50
}

/// A sheet with a schedule's title on it (a line ending in SCHEDULE, bigger than the sheet's usual text).
fn titles_schedule(lines: &[(&str, f64)]) -> bool {
    let mut sizes: Vec<f64> = lines.iter().map(|l| l.1).filter(|&v| v > 0.0).collect();
    js_sort(&mut sizes, |a, b| a - b);
    let typical = if sizes.is_empty() { 0.0 } else { sizes[sizes.len() >> 1] };
    lines.iter().any(|(t, size)| SCHEDULES_END.is_match(t.trim()) && t.split_whitespace().count() <= 8 && *size >= 1.2 * typical)
}

/// The set as read: every page (as last read) and the schedules.
#[derive(Clone)]
pub struct SetRead {
    pub pages: Vec<Page>,
    /// The plans the reviewer marked on its sheets (read again with them after OCR).
    pub plans: SheetPlans,
    pub schedules: Vec<Schedule>,
    /// The set's layers by id, for a plotted DXF (the drawing's layer names; see [`SetReader::layers`]).
    pub layers: HashMap<String, String>,
    /// A plotted DXF's outside references.
    pub xrefs: Vec<String>,
}

/// The schedules of one page's ruled tables, top down: a table with no headers of its own under a table with the
/// same columns is a section of that schedule and reads with the headers and the title above it.
pub fn page_schedules(p: &Page) -> Vec<Schedule> {
    let mut out = vec![];
    let mut tabs: Vec<Table> = page_tables(&p.pg, None);
    js_sort(&mut tabs, |a, b| b.y1 - a.y1);
    let mut heads: HashMap<usize, Heads> = HashMap::new();
    for ti in 0..tabs.len() {
        let tb = &tabs[ti];
        let mut above_lines: Vec<&almosttakeoff_model::Line> = p.lines.iter().filter(|l| l.cy > tb.y1 && l.cy - tb.y1 < 3.0 * l.size && l.cx > tb.x0 && l.cx < tb.x1).collect();
        js_sort(&mut above_lines, |a, b| a.cy - b.cy);
        let above_line = above_lines.first().copied();
        let own = headers_of(tb, above_line.map(|l| l.t.as_str()).unwrap_or(""));
        let up = if own.headers.iter().any(|h| !h.is_empty()) {
            None
        } else {
            let mut ups: Vec<usize> = (0..tabs.len()).filter(|&u| heads.contains_key(&u) && tabs[u].y0 >= tb.y1 - 2.0 && tabs[u].y0 - tb.y1 <= 40.0 && tabs[u].n_cols == tb.n_cols && tabs[u].col_x.iter().zip(tb.col_x.iter()).all(|(a, b)| (a - b).abs() <= 3.0) && tabs[u].col_x.len() == tb.col_x.len()).collect();
            js_sort(&mut ups, |&a, &b| tabs[a].y0 - tabs[b].y0);
            ups.first().copied()
        };
        let inherit = up.and_then(|u| heads.get(&u).cloned());
        let keep = match &inherit {
            Some(h) if h.headers.iter().any(|x| !x.is_empty()) => h.clone(),
            _ => own.clone(),
        };
        heads.insert(ti, keep);
        // (the line just above a section is its own title only between the two tables: inside the head it is a header)
        let above = match (up, above_line) {
            (Some(u), Some(al)) if al.cy >= tabs[u].y0 - 1.0 => String::new(),
            _ => above_line.map(|l| l.t.clone()).unwrap_or_default(),
        };
        if let Some(s) = read_schedule(tb, p.n, &p.sheet.number, &above, inherit.as_ref()) {
            if s.kind != "other" || s.title.to_uppercase().contains("SCHEDULE") {
                out.push(s);
            }
        }
    }
    out
}

/// Reads a whole set: every sheet, the pages to read again, then the schedules (schedule sheets first, then the
/// plan and legend sheets and sheets that title a schedule).
pub fn read_set(bytes: &[u8], lib: Option<&dyn GlyphLib>) -> Result<SetRead, OpenError> {
    read_set_with(bytes, lib, &mut |_, _| {})
}

/// [`read_set`], telling `progress(done, total)` after each sheet is read (the pages read again count once more in
/// the total, when there are any).
pub fn read_set_with(bytes: &[u8], lib: Option<&dyn GlyphLib>, progress: &mut dyn FnMut(usize, usize)) -> Result<SetRead, OpenError> {
    let mut reading = SetReading::new(bytes, lib)?;
    progress(0, reading.total());
    while let Some((done, total)) = reading.step() {
        progress(done, total);
    }
    Ok(reading.finish())
}

/// A set being read a sheet at a time (for a page that must not stop answering while it reads: the web window reads
/// a few sheets a frame). `step` reads the next sheet, then the pages to read again; `finish` reads the schedules.
pub struct SetReading<'l> {
    set: SetReader<'l>,
    n: usize,
    next: usize,
    again: Option<Vec<usize>>,
    again_at: usize,
}

impl<'l> SetReading<'l> {
    pub fn new(bytes: &[u8], lib: Option<&'l dyn GlyphLib>) -> Result<Self, OpenError> {
        Self::with_plans(bytes, lib, SheetPlans::new())
    }

    /// A set to read with the plans the reviewer marked on its sheets (Read a Duct Plan).
    pub fn with_plans(bytes: &[u8], lib: Option<&'l dyn GlyphLib>, plans: SheetPlans) -> Result<Self, OpenError> {
        let set = SetReader::open(bytes, lib)?.with_plans(plans);
        let n = set.page_count();
        Ok(SetReading { set, n, next: 1, again: None, again_at: 0 })
    }

    /// The sheets to read (and, once known, the pages to read again).
    pub fn total(&self) -> usize {
        self.n + self.again.as_ref().map_or(0, Vec::len)
    }

    /// Reads one more sheet. -> (done, total), or None when every sheet is read.
    pub fn step(&mut self) -> Option<(usize, usize)> {
        if self.next <= self.n {
            let k = self.next;
            self.set.page(k);
            self.next += 1;
            return Some((k, self.n));
        }
        let again = self.again.get_or_insert_with(|| self.set.rereads());
        let k = *again.get(self.again_at)?;
        self.again_at += 1;
        let total = self.n + again.len();
        self.set.forget(k);
        self.set.page(k);
        Some((self.n + self.again_at, total))
    }

    /// The set as read: every page, then the schedules (schedule sheets first, then the plan and legend sheets and
    /// sheets that title a schedule). Sheets not yet read are read first.
    pub fn finish(mut self) -> SetRead {
        while self.step().is_some() {}
        let set = &mut self.set;
        let n = self.n;
        let mut pages: Vec<Page> = (1..=n).filter_map(|k| set.pages.remove(&k)).collect();
        pages.sort_by_key(|p| p.n);
        let keep = |p: &Page| ["plan", "schedule", "legend"].contains(&p.sheet.kind.as_str()) || (p.sheet.kind == "other" && p.sched_title);
        let mut order: Vec<usize> = (0..pages.len()).filter(|&i| keep(&pages[i])).collect();
        js_sort(&mut order, |&a, &b| {
            let ka = if pages[a].sheet.kind == "schedule" { 0.0 } else { 1.0 };
            let kb = if pages[b].sheet.kind == "schedule" { 0.0 } else { 1.0 };
            let d = ka - kb;
            if d != 0.0 { d } else { pages[a].n as f64 - pages[b].n as f64 }
        });
        let mut schedules = vec![];
        for i in order {
            let p = &pages[i];
            if p.sheet.kind == "plan" && p.pg.segs.len() > 60000 {
                continue; // a big plan's own tables are notes, not schedules
            }
            schedules.extend(page_schedules(p));
        }
        SetRead { pages, schedules, layers: set.layers(), xrefs: set.xrefs(), plans: set.plans.clone() }
    }
}
