//! Port of `bpmn/flow-edges.ts`: the edges of a graph that is still being edited, kept by
//! both ends.
//!
//! The rules that complete a diagram ask what leads into or out of a node once per node,
//! and change edges as they go. Filtering one list for each question costs nodes × edges;
//! this answers from the node's own edges. Every answer is in the order the edges were
//! added, whatever was moved or removed since.
//!
//! Where TS compares edges by identity, an edge here is named by a handle that stays valid
//! until it is removed.

use std::collections::{BTreeSet, HashMap};
use std::ops::{Index, IndexMut};

use super::tokens::Edge;

/// Edges of one node, as `(position, handle)` so that they list in order.
type Ends = HashMap<String, BTreeSet<(i64, usize)>>;

#[derive(Debug, Default)]
pub(crate) struct FlowEdges {
    slots: Vec<Edge>,
    /// Position of each handle's edge; `None` once removed.
    position: Vec<Option<i64>>,
    order: BTreeSet<(i64, usize)>,
    next: i64,
    by_source: Ends,
    by_target: Ends,
}

fn take(index: &mut Ends, id: &str, key: (i64, usize)) {
    if let Some(set) = index.get_mut(id) {
        set.remove(&key);
    }
}

fn handles(index: &Ends, id: &str) -> Vec<usize> {
    index
        .get(id)
        .map(|set| set.iter().map(|&(_, e)| e).collect())
        .unwrap_or_default()
}

impl FlowEdges {
    /// The handles of all edges, in order.
    pub fn ids(&self) -> Vec<usize> {
        self.order.iter().map(|&(_, e)| e).collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Edge> {
        self.order.iter().map(|&(_, e)| &self.slots[e])
    }

    /// The edges that leave `id`; a copy, so they can be moved while iterating.
    pub fn out_of(&self, id: &str) -> Vec<usize> {
        handles(&self.by_source, id)
    }

    /// The edges that lead to `id`; a copy, as [`Self::out_of`] is.
    pub fn in_to(&self, id: &str) -> Vec<usize> {
        handles(&self.by_target, id)
    }

    pub fn out_count(&self, id: &str) -> usize {
        self.by_source.get(id).map_or(0, BTreeSet::len)
    }

    pub fn in_count(&self, id: &str) -> usize {
        self.by_target.get(id).map_or(0, BTreeSet::len)
    }

    pub fn add(&mut self, edge: Edge) {
        let at = self.next;
        self.next += 1;
        self.insert(edge, at);
    }

    /// Adds an edge before all others.
    pub fn add_first(&mut self, edge: Edge) {
        let at = self.order.first().map_or(0, |&(at, _)| at) - 1;
        self.insert(edge, at);
    }

    fn insert(&mut self, edge: Edge, at: i64) {
        let key = (at, self.slots.len());
        self.by_source
            .entry(edge.from.clone())
            .or_default()
            .insert(key);
        self.by_target
            .entry(edge.to.clone())
            .or_default()
            .insert(key);
        self.order.insert(key);
        self.position.push(Some(at));
        self.slots.push(edge);
    }

    pub fn delete(&mut self, e: usize) {
        let Some(at) = self.position[e].take() else {
            return;
        };
        self.order.remove(&(at, e));
        take(&mut self.by_source, &self.slots[e].from, (at, e));
        take(&mut self.by_target, &self.slots[e].to, (at, e));
    }

    /// Makes `e` leave `from` instead, keeping its place in the order.
    pub fn set_source(&mut self, e: usize, from: &str) {
        let Some(at) = self.position[e] else { return };
        take(&mut self.by_source, &self.slots[e].from, (at, e));
        from.clone_into(&mut self.slots[e].from);
        self.by_source
            .entry(from.to_owned())
            .or_default()
            .insert((at, e));
    }

    /// Makes `e` lead to `to` instead, keeping its place in the order.
    pub fn set_target(&mut self, e: usize, to: &str) {
        let Some(at) = self.position[e] else { return };
        take(&mut self.by_target, &self.slots[e].to, (at, e));
        to.clone_into(&mut self.slots[e].to);
        self.by_target
            .entry(to.to_owned())
            .or_default()
            .insert((at, e));
    }
}

impl Index<usize> for FlowEdges {
    type Output = Edge;

    fn index(&self, e: usize) -> &Edge {
        &self.slots[e]
    }
}

/// For everything but the two ends, which change through [`FlowEdges::set_source`] and
/// [`FlowEdges::set_target`].
impl IndexMut<usize> for FlowEdges {
    fn index_mut(&mut self, e: usize) -> &mut Edge {
        &mut self.slots[e]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(from: &str, to: &str) -> Edge {
        Edge {
            from: from.to_owned(),
            to: to.to_owned(),
            ..Edge::default()
        }
    }

    #[test]
    fn answers_in_the_order_added_after_edges_move() {
        let mut edges = FlowEdges::default();
        for (from, to) in [("a", "b"), ("c", "b"), ("a", "d")] {
            edges.add(edge(from, to));
        }
        edges.set_source(1, "a");
        assert_eq!(edges.out_of("a"), [0, 1, 2]);
        edges.set_target(2, "b");
        edges.add_first(edge("s", "b"));
        edges.delete(1);
        assert_eq!(edges.in_to("b"), [3, 0, 2]);
        assert_eq!(edges.ids(), [3, 0, 2]);
    }
}
