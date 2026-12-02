//! The token scheduler.
//!
//! Every token runs its node's `step` as a task on a [`JoinSet`], so branches run concurrently.
//! Steps only record variable writes in their `Cx`; this struct applies them when the task is
//! joined, so no state is shared between tasks and generated code needs no locks.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use tokio::task::{AbortHandle, JoinError, JoinSet};
use tokio::time::{sleep_until, Instant};

use crate::api::{Fault, JoinDef, MultiSpec, Process, Step, Wait};
use crate::join::Joins;
use crate::scope::{Scopes, ROOT};
use crate::vars::{Cx, Vars, Write};
use crate::wait::{arm, Armed, Clock};

/// Where an instance stands after [`Instance::run`].
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Completed,
    /// A terminate end event ended the process.
    Terminated,
    /// Tokens wait for a message or a user task; nothing is runnable and no timer is pending.
    Waiting,
    Failed(Fault),
}

/// A user task waiting for [`Instance::complete_task`].
#[derive(Debug, Clone, PartialEq)]
pub struct UserTask {
    pub id: u64,
    pub element_id: &'static str,
    pub name: &'static str,
    /// The variables visible to the task.
    pub vars: Vars,
}

#[derive(Clone, Copy, PartialEq)]
enum Outcome {
    Completed,
    Terminated,
}

struct Slot<N> {
    armed: Armed,
    /// Where the token continues if this wait fires. Part B adds a boundary target here.
    next: N,
}

enum TokenState<N> {
    Ready,
    Running(AbortHandle),
    /// Parked on one wait, or on several (an event-based gateway: the first to fire wins).
    Waiting(Vec<Slot<N>>),
}

struct Token<N> {
    /// Where the token is: the node it runs or waits at. Part B's boundaries and inclusive joins
    /// read this through [`Instance::locations`].
    node: N,
    scope: u64,
    /// 1-based; part B's retry increments it.
    attempt: u32,
    state: TokenState<N>,
}

struct StepDone<N: 'static> {
    token: u64,
    result: Result<Step<N>, Fault>,
    writes: Vec<Write>,
}

pub struct Instance<P: Process> {
    process: Arc<P>,
    scopes: Scopes<P::Node>,
    tokens: BTreeMap<u64, Token<P::Node>>,
    ready: VecDeque<u64>,
    joins: Joins,
    running: JoinSet<StepDone<P::Node>>,
    next_token: u64,
    next_task: u64,
    trace: Vec<&'static str>,
    clock: Clock,
    outcome: Option<Outcome>,
    failed: Option<Fault>,
}

impl<P: Process> Instance<P> {
    pub fn new(process: Arc<P>, vars: Vars) -> Self {
        let mut i = Instance {
            process,
            scopes: Scopes::new(vars),
            tokens: BTreeMap::new(),
            ready: VecDeque::new(),
            joins: Joins::default(),
            running: JoinSet::new(),
            next_token: 0,
            next_task: 1,
            trace: Vec::new(),
            clock: Clock::start(),
            outcome: None,
            failed: None,
        };
        for node in i.process.start() {
            i.spawn_token(ROOT, *node);
        }
        i.settle(ROOT);
        i
    }

    /// The root scope's variables.
    pub fn vars(&self) -> &Vars {
        // The root instance lives as long as the Instance.
        &self.scopes.get(ROOT).expect("root scope").vars
    }

    /// Element ids in the order tokens entered their nodes.
    pub fn trace(&self) -> &[&'static str] {
        &self.trace
    }

    /// User tasks currently waiting, oldest first.
    pub fn tasks(&self) -> Vec<UserTask> {
        let tables = self.process.tables();
        let mut out = Vec::new();
        for t in self.tokens.values() {
            let TokenState::Waiting(slots) = &t.state else {
                continue;
            };
            for s in slots {
                if let Armed::Task { id, name } = s.armed {
                    out.push(UserTask {
                        id,
                        element_id: (tables.element_id)(t.node),
                        name,
                        vars: self.scopes.flatten(t.scope),
                    });
                }
            }
        }
        out.sort_by_key(|t| t.id);
        out
    }

