//! S4 queries and budgeted text over the detailed fixture. Snapshots are plain files in
//! `tests/snapshots/query-*.txt`; `UPDATE_SNAPSHOTS=1` rewrites them for review.

use std::fs;
use std::path::Path;

use landkit_core::answer::{render, Answer};
use landkit_core::query::*;
use landkit_core::resolve::analyze;
use landkit_core::{Code, Model, SourceFile, Workspace};
use serde_json::Value;

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn load(name: &str) -> Model {
    let t = fs::read_to_string(root().join("fixtures").join(name)).unwrap();
    analyze(&Workspace::new(vec![SourceFile::new("main.land", t)])).model
}

fn detailed() -> Model {
    load("detailed.land")
}

fn snap(name: &str, text: &str) {
    let p = root().join("snapshots").join(format!("query-{name}.txt"));
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() {
        fs::write(&p, text).unwrap();
    }
    let want = fs::read_to_string(&p).unwrap_or_else(|_| panic!("missing snapshot {name}"));
    assert_eq!(text, want, "snapshot {name}");
}

fn full(a: &Answer) -> String {
    render(a, 100_000, None, "landkit x")
}

/// Every text output is valid landkit: zero L0xx once parsed.
fn assert_valid(text: &str) {
    let a = analyze(&Workspace::new(vec![SourceFile::new(
        "out.land",
        // `process:` is the query layer's id prefix for processes, not landkit syntax.
        text.replace("process:", ""),
    )]));
    let bad: Vec<_> = a
        .model
        .diagnostics
        .iter()
        .filter(|d| is_syntax_error(&d.code))
        .collect();
    assert!(bad.is_empty(), "{bad:?} in\n{text}");
}

/// `Code::name()` is the kebab name, so match on the L0xx variant itself.
fn is_syntax_error(c: &Code) -> bool {
    matches!(
        c,
        Code::L001 | Code::L002 | Code::L003 | Code::L004 | Code::L005
    )
}

#[test]
fn assert_valid_rejects_bad_landkit() {
    let r = std::panic::catch_unwind(|| assert_valid("system a {\n"));
    assert!(r.is_err(), "unclosed block must fail assert_valid");
}

fn check(name: &str, a: &Answer) {
    let t = full(a);
    assert_valid(&t);
    for l in t.lines() {
        assert!(l.chars().count() <= 100, "long line: {l}");
    }
    snap(name, &t);
}

#[test]
fn snapshots() {
    let m = detailed();
    check("summary", &summary(&m, 1));
    check("summary-2", &summary(&m, 2));
    check("describe-api", &describe(&m, "commerce.shop.api").unwrap());
    check("describe-wms", &describe(&m, "wms").unwrap());
    check(
        "describe-billing",
        &describe(&m, "commerce.billing").unwrap(),
    );
    check("find-text", &find(&m, "ship"));
    check("find-selector", &find(&m, "owner=payments"));
    check(
        "deps-api-out",
        &deps(&m, "commerce.shop.api", Dir::Out, 2).unwrap(),
    );
    check(
        "deps-events-in",
        &deps(&m, "commerce.shop.events", Dir::In, 1).unwrap(),
    );
    check(
        "deps-process",
        &deps(&m, "order-to-cash", Dir::Out, 1).unwrap(),
    );
    check("impact-psp", &impact(&m, "psp").unwrap());
    check(
        "impact-events",
        &impact(&m, "commerce.shop.events").unwrap(),
    );
    check("impact-db", &impact(&m, "commerce.shop.db").unwrap());
    check(
        "path-process-db",
        &path(&m, "order-to-cash", "commerce.shop.db").unwrap(),
    );
    check("process", &process(&m, "order-to-cash").unwrap());
}

#[test]
fn impact_psp_matches_design_example() {
    let m = detailed();
    let t = full(&impact(&m, "psp").unwrap());
    assert!(t.contains("commerce.billing -> psp: charge"), "{t}");
    assert!(t
        .lines()
        .next()
        .unwrap()
        .starts_with("# impact psp: 1 element"));
}

