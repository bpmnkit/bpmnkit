//! Many instances of one compiled process in one OS process (feature `http`): the state behind
//! the Camunda 8 REST v2 subset in [`crate::http`].
//!
//! Each instance is owned by a driver task that selects between `run_until_idle` and a command
//! channel, and publishes a [`View`] after every turn. Reads therefore never wait for an
//! instance, and a step parked on an external job (see [`Job::external`]) blocks nothing else.
//!
//! The scheduler has no cancel API: cancelling stops the driver and drops the instance, which
//! aborts its in-flight step futures. With a state dir the instance's snapshot is replaced by a
//! terminal one, so a restart does not resurrect it.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bpmnkit_c8_types::key;
use tokio::sync::{mpsc, oneshot, watch, Notify};
use tokio::time::{sleep_until, Instant};

use crate::api::{Cx, Fault, Job, JobError, Process, Step, Tables, Trigger};
use crate::job::{JobCtx, JobPark, Parked, CURRENT};
use crate::sched::{Instance, Status, UserTask};
use crate::store::{definition_hash, JsonFileStore, Snapshot, Store};
use crate::vars::Vars;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

// --- keys ------------------------------------------------------------------------------------

/// Counters are reserved in blocks and the reserved bound is persisted, so a restart continues
/// above every key it may have handed out (it skips the unused rest of the block).
const BLOCK: u64 = 1000;

struct Keys {
    partition: u32,
    /// (next counter, end of the reserved block)
    state: Mutex<(u64, u64)>,
    file: Option<PathBuf>,
}

impl Keys {
    fn open(partition: u32, dir: Option<&Path>) -> Keys {
        let file = dir.map(|d| d.join(".keys"));
        let reserved = file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(1)
            .max(1);
        Keys {
            partition,
            state: Mutex::new((reserved, reserved)),
            file,
        }
    }

    fn next(&self) -> i64 {
        let mut st = lock(&self.state);
        if st.0 >= st.1 {
            st.1 = st.0 + BLOCK;
            self.persist(st.1);
        }
        let counter = st.0;
        st.0 += 1;
        key::encode(self.partition, counter)
    }

    /// Keeps the counter above a key found on disk, whatever `.keys` said.
    fn raise_above(&self, counter: u64) {
        let mut st = lock(&self.state);
        st.0 = st.0.max(counter + 1);
    }

    fn persist(&self, limit: u64) {
        let Some(file) = &self.file else { return };
        let tmp = file.with_extension("tmp");
        let res = (|| {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&tmp, limit.to_string())?;
            std::fs::rename(&tmp, file)
        })();
        if let Err(e) = res {
            eprintln!("warning: saving {}: {e}", file.display());
        }
    }
}

// --- views -----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Active,
    Completed,
    Terminated,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Active => "ACTIVE",
            State::Completed => "COMPLETED",
            State::Terminated => "TERMINATED",
        }
    }
}

/// What reads see of an instance. A failed instance stays `Active` with an `incident`, as in C8.
#[derive(Clone, Debug)]
pub struct View {
    pub state: State,
    pub incident: Option<String>,
    pub vars: Vars,
    pub start_ms: i64,
    pub end_ms: Option<i64>,
    /// Earliest pending timer of the instance as wall-clock epoch milliseconds (the scheduler
    /// holds a monotonic `Instant`; it is converted when the view is published).
    pub next_timer_ms: Option<i64>,
}

/// A monotonic instant as wall-clock epoch milliseconds, relative to now.
fn instant_ms(t: Instant) -> i64 {
    // Rounded: the instant was derived from a wall-clock target through two clock reads, so
    // truncating would turn 12:00:00.000 into 11:59:59.999.
    let ms = |d: Duration| ((d.as_micros() + 500) / 1000) as i64;
    let now = Instant::now();
    if t >= now {
        now_ms() + ms(t - now)
    } else {
        now_ms() - ms(now - t)
    }
}

fn make_view<P: Process>(inst: &Instance<P>, start_ms: i64, prev_end: Option<i64>) -> View {
    let (state, incident) = match inst.status() {
        Status::Completed => (State::Completed, None),
        Status::Terminated => (State::Terminated, None),
        Status::Waiting => (State::Active, None),
        Status::Failed(f) => (State::Active, Some(f.to_string())),
    };
    let end_ms = (state != State::Active).then(|| prev_end.unwrap_or_else(now_ms));
    View {
        state,
        incident,
        vars: inst.vars().clone(),
        start_ms,
        end_ms,
        next_timer_ms: if state == State::Active {
            inst.next_timer().map(instant_ms)
        } else {
            None
        },
    }
}

// --- element history and incidents -----------------------------------------------------------

/// One element instance of an instance's history. Keys are allocated when the element first
/// shows up in the trace; after a restart the history is rebuilt from the snapshot trace with
/// new keys and the restart time as start (snapshots record neither).
#[derive(Clone, Debug)]
pub struct ElementRec {
    pub key: i64,
    pub instance: i64,
    pub element_id: &'static str,
    pub state: State,
    pub start_ms: i64,
    pub end_ms: Option<i64>,
    /// Set by [`Core::elements`] while the instance has an incident at this element.
    pub incident_key: Option<i64>,
}

/// An incident as search sees it; its key is allocated once, when the incident appears.
#[derive(Clone, Debug)]
pub struct IncidentInfo {
    pub key: i64,
    pub instance: i64,
    pub element_key: i64,
    pub element_id: &'static str,
    pub error_type: &'static str,
    pub message: String,
    pub created_ms: i64,
}

