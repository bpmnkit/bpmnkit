//! Parallel-join bookkeeping.

use std::collections::HashMap;

use crate::api::JoinId;

/// Arrivals per (scope instance, join). Counting arrivals rather than incoming flows is the
/// documented simplification: two tokens on one flow could fire a join early.
#[derive(Default)]
pub(crate) struct Joins {
    arrived: HashMap<(u64, JoinId), u32>,
}

impl Joins {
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
    }
}
