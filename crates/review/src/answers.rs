//! What the `almosttakeoff` tool answers when it looks (automation-answers.js): the sheet index, the lists, the plan
//! views, a list's rows, one row, the work list and the set's notes - small and paged (25 by default, at most 100), a
//! cell cut at 80 characters, every item with its id and its state.

use crate::model::{is_glyph_row, List, Model, Row, Status};
use crate::review::{ai_count, count_of, effective, Review};
use almosttakeoff_exports::sheet_groups;
use almosttakeoff_pipeline::SetResult;
use serde_json::{json, Map, Value};

pub const PAGE_DEFAULT: usize = 25;
pub const PAGE_MAX: usize = 100;
const CELL_MAX: usize = 80;

/// "M-101", "m101" and "M 101" are the same sheet.
pub fn sheet_key(s: &str) -> String {
    s.to_uppercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// A text cut to n characters (white space squeezed), with an ellipsis when cut.
pub fn cut(v: &str, n: usize) -> String {
    let t = v.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > n {
        format!("{}…", t.chars().take(n - 1).collect::<String>())
    } else {
        t
    }
}

fn int(v: &Value, d: usize, lo: usize, hi: usize) -> usize {
    match v.as_f64() {
        Some(f) if f.is_finite() => (f.floor().max(lo as f64).min(hi as f64)) as usize,
        _ => d,
    }
}

/// One page of items: (total, offset, next_offset, the page).
pub fn paged<T: Clone>(items: &[T], offset: &Value, limit: &Value) -> (usize, usize, Value, Vec<T>) {
    let o = int(offset, 0, 0, usize::MAX / 2);
    let n = int(limit, PAGE_DEFAULT, 1, PAGE_MAX);
    let slice: Vec<T> = items.iter().skip(o).take(n).cloned().collect();
    let next = if o + n < items.len() { json!(o + n) } else { Value::Null };
    (items.len(), o, next, slice)
}

/// A list by its id or its label (any case).
pub fn find_list<'a>(model: &'a Model, r: &str) -> Option<&'a List> {
    let t = r.trim();
    if t.is_empty() {
        return None;
    }
    model.list(t).or_else(|| model.lists.iter().find(|l| l.label.eq_ignore_ascii_case(t) || l.title.eq_ignore_ascii_case(t)))
}

/// A sheet by the number the index shows ("M-101") or its page number.
pub fn find_sheet<'a>(model: &'a Model, sheet: Option<&str>, page: Option<usize>) -> Option<&'a crate::model::SheetRow> {
    if let Some(p) = page {
        return model.sheets.iter().find(|s| s.n == p);
    }
    let k = sheet_key(sheet?);
    if k.is_empty() {
        return None;
    }
    model.sheets.iter().find(|s| sheet_key(&s.number) == k)
}

/// A row's state for an answer: (status, by AI, values from AI).
fn state_of<'a>(row: &Row, review: &'a Review) -> (crate::review::Effective<'a>, bool, bool) {
    let e = effective(row, review);
    let by = e.item.is_some_and(|i| i.by_ai());
    let aiv = e.item.is_some_and(|i| i.ai.is_some() && i.s != "accepted");
    (e, by, aiv)
}

/// A row in a list: its id, label, state and the columns the list shows (full: every cell).
pub fn row_brief(row: &Row, list: Option<&List>, review: &Review, full: bool) -> Value {
    let (e, by, aiv) = state_of(row, review);
    let keys: Vec<String> = if full { e.cells.keys().cloned().collect() } else { list.map(|l| l.columns.iter().map(|c| c.key.clone()).collect()).unwrap_or_default() };
    let mut cells = Map::new();
    for k in keys {
        let v = cut(e.cells.get(&k).map(String::as_str).unwrap_or(""), CELL_MAX);
        if !v.is_empty() {
            cells.insert(k, json!(v));
        }
    }
    let mut out = json!({ "id": row.id, "label": cut(&row.label, CELL_MAX), "status": e.status.word(), "cells": cells });
    if by {
        out["by"] = json!("ai");
    }
    if aiv {
        out["ai_values"] = json!(true);
    }
    if !row.sheet.is_empty() {
        out["sheet"] = json!(row.sheet);
    }
    if e.status == Status::Check && !e.why.is_empty() {
        out["why"] = json!(e.why.iter().take(3).map(|w| cut(w, 140)).collect::<Vec<_>>());
    }
    out
}

