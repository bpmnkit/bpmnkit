//! Whole-graph checks that need every node lowered first.

use std::collections::BTreeSet;

use super::diag::Diag;
use super::ir::{Node, NodeId, NodeKind};

/// Predecessors per node. A boundary event's own node is reached from its host, because the
/// token that takes that path started on the host.
fn predecessors(nodes: &[Node]) -> Vec<Vec<NodeId>> {
    let mut preds = vec![Vec::new(); nodes.len()];
    for n in nodes {
        for f in &n.out {
            preds[f.target.0 as usize].push(n.id);
        }
        for b in &n.boundaries {
            preds[b.node.0 as usize].push(n.id);
        }
    }
    preds
}

/// Fills `OrJoin.upstream`: every node from which a token can still reach the join, found by
/// walking backwards and stopping at the join itself (a loop through the join must not make
/// the join wait for its own token).
pub(super) fn classify_or_joins(nodes: &mut [Node]) {
    let preds = predecessors(nodes);
    for i in 0..nodes.len() {
        if !matches!(nodes[i].kind, NodeKind::OrJoin { .. }) {
            continue;
        }
        let join = NodeId(i as u32);
        let scope = nodes[i].scope;
        let mut seen: BTreeSet<NodeId> = BTreeSet::new();
        let mut stack: Vec<NodeId> = preds[i].clone();
        while let Some(n) = stack.pop() {
            if n == join || nodes[n.0 as usize].scope != scope || !seen.insert(n) {
                continue;
            }
            stack.extend(preds[n.0 as usize].iter().copied());
        }
        nodes[i].kind = NodeKind::OrJoin {
            upstream: seen.into_iter().collect(),
        };
    }
}

/// An event-based gateway races catch events only.
pub(super) fn check_event_gateways(nodes: &[Node], diags: &mut Vec<Diag>) {
    for n in nodes.iter().filter(|n| matches!(n.kind, NodeKind::EventGw)) {
        for f in &n.out {
            let t = &nodes[f.target.0 as usize];
            if !matches!(
                t.kind,
                NodeKind::CatchTimer(_) | NodeKind::CatchMessage { .. }
            ) {
                diags.push(Diag::invalid(
                    &n.bpmn_id,
                    format!("event-based gateway leads to {}, which is not a timer or message catch event", t.bpmn_id),
                ));
            }
        }
    }
}

/// Call activities may only call processes compiled from the same input.
pub(super) fn check_calls(nodes: &[Node], known: &BTreeSet<String>, diags: &mut Vec<Diag>) {
    for n in nodes {
        if let NodeKind::Call { process_id, .. } = &n.kind {
            if !known.contains(process_id) {
                diags.push(Diag::invalid(
                    &n.bpmn_id,
                    format!("called process {process_id:?} is not among the input files"),
                ));
            }
        }
    }
}
