//! Layout engine (S7): fixture graphs, geometric invariants on generated graphs, determinism,
//! stability and text snapshots with crossing counts.

use std::fmt::Write as _;
use std::path::PathBuf;

use landkit_core::{Direction, Kind, Status, VEdge, VNode, ViewGraph};
use landkit_layout::compound::layout;
use landkit_layout::{Layout, NodeBox, LEAF, PAD, RANK_GAP, SYSTEM, TITLE_BAND};
use serde_json::Value;

// ---------------------------------------------------------------- graph building

fn node(id: &str, kind: Kind, parent: Option<&str>) -> VNode {
    VNode {
        id: id.into(),
        parent: parent.map(Into::into),
        kind,
        title: id.into(),
        tech: None,
        desc: None,
        owner: None,
        status: Status::Live,
        external: false,
        implicit: false,
        compound: false,
        drill: None,
        features: 0,
        processes: 0,
    }
}

fn edge(from: &str, to: &str, label: Option<&str>) -> VEdge {
    VEdge {
        id: format!("{from}->{to}"),
        from: from.into(),
        to: to.into(),
        label: label.map(Into::into),
        is_async: false,
        count: 1,
        rels: vec![format!("{from}->{to}")],
    }
}

fn graph(direction: Direction, mut nodes: Vec<VNode>, mut edges: Vec<VEdge>) -> ViewGraph {
    let parents: Vec<String> = nodes.iter().filter_map(|n| n.parent.clone()).collect();
    for n in &mut nodes {
        n.compound = parents.contains(&n.id);
    }
    // Edge ids are unique in a view graph.
    let mut seen: Vec<String> = Vec::new();
    for e in &mut edges {
        let base = e.id.clone();
        let mut k = 1;
        while seen.contains(&e.id) {
            k += 1;
            e.id = format!("{base}#{k}");
        }
        seen.push(e.id.clone());
    }
    ViewGraph {
        id: "test".into(),
        title: "test".into(),
        direction,
        nodes,
        edges,
    }
}

/// `tests/graphs/<name>.json`: `{ direction, nodes: [[id, kind, parent?]], edges: [[from, to, label?]] }`.
fn load(name: &str) -> ViewGraph {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/graphs/{name}.json"));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let s = |v: &Value| v.as_str().unwrap().to_string();
    let direction = match v["direction"].as_str() {
        Some("right") => Direction::Right,
        _ => Direction::Down,
    };
    let nodes = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            let kind = Kind::parse(n[1].as_str().unwrap()).unwrap();
            node(&s(&n[0]), kind, n.get(2).and_then(Value::as_str))
        })
        .collect();
    let edges = v["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| edge(&s(&e[0]), &s(&e[1]), e.get(2).and_then(Value::as_str)))
        .collect();
    graph(direction, nodes, edges)
}

const FIXTURES: [&str; 8] = [
    "single",
    "chain-down",
    "chain-right",
    "cycle",
    "long-edge",
    "nested",
    "cross-border",
    "index",
];

/// Small deterministic generator (no RNG crate): nested containers, random edges and labels.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n as u64) as usize
    }
}

fn generated(seed: u64, n: usize, m: usize) -> ViewGraph {
    let mut r = Lcg(seed);
    let kinds = [
        Kind::System,
        Kind::Component,
        Kind::Store,
        Kind::Queue,
        Kind::Actor,
        Kind::Group,
    ];
    let mut nodes: Vec<VNode> = Vec::new();
    let mut parent: Vec<Option<usize>> = Vec::new();
    for i in 0..n {
        let p = if i > 0 && r.next(3) == 0 {
            Some(r.next(i))
        } else {
            None
        };
        let id = format!("n{i}");
        nodes.push(node(
            &id,
            kinds[r.next(kinds.len())],
            p.map(|p| format!("n{p}")).as_deref(),
        ));
        parent.push(p);
    }
    let ancestor = |a: usize, b: usize| {
        let mut c = parent[b];
        while let Some(x) = c {
            if x == a {
                return true;
            }
            c = parent[x];
        }
        false
    };
    let mut edges = Vec::new();
    let mut tries = 0;
    while edges.len() < m && tries < m * 20 {
        tries += 1;
        let (f, t) = (r.next(n), r.next(n));
        if f == t || ancestor(f, t) || ancestor(t, f) {
            continue;
        }
        let label = match r.next(3) {
            0 => Some("calls the api"),
            1 => Some("a label that is far too long to show"),
            _ => None,
        };
        edges.push(edge(&format!("n{f}"), &format!("n{t}"), label));
    }
    let dir = if seed.is_multiple_of(2) {
        Direction::Down
    } else {
        Direction::Right
    };
    graph(dir, nodes, edges)
}

