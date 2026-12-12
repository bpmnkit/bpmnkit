//! S1: formatter.
use landkit_core::fmt::format;
use std::fs;
use std::path::Path;

fn fixture(rel: &str) -> String {
    fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(rel),
    )
    .unwrap()
}

#[test]
fn detailed_is_already_formatted() {
    let d = fixture("detailed.land");
    assert_eq!(format(&d), d);
    let m = fixture("detailed/main.land");
    assert_eq!(format(&m), m);
}

#[test]
fn mid_and_tiny_are_already_formatted() {
    for f in ["mid.land", "tiny.land"] {
        let t = fixture(f);
        assert_eq!(format(&t), t, "{f}");
    }
}

#[test]
fn idempotent_for_all_writer_variants() {
    for f in ["quoted", "spacing", "feature-source", "flat"] {
        let once = format(&fixture(&format!("writers/{f}.land")));
        assert_eq!(format(&once), once, "{f}");
    }
}

#[test]
fn spacing_variant_normalises_to_detailed_layout() {
    let out = format(&fixture("writers/spacing.land"));
    assert!(out.contains("strict: true\n"));
    assert!(out.contains("require: [owner]\n"));
    assert!(out.contains("job: [create-invoice, send-invoice] }"));
    assert!(out.contains("-> psp: \"charge\" { tech: REST }"));
    assert!(out.contains("meta { replaced-by: wms2, sunset: 2027-06 }"));
    assert!(!out.contains(" : "));
}

#[test]
fn keeps_chosen_quotes() {
    let out = format(&fixture("writers/quoted.land"));
    assert!(out.contains("owner: \"payments\""));
    assert!(out.contains("tags: [\"pci\"]"));
}

#[test]
fn rewrites_aliases_but_not_meta_keys() {
    let out = format(
        "system a \"A\" {\n  description: x\n  technology: y\n  meta { description: z }\n}\n",
    );
    assert_eq!(
        out,
        "system a \"A\" {\n  desc: x\n  tech: y\n  meta { description: z }\n}\n"
    );
}

#[test]
fn reindents_to_two_spaces_and_keeps_comments() {
    let src = "# top\nsystem a \"A\" {\n      tech: Rust   # why\n\t-> b\n   # inner\n}\n\n\n\nsystem b \"B\"\n";
    let want =
        "# top\nsystem a \"A\" {\n  tech: Rust # why\n  -> b\n  # inner\n}\n\nsystem b \"B\"\n";
    assert_eq!(format(src), want);
}

#[test]
fn keeps_statement_order_and_line_structure() {
    let src = "b -> a\nsystem a \"A\" { tech: x }\na.b -> c , d : lbl\n";
    assert_eq!(
        format(src),
        "b -> a\nsystem a \"A\" { tech: x }\na.b -> c, d: lbl\n"
    );
}

#[test]
fn multi_line_block_with_comma_items_on_one_line() {
    let src = "process p \"P\" {\n  bpmn: f.bpmn#X, owner: o\n  step T -> a\n}\n";
    assert_eq!(format(src), src);
}

#[test]
fn trailing_newline_and_empty_input() {
    assert_eq!(format(""), "");
    assert_eq!(format("\n\n"), "");
    assert_eq!(format("a -> b"), "a -> b\n");
    assert_eq!(format("a -> b\n\n\n"), "a -> b\n");
}

#[test]
fn crlf_is_kept() {
    let out = format("system a \"A\" {\r\n    tech: x\r\n}\r\n");
    assert_eq!(out, "system a \"A\" {\r\n  tech: x\r\n}\r\n");
    assert_eq!(format(&out), out);
}

#[test]
fn empty_block_and_nested_one_line_in_multiline() {
    assert_eq!(format("system a \"A\" {\n}\n"), "system a \"A\" {}\n");
    let src = "system a \"A\" {\n  meta { k: v }\n  b -> c { async: true }\n}\n";
    assert_eq!(format(src), src);
}

#[test]
fn syntax_errors_leave_the_text_alone() {
    let src = "system a   'x'\n@@\n";
    assert_eq!(format(src), src);
}