    /// Delivers a message to the first token waiting for it. A message nobody waits for is
    /// dropped (no buffering) and returns false. Call [`run`](Self::run) afterwards.
    pub fn correlate(&mut self, name: &str, key: Option<&str>, vars: Vars) -> bool {
        let found = self.find_wait(|a| match a {
            Armed::Message { name: n, key: k } => {
                n == name && k.as_deref().is_none_or(|k| Some(k) == key)
            }
            _ => false,
        });
        match found {
            Some((token, slot)) => {
                self.resume(token, slot, vars);
                true
            }
            None => false,
        }
    }

    /// Completes a waiting user task with its result variables; false for an unknown id.
    pub fn complete_task(&mut self, id: u64, vars: Vars) -> bool {
        let found = self.find_wait(|a| matches!(a, Armed::Task { id: t, .. } if *t == id));
        match found {
            Some((token, slot)) => {
                self.resume(token, slot, vars);
                true
            }
            None => false,
        }
    }

    /// Runs until no token is runnable and no timer is pending, awaiting timers on tokio time.
    ///
    /// Cancel safe: dropping the future between awaits (a `timeout` around a long timer wait, to
    /// correlate a message meanwhile) leaves the instance consistent.
    pub async fn run(&mut self) -> Status {
        loop {
            if self.failed.is_some() {
                break;
            }
            self.spawn_ready();
            let deadline = self.next_deadline();
            if self.running.is_empty() {
                let Some(at) = deadline else { break };
                sleep_until(at).await;
                self.fire_due();
                continue;
            }
            tokio::select! {
                Some(joined) = self.running.join_next() => self.on_joined(joined),
                () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => {
                    self.fire_due();
                }
            }
        }
        match (&self.failed, self.outcome) {
            (Some(f), _) => Status::Failed(f.clone()),
            (None, Some(Outcome::Completed)) => Status::Completed,
            (None, Some(Outcome::Terminated)) => Status::Terminated,
            (None, None) => Status::Waiting,
        }
    }

    // --- tokens ---

    fn spawn_token(&mut self, scope: u64, node: P::Node) {
        let id = self.next_token;
        self.next_token += 1;
        self.tokens.insert(
            id,
            Token {
                node,
                scope,
                attempt: 1,
                state: TokenState::Ready,
            },
        );
        if let Some(s) = self.scopes.get_mut(scope) {
            s.tokens.insert(id);
        }
        self.enter(id, node);
    }

    /// Queues the token to run `node`, recording the visit.
    fn enter(&mut self, id: u64, node: P::Node) {
        if let Some(t) = self.tokens.get_mut(&id) {
            t.node = node;
            t.attempt = 1;
            t.state = TokenState::Ready;
        }
        self.trace.push((self.process.tables().element_id)(node));
        self.ready.push_back(id);
    }

    /// Removes the token without settling its scope.
    fn consume(&mut self, id: u64) -> Option<Token<P::Node>> {
        let t = self.tokens.remove(&id)?;
        if let Some(s) = self.scopes.get_mut(t.scope) {
            s.tokens.remove(&id);
        }
        Some(t)
    }

    /// Hook for part B: stops a token whatever it is doing; its step future is dropped.
    fn abort_token(&mut self, id: u64) {
        if let Some(t) = self.consume(id) {
            if let TokenState::Running(h) = t.state {
                h.abort();
            }
        }
    }

    /// Ends every token of the scope instance and drops its child instances (terminate end event,
    /// interrupting boundary on the owner). The instance itself stays; [`settle`](Self::settle)
    /// completes it.
    fn cancel_scope_contents(&mut self, scope: u64) {
        for d in self.scopes.descendants(scope) {
            self.joins.clear_scope(d);
        }
        self.joins.clear_scope(scope);
        let nested = self.scopes.drop_descendants(scope);
        let own: Vec<u64> = self
            .scopes
            .get(scope)
            .map(|s| s.tokens.iter().copied().collect())
            .unwrap_or_default();
        for id in own.into_iter().chain(nested) {
            self.abort_token(id);
        }
    }

    /// Hook for part B: where each live token of a scope instance is, including the owner nodes
    /// of its live child instances (their entering token is consumed). Inclusive joins and
    /// boundary bookkeeping read this.
    #[allow(dead_code)]
    pub(crate) fn locations(&self, scope: u64) -> Vec<P::Node> {
        let Some(s) = self.scopes.get(scope) else {
            return Vec::new();
        };
        let tokens = s
            .tokens
            .iter()
            .filter_map(|id| self.tokens.get(id).map(|t| t.node));
        let owners = s
            .children
            .iter()
            .filter_map(|c| self.scopes.get(*c).and_then(|c| c.owner));
        tokens.chain(owners).collect()
    }