// ---------------------------------------------------------------- geometry helpers

fn find<'a>(l: &'a Layout, id: &str) -> &'a NodeBox {
    l.nodes.iter().find(|n| n.id == id).unwrap()
}

fn on_border(b: &NodeBox, (x, y): (i32, i32)) -> bool {
    let in_x = b.x <= x && x <= b.x + b.w;
    let in_y = b.y <= y && y <= b.y + b.h;
    ((x == b.x || x == b.x + b.w) && in_y) || ((y == b.y || y == b.y + b.h) && in_x)
}

/// Parametric overlap of segment `p→q` with the rectangle (open or closed).
fn seg_hits(p: (i32, i32), q: (i32, i32), r: (i32, i32, i32, i32), open: bool) -> bool {
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for (a, d, min, max) in [
        (
            p.0 as f64,
            (q.0 - p.0) as f64,
            r.0 as f64,
            (r.0 + r.2) as f64,
        ),
        (
            p.1 as f64,
            (q.1 - p.1) as f64,
            r.1 as f64,
            (r.1 + r.3) as f64,
        ),
    ] {
        if d == 0.0 {
            let inside = if open {
                min < a && a < max
            } else {
                min <= a && a <= max
            };
            if !inside {
                return false;
            }
        } else {
            let (t1, t2) = ((min - a) / d, (max - a) / d);
            lo = lo.max(t1.min(t2));
            hi = hi.min(t1.max(t2));
        }
    }
    if open {
        lo < hi - 1e-9
    } else {
        lo <= hi
    }
}

fn rect(b: &NodeBox) -> (i32, i32, i32, i32) {
    (b.x, b.y, b.w, b.h)
}

fn ancestors_or_self(g: &ViewGraph, id: &str) -> Vec<String> {
    let mut out = vec![id.to_string()];
    let mut cur = id.to_string();
    while let Some(p) = g
        .nodes
        .iter()
        .find(|n| n.id == cur)
        .and_then(|n| n.parent.clone())
    {
        out.push(p.clone());
        cur = p;
    }
    out
}

/// Proper crossings between segments of different edges.
fn crossings(l: &Layout) -> usize {
    let orient = |a: (i32, i32), b: (i32, i32), c: (i32, i32)| {
        let v = i64::from(b.0 - a.0) * i64::from(c.1 - a.1)
            - i64::from(b.1 - a.1) * i64::from(c.0 - a.0);
        v.signum()
    };
    type Seg = (usize, (i32, i32), (i32, i32));
    let segs: Vec<Seg> = l
        .edges
        .iter()
        .enumerate()
        .flat_map(|(i, e)| e.points.windows(2).map(move |w| (i, w[0], w[1])))
        .collect();
    let mut n = 0;
    for (k, &(i, a, b)) in segs.iter().enumerate() {
        for &(j, c, d) in &segs[k + 1..] {
            if i != j
                && orient(a, b, c) * orient(a, b, d) < 0
                && orient(c, d, a) * orient(c, d, b) < 0
            {
                n += 1;
            }
        }
    }
    n
}

