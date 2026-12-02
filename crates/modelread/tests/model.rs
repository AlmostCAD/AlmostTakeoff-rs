//! What the new reader adds to the classic's, and its words: the rooms of a level (IfcSpace), the refusals, the JS
//! number rules the CSV depends on.

use almosttakeoff_modelread::{js, model_takeoffs, read_model_file, schema_word};
use std::path::PathBuf;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/ifc").join(name)).unwrap()
}

/// The made-up office with a room on its storey (a 3 m x 4 m IfcSpace at (1 m, 2 m), aggregated to the storey).
fn with_a_room() -> String {
    let text = fixture("made-up-office-01.ifc");
    let storey = text.lines().find(|l| l.contains("=IFCBUILDINGSTOREY(")).and_then(|l| l.split('=').next()).unwrap().to_string();
    let room = format!(
        "#90001=IFCCARTESIANPOINT((1.,2.,0.));\n#90002=IFCAXIS2PLACEMENT3D(#90001,$,$);\n#90003=IFCLOCALPLACEMENT($,#90002);\n\
#90004=IFCCARTESIANPOINT((0.,0.,0.));\n#90005=IFCBOUNDINGBOX(#90004,3.,4.,2.7);\n#90006=IFCSHAPEREPRESENTATION($,'Body','BoundingBox',(#90005));\n\
#90007=IFCPRODUCTDEFINITIONSHAPE($,$,(#90006));\n#90008=IFCSPACE('0000000000000000000001',$,'101',$,$,#90003,#90007,'Open Office',.ELEMENT.,.INTERNAL.,$);\n\
#90009=IFCRELAGGREGATES('0000000000000000000002',$,$,$,{storey},(#90008));\n"
    );
    let at = text.rfind("ENDSEC;").unwrap();
    format!("{}{room}{}", &text[..at], &text[at..])
}

#[test]
fn a_levels_rooms_are_its_spaces_number_and_name_where_they_are() {
    let mut read = read_model_file("Made-up Office.ifc", &with_a_room(), None, None).unwrap();
    assert_eq!(read.model.spaces.len(), 1);
    let t = model_takeoffs(&mut read);
    let rooms = t[0].json["rooms"].as_array().unwrap();
    assert_eq!(rooms.len(), 1, "{rooms:?}");
    assert_eq!(rooms[0][0], "101");
    assert_eq!(rooms[0][1], "Open Office");
    // the middle of 1..4 m by 2..6 m, in feet
    assert!((rooms[0][2].as_f64().unwrap() - 8.202).abs() < 1e-3 && (rooms[0][3].as_f64().unwrap() - 13.123).abs() < 1e-3, "{rooms:?}");
    // (and the duct is read as before)
    assert!(!t[0].json["runs"].as_array().unwrap().is_empty());
}

#[test]
fn a_file_that_is_not_ifc_or_has_no_duct_is_refused_in_the_classics_words() {
    assert_eq!(read_model_file("plan.ifc", "%PDF-1.7", None, None).unwrap_err(), "plan.ifc is not an IFC file");
    let none = fixture("sample-building-1st-floor-03.ifc");
    assert_eq!(read_model_file("x.ifc", &none, None, None).unwrap_err(), "x.ifc: no duct in this model (No duct segments in this model)");
    // a Revit file's reader note goes into the model's notes
    let read = read_model_file("Made-up.rvt", &fixture("made-up-office-01.ifc"), None, Some("Revit's own sizes could not be read")).unwrap();
    assert_eq!(read.from, "rvt");
    assert_eq!(read.stem, "Made-up");
    assert!(read.model.warnings.iter().any(|w| w.starts_with("Revit's own sizes")));
}

#[test]
fn the_numbers_are_written_as_javascript_writes_them() {
    assert_eq!(schema_word("ifc4x3_add2"), Some("IFC 4.3"));
    assert_eq!(schema_word("IFC2X3"), Some("IFC 2x3"));
    assert_eq!(js::num_str(0.1 + 0.2), "0.30000000000000004");
    assert_eq!(js::num_str(-3.5), "-3.5");
    assert_eq!(js::num_str(1e21), "1e+21");
    assert_eq!(js::num_str(1.5e-7), "1.5e-7");
    assert_eq!(js::num_str(12.0), "12");
    assert_eq!(js::round(-2.5), -2.0);
    assert_eq!(js::round(2.5), 3.0);
    assert_eq!(js::parse_float(" 1,200 CFM".replace(',', "").as_str()), 1200.0);
    assert!(js::parse_float("CFM").is_nan());
    assert_eq!(almosttakeoff_modelread::csv::to_fixed2(0.125), "0.13");
    assert_eq!(almosttakeoff_modelread::csv::to_fixed2(10.004999), "10.00");
    assert_eq!(almosttakeoff_modelread::takeoff::num(1234567), "1,234,567");
}
