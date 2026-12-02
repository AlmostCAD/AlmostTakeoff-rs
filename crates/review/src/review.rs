//! What the review makes of the rows (model.js effective, setItem, clearItem, cleanReview): each row's item - accepted,
//! edited (its cells), left out - who did it (the person, or AI control: badged AI), values an AI wrote kept "to check"
//! until the person accepts them; every change one undo step; kept beside the set as JSON.

use crate::model::{Model, Row, Status};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The review file's version.
pub const REVIEW_VERSION: u32 = 1;

/// The values an AI wrote into a row (they stay to check until the person accepts the row).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AiMark {
    pub model: String,
    pub at: String,
}

/// What the review did to one row.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// 'accepted' or 'edited'.
    pub s: String,
    /// The cells changed (only where they differ from the reading).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cells: Option<BTreeMap<String, String>>,
    /// Left out of the takeoff.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub omit: bool,
    /// Its values are from an AI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai: Option<AiMark>,
    /// 'ai' when AI control did it (badged AI on the review list); none when the person did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// When (an ISO time).
    #[serde(default)]
    pub t: String,
}

impl Item {
    pub fn by_ai(&self) -> bool {
        self.by.as_deref() == Some("ai")
    }

    /// AI's part in the row, as Done by AI and Only what AI did show it: AI control did it, or values an AI wrote (Ask
    /// AI's Use This Answer, AI Fill) wait for the person's Accept.
    pub fn from_ai(&self) -> bool {
        self.by_ai() || (self.ai.is_some() && self.s != "accepted" && !self.omit)
    }
}

/// A set's review: an item per row the review touched.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Review {
    pub v: u32,
    /// The engine that read the set (a review of another engine's reading keeps all but its duct runs' items).
    pub engine: String,
    pub items: BTreeMap<String, Item>,
    /// Duct run items dropped because the set was read by another engine.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "staleRuns")]
    pub stale_runs: Option<usize>,
    /// What else the file holds (the screen's own: layers, threads, marked plans), kept as it is.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl Review {
    pub fn new(engine: &str) -> Review {
        Review { v: REVIEW_VERSION, engine: engine.into(), items: BTreeMap::new(), stale_runs: None, extra: BTreeMap::new() }
    }

    /// A review kept on disk, made safe to use (anything else: a fresh one). A review of another engine's reading
    /// loses its duct runs' items (run ids name runs by the order the engine found them).
    pub fn clean(text: &str, engine: &str) -> Review {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return Review::new(engine) };
        if v["v"].as_u64() != Some(REVIEW_VERSION as u64) || !v["items"].is_object() {
            return Review::new(engine);
        }
        let mut items = BTreeMap::new();
        for (k, x) in v["items"].as_object().unwrap() {
            let s = x["s"].as_str().unwrap_or("");
            if s != "accepted" && s != "edited" {
                continue;
            }
            let cells = x["cells"].as_object().map(|o| o.iter().filter_map(|(a, b)| b.as_str().map(|b| (a.clone(), b.chars().take(500).collect()))).collect());
            let ai = x["ai"].as_object().map(|o| AiMark { model: o.get("model").and_then(|m| m.as_str()).unwrap_or("").chars().take(120).collect(), at: o.get("at").and_then(|m| m.as_str()).unwrap_or("").into() });
            items.insert(k.clone(), Item { s: s.into(), cells, omit: x["omit"].as_bool().unwrap_or(false), ai, by: (x["by"].as_str() == Some("ai")).then(|| "ai".to_string()), t: x["t"].as_str().unwrap_or("").into() });
        }
        let was = v["engine"].as_str().unwrap_or("");
        let mut stale = 0;
        if !was.is_empty() && !engine.is_empty() && was != engine {
            let runs: Vec<String> = items.keys().filter(|k| is_run_id(k)).cloned().collect();
            stale = runs.len();
            for k in runs {
                items.remove(&k);
            }
        }
        let mut extra = BTreeMap::new();
        for (k, x) in v.as_object().unwrap() {
            if !["v", "engine", "items", "staleRuns"].contains(&k.as_str()) {
                extra.insert(k.clone(), x.clone());
            }
        }
        Review { v: REVIEW_VERSION, engine: if engine.is_empty() { was.into() } else { engine.into() }, items, stale_runs: (stale > 0).then_some(stale), extra }
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.get(id)
    }

    /// The plans marked on the set's sheets (Read a Duct Plan), as the review keeps them (`sheetPlans`), made safe.
    pub fn sheet_plans(&self) -> almosttakeoff_model::SheetPlans {
        self.extra.get("sheetPlans").and_then(almosttakeoff_model::clean_sheet_plans).unwrap_or_default()
    }

    /// The plans marked on sheet n.
    pub fn plans_on(&self, n: usize) -> Vec<almosttakeoff_model::SheetPlan> {
        self.sheet_plans().remove(&n).unwrap_or_default()
    }

    /// The review with the plans marked on sheet n set (none: the sheet read as the engine reads it).
    pub fn with_plans_on(&self, n: usize, list: Vec<almosttakeoff_model::SheetPlan>) -> Review {
        let mut sp = self.sheet_plans();
        if list.is_empty() {
            sp.remove(&n);
        } else {
            sp.insert(n, list);
        }
        let mut next = self.clone();
        match sheet_plans_value(&sp) {
            None => next.extra.remove("sheetPlans"),
            Some(v) => next.extra.insert("sheetPlans".into(), v),
        };
        next
    }
}