fn check_invariants(g: &ViewGraph, l: &Layout, what: &str) {
    assert_eq!(l.nodes.len(), g.nodes.len(), "{what}");
    assert_eq!(l.edges.len(), g.edges.len(), "{what}");
    for (n, b) in g.nodes.iter().zip(&l.nodes) {
        assert_eq!(n.id, b.id, "{what}: node order");
        assert!(b.x >= 0 && b.y >= 0, "{what}: {} negative", b.id);
        assert!(
            b.x + b.w <= l.width && b.y + b.h <= l.height,
            "{what}: {} out of bounds",
            b.id
        );
        if let Some(p) = &n.parent {
            let pb = find(l, p);
            assert!(
                pb.x < b.x && pb.y < b.y && b.x + b.w < pb.x + pb.w && b.y + b.h < pb.y + pb.h,
                "{what}: {} not inside {p}",
                b.id
            );
        }
    }
    for (i, a) in g.nodes.iter().enumerate() {
        for b in &g.nodes[i + 1..] {
            if a.parent == b.parent {
                let (ra, rb) = (rect(find(l, &a.id)), rect(find(l, &b.id)));
                let overlap = ra.0 < rb.0 + rb.2
                    && rb.0 < ra.0 + ra.2
                    && ra.1 < rb.1 + rb.3
                    && rb.1 < ra.1 + ra.3;
                assert!(!overlap, "{what}: siblings {} and {} overlap", a.id, b.id);
            }
        }
    }
    for (e, p) in g.edges.iter().zip(&l.edges) {
        assert_eq!(e.id, p.id, "{what}: edge order");
        assert!(p.points.len() >= 2, "{what}: {} has < 2 points", e.id);
        for &(x, y) in &p.points {
            assert!(x >= 0 && y >= 0, "{what}: {} negative point", e.id);
        }
        let (fb, tb) = (find(l, &e.from), find(l, &e.to));
        assert!(
            on_border(fb, p.points[0]),
            "{what}: {} does not start on {}",
            e.id,
            e.from
        );
        assert!(
            on_border(tb, *p.points.last().unwrap()),
            "{what}: {} does not end on {}",
            e.id,
            e.to
        );
        let mut allowed = ancestors_or_self(g, &e.from);
        allowed.extend(ancestors_or_self(g, &e.to));
        for b in &l.nodes {
            if allowed.contains(&b.id) {
                continue;
            }
            for w in p.points.windows(2) {
                assert!(
                    !seg_hits(w[0], w[1], rect(b), true),
                    "{what}: {} passes through {}",
                    e.id,
                    b.id
                );
            }
        }
        if let Some(lb) = p.label {
            let lr = (lb.x, lb.y, lb.w, lb.h);
            assert!(lb.x >= 0 && lb.y >= 0, "{what}: {} label negative", e.id);
            assert!(
                p.points.windows(2).any(|w| seg_hits(w[0], w[1], lr, false)),
                "{what}: label of {} is off its edge",
                e.id
            );
            let shared: Vec<String> = ancestors_or_self(g, &e.from)
                .into_iter()
                .filter(|a| ancestors_or_self(g, &e.to).contains(a))
                .collect();
            for b in &l.nodes {
                if shared.contains(&b.id) {
                    continue;
                }
                let r = rect(b);
                let overlap =
                    lr.0 < r.0 + r.2 && r.0 < lr.0 + lr.2 && lr.1 < r.1 + r.3 && r.1 < lr.1 + lr.3;
                assert!(!overlap, "{what}: label of {} overlaps {}", e.id, b.id);
            }
        }
    }
    // Labels must not collide with each other either.
    type Rect = (i32, i32, i32, i32);
    let labels: Vec<(&str, Rect)> = l
        .edges
        .iter()
        .filter_map(|p| p.label.map(|lb| (p.id.as_str(), (lb.x, lb.y, lb.w, lb.h))))
        .collect();
    for (i, (ia, a)) in labels.iter().enumerate() {
        for (ib, b) in &labels[i + 1..] {
            let overlap = a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3;
            assert!(!overlap, "{what}: labels of {ia} and {ib} overlap");
        }
    }
}

// ---------------------------------------------------------------- behaviour

#[test]
fn single_node() {
    let l = layout(&load("single"));
    assert_eq!(
        (l.nodes[0].x, l.nodes[0].y, l.nodes[0].w, l.nodes[0].h),
        (24, 24, SYSTEM.0, SYSTEM.1)
    );
    assert_eq!((l.width, l.height), (328, 24 + SYSTEM.1 + 24));
    assert!(l.edges.is_empty());
}

