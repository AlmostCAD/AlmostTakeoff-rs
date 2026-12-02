//! OCR for the sheets whose text no font names (the JS engine's engine/ocr.js and ui/ocr.js): text drawn as strokes
//! (plotted SHX fonts, alone or beside text a font names) and scanned sheets. The page is drawn to a picture - its
//! strokes and curves, and a scan's own pixels - at about 200 dots an inch, read by Tesseract a tile at a time (each
//! word kept by the tile whose core holds its middle), once as it lies and once turned a quarter (text running up the
//! sheet). Then the places that reading may have missed or misread are read again one line each: tag diamonds, words it
//! was unsure of or that lost tokens, a table's empty cells (a ring's inside, where the cell holds one), and the cells of
//! words read across a table's rule (cut there) - a cell read unsure is read again twice and three times as big. One
//! reading per place stays (the surer), and what it read becomes glyphs in page points, each with how sure Tesseract was,
//! so the same reading finds the sheet's number, its schedules, tags and sizes. A word under OCR_SURE is a reading to
//! check; the strokes of the words it is sure of are text, not drawing (the plan readers leave them out).
//!
//! Tesseract (Apache-2.0) is run as its own program: `tesseract` beside AlmostTakeoff (tesseract/tesseract(.exe) and
//! its tessdata), else the one named by ALMOSTTAKEOFF_TESSERACT, else on the PATH. Its pictures go a list at a time to
//! a few runs at once (it loads its model once a run).

use almosttakeoff_model::JsHypot;
use almosttakeoff_model::{Glyph, LayerFontRead, Pg};
use almosttakeoff_schedules::grid::{page_tables, Table};
use serde_json::json;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// A word Tesseract was less sure of than this (percent) is a reading to check.
pub const OCR_SURE: f64 = 80.0;
/// A word Tesseract was less sure of than this is not taken as text at all.
pub const OCR_FLOOR: f64 = 35.0;
const ASC: f64 = 0.74;
const DESC: f64 = 0.21;
const DPI: f64 = 200.0;
const MAX_SIDE: f64 = 6000.0;
const MAX_PIXELS: f64 = 24e6;

/// A word Tesseract read, in its picture's pixels (y down).
#[derive(Clone, Debug, PartialEq)]
pub struct TessWord {
    pub text: String,
    pub conf: f64,
    pub bbox: [f64; 4],
}

/// A word read, in page points (y up), running (dx, dy).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct OcrWord {
    pub t: String,
    pub conf: f64,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub dx: f64,
    pub dy: f64,
    /// Its box far longer than its letters: Tesseract lost some of what it covers (mark_lost_tokens).
    #[serde(skip)]
    pub lost: bool,
    /// A piece of a word cut at a table's rule (cut_at_rules).
    #[serde(skip)]
    pub cut: bool,
    /// The place (region) that read it, when read in a place of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ri: Option<usize>,
}

/// A greyscale picture (0 black .. 255 white), row by row.
#[derive(Clone, Debug)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Gray {
    pub fn new(w: usize, h: usize) -> Gray {
        Gray { w, h, px: vec![255; w * h] }
    }
    fn ink(&mut self, x: i64, y: i64) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = 0;
        }
    }
    fn line(&mut self, a: [f64; 2], b: [f64; 2], r: i64) {
        let n = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil() as i64).clamp(1, 100_000);
        for k in 0..=n {
            let t = k as f64 / n as f64;
            let (x, y) = ((a[0] + (b[0] - a[0]) * t).round() as i64, (a[1] + (b[1] - a[1]) * t).round() as i64);
            for dx in -r..=r {
                for dy in -r..=r {
                    self.ink(x + dx, y + dy);
                }
            }
        }
    }
    /// The part [x0, y0, x1, y1) as a picture of its own.
    pub fn crop(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> Gray {
        let mut g = Gray::new(x1 - x0, y1 - y0);
        for y in y0..y1 {
            g.px[(y - y0) * g.w..(y - y0 + 1) * g.w].copy_from_slice(&self.px[y * self.w + x0..y * self.w + x1]);
        }
        g
    }
    /// Turned a quarter clockwise (a point (x, y) goes to (h - 1 - y, x)).
    pub fn turned(&self) -> Gray {
        let mut g = Gray::new(self.h, self.w);
        for y in 0..self.h {
            for x in 0..self.w {
                g.px[x * g.w + (self.h - 1 - y)] = self.px[y * self.w + x];
            }
        }
        g
    }
    /// k times as big (each new pixel the old ones under it weighed: smooth, as a canvas draws a picture bigger).
    pub fn scaled(&self, k: usize) -> Gray {
        if k <= 1 {
            return self.clone();
        }
        let mut g = Gray::new(self.w * k, self.h * k);
        let at = |x: i64, y: i64| self.px[(y.clamp(0, self.h as i64 - 1) as usize) * self.w + x.clamp(0, self.w as i64 - 1) as usize] as f64;
        for y in 0..g.h {
            let sy = (y as f64 + 0.5) / k as f64 - 0.5;
            let (y0, fy) = (sy.floor() as i64, sy - sy.floor());
            for x in 0..g.w {
                let sx = (x as f64 + 0.5) / k as f64 - 0.5;
                let (x0, fx) = (sx.floor() as i64, sx - sx.floor());
                let v = (at(x0, y0) * (1.0 - fx) + at(x0 + 1, y0) * fx) * (1.0 - fy) + (at(x0, y0 + 1) * (1.0 - fx) + at(x0 + 1, y0 + 1) * fx) * fy;
                g.px[y * g.w + x] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
        g
    }
    /// Its ink grown by r pixels each way (thin strokes - a plotted font's lines a pixel or two wide - read far better
    /// a little bolder).
    pub fn thickened(&self, r: usize) -> Gray {
        if r == 0 {
            return self.clone();
        }
        // a running minimum along the rows, then along the columns
        let mut rows = Gray::new(self.w, self.h);
        for y in 0..self.h {
            let row = &self.px[y * self.w..(y + 1) * self.w];
            for x in 0..self.w {
                rows.px[y * self.w + x] = row[x.saturating_sub(r)..(x + r + 1).min(self.w)].iter().copied().min().unwrap_or(255);
            }
        }
        let mut out = Gray::new(self.w, self.h);
        for y in 0..self.h {
            for x in 0..self.w {
                out.px[y * self.w + x] = (y.saturating_sub(r)..(y + r + 1).min(self.h)).map(|yy| rows.px[yy * self.w + x]).min().unwrap_or(255);
            }
        }
        out
    }
    /// As a PGM file (what Tesseract reads from its standard input).
    pub fn pgm(&self) -> Vec<u8> {
        let mut out = format!("P5\n{} {}\n255\n", self.w, self.h).into_bytes();
        out.extend_from_slice(&self.px);
        out
    }
}

/// Reads pictures' words.
pub trait Ocr {
    /// A picture's words, wherever they are on it (sparse text).
    fn read(&self, pic: &Gray) -> Result<Vec<TessWord>, String>;
    /// Several pictures' words, each read as `read` reads one.
    fn read_all(&self, pics: &[Gray]) -> Result<Vec<Vec<TessWord>>, String> {
        pics.iter().map(|p| self.read(p)).collect()
    }
    /// Each picture read as one line of text.
    fn read_lines(&self, pics: &[Gray]) -> Result<Vec<Vec<TessWord>>, String> {
        self.read_all(pics)
    }
}

/// One picture OCR is asked to read by a host that runs Tesseract for the program (the web window: the hub runs it):
/// `psm` is Tesseract's page segmentation ("11" sparse text, "7" one line), `key` names the picture and the way it is read.
#[derive(Clone, Debug)]
pub struct OcrAsk {
    pub key: String,
    pub psm: &'static str,
    pub pic: Gray,
}

/// The key of a picture read one way: a 64-bit FNV-1a of the way, the size and the pixels, in hex.
pub fn ask_key(psm: &str, pic: &Gray) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |b: u8| {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    };
    psm.bytes().for_each(&mut eat);
    for v in [pic.w as u64, pic.h as u64] {
        v.to_le_bytes().into_iter().for_each(&mut eat);
    }
    pic.px.iter().copied().for_each(&mut eat);
    format!("{h:016x}")
}

/// OCR answered by someone else (a host that runs Tesseract): the pictures already answered are read from `answers`;
/// a picture that is not records what is asked and fails the read ("waiting"), so a reading made with it is only a
/// round of asking: read the set again with the answers until nothing more is asked (the reading is the same given the
/// same answers). `failed`: the host could not read (no Tesseract after all, or it failed): that is the words every
/// read not answered fails with.
pub struct AskOcr<'a> {
    answers: &'a HashMap<String, Vec<TessWord>>,
    failed: Option<String>,
    asked: std::cell::RefCell<Vec<OcrAsk>>,
}

/// What a read waiting for the host's answer fails with (never seen in a finished reading).
pub const ASK_WAITING: &str = "waiting for OCR";

impl<'a> AskOcr<'a> {
    pub fn new(answers: &'a HashMap<String, Vec<TessWord>>, failed: Option<String>) -> AskOcr<'a> {
        AskOcr { answers, failed, asked: std::cell::RefCell::new(vec![]) }
    }

    /// What this round asked for (each picture once).
    pub fn asked(self) -> Vec<OcrAsk> {
        self.asked.into_inner()
    }

    fn many(&self, pics: &[Gray], psm: &'static str) -> Result<Vec<Vec<TessWord>>, String> {
        let keys: Vec<String> = pics.iter().map(|p| ask_key(psm, p)).collect();
        if keys.iter().all(|k| self.answers.contains_key(k)) {
            return Ok(keys.iter().map(|k| self.answers[k].clone()).collect());
        }
        if let Some(f) = &self.failed {
            return Err(f.clone());
        }
        let mut asked = self.asked.borrow_mut();
        for (k, p) in keys.into_iter().zip(pics) {
            if !self.answers.contains_key(&k) && !asked.iter().any(|a| a.key == k) {
                asked.push(OcrAsk { key: k, psm, pic: p.clone() });
            }
        }
        Err(ASK_WAITING.into())
    }
}

impl Ocr for AskOcr<'_> {
    fn read(&self, pic: &Gray) -> Result<Vec<TessWord>, String> {
        self.many(std::slice::from_ref(pic), "11").map(|mut v| v.pop().unwrap_or_default())
    }
    fn read_all(&self, pics: &[Gray]) -> Result<Vec<Vec<TessWord>>, String> {
        self.many(pics, "11")
    }
    fn read_lines(&self, pics: &[Gray]) -> Result<Vec<Vec<TessWord>>, String> {
        self.many(pics, "7")
    }
}

/// Tesseract run as its own program (sparse text: page segmentation 11), its words from its TSV.
pub struct Tesseract {
    pub exe: PathBuf,
    pub tessdata: Option<PathBuf>,
}

impl Tesseract {
    /// The Tesseract AlmostTakeoff ships beside itself, else ALMOSTTAKEOFF_TESSERACT (with the tessdata folder beside it,
    /// when there is one), else `tesseract` on the PATH, when it runs.
    pub fn find() -> Option<Tesseract> {
        let exe_name = if cfg!(windows) { "tesseract.exe" } else { "tesseract" };
        let mut tries: Vec<(PathBuf, Option<PathBuf>)> = vec![];
        if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)) {
            let t = dir.join("tesseract");
            tries.push((t.join(exe_name), Some(t.join("tessdata")).filter(|d| d.is_dir())));
        }
        if let Some(p) = std::env::var_os("ALMOSTTAKEOFF_TESSERACT") {
            let exe = PathBuf::from(p);
            let data = exe.parent().map(|d| d.join("tessdata")).filter(|d| d.is_dir());
            tries.push((exe, data));
        }
        tries.push((PathBuf::from(exe_name), None));
        tries.into_iter().map(|(exe, tessdata)| Tesseract { exe, tessdata }).find(|t| Command::new(&t.exe).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()))
    }
}

