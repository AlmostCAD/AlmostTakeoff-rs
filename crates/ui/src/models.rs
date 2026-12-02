//! A building model's tab (the classic AlmostTakeoff's Building Model window): an IFC file, or a Revit file the hub's
//! Revit reader wrote as IFC, read into its levels; each level's duct put together into a takeoff, listed with what it
//! has, drawn from above, and sent on: to AlmostCAD TAKEOFF or AlmostCAM (through the hub), or saved as a CSV. Its duct
//! is already exact, so there is nothing to check row by row.

use almosttakeoff_modelread::{self as mr, ModelRead, Takeoff};
use serde_json::Value;
use std::path::PathBuf;

/// One open building model.
pub struct ModelDoc {
    /// The tab's key.
    pub key: u64,
    pub read: ModelRead,
    /// Where it is (or only its name).
    pub path: PathBuf,
    /// Each level's takeoff, in the order of `read.levels`.
    pub takeoffs: Vec<Takeoff>,
    /// The level drawn.
    pub shown: usize,
    /// What the window says first: what it was read from and how.
    pub intro: String,
    /// The notes: what the reading could not be sure of.
    pub notes: Vec<String>,
}

impl ModelDoc {
    pub fn new(key: u64, path: PathBuf, mut read: ModelRead) -> ModelDoc {
        let takeoffs = mr::model_takeoffs(&mut read);
        // (the ducts the Revit reader wrote as boxes, the whole model's, in the first line; each level's own words of it in
        // the notes, with the level's name when more than one level has them)
        let rc = mr::model_revit_counts(&read.model);
        let named = takeoffs.iter().filter(|t| t.revit.is_some()).count() > 1;
        let mut notes: Vec<String> = Vec::new();
        for (lv, t) in read.levels.iter().zip(&takeoffs) {
            let own: Vec<String> = t.revit.as_ref().map(mr::revit_words).unwrap_or_default();
            for f in t.json["flags"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                let x = if named && own.iter().any(|o| o == f) && f != mr::REVIT_FITTINGS { format!("{}: {f}", lv.name) } else { f.to_string() };
                if !notes.contains(&x) {
                    notes.push(x);
                }
            }
        }
        let from = if read.from == "rvt" {
            "Revit file".to_string()
        } else {
            match mr::schema_word(&read.model.schema) {
                Some(w) => format!("IFC model ({w})"),
                None => "IFC model".to_string(),
            }
        };
        let counts = rc.map(|c| format!(" ({})", mr::revit_line(&c))).unwrap_or_default();
        let intro = format!("Read from the {from}: the duct of each level put together into a takeoff{counts}.");
        let shown = takeoffs.iter().position(|t| t.json["runs"].as_array().is_some_and(|r| !r.is_empty())).unwrap_or(0);
        ModelDoc { key, read, path, takeoffs, shown, intro, notes }
    }

    pub fn name(&self) -> &str {
        &self.read.name
    }

    /// A level as the list names it: "Level 1", "Tunnel Ventilation (facility part)".
    pub fn level_name(&self, i: usize) -> String {
        let lv = &self.read.levels[i];
        match lv.kind {
            Some(k) => format!("{} ({})", lv.name, k.to_lowercase()),
            None => lv.name.clone(),
        }
    }

    /// A level's duct lines, air devices, VAV boxes and units.
    pub fn counts(&self, i: usize) -> [usize; 4] {
        let t = &self.takeoffs[i].json;
        let n = |k: &str| t[k].as_array().map(Vec::len).unwrap_or(0);
        [n("runs"), n("terminals"), n("vavs"), n("units")]
    }

    /// The level a request names: its number in the list (0 up), its name, or the one drawn.
    pub fn level_of(&self, v: &Value) -> Result<usize, String> {
        match v {
            Value::Number(n) => n.as_u64().map(|n| n as usize).filter(|n| *n < self.takeoffs.len()).ok_or_else(|| format!("{} has {} levels (0 to {}).", self.name(), self.takeoffs.len(), self.takeoffs.len().saturating_sub(1))),
            Value::String(s) if !s.trim().is_empty() => {
                let s = s.trim();
                if let Ok(n) = s.parse::<usize>() {
                    if n < self.takeoffs.len() {
                        return Ok(n);
                    }
                }
                (0..self.takeoffs.len())
                    .find(|&i| self.read.levels[i].name.eq_ignore_ascii_case(s) || self.level_name(i).eq_ignore_ascii_case(s))
                    .ok_or_else(|| format!("{} has no level \"{s}\": its levels are {}.", self.name(), (0..self.takeoffs.len()).map(|i| self.level_name(i)).collect::<Vec<_>>().join(", ")))
            }
            _ => Ok(self.shown),
        }
    }

    /// A level's takeoff as a CSV (with the byte-order mark spreadsheets read UTF-8 by), and its file's name.
    pub fn csv(&self, i: usize) -> (String, String) {
        let t = &self.takeoffs[i].json;
        (format!("{} takeoff.csv", t["job"].as_str().unwrap_or("Model")), format!("\u{feff}{}", mr::model_csv(t)))
    }
}