pub type Answer = Result<Value, String>;

/// The sheet index.
pub fn sheets_answer(model: &Model, p: &Value) -> Answer {
    let mut rows: Vec<&crate::model::SheetRow> = model.sheets.iter().collect();
    if let Some(sh) = p["sheet"].as_str().filter(|s| !s.is_empty()) {
        let s = find_sheet(model, Some(sh), None).ok_or_else(|| format!("There is no sheet \"{sh}\". sheets lists them (no sheet = all)."))?;
        rows = vec![s];
    }
    let items: Vec<Value> = rows
        .iter()
        .map(|s| {
            let lists: Vec<&str> = model.lists.iter().filter(|l| l.rows.iter().any(|r| r.page == Some(s.n))).map(|l| l.id.as_str()).collect();
            json!({ "page": s.n, "number": s.number, "title": cut(&s.title, 60), "kind": s.kind_word, "taken": s.read, "text": if s.chars_total > 0 { format!("{} of {} characters read", s.chars_read, s.chars_total) } else { "no text".into() }, "lists": lists })
        })
        .collect();
    let (total, offset, next, page) = paged(&items, &p["offset"], &p["limit"]);
    Ok(json!({ "sheets": page, "total": total, "offset": offset, "next_offset": next }))
}

/// Every list with its row, to-check and AI counts.
pub fn lists_answer(model: &Model, review: &Review) -> Value {
    let lists: Vec<Value> = model
        .lists
        .iter()
        .map(|l| {
            let (_, check) = count_of(&l.rows, review);
            let mut o = json!({ "id": l.id, "label": cut(&l.label, 60), "group": l.group, "rows": l.rows.len(), "check": check });
            let n = ai_count(&l.rows, review);
            if n > 0 {
                o["by_ai"] = json!(n);
            }
            if l.group == "schedules" {
                o["sheet"] = json!(l.sheets.first());
            } else if !l.sheets.is_empty() {
                o["sheets"] = json!(l.sheets.iter().take(8).collect::<Vec<_>>());
            }
            if l.id == "glyphs" || l.id == "library" {
                o["note"] = json!("characters are learned by the person, not by AI");
            }
            o
        })
        .collect();
    json!({ "lists": lists })
}

/// A sheet takeoff a send offers: its group number, plan views, sheet, label and counts (model.js sheetChoices).
#[derive(Clone, Debug)]
pub struct Choice {
    pub i: usize,
    pub plans: Vec<usize>,
    pub page: usize,
    pub sheet: String,
    pub label: String,
    pub devices: usize,
    pub runs: usize,
}

/// The sheets a send offers, from the reviewed designs.
pub fn sheet_choices(result: &SetResult, designs: &[Option<Value>]) -> Vec<Choice> {
    let views: Vec<(String, usize, usize)> = result
        .plans
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let scale = match &p.scale_read {
                Some(sr) => format!(" (drawn at {sr}, titled {})", p.scale),
                None if !p.scale.is_empty() => format!(" ({})", p.scale),
                None => String::new(),
            };
            let d = designs.get(i).and_then(|d| d.as_ref());
            let n = |k: &str, or: usize| d.and_then(|d| d[k].as_array()).map(|a| a.len()).unwrap_or(or);
            (format!("{} · {}{scale}", p.sheet, p.view), n("terminals", p.devices.len()), n("runs", p.runs.len()))
        })
        .collect();
    sheet_groups(&result.plans)
        .into_iter()
        .enumerate()
        .map(|(i, g)| {
            if g.plans.len() == 1 {
                let v = &views[g.plans[0]];
                return Choice { i, plans: g.plans.clone(), page: g.page, sheet: g.sheet.clone(), label: v.0.clone(), devices: v.1, runs: v.2 };
            }
            let p0 = &result.plans[g.plans[0]];
            let scale = p0.scale_read.clone().unwrap_or_else(|| p0.scale.clone());
            let titles = g.plans.iter().map(|&pi| result.plans[pi].view.clone()).collect::<Vec<_>>().join(" + ");
            Choice {
                i,
                plans: g.plans.clone(),
                page: g.page,
                sheet: g.sheet.clone(),
                label: format!("{} · {} ({} plan views{})", g.sheet, if g.title.is_empty() { titles } else { g.title.clone() }, g.plans.len(), if scale.is_empty() { String::new() } else { format!(", {scale}") }),
                devices: g.plans.iter().map(|&pi| views[pi].1).sum(),
                runs: g.plans.iter().map(|&pi| views[pi].2).sum(),
            }
        })
        .collect()
}

