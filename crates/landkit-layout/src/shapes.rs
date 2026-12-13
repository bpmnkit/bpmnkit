//! Node shapes by kind (design §9): rectangle, cylinder (store), pill (queue), actor card with a
//! person glyph, secret card with a key glyph, group rectangle (dashed by CSS). Output is the `lk-shape` element plus glyphs.

use landkit_core::Kind;

/// SVG for the outline of a node box. Glyph elements carry `lk-glyph` so tests and CSS can tell
/// them from the shape.
pub fn shape(kind: Kind, x: i32, y: i32, w: i32, h: i32) -> String {
    match kind {
        // The cap is a whole ellipse wound like the body, so non-zero fill keeps it solid.
        Kind::Store => {
            let ry = 10;
            let rx = (w + 1) / 2;
            format!(
                "<path class=\"lk-shape\" d=\"M{x} {t} A{rx} {ry} 0 0 1 {r} {t} V{b} A{rx} {ry} 0 0 1 {x} {b} Z M{x} {t} A{rx} {ry} 0 0 1 {r} {t} A{rx} {ry} 0 0 1 {x} {t}\"/>",
                t = y + ry,
                r = x + w,
                b = y + h - ry,
            )
        }
        Kind::Queue => rect(x, y, w, h, h / 2),
        Kind::Actor => {
            let (cx, cy) = (x + w - 32, y + 24);
            format!(
                "{}<circle class=\"lk-glyph\" cx=\"{cx}\" cy=\"{cy}\" r=\"7\"/><path class=\"lk-glyph\" d=\"M{} {} a11 11 0 0 1 22 0\"/>",
                rect(x, y, w, h, 6),
                cx - 11,
                cy + 20
            )
        }
        // A key: bow ring and a toothed shaft, top left so the centred text stays clear.
        Kind::Secret => {
            let (cx, cy) = (x + 20, y + 18);
            format!(
                "{}<circle class=\"lk-glyph lk-key\" cx=\"{cx}\" cy=\"{cy}\" r=\"5\"/><path class=\"lk-glyph lk-key\" d=\"M{} {cy} H{} M{} {cy} V{} M{} {cy} V{}\"/>",
                rect(x, y, w, h, 6),
                cx + 5,
                cx + 19,
                cx + 15,
                cy + 5,
                cx + 11,
                cy + 4
            )
        }
        _ => rect(x, y, w, h, 6),
    }
}

fn rect(x: i32, y: i32, w: i32, h: i32, rx: i32) -> String {
    format!(
        "<rect class=\"lk-shape\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"{rx}\"/>"
    )
}

/// Compounds are always a plain rectangle; depth shows by nesting.
pub fn compound(x: i32, y: i32, w: i32, h: i32) -> String {
    rect(x, y, w, h, 6)
}
