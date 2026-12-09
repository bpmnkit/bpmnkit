use crate::process::Handlers;
use bpmnkit_process_rt::serde_json::json;
use bpmnkit_process_rt::{Job, JobError, Vars};

pub struct App;

fn vars(v: bpmnkit_process_rt::serde_json::Value) -> Vars {
    v.as_object().cloned().unwrap_or_default()
}

impl Handlers for App {
    async fn try_(&self, job: Job) -> Result<Vars, JobError> {
        let n = job.vars.get("n").and_then(|v| v.as_i64()).unwrap_or(0) + 1;
        Ok(vars(json!({ "n": n, "retry": n < 3 })))
    }
}
