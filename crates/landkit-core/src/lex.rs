//! Lexer (S1). Lossless: every byte lands in a token. Context-free; the parser re-scans raw text
//! for bare values and labels (`bare_end`), which may contain spaces, `:`, `/`, `#`.

use crate::cst::{Token, TokenKind};
use crate::source::Span;

/// All tokens of `text`; they tile the input.
pub fn lex(file: u32, text: &str) -> Vec<Token> {
    let mut out = vec![];
    let mut pos = 0;
    while pos < text.len() {
        let t = next_token(file, text, pos);
        pos = t.span.end as usize;
        out.push(t);
    }
    out
}

fn is_ident_start(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A `#` starts a comment at line start or after whitespace; `file.bpmn#Id` is not one.
pub(crate) fn comment_allowed(text: &str, pos: usize) -> bool {
    text[..pos]
        .chars()
        .next_back()
        .is_none_or(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
}

/// Scans a string starting at `rest` (first char is the quote): byte length and whether the
/// closing quote was found. An unterminated string ends before the line break.
pub(crate) fn scan_string(rest: &str) -> (usize, bool) {
    let mut chars = rest.char_indices();
    let (_, quote) = chars.next().expect("non-empty");
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some((_, '\n' | '\r')) | None => return (i + 1, false),
                Some(_) => {}
            },
            '\n' | '\r' => return (i, false),
            c if c == quote => return (i + 1, true),
            _ => {}
        }
    }
    (rest.len(), false)
}

/// Token at byte offset `pos` (`pos < text.len()`, on a char boundary).
pub(crate) fn next_token(file: u32, text: &str, pos: usize) -> Token {
    let rest = &text[pos..];
    let c = rest.chars().next().expect("pos < len");
    let (kind, len) = match c {
        '\n' => (TokenKind::Newline, 1),
        '\r' if rest.starts_with("\r\n") => (TokenKind::Newline, 2),
        ' ' | '\t' | '\r' => {
            let n = rest
                .char_indices()
                .find(|&(i, ch)| {
                    !(matches!(ch, ' ' | '\t') || (ch == '\r' && !rest[i..].starts_with("\r\n")))
                })
                .map_or(rest.len(), |(i, _)| i);
            (TokenKind::Whitespace, n)
        }
        '#' if comment_allowed(text, pos) => {
            let n = rest
                .char_indices()
                .find(|&(i, ch)| ch == '\n' || (ch == '\r' && rest[i..].starts_with("\r\n")))
                .map_or(rest.len(), |(i, _)| i);
            (TokenKind::Comment, n)
        }
        '"' | '\'' => (TokenKind::String, scan_string(rest).0),
        '-' if rest.starts_with("->") => (TokenKind::Arrow, 2),
        '<' if rest.starts_with("<->") => (TokenKind::BiArrow, 3),
        ':' => (TokenKind::Colon, 1),
        ',' => (TokenKind::Comma, 1),
        '.' => (TokenKind::Dot, 1),
        '{' => (TokenKind::LBrace, 1),
        '}' => (TokenKind::RBrace, 1),
        '[' => (TokenKind::LBracket, 1),
        ']' => (TokenKind::RBracket, 1),
        c if is_ident_start(c) => {
            let mut chars = rest.char_indices().peekable();
            let mut end = rest.len();
            while let Some((i, ch)) = chars.next() {
                let more = is_ident_start(ch)
                    || (ch == '-' && chars.peek().is_some_and(|&(_, n)| is_ident_start(n)));
                if !more {
                    end = i;
                    break;
                }
            }
            (TokenKind::Ident, end)
        }
        c => (TokenKind::Error, c.len_utf8()),
    };
    Token {
        kind,
        span: Span {
            file,
            start: pos as u32,
            end: (pos + len) as u32,
        },
    }
}

/// End of a bare run starting at `start`: stops at a line break, a char of `stops`, or a `#`
/// after whitespace; trailing whitespace is trimmed. `start` is returned for an empty run.
pub(crate) fn bare_end(text: &str, start: usize, stops: &[char]) -> usize {
    let rest = &text[start..];
    let mut end = rest.len();
    let mut prev_ws = true;
    for (i, c) in rest.char_indices() {
        let stop = c == '\n'
            || (c == '\r' && rest[i..].starts_with("\r\n"))
            || stops.contains(&c)
            || (c == '#' && prev_ws);
        if stop {
            end = i;
            break;
        }
        prev_ws = matches!(c, ' ' | '\t' | '\r');
    }
    start + rest[..end].trim_end_matches([' ', '\t', '\r']).len()
}
