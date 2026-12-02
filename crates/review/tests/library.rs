//! The person teaching the glyph library through the review, on the made-up glyph set (tests/pdf/glyph-set.pdf: one
//! glyph no font names): the character row is taught, the library file gets it in the shape both programs share
//! (glyphs.json: fingerprint -> character, one space of indent), the set read again lists it "From the library" and no
//! longer to check; forgotten, it is a character to check again. An AI is refused both.
use almosttakeoff_fonts::GlyphStore;
use almosttakeoff_review::Automation;
use serde_json::{json, Value};
use std::path::PathBuf;

#[test]
fn a_character_taught_is_read_through_the_library_and_forgotten_is_not() {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("glyph-teach");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/pdf/glyph-set.pdf"), d.join("Glyph Set.pdf")).unwrap();
    let lib = d.join("glyphs.json");
    let mut a = Automation::new(None).with_library(GlyphStore::open(&lib));
    a.open_now(&d.join("Glyph Set.pdf").to_string_lossy()).unwrap();
    let lists = a.call(&json!({ "action": "lists" })).unwrap();
    let ids: Vec<&str> = lists["lists"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"glyphs") && !ids.contains(&"library"), "one character not read: {ids:?}");
    let todo = a.call(&json!({ "action": "to_check", "list": "glyphs" })).unwrap();
    let row = todo["to_check"][0].clone();
    assert_eq!(row["person_only"], true);
    let id = row["id"].as_str().unwrap().to_string();
    let key = id.strip_prefix("g:").unwrap().to_string();
    // an AI does not teach it
    assert!(a.call(&json!({ "action": "fix", "id": id, "values": { "char": "Σ" } })).unwrap_err().contains("learned by the person"));
    assert!(a.call(&json!({ "action": "accept", "ids": [id] })).unwrap()["skipped"][0]["why"].as_str().unwrap().contains("learned by the person"));
    // the person teaches it: the file gets it, the set reads it
    assert!(a.teach(&id, "").unwrap_err().contains("Type the character"));
    let st = a.teach(&id, "Σ").unwrap();
    assert_eq!(st["taught"], key.as_str());
    let text = std::fs::read_to_string(&lib).unwrap();
    let file: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(file, json!({ key.clone(): "Σ" }));
    assert!(text.starts_with("{\n \""), "one space of indent, as the app writes it");
    let s = a.current().unwrap();
    assert!(s.model.list("glyphs").is_none(), "no character left to teach");
    let learned = s.model.list("library").expect("listed from the library");
    assert_eq!((learned.rows[0].id.as_str(), learned.rows[0].cells["char"].as_str()), (format!("gl:{key}").as_str(), "Σ"));
    assert!(s.result.page_models.iter().any(|p| p.words.iter().any(|w| w.t.contains('Σ'))), "the set reads it");
    // a second program reading the same file reads it too
    assert_eq!(GlyphStore::open(&lib).char_of(&key), Some("Σ"));
    // forgotten: to teach again
    let st = a.forget(&format!("gl:{key}")).unwrap();
    assert_eq!(st["forgot"], key.as_str());
    assert_eq!(serde_json::from_str::<Value>(&std::fs::read_to_string(&lib).unwrap()).unwrap(), json!({}));
    assert!(a.current().unwrap().model.list("glyphs").is_some());
    assert!(a.forget(&format!("gl:{key}")).is_err(), "nothing left to forget");
}
