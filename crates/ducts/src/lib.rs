//! Duct runs on a plan (ducts.js, ductgraph.js, vavbox.js, endsymbols.js, notduct.js, marks.js, keynotes.js), from
//! the linework: a duct is drawn as two parallel walls its width apart (to scale), so walls are paired - neighbours
//! within reach, parallel, overlapping, with no third wall between them and no ladder of equal steps. Collinear pairs
//! of one width join into straight stretches; each stretch takes the size label nearest it whose plan width agrees
//! with the drawn one; stretches meet at elbows, tees and transitions, which become the run's fittings.
//!
//! The wall pairing follows matchline's line-pair finder: Copyright (c) 2026, Alex Chapin, BSD-3-Clause (the notice in
//! full, conditions and disclaimer: THIRD-PARTY.txt beside this crate).

pub mod ducts;
pub mod endsymbols;
pub mod graph;
pub mod keynotes;
pub mod legend;
pub mod marks;
pub mod notduct;
pub mod vavbox;

pub use ducts::*;

use almosttakeoff_model::JsHypot;
use almosttakeoff_geom::SegIndex;
use almosttakeoff_model::{Path, Pt, Seg, Size};
use serde::{Deserialize, Serialize};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

fn is_false(b: &bool) -> bool {
    !*b
}

/// Collinear pieces joined into a wall: its direction (0..pi), offset across, extent along, pieces.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Wall {
    pub theta: f64,
    pub rho: f64,
    pub u0: f64,
    pub u1: f64,
    pub n: usize,
    pub dir: Pt,
    pub nrm: Pt,
    pub len: f64,
}

/// A pair of walls that reads as a duct: its centreline, width (d, points) and the two walls.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Band {
    pub theta: f64,
    pub rho: f64,
    pub u0: f64,
    pub u1: f64,
    pub d: f64,
    pub dir: Pt,
    pub nrm: Pt,
    pub a: Pt,
    pub b: Pt,
    pub faces: [Wall; 2],
    /// The faces' indices in the walls they were paired from.
    #[serde(skip)]
    pub fi: [usize; 2],
    pub off: f64,
    pub fit: f64,
    pub rung_walls: Vec<Wall>,
    #[serde(skip)]
    pub ri: Vec<usize>,
    pub rungs: usize,
}

/// A straight stretch of duct: collinear bands of one width.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Stretch {
    pub id: String,
    pub theta: f64,
    pub rho: f64,
    pub u0: f64,
    pub u1: f64,
    pub dir: Pt,
    pub nrm: Pt,
    /// The drawn width, points.
    pub d_pt: f64,
    /// The drawn width, inches (None with no scale).
    pub w_in: Option<f64>,
    pub a: Pt,
    pub b: Pt,
    pub bands: Vec<Band>,
    pub size: Option<Size>,
    pub label: Option<String>,
    pub sys: Option<String>,
    pub flags: Vec<String>,
    /// The size label it took (index into the view's labels).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub li: Option<usize>,
    /// 'label' or 'carried'.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sys_from: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub size_by_depth: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mat: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deck: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub existing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wall: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// A VAV box's casing: the box's tag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vav: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub vav_dual: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub dropped: bool,
    /// What the drawing gives past a change of width from a sized piece (to check).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_w: Option<Size>,
}

impl Stretch {
    pub fn end(&self, w: char) -> Pt {
        if w == 'a' {
            self.a
        } else {
            self.b
        }
    }
    pub fn mid(&self) -> Pt {
        [(self.a[0] + self.b[0]) / 2.0, (self.a[1] + self.b[1]) / 2.0]
    }
}

/// A size label read off the plan.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Label {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub ang: f64,
    pub size: f64,
    #[serde(rename = "box")]
    pub bx: [f64; 4],
    /// Where its leader ends.
    pub at: Option<Pt>,
}

/// A view's linework with its grid index and what leaders need of it (the small closed shapes, the paths' counts).
pub struct Linework<'a> {
    pub segs: &'a [Seg],
    pub index: &'a SegIndex,
    pub paths: Option<&'a [Path]>,
    shapes: OnceCell<HashSet<usize>>,
    counts: OnceCell<HashMap<usize, usize>>,
}

impl<'a> Linework<'a> {
    pub fn new(segs: &'a [Seg], index: &'a SegIndex) -> Self {
        Linework { segs, index, paths: None, shapes: OnceCell::new(), counts: OnceCell::new() }
    }
    pub fn with_paths(segs: &'a [Seg], index: &'a SegIndex, paths: &'a [Path]) -> Self {
        Linework { segs, index, paths: Some(paths), shapes: OnceCell::new(), counts: OnceCell::new() }
    }
    /// The path of a segment.
    pub fn path(&self, g: &Seg) -> Option<&'a Path> {
        self.paths.and_then(|p| p.get(g.p))
    }
    /// The paths that are a small closed shape (an arrowhead's sides, a dot drawn as a polygon): three or more lines,
    /// each under 12 points, every corner shared by two of them.
    pub fn small_shapes(&self) -> &HashSet<usize> {
        self.shapes.get_or_init(|| {
            let mut paths: Vec<(usize, usize, bool, HashMap<(i64, i64), usize>)> = vec![];
            let mut at: HashMap<usize, usize> = HashMap::new();
            for g in self.segs {
                let k = *at.entry(g.p).or_insert_with(|| {
                    paths.push((g.p, 0, false, HashMap::new()));
                    paths.len() - 1
                });
                let e = &mut paths[k];
                e.1 += 1;
                if (g.x2 - g.x1).jhypot(g.y2 - g.y1) >= 12.0 {
                    e.2 = true;
                }
                for (x, y) in [(g.x1, g.y1), (g.x2, g.y2)] {
                    *e.3.entry((js_round(x * 4.0) as i64, js_round(y * 4.0) as i64)).or_default() += 1;
                }
            }
            paths.into_iter().filter(|e| e.1 >= 3 && !e.2 && e.3.values().all(|c| c % 2 == 0)).map(|e| e.0).collect()
        })
    }
    /// How many of the segments each path draws.
    pub fn path_counts(&self) -> &HashMap<usize, usize> {
        self.counts.get_or_init(|| {
            let mut m = HashMap::new();
            for g in self.segs {
                *m.entry(g.p).or_default() += 1;
            }
            m
        })
    }
}

/// JS Math.round.
pub fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// JS Math.sign.
pub fn sgn(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

pub const DEG: f64 = std::f64::consts::PI / 180.0;
