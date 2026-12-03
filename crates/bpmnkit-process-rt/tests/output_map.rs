//! Output mappings of nodes the runtime completes itself, and call-activity isolation.
#[macro_use]
mod common;

use std::sync::Arc;

use bpmnkit_process_rt::io::Mapping;
use bpmnkit_process_rt::*;
use common::vars;
use serde_json::json;

nodes!(Node {
    Ask,
    Sub,
    Inner,
    End,
});

static DOUBLE: Expr = feel!("n * 2");
static COPY: Expr = feel!("secret");
static MAP_ASK: [(&str, Arg); 1] = [("doubled", Arg::Expr(&DOUBLE))];
static MAP_SUB: [(&str, Arg); 1] = [("got", Arg::Expr(&COPY))];
static SCOPES: [ScopeDef<Node>; 2] = [
    ScopeDef { start: &[] },
    ScopeDef {
        start: &[Node::Inner],
    },
];
static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &SCOPES,
    boundaries: &[],
    joins: &[],
};

struct P {
    start: Node,
}

impl Process for P {
    type Node = Node;
    const ID: &'static str = "om";
    fn start(&self) -> &'static [Node] {
        match self.start {
            Node::Ask => &[Node::Ask],
            _ => &[Node::Sub],
        }
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Ask => Step::Wait(
                Wait::Message {
                    name: Arg::Lit("m"),
                    key: None,
                },
                Node::End,
            ),
            Node::Sub => Step::Enter(ScopeId(1), Node::End),
            Node::Inner => {
                cx.set("secret", json!(7));
                Step::End
            }
            Node::End => Step::End,
        })
    }
    fn output_map(&self, node: Node) -> Option<Mapping> {
        match node {
            Node::Ask => Some(&MAP_ASK),
            Node::Sub => Some(&MAP_SUB),
            _ => None,
        }
    }
    fn isolated(&self, node: Node) -> bool {
        node == Node::Sub
    }
}

#[tokio::test]
async fn wait_completion_is_mapped() {
    let mut i = Instance::new(Arc::new(P { start: Node::Ask }), Vars::new());
    assert_eq!(i.run().await, Status::Waiting);
    assert!(i.correlate("m", None, vars(json!({"n": 4, "ignored": 1}))));
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.vars(), &vars(json!({"doubled": 8})));
}

#[tokio::test]
async fn isolated_scope_keeps_new_variables_unless_mapped() {
    let mut i = Instance::new(Arc::new(P { start: Node::Sub }), Vars::new());
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.vars(), &vars(json!({"got": 7})));
}
