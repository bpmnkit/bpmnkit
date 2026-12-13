use bpmnkit_xml::{parse_xml, XmlElement};
use landkit_core::model::{Direction, Kind, Status};
use landkit_core::{VEdge, VNode, ViewGraph};
use landkit_layout::{
    layout_json, mono_width, render_svg, EdgePath, LabelBox, Layout, NodeBox, SvgOptions, VIEW_CSS,
};

fn node(id: &str, kind: Kind, title: &str) -> VNode {
    VNode {
        id: id.into(),
        parent: None,
        kind,
        title: title.into(),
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
        id: format!("{from}=>{to}"),
        from: from.into(),
        to: to.into(),
        label: label.map(Into::into),
        is_async: false,
        count: 1,
        rels: vec![],
    }
}

fn bx(id: &str, x: i32, y: i32, w: i32, h: i32) -> NodeBox {
    NodeBox {
        id: id.into(),
        x,
        y,
        w,
        h,
    }
}

/// The `mid` index view as in `sample-view.svg`.
fn sample() -> (ViewGraph, Layout) {
    let mut shop = node("shop", Kind::System, "Web shop");
    shop.owner = Some("payments".into());
    shop.drill = Some("shop".into());
    let mut psp = node("psp", Kind::System, "Payment provider");
    psp.external = true;
    let g = ViewGraph {
        id: "index".into(),
        title: "index".into(),
        direction: Direction::Down,
        nodes: vec![node("customer", Kind::Actor, "Customer"), shop, psp],
        edges: vec![
            edge("customer", "shop", Some("browses")),
            edge("shop", "psp", Some("charge card")),
        ],
    };
    let l = Layout {
        width: 328,
        height: 640,
        nodes: vec![
            bx("customer", 44, 24, 240, 120),
            bx("shop", 24, 240, 280, 140),
            bx("psp", 24, 476, 280, 140),
        ],
        edges: vec![
            EdgePath {
                id: "customer=>shop".into(),
                points: vec![(164, 144), (164, 240)],
                label: Some(LabelBox {
                    x: 131,
                    y: 182,
                    w: 67,
                    h: 20,
                }),
            },
            EdgePath {
                id: "shop=>psp".into(),
                points: vec![(164, 380), (164, 476)],
                label: Some(LabelBox {
                    x: 116,
                    y: 418,
                    w: 96,
                    h: 20,
                }),
            },
        ],
    };
    (g, l)
}

fn svg(g: &ViewGraph, l: &Layout) -> String {
    render_svg(g, l, &SvgOptions::default())
}

/// Tag, class and attribute names in order; glyphs, text and numbers are left out.
fn skeleton(el: &XmlElement, out: &mut Vec<String>, depth: usize) {
    if el.attr("class").is_some_and(|c| c.contains("lk-glyph")) {
        return;
    }
    let keys: Vec<&str> = el.attributes.keys().map(String::as_str).collect();
    out.push(format!(
        "{}{} [{}] {}",
        " ".repeat(depth),
        el.name,
        keys.join(","),
        el.attr("class").unwrap_or("")
    ));
    for c in &el.children {
        skeleton(c, out, depth + 1);
    }
}

fn sk(xml: &str) -> Vec<String> {
    let mut v = Vec::new();
    skeleton(&parse_xml(xml).expect("parses"), &mut v, 0);
    v
}

#[test]
fn matches_sample_skeleton() {
    let (g, l) = sample();
    let want = include_str!("../../landkit-core/tests/fixtures/sample-view.svg");
    let got = svg(&g, &l);
    // The hand-written sample keeps a `lk-desc` with no tspans for nodes without a description,
    // and no `lk-shape` glyph, which is the same skeleton.
    assert_eq!(sk(&got), sk(want));
}

#[test]
fn byte_stable_and_parses() {
    let (g, l) = sample();
    assert_eq!(svg(&g, &l), svg(&g, &l));
    parse_xml(&svg(&g, &l)).unwrap();
    parse_xml(&render_svg(&g, &l, &SvgOptions { standalone: true })).unwrap();
}