    /// A scope instance with nothing left in it completes: its owner continues in the parent, or
    /// the process completes when it is the root.
    fn settle(&mut self, scope: u64) {
        let Some(s) = self.scopes.get(scope) else {
            return;
        };
        if !s.tokens.is_empty() || !s.children.is_empty() {
            return;
        }
        let (parent, cont) = (s.parent, s.cont);
        self.joins.clear_scope(scope);
        match parent {
            None => {
                self.outcome.get_or_insert(Outcome::Completed);
            }
            Some(p) => {
                self.scopes.remove(scope);
                match cont {
                    Some(n) => self.spawn_token(p, n),
                    None => self.settle(p),
                }
            }
        }
    }

    // --- running steps ---

    fn spawn_ready(&mut self) {
        while let Some(id) = self.ready.pop_front() {
            let Some(t) = self.tokens.get(&id) else {
                continue;
            };
            if !matches!(t.state, TokenState::Ready) {
                continue;
            }
            let (node, attempt, scope) = (t.node, t.attempt, t.scope);
            let process = Arc::clone(&self.process);
            let view = self.scopes.flatten(scope);
            let element_id = (process.tables().element_id)(node);
            let handle = self.running.spawn(async move {
                let mut cx = Cx::new(&view, element_id, attempt);
                let result = process.step(node, &mut cx).await;
                let (writes, _retries) = cx.into_parts();
                StepDone {
                    token: id,
                    result,
                    writes,
                }
            });
            if let Some(t) = self.tokens.get_mut(&id) {
                t.state = TokenState::Running(handle);
            }
        }
    }

    fn on_joined(&mut self, joined: Result<StepDone<P::Node>, JoinError>) {
        match joined {
            Ok(done) => self.on_done(done),
            // Aborted by a cancelled scope.
            Err(e) if e.is_cancelled() => {}
            Err(e) => self.fail(Fault::Incident(format!("step panicked: {e}"))),
        }
    }

    fn on_done(&mut self, done: StepDone<P::Node>) {
        // The token is gone when its scope was cancelled while the step ran.
        let Some(scope) = self.tokens.get(&done.token).map(|t| t.scope) else {
            return;
        };
        match done.result {
            Err(fault) => self.on_fault(done.token, fault),
            Ok(step) => {
                for w in done.writes {
                    if w.local {
                        self.scopes.set_local(scope, &w.name, w.value);
                    } else {
                        self.scopes.set(scope, &w.name, w.value);
                    }
                }
                self.route(done.token, step);
            }
        }
    }

    /// Hook for part B: retries `JobError::Fail`, turns `JobError::Bpmn` into a throw.
    fn on_fault(&mut self, _token: u64, fault: Fault) {
        match fault {
            Fault::Incident(_) => self.fail(fault),
            Fault::Job(_) => self.fail(Fault::Incident("not implemented: job faults".into())),
        }
    }

    /// Hook for part B: finds the nearest error boundary up the scope chain from `token`.
    fn throw(&mut self, _token: u64, _code: String) {
        self.fail(Fault::Incident("not implemented: throw".into()));
    }

    /// Hook for part B: starts the body instances.
    fn multi(&mut self, _token: u64, _spec: MultiSpec<P::Node>) {
        self.fail(Fault::Incident("not implemented: multi-instance".into()));
    }

    fn fail(&mut self, fault: Fault) {
        self.failed.get_or_insert(fault);
        self.running.abort_all();
    }