#[derive(Default)]
struct Hist {
    elements: Vec<ElementRec>,
    /// How much of the scheduler trace is already recorded.
    trace_len: usize,
    incident: Option<IncidentInfo>,
}

fn error_type(f: &Fault) -> &'static str {
    match f {
        Fault::Job(JobError::Fail { .. }) => "JOB_NO_RETRIES",
        Fault::Job(JobError::Bpmn { .. }) => "UNHANDLED_ERROR_EVENT",
        Fault::Incident(_) => "UNKNOWN",
    }
}

/// An external job as search sees it.
#[derive(Clone, Debug)]
pub struct JobInfo {
    pub key: i64,
    pub instance: i64,
    pub job_type: &'static str,
    pub element_id: &'static str,
    pub retries: u32,
    /// Set once a worker activated the job.
    pub worker: Option<String>,
    pub deadline_ms: Option<i64>,
}

/// BPMN element types and names found in the embedded document, by element id. A tag scan, not
/// a parse: the document is the one `bpmnkit compile` embedded, and a dependency is not worth it.
#[derive(Default)]
struct XmlIndex {
    types: HashMap<String, String>,
    names: HashMap<String, String>,
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    for quote in ['"', '\''] {
        let pat = format!("{name}={quote}");
        let mut from = 0;
        while let Some(i) = tag[from..].find(&pat) {
            let at = from + i;
            if tag[..at].ends_with(char::is_whitespace) {
                let rest = &tag[at + pat.len()..];
                return rest.find(quote).map(|j| &rest[..j]);
            }
            from = at + pat.len();
        }
    }
    None
}

/// `serviceTask` to `SERVICE_TASK`.
fn upper_snake(camel: &str) -> String {
    let mut out = String::with_capacity(camel.len() + 4);
    let mut prev_lower = false;
    for c in camel.chars() {
        if c.is_ascii_uppercase() && prev_lower {
            out.push('_');
        }
        prev_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        out.push(c.to_ascii_uppercase());
    }
    out
}

fn scan_xml(xml: &str) -> XmlIndex {
    let mut idx = XmlIndex::default();
    for (at, _) in xml.match_indices('<') {
        let rest = &xml[at + 1..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..end];
        if tag.starts_with(['/', '?', '!']) {
            continue;
        }
        let name = tag
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        let local = name.rsplit(':').next().unwrap_or("");
        // Diagram interchange shapes carry ids too, but describe no element.
        if local.is_empty() || local.starts_with("BPMN") || local == "definitions" {
            continue;
        }
        let Some(id) = attr(tag, "id") else { continue };
        idx.types
            .entry(id.to_owned())
            .or_insert_with(|| upper_snake(local));
        if let Some(n) = attr(tag, "name") {
            idx.names
                .entry(id.to_owned())
                .or_insert_with(|| n.to_owned());
        }
    }
    idx
}

// --- external jobs ---------------------------------------------------------------------------

type Outcome = Result<Vars, JobError>;

struct QJob {
    /// Stable identity for the drop guard; `key` changes when the job is re-queued.
    id: u64,
    key: i64,
    instance: i64,
    job: Job,
    tx: oneshot::Sender<Outcome>,
}

struct QActive {
    j: QJob,
    deadline: Instant,
    worker: String,
}

#[derive(Default)]
struct QInner {
    pending: VecDeque<QJob>,
    active: BTreeMap<i64, QActive>,
    types: BTreeSet<String>,
    next_id: u64,
}

struct Queue {
    keys: Arc<Keys>,
    inner: Mutex<QInner>,
    notify: Notify,
}

/// A job handed to a worker.
#[derive(Debug, Clone)]
pub struct Activation {
    pub key: i64,
    pub instance: i64,
    pub job: Job,
    pub worker: String,
    pub deadline_ms: i64,
}

struct Guard {
    queue: Arc<Queue>,
    id: u64,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut q = lock(&self.queue.inner);
        q.pending.retain(|j| j.id != self.id);
        q.active.retain(|_, a| a.j.id != self.id);
    }
}

impl JobPark for Arc<Queue> {
    fn park(&self, instance: i64, job: Job) -> Parked {
        let (tx, rx) = oneshot::channel();
        let key = self.keys.next();
        let id = {
            let mut q = lock(&self.inner);
            q.next_id += 1;
            let id = q.next_id;
            q.types.insert(job.job_type.to_owned());
            q.pending.push_back(QJob {
                id,
                key,
                instance,
                job,
                tx,
            });
            id
        };
        self.notify.notify_waiters();
        Parked {
            rx,
            guard: Box::new(Guard {
                queue: self.clone(),
                id,
            }),
        }
    }
}

impl Queue {
    /// Moves expired activations back to pending (under a new key) and takes up to `max` jobs
    /// of `ty`. Also returns the earliest deadline still running.
    fn take(
        &self,
        ty: &str,
        max: usize,
        timeout: Duration,
        worker: &str,
    ) -> (Vec<Activation>, Option<Instant>) {
        let now = Instant::now();
        let mut q = lock(&self.inner);
        let expired: Vec<i64> = q
            .active
            .iter()
            .filter(|(_, a)| a.deadline <= now)
            .map(|(k, _)| *k)
            .collect();
        for k in &expired {
            if let Some(a) = q.active.remove(k) {
                let mut j = a.j;
                j.key = self.keys.next();
                q.pending.push_back(j);
            }
        }
        let mut out = Vec::new();
        let mut i = 0;
        while out.len() < max && i < q.pending.len() {
            if q.pending[i].job.job_type != ty {
                i += 1;
                continue;
            }
            let Some(j) = q.pending.remove(i) else { break };
            out.push(Activation {
                key: j.key,
                instance: j.instance,
                job: j.job.clone(),
                worker: worker.to_owned(),
                deadline_ms: now_ms() + timeout.as_millis() as i64,
            });
            q.active.insert(
                j.key,
                QActive {
                    j,
                    deadline: now + timeout,
                    worker: worker.to_owned(),
                },
            );
        }
        let next = q.active.values().map(|a| a.deadline).min();
        drop(q);
        if !expired.is_empty() {
            self.notify.notify_waiters();
        }
        (out, next)
    }

