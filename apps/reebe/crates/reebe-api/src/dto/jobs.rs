pub use bpmnkit_c8_types::jobs::*;

pub fn activated_job_from(job: reebe_db::state::jobs::Job) -> ActivatedJob {
    {
        let deadline = job.deadline.map(|d| d.timestamp_millis()).unwrap_or(0);
        ActivatedJob {
            job_key: job.key.to_string(),
            job_type: job.job_type,
            process_instance_key: job.process_instance_key.to_string(),
            element_instance_key: job.element_instance_key.to_string(),
            process_definition_key: job.process_definition_key.to_string(),
            process_definition_id: job.bpmn_process_id,
            process_definition_version: 0,
            element_id: job.element_id,
            retries: job.retries,
            deadline,
            worker: job.worker.unwrap_or_default(),
            custom_headers: job.custom_headers,
            variables: job.variables,
            tenant_id: job.tenant_id,
            kind: "BPMN_ELEMENT".to_string(),
            listener_event_type: None,
            root_process_instance_key: None,
        }
    }
}

pub fn job_dto_from(job: reebe_db::state::jobs::Job) -> JobDto {
    {
        JobDto {
            job_key: job.key.to_string(),
            job_type: job.job_type,
            state: job.state,
            process_instance_key: job.process_instance_key.to_string(),
            element_instance_key: job.element_instance_key.to_string(),
            process_definition_key: job.process_definition_key.to_string(),
            process_definition_id: job.bpmn_process_id,
            element_id: job.element_id,
            retries: job.retries,
            worker: job.worker.unwrap_or_default(),
            deadline: job.deadline.map(|d| d.to_rfc3339()),
            tenant_id: job.tenant_id,
            kind: "BPMN_ELEMENT".to_string(),
            listener_event_type: None,
            root_process_instance_key: None,
            error_code: job.error_code,
            error_message: job.error_message,
            custom_headers: job.custom_headers,
        }
    }
}
