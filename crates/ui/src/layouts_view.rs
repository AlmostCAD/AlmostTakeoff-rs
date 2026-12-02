//! Export Layouts (the classic's exporttemplates.js): your own CSV layouts - the lines at the top with their fill-ins,
//! the sections and columns you want in your order, named your way - made, changed and deleted in a window of their
//! own with the open set's takeoff previewed in the layout as it is changed; kept as the suite's export templates
//! (Documents\AlmostCAD\Templates\Takeoff Exports, the same files the classic AlmostTakeoff keeps; in the hub, through
//! the hub's template library). Export CSV then asks which layout (Standard, or one of yours) and its fill-ins.

use crate::app::TakeoffApp;
use almosttakeoff_exports::layout::{field_start, layout_csv, layout_fields, layout_file_name, layout_template, section_name, standard_layout, template_file_name, template_layout, Layout};
use egui::Ui;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// A layout kept: its file's name, its name and description, the layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub file: String,
    pub name: String,
    pub description: String,
    pub layout: Layout,
}

/// Hands a host a layout to keep (file, the template's JSON) or to delete (file, None): the web, whose library the hub
/// keeps (`almosttakeoff:layout`); the host hands the list back with `layouts`.
pub type LayoutHook = Box<dyn FnMut(&str, Option<String>)>;

/// The layout being made or changed.
#[derive(Clone, Debug)]
pub struct Editing {
    /// The file it replaces (none: a new one).
    pub file: Option<String>,
    pub name: String,
    pub description: String,
    pub lines: String,
    pub layout: Layout,
    pub error: Option<String>,
}

/// Export CSV's choice: the layout picked ('' Standard) and its fill-ins.
#[derive(Clone, Debug, Default)]
pub struct Choosing {
    pub file: String,
    pub values: Vec<(String, String)>,
}

/// The layouts' window and Export CSV's chooser.
#[derive(Default)]
pub struct Layouts {
    pub kept: Vec<Kept>,
    pub open: bool,
    pub editing: Option<Editing>,
    pub choosing: Option<Choosing>,
    /// The layout Export CSV used last ('' Standard).
    pub last: String,
    /// The folder of the export templates (a PC), when the window keeps them itself.
    pub folder: Option<PathBuf>,
    pub said: Option<String>,
}

/// The suite's folder of export templates on this PC (Documents\AlmostCAD\Templates\Takeoff Exports).
pub fn templates_folder() -> Option<PathBuf> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join("Documents").join("AlmostCAD").join("Templates").join("Takeoff Exports"))
}

/// The time now as (year, month, day, hour, minute), UTC (what [Date] fills with when no clock of the PC's zone is at hand).
fn now_parts() -> (i32, u32, u32, u32, u32) {
    let t = crate::app::now_text();
    let n = |a: usize, b: usize| t.get(a..b).and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
    (n(0, 4) as i32, n(5, 7), n(8, 10), n(11, 13), n(14, 16))
}

