//! The model reading against the classic AlmostTakeoff's (tools/dump-ifc-golden.mjs) on the made-up models in tests/ifc:
//! the model (storeys, systems, links, warnings, every element with its kind, type, tag, system, flow, size, box, axis,
//! ports, properties and what a Revit duct was rebuilt from), the levels, and each level's takeoff and CSV.

use almosttakeoff_modelread::{ifc_storeys, model_csv, read_ifc, read_model_file, takeoff_from_ifc};
use serde_json::{Value, json};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests")
}

/// Whether two JSON values agree: numbers within tol, objects by their keys (an absent key and null alike).
fn same(a: &Value, b: &Value, tol: f64, at: &str, diffs: &mut Vec<String>) {
    if diffs.len() > 12 {
        return;
    }
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            if (x - y).abs() > tol * (1.0 + y.abs()) {
                diffs.push(format!("{at}: {x} vs {y}"));
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                diffs.push(format!("{at}: {} items vs {} ({a} vs {b})", x.len(), y.len()));
                return;
            }
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                same(p, q, tol, &format!("{at}[{i}]"), diffs);
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                same(x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), tol, &format!("{at}.{k}"), diffs);
            }
        }
        _ => {
            if a != b {
                diffs.push(format!("{at}: {a} vs {b}"));
            }
        }
    }
}

fn v3(v: &[f64; 3]) -> Value {
    json!(v)
}

fn model_json(m: &almosttakeoff_modelread::Model) -> Value {
    json!({
        "schema": m.schema, "unit": m.unit,
        "storeys": m.storeys.iter().map(|s| {
            let mut o = json!({ "id": s.id, "name": s.name, "elev": s.elev });
            if let Some(k) = s.kind { o["kind"] = json!(k); }
            o
        }).collect::<Vec<_>>(),
        "systems": m.systems.iter().map(|s| json!({ "id": s.id, "name": s.name, "sys": s.sys })).collect::<Vec<_>>(),
        "links": m.links.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
        "warnings": m.warnings,
        "elements": m.elements.iter().map(|e| {
            let mut o = json!({
                "id": e.id, "ifc": e.ifc, "kind": e.kind, "name": e.name, "type": e.ty, "tag": e.tag, "storey": e.storey,
                "system": e.system, "sys": e.sys, "cfm": e.cfm,
                "size": e.size.as_ref().map(|s| json!({ "shape": s.shape, "w": s.w, "d": s.d })),
                "box": { "min": v3(&e.bbox.min), "max": v3(&e.bbox.max) },
                "axis": e.axis.map(|(a, b)| json!({ "a": v3(&a), "b": v3(&b) })),
                "ports": e.ports.iter().map(|p| json!({ "p": v3(&p.p), "dir": v3(&p.dir), "flow": p.flow, "name": p.name })).collect::<Vec<_>>(),
                "props": e.props, "boxOnly": e.box_only,
            });
            if let Some(r) = &e.revit {
                o["revit"] = json!({ "how": r.how, "shape": r.shape });
                if r.own { o["revit"]["own"] = json!(true); }
            }
            if let Some(id) = &e.revit_id { o["revitId"] = json!(id); }
            o
        }).collect::<Vec<_>>(),
    })
}

#[test]
fn every_made_up_model_reads_as_the_classic_reads_it() {
    let dir = root().join("ifc");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().filter_map(|e| {
        let n = e.ok()?.file_name().into_string().ok()?;
        n.strip_suffix(".ifc").map(str::to_string)
    }).collect();
    names.sort();
    assert!(names.len() >= 40, "the made-up models are there ({})", names.len());
    let mut failed = Vec::new();
    for name in &names {
        let text = std::fs::read_to_string(dir.join(format!("{name}.ifc"))).unwrap();
        let params: Option<Value> = std::fs::read_to_string(dir.join(format!("{name}.params.json"))).ok().map(|s| serde_json::from_str(&s).unwrap());
        let gold: Value = serde_json::from_str(&std::fs::read_to_string(root().join(format!("golden/ifc/{name}.json"))).unwrap()).unwrap();
        let mut diffs = Vec::new();
        let mut model = read_ifc(&text, params.as_ref()).unwrap();
        same(&model_json(&model), &gold["model"], 1e-6, "model", &mut diffs);
        let levels = ifc_storeys(&model);
        let lj: Vec<Value> = levels.iter().map(|l| {
            let mut o = json!({ "id": l.id, "name": l.name, "elev": l.elev, "ducts": l.ducts });
            if let Some(k) = l.kind { o["kind"] = json!(k); }
            o
        }).collect();
        same(&json!(lj), &gold["levels"], 1e-6, "levels", &mut diffs);
        if let Some(refused) = gold.get("refused").and_then(Value::as_str) {
            let r = read_model_file(&format!("{name}.ifc"), &text, params.as_ref(), None).unwrap_err();
            if r != refused {
                diffs.push(format!("refused: {r:?} vs {refused:?}"));
            }
        }
        for (i, g) in gold["takeoffs"].as_array().cloned().unwrap_or_default().iter().enumerate() {
            let lv = &levels[i];
            let t = takeoff_from_ifc(&mut model, Some(lv.id), &format!("{name} {}", lv.name), &format!("{name}.ifc")).unwrap();
            same(&t.json, &g["takeoff"], 1e-9, &format!("takeoff[{i}]"), &mut diffs);
            let csv = model_csv(&t.json);
            if csv != g["csv"].as_str().unwrap() {
                let (a, b): (Vec<&str>, Vec<&str>) = (csv.lines().collect(), g["csv"].as_str().unwrap().lines().collect());
                let k = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
                diffs.push(format!("csv[{i}] line {k}: {:?} vs {:?}", a.get(k), b.get(k)));
            }
            // (the CSV made from the classic's own takeoff too)
            let csv2 = model_csv(&g["takeoff"]);
            if csv2 != g["csv"].as_str().unwrap() {
                diffs.push(format!("csv of the classic's takeoff[{i}] differs"));
            }
        }
        if !diffs.is_empty() {
            failed.push(format!("{name}:\n  {}", diffs.join("\n  ")));
        }
    }
    assert!(failed.is_empty(), "{} of {} models differ:\n{}", failed.len(), names.len(), failed.join("\n"));
}
