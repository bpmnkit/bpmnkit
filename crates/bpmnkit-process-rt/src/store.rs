//! Snapshots and where they are kept. Part B fills these in.

use std::path::PathBuf;

/// The serialisable state of an instance.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {}

pub trait Store: Send + Sync {}

#[derive(Debug, Default)]
pub struct MemoryStore {}

#[derive(Debug)]
pub struct JsonFileStore {
    pub dir: PathBuf,
}

impl Store for MemoryStore {}
impl Store for JsonFileStore {}
