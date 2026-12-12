//! landkit layout and SVG: integer geometry for one view graph (design §8) and its SVG
//! (plan §2.7). No file system, clock or threads.

pub mod geometry;
pub mod text;

pub mod compound;
pub mod layered;
pub mod route;

pub mod css;
pub mod shapes;
pub mod svg;

pub use geometry::{
    leaf_size, EdgePath, LabelBox, Layout, NodeBox, LEAF, NODE_GAP, PAD, RANK_GAP, SYSTEM,
    TITLE_BAND,
};
pub use text::{clamp_label, label_size, mono_width, LABEL_MAX_CHARS};