#[test]
fn standalone_adds_xmlns_and_style() {
    let (g, l) = sample();
    let plain = svg(&g, &l);
    assert!(!plain.contains("xmlns") && !plain.contains("<style"));
    let st = render_svg(&g, &l, &SvgOptions { standalone: true });
    assert!(st.contains("xmlns=\"http://www.w3.org/2000/svg\""));
    assert!(st.contains(&format!("<style>{VIEW_CSS}</style>")));
}

#[test]
fn classes_status_external_async_count() {
    let (mut g, l) = sample();
    g.nodes[1].status = Status::Deprecated;
    g.nodes[1].implicit = true;
    g.edges[0].is_async = true;
    g.edges[1].count = 3;
    let s = svg(&g, &l);
    assert!(
        s.contains("lk-node lk-kind-system lk-status-deprecated lk-implicit\" data-id=\"shop\"")
    );
    assert!(s.contains("lk-node lk-kind-system lk-status-live lk-external\" data-id=\"psp\""));
    assert!(s.contains("class=\"lk-edge lk-async\" data-id=\"customer=&gt;shop\""));
    assert!(s.contains(">charge card ×3</text>"));
    assert!(s.contains("data-drill=\"shop\""));
    assert!(s.contains("data-count=\"3\""));
    assert!(s.contains("marker-end=\"url(#lk-arrow-index)\""));
}

#[test]
fn shapes_per_kind() {
    let mk = |k| {
        let g = ViewGraph {
            id: "v".into(),
            title: "v".into(),
            direction: Direction::Down,
            nodes: vec![node("a", k, "A")],
            edges: vec![],
        };
        let l = Layout {
            width: 300,
            height: 200,
            nodes: vec![bx("a", 24, 24, 240, 120)],
            edges: vec![],
        };
        svg(&g, &l)
    };
    assert!(mk(Kind::Store).contains("<path class=\"lk-shape\" d=\"M24 34 A120 10"));
    assert!(mk(Kind::Queue).contains("rx=\"60\""));
    let actor = mk(Kind::Actor);
    assert!(
        actor.contains("<circle class=\"lk-glyph\"") && actor.contains("<rect class=\"lk-shape\"")
    );
    assert!(mk(Kind::Component).contains("rx=\"6\""));
    assert!(mk(Kind::Group).contains("lk-kind-group"));
}

#[test]
fn compound_goes_first_by_depth_with_dashed_css() {
    let mut outer = node("g", Kind::Group, "Commerce");
    outer.compound = true;
    let mut inner = node("g.s", Kind::System, "Shop");
    inner.compound = true;
    inner.parent = Some("g".into());
    let mut leaf = node("g.s.a", Kind::Component, "Api");
    leaf.parent = Some("g.s".into());
    let g = ViewGraph {
        id: "v".into(),
        title: "v".into(),
        direction: Direction::Down,
        // deliberately deeper first in source order
        nodes: vec![inner, outer, leaf],
        edges: vec![],
    };
    let l = Layout {
        width: 400,
        height: 400,
        nodes: vec![
            bx("g.s", 40, 40, 300, 250),
            bx("g", 24, 24, 340, 300),
            bx("g.s.a", 60, 90, 240, 120),
        ],
        edges: vec![],
    };
    let s = svg(&g, &l);
    let (a, b) = (
        s.find("data-id=\"g\"").unwrap(),
        s.find("data-id=\"g.s\"").unwrap(),
    );
    assert!(a < b);
    assert!(s.find("lk-compounds").unwrap() < s.find("data-id=\"g.s.a\"").unwrap());
    assert!(s.contains("lk-node lk-compound lk-kind-group"));
    assert!(VIEW_CSS.contains(".lk-kind-group .lk-shape{stroke-dasharray"));
}

