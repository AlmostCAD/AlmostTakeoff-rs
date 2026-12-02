//! Export layouts of your own (the classic's engine/exportlayout.js and the fill-in fields of the suite's templates,
//! src/io/templates.js): the takeoff CSV laid out the way an estimate sheet wants it - your own lines at the top
//! ([Job Name], [Estimator], [Date] asked for or filled in), the sections you want in the order you want, each with the
//! columns you pick, named your way. A layout is an export template's data (kind 'takeoff'):
//!   { title: ['[Job Name] TAKEOFF', 'Estimator: [Estimator]'], fileName: '[Job Name] takeoff',
//!     sections: [{ key, on, title, columns: [{ key, label, on }] }] }

use crate::csv::{csv_row, takeoff_tables};
use almosttakeoff_pipeline::SetResult;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// A section a layout can have: its key, the name the standard CSV gives it, its columns (key, the standard header),
/// and whether it is a plan view's (written for each plan view).
pub struct SectionDef {
    pub key: &'static str,
    pub title: &'static str,
    pub plan: bool,
    pub columns: &'static [(&'static str, &'static str)],
}

pub const SECTIONS: [SectionDef; 10] = [
    SectionDef { key: "sheets", title: "SHEETS", plan: false, columns: &[("page", "Page"), ("sheet", "Sheet"), ("title", "Title"), ("kind", "Kind"), ("text", "Text")] },
    SectionDef { key: "schedules", title: "SCHEDULES", plan: false, columns: &[] },
    SectionDef { key: "devices", title: "AIR DEVICES", plan: true, columns: &[("tag", "Tag"), ("type", "Type"), ("sys", "Service"), ("cfm", "CFM"), ("room", "Room"), ("vav", "VAV"), ("status", "Status"), ("note", "Note")] },
    SectionDef { key: "totals", title: "AIR DEVICE TOTALS", plan: true, columns: &[("type", "Type"), ("cfm", "CFM"), ("count", "Count")] },
    SectionDef { key: "runs", title: "DUCT RUNS", plan: true, columns: &[("id", "Run"), ("sys", "System"), ("size", "Size"), ("length", "Length (ft)"), ("from", "From"), ("to", "To"), ("status", "Status")] },
    SectionDef { key: "bySize", title: "DUCT BY SIZE", plan: true, columns: &[("size", "Size"), ("length", "Length (ft)")] },
    SectionDef { key: "fittings", title: "FITTINGS (AS DRAWN)", plan: true, columns: &[("kind", "Kind"), ("count", "Count")] },
    SectionDef { key: "vavs", title: "VAV BOXES", plan: true, columns: &[("tag", "Tag"), ("cfm", "Max CFM"), ("inlet", "Inlet")] },
    SectionDef { key: "rooms", title: "ROOMS", plan: true, columns: &[("number", "Number"), ("name", "Name")] },
    SectionDef { key: "notes", title: "NOTES", plan: false, columns: &[] },
];

/// What the layout editor calls each section.
pub fn section_name(key: &str) -> &'static str {
    match key {
        "sheets" => "Sheets in the set",
        "schedules" => "Schedules (as read)",
        "devices" => "Air devices",
        "totals" => "Air device totals",
        "runs" => "Duct runs",
        "bySize" => "Duct by size",
        "fittings" => "Fittings",
        "vavs" => "VAV boxes",
        "rooms" => "Rooms",
        "notes" => "Notes",
        _ => "",
    }
}

