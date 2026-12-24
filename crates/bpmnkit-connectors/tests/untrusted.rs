//! A spec from anywhere fails with an error instead of exhausting stack, memory or time.

use std::time::{Duration, Instant};

use bpmnkit_connectors::{api_service, parse_openapi, AuthHint};

#[test]
fn deeply_nested_yaml_is_an_error() {
    for text in [
        format!("a: {}1", "- ".repeat(50_000)),
        format!(
            "a:\n{}",
            (1..5_000)
                .map(|i| format!("{}b:\n", " ".repeat(i)))
                .collect::<String>()
        ),
    ] {
        assert!(parse_openapi(&text).is_err());
    }
}

#[test]
fn yaml_aliases_that_multiply_are_an_error() {
    let mut text = "a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();
    for i in 1..9 {
        let refs = vec![format!("*a{}", i - 1); 10].join(", ");
        text += &format!("a{i}: &a{i} [{refs}]\n");
    }
    let t = Instant::now();
    assert!(parse_openapi(&text).is_err());
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}

#[test]
fn ordinary_yaml_aliases_still_expand() {
    let doc = parse_openapi("a: &x {k: [1, 2]}\nb: *x\nc: [*x, *x]\n").unwrap();
    assert_eq!(doc["b"], doc["a"]);
    assert_eq!(doc["c"][1]["k"][1], 2);
}

#[test]
fn schemas_composed_of_themselves_are_read_in_bounded_time() {
    let part = r##"{"$ref":"#/components/schemas/S"}"##;
    let parts = vec![part; 60].join(",");
    let spec = format!(
        r##"{{"openapi":"3.0.0","servers":[{{"url":"https://api.acme.test"}}],"paths":{{"/x":{{"post":{{"requestBody":{{"content":{{"application/json":{{"schema":{part}}}}}}},"responses":{{"200":{{"description":"ok"}}}}}}}}}},"components":{{"schemas":{{"S":{{"type":"object","properties":{{"a":{{"type":"string"}}}},"allOf":[{parts}]}}}}}}}}"##
    );
    let t = Instant::now();
    let service = api_service(&spec, "x", "X", AuthHint::NoAuth).unwrap();
    assert!(service.to_string().contains("\"a\""), "{service}");
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}
