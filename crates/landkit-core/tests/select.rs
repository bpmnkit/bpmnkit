//! S2 selectors over the detailed model.

use std::fs;
use std::path::Path;

use landkit_core::resolve::analyze;
use landkit_core::select::select;
use landkit_core::{Code, Model, SourceFile, Workspace};

fn detailed() -> Model {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/detailed.land");
    let ws = Workspace::new(vec![SourceFile::new(
        "main.land",
        fs::read_to_string(p).unwrap(),
    )]);
    analyze(&ws).model
}

fn sel(m: &Model, items: &[&str]) -> Vec<String> {
    let items: Vec<String> = items.iter().map(|s| s.to_string()).collect();
    select(m, &items).unwrap()
}

#[test]
fn paths_children_descendants() {
    let m = detailed();
    assert_eq!(sel(&m, &["psp"]), ["psp"]);
    assert_eq!(
        sel(&m, &["commerce.*"]),
        ["commerce.shop", "commerce.billing"]
    );
    assert_eq!(
        sel(&m, &["commerce.shop.**"]),
        [
            "commerce.shop.api",
            "commerce.shop.api.place-order",
            "commerce.shop.api.refund",
            "commerce.shop.db",
            "commerce.shop.db-url",
            "commerce.shop.events"
        ]
    );
}

#[test]
fn key_value_items() {
    let m = detailed();
    assert_eq!(sel(&m, &["kind=queue"]), ["commerce.shop.events"]);
    assert_eq!(sel(&m, &["tag=pci"]), ["commerce.shop"]);
    assert_eq!(sel(&m, &["owner=logistics"]), ["wms", "wms.ship"]);
    assert_eq!(sel(&m, &["status=planned"]), ["commerce.shop.api.refund"]);
    assert_eq!(sel(&m, &["external=true"]), ["psp", "vault"]);
    assert_eq!(sel(&m, &["tech=Kafka"]), ["commerce.shop.events"]);
    assert_eq!(
        sel(&m, &["process=order-to-cash"]),
        ["commerce.shop.api.place-order", "wms.ship", "backoffice"]
    );
}

#[test]
fn union_in_model_order_without_duplicates() {
    let m = detailed();
    assert_eq!(
        sel(&m, &["psp", "external=true", "wms"]),
        ["wms", "psp", "vault"]
    );
}

#[test]
fn errors() {
    let m = detailed();
    let bad = |s: &str| select(&m, &[s.to_string()]).unwrap_err().code;
    assert_eq!(bad("colour=red"), Code::L502);
    assert_eq!(bad("nope"), Code::L201);
    assert_eq!(bad("kind=widget"), Code::L111);
    assert_eq!(bad("status=sleepy"), Code::L111);
}

#[test]
fn double_wildcard_suffix_is_rejected_not_silently_empty() {
    let m = detailed();
    let r = select(&m, &["commerce.*.*".to_string()]);
    assert_eq!(r.unwrap_err().code, Code::L201);
}