    /// Long poll: returns as soon as one job is available, or empty after `wait`.
    async fn activate(
        &self,
        ty: &str,
        max: usize,
        timeout: Duration,
        worker: &str,
        wait: Duration,
    ) -> Vec<Activation> {
        let until = Instant::now() + wait;
        loop {
            // Registered before looking, so a job parked in between still wakes us.
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let (jobs, next) = self.take(ty, max, timeout, worker);
            if !jobs.is_empty() || Instant::now() >= until {
                return jobs;
            }
            let wake = next.map_or(until, |n| n.min(until));
            tokio::select! {
                () = &mut notified => {}
                () = sleep_until(wake) => {}
            }
        }
    }

    fn finish(&self, key: i64, outcome: Outcome) -> bool {
        let Some(a) = lock(&self.inner).active.remove(&key) else {
            return false;
        };
        // A closed receiver means the step was dropped meanwhile; nothing is left to resume.
        let _ = a.j.tx.send(outcome);
        true
    }

    fn drop_instance(&self, instance: i64) {
        let mut q = lock(&self.inner);
        q.pending.retain(|j| j.instance != instance);
        q.active.retain(|_, a| a.j.instance != instance);
    }
}

// --- user tasks ------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Created,
    Completed,
    Canceled,
}

impl TaskState {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskState::Created => "CREATED",
            TaskState::Completed => "COMPLETED",
            TaskState::Canceled => "CANCELED",
        }
    }
}

/// A user task as the API sees it: its key is allocated when the task first appears.
#[derive(Clone, Debug)]
pub struct TaskInfo {
    pub key: i64,
    pub instance: i64,
    /// The scheduler's id inside the instance.
    local: u64,
    pub element_id: &'static str,
    pub state: TaskState,
    pub assignee: Option<String>,
    pub created_ms: i64,
    pub completed_ms: Option<i64>,
}

#[derive(Default)]
struct TaskIndex {
    by_key: BTreeMap<i64, TaskInfo>,
    by_instance: HashMap<i64, Vec<i64>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TaskError {
    NotFound,
    /// Completed, cancelled or the instance no longer takes it.
    InvalidState,
    /// Assigned already and the request did not allow overriding.
    Assigned,
}

// --- messages --------------------------------------------------------------------------------

struct Buffered {
    name: String,
    key: Option<String>,
    vars: Vars,
    expires: Instant,
}

// --- instances -------------------------------------------------------------------------------

enum Cmd {
    CompleteTask {
        id: u64,
        vars: Vars,
        reply: oneshot::Sender<bool>,
    },
    Correlate {
        name: String,
        key: Option<String>,
        vars: Vars,
        reply: oneshot::Sender<bool>,
    },
    Cancel {
        reply: oneshot::Sender<()>,
    },
}

struct Handle {
    tx: mpsc::UnboundedSender<Cmd>,
    view: watch::Receiver<View>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CancelError {
    NotFound,
    /// Completed or terminated already.
    Ended,
}

/// Everything the engine holds that does not depend on the process type.
pub struct Core {
    partition: u32,
    process_id: &'static str,
    def_key: i64,
    keys: Arc<Keys>,
    queue: Arc<Queue>,
    park: Arc<dyn JobPark>,
    instances: Mutex<BTreeMap<i64, Handle>>,
    buffer: Mutex<Vec<Buffered>>,
    /// Bumped on every buffered message so idle drivers re-check the buffer: a message that
    /// missed an instance a moment before it armed its wait must still reach it.
    buffered: watch::Sender<u64>,
    tasks: Mutex<TaskIndex>,
    dir: Option<PathBuf>,
    history: Mutex<BTreeMap<i64, Hist>>,
    /// Terminal instances kept readable; the oldest beyond this are evicted.
    retain: AtomicUsize,
    def_hash: String,
    bpmn_xml: Option<&'static str>,
    xml: XmlIndex,
}

/// Default for `BPMNKIT_RETAIN_TERMINAL`.
pub const DEFAULT_RETAIN_TERMINAL: usize = 1000;

impl Core {
    pub fn partition(&self) -> u32 {
        self.partition
    }

    pub fn process_id(&self) -> &'static str {
        self.process_id
    }

    /// Partition bits plus the low 51 bits of the definition hash.
    pub fn definition_key(&self) -> i64 {
        self.def_key
    }

    pub fn next_key(&self) -> i64 {
        self.keys.next()
    }

    /// Hex definition hash of the compiled process.
    pub fn definition_hash(&self) -> &str {
        &self.def_hash
    }

    /// The embedded BPMN document, if the process carries one.
    pub fn bpmn_xml(&self) -> Option<&'static str> {
        self.bpmn_xml
    }

    /// The process's `name` attribute, else its id.
    pub fn process_name(&self) -> &str {
        self.xml
            .names
            .get(self.process_id)
            .map_or(self.process_id, String::as_str)
    }

