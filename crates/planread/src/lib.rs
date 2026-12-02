//! A set's plan views read (index.js readDucts and the plan loop of readSet): on each plan view the rooms, air devices,
//! tags and VAV labels (the plan crate), the duct runs (the ducts crate: wall pairs, sizes from labels and leaders,
//! what is not duct, VAV boxes on their casings, end symbols, links, carried sizes, runs), the dampers and access
//! panels, the keynote tags - from the page model alone.

pub mod ducts;

pub use ducts::*;

use almosttakeoff_ducts::graph::{Link, Run};
use almosttakeoff_ducts::keynotes::{keyed_tags, read_keynotes, KeyedTag};
use almosttakeoff_ducts::marks::{read_marks, Mark};
use almosttakeoff_ducts::notduct::NotDuct;
use almosttakeoff_ducts::{Label, Stretch, UnitShape};
use almosttakeoff_model::{air_types_in_order, Page, Pt, Rect, SetPages, View};
use almosttakeoff_plan::{read_plan, Device, PlanOpts, Room, Tag, Vav};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::LazyLock;

static NOT_DUCT_PLAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(SECTIONS?|ELEVATIONS?|DETAILS?|DIAGRAMS?|ISOMETRICS?|RISERS?|PIPING|PLUMBING|SCHEMATICS?|CONTROLS?)\b").unwrap());
static DEMO_VIEW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bDEMO(LITION)?\b").unwrap());
static SIDE_VIEW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(SECTIONS?|ELEVATIONS?|DETAILS?|DIAGRAMS?|ISOMETRICS?|RISERS?|SCHEMATICS?)\b").unwrap());
static PLANS_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bPLANS?\b").unwrap());
static KEY_PLAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bKEY\s*-?\s*PLANS?\b").unwrap());
static PLAN_OR_DUCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bPLANS?\b|\bDUCTWORK\b").unwrap());
static NOT_PLAN_TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:SCHEDULES?|DETAILS?|SECTIONS?|LEGENDS?|DIAGRAMS?|ELEVATIONS?|RISERS?|ISOMETRICS?|SCHEMATICS?|NOTES?|KEYNOTES?|DEMO(?:LITION)?)\b").unwrap());
static PIPING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:PIPING|PLUMBING)\b").unwrap());
static DUCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bDUCT").unwrap());

/// A view title that names a plan (sheets.js titledAsPlan).
pub fn titled_as_plan(title: &str) -> bool {
    let up = title.to_uppercase();
    let u = KEY_PLAN.replace_all(&up, " ");
    if !PLAN_OR_DUCT.is_match(&u) || NOT_PLAN_TITLE.is_match(&u) {
        return false;
    }
    !(PIPING.is_match(&u) && !DUCT.is_match(&u))
}

/// The plan views a set's reading reads by default: plan sheets' views at 1/8" to 1/4", and enlarged duct plans to 1/2".
pub fn default_plan_view(page: &Page, v: &View) -> bool {
    let sheet = &page.sheet;
    let ppf = v.pt_per_ft.unwrap_or(0.0);
    if v.manual {
        return sheet.kind == "plan" && ppf > 0.0;
    }
    if sheet.mixed && !titled_as_plan(&v.title) {
        return false;
    }
    if SIDE_VIEW.is_match(&v.title) && !PLANS_WORD.is_match(&v.title) {
        return false;
    }
    sheet.kind == "plan" && ppf >= 8.9 && !DEMO_VIEW.is_match(&v.title) && (ppf <= 18.1 || (ppf <= 36.1 && !NOT_DUCT_PLAN.is_match(&v.title)))
}