/// The plans marked on a set's sheets as the review file keeps them (`sheetPlans`: page -> [...]); None when none is.
pub fn sheet_plans_value(sp: &almosttakeoff_model::SheetPlans) -> Option<serde_json::Value> {
    (!sp.is_empty()).then(|| serde_json::to_value(sp.iter().map(|(k, v)| (k.to_string(), v)).collect::<BTreeMap<String, _>>()).unwrap_or_default())
}

/// The plans marked on a set's sheets (Read a Duct Plan) as its review kept beside it holds them (none: none kept).
pub fn kept_plans(set: &Path) -> almosttakeoff_model::SheetPlans {
    std::fs::read_to_string(review_path(set)).ok().map(|t| Review::clean(&t, "").sheet_plans()).unwrap_or_default()
}

/// The plans marked on a set's sheets in a review's text (handed in by a host).
pub fn plans_in(text: &str) -> almosttakeoff_model::SheetPlans {
    Review::clean(text, "").sheet_plans()
}

/// The review's checks kept with their plan views when the plans read change (a plan marked or taken away moves the
/// others' numbers: the classic's remapPlanItems): row ids p<i>:... renumbered by the view they belong to (its page,
/// title and place), those of a view no longer read dropped. before / after: the readings' plans.
pub fn remap_plan_items(review: &Review, before: &[almosttakeoff_planread::PlanView], after: &[almosttakeoff_planread::PlanView]) -> Review {
    let key = |p: &almosttakeoff_planread::PlanView| format!("{}|{}|{},{}", p.page, p.view, js_round(p.region[0] / 20.0), js_round(p.region[1] / 20.0));
    let mut at: BTreeMap<String, usize> = BTreeMap::new();
    for (i, p) in after.iter().enumerate() {
        at.entry(key(p)).or_insert(i);
    }
    let to: BTreeMap<usize, usize> = before.iter().enumerate().filter_map(|(i, p)| at.get(&key(p)).map(|j| (i, *j))).collect();
    if before.len() == after.len() && to.len() == before.len() && to.iter().all(|(a, b)| a == b) {
        return review.clone();
    }
    let mut out = review.clone();
    out.items = review
        .items
        .iter()
        .filter_map(|(k, v)| {
            let Some(rest) = k.strip_prefix('p') else { return Some((k.clone(), v.clone())) };
            let Some((n, tail)) = rest.split_once(':') else { return Some((k.clone(), v.clone())) };
            if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                return Some((k.clone(), v.clone()));
            }
            let j = to.get(&n.parse::<usize>().ok()?)?;
            Some((format!("p{j}:{tail}"), v.clone()))
        })
        .collect();
    for key in ["threads"] {
        if let Some(o) = review.extra.get(key).and_then(|t| t.as_object()) {
            let moved: serde_json::Map<String, serde_json::Value> = o
                .iter()
                .filter_map(|(k, v)| {
                    let Some(rest) = k.strip_prefix('p') else { return Some((k.clone(), v.clone())) };
                    let Some((n, tail)) = rest.split_once(':') else { return Some((k.clone(), v.clone())) };
                    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                        return Some((k.clone(), v.clone()));
                    }
                    let j = to.get(&n.parse::<usize>().ok()?)?;
                    Some((format!("p{j}:{tail}"), v.clone()))
                })
                .collect();
            out.extra.insert(key.into(), serde_json::Value::Object(moved));
        }
    }
    if let Some(p) = review.extra.get("sendView").and_then(|v| v["plan"].as_u64()) {
        if let Some(j) = to.get(&(p as usize)) {
            out.extra.insert("sendView".into(), serde_json::json!({ "plan": j }));
        }
    }
    out
}

/// JS's Math.round.
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// A duct run's row id (p<plan>:r:<n>): it changes when the set is read again.
pub fn is_run_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix('p') else { return false };
    let Some((n, tail)) = rest.split_once(':') else { return false };
    !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && tail.starts_with("r:")
}

/// A row as the review leaves it.
#[derive(Clone, Debug)]
pub struct Effective<'a> {
    pub status: Status,
    pub cells: BTreeMap<String, String>,
    pub why: Vec<String>,
    pub item: Option<&'a Item>,
}

/// An item the person vouched for (accepted, or edited by hand: not values an AI wrote).
pub fn trusted(it: &Item) -> bool {
    !it.omit && (it.s == "accepted" || (it.s == "edited" && it.ai.is_none()))
}

