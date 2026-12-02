//! Compare With Earlier Set (the classic's engine/compare.js, the Changes list of ui/model.js changesList, and
//! Export Changes CSV): an earlier set and its revision - an addendum, a reissue, revised sheets - each read, compared
//! sheet by sheet. Sheets by their numbers; schedules by their kind and title, their rows by tag, their cells by
//! header; on each plan view read in both, the duct lines and air devices by WHERE they are (never by their names: a
//! line added renames the rest), as AlmostCAD TAKEOFF's corrections list them, in the words of a revision. What changed
//! becomes the Changes list, each change outlined on the revision's sheet and to check until accepted.

use crate::model::{Column, List, Model, Row, Status};
use almosttakeoff_model::{js_hypot, Pt, Rect};
use almosttakeoff_pipeline::SetResult;
use almosttakeoff_planread::PlanView;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

/// One change between the two sets.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change {
    pub id: String,
    /// 'sheet', 'schedule', 'run', 'device' or 'box'.
    pub group: &'static str,
    /// 'added', 'removed', 'resized', 'changed' or 'moved'.
    pub kind: &'static str,
    pub sheet: String,
    /// The page in the revision (an earlier sheet gone: its page in the earlier set, `old`).
    pub page: Option<usize>,
    pub old: bool,
    /// A plan view's title.
    pub view: String,
    pub what: String,
    /// Where, in the revision sheet's points.
    pub bx: Option<Rect>,
}

/// How many changes of each kind: added, removed, resized, changed, moved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Counts {
    pub added: usize,
    pub removed: usize,
    pub resized: usize,
    pub changed: usize,
    pub moved: usize,
}

/// The words compare.js keeps text in: upper case, anything but letters and digits one space, trimmed.
fn norm(s: &str) -> String {
    let up = s.to_uppercase();
    let mut out = String::new();
    let mut gap = false;
    for ch in up.chars() {
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(ch);
        } else {
            gap = true;
        }
    }
    out
}

fn sys_word(s: &str) -> String {
    match s {
        "SA" => "Supply".into(),
        "RA" => "Return".into(),
        "EA" => "Exhaust".into(),
        "OA" => "Outside air".into(),
        "TA" => "Transfer".into(),
        "" => "?".into(),
        x => x.into(),
    }
}

fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// Inches as feet and inches: 212 -> 17'-8".
fn ft_in(inches: f64) -> String {
    let t = js_round(inches.abs()) as i64;
    format!("{}'-{}\"", t / 12, t % 12)
}

/// A map keeping the first place of a key and its last value (a JS Map built from entries).
struct OrderMap<V> {
    keys: Vec<String>,
    at: HashMap<String, V>,
}

impl<V: Clone> OrderMap<V> {
    fn new(items: impl IntoIterator<Item = (String, V)>, first_wins: bool) -> Self {
        let mut keys = vec![];
        let mut at: HashMap<String, V> = HashMap::new();
        for (k, v) in items {
            if !at.contains_key(&k) {
                keys.push(k.clone());
                at.insert(k, v);
            } else if !first_wins {
                at.insert(k, v);
            }
        }
        OrderMap { keys, at }
    }
    fn get(&self, k: &str) -> Option<&V> {
        self.at.get(k)
    }
    fn has(&self, k: &str) -> bool {
        self.at.contains_key(k)
    }
    fn iter(&self) -> impl Iterator<Item = (&String, &V)> {
        self.keys.iter().map(move |k| (k, &self.at[k]))
    }
}