    /// `UPPER_SNAKE` BPMN element type (`SERVICE_TASK`), `UNSPECIFIED` when unknown.
    pub fn element_type(&self, element_id: &str) -> &str {
        self.xml
            .types
            .get(element_id)
            .map_or("UNSPECIFIED", String::as_str)
    }

    pub fn element_name(&self, element_id: &str) -> Option<&str> {
        self.xml.names.get(element_id).map(String::as_str)
    }

    /// How many terminal instances are kept (see `BPMNKIT_RETAIN_TERMINAL`).
    pub fn set_retain_terminal(&self, n: usize) {
        self.retain.store(n, Ordering::Relaxed);
        self.evict_terminal();
    }

    /// Every instance with its current view, by key.
    pub fn views(&self) -> Vec<(i64, View)> {
        lock(&self.instances)
            .iter()
            .map(|(k, h)| (*k, h.view.borrow().clone()))
            .collect()
    }

    /// Element instances of every instance, the PROCESS element first.
    pub fn elements(&self) -> Vec<ElementRec> {
        let views = self.views();
        let hist = lock(&self.history);
        let mut out = Vec::new();
        for (k, v) in views {
            let h = hist.get(&k);
            let inc = h
                .and_then(|h| h.incident.as_ref())
                .filter(|_| v.incident.is_some());
            out.push(ElementRec {
                key: k,
                instance: k,
                element_id: self.process_id,
                state: v.state,
                start_ms: v.start_ms,
                end_ms: v.end_ms,
                incident_key: inc.map(|i| i.key),
            });
            for r in h.map(|h| h.elements.as_slice()).unwrap_or_default() {
                let mut r = r.clone();
                r.incident_key = inc.filter(|i| i.element_key == r.key).map(|i| i.key);
                out.push(r);
            }
        }
        out
    }

    /// Open incidents: an incident ends with its instance's cancellation.
    pub fn incidents(&self) -> Vec<IncidentInfo> {
        let hist = lock(&self.history);
        self.views()
            .into_iter()
            .filter(|(_, v)| v.state == State::Active && v.incident.is_some())
            .filter_map(|(k, _)| hist.get(&k)?.incident.clone())
            .collect()
    }

    /// Live external jobs, pending first. Completed jobs are not retained.
    pub fn jobs_snapshot(&self) -> Vec<JobInfo> {
        let q = lock(&self.queue.inner);
        let info = |j: &QJob, worker: Option<&str>, deadline: Option<Instant>| JobInfo {
            key: j.key,
            instance: j.instance,
            job_type: j.job.job_type,
            element_id: j.job.element_id,
            retries: j.job.retries,
            worker: worker.map(str::to_owned),
            deadline_ms: deadline.map(instant_ms),
        };
        q.pending
            .iter()
            .map(|j| info(j, None, None))
            .chain(
                q.active
                    .values()
                    .map(|a| info(&a.j, Some(&a.worker), Some(a.deadline))),
            )
            .collect()
    }

    /// Records new trace entries as ACTIVE elements and closes the ones no token holds any more.
    fn sync_history<P: Process>(&self, key: i64, inst: &Instance<P>) {
        let now = now_ms();
        let status = inst.status();
        let mut all = lock(&self.history);
        let h = all.entry(key).or_default();
        let trace = inst.trace();
        for id in &trace[h.trace_len.min(trace.len())..] {
            h.elements.push(ElementRec {
                key: self.keys.next(),
                instance: key,
                element_id: id,
                state: State::Active,
                start_ms: now,
                end_ms: None,
                incident_key: None,
            });
        }
        h.trace_len = trace.len();
        let close_as = match status {
            Status::Completed => Some(State::Completed),
            Status::Terminated => Some(State::Terminated),
            Status::Waiting => None,
            // A failed instance keeps its elements: only cancelling is left.
            Status::Failed(_) => Some(State::Active),
        };
        if close_as != Some(State::Active) {
            let element_id = inst.process.tables().element_id;
            let mut live: HashMap<&str, usize> = HashMap::new();
            for t in inst.tokens.values() {
                *live.entry(element_id(t.node)).or_default() += 1;
            }
            let mut open: HashMap<&'static str, Vec<usize>> = HashMap::new();
            for (i, r) in h.elements.iter().enumerate() {
                if r.state == State::Active {
                    open.entry(r.element_id).or_default().push(i);
                }
            }
            for (id, idxs) in open {
                let keep = if close_as.is_some() {
                    0
                } else {
                    live.get(id).copied().unwrap_or(0)
                };
                // The newest records stay open: they are the ones tokens still hold.
                for &i in &idxs[..idxs.len().saturating_sub(keep)] {
                    h.elements[i].state = close_as.unwrap_or(State::Completed);
                    h.elements[i].end_ms = Some(now);
                }
            }
        }
        match status {
            Status::Failed(f) if h.incident.is_none() => {
                let at = h
                    .elements
                    .iter()
                    .rev()
                    .find(|r| r.state == State::Active)
                    .or(h.elements.last());
                h.incident = Some(IncidentInfo {
                    key: self.keys.next(),
                    instance: key,
                    element_key: at.map_or(key, |r| r.key),
                    element_id: at.map_or(self.process_id, |r| r.element_id),
                    error_type: error_type(&f),
                    message: f.to_string(),
                    created_ms: now,
                });
            }
            Status::Failed(_) => {}
            _ => h.incident = None,
        }
    }

    /// A cancelled instance ends every open element as TERMINATED and loses its incident.
    fn close_history(&self, key: i64) {
        let now = now_ms();
        if let Some(h) = lock(&self.history).get_mut(&key) {
            for r in h.elements.iter_mut().filter(|r| r.state == State::Active) {
                r.state = State::Terminated;
                r.end_ms = Some(now);
            }
            h.incident = None;
        }
    }