impl TakeoffApp {
    /// The layouts kept in the folder, read again (a PC).
    pub fn read_layouts(&mut self) {
        let Some(dir) = self.layouts.folder.clone().or_else(templates_folder) else { return };
        self.layouts.folder = Some(dir.clone());
        let mut kept = vec![];
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) != Some("actemplate") {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&p) else { continue };
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
                if let Ok((name, description, layout)) = template_layout(&v) {
                    kept.push(Kept { file: p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(), name, description, layout });
                }
            }
        }
        kept.sort_by_key(|k| k.name.to_lowercase());
        self.layouts.kept = kept;
    }

    /// The layouts a host keeps, handed over (the web in the hub): [{file, template}].
    pub fn set_layouts(&mut self, items: &serde_json::Value) {
        let mut kept: Vec<Kept> = items.as_array().into_iter().flatten().filter_map(|x| {
            let (name, description, layout) = template_layout(&x["template"]).ok()?;
            Some(Kept { file: x["file"].as_str().unwrap_or("").to_string(), name, description, layout })
        }).collect();
        kept.sort_by_key(|k| k.name.to_lowercase());
        self.layouts.kept = kept;
    }

    pub fn on_layouts(&mut self, hook: LayoutHook) {
        self.layout_hook = Some(hook);
    }

    /// Export Layouts: the window of your layouts.
    pub fn open_layouts(&mut self) {
        if self.layout_hook.is_none() {
            self.read_layouts();
        }
        self.layouts.open = true;
        self.layouts.editing = None;
    }

    /// A layout saved (`editing`): kept as a template, the list read again. -> Err with words.
    pub fn save_layout(&mut self) -> Result<(), String> {
        let e = self.layouts.editing.clone().ok_or("No layout is being made.")?;
        if e.name.trim().is_empty() {
            return Err("Give the layout a name".into());
        }
        if !e.layout.sections.iter().any(|s| s.on) {
            return Err("Tick at least one section".into());
        }
        let mut layout = e.layout.clone();
        layout.title = e.lines.lines().take(12).map(String::from).collect();
        let t = layout_template(&e.name, &e.description, &layout, &crate::app::now_text())?;
        let file = template_file_name(&e.name);
        // (another layout of that name is replaced: the editor said so)
        if let Some(hook) = self.layout_hook.as_mut() {
            if let Some(old) = e.file.as_ref().filter(|f| **f != file) {
                hook(old, None);
            }
            hook(&file, Some(t.to_string()));
        } else {
            let dir = self.layouts.folder.clone().or_else(templates_folder).ok_or("This window has no folder to keep layouts in.")?;
            std::fs::create_dir_all(&dir).map_err(|er| format!("The layout was not saved: {er}"))?;
            std::fs::write(dir.join(&file), serde_json::to_string_pretty(&t).unwrap_or_default()).map_err(|er| format!("The layout was not saved: {er}"))?;
            if let Some(old) = e.file.as_ref().filter(|f| **f != file) {
                let _ = std::fs::remove_file(dir.join(old));
            }
            self.read_layouts();
        }
        self.layouts.editing = None;
        self.layouts.said = Some(format!("Layout saved: {}", e.name.trim()));
        Ok(())
    }

    /// A layout deleted.
    pub fn delete_layout(&mut self, file: &str) {
        if let Some(hook) = self.layout_hook.as_mut() {
            hook(file, None);
        } else if let Some(dir) = self.layouts.folder.clone() {
            let _ = std::fs::remove_file(dir.join(file));
            self.read_layouts();
        }
        self.layouts.kept.retain(|k| k.file != file);
    }

    /// Export CSV: with layouts of your own, which one (and its fill-ins) is asked first; else the standard CSV.
    pub fn export_csv(&mut self) {
        if self.layout_hook.is_none() {
            self.read_layouts();
        }
        if self.layouts.kept.is_empty() {
            self.run_export(crate::set::Export::Csv);
            return;
        }
        let file = if self.layouts.kept.iter().any(|k| k.file == self.layouts.last) { self.layouts.last.clone() } else { String::new() };
        self.layouts.choosing = Some(Choosing { values: self.fill_ins(&file), file });
    }

    /// The fill-ins a layout asks for, with what each starts with.
    fn fill_ins(&self, file: &str) -> Vec<(String, String)> {
        let set = self.doc().map(|d| d.set.name.clone()).unwrap_or_default();
        self.layouts.kept.iter().find(|k| k.file == file).map(|k| layout_fields(&k.layout).into_iter().map(|f| { let v = field_start(&f, &set, now_parts()); (f, v) }).collect()).unwrap_or_default()
    }

    /// Export CSV in the layout chosen (none: the standard CSV).
    pub fn export_in_layout(&mut self, file: &str, values: &[(String, String)]) -> Result<Option<PathBuf>, String> {
        self.layouts.last = file.to_string();
        let Some(k) = self.layouts.kept.iter().find(|k| k.file == file).cloned() else { return self.export(crate::set::Export::Csv) };
        let d = self.doc().ok_or("No set is open")?;
        let values: BTreeMap<String, String> = values.iter().map(|(a, b)| (a.clone(), b.trim().to_string())).collect();
        let (r, designs) = d.set.reviewed();
        let text = format!("\u{feff}{}", layout_csv(&r, &k.layout, &values, &d.set.name, &designs)?);
        let name = layout_file_name(&k.layout, &values, &d.set.name);
        self.write_export("Export CSV", &name, "csv", text)
    }
}

