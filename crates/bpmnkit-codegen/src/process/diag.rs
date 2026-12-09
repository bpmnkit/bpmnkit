//! Diagnostics: lowering collects all of them instead of stopping at the first.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagKind {
    /// Valid BPMN that the compiler does not support (compensation, listeners, ...).
    Unsupported,
    /// The model is wrong (unparseable FEEL, dangling flow, missing job type, ...).
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diag {
    pub element_id: String,
    pub kind: DiagKind,
    pub msg: String,
}

impl Diag {
    pub fn unsupported(element_id: impl Into<String>, msg: impl Into<String>) -> Self {
        Self {
            element_id: element_id.into(),
            kind: DiagKind::Unsupported,
            msg: msg.into(),
        }
    }

    pub fn invalid(element_id: impl Into<String>, msg: impl Into<String>) -> Self {
        Self {
            element_id: element_id.into(),
            kind: DiagKind::Invalid,
            msg: msg.into(),
        }
    }
}

impl fmt::Display for Diag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.kind {
            DiagKind::Unsupported => "unsupported",
            DiagKind::Invalid => "invalid",
        };
        write!(f, "{kind}: {}: {}", self.element_id, self.msg)
    }
}
