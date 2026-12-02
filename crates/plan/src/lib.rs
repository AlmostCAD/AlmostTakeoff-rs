//! A plan view read for the takeoff (plan.js, tags.js, symbols.js): its rooms, its air devices (each with its letter,
//! cfm and how it was known), its tags, and its VAV boxes' labels - everything with where it sits on the sheet, so the
//! review can show it and the takeoff can place it. Duct runs are the ducts crate's.
//!
//! `read_plan(page, view, airTypes, vavTags, ptPerFt)` -> [`Plan`]. Words and lines are pointed at by their index in
//! the page ([`TextRef`]); a tag's devices by their index in the plan's devices.

pub mod plan;
pub mod symbols;
pub mod tags;

pub use plan::{existing_devices, find_rooms, find_vavs, leader_from_box, read_plan, Plan, PlanOpts};

use almosttakeoff_model::{Pt, Rect};
use serde::{Deserialize, Serialize};

fn is_false(b: &bool) -> bool {
    !*b
}

/// A word or a line of the page, by its index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextRef {
    #[serde(rename = "$word")]
    Word(usize),
    #[serde(rename = "$line")]
    Line(usize),
}

impl TextRef {
    pub fn word(self) -> Option<usize> {
        match self {
            TextRef::Word(i) => Some(i),
            TextRef::Line(_) => None,
        }
    }
}

/// An air device found on the plan: its face box, what is drawn in it, and what the tags say it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Device {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub cx: f64,
    pub cy: f64,
    pub w: f64,
    pub h: f64,
    /// 'x' (both diagonals: supply), 'one' (return / exhaust / transfer), 'none' (a register on a duct's side).
    pub diag: String,
    pub c1: f64,
    pub c2: f64,
    /// A round neck's diameter, points.
    pub neck_pt: Option<f64>,
    pub score: f64,
    #[serde(skip_serializing_if = "is_false")]
    pub round: bool,
    /// A register on a duct's side: the middle of its side on the duct's wall.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wall: Option<Pt>,
    pub letter: Option<String>,
    pub cfm: Option<f64>,
    /// The tag that named it (index into the plan's tags).
    pub tag: Option<usize>,
    /// 'leader', 'near', 'typ', 'size'.
    pub how: Option<String>,
    pub flags: Vec<String>,
    pub neck_in: Option<f64>,
    pub room: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub existing: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub turn_box: bool,
}

/// An air device tag: a diamond, a type over a bar or in an oval, or a cfm label.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tag {
    /// The type letter ('' for a cfm label with no type).
    pub letter: String,
    pub cfm: Option<f64>,
    /// "TYP n": how many alike devices it stands for.
    pub typ: usize,
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
    pub size: f64,
    pub word: Option<TextRef>,
    pub cfm_word: Option<TextRef>,
    pub typ_word: Option<TextRef>,
    pub leader: Option<Pt>,
    /// Its devices (indices into the plan's devices).
    #[serde(skip)]
    pub devices: Vec<usize>,
    pub flags: Vec<String>,
    /// 'bar', 'oval', 'cfm' (None: a diamond).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reach: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face_in: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "is_false")]
    pub unknown_type: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub existing: bool,
}

/// A room tag: its number and name, where the room is (its leader's end, else the tag).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Room {
    pub number: String,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub tag: Pt,
    pub tag_box: Rect,
    pub leader: bool,
    pub word: Option<TextRef>,
}

/// Where a VAV box was placed on its casing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VavBoxAt {
    pub x: f64,
    pub y: f64,
    /// The stretch it is placed on (index).
    pub stretch: Option<usize>,
    /// 'controls' when found by its controls box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, serde_json::Value>,
}

/// A VAV box's label on the plan (and, once the ducts are read, where its box is).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Vav {
    pub tag: String,
    pub x: f64,
    pub y: f64,
    pub label: Option<Rect>,
    pub word: Option<TextRef>,
    /// Where its leader ends (a dual duct box's tag written feet off it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lead: Option<Pt>,
    #[serde(rename = "box", skip_serializing_if = "Option::is_none")]
    pub bx: Option<VavBoxAt>,
    #[serde(skip_serializing_if = "is_false")]
    pub existing_inlets: bool,
}

/// An air device type as the plan reads it (the schedule's, at the plan's scale).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TypeInfo {
    pub service: Option<String>,
    /// The face, points.
    pub face_pt: Option<[f64; 2]>,
    pub neck_in: Option<f64>,
    /// How long a register on a duct's side is drawn along the duct, points.
    pub wall_pt: Vec<f64>,
    pub open_end: bool,
}
