//! A level's takeoff as a CSV (the Building Model window's modelCsv): its duct lines piece by piece with their lengths,
//! its air devices, boxes and units.

use crate::js;
use serde_json::Value;

fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        v => js::string_of(v),
    }
}

fn cell(v: &Value) -> String {
    let x = text(v);
    let quote = x.contains(['"', ',', '\n']) || x.starts_with(['=', '+', '-', '@']);
    if quote { format!("\"{}\"", x.replace('"', "\"\"")) } else { x }
}

/// A size as AlmostTakeoff's CSVs write it: 10Ø, 24×12, 30×14 FO.
fn size(s: &Value) -> String {
    let Some(a) = s.as_array() else { return String::new() };
    if a.len() == 1 {
        return format!("{}Ø", text(&a[0]));
    }
    format!("{}×{}{}", text(a.first().unwrap_or(&Value::Null)), text(a.get(1).unwrap_or(&Value::Null)), if a.get(2).and_then(Value::as_str) == Some("o") { " FO" } else { "" })
}

/// x.toFixed(2).
pub fn to_fixed2(x: f64) -> String {
    if !x.is_finite() {
        return js::num_str(x);
    }
    let neg = x < 0.0;
    let a = x.abs();
    // (a tie in the exact value is only possible on eighths: JS takes the larger)
    let s = if (a * 8.0).fract() == 0.0 && ((a * 100.0).fract() - 0.5).abs() == 0.0 {
        format!("{:.2}", (a * 100.0).ceil() / 100.0)
    } else {
        format!("{a:.2}")
    };
    if neg && s.bytes().any(|c| c != b'0' && c != b'.') { format!("-{s}") } else { s }
}

pub fn model_csv(t: &Value) -> String {
    let mut rows: Vec<Vec<Value>> = vec![
        ["Kind", "Name", "System", "Size", "Length (ft)", "Height (ft)", "Type", "X (ft)", "Y (ft)"].iter().map(|x| Value::from(*x)).collect(),
    ];
    let arr = |k: &str| t.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    for r in arr("runs") {
        let pts = r["pts"].as_array().cloned().unwrap_or_default();
        let sizes = r["sizes"].as_array().cloned().unwrap_or_default();
        let zs = r["zs"].as_array().cloned().unwrap_or_default();
        for i in 0..pts.len().saturating_sub(1) {
            let (a, b) = (&pts[i], &pts[i + 1]);
            let f = |p: &Value, k: usize| p[k].as_f64().unwrap_or(f64::NAN);
            let l = js::hypot(&[f(b, 0) - f(a, 0), f(b, 1) - f(a, 1)]);
            let si = i.min(sizes.len().saturating_sub(1));
            let zi = i.min(zs.len().saturating_sub(1));
            rows.push(vec![
                "Duct".into(),
                r["id"].clone(),
                r["sys"].clone(),
                Value::from(size(sizes.get(si).unwrap_or(&Value::Null))),
                Value::from(to_fixed2(l)),
                Value::from(zs.get(zi).map(text).unwrap_or_default()),
                "".into(),
                a[0].clone(),
                a[1].clone(),
            ]);
        }
    }
    for d in arr("terminals") {
        let ty = t["air_types"].get(d["type"].as_str().unwrap_or("")).and_then(|a| a.get("text")).filter(|v| js::truthy(v)).cloned().unwrap_or(d["type"].clone());
        rows.push(vec!["Air device".into(), d["tag"].clone(), d["sys"].clone(), "".into(), "".into(), "".into(), ty, d["xy"][0].clone(), d["xy"][1].clone()]);
    }
    for v in arr("vavs") {
        let inlet = if js::truthy(&v["inlet"]) { format!("{}\" inlet", text(&v["inlet"])) } else { String::new() };
        let z = if v["z"].is_null() { Value::from("") } else { v["z"].clone() };
        rows.push(vec!["VAV box".into(), v["tag"].clone(), "SA".into(), inlet.into(), "".into(), z, "".into(), v["xy"][0].clone(), v["xy"][1].clone()]);
    }
    for u in arr("units") {
        let z = if u["z"].is_null() { Value::from("") } else { u["z"].clone() };
        rows.push(vec!["Unit".into(), u["tag"].clone(), "".into(), "".into(), "".into(), z, u["type"].clone(), u["xy"][0].clone(), u["xy"][1].clone()]);
    }
    let mut out = rows.iter().map(|r| r.iter().map(cell).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\r\n");
    out.push_str("\r\n");
    out
}
