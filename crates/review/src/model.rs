//! The review's lists from a reading (the JS review screen's model.js buildModel): every schedule, the air devices,
//! duct runs, dampers, VAV boxes, legend symbols and rooms of the plan views, the characters no font names - each row
//! with where it sits on its sheet, what was read, what can be changed and whether it needs a look (and why).

use almosttakeoff_model::JsHypot;
use almosttakeoff_exports::{design_origin, designs_of};
use almosttakeoff_model::{Pt, Rect, Schedule};
use almosttakeoff_pipeline::{GlyphNote, SetResult};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

/// A row's state as the review shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Read,
    Check,
    Accepted,
    Edited,
    Omitted,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Read => "read",
            Status::Check => "check",
            Status::Accepted => "accepted",
            Status::Edited => "edited",
            Status::Omitted => "omitted",
        }
    }
    pub fn of_word(w: &str) -> Option<Status> {
        Some(match w {
            "read" => Status::Read,
            "check" => Status::Check,
            "accepted" => Status::Accepted,
            "edited" => Status::Edited,
            "omitted" => Status::Omitted,
            _ => return None,
        })
    }
}

/// What kind of value a cell takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldType {
    Num,
    Size,
    Text,
    Letter,
    Sys,
    Sizes,
    Char,
}

impl FieldType {
    pub fn word(self) -> &'static str {
        match self {
            FieldType::Num => "num",
            FieldType::Size => "size",
            FieldType::Text => "text",
            FieldType::Letter => "letter",
            FieldType::Sys => "sys",
            FieldType::Sizes => "sizes",
            FieldType::Char => "char",
        }
    }
}

/// A cell that can be changed.
#[derive(Clone, Debug, Serialize)]
pub struct Field {
    pub key: String,
    pub label: String,
    #[serde(rename = "type")]
    pub ty: FieldType,
    /// The schedule column whose reading rules check it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

fn field(key: &str, label: &str, ty: FieldType, rule: Option<&str>, hint: Option<&str>) -> Field {
    Field { key: key.into(), label: label.into(), ty, rule: rule.map(Into::into), hint: hint.map(Into::into) }
}

/// One row of a list.
#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub id: String,
    pub list: String,
    pub label: String,
    pub page: Option<usize>,
    pub sheet: String,
    /// The plan view it is on (plan lists).
    pub plan: Option<usize>,
    /// Where it is on its sheet, sheet points.
    #[serde(rename = "box")]
    pub bx: Option<Rect>,
    /// A duct run's points on its sheet.
    pub line: Option<Vec<Pt>>,
    pub cells: BTreeMap<String, String>,
    pub fields: Vec<Field>,
    /// Its state as read (before the review): read, check, or omitted (left out as existing).
    pub status0: Status,
    pub why: Vec<String>,
    #[serde(rename = "where")]
    pub where_: String,
    /// A duct run's sizes, one per piece, as the design writes them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sizes: Option<Vec<Value>>,
}

/// A column a list shows.
#[derive(Clone, Debug, Serialize)]
pub struct Column {
    pub key: String,
    pub label: String,
    pub num: bool,
}

/// One list of the review.
#[derive(Clone, Debug, Serialize)]
pub struct List {
    pub id: String,
    /// 'schedules', 'plans' or 'text'.
    pub group: String,
    pub kind: String,
    pub label: String,
    pub title: String,
    pub unit: String,
    pub sheets: Vec<String>,
    pub page: Option<usize>,
    #[serde(rename = "box")]
    pub bx: Option<Rect>,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
}

/// A sheet of the set as the review lists it.
#[derive(Clone, Debug, Serialize)]
pub struct SheetRow {
    pub n: usize,
    pub number: String,
    pub title: String,
    pub kind: String,
    pub kind_word: String,
    /// Taken for the takeoff (a plan, schedule or legend sheet, or one holding a schedule read).
    pub read: bool,
    pub chars_read: usize,
    pub chars_total: usize,
}

/// The review's lists of a reading.
#[derive(Clone, Debug, Default)]
pub struct Model {
    pub sheets: Vec<SheetRow>,
    pub lists: Vec<List>,
    by_id: HashMap<String, (usize, usize)>,
}

impl Model {
    /// A row by its id.
    pub fn row(&self, id: &str) -> Option<&Row> {
        self.by_id.get(id).map(|&(l, r)| &self.lists[l].rows[r])
    }
    /// The rows found by id again (after a list was put in or taken out). A row id twice: the last.
    pub fn reindex(&mut self) {
        let mut by_id = HashMap::new();
        for (li, l) in self.lists.iter().enumerate() {
            for (ri, r) in l.rows.iter().enumerate() {
                by_id.insert(r.id.clone(), (li, ri));
            }
        }
        self.by_id = by_id;
    }

