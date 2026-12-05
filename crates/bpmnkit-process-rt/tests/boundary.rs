#[macro_use]
mod common;

use std::sync::Arc;
use std::time::Duration;

use bpmnkit_process_rt::*;
use common::vars;
use serde_json::json;
use tokio::time::{sleep, Instant};

nodes!(Node {
    Start,
    Slow,
    Remind,
    Escalate,
    After,
    End,
    Sub,
    Inner,
    Park,
    Boom,
    InnerEnd,
    Caught,
    CatchAll,
});

const fn timer(src: &'static str) -> Trigger {
    Trigger::Timer(Timer::Duration(Arg::Lit(src)))
}

// --- timer boundaries on a task --------------------------------------------------------------

static T_INTERRUPT: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[Boundary {
        attached_to: Node::Slow,
        trigger: timer("PT5S"),
        interrupting: true,
        target: Node::Escalate,
    }],
    joins: &[],
};

static T_CYCLE: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[Boundary {
        attached_to: Node::Slow,
        trigger: Trigger::Timer(Timer::Cycle(Arg::Lit("R2/PT10S"))),
        interrupting: false,
        target: Node::Remind,
    }],
    joins: &[],
};

static T_CYCLE_UNBOUNDED: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[Boundary {
        attached_to: Node::Slow,
        trigger: Trigger::Timer(Timer::Cycle(Arg::Lit("R/PT10S"))),
        interrupting: false,
        target: Node::Remind,
    }],
    joins: &[],
};

/// A service task that takes `work` to finish, with the boundaries of `tables`.
struct SlowTask {
    tables: &'static Tables<Node>,
    work: Duration,
}

impl Process for SlowTask {
    type Node = Node;
    const ID: &'static str = "slow";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        self.tables
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Slow),
            Node::Slow => {
                sleep(self.work).await;
                cx.set("slow_done", json!(true));
                Step::To(Node::After)
            }
            Node::Remind => {
                let n = cx.get("reminders").and_then(|v| v.as_i64()).unwrap_or(0);
                cx.set("reminders", json!(n + 1));
                Step::End
            }
            Node::Escalate => {
                cx.set("escalated", json!(true));
                Step::To(Node::End)
            }
            Node::After => Step::To(Node::End),
            _ => Step::End,
        })
    }
}

async fn run_slow(
    tables: &'static Tables<Node>,
    work: u64,
) -> (Status, Duration, Instance<SlowTask>) {
    let work = Duration::from_secs(work);
    let mut i = Instance::new(Arc::new(SlowTask { tables, work }), vars(json!({})));
    let t0 = Instant::now();
    let s = i.run().await;
    (s, t0.elapsed(), i)
}

#[tokio::test(start_paused = true)]
async fn interrupting_timer_aborts_the_running_step() {
    let (s, took, i) = run_slow(&T_INTERRUPT, 3600).await;
    assert_eq!(s, Status::Completed);
    assert_eq!(took, Duration::from_secs(5));
    assert_eq!(i.trace(), ["Start", "Slow", "Escalate", "End"]);
    assert_eq!(i.vars().get("escalated"), Some(&json!(true)));
    // The aborted handler never got to write.
    assert_eq!(i.vars().get("slow_done"), None);
}

#[tokio::test(start_paused = true)]
async fn boundary_timer_is_disarmed_when_the_task_finishes_first() {
    let (s, took, i) = run_slow(&T_INTERRUPT, 2).await;
    assert_eq!(s, Status::Completed);
    // run() would have waited for a live timer.
    assert_eq!(took, Duration::from_secs(2));
    assert_eq!(i.trace(), ["Start", "Slow", "After", "End"]);
}