/// A row as the review leaves it: its state, cells and why.
pub fn effective<'a>(row: &Row, review: &'a Review) -> Effective<'a> {
    let it = review.items.get(&row.id);
    let mut cells = row.cells.clone();
    if let Some(c) = it.and_then(|i| i.cells.as_ref()) {
        for (k, v) in c {
            cells.insert(k.clone(), v.clone());
        }
    }
    let Some(i) = it else { return Effective { status: row.status0, cells, why: row.why.clone(), item: None } };
    if i.omit {
        return Effective { status: Status::Omitted, cells, why: vec!["left out of the takeoff".into()], item: it };
    }
    if i.ai.is_some() && i.s != "accepted" {
        return Effective { status: Status::Check, cells, why: vec!["values from the AI: check them, then Accept".into()], item: it };
    }
    Effective { status: if i.s == "edited" { Status::Edited } else { Status::Accepted }, cells, why: vec![], item: it }
}

/// Rows of a list (or the rows given) in the takeoff, and how many are still to check.
pub fn count_of<'a>(rows: impl IntoIterator<Item = &'a Row>, review: &Review) -> (usize, usize) {
    let (mut total, mut check) = (0, 0);
    for r in rows {
        let st = effective(r, review).status;
        if st == Status::Omitted {
            continue;
        }
        total += 1;
        if st == Status::Check {
            check += 1;
        }
    }
    (total, check)
}

/// How many of the rows AI control checked, left out or changed.
pub fn ai_count<'a>(rows: impl IntoIterator<Item = &'a Row>, review: &Review) -> usize {
    rows.into_iter().filter(|r| review.items.get(&r.id).is_some_and(|i| i.by_ai())).count()
}

/// A change to one row's item: what it becomes (None keeps that part as it was).
#[derive(Clone, Debug, Default)]
pub struct Patch {
    pub s: Option<String>,
    pub cells: Option<BTreeMap<String, String>>,
    pub omit: Option<bool>,
    /// Some(None) takes the AI's values mark away.
    pub ai: Option<Option<AiMark>>,
    /// Some(None) takes the AI badge away (the person's accept or edit).
    pub by: Option<Option<String>>,
}

/// The review with `row`'s item changed: cells merged and kept only where they differ from the reading.
pub fn set_item(review: &Review, row: &Row, patch: Patch, now: &str) -> Review {
    let mut out = review.clone();
    let prev = out.items.get(&row.id).cloned().unwrap_or_default();
    let mut next = prev.clone();
    if let Some(s) = patch.s {
        next.s = s;
    }
    if let Some(o) = patch.omit {
        next.omit = o;
    }
    if let Some(a) = patch.ai {
        next.ai = a;
    }
    if let Some(b) = patch.by {
        next.by = b;
    }
    next.t = now.into();
    if let Some(pc) = patch.cells {
        let mut all = prev.cells.clone().unwrap_or_default();
        all.extend(pc);
        let cells: BTreeMap<String, String> = all.into_iter().filter(|(k, v)| v != row.cells.get(k).map(String::as_str).unwrap_or("")).collect();
        next.cells = if cells.is_empty() { None } else { Some(cells) };
    }
    out.items.insert(row.id.clone(), next);
    out
}

/// The review with `row` back as it was read.
pub fn clear_item(review: &Review, row: &Row) -> Review {
    let mut out = review.clone();
    out.items.remove(&row.id);
    out
}

/// The rows still to check, in the order the lists give them.
pub fn rows_to_check<'a>(model: &'a Model, review: &Review) -> Vec<&'a Row> {
    model.rows().filter(|(_, r)| effective(r, review).status == Status::Check).map(|(_, r)| r).collect()
}

/// A review with its undo and redo: each change one step.
#[derive(Clone, Debug)]
pub struct History {
    pub review: Review,
    undo: Vec<Review>,
    redo: Vec<Review>,
}

impl History {
    pub fn new(review: Review) -> History {
        History { review, undo: vec![], redo: vec![] }
    }
    /// Makes `next` the review, one undo step (no step when nothing changed).
    pub fn apply(&mut self, next: Review) -> bool {
        if next == self.review {
            return false;
        }
        self.undo.push(std::mem::replace(&mut self.review, next));
        self.redo.clear();
        true
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.review, prev));
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.review, next));
        true
    }

    /// Sets what the review keeps for the screen (`key`: the plans marked, the layers), no undo step: every step of
    /// Undo and Redo keeps it too, so undoing an accept never takes a plan or a layer mark back. None: taken away.
    pub fn keep(&mut self, key: &str, value: Option<serde_json::Value>) {
        for r in std::iter::once(&mut self.review).chain(self.undo.iter_mut()).chain(self.redo.iter_mut()) {
            match &value {
                Some(v) => {
                    r.extra.insert(key.to_string(), v.clone());
                }
                None => {
                    r.extra.remove(key);
                }
            }
        }
    }
}

/// Where a set's review is kept: beside the set, "<file>.review.json".
pub fn review_path(set: &Path) -> PathBuf {
    let mut name = set.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".review.json");
    set.with_file_name(name)
}

/// The time now as ISO 8601 (UTC, to the second).
pub fn now_iso() -> String {
    let secs = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}
