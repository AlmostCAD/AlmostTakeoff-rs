//! The layer names' classes (layers.js classOfLayerName) held to the JS engine call by call
//! (tests/fixtures/rules/layers.json, recorded while the JS engine's own unit tests ran).
#[path = "../../../tests/rule_cases_common.rs"]
mod common;

use almosttakeoff_layers::{class_of_layer_name, layer_shown, layer_tree, LayerNode};
use common::*;
use serde_json::{json, Value};
use std::collections::HashSet;

fn tree_json(n: &[LayerNode]) -> Value {
    json!(n.iter().map(|x| json!({ "id": x.id, "label": x.label, "parent": x.parent, "n": x.n, "children": tree_json(&x.children) })).collect::<Vec<_>>())
}

#[test]
fn every_layer_name_rule_call_gives_what_the_js_engine_gave() {
    let mut t = Tally::default();
    let s = cases("layers");
    go(&mut t, &s, "classOfLayerName", &[], |c| Some((json!(class_of_layer_name(c.args[0].as_str()?)), c.out.clone())));
    go(&mut t, &s, "layerShown", &[], |c| {
        let hidden: HashSet<String> = de(&c.args[1]);
        Some((json!(layer_shown(c.args[0].as_str()?, &hidden)), c.out.clone()))
    });
    go(&mut t, &s, "layerTree", &[], |c| {
        let classes: Vec<(String, usize)> = c.args[0].as_array()?.iter().map(|x| (x["id"].as_str().unwrap().to_string(), x["n"].as_u64().unwrap() as usize)).collect();
        Some((tree_json(&layer_tree(&classes)), c.out.clone()))
    });
    t.finish(14);
}
