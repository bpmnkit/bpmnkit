//! Documents from anywhere: attribute values stay values, and work stays linear in the input.

use std::time::{Duration, Instant};

use bpmnkit_render::{bpmn_to_svg, ColorMode, RenderOptions};

fn doc(shape_attrs: &str, edge_attrs: &str, name: &str, width: &str, extra: &str) -> String {
    format!(
        r##"<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:bpmndi="http://www.omg.org/spec/BPMN/20100524/DI" xmlns:dc="http://www.omg.org/spec/DD/20100524/DC" xmlns:di="http://www.omg.org/spec/DD/20100524/DI" xmlns:bioc="http://bpmn.io/schema/bpmn/biocolor/1.0" xmlns:color="http://www.omg.org/spec/BPMN/non-normative/color/1.0" id="d" targetNamespace="t"><bpmn:process id="p"><bpmn:task id="a" name="{name}"/><bpmn:task id="b"/><bpmn:sequenceFlow id="f" sourceRef="a" targetRef="b"/></bpmn:process><bpmndi:BPMNDiagram id="di"><bpmndi:BPMNPlane id="pl" bpmnElement="p"><bpmndi:BPMNShape id="as" bpmnElement="a" {shape_attrs}><dc:Bounds x="0" y="0" width="{width}" height="80"/><bpmndi:BPMNLabel labelStyle="s"/></bpmndi:BPMNShape><bpmndi:BPMNShape id="bs" bpmnElement="b"><dc:Bounds x="200" y="0" width="100" height="80"/></bpmndi:BPMNShape><bpmndi:BPMNEdge id="fe" bpmnElement="f" {edge_attrs}><di:waypoint x="100" y="40"/><di:waypoint x="200" y="40"/></bpmndi:BPMNEdge></bpmndi:BPMNPlane>{extra}</bpmndi:BPMNDiagram></bpmn:definitions>"##
    )
}

fn render(xml: &str) -> String {
    let defs = bpmnkit_bpmn::parse_bpmn(xml).unwrap();
    bpmn_to_svg(&defs, &RenderOptions::default().colors(ColorMode::Di))
        .unwrap()
        .markup
}

#[test]
fn di_colors_accept_only_colour_syntax() {
    let plain = render(&doc("", "", "x", "100", ""));
    for bad in [
        "red&quot;&gt;&lt;g id=&quot;added",
        "red;stroke:blue",
        "}text{fill:red",
        "url(#arr)",
    ] {
        for (s, e) in [
            (
                format!(r#"bioc:fill="{bad}" bioc:stroke="{bad}""#),
                String::new(),
            ),
            (
                format!(r#"color:background-color="{bad}" color:border-color="{bad}""#),
                String::new(),
            ),
            (String::new(), format!(r#"bioc:stroke="{bad}""#)),
        ] {
            assert_eq!(render(&doc(&s, &e, "x", "100", "")), plain, "{s} {e}");
        }
    }
    for good in [
        "#fff",
        "Red",
        "hsl(120deg 50% 50% / 50%)",
        "color(display-p3 1 0.5 0)",
        "var(--a, var(--b, rgb(0, 0, 0)))",
    ] {
        let svg = render(&doc(&format!(r#"bioc:fill="{good}""#), "", "x", "100", ""));
        assert!(svg.contains(good), "{good}");
    }
    let ok = render(&doc(
        r##"bioc:fill="rgb(1, 2, 3)" bioc:stroke="#0a0b0c""##,
        "",
        "x",
        "100",
        "",
    ));
    assert!(ok.contains("rgb(1, 2, 3)") && ok.contains("#0a0b0c"));
}

#[test]
fn long_labels_wrap_in_linear_time() {
    let xml = doc("", "", &"a ".repeat(100_000), "1000000000", "");
    let t = Instant::now();
    render(&xml);
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}

#[test]
fn overlong_font_name_is_ignored() {
    let font = "F".repeat(20_000);
    let style = format!(
        r#"<bpmndi:BPMNLabelStyle id="s"><dc:Font name="{font}" size="11"/></bpmndi:BPMNLabelStyle>"#
    );
    let svg = render(&doc("", "", &"a ".repeat(2_000), "1", &style));
    assert!(svg.len() < 2_000_000, "{} bytes", svg.len());
}
