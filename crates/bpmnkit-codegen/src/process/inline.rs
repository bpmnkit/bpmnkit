//! Call activities compile as the callee inlined into the caller's node set (design §8): the
//! callee's nodes, scopes and expressions are appended with shifted ids and the call node
//! becomes a sub-process node entering the callee's root scope.

use std::collections::BTreeSet;

use super::{
    Boundary, Diag, ExprId, Flow, IoMap, Mi, Node, NodeId, NodeKind, ProcessIr, Scope, ScopeId,
    StartKind, Timer,
};

/// Deepest chain of calls inlined. Expansion recurses once per level, on the caller's stack.
const MAX_CALL_DEPTH: usize = 64;

/// Largest inlined process (nodes, flows, scopes and expressions). Every call copies its callee,
/// so a short document whose processes each call the next one twice doubles per level.
const MAX_INLINED_SIZE: usize = 200_000;

fn size(p: &ProcessIr) -> usize {
    let flows: usize = p.nodes.iter().map(|n| n.out.len()).sum();
    p.nodes.len() + flows + p.scopes.len() + p.exprs.len()
}

/// The caller with every call activity inlined, plus the nodes of calls that do not propagate
/// child variables (their scope must keep new variables to itself).
pub(super) fn inline(
    all: &[ProcessIr],
    p: &ProcessIr,
) -> Result<(ProcessIr, BTreeSet<NodeId>), Vec<Diag>> {
    let mut stack = vec![p.id.clone()];
    expand(all, p, &mut stack)
}

fn expand(
    all: &[ProcessIr],
    p: &ProcessIr,
    stack: &mut Vec<String>,
) -> Result<(ProcessIr, BTreeSet<NodeId>), Vec<Diag>> {
    let mut out = p.clone();
    let mut isolated = BTreeSet::new();
    let mut total = size(p);
    for i in 0..p.nodes.len() {
        let NodeKind::Call {
            process_id,
            propagate_all_child,
            ..
        } = &p.nodes[i].kind
        else {
            continue;
        };
        let bpmn_id = &p.nodes[i].bpmn_id;
        let Some(callee) = all.iter().find(|c| &c.id == process_id) else {
            return Err(vec![Diag::invalid(
                bpmn_id,
                format!("called process {process_id:?} is not among the input files"),
            )]);
        };
        if stack.contains(process_id) {
            return Err(vec![Diag::unsupported(
                bpmn_id,
                format!("recursive call of {process_id:?}"),
            )]);
        }
        if stack.len() > MAX_CALL_DEPTH {
            return Err(vec![Diag::unsupported(
                bpmn_id,
                format!("calls nested deeper than {MAX_CALL_DEPTH} levels"),
            )]);
        }
        stack.push(process_id.clone());
        let (callee, callee_isolated) = expand(all, callee, stack)?;
        stack.pop();
        total += size(&callee);
        if total > MAX_INLINED_SIZE {
            return Err(vec![Diag::unsupported(
                bpmn_id,
                format!("inlined calls exceed {MAX_INLINED_SIZE} nodes, flows and expressions"),
            )]);
        }

        let shift = Shift {
            node: out.nodes.len() as u32,
            scope: out.scopes.len() as u32,
            expr: out.exprs.len() as u32,
        };
        let root = ScopeId(shift.scope);
        let none: Vec<_> = callee
            .start
            .iter()
            .filter(|s| s.kind == StartKind::None)
            .collect();
        let starts: Vec<NodeId> = if none.is_empty() {
            callee.start.iter().map(|s| shift.n(s.node)).collect()
        } else {
            none.iter().map(|s| shift.n(s.node)).collect()
        };
        for (k, sc) in callee.scopes.iter().enumerate() {
            out.scopes.push(Scope {
                id: shift.s(sc.id),
                parent: Some(sc.parent.map_or(p.nodes[i].scope, |x| shift.s(x))),
                owner: Some(sc.owner.map_or(NodeId(i as u32), |x| shift.n(x))),
                start: if k == 0 {
                    starts.clone()
                } else {
                    sc.start.iter().map(|x| shift.n(*x)).collect()
                },
            });
        }
        out.nodes.extend(callee.nodes.iter().map(|n| shift.node(n)));
        out.exprs.extend(callee.exprs.iter().cloned());
        out.messages.extend(callee.messages.iter().cloned());
        out.decisions.extend(callee.decisions.iter().cloned());
        isolated.extend(callee_isolated.iter().map(|n| shift.n(*n)));
        out.nodes[i].kind = NodeKind::SubProcess { scope: root };
        // The call's input mappings become locals of the callee's scope: a synthesized first
        // node there applies them and fans out to the callee's start events.
        if !out.nodes[i].input.is_empty() {
            let id = NodeId(out.nodes.len() as u32);
            let input = std::mem::take(&mut out.nodes[i].input);
            out.nodes.push(Node {
                id,
                bpmn_id: format!("{}#in", out.nodes[i].bpmn_id),
                name: None,
                scope: root,
                kind: NodeKind::Pass,
                out: starts
                    .iter()
                    .map(|t| Flow {
                        target: *t,
                        cond: None,
                        default: false,
                    })
                    .collect(),
                boundaries: Vec::new(),
                input,
                output: Vec::new(),
                mi: None,
            });
            out.scopes[root.0 as usize].start = vec![id];
        }
        if !propagate_all_child {
            isolated.insert(NodeId(i as u32));
        }
    }
    out.messages.sort();
    out.messages.dedup();
    out.decisions.sort();
    out.decisions.dedup();
    Ok((out, isolated))
}