/// Tesseract's TSV: its words (level 5) with their boxes and how sure it was.
pub fn parse_tsv(tsv: &str) -> Vec<TessWord> {
    let mut out = vec![];
    for line in tsv.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 12 || f[0] != "5" {
            continue;
        }
        let n = |i: usize| f[i].trim().parse::<f64>().unwrap_or(0.0);
        let text = f[11..].join("\t").trim().to_string();
        if text.is_empty() {
            continue;
        }
        out.push(TessWord { text, conf: n(10), bbox: [n(6), n(7), n(6) + n(8), n(7) + n(9)] });
    }
    out
}

/// Tesseract's TSV of several pictures read in one run (a list of files): each picture's words, by its page_num.
pub fn parse_tsv_pages(tsv: &str, n: usize) -> Vec<Vec<TessWord>> {
    let mut out = vec![vec![]; n];
    for line in tsv.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 12 || f[0] != "5" {
            continue;
        }
        let page = f[1].trim().parse::<usize>().unwrap_or(0);
        if page == 0 || page > n {
            continue;
        }
        out[page - 1].extend(parse_tsv(&format!("h\n{line}")));
    }
    out
}

/// A folder of its own for one run's pictures, gone when dropped.
struct RunDir(PathBuf);
impl Drop for RunDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Tesseract {
    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.exe);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(d) = &self.tessdata {
            cmd.arg("--tessdata-dir").arg(d);
        }
        cmd
    }
    /// One picture through standard input.
    fn run_one(&self, pic: &Gray, psm: &str) -> Result<Vec<TessWord>, String> {
        let mut cmd = self.command();
        cmd.args(["stdin", "stdout", "-l", "eng", "--psm", psm, "tsv"]);
        let mut child = cmd.spawn().map_err(|e| format!("Tesseract did not start: {e}"))?;
        let data = pic.pgm();
        let mut stdin = child.stdin.take().ok_or("Tesseract took no input")?;
        let writer = std::thread::spawn(move || stdin.write_all(&data));
        let out = child.wait_with_output().map_err(|e| format!("Tesseract did not answer: {e}"))?;
        let _ = writer.join();
        if !out.status.success() {
            return Err(format!("Tesseract could not read the picture: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        Ok(parse_tsv(&String::from_utf8_lossy(&out.stdout)))
    }
    /// Several pictures in one run: written to a folder of their own and handed over as a list (Tesseract loads its
    /// model once for them all).
    fn run_list(&self, pics: &[Gray], psm: &str) -> Result<Vec<Vec<TessWord>>, String> {
        static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = RunDir(std::env::temp_dir().join(format!("almosttakeoff-ocr-{}-{}", std::process::id(), RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
        std::fs::create_dir_all(&dir.0).map_err(|e| format!("no folder for OCR's pictures: {e}"))?;
        let mut list = String::new();
        for (i, p) in pics.iter().enumerate() {
            let f = dir.0.join(format!("{i}.pgm"));
            std::fs::write(&f, p.pgm()).map_err(|e| format!("OCR's picture not written: {e}"))?;
            list.push_str(&f.to_string_lossy());
            list.push('\n');
        }
        let lf = dir.0.join("list.txt");
        std::fs::write(&lf, list).map_err(|e| format!("OCR's list not written: {e}"))?;
        let mut cmd = self.command();
        cmd.arg(&lf).args(["stdout", "-l", "eng", "--psm", psm, "tsv"]).stdin(Stdio::null());
        let out = cmd.output().map_err(|e| format!("Tesseract did not start: {e}"))?;
        if !out.status.success() {
            return Err(format!("Tesseract could not read the pictures: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        Ok(parse_tsv_pages(&String::from_utf8_lossy(&out.stdout), pics.len()))
    }
    /// Pictures shared out among a few Tesseract runs at once (one per core, at most four), each run reading its share
    /// as a list.
    fn run_many(&self, pics: &[Gray], psm: &str) -> Result<Vec<Vec<TessWord>>, String> {
        match pics.len() {
            0 => return Ok(vec![]),
            1 => return Ok(vec![self.run_one(&pics[0], psm)?]),
            _ => {}
        }
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 4).min(pics.len());
        let per = pics.len().div_ceil(n);
        let parts: Vec<Result<Vec<Vec<TessWord>>, String>> = std::thread::scope(|sc| {
            let hs: Vec<_> = pics.chunks(per).map(|c| sc.spawn(move || if c.len() == 1 { self.run_one(&c[0], psm).map(|w| vec![w]) } else { self.run_list(c, psm) })).collect();
            hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("an OCR run stopped".into()))).collect()
        });
        let mut out = vec![];
        for p in parts {
            out.extend(p?);
        }
        Ok(out)
    }
}

impl Ocr for Tesseract {
    fn read(&self, pic: &Gray) -> Result<Vec<TessWord>, String> {
        self.run_one(pic, "11")
    }
    fn read_all(&self, pics: &[Gray]) -> Result<Vec<Vec<TessWord>>, String> {
        self.run_many(pics, "11")
    }
    fn read_lines(&self, pics: &[Gray]) -> Result<Vec<Vec<TessWord>>, String> {
        self.run_many(pics, "7")
    }
}

/// Text drawn as strokes: (letters standing in rows of three or more alike in height and different in shape, marks).
pub fn stroke_text(pg: &Pg) -> (usize, usize) {
    let s = &pg.segs;
    let idx: Vec<usize> = (0..s.len()).filter(|&i| { let l = (s[i].x2 - s[i].x1).jhypot(s[i].y2 - s[i].y1); l > 0.05 && l < 12.0 }).collect();
    if idx.len() < 300 {
        return (0, 0);
    }
    let mut parent: Vec<usize> = (0..idx.len()).collect();
    fn find(p: &mut [usize], mut k: usize) -> usize {
        while p[k] != k {
            p[k] = p[p[k]];
            k = p[k];
        }
        k
    }
    let mut at: HashMap<(i64, i64), usize> = HashMap::new();
    let r4 = |v: f64| (v * 4.0 + 0.5).floor() as i64;
    for (k, &i) in idx.iter().enumerate() {
        for (x, y) in [(s[i].x1, s[i].y1), (s[i].x2, s[i].y2)] {
            match at.get(&(r4(x), r4(y))) {
                None => {
                    at.insert((r4(x), r4(y)), k);
                }
                Some(&o) => {
                    let (a, b) = (find(&mut parent, k), find(&mut parent, o));
                    if a != b {
                        parent[a] = b;
                    }
                }
            }
        }
    }
    let mut comps: HashMap<usize, [f64; 5]> = HashMap::new();
    let mut order = vec![];
    for (k, &i) in idx.iter().enumerate() {
        let r = find(&mut parent, k);
        let g = &s[i];
        let c = comps.entry(r).or_insert_with(|| {
            order.push(r);
            [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, 0.0]
        });
        c[0] = c[0].min(g.x1.min(g.x2));
        c[2] = c[2].max(g.x1.max(g.x2));
        c[1] = c[1].min(g.y1.min(g.y2));
        c[3] = c[3].max(g.y1.max(g.y2));
        c[4] += 1.0;
    }
    let marks: Vec<[f64; 5]> = order.iter().map(|r| comps[r]).filter(|c| c[4] <= 30.0).collect();
    let shape = |b: &[f64; 5]| (b[4] as i64, (((b[2] - b[0]) / (b[3] - b[1]).max(0.1)) * 3.0 + 0.5).floor() as i64);
    let rows = |boxes: Vec<[f64; 5]>| {
        let mut l: Vec<[f64; 5]> = boxes.into_iter().filter(|b| { let (h, w) = (b[3] - b[1], b[2] - b[0]); (3.0..=30.0).contains(&h) && w <= 1.6 * h + 1.0 }).collect();
        l.sort_by(|a, b| a[1].total_cmp(&b[1]));
        let mut count = 0;
        let mut i = 0;
        while i < l.len() {
            let mut j = i;
            while j < l.len() && l[j][1] - l[i][1] <= 0.6 {
                j += 1;
            }
            let mut line: Vec<[f64; 5]> = l[i..j].to_vec();
            line.sort_by(|a, b| (a[3] - a[1]).total_cmp(&(b[3] - b[1])));
            let mut p = 0;
            while p < line.len() {
                let mut q = p;
                let h0 = line[p][3] - line[p][1];
                while q < line.len() && line[q][3] - line[q][1] <= 1.15 * h0 {
                    q += 1;
                }
                let mut run: Vec<[f64; 5]> = line[p..q].to_vec();
                run.sort_by(|a, b| a[0].total_cmp(&b[0]));
                let (mut n, mut kinds) = (1, vec![shape(&run[0])]);
                for k in 1..=run.len() {
                    let gap = if k < run.len() { run[k][0] - run[k - 1][2] } else { f64::INFINITY };
                    if gap <= 1.5 * h0 && gap >= -0.3 * h0 {
                        n += 1;
                        let sh = shape(&run[k]);
                        if !kinds.contains(&sh) {
                            kinds.push(sh);
                        }
                    } else {
                        if n >= 3 && kinds.len() >= 3 {
                            count += n;
                        }
                        n = 1;
                        kinds = if k < run.len() { vec![shape(&run[k])] } else { vec![] };
                    }
                }
                p = q;
            }
            i = j;
        }
        count
    };
    let across = rows(marks.clone());
    let up = rows(marks.iter().map(|c| [c[1], -c[2], c[3], -c[0], c[4]]).collect());
    (across + up, marks.len())
}

/// Whether a page's text needs OCR, and why: 'scan' or 'lines' (None: its text reads, or a kind not read here).
pub fn needs_ocr(pg: &Pg) -> Option<&'static str> {
    let v = pg.view;
    let (w, h) = ((v[2] - v[0]).max(1e-9), (v[3] - v[1]).max(1e-9));
    let readable = pg.glyphs.iter().filter(|g| !g.ch.is_empty() && g.ch != "\u{fffd}" && !g.ch.trim().is_empty()).count();
    let img: f64 = pg.images.iter().map(|b| (b.x1.min(v[2]) - b.x0.max(v[0])).max(0.0) * (b.y1.min(v[3]) - b.y0.max(v[1])).max(0.0)).sum();
    if img >= 0.5 * w * h && readable < 50 {
        return Some("scan");
    }
    if readable < 200 && pg.segs.iter().filter(|s| (s.x2 - s.x1).jhypot(s.y2 - s.y1) < 6.0).count() > 5000 {
        return Some("lines");
    }
    let (letters, _) = stroke_text(pg);
    if letters >= 300 && letters as f64 >= 0.5 * readable as f64 {
        return Some("lines");
    }
    None
}

/// Pixels per point for a page w x h points: about 200 dots an inch, at most 6000 pixels a side and 24 million in all.
pub fn ocr_scale(w: f64, h: f64) -> f64 {
    (DPI / 72.0).min(MAX_SIDE / w.max(h).max(1.0)).min((MAX_PIXELS / (w * h).max(1.0)).sqrt())
}

/// A tile of a big picture, with the core it alone answers for.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
    pub core: [usize; 4],
}

/// A picture cut into tiles about `tile` pixels a side, each overlapping its neighbours by `overlap`.
pub fn ocr_tiles(w: usize, h: usize, tile: usize, overlap: usize) -> Vec<Tile> {
    let r = |v: f64| (v + 0.5).floor() as usize;
    let nx = r(w as f64 / tile as f64).max(1);
    let ny = r(h as f64 / tile as f64).max(1);
    let xs: Vec<usize> = (0..=nx).map(|i| r((i * w) as f64 / nx as f64)).collect();
    let ys: Vec<usize> = (0..=ny).map(|j| r((j * h) as f64 / ny as f64)).collect();
    let mut out = vec![];
    for j in 0..ny {
        for i in 0..nx {
            let core = [xs[i], ys[j], xs[i + 1], ys[j + 1]];
            out.push(Tile { x0: core[0].saturating_sub(overlap), y0: core[1].saturating_sub(overlap), x1: (core[2] + overlap).min(w), y1: (core[3] + overlap).min(h), core });
        }
    }
    out
}

/// A tile's words (in the tile's own pixels) whose middle lies in its core.
pub fn core_words(words: Vec<TessWord>, t: &Tile) -> Vec<TessWord> {
    let c = [(t.core[0] - t.x0) as f64, (t.core[1] - t.y0) as f64, (t.core[2] - t.x0) as f64, (t.core[3] - t.y0) as f64];
    words.into_iter().filter(|w| { let (mx, my) = ((w.bbox[0] + w.bbox[2]) / 2.0, (w.bbox[1] + w.bbox[3]) / 2.0); mx >= c[0] && mx < c[2] && my >= c[1] && my < c[3] }).collect()
}

/// A word's box in a picture turned q quarters clockwise, back in the picture before it was turned (w x h).
pub fn unturn_box(b: [f64; 4], q: u8, w: f64, h: f64) -> [f64; 4] {
    match q {
        1 => [b[1], h - b[2], b[3], h - b[0]],
        2 => [w - b[2], h - b[3], w - b[0], h - b[1]],
        3 => [w - b[3], b[0], w - b[1], b[2]],
        _ => b,
    }
}

fn alnum(t: &str) -> usize {
    t.chars().filter(|c| c.is_ascii_alphanumeric()).count()
}

/// Tesseract's words -> page points: scale pixels per point, view the page's box, q the quarter turns the picture was
/// turned (img_w x img_h before turning), at the tile's corner in the (turned) picture. Words with no letter or digit
/// are left out unless sure marks ("=", "-").
pub fn words_from_tess(words: &[TessWord], scale: f64, view: [f64; 4], img_w: f64, img_h: f64, q: u8, at: [f64; 2]) -> Vec<OcrWord> {
    let out = words.iter().filter_map(|w| page_word(w, unturn_box([w.bbox[0] + at[0], w.bbox[1] + at[1], w.bbox[2] + at[0], w.bbox[3] + at[1]], q, img_w, img_h), scale, view, q)).collect();
    trim_swallowing(out)
}

/// A word Tesseract read at quarter turn q, at px in the page's picture (pixels, y down) -> page points; None for a word
/// with no letter or digit unless a sure mark ("=", "-").
fn page_word(w: &TessWord, px: [f64; 4], scale: f64, view: [f64; 4], q: u8) -> Option<OcrWord> {
    let [dx, dy] = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]][q as usize % 4];
    let t = w.text.trim();
    let conf = w.conf.clamp(0.0, 100.0);
    let mark_ok = conf >= 60.0 && (1..=2).contains(&t.chars().count()) && t.chars().all(|c| "-=/:'\".".contains(c));
    if t.is_empty() || (alnum(t) == 0 && !mark_ok) {
        return None;
    }
    Some(OcrWord { t: t.to_string(), conf, x0: view[0] + px[0] / scale, x1: view[0] + px[2] / scale, y0: view[3] - px[3] / scale, y1: view[3] - px[1] / scale, dx, dy, ..Default::default() })
}

/// A line's first word boxed over the whole line ends where the next word of its line starts.
pub fn trim_swallowing(words: Vec<OcrWord>) -> Vec<OcrWord> {
    let up = |w: &OcrWord| w.dy != 0.0;
    words
        .iter()
        .map(|w| {
            let (a0, a1, c0, c1) = if up(w) { (w.y0, w.y1, w.x0, w.x1) } else { (w.x0, w.x1, w.y0, w.y1) };
            let mut cut = f64::INFINITY;
            for o in &words {
                if std::ptr::eq(o, w) || o.dy != w.dy {
                    continue;
                }
                let (b0, b1, m) = if up(w) { (o.y0, o.y1, (o.x0 + o.x1) / 2.0) } else { (o.x0, o.x1, (o.y0 + o.y1) / 2.0) };
                if b0 > a0 + 0.5 && b0 < a1 && b1 <= a1 + 1.0 && m > c0 && m < c1 {
                    cut = cut.min(b0);
                }
            }
            if !cut.is_finite() {
                return w.clone();
            }
            let end = (a0 + 0.5).max(cut - 0.5);
            let mut o = w.clone();
            if up(w) {
                o.y1 = end;
            } else {
                o.x1 = end;
            }
            o
        })
        .collect()
}

fn area(a: &OcrWord) -> f64 {
    (a.x1 - a.x0).max(0.0) * (a.y1 - a.y0).max(0.0)
}
fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    let w = a[2].min(b[2]) - a[0].max(b[0]);
    let h = a[3].min(b[3]) - a[1].max(b[1]);
    w > 0.0 && h > 0.0 && w * h > ((a[2] - a[0]) * (a[3] - a[1])).min((b[2] - b[0]) * (b[3] - b[1])) / 3.0
}
fn bx(w: &OcrWord) -> [f64; 4] {
    [w.x0, w.y0, w.x1, w.y1]
}

