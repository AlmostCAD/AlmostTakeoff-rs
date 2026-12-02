//! Export CSV in a layout of your own: the standard layout and a person's own (sections taken out and put in another
//! order, columns renamed and switched off, top lines and a file name with fill-ins, a layout naming what is not there,
//! a damaged one) written for the made-up sets - the layout made safe, the fill-ins it asks for, the file name, the
//! CSV's text. The answers are the classic's own (tests/fixtures/layout-walk.json: tools/layout-walk.mjs runs the
//! classic engine/exportlayout.js).
use almosttakeoff_exports::layout::{check_layout, layout_csv, layout_fields, layout_file_name, standard_layout, template_layout, layout_template};
use almosttakeoff_exports::designs_of;
use almosttakeoff_pipeline::read_pdf;
use serde_json::Value;
use std::collections::BTreeMap;

fn root() -> String {
    format!("{}/../..", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn a_layout_of_your_own_writes_the_csv_the_classic_writes() {
    let g: Value = serde_json::from_str(&std::fs::read_to_string(format!("{}/tests/fixtures/layout-walk.json", root())).unwrap()).unwrap();
    let layouts = g["layouts"].as_array().unwrap();
    assert_eq!(serde_json::to_value(standard_layout()).unwrap(), layouts[0], "the standard layout");
    let mut read: BTreeMap<String, almosttakeoff_pipeline::SetResult> = BTreeMap::new();
    let mut csvs = 0;
    for c in g["cases"].as_array().unwrap() {
        let name = c["set"].as_str().unwrap();
        let r = read.entry(name.to_string()).or_insert_with(|| read_pdf(&std::fs::read(format!("{}/tests/pdf/{name}.pdf", root())).unwrap(), None).unwrap());
        let i = c["layout"].as_u64().unwrap() as usize;
        let at = format!("{name} layout {i}");
        let checked = check_layout(&layouts[i]);
        assert_eq!(checked.as_ref().map(|l| serde_json::to_value(l).unwrap()), (!c["checked"].is_null()).then(|| c["checked"].clone()), "{at}: made safe");
        let values: BTreeMap<String, String> = c["values"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect();
        let Some(l) = checked else {
            assert!(c["csv"].is_null() && c["error"].as_str() == Some("This export template is damaged"), "{at}");
            continue;
        };
        assert_eq!(layout_fields(&l), c["fields"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).collect::<Vec<_>>(), "{at}: fill-ins");
        let file = format!("{name}.pdf");
        assert_eq!(layout_file_name(&l, &values, &file), c["fileName"].as_str().unwrap(), "{at}: file name");
        let designs = designs_of(r, &file);
        let csv = layout_csv(r, &l, &values, &file, &designs).unwrap();
        assert_eq!(csv, c["csv"].as_str().unwrap(), "{at}: the CSV");
        csvs += 1;
    }
    assert!(csvs >= 12, "every layout written ({csvs})");
}

#[test]
fn a_layout_is_kept_as_a_template_file_and_read_back() {
    let l = standard_layout();
    let t = layout_template("  Estimate   sheet ", "for bids", &l, "2026-11-30T00:00:00.000Z").unwrap();
    assert_eq!((t["format"].as_str(), t["kind"].as_str(), t["name"].as_str()), (Some("almost-template"), Some("takeoff"), Some("Estimate sheet")));
    let (name, about, back) = template_layout(&t).unwrap();
    assert_eq!((name.as_str(), about.as_str(), back), ("Estimate sheet", "for bids", l));
    assert!(layout_template("  ", "", &standard_layout(), "t").is_err());
    let mut other = t.clone();
    other["kind"] = "pdf".into();
    assert!(template_layout(&other).is_err());
    assert_eq!(almosttakeoff_exports::layout::template_file_name("CON"), "_CON.actemplate");
    assert_eq!(almosttakeoff_exports::layout::template_file_name("Bid: 12/3"), "Bid- 12-3.actemplate");
}