#[tokio::test(start_paused = true)]
async fn non_interrupting_cycle_fires_twice_while_the_task_continues() {
    let (s, took, i) = run_slow(&T_CYCLE, 30).await;
    assert_eq!(s, Status::Completed);
    assert_eq!(took, Duration::from_secs(30));
    assert_eq!(i.vars()["reminders"], json!(2));
    assert_eq!(i.vars()["slow_done"], json!(true));
    let reminders = i.trace().iter().filter(|e| **e == "Remind").count();
    assert_eq!(reminders, 2);
    assert_eq!(i.trace().last(), Some(&"End"));
}

#[tokio::test(start_paused = true)]
async fn unbounded_cycle_stops_with_the_task() {
    let (s, took, i) = run_slow(&T_CYCLE_UNBOUNDED, 25).await;
    assert_eq!(s, Status::Completed);
    assert_eq!(took, Duration::from_secs(25));
    assert_eq!(i.vars()["reminders"], json!(2));
}

// --- message boundary on a user task ---------------------------------------------------------

static M_INTERRUPT: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[Boundary {
        attached_to: Node::Slow,
        trigger: Trigger::Message {
            name: Arg::Lit("cancel"),
            key: None,
        },
        interrupting: true,
        target: Node::Escalate,
    }],
    joins: &[],
};

static M_PASSIVE: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[Boundary {
        attached_to: Node::Slow,
        trigger: Trigger::Message {
            name: Arg::Lit("cancel"),
            key: None,
        },
        interrupting: false,
        target: Node::Remind,
    }],
    joins: &[],
};

struct Approval(&'static Tables<Node>);

impl Process for Approval {
    type Node = Node;
    const ID: &'static str = "approval";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        self.0
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Slow),
            Node::Slow => Step::Wait(Wait::UserTask { name: "approve" }, Node::After),
            Node::Remind => {
                let n = cx.get("reminders").and_then(|v| v.as_i64()).unwrap_or(0);
                cx.set("reminders", json!(n + 1));
                Step::End
            }
            Node::Escalate => Step::To(Node::End),
            Node::After => Step::To(Node::End),
            _ => Step::End,
        })
    }
}

#[tokio::test(start_paused = true)]
async fn message_boundary_interrupts_a_user_task() {
    let mut i = Instance::new(Arc::new(Approval(&M_INTERRUPT)), vars(json!({})));
    assert_eq!(i.run().await, Status::Waiting);
    assert_eq!(i.tasks().len(), 1);
    assert!(!i.correlate("other", None, vars(json!({}))));
    assert!(i.correlate("cancel", None, vars(json!({"reason": "late"}))));
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.trace(), ["Start", "Slow", "Escalate", "End"]);
    assert_eq!(i.vars()["reason"], json!("late"));
    assert!(i.tasks().is_empty());
    // Disarmed: nothing listens any more.
    assert!(!i.correlate("cancel", None, vars(json!({}))));
}

#[tokio::test(start_paused = true)]
async fn non_interrupting_message_boundary_leaves_the_task_waiting() {
    let mut i = Instance::new(Arc::new(Approval(&M_PASSIVE)), vars(json!({})));
    assert_eq!(i.run().await, Status::Waiting);
    for _ in 0..2 {
        assert!(i.correlate("cancel", None, vars(json!({}))));
        assert_eq!(i.run().await, Status::Waiting);
    }
    assert_eq!(i.vars()["reminders"], json!(2));
    let task = i.tasks()[0].id;
    assert!(i.complete_task(task, vars(json!({}))));
    assert_eq!(i.run().await, Status::Completed);
    assert!(!i.correlate("cancel", None, vars(json!({}))));
}

// --- boundary on a sub-process; error boundaries ---------------------------------------------

const SUB_SCOPES: &[ScopeDef<Node>] = &[
    ScopeDef { start: &[] },
    ScopeDef {
        start: &[Node::Inner],
    },
];

static S_TIMER: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: SUB_SCOPES,
    boundaries: &[Boundary {
        attached_to: Node::Sub,
        trigger: timer("PT1H"),
        interrupting: true,
        target: Node::Escalate,
    }],
    joins: &[],
};

