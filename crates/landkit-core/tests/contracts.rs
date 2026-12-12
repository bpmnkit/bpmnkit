//! S0 contract checks: fixtures agree with the model types, the schema and the design examples.

use std::fs;
use std::path::{Path, PathBuf};

use landkit_core::{Code, Model, Severity};
use serde_json::Value;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn read(rel: &str) -> String {
    let p = fixtures().join(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

const MODELS: [&str; 3] = ["tiny.model.json", "mid.model.json", "detailed.model.json"];

#[test]
fn model_fixtures_round_trip_byte_for_byte() {
    for name in MODELS {
        let text = read(name);
        let model: Model = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(model.to_json(), text, "{name}");
    }
}

#[test]
fn model_output_sorts_maps_whatever_the_insertion_order() {
    let mut model: Model = serde_json::from_str(&read("detailed.model.json")).unwrap();
    model.elements.reverse();
    model.views.reverse();
    model.teams.reverse();
    assert_eq!(model.to_json(), read("detailed.model.json"));
}

#[test]
fn structural_maps_features_to_their_box() {
    let model: Model = serde_json::from_str(&read("detailed.model.json")).unwrap();
    assert_eq!(
        model.structural("commerce.shop.api.place-order"),
        "commerce.shop.api"
    );
    assert_eq!(model.structural("wms.ship"), "wms");
    assert_eq!(model.structural("psp"), "psp");
    assert_eq!(
        model.structural("process:order-to-cash"),
        "process:order-to-cash"
    );
}

/// Minimal draft 2020-12 check: `$ref` (local), `type`, `const`, `enum`, `properties`,
/// `required`, `additionalProperties`, `prefixItems`, `items`, `minItems`, `maxItems`,
/// `minimum`. Other keywords are ignored; enough to catch drift between schema and fixtures.
fn check(schema: &Value, root: &Value, v: &Value, at: &str, errs: &mut Vec<String>) {
    if let Some(r) = schema.get("$ref").and_then(Value::as_str) {
        let name = r.strip_prefix("#/$defs/").expect("local ref");
        return check(&root["$defs"][name], root, v, at, errs);
    }
    if *schema == Value::Bool(false) {
        errs.push(format!("{at}: not allowed"));
        return;
    }
    if let Some(t) = schema.get("type") {
        let types: Vec<&str> = match t {
            Value::String(s) => vec![s.as_str()],
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        let ok = types.iter().any(|t| match *t {
            "string" => v.is_string(),
            "integer" => v.is_u64() || v.is_i64(),
            "number" => v.is_number(),
            "boolean" => v.is_boolean(),
            "object" => v.is_object(),
            "array" => v.is_array(),
            "null" => v.is_null(),
            _ => false,
        });
        if !ok {
            errs.push(format!("{at}: expected {types:?}, got {v}"));
            return;
        }
    }
    if let Some(c) = schema.get("const") {
        if c != v {
            errs.push(format!("{at}: expected {c}"));
        }
    }
    if let Some(Value::Array(options)) = schema.get("enum") {
        if !options.contains(v) {
            errs.push(format!("{at}: {v} not in enum"));
        }
    }
    if let (Some(min), Some(n)) = (schema.get("minimum").and_then(Value::as_i64), v.as_i64()) {
        if n < min {
            errs.push(format!("{at}: {n} < {min}"));
        }
    }
    if let Some(obj) = v.as_object() {
        let props = schema.get("properties").and_then(Value::as_object);
        for key in schema
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if !obj.contains_key(key.as_str().unwrap()) {
                errs.push(format!("{at}: missing `{}`", key.as_str().unwrap()));
            }
        }
        for (k, val) in obj {
            let sub = format!("{at}.{k}");
            match props.and_then(|p| p.get(k)) {
                Some(s) => check(s, root, val, &sub, errs),
                None => match schema.get("additionalProperties") {
                    Some(Value::Bool(false)) => errs.push(format!("{sub}: unknown key")),
                    Some(s @ Value::Object(_)) => check(s, root, val, &sub, errs),
                    _ => {}
                },
            }
        }
    }
    if let Some(arr) = v.as_array() {
        let n = arr.len() as u64;
        if schema
            .get("minItems")
            .and_then(Value::as_u64)
            .is_some_and(|m| n < m)
            || schema
                .get("maxItems")
                .and_then(Value::as_u64)
                .is_some_and(|m| n > m)
        {
            errs.push(format!("{at}: {n} items out of bounds"));
        }
        let prefix = schema.get("prefixItems").and_then(Value::as_array);
        for (i, item) in arr.iter().enumerate() {
            let sub = format!("{at}[{i}]");
            match prefix.and_then(|p| p.get(i)) {
                Some(s) => check(s, root, item, &sub, errs),
                None => match schema.get("items") {
                    Some(Value::Bool(false)) => errs.push(format!("{sub}: extra item")),
                    Some(s @ Value::Object(_)) => check(s, root, item, &sub, errs),
                    _ => {}
                },
            }
        }
    }
}

fn schema() -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("schema/landkit.schema.json");
    serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn fixture_models_pass_the_schema() {
    let schema = schema();
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    for name in MODELS {
        let v: Value = serde_json::from_str(&read(name)).unwrap();
        let mut errs = vec![];
        check(&schema, &schema, &v, name, &mut errs);
        assert!(errs.is_empty(), "{errs:#?}");
    }
}

#[test]
fn schema_check_catches_drift() {
    let schema = schema();
    let mut v: Value = serde_json::from_str(&read("detailed.model.json")).unwrap();
    v["elements"]["psp"]["kind"] = "service".into();
    v["elements"]["psp"]["colour"] = "red".into();
    v["relations"][0].as_object_mut().unwrap().remove("async");
    let mut errs = vec![];
    check(&schema, &schema, &v, "m", &mut errs);
    assert_eq!(errs.len(), 3, "{errs:#?}");
}

#[test]
fn land_fixtures_equal_the_design_examples() {
    let design = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../doc/landkit/02-design.md"),
    )
    .unwrap();
    let section =
        &design[design.find("### 2.1 Examples").unwrap()..design.find("### 2.2").unwrap()];
    let fences: Vec<&str> = section
        .split("```land\n")
        .skip(1)
        .map(|s| &s[..s.find("```").unwrap()])
        .collect();
    assert_eq!(fences.len(), 3);
    for (name, fence) in ["tiny.land", "mid.land", "detailed.land"]
        .iter()
        .zip(fences)
    {
        assert_eq!(read(name), fence, "{name}");
    }
    assert_eq!(read("detailed/main.land"), read("detailed.land"));
}

#[test]
fn error_fixtures_cover_every_non_bpmn_code() {
    let mut seen = vec![];
    for entry in fs::read_dir(fixtures().join("errors")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "land") {
            let stem = path.file_stem().unwrap().to_str().unwrap().to_string();
            let code = Code::ALL
                .into_iter()
                .find(|c| stem == format!("{c:?}-{}", c.name()));
            let code = code.unwrap_or_else(|| panic!("{stem}: not `<code>-<name>`"));
            let expected: Vec<Value> =
                serde_json::from_str(&read(&format!("errors/{stem}.json"))).unwrap();
            assert!(
                expected.iter().any(|d| d["code"] == format!("{code:?}")),
                "{stem}"
            );
            for d in &expected {
                let c: Code = serde_json::from_value(d["code"].clone()).unwrap();
                let s: Severity = serde_json::from_value(d["severity"].clone()).unwrap();
                assert_eq!(s, c.default_severity(), "{stem}");
                assert!(d["line"].as_u64().unwrap() >= 1 && d["col"].as_u64().unwrap() >= 1);
            }
            seen.push(code);
        }
    }
    seen.sort();
    let want: Vec<Code> = Code::ALL
        .into_iter()
        .filter(|c| !format!("{c:?}").starts_with("L4"))
        .collect();
    assert_eq!(seen, want);
}

