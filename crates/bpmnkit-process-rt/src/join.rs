//! Parallel-join bookkeeping.

use std::collections::BTreeMap;

use crate::api::JoinId;

/// Arrivals per (scope instance, join). Counting arrivals rather than incoming flows is the
/// documented simplification: two tokens on one flow could fire a join early.
pub(crate) struct Joins<N> {
    pub(crate) arrived: BTreeMap<(u64, JoinId), u32>,
    /// Inclusive joins with at least one arrival: arrivals so far and the continuation. They fire
    /// from the scheduler (see `Instance::fire_inclusive`), not on arrival.
    pub(crate) pending: BTreeMap<(u64, JoinId), (u32, N)>,
}

impl<N> Default for Joins<N> {
    fn default() -> Self {
        Joins {
            arrived: BTreeMap::new(),
            pending: BTreeMap::new(),
        }
    }
}

impl<N: Copy> Joins<N> {
    /// An inclusive arrival waits for the scheduler to find the upstream empty.
    pub fn hold(&mut self, scope: u64, join: JoinId, next: N) {
        self.pending.entry((scope, join)).or_insert((0, next)).0 += 1;
    }

    /// Whether the scope instance has an inclusive join waiting to fire; such a scope must not
    /// complete just because its tokens are all parked at the join.
    pub fn has_pending(&self, scope: u64) -> bool {
        self.pending.keys().any(|(s, _)| *s == scope)
    }

    /// Records an arrival; true (and the counter resets) when the `arity`-th token arrived.
    pub fn arrive(&mut self, scope: u64, join: JoinId, arity: u32) -> bool {
        let n = self.arrived.entry((scope, join)).or_insert(0);
        *n += 1;
        if *n >= arity {
            self.arrived.remove(&(scope, join));
            true
        } else {
            false
        }
    }

    /// Forgets a scope instance's partial joins (it ended or was cancelled).
    pub fn clear_scope(&mut self, scope: u64) {
        self.arrived.retain(|(s, _), _| *s != scope);
        self.pending.retain(|(s, _), _| *s != scope);
    }
}