    /// A list by its id.
    pub fn list(&self, id: &str) -> Option<&List> {
        self.lists.iter().find(|l| l.id == id)
    }
    /// Every row, list by list.
    pub fn rows(&self) -> impl Iterator<Item = (&List, &Row)> {
        self.lists.iter().flat_map(|l| l.rows.iter().map(move |r| (l, r)))
    }
}

fn kind_label(k: &str) -> Option<&'static str> {
    Some(match k {
        "air_device" => "Diffusers / grilles",
        "vav" => "VAV boxes",
        "fan" => "Fans",
        "rtu" => "Rooftop units",
        "heater" => "Heaters",
        "split" => "Split systems",
        "fcu" => "Fan coils",
        "uv" => "Unit ventilators",
        "coil" => "Duct coils / heaters",
        _ => return None,
    })
}
fn key_cols(k: &str) -> &'static [&'static str] {
    match k {
        "vav" => &["cooling_cfm_max", "cooling_cfm_min", "inlet_dia_in", "mbh", "gpm"],
        "air_device" => &["type", "face_in", "neck_in", "max_cfm", "service"],
        "fan" => &["cfm", "esp_in_wg", "hp_or_amps", "rpm", "service"],
        "rtu" => &["max_supply_cfm", "min_oa_cfm", "cooling_mbh", "heating_mbh", "tons"],
        "heater" => &["cfm", "mbh", "kw", "gpm", "type"],
        "split" => &["cfm", "cooling_mbh", "tons", "cooling_btuh", "heating_btuh"],
        "fcu" | "uv" => &["cfm", "min_oa_cfm", "esp_in_wg", "cooling_mbh", "heating_mbh"],
        "coil" => &["unit", "cfm", "face_size", "mbh", "kw"],
        _ => &[],
    }
}
fn col_label_of(key: &str) -> Option<&'static str> {
    Some(match key {
        "tag" | "symbol" => "Tag",
        "cooling_cfm_max" => "Max CFM",
        "cooling_cfm_min" => "Min",
        "inlet_dia_in" => "Inlet",
        "mbh" => "MBH",
        "gpm" => "GPM",
        "type" => "Type",
        "face_in" => "Face",
        "neck_in" => "Neck",
        "max_cfm" | "cfm" => "CFM",
        "service" => "Service",
        "esp_in_wg" => "ESP",
        "hp_or_amps" => "HP",
        "rpm" => "RPM",
        "max_supply_cfm" => "Supply CFM",
        "min_oa_cfm" => "OA CFM",
        "cooling_mbh" => "Cool MBH",
        "heating_mbh" => "Heat MBH",
        "tons" => "Tons",
        "kw" => "kW",
        "cooling_btuh" => "Cool BTUH",
        "heating_btuh" => "Heat BTUH",
        "unit" => "Unit",
        "face_size" => "Coil size",
        "face_vel" => "Face FPM",
        _ => return None,
    })
}
fn kind_word(k: &str) -> &'static str {
    match k {
        "plan" => "Plan",
        "schedule" => "Schedules",
        "legend" => "Legend",
        "detail" => "Details",
        "demo" => "Demolition",
        "piping" => "Piping",
        "controls" => "Controls",
        _ => "Other",
    }
}

static WORD_START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[a-z]").unwrap());
static SHOUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(Cfm|Mbh|Gpm|Rpm|Hp|Kw|Ewt|Lwt|Eat|Lat|Esp|Oa|Nc|Vav|Rtu|Ahu|Fpb)\b").unwrap());
static SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s[-–—]\s+(.+)$").unwrap());
static RESTATES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:AIR|DEVICES?|DIFFUSERS?|GRILLES?|REGISTERS?|OUTLETS?|SCHEDULES?|UNITS?|BOXES|BOX|TERMINALS?)\b").unwrap());
static WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
static NOT_SHOWN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"served|notes|model|mfr").unwrap());
static SUBSET_FONT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]{6}\+").unwrap());

/// A header as a short Title Case label ("COOLING CFM / MAX" -> "Cooling CFM / Max").
pub fn title_case(s: &str) -> String {
    let low = s.to_lowercase();
    let up = WORD_START.replace_all(&low, |m: &regex::Captures| m[0].to_uppercase());
    SHOUT.replace_all(&up, |m: &regex::Captures| m[0].to_uppercase()).into_owned()
}

