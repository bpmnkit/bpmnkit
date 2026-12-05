pub use bpmnkit_c8_types::messages::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_name_accepts_the_camunda_8_v2_name() {
        let body = serde_json::json!({ "name": "ci-passed", "correlationKey": "42" });
        let publish: PublishMessageRequest = serde_json::from_value(body.clone()).unwrap();
        assert_eq!(publish.message_name, "ci-passed");
        let correlate: CorrelateMessageRequest = serde_json::from_value(body).unwrap();
        assert_eq!(correlate.message_name, "ci-passed");

        let old: PublishMessageRequest =
            serde_json::from_value(serde_json::json!({ "messageName": "ci-passed" })).unwrap();
        assert_eq!(old.message_name, "ci-passed");
    }
}
