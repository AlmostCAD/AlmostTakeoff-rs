//! The open sets as the classic AlmostTakeoff's SETS group and set panel have them (ui/sets.js, panels.js, app.js
//! #bindKeys, paletteRequest): Previous Set and Next Set (Ctrl+PageUp, Ctrl+PageDown, round again at the ends), Close
//! Set (Ctrl+W), stopping a reading (Stop, Esc: the set is not opened, a Read Again leaves the set as it was), the set's
//! own line (its name, a DXF or a DWG and how it was converted, its sheets), a set dropped on the window opened, and
//! Help's F1 context: the button the pointer is over (a row's, the toolbar's, the tabs'), else the panel it is over,
//! and the commands run lately.

use crate::app::TakeoffApp;
use serde_json::{json, Value};

/// The panels F1 names when the pointer is over no button: the area of Help's articles about it (the classic's ribbon
/// groups: READ the set and its sheets, REVIEW the lists, the sheet and the rows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Sets,
    Found,
    Layers,
    Sheet,
    Rows,
}

impl Panel {
    pub fn area(self) -> &'static str {
        match self {
            Panel::Sets => "READ",
            _ => "REVIEW",
        }
    }
}

/// What the window's buttons do as commands (Help's pages name commands): a button's name to its command.
pub fn command_of_button(name: &str) -> Option<&'static str> {
    Some(match name.trim_end_matches('…') {
        "Open" => "set.open",
        "Read Again" => "set.reread",
        "Read a Duct Plan" => "plan.read",
        "Compare With Earlier Set" => "set.compare",
        "Next to Check" => "review.next",
        "Ask AI" => "review.ask_ai",
        "AI Fill" => "review.ai_fill",
        "Accept" => "review.accept",
        "Fix" => "review.edit",
        "Leave out" => "review.leave_out",
        "Show" => "review.show",
        "Use the Reading" => "review.reset",
        "Export for AlmostCAD" => "export.almostcad",
        "Export CSV" => "export.csv",
        "Export takeoff JSON" => "export.json",
        "Export Layouts" => "export.layouts",
        "Export Changes CSV" => "export.changes",
        "Send to AlmostCAD" => "send.almostcad",
        "Send to AlmostCAM" => "send.almostcam",
        "Undo" => "review.undo",
        "Redo" => "review.redo",
        "Fit" | "Fit the sheet" => "view.fit",
        "Home" => "view.home",
        "Previous Set" => "set.prev",
        "Next Set" => "set.next",
        "Close Set" => "set.close",
        "Stop" => "set.stop",
        "Show as Layers" => "layers.show",
        "Color by Layer" => "layers.color",
        "Show All" | "Show All Layers" => "layers.all",
        _ => return None,
    })
}

/// How a set came: its name without the ending, a DXF or a DWG and how it was converted, its sheets.
pub fn set_line(name: &str, converted: Option<&str>, sheets: usize) -> String {
    let lower = name.to_ascii_lowercase();
    let stem = ["pdf", "dxf", "dwg"].iter().find_map(|e| lower.strip_suffix(&format!(".{e}")).map(|s| &name[..s.len()])).unwrap_or(name);
    let how = if lower.ends_with(".dxf") {
        " (DXF)".to_string()
    } else if lower.ends_with(".dwg") {
        match converted {
            Some("oda") => " (DWG, converted by the ODA File Converter)".into(),
            Some("builtin") => " (DWG, read by AlmostTakeoff)".into(),
            _ => " (DWG, converted by LibreDWG)".into(),
        }
    } else {
        String::new()
    };
    format!("{stem}{how} · {sheets} sheet{}", if sheets == 1 { "" } else { "s" })
}

impl TakeoffApp {
    /// The tabs in the strip's order: the sets, then the building models. -> (is a set, index)
    fn tab_order(&self) -> Vec<(bool, usize)> {
        (0..self.docs.len()).map(|i| (true, i)).chain((0..self.models.len()).map(|i| (false, i))).collect()
    }

    /// How many tabs are open (sets and building models).
    pub fn tab_count(&self) -> usize {
        self.docs.len() + self.models.len()
    }

