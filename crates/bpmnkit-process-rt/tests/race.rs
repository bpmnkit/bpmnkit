#[macro_use]
mod common;

use std::sync::Arc;
use std::time::Duration;

use bpmnkit_process_rt::*;
use common::vars;
use serde_json::json;
use tokio::time::Instant;

nodes!(Node {
    Start,
    Review,
    Gate,
    Timeout,
    Paid,
    After,
    End
});

static ORDER_ID: Expr = feel!("orderId");
static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[],
};

struct Gw {
    start: Node,
}

impl Process for Gw {
    type Node = Node;
    const ID: &'static str = "race";
    fn start(&self) -> &'static [Node] {
        match self.start {
            Node::Start => &[Node::Start],
            Node::Review => &[Node::Review],
            _ => &[Node::Gate],
        }
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, _: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            // Event gateway: timer against message.
            Node::Start => Step::Race(&[
                (
                    Wait::Timer(Timer::Duration(Arg::Lit("PT1H"))),
                    Node::Timeout,
                ),
                (
                    Wait::Message {
                        name: Arg::Lit("paid"),
                        key: None,
                    },
                    Node::Paid,
                ),
            ]),
            // Keyed message.
            Node::Gate => Step::Wait(
                Wait::Message {
                    name: Arg::Lit("paid"),
                    key: Some(Arg::Expr(&ORDER_ID)),
                },
                Node::Paid,
            ),
            Node::Review => Step::Race(&[
                (
                    Wait::UserTask {
                        name: "Review order",
                    },
                    Node::After,
                ),
                (
                    Wait::Timer(Timer::Duration(Arg::Lit("PT1H"))),
                    Node::Timeout,
                ),
            ]),
            Node::Timeout | Node::Paid | Node::After => Step::To(Node::End),
            Node::End => Step::End,
        })
    }
}

fn gw(start: Node, v: serde_json::Value) -> Instance<Gw> {
    Instance::new(Arc::new(Gw { start }), vars(v))
}

/// Lets `run` sit in its timer wait for a while, then drops it (it is cancel safe).
async fn run_for(i: &mut Instance<Gw>, d: Duration) -> Option<Status> {
    tokio::time::timeout(d, i.run()).await.ok()
}

#[tokio::test(start_paused = true)]
async fn message_beats_timer() {
    let mut i = gw(Node::Start, json!({}));
    assert_eq!(run_for(&mut i, Duration::from_secs(10)).await, None);
    assert!(i.correlate("paid", None, vars(json!({"amount": 5}))));
    let t0 = Instant::now();
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(
        t0.elapsed(),
        Duration::ZERO,
        "the losing timer must be gone"
    );
    assert_eq!(i.trace(), ["Start", "Paid", "End"]);
    assert_eq!(i.vars()["amount"], json!(5));
}

#[tokio::test(start_paused = true)]
async fn timer_beats_message() {
    let mut i = gw(Node::Start, json!({}));
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.trace(), ["Start", "Timeout", "End"]);
    assert!(
        !i.correlate("paid", None, Vars::new()),
        "subscription was dropped"
    );
}

#[tokio::test]
async fn correlation_key_and_name_must_match() {
    let mut i = gw(Node::Gate, json!({"orderId": 42}));
    assert_eq!(i.run().await, Status::Waiting);
    assert!(!i.correlate("other", Some("42"), Vars::new()));
    assert!(!i.correlate("paid", Some("43"), Vars::new()));
    assert!(!i.correlate("paid", None, Vars::new()));
    assert!(i.correlate("paid", Some("42"), vars(json!({"ok": true}))));
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.trace(), ["Gate", "Paid", "End"]);
    assert_eq!(i.vars()["ok"], json!(true));
    assert!(
        !i.correlate("paid", Some("42"), Vars::new()),
        "no buffering, no double delivery"
    );
}

#[tokio::test(start_paused = true)]
async fn user_task_waits_and_completes() {
    let mut i = gw(Node::Review, json!({"order": 7}));
    assert_eq!(run_for(&mut i, Duration::from_secs(10)).await, None);
    let tasks = i.tasks();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].element_id, "Review");
    assert_eq!(tasks[0].name, "Review order");
    assert_eq!(tasks[0].vars["order"], json!(7));

    assert!(!i.complete_task(tasks[0].id + 100, Vars::new()));
    assert!(i.complete_task(tasks[0].id, vars(json!({"approved": true}))));
    assert!(!i.complete_task(tasks[0].id, Vars::new()));
    assert!(i.tasks().is_empty());

    let t0 = Instant::now();
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(t0.elapsed(), Duration::ZERO);
    assert_eq!(i.trace(), ["Review", "After", "End"]);
    assert_eq!(i.vars()["approved"], json!(true));
}

#[tokio::test]
async fn user_task_alone_reports_waiting() {
    struct Only;
    impl Process for Only {
        type Node = Node;
        const ID: &'static str = "only";
        fn start(&self) -> &'static [Node] {
            &[Node::Review]
        }
        fn tables(&self) -> &'static Tables<Node> {
            &TABLES
        }
        async fn step(&self, node: Node, _: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
            Ok(match node {
                Node::Review => Step::Wait(Wait::UserTask { name: "Do it" }, Node::End),
                _ => Step::End,
            })
        }
    }
    let mut i = Instance::new(Arc::new(Only), Vars::new());
    assert_eq!(i.run().await, Status::Waiting);
    assert_eq!(i.run().await, Status::Waiting);
    let id = i.tasks()[0].id;
    assert!(i.complete_task(id, Vars::new()));
    assert_eq!(i.run().await, Status::Completed);
}