    /// Drops the oldest terminal instances beyond the retention count from memory and disk.
    fn evict_terminal(&self) {
        let retain = self.retain.load(Ordering::Relaxed);
        let mut ended: Vec<(i64, i64)> = lock(&self.instances)
            .iter()
            .filter_map(|(k, h)| {
                let v = h.view.borrow();
                (v.state != State::Active).then(|| (v.end_ms.unwrap_or(0), *k))
            })
            .collect();
        if ended.len() <= retain {
            return;
        }
        ended.sort_unstable();
        let n = ended.len() - retain;
        for &(_, k) in &ended[..n] {
            lock(&self.instances).remove(&k);
            lock(&self.history).remove(&k);
            {
                let mut idx = lock(&self.tasks);
                for t in idx.by_instance.remove(&k).unwrap_or_default() {
                    idx.by_key.remove(&t);
                }
            }
            if let Some(d) = &self.dir {
                let _ = std::fs::remove_file(d.join(format!("{k}.json")));
            }
        }
    }

    pub fn view(&self, key: i64) -> Option<View> {
        lock(&self.instances)
            .get(&key)
            .map(|h| h.view.borrow().clone())
    }

    pub fn watch(&self, key: i64) -> Option<watch::Receiver<View>> {
        lock(&self.instances).get(&key).map(|h| h.view.clone())
    }

    pub async fn cancel(&self, key: i64) -> Result<(), CancelError> {
        let (tx, state) = {
            let map = lock(&self.instances);
            let h = map.get(&key).ok_or(CancelError::NotFound)?;
            let state = h.view.borrow().state;
            (h.tx.clone(), state)
        };
        if state != State::Active {
            return Err(CancelError::Ended);
        }
        let (reply, rx) = oneshot::channel();
        if tx.send(Cmd::Cancel { reply }).is_err() {
            return Err(CancelError::Ended);
        }
        rx.await.map_err(|_| CancelError::Ended)
    }

    // jobs

    pub async fn activate(
        &self,
        job_type: &str,
        max: usize,
        timeout: Duration,
        worker: &str,
        wait: Duration,
    ) -> Vec<Activation> {
        self.queue
            .activate(job_type, max, timeout, worker, wait)
            .await
    }

    pub fn complete_job(&self, key: i64, vars: Vars) -> bool {
        self.queue.finish(key, Ok(vars))
    }

    pub fn fail_job(&self, key: i64, message: String, backoff: Option<Duration>) -> bool {
        self.queue
            .finish(key, Err(JobError::Fail { message, backoff }))
    }

    pub fn throw_job(&self, key: i64, code: String, message: String) -> bool {
        self.queue
            .finish(key, Err(JobError::Bpmn { code, message }))
    }

    /// The worker name of an activated job, for searches.
    pub fn job_worker(&self, key: i64) -> Option<String> {
        lock(&self.queue.inner)
            .active
            .get(&key)
            .map(|a| a.worker.clone())
    }

    // messages

    /// Tries every active instance, first match wins (one instance per message, as in Zeebe).
    /// An unmatched message with `ttl_ms > 0` is buffered for instances that arrive later;
    /// buffered, it correlates once, and idle instances are woken to look at it.
    pub async fn publish(
        &self,
        name: &str,
        corr_key: Option<&str>,
        ttl_ms: i64,
        vars: Vars,
    ) -> i64 {
        let message_key = self.keys.next();
        if self.deliver(name, corr_key, &vars).await.is_none() && ttl_ms > 0 {
            lock(&self.buffer).push(Buffered {
                name: name.to_owned(),
                key: corr_key.map(str::to_owned),
                vars,
                expires: Instant::now() + Duration::from_millis(ttl_ms as u64),
            });
            self.buffered.send_modify(|n| *n += 1);
        }
        message_key
    }

    /// Delivers to a waiting instance now or not at all: (message key, instance key).
    pub async fn correlate(
        &self,
        name: &str,
        corr_key: Option<&str>,
        vars: Vars,
    ) -> Option<(i64, i64)> {
        let instance = self.deliver(name, corr_key, &vars).await?;
        Some((self.keys.next(), instance))
    }

    async fn deliver(&self, name: &str, corr_key: Option<&str>, vars: &Vars) -> Option<i64> {
        let targets: Vec<(i64, mpsc::UnboundedSender<Cmd>)> = lock(&self.instances)
            .iter()
            .filter(|(_, h)| h.view.borrow().state == State::Active)
            .map(|(k, h)| (*k, h.tx.clone()))
            .collect();
        for (k, tx) in targets {
            let (reply, rx) = oneshot::channel();
            let cmd = Cmd::Correlate {
                name: name.to_owned(),
                key: corr_key.map(str::to_owned),
                vars: vars.clone(),
                reply,
            };
            if tx.send(cmd).is_ok() && rx.await == Ok(true) {
                return Some(k);
            }
        }
        None
    }

    /// Hands the first unexpired buffered message `f` accepts to the caller, removing it.
    fn take_buffered(&self, mut f: impl FnMut(&str, Option<&str>, &Vars) -> bool) -> bool {
        let mut buf = lock(&self.buffer);
        let now = Instant::now();
        buf.retain(|m| m.expires > now);
        match buf
            .iter()
            .position(|m| f(&m.name, m.key.as_deref(), &m.vars))
        {
            Some(i) => {
                buf.remove(i);
                true
            }
            None => false,
        }
    }

