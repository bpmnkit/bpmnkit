pub use bpmnkit_c8_types::user_tasks::*;

pub fn user_task_dto_from(t: reebe_db::state::user_tasks::UserTask) -> UserTaskDto {
    {
        UserTaskDto {
            user_task_key: t.key.to_string(),
            process_instance_key: t.process_instance_key.to_string(),
            element_instance_key: t.element_instance_key.to_string(),
            process_definition_key: t.process_definition_key.to_string(),
            bpmn_process_id: t.bpmn_process_id,
            element_id: t.element_id,
            state: t.state,
            assignee: t.assignee,
            form_key: t.form_key,
            created_at: t.created_at.to_rfc3339(),
            completed_at: t.completed_at.map(|d| d.to_rfc3339()),
            tenant_id: t.tenant_id,
        }
    }
}
