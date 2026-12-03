//! The token scheduler.
//!
//! Every token runs its node's `step` as a task on a [`JoinSet`], so branches run concurrently.
//! Steps only record variable writes in their `Cx`; this struct applies them when the task is
//! joined, so no state is shared between tasks and generated code needs no locks.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use tokio::task::{AbortHandle, JoinError, JoinSet};
use tokio::time::{sleep_until, Instant};

use crate::api::{Fault, JoinDef, Process, Step, Wait};
use crate::io;
use crate::job::JobError;
use crate::join::Joins;
use crate::multi::MultiRun;
use crate::scope::{Scopes, ROOT};
use crate::store::Store;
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
pub(crate) enum Outcome {
    Completed,
    Terminated,
}

pub(crate) struct Slot<N> {
    pub armed: Armed,
    /// Where the token continues if this wait fires.
    pub next: N,
    /// A retry backoff rather than a wait: firing re-runs the node (next attempt) instead of
    /// entering `next`.
    pub retry: bool,
}

/// A boundary event armed while its token is at the activity.
pub(crate) struct Arm {
    /// Index into `Tables::boundaries`.
    pub boundary: usize,
    pub armed: Armed,
}

pub(crate) enum TokenState<N> {
    Ready,
    Running(AbortHandle),
    /// Parked on one wait, or on several (an event-based gateway: the first to fire wins).
    Waiting(Vec<Slot<N>>),
    /// Owns child scope instances (sub-process, multi-instance). `Some(next)` is the sub-process
    /// continuation; a multi-instance keeps its continuation in its [`MultiRun`].
    Owning(Option<N>),
}

pub(crate) struct Token<N> {
    /// Where the token is: the node it runs or waits at, or the activity whose child scope it
    /// owns. Boundaries and inclusive joins read this through [`Instance::locations`].
    pub node: N,
    pub scope: u64,
    /// 1-based; grows with each retry.
    pub attempt: u32,
    /// Which spawned step this token expects a result from. A step that finished just before its
    /// token was interrupted still sits in the join set; its stale result must not be routed.
    pub run: u64,
    pub state: TokenState<N>,
    /// Boundaries of the activity the token is at, armed when it entered.
    pub arms: Vec<Arm>,
}

struct StepDone<N: 'static> {
    token: u64,
    run: u64,
    result: Result<Step<N>, Fault>,
    writes: Vec<Write>,
    retries: Option<u32>,
}

pub struct Instance<P: Process> {
    pub(crate) process: Arc<P>,
    pub(crate) scopes: Scopes<P::Node>,
    pub(crate) tokens: BTreeMap<u64, Token<P::Node>>,
    pub(crate) ready: VecDeque<u64>,
    pub(crate) joins: Joins<P::Node>,
    pub(crate) multis: BTreeMap<u64, MultiRun<P::Node>>,
    running: JoinSet<StepDone<P::Node>>,
    pub(crate) next_token: u64,
    next_run: u64,
    pub(crate) next_task: u64,
    pub(crate) trace: Vec<&'static str>,
    pub(crate) clock: Clock,
    pub(crate) outcome: Option<Outcome>,
    pub(crate) failed: Option<Fault>,
    store: Option<(Box<dyn Store>, String)>,
}

impl<P: Process> Instance<P> {
    pub fn new(process: Arc<P>, vars: Vars) -> Self {
        let mut i = Self::new_empty(
            process,
            Scopes::new(vars),
            BTreeMap::new(),
            Joins::default(),
            Clock::start(),
        );
        for node in i.process.start() {
            i.spawn_token(ROOT, *node);
        }
        i.settle(ROOT);
        i
    }

    /// An instance with the given state and nothing else; `new` and `restore` fill the rest.
    pub(crate) fn new_empty(
        process: Arc<P>,
        scopes: Scopes<P::Node>,
        tokens: BTreeMap<u64, Token<P::Node>>,
        joins: Joins<P::Node>,
        clock: Clock,
    ) -> Self {
        Instance {
            process,
            scopes,
            tokens,
            ready: VecDeque::new(),
            joins,
            multis: BTreeMap::new(),
            running: JoinSet::new(),
            next_token: 0,
            next_run: 1,
            next_task: 1,
            trace: Vec::new(),
            clock,
            outcome: None,
            failed: None,
            store: None,
        }
    }

    /// Saves a snapshot under `id` after every scheduler turn of [`run`](Self::run). A failing
    /// save fails the instance: carrying on would silently lose the durability asked for.
    pub fn with_store(mut self, store: Box<dyn Store>, id: impl Into<String>) -> Self {
        self.store = Some((store, id.into()));
        self
    }

