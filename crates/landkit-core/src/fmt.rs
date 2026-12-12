//! Formatter, idempotent (S1). Prints the lossless tree with canonical spacing: two-space
//! indent, `key: value`, `, ` separators, `[a, b]`, one blank line at most, aliases
//! (`description`, `technology`) rewritten. It keeps comments, statement order, chosen quotes
//! and whether a block is one line or several. A file with syntax errors is returned unchanged.

use crate::cst::{Child, Node, SyntaxKind as K, TokenKind as T};
use crate::parse::parse;

pub fn format(text: &str) -> String {
    let parsed = parse(0, text);
    if !parsed.diagnostics.is_empty() {
        return text.to_string();
    }
    let mut p = Printer {
        src: text,
        out: String::new(),
    };
    p.container(&parsed.root.children, 0, false);
    let mut out = p.out;
    if !out.is_empty() {
        out.push('\n');
    }
    if text.contains("\r\n") {
        out = out.replace('\n', "\r\n");
    }
    out
}

struct Printer<'a> {
    src: &'a str,
    out: String,
}

fn has_newline(n: &Node) -> bool {
    n.tokens().iter().any(|t| t.kind == T::Newline)
}

impl Printer<'_> {
    fn indent(&mut self, depth: usize) {
        for _ in 0..depth {
            self.out.push_str("  ");
        }
    }

    /// Items and comments of a file or multi-line block, one statement per line. The last line
    /// stays open; the caller closes it.
    fn container(&mut self, children: &[Child], depth: usize, in_meta: bool) -> bool {
        let mut first = true;
        let mut newlines = 0;
        let mut comma = false;
        for c in children {
            match c {
                Child::Token(t) => match t.kind {
                    T::Whitespace => {}
                    T::Newline => newlines += 1,
                    T::Comma => comma = true,
                    T::Comment => {
                        self.lead(&mut first, newlines, comma, depth, true);
                        self.out.push_str(t.text(self.src).trim_end());
                        newlines = 0;
                        comma = false;
                    }
                    _ => {}
                },
                Child::Node(n) => {
                    self.lead(&mut first, newlines, comma, depth, false);
                    self.stmt(n, depth, in_meta);
                    newlines = 0;
                    comma = false;
                }
            }
        }
        !first
    }

    /// Separator before the next item: new line (blank line kept once) or same-line join.
    fn lead(
        &mut self,
        first: &mut bool,
        newlines: usize,
        comma: bool,
        depth: usize,
        comment: bool,
    ) {
        if *first || newlines > 0 {
            if !*first {
                self.out.push('\n');
                if newlines >= 2 {
                    self.out.push('\n');
                }
            }
            self.indent(depth);
        } else if comma && !comment {
            self.out.push_str(", ");
        } else {
            self.out.push(' ');
        }
        *first = false;
    }

    fn block(&mut self, n: &Node, depth: usize, in_meta: bool) {
        let inner = &n.children[1..n.children.len() - 1];
        let empty = !inner.iter().any(|c| match c {
            Child::Node(_) => true,
            Child::Token(t) => t.kind == T::Comment,
        });
        if empty {
            self.out.push_str("{}");
        } else if has_newline(n) {
            self.out.push_str("{\n");
            self.container(inner, depth + 1, in_meta);
            self.out.push('\n');
            self.indent(depth);
            self.out.push('}');
        } else {
            self.out.push_str("{ ");
            let mut first = true;
            for c in inner {
                if let Child::Node(item) = c {
                    if !first {
                        self.out.push_str(", ");
                    }
                    first = false;
                    self.stmt(item, depth, in_meta);
                }
            }
            self.out.push_str(" }");
        }
    }

    fn value(&mut self, n: &Node) {
        for c in &n.children {
            match c {
                Child::Token(t) => self.out.push_str(t.text(self.src)),
                Child::Node(list) => {
                    self.out.push('[');
                    let items: Vec<String> = list
                        .nodes()
                        .map(|v| {
                            let mut sub = Printer {
                                src: self.src,
                                out: String::new(),
                            };
                            sub.value(v);
                            sub.out
                        })
                        .collect();
                    self.out.push_str(&items.join(", "));
                    self.out.push(']');
                }
            }
        }
    }

    fn stmt(&mut self, n: &Node, depth: usize, in_meta: bool) {
        match n.kind {
            K::Property => {
                let key = n.child_tokens().next().map_or("", |t| t.text(self.src));
                let key = match (in_meta, key) {
                    (false, "description") => "desc",
                    (false, "technology") => "tech",
                    _ => key,
                };
                self.out.push_str(key);
                self.out.push_str(": ");
                if let Some(v) = n.nodes().next() {
                    self.value(v);
                }
            }
            K::Meta => {
                self.out.push_str("meta ");
                if let Some(b) = n.nodes().next() {
                    self.block(b, depth, true);
                }
            }
            K::Error => self.out.push_str(n.text(self.src)),
            _ => self.sequence(n, depth, in_meta),
        }
    }

    /// Declarations, relations and steps: tokens and parts joined by single spaces, with `:`
    /// glued to the part before it.
    fn sequence(&mut self, n: &Node, depth: usize, in_meta: bool) {
        let mut started = false;
        let sp = |p: &mut Self, started: &mut bool| {
            if *started {
                p.out.push(' ');
            }
            *started = true;
        };
        for c in &n.children {
            match c {
                Child::Token(t) => match t.kind {
                    T::Whitespace | T::Newline | T::Comment | T::Comma => {}
                    T::Colon => {
                        self.out.push(':');
                        started = true;
                    }
                    _ => {
                        sp(self, &mut started);
                        self.out.push_str(t.text(self.src));
                    }
                },
                Child::Node(child) => {
                    sp(self, &mut started);
                    match child.kind {
                        K::Block => self.block(child, depth, in_meta),
                        K::Value => self.value(child),
                        K::Refs => {
                            let parts: Vec<&str> =
                                child.nodes().map(|p| p.text(self.src)).collect();
                            self.out.push_str(&parts.join(", "));
                        }
                        _ => self.out.push_str(child.text(self.src)),
                    }
                }
            }
        }
    }
}
