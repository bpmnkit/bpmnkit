//! landkit BPMN bridge: binds `process` steps to `.bpmn` files (job types, `landkit:uses`),
//! lists links of one file and suggests `process` blocks. Filled by S6.

pub mod bind;
pub mod links;
pub mod scan;
