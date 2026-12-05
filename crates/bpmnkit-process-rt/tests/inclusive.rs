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
    Fork,
    A,
    B,
    BWait,
    BDone,
    C,
    Y,
    Y2,
    Y3,
    Join,
    After,
    End
});

static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[JoinDef::Inclusive {
        upstream: &[
            Node::A,
            Node::B,
            Node::BWait,
            Node::BDone,
            Node::C,
            Node::Y,
            Node::Y2,
            Node::Y3,
        ],
    }],
};

/// Start -> inclusive fork over `take` -> branches A, B (timer), C, Y (a loop) -> inclusive join.
struct Incl {
    take: &'static [Node],
    /// B waits on a user task instead of a timer.
    b_user_task: bool,
}

impl Process for Incl {
    type Node = Node;
    const ID: &'static str = "incl";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        let join = Step::Join(JoinId(0), Node::After);
        Ok(match node {
            Node::Start => Step::To(Node::Fork),
            Node::Fork => Step::ForkDyn(self.take.to_vec()),
            Node::A | Node::C | Node::BDone | Node::Y3 => join,
            Node::B if self.b_user_task => Step::Wait(Wait::UserTask { name: "b" }, Node::BDone),
            Node::B => Step::Wait(Wait::Timer(Timer::Duration(Arg::Lit("PT5S"))), Node::BDone),
            Node::Y => {
                let n = cx.get("n").and_then(|v| v.as_i64()).unwrap_or(0);
                if n < 2 {
                    cx.set("n", json!(n + 1));
                    Step::To(Node::Y2)
                } else {
                    Step::To(Node::Y3)
                }
            }
            Node::Y2 => Step::To(Node::Y),
            Node::After => {
                let n = cx.get("fired").and_then(|v| v.as_i64()).unwrap_or(0);
                cx.set("fired", json!(n + 1));
                Step::To(Node::End)
            }
            _ => Step::End,
        })
    }
}

fn count(i: &Instance<Incl>, id: &str) -> usize {
    i.trace().iter().filter(|e| **e == id).count()
}

#[tokio::test(start_paused = true)]
async fn two_of_three_branches_fire_the_join_once() {
    let mut i = Instance::new(
        Arc::new(Incl {
            take: &[Node::A, Node::C],
            b_user_task: false,
        }),
        vars(json!({})),
    );
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(count(&i, "After"), 1);
    assert_eq!(i.vars()["fired"], json!(1));
}

#[tokio::test(start_paused = true)]
async fn the_join_waits_for_the_slower_branch() {
    let mut i = Instance::new(
        Arc::new(Incl {
            take: &[Node::A, Node::B],
            b_user_task: false,
        }),
        vars(json!({})),
    );
    let t0 = Instant::now();
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(t0.elapsed(), Duration::from_secs(5));
    assert_eq!(count(&i, "After"), 1);
    // A arrived first but After only ran once B was through.
    let after = i.trace().iter().position(|e| *e == "After").unwrap();
    let b_done = i.trace().iter().position(|e| *e == "BDone").unwrap();
    assert!(b_done < after);
}

#[tokio::test(start_paused = true)]
async fn a_single_active_branch_fires_immediately() {
    let mut i = Instance::new(
        Arc::new(Incl {
            take: &[Node::C],
            b_user_task: false,
        }),
        vars(json!({})),
    );
    let t0 = Instant::now();
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(t0.elapsed(), Duration::ZERO);
    assert_eq!(i.trace(), ["Start", "Fork", "C", "After", "End"]);
}

#[tokio::test(start_paused = true)]
async fn a_branch_waiting_on_a_user_task_holds_the_join() {
    let mut i = Instance::new(
        Arc::new(Incl {
            take: &[Node::A, Node::B],
            b_user_task: true,
        }),
        vars(json!({})),
    );
    assert_eq!(i.run().await, Status::Waiting);
    assert_eq!(count(&i, "After"), 0);
    let id = i.tasks()[0].id;
    assert!(i.complete_task(id, vars(json!({}))));
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(count(&i, "After"), 1);
}

#[tokio::test(start_paused = true)]
async fn a_loop_upstream_of_the_join_delays_it_until_the_loop_is_left() {
    let mut i = Instance::new(
        Arc::new(Incl {
            take: &[Node::A, Node::Y],
            b_user_task: false,
        }),
        vars(json!({})),
    );
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.vars()["n"], json!(2));
    assert_eq!(count(&i, "After"), 1);
    assert_eq!(count(&i, "Y"), 3);
    let after = i.trace().iter().position(|e| *e == "After").unwrap();
    let y3 = i.trace().iter().position(|e| *e == "Y3").unwrap();
    assert!(y3 < after);
}