/// The plan views read, each with its sheet takeoff group (what send takes).
pub fn plans_answer(result: &SetResult, designs: &[Option<Value>]) -> Value {
    let groups = sheet_choices(result, designs);
    let group_of = |pi: usize| groups.iter().find(|g| g.plans.contains(&pi)).map(|g| g.i);
    json!({
        "plans": result.plans.iter().enumerate().map(|(i, p)| json!({ "plan": i, "sheet": p.sheet, "page": p.page, "title": cut(&p.view, 60), "scale": p.scale_read.clone().unwrap_or_else(|| p.scale.clone()), "group": group_of(i), "devices": p.devices.len(), "runs": p.runs.len() })).collect::<Vec<_>>(),
        "groups": groups.iter().map(|g| json!({ "group": g.i, "sheet": g.sheet, "label": cut(&g.label, 100), "devices": g.devices, "runs": g.runs })).collect::<Vec<_>>(),
    })
}

struct Filter<'a> {
    list: Option<&'a List>,
    key: String,
    plan: Option<usize>,
    status: Option<Status>,
}

impl Filter<'_> {
    fn ok(&self, r: &Row, review: &Review) -> bool {
        (self.key.is_empty() || sheet_key(&r.sheet) == self.key || (!r.sheet.is_empty() && sheet_key(&r.sheet).starts_with(&self.key)))
            && self.plan.is_none_or(|p| r.plan == Some(p))
            && self.status.is_none_or(|s| effective(r, review).status == s)
    }
}

fn row_filter<'a>(model: &'a Model, p: &Value, status: Option<Status>) -> Result<Filter<'a>, String> {
    let list = match p["list"].as_str().filter(|s| !s.is_empty()) {
        Some(l) => Some(find_list(model, l).ok_or_else(|| format!("There is no list \"{l}\". lists gives the ids."))?),
        None => None,
    };
    let sheet = p["sheet"].as_str().unwrap_or("");
    let key = sheet_key(sheet);
    if !key.is_empty() && !model.sheets.iter().any(|s| sheet_key(&s.number) == key) {
        return Err(format!("There is no sheet \"{sheet}\". sheets lists them."));
    }
    let status = match status {
        Some(s) => Some(s),
        None => match p["status"].as_str().filter(|s| !s.is_empty()) {
            Some(w) => Some(Status::of_word(w).ok_or_else(|| format!("status is one of check, read, accepted, edited, omitted (not \"{w}\")."))?),
            None => None,
        },
    };
    Ok(Filter { list, key, plan: p["plan"].as_u64().map(|v| v as usize), status })
}

/// A list's rows, filtered and paged.
pub fn rows_answer(model: &Model, review: &Review, p: &Value) -> Answer {
    if p["list"].as_str().is_none_or(|s| s.is_empty()) {
        return Err("rows needs list: a list id from lists (for example devices, runs, or s0 for the first schedule).".into());
    }
    let f = row_filter(model, p, None)?;
    let l = f.list.unwrap();
    let rows: Vec<&Row> = l.rows.iter().filter(|r| f.ok(r, review)).collect();
    let (total, offset, next, page) = paged(&rows, &p["offset"], &p["limit"]);
    let full = p["full"].as_bool() == Some(true);
    Ok(json!({ "list": l.id, "rows": page.iter().map(|r| row_brief(r, Some(l), review, full)).collect::<Vec<_>>(), "total": total, "offset": offset, "next_offset": next }))
}