    pub(crate) fn next_run_id(&mut self) -> u64 {
        let r = self.next_run;
        self.next_run += 1;
        r
    }

    fn persist(&mut self) {
        if self.store.is_none() {
            return;
        }
        let snap = self.snapshot();
        if let Some((store, id)) = self.store.as_mut() {
            if let Err(e) = store.save(id, &snap) {
                let msg = format!("saving snapshot {id:?} failed: {e}");
                self.fail(Fault::Incident(msg));
            }
        }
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
            Some((token, hit)) => {
                self.deliver(token, hit, vars);
                true
            }
            None => false,
        }
    }

    /// Completes a waiting user task with its result variables; false for an unknown id.
    pub fn complete_task(&mut self, id: u64, vars: Vars) -> bool {
        let found = self.find_wait(|a| matches!(a, Armed::Task { id: t, .. } if *t == id));
        match found {
            Some((token, hit)) => {
                self.deliver(token, hit, vars);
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
        self.run_inner(true).await
    }

    /// Like [`run`](Self::run) but returns [`Status::Waiting`] as soon as only timers that are
    /// not due yet are pending, so the caller can wait for external input and the next
    /// [`next_timer`](Self::next_timer) at once. Due timers still fire.
    pub async fn run_until_idle(&mut self) -> Status {
        self.run_inner(false).await
    }

    /// When the earliest pending timer is due.
    pub fn next_timer(&self) -> Option<Instant> {
        self.next_deadline()
    }

    async fn run_inner(&mut self, await_timers: bool) -> Status {
        loop {
            // Whatever moved since the last turn may have emptied an inclusive join's upstream.
            self.fire_inclusive();
            self.persist();
            if self.failed.is_some() {
                break;
            }
            self.spawn_ready();
            let deadline = self.next_deadline();
            if self.running.is_empty() {
                let Some(at) = deadline else { break };
                if !await_timers && at > Instant::now() {
                    break;
                }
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
        self.status()
    }

    /// Where the instance stands now, without running it.
    pub fn status(&self) -> Status {
        match (&self.failed, self.outcome) {
            (Some(f), _) => Status::Failed(f.clone()),
            (None, Some(Outcome::Completed)) => Status::Completed,
            (None, Some(Outcome::Terminated)) => Status::Terminated,
            (None, None) => Status::Waiting,
        }
    }

    // --- tokens ---

    pub(crate) fn spawn_token(&mut self, scope: u64, node: P::Node) {
        let id = self.next_token;
        self.next_token += 1;
        self.tokens.insert(
            id,
            Token {
                node,
                scope,
                attempt: 1,
                run: 0,
                state: TokenState::Ready,
                arms: Vec::new(),
            },
        );
        if let Some(s) = self.scopes.get_mut(scope) {
            s.tokens.insert(id);
        }
        self.enter(id, node);
    }

    /// Queues the token to run `node`, recording the visit. Whatever the token was doing is
    /// dropped (a running step is aborted) and the boundaries of its old node are disarmed.
    pub(crate) fn enter(&mut self, id: u64, node: P::Node) {
        let Some(t) = self.tokens.get_mut(&id) else {
            return;
        };
        if let TokenState::Running(h) = &t.state {
            h.abort();
        }
        t.node = node;
        t.attempt = 1;
        t.run = 0;
        t.arms.clear();
        t.state = TokenState::Ready;
        self.trace.push((self.process.tables().element_id)(node));
        self.ready.push_back(id);
        self.arm_boundaries(id);
    }

    /// Removes the token without settling its scope.
    fn consume(&mut self, id: u64) -> Option<Token<P::Node>> {
        let t = self.tokens.remove(&id)?;
        if let Some(s) = self.scopes.get_mut(t.scope) {
            s.tokens.remove(&id);
        }
        Some(t)
    }

    /// Stops a token whatever it is doing; its step future is dropped.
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
    pub(crate) fn cancel_scope_contents(&mut self, scope: u64) {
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

    /// Where each live token of a scope instance is, including the owner nodes of its live child
    /// instances. Inclusive joins read this.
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
    pub(crate) fn settle(&mut self, scope: u64) {
        let Some(s) = self.scopes.get(scope) else {
            return;
        };
        // A pending inclusive join still has a token to emit, so the scope is not done.
        if !s.tokens.is_empty() || !s.children.is_empty() || self.joins.has_pending(scope) {
            return;
        }
        let (parent, owner_token) = (s.parent, s.owner_token);
        self.joins.clear_scope(scope);
        match (parent, owner_token) {
            (None, _) => {
                self.outcome.get_or_insert(Outcome::Completed);
            }
            (Some(_), Some(t)) if self.multis.contains_key(&t) => self.body_done(t, scope),
            (Some(p), owner) => {
                self.map_scope_outputs(scope, p, owner);
                self.scopes.remove(scope);
                let cont = owner.and_then(|t| match self.tokens.get(&t)?.state {
                    TokenState::Owning(Some(next)) => Some((t, next)),
                    _ => None,
                });
                match cont {
                    Some((t, next)) => self.enter(t, next),
                    None => self.settle(p),
                }
            }
        }
    }

    /// A completed sub-process or call activity writes its output mappings, evaluated against
    /// the finished instance, into the parent scope.
    fn map_scope_outputs(&mut self, scope: u64, parent: u64, owner: Option<u64>) {
        let Some(node) = owner.and_then(|t| self.tokens.get(&t)).map(|t| t.node) else {
            return;
        };
        let Some(map) = self.process.output_map(node) else {
            return;
        };
        let visible = self.scopes.flatten(scope);
        for (k, v) in io::mapped(map, visible, Vars::new()) {
            self.write(parent, &k, v);
        }
    }

    /// Propagating variable write that honours call-activity isolation.
    pub(crate) fn write(&mut self, scope: u64, name: &str, value: serde_json::Value) {
        let process = Arc::clone(&self.process);
        self.scopes
            .set_isolated(scope, name, value, |n| process.isolated(n));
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
            let run = self.next_run_id();
            let process = Arc::clone(&self.process);
            let view = self.scopes.flatten(scope);
            let element_id = (process.tables().element_id)(node);
            let handle = self.running.spawn(async move {
                let mut cx = Cx::new(&view, element_id, attempt);
                let result = process.step(node, &mut cx).await;
                let (writes, retries) = cx.into_parts();
                StepDone {
                    token: id,
                    run,
                    result,
                    writes,
                    retries,
                }
            });
            if let Some(t) = self.tokens.get_mut(&id) {
                t.run = run;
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
        // The token is gone when its scope was cancelled while the step ran, or has moved on
        // (interrupted by a boundary) so the result belongs to a step nobody waits for.
        let Some(scope) = self
            .tokens
            .get(&done.token)
            .filter(|t| t.run == done.run)
            .map(|t| t.scope)
        else {
            return;
        };
        match done.result {
            Err(fault) => self.on_fault(done.token, fault, done.retries),
            Ok(step) => {
                for w in done.writes {
                    if w.local {
                        self.scopes.set_local(scope, &w.name, w.value);
                    } else {
                        self.write(scope, &w.name, w.value);
                    }
                }
                self.route(done.token, step);
            }
        }
    }

    /// `Fail` is retried while attempts remain, `Bpmn` is thrown from the failing node.
    fn on_fault(&mut self, id: u64, fault: Fault, retries: Option<u32>) {
        match &fault {
            Fault::Incident(_) => self.fail(fault),
            Fault::Job(JobError::Bpmn { code, .. }) => {
                let code = code.clone();
                self.throw(id, code, true);
            }
            Fault::Job(JobError::Fail { backoff, .. }) => {
                let attempt = self.tokens.get(&id).map_or(1, |t| t.attempt);
                // A step that never declared a job has no retries to spend.
                if attempt < retries.unwrap_or(0) {
                    self.schedule_retry(id, *backoff);
                } else {
                    self.fail(fault);
                }
            }
        }
    }

    /// Re-runs the same node after the backoff. The wait is a plain timer slot so `run()` sleeps
    /// until it and boundary timers of the node keep running meanwhile.
    fn schedule_retry(&mut self, id: u64, backoff: Option<Duration>) {
        let Some(t) = self.tokens.get_mut(&id) else {
            return;
        };
        let delay = backoff.unwrap_or_else(|| {
            let doublings = (t.attempt - 1).min(6);
            Duration::from_secs(1 << doublings).min(Duration::from_secs(60))
        });
        t.attempt += 1;
        t.run = 0;
        t.state = TokenState::Waiting(vec![Slot {
            armed: Armed::Timer {
                at: Instant::now() + delay,
                repeat: None,
            },
            next: t.node,
            retry: true,
        }]);
    }

    pub(crate) fn fail(&mut self, fault: Fault) {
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
                // Fires from `fire_inclusive` once no token of the scope sits upstream.
                Some(JoinDef::Inclusive { .. }) => {
                    self.joins.hold(scope, j, next);
                    self.consume(id);
                    self.settle(scope);
                }
                None => self.fail(Fault::Incident(format!("unknown join {}", j.0))),
            },
            Step::Wait(w, next) => self.park(id, vec![(w, next)]),
            Step::Race(list) => self.park(id, list.to_vec()),
            Step::Enter(sc, next) => {
                let Some(def) = tables.scopes.get(sc.0 as usize) else {
                    return self.fail(Fault::Incident(format!("unknown scope {}", sc.0)));
                };
                // The token stays as the activity's owner: its boundaries stay armed and it
                // continues at `next` when the instance completes.
                let Some(t) = self.tokens.get_mut(&id) else {
                    return;
                };
                t.state = TokenState::Owning(Some(next));
                let node = t.node;
                let child = self.scopes.spawn_child(scope, sc, node, id);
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
            Step::Throw(code) => self.throw(id, code, false),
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
                Ok(armed) => slots.push(Slot {
                    armed,
                    next: *next,
                    retry: false,
                }),
                Err(msg) => return self.fail(Fault::Incident(msg)),
            }
        }
        if let Some(t) = self.tokens.get_mut(&id) {
            t.state = TokenState::Waiting(slots);
        }
    }

    /// The first token with a matching wait: one of its slots, or one of its boundary arms.
    fn find_wait(&self, pred: impl Fn(&Armed) -> bool) -> Option<(u64, Hit)> {
        self.tokens.iter().find_map(|(id, t)| {
            if let TokenState::Waiting(slots) = &t.state {
                if let Some(i) = slots.iter().position(|s| pred(&s.armed)) {
                    return Some((*id, Hit::Slot(i)));
                }
            }
            t.arms
                .iter()
                .position(|a| pred(&a.armed))
                .map(|i| (*id, Hit::Arm(i)))
        })
    }

    fn deliver(&mut self, id: u64, hit: Hit, vars: Vars) {
        match hit {
            Hit::Slot(i) => self.resume(id, i, vars),
            Hit::Arm(i) => self.fire_boundary(id, i, vars),
        }
    }

    /// A wait fired: the token drops its other waits and continues, with `vars` merged in.
    fn resume(&mut self, id: u64, slot: usize, vars: Vars) {
        let Some(t) = self.tokens.get_mut(&id) else {
            return;
        };
        let TokenState::Waiting(slots) = &mut t.state else {
            return;
        };
        let slot = slots.swap_remove(slot);
        if slot.retry {
            // Same node, next attempt: not a new visit of the node's boundaries, but a visible
            // re-run in the trace.
            t.state = TokenState::Ready;
            let node = t.node;
            self.trace.push((self.process.tables().element_id)(node));
            self.ready.push_back(id);
            return;
        }
        let (scope, node) = (t.scope, t.node);
        match self.process.output_map(node) {
            Some(map) => {
                let visible = self.scopes.flatten(scope);
                for (k, v) in io::mapped(map, visible, vars) {
                    self.write(scope, &k, v);
                }
            }
            None => {
                for (k, v) in vars {
                    self.write(scope, &k, v);
                }
            }
        }
        self.enter(id, slot.next);
    }

    fn next_deadline(&self) -> Option<Instant> {
        self.tokens
            .values()
            .flat_map(|t| {
                let slots: &[Slot<P::Node>] = match &t.state {
                    TokenState::Waiting(slots) => slots,
                    _ => &[],
                };
                slots
                    .iter()
                    .map(|s| &s.armed)
                    .chain(t.arms.iter().map(|a| &a.armed))
            })
            .filter_map(|a| match a {
                Armed::Timer { at, .. } => Some(*at),
                _ => None,
            })
            .min()
    }

    /// Fires every timer that is due, earliest first. Firing one can disarm others (the token
    /// moved on), so the next candidate is looked up afresh each time.
    fn fire_due(&mut self) {
        let now = Instant::now();
        while self.failed.is_none() {
            let mut best: Option<(Instant, u64, Hit)> = None;
            let mut consider = |at: Instant, id: u64, hit: Hit| {
                if at <= now && best.as_ref().is_none_or(|b| (at, id) < (b.0, b.1)) {
                    best = Some((at, id, hit));
                }
            };
            for (id, t) in &self.tokens {
                if let TokenState::Waiting(slots) = &t.state {
                    for (i, s) in slots.iter().enumerate() {
                        if let Armed::Timer { at, .. } = s.armed {
                            consider(at, *id, Hit::Slot(i));
                        }
                    }
                }
                for (i, a) in t.arms.iter().enumerate() {
                    if let Armed::Timer { at, .. } = a.armed {
                        consider(at, *id, Hit::Arm(i));
                    }
                }
            }
            let Some((_, id, hit)) = best else { break };
            self.deliver(id, hit, Vars::new());
        }
    }
}

/// Where a firing wait sits on its token.
#[derive(Clone, Copy)]
pub(crate) enum Hit {
    Slot(usize),
    Arm(usize),
}
