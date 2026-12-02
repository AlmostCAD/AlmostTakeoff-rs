//! Building models into the takeoff: an IFC file, or a Revit file the hub's Revit reader wrote as IFC (with the
//! parameters Revit saved), read into its levels and each level's duct put together into the design takeoff AlmostCAD
//! TAKEOFF builds and AlmostCAM cuts — the classic AlmostTakeoff's model reading (src/jdtakeoff/engine/ifc.js,
//! rvtduct.js, ifcTakeoff.js and the Building Model window's CSV), golden-tested against it on made-up models.

pub mod csv;
pub mod geom;
pub mod ifc;
pub mod js;
pub mod rvtduct;
pub mod step;
pub mod takeoff;

pub use csv::model_csv;
pub use ifc::{Model, read_ifc};
pub use takeoff::{Level, REVIT_FITTINGS, RevitCounts, Takeoff, ifc_storeys, model_revit_counts, revit_line, revit_words, takeoff_from_ifc};

use serde_json::Value;

/// A building model read for the window (modelOpen.js readModelFile): the model, what it came from, its levels.
#[derive(Clone, Debug)]
pub struct ModelRead {
    pub model: Model,
    /// "ifc" | "rvt"
    pub from: &'static str,
    pub levels: Vec<Level>,
    /// Its file's name, and that without .ifc / .rvt.
    pub name: String,
    pub stem: String,
}

/// Whether a file is a building model (.ifc, .rvt).
pub fn is_model_file(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.ends_with(".ifc") || l.ends_with(".rvt")
}

/// Read a model's IFC text (for a .rvt: what the hub's Revit reader wrote, with the parameters and the note it handed
/// over). Refused with the classic's words when it is not IFC or has no duct.
pub fn read_model_file(name: &str, text: &str, params: Option<&Value>, note: Option<&str>) -> Result<ModelRead, String> {
    let rvt = name.to_ascii_lowercase().ends_with(".rvt");
    let head: String = text.chars().take(200).collect();
    if !head.contains("ISO-10303-21") {
        return Err(format!("{name} is not an IFC file"));
    }
    let mut model = read_ifc(text, params)?;
    if let Some(n) = note.filter(|n| !n.is_empty()) {
        model.warnings.push(n.to_string());
    }
    let levels = ifc_storeys(&model);
    if levels.is_empty() {
        let w = if model.warnings.is_empty() { String::new() } else { format!(" ({})", model.warnings.join("; ")) };
        return Err(format!("{name}: no duct in this model{w}"));
    }
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = if is_model_file(base) { base[..base.len() - 4].to_string() } else { base.to_string() };
    let stem = if stem.is_empty() { "Model".to_string() } else { stem };
    Ok(ModelRead { model, from: if rvt { "rvt" } else { "ifc" }, levels, name: name.to_string(), stem })
}

/// Every level's takeoff, in the order the window lists them (as the classic makes them: one after another on one model).
pub fn model_takeoffs(read: &mut ModelRead) -> Vec<Takeoff> {
    let levels = read.levels.clone();
    levels
        .iter()
        .filter_map(|lv| takeoff_from_ifc(&mut read.model, Some(lv.id), &format!("{} {}", read.stem, lv.name), &read.name).ok())
        .collect()
}

/// The schema in words (IFC 4, IFC 2x3, IFC 4.3), when it is one the window names.
pub fn schema_word(schema: &str) -> Option<&'static str> {
    Some(match schema.to_ascii_uppercase().as_str() {
        "IFC2X3" => "IFC 2x3",
        "IFC4" => "IFC 4",
        "IFC4X1" => "IFC 4.1",
        "IFC4X2" => "IFC 4.2",
        "IFC4X3" | "IFC4X3_ADD1" | "IFC4X3_ADD2" | "IFC4X3_TC1" | "IFC4X3_RC4" => "IFC 4.3",
        _ => return None,
    })
}