/// One reading per place: the surer of two words on one spot stays; a piece of a credible bigger word is none.
pub fn dedupe_words(words: &[OcrWord]) -> Vec<OcrWord> {
    let inside = |a: &OcrWord, b: &OcrWord| {
        let w = a.x1.min(b.x1) - a.x0.max(b.x0);
        let h = a.y1.min(b.y1) - a.y0.max(b.y0);
        w > 0.0 && h > 0.0 && w * h >= 0.7 * area(a)
    };
    let piece = |w: &OcrWord| words.iter().any(|o| !std::ptr::eq(o, w) && o.conf >= if (o.dy == 0.0) != (w.dy == 0.0) { 60.0 } else { OCR_SURE } && alnum(&o.t) > alnum(&w.t) && area(o) >= 2.0 * area(w) && inside(w, o));
    let mut sorted: Vec<&OcrWord> = words.iter().filter(|w| !piece(w)).collect();
    sorted.sort_by(|a, b| b.conf.total_cmp(&a.conf));
    let mut kept: Vec<OcrWord> = vec![];
    for w in sorted {
        if !kept.iter().any(|k| overlaps(bx(k), bx(w))) {
            kept.push(w.clone());
        }
    }
    kept
}

/// The strokes of the words OCR is sure of are text, not drawing: marked so the plan readers leave them out. -> how many
pub fn mark_text_strokes(pg: &mut Pg, words: &[OcrWord]) -> usize {
    let mut boxes: Vec<([f64; 4], f64)> = vec![];
    for w in words {
        let a = alnum(&w.t);
        if a == 0 || !(w.conf >= OCR_SURE || (w.conf >= 60.0 && a >= 2)) {
            continue;
        }
        let hgt = if w.dy != 0.0 { w.x1 - w.x0 } else { w.y1 - w.y0 };
        if !(hgt > 0.0) {
            continue;
        }
        let pad = 0.15 * hgt;
        boxes.push(([w.x0 - pad, w.y0 - pad, w.x1 + pad, w.y1 + pad], 1.2 * hgt));
    }
    let mut n = 0;
    for s in pg.segs.iter_mut() {
        let len = (s.x2 - s.x1).jhypot(s.y2 - s.y1);
        let inb = |b: &[f64; 4], x: f64, y: f64| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3];
        if boxes.iter().any(|(b, max)| len <= *max && inb(b, s.x1, s.y1) && inb(b, s.x2, s.y2)) {
            s.ocr_text = true;
            n += 1;
        }
    }
    n
}

/// Glyphs for OCR words (each letter its share of the word along its baseline), a word over text the page's own glyphs
/// read left out.
pub fn ocr_glyphs(words: &[OcrWord], glyphs: &[Glyph]) -> Vec<Glyph> {
    let own: Vec<[f64; 4]> = glyphs
        .iter()
        .filter(|g| !g.ch.is_empty() && g.ch != "\u{fffd}" && !g.ch.trim().is_empty() && g.size > 0.0)
        .map(|g| {
            let s = g.size;
            let adv = if g.adv != 0.0 { g.adv } else { s * 0.5 };
            [g.x.min(g.x + g.dx * adv) - g.dy.abs() * s, g.y.min(g.y + g.dy * adv) - s * 0.2, g.x.max(g.x + g.dx * adv) + g.dy.abs() * s * 0.2, g.y.max(g.y + g.dy * adv) + s * ASC]
        })
        .collect();
    struct P<'a> {
        w: &'a OcrWord,
        along: f64,
        size: f64,
        base: f64,
        a0: f64,
        a1: f64,
        mark: bool,
    }
    let mut placed: Vec<P> = vec![];
    for w in words {
        if own.iter().any(|o| overlaps(*o, bx(w))) {
            continue;
        }
        let up = w.dy != 0.0;
        let (along, across) = if up { (w.y1 - w.y0, w.x1 - w.x0) } else { (w.x1 - w.x0, w.y1 - w.y0) };
        if !(along > 0.0) || !(across > 0.0) {
            continue;
        }
        let desc = w.t.chars().any(|c| "gjpqy,;".contains(c));
        let size = across / (ASC + if desc { DESC } else { 0.0 });
        let base = if up { w.x1 - if desc { DESC * size } else { 0.0 } } else { w.y0 + if desc { DESC * size } else { 0.0 } };
        let mark = alnum(&w.t) == 0 || ["x", "X", "×"].contains(&w.t.as_str());
        placed.push(P { w, along, size, base, a0: if up { w.y0 } else { w.x0 }, a1: if up { w.y1 } else { w.x1 }, mark });
    }
    for i in 0..placed.len() {
        if !placed[i].mark {
            continue;
        }
        let p = &placed[i];
        let up = p.w.dy != 0.0;
        let mid = if up { (p.w.x0 + p.w.x1) / 2.0 } else { (p.w.y0 + p.w.y1) / 2.0 };
        let mut best: Option<usize> = None;
        let mut bd = f64::INFINITY;
        for (j, q) in placed.iter().enumerate() {
            if j == i || q.mark || q.w.dy != p.w.dy {
                continue;
            }
            let (lo, hi) = if up { (q.base - q.size * ASC, q.base) } else { (q.base, q.base + q.size * ASC) };
            if mid < lo - 0.2 * q.size || mid > hi + 0.2 * q.size {
                continue;
            }
            let gap = (q.a0 - p.a1).max(p.a0 - q.a1).max(0.0);
            if gap < 3.0 * q.size && gap < bd {
                bd = gap;
                best = Some(j);
            }
        }
        if let Some(j) = best {
            let (s, b) = (placed[j].size, placed[j].base);
            placed[i].size = s;
            placed[i].base = b;
        }
    }
    let mut out = vec![];
    for p in &placed {
        let w = p.w;
        let chars: Vec<char> = w.t.chars().collect();
        let adv = p.along / chars.len() as f64;
        for (i, ch) in chars.iter().enumerate() {
            let up = w.dy != 0.0;
            let (x, y) = if up { (p.base, w.y0 + i as f64 * adv) } else { (w.x0 + i as f64 * adv, p.base) };
            out.push(Glyph { c: Some(json!(0)), f: "OCR".into(), u: ch.to_string(), ch: ch.to_string(), x, y, dx: w.dx, dy: w.dy, size: p.size, adv, sp: false, ocr: Some(w.conf), ..Default::default() });
        }
    }
    out
}

