#[macro_use]
mod common;

use std::sync::Arc;
use std::time::Duration;

use bpmnkit_process_rt::*;
use serde_json::json;
use tokio::sync::Barrier;

nodes!(Node {
    Start,
    A,
    B,
    A1,
    A2,
    AJ,
    P,
    Q,
    After,
    End
});

static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[
        JoinDef::Parallel { arity: 2 },
        JoinDef::Parallel { arity: 2 },
    ],
};

struct Par {
    start: &'static [Node],
    barrier: Arc<Barrier>,
}

impl Process for Par {
    type Node = Node;
    const ID: &'static str = "par";
    fn start(&self) -> &'static [Node] {
        self.start
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::Fork(&[Node::A, Node::B]),
            Node::A => {
                cx.set("a", json!(1));
                Step::Join(JoinId(0), Node::After)
            }
            Node::B => {
                cx.set("b", json!(2));
                Step::Join(JoinId(0), Node::After)
            }
            Node::P => {
                self.barrier.wait().await;
                cx.set("p", json!(true));
                Step::Join(JoinId(0), Node::After)
            }
            Node::Q => {
                self.barrier.wait().await;
                cx.set("q", json!(true));
                Step::Join(JoinId(0), Node::After)
            }
            Node::After => Step::To(Node::End),
            Node::End => Step::End,
            // The nested case: A forks again and its inner join feeds the outer one.
            Node::A1 | Node::A2 => Step::Join(JoinId(1), Node::AJ),
            Node::AJ => Step::Join(JoinId(0), Node::After),
        })
    }
}

fn par(start: &'static [Node]) -> Instance<Par> {
    Instance::new(
        Arc::new(Par {
            start,
            barrier: Arc::new(Barrier::new(2)),
        }),
        Vars::new(),
    )
}

#[tokio::test]
async fn fork_and_join_fire_once() {
    let mut i = par(&[Node::Start]);
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.trace(), ["Start", "A", "B", "After", "End"]);
    assert_eq!(*i.vars(), common::vars(json!({"a": 1, "b": 2})));
}

#[tokio::test]
async fn nested_forks_join_inside_out() {
    struct Nested(Par);
    impl Process for Nested {
        type Node = Node;
        const ID: &'static str = "nested";
        fn start(&self) -> &'static [Node] {
            &[Node::Start]
        }
        fn tables(&self) -> &'static Tables<Node> {
            &TABLES
        }
        async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
            match node {
                Node::A => Ok(Step::Fork(&[Node::A1, Node::A2])),
                // B reaches the outer join (0) like AJ does.
                other => self.0.step(other, cx).await,
            }
        }
    }
    let mut i = Instance::new(
        Arc::new(Nested(Par {
            start: &[],
            barrier: Arc::new(Barrier::new(2)),
        })),
        Vars::new(),
    );
    assert_eq!(i.run().await, Status::Completed);
    let t = i.trace();
    assert_eq!(t.iter().filter(|e| **e == "After").count(), 1);
    assert_eq!(t.iter().filter(|e| **e == "End").count(), 1);
    assert_eq!(t.iter().filter(|e| **e == "AJ").count(), 1);
}

#[tokio::test]
async fn branches_run_concurrently() {
    // Each branch waits for the other at a barrier: sequential execution would deadlock.
    let mut i = par(&[Node::P, Node::Q]);
    let status = tokio::time::timeout(Duration::from_secs(5), i.run())
        .await
        .expect("branches must run concurrently");
    assert_eq!(status, Status::Completed);
    assert_eq!(*i.vars(), common::vars(json!({"p": true, "q": true})));
    assert_eq!(i.trace().iter().filter(|e| **e == "After").count(), 1);
}
