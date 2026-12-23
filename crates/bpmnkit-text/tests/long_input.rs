//! Twin of `packages/core/tests/long-input.test.ts`: sizes at which work that grows with
//! the square of the input runs past the time bound, in a debug build too.

use std::time::Instant;

use bpmnkit_text::process_text::{parse_process_text, ProcessTextResult, ProcessTextStream};

fn many(count: usize, piece: impl Fn(usize) -> String, separator: &str) -> String {
    (0..count).map(piece).collect::<Vec<_>>().join(separator)
}

fn parsed(text: &str) -> ProcessTextResult {
    let start = Instant::now();
    let result = parse_process_text(text);
    let took = start.elapsed();
    assert!(took.as_secs() < 20, "{took:?} for {} bytes", text.len());
    result
}

fn fixes(result: &ProcessTextResult, starts: &str) -> usize {
    result
        .fixes
        .iter()
        .filter(|f| f.starts_with(starts))
        .count()
}

#[test]
fn many_gateway_lines() {
    parsed(&many(6_000, |i| format!("g{i}[xor Q]"), "\n"));
    let chain = many(
        6_000,
        |i| format!("g{i}[xor Q] >(yes) a{i}[task A] > g{}[xor Q]", i + 1),
        "\n",
    );
    parsed(&format!("s[start] > g0[xor Q]\n{chain}"));
}

#[test]
fn nodes_that_no_line_connects() {
    let result = parsed(&many(8_000, |i| format!("a{i}[task A]"), "\n"));
    assert_eq!(fixes(&result, "connected"), 7_999);
}

#[test]
fn loops_without_an_exit() {
    let loops = many(3_000, |i| format!("z > x{i}[xor Q] > y{i} > x{i}"), "\n");
    let result = parsed(&format!("s[start] > z[and]\n{loops}"));
    assert_eq!(fixes(&result, "added an exit"), 3_000);
}

#[test]
fn a_long_loop_with_no_decision() {
    let chain = many(40_000, |i| format!("a{i}"), " > ");
    let result = parsed(&format!("s[start] > {chain} > a0"));
    assert!(result
        .problems
        .iter()
        .any(|p| p.message.ends_with("loops with no way out; left out")));
}

#[test]
fn rows_between_and_gateways() {
    let rows = many(
        3_000,
        |i| format!("f{i}[and] > p{i}[task P] > q{i}[task Q] > j{i}[and]"),
        " > ",
    );
    let result = parsed(&format!("s[start] > {rows}"));
    assert_eq!(fixes(&result, "ran "), 3_000);
}

#[test]
fn a_lane_that_reaches_the_other_nodes_one_by_one() {
    let lines: Vec<String> = (0..5_000).map(|i| format!("a{i} > a{}", i + 1)).collect();
    let back: Vec<String> = lines.iter().rev().cloned().collect();
    for text in [
        format!("lane l: a0\n{}", back.join("\n")),
        format!("lane l: a5000\n{}", lines.join("\n")),
    ] {
        let result = parsed(&text);
        let process = &result.diagram.processes[0];
        let members = process.lanes.as_ref().and_then(|l| l[0].members.as_ref());
        assert_eq!(members.map(Vec::len), Some(process.elements.len()));
    }
}

#[test]
fn a_lane_that_lists_many_nodes() {
    let ids = many(10_000, |i| format!("a{i}"), " ");
    let nodes = many(10_000, |i| format!("a{i}[task A]"), "\n");
    parsed(&format!("lane l: {ids}\nlane m: {ids}\n{nodes}"));
}

#[test]
fn flows_led_past_a_boundary_event_stop_at_a_limit() {
    let mut lines = vec![
        "# T".to_owned(),
        "start > a[user A]".to_owned(),
        "b[boundary:timer B | on=a after=PT1H]".to_owned(),
    ];
    for i in 0..2_000 {
        lines.push(format!("t{i}[user T] > b"));
        lines.push(format!("b > u{i}[user U]"));
    }
    let result = parsed(&lines.join("\n"));
    assert!(result.problems.iter().any(|p| p
        .message
        .starts_with("more than 10000 flows are led past boundary events; flow t5 > b")));
}

#[test]
fn long_runs_of_whitespace() {
    let gap = " ".repeat(300_000);
    for text in [
        format!("a >{gap}?"),
        format!("a > end x{gap}y"),
        format!("a[task x{gap}y"),
        format!("a[task x{gap}y]"),
        format!("a[task A | in.x=1{gap}y]"),
        format!("lane a{gap}?"),
        format!("a[service A]\nwith a: slack | x=1{gap}?"),
    ] {
        assert_eq!(parsed(&text).diagram.processes.len(), 1);
    }
}

#[test]
fn brackets_that_are_never_closed() {
    for open in ["x", "\"x"] {
        let text = many(40_000, |i| format!(" > a{i}[{open}"), "");
        assert!(!parsed(&format!("s[start]{text}")).problems.is_empty());
    }
}

#[test]
fn one_id_declared_many_times_on_a_line() {
    let text = many(20_000, |i| format!(" > a[task T{i}]"), "");
    let result = parsed(&format!("s[start]{text}"));
    assert!(result.problems.len() >= 19_999);
}

#[test]
fn a_path_carried_over_many_lines() {
    parsed(&many(100_000, |_| "a>".to_owned(), "\n"));
}

#[test]
fn many_numbers_for_ids() {
    let numbers = many(60_000, |i| i.to_string(), " > ");
    let result = parsed(&format!("{numbers} > last[task Last]"));
    assert!(result.problems.len() >= 60_000);
}

#[test]
fn many_mappings_on_one_node() {
    let attrs = many(15_000, |i| format!("in.x{i}=1 out.y{i}=1"), " ");
    let result = parsed(&format!("a[service A | {attrs}]"));
    let element = result.diagram.processes[0]
        .elements
        .iter()
        .find(|e| e.id == "a")
        .expect("a");
    assert_eq!(element.inputs.as_ref().map(|r| r.len()), Some(15_000));
    assert_eq!(element.outputs.as_ref().map(|r| r.len()), Some(15_000));
}

#[test]
fn a_stream_chunk_of_many_lines() {
    let chunk = "// note\n".repeat(200_000);
    let start = Instant::now();
    let pushed = ProcessTextStream::new().push(&chunk).expect("push");
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    assert!(pushed.is_none());
}
