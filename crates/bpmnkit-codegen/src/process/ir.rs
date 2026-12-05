//! `ProcessIr`: the contract between lowering and the emitter (design §2).
//!
//! Deterministic by construction: `Vec` only, ids are indices assigned in document order
//! (a sub-process node is followed by the nodes of its scope).

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u32);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScopeId(pub u32);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExprId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExprKind {
    /// Source was `=...`, parse-checked at lowering time.
    Feel,
    /// Plain text: a static string value, never parsed.
    Literal,
}

/// One entry of the deduplicated expression table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    /// Without the leading `=` for FEEL.
    pub source: String,
    pub kind: ExprKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProcessIr {
    pub id: String,
    pub name: Option<String>,
    pub nodes: Vec<Node>,
    /// `scopes[0]` is the process itself.
    pub scopes: Vec<Scope>,
    /// Entry points: none, timer and message start events of the process.
    pub start: Vec<Start>,
    /// Distinct message names the process catches, sorted.
    pub messages: Vec<String>,
    /// Distinct decision ids called by business rule tasks, sorted.
    pub decisions: Vec<String>,
    pub exprs: Vec<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scope {
    pub id: ScopeId,
    pub parent: Option<ScopeId>,
    /// The sub-process node; `None` for the process scope.
    pub owner: Option<NodeId>,
    pub start: Vec<NodeId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Start {
    pub node: NodeId,
    pub kind: StartKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StartKind {
    None,
    Timer(Timer),
    Message { name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timer {
    Duration(ExprId),
    Date(ExprId),
    /// ISO 8601 repeating interval (`R3/PT10S`) or a FEEL expression; cron is unsupported.
    Cycle(ExprId),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: NodeId,
    pub bpmn_id: String,
    pub name: Option<String>,
    pub scope: ScopeId,
    pub kind: NodeKind,
    pub out: Vec<Flow>,
    pub boundaries: Vec<Boundary>,
    pub input: Vec<IoMap>,
    pub output: Vec<IoMap>,
    pub mi: Option<Mi>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IoMap {
    pub expr: ExprId,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    /// Passes the token on: none start, task, manual task, merge, none throw.
    Pass,
    Job {
        ty: String,
        retries: Option<String>,
        headers: Vec<(String, String)>,
    },
    Script {
        expr: ExprId,
        result: String,
    },
    Decision {
        decision_id: String,
        result: String,
    },
    UserTask {
        form: Option<String>,
        assignee: Option<String>,
        candidate_groups: Option<String>,
        candidate_users: Option<String>,
    },
    Xor,
    AndFork,
    AndJoin {
        arity: u32,
    },
    OrFork,
    /// The join fires when no token is live in `upstream` (sorted, same scope).
    OrJoin {
        upstream: Vec<NodeId>,
    },
    /// `out` are the catch events that race.
    EventGw,
    CatchTimer(Timer),
    CatchMessage {
        name: String,
        key: Option<ExprId>,
    },
    /// Message throw / end / send task: a job. No `out` means the path ends here.
    Throw {
        ty: String,
        retries: Option<String>,
        headers: Vec<(String, String)>,
    },
    SubProcess {
        scope: ScopeId,
    },
    Call {
        process_id: String,
        propagate_all_child: bool,
        propagate_all_parent: bool,
    },
    End,
    Terminate,
    ErrorEnd {
        code: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Flow {
    pub target: NodeId,
    pub cond: Option<ExprId>,
    pub default: bool,
}

/// A boundary event of the node it is stored on. `node` is the event's own `Pass` node,
/// which carries the outgoing flows (several flows and ioMapping then work unchanged).
#[derive(Debug, Clone, PartialEq)]
pub struct Boundary {
    pub node: NodeId,
    pub kind: BoundaryKind,
    pub interrupting: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BoundaryKind {
    Timer(Timer),
    Message {
        name: String,
        key: Option<ExprId>,
    },
    /// `None` catches every error.
    Error {
        code: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mi {
    pub sequential: bool,
    pub input_collection: ExprId,
    pub input_element: Option<String>,
    pub output_collection: Option<String>,
    pub output_element: Option<ExprId>,
    pub completion: Option<ExprId>,
}