/// The catch-all is listed first: an exact code must still win.
static S_ERRORS: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: SUB_SCOPES,
    boundaries: &[
        Boundary {
            attached_to: Node::Sub,
            trigger: Trigger::Error(None),
            interrupting: true,
            target: Node::CatchAll,
        },
        Boundary {
            attached_to: Node::Sub,
            trigger: Trigger::Error(Some("E1")),
            interrupting: true,
            target: Node::Caught,
        },
    ],
    joins: &[],
};

static S_EXACT_ONLY: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: SUB_SCOPES,
    boundaries: &[Boundary {
        attached_to: Node::Sub,
        trigger: Trigger::Error(Some("E1")),
        interrupting: true,
        target: Node::Caught,
    }],
    joins: &[],
};

/// Start -> Sub { Inner forks into Park (user task) and Boom (throws `code`) } -> After.
struct Nested {
    tables: &'static Tables<Node>,
    code: &'static str,
    /// Throw through a failing job instead of an error end event.
    via_fault: bool,
}

impl Process for Nested {
    type Node = Node;
    const ID: &'static str = "nested";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        self.tables
    }
    async fn step(&self, node: Node, _: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Sub),
            Node::Sub => Step::Enter(ScopeId(1), Node::After),
            Node::Inner => Step::Fork(&[Node::Park, Node::Boom]),
            Node::Park => Step::Wait(Wait::UserTask { name: "park" }, Node::InnerEnd),
            Node::Boom if self.via_fault => {
                return Err(JobError::Bpmn {
                    code: self.code.into(),
                    message: "boom".into(),
                }
                .into())
            }
            Node::Boom => Step::Throw(self.code.into()),
            Node::Caught | Node::CatchAll | Node::After | Node::Escalate => Step::To(Node::End),
            _ => Step::End,
        })
    }
}

/// Same shape as `Nested` but the inner scope only parks on a user task.
struct Parked(&'static Tables<Node>);

impl Process for Parked {
    type Node = Node;
    const ID: &'static str = "parked";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        self.0
    }
    async fn step(&self, node: Node, _: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Sub),
            Node::Sub => Step::Enter(ScopeId(1), Node::After),
            Node::Inner => Step::Wait(Wait::UserTask { name: "inner" }, Node::InnerEnd),
            Node::Escalate | Node::After => Step::To(Node::End),
            _ => Step::End,
        })
    }
}

#[tokio::test(start_paused = true)]
async fn interrupting_boundary_on_a_sub_process_cancels_inner_tokens() {
    let mut i = Instance::new(Arc::new(Parked(&S_TIMER)), vars(json!({})));
    let t0 = Instant::now();
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(t0.elapsed(), Duration::from_secs(3600));
    assert_eq!(i.trace(), ["Start", "Sub", "Inner", "Escalate", "End"]);
    assert!(i.tasks().is_empty());
}

#[tokio::test(start_paused = true)]
async fn sub_process_boundary_is_disarmed_when_the_scope_completes() {
    let mut i = Instance::new(Arc::new(Parked(&S_TIMER)), vars(json!({})));
    let r = tokio::time::timeout(Duration::from_secs(1), i.run()).await;
    assert!(r.is_err(), "the timer is still pending");
    let task = i.tasks()[0].id;
    assert!(i.complete_task(task, vars(json!({}))));
    let t0 = Instant::now();
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(t0.elapsed(), Duration::ZERO);
    assert_eq!(
        i.trace(),
        ["Start", "Sub", "Inner", "InnerEnd", "After", "End"]
    );
}

async fn run_nested(
    tables: &'static Tables<Node>,
    code: &'static str,
    via_fault: bool,
) -> (Status, Instance<Nested>) {
    let mut i = Instance::new(
        Arc::new(Nested {
            tables,
            code,
            via_fault,
        }),
        vars(json!({})),
    );
    let s = i.run().await;
    (s, i)
}

