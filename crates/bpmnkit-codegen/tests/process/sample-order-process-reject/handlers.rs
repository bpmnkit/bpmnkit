use crate::process::Handlers;
use bpmnkit_process_rt::serde_json::json;
use bpmnkit_process_rt::{Job, JobError, Vars};

pub struct App;

fn vars(v: bpmnkit_process_rt::serde_json::Value) -> Vars {
    v.as_object().cloned().unwrap_or_default()
}

impl Handlers for App {
    async fn validate(&self, job: Job) -> Result<Vars, JobError> {
        Ok(vars(json!({ "validated": true })))
    }
    async fn process(&self, job: Job) -> Result<Vars, JobError> {
        Ok(vars(json!({ "outcome": "processed" })))
    }
    async fn reject(&self, job: Job) -> Result<Vars, JobError> {
        Ok(vars(json!({ "outcome": "rejected" })))
    }
    async fn notify(&self, job: Job) -> Result<Vars, JobError> {
        let outcome = job.vars.get("outcome").cloned().unwrap_or_default();
        Ok(vars(json!({ "notified": outcome })))
    }
}
