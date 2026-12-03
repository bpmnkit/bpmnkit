//! Runtime for BPMN processes compiled to Rust by `bpmnkit compile`. Generated code implements
//! [`Process`]; [`Instance`] drives its tokens. Not an engine: there is no process model here.

pub mod api;
mod boundary;
pub mod cli;
#[cfg(feature = "http")]
pub mod http;
pub mod io;
mod job;
mod join;
mod multi;
mod sched;
mod scope;
mod store;
mod vars;
mod wait;

pub use api::*;
pub use sched::{Instance, Status, UserTask};
pub use store::{definition_hash, JsonFileStore, MemoryStore, Snapshot, Store};
/// Re-exported so generated crates need no direct dependency on them.
pub use {serde, serde_json};
