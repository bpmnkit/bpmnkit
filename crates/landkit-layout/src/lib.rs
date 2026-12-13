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

pub use compound::layout;
pub use css::VIEW_CSS;
pub use geometry::{
    leaf_size, EdgePath, LabelBox, Layout, NodeBox, LEAF, NODE_GAP, PAD, RANK_GAP, SECRET, SYSTEM,
    TITLE_BAND,
};
pub use svg::{layout_json, render_svg, SvgOptions};
pub use text::{
    chars_fit, clamp_label, edge_label_size, edge_label_text, label_size, mono_width, wrap,
    LABEL_MAX_CHARS,
};