/// A picture of the page as OCR reads it: its strokes and curves, and the dark pixels of its pictures (a scan), drawn
/// at `scale` pixels a point (x right, y down from the page's top).
pub fn draw_page(pg: &Pg, scale: f64, pictures: &[([f64; 6], usize, usize, Vec<u8>)]) -> Gray {
    let v = pg.view;
    let (w, h) = (((v[2] - v[0]) * scale).round().max(1.0) as usize, ((v[3] - v[1]) * scale).round().max(1.0) as usize);
    let mut g = Gray::new(w, h);
    for (m, iw, ih, dark) in pictures {
        // each page pixel looks up the picture's pixel under it (the picture's unit square onto the page: m)
        let det = m[0] * m[3] - m[1] * m[2];
        if det.abs() < 1e-12 || *iw == 0 || *ih == 0 {
            continue;
        }
        let inv = [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det];
        let corners = [[m[4], m[5]], [m[0] + m[4], m[1] + m[5]], [m[2] + m[4], m[3] + m[5]], [m[0] + m[2] + m[4], m[1] + m[3] + m[5]]];
        let (px0, px1) = (corners.iter().map(|c| c[0]).fold(f64::INFINITY, f64::min), corners.iter().map(|c| c[0]).fold(f64::NEG_INFINITY, f64::max));
        let (py0, py1) = (corners.iter().map(|c| c[1]).fold(f64::INFINITY, f64::min), corners.iter().map(|c| c[1]).fold(f64::NEG_INFINITY, f64::max));
        let (cx0, cx1) = ((((px0 - v[0]) * scale).floor().max(0.0)) as usize, (((px1 - v[0]) * scale).ceil().min(w as f64)) as usize);
        let (cy0, cy1) = ((((v[3] - py1) * scale).floor().max(0.0)) as usize, (((v[3] - py0) * scale).ceil().min(h as f64)) as usize);
        for y in cy0..cy1 {
            for x in cx0..cx1 {
                let (pxp, pyp) = (v[0] + (x as f64 + 0.5) / scale - m[4], v[3] - (y as f64 + 0.5) / scale - m[5]);
                let (u, vv) = (inv[0] * pxp + inv[2] * pyp, inv[1] * pxp + inv[3] * pyp);
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&vv) {
                    continue;
                }
                let (ix, iy) = ((u * *iw as f64) as usize, ((1.0 - vv) * *ih as f64) as usize);
                if dark.get(iy.min(ih - 1) * iw + ix.min(iw - 1)).is_some_and(|d| *d != 0) {
                    g.px[y * w + x] = 0;
                }
            }
        }
    }
    let to = |x: f64, y: f64| [(x - v[0]) * scale, (v[3] - y) * scale];
    let r = ((scale * 0.35).round() as i64).clamp(0, 2);
    for s in &pg.segs {
        g.line(to(s.x1, s.y1), to(s.x2, s.y2), r);
    }
    for c in &pg.curves {
        let q = c.q;
        let mut prev = to(q[0], q[1]);
        for i in 1..=8 {
            let t = i as f64 / 8.0;
            let u = 1.0 - t;
            let x = u * u * u * q[0] + 3.0 * u * u * t * q[2] + 3.0 * u * t * t * q[4] + t * t * t * q[6];
            let y = u * u * u * q[1] + 3.0 * u * u * t * q[3] + 3.0 * u * t * t * q[5] + t * t * t * q[7];
            let p = to(x, y);
            g.line(prev, p, r);
            prev = p;
        }
    }
    g
}

// ── a table's cells read on their own (as the JS engine reads them): the page-wide reading
// joins tight cells across their rule and lands a cell's text in its neighbour; a cell read on its own reads it right ──

/// How sure a word is at most when its box is far wider than its letters.
pub const LOST_CONF: f64 = 40.0;
/// A unit's tag read unsure in a table (its shape its own evidence) is kept down to this.
pub const OCR_TAG_FLOOR: f64 = 20.0;
/// How many times as big a cell read unsure is read again.
const CELL_AGAIN: [usize; 2] = [2, 3];
/// Half the side of the square read inside a ring, in radii.
const RING_INSIDE: f64 = 0.62;
/// At most this many places read on their own a page.
const MAX_PLACES: usize = 1500;

static TAG_SHAPE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^[A-Z]{2,6}-\d{1,3}[A-Z]?$").unwrap());

/// The quarter turn a word was read at: 0 as it lies, 1 up, 2 upside down, 3 down.
pub fn quarter_of(w: &OcrWord) -> u8 {
    if w.dy > 0.5 {
        1
    } else if w.dx < -0.5 {
        2
    } else if w.dy < -0.5 {
        3
    } else {
        0
    }
}

/// Words whose box is much longer than their letters can be ("24" over the whole of "24 x 24") are `lost` and unsure.
pub fn mark_lost_tokens(words: Vec<OcrWord>) -> Vec<OcrWord> {
    words
        .into_iter()
        .map(|mut w| {
            let up = w.dy != 0.0;
            let (along, across) = if up { (w.y1 - w.y0, w.x1 - w.x0) } else { (w.x1 - w.x0, w.y1 - w.y0) };
            let n = w.t.chars().count() as f64;
            if across > 0.0 && along > 1.6 * n * 0.75 * across + across {
                w.conf = w.conf.min(LOST_CONF);
                w.lost = true;
            }
            w
        })
        .collect()
}

fn touches(a: &OcrWord, b: &OcrWord) -> bool {
    a.x1.min(b.x1) > a.x0.max(b.x0) && a.y1.min(b.y1) > a.y0.max(b.y0)
}

/// What OCR leaves unsure: the kept words under OCR_SURE, and each lost word no sure word of the second reading covers.
pub fn unsure_words(kept: &[OcrWord], lost: &[OcrWord], second: &[OcrWord]) -> Vec<OcrWord> {
    let mut out: Vec<OcrWord> = kept.iter().filter(|w| w.conf < OCR_SURE).cloned().collect();
    for l in lost {
        if out.contains(l) {
            continue;
        }
        let up = l.dy != 0.0;
        if second.iter().any(|w| w.conf >= OCR_SURE && touches(w, l) && w.x0 <= l.x0 + 2.0 && w.x1 >= l.x0) {
            let cover: Vec<&OcrWord> = second.iter().filter(|w| w.conf >= OCR_SURE && touches(w, l)).collect();
            let lo = cover.iter().map(|w| if up { w.y0 } else { w.x0 }).fold(f64::INFINITY, f64::min);
            let hi = cover.iter().map(|w| if up { w.y1 } else { w.x1 }).fold(f64::NEG_INFINITY, f64::max);
            if lo <= if up { l.y0 } else { l.x0 } + 3.0 && hi >= if up { l.y1 } else { l.x1 } - 3.0 {
                continue;
            }
        }
        out.push(l.clone());
    }
    out
}

/// A table to cut words in: two rows and two columns at least, 36 points wide and 16 tall, rows and columns 6 points on
/// average (a letter's strokes are no table).
pub fn is_table(t: &Table) -> bool {
    t.n_rows >= 2 && t.n_cols >= 2 && t.x1 - t.x0 >= 36.0 && t.y1 - t.y0 >= 16.0 && (t.x1 - t.x0) / t.n_cols as f64 >= 6.0 && (t.y1 - t.y0) / t.n_rows as f64 >= 6.0
}

/// The cell (its index in the table's cells) holding a point.
pub fn cell_at(t: &Table, x: f64, y: f64) -> Option<usize> {
    if x < t.x0 || x > t.x1 || y < t.y0 || y > t.y1 {
        return None;
    }
    let mut c = 0;
    while c + 1 < t.n_cols && t.col_x.get(c + 1).is_some_and(|v| x > *v) {
        c += 1;
    }
    let mut r = 0;
    while r + 1 < t.n_rows && t.row_y.get(r + 1).is_some_and(|v| y < *v) {
        r += 1;
    }
    let i = *t.grid.get(r)?.get(c)?;
    (i >= 0).then_some(i as usize)
}

/// A table's cell: (the table's index, the cell's index).
pub type CellKey = (usize, usize);

fn clip_to_cell(w: OcrWord, t: &Table) -> OcrWord {
    let Some(ci) = cell_at(t, (w.x0 + w.x1) / 2.0, (w.y0 + w.y1) / 2.0) else { return w };
    let c = &t.cells[ci];
    let adv = (w.x1 - w.x0) / w.t.chars().count().max(1) as f64;
    let x0 = if w.x0 < c.x0 && c.x0 - w.x0 < adv { c.x0 + 0.2 } else { w.x0 };
    let x1 = if w.x1 > c.x1 && w.x1 - c.x1 < adv { c.x1 - 0.2 } else { w.x1 };
    OcrWord { x0, x1, ..w }
}

/// A table's words as its cells hold them: a word read across a rule between two cells is cut there, a "|" (a rule
/// read as a letter) dropped. -> (the words, the cells a cut word touched).
pub fn cut_at_rules(words: Vec<OcrWord>, tables: &[Table]) -> (Vec<OcrWord>, Vec<CellKey>) {
    let mut out = vec![];
    let mut touched: Vec<CellKey> = vec![];
    for w in words {
        let my = (w.y0 + w.y1) / 2.0;
        let tb = if w.dx == 1.0 && w.dy == 0.0 { tables.iter().enumerate().find(|(_, t)| is_table(t) && my > t.y0 && my < t.y1 && w.x1 > t.x0 && w.x0 < t.x1) } else { None };
        let Some((ti, t)) = tb else {
            out.push(w);
            continue;
        };
        let chars: Vec<char> = w.t.chars().collect();
        let adv = (w.x1 - w.x0) / chars.len().max(1) as f64;
        let mut cuts: Vec<usize> = vec![];
        let mut drop: Vec<usize> = vec![];
        for (i, ch) in chars.iter().enumerate() {
            if *ch == '|' {
                drop.push(i);
                cuts.push(i);
                cuts.push(i + 1);
            }
        }
        for xr in t.col_x.iter().filter(|x| **x > w.x0 + 0.5 * adv && **x < w.x1 - 0.5 * adv) {
            let k = (xr - w.x0) / adv;
            if !drop.iter().any(|i| (*i as f64 + 0.5 - k).abs() <= 1.5) {
                cuts.push((k + 0.5).floor() as usize);
            }
        }
        if cuts.is_empty() {
            out.push(clip_to_cell(w, t));
            continue;
        }
        let mut bounds: Vec<usize> = cuts.into_iter().filter(|c| *c > 0 && *c < chars.len()).collect();
        bounds.sort();
        bounds.dedup();
        bounds.insert(0, 0);
        bounds.push(chars.len());
        for j in 0..bounds.len() - 1 {
            let idx: Vec<usize> = (bounds[j]..bounds[j + 1]).filter(|i| !drop.contains(i)).collect();
            let t_: String = idx.iter().map(|i| chars[*i]).collect();
            let mark = t_.chars().count() <= 2 && t_.chars().all(|c| "-=/:'\".".contains(c));
            if idx.is_empty() || (alnum(&t_) == 0 && !mark) {
                continue;
            }
            let piece = OcrWord { t: t_, x0: w.x0 + idx[0] as f64 * adv, x1: w.x0 + (idx[idx.len() - 1] + 1) as f64 * adv, cut: true, ..w.clone() };
            if let Some(ci) = cell_at(t, (piece.x0 + piece.x1) / 2.0, my) {
                if !touched.contains(&(ti, ci)) {
                    touched.push((ti, ci));
                }
            }
            out.push(piece);
        }
    }
    (out, touched)
}