/// The layouts' window and Export CSV's chooser, when open.
pub fn show(app: &mut TakeoffApp, ui: &mut Ui) {
    chooser(app, ui);
    if !app.layouts.open {
        return;
    }
    let mut open = true;
    enum Act {
        New,
        Edit(usize),
        Delete(usize),
        Save,
        Cancel,
    }
    let mut act = None;
    let preview = app.layouts.editing.as_ref().and_then(|e| {
        let d = app.doc()?;
        let mut l = e.layout.clone();
        l.title = e.lines.lines().map(String::from).collect();
        let values: BTreeMap<String, String> = layout_fields(&l).into_iter().map(|f| { let v = field_start(&f, &d.set.name, now_parts()); (f.clone(), if v.is_empty() { format!("[{f}]") } else { v }) }).collect();
        let (r, designs) = d.set.reviewed();
        Some(layout_csv(&r, &l, &values, &d.set.name, &designs).unwrap_or_else(|e| e))
    });
    let title = match &app.layouts.editing {
        Some(e) if e.file.is_some() => format!("Export Layout: {}", e.name),
        Some(_) => "New Export Layout".to_string(),
        None => "Export Layouts".to_string(),
    };
    egui::Window::new(title).id(egui::Id::unique("export layouts")).open(&mut open).collapsible(false).resizable(true).default_width(if app.layouts.editing.is_some() { 980.0 } else { 520.0 }).show(ui.ctx(), |ui| {
        match app.layouts.editing.as_mut() {
            None => {
                ui.label("Your own CSV layouts: the lines at the top, the sections and columns you want, in your order. Export CSV asks which one to use.");
                ui.add_space(6.0);
                if app.layouts.kept.is_empty() {
                    ui.weak("No layouts yet. The standard CSV is always there.");
                }
                for (i, k) in app.layouts.kept.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.strong(&k.name);
                        if !k.description.is_empty() {
                            ui.weak(&k.description);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Delete").clicked() {
                                act = Some(Act::Delete(i));
                            }
                            if ui.button("Edit…").clicked() {
                                act = Some(Act::Edit(i));
                            }
                        });
                    });
                }
                ui.add_space(6.0);
                if ui.button("New Layout…").clicked() {
                    act = Some(Act::New);
                }
                if let Some(s) = &app.layouts.said {
                    ui.weak(s.as_str());
                }
            }
            Some(e) => {
                ui.columns(2, |cols| {
                    let ui = &mut cols[0];
                    egui::Grid::new("layout form").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                        ui.label("Name");
                        ui.add(egui::TextEdit::singleline(&mut e.name).char_limit(100).hint_text("e.g. Estimate sheet"));
                        ui.end_row();
                        ui.label("Description");
                        ui.add(egui::TextEdit::multiline(&mut e.description).desired_rows(2).hint_text("What it is for (shows under its name)"));
                        ui.end_row();
                        ui.label("Lines at the top");
                        ui.add(egui::TextEdit::multiline(&mut e.lines).desired_rows(3).hint_text("One line each: [Job Name] TAKEOFF / Estimator: [Estimator] / Date: [Date]")).on_hover_text("Write [Job Name], [Estimator], [Date] or any [Word]: asked for (or filled in) at each export");
                        ui.end_row();
                        ui.label("File name");
                        ui.add(egui::TextEdit::singleline(&mut e.layout.file_name).char_limit(120).hint_text("[Job Name] takeoff"));
                        ui.end_row();
                    });
                    ui.add_space(6.0);
                    ui.weak("SECTIONS AND COLUMNS (TICKED ONES ARE WRITTEN, IN THIS ORDER)");
                    egui::ScrollArea::vertical().id_salt("layout sections").max_height(360.0).show(ui, |ui| {
                        let n = e.layout.sections.len();
                        let mut swap: Option<(usize, usize)> = None;
                        for i in 0..n {
                            let s = &mut e.layout.sections[i];
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut s.on, "").on_hover_text("Write this section");
                                ui.label(section_name(&s.key));
                                ui.add(egui::TextEdit::singleline(&mut s.title).char_limit(80).desired_width(180.0)).on_hover_text("The section's name in the CSV");
                                if ui.add_enabled(i > 0, egui::Button::new("Up").small()).on_hover_text("Move the section up").clicked() {
                                    swap = Some((i, i - 1));
                                }
                                if ui.add_enabled(i + 1 < n, egui::Button::new("Down").small()).on_hover_text("Move the section down").clicked() {
                                    swap = Some((i, i + 1));
                                }
                            });
                            if s.on {
                                let m = s.columns.len();
                                let mut cswap: Option<(usize, usize)> = None;
                                for k in 0..m {
                                    let c = &mut s.columns[k];
                                    ui.horizontal(|ui| {
                                        ui.add_space(24.0);
                                        ui.checkbox(&mut c.on, "").on_hover_text("Write this column");
                                        ui.add(egui::TextEdit::singleline(&mut c.label).char_limit(60).desired_width(160.0)).on_hover_text("The column's header");
                                        if ui.add_enabled(k > 0, egui::Button::new("Up").small()).on_hover_text("Move the column up").clicked() {
                                            cswap = Some((k, k - 1));
                                        }
                                        if ui.add_enabled(k + 1 < m, egui::Button::new("Down").small()).on_hover_text("Move the column down").clicked() {
                                            cswap = Some((k, k + 1));
                                        }
                                    });
                                }
                                if let Some((a, b)) = cswap {
                                    s.columns.swap(a, b);
                                }
                                if m == 0 {
                                    ui.horizontal(|ui| {
                                        ui.add_space(24.0);
                                        ui.weak(match s.key.as_str() {
                                            "schedules" => "Every schedule read, with its own columns",
                                            "notes" => "What the reading noted about the set",
                                            _ => "",
                                        });
                                    });
                                }
                            }
                        }
                        if let Some((a, b)) = swap {
                            e.layout.sections.swap(a, b);
                        }
                    });
                    let ui = &mut cols[1];
                    ui.weak("PREVIEW");
                    egui::ScrollArea::both().id_salt("layout preview").max_height(470.0).show(ui, |ui| {
                        match &preview {
                            Some(t) => {
                                let shown: String = t.trim_start_matches('\u{feff}').split("\r\n").take(80).collect::<Vec<_>>().join("\n");
                                ui.add(egui::Label::new(egui::RichText::new(shown).monospace()).extend());
                            }
                            None => {
                                ui.weak("Open a drawing set to see the takeoff in this layout here.");
                            }
                        }
                    });
                });
                if let Some(er) = &e.error {
                    ui.colored_label(ui.visuals().error_fg_color, er.as_str());
                }
                ui.horizontal(|ui| {
                    if ui.button("Save Layout").clicked() {
                        act = Some(Act::Save);
                    }
                    if ui.button("Cancel").clicked() {
                        act = Some(Act::Cancel);
                    }
                });
            }
        }
    });
    if !open {
        app.layouts.open = false;
        app.layouts.editing = None;
    }
    match act {
        Some(Act::New) => {
            let l = standard_layout();
            app.layouts.editing = Some(Editing { file: None, name: String::new(), description: String::new(), lines: l.title.join("\n"), layout: l, error: None });
        }
        Some(Act::Edit(i)) => {
            if let Some(k) = app.layouts.kept.get(i).cloned() {
                app.layouts.editing = Some(Editing { file: Some(k.file), name: k.name, description: k.description, lines: k.layout.title.join("\n"), layout: k.layout, error: None });
            }
        }
        Some(Act::Delete(i)) => {
            if let Some(f) = app.layouts.kept.get(i).map(|k| k.file.clone()) {
                app.delete_layout(&f);
            }
        }
        Some(Act::Save) => {
            if let Err(er) = app.save_layout() {
                if let Some(e) = app.layouts.editing.as_mut() {
                    e.error = Some(er);
                }
            }
        }
        Some(Act::Cancel) => app.layouts.editing = None,
        None => {}
    }
}