/// The scale a points-per-foot is, as written (sheets.js scaleText).
pub fn scale_text(ppf: f64) -> String {
    let ipf = ppf / 72.0;
    let names: [(f64, &str); 11] = [(1.0 / 16.0, "1/16\""), (3.0 / 32.0, "3/32\""), (1.0 / 8.0, "1/8\""), (3.0 / 16.0, "3/16\""), (1.0 / 4.0, "1/4\""), (3.0 / 8.0, "3/8\""), (1.0 / 2.0, "1/2\""), (3.0 / 4.0, "3/4\""), (1.0, "1\""), (1.5, "1-1/2\""), (3.0, "3\"")];
    match names.iter().find(|(v, _)| (v - ipf).abs() / v < 0.02) {
        Some((_, n)) => format!("{n} = 1'-0\""),
        None => format!("{}\" = 1'-0\"", (ipf * 1000.0).round() / 1000.0),
    }
}

/// A plan view as the reading reads it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanView {
    pub page: usize,
    pub sheet: String,
    pub sheet_title: String,
    pub view: String,
    /// The view's mark (its number in the title bubble).
    pub mark: String,
    pub scale: String,
    pub scale_read: Option<String>,
    /// A plan the reviewer marked (Read a Duct Plan), and the box he dragged round it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub manual: bool,
    #[serde(rename = "box", skip_serializing_if = "Option::is_none")]
    pub bx: Option<Rect>,
    pub region: Rect,
    pub pt_per_ft: Option<f64>,
    pub rooms: Vec<Room>,
    pub devices: Vec<Device>,
    pub tags: Vec<Tag>,
    pub vavs: Vec<Vav>,
    pub flags: Vec<String>,
    pub stretches: Vec<Stretch>,
    pub links: Vec<Link>,
    pub runs: Vec<Run>,
    pub labels: Vec<Label>,
    pub duct_width: Option<f64>,
    pub equipment: Vec<Equipment>,
    pub unit_boxes: Vec<String>,
    pub unit_shapes: Vec<UnitShape>,
    pub not_duct: Vec<NotDuct>,
    pub louvers: Vec<Louver>,
    pub marks: Vec<Mark>,
    pub keyed: Vec<KeyedTag>,
    pub picture: bool,
    /// A view drawn as a picture: its size tags that name no duct read (text, x, y, where its leader ends).
    pub free_tags: Vec<(String, f64, f64, Option<Pt>)>,
    /// The legend's symbols found on the view (set by the set's reading: the legend is the set's).
    pub symbols: Vec<almosttakeoff_ducts::legend::Found>,
    pub frame: Frame,
}

/// Where a page's points sit on the PDF page.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Frame {
    pub rotate: f64,
    pub shown: [f64; 6],
    pub user_view: Rect,
}

/// A unit's tag on the view.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Equipment {
    pub tag: String,
    pub x: f64,
    pub y: f64,
    pub size: f64,
}

/// A louver a view's note names.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Louver {
    pub at: Pt,
    pub led: bool,
    pub sys: String,
    pub relief: bool,
    pub text: String,
}

/// Reads every plan view of a set (the views the JS reading read: `plan_views`, else the default choice).
pub fn read_plans(set: &SetPages) -> Vec<PlanView> {
    let air_types = air_types_in_order(&set.schedules);
    let vav_inlets: HashMap<String, Option<f64>> = set.vav_inlets.iter().map(|(k, v)| (k.clone(), *v)).collect();
    let vav_hot: HashMap<String, f64> = set.vav_hot.iter().map(|(k, v)| (k.clone(), *v)).collect();
    let mut out = vec![];
    for page in &set.pages {
        if page.sheet.kind != "plan" {
            continue;
        }
        let views: Vec<&View> = if set.plan_views.is_empty() {
            page.sheet.views.iter().filter(|v| default_plan_view(page, v)).collect()
        } else {
            set.plan_views.iter().filter(|r| r.page == page.n).filter_map(|r| page.sheet.views.iter().find(|v| v.title == r.view)).collect()
        };
        let keynotes = read_keynotes(&page.lines);
        for v in views {
            out.push(read_view(page, v, &air_types, &set.vav_tags, &vav_inlets, &vav_hot, &set.equip_tags, &keynotes));
        }
    }
    out
}

