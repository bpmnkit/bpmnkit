//! Text metrics for the mono label font: a fixed 0.6 em advance, so no font file is needed.

/// Edge labels show at most this many chars; longer ones end in `…` within the limit.
pub const LABEL_MAX_CHARS: usize = 28;
const LABEL_PX: i32 = 12;
const LABEL_PAD_X: i32 = 8;
const LABEL_H: i32 = 20;

/// `ceil(chars * px * 6 / 10)`.
pub fn mono_width(chars: usize, px: i32) -> i32 {
    let n = chars as i32 * px * 6;
    (n + 9) / 10
}

/// The label text as drawn: at most [`LABEL_MAX_CHARS`] chars, the last one `…` when cut.
pub fn clamp_label(text: &str) -> String {
    if text.chars().count() <= LABEL_MAX_CHARS {
        return text.to_string();
    }
    let mut s: String = text.chars().take(LABEL_MAX_CHARS - 1).collect();
    s.push('…');
    s
}

/// Box of an edge label: 12 px mono, 8 px padding each side, 20 px high.
pub fn label_size(text: &str) -> (i32, i32) {
    let chars = clamp_label(text).chars().count();
    (mono_width(chars, LABEL_PX) + 2 * LABEL_PAD_X, LABEL_H)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_width_rounds_up() {
        assert_eq!(mono_width(0, 12), 0);
        assert_eq!(mono_width(1, 12), 8); // 7.2
        assert_eq!(mono_width(10, 12), 72);
        assert_eq!(mono_width(3, 11), 20); // 19.8
        assert_eq!(mono_width(5, 10), 30);
    }

    #[test]
    fn label_sizes() {
        assert_eq!(label_size("charge card"), (mono_width(11, 12) + 16, 20));
        assert_eq!(label_size(""), (16, 20));
        let long = "a very long label that never ends";
        assert_eq!(clamp_label(long).chars().count(), 28);
        assert!(clamp_label(long).ends_with('…'));
        assert_eq!(label_size(long), (mono_width(28, 12) + 16, 20));
        assert_eq!(
            clamp_label("exactly twenty-eight chars!!"),
            "exactly twenty-eight chars!!"
        );
    }
}
