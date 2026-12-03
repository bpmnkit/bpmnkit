//! The contract between a generated `process.rs` and the runtime. Generated code implements
//! [`Process`]; everything else here is data it hands back to the scheduler.
//!
//! Everything a generated crate puts in `static`/`const` tables ([`Wait`], [`Boundary`],
//! [`JoinDef`], …) is const-constructible: FEEL that must run at wait time (timer values,
//! correlation keys) is an [`Arg`] the runtime evaluates in the token's scope.

use std::future::Future;
use std::hash::Hash;
use std::sync::LazyLock;

use bpmnkit_feel::Expression;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub use crate::job::{Job, JobError};
pub use crate::vars::{Cx, Vars};

/// A FEEL expression parsed on first use: `static E0: Expr = LazyLock::new(|| parse(..))`.
pub type Expr = LazyLock<Expression>;

/// A static scope (process body, embedded sub-process, multi-instance body). Index into
/// [`Tables::scopes`]; [`ScopeId::ROOT`] is the process itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ScopeId(pub u32);

impl ScopeId {
    pub const ROOT: ScopeId = ScopeId(0);
}

/// A converging gateway. Index into [`Tables::joins`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct JoinId(pub u32);

/// A compiled process. One implementation per executable BPMN process.
pub trait Process: Send + Sync + 'static {
    type Node: Copy + Eq + Hash + Serialize + DeserializeOwned + Send + Sync + 'static;
    /// The BPMN process id.
    const ID: &'static str;
    /// Nodes a new instance starts tokens at (none start events of the root scope).
    fn start(&self) -> &'static [Self::Node];
    fn tables(&self) -> &'static Tables<Self::Node>;
    /// Runs one node. Variable writes go to `cx` and are applied when the step returns.
    fn step(
        &self,
        node: Self::Node,
        cx: &mut Cx<'_>,
    ) -> impl Future<Output = Result<Step<Self::Node>, Fault>> + Send;
    /// Element ids of every node, sorted. Part of the definition hash a snapshot records, so a
    /// snapshot is refused by a build of a different definition. Default: none (the hash then
    /// covers only the id and the tables).
    fn node_ids(&self) -> &'static [&'static str] {
        &[]
    }
    /// Job types of the process's service-like tasks, known at compile time, so a gateway can
    /// route activations before any job has been parked. Default: none.
    fn job_types(&self) -> &'static [&'static str] {
        &[]
    }
    /// Literal message names of the process's message catch events and receive tasks, for the
    /// same routing reason as [`Process::job_types`]. Default: none.
    fn message_names(&self) -> &'static [&'static str] {
        &[]
    }
    /// Output mapping of a node the runtime completes itself: a waiting node (user task, catch
    /// event) maps the completion variables, a sub-process or call activity maps its scope's
    /// variables into the parent. `None`: completion variables are merged as they are.
    fn output_map(&self, _node: Self::Node) -> Option<crate::io::Mapping> {
        None
    }
    /// A call activity that does not propagate child variables: variables first written inside
    /// it stay in its scope instead of reaching the root.
    fn isolated(&self, _node: Self::Node) -> bool {
        false
    }
    /// The BPMN document the process was compiled from (`resources/process.bpmn`), served at
    /// `/v2/process-definitions/{key}/xml` and compared on `POST /v2/deployments`. Default: none.
    fn bpmn_xml(&self) -> Option<&'static str> {
        None
    }
}

/// What a token does after its node ran.
#[derive(Debug, Clone, PartialEq)]
pub enum Step<N: 'static> {
    /// Moves to the next node.
    To(N),
    /// One token per node (parallel or inclusive fork; the inclusive fork filters by condition
    /// and returns [`Step::ForkDyn`]).
    Fork(&'static [N]),
    ForkDyn(Vec<N>),
    /// Arrives at a join; when it fires, one token continues at `N`.
    Join(JoinId, N),
    /// Waits at the current node, then continues at `N`. Boundaries of the current node are live.
    Wait(Wait, N),
    /// Event-based gateway: the first wait to fire wins, the others are dropped.
    Race(&'static [(Wait, N)]),
    /// Starts a child scope instance at its start nodes; when it has no tokens left, the token
    /// continues at `N` in this scope. Boundaries of the current node are live meanwhile.
    Enter(ScopeId, N),
    /// Multi-instance activity: one child scope instance per item.
    Multi(MultiSpec<N>),
    /// The token is consumed. A scope instance without tokens completes.
    End,
    /// Ends every token of the current scope instance (terminate end event); the scope completes.
    Terminate,
    /// BPMN error (error end event): caught by the nearest error boundary up the scope chain.
    Throw(String),
}

/// A literal or a FEEL expression, evaluated by the runtime in the token's scope.
#[derive(Debug, Clone, Copy)]
pub enum Arg {
    Lit(&'static str),
    Expr(&'static Expr),
}

/// Expressions compare by identity: they are `static`s and `Expression` has no equality.
impl PartialEq for Arg {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Arg::Lit(a), Arg::Lit(b)) => a == b,
            (Arg::Expr(a), Arg::Expr(b)) => std::ptr::eq(*a, *b),
            _ => false,
        }
    }
}