/// What changed between the earlier reading and the revision's. -> the changes, and how many of each kind.
pub fn compare_sets(before: &SetResult, after: &SetResult) -> (Vec<Change>, Counts) {
    let mut changes: Vec<Change> = vec![];
    let mut add = |mut c: Change| {
        c.id = format!("c{}", changes.len() + 1);
        changes.push(c);
    };
    // the sheets
    let sheets_of = |r: &SetResult| OrderMap::new(r.sheets.iter().filter(|s| !s.sheet.number.is_empty()).map(|s| (norm(&s.sheet.number), (s.sheet.number.clone(), s.sheet.title.clone(), s.n))), false);
    let (sb, sa) = (sheets_of(before), sheets_of(after));
    for (k, (number, title, n)) in sa.iter() {
        match sb.get(k) {
            None => add(Change { group: "sheet", kind: "added", sheet: number.clone(), page: Some(*n), what: format!("{number} {title} is new").trim().to_string(), ..Default::default() }),
            Some((_, bt, _)) if norm(bt) != norm(title) => add(Change {
                group: "sheet",
                kind: "changed",
                sheet: number.clone(),
                page: Some(*n),
                what: format!("{number}'s title: {} → {}", if bt.is_empty() { "-" } else { bt }, if title.is_empty() { "-" } else { title }),
                ..Default::default()
            }),
            _ => {}
        }
    }
    for (k, (number, title, n)) in sb.iter() {
        if !sa.has(k) {
            add(Change { group: "sheet", kind: "removed", sheet: number.clone(), page: Some(*n), old: true, what: format!("{number} {title} is no longer in the set").trim().to_string(), ..Default::default() });
        }
    }
    // the schedules: by kind and title, rows by tag, cells by header
    let sched_key = |s: &almosttakeoff_model::Schedule| format!("{}|{}", s.kind, norm(&s.title));
    let schedules_of = |r: &SetResult| OrderMap::new(r.schedules.iter().map(|s| (sched_key(s), s.clone())), true);
    let (hb, ha) = (schedules_of(before), schedules_of(after));
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    for (k, s) in ha.iter() {
        let title = if s.title.is_empty() { "a schedule".to_string() } else { s.title.clone() };
        let Some(b) = hb.get(k) else {
            add(Change { group: "schedule", kind: "added", sheet: s.sheet.clone(), page: Some(s.page), what: format!("{title} is new ({} row{})", s.rows.len(), plural(s.rows.len())), bx: s.bbox, ..Default::default() });
            continue;
        };
        let head = |sc: &almosttakeoff_model::Schedule| -> HashMap<String, String> { sc.columns.iter().map(|c| (c.key.clone(), if norm(&c.header).is_empty() { c.key.clone() } else { norm(&c.header) })).collect() };
        let (h_a, h_b) = (head(s), head(b));
        let rows_b = OrderMap::new(b.rows.iter().map(|r| (norm(&r.tag), r.clone())), false);
        let rows_a = OrderMap::new(s.rows.iter().map(|r| (norm(&r.tag), r.clone())), false);
        // (a row's cells in the order its schedule's columns write them, as the reading put them in)
        let cells_in_order = |row: &almosttakeoff_model::Row, sc: &almosttakeoff_model::Schedule| -> Vec<(String, String)> {
            let mut out: Vec<(String, String)> = vec![];
            for c in &sc.columns {
                if let Some(v) = row.cells.get(&c.key) {
                    if !out.iter().any(|(k, _)| *k == c.key) {
                        out.push((c.key.clone(), v.clone()));
                    }
                }
            }
            for (k, v) in &row.cells {
                if !out.iter().any(|(q, _)| q == k) {
                    out.push((k.clone(), v.clone()));
                }
            }
            out
        };
        for (tag, r) in rows_a.iter() {
            let Some(o) = rows_b.get(tag) else {
                add(Change { group: "schedule", kind: "added", sheet: s.sheet.clone(), page: Some(s.page), what: format!("{} is new on the {title}", r.tag), bx: s.bbox, ..Default::default() });
                continue;
            };
            let by_head = |row: &almosttakeoff_model::Row, sc: &almosttakeoff_model::Schedule, heads: &HashMap<String, String>| OrderMap::new(cells_in_order(row, sc).into_iter().map(|(key, v)| (heads.get(&key).cloned().unwrap_or(key), v.trim().to_string())), false);
            let (ca, cb) = (by_head(r, s, &h_a), by_head(o, b, &h_b));
            let mut diffs: Vec<(String, String, String)> = vec![];
            for (hd, v) in ca.iter() {
                if let Some(was) = cb.get(hd) {
                    if norm(was) != norm(v) {
                        diffs.push((hd.clone(), was.clone(), v.clone()));
                    }
                }
            }
            if !diffs.is_empty() {
                let dash = |t: &str| if t.is_empty() { "-".to_string() } else { t.to_string() };
                add(Change {
                    group: "schedule",
                    kind: "changed",
                    sheet: s.sheet.clone(),
                    page: Some(s.page),
                    what: format!("{} ({title}): {}", r.tag, diffs.iter().map(|(h, a, b)| format!("{h} {} → {}", dash(a), dash(b))).collect::<Vec<_>>().join("; ")),
                    bx: s.bbox,
                    ..Default::default()
                });
            }
        }
        for (tag, o) in rows_b.iter() {
            if !rows_a.has(tag) {
                add(Change { group: "schedule", kind: "removed", sheet: s.sheet.clone(), page: Some(s.page), what: format!("{} is no longer on the {title}", o.tag), bx: s.bbox, ..Default::default() });
            }
        }
    }
    for (k, b) in hb.iter() {
        if !ha.has(k) {
            add(Change { group: "schedule", kind: "removed", sheet: b.sheet.clone(), page: Some(b.page), old: !sa.has(&norm(&b.sheet)), what: format!("{} is no longer in the set", if b.title.is_empty() { "A schedule" } else { &b.title }), bx: b.bbox, ..Default::default() });
        }
    }
    // the plan views: by sheet and view title
    let view_key = |p: &PlanView| format!("{}|{}", norm(&p.sheet), norm(&p.view));
    let pb = OrderMap::new(before.plans.iter().enumerate().map(|(i, p)| (view_key(p), i)), false);
    for pa in &after.plans {
        let Some(&i) = pb.get(&view_key(pa)) else { continue };
        for c in view_changes(before, &before.plans[i], after, pa) {
            add(c);
        }
    }
    let mut counts = Counts::default();
    for c in &changes {
        match c.kind {
            "added" => counts.added += 1,
            "removed" => counts.removed += 1,
            "resized" => counts.resized += 1,
            "changed" => counts.changed += 1,
            _ => counts.moved += 1,
        }
    }
    (changes, counts)
}