    // user tasks

    fn sync_tasks(&self, instance: i64, tasks: &[UserTask], gone: TaskState) {
        let mut idx = lock(&self.tasks);
        let TaskIndex {
            by_key,
            by_instance,
        } = &mut *idx;
        let keys = by_instance.entry(instance).or_default();
        for t in tasks {
            if !keys.iter().any(|k| by_key[k].local == t.id) {
                let key = self.keys.next();
                by_key.insert(
                    key,
                    TaskInfo {
                        key,
                        instance,
                        local: t.id,
                        element_id: t.element_id,
                        state: TaskState::Created,
                        assignee: None,
                        created_ms: now_ms(),
                        completed_ms: None,
                    },
                );
                keys.push(key);
            }
        }
        for k in keys.iter() {
            if let Some(e) = by_key.get_mut(k) {
                if e.state == TaskState::Created && !tasks.iter().any(|t| t.id == e.local) {
                    e.state = gone;
                    e.completed_ms = Some(now_ms());
                }
            }
        }
    }

    /// Every task seen so far, by key.
    pub fn search_tasks(&self) -> Vec<TaskInfo> {
        lock(&self.tasks).by_key.values().cloned().collect()
    }

    pub async fn complete_task(&self, key: i64, vars: Vars) -> Result<(), TaskError> {
        let (instance, local) = {
            let idx = lock(&self.tasks);
            let t = idx.by_key.get(&key).ok_or(TaskError::NotFound)?;
            if t.state != TaskState::Created {
                return Err(TaskError::InvalidState);
            }
            (t.instance, t.local)
        };
        let tx = lock(&self.instances)
            .get(&instance)
            .map(|h| h.tx.clone())
            .ok_or(TaskError::InvalidState)?;
        let (reply, rx) = oneshot::channel();
        let cmd = Cmd::CompleteTask {
            id: local,
            vars,
            reply,
        };
        if tx.send(cmd).is_err() || rx.await != Ok(true) {
            return Err(TaskError::InvalidState);
        }
        // Search sees it at once; the driver's next sync would only repeat this.
        if let Some(t) = lock(&self.tasks).by_key.get_mut(&key) {
            t.state = TaskState::Completed;
            t.completed_ms = Some(now_ms());
        }
        Ok(())
    }

    pub fn assign_task(
        &self,
        key: i64,
        assignee: String,
        allow_override: bool,
    ) -> Result<(), TaskError> {
        let mut idx = lock(&self.tasks);
        let t = idx.by_key.get_mut(&key).ok_or(TaskError::NotFound)?;
        if t.state != TaskState::Created {
            return Err(TaskError::InvalidState);
        }
        if t.assignee.is_some() && !allow_override {
            return Err(TaskError::Assigned);
        }
        t.assignee = Some(assignee);
        Ok(())
    }
}

/// One compiled process served as many instances. Cloned as `Arc`; the non-generic state is
/// reached through `Deref<Target = Core>`.
pub struct Engine<P: Process> {
    process: Arc<P>,
    core: Arc<Core>,
}

impl<P: Process> Deref for Engine<P> {
    type Target = Core;
    fn deref(&self) -> &Core {
        &self.core
    }
}

impl<P: Process> Engine<P> {
    /// Starts the engine and resumes every instance snapshot in `state_dir`. Spawns tasks, so it
    /// needs a running tokio runtime. Instances that fail to restore are logged and skipped. A
    /// restored instance's start time is the restart time (snapshots do not record it), and its
    /// job and user-task keys are new: the waiting step is entered again.
    pub fn start(process: Arc<P>, partition: u32, state_dir: Option<PathBuf>) -> Arc<Self> {
        let retain = std::env::var("BPMNKIT_RETAIN_TERMINAL")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(DEFAULT_RETAIN_TERMINAL);
        Self::start_with(process, partition, state_dir, retain)
    }

    /// [`start`](Self::start) with an explicit number of terminal instances to keep readable.
    pub fn start_with(
        process: Arc<P>,
        partition: u32,
        state_dir: Option<PathBuf>,
        retain_terminal: usize,
    ) -> Arc<Self> {
        let keys = Arc::new(Keys::open(partition, state_dir.as_deref()));
        let queue = Arc::new(Queue {
            keys: keys.clone(),
            inner: Mutex::new(QInner::default()),
            notify: Notify::new(),
        });
        let def_hash = definition_hash(&*process);
        let hash = u64::from_str_radix(&def_hash, 16).unwrap_or(0);
        let bpmn_xml = process.bpmn_xml();
        let core = Arc::new(Core {
            partition,
            process_id: P::ID,
            def_key: key::encode(partition, hash & ((1 << key::PARTITION_BITS) - 1)),
            keys,
            park: Arc::new(queue.clone()),
            queue,
            instances: Mutex::new(BTreeMap::new()),
            buffer: Mutex::new(Vec::new()),
            buffered: watch::channel(0).0,
            tasks: Mutex::new(TaskIndex::default()),
            dir: state_dir.clone(),
            history: Mutex::new(BTreeMap::new()),
            retain: AtomicUsize::new(retain_terminal),
            def_hash,
            bpmn_xml,
            xml: bpmn_xml.map(scan_xml).unwrap_or_default(),
        });
        let engine = Arc::new(Engine { process, core });
        if let Some(dir) = state_dir {
            engine.resume(&dir);
        }
        engine
    }

    fn keyed(&self, instance: i64) -> Arc<Keyed<P>> {
        Arc::new(Keyed {
            inner: self.process.clone(),
            ctx: JobCtx {
                queue: self.core.park.clone(),
                instance,
            },
        })
    }

