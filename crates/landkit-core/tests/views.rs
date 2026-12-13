//! S3 views: visible sets, lifted graphs, Mermaid.

use std::fs;
use std::path::{Path, PathBuf};

use landkit_core::graph::ViewGraph;
use landkit_core::mermaid::to_mermaid;
use landkit_core::resolve::analyze;
use landkit_core::views::view_graph;
use landkit_core::{Model, SourceFile, Workspace};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn model_of(text: &str) -> Model {
    analyze(&Workspace::new(vec![SourceFile::new("main.land", text)])).model
}

fn fixture(name: &str) -> Model {
    model_of(&fs::read_to_string(dir().join(format!("fixtures/{name}.land"))).unwrap())
}

fn g(m: &Model, id: &str) -> ViewGraph {
    view_graph(m, id).unwrap_or_else(|| panic!("view {id}"))
}

fn ids(g: &ViewGraph) -> Vec<&str> {
    g.nodes.iter().map(|n| n.id.as_str()).collect()
}

fn edge<'a>(g: &'a ViewGraph, from: &str, to: &str) -> &'a landkit_core::graph::VEdge {
    g.edges
        .iter()
        .find(|e| e.from == from && e.to == to)
        .unwrap_or_else(|| panic!("edge {from}->{to}"))
}

#[test]
fn index_of_detailed_lifts_with_counts() {
    let m = fixture("detailed");
    let v = g(&m, "index");
    assert_eq!(ids(&v), ["commerce", "wms", "psp", "vault", "backoffice"]);
    assert!(v.nodes.iter().all(|n| n.parent.is_none()));
    let e = edge(&v, "commerce", "psp");
    assert_eq!((e.id.as_str(), e.count), ("commerce=>psp", 1));
    let w = edge(&v, "wms", "commerce");
    assert!(w.is_async);
    assert_eq!(v.edges.len(), 2);
}

#[test]
fn index_and_process_views_differ() {
    let m = fixture("detailed");
    assert_eq!(
        m.views["index"].elements,
        ["commerce", "wms", "psp", "vault", "backoffice"]
    );
    assert_eq!(
        m.views["process:order-to-cash"].elements,
        ["commerce.shop", "commerce.shop.api", "wms", "backoffice"]
    );
}

#[test]
fn element_view_is_children_plus_collapsed_neighbours() {
    let m = fixture("detailed");
    let v = g(&m, "commerce.shop");
    assert_eq!(
        ids(&v),
        [
            "commerce.shop",
            "commerce.shop.api",
            "commerce.shop.db",
            "commerce.shop.db-url",
            "commerce.shop.events",
            "wms"
        ]
    );
    assert_eq!(v.nodes[1].parent.as_deref(), Some("commerce.shop"));
    assert!(v.nodes[0].compound && !v.nodes[1].compound);
    // single relation keeps its id; async only when all parts are
    let e = edge(&v, "commerce.shop.api", "commerce.shop.events");
    assert_eq!(e.id, "commerce.shop.api->commerce.shop.events#orderplaced");
    assert!(e.is_async);
    assert!(!edge(&v, "commerce.shop.api", "commerce.shop.db").is_async);
    assert!(edge(&v, "wms", "commerce.shop.events").is_async);
}

#[test]
fn process_view_has_no_process_node() {
    let m = fixture("detailed");
    let v = g(&m, "process:order-to-cash");
    assert_eq!(
        ids(&v),
        ["commerce.shop", "commerce.shop.api", "wms", "backoffice"]
    );
    assert_eq!(v.nodes[1].parent.as_deref(), Some("commerce.shop"));
    assert_eq!(v.nodes[1].processes, 1);
}

#[test]
fn explicit_view_depth_include_exclude_direction() {
    let m = fixture("detailed");
    let v = g(&m, "payments-scope");
    assert_eq!(
        ids(&v),
        ["commerce.shop", "commerce.billing", "psp", "vault"]
    );
    assert_eq!(v.direction, landkit_core::Direction::Right);
    assert_eq!(edge(&v, "commerce.billing", "psp").count, 1);

    let m = model_of(
        "system a { component b { component c } }\nsystem z\n\
         view v1 { of: a\n depth: 1 }\n\
         view v2 { of: a\n depth: 2 }\n\
         view v3 { include: [a.**, z]\n exclude: [a.b.c] \n depth: 3 }\n",
    );
    assert_eq!(m.views["v1"].elements, ["a", "a.b"]);
    assert_eq!(m.views["v2"].elements, ["a", "a.b", "a.b.c"]);
    assert_eq!(m.views["v3"].elements, ["a.b", "z"]);
}

