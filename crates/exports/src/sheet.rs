//! A sheet's plan views as one takeoff (exports.js sheetGroups and sheetDesign): a sheet is one takeoff, each scale on
//! it a takeoff of its own; each view's design moved into the sheet's frame, its names numbered on from the views
//! before it, its notes said with its view's name.

use crate::design::{design_origin, sheet_placement};
use crate::{del, is_w, num, r2, round, s_of};
use almosttakeoff_planread::PlanView;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::LazyLock;

/// The takeoff's flag for the duct runs that need a look.
pub fn look_flag(n: usize) -> String {
    format!("{n} duct run{} a look (a size not labeled, or carried from a neighbor).", if n == 1 { " needs" } else { "s need" })
}
static LOOK_FLAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+ duct runs? needs? a look\b").unwrap());
static NUMBERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.*)-(\d+)$").unwrap());

/// The plan views that go to AlmostCAD together: one sheet at one scale.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetGroup {
    pub page: usize,
    pub sheet: String,
    pub title: String,
    pub ppf: f64,
    /// The plan views (their indices among the set's plans).
    pub plans: Vec<usize>,
}

pub fn sheet_groups(plans: &[PlanView]) -> Vec<SheetGroup> {
    let mut out: Vec<SheetGroup> = vec![];
    for (i, p) in plans.iter().enumerate() {
        let ppf = round(p.pt_per_ft.unwrap_or(0.0) * 100.0) / 100.0;
        match out.iter_mut().find(|g| g.page == p.page && g.ppf == ppf) {
            Some(g) => g.plans.push(i),
            None => out.push(SheetGroup { page: p.page, sheet: p.sheet.clone(), title: p.sheet_title.clone(), ppf, plans: vec![i] }),
        }
    }
    out
}

/// The next free name after `id` ("SA-1" -> "SA-12" when SA-1..SA-11 are taken).
fn next(id: &str, seen: &HashSet<String>) -> String {
    match NUMBERED.captures(id) {
        None => {
            let mut k = 2;
            while seen.contains(&format!("{id}-{k}")) {
                k += 1;
            }
            format!("{id}-{k}")
        }
        Some(m) => {
            let mut n: u64 = m[2].parse().unwrap_or(0);
            while seen.contains(&format!("{}-{n}", &m[1])) {
                n += 1;
            }
            format!("{}-{n}", &m[1])
        }
    }
}

