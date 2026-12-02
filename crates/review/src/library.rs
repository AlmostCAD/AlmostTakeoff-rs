//! The person teaching the glyph library (the review's "Characters" list): a character no font names is taught once,
//! kept in the library file both programs share (glyphs.json: fingerprint -> character), and every reading after uses
//! it; a character the library read (the "From the library" list of the set) can be forgotten again. An AI never
//! teaches or forgets one: the tool refuses those rows.

use crate::model::{FieldType, Row};
use crate::values::field_error;
use almosttakeoff_fonts::library::GlyphStore;

/// A character row's fingerprint (its id "g:<key>" or "gl:<key>").
pub fn glyph_key(row: &Row) -> Option<&str> {
    row.id.strip_prefix("g:").or_else(|| row.id.strip_prefix("gl:")).filter(|_| row.list == "glyphs" || row.list == "library")
}

/// Teaches the library what a character row is, and writes the library (when it is kept in a file). -> its key
pub fn teach(store: &mut GlyphStore, row: &Row, ch: &str) -> Result<String, String> {
    let key = glyph_key(row).ok_or_else(|| format!("{} is no character: only a character is taught to the glyph library.", row.label))?.to_string();
    let t = ch.trim();
    let f = row.fields.iter().find(|f| f.ty == FieldType::Char).ok_or("This row takes no character.")?;
    if let Some(e) = field_error(f, t, row, &[]) {
        return Err(e);
    }
    if store.add([(key.as_str(), t)]) == 0 {
        return Err(format!("\"{t}\" could not be kept for {key} (one character, or two for a ligature)."));
    }
    if store.path().is_some() {
        store.save().map_err(|e| format!("The glyph library was not written: {e}"))?;
    }
    Ok(key)
}

/// Forgets what the library read a character row as (it reads as unknown again, to be taught once more). -> its key
pub fn forget(store: &mut GlyphStore, row: &Row) -> Result<String, String> {
    let key = glyph_key(row).ok_or_else(|| format!("{} is no character of the glyph library.", row.label))?.to_string();
    if store.remove([key.as_str()]) == 0 {
        return Err(format!("The glyph library has nothing for {key}."));
    }
    if store.path().is_some() {
        store.save().map_err(|e| format!("The glyph library was not written: {e}"))?;
    }
    Ok(key)
}