#[test]
fn two_nodes_down_and_right() {
    let mk = |d| {
        graph(
            d,
            vec![
                node("a", Kind::Component, None),
                node("b", Kind::Component, None),
            ],
            vec![edge("a", "b", None)],
        )
    };
    let l = layout(&mk(Direction::Down));
    let (a, b) = (find(&l, "a"), find(&l, "b"));
    assert_eq!(b.y, a.y + a.h + RANK_GAP);
    assert_eq!(a.x, b.x);
    assert_eq!(
        l.edges[0].points,
        vec![(a.x + a.w / 2, a.y + a.h), (b.x + b.w / 2, b.y)]
    );

    let l = layout(&mk(Direction::Right));
    let (a, b) = (find(&l, "a"), find(&l, "b"));
    assert_eq!(b.x, a.x + a.w + RANK_GAP);
    assert_eq!(a.y, b.y);
    assert_eq!(
        l.edges[0].points,
        vec![(a.x + a.w, a.y + a.h / 2), (b.x, b.y + b.h / 2)]
    );
}

#[test]
fn ranks_follow_edges() {
    let g = load("chain-down");
    let l = layout(&g);
    let (web, api, db) = (find(&l, "web"), find(&l, "api"), find(&l, "db"));
    assert!(web.y + web.h < api.y && api.y + api.h < db.y);
    check_invariants(&g, &l, "chain-down");
}

#[test]
fn cycle_broken_in_source_order() {
    let g = load("cycle");
    let l = layout(&g);
    let (a, b, c) = (find(&l, "a"), find(&l, "b"), find(&l, "c"));
    assert!(a.y < b.y && b.y < c.y, "a, b, c in source order");
    let back = &l.edges[2];
    assert_eq!(back.id, "c->a");
    assert_eq!(back.points[0].1, c.y, "back edge leaves c at its top");
    assert_eq!(
        back.points.last().unwrap().1,
        a.y + a.h,
        "and enters a at its bottom"
    );
    check_invariants(&g, &l, "cycle");
}

#[test]
fn long_edge_runs_straight_through_dummies() {
    let g = load("long-edge");
    let l = layout(&g);
    let long = l.edges.iter().find(|e| e.id == "a->d").unwrap();
    let c = find(&l, "c");
    // Through c's row the edge is one vertical segment that spans the whole row.
    assert!(
        long.points
            .windows(2)
            .any(|w| w[0].0 == w[1].0 && w[0].1 <= c.y && w[1].1 >= c.y + c.h),
        "{:?}",
        long.points
    );
    check_invariants(&g, &l, "long-edge");
}

#[test]
fn labels_sit_on_edges_and_widen_gaps() {
    for name in ["chain-down", "chain-right", "index"] {
        let g = load(name);
        let l = layout(&g);
        check_invariants(&g, &l, name);
        for (e, p) in g.edges.iter().zip(&l.edges) {
            assert_eq!(e.label.is_some(), p.label.is_some(), "{name}: {}", e.id);
        }
    }
    // Flowing right, a gap must hold the label width.
    let l = layout(&load("chain-right"));
    let (api, db) = (find(&l, "api"), find(&l, "db"));
    let lb = l.edges[1].label.unwrap();
    assert!(db.x - (api.x + api.w) >= lb.w + 32);
}

#[test]
fn compound_sized_by_content() {
    let g = graph(
        Direction::Down,
        vec![
            node("s", Kind::System, None),
            node("s.a", Kind::Component, Some("s")),
            node("s.b", Kind::Store, Some("s")),
        ],
        vec![edge("s.a", "s.b", None)],
    );
    let l = layout(&g);
    let (s, a, b) = (find(&l, "s"), find(&l, "s.a"), find(&l, "s.b"));
    assert_eq!(a.x - s.x, PAD);
    assert_eq!(a.y - s.y, TITLE_BAND);
    assert_eq!(s.x + s.w - (a.x + a.w), PAD);
    assert_eq!(s.y + s.h - (b.y + b.h), PAD);
    assert_eq!(s.h, TITLE_BAND + LEAF.1 + RANK_GAP + LEAF.1 + PAD);

    let mut g = g;
    g.direction = Direction::Right;
    let l = layout(&g);
    let (s, a, b) = (find(&l, "s"), find(&l, "s.a"), find(&l, "s.b"));
    assert_eq!(a.y - s.y, TITLE_BAND);
    assert_eq!(a.x - s.x, PAD);
    assert_eq!(s.x + s.w - (b.x + b.w), PAD);
}