#[test]
fn lens_cases() {
    let m = detailed();
    let raw = fs::read_to_string(root().join("fixtures/lens-cases.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&raw).unwrap();
    assert_eq!(cases.len(), 5);
    for c in cases {
        let id = c["impact"].as_str().unwrap();
        let strs = |k: &str| -> Vec<String> {
            c[k].as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect()
        };
        let s = impact_set(&m, id);
        assert_eq!(s.hard, strs("hard"), "hard {id}");
        assert_eq!(s.soft, strs("soft"), "soft {id}");
        assert_eq!(s.processes, strs("processes"), "processes {id}");
        assert_eq!(s.teams, strs("teams"), "teams {id}");
    }
}

#[test]
fn hard_lines_before_soft() {
    let m = detailed();
    let a = impact(&m, "commerce.shop.db").unwrap();
    let notes: Vec<_> = a.lines.iter().filter_map(|l| l.note.as_deref()).collect();
    assert!(notes.iter().any(|n| n.starts_with("hard")), "{notes:?}");
    // The detailed fixture has no soft edge into db, so mix both kinds in a small model.
    let mixed = small("system a\nsystem c\nsystem b\nc -> b: ev { async: true }\na -> b\n");
    let a = impact(&mixed, "b").unwrap();
    let notes: Vec<_> = a.lines.iter().filter_map(|l| l.note.as_deref()).collect();
    let hard = notes
        .iter()
        .rposition(|n| n.starts_with("hard"))
        .expect("hard line");
    let soft = notes
        .iter()
        .position(|n| n.starts_with("soft"))
        .expect("soft line");
    assert!(hard < soft, "{notes:?}");
    let a = impact(&m, "commerce.shop.events").unwrap();
    assert!(a
        .lines
        .iter()
        .take(2)
        .all(|l| l.note.as_deref().unwrap().starts_with("soft")));
}

#[test]
fn derived_relations_cross_processes() {
    let mut m = detailed();
    // What `landkit_bpmn::bind` adds for a bound step: a derived relation process -> target.
    let r = landkit_core::Relation {
        id: "process:order-to-cash->commerce.billing.charge".into(),
        from: "process:order-to-cash".into(),
        to: "commerce.billing.charge".into(),
        label: None,
        is_async: false,
        tech: None,
        tags: vec![],
        desc: None,
        derived: Some("order-to-cash".into()),
        src: ("main.land".into(), 1),
    };
    m.relations.push(r);
    let s = impact_set(&m, "psp");
    assert_eq!(s.processes, ["order-to-cash"]);
    let t = full(&deps(&m, "order-to-cash", Dir::Out, 1).unwrap());
    assert!(
        t.contains("process:order-to-cash -> commerce.billing.charge"),
        "{t}"
    );
    // declared steps already count without bind
    let t = full(&deps(&detailed(), "order-to-cash", Dir::Out, 1).unwrap());
    assert!(t.contains("-> wms.ship"), "{t}");
}

#[test]
fn path_shortest_and_none() {
    let m = detailed();
    let a = path(&m, "commerce.billing", "psp").unwrap();
    assert_eq!(a.lines.len(), 1);
    let a = path(&m, "wms", "commerce.shop.events").unwrap();
    assert_eq!(a.lines.len(), 1, "{}", full(&a));
    let a = path(&m, "order-to-cash", "commerce.shop.db").unwrap();
    assert_eq!(a.lines.len(), 2, "{}", full(&a)); // process -> api.place-order, api -> db
    let a = path(&m, "psp", "wms").unwrap();
    assert!(a.lines.is_empty());
    assert!(a.head.contains("none"));
    let a = path(&m, "order-to-cash", "psp").unwrap();
    assert!(a.lines.is_empty());
}

#[test]
fn unknown_ids_suggest() {
    let m = detailed();
    for r in [
        describe(&m, "commerce.shop.apj").map(|_| ()),
        impact(&m, "commerce.shop.apj").map(|_| ()),
        path(&m, "psp", "commerce.shop.apj").map(|_| ()),
        process(&m, "order-to-cas").map(|_| ()),
        deps(&m, "nope", Dir::Both, 1).map(|_| ()),
    ] {
        assert!(matches!(r, Err(QueryError::Unknown { .. })));
    }
    assert_eq!(
        describe(&m, "commerce.shop.apj").err(),
        Some(QueryError::Unknown {
            id: "commerce.shop.apj".into(),
            suggest: Some("commerce.shop.api".into())
        })
    );
    // unique suffix resolves
    assert!(describe(&m, "place-order").is_ok());
}

#[test]
fn budget_cut_cursor_no_gap_no_overlap() {
    let m = detailed();
    let a = summary(&m, 2);
    let all: Vec<String> = a.lines.iter().map(|l| l.key.clone()).collect();
    assert!(all.len() > 6);
    let mut seen: Vec<String> = vec![];
    let mut after: Option<String> = None;
    let mut rounds = 0;
    loop {
        let out = render(&a, 60, after.as_deref(), "landkit summary --depth 2");
        assert_eq!(
            out,
            render(&a, 60, after.as_deref(), "landkit summary --depth 2")
        );
        assert!(out.len() <= 60 * 4 + 120, "budget: {out}");
        let body: Vec<&str> = out.lines().filter(|l| !l.starts_with("# ")).collect();
        let trailer = out.lines().last().unwrap();
        let n = body.len();
        assert!(n >= 1);
        // map printed lines back to keys by position
        let start = after
            .as_ref()
            .map_or(0, |k| all.iter().position(|x| x == k).unwrap() + 1);
        seen.extend(all[start..start + n].iter().cloned());
        match trailer.strip_prefix("# truncated: ") {
            Some("0 more") => break,
            Some(t) => {
                let left: usize = t.split(' ').next().unwrap().parse().unwrap();
                assert_eq!(left, all.len() - seen.len());
                assert!(t.contains("next: landkit summary --depth 2 --after "));
                after = Some(t.rsplit(' ').next().unwrap().to_string());
            }
            None => panic!("no trailer: {out}"),
        }
        rounds += 1;
        assert!(rounds < 50);
    }
    assert_eq!(seen, all);
    assert!(rounds >= 1);
}

#[test]
fn json_items_match_lines() {
    let m = detailed();
    let all = [
        summary(&m, 2),
        describe(&m, "commerce.shop.api").unwrap(),
        find(&m, "kind=system"),
        deps(&m, "psp", Dir::In, 2).unwrap(),
        impact(&m, "commerce.shop.events").unwrap(),
        path(&m, "order-to-cash", "commerce.shop.db").unwrap(),
        process(&m, "order-to-cash").unwrap(),
    ];
    for a in all {
        let items = a.json["items"].as_array().unwrap();
        assert_eq!(items.len(), a.lines.len(), "{}", a.head);
        for (i, l) in items.iter().zip(&a.lines) {
            assert_eq!(i["key"], l.key.as_str());
        }
        assert_eq!(a.json["head"], a.head.as_str());
    }
}

#[test]
fn find_text_and_selector() {
    let m = detailed();
    assert_eq!(find(&m, "owner=logistics").lines.len(), 2); // wms and its feature
    assert!(find(&m, "ORDER")
        .lines
        .iter()
        .any(|l| l.key == "process:order-to-cash"));
    assert!(find(&m, "zzz").lines.is_empty());
}

#[test]
fn process_unlinked_and_order() {
    let m = detailed();
    let t = full(&process(&m, "order-to-cash").unwrap());
    assert!(
        t.contains("step Task_Review -> backoffice: manual check above 1000 EUR"),
        "{t}"
    );
}

#[test]
fn tiny_and_mid_answer() {
    for f in ["tiny.land", "mid.land"] {
        let m = load(f);
        assert_valid(&full(&summary(&m, 3)));
        for id in m.elements.keys().take(25) {
            assert_valid(&full(&describe(&m, id).unwrap()));
            assert_valid(&full(&impact(&m, id).unwrap()));
            assert_valid(&full(&deps(&m, id, Dir::Both, 2).unwrap()));
        }
    }
}

#[test]
fn path_caps_enumeration_on_dense_graphs() {
    // 40 layers of two nodes, fully connected layer to layer: 2^40 shortest paths.
    let mut t = String::from("system s0 \"S\"\nsystem t \"T\"\n");
    let layers = 40;
    for l in 0..layers {
        for k in 0..2 {
            t.push_str(&format!("system n{l}x{k} \"N\"\n"));
        }
    }
    for k in 0..2 {
        t.push_str(&format!("s0 -> n0x{k}\nn{}x{k} -> t\n", layers - 1));
    }
    for l in 1..layers {
        for a in 0..2 {
            for b in 0..2 {
                t.push_str(&format!("n{}x{a} -> n{l}x{b}\n", l - 1));
            }
        }
    }
    let m = analyze(&Workspace::new(vec![SourceFile::new("main.land", t)])).model;
    let a = path(&m, "s0", "t").unwrap();
    // Deterministic cap check: 2^40 paths exist, so exactly the cap may come back.
    assert_eq!(
        a.json["paths"].as_array().unwrap().len(),
        5,
        "enumeration is not capped"
    );
    assert!(a.head.contains("5 paths"), "{}", a.head);
}

#[test]
fn path_keeps_every_goal_at_the_shortest_distance() {
    let ws = Workspace::new(vec![SourceFile::new(
        "main.land",
        "system a\ngroup g {\n  system x\n  system y\n}\na -> g.x\na -> g.y\n",
    )]);
    let m = analyze(&ws).model;
    let a = path(&m, "a", "g").unwrap();
    assert_eq!(a.lines.len(), 2, "{}", full(&a));
    assert!(a.head.contains("2 paths"), "{}", a.head);
}

#[test]
fn labels_with_braces_or_a_leading_quote_are_quoted() {
    let ws = Workspace::new(vec![SourceFile::new(
        "main.land",
        "system a\nsystem b\nsystem c\na -> b: \"x } y\"\na -> c: \"'z\"\n",
    )]);
    let m = analyze(&ws).model;
    let t = full(&deps(&m, "a", Dir::Out, 1).unwrap());
    assert!(t.contains("a -> b: \"x } y\""), "{t}");
    assert!(t.contains("a -> c: \"'z\""), "{t}");
}

#[test]
fn deps_depth_is_clamped_and_stops_on_empty_frontier() {
    let m = detailed();
    let a = deps(&m, "commerce.shop.api", Dir::Out, u32::MAX).unwrap();
    assert!(
        full(&a).contains(&format!("depth {DEPS_MAX_DEPTH}")),
        "{}",
        full(&a)
    );
}

fn small(src: &str) -> Model {
    analyze(&Workspace::new(vec![SourceFile::new("main.land", src)])).model
}

#[test]
fn describe_quotes_values_that_start_with_an_apostrophe() {
    let m = small("system a { tech: \"'x\" }\n");
    let t = full(&describe(&m, "a").unwrap());
    assert!(t.contains("\"'x\""), "{t}");
    assert_valid(&t);
}

#[test]
fn explicit_process_prefix_beats_an_element_with_the_same_id() {
    let m = small("system x\nprocess x {\n  step T -> x\n}\n");
    let t = full(&describe(&m, "process:x").unwrap());
    assert!(t.contains("T"), "{t}");
}

#[test]
fn process_lookup_prefers_process_over_same_named_element() {
    let m = analyze(&Workspace::new(vec![SourceFile::new(
        "main.land",
        "system order \"Order\"\nprocess order \"Order flow\" {\n}\n".to_string(),
    )]))
    .model;
    let a = process(&m, "order").expect("process wins over element");
    assert!(full(&a).contains("Order flow"));
}

#[test]
fn quoted_titles_escape_carriage_return() {
    let m = analyze(&Workspace::new(vec![SourceFile::new(
        "main.land",
        "process p \"a\\rb\" {\n}\n".to_string(),
    )]))
    .model;
    let t = full(&process(&m, "p").unwrap());
    assert!(!t.contains('\r'), "raw CR would end the string: {t:?}");
    assert!(t.contains("\"a\\rb\""), "{t}");
}
