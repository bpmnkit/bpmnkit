//! Multi-instance activities: one child scope instance per item, in parallel or in sequence. The
//! activity's token stays alive as the owner of those instances.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::api::{Fault, MultiSpec, Process};
use crate::sched::{Instance, TokenState};
use crate::vars::eval_in;

/// An activity's progress through its items. Not part of snapshots: [`MultiSpec`] holds `static`
/// expressions that cannot be serialised, so a snapshot restarts the activity from its node.
pub(crate) struct MultiRun<N: 'static> {
    spec: MultiSpec<N>,
    /// The scope instance the activity lives in.
    scope: u64,
    /// Items started so far; sequential runs start the next one when a body completes.
    started: usize,
    done: usize,
    /// Output element per input item; items that never completed stay null.
    results: Vec<Value>,
    /// Body instance -> item index.
    running: BTreeMap<u64, usize>,
}

impl<P: Process> Instance<P> {
    pub(crate) fn multi(&mut self, id: u64, spec: MultiSpec<P::Node>) {
        let Some(t) = self.tokens.get_mut(&id) else {
            return;
        };
        let scope = t.scope;
        if spec.items.is_empty() {
            if let Some(o) = spec.output {
                self.scopes.set(scope, o.collection, json!([]));
            }
            return self.enter(id, spec.next);
        }
        t.state = TokenState::Owning(None);
        let n = spec.items.len();
        let first = if spec.sequential { 1 } else { n };
        self.multis.insert(
            id,
            MultiRun {
                results: vec![Value::Null; n],
                spec,
                scope,
                started: 0,
                done: 0,
                running: BTreeMap::new(),
            },
        );
        for _ in 0..first {
            // A body without start nodes completes at once and can finish the whole activity.
            if !self.multis.contains_key(&id) {
                break;
            }
            self.start_item(id);
        }
    }

    fn start_item(&mut self, id: u64) {
        let tables = self.process.tables();
        let (Some(run), Some(node)) = (
            self.multis.get_mut(&id),
            self.tokens.get(&id).map(|t| t.node),
        ) else {
            return;
        };
        let idx = run.started;
        run.started += 1;
        let (scope, body, element) = (run.scope, run.spec.body, run.spec.element);
        let item = run.spec.items[idx].clone();
        let Some(def) = tables.scopes.get(body.0 as usize) else {
            return self.fail(Fault::Incident(format!("unknown scope {}", body.0)));
        };
        let child = self.scopes.spawn_child(scope, body, node, id);
        run.running.insert(child, idx);
        if let Some(name) = element {
            self.scopes.set_local(child, name, item);
        }
        self.scopes
            .set_local(child, "loopCounter", json!(idx as u64 + 1));
        for n in def.start {
            self.spawn_token(child, *n);
        }
        self.settle(child);
    }

    /// A body instance ran out of tokens. Its output is read before the instance is dropped.
    pub(crate) fn body_done(&mut self, id: u64, child: u64) {
        let Some(run) = self.multis.get_mut(&id) else {
            return;
        };
        let Some(idx) = run.running.remove(&child) else {
            return;
        };
        if let Some(o) = run.spec.output {
            run.results[idx] = eval_in(o.element, &self.scopes.flatten(child));
        }
        self.scopes.remove(child);
        run.done += 1;
        let stop = run.spec.completion.is_some_and(|c| {
            let mut vars = self.scopes.flatten(run.scope);
            vars.insert("nrOfInstances".into(), json!(run.spec.items.len()));
            vars.insert("nrOfCompletedInstances".into(), json!(run.done));
            vars.insert("nrOfActiveInstances".into(), json!(run.running.len()));
            matches!(eval_in(c, &vars), Value::Bool(true))
        });
        if stop || run.done == run.spec.items.len() {
            self.finish_multi(id);
        } else if run.spec.sequential {
            self.start_item(id);
        }
    }

    fn finish_multi(&mut self, id: u64) {
        let Some(run) = self.multis.remove(&id) else {
            return;
        };
        // Instances still running when the completion condition held are cancelled.
        for child in run.running.keys() {
            self.cancel_scope_contents(*child);
            self.scopes.remove(*child);
        }
        if let Some(o) = run.spec.output {
            self.scopes
                .set(run.scope, o.collection, Value::Array(run.results));
        }
        self.enter(id, run.spec.next);
    }
}