#[test]
fn lifted_edges_merge_with_counts_and_async_needs_all() {
    let m = model_of(
        "system a { component x\n component y }\nsystem b { component p }\n\
         a.x -> b.p: call { async: true }\na.y -> b.p: call { async: true }\n\
         a.x -> b: other\n",
    );
    let v = g(&m, "index");
    let e = edge(&v, "a", "b");
    assert_eq!((e.id.as_str(), e.count, e.is_async), ("a=>b", 3, false));
    assert_eq!(e.label, None);
    let only = model_of(
        "system a { component x\n component y }\nsystem b\n\
         a.x -> b: call { async: true }\na.y -> b: call { async: true }\n",
    );
    let e = edge(&g(&only, "index"), "a", "b").clone();
    assert!(e.is_async);
    assert_eq!(e.label.as_deref(), Some("call"));
    assert_eq!(e.rels.len(), 2);
}

#[test]
fn drill_features_and_processes_counts() {
    let m = fixture("detailed");
    let v = g(&m, "index");
    let commerce = &v.nodes[0];
    assert_eq!(commerce.drill.as_deref(), Some("commerce"));
    assert_eq!(commerce.processes, 1);
    let wms = v.nodes.iter().find(|n| n.id == "wms").unwrap();
    assert_eq!((wms.features, wms.processes), (1, 1));
    assert_eq!(wms.drill, None);
    assert_eq!(v.nodes.iter().find(|n| n.id == "psp").unwrap().drill, None);
    // the scope of an element view does not drill into itself
    assert_eq!(g(&m, "commerce.shop").nodes[0].drill, None);
    let api = g(&m, "commerce.shop")
        .nodes
        .into_iter()
        .find(|n| n.id == "commerce.shop.api")
        .unwrap();
    assert_eq!(api.features, 2);
}

#[test]
fn nodes_list_parents_first() {
    let m = fixture("detailed");
    for id in m.views.keys() {
        let v = g(&m, id);
        for (i, n) in v.nodes.iter().enumerate() {
            if let Some(p) = &n.parent {
                assert!(
                    v.nodes[..i].iter().any(|x| &x.id == p),
                    "{id}: {p} before {}",
                    n.id
                );
            }
        }
    }
}

#[test]
fn unknown_view_is_none() {
    assert!(view_graph(&fixture("tiny"), "nope").is_none());
}

fn snapshot(name: &str, got: &str) {
    let p = dir().join("snapshots/views").join(name);
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, got).unwrap();
    }
    assert_eq!(
        got,
        fs::read_to_string(&p).expect("UPDATE_SNAPSHOTS=1 to create"),
        "{name}"
    );
}

#[test]
fn view_graph_snapshots() {
    for name in ["tiny", "mid", "detailed"] {
        let m = fixture(name);
        for id in m.views.keys() {
            let json = serde_json::to_string_pretty(&g(&m, id)).unwrap() + "\n";
            snapshot(&format!("{name}-{}.json", id.replace(':', "_")), &json);
        }
    }
}

#[test]
fn mermaid_snapshot_for_mid() {
    let m = fixture("mid");
    snapshot("mid-index.mmd", &to_mermaid(&g(&m, "index")));
    snapshot("mid-shop.mmd", &to_mermaid(&g(&m, "shop")));
    snapshot(
        "detailed-commerce.mmd",
        &to_mermaid(&g(&fixture("detailed"), "commerce")),
    );
}

#[test]
fn element_named_index_does_not_replace_the_index_view() {
    let m = model_of(
        "system index \"I\" { component c \"C\" }\nsystem other \"O\"\nindex.c -> other\n",
    );
    assert!(m.views["index"].of.is_none());
    assert!(m
        .diagnostics
        .iter()
        .any(|d| d.code == landkit_core::Code::L503 && d.message.contains("element id `index`")));
}

/// An element declared flat-dotted whose middle parent does not exist is reset to the root, so its
/// chain is shorter than the scope's even though the id lies under the scope; the explicit view
/// must not underflow on that.
#[test]
fn explicit_view_of_nested_scope_survives_orphaned_descendant() {
    let m =
        model_of("system a { component b }\ncomponent a.b.x.y\nview v { of: a.b\n depth: 3 }\n");
    let v = &m.views["v"];
    assert!(v.elements.contains(&"a.b".to_string()));
}

#[test]
fn one_bad_selector_item_drops_only_itself() {
    let m = model_of(
        "system a \"A\"\nsystem b \"B\"\nsystem c \"C\"\n\
         view v { include: [a, nope, b]\n exclude: [bogus, c] }\n",
    );
    assert_eq!(ids(&g(&m, "v")), ["a", "b"]);
}

#[test]
fn secrets_are_nodes_of_their_system_view() {
    let m = model_of(
        "system vault \"Vault\"\nsystem shop \"Shop\" {\n  component api \"API\"\n  secret key \"Key\" { in: vault, env: KEY }\n  api -> key\n}\nshop -> vault\n",
    );
    let v = g(&m, "shop");
    assert_eq!(ids(&v), ["shop", "shop.api", "shop.key", "vault"]);
    let n = v.nodes.iter().find(|n| n.id == "shop.key").unwrap();
    assert_eq!(n.kind, landkit_core::Kind::Secret);
    assert!(landkit_core::mermaid::to_mermaid(&v).contains("{{\"Key\"}}"));
}