/// One row in full: every cell, what was read, what can be changed.
pub fn row_answer(model: &Model, review: &Review, id: &str) -> Answer {
    let row = model.row(id).ok_or_else(|| format!("There is no item \"{id}\". rows and to_check give ids (they change when the set is read again)."))?;
    let list = model.list(&row.list);
    let (e, by, aiv) = state_of(row, review);
    let mut was = Map::new();
    if let Some(c) = e.item.and_then(|i| i.cells.as_ref()) {
        for (k, v) in &e.cells {
            if c.contains_key(k) && row.cells.get(k).map(String::as_str).unwrap_or("") != v {
                was.insert(k.clone(), json!(cut(row.cells.get(k).map(String::as_str).unwrap_or(""), CELL_MAX)));
            }
        }
    }
    let mut cells = Map::new();
    for (k, v) in &e.cells {
        let t = cut(v, 200);
        if !t.is_empty() {
            cells.insert(k.clone(), json!(t));
        }
    }
    let glyph = is_glyph_row(row) || row.list == "changes";
    let editable: Vec<Value> = if glyph { vec![] } else { row.fields.iter().map(|f| { let mut o = json!({ "key": f.key, "label": f.label, "type": f.ty.word() }); if let Some(h) = &f.hint { o["hint"] = json!(cut(h, 100)); } o }).collect() };
    let mut out = json!({ "id": row.id, "list": row.list, "label": cut(&row.label, CELL_MAX), "status": e.status.word(), "cells": cells, "editable": editable });
    if !row.sheet.is_empty() {
        out["sheet"] = json!(row.sheet);
    }
    if let Some(pg) = row.page {
        out["page"] = json!(pg);
    }
    if !row.where_.is_empty() {
        out["where"] = json!(cut(&row.where_, 100));
    }
    if !was.is_empty() {
        out["read_as"] = Value::Object(was);
    }
    if by {
        out["by"] = json!("ai");
    }
    if aiv {
        out["ai_values"] = json!(true);
    }
    if e.status == Status::Check {
        out["why"] = json!(e.why.iter().take(6).map(|w| cut(w, 200)).collect::<Vec<_>>());
    }
    if list.is_some_and(|l| l.group == "plans") {
        if let Some(line) = &row.line {
            out["run_points"] = json!(line.len());
        }
    }
    if glyph {
        out["note"] = json!(if row.list == "changes" { "a change since the earlier set: the person decides" } else { "a character is learned by the person, not by AI" });
    }
    Ok(out)
}

/// The rows still to check, in the order the lists give them: the work list.
pub fn to_check_answer(model: &Model, review: &Review, p: &Value) -> Answer {
    let f = row_filter(model, p, Some(Status::Check))?;
    let mut rows: Vec<(&List, &Row)> = vec![];
    let lists: Vec<&List> = match f.list {
        Some(l) => vec![l],
        None => model.lists.iter().collect(),
    };
    for l in lists {
        for r in &l.rows {
            if f.ok(r, review) {
                rows.push((l, r));
            }
        }
    }
    let (total, offset, next, page) = paged(&rows, &p["offset"], &p["limit"]);
    let items: Vec<Value> = page
        .iter()
        .map(|(l, r)| {
            let mut b = row_brief(r, Some(l), review, false);
            b["list"] = json!(l.id);
            if is_glyph_row(r) || l.id == "changes" {
                b["person_only"] = json!(true);
            }
            b
        })
        .collect();
    Ok(json!({ "to_check": items, "total": total, "offset": offset, "next_offset": next }))
}

/// The set's notes (the engine's flags) and the totals.
pub fn flags_answer(result: &SetResult, model: &Model, review: &Review) -> Value {
    let flags: Vec<String> = result.flags.iter().map(|t| cut(t, 300)).collect();
    let (total, check) = model.lists.iter().fold((0, 0), |a, l| { let (t, c) = count_of(&l.rows, review); (a.0 + t, a.1 + c) });
    json!({ "flags": flags.iter().take(40).collect::<Vec<_>>(), "flags_total": flags.len(), "rows": total, "to_check": check, "sheets": model.sheets.len(), "schedules": result.schedules.len(), "plan_views": result.plans.len() })
}