#[test]
fn nested_three_levels() {
    let g = load("nested");
    let l = layout(&g);
    check_invariants(&g, &l, "nested");
    let (gb, s, api) = (find(&l, "g"), find(&l, "g.s"), find(&l, "g.s.api"));
    assert!(gb.x < s.x && s.x < api.x && gb.y < s.y && s.y < api.y);
}

#[test]
fn edges_cross_compound_borders_through_ports() {
    let g = load("cross-border");
    let l = layout(&g);
    check_invariants(&g, &l, "cross-border");
    // left.a -> right.d leaves `left` through its bottom border and enters `right` from the top
    // or vice versa; either way some point of the path lies on each container border.
    let p = &l
        .edges
        .iter()
        .find(|e| e.id == "left.a->right.d")
        .unwrap()
        .points;
    let segs_touch = |b: &NodeBox| p.windows(2).any(|w| seg_hits(w[0], w[1], rect(b), false));
    assert!(segs_touch(find(&l, "left")) && segs_touch(find(&l, "right")));
}

#[test]
fn self_loops_and_nested_edges_have_paths() {
    let g = load("index");
    let l = layout(&g);
    let lp = l.edges.iter().find(|e| e.id == "wms->wms").unwrap();
    assert_eq!(lp.points.len(), 4);
    assert!(lp.label.is_some());
    let nested = l
        .edges
        .iter()
        .find(|e| e.id == "commerce->commerce.shop")
        .unwrap();
    assert!(on_border(find(&l, "commerce"), nested.points[0]));
    assert!(on_border(
        find(&l, "commerce.shop"),
        *nested.points.last().unwrap()
    ));
}

#[test]
fn unknown_endpoints_give_empty_paths() {
    let g = graph(
        Direction::Down,
        vec![node("a", Kind::System, None)],
        vec![edge("a", "ghost", None)],
    );
    let l = layout(&g);
    assert!(l.edges[0].points.is_empty());
    assert_eq!(l.edges[0].label, None);
}

#[test]
fn invariants_on_generated_graphs() {
    for seed in 0..30u64 {
        let n = 3 + (seed as usize * 7) % 23;
        let g = generated(seed, n, n * 3 / 2);
        let l = layout(&g);
        check_invariants(&g, &l, &format!("seed {seed}"));
    }
}

#[test]
fn deterministic() {
    for g in FIXTURES
        .iter()
        .map(|f| load(f))
        .chain((0..5).map(|s| generated(s, 20, 30)))
    {
        let a = serde_json::to_string(&layout(&g)).unwrap();
        let b = serde_json::to_string(&layout(&g)).unwrap();
        assert_eq!(a, b);
    }
}

#[test]
fn appending_a_node_moves_only_its_ancestors() {
    let base = load("cross-border");
    let mut grown = base.clone();
    // A new node in `left`, unconnected: `right`'s inside must not change.
    let mut extra = node("left.z", Kind::Component, Some("left"));
    extra.compound = false;
    let at = grown.nodes.iter().position(|n| n.id == "right").unwrap();
    grown.nodes.insert(at, extra);
    let (a, b) = (layout(&base), layout(&grown));
    let rel = |l: &Layout, id: &str| {
        let (n, r) = (find(l, id), find(l, "right"));
        (n.x - r.x, n.y - r.y, n.w, n.h)
    };
    for id in ["right", "right.d", "right.e"] {
        assert_eq!(rel(&a, id), rel(&b, id), "{id}");
    }
    for id in ["left.a", "left.b", "left.c"] {
        let (x, y) = (find(&a, id), find(&b, id));
        assert_eq!((x.w, x.h), (y.w, y.h), "{id}");
    }
}