/// A place read on its own: its box in page points (with the quarter turn to read it at), the cell it is (if one), and
/// its index among the places read.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub b: [f64; 4],
    pub cell: Option<CellKey>,
    pub ri: usize,
}

fn line_cell(c: &almosttakeoff_schedules::grid::Cell) -> bool {
    let (w, h) = (c.x1 - c.x0, c.y1 - c.y0);
    (6.0..=40.0).contains(&h) && (6.0..=320.0).contains(&w)
}

/// The cells to read on their own: those a cut word touched, and those holding a word OCR was unsure of or that lost
/// tokens (cells too small or too big to hold a line of text left alone). -> (box 1 point inside the rules, cell).
pub fn cell_places(words: &[OcrWord], tables: &[Table], cut: &[CellKey]) -> Vec<([f64; 4], CellKey)> {
    let mut keys: Vec<CellKey> = cut.to_vec();
    for w in words {
        if !(w.conf < OCR_SURE || w.lost) || w.dy != 0.0 {
            continue;
        }
        for (ti, t) in tables.iter().enumerate().filter(|(_, t)| is_table(t)) {
            if let Some(ci) = cell_at(t, (w.x0 + w.x1) / 2.0, (w.y0 + w.y1) / 2.0) {
                if !keys.contains(&(ti, ci)) {
                    keys.push((ti, ci));
                }
            }
        }
    }
    keys.into_iter()
        .filter(|(ti, ci)| line_cell(&tables[*ti].cells[*ci]))
        .map(|(ti, ci)| {
            let c = &tables[ti].cells[ci];
            ([c.x0 + 1.0, c.y0 + 1.0, c.x1 - 1.0, c.y1 - 1.0], (ti, ci))
        })
        .collect()
}

/// Rings with something drawn inside (a letter in a circle): a path of four to eight curves alone, round, 8 to 40 points
/// across. -> (cx, cy, r)
pub fn rings_of(pg: &Pg) -> Vec<[f64; 3]> {
    let cv = &pg.curves;
    let bez = |q: &[f64; 8], t: f64| {
        let u = 1.0 - t;
        [u * u * u * q[0] + 3.0 * u * u * t * q[2] + 3.0 * u * t * t * q[4] + t * t * t * q[6], u * u * u * q[1] + 3.0 * u * u * t * q[3] + 3.0 * u * t * t * q[5] + t * t * t * q[7]]
    };
    let mut found = vec![];
    for (pi, p) in pg.paths.iter().enumerate() {
        if p.nc < 4 || p.nc > 8 || p.n != 0 || p.c0 + p.nc > cv.len() {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for c in &cv[p.c0..p.c0 + p.nc] {
            for j in (0..8).step_by(2) {
                x0 = x0.min(c.q[j]);
                x1 = x1.max(c.q[j]);
                y0 = y0.min(c.q[j + 1]);
                y1 = y1.max(c.q[j + 1]);
            }
        }
        let (w, h) = (x1 - x0, y1 - y0);
        if !(8.0..=40.0).contains(&w) || (w - h).abs() > 0.15 * w.max(h) {
            continue;
        }
        let (qa, qe) = (cv[p.c0].q, cv[p.c0 + p.nc - 1].q);
        if (qa[0] - qe[6]).jhypot(qa[1] - qe[7]) > 0.05 * w {
            continue;
        }
        let (cx, cy, r) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (w + h) / 4.0);
        let round = cv[p.c0..p.c0 + p.nc].iter().all(|c| [0.0, 0.5, 1.0].iter().all(|t| { let [x, y] = bez(&c.q, *t); ((x - cx).jhypot(y - cy) - r).abs() <= 0.1 * r }));
        if round {
            found.push((cx, cy, r, pi));
        }
    }
    found
        .into_iter()
        .filter(|&(cx, cy, r, pi)| {
            let k = RING_INSIDE * r;
            let inside = |x: f64, y: f64| (x - cx).abs() <= k && (y - cy).abs() <= k;
            pg.segs.iter().any(|s| inside(s.x1, s.y1) && inside(s.x2, s.y2)) || pg.glyphs.iter().any(|g| !g.ch.trim().is_empty() && inside(g.x, g.y)) || cv.iter().any(|c| c.p != pi && inside(c.q[0], c.q[1]) && inside(c.q[6], c.q[7]))
        })
        .map(|(cx, cy, r, _)| [cx, cy, r])
        .collect()
}

/// Places where a word is expected and the page-wide reading may have missed or misread it: every tag's diamond, every
/// word that lost tokens or a short one it was unsure of (read again turned the way it runs), and every empty table cell
/// (a ring's inside, where the cell holds one). -> (regions [x0, y0, x1, y1, q], the empty cells of real tables read:
/// (index among the regions, cell)).
pub fn ocr_regions(pg: &Pg, words: &[OcrWord], tables: &[Table]) -> (Vec<[f64; 5]>, Vec<(usize, [f64; 4], CellKey)>) {
    let has = |b: [f64; 4]| words.iter().any(|w| { let (cx, cy) = ((w.x0 + w.x1) / 2.0, (w.y0 + w.y1) / 2.0); cx > b[0] && cx < b[2] && cy > b[1] && cy < b[3] });
    let mut out: Vec<[f64; 5]> = vec![];
    let mut cells = vec![];
    // diamonds: four 45-degree sides, 4 to 20 points across, their corners shared
    let key = |x: f64, y: f64| ((x * 2.0).round() as i64, (y * 2.0).round() as i64);
    let mut ends = std::collections::HashSet::new();
    let mut diag = vec![];
    for s in &pg.segs {
        let (dx, dy) = (s.x2 - s.x1, s.y2 - s.y1);
        let r = dx.abs();
        if !(3.0..=20.0).contains(&r) || (dy.abs() - r).abs() > 0.3 {
            continue;
        }
        ends.insert(key(s.x1, s.y1));
        ends.insert(key(s.x2, s.y2));
        diag.push(s);
    }
    let mut seen = std::collections::HashSet::new();
    for s in diag {
        let (l, b) = if s.x1 < s.x2 { ([s.x1, s.y1], [s.x2, s.y2]) } else { ([s.x2, s.y2], [s.x1, s.y1]) };
        if b[1] >= l[1] {
            continue;
        }
        let r = b[0] - l[0];
        if !ends.contains(&key(l[0] + 2.0 * r, l[1])) || !ends.contains(&key(l[0] + r, l[1] + r)) {
            continue;
        }
        if !seen.insert(key(l[0] + r, l[1])) {
            continue;
        }
        out.push([l[0] + r * 0.3, l[1] - r * 0.7, l[0] + r * 1.7, l[1] + r * 0.7, 0.0]);
    }
    for w in words {
        if !w.lost && !(w.conf < OCR_SURE && w.t.chars().count() <= 6) || w.cut {
            continue;
        }
        let pad = ((w.x1 - w.x0).min(w.y1 - w.y0) * 0.4).max(1.0);
        out.push([w.x0 - pad, w.y0 - pad, w.x1 + pad, w.y1 + pad, quarter_of(w) as f64]);
    }
    let rings = if tables.is_empty() { vec![] } else { rings_of(pg) };
    for (ti, t) in tables.iter().enumerate() {
        for (ci, c) in t.cells.iter().enumerate() {
            if !c.text.is_empty() {
                continue;
            }
            let in_cell: Vec<&[f64; 3]> = rings.iter().filter(|g| g[0] - g[2] >= c.x0 - 1.0 && g[0] + g[2] <= c.x1 + 1.0 && g[1] - g[2] >= c.y0 - 1.0 && g[1] + g[2] <= c.y1 + 1.0).collect();
            if !in_cell.is_empty() {
                for g in in_cell {
                    let k = RING_INSIDE * g[2];
                    let b = [g[0] - k, g[1] - k, g[0] + k, g[1] + k];
                    if !has(b) {
                        out.push([b[0], b[1], b[2], b[3], 0.0]);
                    }
                }
                continue;
            }
            if !line_cell(c) {
                continue;
            }
            let b = [c.x0 + 1.0, c.y0 + 1.0, c.x1 - 1.0, c.y1 - 1.0];
            if !has(b) {
                out.push([b[0], b[1], b[2], b[3], 0.0]);
                if is_table(t) {
                    cells.push((out.len() - 1, b, (ti, ci)));
                }
            }
        }
    }
    out.truncate(MAX_PLACES);
    cells.retain(|c| c.0 < out.len());
    (out, cells)
}

fn mid_in(w: &OcrWord, b: [f64; 4]) -> bool {
    let (cx, cy) = ((w.x0 + w.x1) / 2.0, (w.y0 + w.y1) / 2.0);
    cx >= b[0] - 1.0 && cx <= b[2] + 1.0 && cy >= b[1] - 1.0 && cy <= b[3] + 1.0
}

/// The words a place read: those it says it read (their ri), or those whose middle is in it.
pub fn place_words<'a>(p: &Place, words: &'a [OcrWord]) -> Vec<&'a OcrWord> {
    words.iter().filter(|w| match w.ri { Some(ri) => ri == p.ri, None => mid_in(w, p.b) }).collect()
}

/// How sure a place's reading is: its least sure word (0 when it read nothing).
pub fn place_conf(ws: &[&OcrWord]) -> f64 {
    if ws.is_empty() { 0.0 } else { ws.iter().map(|w| w.conf).fold(f64::INFINITY, f64::min) }
}

/// In a cell read on its own its reading stands in place of the pieces of words cut at its rules; whole words stay
/// (to be weighed against the cell's reading). -> the page-wide words that stay
pub fn finest_in_cells(words: Vec<OcrWord>, places: &[Place], own: &[OcrWord]) -> Vec<OcrWord> {
    let read: Vec<&Place> = places.iter().filter(|p| place_words(p, own).iter().any(|w| alnum(&w.t) > 0)).collect();
    words.into_iter().filter(|w| !w.cut || !read.iter().any(|p| mid_in(w, p.b))).collect()
}

/// A word read in a place of its own as big as the place (the cell's ruling taken in) gets the page's usual letter
/// height, centred where it was.
pub fn fit_to_regions(words: Vec<OcrWord>, regions: &[[f64; 5]], others: &[OcrWord]) -> Vec<OcrWord> {
    let mut hs: Vec<f64> = others.iter().filter(|w| alnum(&w.t) > 0).map(|w| if w.dy != 0.0 { w.x1 - w.x0 } else { w.y1 - w.y0 }).collect();
    hs.sort_by(f64::total_cmp);
    let Some(&usual) = hs.get(hs.len() / 2) else { return words };
    words
        .into_iter()
        .map(|w| {
            let up = w.dy != 0.0;
            let Some(r) = regions.iter().find(|b| w.x0 >= b[0] - 1.0 && w.x1 <= b[2] + 1.0 && w.y0 >= b[1] - 1.0 && w.y1 <= b[3] + 1.0) else { return w };
            let h = if up { w.x1 - w.x0 } else { w.y1 - w.y0 };
            if h < 0.85 * if up { r[2] - r[0] } else { r[3] - r[1] } || usual >= h {
                return w;
            }
            if up {
                let cx = (w.x0 + w.x1) / 2.0;
                OcrWord { x0: cx - usual / 2.0, x1: cx + usual / 2.0, ..w }
            } else {
                let cy = (w.y0 + w.y1) / 2.0;
                OcrWord { y0: cy - usual / 2.0, y1: cy + usual / 2.0, ..w }
            }
        })
        .collect()
}

