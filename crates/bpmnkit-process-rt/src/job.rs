//! What a handler receives and how it fails.

use std::time::Duration;

use crate::vars::Vars;

/// One execution of a service-task handler.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub job_type: &'static str,
    pub element_id: &'static str,
    /// 1-based; grows with each retry of the same step.
    pub attempt: u32,
    pub retries: u32,
    /// The variables visible to the task, including the step's own pending writes.
    pub vars: Vars,
    pub headers: &'static [(&'static str, &'static str)],
}

impl Job {
    pub fn with_headers(mut self, headers: &'static [(&'static str, &'static str)]) -> Self {
        self.headers = headers;
        self
    }
}

/// A handler failure.
#[derive(Debug, Clone, PartialEq)]
pub enum JobError {
    /// Retried until the job's retries are used up. `backoff` overrides the default delay.
    Fail {
        message: String,
        backoff: Option<Duration>,
    },
    /// A BPMN error, caught by an error boundary.
    Bpmn { code: String, message: String },
}

impl std::fmt::Display for JobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JobError::Fail { message, .. } => write!(f, "job failed: {message}"),
            JobError::Bpmn { code, message } => write!(f, "bpmn error {code}: {message}"),
        }
    }
}

impl std::error::Error for JobError {}

/// What a parked job hands back: the engine's queue resolves `rx` when a worker completes,
/// fails or throws on it. Dropping `guard` withdraws the job from the queue.
pub(crate) struct Parked {
    pub rx: tokio::sync::oneshot::Receiver<Result<Vars, JobError>>,
    pub guard: Box<dyn Send + Sync>,
}

/// The external job queue an engine serves (`/v2/jobs/activation`), without its generics.
pub(crate) trait JobPark: Send + Sync + 'static {
    fn park(&self, instance: i64, job: Job) -> Parked;
}

/// Where a step runs under an engine: the queue and the owning instance's key.
#[derive(Clone)]
#[cfg_attr(not(feature = "http"), allow(dead_code))]
pub(crate) struct JobCtx {
    pub queue: std::sync::Arc<dyn JobPark>,
    pub instance: i64,
}

tokio::task_local! {
    /// Set by the engine around each `step`. A task-local rather than a `Cx` field so the
    /// scheduler and the generated code stay untouched.
    pub(crate) static CURRENT: JobCtx;
}

impl Job {
    /// Hands the job to an external worker (the C8 `/v2/jobs/activation` API) and waits for its
    /// outcome: completion variables, or a failure/BPMN error as [`JobError`]. Outside an engine
    /// there is no queue, so it fails (and, as a plain failure, is retried like any other).
    ///
    /// If the step is dropped while waiting (instance cancelled), the job leaves the queue.
    pub async fn external(self) -> Result<Vars, JobError> {
        let Ok(ctx) = CURRENT.try_with(JobCtx::clone) else {
            return Err(JobError::Fail {
                message: "no external job queue (not running under the C8 server)".into(),
                backoff: None,
            });
        };
        let Parked { rx, guard: _guard } = ctx.queue.park(ctx.instance, self);
        rx.await.unwrap_or_else(|_| {
            Err(JobError::Fail {
                message: "job queue closed".into(),
                backoff: None,
            })
        })
    }
}
