//! Text metrics for the mono label font: a fixed 0.6 em advance, so no font file is needed.

use std::fmt::Write;

use landkit_core::graph::VEdge;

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

/// The label as drawn on an edge: clamped, then ` ×N` for a merged edge. Layout sizes the pill
/// from this same text so the count cannot overflow it.
pub fn edge_label_text(label: &str, count: u32) -> String {
    let mut t = clamp_label(label);
    if count > 1 {
        let _ = write!(t, "{}×{count}", if t.is_empty() { "" } else { " " });
    }
    t
}

/// Text a pill shows for an edge: its label, or an empty one when only the merged count shows.
pub fn pill_label(e: &VEdge) -> Option<&str> {
    match (e.label.as_deref(), e.count) {
        (Some(l), _) => Some(l),
        (None, n) if n > 1 => Some(""),
        _ => None,
    }
}

/// Pill size for [`edge_label_text`].
pub fn edge_label_size(label: &str, count: u32) -> (i32, i32) {
    let chars = edge_label_text(label, count).chars().count();
    (mono_width(chars, LABEL_PX) + 2 * LABEL_PAD_X, LABEL_H)
}

/// Box of an edge label: 12 px mono, 8 px padding each side, 20 px high.
pub fn label_size(text: &str) -> (i32, i32) {
    let chars = clamp_label(text).chars().count();
    (mono_width(chars, LABEL_PX) + 2 * LABEL_PAD_X, LABEL_H)
}

/// Greedy word wrap into at most `max_lines` lines of at most `max_chars` chars. Words longer
/// than a line are cut; text that does not fit ends in `…` on the last line.
pub fn wrap(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    if max_chars == 0 || max_lines == 0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0usize;
    let mut truncated = false;
    'words: for word in text.split_whitespace() {
        let mut w: Vec<char> = word.chars().collect();
        loop {
            let wl = w.len();
            let need = if cur_len == 0 { wl } else { cur_len + 1 + wl };
            if need <= max_chars {
                if cur_len > 0 {
                    cur.push(' ');
                    cur_len += 1;
                }
                cur.extend(w.iter());
                cur_len += wl;
                continue 'words;
            }
            if cur_len > 0 {
                lines.push(std::mem::take(&mut cur));
                cur_len = 0;
                if lines.len() == max_lines {
                    truncated = true;
                    break 'words;
                }
                continue;
            }
            // A single word wider than the line: cut it.
            lines.push(w.drain(..max_chars).collect());
            if lines.len() == max_lines {
                truncated = true;
                break 'words;
            }
        }
    }
    if !truncated && cur_len > 0 {
        lines.push(cur);
    }
    if truncated {
        let last = lines.last_mut().expect("at least one line");
        let mut chars: Vec<char> = last.chars().collect();
        if chars.len() >= max_chars {
            chars.truncate(max_chars - 1);
        }
        chars.push('…');
        *last = chars.into_iter().collect();
    }
    lines
}

/// Chars of `px` mono text that fit in `width` px.
pub fn chars_fit(width: i32, px: i32) -> usize {
    (width.max(0) * 10 / (px * 6)) as usize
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
    fn wraps() {
        assert_eq!(wrap("a b c", 10, 2), vec!["a b c"]);
        assert_eq!(wrap("aaa bbb ccc", 7, 3), vec!["aaa bbb", "ccc"]);
        assert_eq!(
            wrap("aaa bbb ccc ddd eee", 7, 2),
            vec!["aaa bbb", "ccc dd…"]
        );
        assert_eq!(wrap("abcdefghij", 4, 3), vec!["abcd", "efgh", "ij"]);
        assert_eq!(wrap("abcdefghijklmnop", 4, 2), vec!["abcd", "efg…"]);
        assert!(wrap("", 5, 2).is_empty());
        assert_eq!(chars_fit(208, 16), 21);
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