    fn route(&mut self, id: u64, step: Step<P::Node>) {
        let Some(scope) = self.tokens.get(&id).map(|t| t.scope) else {
            return;
        };
        let tables = self.process.tables();
        match step {
            Step::To(n) => self.enter(id, n),
            Step::Fork(nodes) => self.fork(id, nodes.iter().copied()),
            Step::ForkDyn(nodes) => self.fork(id, nodes),
            Step::Join(j, next) => match tables.joins.get(j.0 as usize) {
                Some(JoinDef::Parallel { arity }) => {
                    if self.joins.arrive(scope, j, *arity) {
                        self.enter(id, next);
                    } else {
                        self.consume(id);
                        self.settle(scope);
                    }
                }
                // Part B: fires when no token of the scope sits on an upstream node
                // (`locations`), re-checked whenever a token moves.
                Some(JoinDef::Inclusive { .. }) => {
                    self.fail(Fault::Incident("not implemented: inclusive join".into()));
                }
                None => self.fail(Fault::Incident(format!("unknown join {}", j.0))),
            },
            Step::Wait(w, next) => self.park(id, vec![(w, next)]),
            Step::Race(list) => self.park(id, list.to_vec()),
            Step::Enter(sc, next) => {
                let Some(def) = tables.scopes.get(sc.0 as usize) else {
                    return self.fail(Fault::Incident(format!("unknown scope {}", sc.0)));
                };
                let Some(t) = self.consume(id) else { return };
                let child = self.scopes.spawn_child(scope, sc, t.node, Some(next));
                for n in def.start {
                    self.spawn_token(child, *n);
                }
                self.settle(child);
            }
            Step::Multi(spec) => self.multi(id, spec),
            Step::End => {
                self.consume(id);
                self.settle(scope);
            }
            Step::Terminate => {
                self.consume(id);
                self.cancel_scope_contents(scope);
                if scope == ROOT {
                    self.outcome = Some(Outcome::Terminated);
                } else {
                    self.settle(scope);
                }
            }
            Step::Throw(code) => self.throw(id, code),
        }
    }

    fn fork(&mut self, id: u64, nodes: impl IntoIterator<Item = P::Node>) {
        let Some(t) = self.consume(id) else { return };
        for n in nodes {
            self.spawn_token(t.scope, n);
        }
        self.settle(t.scope);
    }

    // --- waits ---

    fn park(&mut self, id: u64, waits: Vec<(Wait, P::Node)>) {
        let Some(t) = self.tokens.get(&id) else {
            return;
        };
        let view = self.scopes.flatten(t.scope);
        let cx = Cx::new(&view, (self.process.tables().element_id)(t.node), t.attempt);
        let mut slots = Vec::with_capacity(waits.len());
        for (w, next) in &waits {
            match arm(w, &cx, &self.clock, &mut self.next_task) {
                Ok(armed) => slots.push(Slot { armed, next: *next }),
                Err(msg) => return self.fail(Fault::Incident(msg)),
            }
        }
        if let Some(t) = self.tokens.get_mut(&id) {
            t.state = TokenState::Waiting(slots);
        }
    }

    fn find_wait(&self, pred: impl Fn(&Armed) -> bool) -> Option<(u64, usize)> {
        self.tokens.iter().find_map(|(id, t)| match &t.state {
            TokenState::Waiting(slots) => {
                slots.iter().position(|s| pred(&s.armed)).map(|i| (*id, i))
            }
            _ => None,
        })
    }

    /// A wait fired: the token drops its other waits and continues, with `vars` merged in.
    fn resume(&mut self, id: u64, slot: usize, vars: Vars) {
        let Some(t) = self.tokens.get_mut(&id) else {
            return;
        };
        let TokenState::Waiting(slots) = &mut t.state else {
            return;
        };
        let next = slots.swap_remove(slot).next;
        let scope = t.scope;
        for (k, v) in vars {
            self.scopes.set(scope, &k, v);
        }
        self.enter(id, next);
    }

    fn next_deadline(&self) -> Option<Instant> {
        self.tokens
            .values()
            .filter_map(|t| match &t.state {
                TokenState::Waiting(slots) => Some(slots),
                _ => None,
            })
            .flatten()
            .filter_map(|s| match s.armed {
                Armed::Timer { at, .. } => Some(at),
                _ => None,
            })
            .min()
    }

    fn fire_due(&mut self) {
        let now = Instant::now();
        let mut due: Vec<(Instant, u64)> = Vec::new();
        for (id, t) in &self.tokens {
            if let TokenState::Waiting(slots) = &t.state {
                for s in slots {
                    if let Armed::Timer { at, .. } = s.armed {
                        if at <= now {
                            due.push((at, *id));
                        }
                    }
                }
            }
        }
        due.sort();
        for (at, id) in due {
            // A token with two due timers fires on the earlier one only.
            let slot = self.tokens.get(&id).and_then(|t| match &t.state {
                TokenState::Waiting(slots) => slots
                    .iter()
                    .position(|s| matches!(s.armed, Armed::Timer { at: a, .. } if a == at)),
                _ => None,
            });
            if let Some(slot) = slot {
                self.resume(id, slot, Vars::new());
            }
        }
    }
}
