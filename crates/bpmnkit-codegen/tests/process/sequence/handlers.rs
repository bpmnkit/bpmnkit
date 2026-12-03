use crate::process::Handlers;
use bpmnkit_process_rt::serde_json::json;
use bpmnkit_process_rt::{Job, JobError, Vars};

pub struct App;

fn vars(v: bpmnkit_process_rt::serde_json::Value) -> Vars {
    v.as_object().cloned().unwrap_or_default()
}

impl Handlers for App {
    async fn do_work(&self, job: Job) -> Result<Vars, JobError> {
        let id = job.vars.get("id").cloned().unwrap_or_default();
        let mode = job.vars.get("mode").cloned().unwrap_or_default();
        Ok(vars(json!({ "result": format!("{id}-{mode}-{}", job.headers.len()) })))
    }
}
