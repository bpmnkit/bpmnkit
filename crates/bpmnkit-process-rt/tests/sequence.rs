#[macro_use]
mod common;

use std::sync::Arc;

use bpmnkit_process_rt::*;
use common::vars;
use serde_json::json;

nodes!(Node {
    A,
    B,
    C,
    Gw,
    Big,
    Small,
    Init,
    Check,
    Inc,
    Done,
    Sub,
    SubA,
    SubEnd,
    After,
    TA,
    TB,
    End,
});

static IS_BIG: Expr = feel!("x > 10");
static LT3: Expr = feel!("n < 3");
static PLUS1: Expr = feel!("n + 1");
static SUM: Expr = feel!("a + b");

static SCOPES: [ScopeDef<Node>; 3] = [
    ScopeDef { start: &[] },
    ScopeDef {
        start: &[Node::SubA],
    },
    ScopeDef {
        start: &[Node::TA, Node::TB],
    },
];
static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &SCOPES,
    boundaries: &[],
    joins: &[],
};

struct Seq {
    start: &'static [Node],
}

impl Process for Seq {
    type Node = Node;
    const ID: &'static str = "seq";
    fn start(&self) -> &'static [Node] {
        self.start
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::A => {
                cx.set("a", json!(1));
                Step::To(Node::B)
            }
            Node::B => {
                cx.merge(vars(json!({"b": 2, "c": 3})));
                Step::To(Node::C)
            }
            Node::C => {
                let sum = cx.eval(&SUM);
                cx.set("sum", sum);
                Step::To(Node::End)
            }
            Node::Gw => {
                if cx.test(&IS_BIG) {
                    Step::To(Node::Big)
                } else {
                    Step::To(Node::Small)
                }
            }
            Node::Init => {
                cx.set("n", json!(0));
                Step::To(Node::Check)
            }
            Node::Check => {
                if cx.test(&LT3) {
                    Step::To(Node::Inc)
                } else {
                    Step::To(Node::Done)
                }
            }
            Node::Inc => {
                let n = cx.eval(&PLUS1);
                cx.set("n", n);
                Step::To(Node::Check)
            }
            Node::Sub => Step::Enter(ScopeId(1), Node::After),
            Node::SubA => {
                // The child reads its own shadow, the parent keeps the outer value.
                cx.set_local("x", json!("inner"));
                let seen = cx.get("x").cloned().unwrap();
                cx.set("seen", seen);
                cx.set("y", json!(2));
                cx.set("z", json!("updated"));
                Step::To(Node::SubEnd)
            }
            Node::TA => Step::Terminate,
            Node::TB => Step::Wait(Wait::UserTask { name: "never" }, Node::End),
            Node::Big | Node::Small | Node::Done | Node::SubEnd | Node::After | Node::End => {
                Step::End
            }
        })
    }
}

fn instance(start: &'static [Node], v: serde_json::Value) -> Instance<Seq> {
    Instance::new(Arc::new(Seq { start }), vars(v))
}

#[tokio::test]
async fn sequence_with_variable_writes() {
    let mut i = instance(&[Node::A], json!({}));
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.trace(), ["A", "B", "C", "End"]);
    assert_eq!(*i.vars(), vars(json!({"a": 1, "b": 2, "c": 3, "sum": 3})));
}

#[tokio::test]
async fn exclusive_gateway_takes_condition_or_default() {
    let mut i = instance(&[Node::Gw], json!({"x": 20}));
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.trace(), ["Gw", "Big"]);

    let mut i = instance(&[Node::Gw], json!({"x": 1}));
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.trace(), ["Gw", "Small"]);
}

#[tokio::test]
async fn loop_counts_to_three() {
    let mut i = instance(&[Node::Init], json!({}));
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(
        i.trace(),
        ["Init", "Check", "Inc", "Check", "Inc", "Check", "Inc", "Check", "Done"]
    );
    assert_eq!(i.vars()["n"], json!(3));
}

#[tokio::test]
async fn sub_process_shadows_locals_and_propagates_writes() {
    let mut i = instance(&[Node::Sub], json!({"x": "outer", "z": "initial"}));
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.trace(), ["Sub", "SubA", "SubEnd", "After"]);
    assert_eq!(
        *i.vars(),
        vars(json!({"x": "outer", "z": "updated", "seen": "inner", "y": 2}))
    );
}

#[tokio::test]
async fn terminate_in_sub_process_only_ends_that_scope() {
    // Scope 2 holds a terminating token and a waiting one; the parent continues afterwards.
    static ENTER: [Node; 1] = [Node::Sub];
    struct Outer;
    impl Process for Outer {
        type Node = Node;
        const ID: &'static str = "outer";
        fn start(&self) -> &'static [Node] {
            &ENTER
        }
        fn tables(&self) -> &'static Tables<Node> {
            &TABLES
        }
        async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
            match node {
                Node::Sub => Ok(Step::Enter(ScopeId(2), Node::After)),
                other => Seq { start: &[] }.step(other, cx).await,
            }
        }
    }
    let mut i = Instance::new(Arc::new(Outer), Vars::new());
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.trace(), ["Sub", "TA", "TB", "After"]);
    assert!(i.tasks().is_empty());
}

#[tokio::test]
async fn terminate_in_root_ends_everything() {
    struct Forky;
    impl Process for Forky {
        type Node = Node;
        const ID: &'static str = "forky";
        fn start(&self) -> &'static [Node] {
            &[Node::TA, Node::TB]
        }
        fn tables(&self) -> &'static Tables<Node> {
            &TABLES
        }
        async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
            Seq { start: &[] }.step(node, cx).await
        }
    }
    let mut i = Instance::new(Arc::new(Forky), Vars::new());
    assert_eq!(i.run().await, Status::Terminated);
    assert_eq!(i.trace(), ["TA", "TB"]);
    assert!(i.tasks().is_empty());
    // Terminated stays terminated.
    assert_eq!(i.run().await, Status::Terminated);
}

#[tokio::test]
async fn step_fault_fails_the_instance() {
    struct Bad;
    impl Process for Bad {
        type Node = Node;
        const ID: &'static str = "bad";
        fn start(&self) -> &'static [Node] {
            &[Node::A]
        }
        fn tables(&self) -> &'static Tables<Node> {
            &TABLES
        }
        async fn step(&self, _: Node, _: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
            Err(Fault::Incident("boom".into()))
        }
    }
    let mut i = Instance::new(Arc::new(Bad), Vars::new());
    assert_eq!(
        i.run().await,
        Status::Failed(Fault::Incident("boom".into()))
    );
}
