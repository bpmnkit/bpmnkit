//! S2 resolve: source to the §4 model.

use std::fs;
use std::path::{Path, PathBuf};

use landkit_core::resolve::analyze;
use landkit_core::{Code, Model, SourceFile, Workspace};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn read(rel: &str) -> String {
    fs::read_to_string(fixtures().join(rel)).unwrap()
}

fn model_of(files: &[(&str, &str)]) -> Model {
    let ws = Workspace::new(files.iter().map(|(p, t)| SourceFile::new(*p, *t)).collect());
    analyze(&ws).model
}

fn one(text: &str) -> Model {
    model_of(&[("main.land", text)])
}

fn codes(m: &Model) -> Vec<Code> {
    m.diagnostics.iter().map(|d| d.code).collect()
}

#[test]
fn fixtures_give_their_expected_models() {
    for name in ["tiny", "mid", "detailed"] {
        let got = one(&read(&format!("{name}.land")));
        if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
            std::fs::write(fixtures().join(format!("{name}.model.json")), got.to_json()).unwrap();
        }
        let want: Model = serde_json::from_str(&read(&format!("{name}.model.json"))).unwrap();
        assert_eq!(got.to_json(), want.to_json(), "{name}");
    }
}

#[test]
fn tiny_has_two_implicit_systems() {
    let m = one("A -> B\n");
    assert!(m.elements.values().all(|e| e.implicit));
    assert_eq!(codes(&m), [Code::L101, Code::L101]);
}

#[test]
fn lexical_resolution_prefers_the_innermost_block() {
    let m = one(
        "system x \"X\" {\n  component db \"inner\"\n  component api \"A\" { -> db }\n}\nsystem db \"outer\"\nsystem y \"Y\" { -> db }\n",
    );
    let ends: Vec<_> = m.relations.iter().map(|r| (&*r.from, &*r.to)).collect();
    assert_eq!(ends, [("x.api", "x.db"), ("y", "db")]);
    assert!(m.diagnostics.is_empty(), "{:?}", m.diagnostics);
}

#[test]
fn forward_references_resolve() {
    let m = one("a -> b\nsystem a \"A\"\nsystem b \"B\"\n");
    assert!(!m.elements["a"].implicit);
    assert!(m.diagnostics.is_empty());
}

fn shape(m: &Model) -> String {
    // Source lines and order differ between writers; compare everything else.
    let mut m = m.clone();
    for e in m.elements.values_mut() {
        e.src.1 = 0;
        e.children.sort();
    }
    for t in m.teams.values_mut() {
        t.src.1 = 0;
    }
    for p in m.processes.values_mut() {
        p.src.1 = 0;
        p.steps.sort_by(|a, b| a.element.cmp(&b.element));
    }
    for r in m.relations.iter_mut() {
        r.src.1 = 0;
    }
    m.relations.sort_by(|a, b| a.id.cmp(&b.id));
    for v in m.views.values_mut() {
        v.elements.clear();
    }
    m.to_json()
}

#[test]
fn writer_variants_equal_detailed() {
    let want = shape(&one(&read("detailed.land")));
    for w in ["flat", "quoted", "spacing"] {
        let got = one(&read(&format!("writers/{w}.land")));
        assert!(got.diagnostics.is_empty(), "{w}: {:?}", got.diagnostics);
        assert_eq!(shape(&got), want, "{w}");
    }
}

#[test]
fn feature_endpoints_are_kept_as_written() {
    let m = one(&read("writers/feature-source.land"));
    assert!(m.diagnostics.is_empty(), "{:?}", m.diagnostics);
    let r = m
        .relations
        .iter()
        .find(|r| r.to == "psp")
        .expect("charge relation");
    assert_eq!(r.from, "commerce.billing.charge");
    assert_eq!(m.structural(&r.from), "commerce.billing");
}

#[test]
fn redeclaration_merges_across_files() {
    let m = model_of(&[
        ("a.land", "system shop \"Shop\" { tags: [x] }\n"),
        (
            "b.land",
            "system shop { tech: Rust, tags: [y] }\nshop -> psp\nsystem psp \"P\"\n",
        ),
    ]);
    let shop = &m.elements["shop"];
    assert_eq!(shop.title, "Shop");
    assert_eq!(shop.tech.as_deref(), Some("Rust"));
    assert_eq!(shop.tags, ["x", "y"]);
    assert_eq!(shop.src, ("a.land".into(), 1));
    assert!(m.diagnostics.is_empty(), "{:?}", m.diagnostics);

    let m = model_of(&[
        ("a.land", "system s \"S\"\n"),
        ("b.land", "store s \"S\"\n"),
    ]);
    assert_eq!(codes(&m), [Code::L303, Code::L103]);
    assert_eq!(m.diagnostics[1].file, "b.land");
    assert_eq!(m.elements["s"].kind, landkit_core::Kind::System);
}

#[test]
fn containment_table() {
    let ok = "group g \"G\" { group h \"H\" { system s \"S\" { system t \"T\" { component c \"C\" { component d \"D\" { feature f \"F\" } } } } } }\nactor a \"A\"\nstore st \"St\"\nqueue q \"Q\"\na -> g.h.s.t.c.d.f\nst -> q\n";
    assert!(one(ok).diagnostics.is_empty(), "{:?}", one(ok).diagnostics);
    for bad in [
        "actor a \"A\" { component c \"C\" }",
        "store a \"A\" { feature c \"C\" }",
        "component a \"A\" { store c \"C\" }",
        "system a \"A\" { actor c \"C\" }",
        "group a \"A\" { feature c \"C\" }",
    ] {
        let m = one(&format!("{bad}\nsystem z \"Z\"\na.c -> z\n"));
        assert_eq!(codes(&m), [Code::L104], "{bad}");
    }
}

