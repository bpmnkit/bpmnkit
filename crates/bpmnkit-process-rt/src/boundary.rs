//! Boundary events and BPMN errors. A token at an activity arms the activity's timer and message
//! boundaries on entering it ([`Instance::arm_boundaries`]) and disarms them by leaving it.
//! Error boundaries need no arming: a thrown error looks them up.

use tokio::time::Instant;

use crate::api::{Fault, JoinDef, Process, Trigger, Wait};
use crate::sched::{Arm, Instance};
use crate::vars::{Cx, Vars};
use crate::wait::{arm, Armed};

impl<P: Process> Instance<P> {
    /// Arms the timer and message boundaries of the node the token just entered, evaluating their
    /// arguments in the token's scope.
    pub(crate) fn arm_boundaries(&mut self, id: u64) {
        let tables = self.process.tables();
        let Some(t) = self.tokens.get(&id) else {
            return;
        };
        let (node, scope, attempt) = (t.node, t.scope, t.attempt);
        let mut todo = Vec::new();
        for (i, b) in tables.boundaries.iter().enumerate() {
            if b.attached_to != node {
                continue;
            }
            match b.trigger {
                Trigger::Timer(timer) => todo.push((i, Wait::Timer(timer))),
                Trigger::Message { name, key } => todo.push((i, Wait::Message { name, key })),
                Trigger::Error(_) => {}
            }
        }
        if todo.is_empty() {
            return;
        }
        let view = self.scopes.flatten(scope);
        let cx = Cx::new(&view, (tables.element_id)(node), attempt);
        let mut arms = Vec::with_capacity(todo.len());
        for (boundary, wait) in &todo {
            match arm(wait, &cx, &self.clock, &mut self.next_task) {
                Ok(armed) => arms.push(Arm {
                    boundary: *boundary,
                    armed,
                }),
                Err(msg) => return self.fail(Fault::Incident(msg)),
            }
        }
        if let Some(t) = self.tokens.get_mut(&id) {
            t.arms = arms;
        }
    }

    /// An armed boundary fired (timer due, message correlated). `vars` is the message payload.
    pub(crate) fn fire_boundary(&mut self, id: u64, arm_idx: usize, vars: Vars) {
        let tables = self.process.tables();
        let Some(t) = self.tokens.get_mut(&id) else {
            return;
        };
        let Some(a) = t.arms.get_mut(arm_idx) else {
            return;
        };
        let boundary = &tables.boundaries[a.boundary];
        let scope = t.scope;
        if !boundary.interrupting {
            // A non-interrupting message boundary stays armed; a timer repeats while repetitions
            // are left (`R2` fires twice) and is spent otherwise.
            let mut spent = false;
            if let Armed::Timer {
                at,
                repeat: Some((period, left)),
            } = &mut a.armed
            {
                if *left == Some(0) {
                    spent = true;
                } else {
                    // From the old deadline, so firing late does not drift the schedule, but never
                    // into the past (a restore after a long downtime would otherwise burst).
                    *at = (*at + *period).max(Instant::now() + *period);
                    *left = left.map(|n| n - 1);
                }
            } else if matches!(a.armed, Armed::Timer { .. }) {
                spent = true;
            }
            if spent {
                t.arms.remove(arm_idx);
            }
        }
        for (k, v) in vars {
            self.scopes.set(scope, &k, v);
        }
        if boundary.interrupting {
            self.interrupt(id, boundary.target);
        } else {
            self.spawn_token(scope, boundary.target);
        }
    }

    /// The token leaves its activity for `target`: its step is aborted, waits dropped and owned
    /// child scope instances cancelled.
    pub(crate) fn interrupt(&mut self, id: u64, target: P::Node) {
        self.cancel_owned(id);
        self.enter(id, target);
    }

    fn cancel_owned(&mut self, id: u64) {
        self.multis.remove(&id);
        let Some(scope) = self.tokens.get(&id).map(|t| t.scope) else {
            return;
        };
        for child in self.scopes.owned_by(scope, id) {
            self.cancel_scope_contents(child);
            self.scopes.remove(child);
        }
    }

    /// The error boundary of `node` that catches `code`: the exact code before a catch-all.
    fn catcher(&self, node: P::Node, code: &str) -> Option<usize> {
        let mut any = None;
        for (i, b) in self.process.tables().boundaries.iter().enumerate() {
            if b.attached_to != node {
                continue;
            }
            match b.trigger {
                Trigger::Error(Some(c)) if c == code => return Some(i),
                Trigger::Error(None) => any = any.or(Some(i)),
                _ => {}
            }
        }
        any
    }

    /// Throws a BPMN error from the token. A failing task (`at_node`) is first offered to its own
    /// boundaries; an error end event is not. Then each enclosing activity is tried outwards, and
    /// the one that catches cancels everything inside it, the throwing token included.
    pub(crate) fn throw(&mut self, id: u64, code: String, at_node: bool) {
        let Some(t) = self.tokens.get(&id) else {
            return;
        };
        let target_of = |b: usize| self.process.tables().boundaries[b].target;
        if at_node {
            if let Some(b) = self.catcher(t.node, &code) {
                return self.interrupt(id, target_of(b));
            }
        }
        let mut scope = t.scope;
        while let Some(owner) = self.scopes.get(scope).and_then(|s| s.owner_token) {
            let Some(o) = self.tokens.get(&owner) else {
                break;
            };
            if let Some(b) = self.catcher(o.node, &code) {
                return self.interrupt(owner, target_of(b));
            }
            scope = o.scope;
        }
        self.fail(Fault::Incident(format!("uncaught BPMN error {code}")));
    }

    /// Fires every inclusive join whose scope instance has no token left upstream of it. Firing
    /// moves a token, which can empty another join's upstream, hence the loop.
    pub(crate) fn fire_inclusive(&mut self) {
        let tables = self.process.tables();
        loop {
            let due = self
                .joins
                .pending
                .iter()
                .find_map(|(&(scope, j), &(_, next))| {
                    let Some(JoinDef::Inclusive { upstream }) = tables.joins.get(j.0 as usize)
                    else {
                        return None;
                    };
                    let blocked = self.locations(scope).iter().any(|n| upstream.contains(n));
                    (!blocked).then_some((scope, j, next))
                });
            let Some((scope, j, next)) = due else { break };
            self.joins.pending.remove(&(scope, j));
            self.spawn_token(scope, next);
        }
    }
}
