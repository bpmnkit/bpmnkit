//! Layout output and fixed sizes; integers only, so output is identical natively and in WASM.

use landkit_core::Kind;
use serde::Serialize;

/// Node boxes and edge paths in `ViewGraph` order. Origin (0, 0), 24 px outer margin.
#[derive(Serialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct Layout {
    pub width: i32,
    pub height: i32,
    pub nodes: Vec<NodeBox>,
    pub edges: Vec<EdgePath>,
}

/// Absolute, top-left corner.
#[derive(Serialize, Clone, PartialEq, Eq, Debug)]
pub struct NodeBox {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Serialize, Clone, PartialEq, Eq, Debug)]
pub struct EdgePath {
    pub id: String,
    pub points: Vec<(i32, i32)>,
    pub label: Option<LabelBox>,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct LabelBox {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub const LEAF: (i32, i32) = (240, 112);
pub const SYSTEM: (i32, i32) = (280, 120);
/// Secrets are needs, not parts: a smaller card.
pub const SECRET: (i32, i32) = (208, 96);
pub const PAD: i32 = 32;
pub const TITLE_BAND: i32 = 40;
pub const RANK_GAP: i32 = 96;
pub const NODE_GAP: i32 = 48;
pub const MARGIN: i32 = 24;

/// Size of a node drawn collapsed. Groups use the system size; features are never drawn.
pub fn leaf_size(kind: Kind) -> (i32, i32) {
    match kind {
        Kind::System | Kind::Group => SYSTEM,
        Kind::Component | Kind::Store | Kind::Queue | Kind::Actor | Kind::Feature => LEAF,
        Kind::Secret => SECRET,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaf_sizes() {
        assert_eq!(leaf_size(Kind::System), (280, 120));
        assert_eq!(leaf_size(Kind::Group), (280, 120));
        for k in [Kind::Component, Kind::Store, Kind::Queue, Kind::Actor] {
            assert_eq!(leaf_size(k), (240, 112));
        }
    }
}