    /// Previous Set / Next Set (Ctrl+PageUp / Ctrl+PageDown): the tab before / after the one shown, round again at the
    /// ends. -> false when there is no other tab.
    pub fn step_set(&mut self, by: i64) -> bool {
        let order = self.tab_order();
        if order.len() < 2 {
            return false;
        }
        let at = match (self.active, self.shown_model) {
            (Some(i), _) => order.iter().position(|t| *t == (true, i)),
            (None, Some(i)) => order.iter().position(|t| *t == (false, i)),
            _ => None,
        };
        let next = match at {
            Some(a) => (a as i64 + by).rem_euclid(order.len() as i64) as usize,
            None if by < 0 => order.len() - 1,
            None => 0,
        };
        match order[next] {
            (true, i) => {
                self.active = Some(i);
                self.shown_model = None;
            }
            (false, i) => self.show_model(i),
        }
        true
    }

    /// Close Set (Ctrl+W): the set or building model shown. -> false when none is shown.
    pub fn close_shown(&mut self) -> bool {
        match (self.active, self.shown_model) {
            (Some(i), _) => self.close(i),
            (None, Some(i)) => self.close_model(i),
            _ => return false,
        }
        true
    }

    /// The set's keys, wherever the keys are not being typed into: Ctrl+PageUp / Ctrl+PageDown the tabs, Ctrl+W closes
    /// the one shown, Esc stops a reading.
    pub(crate) fn set_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        use egui::{Key, Modifiers};
        let (prev, next, close) = ctx.input_mut(|i| (i.consume_key(Modifiers::COMMAND, Key::PageUp), i.consume_key(Modifiers::COMMAND, Key::PageDown), i.consume_key(Modifiers::COMMAND, Key::W)));
        let stop = self.escape && self.reading().is_some();
        if stop {
            self.escape = false;
        }
        if prev {
            self.run_noted("set.prev");
            self.step_set(-1);
        }
        if next {
            self.run_noted("set.next");
            self.step_set(1);
        }
        if close {
            self.run_noted("set.close");
            self.close_shown();
        }
        if stop {
            self.run_noted("set.stop");
            self.stop_reading();
        }
    }

    /// Stop (Esc): the set being read is not opened (a Read Again leaves the set as it was). -> whether a reading was
    /// stopped.
    pub fn stop_reading(&mut self) -> bool {
        let Some(name) = self.reading().map(String::from) else { return false };
        self.stop_job();
        self.note = Some(format!("Reading {name} was stopped"));
        true
    }

    /// Sets dropped on the window: each opened by its file (a PDF or DXF set, or a building model). In the hub the host
    /// page takes a drop first and opens the file through the hub, which keeps its answers beside it (on the web the
    /// window is told no file's place).
    pub(crate) fn take_drops(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            let path = f.path().to_path_buf();
            let name = crate::set::file_name_of(&path);
            let lower = name.to_ascii_lowercase();
            if !(lower.ends_with(".pdf") || lower.ends_with(".dxf") || lower.ends_with(".dwg") || almosttakeoff_modelread::is_model_file(&name)) {
                self.note = Some(format!("{name} is not a drawing set (PDF, DXF) or a building model (IFC)"));
                continue;
            }
            if path.is_absolute() {
                self.open_path(path);
            }
        }
    }

    /// A command run (for Help: the commands run lately, newest first).
    pub fn run_noted(&mut self, id: &str) {
        let t = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        self.ran.insert(0, (id.to_string(), t));
        self.ran.truncate(20);
    }

    /// The panel the pointer is over, kept as the window lays it out.
    pub(crate) fn note_panel(&mut self, panel: Panel, rect: egui::Rect) {
        self.panels.push((panel, rect));
    }

    /// Help's F1 context: the button the pointer is over (its command), else the panel it is over (the area of Help's
    /// articles about it), the commands run lately, and whether a set is open.
    pub fn help_context(&self) -> Value {
        let at = self.ctx.input(|i| i.pointer.hover_pos());
        let mut hover = Value::Null;
        let mut area = "";
        if let Some(p) = at {
            // the smallest button under the pointer that is a command
            let hit = self.places.values().filter(|(_, r, _)| r.contains(p)).filter_map(|(n, r, _)| command_of_button(n).map(|c| (c, n, r.area()))).min_by(|a, b| a.2.total_cmp(&b.2));
            if let Some((id, name, _)) = hit {
                hover = json!({ "id": id, "label": name.trim_end_matches('…') });
            } else if let Some((panel, _)) = self.panels.iter().filter(|(_, r)| r.contains(p)).min_by(|a, b| a.1.area().total_cmp(&b.1.area())) {
                area = panel.area();
            }
        }
        json!({
            "area": area,
            "mode": if self.doc().is_some() { "set" } else { "empty" },
            "hover": hover,
            "recent": self.ran.iter().map(|(id, t)| json!({ "id": id, "t": t })).collect::<Vec<_>>(),
        })
    }
}
