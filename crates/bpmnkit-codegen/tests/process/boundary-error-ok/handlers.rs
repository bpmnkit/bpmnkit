use crate::process::Handlers;
use bpmnkit_process_rt::serde_json::json;
use bpmnkit_process_rt::{Job, JobError, Vars};

pub struct App;

fn vars(v: bpmnkit_process_rt::serde_json::Value) -> Vars {
    v.as_object().cloned().unwrap_or_default()
}

impl Handlers for App {
    async fn risky(&self, job: Job) -> Result<Vars, JobError> {
        match job.vars.get("code").and_then(|v| v.as_str()) {
            Some("") | None => Ok(vars(json!({ "done": true }))),
            Some(code) => Err(JobError::Bpmn { code: code.to_owned(), message: "boom".to_owned() }),
        }
    }
}
