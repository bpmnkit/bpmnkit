//! Budgeted landkit-text answers (S4, design §5): the `Answer` of a query and its `render`.
//!
//! A query yields every line it could ever print; `render` cuts that list to a token budget, so
//! the cut is a pure function of (answer, budget, cursor). Tokens are estimated as bytes / 4.

use serde_json::Value;

/// Longest line `render` prints; notes shrink to fit, declarations are never cut.
const MAX_LINE: usize = 100;
/// Alignment column cap for `# note`.
const MAX_PAD: usize = 56;

pub struct Line {
    /// Valid `.land` (a comment line is valid too).
    pub text: String,
    /// Printed as `# note` after the text.
    pub note: Option<String>,
    /// Unique per answer; `--after <key>` continues behind this line.
    pub key: String,
}

pub struct Answer {
    /// Header without the leading `# `.
    pub head: String,
    pub lines: Vec<Line>,
    /// `{ "head", "items": [{ "key", … }; one per line], … }` (the section 4 shapes).
    pub json: Value,
}

fn line_text(l: &Line, pad: usize) -> String {
    let Some(note) = l.note.as_deref().filter(|n| !n.is_empty()) else {
        return l.text.clone();
    };
    let gap = pad.saturating_sub(l.text.chars().count()).max(2);
    let room = MAX_LINE.saturating_sub(l.text.chars().count() + gap + 2);
    if room < 4 {
        return l.text.clone();
    }
    let mut n: String = note.chars().take(room).collect();
    if n.chars().count() < note.chars().count() {
        n.pop();
        n.push('…');
    }
    format!("{}{}# {n}", l.text, " ".repeat(gap))
}

/// The §5 text: `# head`, the lines that fit `max_tokens` (at least one), then
/// `# truncated: N more` and, when something is left, `; next: <next_cmd> --after <cursor>`.
/// `after` is the key of the last line already seen; an unknown key starts at the top.
pub fn render(a: &Answer, max_tokens: u32, after: Option<&str>, next_cmd: &str) -> String {
    let pad = a
        .lines
        .iter()
        .filter(|l| l.note.is_some())
        .map(|l| l.text.chars().count() + 2)
        .max()
        .unwrap_or(0)
        .min(MAX_PAD);
    let start = after
        .and_then(|k| a.lines.iter().position(|l| l.key == k))
        .map_or(0, |i| i + 1);
    let budget = max_tokens as usize * 4;
    let mut out = format!("# {}\n", a.head);
    let trailer = |left: usize, key: &str| {
        if left == 0 {
            "# truncated: 0 more\n".to_string()
        } else {
            format!("# truncated: {left} more; next: {next_cmd} --after {key}\n")
        }
    };
    let mut end = start;
    let mut used = out.len();
    while end < a.lines.len() {
        let t = line_text(&a.lines[end], pad);
        let left = a.lines.len() - end - 1;
        // The trailer must fit behind this line, or the cut would not honour the budget.
        let tail = trailer(left, &a.lines[end].key).len();
        if end > start && used + t.len() + 1 + tail > budget {
            break;
        }
        used += t.len() + 1;
        out.push_str(&t);
        out.push('\n');
        end += 1;
    }
    let key = if end > start {
        &a.lines[end - 1].key
    } else {
        ""
    };
    out.push_str(&trailer(a.lines.len() - end, key));
    out
}