/// Timer definitions. Values are ISO 8601 strings or FEEL temporal values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Timer {
    /// `PT5M` or a FEEL duration.
    Duration(Arg),
    /// `2026-12-24T18:00:00Z` or a FEEL date and time.
    Date(Arg),
    /// `R3/PT10S`; a catch event fires on the first repetition, a non-interrupting boundary on each.
    Cycle(Arg),
}

/// Something a token waits for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wait {
    Timer(Timer),
    /// Message subscription; `key: None` matches any correlation key.
    Message {
        name: Arg,
        key: Option<Arg>,
    },
    /// A user (or manual) task; completed through the instance API with result variables.
    UserTask {
        name: &'static str,
    },
}

#[derive(Debug, Clone)]
pub struct MultiSpec<N: 'static> {
    /// Scope run once per item; its tokens start at its [`ScopeDef::start`].
    pub body: ScopeId,
    /// The evaluated `inputCollection`.
    pub items: Vec<serde_json::Value>,
    pub sequential: bool,
    /// `inputElement`: local variable holding the item in each body instance.
    pub element: Option<&'static str>,
    pub output: Option<MultiOutput>,
    /// `completionCondition`, checked after each body instance completes.
    pub completion: Option<&'static Expr>,
    /// Continuation once all (or enough) body instances completed.
    pub next: N,
}

impl<N: PartialEq> PartialEq for MultiSpec<N> {
    fn eq(&self, other: &Self) -> bool {
        self.body == other.body
            && self.items == other.items
            && self.sequential == other.sequential
            && self.element == other.element
            && self.output == other.output
            && self.completion.map(std::ptr::from_ref) == other.completion.map(std::ptr::from_ref)
            && self.next == other.next
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MultiOutput {
    /// `outputCollection`: variable set on the activity's scope, items in input order.
    pub collection: &'static str,
    /// `outputElement`, evaluated in each body instance when it completes.
    pub element: &'static Expr,
}

impl PartialEq for MultiOutput {
    fn eq(&self, other: &Self) -> bool {
        self.collection == other.collection && std::ptr::eq(self.element, other.element)
    }
}

/// Static structure emitted next to `step`.
#[derive(Debug)]
pub struct Tables<N: 'static> {
    /// BPMN element id of a node, for traces and user-task/incident reports.
    pub element_id: fn(N) -> &'static str,
    /// Indexed by [`ScopeId`]. Entry 0 is the root; its `start` is [`Process::start`].
    pub scopes: &'static [ScopeDef<N>],
    pub boundaries: &'static [Boundary<N>],
    /// Indexed by [`JoinId`].
    pub joins: &'static [JoinDef<N>],
}

#[derive(Debug)]
pub struct ScopeDef<N: 'static> {
    pub start: &'static [N],
}

#[derive(Debug)]
pub struct Boundary<N: 'static> {
    pub attached_to: N,
    pub trigger: Trigger,
    pub interrupting: bool,
    /// First node after the boundary event, in the scope of `attached_to`.
    pub target: N,
}

#[derive(Debug, Clone, Copy)]
pub enum Trigger {
    Timer(Timer),
    Message {
        name: Arg,
        key: Option<Arg>,
    },
    /// Error code; `None` catches every error. Always interrupting.
    Error(Option<&'static str>),
}

#[derive(Debug)]
pub enum JoinDef<N: 'static> {
    /// Fires after `arity` arrivals in the same scope instance.
    Parallel { arity: u32 },
    /// Fires when no token of the scope instance sits on a node that can still reach the join.
    Inclusive { upstream: &'static [N] },
}

/// A step failure that is not a BPMN error.
#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// A handler failed. `Fail` is retried up to the job's retries; `Bpmn` is thrown like
    /// [`Step::Throw`] from the failing node.
    Job(JobError),
    /// The instance cannot continue (bad variable, uncaught error, …).
    Incident(String),
}

impl From<JobError> for Fault {
    fn from(e: JobError) -> Self {
        Fault::Job(e)
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fault::Job(e) => write!(f, "{e}"),
            Fault::Incident(m) => write!(f, "incident: {m}"),
        }
    }
}

impl std::error::Error for Fault {}