/// Tesseract's words of a place read on its own -> page points (the place cut at left, top, w x h pixels of the page's
/// picture, made k times as big and turned q quarters).
pub fn words_from_cut(words: &[TessWord], scale: f64, view: [f64; 4], q: u8, cut: [f64; 5]) -> Vec<OcrWord> {
    let [left, top, cw, ch, k] = cut;
    let out = words
        .iter()
        .filter_map(|w| {
            let b = unturn_box(w.bbox, q, cw * k, ch * k);
            page_word(w, [b[0] / k + left, b[1] / k + top, b[2] / k + left, b[3] / k + top], scale, view, q)
        })
        .collect();
    trim_swallowing(out)
}

/// Places read on their own, each as one line: cut from the page's picture, made k times as big, turned q quarters.
/// regions: [x0, y0, x1, y1, q, k] -> words, each with ri (the index of the place that read it).
pub fn read_regions(pic: &Gray, scale: f64, view: [f64; 4], regions: &[[f64; 6]], ocr: &dyn Ocr) -> Result<Vec<OcrWord>, String> {
    let mut cuts = vec![];
    let mut pics = vec![];
    for (ri, r) in regions.iter().enumerate() {
        let (q, k) = (r[4] as u8 % 4, (r[5] as usize).max(1));
        let left = ((r[0] - view[0]) * scale).round().max(0.0);
        let top = ((view[3] - r[3]) * scale).round().max(0.0);
        let width = (pic.w as f64 - left).min(((r[2] - r[0]) * scale).round());
        let height = (pic.h as f64 - top).min(((r[3] - r[1]) * scale).round());
        if width < 2.0 || height < 2.0 {
            continue;
        }
        let mut g = pic.crop(left as usize, top as usize, (left + width) as usize, (top + height) as usize).scaled(k);
        for _ in 0..q {
            g = g.turned();
        }
        cuts.push((ri, q, [left, top, width, height, k as f64]));
        pics.push(g);
    }
    let got = ocr.read_lines(&pics)?;
    let mut out = vec![];
    for ((ri, q, cut), ws) in cuts.into_iter().zip(got) {
        out.extend(words_from_cut(&ws, scale, view, q, cut).into_iter().map(|w| OcrWord { ri: Some(ri), ..w }));
    }
    Ok(out)
}

/// Table cells read on their own whose reading came back unsure (or, for a cell that held words, nothing) read again
/// twice and three times as big: each keeps its surest reading.
fn cells_again(places: &[Place], more: Vec<OcrWord>, held: &[usize], again: &mut dyn FnMut(&[[f64; 6]]) -> Result<Vec<OcrWord>, String>) -> Result<Vec<OcrWord>, String> {
    let unsure = |p: &Place, ws: &[OcrWord]| {
        let o = place_words(p, ws);
        if o.is_empty() { held.contains(&p.ri) } else { place_conf(&o) < OCR_SURE }
    };
    let mut words = more;
    let mut todo: Vec<&Place> = places.iter().filter(|p| unsure(p, &words)).collect();
    for k in CELL_AGAIN {
        if todo.is_empty() {
            break;
        }
        let regions: Vec<[f64; 6]> = todo.iter().map(|p| [p.b[0], p.b[1], p.b[2], p.b[3], 0.0, k as f64]).collect();
        let got = mark_lost_tokens(again(&regions)?);
        for (i, p) in todo.iter().enumerate() {
            let mine: Vec<OcrWord> = place_words(&Place { b: p.b, cell: p.cell, ri: i }, &got).into_iter().cloned().collect();
            let had: Vec<OcrWord> = place_words(p, &words).into_iter().cloned().collect();
            if place_conf(&mine.iter().collect::<Vec<_>>()) > place_conf(&had.iter().collect::<Vec<_>>()) {
                words.retain(|w| !had.contains(w));
                words.extend(mine.into_iter().map(|w| OcrWord { ri: Some(p.ri), ..w }));
            }
        }
        todo.retain(|p| unsure(p, &words));
    }
    Ok(words)
}

// ── which way up a page reads, by OCR (after the JS engine: a page that reads poorly as it lies is read at the other
// quarter turns, and the first turn that reads well with twice the letters OCR is sure of is its way up) ──

/// A reading this short tells nothing of its way up.
const ORIENT_MIN_WORDS: usize = 3;

/// The letters and digits of a reading's words OCR is sure of.
pub fn sure_chars<'a>(words: impl IntoIterator<Item = &'a OcrWord>) -> usize {
    words.into_iter().filter(|w| w.conf >= OCR_SURE).map(|w| alnum(&w.t)).sum()
}

/// A reading reads well: 3 words or more with a letter or digit, at least half of them sure.
pub fn reads_well(words: &[&OcrWord]) -> bool {
    let al: Vec<&&OcrWord> = words.iter().filter(|w| alnum(&w.t) > 0).collect();
    al.len() >= ORIENT_MIN_WORDS && 2 * al.iter().filter(|w| w.conf >= OCR_SURE).count() >= al.len()
}

/// The quarter turn (0..3, clockwise) a page reads upright at, from its words read at each turn: 0 when it reads well
/// as it lies; else the first other turn that reads well with at least twice the letters OCR is sure of as it lies; else
/// 0.
pub fn pick_turn(words: &[OcrWord]) -> u8 {
    let mut by: [Vec<&OcrWord>; 4] = Default::default();
    for w in words {
        by[quarter_of(w) as usize].push(w);
    }
    if reads_well(&by[0]) {
        return 0;
    }
    let need = (2 * sure_chars(by[0].iter().copied())).max(1);
    for q in 1..4u8 {
        if reads_well(&by[q as usize]) && sure_chars(by[q as usize].iter().copied()) >= need {
            return q;
        }
    }
    0
}

/// The turns still to read once a page was read as it lies and turned a quarter, its way up not known: none when it
/// reads well as it lies; the half turn when it reads upright turned a quarter; else both others.
pub fn turns_to_read(words: &[OcrWord]) -> Vec<u8> {
    let by0: Vec<&OcrWord> = words.iter().filter(|w| quarter_of(w) == 0).collect();
    if reads_well(&by0) {
        return vec![];
    }
    if pick_turn(words) == 1 { vec![2] } else { vec![2, 3] }
}

/// The words of a reading in the page turned `turn` quarters upright (turn_page's matrix d): those read at that turn
/// (now across) and the next (now running up the sheet).
pub fn turn_words(words: Vec<OcrWord>, turn: u8, d: Option<[f64; 6]>) -> Vec<OcrWord> {
    let keep = words.into_iter().filter(|w| { let q = quarter_of(w); q == turn % 4 || q == (turn + 1) % 4 });
    let Some(d) = d else { return keep.collect() };
    let p = |x: f64, y: f64| [d[0] * x + d[2] * y + d[4], d[1] * x + d[3] * y + d[5]];
    keep.map(|w| {
        let (a, b) = (p(w.x0, w.y0), p(w.x1, w.y1));
        let (dx, dy) = ((d[0] * w.dx + d[2] * w.dy).round() + 0.0, (d[1] * w.dx + d[3] * w.dy).round() + 0.0);
        OcrWord { x0: a[0].min(b[0]), x1: a[0].max(b[0]), y0: a[1].min(b[1]), y1: a[1].max(b[1]), dx, dy, ..w }
    })
    .collect()
}

// ── the title block first: a sheet the takeoff never reads, told by its own title, is not read further ──

/// The kinds of sheet the takeoff never reads, told by the title alone.
const SKIP_KINDS: [&str; 4] = ["demo", "detail", "controls", "piping"];

/// Where a sheet's number and title are: its bottom right corner (a fifth of it each way), page points.
pub fn head_box(pg: &Pg) -> [f64; 4] {
    let [x0, y0, x1, y1] = pg.view;
    [x1 - 0.2 * (x1 - x0), y0, x1, y0 + 0.2 * (y1 - y0)]
}

/// The title block read on its own says the sheet is one the takeoff never reads: its number and title found, the title
/// a demolition, details, controls or piping sheet's.
pub fn head_skips(pg: &Pg, ws: &[OcrWord]) -> bool {
    let read: Vec<OcrWord> = dedupe_words(ws).into_iter().filter(|w| w.conf >= OCR_FLOOR).collect();
    let mut with = pg.clone();
    with.glyphs.extend(ocr_glyphs(&read, &pg.glyphs));
    let (words, lines) = almosttakeoff_words::build_words(&with.glyphs, almosttakeoff_words::WordOpts::default());
    let sh = almosttakeoff_sheets::read_sheet(&with, &words, &lines);
    !sh.number.is_empty() && !sh.title.is_empty() && SKIP_KINDS.contains(&sh.kind.as_str())
}

// ── what OCR read, kept: by the set's contents, the page, what was read and how OCR reads, in a folder of the app's ──

/// How this OCR reads (a reading kept under another way of reading is never taken).
pub const OCR_FORMAT: &str = "tesseract-cli-eng-200-6000-24000000-psm11-turned-psm7-render";

/// What a kept reading was: the whole page, places read one line each (as [x0, y0, x1, y1, q?, k?]), or the title
/// block read on its own (its box).
pub enum KeyOf<'a> {
    Page,
    Regions(&'a [Vec<f64>]),
    Head([f64; 4]),
}

fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// A number as the JS engine writes it, rounded to hundredths.
fn js_num(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    let r = if r == 0.0 { 0.0 } else { r };
    format!("{r}")
}

/// The key a reading is kept under (40 hex): SHA-256 of "format|set|n|what".
pub fn ocr_key(format: &str, set_hash: &str, n: usize, what: &KeyOf) -> String {
    let at = |q: &[f64]| q.iter().map(|v| js_num(*v)).collect::<Vec<_>>().join(",");
    let r = match what {
        KeyOf::Page => "page".to_string(),
        KeyOf::Regions(rs) => rs.iter().map(|q| at(q)).collect::<Vec<_>>().join(";"),
        KeyOf::Head(b) => format!("head:{}", at(b)),
    };
    sha256_hex(format!("{format}|{set_hash}|{n}|{r}").as_bytes())[..40].to_string()
}

/// Readings kept in a folder (one JSON file a key), for one set.
pub struct OcrCache {
    pub dir: PathBuf,
    pub set_hash: String,
}

impl OcrCache {
    /// The kept readings of the set with these bytes, in `dir`.
    pub fn new(dir: impl Into<PathBuf>, set_bytes: &[u8]) -> OcrCache {
        OcrCache { dir: dir.into(), set_hash: sha256_hex(set_bytes) }
    }
    fn path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.json"))
    }
    /// A kept reading (None: none, or it would not read).
    pub fn get(&self, key: &str) -> Option<Vec<OcrWord>> {
        serde_json::from_slice(&std::fs::read(self.path(key)).ok()?).ok()
    }
    /// Keeps a reading (a failure only means it is read again next time).
    pub fn set(&self, key: &str, words: &[OcrWord]) {
        if std::fs::create_dir_all(&self.dir).is_ok() {
            if let Ok(t) = serde_json::to_vec(words) {
                let tmp = self.dir.join(format!("{key}.tmp"));
                if std::fs::write(&tmp, t).is_ok() {
                    let _ = std::fs::rename(&tmp, self.path(key));
                }
            }
        }
    }
}