// ---------------------------------------------------------------- a plan view's duct, boxes and devices

/// A duct size as AlmostCAD's takeoff keeps it.
#[derive(Clone, Debug, PartialEq)]
struct Size {
    shape: &'static str,
    w: f64,
    d: f64,
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        Value::String(s) if !s.trim().is_empty() => s.trim().parse::<f64>().ok().filter(|x| x.is_finite()),
        _ => None,
    }
}

/// job.js parseSize for what a design writes: [w, d], [w, d, 'o'], [dia], a number, { shape, w, d }, or text.
fn parse_size(v: &Value) -> Option<Size> {
    match v {
        Value::Number(_) => num(v).filter(|x| *x > 0.0).map(|w| Size { shape: "round", w, d: w }),
        Value::Array(a) => {
            let x = a.first().and_then(num)?;
            if x <= 0.0 {
                return None;
            }
            let y = a.get(1).and_then(num);
            match y {
                Some(y) if a.len() > 1 && y > 0.0 => {
                    if a.get(2).and_then(Value::as_str).is_some_and(|t| t.trim().eq_ignore_ascii_case("o")) {
                        Some(Size { shape: "oval", w: x.max(y), d: x.min(y) })
                    } else {
                        Some(Size { shape: "rect", w: x, d: y })
                    }
                }
                _ => Some(Size { shape: "round", w: x, d: x }),
            }
        }
        Value::Object(o) => {
            let shape = o.get("shape").and_then(Value::as_str)?;
            let w = o.get("w").and_then(num)?;
            let d = o.get("d").and_then(num).unwrap_or(w);
            let shape = match shape {
                "rect" => "rect",
                "round" => "round",
                "oval" => "oval",
                _ => return None,
            };
            (w > 0.0 && d > 0.0).then_some(Size { shape, w, d: if shape == "round" { w } else { d } })
        }
        Value::String(t) => {
            static RX: std::sync::LazyLock<[regex::Regex; 3]> = std::sync::LazyLock::new(|| {
                let n = r"(\d+(?:\.\d+)?)";
                [
                    regex::Regex::new(&format!(r#"(?i)^{n}\s*"?\s*/\s*{n}\s*"?\s*(?:FO|ø|Ø)?"#)).unwrap(),
                    regex::Regex::new(&format!(r#"^{n}\s*"?\s*[xX×]\s*{n}\s*"?\s*(FO|ø|Ø)?"#)).unwrap(),
                    regex::Regex::new(&format!(r#"(?i)^{n}\s*"?\s*(?:Ø|ø|dia\.?|DIA\.?|rd)"#)).unwrap(),
                ]
            });
            let t = t.replace(['“', '”', '″'], "\"").split_whitespace().collect::<Vec<_>>().join(" ");
            if let Some(m) = RX[0].captures(&t) {
                let (a, b) = (m[1].parse::<f64>().ok()?, m[2].parse::<f64>().ok()?);
                return Some(Size { shape: "oval", w: a.max(b), d: a.min(b) });
            }
            if let Some(m) = RX[1].captures(&t) {
                let (a, b) = (m[1].parse::<f64>().ok()?, m[2].parse::<f64>().ok()?);
                return Some(if m.get(3).is_some() { Size { shape: "oval", w: a.max(b), d: a.min(b) } } else { Size { shape: "rect", w: a, d: b } });
            }
            let m = RX[2].captures(&t)?;
            let a = m[1].parse::<f64>().ok()?;
            Some(Size { shape: "round", w: a, d: a })
        }
        _ => None,
    }
}

/// job.js sizeText: "12×10", "37×28 FO", "8Ø".
fn size_text(s: Option<&Size>) -> String {
    let Some(s) = s else { return String::new() };
    let f = |v: f64| if v.fract() == 0.0 { format!("{}", v as i64) } else { crate::model::js_num((v * 100.0).round() / 100.0) };
    match s.shape {
        "round" => format!("{}Ø", f(s.w)),
        "oval" => format!("{}×{} FO", f(s.w), f(s.d)),
        _ => format!("{}×{}", f(s.w), f(s.d)),
    }
}

/// corrections.js sizeWord: "12x10", "37x28 FO", "8Ø", '?'.
fn size_word(s: Option<&Size>) -> String {
    match s {
        None => "?".into(),
        Some(s) if s.shape == "round" => format!("{}Ø", crate::model::js_num(s.w)),
        Some(s) => format!("{}x{}{}", crate::model::js_num(s.w), crate::model::js_num(s.d), if s.shape == "oval" { " FO" } else { "" }),
    }
}

/// A duct line as the takeoff keeps it (the parts the compare reads): its name, system, points (inches of the
/// view), each piece's size.
#[derive(Clone, Debug)]
struct JRun {
    id: String,
    sys: String,
    pts: Vec<Pt>,
    sizes: Vec<Option<Size>>,
}

#[derive(Clone, Debug)]
struct JTerm {
    tag: String,
    sys: String,
    ty: String,
    cfm: Option<f64>,
    xy: Pt,
}

#[derive(Clone, Debug)]
struct JVav {
    tag: String,
    xy: Pt,
}

#[derive(Clone, Debug, Default)]
struct Job {
    runs: Vec<JRun>,
    terminals: Vec<JTerm>,
    vavs: Vec<JVav>,
}

const FT: f64 = 12.0;
const SYSTEMS: [&str; 5] = ["SA", "RA", "EA", "OA", "TA"];

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Null => String::new(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn xy_in(v: &Value) -> Option<Pt> {
    let a = v.as_array().filter(|a| a.len() >= 2)?;
    Some([num(&a[0])? * FT, num(&a[1])? * FT])
}

/// The system a word names (its code, label or word, any case), else none (job.js airSystemOf).
fn air_system_of(t: &str) -> Option<&'static str> {
    let t = t.trim().to_lowercase();
    [("SA", "supply"), ("RA", "return"), ("EA", "exhaust"), ("OA", "outside air"), ("TA", "transfer")].iter().find(|(k, w)| t == k.to_lowercase() || t == *w).map(|(k, _)| *k)
}

/// An air type's service as job.js parseAirType reads it.
fn type_service(v: &Value) -> &'static str {
    if let Some(o) = v.as_object() {
        let s = o.get("service").map(text).unwrap_or_default().to_uppercase();
        return if s.starts_with("RET") {
            "RA"
        } else if s.starts_with("EX") {
            "EA"
        } else if s.starts_with("TRA") {
            "TA"
        } else {
            "SA"
        };
    }
    let t = text(v).to_lowercase();
    if t.contains("exhaust") {
        "EA"
    } else if t.contains("return") || t.contains("transfer") {
        "RA"
    } else {
        "SA"
    }
}

/// A design takeoff as AlmostCAD reads it into its takeoff (job.js normalizeJob, the parts the compare reads).
fn job_of(d: &Value) -> Job {
    let mut job = Job::default();
    for r in d["runs"].as_array().into_iter().flatten() {
        let pts: Vec<Pt> = r["pts"].as_array().into_iter().flatten().filter_map(xy_in).collect();
        let id = text(&r["id"]);
        if id.is_empty() || pts.len() < 2 {
            continue;
        }
        let sizes: Vec<Option<Size>> = r["sizes"].as_array().into_iter().flatten().map(parse_size).collect();
        let mut segs = vec![];
        for i in 0..pts.len() - 1 {
            let s = sizes.get(i.min(sizes.len().saturating_sub(1))).cloned().flatten().or_else(|| sizes.iter().find_map(|s| s.clone()));
            segs.push(s);
        }
        if segs.iter().any(Option::is_none) {
            continue;
        }
        let s = text(&r["sys"]).to_uppercase();
        let mut sys = if SYSTEMS.contains(&s.as_str()) { s } else { "SA".into() };
        if let Some(k) = air_system_of(&text(&r["scope"]["system"])) {
            sys = k.into();
        }
        job.runs.push(JRun { id, sys, pts, sizes: segs });
    }
    for v in d["vavs"].as_array().into_iter().flatten() {
        if let (Some(xy), tag) = (xy_in(&v["xy"]), text(&v["tag"])) {
            if !tag.is_empty() {
                job.vavs.push(JVav { tag, xy });
            }
        }
    }
    let types = &d["air_types"];
    for t in d["terminals"].as_array().into_iter().flatten() {
        let (Some(xy), tag) = (xy_in(&t["xy"]), text(&t["tag"])) else { continue };
        if tag.is_empty() {
            continue;
        }
        let ty = text(&t["type"]);
        let s = text(&t["sys"]).to_uppercase();
        let sys = if SYSTEMS.contains(&s.as_str()) {
            s
        } else {
            match types.get(&ty).filter(|v| !v.is_null()) {
                Some(v) => type_service(v).into(),
                None => "SA".into(),
            }
        };
        job.terminals.push(JTerm { tag, sys, ty, cfm: num(&t["cfm"]), xy });
    }
    job
}

fn dist(a: Pt, b: Pt) -> f64 {
    js_hypot(a[0] - b[0], a[1] - b[1])
}

fn seg_dist(p: Pt, a: Pt, b: Pt) -> f64 {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = vx * vx + vy * vy;
    let t = if l2 != 0.0 { (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    dist(p, [a[0] + t * vx, a[1] + t * vy])
}

/// How far polyline A strays from polyline B: its farthest point (sampled every foot) from B. Inches.
fn away_from(a: &[Pt], b: &[Pt]) -> f64 {
    let mut worst: f64 = 0.0;
    for i in 0..a.len().saturating_sub(1) {
        let (p0, p1) = (a[i], a[i + 1]);
        let n = (dist(p0, p1) / 12.0).ceil().max(1.0) as usize;
        for k in 0..=n {
            let p = [p0[0] + ((p1[0] - p0[0]) * k as f64) / n as f64, p0[1] + ((p1[1] - p0[1]) * k as f64) / n as f64];
            let mut d = f64::INFINITY;
            for j in 0..b.len().saturating_sub(1) {
                d = d.min(seg_dist(p, b[j], b[j + 1]));
            }
            worst = worst.max(d);
        }
    }
    worst
}

fn length_of(pts: &[Pt]) -> f64 {
    pts.windows(2).map(|w| dist(w[1], w[0])).sum()
}

/// The revision's duct lines matched to the earlier ones by place (compare.js matchLines). -> revision id -> earlier id
fn match_lines(after: &Job, before: &Job, tol: f64) -> OrderMap<String> {
    let mut pairs: Vec<(String, String, f64)> = vec![];
    for a in &after.runs {
        for b in &before.runs {
            let (la, lb) = (length_of(&a.pts), length_of(&b.pts));
            let ratio = la.min(lb) / 1e-9_f64.max(la.max(lb));
            if ratio < 0.5 {
                continue;
            }
            let d = if la <= lb { away_from(&a.pts, &b.pts) } else { away_from(&b.pts, &a.pts) };
            if d > tol {
                continue;
            }
            pairs.push((a.id.clone(), b.id.clone(), d + (1.0 - ratio) * tol));
        }
    }
    greedy(pairs)
}

/// The revision's air devices matched to the earlier ones by place, nearest first, within 30" (evalscore.js
/// matchTerminals).
fn match_terminals(after: &Job, before: &Job, tol: f64) -> OrderMap<String> {
    let mut pairs: Vec<(String, String, f64)> = vec![];
    for f in &after.terminals {
        for c in &before.terminals {
            let d = dist(f.xy, c.xy);
            if d <= tol {
                pairs.push((f.tag.clone(), c.tag.clone(), d));
            }
        }
    }
    greedy(pairs)
}

/// Pairs taken best first, one to one (a stable sort, as JS's).
fn greedy(mut pairs: Vec<(String, String, f64)>) -> OrderMap<String> {
    pairs.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
    let mut map: Vec<(String, String)> = vec![];
    let mut taken: HashSet<String> = HashSet::new();
    for (a, b, _) in pairs {
        if map.iter().any(|(x, _)| *x == a) || taken.contains(&b) {
            continue;
        }
        taken.insert(b.clone());
        map.push((a, b));
    }
    OrderMap::new(map, true)
}

/// The names a list takes from a match (evalscore.js renameRuns / renameTerminals): the earlier name, else
/// "<name>*" (never an earlier one's).
fn renamed(ids: &[String], map: &OrderMap<String>) -> Vec<String> {
    let used: HashSet<String> = map.iter().map(|(_, v)| v.clone()).collect();
    let name_of = |id: &str| -> String {
        if let Some(v) = map.get(id) {
            return v.clone();
        }
        let mut n = format!("{id}*");
        while used.contains(&n) {
            n.push('*');
        }
        n
    };
    // (a JS Map of names by id: the last of two of one id names both)
    let names: HashMap<String, String> = ids.iter().map(|id| (id.clone(), name_of(id))).collect();
    ids.iter().map(|id| names[id].clone()).collect()
}

/// corrections.js corrections, the kinds the compare reads: (kind, item, before xy, after xy).
fn corrections(read: &Job, now: &Job) -> Vec<(&'static str, String, Option<Pt>, Option<Pt>)> {
    let mut items = vec![];
    let r = OrderMap::new(read.runs.iter().map(|x| (x.id.clone(), x.clone())), false);
    let n = OrderMap::new(now.runs.iter().map(|x| (x.id.clone(), x.clone())), false);
    let uniq = |r: &JRun, f: &dyn Fn(Option<&Size>) -> String| {
        let mut seen: Vec<String> = vec![];
        for s in &r.sizes {
            let t = f(s.as_ref());
            if !seen.contains(&t) {
                seen.push(t);
            }
        }
        seen.join(" > ")
    };
    for (id, a) in r.iter() {
        let Some(b) = n.get(id) else {
            items.push(("line-deleted", id.clone(), None, None));
            continue;
        };
        if a.sys != b.sys {
            items.push(("system", id.clone(), None, None));
        }
        if uniq(a, &size_word) != uniq(b, &size_word) {
            items.push(("size", id.clone(), None, None));
        }
        if a.pts.len() != b.pts.len() {
            items.push(("reshaped", id.clone(), None, None));
        } else {
            let same = a.pts.iter().zip(&b.pts).map(|(p, q)| dist(*p, *q)).fold(f64::NEG_INFINITY, f64::max);
            let flip = a.pts.iter().zip(b.pts.iter().rev()).map(|(p, q)| dist(*p, *q)).fold(f64::NEG_INFINITY, f64::max);
            if same.min(flip) > 6.0 {
                items.push(("moved", id.clone(), None, None));
            }
        }
    }
    for (id, _) in n.iter() {
        if !r.has(id) {
            items.push(("line-drawn", id.clone(), None, None));
        }
    }
    let vr = OrderMap::new(read.vavs.iter().map(|v| (v.tag.clone(), v.clone())), false);
    let vn = OrderMap::new(now.vavs.iter().map(|v| (v.tag.clone(), v.clone())), false);
    for (tag, a) in vr.iter() {
        match vn.get(tag) {
            None => items.push(("box-deleted", tag.clone(), None, None)),
            Some(b) if dist(a.xy, b.xy) > 6.0 => items.push(("box-moved", tag.clone(), Some(a.xy), Some(b.xy))),
            _ => {}
        }
    }
    for (tag, _) in vn.iter() {
        if !vr.has(tag) {
            items.push(("box-added", tag.clone(), None, None));
        }
    }
    let tr = OrderMap::new(read.terminals.iter().map(|t| (t.tag.clone(), t.clone())), false);
    let tn = OrderMap::new(now.terminals.iter().map(|t| (t.tag.clone(), t.clone())), false);
    for (tag, a) in tr.iter() {
        let Some(b) = tn.get(tag) else {
            items.push(("device-deleted", tag.clone(), None, None));
            continue;
        };
        if a.sys != b.sys {
            items.push(("system", tag.clone(), None, None));
        }
    }
    for (tag, _) in tn.iter() {
        if !tr.has(tag) {
            items.push(("device-added", tag.clone(), None, None));
        }
    }
    items
}

/// One plan view's duct, boxes and air devices compared (the earlier reading pb, the revision's pa).
fn view_changes(before: &SetResult, pb: &PlanView, after: &SetResult, pa: &PlanView) -> Vec<Change> {
    let mut out = vec![];
    let opts = almosttakeoff_exports::DesignOpts::default();
    let (db, da) = (almosttakeoff_exports::design_takeoff(before, pb, &opts), almosttakeoff_exports::design_takeoff(after, pa, &opts));
    let jb = job_of(&almosttakeoff_exports::for_almostcad(&db, &before.air_types));
    let ja = job_of(&almosttakeoff_exports::for_almostcad(&da, &after.air_types));
    let [oxa, oya] = almosttakeoff_exports::design_origin(pa);
    let [oxb, oyb] = almosttakeoff_exports::design_origin(pb);
    let (Some(ppfa), Some(ppfb)) = (pa.pt_per_ft.filter(|v| *v > 0.0), pb.pt_per_ft.filter(|v| *v > 0.0)) else { return out };
    // the revision's view in the earlier one's frame
    let to_b = |p: Pt| [((oxa + (p[0] / 12.0) * ppfa) - oxb) / ppfb * 12.0, ((oya + (p[1] / 12.0) * ppfa) - oyb) / ppfb * 12.0];
    let mut ja2 = ja.clone();
    for r in ja2.runs.iter_mut() {
        r.pts = r.pts.iter().map(|p| to_b(*p)).collect();
    }
    for t in ja2.terminals.iter_mut() {
        t.xy = to_b(t.xy);
    }
    for v in ja2.vavs.iter_mut() {
        v.xy = to_b(v.xy);
    }
    let run_map = match_lines(&ja2, &jb, 18.0);
    let term_map = match_terminals(&ja2, &jb, 30.0);
    let mut named = ja2.clone();
    let run_names = renamed(&ja2.runs.iter().map(|r| r.id.clone()).collect::<Vec<_>>(), &run_map);
    for (r, n) in named.runs.iter_mut().zip(&run_names) {
        r.id = n.clone();
    }
    let term_names = renamed(&ja2.terminals.iter().map(|t| t.tag.clone()).collect::<Vec<_>>(), &term_map);
    for (t, n) in named.terminals.iter_mut().zip(&term_names) {
        t.tag = n.clone();
    }
    // a revision's line or device by the name it has now
    let run_now = OrderMap::new(ja.runs.iter().enumerate().map(|(i, r)| (named.runs[i].id.clone(), r.clone())), false);
    let term_now = OrderMap::new(ja.terminals.iter().enumerate().map(|(i, t)| (named.terminals[i].tag.clone(), t.clone())), false);
    let run_b = OrderMap::new(jb.runs.iter().map(|r| (r.id.clone(), r.clone())), false);
    let term_b = OrderMap::new(jb.terminals.iter().map(|t| (t.tag.clone(), t.clone())), false);
    let vav_a = OrderMap::new(ja.vavs.iter().map(|v| (v.tag.clone(), v.clone())), false);
    let vav_b = OrderMap::new(jb.vavs.iter().map(|v| (v.tag.clone(), v.clone())), false);
    let pt_a = |p: &Pt| [oxa + (p[0] / 12.0) * ppfa, oya + (p[1] / 12.0) * ppfa];
    let pt_b = |p: &Pt| [oxb + (p[0] / 12.0) * ppfb, oyb + (p[1] / 12.0) * ppfb];
    let box_of = |pts: &[Pt], pt: &dyn Fn(&Pt) -> Pt, pad: f64| -> Rect {
        let p: Vec<Pt> = pts.iter().map(pt).collect();
        let r = |v: f64| js_round(v * 10.0) / 10.0;
        [
            r(p.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min) - pad),
            r(p.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min) - pad),
            r(p.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max) + pad),
            r(p.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max) + pad),
        ]
    };
    let base = Change { sheet: pa.sheet.clone(), page: Some(pa.page), view: pa.view.clone(), ..Default::default() };
    let sizes_of = |r: &JRun| {
        let mut seen: Vec<String> = vec![];
        for s in &r.sizes {
            let t = size_text(s.as_ref());
            if !seen.contains(&t) {
                seen.push(t);
            }
        }
        seen.join(" > ")
    };
    let len = |r: &JRun| length_of(&r.pts);
    let mut seen: HashSet<String> = HashSet::new();
    for (kind, item, before_xy, after_xy) in corrections(&jb, &named) {
        if !seen.insert(format!("{kind}|{item}")) {
            continue;
        }
        let ch = |group: &'static str, kind: &'static str, what: String, bx: Rect| Change { group, kind, what, bx: Some(bx), ..base.clone() };
        match kind {
            "line-deleted" => {
                if let Some(r) = run_b.get(&item) {
                    out.push(ch("run", "removed", format!("{} ({}, {}, {}) is gone", r.id, sys_word(&r.sys), sizes_of(r), ft_in(len(r))), box_of(&r.pts, &pt_b, 6.0)));
                }
            }
            "line-drawn" => {
                if let Some(r) = run_now.get(&item) {
                    out.push(ch("run", "added", format!("{} ({}, {}, {}) is new", r.id, sys_word(&r.sys), sizes_of(r), ft_in(len(r))), box_of(&r.pts, &pt_a, 6.0)));
                }
            }
            "size" => {
                if let (Some(r), Some(o)) = (run_now.get(&item), run_b.get(&item)) {
                    let name = if o.id == r.id { r.id.clone() } else { format!("{} (was {})", r.id, o.id) };
                    out.push(ch("run", "resized", format!("{name}: {} → {}", sizes_of(o), sizes_of(r)), box_of(&r.pts, &pt_a, 6.0)));
                }
            }
            "system" => {
                let o = run_b.get(&item).map(|o| o.sys.clone()).or_else(|| term_b.get(&item).map(|t| t.sys.clone()));
                match (run_now.get(&item), term_now.get(&item), o) {
                    (Some(r), _, Some(o)) => out.push(ch("run", "changed", format!("{}: {} → {}", r.id, sys_word(&o), sys_word(&r.sys)), box_of(&r.pts, &pt_a, 6.0))),
                    (None, Some(t), Some(o)) => out.push(ch("device", "changed", format!("{}: {} → {}", t.tag, sys_word(&o), sys_word(&t.sys)), box_of(&[t.xy], &pt_a, 12.0))),
                    _ => {}
                }
            }
            "reshaped" | "moved" => {
                let (Some(r), Some(o)) = (run_now.get(&item), run_b.get(&item)) else { continue };
                let dl = len(r) - len(o);
                if dl.abs() >= 24.0 {
                    out.push(ch("run", "moved", format!("{} is {} {} ({} → {})", r.id, ft_in(dl), if dl > 0.0 { "longer" } else { "shorter" }, ft_in(len(o)), ft_in(len(r))), box_of(&r.pts, &pt_a, 6.0)));
                } else if kind == "moved" {
                    out.push(ch("run", "moved", format!("{} moved over", r.id), box_of(&r.pts, &pt_a, 6.0)));
                }
            }
            "box-deleted" => {
                if let Some(v) = vav_b.get(&item) {
                    out.push(ch("box", "removed", format!("{} is gone", v.tag), box_of(&[v.xy], &pt_b, 18.0)));
                }
            }
            "box-added" => {
                if let Some(v) = vav_a.get(&item) {
                    out.push(ch("box", "added", format!("{} is new", v.tag), box_of(&[v.xy], &pt_a, 18.0)));
                }
            }
            "box-moved" => {
                if let Some(v) = vav_a.get(&item) {
                    let (a, b) = (after_xy.unwrap_or([0.0, 0.0]), before_xy.unwrap_or([0.0, 0.0]));
                    out.push(ch("box", "moved", format!("{} moved {}", v.tag, ft_in(js_hypot(a[0] - b[0], a[1] - b[1]))), box_of(&[v.xy], &pt_a, 18.0)));
                }
            }
            "device-deleted" => {
                if let Some(t) = term_b.get(&item) {
                    out.push(ch("device", "removed", format!("{}{} is gone", t.tag, if t.ty.is_empty() { String::new() } else { format!(" (type {})", t.ty) }), box_of(&[t.xy], &pt_b, 12.0)));
                }
            }
            "device-added" => {
                if let Some(t) = term_now.get(&item) {
                    out.push(ch("device", "added", format!("{}{} is new", t.tag, if t.ty.is_empty() { String::new() } else { format!(" (type {})", t.ty) }), box_of(&[t.xy], &pt_a, 12.0)));
                }
            }
            _ => {}
        }
    }
    // the air devices' own values: type and CFM
    for (tag, t) in term_now.iter() {
        let Some(o) = term_b.get(tag) else { continue };
        let mut d = vec![];
        if o.ty != t.ty {
            d.push(format!("type {} → {}", if o.ty.is_empty() { "-" } else { &o.ty }, if t.ty.is_empty() { "-" } else { &t.ty }));
        }
        if o.cfm != t.cfm {
            let c = |v: Option<f64>| v.map(crate::model::js_num).unwrap_or_else(|| "-".into());
            d.push(format!("{} → {} CFM", c(o.cfm), c(t.cfm)));
        }
        if !d.is_empty() {
            let name = if t.tag == o.tag { t.tag.clone() } else { format!("{} (was {})", t.tag, o.tag) };
            out.push(Change { group: "device", kind: "changed", what: format!("{name}: {}", d.join(", ")), bx: Some(box_of(&[t.xy], &pt_a, 12.0)), ..base.clone() });
        }
    }
    out
}

fn group_word(g: &str) -> &str {
    match g {
        "sheet" => "Sheet",
        "schedule" => "Schedule",
        "run" => "Duct line",
        "device" => "Air device",
        "box" => "VAV box",
        x => x,
    }
}

fn kind_word(k: &str) -> &str {
    match k {
        "added" => "New",
        "removed" => "Gone",
        "resized" => "Resized",
        "changed" => "Changed",
        "moved" => "Moved",
        x => x,
    }
}

/// The changes as the review's Changes list (ui/model.js changesList): each a row to check, its id from what it says
/// (an accept stays with it when the sets are compared again). file: the earlier set's name.
pub fn changes_list(changes: &[Change], file: &str) -> List {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let rows: Vec<Row> = changes
        .iter()
        .map(|c| {
            let mut h: u32 = 0;
            for ch in format!("{}|{}|{}|{}", c.group, c.kind, c.sheet, c.what).chars() {
                h = h.wrapping_mul(31).wrapping_add(ch as u32);
            }
            let base = format!("chg:{}", radix36(h));
            let k = seen.get(&base).copied().unwrap_or(0) + 1;
            seen.insert(base.clone(), k);
            let cells: BTreeMap<String, String> = [("kind", kind_word(c.kind)), ("group", group_word(c.group)), ("sheet", c.sheet.as_str()), ("what", c.what.as_str())].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
            Row {
                id: if k > 1 { format!("{base}.{k}") } else { base },
                list: "changes".into(),
                label: format!("{}: {}", kind_word(c.kind), group_word(c.group)),
                page: if c.old { None } else { c.page },
                sheet: c.sheet.clone(),
                plan: None,
                bx: c.bx.map(|b| [b[0].min(b[2]), b[1].min(b[3]), b[0].max(b[2]), b[1].max(b[3])]),
                line: None,
                cells,
                fields: vec![],
                status0: Status::Check,
                why: vec![],
                where_: if c.old { format!("{} (the earlier set only)", c.sheet) } else { format!("{} {}", c.sheet, c.view).trim().to_string() },
                sizes: None,
            }
        })
        .collect();
    let mut sheets: Vec<String> = vec![];
    for c in changes {
        if !c.sheet.is_empty() && !sheets.contains(&c.sheet) {
            sheets.push(c.sheet.clone());
        }
    }
    let column = |k: &str, l: &str| Column { key: k.into(), label: l.into(), num: false };
    List {
        id: "changes".into(),
        group: "changes".into(),
        kind: "changes".into(),
        label: "Changes".into(),
        title: format!("CHANGES SINCE {}", file.to_uppercase()).trim().to_string(),
        unit: "changes".into(),
        sheets,
        page: rows.iter().find_map(|r| r.page),
        bx: None,
        columns: vec![column("kind", "Change"), column("group", "What"), column("sheet", "Sheet"), column("what", "Details")],
        rows,
    }
}

/// A number in base 36 as JS's toString(36) writes it.
fn radix36(mut v: u32) -> String {
    if v == 0 {
        return "0".into();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = vec![];
    while v > 0 {
        out.push(digits[(v % 36) as usize]);
        v /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// The changes as a CSV (compare.js changesCsv): Change, What, Sheet, View, Details; CRLF line ends.
pub fn changes_csv(changes: &[Change]) -> String {
    let cell = |v: &str| {
        if v.contains(['"', ',', '\n']) || v.starts_with(['=', '+', '-', '@']) {
            format!("\"{}\"", v.replace('"', "\"\""))
        } else {
            v.to_string()
        }
    };
    let mut rows: Vec<Vec<String>> = vec![["Change", "What", "Sheet", "View", "Details"].iter().map(|s| s.to_string()).collect()];
    for c in changes {
        let mut k = c.kind.to_string();
        if let Some(f) = k.get_mut(0..1) {
            f.make_ascii_uppercase();
        }
        rows.push(vec![k, group_word(c.group).to_string(), c.sheet.clone(), c.view.clone(), c.what.clone()]);
    }
    format!("{}\r\n", rows.iter().map(|r| r.iter().map(|v| cell(v)).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\r\n"))
}

impl Model {
    /// The list put in (the one of its id there before replaced), its rows found by id.
    pub fn put_list(&mut self, list: List) {
        self.lists.retain(|l| l.id != list.id);
        self.lists.push(list);
        self.reindex();
    }

    /// A list taken out.
    pub fn take_list(&mut self, id: &str) {
        self.lists.retain(|l| l.id != id);
        self.reindex();
    }
}