#[test]
fn lens_cases_name_known_ids() {
    let model: Model = serde_json::from_str(&read("detailed.model.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&read("lens-cases.json")).unwrap();
    assert_eq!(cases.len(), 5);
    for c in cases {
        assert!(model.elements.contains_key(c["impact"].as_str().unwrap()));
        for key in ["hard", "soft"] {
            let ids: Vec<&str> = c[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            assert!(ids.iter().all(|id| model.elements.contains_key(*id)), "{c}");
            assert!(ids.windows(2).all(|w| w[0] < w[1]), "{key} sorted: {c}");
        }
        for p in c["processes"].as_array().unwrap() {
            assert!(model.processes.contains_key(p.as_str().unwrap()));
        }
        for t in c["teams"].as_array().unwrap() {
            assert!(model.teams.contains_key(t.as_str().unwrap()));
        }
    }
}

#[test]
fn sample_payload_matches_the_dom_contract() {
    let payload: Value = serde_json::from_str(&read("sample-payload.json")).unwrap();
    assert_eq!(payload["landkit"], 1);
    let model: Model = serde_json::from_value(payload["model"].clone()).unwrap();
    assert_eq!(model.to_json(), read("mid.model.json"));
    let index = &payload["views"]["index"];
    let svg = index["svg"].as_str().unwrap();
    assert_eq!(svg, read("sample-view.svg"));
    assert!(svg.starts_with(r#"<svg class="lk-view" data-view="index" viewBox="0 0 328 640""#));
    for g in ["lk-compounds", "lk-edges", "lk-nodes"] {
        assert!(svg.contains(&format!(r#"<g class="{g}">"#)), "{g}");
    }
    assert!(svg.contains(r#"<marker id="lk-arrow-index""#));
    for id in index["nodes"].as_array().unwrap() {
        assert!(svg.contains(&format!(r#"data-id="{}""#, id.as_str().unwrap())));
    }
    for e in index["edges"].as_array().unwrap() {
        let id = e["id"].as_str().unwrap().replace('>', "&gt;");
        assert!(svg.contains(&format!(r#"data-id="{id}""#)), "{id}");
    }
    assert!(!svg.contains("style=") && !svg.contains("fill="));
}