fn def_of(key: &str) -> Option<&'static SectionDef> {
    SECTIONS.iter().find(|s| s.key == key)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutColumn {
    pub key: String,
    pub label: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutSection {
    pub key: String,
    pub on: bool,
    pub title: String,
    pub columns: Vec<LayoutColumn>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub title: Vec<String>,
    pub file_name: String,
    pub sections: Vec<LayoutSection>,
}

/// A layout with every section and column on, in the standard order (where the editor starts).
pub fn standard_layout() -> Layout {
    Layout {
        title: vec!["[Job Name] TAKEOFF".into(), "Date: [Date]".into()],
        file_name: "[Job Name] takeoff".into(),
        sections: SECTIONS.iter().map(|s| LayoutSection { key: s.key.into(), on: true, title: s.title.into(), columns: s.columns.iter().map(|(k, l)| LayoutColumn { key: (*k).into(), label: (*l).into(), on: true }).collect() }).collect(),
    }
}

fn cut(v: &Value, n: usize) -> String {
    v.as_str().map(|s| s.encode_utf16().take(n).collect::<Vec<u16>>()).map(|u| String::from_utf16_lossy(&u)).unwrap_or_default()
}

/// A layout made safe (unknown sections and columns dropped, missing ones added switched off at the end), or None.
pub fn check_layout(l: &Value) -> Option<Layout> {
    let o = l.as_object()?;
    let list = o.get("sections")?.as_array()?;
    let mut seen: Vec<&str> = vec![];
    let mut sections = vec![];
    for s in list {
        let Some(def) = s.get("key").and_then(Value::as_str).and_then(def_of) else { continue };
        if seen.contains(&def.key) {
            continue;
        }
        seen.push(def.key);
        let mut cseen: Vec<&str> = vec![];
        let mut columns = vec![];
        for c in s.get("columns").and_then(Value::as_array).into_iter().flatten() {
            let Some(cd) = c.get("key").and_then(Value::as_str).and_then(|k| def.columns.iter().find(|(x, _)| *x == k)) else { continue };
            if cseen.contains(&cd.0) {
                continue;
            }
            cseen.push(cd.0);
            let label = cut(&c["label"], 60);
            columns.push(LayoutColumn { key: cd.0.into(), label: if label.is_empty() { cd.1.into() } else { label }, on: c.get("on") != Some(&Value::Bool(false)) });
        }
        for (k, label) in def.columns {
            if !cseen.contains(k) {
                columns.push(LayoutColumn { key: (*k).into(), label: (*label).into(), on: false });
            }
        }
        let title = cut(&s["title"], 80);
        sections.push(LayoutSection { key: def.key.into(), on: s.get("on") != Some(&Value::Bool(false)), title: if title.is_empty() { def.title.into() } else { title }, columns });
    }
    for def in &SECTIONS {
        if !seen.contains(&def.key) {
            sections.push(LayoutSection { key: def.key.into(), on: false, title: def.title.into(), columns: def.columns.iter().map(|(k, l)| LayoutColumn { key: (*k).into(), label: (*l).into(), on: false }).collect() });
        }
    }
    Some(Layout {
        title: o.get("title").and_then(Value::as_array).map(|a| a.iter().map(|t| cut(t, 200)).take(12).collect()).unwrap_or_default(),
        file_name: cut(o.get("fileName").unwrap_or(&Value::Null), 120),
        sections,
    })
}

static FIELD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([A-Za-z][A-Za-z0-9 #&/._-]{0,40})\]").unwrap());

/// The [Field] marks in a text, each once, in order (templates.js fieldsOf).
pub fn fields_of(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for m in FIELD.captures_iter(text) {
        let f = m[1].trim().to_string();
        if !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

/// The text with each [Field] filled from values (a field with no value stays as it was): templates.js fillFields.
pub fn fill_fields(text: &str, values: &BTreeMap<String, String>) -> String {
    FIELD.replace_all(text, |c: &regex::Captures| match values.get(c[1].trim()).filter(|v| !v.is_empty()) {
        Some(v) => v.clone(),
        None => c[0].to_string(),
    }).into_owned()
}

/// What a field fills with by itself: [Date] today (MM/DD/YYYY), [Time], [Year]; '' for the rest. now: (year, month,
/// day, hour, minute), local time.
pub fn auto_value(field: &str, now: (i32, u32, u32, u32, u32)) -> String {
    let f = field.to_lowercase();
    let (y, mo, d, h, mi) = now;
    match f.as_str() {
        "date" | "today" => format!("{mo:02}/{d:02}/{y}"),
        "time" => format!("{}:{mi:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" }),
        "year" => y.to_string(),
        _ => String::new(),
    }
}

/// The fill-ins a layout asks for: [Field] marks in its top lines, the sections switched on and its file name, each once.
pub fn layout_fields(l: &Layout) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut add = |t: &str| {
        for f in fields_of(t) {
            if !out.contains(&f) {
                out.push(f);
            }
        }
    };
    for t in &l.title {
        add(t);
    }
    for s in l.sections.iter().filter(|s| s.on) {
        add(&s.title);
    }
    add(&l.file_name);
    out
}

/// What a fill-in starts with: [Job Name] / [Job] / [Set] / [Project] the set's name, [Date] today...
pub fn field_start(field: &str, set: &str, now: (i32, u32, u32, u32, u32)) -> String {
    static JOB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(job( name)?|set|project)$").unwrap());
    static PDF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\.pdf$").unwrap());
    if JOB.is_match(field) {
        return PDF.replace(set, "").into_owned();
    }
    auto_value(field, now)
}

/// The file name a layout gives the CSV (its fileName with the fill-ins, else "<set> takeoff"), with .csv.
pub fn layout_file_name(l: &Layout, values: &BTreeMap<String, String>, set: &str) -> String {
    static PDF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\.pdf$").unwrap());
    static BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[<>:"/\\|?*\x00-\x1f]"#).unwrap());
    static CSV: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\.csv$").unwrap());
    let filled = fill_fields(&l.file_name, values);
    let stem = if filled.is_empty() { format!("{} takeoff", PDF.replace(set, "")) } else { filled };
    let stem = BAD.replace_all(&stem, "-").trim().to_string();
    let stem = if stem.is_empty() { "takeoff".to_string() } else { stem };
    if CSV.is_match(&stem) {
        stem
    } else {
        format!("{stem}.csv")
    }
}

/// The takeoff CSV in a layout of your own (exportlayout.js layoutCsv): the top lines, then each section switched on, in
/// the layout's order - its name, its columns' headers, its rows (a plan view's sections under the plan view's name, for
/// each one). CRLF line ends.
pub fn layout_csv(result: &SetResult, layout: &Layout, values: &BTreeMap<String, String>, file: &str, designs: &[Option<Value>]) -> Result<String, String> {
    let l = check_layout(&serde_json::to_value(layout).map_err(|e| e.to_string())?).ok_or("This export template is damaged")?;
    let t = takeoff_tables(result, file, designs);
    let fill = |s: &str| fill_fields(s, values);
    let mut out: Vec<String> = vec![];
    for line in l.title.iter().map(|s| fill(s)).filter(|s| !s.trim().is_empty()) {
        out.push(csv_row(&[json!(line)]));
    }
    let cell = |r: &Value, k: &str| r.get(k).filter(|v| !v.is_null()).cloned().unwrap_or(json!(""));
    let block = |out: &mut Vec<String>, title: String, cols: &[(String, String)], rows: &[Value]| {
        if !out.is_empty() {
            out.push(String::new());
        }
        out.push(csv_row(&[json!(title)]));
        out.push(csv_row(&cols.iter().map(|c| json!(c.1)).collect::<Vec<_>>()));
        for r in rows {
            out.push(csv_row(&cols.iter().map(|c| cell(r, &c.0)).collect::<Vec<_>>()));
        }
    };
    let on = |s: &LayoutSection| s.columns.iter().filter(|c| c.on).map(|c| (c.key.clone(), c.label.clone())).collect::<Vec<_>>();
    let plan: Vec<&LayoutSection> = l.sections.iter().filter(|s| s.on && def_of(&s.key).is_some_and(|d| d.plan)).collect();
    let mut plan_done = false;
    let empty = vec![];
    for s in l.sections.iter().filter(|s| s.on) {
        match s.key.as_str() {
            "sheets" => {
                let cols = on(s);
                if !cols.is_empty() {
                    block(&mut out, fill(&s.title), &cols, t["sheets"]["rows"].as_array().unwrap_or(&empty));
                }
            }
            "schedules" => {
                for sc in t["schedules"].as_array().unwrap_or(&empty) {
                    let cols: Vec<(String, String)> = sc["columns"].as_array().unwrap_or(&empty).iter().map(|c| (c["key"].as_str().unwrap_or("").to_string(), c["label"].as_str().unwrap_or("").to_string())).collect();
                    block(&mut out, format!("{} ({})", sc["title"].as_str().unwrap_or(""), sc["sheet"].as_str().unwrap_or("")), &cols, sc["rows"].as_array().unwrap_or(&empty));
                }
            }
            "notes" => {
                let notes = t["notes"].as_array().unwrap_or(&empty);
                if notes.is_empty() {
                    continue;
                }
                if !out.is_empty() {
                    out.push(String::new());
                }
                out.push(csv_row(&[json!(fill(&s.title))]));
                for n in notes {
                    out.push(csv_row(&[n.clone()]));
                }
            }
            _ => {
                // a plan view's sections: written together where the first of them is, for each plan view
                if plan_done {
                    continue;
                }
                plan_done = true;
                for p in t["plans"].as_array().unwrap_or(&empty) {
                    if !out.is_empty() {
                        out.push(String::new());
                    }
                    out.push(csv_row(&[p["title"].clone()]));
                    for ps in &plan {
                        let cols = on(ps);
                        if cols.is_empty() {
                            continue;
                        }
                        out.push(String::new());
                        out.push(csv_row(&[json!(fill(&ps.title))]));
                        out.push(csv_row(&cols.iter().map(|c| json!(c.1)).collect::<Vec<_>>()));
                        for r in p["sections"][ps.key.as_str()]["rows"].as_array().unwrap_or(&empty) {
                            out.push(csv_row(&cols.iter().map(|c| cell(r, &c.0)).collect::<Vec<_>>()));
                        }
                    }
                }
            }
        }
    }
    Ok(format!("{}\r\n", out.join("\r\n")))
}

/// An export template file holding a layout (templates.js makeTemplate, kind 'takeoff'): what the suite's template
/// library keeps (Documents\AlmostCAD\Templates\Takeoff Exports\<name>.actemplate). now: an ISO time.
pub fn layout_template(name: &str, description: &str, layout: &Layout, now: &str) -> Result<Value, String> {
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.is_empty() {
        return Err("Give the template a name".into());
    }
    Ok(json!({
        "format": "almost-template", "version": 1, "kind": "takeoff",
        "name": n.chars().take(100).collect::<String>(), "description": description.chars().take(2000).collect::<String>(),
        "created": now, "modified": now, "program": "AlmostTakeoff", "preview": "", "data": { "layout": layout },
    }))
}

/// A template file's layout, made safe (it must be an AlmostCAD template for AlmostTakeoff exports). -> (name,
/// description, layout)
pub fn template_layout(t: &Value) -> Result<(String, String, Layout), String> {
    if t["format"] != "almost-template" {
        return Err("This is not an AlmostCAD template file".into());
    }
    if t["kind"] != "takeoff" {
        return Err("This template is not for AlmostTakeoff exports".into());
    }
    let name = t["name"].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or("The template has no name")?;
    let l = check_layout(&t["data"]["layout"]).ok_or("This export template is damaged")?;
    Ok((name.to_string(), t["description"].as_str().unwrap_or("").to_string(), l))
}

/// A template's name as a file name (templates.js fileNameFor).
pub fn template_file_name(name: &str) -> String {
    static BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[<>:"/\\|?*\x00-\x1f]"#).unwrap());
    static DEVICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(con|prn|aux|nul|conin\$|conout\$|com[0-9¹²³]|lpt[0-9¹²³])$").unwrap());
    let base = BAD.replace_all(name, "-").split_whitespace().collect::<Vec<_>>().join(" ");
    let base = base.trim_end_matches(['.', ' ']).chars().take(100).collect::<String>();
    let mut base = if base.is_empty() { "Template".to_string() } else { base };
    if base.starts_with('.') || DEVICE.is_match(base.split('.').next().unwrap_or("").trim()) {
        base = format!("_{base}");
    }
    format!("{base}.actemplate")
}
