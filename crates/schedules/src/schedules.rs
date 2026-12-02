//! Schedules (schedules.js): a ruled table read as an equipment schedule - its title, its kind (air devices, VAV boxes,
//! fans, rooftop units, heaters, coils, split systems, fan coils, unit ventilators, or another), its column headers
//! (several header rows joined: "COOLING CFM / MAX"), one row per tag with each cell typed and checked. Nothing a check
//! doubts is changed: it is flagged for the review.

use crate::grid::{Cell, Table};
use almosttakeoff_model::{Column, Row, Schedule};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::LazyLock;

fn re(p: &str) -> Regex {
    Regex::new(p).unwrap()
}

/// A header (or title) test: a regex, or the JS lookaheads written out - every `must` found at or after one place in
/// the text and no `not` there - or a regex on a text none of `not0` appears in.
enum P {
    R(Regex),
    L { must: Vec<Regex>, not: Vec<Regex> },
    L0 { not: Regex, then: Regex },
    Or(Vec<P>),
}

impl P {
    fn test(&self, t: &str) -> bool {
        match self {
            P::R(r) => r.is_match(t),
            // (?=.*X): X on the same line, at or after one place
            P::L { must, not } => t.split('\n').any(|line| {
                let mut cuts: Vec<usize> = line.char_indices().map(|(i, _)| i).collect();
                cuts.push(line.len());
                cuts.into_iter().any(|p| must.iter().all(|r| r.find_at(line, p).is_some()) && not.iter().all(|r| r.find_at(line, p).is_none()))
            }),
            P::L0 { not, then } => {
                let first = t.split('\n').next().unwrap_or("");
                !not.is_match(first) && then.is_match(first)
            }
            P::Or(list) => list.iter().any(|x| x.test(t)),
        }
    }
}

fn r(p: &str) -> P {
    P::R(re(p))
}
fn la(must: &[&str], not: &[&str]) -> P {
    P::L { must: must.iter().map(|m| re(m)).collect(), not: not.iter().map(|m| re(m)).collect() }
}

static KINDS: LazyLock<Vec<(&'static str, P)>> = LazyLock::new(|| {
    vec![
        ("vav", r(r"\bVAV\b|VARIABLE AIR VOLUME|TERMINAL UNIT|AIR TERMINAL|FAN POWERED|\bFPB\b")),
        ("air_device", r(r"DIFFUSER|REGISTER|GRILLE|AIR DEVICE|AIR DISTRIBUTION|AIR (INLET|OUTLET)|\bLOUVER")),
        // \bFANS?\b(?!.*COIL): a fan named with no coil after it
        ("fan", P::Or(vec![la(&[r"\bFANS?\b"], &[]), r(r"\bEF\b|EXHAUST FAN|\bSF\b|SUPPLY FAN")])),
        ("rtu", r(r"ROOFTOP|\bRTU\b|AIR HANDLING|\bAHU\b|AIR HANDLER|\bDOAS\b|MAKE[- ]?UP AIR|\bMAU\b|\bERV\b|\bHRV\b|ENERGY RECOVERY|PRESSURIZATION")),
        ("coil", r(r"HEATING COIL|COOLING COIL|DUCT COIL|REHEAT COIL|HOT WATER COIL|DUCT[- ]MOUNTED (?:\w+ )?COIL|DUCT HEATER|ELECTRIC DUCT")),
        ("heater", r(r"UNIT HEATER|\bCUH\b|\bHUH\b|\bUH\b|CABINET HEATER|ELECTRIC HEATER|\bHEATERS?\b")),
        ("split", r(r"SPLIT|HEAT PUMP|\bVRF\b|\bACCU\b|CONDENSING UNIT")),
        ("fcu", r(r"FAN ?COIL|\bFCU\b|BLOWER COIL")),
        ("uv", r(r"UNIT VENTILATOR|\bUV\b")),
    ]
});
static FAN_WORD: LazyLock<Regex> = LazyLock::new(|| re(r"\bFANS?\b"));
static COIL: LazyLock<Regex> = LazyLock::new(|| re("COIL"));

fn kind_matches(k: &str, p: &P, t: &str) -> bool {
    if k == "fan" {
        // \bFANS?\b(?!.*COIL)
        let t1 = t.split('\n').next().unwrap_or("");
        let fan = FAN_WORD.find_iter(t1).any(|m| !COIL.is_match(&t1[m.end()..]));
        return fan || re(r"\bEF\b|EXHAUST FAN|\bSF\b|SUPPLY FAN").is_match(t1);
    }
    p.test(t)
}

/// What kind of schedule a title names.
pub fn schedule_kind(title: &str) -> &'static str {
    let t = title.to_uppercase();
    if !t.contains("SCHEDULE") && !KINDS.iter().any(|(k, p)| kind_matches(k, p, &t)) {
        return "other";
    }
    for (k, p) in KINDS.iter() {
        if kind_matches(k, p, &t) {
            return *k;
        }
    }
    "other"
}