/// Every name in `text` from the map, as a whole name (not inside another: no word character or dash either side).
fn rename_all(text: &str, map: &[(String, String)]) -> String {
    let mut keys: Vec<&(String, String)> = map.iter().collect();
    keys.sort_by(|a, b| b.0.chars().count().cmp(&a.0.chars().count()));
    let c: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    'scan: while i < c.len() {
        let before_ok = i == 0 || !(is_w(c[i - 1]) || c[i - 1] == '-');
        if before_ok {
            for (k, v) in &keys {
                let kc: Vec<char> = k.chars().collect();
                if c.len() - i >= kc.len() && c[i..i + kc.len()] == kc[..] {
                    let after = c.get(i + kc.len());
                    if after.is_none_or(|a| !(is_w(*a) || *a == '-')) {
                        out.push_str(v);
                        i += kc.len();
                        continue 'scan;
                    }
                }
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

fn move_pt(q: &mut Value, dx: f64, dy: f64) {
    if let Some(a) = q.as_array_mut().filter(|a| a.len() >= 2) {
        if let (Some(x), Some(y)) = (a[0].as_f64(), a[1].as_f64()) {
            a[0] = num(r2(x + dx));
            a[1] = num(r2(y + dy));
        }
    }
}

/// One sheet's plan views as ONE design takeoff. parts: [(plan, design)] of one sheet and scale; a single view comes
/// back as its own design, the whole sheet under it.
pub fn sheet_design(parts: &[(&PlanView, &Value)], file: &str) -> Option<Value> {
    if parts.is_empty() {
        return None;
    }
    if parts.len() == 1 {
        let mut d = parts[0].1.clone();
        del(&mut d["sheet"], "view_pt");
        return Some(d);
    }
    let p0 = parts[0].0;
    let ppf = p0.pt_per_ft.unwrap_or(9.0);
    let ox = parts.iter().map(|x| design_origin(x.0)[0]).fold(f64::INFINITY, f64::min);
    let oy = parts.iter().map(|x| design_origin(x.0)[1]).fold(f64::INFINITY, f64::min);
    let (mut used, mut tags): (HashSet<String>, HashSet<String>) = (HashSet::new(), HashSet::new());
    const SHARED: [&str; 5] = ["air_types", "schedules", "spec", "vd_runouts", "scope"];
    const LISTS: [&str; 8] = ["runs", "vavs", "terminals", "collars", "rooms", "symbols", "units", "existing_terminals"];
    let mut out: Vec<Vec<Value>> = vec![vec![]; LISTS.len()];
    let mut flags: Vec<String> = vec![];
    for (plan, design) in parts {
        let mut map: Vec<(String, String)> = vec![];
        for r in design["runs"].as_array().into_iter().flatten() {
            let id = s_of(&r["id"]).to_string();
            let n = if used.contains(&id) { next(&id, &used) } else { id.clone() };
            used.insert(n.clone());
            if n != id {
                map.push((id, n));
            }
        }
        for t in design["terminals"].as_array().into_iter().flatten() {
            let tag = s_of(&t["tag"]).to_string();
            if tag.is_empty() {
                continue;
            }
            let n = if tags.contains(&tag) { next(&tag, &tags) } else { tag.clone() };
            tags.insert(n.clone());
            if n != tag {
                // (a later key of the same name takes its place, as a JS Map's set does)
                match map.iter_mut().find(|e| e.0 == tag) {
                    Some(e) => e.1 = n,
                    None => map.push((tag, n)),
                }
            }
        }
        let mut own = serde_json::Map::new();
        for (k, v) in design.as_object().unwrap() {
            if !SHARED.contains(&k.as_str()) && k != "sheet" {
                own.insert(k.clone(), v.clone());
            }
        }
        let mut d = Value::Object(own);
        if !map.is_empty() {
            d = serde_json::from_str(&rename_all(&d.to_string(), &map)).unwrap();
        }
        let [vx, vy] = design_origin(plan);
        let (dx, dy) = ((vx - ox) / ppf, (vy - oy) / ppf);
        for r in d["runs"].as_array_mut().into_iter().flatten() {
            for p in r["pts"].as_array_mut().into_iter().flatten() {
                move_pt(p, dx, dy);
            }
            for a in r["acc"].as_array_mut().into_iter().flatten() {
                move_pt(&mut a["xy"], dx, dy);
            }
        }
        for k in ["vavs", "terminals", "units", "collars", "existing_terminals"] {
            for o in d[k].as_array_mut().into_iter().flatten() {
                if o.get("xy").is_some() {
                    move_pt(&mut o["xy"], dx, dy);
                }
            }
        }
        for s in d["symbols"].as_array_mut().into_iter().flatten() {
            if s.get("at").is_some() {
                move_pt(&mut s["at"], dx, dy);
            }
        }
        if let Some(rooms) = d["rooms"].as_array_mut() {
            for rm in rooms.iter_mut() {
                if let Some(a) = rm.as_array_mut() {
                    if let (Some(x), Some(y)) = (a.get(2).and_then(|v| v.as_f64()), a.get(3).and_then(|v| v.as_f64())) {
                        a[2] = num(r2(x + dx));
                        a[3] = num(r2(y + dy));
                    }
                }
            }
        }
        for (i, k) in LISTS.iter().enumerate() {
            out[i].extend(d[*k].as_array().cloned().unwrap_or_default());
        }
        for f in d["flags"].as_array().into_iter().flatten() {
            let f = s_of(f);
            if !LOOK_FLAG.is_match(f) {
                flags.push(format!("{}: {f}", plan.view));
            }
        }
    }
    let look = out[0].iter().filter(|r| s_of(&r["confidence"]) == "review").count();
    if look > 0 {
        flags.push(look_flag(look));
    }
    let d0 = parts[0].1;
    let mut scales: Vec<String> = vec![];
    for (_, d) in parts {
        let s = s_of(&d["sheet"]["scale"]);
        if !s.is_empty() && !scales.iter().any(|x| x == s) {
            scales.push(s.to_string());
        }
    }
    let titles: Vec<&str> = parts.iter().map(|x| x.0.view.as_str()).collect();
    let place = sheet_placement(p0, ox, oy);
    let mut sheet = d0["sheet"].clone();
    for (k, v) in place.clone() {
        sheet[k] = v;
    }
    sheet["scale"] = json!(scales.join(" / "));
    del(&mut sheet, "view_pt");
    if !place.contains_key("rotation_deg") {
        del(&mut sheet, "rotation_deg");
    }
    let mut res = d0.clone();
    let title = if p0.sheet_title.is_empty() { titles.join(" + ") } else { p0.sheet_title.clone() };
    res["job"] = json!(format!("{} {title}", p0.sheet).trim());
    res["source"] = json!(format!("{} {} ({})", if file.is_empty() { "drawing set" } else { file }, p0.sheet, titles.join(", ")));
    res["sheet"] = sheet;
    for (i, k) in LISTS.iter().enumerate().take(5) {
        res[*k] = Value::Array(out[i].clone());
    }
    res["flags"] = json!(flags);
    for (i, k) in LISTS.iter().enumerate().skip(5) {
        if out[i].is_empty() {
            del(&mut res, k);
        } else {
            res[*k] = Value::Array(out[i].clone());
        }
    }
    Some(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_numbered_on_and_renamed_as_whole_names() {
        let seen: HashSet<String> = ["SA-1", "SA-2"].iter().map(|s| s.to_string()).collect();
        assert_eq!(next("SA-1", &seen), "SA-3");
        assert_eq!(next("VAV", &seen), "VAV-2");
        let map = vec![("SA-1".to_string(), "SA-12".to_string())];
        assert_eq!(rename_all(r#"{"id":"SA-1","on":"SA-10","n":"SA-1b","x":"XSA-1"}"#, &map), r#"{"id":"SA-12","on":"SA-10","n":"SA-1b","x":"XSA-1"}"#);
        assert_eq!(look_flag(1), "1 duct run needs a look (a size not labeled, or carried from a neighbor).");
    }
}