    fn resume(&self, dir: &Path) {
        let mut ids: Vec<i64> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if p.extension()? != "json" {
                    return None;
                }
                p.file_stem()?.to_str()?.parse().ok()
            })
            .collect();
        ids.sort_unstable();
        let store = JsonFileStore::new(dir);
        for key in ids {
            let snap = match store.load(&key.to_string()) {
                Ok(Some(s)) => s,
                Ok(None) => continue,
                Err(e) => {
                    eprintln!("warning: skipping instance {key}: {e}");
                    continue;
                }
            };
            match Instance::restore(self.keyed(key), snap) {
                Ok(inst) => {
                    self.core.keys.raise_above(crate::engine::counter(key));
                    self.register(key, inst, now_ms());
                }
                Err(e) => eprintln!("warning: skipping instance {key}: {e}"),
            }
        }
    }

    fn register(&self, key: i64, inst: Instance<Keyed<P>>, start_ms: i64) {
        let inst = match &self.core.dir {
            Some(d) => inst.with_store(Box::new(JsonFileStore::new(d)), key.to_string()),
            None => inst,
        };
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let view = make_view(&inst, start_ms, None);
        let live = view.state == State::Active;
        self.core
            .sync_tasks(key, &inst.tasks(), TaskState::Completed);
        self.core.sync_history(key, &inst);
        let (view_tx, view_rx) = watch::channel(view);
        lock(&self.core.instances).insert(
            key,
            Handle {
                tx: cmd_tx,
                view: view_rx,
            },
        );
        if live {
            let buffered = self.core.buffered.subscribe();
            tokio::spawn(drive(
                inst,
                cmd_rx,
                view_tx,
                buffered,
                self.core.clone(),
                key,
                start_ms,
            ));
        } else {
            self.core.evict_terminal();
        }
    }

    /// Starts an instance; it runs in the background (tasks and jobs show up shortly after).
    pub fn create(&self, vars: Vars) -> i64 {
        let key = self.core.keys.next();
        let inst = Instance::new(self.keyed(key), vars);
        self.register(key, inst, now_ms());
        key
    }

    /// The process's static job types plus any parked so far (e.g. computed ones).
    pub fn job_types(&self) -> Vec<String> {
        let mut all: BTreeSet<String> = lock(&self.queue.inner).types.iter().cloned().collect();
        all.extend(self.process.job_types().iter().map(|t| (*t).to_owned()));
        all.into_iter().collect()
    }

    /// Literal message names of the process's boundary and catch events. Names a catch event computes at
    /// run time are not static and are missing.
    pub fn message_names(&self) -> Vec<String> {
        let tables: &Tables<P::Node> = self.process.tables();
        let names: BTreeSet<&str> = tables
            .boundaries
            .iter()
            .filter_map(|b| match b.trigger {
                Trigger::Message {
                    name: crate::api::Arg::Lit(n),
                    ..
                } => Some(n),
                _ => None,
            })
            .collect();
        let mut names = names;
        names.extend(self.process.message_names().iter().copied());
        names.into_iter().map(str::to_owned).collect()
    }
}

fn counter(key: i64) -> u64 {
    bpmnkit_c8_types::key::counter_of(key)
}

/// Delegates to the wrapped process, running each step inside the job-queue task-local. Same id,
/// tables and node ids, so [`definition_hash`] and snapshots are those of the wrapped process.
struct Keyed<P: Process> {
    inner: Arc<P>,
    ctx: JobCtx,
}

impl<P: Process> Process for Keyed<P> {
    type Node = P::Node;
    const ID: &'static str = P::ID;

    fn start(&self) -> &'static [Self::Node] {
        self.inner.start()
    }

    fn tables(&self) -> &'static Tables<Self::Node> {
        self.inner.tables()
    }

    async fn step(&self, node: Self::Node, cx: &mut Cx<'_>) -> Result<Step<Self::Node>, Fault> {
        CURRENT
            .scope(self.ctx.clone(), self.inner.step(node, cx))
            .await
    }

    fn node_ids(&self) -> &'static [&'static str] {
        self.inner.node_ids()
    }

    fn output_map(&self, node: Self::Node) -> Option<crate::io::Mapping> {
        self.inner.output_map(node)
    }

    fn isolated(&self, node: Self::Node) -> bool {
        self.inner.isolated(node)
    }

    fn bpmn_xml(&self) -> Option<&'static str> {
        self.inner.bpmn_xml()
    }
}

// --- the driver ------------------------------------------------------------------------------

fn publish<P: Process>(
    core: &Core,
    key: i64,
    inst: &Instance<P>,
    tx: &watch::Sender<View>,
    start_ms: i64,
) {
    let prev_end = tx.borrow().end_ms;
    let view = make_view(inst, start_ms, prev_end);
    core.sync_tasks(key, &inst.tasks(), TaskState::Completed);
    core.sync_history(key, inst);
    let ended = view.state != State::Active;
    tx.send_replace(view);
    if ended {
        core.evict_terminal();
    }
}

/// A snapshot that restores as terminated. `Snapshot`'s fields are private to `store`, so this
/// edits its JSON form; the scheduler has no cancel API.
fn terminated<P: Process>(inst: &Instance<P>) -> Option<Snapshot> {
    let mut v = serde_json::to_value(inst.snapshot()).ok()?;
    let o = v.as_object_mut()?;
    o.insert("tokens".into(), serde_json::json!([]));
    o.insert("done".into(), serde_json::json!("Terminated"));
    serde_json::from_value(v).ok()
}