/// Export CSV's chooser: Standard or one of your layouts, and the layout's fill-ins.
fn chooser(app: &mut TakeoffApp, ui: &mut Ui) {
    let Some(mut c) = app.layouts.choosing.clone() else { return };
    let mut go = false;
    let mut cancel = false;
    let mut picked: Option<String> = None;
    let names: Vec<(String, String, String)> = app.layouts.kept.iter().map(|k| (k.file.clone(), k.name.clone(), k.description.clone())).collect();
    egui::Window::new("Export CSV").id(egui::Id::unique("export csv layout")).collapsible(false).resizable(false).default_width(460.0).show(ui.ctx(), |ui| {
        egui::Grid::new("export csv form").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Layout");
            let shown = names.iter().find(|n| n.0 == c.file).map(|n| n.1.clone()).unwrap_or_else(|| "Standard (every section, as AlmostTakeoff writes it)".into());
            egui::ComboBox::from_id_salt("export csv layout pick").selected_text(shown).width(320.0).show_ui(ui, |ui| {
                if ui.selectable_label(c.file.is_empty(), "Standard (every section, as AlmostTakeoff writes it)").clicked() {
                    picked = Some(String::new());
                }
                for (f, n, _) in &names {
                    if ui.selectable_label(c.file == *f, n).clicked() {
                        picked = Some(f.clone());
                    }
                }
            });
            ui.end_row();
            for (f, v) in c.values.iter_mut() {
                ui.label(f.as_str());
                ui.text_edit_singleline(v);
                ui.end_row();
            }
        });
        if let Some(d) = names.iter().find(|n| n.0 == c.file).map(|n| n.2.clone()).filter(|d| !d.is_empty()) {
            ui.weak(d);
        }
        ui.horizontal(|ui| {
            if ui.button("Export").clicked() {
                go = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        cancel = true;
    }
    if let Some(f) = picked {
        c.values = app.fill_ins(&f);
        c.file = f;
    }
    if cancel {
        app.layouts.choosing = None;
        return;
    }
    if go {
        app.layouts.choosing = None;
        if let Err(e) = app.export_in_layout(&c.file, &c.values) {
            app.note = Some(e);
        }
        return;
    }
    app.layouts.choosing = Some(c);
}
