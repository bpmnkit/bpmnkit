//! landkit core: `.land` source, lossless syntax tree, resolved model, diagnostics, queries and
//! edits. No file system, clock or threads, so it builds for `wasm32-unknown-unknown`.
//!
//! Shared contracts (doc/landkit/03-plan.md §2) live in `source`, `diag`, `model`, `graph` and
//! `ops`; every other module is filled by its stream, so no stream edits this file.

pub mod diag;
pub mod graph;
pub mod model;
pub mod ops;
pub mod source;

pub mod cst;
pub mod fmt;
pub mod lex;
pub mod parse;

pub mod check;
pub mod resolve;
pub mod secret;
pub mod select;

pub mod mermaid;
pub mod views;

pub mod answer;
pub mod query;

pub mod edit;

pub use diag::{Code, Counts, Diagnostic, Fix, Report, Severity};
pub use graph::{VEdge, VNode, ViewGraph};
pub use model::{
    relation_id, slug, BpmnRef, Direction, Element, Kind, Landscape, Meta, Model, Origin, Process,
    Relation, Src, Status, Step, Team, ViewDef,
};
pub use ops::{EditOp, Props};
pub use source::{SourceFile, Span, Workspace};