fn cancel<P: Process>(
    inst: &Instance<P>,
    core: &Core,
    key: i64,
    tx: &watch::Sender<View>,
    start_ms: i64,
) {
    core.queue.drop_instance(key);
    if let Some(dir) = &core.dir {
        let id = key.to_string();
        let saved = terminated(inst).map(|s| JsonFileStore::new(dir).save(&id, &s));
        if !matches!(saved, Some(Ok(()))) {
            // No terminal snapshot to leave behind: removing the file keeps a restart from
            // resurrecting it, at the price of the instance disappearing.
            let _ = std::fs::remove_file(dir.join(format!("{id}.json")));
        }
    }
    core.sync_tasks(key, &[], TaskState::Canceled);
    core.close_history(key);
    let prev = tx.borrow().clone();
    tx.send_replace(View {
        state: State::Terminated,
        incident: None,
        vars: prev.vars,
        start_ms,
        end_ms: Some(now_ms()),
        next_timer_ms: None,
    });
    core.evict_terminal();
}

/// Applies one command; true when the instance was cancelled and the driver must stop.
fn apply<P: Process>(
    inst: &mut Instance<P>,
    cmd: Cmd,
    core: &Core,
    key: i64,
    tx: &watch::Sender<View>,
    start_ms: i64,
) -> bool {
    match cmd {
        Cmd::CompleteTask { id, vars, reply } => {
            let _ = reply.send(inst.complete_task(id, vars));
            false
        }
        Cmd::Correlate {
            name,
            key: k,
            vars,
            reply,
        } => {
            let _ = reply.send(inst.correlate(&name, k.as_deref(), vars));
            false
        }
        Cmd::Cancel { reply } => {
            cancel(inst, core, key, tx, start_ms);
            let _ = reply.send(());
            true
        }
    }
}

async fn drive<P: Process>(
    mut inst: Instance<P>,
    mut rx: mpsc::UnboundedReceiver<Cmd>,
    tx: watch::Sender<View>,
    mut buffered: watch::Receiver<u64>,
    core: Arc<Core>,
    key: i64,
    start_ms: i64,
) {
    loop {
        let status = loop {
            tokio::select! {
                cmd = rx.recv() => {
                    // The engine is gone: nobody can read or command this instance any more.
                    let Some(cmd) = cmd else { return };
                    if apply(&mut inst, cmd, &core, key, &tx, start_ms) {
                        return;
                    }
                    publish(&core, key, &inst, &tx, start_ms);
                }
                s = inst.run_until_idle() => break s,
            }
        };
        publish(&core, key, &inst, &tx, start_ms);
        match status {
            Status::Completed | Status::Terminated => return,
            Status::Failed(_) => {
                // An incident: only cancelling is left.
                while let Some(cmd) = rx.recv().await {
                    match cmd {
                        Cmd::Cancel { .. } => {
                            apply(&mut inst, cmd, &core, key, &tx, start_ms);
                            return;
                        }
                        Cmd::CompleteTask { reply, .. } | Cmd::Correlate { reply, .. } => {
                            let _ = reply.send(false);
                        }
                    }
                }
                return;
            }
            Status::Waiting => {}
        }
        if core.take_buffered(|n, k, v| inst.correlate(n, k, v.clone())) {
            continue;
        }
        let timer = inst.next_timer();
        tokio::select! {
            cmd = rx.recv() => {
                let Some(cmd) = cmd else { return };
                if apply(&mut inst, cmd, &core, key, &tx, start_ms) {
                    return;
                }
            }
            _ = buffered.changed() => {}
            () = async {
                match timer {
                    Some(t) => sleep_until(t).await,
                    None => std::future::pending().await,
                }
            } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{ScopeDef, Tables};

    #[derive(Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
    enum N {
        Start,
        End,
    }

    static T: Tables<N> = Tables {
        element_id: |n| match n {
            N::Start => "Start",
            N::End => "End",
        },
        scopes: &[ScopeDef { start: &[] }],
        boundaries: &[],
        joins: &[],
    };

    struct Tiny;

    impl Process for Tiny {
        type Node = N;
        const ID: &'static str = "tiny";
        fn start(&self) -> &'static [N] {
            &[N::Start]
        }
        fn tables(&self) -> &'static Tables<N> {
            &T
        }
        async fn step(&self, node: N, _: &mut Cx<'_>) -> Result<Step<N>, Fault> {
            Ok(match node {
                N::Start => Step::To(N::End),
                N::End => Step::End,
            })
        }
        fn node_ids(&self) -> &'static [&'static str] {
            &["End", "Start"]
        }
    }

    #[test]
    fn keyed_wrapper_keeps_the_definition_hash() {
        let inner = Arc::new(Tiny);
        let (queue, _) = {
            let keys = Arc::new(Keys::open(1, None));
            let q = Arc::new(Queue {
                keys,
                inner: Mutex::new(QInner::default()),
                notify: Notify::new(),
            });
            (q.clone(), q)
        };
        let keyed = Keyed {
            inner: inner.clone(),
            ctx: JobCtx {
                queue: Arc::new(queue),
                instance: 1,
            },
        };
        assert_eq!(definition_hash(&keyed), definition_hash(&*inner));
    }

    #[test]
    fn keys_continue_above_the_reserved_block() {
        let dir = std::env::temp_dir().join(format!("rt-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = Keys::open(1, Some(&dir));
        let first = a.next();
        let second = a.next();
        assert_eq!(second, first + 1);
        let b = Keys::open(1, Some(&dir));
        assert!(b.next() > second + 900, "restart skips the reserved block");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