static TAG: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:[A-Z]{1,6}(?:-[A-Z0-9]{1,5}){1,3}|[A-Z]{1,3}-?\d{1,4}[A-Z]?|[A-Z]{1,3}\d{1,3}-[A-Z0-9]{1,4}|[A-Z]{1,2}|\d{1,3}[A-Z]?|\d{1,2}\.\d{1,3}|[A-Z]{1,6}-\d{1,3}(?:, ?\d{1,3})+)$"));
static TAG_LIST: LazyLock<Regex> = LazyLock::new(|| re(r"^([A-Z]{1,6})-(\d{1,3}(?:, ?\d{1,3})+)$"));
static LOOSE_TAG: LazyLock<Regex> = LazyLock::new(|| re(r#"^(?:[A-Z]{1,4}\s*[-—–]\s*[A-Z0-9]{0,3}|[0-9lI|]{1,3}["'”’`]|["'”’`][0-9lI|]{1,3}|[0-9]{1,2}[lI|]|[lI|][0-9]{1,2})$"#));
static HEADERISH: LazyLock<Regex> = LazyLock::new(|| re(r"^(TAG|MARK|SYMBOL|NO\.?|NUMBER|ID|UNIT|ITEM|TYPE|QTY|DESIGNATION)$"));
static DASHES: LazyLock<Regex> = LazyLock::new(|| re(r"\s*[—–−]\s*([A-Z0-9])"));

/// A long dash between a tag's parts read as such ("GS—DW"): a dash.
fn dashes(t: &str) -> String {
    DASHES.replace_all(t, "-$1").into_owned()
}

/// header -> key, by kind (first match wins); '*' applies to every kind.
static RULES: LazyLock<BTreeMap<&'static str, Vec<(&'static str, P)>>> = LazyLock::new(|| {
    let mut m = BTreeMap::new();
    m.insert("*", vec![
        ("tag", r(r"^(TAG|MARK|SYMBOL|UNIT( NO\.?| TAG)?|NO\.?|ID|DESIGNATION|EQUIPMENT( TAG)?|ITEM)$")),
        ("notes", r(r"(^|/ )NOTES?( \(.*\))?$|\bREMARKS\b|\bCOMMENTS\b")),
        ("space_served", r(r"SPACE SERVED|ROOMS? SERVED|SERVES|SERVING")),
        ("area_served", r(r"AREA SERVED")),
        ("service", r(r"\bSERVICE\b")),
    ]);
    m.insert("air_device", vec![
        ("max_cfm", r(r"\bCFM\b")),
        ("face_in", P::Or(vec![r(r"\bFACE\b|NOMINAL|PANEL|FRAME SIZE"), P::L0 { not: re(r"\b(?:NECK|INLET|COLLAR)\b"), then: re(r"\bSIZE\b") }])),
        ("neck_in", r(r"\bNECK\b|\bINLET\b|DUCT CONN")),
        ("max_nc", r(r"\bNC\b")),
        ("mfr", r(r"MANUF|\bMFR\b|\bMFG\b|MAKE")),
        ("model", r(r"\bMODEL\b|BASIS\s+OF\s+DESIGN|^B\.?O\.?D\.?$")),
        ("type", r(r"\bTYPE\b|DESCRIPTION|\bSTYLE\b")),
        ("material", r(r"MATERIAL|FINISH")),
        ("pattern", r(r"PATTERN|THROW")),
    ]);
    m.insert("vav", vec![
        ("cooling_cfm_max", P::Or(vec![la(&[r"\bCFM\b", r"\bMAX"], &[]), la(&["COOLING", r"\bMAX"], &[]), la(&["PRIMARY", r"\bMAX"], &[])])),
        ("cooling_cfm_min", P::Or(vec![la(&[r"\bCFM\b", r"\bMIN"], &[]), la(&["COOLING", r"\bMIN"], &[]), la(&["PRIMARY", r"\bMIN"], &[])])),
        ("htg_airflow_cfm", r(r"(HTG|HEATING).*(AIRFLOW|CFM)|(AIRFLOW|CFM).*(HTG|HEATING)")),
        ("hot_inlet_dia_in", r(r"\bHOT\b.*\bINLET\b|\bINLET\b.*\bHOT\b")),
        ("inlet_dia_in", r(r"\bINLET\b")),
        ("outlet_size", r(r"\bOUTLET\b|DISCHARGE SIZE")),
        ("mbh", r(r"\bMBH\b")),
        ("gpm", r(r"\bGPM\b")),
        ("ewt_f", r(r"\bEWT\b")),
        ("lwt_f", r(r"\bLWT\b")),
        ("eat_f", r(r"\bEAT\b")),
        ("lat_f", r(r"\bLAT\b")),
        ("kw", r(r"\bKW\b")),
        ("mfr", r(r"MANUF|\bMFR\b|\bMFG\b")),
        ("model", r(r"\bMODEL\b")),
    ]);
    m.insert("fan", vec![
        ("cfm", r(r"\bCFM\b")),
        ("esp_in_wg", r(r"E\.?S\.?P|STATIC|\bS\.?P\.?\b|W\.?G\.?")),
        ("fan_type", r(r"FAN TYPE|^TYPE$")),
        ("wheel", r(r"WHEEL")),
        ("drive", r(r"DRIVE")),
        ("hp_or_amps", r(r"\bHP\b|AMPS|WATTS|\(W\)")),
        ("rpm", r(r"\bRPM\b")),
        ("volts_phase_hz", r(r"VOLT")),
        ("mfr", r(r"MANUF|\bMFR\b|\bMFG\b")),
        ("model", r(r"\bMODEL\b")),
    ]);
    m.insert("rtu", vec![
        ("max_supply_cfm", P::Or(vec![
            la(&["SUPPLY", r"\bCFM\b", r"\bMAX"], &[]),
            la(&[r"\bSA\b", r"\bCFM\b", r"\bMAX"], &[]),
            r(r"^SUPPLY (AIR )?CFM$|TOTAL.*CFM|(?:^|/ )CFM$|^AIRFLOW(?:, CFM)?$"),
        ])),
        ("min_supply_cfm", P::Or(vec![la(&["SUPPLY", r"\bCFM\b", r"\bMIN"], &[]), la(&[r"\bSA\b", r"\bCFM\b", r"\bMIN"], &[])])),
        ("min_oa_cfm", r(r"(OUTSIDE|OUTDOOR|\bO\.?A\.?\b).*CFM|CFM.*(OUTSIDE|OUTDOOR|\bOA\b)|MIN(IMUM)? OA")),
        ("return_cfm", r(r"RETURN.*CFM|\bRA\b.*CFM")),
        ("esp_in_wg", r(r"E\.?S\.?P|EXT.*(STATIC|SP)")),
        ("cooling_mbh", r(r"(COOLING|DX).*(TOTAL|MBH)")),
        ("heating_mbh", r(r"HEATING.*MBH|\bHTG\b.*MBH")),
        ("tons", r(r"\bTONS?\b")),
        ("mfr", r(r"MANUF|\bMFR\b|\bMFG\b")),
        ("model", r(r"\bMODEL\b")),
    ]);
    m.insert("heater", vec![
        ("cfm", r(r"AIRFLOW|\bCFM\b")),
        ("gpm", r(r"\bGPM\b")),
        ("mbh", r(r"\bMBH\b")),
        ("kw", r(r"\bKW\b")),
        ("type", r(r"\bTYPE\b|POSITION")),
        ("ewt_lwt_f", r(r"EWT|LWT")),
    ]);
    m.insert("split", vec![
        ("cfm", r(r"\bCFM\b")),
        ("cooling_btuh", la(&["COOLING", "BTUH"], &["SENS"])),
        ("heating_btuh", la(&["HEATING", "BTUH"], &[])),
        ("cooling_mbh", la(&["COOLING", "MBH"], &["SENS"])),
        ("tons", r(r"\bTONS?\b")),
    ]);
    let fcu = || vec![
        ("min_oa_cfm", r(r"(OUTSIDE|OUTDOOR|\bO\s*\.?\s*/?\s*A\b\.?).*\bCFM\b|\bCFM\b.*(OUTSIDE|OUTDOOR|\bOA\b)")),
        ("nominal_cfm", r(r"NOMINAL.*\bCFM\b")),
        ("cfm", r(r"\bCFM\b")),
        ("esp_in_wg", r(r"E\.?S\.?P|EXT.*(STATIC|SP)")),
        ("cooling_mbh", la(&["COOLING", "MBH"], &["SENS"])),
        ("heating_mbh", la(&["HEATING", "MBH"], &[])),
        ("type", r(r"^TYPE$")),
        ("mfr", r(r"MANUF|\bMFR\b|\bMFG\b")),
        ("model", r(r"\bMODEL\b")),
    ];
    m.insert("fcu", fcu());
    m.insert("uv", fcu());
    m.insert("coil", vec![
        ("unit", r(r"INTERLOCK|UNIT SERVED|SERVES UNIT|\bAHU\b|\bRTU\b")),
        ("cfm", r(r"\bCFM\b")),
        ("face_vel", r(r"FACE VEL")),
        ("face_size", r(r"COIL SIZE|FACE SIZE|DUCT SIZE|\bSIZE\b")),
        ("mbh", r(r"\bMBH\b")),
        ("kw", r(r"\bKW\b")),
        ("gpm", r(r"\bGPM\b|\bFLOW\b")),
        ("eat_f", r(r"\bEAT\b")),
        ("lat_f", r(r"\bLAT\b")),
        ("ewt_f", r(r"\bEWT\b")),
        ("lwt_f", r(r"\bLWT\b")),
        ("rows", r(r"\bROWS?\b")),
    ]);
    m.insert("other", vec![("cfm", r(r"\bCFM\b"))]);
    m
});

/// A typed column's type and range.
#[derive(Clone, Copy, Debug)]
pub struct Ty {
    pub ty: &'static str,
    pub min: f64,
    pub max: f64,
}

/// Value types by key: what a cell must read as, and the range a sane schedule keeps.
pub fn type_of(key: &str) -> Option<Ty> {
    let t = |ty: &'static str, min: f64, max: f64| Some(Ty { ty, min, max });
    match key {
        "max_cfm" => t("int", 1.0, 20000.0),
        "cfm" => t("int", 1.0, 100000.0),
        "cooling_cfm_max" => t("int", 1.0, 10000.0),
        "cooling_cfm_min" | "htg_airflow_cfm" => t("int", 0.0, 10000.0),
        "max_supply_cfm" => t("int", 50.0, 200000.0),
        "min_supply_cfm" | "min_oa_cfm" | "return_cfm" => t("int", 0.0, 200000.0),
        "inlet_dia_in" | "hot_inlet_dia_in" => t("num", 4.0, 24.0),
        "mbh" => t("num", 0.0, 5000.0),
        "cooling_mbh" | "heating_mbh" => t("num", 0.0, 20000.0),
        "gpm" => t("num", 0.0, 2000.0),
        "ewt_f" | "lwt_f" => t("num", 32.0, 250.0),
        "eat_f" => t("num", 0.0, 130.0),
        "lat_f" => t("num", 40.0, 160.0),
        "esp_in_wg" => t("nums", 0.0, 12.0),
        "cooling_btuh" | "heating_btuh" => t("num", 0.0, 10_000_000.0),
        "rpm" => t("int", 100.0, 6000.0),
        "tons" => t("num", 0.5, 500.0),
        "kw" => t("num", 0.0, 1000.0),
        "hp_or_amps" => t("text", f64::NAN, f64::NAN),
        "face_in" | "neck_in" | "face_size" => t("size", f64::NAN, f64::NAN),
        "face_vel" => t("int", 50.0, 3000.0),
        _ => None,
    }
}

static NUM_COMMA: LazyLock<Regex> = LazyLock::new(|| re(r"^-?\d{1,3}(,\d{3})+(\.\d+)?$"));
static NUM_PLAIN: LazyLock<Regex> = LazyLock::new(|| re(r"^-?\d+(\.\d+)?$"));
static NUM_DOT: LazyLock<Regex> = LazyLock::new(|| re(r"^-?\.\d+$"));
static NUM_FRAC: LazyLock<Regex> = LazyLock::new(|| re(r"^(\d+)\s*/\s*(\d+)$"));
static PAREN: LazyLock<Regex> = LazyLock::new(|| re(r"^\((.*)\)$"));

/// A number as a schedule writes it: 1,250 / 9.6 / 1/10 / (0.5) -> number.
pub fn num_of(text: &str) -> Option<f64> {
    let t0 = text.trim();
    let t = PAREN.replace(t0, "$1").into_owned();
    if NUM_COMMA.is_match(&t) {
        return t.replace(',', "").parse().ok();
    }
    if NUM_PLAIN.is_match(&t) || NUM_DOT.is_match(&t) {
        return t.parse().ok();
    }
    if let Some(f) = NUM_FRAC.captures(&t) {
        let (a, b): (f64, f64) = (f[1].parse().ok()?, f[2].parse().ok()?);
        if b != 0.0 {
            return Some(a / b);
        }
    }
    None
}

static SIZE_RECT: LazyLock<Regex> = LazyLock::new(|| re(r#"(\d+(?:\.\d+)?)\s*"?\s*[X×]\s*(\d+(?:\.\d+)?)"#));
static SIZE_ROUND: LazyLock<Regex> = LazyLock::new(|| re(r#"(\d+(?:\.\d+)?)\s*"?\s*(?:DIA\.?|Ø|ROUND|RD)"#));
static SIZE_BARE: LazyLock<Regex> = LazyLock::new(|| re(r#"^(\d+(?:\.\d+)?)\s*"?$"#));
static NECK_SQ: LazyLock<Regex> = LazyLock::new(|| re(r#"(?i)(\d+(?:\.\d+)?)\s*"?\s*[X×]\s*(\d+(?:\.\d+)?)\s*"?\s*/\s*(\d{1,2}(?:\.\d+)?)\s*(?:"|DIA\.?|Ø|ROUND|RD)"#));
static INCH_MARKS: LazyLock<Regex> = LazyLock::new(|| re(r#"(?i)(?:\s*(?:"|”|″|''|IN\.?|INCH(?:ES)?|Ø|DIA\.?))+\s*$"#));

/// A number as JSON keeps it (a whole number as an integer, as JS writes it).
fn jnum(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 9e15 { json!(v as i64) } else { json!(v) }
}

/// A size as a schedule writes it: '24 x 24', '6" DIA', '6"Ø', '22x22' -> { shape, w, d }.
pub fn size_of(text: &str) -> Option<Value> {
    let t = text.to_uppercase().replace(['“', '”', '″'], "\"");
    if let Some(m) = SIZE_RECT.captures(&t) {
        return Some(json!({ "shape": "rect", "w": jnum(m[1].parse().ok()?), "d": jnum(m[2].parse().ok()?) }));
    }
    if let Some(m) = SIZE_ROUND.captures(&t) {
        let v: f64 = m[1].parse().ok()?;
        return Some(json!({ "shape": "round", "w": jnum(v), "d": jnum(v) }));
    }
    if let Some(m) = SIZE_BARE.captures(t.trim()) {
        let v: f64 = m[1].parse().ok()?;
        return Some(json!({ "shape": "round", "w": jnum(v), "d": jnum(v) }));
    }
    None
}

fn norm(s: &str) -> String {
    let u = s.to_uppercase();
    let u = u.split_whitespace().collect::<Vec<_>>().join(" ");
    re(r"\s*/\s*").replace_all(&u, " / ").trim().to_string()
}

/// A schedule row's cells typed and checked: (values, flags).
pub fn read_cells(columns: &[Column], cells: &BTreeMap<String, String>) -> (BTreeMap<String, Value>, Vec<String>) {
    let mut values = BTreeMap::new();
    let mut flags: Vec<(String, String)> = vec![];
    let label = |c: &Column| if c.header.is_empty() { c.key.clone() } else { c.header.clone() };
    let fmt = |v: f64| if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") };
    for col in columns {
        let Some(text) = cells.get(&col.key) else { continue };
        let Some(ty) = type_of(&col.key) else { continue };
        if text.is_empty() || text == "-" || text == "--" {
            continue;
        }
        match ty.ty {
            "nums" => {
                let parts: Vec<Option<f64>> = text.split('/').map(num_of).collect();
                if parts.iter().any(Option::is_none) {
                    flags.push((col.key.clone(), format!("{}: \"{text}\" is not a number", label(col))));
                    continue;
                }
                let p: Vec<f64> = parts.into_iter().flatten().collect();
                values.insert(col.key.clone(), if p.len() == 1 { jnum(p[0]) } else { Value::Array(p.iter().map(|v| jnum(*v)).collect()) });
                if p.iter().any(|&v| v < ty.min || v > ty.max) {
                    flags.push((col.key.clone(), format!("{}: {text} is outside {}-{}", col.header, fmt(ty.min), fmt(ty.max))));
                }
            }
            "int" | "num" => {
                let src = if col.key.ends_with("_in") { INCH_MARKS.replace(text, "").into_owned() } else { text.clone() };
                let Some(v) = num_of(&src) else {
                    flags.push((col.key.clone(), format!("{}: \"{text}\" is not a number", label(col))));
                    continue;
                };
                values.insert(col.key.clone(), jnum(v));
                if ty.ty == "int" && v.fract() != 0.0 {
                    flags.push((col.key.clone(), format!("{}: {text} is not a whole number", col.header)));
                }
                if v < ty.min || v > ty.max {
                    flags.push((col.key.clone(), format!("{}: {text} is outside {}-{}", col.header, fmt(ty.min), fmt(ty.max))));
                }
            }
            "size" => {
                let sq = if col.key == "neck_in" { NECK_SQ.captures(&text.to_uppercase().replace(['“', '”', '″'], "\"").replace('ø', "Ø")).map(|c| (c[1].to_string(), c[2].to_string(), c[3].to_string())) } else { None };
                let s = match sq {
                    Some((a, b, d)) => {
                        let (a, b, d): (f64, f64, f64) = (a.parse().unwrap_or(0.0), b.parse().unwrap_or(0.0), d.parse().unwrap_or(0.0));
                        Some(json!({ "shape": "round", "w": jnum(d), "d": jnum(d), "square": { "w": jnum(a), "d": jnum(b) } }))
                    }
                    None => size_of(text),
                };
                match s {
                    Some(s) => {
                        values.insert(col.key.clone(), s);
                    }
                    None => flags.push((col.key.clone(), format!("{}: \"{text}\" is not a size", col.header))),
                }
            }
            _ => {}
        }
    }
    let f = |k: &str| values.get(k).and_then(Value::as_f64);
    if let (Some(mn), Some(mx)) = (f("cooling_cfm_min"), f("cooling_cfm_max")) {
        if mn > mx {
            flags.push(("cooling_cfm_min".into(), "min cfm is above max cfm".into()));
        }
    }
    if let (Some(l), Some(e)) = (f("lwt_f"), f("ewt_f")) {
        if l >= e {
            flags.push(("lwt_f".into(), "LWT is not below EWT".into()));
        }
    }
    (values, flags.into_iter().map(|(_, t)| t).collect())
}

/// What is wrong with `text` typed for a cell of the typed column `key` (None when it reads, or the column has no
/// type).
pub fn cell_error(key: &str, text: &str, label: &str) -> Option<String> {
    let t = text.trim();
    if type_of(key).is_none() || t.is_empty() || t == "-" || t == "--" {
        return None;
    }
    let cols = [Column { c: 0, header: label.into(), key: key.into(), ty: String::new() }];
    let cells = [(key.to_string(), t.to_string())].into_iter().collect();
    read_cells(&cols, &cells).1.into_iter().next()
}

fn cell_of(tb: &Table, r: usize, c: usize) -> Option<&Cell> {
    tb.cell_at(r, c)
}

/// A schedule's head drawn on down into its first row in some columns: the cells running into the first data row
/// from the head are split there. -> the table, or a copy split.
fn split_head_into_data(tb: &Table) -> Table {
    for k in 1..tb.n_rows {
        let Some(c0) = cell_of(tb, k, 0) else { continue };
        let Some(by) = &c0.by_row else { continue };
        if c0.r0 >= k {
            continue;
        }
        let t = by.get(&k).map(|s| s.trim().to_string()).unwrap_or_default();
        if t.is_empty() || HEADERISH.is_match(&t) || !(TAG.is_match(&t) || LOOSE_TAG.is_match(&t)) {
            continue;
        }
        let (mut filled, mut nums) = (0, 0);
        for c in 1..tb.n_cols {
            let Some(cell) = cell_of(tb, k, c) else { continue };
            if cell.c0 != c {
                continue;
            }
            let tx = if cell.r0 == k { cell.text.trim().to_string() } else { cell.by_row.as_ref().and_then(|b| b.get(&k)).map(|s| s.trim().to_string()).unwrap_or_default() };
            if tx.is_empty() {
                continue;
            }
            filled += 1;
            if num_of(&tx).is_some() {
                nums += 1;
            }
        }
        if (filled as f64) < 3f64.max(0.5 * (tb.n_cols as f64 - 1.0)) || nums < 2 {
            continue;
        }
        let mut cells = tb.cells.clone();
        let mut grid = tb.grid.clone();
        for (i, c) in tb.cells.iter().enumerate() {
            if !(c.r0 < k && c.r1 > k) {
                continue;
            }
            let rows_of = |a: usize, b: usize| -> String {
                let parts: Vec<&str> = c.by_row.iter().flatten().filter(|(r, _)| **r >= a && **r < b).map(|(_, t)| t.as_str()).collect();
                parts.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
            };
            let head = rows_of(c.r0, k);
            let data = rows_of(k, c.r1);
            cells[i] = Cell { r1: k, y0: tb.row_y[k], lines: if head.is_empty() { vec![] } else { vec![head.clone()] }, text: head, by_row: None, ..c.clone() };
            let j = cells.len() as i64;
            cells.push(Cell { r0: k, y1: tb.row_y[k], lines: if data.is_empty() { vec![] } else { vec![data.clone()] }, text: data, by_row: None, ..c.clone() });
            for row in grid.iter_mut().take(c.r1).skip(k) {
                for cell in row.iter_mut().take(c.c1).skip(c.c0) {
                    if *cell == i as i64 {
                        *cell = j;
                    }
                }
            }
        }
        return Table { cells, grid, ..tb.clone() };
    }
    tb.clone()
}

struct Layout {
    tb: Table,
    title: String,
    d: usize,
    header_rows: Vec<usize>,
    headers: Vec<String>,
}

fn is_data(tb: &Table, row: usize) -> bool {
    let Some(c) = cell_of(tb, row, 0) else { return false };
    if c.r0 != row {
        return false;
    }
    let t = dashes(c.text.trim());
    let looks_like_data = || {
        let (mut filled, mut nums) = (0, 0);
        for col in 1..tb.n_cols {
            let Some(cell) = cell_of(tb, row, col) else { continue };
            if cell.r0 != row || cell.c0 != col || cell.text.trim().is_empty() {
                continue;
            }
            filled += 1;
            if num_of(cell.text.trim()).is_some() {
                nums += 1;
            }
        }
        filled as f64 >= 3f64.max(0.6 * (tb.n_cols as f64 - 1.0)) && nums >= 3
    };
    (TAG.is_match(&t) && !HEADERISH.is_match(&t)) || (LOOSE_TAG.is_match(&t) && looks_like_data())
}

fn layout_of(tb0: &Table, above_text: &str) -> Layout {
    let tb = split_head_into_data(tb0);
    // the title: a row-0 cell across the whole table, else the text just above the table
    let mut r = 0;
    let title;
    match cell_of(&tb, 0, 0) {
        Some(first) if first.c0 == 0 && first.c1 == tb.n_cols && first.r1 == 1 => {
            title = first.text.clone();
            r = 1;
        }
        _ => title = above_text.to_string(),
    }
    let mut d = r;
    while d < tb.n_rows && !is_data(&tb, d) {
        d += 1;
    }
    let header_rows: Vec<usize> = (r..d).collect();
    let mut headers = vec![];
    for c in 0..tb.n_cols {
        let mut parts: Vec<String> = vec![];
        for &k in &header_rows {
            if let Some(cell) = cell_of(&tb, k, c) {
                if !cell.text.is_empty() && !parts.contains(&cell.text) {
                    parts.push(cell.text.clone());
                }
            }
        }
        headers.push(parts.join(" / "));
    }
    Layout { tb, title, d, header_rows, headers }
}

/// A table's title and its columns' headers (for a schedule's sections under one head: read_schedule's `inherit`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heads {
    pub title: String,
    pub headers: Vec<String>,
}

pub fn headers_of(tb: &Table, above_text: &str) -> Heads {
    let l = layout_of(tb, above_text);
    Heads { title: l.title.split_whitespace().collect::<Vec<_>>().join(" "), headers: l.headers }
}

static SERVED_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Z]?\d{2,4}(\.\d+)?[A-Z]?\b"));
static NAMED_X: LazyLock<Regex> = LazyLock::new(|| re(r"\b([A-Z]{1,5})\s*[-—–]\s*X{1,3}\b"));
static BARE_NUM: LazyLock<Regex> = LazyLock::new(|| re(r"^\d{1,3}[A-Z]?$"));
static REV_NUM: LazyLock<Regex> = LazyLock::new(|| re(r"^\d{1,2} ([A-Z]{2})"));

fn clean_title(t: &str) -> String {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    // (a revision's number in its triangle beside the title reads as the title's first word)
    REV_NUM.replace(&t, "$1").into_owned()
}

/// The schedule a ruled table is, or None when the table is not one (no title, no tag column, too small).
pub fn read_schedule(tb: &Table, page: usize, sheet: &str, above_text: &str, inherit: Option<&Heads>) -> Option<Schedule> {
    if tb.n_rows < if inherit.is_some() { 1 } else { 3 } || tb.n_cols < 2 {
        return None;
    }
    let lay = layout_of(tb, above_text);
    if lay.d >= lay.tb.n_rows {
        let title = if !lay.title.is_empty() { lay.title.clone() } else { above_text.to_string() };
        return read_list(&lay.tb, page, sheet, &title);
    }
    let tb = &lay.tb;
    let own = &lay.title;
    let inherited = lay.header_rows.is_empty() && inherit.is_some_and(|h| h.headers.len() == tb.n_cols);
    let title = if inherited && !inherit.unwrap().title.is_empty() {
        let it = &inherit.unwrap().title;
        if !own.is_empty() && own != it { format!("{it} - {own}") } else { it.clone() }
    } else {
        own.clone()
    };
    if lay.header_rows.is_empty() && title.is_empty() {
        return None;
    }
    let kind = schedule_kind(&title);
    let headers = if inherited { inherit.unwrap().headers.clone() } else { lay.headers.clone() };
    let rules: Vec<&(&str, P)> = RULES["*"].iter().chain(RULES.get(kind).unwrap_or(&RULES["other"]).iter()).collect();
    let mut used: Vec<String> = vec![];
    let mut columns: Vec<Column> = vec![];
    for c in 0..tb.n_cols {
        let header = headers.get(c).cloned().unwrap_or_default();
        let h = norm(&header);
        let mut key: Option<String> = None;
        if c == 0 {
            key = Some(if kind == "air_device" { "symbol".into() } else { "tag".into() });
        } else {
            for (k, p) in &rules {
                if *k == "tag" || used.iter().any(|u| u.as_str() == *k) {
                    continue;
                }
                if p.test(&h) {
                    key = Some(k.to_string());
                    break;
                }
            }
        }
        let key = match key {
            Some(k) => {
                used.push(k.clone());
                k
            }
            None => format!("col{}", c + 1),
        };
        let ty = type_of(&key).map(|t| t.ty).unwrap_or("text").to_string();
        columns.push(Column { c, header, key, ty });
    }
    // the rows (a cell over several columns counts for its first)
    let mut rows: Vec<Row> = vec![];
    let mut notes: Vec<Value> = vec![];
    let mut prev_tag: Option<String> = None;
    for k in lay.d..tb.n_rows {
        let Some(c0) = cell_of(tb, k, 0) else { continue };
        if c0.r0 != k {
            continue; // the rest of a taller cell
        }
        if !is_data(tb, k) {
            let t = c0.text.trim();
            if !t.is_empty() {
                notes.push(Value::String(t.into()));
            }
            continue;
        }
        let raw = dashes(c0.text.trim());
        let tag = if TAG.is_match(&raw) { raw.clone() } else { repair_tag(&raw, prev_tag.as_deref()) };
        prev_tag = Some(tag.clone());
        let mut cells: BTreeMap<String, String> = BTreeMap::new();
        let (mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY);
        for col in &columns {
            let Some(cell) = cell_of(tb, k, col.c) else { continue };
            if cell.c0 != col.c {
                continue;
            }
            // a list of rooms written one to a line reads "B104 SHOP; B104A STORAGE"
            let text = if cell.lines.len() > 1 && col.key.contains("served") {
                let mut s = String::new();
                for (i, l) in cell.lines.iter().enumerate() {
                    if i == 0 {
                        s = l.clone();
                    } else {
                        s = format!("{s}{}{l}", if SERVED_LINE.is_match(l) { "; " } else { " " });
                    }
                }
                s
            } else {
                cell.text.clone()
            };
            cells.insert(col.key.clone(), text);
            y0 = y0.min(cell.y0);
            y1 = y1.max(cell.y1);
        }
        let (values, mut flags) = read_cells(&columns, &cells);
        let k0 = columns[0].key.clone();
        if tag != raw {
            flags.insert(0, format!("Its tag read \"{raw}\": taken as {tag} by the rows' order - check it"));
        }
        cells.insert(k0.clone(), tag.clone());
        let bx = Some([tb.col_x[0], y0, tb.col_x[tb.n_cols], y1]);
        if let Some(m) = TAG_LIST.captures(&tag) {
            // one row for several units alike: each its own row, the same values
            let tags: Vec<String> = m[2].split(',').map(|n| format!("{}-{}", &m[1], n.trim())).collect();
            for t in &tags {
                let mut c = cells.clone();
                c.insert(k0.clone(), t.clone());
                let mut f = flags.clone();
                f.push(format!("One row for {tag}: read as {}", tags.join(" and ")));
                rows.push(Row { tag: t.clone(), cells: c, values: values.clone(), flags: f, bbox: bx, extra: Default::default() });
            }
            continue;
        }
        rows.push(Row { tag, cells, values, flags, bbox: bx, extra: Default::default() });
    }
    // a table with no column names is a schedule only with rows to it
    if rows.is_empty() || (lay.header_rows.is_empty() && !inherited && rows.len() < 2) {
        return None;
    }
    // equipment is tagged with letters, or numbered under a schedule's title: a table of numbered rows under a unit's
    // name alone is not that unit's schedule
    let mut kind_out = kind;
    if ["vav", "fan", "rtu", "heater", "split", "fcu", "uv"].contains(&kind) && !title.to_uppercase().contains("SCHEDULE") && rows.iter().filter(|r| r.tag.starts_with(|c: char| c.is_ascii_digit())).count() * 2 > rows.len() {
        kind_out = "other";
    }
    // a unit schedule numbering its rows under its title: the units are RTU-1..6 on the plans; the tag column's own
    // name says the letters too (No. HC-X)
    let named = NAMED_X.captures(&norm(&columns[0].header)).map(|c| c[1].to_string());
    let pre = named.or_else(|| if ["rtu", "fcu", "uv", "coil"].contains(&kind_out) { unit_prefix(&title).map(String::from) } else { None });
    if let Some(pre) = pre {
        for r in rows.iter_mut() {
            if BARE_NUM.is_match(&r.tag) {
                r.tag = format!("{pre}-{}", r.tag);
            }
        }
    }
    Some(Schedule { kind: kind_out.into(), title: clean_title(&title), page, sheet: sheet.into(), bbox: Some([tb.x0, tb.y0, tb.x1, tb.y1]), columns, rows, notes, extra: Default::default() })
}

static TAG_KEY: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:EQUIPMENT |UNIT )?(?:TAG|MARK|ITEM)(?: (?:NUMBER|NO\.?))?$|^EQUIPMENT (?:NUMBER|NO\.?)$"));

/// A schedule written as a list - one unit to a column, a row for each thing said about it: read as one row a unit.
fn read_list(tb: &Table, page: usize, sheet: &str, title: &str) -> Option<Schedule> {
    if tb.n_rows < 5 || tb.n_cols < 2 || !title.to_uppercase().contains("SCHEDULE") {
        return None;
    }
    struct Kv {
        key: String,
        vals: Vec<String>,
        section: String,
    }
    let mut kv: Vec<Kv> = vec![];
    let mut section = String::new();
    for r in 0..tb.n_rows {
        let Some(k) = cell_of(tb, r, 0) else { continue };
        if k.r0 != r || k.c1 >= tb.n_cols {
            continue;
        }
        let n = norm(&k.text);
        let key = n.strip_suffix(':').unwrap_or(&n).to_string();
        if key.is_empty() {
            continue;
        }
        let vals: Vec<String> = (1..tb.n_cols).map(|c| match cell_of(tb, r, c) {
            Some(v) if v.r0 == r && v.c0 == c => v.text.trim().to_string(),
            _ => String::new(),
        }).collect();
        if vals.iter().all(String::is_empty) {
            section = key;
            continue;
        }
        kv.push(Kv { key, vals, section: section.clone() });
    }
    let tag_row = kv.iter().position(|x| TAG_KEY.is_match(&x.key))?;
    let units: Vec<(String, usize)> = kv[tag_row].vals.iter().enumerate().map(|(i, t)| (t.trim().to_string(), i)).filter(|(t, _)| TAG.is_match(t) && !HEADERISH.is_match(t)).collect();
    if units.is_empty() {
        return None;
    }
    let kind = schedule_kind(title);
    let rules: Vec<&(&str, P)> = RULES["*"].iter().chain(RULES.get(kind).unwrap_or(&RULES["other"]).iter()).collect();
    let mut used: Vec<String> = vec!["tag".into()];
    let mut columns = vec![Column { c: 0, header: kv[tag_row].key.clone(), key: "tag".into(), ty: "text".into() }];
    let mut from: Vec<Option<usize>> = vec![None];
    for (xi, x) in kv.iter().enumerate() {
        if xi == tag_row {
            continue;
        }
        let header = if !x.section.is_empty() && kv.iter().filter(|y| y.key == x.key).count() > 1 { format!("{} / {}", x.section, x.key) } else { x.key.clone() };
        let mut key = None;
        for (k, p) in &rules {
            if *k == "tag" || used.iter().any(|u| u.as_str() == *k) {
                continue;
            }
            if p.test(&header) {
                key = Some(k.to_string());
                break;
            }
        }
        let key = match key {
            Some(k) => {
                used.push(k.clone());
                k
            }
            None => format!("col{}", columns.len() + 1),
        };
        let ty = type_of(&key).map(|t| t.ty).unwrap_or("text").to_string();
        columns.push(Column { c: columns.len(), header, key, ty });
        from.push(Some(xi));
    }
    let bx = Some([tb.x0, tb.y0, tb.x1, tb.y1]);
    let rows = units.iter().map(|(t, i)| {
        let mut cells: BTreeMap<String, String> = BTreeMap::new();
        cells.insert("tag".into(), t.clone());
        for (k, col) in columns.iter().enumerate() {
            if k > 0 {
                cells.insert(col.key.clone(), from[k].and_then(|x| kv[x].vals.get(*i).cloned()).unwrap_or_default());
            }
        }
        let (values, flags) = read_cells(&columns, &cells);
        Row { tag: t.clone(), cells, values, flags, bbox: bx, extra: Default::default() }
    }).collect();
    let mut extra = BTreeMap::new();
    extra.insert("list".into(), Value::Bool(true));
    Some(Schedule { kind: kind.into(), title: clean_title(title), page, sheet: sheet.into(), bbox: bx, columns, rows, notes: vec![], extra })
}

/// The units' letters a unit schedule's title names (ROOFTOP UNIT SCHEDULE: RTU; FAN COIL UNIT SCHEDULE: FCU).
pub fn unit_prefix(title: &str) -> Option<&'static str> {
    let t = title.to_uppercase();
    let list: [(&str, &str); 11] = [
        (r"ROOFTOP|\bRTU\b", "RTU"),
        (r"\bDOAS\b|DEDICATED OUTDOOR", "DOAS"),
        (r"MAKE[- ]?UP AIR|\bMAU\b", "MAU"),
        (r"\bERV\b|ENERGY RECOVERY", "ERV"),
        (r"\bHRV\b|HEAT RECOVERY", "HRV"),
        (r"AIR HANDL|\bAHU\b", "AHU"),
        (r"FAN ?COIL|\bFCU\b", "FCU"),
        (r"BLOWER COIL", "BC"),
        (r"UNIT VENTILATOR|\bUV\b", "UV"),
        (r"DUCT HEATER|ELECTRIC DUCT", "EDH"),
        (r"HEATING COIL|DUCT COIL|REHEAT COIL|HOT WATER COIL|DUCT[- ]MOUNTED (?:\w+ )?COIL", "HC"),
    ];
    list.iter().find(|(p, _)| re(p).is_match(&t)).map(|(_, p)| *p)
}

static REPAIR_PREV: LazyLock<Regex> = LazyLock::new(|| re(r"^([A-Z]{1,4})-?(\d{1,4})$"));
static REPAIR_LETTERED: LazyLock<Regex> = LazyLock::new(|| re(r"^([A-Z]{1,4})\s*[-—–]"));

/// A tag OCR spoiled, taken by the rows' order: "1\"" after 10 is 11, "SS—" after SS-1 is SS-2.
pub fn repair_tag(raw: &str, prev: Option<&str>) -> String {
    let t = raw.trim();
    let prev = prev.unwrap_or("");
    let pm = REPAIR_PREV.captures(prev);
    let pn: Option<i64> = if !prev.is_empty() && prev.len() <= 3 && prev.bytes().all(|b| b.is_ascii_digit()) { prev.parse().ok() } else { None };
    if let Some(l) = REPAIR_LETTERED.captures(t) {
        let n = match &pm {
            Some(p) if &p[1] == &l[1] => p[2].parse::<i64>().unwrap_or(0) + 1,
            _ => 1,
        };
        return format!("{}-{n}", &l[1]);
    }
    let ones: String = t.chars().map(|c| if "\"'”’`|lI".contains(c) { '1' } else { c }).collect();
    let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
    if let Some(pn) = pn {
        let next = (pn + 1).to_string();
        if ones == next || digits == next {
            return next;
        }
    }
    if !ones.is_empty() && ones.bytes().all(|b| b.is_ascii_digit()) {
        return ones;
    }
    if !digits.is_empty() { digits } else { t.to_string() }
}

/// The takeoff's schedules from the schedules read (the shape the takeoff reads): { vav, rtu, fans, air_devices,
/// heaters, coils, other }.
pub fn takeoff_schedules(list: &[Schedule]) -> Value {
    let mut out: BTreeMap<&str, Vec<Value>> = ["vav", "rtu", "fans", "air_devices", "heaters", "coils", "other"].into_iter().map(|k| (k, vec![])).collect();
    let pick = |row: &Row, keys: &[&str], o: &mut serde_json::Map<String, Value>| {
        for k in keys {
            if let Some(v) = row.values.get(*k) {
                o.insert(k.to_string(), v.clone());
            } else if let Some(c) = row.cells.get(*k).filter(|c| !c.is_empty()) {
                o.insert(k.to_string(), Value::String(c.clone()));
            }
        }
    };
    for s in list {
        for row in &s.rows {
            let mut o = serde_json::Map::new();
            let src = |o: &mut serde_json::Map<String, Value>| {
                o.insert("source_sheet".into(), Value::String(s.sheet.clone()));
                o.insert("page".into(), json!(s.page));
                o.insert("confidence".into(), Value::String(if row.flags.is_empty() { "confirmed" } else { "review" }.into()));
            };
            let bucket = match s.kind.as_str() {
                "vav" => {
                    o.insert("tag".into(), Value::String(row.tag.clone()));
                    pick(row, &["space_served", "cooling_cfm_max", "cooling_cfm_min", "inlet_dia_in", "hot_inlet_dia_in", "outlet_size", "htg_airflow_cfm", "mbh", "gpm", "ewt_f", "lwt_f", "eat_f", "lat_f", "notes"], &mut o);
                    "vav"
                }
                "air_device" => {
                    o.insert("symbol".into(), Value::String(row.tag.clone()));
                    pick(row, &["max_cfm", "service", "type", "max_nc", "mfr", "model", "notes"], &mut o);
                    for k in ["face_in", "neck_in"] {
                        if let Some(c) = row.cells.get(k).filter(|c| !c.is_empty()) {
                            o.insert(k.into(), Value::String(c.clone()));
                        }
                    }
                    "air_devices"
                }
                "fan" => {
                    o.insert("tag".into(), Value::String(row.tag.clone()));
                    pick(row, &["service", "space_served", "fan_type", "wheel", "drive", "cfm", "esp_in_wg", "hp_or_amps", "rpm", "volts_phase_hz", "notes"], &mut o);
                    "fans"
                }
                "rtu" => {
                    o.insert("tag".into(), Value::String(row.tag.clone()));
                    pick(row, &["area_served", "space_served", "max_supply_cfm", "min_supply_cfm", "min_oa_cfm", "return_cfm", "esp_in_wg", "cooling_mbh", "heating_mbh", "tons", "mfr", "model", "notes"], &mut o);
                    "rtu"
                }
                "fcu" | "uv" => {
                    o.insert("tag".into(), Value::String(row.tag.clone()));
                    o.insert("kind".into(), Value::String(s.kind.clone()));
                    if let Some(v) = row.values.get("cfm").cloned().or_else(|| row.cells.get("cfm").filter(|c| !c.is_empty()).map(|c| Value::String(c.clone()))) {
                        o.insert("max_supply_cfm".into(), v);
                    }
                    pick(row, &["area_served", "space_served", "min_oa_cfm", "esp_in_wg", "cooling_mbh", "heating_mbh", "mfr", "model", "notes"], &mut o);
                    "rtu"
                }
                "heater" => {
                    o.insert("tag".into(), Value::String(row.tag.clone()));
                    pick(row, &["space_served", "type", "cfm", "gpm", "mbh", "kw", "notes"], &mut o);
                    "heaters"
                }
                "coil" => {
                    o.insert("tag".into(), Value::String(row.tag.clone()));
                    pick(row, &["service", "unit", "cfm", "face_size", "face_vel", "mbh", "kw", "gpm", "eat_f", "lat_f", "ewt_f", "lwt_f", "rows", "notes"], &mut o);
                    "coils"
                }
                _ => {
                    o.insert("tag".into(), Value::String(row.tag.clone()));
                    o.insert("schedule".into(), Value::String(s.title.clone()));
                    for (k, v) in &row.cells {
                        o.insert(k.clone(), Value::String(v.clone()));
                    }
                    "other"
                }
            };
            src(&mut o);
            out.get_mut(bucket).unwrap().push(Value::Object(o));
        }
    }
    json!(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_sizes_read_as_written() {
        assert_eq!(num_of("1,250"), Some(1250.0));
        assert_eq!(num_of("9.6"), Some(9.6));
        assert_eq!(num_of("1/10"), Some(0.1));
        assert_eq!(num_of("(0.5)"), Some(0.5));
        assert_eq!(num_of("12x12"), None);
        assert_eq!(size_of("24 x 24").unwrap()["w"], 24);
        assert_eq!(size_of("6\" DIA").unwrap()["shape"], "round");
        assert_eq!(size_of("8\"Ø").unwrap()["w"], 8);
        assert!(size_of("LOUVER").is_none());
    }

    #[test]
    fn titles_name_their_kinds() {
        assert_eq!(schedule_kind("AIR DEVICE SCHEDULE"), "air_device");
        assert_eq!(schedule_kind("VAV BOX SCHEDULE"), "vav");
        assert_eq!(schedule_kind("EXHAUST FAN SCHEDULE"), "fan");
        assert_eq!(schedule_kind("FAN COIL UNIT SCHEDULE"), "fcu", "a fan with a coil after it is a fan coil");
        assert_eq!(schedule_kind("ROOFTOP UNIT SCHEDULE"), "rtu");
        assert_eq!(schedule_kind("DOOR HARDWARE"), "other");
    }

    #[test]
    fn a_doubted_cell_is_flagged_and_kept() {
        let cols = vec![Column { c: 1, header: "CFM".into(), key: "max_cfm".into(), ty: "int".into() }, Column { c: 2, header: "NECK".into(), key: "neck_in".into(), ty: "size".into() }];
        let cells: BTreeMap<String, String> = [("max_cfm".to_string(), "99999".to_string()), ("neck_in".to_string(), "12x12/8\"Ø".to_string())].into_iter().collect();
        let (v, f) = read_cells(&cols, &cells);
        assert_eq!(v["max_cfm"], 99999);
        assert!(f[0].contains("outside 1-20000"));
        assert_eq!(v["neck_in"]["w"], 8, "the round collar under a square neck");
        assert_eq!(v["neck_in"]["square"]["w"], 12);
    }

    #[test]
    fn spoiled_tags_follow_the_rows() {
        assert_eq!(repair_tag("1\"", Some("10")), "11");
        assert_eq!(repair_tag("SS—", Some("SS-1")), "SS-2");
        assert_eq!(dashes("GS—DW"), "GS-DW");
    }

    #[test]
    fn lookaheads_written_out_match_the_js() {
        let cool = la(&["COOLING", "BTUH"], &["SENS"]);
        assert!(cool.test("TOTAL COOLING BTUH"));
        assert!(!cool.test("COOLING BTUH SENSIBLE"));
        assert!(cool.test("SENSIBLE / TOTAL COOLING BTUH"), "a SENS before the words does not stop it");
    }
}