/// The OCR reader of one page, with the kept readings in front of it.
pub struct Reader<'a> {
    pub ocr: &'a dyn Ocr,
    pub cache: Option<&'a OcrCache>,
    /// The page (1 up).
    pub n: usize,
    /// How many readings came from what was kept.
    pub kept: std::cell::Cell<usize>,
}

impl<'a> Reader<'a> {
    pub fn new(ocr: &'a dyn Ocr, cache: Option<&'a OcrCache>, n: usize) -> Reader<'a> {
        Reader { ocr, cache, n, kept: std::cell::Cell::new(0) }
    }
    fn key(&self, what: &KeyOf) -> Option<String> {
        self.cache.map(|c| ocr_key(OCR_FORMAT, &c.set_hash, self.n, what))
    }
    fn hit(&self, key: &Option<String>) -> Option<Vec<OcrWord>> {
        let got = self.cache.zip(key.as_ref()).and_then(|(c, k)| c.get(k));
        if got.is_some() {
            self.kept.set(self.kept.get() + 1);
        }
        got
    }
    fn keep(&self, key: &Option<String>, words: &[OcrWord]) {
        if let (Some(c), Some(k)) = (self.cache, key) {
            c.set(k, words);
        }
    }

    /// The whole page read: a tile at a time as it lies (the title block's tiles first when `head` is given: when
    /// decide says stop, those words come back and `true`), then turned a quarter, and - its way up not known
    /// (`orient`) and reading poorly as it lies - upside down and running down too.
    pub fn page(&self, pic: &Gray, scale: f64, view: [f64; 4], head: Option<([f64; 4], &dyn Fn(&[OcrWord]) -> bool)>, orient: bool) -> Result<(Vec<OcrWord>, bool), String> {
        let key = self.key(&KeyOf::Page);
        if let Some(w) = self.hit(&key) {
            return Ok((w, false));
        }
        let hkey = head.and_then(|(b, _)| self.key(&KeyOf::Head(b)));
        if let Some((_, decide)) = head {
            let got = self.cache.zip(hkey.as_ref()).and_then(|(c, k)| c.get(k));
            if let Some(h) = got {
                if decide(&h) {
                    self.kept.set(self.kept.get() + 1);
                    return Ok((h, true));
                }
            }
        }
        let read_tiles = |p: &Gray, tiles: &[Tile], q: u8| -> Result<Vec<OcrWord>, String> {
            let pics: Vec<Gray> = tiles.iter().map(|t| p.crop(t.x0, t.y0, t.x1, t.y1)).collect();
            let mut out = vec![];
            for (t, ws) in tiles.iter().zip(self.ocr.read_all(&pics)?) {
                out.extend(words_from_tess(&core_words(ws, t), scale, view, pic.w as f64, pic.h as f64, q, [t.x0 as f64, t.y0 as f64]));
            }
            Ok(out)
        };
        let tiles = ocr_tiles(pic.w, pic.h, 1600, 160);
        let mut out;
        if let Some((b, decide)) = head {
            let px = [(b[0] - view[0]) * scale, (view[3] - b[3]) * scale, (b[2] - view[0]) * scale, (view[3] - b[1]) * scale];
            let over = |t: &Tile| (t.x1 as f64) > px[0] && (t.x0 as f64) < px[2] && (t.y1 as f64) > px[1] && (t.y0 as f64) < px[3];
            let (first, rest): (Vec<Tile>, Vec<Tile>) = tiles.into_iter().partition(over);
            out = read_tiles(pic, &first, 0)?;
            if decide(&out) {
                self.keep(&hkey, &out);
                return Ok((out, true));
            }
            out.extend(read_tiles(pic, &rest, 0)?);
        } else {
            out = read_tiles(pic, &tiles, 0)?;
        }
        let mut turned = pic.turned();
        out.extend(read_tiles(&turned, &ocr_tiles(turned.w, turned.h, 1600, 160), 1)?);
        if orient {
            let more = turns_to_read(&out);
            for q in 2..4u8 {
                if !more.iter().any(|m| *m >= q) {
                    break;
                }
                turned = turned.turned();
                if more.contains(&q) {
                    out.extend(read_tiles(&turned, &ocr_tiles(turned.w, turned.h, 1600, 160), q)?);
                }
            }
        }
        self.keep(&key, &out);
        Ok((out, false))
    }

    /// Places read on their own, one line each (see read_regions); `again`: cells read again bigger (their key holds
    /// the turn and the size, as the JS engine's does).
    pub fn regions(&self, pic: &Gray, scale: f64, view: [f64; 4], regions: &[[f64; 6]], again: bool) -> Result<Vec<OcrWord>, String> {
        let as_js: Vec<Vec<f64>> = regions.iter().map(|r| if again { r.to_vec() } else if r[4] != 0.0 { r[..5].to_vec() } else { r[..4].to_vec() }).collect();
        let key = self.key(&KeyOf::Regions(&as_js));
        if let Some(w) = self.hit(&key) {
            return Ok(w);
        }
        let out = read_regions(pic, scale, view, regions, self.ocr)?;
        self.keep(&key, &out);
        Ok(out)
    }
}

// ── the page's picture ──

/// A page drawn as OCR reads it (hayro: its text, lines, fills and pictures), at `scale` pixels a point, grey, turned
/// the way the reading layer turned the sheet (its pg.turn) so that it lies in the page's own frame. None when it will
/// not draw or does not fit that frame.
pub fn render_page(doc: &hayro::hayro_syntax::Pdf, n: usize, pg: &Pg, scale: f64) -> Option<Gray> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{render, RenderCache, RenderSettings};
    let page = doc.pages().get(n.checked_sub(1)?)?;
    let settings = RenderSettings { x_scale: scale as f32, y_scale: scale as f32, bg_color: WHITE, ..Default::default() };
    let pix = render(page, &RenderCache::new(), &InterpreterSettings::default(), &settings);
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let rgba = pix.data_as_u8_slice();
    let mut g = Gray::new(w, h);
    for (i, px) in rgba.chunks_exact(4).enumerate().take(w * h) {
        // (premultiplied over white: what is not painted is white)
        let a = px[3] as f64 / 255.0;
        let lum = 0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64;
        g.px[i] = (lum + 255.0 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
    }
    let q = ((((pg.turn.unwrap_or(0.0) / 90.0).round() as i64) % 4 + 4) % 4) as usize;
    for _ in 0..q {
        g = g.turned();
    }
    let v = pg.view;
    let (ew, eh) = ((v[2] - v[0]) * scale, (v[3] - v[1]) * scale);
    ((g.w as f64 - ew).abs() <= 2.0 && (g.h as f64 - eh).abs() <= 2.0).then_some(g)
}

/// A page's OCR reading.
#[derive(Clone, Debug, Default)]
pub struct PageOcr {
    /// One reading per place, every word read.
    pub read: Vec<OcrWord>,
    /// Those taken as text (OCR_FLOOR or more, or a unit's tag read in a table down to OCR_TAG_FLOOR).
    pub kept: Vec<OcrWord>,
    /// The readings to check.
    pub low: Vec<OcrWord>,
    /// The quarter turns the page was turned to read upright (its way up found by OCR).
    pub turn: u8,
    /// Only its title block was read: the sheet is one the takeoff never reads.
    pub head: bool,
}

/// How a page is read.
#[derive(Clone, Copy, Debug, Default)]
pub struct PageOpts {
    /// Its title block first, the rest not read when it says the takeoff never reads the sheet (a set of more than one
    /// sheet).
    pub head: bool,
    /// Its way up not known (its text could not tell): read at the other turns too when it reads poorly as it lies, and
    /// turned to the one it reads upright at.
    pub orient: bool,
}

/// Reads a page's words by OCR from its picture `pic` (at ocr_scale): the whole page (its title block first, every way
/// up when not known); the page turned upright when OCR found it lies otherwise; then the places that reading may have
/// missed or misread (tag diamonds, unsure words, empty cells, the cells of words cut at a table's rules) read again one
/// line each, an unsure cell again bigger; one reading per place.
pub fn ocr_page(pg: &mut Pg, pic: Gray, rd: &Reader, opts: PageOpts) -> Result<PageOcr, String> {
    let v = pg.view;
    let scale = ocr_scale(v[2] - v[0], v[3] - v[1]);
    let decide = |ws: &[OcrWord]| head_skips(pg, ws);
    let (got, stopped) = rd.page(&pic, scale, v, opts.head.then(|| (head_box(pg), &decide as &dyn Fn(&[OcrWord]) -> bool)), opts.orient)?;
    if stopped {
        let read = dedupe_words(&got);
        let kept = read.iter().filter(|w| w.conf >= OCR_FLOOR).cloned().collect();
        return Ok(PageOcr { read, kept, head: true, ..Default::default() });
    }
    let turn = if opts.orient { pick_turn(&got) } else { 0 };
    let d = if turn > 0 { almosttakeoff_pdfread::turn_page(pg, 90.0 * turn as f64) } else { None };
    let mut pic = pic;
    for _ in 0..turn {
        pic = pic.turned();
    }
    let v = pg.view;
    let first0 = mark_lost_tokens(turn_words(got, turn, d));
    let mut with_words = pg.clone();
    with_words.glyphs.extend(ocr_glyphs(&dedupe_words(&first0), &pg.glyphs));
    let tables = page_tables(&with_words, None);
    let (first, cut) = cut_at_rules(first0, &tables);
    let place_cells = cell_places(&first, &tables, &cut);
    let (base, empty) = ocr_regions(pg, &first, &tables);
    let mut regions: Vec<[f64; 5]> = base.clone();
    regions.extend(place_cells.iter().map(|(b, _)| [b[0], b[1], b[2], b[3], 0.0]));
    regions.truncate(MAX_PLACES);
    let mut places: Vec<Place> = place_cells.iter().enumerate().map(|(i, (b, c))| Place { b: *b, cell: Some(*c), ri: base.len() + i }).collect();
    let held: Vec<usize> = places.iter().map(|p| p.ri).collect();
    places.extend(empty.iter().map(|(ri, b, c)| Place { b: *b, cell: Some(*c), ri: *ri }));
    places.retain(|p| p.ri < regions.len());
    let more = if regions.is_empty() { vec![] } else { mark_lost_tokens(rd.regions(&pic, scale, v, &regions.iter().map(|r| [r[0], r[1], r[2], r[3], r[4], 1.0]).collect::<Vec<_>>(), false)?) };
    let mut again = |rs: &[[f64; 6]]| rd.regions(&pic, scale, v, rs, true);
    let more = fit_to_regions(cells_again(&places, more, &held, &mut again)?, &regions, &first);
    let lost: Vec<OcrWord> = first.iter().filter(|w| w.lost).cloned().collect();
    let mut all = finest_in_cells(first, &places, &more);
    all.extend(more.iter().cloned());
    let read = dedupe_words(&all);
    let in_table = |w: &OcrWord| { let (cx, cy) = ((w.x0 + w.x1) / 2.0, (w.y0 + w.y1) / 2.0); tables.iter().any(|t| t.n_rows >= 3 && cx > t.x0 && cx < t.x1 && cy > t.y0 && cy < t.y1) };
    let kept: Vec<OcrWord> = read.iter().filter(|w| w.conf >= OCR_FLOOR || (w.conf >= OCR_TAG_FLOOR && TAG_SHAPE.is_match(w.t.trim()) && in_table(w))).cloned().collect();
    let low = unsure_words(&read, &lost, &more);
    Ok(PageOcr { read, kept, low, turn, head: false })
}

