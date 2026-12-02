//! The sheet index (the JS engine's sheets.js): which sheet a page is (its number in the title block, its title), what
//! kind of sheet it is, and the drawings on it - each view's title, its scale (per view, never per sheet) and where it
//! sits.

use almosttakeoff_model::JsHypot;
use almosttakeoff_model::{Line, Pg, Sheet, View, Word};
use almosttakeoff_words::js_sort;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}

pub use almosttakeoff_words::textlayer::SHEET_NO;

re!(DEMO, r"\bDEMO(?:LITION)?\b");
re!(PLAN_NOT, r"\b(?:SCHEDULES?|DETAILS?|SECTIONS?|DIAGRAMS?|LEGENDS?|RISER)\b");
re!(PLAN_DUCT, r"\b(?:DUCTWORK|DUCT PLANS?|AIR DISTRIBUTION)\b");
re!(PIPING, r"\bPIPING\b|\bHYDRONIC\b|\bPLUMBING\b|\bREFRIGERANT\b|\bGAS\b");
re!(CONTROLS, r"\bCONTROLS?\b|\bSEQUENCES?\b|\bDIAGRAMS?\b|\bBAS\b");
re!(SCHEDULE, r"\bSCHEDULES?\b");
re!(LEGEND, r"\bLEGENDS?\b|\bABBREVIATIONS\b|\bSYMBOLS\b|\bGENERAL NOTES\b|\bCOVER\b|\bINDEX\b");
re!(DETAIL, r"\bDETAILS?\b|\bSECTIONS?\b|\bELEVATIONS?\b|\bRISER\b");
re!(PLANS, r"\bPLANS?\b");
re!(TITLE_WORDS, r"\b(PLANS?|SCHEDULES?|DETAILS?|SECTIONS?|LEGENDS?|NOTES|DEMOLITION|PIPING|CONTROLS?|DIAGRAMS?|ELEVATIONS?|ABBREVIATIONS|SYMBOLS|ROOF|FLOOR|ENLARGED|HVAC|MECHANICAL|DUCTWORK|PLUMBING|SEQUENCES?)\b");
re!(DISCIPLINE, r"\b(MECHANICAL|HVAC|PLUMBING|ELECTRICAL|FIRE PROTECTION|ARCHITECTURAL|STRUCTURAL|CIVIL)\b");
re!(MARK, r"^[A-Z]?\d{1,2}$");
re!(VIEW_WORDS, r"\b(PLANS?|SCHEDULES?|DETAILS?|SECTIONS?|DIAGRAMS?|ELEVATIONS?|LEGENDS?|RISER|NOTES)\b");
re!(KEY_PLAN, r"(?i)^\s*KEY\s*-?\s*(?:PLAN|MAP)\b");
re!(SCALE_ONLY, r#"(?i)^\s*(?:\d+(?:\s*/\s*\d+)?\s*"\s*=\s*\d+\s*'(?:\s*-\s*\d+\s*"?)?|N\.?T\.?S\.?|NOT TO SCALE)\s*$"#);
re!(FRACTION, r#"^\s*\d+\s*/\s*\d+\s*"\s*$"#);
re!(PLAN_TITLE, r"\bPLANS?\b|\bDUCTWORK\b|\bHVAC\b|\bMECHANICAL\b");
re!(NOT_A_PLAN, r"\b(NOTES?|KEYNOTES?|SCHEDULES?|LEGENDS?|DETAILS?|SECTIONS?|DIAGRAMS?|ABBREVIATIONS|SYMBOLS|KEY\s*-?\s*PLAN)\b");
re!(OTHER_CONTENTS, r"\b(?:SCHEDULES?|DETAILS?|SECTIONS?|LEGENDS?|DIAGRAMS?|ELEVATIONS?|RISERS?|ABBREVIATIONS|SYMBOLS|NOTES|SEQUENCES?|CONTROLS?)\b");
re!(KEY_PLANS, r"\bKEY\s*-?\s*PLANS?\b");
re!(NEW_WORK, r"\bNEW(?:\s+WORK)?\b");
re!(SCALE_WORD, r"(?i)\bSCALE\b");
re!(NTS, r"\bN\.?T\.?S\.?\b|NOT TO SCALE|\bNONE\b");
re!(SCALE_MAIN, r#"(\d+(?:\s*/\s*\d+)?\s*"\s*=\s*\d+\s*'\s*(?:-\s*\d+\s*"?)?)"#);
re!(SCALE_OCR, r#"\b(\d+)\s*/\s*(\d+)\s*["']{0,2}\s*(?:[=IL|:!]{1,3}\s+)?=?\s*[1IL]\s*['"]?\s*-\s*[0O]\s*["']{0,2}"#);
re!(SCALE_OCR2, r#"^\s*(\d+)\s*/\s*(\d+)\s*["']{1,2}(?:\s+[^\s\d]{1,3}|\s+[1IL][^\s]{0,2}){1,3}\s+[0O]\s*["']{1,2}\s*$"#);
re!(SLASH_AS_I, r#"\b([1-9])\s*[IL|\\]\s*(\d{1,2})\s*(["'])"#);
re!(PPF_FRAC, r#"(\d+)\s*/\s*(\d+)\s*"\s*=\s*1\s*'"#);
re!(PPF_ENG, r#"(\d+(?:\.\d+)?)\s*"\s*=\s*(\d+(?:\.\d+)?)\s*'"#);
re!(TITLED_PLAN, r"\bPLANS?\b|\bDUCTWORK\b");
re!(TITLED_NOT, r"\b(?:SCHEDULES?|DETAILS?|SECTIONS?|LEGENDS?|DIAGRAMS?|ELEVATIONS?|RISERS?|ISOMETRICS?|SCHEMATICS?|NOTES?|KEYNOTES?|DEMO(?:LITION)?)\b");
re!(PIPE_WORDS, r"\b(?:PIPING|PLUMBING)\b");
re!(DUCT_START, r"\bDUCT");
re!(ENDS_JOIN, r"(?i)(?:,|&|\bAND)\s*$");
re!(SPACES, r"\s+");
re!(DASH_SPACED, r"\s+-\s+");
re!(DASH_END, r"\s+-\s*$");
re!(NUM_PREFIX, r"^([A-Z]{1,3})");

const ARCH_SCALES: [&str; 8] = ["1/16", "3/32", "1/8", "3/16", "1/4", "3/8", "1/2", "3/4"];

fn first_line(t: &str) -> &str {
    t.split('\n').next().unwrap_or("")
}
fn count(re: &Regex, t: &str) -> usize {
    re.find_iter(t).count()
}
fn ws(t: &str) -> String {
    SPACES.replace_all(t, " ").into_owned()
}

/// A scale: its text as written and its points per foot (None: not to scale).
#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    pub text: String,
    pub pt_per_ft: Option<f64>,
}

/// Points of paper per real foot for a scale note: 1/8" = 1'-0" -> 9; 1/4" = 1'-0" -> 18; 1" = 20' -> 3.6.
pub fn pt_per_ft_of(scale: &str) -> Option<f64> {
    let t = scale.replace(['“', '”', '″'], "\"").replace(['’', '′'], "'").to_uppercase();
    if let Some(m) = PPF_FRAC.captures(&t) {
        let (a, b): (f64, f64) = (m[1].parse().ok()?, m[2].parse().ok()?);
        return Some(72.0 * (a / b));
    }
    if let Some(m) = PPF_ENG.captures(&t) {
        let (a, b): (f64, f64) = (m[1].parse().ok()?, m[2].parse().ok()?);
        return Some((72.0 * a) / b);
    }
    None
}

/// What kind of sheet a title says, before a mixed title is read as the plan sheet it is.
fn kind_of0(text: &str, number: &str) -> &'static str {
    let t = text.to_uppercase();
    let fl = first_line(&t);
    if DEMO.is_match(&t) {
        return "demo";
    }
    if !PLAN_NOT.is_match(fl) && PLAN_DUCT.is_match(fl) {
        return "plan";
    }
    for (k, re) in [("piping", &*PIPING), ("controls", &*CONTROLS), ("schedule", &*SCHEDULE), ("legend", &*LEGEND), ("detail", &*DETAIL), ("plan", &*PLANS)] {
        if re.is_match(&t) {
            return k;
        }
    }
    let up = number.to_uppercase();
    match NUM_PREFIX.captures(&up).map(|c| c[1].to_string()).as_deref() {
        Some("MD") => "demo",
        Some("MP") => "piping",
        Some("MH") => "plan",
        _ => "other",
    }
}

fn names_a_plan(t: &str) -> bool {
    PLANS.is_match(&KEY_PLANS.replace_all(t, " "))
}

/// Whether a title names a plan along with the sheet's other contents, where the title alone would make it another
/// kind ("MECHANICAL PLAN, SCHEDULES AND DETAILS": a small job's one sheet is a plan sheet).
pub fn mixed_plan(text: &str, number: &str) -> bool {
    let t = text.to_uppercase();
    if !names_a_plan(&t) {
        return false;
    }
    let k = kind_of0(&t, number);
    if k == "demo" {
        return NEW_WORK.is_match(&t);
    }
    ["schedule", "legend", "detail", "controls"].contains(&k) && OTHER_CONTENTS.is_match(&t)
}

/// What kind of sheet a title (or the titles of its views) says it is.
pub fn kind_of(text: &str, number: &str) -> &'static str {
    if mixed_plan(text, number) { "plan" } else { kind_of0(text, number) }
}

/// A scale in points per foot as the sheets write it: 18 -> 1/4" = 1'-0".
pub fn scale_text(ppf: f64) -> String {
    let ipf = ppf / 72.0;
    let names: [(f64, &str); 11] = [(1.0 / 16.0, "1/16\""), (3.0 / 32.0, "3/32\""), (1.0 / 8.0, "1/8\""), (3.0 / 16.0, "3/16\""), (1.0 / 4.0, "1/4\""), (3.0 / 8.0, "3/8\""), (1.0 / 2.0, "1/2\""), (3.0 / 4.0, "3/4\""), (1.0, "1\""), (1.5, "1-1/2\""), (3.0, "3\"")];
    let hit = names.iter().find(|(v, _)| (v - ipf).abs() / v < 0.02);
    match hit {
        Some((_, n)) => format!("{n} = 1'-0\""),
        None => format!("{}\" = 1'-0\"", js_num((ipf * 1000.0 + 0.5).floor() / 1000.0)),
    }
}

/// A number as JS prints it (no trailing .0).
fn js_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }
}

/// The scale a line writes ("SCALE: 1/8" = 1'-0"", "1" = 20'-0"", "NTS").
pub fn scale_of(text: &str) -> Option<Scale> {
    let up = text.to_uppercase().replace(['“', '”', '″', '„', '‟', '«', '»'], "\"").replace(['’', '′', '‘', '`', '´', '‛'], "'").replace("''", "\"");
    let t = SLASH_AS_I.replace_all(&up, |c: &regex::Captures| {
        let k = format!("{}/{}", &c[1], &c[2]);
        if ARCH_SCALES.contains(&k.as_str()) { format!("{k}{}", &c[3]) } else { c[0].to_string() }
    }).into_owned();
    if NTS.is_match(&t) {
        return Some(Scale { text: "NTS".into(), pt_per_ft: None });
    }
    match SCALE_MAIN.captures(&t) {
        Some(m) => {
            let s = ws(&m[1]).trim().to_string();
            let ppf = pt_per_ft_of(&s)?;
            if ppf == 0.0 || ppf.is_nan() {
                return None;
            }
            Some(Scale { text: s, pt_per_ft: Some(ppf) })
        }
        None => {
            let (a, b) = if let Some(o) = SCALE_OCR.captures(&t) {
                (o[1].to_string(), o[2].to_string())
            } else if let Some(g) = SCALE_OCR2.captures(&t) {
                if !ARCH_SCALES.contains(&format!("{}/{}", &g[1], &g[2]).as_str()) {
                    return None;
                }
                (g[1].to_string(), g[2].to_string())
            } else {
                return None;
            };
            let s = format!("{a}/{b}\" = 1'-0\"");
            let ppf = pt_per_ft_of(&s)?;
            if ppf == 0.0 || ppf.is_nan() {
                return None;
            }
            Some(Scale { text: s, pt_per_ft: Some(ppf) })
        }
    }
}

/// A line that is a whole scale and a few letters more (the word SCALE as OCR misread it).
pub fn scale_and_marks(text: &str) -> bool {
    if !scale_of(text).is_some_and(|s| s.pt_per_ft.is_some()) {
        return false;
    }
    let u = text.to_uppercase();
    u.chars().filter(|c| c.is_ascii_uppercase()).count() <= 8 && !VIEW_WORDS.is_match(&u)
}

/// A drawing's title that names a plan (or ductwork), not one of the sheet's other drawings.
pub fn titled_as_plan(title: &str) -> bool {
    let u0 = title.to_uppercase();
    let u = KEY_PLANS.replace_all(&u0, " ");
    if !TITLED_PLAN.is_match(&u) || TITLED_NOT.is_match(&u) {
        return false;
    }
    !(PIPE_WORDS.is_match(&u) && !DUCT_START.is_match(&u))
}

/// The scale a title block writes for the sheet: "SCALE: 1/4" = 1'-0"" on one line, or the label SCALE with its
/// value beside or under it in its box, or else the one architect's scale the block holds.
pub fn title_block_scale(block: &[&Line]) -> Option<Scale> {
    let real = |t: &str| scale_of(t).filter(|s| s.pt_per_ft.is_some_and(|v| v != 0.0));
    for l in block {
        if SCALE_WORD.is_match(&l.t) {
            if let Some(s) = real(&l.t) {
                return Some(s);
            }
        }
    }
    for (li, l) in block.iter().enumerate() {
        if !SCALE_WORD.is_match(&l.t) {
            continue;
        }
        let mut near: Vec<&&Line> = block.iter().enumerate().filter(|(oi, o)| *oi != li && o.cy <= l.cy + 0.5 * l.size && l.cy - o.cy < 4.0 * l.size.max(o.size) && o.x1 > l.x0 - 2.0 * l.size && o.x0 < l.x1 + 12.0 * l.size).map(|(_, o)| o).collect();
        js_sort(&mut near, |a, b| (a.cx - l.cx).jhypot(a.cy - l.cy) - (b.cx - l.cx).jhypot(b.cy - l.cy));
        for o in near {
            if let Some(s) = real(&o.t) {
                return Some(s);
            }
        }
    }
    let mut all: Vec<(f64, Scale)> = vec![];
    for o in block {
        if let Some(s) = real(&o.t) {
            let k = s.pt_per_ft.unwrap();
            match all.iter_mut().find(|(v, _)| *v == k) {
                Some(e) => e.1 = s,
                None => all.push((k, s)),
            }
        }
    }
    if all.len() == 1 { all.pop().map(|(_, s)| s) } else { None }
}

fn median(a: &[f64]) -> f64 {
    if a.is_empty() {
        return 0.0;
    }
    let mut s = a.to_vec();
    js_sort(&mut s, |p, q| p - q);
    s[s.len() >> 1]
}

/// The sheet number's candidate: a word, or a line put together ("M 401").
#[derive(Clone, Debug)]
struct Cand {
    t: String,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    cx: f64,
    cy: f64,
    size: f64,
    word: Option<usize>,
    line: Option<usize>,
}

/// Where the title block is: the strip between the frame line just left of the sheet number and the right edge (the
/// usual 34 x 22 sheet), else the band under the frame line just above it, else the bottom right corner.
pub fn title_block_box(pg: &Pg, num_box: Option<[f64; 4]>) -> [f64; 4] {
    let [x0, y0, x1, y1] = pg.view;
    let (w, h) = (x1 - x0, y1 - y0);
    let Some(nb) = num_box else { return [x1 - 0.13 * w, y0, x1, y1] };
    let (mut v_edge, mut h_edge) = (f64::NEG_INFINITY, f64::INFINITY);
    for s in &pg.segs {
        let (dx, dy) = ((s.x2 - s.x1).abs(), (s.y2 - s.y1).abs());
        if dx < 0.5 && dy > 0.5 * h {
            let x = (s.x1 + s.x2) / 2.0;
            if x > x0 + 0.6 * w && x < nb[0] - 1.0 && x > v_edge {
                v_edge = x;
            }
        } else if dy < 0.5 && dx > 0.5 * w {
            let y = (s.y1 + s.y2) / 2.0;
            if y > nb[3] + 1.0 && y < y0 + 0.35 * h && y < h_edge {
                h_edge = y;
            }
        }
    }
    if v_edge > f64::NEG_INFINITY {
        return [v_edge, y0, x1, y1];
    }
    if h_edge < f64::INFINITY {
        return [x0, y0, x1, h_edge];
    }
    [x0 + 0.6 * w, y0, x1, y0 + 0.2 * h]
}

/// A view as read, with the lines it was read from (indices into the page's lines).
struct V {
    view: View,
    line: Option<usize>,
    lines: Vec<usize>,
}

/// Reads the sheet a page is: its drawing (the view and lines), its words and lines (build_words).
pub fn read_sheet(pg: &Pg, words: &[Word], lines: &[Line]) -> Sheet {
    let [x0s, y0s, x1s, y1s] = pg.view;
    let (w_, h_) = (x1s - x0s, y1s - y0s);
    // the number: the biggest sheet-number word near the right or the bottom edge (else anywhere), nearest the corner
    let mut in_sentence = vec![false; words.len()];
    for l in lines {
        if l.words.len() >= 4 {
            for &w in &l.words {
                if let Some(x) = in_sentence.get_mut(w) {
                    *x = true;
                }
            }
        }
    }
    let shaped = |t: &str| SHEET_NO.is_match(t) && t.chars().any(|c| c.is_ascii_digit()) && t.chars().any(|c| c.is_ascii_uppercase());
    let mut cands: Vec<Cand> = words.iter().enumerate().filter(|(i, w)| shaped(&w.t) && !in_sentence[*i]).map(|(i, w)| Cand { t: w.t.clone(), x0: w.x0, y0: w.y0, x1: w.x1, y1: w.y1, cx: w.cx, cy: w.cy, size: w.size, word: Some(i), line: None }).collect();
    for (li, l) in lines.iter().enumerate() {
        if l.words.len() < 2 || l.words.len() > 5 {
            continue;
        }
        let t0 = ws(&l.t).trim().to_string();
        let ch: Vec<char> = t0.chars().collect();
        let t: String = ch.iter().enumerate().filter(|(i, c)| !(**c == ' ' && *i > 0 && ch[i - 1].is_ascii_digit() && ch.get(i + 1).is_some_and(|n| n.is_ascii_digit()))).map(|(_, c)| *c).collect();
        let bare = t.replace(' ', "");
        if bare.chars().count() >= 3 && SHEET_NO.is_match(&bare) && bare.chars().any(|c| c.is_ascii_digit()) && bare.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            cands.push(Cand { t, x0: l.x0, y0: l.y0, x1: l.x1, y1: l.y1, cx: l.cx, cy: l.cy, size: l.size, word: None, line: Some(li) });
        }
    }
    let edge = |w: &Cand| w.cx > x1s - 0.2 * w_ || w.cy < y0s + 0.15 * h_;
    let pick = |mut list: Vec<Cand>| -> Option<Cand> {
        js_sort(&mut list, |a, b| {
            let d = b.size - a.size;
            if d != 0.0 && !d.is_nan() { d } else { (x1s - a.cx + a.cy - y0s) - (x1s - b.cx + b.cy - y0s) }
        });
        list.into_iter().next()
    };
    let num_w = pick(cands.iter().filter(|c| edge(c)).cloned().collect()).or_else(|| pick(cands.clone()));
    let number = num_w.as_ref().map(|n| n.t.clone()).unwrap_or_default();
    let block = title_block_box(pg, num_w.as_ref().map(|n| [n.x0, n.y0, n.x1, n.y1]));
    let in_block = |cx: f64, cy: f64| cx >= block[0] && cx <= block[2] && cy >= block[1] && cy <= block[3];
    let is_num_line = |li: usize| num_w.as_ref().is_some_and(|n| n.line == Some(li) || n.word.is_some_and(|w| lines[li].words.contains(&w)));
    // the title: the title-block line with the most title words, the biggest on a tie
    let mut title = String::new();
    let mut best = 0.0;
    let mut title_line: Option<usize> = None;
    for (li, l) in lines.iter().enumerate() {
        if !in_block(l.cx, l.cy) || is_num_line(li) || KEY_PLAN.is_match(&l.t) {
            continue;
        }
        let hits = count(&TITLE_WORDS, &l.t.to_uppercase());
        if hits == 0 {
            continue;
        }
        let score = hits as f64 * 10.0 + l.size;
        if score > best {
            best = score;
            title = DASH_SPACED.replace_all(&l.t, " - ").trim().to_string();
            title_line = Some(li);
        }
    }
    // a title wrapped in its box: the lines of its size stacked tight over or under it, three lines at most
    if let Some(tl) = title_line {
        let tl_l = &lines[tl];
        let across = |a: &Line, b: &Line| a.x1.min(b.x1) - a.x0.max(b.x0) >= 0.3 * (a.x1 - a.x0).min(b.x1 - b.x0);
        let fits = |li: usize, next: usize| {
            let (l, nx) = (&lines[li], &lines[next]);
            li != tl && in_block(l.cx, l.cy) && !is_num_line(li) && !KEY_PLAN.is_match(&l.t) && (l.size - tl_l.size).abs() <= 0.15 * tl_l.size && across(l, nx) && (count(&TITLE_WORDS, &l.t.to_uppercase()) > 0 || ENDS_JOIN.is_match(if l.cy > nx.cy { &l.t } else { &nx.t }))
        };
        let mut stack = vec![tl];
        let mut grow = true;
        while grow && stack.len() < 3 {
            grow = false;
            let (top, bot) = (stack[0], *stack.last().unwrap());
            let up = (0..lines.len()).find(|&li| !stack.contains(&li) && lines[li].cy > lines[top].cy && lines[li].cy - lines[top].cy <= 1.8 * lines[top].size && fits(li, top));
            if let Some(u) = up {
                stack.insert(0, u);
                grow = true;
                continue;
            }
            let down = (0..lines.len()).find(|&li| !stack.contains(&li) && lines[li].cy < lines[bot].cy && lines[bot].cy - lines[li].cy <= 1.8 * lines[bot].size && fits(li, bot));
            if let Some(d) = down {
                stack.push(d);
                grow = true;
            }
        }
        if stack.len() > 1 {
            let joined = stack.iter().map(|&i| lines[i].t.trim()).collect::<Vec<_>>().join(" ");
            title = ws(&DASH_SPACED.replace_all(&joined, " - ")).trim().to_string();
        }
    }
    // the views: a "SCALE:" line under a big title line (outside the title block)
    let body: Vec<usize> = (0..lines.len()).filter(|&i| !in_block(lines[i].cx, lines[i].cy)).collect();
    let typical = {
        let m = median(&body.iter().map(|&i| lines[i].size).collect::<Vec<_>>());
        if m == 0.0 || m.is_nan() { 10.0 } else { m }
    };
    let mut views: Vec<V> = vec![];
    let with_rest = |s: usize| -> String {
        let sl = &lines[s];
        let mut rest: Vec<usize> = body.iter().copied().filter(|&i| i != s && (lines[i].cy - sl.cy).abs() < 0.5 * sl.size && lines[i].x0 > sl.x1 - 1.0 && lines[i].x0 - sl.x1 < 5.0 * sl.size).collect();
        js_sort(&mut rest, |&a, &b| lines[a].x0 - lines[b].x0);
        std::iter::once(sl.t.as_str()).chain(rest.iter().map(|&i| lines[i].t.as_str())).collect::<Vec<_>>().join(" ")
    };
    let is_view_word = |t: &str| VIEW_WORDS.is_match(&t.to_uppercase());
    for &s in &body {
        let sl = &lines[s];
        let lone = FRACTION.is_match(&sl.t);
        if !SCALE_WORD.is_match(&sl.t) && !SCALE_ONLY.is_match(&sl.t) && !lone && !scale_and_marks(&sl.t) {
            continue;
        }
        let sc = scale_of(&sl.t).or_else(|| scale_of(&with_rest(s)));
        if lone && sc.is_none() {
            continue;
        }
        // its title: the nearest big line just above it, overlapping it across
        let mut ttl: Option<usize> = None;
        let mut bd = f64::INFINITY;
        for &li in &body {
            let l = &lines[li];
            let same_size = is_view_word(&l.t) && l.size >= 0.95 * sl.size && l.cy - sl.cy <= 2.0 * l.size && (l.x0 - sl.x0).abs() <= 3.0 * l.size;
            if li == s || (l.size < 1.3 * typical && l.size < 1.25 * sl.size && !same_size) || l.cy <= sl.cy || l.cy - sl.cy > 4.0 * l.size {
                continue;
            }
            if l.x1 < sl.x0 - 3.0 * l.size || l.x0 > sl.x1 + 3.0 * l.size {
                continue;
            }
            if MARK.is_match(&l.t) || l.t.encode_utf16().count() < 4 || KEY_PLAN.is_match(&l.t) {
                continue;
            }
            let d = (l.cy - sl.cy) + (l.cx - sl.cx).abs() * 0.2 - if is_view_word(&l.t) { 2.0 * l.size } else { 0.0 };
            if d < bd {
                bd = d;
                ttl = Some(li);
            }
        }
        let Some(tt) = ttl else { continue };
        if views.iter().any(|v| v.line == Some(tt)) {
            continue;
        }
        let tl = &lines[tt];
        let twin = |li: usize| {
            let l = &lines[li];
            li != tt && li != s && (l.size - tl.size).abs() <= 0.15 * tl.size && l.x1 > tl.x0 && l.x0 < tl.x1 && !MARK.is_match(&l.t) && !KEY_PLAN.is_match(&l.t) && !SCALE_WORD.is_match(&l.t)
        };
        let below = body.iter().copied().find(|&li| twin(li) && lines[li].cy < tl.cy && lines[li].cy > sl.cy && tl.cy - lines[li].cy <= 1.8 * tl.size);
        let above = if below.is_none() && !is_view_word(&tl.t) { body.iter().copied().find(|&li| twin(li) && lines[li].cy > tl.cy && lines[li].cy - tl.cy <= 1.8 * tl.size) } else { None };
        let t = match (below, above) {
            (Some(b), _) => format!("{} {}", tl.t, lines[b].t),
            (None, Some(a)) => format!("{} {}", lines[a].t, tl.t),
            _ => tl.t.clone(),
        };
        let mark = body.iter().copied().find(|&li| {
            let l = &lines[li];
            li != tt && MARK.is_match(&l.t) && l.size >= typical && (l.cy - tl.cy).abs() < 2.0 * tl.size && l.x1 <= tl.x0 + 2.0 && tl.x0 - l.x1 < 12.0 * tl.size
        });
        let title_v = ws(&DASH_END.replace(&t, "")).trim().to_string();
        views.push(V {
            view: View {
                title: title_v,
                mark: mark.map(|m| lines[m].t.clone()).unwrap_or_default(),
                scale: sc.as_ref().map(|s| s.text.clone()).unwrap_or_default(),
                pt_per_ft: sc.as_ref().and_then(|s| s.pt_per_ft),
                tx: tl.cx,
                ty: tl.cy,
                x0: x0s,
                y0: y0s,
                x1: x1s,
                y1: y1s,
                ..Default::default()
            },
            line: Some(tt),
            lines: [Some(tt), below, above].into_iter().flatten().collect(),
        });
    }
    // big titles with no scale under them (a schedule's own title is in its table): kept when they name a drawing
    for &li in &body {
        let l = &lines[li];
        if l.size < 1.6 * typical || !is_view_word(&l.t) || views.iter().any(|v| v.lines.contains(&li)) {
            continue;
        }
        if SCALE_WORD.is_match(&l.t) || KEY_PLAN.is_match(&l.t) {
            continue;
        }
        views.push(V { view: View { title: l.t.clone(), tx: l.cx, ty: l.cy, x0: x0s, y0: y0s, x1: x1s, y1: y1s, ..Default::default() }, line: Some(li), lines: vec![li] });
    }
    // each view's area: from its title up to the next title row above it, split half way to its neighbours across
    js_sort(&mut views, |a, b| {
        let d = a.view.ty - b.view.ty;
        if d != 0.0 && !d.is_nan() { d } else { a.view.tx - b.view.tx }
    });
    let block_left = if block[2] >= x1s - 1.0 && block[1] <= y0s + 1.0 && block[3] >= y1s - 1.0 { block[0] } else { x1s };
    for vi in 0..views.len() {
        let (vtx, vty, vscale) = (views[vi].view.tx, views[vi].view.ty, !views[vi].view.scale.is_empty());
        let above: Vec<usize> = (0..views.len()).filter(|&o| o != vi && views[o].view.ty > vty + 3.0 * typical && (!views[o].view.scale.is_empty() || !vscale)).collect();
        let row: Vec<usize> = (0..views.len()).filter(|&o| o != vi && (views[o].view.ty - vty).abs() <= 3.0 * typical).collect();
        let left: Vec<f64> = row.iter().filter(|&&o| views[o].view.tx < vtx).map(|&o| views[o].view.tx).collect();
        let right: Vec<f64> = row.iter().filter(|&&o| views[o].view.tx > vtx).map(|&o| views[o].view.tx).collect();
        let mut vx0 = if left.is_empty() { x0s } else { (left.iter().copied().fold(f64::NEG_INFINITY, f64::max) + vtx) / 2.0 };
        let mut vx1 = if right.is_empty() { block_left } else { (right.iter().copied().fold(f64::INFINITY, f64::min) + vtx) / 2.0 };
        let vy0 = vty - 3.0 * typical;
        let mut cut: Vec<usize> = vec![];
        for &o in &above {
            let ov = &views[o].view;
            let o_above: Vec<f64> = (0..views.len()).filter(|&q| q != o && views[q].view.ty > ov.ty + 3.0 * typical && (!views[q].view.scale.is_empty() || ov.scale.is_empty())).map(|q| views[q].view.ty).collect();
            let o_top = if o_above.is_empty() { y1s } else { o_above.iter().copied().fold(f64::INFINITY, f64::min) - 3.0 * typical };
            let g = if (ov.tx - vtx).abs() > 8.0 * typical { clear_column_gap(pg, ov.tx.min(vtx), ov.tx.max(vtx), vy0, o_top) } else { None };
            match g {
                Some(g) if g != 0.0 => {
                    if ov.tx > vtx {
                        vx1 = vx1.min(g);
                    } else {
                        vx0 = vx0.max(g);
                    }
                }
                _ => cut.push(o),
            }
        }
        let next_row = if cut.is_empty() { y1s } else { cut.iter().map(|&o| views[o].view.ty).fold(f64::INFINITY, f64::min) };
        let v = &mut views[vi].view;
        v.x0 = vx0;
        v.x1 = vx1;
        v.y0 = vy0;
        v.y1 = next_row - 3.0 * typical;
    }
    {
        let mut vs: Vec<View> = views.iter().map(|v| v.view.clone()).collect();
        split_views(&mut vs, pg, block_left);
        for (v, nv) in views.iter_mut().zip(vs) {
            v.view = nv;
        }
    }
    // a plan sheet whose drawing has no scale written under it - the scale only in the title block - is read at the
    // title block's scale: its plan views with no scale take it, and a sheet with no view title at all is one view
    let mut views: Vec<View> = views.into_iter().map(|v| v.view).collect();
    if !views.iter().any(|v| v.pt_per_ft.is_some_and(|p| p != 0.0)) && (kind_of(&title, &number) == "plan" || views.iter().any(|v| kind_of(&v.title, "") == "plan")) {
        let block_lines: Vec<&Line> = lines.iter().filter(|l| in_block(l.cx, l.cy)).collect();
        if let Some(bs) = title_block_scale(&block_lines) {
            let plan_like: Vec<usize> = (0..views.len()).filter(|&i| {
                let u = views[i].title.to_uppercase();
                PLAN_TITLE.is_match(&u) && !NOT_A_PLAN.is_match(&u)
            }).collect();
            if !plan_like.is_empty() {
                for i in plan_like {
                    views[i].scale = bs.text.clone();
                    views[i].pt_per_ft = bs.pt_per_ft;
                    views[i].scale_from = Some("title block".into());
                }
            } else if !mixed_plan(&title, &number) {
                let bottom = if block[0] <= x0s + 1.0 && block[2] >= x1s - 1.0 && block[1] <= y0s + 1.0 { block[3] } else { y0s };
                views.push(View {
                    title: if title.is_empty() { "Plan".into() } else { title.clone() },
                    scale: bs.text.clone(),
                    pt_per_ft: bs.pt_per_ft,
                    scale_from: Some("title block".into()),
                    tx: (x0s + block_left) / 2.0,
                    ty: bottom,
                    x0: x0s,
                    y0: bottom,
                    x1: block_left,
                    y1: y1s,
                    ..Default::default()
                });
            }
        }
    }
    let all_text = lines.iter().map(|l| l.t.as_str()).collect::<Vec<_>>().join(" ");
    let (ts, toks) = almosttakeoff_fonts::vocab::text_score(&all_text);
    let view_text = views.iter().map(|v| v.title.as_str()).collect::<Vec<_>>().join(" ");
    let mut kind = kind_of(&title, &number);
    let mixed = kind == "plan" && mixed_plan(&title, &number);
    if kind == "other" {
        kind = kind_of(&views.iter().filter(|v| !v.scale.is_empty()).map(|v| v.title.as_str()).collect::<Vec<_>>().join(" "), "");
    }
    if kind == "other" {
        kind = kind_of(&view_text, &number);
    }
    let discipline = DISCIPLINE.captures(&format!("{title} {view_text}").to_uppercase()).map(|c| c[1].to_string()).unwrap_or_default();
    // text drawn as lines (plotted SHX fonts): hardly any glyphs, a great many short strokes
    let short = pg.segs.iter().filter(|s| (s.x2 - s.x1).jhypot(s.y2 - s.y1) < 6.0).count();
    let linework = pg.glyphs.len() < 200 && short > 5000;
    Sheet {
        number,
        title,
        kind: kind.into(),
        discipline,
        views,
        text_score: Some(ts),
        tokens: Some(toks as f64),
        linework,
        title_box: title_line.map(|i| [lines[i].x0, lines[i].y0, lines[i].x1, lines[i].y1]),
        number_box: num_w.as_ref().map(|n| [n.x0, n.y0, n.x1, n.y1]),
        mixed,
        extra: Default::default(),
    }
}

/// Views side by side on a sheet split where the drawing is emptiest between them (a viewport's edge leaves a gap in
/// the linework), not half way between their titles. The last view of a row stops at the gap before the notes column
/// when there is one.
pub fn split_views(views: &mut [View], pg: &Pg, right: f64) {
    if views.is_empty() {
        return;
    }
    const BIN: f64 = 10.0;
    let [x0s, _, x1s, _] = pg.view;
    let nb = ((x1s - x0s) / BIN).ceil() as i64 + 1;
    let mut order: Vec<usize> = (0..views.len()).collect();
    js_sort(&mut order, |&a, &b| views[a].ty - views[b].ty);
    let mut rows: Vec<Vec<usize>> = vec![];
    for v in order {
        match rows.iter_mut().find(|r| (views[r[0]].ty - views[v].ty).abs() < 30.0) {
            Some(r) => r.push(v),
            None => rows.push(vec![v]),
        }
    }
    let bin = |x: f64| ((x - x0s) / BIN).floor() as i64;
    for mut row in rows {
        js_sort(&mut row, |&a, &b| views[a].tx - views[b].tx);
        let y0 = row.iter().map(|&v| views[v].y0).fold(f64::INFINITY, f64::min);
        let y1 = row.iter().map(|&v| views[v].y1).fold(f64::NEG_INFINITY, f64::max);
        let mut prof = vec![0f64; nb.max(0) as usize];
        for sg in &pg.segs {
            if (sg.x2 - sg.x1).abs() > 0.6 * (x1s - x0s) {
                continue;
            }
            let my = (sg.y1 + sg.y2) / 2.0;
            if my < y0 || my > y1 {
                continue;
            }
            for b in bin(sg.x1.min(sg.x2))..=bin(sg.x1.max(sg.x2)) {
                if b >= 0 && b < nb {
                    prof[b as usize] += 1.0;
                }
            }
        }
        let mut busy: Vec<f64> = prof.iter().copied().filter(|&c| c > 0.0).collect();
        js_sort(&mut busy, |a, b| a - b);
        let typical = if busy.is_empty() { 0.0 } else { busy[busy.len() >> 1] };
        let gap_in = |xa: f64, xb: f64| -> Option<(f64, f64)> {
            let mut best: Option<(f64, f64)> = None;
            let mut b = bin(xa);
            while b + 4 <= bin(xb) {
                if b >= 0 && b + 4 <= nb {
                    let u = b as usize;
                    let m = (prof[u] + prof[u + 1] + prof[u + 2] + prof[u + 3]) / 4.0;
                    if best.is_none_or(|(bm, _)| m < bm) {
                        best = Some((m, x0s + (b + 2) as f64 * BIN));
                    }
                }
                b += 1;
            }
            best
        };
        for i in 0..row.len().saturating_sub(1) {
            if let Some((_, gx)) = gap_in(views[row[i]].tx, views[row[i + 1]].tx) {
                views[row[i]].x1 = gx;
                views[row[i + 1]].x0 = gx;
            }
        }
        let last = *row.last().unwrap();
        let lim = right.min(views[last].x1);
        if let Some((gm, gx)) = gap_in(views[last].tx + 40.0, lim) {
            if gm < 0.1 * typical {
                let mut beyond = 0.0;
                let mut nan = false;
                let mut b = bin(gx) + 3;
                while b < bin(lim) && b < nb {
                    if b < 0 {
                        nan = true;
                    } else {
                        beyond += prof[b as usize];
                    }
                    b += 1;
                }
                if !nan && beyond > 4.0 * typical {
                    views[last].x1 = gx;
                }
            }
        }
    }
}

/// Where a clear gap runs up the drawing between x = xa and xb, from y0 to y1 (the emptiest stretch of 30 pt across,
/// every line but the sheet's frame counted): its x, or None when the drawing has no clear gap there.
pub fn clear_column_gap(pg: &Pg, xa: f64, xb: f64, y0: f64, y1: f64) -> Option<f64> {
    const BIN: f64 = 10.0;
    const SPAN: i64 = 3;
    let [x0s, _, x1s, _] = pg.view;
    let b0 = ((xa - x0s) / BIN).floor() as i64;
    let b1 = ((xb - x0s) / BIN).floor() as i64;
    if b1 - b0 < SPAN + 2 {
        return None;
    }
    let mut prof = vec![0f64; (b1 - b0 + 1) as usize];
    for sg in &pg.segs {
        if (sg.x2 - sg.x1).abs() > 0.6 * (x1s - x0s) {
            continue;
        }
        if sg.y1.max(sg.y2) < y0 || sg.y1.min(sg.y2) > y1 {
            continue;
        }
        let lo = ((sg.x1.min(sg.x2) - x0s) / BIN).floor() as i64;
        let hi = ((sg.x1.max(sg.x2) - x0s) / BIN).floor() as i64;
        for b in lo.max(b0)..=hi.min(b1) {
            prof[(b - b0) as usize] += 1.0;
        }
    }
    let mut busy: Vec<f64> = prof.iter().copied().filter(|&c| c > 0.0).collect();
    js_sort(&mut busy, |a, b| a - b);
    let typical = if busy.is_empty() { 0.0 } else { busy[busy.len() >> 1] };
    if typical == 0.0 {
        return None;
    }
    let mut best: Option<(f64, f64)> = None;
    let mut b = 1i64;
    while b + SPAN < prof.len() as i64 - 1 {
        let mut m = 0.0;
        for k in 0..SPAN {
            m += prof[(b + k) as usize];
        }
        m /= SPAN as f64;
        if best.is_none_or(|(bm, _)| m < bm) {
            best = Some((m, x0s + ((b0 + b) as f64 + SPAN as f64 / 2.0) * BIN));
        }
        b += 1;
    }
    match best {
        Some((m, x)) if m <= 0.05 * typical => Some(x),
        _ => None,
    }
}

/// The plans a reviewer marked on a sheet (a box on the sheet and its scale), put among its views: each a view of its
/// own (`manual`); a view the engine found inside the box, or mostly over it, gives way.
pub fn apply_sheet_plans(sheet: &Sheet, list: &[([f64; 4], f64, String, String)]) -> Sheet {
    let ok: Vec<&([f64; 4], f64, String, String)> = list.iter().filter(|m| m.0.iter().all(|v| v.is_finite()) && m.1 > 0.0).collect();
    if ok.is_empty() {
        return sheet.clone();
    }
    let boxes: Vec<[f64; 4]> = ok.iter().map(|m| [m.0[0].min(m.0[2]), m.0[1].min(m.0[3]), m.0[0].max(m.0[2]), m.0[1].max(m.0[3])]).collect();
    let area = |b: [f64; 4]| (b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0);
    let over = |a: [f64; 4], b: [f64; 4]| area([a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]);
    let gives_way = |v: &View| {
        boxes.iter().any(|&b| {
            let below = 0.15 * (b[3] - b[1]);
            if v.tx >= b[0] && v.tx <= b[2] && v.ty >= b[1] - below && v.ty <= b[3] {
                return true;
            }
            let va = [v.x0, v.y0, v.x1, v.y1];
            let a = area(va);
            va.iter().all(|x| x.is_finite()) && over(va, b) >= 0.4 * (if a == 0.0 { f64::INFINITY } else { a }).min(area(b))
        })
    };
    let mut views: Vec<View> = sheet.views.iter().filter(|v| !gives_way(v)).cloned().collect();
    for (i, m) in ok.iter().enumerate() {
        let [x0, y0, x1, y1] = boxes[i];
        let title = if !m.3.trim().is_empty() { m.3.trim().to_string() } else if !sheet.title.is_empty() { sheet.title.clone() } else { "Plan".into() };
        views.push(View { title, scale: if m.2.is_empty() { scale_text(m.1) } else { m.2.clone() }, pt_per_ft: Some(m.1), tx: (x0 + x1) / 2.0, ty: y0, x0, y0, x1, y1, manual: true, ..Default::default() });
    }
    let mut out = Sheet { kind: "plan".into(), views, ..sheet.clone() };
    out.extra.insert("manual".into(), Value::Bool(true));
    if sheet.kind != "plan" {
        out.extra.insert("kindRead".into(), Value::String(sheet.kind.clone()));
    }
    out
}

/// The view of a sheet a point sits in (the one with the point inside its area, else the nearest title).
pub fn view_at(sheet: &Sheet, x: f64, y: f64) -> Option<&View> {
    let inside: Vec<&View> = sheet.views.iter().filter(|v| x >= v.x0 && x <= v.x1 && y >= v.y0 && y <= v.y1).collect();
    let list: Vec<&View> = if inside.is_empty() { sheet.views.iter().collect() } else { inside };
    let mut best = None;
    let mut bd = f64::INFINITY;
    for v in list {
        let d = (v.tx - x).jhypot((v.ty - y).max(0.0));
        if d < bd {
            bd = d;
            best = Some(v);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_say_their_kinds() {
        assert_eq!(kind_of("MECHANICAL DUCTWORK AND PIPING", ""), "plan");
        assert_eq!(kind_of("DUCTWORK DETAILS", ""), "detail");
        assert_eq!(kind_of("MECHANICAL - SCHEDULES", ""), "schedule");
        assert_eq!(kind_of("MECHANICAL - LEGEND", ""), "legend");
        assert_eq!(kind_of("MECHANICAL PLAN, SCHEDULES AND DETAILS", ""), "plan", "a mixed title is a plan sheet");
        assert_eq!(kind_of("DEMOLITION PLAN", ""), "demo");
        assert_eq!(kind_of("", "MH-101"), "plan");
        assert_eq!(kind_of("", "M-101"), "other");
    }

    #[test]
    fn scales_read_as_points_per_foot() {
        assert_eq!(scale_of("SCALE: 1/8\" = 1'-0\"").unwrap().pt_per_ft, Some(9.0));
        assert_eq!(scale_of("1/4\" = 1'-0\"").unwrap().pt_per_ft, Some(18.0));
        assert_eq!(scale_of("1\" = 20'-0\"").unwrap().pt_per_ft, Some(3.6));
        assert_eq!(scale_of("SCALE: NTS").unwrap().pt_per_ft, None);
        // OCR's slash read as an I, and its marks lost
        assert_eq!(scale_of("1I8\" = 1'-0\"").unwrap().pt_per_ft, Some(9.0));
        assert_eq!(scale_of("3/16\" = 1-0\"").unwrap().pt_per_ft, Some(13.5));
        assert!(scale_of("AREA A").is_none());
        assert_eq!(scale_text(18.0), "1/4\" = 1'-0\"");
    }

    #[test]
    fn a_view_titled_as_a_plan_is_one() {
        assert!(titled_as_plan("HVAC FLOOR PLAN - AREA A"));
        assert!(!titled_as_plan("KEY PLAN"));
        assert!(!titled_as_plan("PIPING PLAN"));
        assert!(titled_as_plan("DUCTWORK AND PIPING PLAN"));
    }
}