#[test]
fn owner_is_inherited_with_owner_from() {
    let m = one(&read("mid.land"));
    assert_eq!(m.elements["shop"].owner_from, None);
    assert_eq!(m.elements["shop.api"].owner.as_deref(), Some("payments"));
    assert_eq!(m.elements["shop.api"].owner_from.as_deref(), Some("shop"));
}

#[test]
fn bi_arrow_gives_two_relations() {
    let m = one("system a \"A\"\nsystem b \"B\"\na <-> b: sync\n");
    let ids: Vec<_> = m.relations.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["a->b#sync", "b->a#sync"]);
}

#[test]
fn chains_and_lists_carry_label_and_props() {
    let m = one(
        "system a \"A\"\nsystem b \"B\"\nsystem c \"C\"\nsystem d \"D\"\na -> b, c -> d: talks { async: true, tags: [t] }\n",
    );
    let ids: Vec<_> = m.relations.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(
        ids,
        ["a->b#talks", "a->c#talks", "b->d#talks", "c->d#talks"]
    );
    assert!(m
        .relations
        .iter()
        .all(|r| r.is_async && r.tags == ["t"] && r.label.as_deref() == Some("talks")));
}

#[test]
fn sourceless_relation_in_process_starts_at_the_process() {
    let m = one("system a \"A\"\nprocess p \"P\" {\n  -> a\n  step S1 -> a: note\n}\n");
    assert_eq!(m.relations[0].from, "process:p");
    let s = &m.processes["p"].steps[0];
    assert_eq!(
        (s.element.as_str(), s.note.as_deref()),
        ("S1", Some("note"))
    );
    assert_eq!(s.uses, ["a"]);
}

#[test]
fn implicit_component_below_a_parent() {
    let m = one("system a \"A\" { -> b }\n");
    assert_eq!(m.elements["a.b"].kind, landkit_core::Kind::Component);
    assert_eq!(m.elements["a"].children, ["a.b"]);
    assert_eq!(codes(&m), [Code::L101]);
}

#[test]
fn bpmn_path_is_relative_to_the_land_file() {
    let m = model_of(&[(
        "sub/dir/main.land",
        "process p \"P\" { bpmn: ../flows/p.bpmn#Proc }\n",
    )]);
    let b = m.processes["p"].bpmn.as_ref().unwrap();
    assert_eq!(
        (b.file.as_str(), b.process_id.as_str(), b.found),
        ("sub/flows/p.bpmn", "Proc", false)
    );
}

#[test]
fn quoted_and_bare_values_and_labels_are_equal() {
    let a = one("system a \"A\" { tech: Rust }\nsystem b \"B\"\na -> b: \"calls\"\n");
    let b = one("system a \"A\" { tech: \"Rust\" }\nsystem b \"B\"\na -> b : calls\n");
    assert_eq!(a.to_json(), b.to_json());
}

#[test]
fn parse_diagnostics_carry_the_file_path() {
    let ws = Workspace::new(vec![SourceFile::new("x/m.land", "@@\n")]);
    let an = analyze(&ws);
    assert_eq!(an.files.len(), 1);
    assert_eq!(an.model.diagnostics[0].file, "x/m.land");
    assert_eq!(an.files[0].diagnostics[0].file, "x/m.land");
}

#[test]
fn broken_file_still_yields_the_rest() {
    let m = model_of(&[
        ("a.land", "system a \"A\" {\n  tech: Rust\n  @@ nonsense\n"),
        ("b.land", "system b \"B\"\na -> b\n"),
    ]);
    assert_eq!(m.elements["a"].tech.as_deref(), Some("Rust"));
    assert_eq!(m.relations.len(), 1);
    assert!(codes(&m).contains(&Code::L001));
    assert!(codes(&m).contains(&Code::L002));
}

#[test]
fn views_become_view_defs() {
    let m = one(&read("detailed.land"));
    let v = &m.views["payments-scope"];
    assert!(!v.auto);
    assert_eq!(v.include, ["owner=payments", "psp"]);
    assert_eq!(v.depth, 2);
    let auto: Vec<_> = m.views.keys().map(String::as_str).collect();
    assert_eq!(
        auto,
        [
            "index",
            "commerce",
            "commerce.shop",
            "commerce.billing",
            "process:order-to-cash",
            "payments-scope"
        ]
    );
}

#[test]
fn output_is_deterministic() {
    let text = read("detailed.land");
    assert_eq!(one(&text).to_json(), one(&text).to_json());
}

#[test]
fn structural_stops_on_a_parent_cycle() {
    let mut m = one(&read("writers/feature-source.land"));
    let a = "commerce.billing.charge".to_string();
    let b = "commerce.billing".to_string();
    for (k, p) in [(&a, &b), (&b, &a)] {
        let e = m.elements.get_mut(k).unwrap();
        e.parent = Some(p.clone());
        e.kind = landkit_core::model::Kind::Feature;
    }
    // terminates; the value is arbitrary on a corrupt model
    let _ = m.structural(&a);
}

#[test]
fn element_inside_process_team_or_view_is_not_silently_declared_at_root() {
    for bad in [
        "process p \"P\" {\n  system x \"X\"\n}\n",
        "team t {\n  system x \"X\"\n}\n",
        "system a \"A\"\nview v {\n  system x \"X\"\n}\n",
    ] {
        let m = one(bad);
        assert!(
            m.diagnostics.iter().any(|d| d.code == Code::L104),
            "{bad}: {:?}",
            codes(&m)
        );
        assert!(!m.elements.contains_key("x"), "{bad}");
    }
}