#[tokio::test(start_paused = true)]
async fn thrown_error_is_caught_by_exact_code_over_catch_all() {
    for via_fault in [false, true] {
        let (s, i) = run_nested(&S_ERRORS, "E1", via_fault).await;
        assert_eq!(s, Status::Completed, "via_fault={via_fault}");
        assert_eq!(
            i.trace(),
            ["Start", "Sub", "Inner", "Park", "Boom", "Caught", "End"],
            "via_fault={via_fault}"
        );
        // The sibling token inside the sub-process was cancelled with it.
        assert!(i.tasks().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn thrown_error_falls_back_to_the_catch_all() {
    for via_fault in [false, true] {
        let (s, i) = run_nested(&S_ERRORS, "E2", via_fault).await;
        assert_eq!(s, Status::Completed);
        assert_eq!(i.trace().last(), Some(&"End"));
        assert!(i.trace().contains(&"CatchAll"));
        assert!(!i.trace().contains(&"Caught"));
    }
}

#[tokio::test(start_paused = true)]
async fn uncaught_error_fails_the_instance() {
    for via_fault in [false, true] {
        let (s, _) = run_nested(&S_EXACT_ONLY, "E2", via_fault).await;
        assert_eq!(
            s,
            Status::Failed(Fault::Incident("uncaught BPMN error E2".into()))
        );
    }
}

// --- boundaries on the throwing node itself --------------------------------------------------

static TASK_ERRORS: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[Boundary {
        attached_to: Node::Slow,
        trigger: Trigger::Error(Some("E")),
        interrupting: true,
        target: Node::Caught,
    }],
    joins: &[],
};

struct Failing {
    /// Error end event on the node that also has a boundary: the boundary must not catch it.
    as_end_event: bool,
}

impl Process for Failing {
    type Node = Node;
    const ID: &'static str = "failing";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TASK_ERRORS
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Slow),
            Node::Slow if self.as_end_event => Step::Throw("E".into()),
            Node::Slow => {
                cx.set("dirty", json!(true));
                return Err(JobError::Bpmn {
                    code: "E".into(),
                    message: "no".into(),
                }
                .into());
            }
            Node::Caught => Step::To(Node::End),
            _ => Step::End,
        })
    }
}

#[tokio::test(start_paused = true)]
async fn job_bpmn_error_is_caught_by_the_tasks_own_boundary() {
    let mut i = Instance::new(
        Arc::new(Failing {
            as_end_event: false,
        }),
        vars(json!({})),
    );
    assert_eq!(i.run().await, Status::Completed);
    assert_eq!(i.trace(), ["Start", "Slow", "Caught", "End"]);
    assert_eq!(
        i.vars().get("dirty"),
        None,
        "writes of a failed step are discarded"
    );
}

#[tokio::test(start_paused = true)]
async fn error_end_event_does_not_use_its_own_boundaries() {
    let mut i = Instance::new(Arc::new(Failing { as_end_event: true }), vars(json!({})));
    assert_eq!(
        i.run().await,
        Status::Failed(Fault::Incident("uncaught BPMN error E".into()))
    );
}

// --- retries ---------------------------------------------------------------------------------

static T_RETRY_BOUNDARY: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[Boundary {
        attached_to: Node::Slow,
        trigger: timer("PT2S"),
        interrupting: true,
        target: Node::Escalate,
    }],
    joins: &[],
};

static T_NONE: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[],
    joins: &[],
};

struct Flaky {
    tables: &'static Tables<Node>,
    retries: u32,
    /// Attempts up to and including this one fail.
    fail_until: u32,
    backoff: Option<Duration>,
}