#[test]
fn title_and_desc_wrap_with_ellipsis() {
    let mut n = node(
        "a",
        Kind::System,
        "A very long system title that needs two lines and then some more words",
    );
    n.desc = Some("one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty twentyone twentytwo".into());
    n.tech = Some("rust".into());
    let g = ViewGraph {
        id: "v".into(),
        title: "v".into(),
        direction: Direction::Down,
        nodes: vec![n],
        edges: vec![],
    };
    let l = Layout {
        width: 400,
        height: 300,
        nodes: vec![bx("a", 24, 24, 280, 240)],
        edges: vec![],
    };
    let s = svg(&g, &l);
    let title = s
        .split("class=\"lk-title\"")
        .nth(1)
        .unwrap()
        .split("</text>")
        .next()
        .unwrap();
    assert_eq!(title.matches("<tspan").count(), 2);
    assert!(title.contains('…'));
    let desc = s
        .split("class=\"lk-desc\"")
        .nth(1)
        .unwrap()
        .split("</text>")
        .next()
        .unwrap();
    // Cards stay compact: at most two description lines.
    assert_eq!(desc.matches("<tspan").count(), 2);
    assert!(desc.contains('…'));
    assert!(s.contains(">rust</text>"));
}

#[test]
fn escapes_xml() {
    let mut n = node("a\"<&", Kind::Component, "<b> & \"q\"");
    n.owner = Some("t<".into());
    let g = ViewGraph {
        id: "v\"&".into(),
        title: "t<>".into(),
        direction: Direction::Down,
        nodes: vec![n],
        edges: vec![],
    };
    let l = Layout {
        width: 300,
        height: 200,
        nodes: vec![bx("a\"<&", 24, 24, 240, 120)],
        edges: vec![],
    };
    let s = svg(&g, &l);
    assert!(s.contains("data-id=\"a&quot;&lt;&amp;\""));
    assert!(s.contains("&lt;b&gt; &amp; &quot;q&quot;"));
    assert!(s.contains("id=\"lk-arrow-v_22__26_\""));
    parse_xml(&s).expect("well-formed");
}

#[test]
fn no_colour_attributes_and_integers_only() {
    let (g, l) = sample();
    let s = svg(&g, &l);
    for bad in ["style=", "fill=", "stroke="] {
        assert!(!s.contains(bad), "{bad}");
    }
    assert!(!s.contains('.'), "no decimals");
    assert!(!s.contains("#0") && !s.contains("#f"), "no hex colours");
}

#[test]
fn layout_json_integers() {
    let (mut g, l) = sample();
    g.edges[1].count = 2;
    let j = layout_json(&g, &l);
    assert_eq!(j["nodes"][1]["id"], "shop");
    assert_eq!(j["nodes"][1]["lines"][0], "Web shop");
    assert_eq!(j["edges"][1]["label"]["text"], "charge card ×2");
    assert_eq!(j["edges"][0]["points"][0][1], 144);
    assert!(!j.to_string().contains('.'));
}

#[test]
fn standalone_sample_is_self_contained() {
    let (g, l) = sample();
    let svg = render_svg(&g, &l, &SvgOptions { standalone: true });
    assert!(svg.starts_with("<svg"), "{}", &svg[..svg.len().min(80)]);
    assert!(svg.contains("xmlns=\"http://www.w3.org/2000/svg\""));
    assert!(svg.contains("<style>"));
    // LANDKIT_SVG_OUT=path also writes it for a manual look.
    if let Ok(p) = std::env::var("LANDKIT_SVG_OUT") {
        std::fs::write(p, &svg).unwrap();
    }
}

fn text_of<'a>(s: &'a str, class: &str) -> &'a str {
    s.split(&format!("class=\"{class}\""))
        .nth(1)
        .unwrap()
        .split("</text>")
        .next()
        .unwrap()
}

#[test]
fn eyebrow_names_status_external_and_implicit() {
    let mut a = node("a", Kind::System, "A");
    a.status = Status::Deprecated;
    let mut b = node("b", Kind::System, "B");
    b.external = true;
    let mut c = node("c", Kind::Component, "C");
    c.implicit = true;
    let g = ViewGraph {
        id: "v".into(),
        title: "v".into(),
        direction: Direction::Down,
        nodes: vec![a, b, c],
        edges: vec![],
    };
    let l = Layout {
        width: 900,
        height: 200,
        nodes: vec![
            bx("a", 24, 24, 280, 120),
            bx("b", 324, 24, 280, 120),
            bx("c", 624, 24, 240, 112),
        ],
        edges: vec![],
    };
    let s = svg(&g, &l);
    let eyebrows: Vec<&str> = s
        .split("class=\"lk-eyebrow\"")
        .skip(1)
        .map(|t| t.split('>').nth(1).unwrap().trim_end_matches("</text"))
        .collect();
    assert_eq!(
        eyebrows,
        [
            "SYSTEM · DEPRECATED",
            "EXTERNAL SYSTEM",
            "COMPONENT · IMPLICIT"
        ]
    );
}

