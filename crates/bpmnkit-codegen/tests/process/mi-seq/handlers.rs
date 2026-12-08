use crate::process::Handlers;
use bpmnkit_process_rt::serde_json::json;
use bpmnkit_process_rt::{Job, JobError, Vars};

pub struct App;

fn vars(v: bpmnkit_process_rt::serde_json::Value) -> Vars {
    v.as_object().cloned().unwrap_or_default()
}

impl Handlers for App {
    async fn each(&self, job: Job) -> Result<Vars, JobError> {
        let item = job.vars.get("item").and_then(|v| v.as_i64()).unwrap_or(0);
        let total = job.vars.get("total").and_then(|v| v.as_i64()).unwrap_or(0) + item;
        Ok(vars(json!({ "total": total })))
    }
}