#[test]
fn large_graph_is_fast() {
    let g = generated(7, 200, 400);
    let start = std::time::Instant::now();
    let l = layout(&g);
    let took = start.elapsed();
    check_invariants(&g, &l, "large");
    // Deterministic complexity proxy, so a regression fails on any machine: sweep counts are
    // constants, so work scales with nodes + routed edge points. An edge spans at most one
    // point per layer plus its two ends; an accidental quadratic blow-up in dummy nodes
    // or bends breaks this bound.
    let mut ys: Vec<i32> = l.nodes.iter().map(|n| n.y).collect();
    ys.sort_unstable();
    ys.dedup();
    let points: usize = l.edges.iter().map(|e| e.points.len()).sum();
    let bound = g.edges.len() * (ys.len().max(l.nodes.len()) + 2) * 4;
    assert!(points <= bound, "{points} route points > {bound}");
    assert_eq!(l.nodes.len(), g.nodes.len());
    assert_eq!(layout(&g), l, "layout must be deterministic");
    // Wall clock is only a generous backstop against hangs (debug builds are ~10x slower).
    let budget = if cfg!(debug_assertions) {
        20_000
    } else {
        2_000
    };
    assert!(took.as_millis() < budget, "took {took:?}");
}

// ---------------------------------------------------------------- snapshots

fn snapshot_text(l: &Layout) -> String {
    let mut s = String::new();
    writeln!(s, "crossings {}", crossings(l)).unwrap();
    writeln!(s, "size {} {}", l.width, l.height).unwrap();
    for n in &l.nodes {
        writeln!(s, "node {} {} {} {} {}", n.id, n.x, n.y, n.w, n.h).unwrap();
    }
    for e in &l.edges {
        let pts: Vec<String> = e.points.iter().map(|(x, y)| format!("{x},{y}")).collect();
        write!(s, "edge {} {}", e.id, pts.join(" ")).unwrap();
        if let Some(lb) = e.label {
            write!(s, " label {} {} {} {}", lb.x, lb.y, lb.w, lb.h).unwrap();
        }
        s.push('\n');
    }
    s
}

/// Compares with `tests/snapshots/<name>.txt`; `LANDKIT_BLESS=1` rewrites the files.
#[test]
fn snapshots() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
    let bless = std::env::var_os("LANDKIT_BLESS").is_some();
    let mut failed = Vec::new();
    for name in FIXTURES {
        let g = load(name);
        let l = layout(&g);
        check_invariants(&g, &l, name);
        let got = snapshot_text(&l);
        let path = dir.join(format!("{name}.txt"));
        if bless {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, &got).unwrap();
        } else if std::fs::read_to_string(&path).ok().as_deref() != Some(got.as_str()) {
            eprintln!("--- {name} (got)\n{got}");
            failed.push(name);
        }
    }
    assert!(
        failed.is_empty(),
        "snapshots differ (LANDKIT_BLESS=1 to accept): {failed:?}"
    );
}

#[test]
fn merged_edge_pill_fits_label_and_count() {
    let mut e = edge("a", "b", Some("a fairly long label"));
    e.count = 12;
    let g = graph(
        Direction::Down,
        vec![node("a", Kind::System, None), node("b", Kind::System, None)],
        vec![e],
    );
    let l = layout(&g);
    let b = l.edges[0].label.expect("label box");
    let text = landkit_layout::edge_label_text("a fairly long label", 12);
    assert_eq!(text, "a fairly long label ×12");
    assert!(
        b.w >= landkit_layout::mono_width(text.chars().count(), 12) + 16,
        "{b:?}"
    );
}

#[test]
fn count_only_merged_edge_gets_a_pill() {
    let mut e = edge("a", "b", None);
    e.count = 3;
    let g = graph(
        Direction::Down,
        vec![node("a", Kind::System, None), node("b", Kind::System, None)],
        vec![e],
    );
    let l = layout(&g);
    let b = l.edges[0].label.expect("count pill box");
    assert!(b.w >= landkit_layout::mono_width(2, 12) + 16, "{b:?}");
}

#[test]
fn count_only_pills_stack_with_labelled_ones() {
    // Two edges between one pair share a gap: a long label and a merged-count pill with no text.
    // The pill must stack below the label instead of sharing its row.
    let mut counted = edge("a", "b", None);
    counted.count = 3;
    let g = graph(
        Direction::Down,
        vec![
            node("a", Kind::Component, None),
            node("b", Kind::Component, None),
        ],
        vec![
            edge("a", "b", Some("authorise a payment for the order")),
            counted,
        ],
    );
    let l = layout(&g);
    assert!(l.edges.iter().all(|e| e.label.is_some()));
    check_invariants(&g, &l, "count-only pill");
}