#[test]
fn text_stays_inside_queue_store_and_card() {
    let mut q = node("q", Kind::Queue, "Order events");
    q.owner = Some("a-very-long-owner-team-name-indeed".into());
    q.features = 12;
    q.processes = 3;
    let g = ViewGraph {
        id: "v".into(),
        title: "v".into(),
        direction: Direction::Down,
        nodes: vec![q, node("s", Kind::Store, "Orders DB")],
        edges: vec![],
    };
    let l = Layout {
        width: 600,
        height: 200,
        nodes: vec![bx("q", 24, 24, 240, 112), bx("s", 300, 24, 240, 112)],
        edges: vec![],
    };
    let s = svg(&g, &l);
    // Text is centred; the footer is cut to the queue's straight middle (240 - 2 * 112/3 px).
    let foot = text_of(&s, "lk-foot");
    assert!(foot.ends_with('…'), "{foot}");
    let shown = foot.split('>').nth(1).unwrap().chars().count() as i32;
    assert!(mono_width(shown as usize, 10) <= 240 - 2 * (112 / 3));
    assert!(foot.contains("x=\"144\""), "centred: {foot}");
    // The store's eyebrow sits below its 20 px cap.
    let store = s.split("data-id=\"s\"").nth(1).unwrap();
    let y: i32 = text_of(store, "lk-eyebrow")
        .split("y=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(y >= 24 + 20 + 12, "eyebrow y {y}");
}

#[test]
fn marker_ids_differ_for_view_ids_that_slug_alike() {
    // Several views inlined in one HTML document share one id namespace.
    let marker = |id: &str| {
        let (mut g, l) = sample();
        g.id = id.into();
        let s = svg(&g, &l);
        let start = s.find("<marker id=\"").expect("marker") + 12;
        s[start..start + s[start..].find('"').unwrap()].to_string()
    };
    let ids = ["a.b", "a-b", "a_b", "a b", "a_2e_b", "é", "è"];
    let markers: Vec<String> = ids.iter().map(|i| marker(i)).collect();
    let uniq: std::collections::HashSet<&String> = markers.iter().collect();
    assert_eq!(uniq.len(), ids.len(), "{markers:?}");
    for m in &markers {
        assert!(
            m.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "{m}"
        );
    }
    assert_eq!(marker("index"), "lk-arrow-index");
}

#[test]
fn css_has_no_bare_colour_keywords() {
    // Brand rule: colours come from `var(--bpmnkit-*, #hex)`, never a keyword like `black`.
    let css = landkit_layout::VIEW_CSS;
    for kw in ["black", "white", "red", "blue", "gray", "grey"] {
        let bare = css
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .any(|w| w == kw);
        assert!(!bare, "bare `{kw}` in VIEW_CSS");
    }
}

#[test]
fn secret_is_a_small_card_with_a_key_glyph() {
    use landkit_layout::geometry::{leaf_size, SECRET};
    assert_eq!(leaf_size(Kind::Secret), SECRET);
    assert!(SECRET.0 < 240 && SECRET.1 < 112);
    let k = node("shop.stripe-key", Kind::Secret, "Stripe key");
    let g = ViewGraph {
        id: "shop".into(),
        title: "Shop".into(),
        direction: Direction::Down,
        nodes: vec![k],
        edges: vec![],
    };
    let l = Layout {
        width: 300,
        height: 200,
        nodes: vec![bx("shop.stripe-key", 24, 24, SECRET.0, SECRET.1)],
        edges: vec![],
    };
    let svg = render_svg(&g, &l, &SvgOptions { standalone: true });
    assert!(svg.contains("lk-kind-secret"), "{svg}");
    let node_xml = &svg[svg.find("data-id=\"shop.stripe-key\"").unwrap()..];
    let node_xml = &node_xml[..node_xml.find("</g>").unwrap()];
    assert!(node_xml.contains("class=\"lk-glyph lk-key\""), "{node_xml}");
    assert!(VIEW_CSS.contains(".lk-kind-secret{"));
}
