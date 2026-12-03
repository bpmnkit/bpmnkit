use crate::process::Handlers;
use bpmnkit_process_rt::serde_json::json;
use bpmnkit_process_rt::{Job, JobError, Vars};

pub struct App;

fn vars(v: bpmnkit_process_rt::serde_json::Value) -> Vars {
    v.as_object().cloned().unwrap_or_default()
}

impl Handlers for App {
    async fn finalize(&self, job: Job) -> Result<Vars, JobError> {
        Ok(vars(json!({ "finalized": true })))
    }
}
