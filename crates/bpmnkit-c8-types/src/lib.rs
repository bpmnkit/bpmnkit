//! Camunda 8 REST v2 DTOs shared by the reebe engine and compiled BPMN apps.
//!
//! Field names and serde attributes are the wire format; every type derives
//! `Serialize + Deserialize + Debug + Clone` so a gateway can parse responses too.
//! [`key`] holds the Zeebe key layout (partition in the high bits).

pub mod deployments;
pub mod jobs;
pub mod key;
pub mod messages;
pub mod page;
pub mod problem;
pub mod process_instances;
pub mod search;
pub mod system;
pub mod user_tasks;