/// The schedules' names in the lists: the kind's, with the sheet when the kind is on more than one sheet, and the part
/// of the title after its dash when one sheet has several of a kind.
pub fn schedule_labels(schedules: &[Schedule]) -> Vec<String> {
    let mut sheets: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut on_sheet: HashMap<(String, String), usize> = HashMap::new();
    for s in schedules {
        let v = sheets.entry(s.kind.as_str()).or_default();
        if !v.contains(&s.sheet.as_str()) {
            v.push(&s.sheet);
        }
        *on_sheet.entry((s.kind.clone(), s.sheet.clone())).or_default() += 1;
    }
    schedules
        .iter()
        .map(|s| {
            let Some(kl) = kind_label(&s.kind).filter(|_| s.kind != "other") else { return title_case(if s.title.is_empty() { "Schedule" } else { &s.title }) };
            let several = on_sheet[&(s.kind.clone(), s.sheet.clone())] > 1;
            let raw = if several { SECTION.captures(&s.title).map(|m| m[1].trim().to_string()).unwrap_or_default() } else { String::new() };
            let stripped = WS.replace_all(&RESTATES.replace_all(&raw, " "), " ").trim().to_string();
            let section = if stripped.is_empty() { raw } else { stripped };
            let sheet = if sheets[s.kind.as_str()].len() > 1 || (several && section.is_empty()) { s.sheet.clone() } else { String::new() };
            [kl.to_string(), if section.is_empty() { String::new() } else { title_case(&section) }, sheet].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ")
        })
        .collect()
}

/// A design takeoff's size ([w, d] / [dia] / [w, d, 'o']) as the shop writes it.
pub fn size_words(a: &Value) -> String {
    let Some(a) = a.as_array().filter(|a| !a.is_empty()) else { return String::new() };
    let t = |v: &Value| match v {
        Value::Number(n) => js_num(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => s.clone(),
        _ => String::new(),
    };
    if a.len() == 1 {
        return format!("{}Ø", t(&a[0]));
    }
    format!("{}×{}{}", t(&a[0]), t(&a[1]), if a.get(2).and_then(|v| v.as_str()) == Some("o") { " FO" } else { "" })
}

/// A run's sizes, one entry per change along it: "12×10 > 10×8 > 8Ø".
pub fn sizes_words(sizes: &[Value]) -> String {
    let mut out: Vec<String> = vec![];
    for s in sizes {
        let w = size_words(s);
        if !w.is_empty() && out.last() != Some(&w) {
            out.push(w);
        }
    }
    out.join(" > ")
}

/// What a run's labels say it is made of: "Aluminum; double wall (piece 1 of 2)".
pub fn made_words(r: &Value) -> String {
    let mat = match r["fab"]["material"].as_str() {
        Some("aluminum") => Some("Aluminum"),
        Some("stainless") => Some("Stainless"),
        Some("galvanized") => Some("Galvanized"),
        Some("black_iron") => Some("Black iron"),
        _ => None,
    };
    let walls: Vec<Option<&str>> = r["walls"].as_array().map(|a| a.iter().map(|v| v.as_str()).collect()).unwrap_or_default();
    let mut parts: Vec<String> = mat.map(|m| vec![m.to_string()]).unwrap_or_default();
    for (w, word) in [("double", "double wall"), ("lined", "lined")] {
        let at: Vec<usize> = walls.iter().enumerate().filter(|(_, x)| **x == Some(w)).map(|(i, _)| i + 1).collect();
        if at.is_empty() {
            continue;
        }
        parts.push(if at.len() == walls.len() { word.to_string() } else { format!("{word} (piece{} {} of {})", if at.len() > 1 { "s" } else { "" }, at.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "), walls.len()) });
    }
    parts.join("; ")
}

/// Feet and inches to the nearest inch: 23'-4".
pub fn feet_words(ft: f64) -> String {
    let inch = (ft * 12.0 + 0.5).floor() as i64;
    format!("{}'-{}\"", inch.div_euclid(12), inch.rem_euclid(12))
}

/// A number as JS writes it.
pub fn js_num(v: f64) -> String {
    almosttakeoff_exports::js_num(v)
}

/// Where a run starts or ends, in words.
fn end_words(e: &Value) -> String {
    let s = |k: &str| e[k].as_str().unwrap_or("").to_string();
    let down = |t: &str| t.to_lowercase().contains("down");
    match e["k"].as_str().unwrap_or("") {
        "" if e.is_null() => String::new(),
        "tap" => format!("tap on {}", s("on")),
        "drop" => {
            if !s("grille").is_empty() {
                format!("to {}", s("grille"))
            } else if down(&s("note")) {
                "duct down".into()
            } else {
                "to a grille".into()
            }
        }
        "vav_out" => format!("{} outlet", s("tag")),
        "vav_in" => format!("{} inlet", s("tag")),
        "cap" => "end cap".into(),
        "riser" => if down(&s("note")) { "duct down".into() } else { "duct up".into() },
        "unit" => if s("tag").is_empty() { "on a unit".into() } else { format!("on {}", s("tag")) },
        _ => {
            if e["existing"].as_bool() == Some(true) {
                "meets existing duct".into()
            } else if !s("note").is_empty() {
                format!("open ({})", s("note"))
            } else {
                "open end".into()
            }
        }
    }
}

fn accessory_label(t: &str) -> String {
    match t {
        "damper_sleeve_rect" => "Rect damper sleeve",
        "round_damper" => "Round damper blade",
        "oval_damper" => "Oval damper",
        "fire_damper" => "Fire damper",
        "smoke_damper" => "Smoke damper",
        "fire_smoke_damper" => "Combination fire / smoke damper",
        "motorized_damper" => "Motorized damper",
        "backdraft_damper" => "Backdraft damper",
        "straight_access_door" => "Straight, access door",
        "saddle_access_panel" => "Saddle access panel",
        "access_door" => "Access door (bought)",
        "duct_coil" => "Duct coil (bought)",
        "duct_heater" => "Electric duct heater (bought)",
        other => other,
    }
    .to_string()
}

/// A box with its corners in order, or None.
fn box4(b: Option<Rect>) -> Option<Rect> {
    let b = b?;
    b.iter().all(|v| v.is_finite()).then(|| [b[0].min(b[2]), b[1].min(b[3]), b[0].max(b[2]), b[1].max(b[3])])
}
fn box_of(v: &Value) -> Option<Rect> {
    let a = v.as_array().filter(|a| a.len() == 4)?;
    box4(Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?, a[3].as_f64()?]))
}

/// A schedule row's id: the schedule and its tag (its place when two rows share a tag).
pub fn sched_row_id(si: usize, tag: &str, ri: usize, seen: &mut HashMap<String, usize>) -> String {
    let base = format!("s{si}:{tag}");
    let n = seen.entry(base.clone()).or_insert(0);
    *n += 1;
    if *n == 1 { base } else { format!("{base}#{ri}") }
}

fn jtext(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) => js_num(n.as_f64().unwrap_or(0.0)),
        other => other.to_string(),
    }
}

