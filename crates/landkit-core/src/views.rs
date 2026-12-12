//! View computation (S3).

use crate::model::{Model, ViewDef};

/// Visible FQNs of a view. S2 stub, replaced by S3: the root elements for automatic views
/// without a scope (`index`; process views look the same here), `[]` otherwise.
pub fn visible(model: &Model, view: &ViewDef) -> Vec<String> {
    // S3
    if view.auto && view.of.is_none() {
        return model
            .elements
            .iter()
            .filter(|(_, e)| e.parent.is_none())
            .map(|(f, _)| f.clone())
            .collect();
    }
    vec![]
}