// ── a text layer that does not match the letters drawn: the places its fonts draw read by OCR ──

/// A suspect font's text is the OCR's when the OCR's reads plainly better as a drawing's words.
const SUSPECT_SCORE: f64 = 0.4;
const SUSPECT_MARGIN: f64 = 0.25;

/// The places a judged font draws, one line each with room round it, turned the way the line runs: ([x0, y0, x1, y1,
/// q, 1], the font's index).
pub fn layer_regions(fonts: &[LayerFontRead]) -> Vec<([f64; 6], usize)> {
    let mut out = vec![];
    for (fi, f) in fonts.iter().enumerate() {
        for l in &f.lines {
            let pad = (0.35 * l.size).max(1.0);
            let q = (((l.ang / 90.0).round() as i64 % 4) + 4) % 4;
            out.push(([l.x0 - pad, l.y0 - pad, l.x1 + pad, l.y1 + pad, q as f64, 1.0], fi));
        }
    }
    out
}

/// What OCR made of a page's judged text layer.
#[derive(Clone, Debug, Default)]
pub struct LayerOcr {
    /// The fonts whose places OCR's words took (a broken font's always; a suspect font's when they read plainly better).
    pub read: Vec<String>,
    /// The words that took them.
    pub words: Vec<OcrWord>,
}

/// The places a broken or suspect text layer is drawn read by OCR one line each. A broken font's words are the OCR's
/// (its own were set aside); a suspect font's stay unless OCR's read plainly better as a drawing's words - its long words
/// 0.4 or more and 0.25 more than the layer's, OCR sure of half of them or more - and then its glyphs go. OCR's words
/// (OCR_FLOOR or more) become glyphs.
pub fn layer_read(pg: &mut Pg, fonts: &[LayerFontRead], pic: &Gray, rd: &Reader) -> Result<LayerOcr, String> {
    let regions = layer_regions(fonts);
    if regions.is_empty() {
        return Ok(LayerOcr::default());
    }
    let v = pg.view;
    let scale = ocr_scale(v[2] - v[0], v[3] - v[1]);
    let rs: Vec<[f64; 6]> = regions.iter().map(|r| r.0).collect();
    let got = dedupe_words(&mark_lost_tokens(rd.regions(pic, scale, v, &rs, false)?));
    let mut per: Vec<Vec<OcrWord>> = vec![vec![]; fonts.len()];
    for w in got {
        let (cx, cy) = ((w.x0 + w.x1) / 2.0, (w.y0 + w.y1) / 2.0);
        if let Some((_, fi)) = regions.iter().find(|(r, _)| cx >= r[0] && cx <= r[2] && cy >= r[1] && cy <= r[3]) {
            per[*fi].push(w);
        }
    }
    let mut out = LayerOcr::default();
    let mut gone: Vec<usize> = vec![];
    for (f, ws) in fonts.iter().zip(per) {
        if !f.broken {
            let a = almosttakeoff_fonts::quality::word_score(&f.lines.iter().map(|l| l.t.as_str()).collect::<Vec<_>>().join(" "));
            let b = almosttakeoff_fonts::quality::word_score(&ws.iter().map(|w| w.t.as_str()).collect::<Vec<_>>().join(" "));
            let sure = ws.iter().filter(|w| w.conf >= OCR_SURE).count();
            if !(b.1 >= 3 && b.0 >= SUSPECT_SCORE && b.0 >= a.0 + SUSPECT_MARGIN && 2 * sure >= ws.len()) {
                continue;
            }
            gone.extend(f.glyphs.iter().copied());
        }
        out.read.push(f.name.clone());
        out.words.extend(ws);
    }
    if out.read.is_empty() {
        return Ok(out);
    }
    if !gone.is_empty() {
        gone.sort_unstable();
        let mut i = 0;
        pg.glyphs.retain(|_| {
            let keep = gone.binary_search(&i).is_err();
            i += 1;
            keep
        });
    }
    let add = ocr_glyphs(&out.words.iter().filter(|w| w.conf >= OCR_FLOOR).cloned().collect::<Vec<_>>(), &pg.glyphs);
    pg.glyphs.extend(add);
    if let Some(serde_json::Value::Object(o)) = pg.layer.as_mut() {
        o.insert("read".into(), json!(out.read));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_cover_the_picture_and_each_word_belongs_to_one_core() {
        let tiles = ocr_tiles(4000, 2000, 1600, 160);
        assert_eq!(tiles.len(), 3);
        assert_eq!(tiles.iter().map(|t| t.core[2] - t.core[0]).sum::<usize>(), 4000, "the cores cover it once");
        assert!(tiles.windows(2).all(|p| p[0].x1 > p[1].x0), "neighbours overlap");
        let w = TessWord { text: "SA".into(), conf: 90.0, bbox: [10.0, 10.0, 30.0, 20.0] };
        let on_seam = TessWord { text: "X".into(), conf: 90.0, bbox: [tiles[0].core[2] as f64 - 5.0, 10.0, tiles[0].core[2] as f64 + 15.0, 20.0] };
        let kept: usize = tiles.iter().map(|t| core_words(vec![w.clone(), on_seam.clone()], t).len()).sum();
        assert!(kept <= 3, "a word kept by one tile only");
    }

    #[test]
    fn a_word_read_turned_a_quarter_runs_up_the_page() {
        let w = TessWord { text: "12X10".into(), conf: 95.0, bbox: [100.0, 50.0, 150.0, 60.0] };
        let o = &words_from_tess(&[w], 2.0, [0.0, 0.0, 300.0, 200.0], 600.0, 400.0, 1, [0.0, 0.0])[0];
        assert_eq!((o.dx, o.dy), (0.0, 1.0));
        assert!(o.y1 - o.y0 > o.x1 - o.x0, "along the page's height");
    }

    #[test]
    fn the_surer_of_two_readings_of_one_place_stays() {
        let a = OcrWord { t: "M-101".into(), conf: 91.0, x0: 0.0, y0: 0.0, x1: 50.0, y1: 10.0, dx: 1.0, dy: 0.0, ..Default::default() };
        let b = OcrWord { t: "M".into(), conf: 95.0, x0: 0.0, y0: 0.0, x1: 10.0, y1: 10.0, dx: 0.0, dy: 1.0, ..Default::default() };
        assert_eq!(dedupe_words(&[a.clone(), b]), vec![a]);
    }

    #[test]
    fn tesseracts_tsv_reads_into_words() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n5\t1\t1\t1\t1\t1\t10\t20\t30\t12\t96.5\tDUCT\n4\t1\t1\t1\t1\t0\t10\t20\t30\t12\t-1\t\n";
        assert_eq!(parse_tsv(tsv), vec![TessWord { text: "DUCT".into(), conf: 96.5, bbox: [10.0, 20.0, 40.0, 32.0] }]);
    }

    fn table_2x2() -> Table {
        let cell = |r: usize, c: usize, x0: f64, x1: f64, y0: f64, y1: f64| almosttakeoff_schedules::grid::Cell { r0: r, r1: r, c0: c, c1: c, x0, x1, y0, y1, ..Default::default() };
        Table { x0: 0.0, y0: 0.0, x1: 200.0, y1: 40.0, n_rows: 2, n_cols: 2, col_x: vec![0.0, 100.0, 200.0], row_y: vec![40.0, 20.0, 0.0], cells: vec![cell(0, 0, 0.0, 100.0, 20.0, 40.0), cell(0, 1, 100.0, 200.0, 20.0, 40.0), cell(1, 0, 0.0, 100.0, 0.0, 20.0), cell(1, 1, 100.0, 200.0, 0.0, 20.0)], grid: vec![vec![0, 1], vec![2, 3]] }
    }

    #[test]
    fn a_word_read_across_a_tables_rule_is_cut_there_and_its_cells_read_again() {
        // "CFM|SERVICE" read across the rule at x 100: eleven letters of 10 points from x 70
        let w = OcrWord { t: "CFM|SERVICE".into(), conf: 88.0, x0: 70.0, x1: 180.0, y0: 24.0, y1: 34.0, dx: 1.0, ..Default::default() };
        let (words, cells) = cut_at_rules(vec![w], &[table_2x2()]);
        let t: Vec<&str> = words.iter().map(|w| w.t.as_str()).collect();
        assert_eq!(t, ["CFM", "SERVICE"]);
        assert!(words.iter().all(|w| w.cut));
        assert!(words[0].x1 <= 100.0 && words[1].x0 >= 100.0, "each piece in its own cell");
        assert_eq!(cells, [(0, 0), (0, 1)]);
        let places = cell_places(&words, &[table_2x2()], &cells);
        assert_eq!(places.len(), 2);
        assert_eq!(places[0].0, [1.0, 21.0, 99.0, 39.0], "a point inside the cell's rules");
    }

    #[test]
    fn a_word_far_longer_than_its_letters_lost_some_and_is_unsure() {
        let w = OcrWord { t: "24".into(), conf: 93.0, x0: 0.0, x1: 60.0, y0: 0.0, y1: 8.0, dx: 1.0, ..Default::default() };
        let ok = OcrWord { t: "24X24".into(), conf: 93.0, x0: 0.0, x1: 36.0, y0: 0.0, y1: 8.0, dx: 1.0, ..Default::default() };
        let m = mark_lost_tokens(vec![w, ok]);
        assert!(m[0].lost && m[0].conf <= LOST_CONF);
        assert!(!m[1].lost && m[1].conf == 93.0);
    }

    #[test]
    fn a_word_read_in_a_place_of_its_own_comes_back_in_page_points() {
        // a cell 100 x 20 points cut at (200, 300) px of a 2-px-a-point picture, read 3 times as big
        let w = TessWord { text: "1200".into(), conf: 91.0, bbox: [30.0, 15.0, 150.0, 90.0] };
        let o = &words_from_cut(&[w], 2.0, [0.0, 0.0, 1000.0, 500.0], 0, [200.0, 300.0, 200.0, 40.0, 3.0])[0];
        assert!((o.x0 - 105.0).abs() < 1e-9 && (o.x1 - 125.0).abs() < 1e-9);
        assert!((o.y1 - (500.0 - 152.5)).abs() < 1e-9 && (o.y0 - (500.0 - 165.0)).abs() < 1e-9);
    }

    #[test]
    fn a_picture_made_bigger_keeps_its_ink() {
        let mut g = Gray::new(4, 4);
        g.px[5] = 0;
        let b = g.scaled(3);
        assert_eq!((b.w, b.h), (12, 12));
        assert!(b.px[4 * 12 + 4] < 128, "the dark pixel is dark three times as big");
        assert!(b.px[11 * 12 + 11] == 255);
    }

    #[test]
    fn several_pictures_read_in_one_run_come_back_each_its_own() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n5\t1\t1\t1\t1\t1\t2\t3\t10\t8\t90\tV1\n5\t2\t1\t1\t1\t1\t4\t3\t20\t8\t85\t1200\n";
        let p = parse_tsv_pages(tsv, 3);
        assert_eq!(p.iter().map(|w| w.len()).collect::<Vec<_>>(), [1, 1, 0]);
        assert_eq!(p[1][0].text, "1200");
    }
}