impl Process for Flaky {
    type Node = Node;
    const ID: &'static str = "flaky";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        self.tables
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        Ok(match node {
            Node::Start => Step::To(Node::Slow),
            Node::Slow => {
                let job = cx.job("flaky", self.retries);
                assert_eq!(job.attempt, cx.attempt());
                cx.set("dirty", json!(true));
                if cx.attempt() <= self.fail_until {
                    return Err(JobError::Fail {
                        message: format!("attempt {}", cx.attempt()),
                        backoff: self.backoff,
                    }
                    .into());
                }
                cx.set("attempt", json!(cx.attempt()));
                Step::To(Node::End)
            }
            Node::Escalate => Step::To(Node::End),
            _ => Step::End,
        })
    }
}

async fn run_flaky(p: Flaky) -> (Status, Duration, Instance<Flaky>) {
    let mut i = Instance::new(Arc::new(p), vars(json!({})));
    let t0 = Instant::now();
    let s = i.run().await;
    (s, t0.elapsed(), i)
}

#[tokio::test(start_paused = true)]
async fn failing_job_is_retried_with_doubling_backoff() {
    let (s, took, i) = run_flaky(Flaky {
        tables: &T_NONE,
        retries: 3,
        fail_until: 2,
        backoff: None,
    })
    .await;
    assert_eq!(s, Status::Completed);
    // 1 s after the first failure, 2 s after the second.
    assert_eq!(took, Duration::from_secs(3));
    assert_eq!(i.trace(), ["Start", "Slow", "Slow", "Slow", "End"]);
    assert_eq!(i.vars()["attempt"], json!(3));
}

#[tokio::test(start_paused = true)]
async fn failing_job_fails_the_instance_when_retries_are_used_up() {
    let (s, took, i) = run_flaky(Flaky {
        tables: &T_NONE,
        retries: 2,
        fail_until: 2,
        backoff: None,
    })
    .await;
    assert_eq!(
        s,
        Status::Failed(Fault::Job(JobError::Fail {
            message: "attempt 2".into(),
            backoff: None
        }))
    );
    assert_eq!(took, Duration::from_secs(1));
    assert_eq!(i.trace(), ["Start", "Slow", "Slow"]);
    assert_eq!(i.vars().get("dirty"), None);
}

#[tokio::test(start_paused = true)]
async fn explicit_backoff_overrides_the_default_and_the_default_is_capped() {
    let (_, took, _) = run_flaky(Flaky {
        tables: &T_NONE,
        retries: 2,
        fail_until: 1,
        backoff: Some(Duration::from_secs(90)),
    })
    .await;
    assert_eq!(took, Duration::from_secs(90));

    // 1 + 2 + 4 + 8 + 16 + 32 + 60 + 60 + 60 seconds before the tenth attempt.
    let (s, took, _) = run_flaky(Flaky {
        tables: &T_NONE,
        retries: 10,
        fail_until: 9,
        backoff: None,
    })
    .await;
    assert_eq!(s, Status::Completed);
    assert_eq!(took, Duration::from_secs(243));
}

#[tokio::test(start_paused = true)]
async fn zero_retries_fail_on_the_first_failure() {
    let (s, took, i) = run_flaky(Flaky {
        tables: &T_NONE,
        retries: 0,
        fail_until: 1,
        backoff: None,
    })
    .await;
    assert!(matches!(
        s,
        Status::Failed(Fault::Job(JobError::Fail { .. }))
    ));
    assert_eq!(took, Duration::ZERO);
    assert_eq!(i.trace(), ["Start", "Slow"]);
}

#[tokio::test(start_paused = true)]
async fn boundary_timer_interrupts_while_waiting_for_a_retry() {
    let (s, took, i) = run_flaky(Flaky {
        tables: &T_RETRY_BOUNDARY,
        retries: 5,
        fail_until: 99,
        backoff: None,
    })
    .await;
    assert_eq!(s, Status::Completed);
    assert_eq!(took, Duration::from_secs(2));
    assert_eq!(i.trace(), ["Start", "Slow", "Slow", "Escalate", "End"]);
}