struct Shift {
    node: u32,
    scope: u32,
    expr: u32,
}

impl Shift {
    fn n(&self, n: NodeId) -> NodeId {
        NodeId(n.0 + self.node)
    }
    fn s(&self, s: ScopeId) -> ScopeId {
        ScopeId(s.0 + self.scope)
    }
    fn e(&self, e: ExprId) -> ExprId {
        ExprId(e.0 + self.expr)
    }
    fn timer(&self, t: Timer) -> Timer {
        match t {
            Timer::Duration(e) => Timer::Duration(self.e(e)),
            Timer::Date(e) => Timer::Date(self.e(e)),
            Timer::Cycle(e) => Timer::Cycle(self.e(e)),
        }
    }
    fn io(&self, m: &IoMap) -> IoMap {
        IoMap {
            expr: self.e(m.expr),
            target: m.target.clone(),
        }
    }
    fn node(&self, n: &Node) -> Node {
        use super::BoundaryKind as B;
        let mut kind = n.kind.clone();
        match &mut kind {
            NodeKind::Script { expr, .. } => *expr = self.e(*expr),
            NodeKind::OrJoin { upstream } => {
                for u in upstream {
                    *u = self.n(*u);
                }
            }
            NodeKind::CatchTimer(t) => *t = self.timer(*t),
            NodeKind::CatchMessage { key, .. } => *key = key.map(|k| self.e(k)),
            NodeKind::SubProcess { scope } => *scope = self.s(*scope),
            _ => {}
        }
        Node {
            id: self.n(n.id),
            bpmn_id: n.bpmn_id.clone(),
            name: n.name.clone(),
            scope: self.s(n.scope),
            kind,
            out: n
                .out
                .iter()
                .map(|f| Flow {
                    target: self.n(f.target),
                    cond: f.cond.map(|c| self.e(c)),
                    default: f.default,
                })
                .collect(),
            boundaries: n
                .boundaries
                .iter()
                .map(|b| Boundary {
                    node: self.n(b.node),
                    kind: match &b.kind {
                        B::Timer(t) => B::Timer(self.timer(*t)),
                        B::Message { name, key } => B::Message {
                            name: name.clone(),
                            key: key.map(|k| self.e(k)),
                        },
                        B::Error { code } => B::Error { code: code.clone() },
                    },
                    interrupting: b.interrupting,
                })
                .collect(),
            input: n.input.iter().map(|m| self.io(m)).collect(),
            output: n.output.iter().map(|m| self.io(m)).collect(),
            mi: n.mi.as_ref().map(|m| Mi {
                sequential: m.sequential,
                input_collection: self.e(m.input_collection),
                input_element: m.input_element.clone(),
                output_collection: m.output_collection.clone(),
                output_element: m.output_element.map(|e| self.e(e)),
                completion: m.completion.map(|e| self.e(e)),
            }),
        }
    }
}