/// Reads one plan view.
#[allow(clippy::too_many_arguments)]
pub fn read_view(page: &Page, v: &View, air_types: &[(String, almosttakeoff_model::AirType)], vav_tags: &[String], vav_inlets: &HashMap<String, Option<f64>>, vav_hot: &HashMap<String, f64>, equip_tags: &[String], keynotes: &HashMap<usize, String>) -> PlanView {
    let mut plan = read_plan(page, Some(v), &PlanOpts { air_types, vav_tags, pt_per_ft: v.pt_per_ft });
    let pipe_keyed: Vec<(String, Vec<Pt>, Pt)> = if keynotes.is_empty() {
        vec![]
    } else {
        keyed_tags(&page.lines, &plan.segs, &plan.index, &page.pg.paths, &page.pg.curves, plan.region)
            .into_iter()
            .filter_map(|k| keynotes.get(&k.n).filter(|t| almosttakeoff_ducts::notduct::pipe_text(t)).map(|t| (t.clone(), k.tips.clone(), k.at)))
            .collect()
    };
    let ppf = plan.pt_per_ft.unwrap_or(9.0);
    let mut ducts = read_ducts(page, &mut plan, &DuctOpts { pt_per_ft: ppf, vav_inlets, vav_hot, equip_tags, checked_scale: false, pipe_keyed: &pipe_keyed });
    let mut scale_read = None;
    if let Some(k) = ducts.scale_off {
        let ppf2 = ppf * k;
        plan = read_plan(page, Some(v), &PlanOpts { air_types, vav_tags, pt_per_ft: Some(ppf2) });
        ducts = read_ducts(page, &mut plan, &DuctOpts { pt_per_ft: ppf2, vav_inlets, vav_hot, equip_tags, checked_scale: true, pipe_keyed: &pipe_keyed });
        let st = scale_text(ppf2);
        plan.flags.push(format!("The duct sizes written on this view are drawn at {st}, not at its title's {}: read at {st}. Check the sheet's scale against a dimension you know.", if v.scale.is_empty() { "scale" } else { v.scale.as_str() }));
        scale_read = Some(st);
    }
    let marks = read_marks(page, &plan.segs, plan.region, plan.pt_per_ft.unwrap_or(9.0), &ducts.stretches);
    let keyed: Vec<KeyedTag> = keyed_tags(&page.lines, &plan.segs, &plan.index, &page.pg.paths, &page.pg.curves, plan.region).into_iter().map(|mut k| {
        k.text = keynotes.get(&k.n).cloned();
        k
    }).filter(|k| !k.round || k.text.is_some()).collect();
    PlanView {
        page: page.n,
        sheet: page.sheet.number.clone(),
        sheet_title: page.sheet.title.clone(),
        view: v.title.clone(),
        mark: v.mark.clone(),
        scale: v.scale.clone(),
        scale_read,
        manual: v.manual,
        bx: v.manual.then(|| [v.x0, v.y0, v.x1, v.y1]),
        region: plan.region,
        pt_per_ft: plan.pt_per_ft,
        rooms: plan.rooms,
        devices: plan.devices,
        tags: plan.tags,
        vavs: plan.vavs,
        flags: plan.flags,
        stretches: ducts.stretches,
        links: ducts.links,
        runs: ducts.runs,
        labels: ducts.labels,
        duct_width: ducts.duct_width,
        equipment: ducts.equipment,
        unit_boxes: ducts.unit_boxes,
        unit_shapes: ducts.unit_shapes,
        not_duct: ducts.not_duct,
        louvers: ducts.louvers,
        marks,
        keyed,
        picture: ducts.picture,
        free_tags: ducts.free_tags,
        symbols: vec![],
        frame: Frame { rotate: page.pg.rotate, shown: page.pg.shown, user_view: if page.pg.user_view == [0.0; 4] { page.pg.view } else { page.pg.user_view } },
    }
}
