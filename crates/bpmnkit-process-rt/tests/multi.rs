#[macro_use]
mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bpmnkit_process_rt::*;
use common::vars;
use serde_json::json;
use tokio::time::{sleep, Instant};

nodes!(Node {
    Start,
    Mi,
    Body,
    Done,
    Escalate,
    End
});

static OUT: Expr = feel!("item * 10 + loopCounter");
static AFTER_TWO: Expr = feel!("nrOfCompletedInstances >= 2");
static AFTER_FIRST: Expr =
    feel!("nrOfInstances = 3 and nrOfCompletedInstances >= 1 and nrOfActiveInstances < 3");
static ACTIVITY_VAR: Expr = feel!("stopAfter = nrOfCompletedInstances");

static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[
        ScopeDef { start: &[] },
        ScopeDef {
            start: &[Node::Body],
        },
    ],
    boundaries: &[],
    joins: &[],
};

static T_BOUNDARY: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[
        ScopeDef { start: &[] },
        ScopeDef {
            start: &[Node::Body],
        },
    ],
    boundaries: &[Boundary {
        attached_to: Node::Mi,
        trigger: Trigger::Timer(Timer::Duration(Arg::Lit("PT1S"))),
        interrupting: true,
        target: Node::Escalate,
    }],
    joins: &[],
};

struct Mi {
    sequential: bool,
    completion: Option<&'static Expr>,
    tables: &'static Tables<Node>,
    active: AtomicUsize,
    peak: AtomicUsize,
}

impl Mi {
    fn new(sequential: bool, completion: Option<&'static Expr>) -> Arc<Self> {
        Arc::new(Mi {
            sequential,
            completion,
            tables: &TABLES,
            active: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        })
    }
}

impl Process for Mi {
    type Node = Node;
    const ID: &'static str = "mi";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        self.tables
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Mi),
            Node::Mi => {
                let items = cx.get("items").and_then(|v| v.as_array()).cloned();
                Step::Multi(MultiSpec {
                    body: ScopeId(1),
                    items: items.unwrap_or_default(),
                    sequential: self.sequential,
                    element: Some("item"),
                    output: Some(MultiOutput {
                        collection: "results",
                        element: &OUT,
                    }),
                    completion: self.completion,
                    next: Node::Done,
                })
            }
            Node::Body => {
                let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
                self.peak.fetch_max(now, Ordering::SeqCst);
                let secs = cx.get("item").and_then(|v| v.as_u64()).unwrap_or(0);
                sleep(Duration::from_secs(secs)).await;
                self.active.fetch_sub(1, Ordering::SeqCst);
                Step::End
            }
            Node::Done | Node::Escalate => Step::To(Node::End),
            Node::End => Step::End,
        })
    }
}

async fn run(p: &Arc<Mi>, items: serde_json::Value) -> (Status, Duration, Instance<Mi>) {
    let mut i = Instance::new(
        Arc::clone(p),
        vars(json!({ "items": items, "stopAfter": 1 })),
    );
    let t0 = Instant::now();
    let s = i.run().await;
    (s, t0.elapsed(), i)
}

fn bodies(i: &Instance<Mi>) -> usize {
    i.trace().iter().filter(|e| **e == "Body").count()
}

#[tokio::test(start_paused = true)]
async fn parallel_instances_run_concurrently_and_collect_in_input_order() {
    let p = Mi::new(false, None);
    let (s, took, i) = run(&p, json!([3, 1, 2])).await;
    assert_eq!(s, Status::Completed);
    assert_eq!(took, Duration::from_secs(3));
    assert_eq!(p.peak.load(Ordering::SeqCst), 3);
    // `item * 10 + loopCounter`: both locals are visible when the output is evaluated.
    assert_eq!(i.vars()["results"], json!([31, 12, 23]));
    assert_eq!(bodies(&i), 3);
    assert_eq!(i.trace().last(), Some(&"End"));
    assert!(i.trace().contains(&"Done"));
    // The locals do not leak into the activity's scope.
    assert_eq!(i.vars().get("item"), None);
    assert_eq!(i.vars().get("loopCounter"), None);
}

#[tokio::test(start_paused = true)]
async fn sequential_instances_run_one_at_a_time() {
    let p = Mi::new(true, None);
    let (s, took, i) = run(&p, json!([3, 1, 2])).await;
    assert_eq!(s, Status::Completed);
    assert_eq!(took, Duration::from_secs(6));
    assert_eq!(p.peak.load(Ordering::SeqCst), 1);
    assert_eq!(i.vars()["results"], json!([31, 12, 23]));
}

#[tokio::test(start_paused = true)]
async fn completion_condition_cancels_the_remaining_parallel_instances() {
    let p = Mi::new(false, Some(&AFTER_TWO));
    let (s, took, i) = run(&p, json!([3, 1, 2])).await;
    assert_eq!(s, Status::Completed);
    assert_eq!(took, Duration::from_secs(2));
    // The cancelled instance has no result.
    assert_eq!(i.vars()["results"], json!([null, 12, 23]));
    assert!(i.trace().contains(&"Done"));
}

#[tokio::test(start_paused = true)]
async fn completion_condition_sees_the_instance_counters() {
    let p = Mi::new(false, Some(&AFTER_FIRST));
    let (_, took, i) = run(&p, json!([1, 2, 3])).await;
    assert_eq!(took, Duration::from_secs(1));
    assert_eq!(i.vars()["results"], json!([11, null, null]));
}

#[tokio::test(start_paused = true)]
async fn completion_stops_a_sequential_run_early() {
    let p = Mi::new(true, Some(&AFTER_TWO));
    let (s, took, i) = run(&p, json!([1, 1, 1])).await;
    assert_eq!(s, Status::Completed);
    assert_eq!(took, Duration::from_secs(2));
    assert_eq!(bodies(&i), 2);
    assert_eq!(i.vars()["results"], json!([11, 12, null]));
}

#[tokio::test(start_paused = true)]
async fn completion_condition_reads_the_activitys_scope() {
    let p = Mi::new(true, Some(&ACTIVITY_VAR));
    let (_, _, i) = run(&p, json!([1, 1, 1])).await;
    assert_eq!(bodies(&i), 1);
}

#[tokio::test(start_paused = true)]
async fn empty_collection_continues_immediately() {
    for sequential in [false, true] {
        let p = Mi::new(sequential, None);
        let (s, took, i) = run(&p, json!([])).await;
        assert_eq!(s, Status::Completed);
        assert_eq!(took, Duration::ZERO);
        assert_eq!(i.trace(), ["Start", "Mi", "Done", "End"]);
        assert_eq!(i.vars()["results"], json!([]));
    }
}

#[tokio::test(start_paused = true)]
async fn boundary_on_a_multi_instance_activity_cancels_all_instances() {
    let p = Arc::new(Mi {
        sequential: false,
        completion: None,
        tables: &T_BOUNDARY,
        active: AtomicUsize::new(0),
        peak: AtomicUsize::new(0),
    });
    let (s, took, i) = run(&p, json!([10, 20, 30])).await;
    assert_eq!(s, Status::Completed);
    assert_eq!(took, Duration::from_secs(1));
    assert_eq!(i.trace().last(), Some(&"End"));
    assert!(i.trace().contains(&"Escalate"));
    assert!(!i.trace().contains(&"Done"));
    assert_eq!(i.vars().get("results"), None);
}
