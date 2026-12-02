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