/// The review's lists from a reading. `designs`: each plan view's design takeoff (as read: the review's edits apply on
/// top); None reads them.
pub fn build_model(result: &SetResult, file: &str) -> Model {
    let designs = designs_of(result, file);
    build_model_with(result, &designs)
}

pub fn build_model_with(result: &SetResult, designs: &[Option<Value>]) -> Model {
    let sheets: Vec<SheetRow> = result
        .sheets
        .iter()
        .map(|s| {
            let total: usize = s.fonts.iter().map(|f| f.glyphs).sum();
            SheetRow {
                n: s.n,
                number: if s.sheet.number.is_empty() { format!("p. {}", s.n) } else { s.sheet.number.clone() },
                title: s.sheet.title.clone(),
                kind: s.sheet.kind.clone(),
                kind_word: kind_word(&s.sheet.kind).into(),
                read: ["plan", "schedule", "legend"].contains(&s.sheet.kind.as_str()) || result.schedules.iter().any(|x| x.page == s.n),
                chars_read: total.saturating_sub(s.unknown),
                chars_total: total,
            }
        })
        .collect();
    let mut lists: Vec<List> = vec![];
    // the schedules
    let labels = schedule_labels(&result.schedules);
    for (si, s) in result.schedules.iter().enumerate() {
        let id = format!("s{si}");
        let first = s.columns.first().map(|c| c.key.clone()).unwrap_or_else(|| "tag".into());
        let mut shown: Vec<&almosttakeoff_model::Column> = s.columns.first().into_iter().collect();
        for k in key_cols(&s.kind) {
            if let Some(c) = s.columns.iter().find(|c| c.key == *k) {
                shown.push(c);
            }
        }
        for c in &s.columns {
            if shown.len() >= 6 {
                break;
            }
            if !shown.iter().any(|x| std::ptr::eq(*x, c)) && !NOT_SHOWN.is_match(&c.key) {
                shown.push(c);
            }
        }
        let col_label = |c: &almosttakeoff_model::Column| col_label_of(&c.key).map(String::from).unwrap_or_else(|| if c.header.is_empty() { c.key.clone() } else { title_case(&c.header).chars().take(28).collect() });
        let columns: Vec<Column> = shown.iter().take(6).enumerate().map(|(i, c)| Column { key: c.key.clone(), label: if i == 0 { "Tag".into() } else { col_label(c) }, num: c.ty != "text" && c.ty != "size" }).collect();
        let fields: Vec<Field> = s
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| Field {
                key: c.key.clone(),
                label: if i == 0 { "Tag".into() } else if c.header.is_empty() { c.key.clone() } else { title_case(&c.header) },
                ty: match c.ty.as_str() {
                    "int" | "num" | "nums" => FieldType::Num,
                    "size" => FieldType::Size,
                    _ => FieldType::Text,
                },
                rule: Some(c.key.clone()),
                hint: None,
            })
            .collect();
        let mut seen = HashMap::new();
        let rows: Vec<Row> = s
            .rows
            .iter()
            .enumerate()
            .map(|(ri, r)| {
                let mut cells = r.cells.clone();
                let tag = if r.tag.is_empty() { r.cells.get(&first).cloned().unwrap_or_default() } else { r.tag.clone() };
                cells.insert(first.clone(), tag);
                Row {
                    id: sched_row_id(si, &r.tag, ri, &mut seen),
                    list: id.clone(),
                    label: r.tag.clone(),
                    page: Some(s.page),
                    sheet: s.sheet.clone(),
                    plan: None,
                    bx: box4(r.bbox),
                    line: None,
                    cells,
                    fields: fields.clone(),
                    status0: if r.flags.is_empty() { Status::Read } else { Status::Check },
                    why: r.flags.clone(),
                    where_: format!("{} {}", s.sheet, s.title).trim().to_string(),
                    sizes: None,
                }
            })
            .collect();
        lists.push(List {
            id,
            group: "schedules".into(),
            kind: s.kind.clone(),
            label: labels[si].clone(),
            title: if s.title.is_empty() { labels[si].to_uppercase() } else { s.title.clone() },
            unit: if s.kind == "air_device" { "types".into() } else { "rows".into() },
            sheets: vec![s.sheet.clone()],
            page: Some(s.page),
            bx: box4(s.bbox),
            columns,
            rows,
        });
    }
    // the plan views (as the engine read them: the review's edits apply on top)
    let mut plan_rows: BTreeMap<&str, Vec<Row>> = ["devices", "runs", "vavs", "rooms", "marks", "symbols"].into_iter().map(|k| (k, vec![])).collect();
    for (pi, plan) in result.plans.iter().enumerate() {
        let Some(d) = designs.get(pi).and_then(|d| d.as_ref()) else { continue };
        let ppf = d["sheet"]["pt_per_ft"].as_f64().unwrap_or(9.0);
        let [ox, oy] = design_origin(plan);
        let pt = |v: &Value| -> Pt { [ox + v[0].as_f64().unwrap_or(0.0) * ppf, oy + v[1].as_f64().unwrap_or(0.0) * ppf] };
        let where_ = format!("{} {}", plan.sheet, plan.view).trim().to_string();
        let view_tag = if plan.mark.is_empty() { plan.sheet.clone() } else { format!("{} / {}", plan.sheet, plan.mark) };
        let base = |id: String, list: &str, label: String| Row { id, list: list.into(), label, page: Some(plan.page), sheet: plan.sheet.clone(), plan: Some(pi), bx: None, line: None, cells: BTreeMap::new(), fields: vec![], status0: Status::Read, why: vec![], where_: where_.clone(), sizes: None };
        let empty = vec![];
        let terms = d["terminals"].as_array().unwrap_or(&empty);
        let old = d["existing_terminals"].as_array().unwrap_or(&empty);
        for (t, is_old) in terms.iter().map(|x| (x, false)).chain(old.iter().map(|x| (x, true))) {
            let neck = result.air_type(t["type"].as_str().unwrap_or("")).and_then(|a| a.neck_in).filter(|n| *n != 0.0);
            let mut r = base(format!("p{pi}:{}:{}", if is_old { "te" } else { "t" }, jtext(&t["src"])), "devices", jtext(&t["tag"]));
            r.bx = box_of(&t["bbox"]);
            for (k, v) in [("tag", jtext(&t["tag"])), ("type", jtext(&t["type"])), ("cfm", jtext(&t["cfm"])), ("room", jtext(&t["room"])), ("vav", jtext(&t["vav"])), ("sys", jtext(&t["sys"])), ("sheet", view_tag.clone()), ("neck", neck.map(|n| format!("{}Ø", js_num(n))).unwrap_or_default()), ("how", jtext(&t["how"]))] {
                r.cells.insert(k.into(), v);
            }
            r.fields = vec![
                field("type", "Type", FieldType::Letter, None, Some("The letter in its tag, as on the air device schedule")),
                field("cfm", "CFM", FieldType::Num, Some("cfm"), None),
                field("room", "Room", FieldType::Text, None, None),
                field("vav", "VAV box", FieldType::Text, None, Some("The VAV box it is fed from (supply only)")),
            ];
            let confirmed = t["confidence"].as_str() == Some("confirmed");
            let flags: Vec<String> = t["flags"].as_array().map(|a| a.iter().map(jtext).collect()).unwrap_or_default();
            r.status0 = if is_old { Status::Omitted } else if confirmed { Status::Read } else { Status::Check };
            r.why = if is_old {
                flags
            } else if confirmed {
                vec![]
            } else if !flags.is_empty() {
                flags
            } else {
                vec![if t["cfm"].is_null() { "no CFM was read for it".into() } else { "the reading needs a look".into() }]
            };
            plan_rows.get_mut("devices").unwrap().push(r);
        }
        for run in d["runs"].as_array().unwrap_or(&empty) {
            let pts: Vec<&Value> = run["pts"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
            let len_ft: f64 = pts.windows(2).map(|w| (w[1][0].as_f64().unwrap_or(0.0) - w[0][0].as_f64().unwrap_or(0.0)).jhypot(w[1][1].as_f64().unwrap_or(0.0) - w[0][1].as_f64().unwrap_or(0.0))).sum();
            let line: Vec<Pt> = pts.iter().map(|p| pt(p)).collect();
            let sizes: Vec<Value> = run["sizes"].as_array().cloned().unwrap_or_default();
            let mut r = base(format!("p{pi}:r:{}", jtext(&run["src"])), "runs", jtext(&run["id"]));
            if !line.is_empty() {
                r.bx = Some([line.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min), line.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min), line.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max), line.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max)]);
            }
            for (k, v) in [("id", jtext(&run["id"])), ("sys", jtext(&run["sys"])), ("size", sizes_words(&sizes)), ("len", feet_words(len_ft)), ("from", end_words(&run["start"])), ("to", end_words(&run["end"])), ("sheet", view_tag.clone()), ("made", made_words(run))] {
                r.cells.insert(k.into(), v);
            }
            r.line = Some(line);
            r.sizes = Some(sizes);
            r.fields = vec![field("sys", "System", FieldType::Sys, None, None), field("size", "Sizes", FieldType::Sizes, None, None)];
            let confirmed = run["confidence"].as_str() == Some("confirmed");
            r.status0 = if confirmed { Status::Read } else { Status::Check };
            let note = jtext(&run["note"]);
            r.why = if confirmed { vec![] } else { vec![if note.is_empty() { "a size carried from a neighbor, or drawn without a label".into() } else { note }] };
            plan_rows.get_mut("runs").unwrap().push(r);
        }
        for run in d["runs"].as_array().unwrap_or(&empty) {
            for (k, a) in run["acc"].as_array().unwrap_or(&empty).iter().enumerate() {
                let [x, y] = pt(&a["xy"]);
                let mut r = base(format!("p{pi}:a:{}.{k}", jtext(&run["src"])), "marks", jtext(&a["mark"]));
                r.bx = Some([x - ppf, y - ppf, x + ppf, y + ppf]);
                for (kk, v) in [("mark", jtext(&a["mark"])), ("what", accessory_label(a["type"].as_str().unwrap_or(""))), ("run", jtext(&run["id"])), ("size", sizes_words(run["sizes"].as_array().unwrap_or(&empty))), ("sheet", view_tag.clone())] {
                    r.cells.insert(kk.into(), v);
                }
                let flag = jtext(&a["flag"]);
                r.status0 = if flag.is_empty() { Status::Read } else { Status::Check };
                r.why = if flag.is_empty() { vec![] } else { vec![flag] };
                plan_rows.get_mut("marks").unwrap().push(r);
            }
        }
        for v in d["vavs"].as_array().unwrap_or(&empty) {
            let mut r = base(format!("p{pi}:v:{}", jtext(&v["src"])), "vavs", jtext(&v["tag"]));
            r.bx = box_of(&v["bbox"]);
            for (k, val) in [("tag", jtext(&v["tag"])), ("max", jtext(&v["cfm"])), ("min", jtext(&v["min"])), ("inlet", jtext(&v["inlet"])), ("sheet", view_tag.clone())] {
                r.cells.insert(k.into(), val);
            }
            r.fields = vec![field("max", "Max CFM", FieldType::Num, Some("cooling_cfm_max"), None), field("min", "Min CFM", FieldType::Num, Some("cooling_cfm_min"), None), field("inlet", "Inlet", FieldType::Num, Some("inlet_dia_in"), Some("Round inlet, inches"))];
            let confirmed = v["confidence"].as_str() == Some("confirmed");
            r.status0 = if confirmed { Status::Read } else { Status::Check };
            r.why = if confirmed { vec![] } else { vec!["its tag is on no VAV schedule".into()] };
            plan_rows.get_mut("vavs").unwrap().push(r);
        }
        for (k, sy) in plan.symbols.iter().enumerate() {
            let sure = sy.hit >= sy.n;
            let own: Vec<&String> = result.legend.get(sy.li).map(|e| e.words.iter().collect()).unwrap_or_default();
            let mut letters: Vec<&str> = vec![];
            for w in &sy.words {
                if own.contains(&w) && !letters.contains(&w.as_str()) {
                    letters.push(w);
                }
            }
            let mut r = base(format!("p{pi}:sy:{k}"), "symbols", sy.name.clone());
            r.bx = box4(Some(sy.bx));
            let turned = if sy.rot != 0.0 { format!("{}°{}", js_num((sy.rot + 0.5).floor()), if sy.mirror { " mirrored" } else { "" }) } else if sy.mirror { "mirrored".into() } else { String::new() };
            for (kk, v) in [("name", sy.name.clone()), ("letters", letters.join(" ")), ("turned", turned), ("sheet", view_tag.clone())] {
                r.cells.insert(kk.into(), v);
            }
            r.status0 = if sure { Status::Read } else { Status::Check };
            r.why = if sure { vec![] } else { vec![format!("{} of its {} lines found here", sy.hit, sy.n)] };
            plan_rows.get_mut("symbols").unwrap().push(r);
        }
        let rm_box: HashMap<String, Rect> = plan.rooms.iter().map(|rm| (format!("{}|{}", rm.number, rm.name), rm.tag_box)).collect();
        for (ri, rm) in d["rooms"].as_array().unwrap_or(&empty).iter().enumerate() {
            let (number, name) = (jtext(&rm[0]), jtext(&rm[1]));
            let mut r = base(format!("p{pi}:rm:{ri}"), "rooms", number.clone());
            r.bx = box4(rm_box.get(&format!("{number}|{name}")).copied());
            r.cells.insert("number".into(), number);
            r.cells.insert("name".into(), name);
            r.cells.insert("sheet".into(), view_tag.clone());
            r.fields = vec![field("number", "Number", FieldType::Text, None, None), field("name", "Name", FieldType::Text, None, None)];
            plan_rows.get_mut("rooms").unwrap().push(r);
        }
    }
    let col = |k: &str, l: &str, num: bool| Column { key: k.into(), label: l.into(), num };
    let plan_lists: [(&str, &str, &str, Vec<Column>, &str); 6] = [
        ("devices", "Air devices", "AIR DEVICES ON THE PLANS", vec![col("tag", "Tag", false), col("type", "Type", false), col("cfm", "CFM", true), col("room", "Room", false), col("vav", "VAV", false), col("sheet", "Sheet", false)], "devices"),
        ("runs", "Duct runs", "DUCT RUNS ON THE PLANS", vec![col("id", "Run", false), col("sys", "Sys", false), col("size", "Size", false), col("len", "Length", true), col("to", "To", false), col("sheet", "Sheet", false)], "runs"),
        ("vavs", "VAV boxes (plans)", "VAV BOXES ON THE PLANS", vec![col("tag", "Tag", false), col("max", "Max CFM", true), col("min", "Min", true), col("inlet", "Inlet", true), col("sheet", "Sheet", false)], "boxes"),
        ("rooms", "Rooms", "ROOMS ON THE PLANS", vec![col("number", "Number", false), col("name", "Name", false), col("sheet", "Sheet", false)], "rooms"),
        ("marks", "Dampers & access", "DAMPERS, ACCESS PANELS AND COILS ON THE DUCTS", vec![col("mark", "Mark", false), col("what", "What", false), col("run", "Run", false), col("size", "Duct", false), col("sheet", "Sheet", false)], "marks"),
        ("symbols", "Legend symbols", "THE LEGEND'S SYMBOLS ON THE PLANS", vec![col("name", "Symbol", false), col("letters", "Letters", false), col("turned", "Turned", false), col("sheet", "Sheet", false)], "symbols"),
    ];
    for (id, label, title, columns, unit) in plan_lists {
        let rows = plan_rows.remove(id).unwrap_or_default();
        if rows.is_empty() {
            continue;
        }
        let mut sheets: Vec<String> = vec![];
        for r in &rows {
            if !sheets.contains(&r.sheet) {
                sheets.push(r.sheet.clone());
            }
        }
        let page = rows[0].page;
        let bx = rows[0].plan.and_then(|p| result.plans.get(p)).and_then(|p| box4(Some(p.region)));
        lists.push(List { id: id.into(), group: "plans".into(), kind: id.into(), label: label.into(), title: title.into(), unit: unit.into(), sheets, page, bx, columns, rows });
    }
    // the characters no font names (the glyph library learns them), and the ones it read in this set
    let sheet_of: HashMap<usize, String> = sheets.iter().map(|s| (s.n, s.number.clone())).collect();
    let glyph_row = |u: &GlyphNote, list: &str| {
        let s = if u.at.size != 0.0 { u.at.size } else { 8.0 };
        let (ux, uy) = if u.at.dx != 0.0 || u.at.dy != 0.0 { (u.at.dx, u.at.dy) } else { (1.0, 0.0) };
        let (vx, vy) = (-uy, ux);
        let p = |a: f64, b: f64| [u.at.x + ux * a + vx * b, u.at.y + uy * a + vy * b];
        let ps = [p(-0.1 * s, -0.25 * s), p(0.8 * s, -0.25 * s), p(0.8 * s, 0.95 * s), p(-0.1 * s, 0.95 * s)];
        let bx = [ps.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min), ps.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min), ps.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max), ps.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max)];
        let mut cells = BTreeMap::new();
        cells.insert("char".into(), u.char.clone());
        cells.insert("count".into(), u.count.to_string());
        cells.insert("sheets".into(), u.sheets.join(", "));
        cells.insert("font".into(), SUBSET_FONT.replace(&u.font, "").into_owned());
        let read = list == "library";
        Row {
            id: format!("{}:{}", if read { "gl" } else { "g" }, u.key),
            list: list.into(),
            label: if u.char.is_empty() { format!("Character {}", u.key) } else { format!("Character \"{}\"", u.char) },
            page: Some(if u.at.page == 0 { 1 } else { u.at.page }),
            sheet: sheet_of.get(&u.at.page).cloned().unwrap_or_default(),
            plan: None,
            bx: Some(bx),
            line: None,
            cells,
            fields: vec![field("char", "Character", FieldType::Char, None, Some("The character it is: learned for every set"))],
            status0: if read { Status::Read } else { Status::Check },
            why: if read { vec![] } else { vec!["no font of the set says what this character is".into()] },
            where_: u.sheets.join(", "),
            sizes: None,
        }
    };
    let glyph_cols = vec![col("char", "Is", false), col("count", "Times", true), col("font", "Font", false), col("sheets", "Sheets", false)];
    for (id, label, title, notes) in [("glyphs", "Characters", "CHARACTERS NOT READ", &result.unknown_glyphs), ("library", "From the library", "CHARACTERS THE GLYPH LIBRARY READ", &result.library_glyphs)] {
        if notes.is_empty() {
            continue;
        }
        let rows: Vec<Row> = notes.iter().map(|u| glyph_row(u, id)).collect();
        let mut sheets: Vec<String> = vec![];
        for r in &rows {
            for s in r.cells["sheets"].split(", ") {
                if !sheets.iter().any(|x| x == s) {
                    sheets.push(s.to_string());
                }
            }
        }
        let page = rows[0].page;
        lists.push(List { id: id.into(), group: "text".into(), kind: "glyphs".into(), label: label.into(), title: title.into(), unit: "characters".into(), sheets, page, bx: None, columns: glyph_cols.clone(), rows });
    }
    let mut by_id = HashMap::new();
    for (li, l) in lists.iter().enumerate() {
        for (ri, r) in l.rows.iter().enumerate() {
            by_id.insert(r.id.clone(), (li, ri));
        }
    }
    Model { sheets, lists, by_id }
}

/// A row of a character (the person teaches those, never an AI).
pub fn is_glyph_row(r: &Row) -> bool {
    r.list == "glyphs" || r.list == "library"
}
