#[macro_use]
mod common;

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bpmnkit_process_rt::*;
use common::vars;
use serde_json::json;
use tokio::time::Instant;

nodes!(Node { Start, After, End });

static DUR_EXPR: Expr = feel!(r#"duration("PT2M")"#);
static DATE_EXPR: Expr = feel!(r#"date and time("2099-01-01T00:00:00Z")"#);
static VAR_EXPR: Expr = feel!("delay");
static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[],
};

struct Timed(Timer);

impl Process for Timed {
    type Node = Node;
    const ID: &'static str = "timed";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::Wait(Wait::Timer(self.0), Node::After),
            Node::After => {
                cx.set("fired", json!(true));
                Step::To(Node::End)
            }
            Node::End => Step::End,
        })
    }
}

/// Runs a process with one timer wait; returns the status and the virtual time it took.
async fn run_timer(t: Timer, v: serde_json::Value) -> (Status, Duration, Instance<Timed>) {
    let mut i = Instance::new(Arc::new(Timed(t)), vars(v));
    let t0 = Instant::now();
    let s = i.run().await;
    (s, t0.elapsed(), i)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[tokio::test(start_paused = true)]
async fn duration_timer() {
    let (s, took, i) = run_timer(Timer::Duration(Arg::Lit("PT5M")), json!({})).await;
    assert_eq!(s, Status::Completed);
    assert_eq!(took, Duration::from_secs(300));
    assert_eq!(i.trace(), ["Start", "After", "End"]);
    assert_eq!(i.vars()["fired"], json!(true));

    let (_, took, _) = run_timer(Timer::Duration(Arg::Lit("P1DT1H30S")), json!({})).await;
    assert_eq!(took, Duration::from_secs(86_400 + 3_600 + 30));
}

#[tokio::test(start_paused = true)]
async fn date_timer_uses_wall_clock_base() {
    let target = 4_070_908_800u64; // 2099-01-01T00:00:00Z
    let (s, took, _) = run_timer(Timer::Date(Arg::Lit("2099-01-01T00:00:00Z")), json!({})).await;
    assert_eq!(s, Status::Completed);
    let expected = target - now_secs();
    assert!(
        took.as_secs().abs_diff(expected) <= 5,
        "{took:?} vs {expected}"
    );

    // Same instant written with an offset.
    let (_, took, _) = run_timer(
        Timer::Date(Arg::Lit("2099-01-01T01:00:00.000+01:00")),
        json!({}),
    )
    .await;
    assert!(took.as_secs().abs_diff(expected) <= 5);

    // A date in the past fires right away.
    let (s, took, _) = run_timer(Timer::Date(Arg::Lit("2000-01-01T00:00:00Z")), json!({})).await;
    assert_eq!((s, took), (Status::Completed, Duration::ZERO));
}

#[tokio::test(start_paused = true)]
async fn cycle_catch_fires_on_first_repetition() {
    let (s, took, i) = run_timer(Timer::Cycle(Arg::Lit("R3/PT10S")), json!({})).await;
    assert_eq!(s, Status::Completed);
    assert_eq!(took, Duration::from_secs(10));
    assert_eq!(i.trace(), ["Start", "After", "End"]);

    let (_, took, _) = run_timer(Timer::Cycle(Arg::Lit("R/PT30S")), json!({})).await;
    assert_eq!(took, Duration::from_secs(30));
}

#[tokio::test(start_paused = true)]
async fn feel_values_as_timer_args() {
    let (_, took, _) = run_timer(Timer::Duration(Arg::Expr(&DUR_EXPR)), json!({})).await;
    assert_eq!(took, Duration::from_secs(120));

    let (_, took, _) = run_timer(Timer::Date(Arg::Expr(&DATE_EXPR)), json!({})).await;
    assert!(took.as_secs().abs_diff(4_070_908_800 - now_secs()) <= 5);

    // A string variable read through FEEL.
    let (_, took, _) = run_timer(
        Timer::Duration(Arg::Expr(&VAR_EXPR)),
        json!({"delay": "PT7S"}),
    )
    .await;
    assert_eq!(took, Duration::from_secs(7));
}

#[tokio::test(start_paused = true)]
async fn invalid_timer_value_is_an_incident() {
    let (s, _, _) = run_timer(Timer::Duration(Arg::Lit("soon")), json!({})).await;
    assert!(matches!(s, Status::Failed(Fault::Incident(_))), "{s:?}");
    let (s, _, _) = run_timer(Timer::Duration(Arg::Expr(&VAR_EXPR)), json!({})).await;
    assert!(matches!(s, Status::Failed(Fault::Incident(_))), "{s:?}");
}

/// Values that come from variables can hold any number: out of range is an incident of the
/// instance, not a panic.
#[tokio::test(start_paused = true)]
async fn out_of_range_timers_are_incidents() {
    for (t, delay) in [
        (
            Timer::Duration(Arg::Expr(&VAR_EXPR)),
            "PT99999999999999999999999S",
        ),
        (
            Timer::Duration(Arg::Expr(&VAR_EXPR)),
            "PT18446744073709551000S",
        ),
        (Timer::Cycle(Arg::Expr(&VAR_EXPR)), "R3/P99999999999999999Y"),
        (
            Timer::Date(Arg::Expr(&VAR_EXPR)),
            "9223372036854775807-01-01T00:00:00Z",
        ),
        (
            Timer::Date(Arg::Expr(&VAR_EXPR)),
            "99999999999-01-01T00:00:00Z",
        ),
        (
            Timer::Date(Arg::Expr(&VAR_EXPR)),
            "2026-01-01T9223372036854775807:00:00Z",
        ),
        (Timer::Date(Arg::Expr(&VAR_EXPR)), "2026-01-01T00:00:infZ"),
        (Timer::Date(Arg::Expr(&VAR_EXPR)), "2026-01-01T00:00:NaNZ"),
        (
            Timer::Date(Arg::Expr(&VAR_EXPR)),
            "2026-01-01T00:00:00+9223372036854775807:00",
        ),
    ] {
        let run = tokio::spawn(run_timer(t, json!({ "delay": delay })));
        let (s, _, _) = run.await.unwrap_or_else(|e| panic!("{delay}: {e}"));
        assert!(matches!(s, Status::Failed(_)), "{delay}: {s:?}");
    }
}
