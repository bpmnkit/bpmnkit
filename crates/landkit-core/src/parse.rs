//! Parser: text to lossless tree plus L0xx diagnostics (S1).
//!
//! Line-oriented with recovery per line: a bad statement becomes an `Error` node up to the line
//! end and the next line parses normally. Diagnostics carry an empty `file`; the caller (S2)
//! knows the path for the file id.

use crate::cst::{Child, Node, SyntaxKind as K, Token, TokenKind as T};
use crate::diag::{Code, Diagnostic};
use crate::lex::{bare_end, next_token, scan_string};
use crate::source::Span;

pub struct Parsed {
    pub root: Node,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn parse(file: u32, text: &str) -> Parsed {
    let mut p = P::new(file, text);
    p.start(K::File);
    p.items(false);
    let root = p.finish_root();
    let mut diagnostics = p.diags;
    diagnostics.sort_by_key(|d| (d.line, d.col, d.code));
    Parsed { root, diagnostics }
}

/// Deepest block nesting the parser follows (`L005` beyond).
const MAX_DEPTH: usize = 64;

const ELEMENT_KINDS: [&str; 8] = [
    "group",
    "actor",
    "system",
    "component",
    "store",
    "queue",
    "feature",
    "secret",
];

enum Stmt {
    /// Bare value range of a property, for the L004 check on the next item.
    Property(Option<(usize, usize)>),
    Ok,
    /// Already reported and consumed up to the line end.
    Done,
}

struct P<'a> {
    file: u32,
    text: &'a str,
    pos: usize,
    stack: Vec<(K, Vec<Child>)>,
    diags: Vec<Diagnostic>,
    line_starts: Vec<usize>,
    depth: usize,
    /// Inside a block whose `{` is followed by content on its own line: commas separate items.
    inline: bool,
}

impl<'a> P<'a> {
    fn new(file: u32, text: &'a str) -> Self {
        let mut line_starts = vec![0];
        line_starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        P {
            file,
            text,
            pos: 0,
            stack: vec![],
            diags: vec![],
            line_starts,
            depth: 0,
            inline: false,
        }
    }

    // ---- tree building -------------------------------------------------------------------

    fn start(&mut self, kind: K) {
        self.stack.push((kind, vec![]));
    }

    fn span(&self, start: usize, end: usize) -> Span {
        Span {
            file: self.file,
            start: start as u32,
            end: end as u32,
        }
    }

    /// Closes the node; trailing trivia moves to the parent so node spans end on content.
    fn finish(&mut self) {
        let (kind, mut children) = self.stack.pop().expect("open node");
        let mut moved = vec![];
        while let Some(Child::Token(t)) = children.last() {
            if !t.kind.is_trivia() {
                break;
            }
            moved.push(children.pop().expect("last"));
        }
        let span = match (children.first(), children.last()) {
            (Some(a), Some(b)) => self.span(a.span().start as usize, b.span().end as usize),
            _ => self.span(self.pos, self.pos),
        };
        let parent = self.stack.last_mut().expect("parent");
        if !children.is_empty() {
            parent.1.push(Child::Node(Node {
                kind,
                span,
                children,
            }));
        }
        parent.1.extend(moved.into_iter().rev());
    }

    fn finish_root(&mut self) -> Node {
        let (kind, children) = self.stack.pop().expect("root");
        Node {
            kind,
            span: self.span(0, self.text.len()),
            children,
        }
    }

    fn push(&mut self, t: Token) {
        self.pos = t.span.end as usize;
        self.stack
            .last_mut()
            .expect("open node")
            .1
            .push(Child::Token(t));
    }

    fn bump(&mut self) -> Token {
        let t = self.peek().expect("not at eof");
        self.push(t);
        t
    }

    /// Pushes `[self.pos, end)` as one token of `kind` (bare values re-scan raw text).
    fn bump_raw(&mut self, kind: T, end: usize) {
        let t = Token {
            kind,
            span: self.span(self.pos, end),
        };
        self.push(t);
    }

    fn ws(&mut self) {
        while self.peek().is_some_and(|t| t.kind == T::Whitespace) {
            self.bump();
        }
    }

    // ---- lookahead -----------------------------------------------------------------------

    fn peek(&self) -> Option<Token> {
        (self.pos < self.text.len()).then(|| next_token(self.file, self.text, self.pos))
    }

    /// `n`-th (0-based) token ahead that is not whitespace.
    fn peek_sig(&self, n: usize) -> Option<Token> {
        let mut pos = self.pos;
        let mut left = n;
        while pos < self.text.len() {
            let t = next_token(self.file, self.text, pos);
            pos = t.span.end as usize;
            if t.kind == T::Whitespace {
                continue;
            }
            if left == 0 {
                return Some(t);
            }
            left -= 1;
        }
        None
    }

    fn sig_kind(&self, n: usize) -> Option<T> {
        self.peek_sig(n).map(|t| t.kind)
    }

    fn tok_text(&self, t: Token) -> &'a str {
        &self.text[t.span.start as usize..t.span.end as usize]
    }

    // ---- diagnostics ---------------------------------------------------------------------

    fn lc(&self, offset: usize) -> (u32, u32) {
        let line = self.line_starts.partition_point(|&s| s <= offset) - 1;
        let col = self.text[self.line_starts[line]..offset].chars().count();
        (line as u32 + 1, col as u32 + 1)
    }

    fn diag(&mut self, code: Code, start: usize, end: usize, msg: impl Into<String>) -> usize {
        let d = Diagnostic::new(code, "", self.lc(start), self.lc(end.max(start)), msg);
        self.diags.push(d);
        self.diags.len() - 1
    }

    fn unexpected(&mut self, start: usize, end: usize, what: &str) {
        let shown = self.text[start..end].trim();
        let msg = if shown.is_empty() {
            what.to_string()
        } else {
            format!("{what}: `{shown}`")
        };
        self.diag(Code::L001, start, end, msg);
    }

    // ---- items ---------------------------------------------------------------------------

    /// Statements of the file (`in_block` false) or of a block body, up to `}` / EOF.
    fn items(&mut self, in_block: bool) {
        let mut comma = false;
        let mut prev_bare: Option<(usize, usize)> = None;
        while let Some(t) = self.peek() {
            let before = self.pos;
            match t.kind {
                T::Whitespace | T::Comment => {
                    self.bump();
                    continue;
                }
                T::Newline => {
                    self.bump();
                    comma = false;
                    prev_bare = None;
                    continue;
                }
                T::Comma if in_block => {
                    self.bump();
                    comma = true;
                    continue;
                }
                T::RBrace if in_block => break,
                _ => {}
            }
            let l004 = if comma { prev_bare } else { None };
            prev_bare = None;
            comma = false;
            match self.statement(in_block, l004) {
                Stmt::Property(b) => {
                    prev_bare = b;
                    self.item_end(in_block);
                }
                Stmt::Ok => self.item_end(in_block),
                Stmt::Done => {}
            }
            if self.pos == before {
                // Safety net: never loop without consuming input.
                self.junk(in_block, None);
            }
        }
    }

    /// After a statement only a separator, comment, line end or `}` may follow.
    fn item_end(&mut self, in_block: bool) {
        self.ws();
        let ok = match self.peek().map(|t| t.kind) {
            None | Some(T::Newline | T::Comment) => true,
            Some(T::Comma | T::RBrace) => in_block,
            Some(_) => false,
        };
        if !ok {
            self.junk(in_block, Some(Code::L001));
        }
    }

    /// Consumes the rest of the line into an `Error` node. `report`: L001 for the junk, or no
    /// diagnostic when the caller already reported.
    fn junk(&mut self, in_block: bool, report: Option<Code>) -> (usize, usize) {
        let start = self.pos;
        self.start(K::Error);
        let mut last_end = start;
        while let Some(t) = self.peek() {
            let first = t.span.start as usize == start;
            if !first
                && (t.kind == T::Newline
                    || t.kind == T::Comment
                    || (in_block && t.kind == T::RBrace))
            {
                break;
            }
            self.bump();
            if t.kind != T::Whitespace {
                last_end = t.span.end as usize;
            }
        }
        self.finish();
        if report.is_some() {
            let first = next_token(self.file, self.text, start);
            let what = if first.kind == T::Error {
                "unexpected character"
            } else {
                "unexpected token"
            };
            let first_end = first.span.end as usize;
            self.unexpected(
                start,
                if last_end > first_end {
                    first_end
                } else {
                    last_end
                },
                what,
            );
        }
        (start, last_end)
    }

    // ---- statements ----------------------------------------------------------------------

    fn statement(&mut self, in_block: bool, l004: Option<(usize, usize)>) -> Stmt {
        let t = self.peek().expect("statement start");
        let start = t.span.start as usize;
        match t.kind {
            T::Ident => {
                let word = self.tok_text(t);
                let next = self.sig_kind(1);
                match (word, next) {
                    ("landscape", Some(T::String | T::LBrace)) => self.landscape(start),
                    ("team" | "process" | "view", Some(T::Ident)) => self.decl(start, word),
                    (w, Some(T::Ident)) if ELEMENT_KINDS.contains(&w) => self.decl(start, w),
                    ("step", Some(T::Ident | T::String)) => self.step(),
                    ("meta", Some(T::LBrace)) => {
                        self.start(K::Meta);
                        self.bump();
                        self.ws();
                        self.block(start);
                        self.finish();
                        Stmt::Ok
                    }
                    (_, Some(T::Colon)) if in_block => self.property(),
                    // `tech: Rust, Go, C`: with no arrow on the line this is a third bare value,
                    // not a relation list.
                    (_, Some(T::Comma | T::Dot))
                        if l004.is_some()
                            && !self.text[start..]
                                .split('\n')
                                .next()
                                .is_some_and(|l| l.contains("->")) =>
                    {
                        self.stray(in_block, l004)
                    }
                    (_, Some(T::Arrow | T::BiArrow | T::Comma | T::Dot)) => self.relation(),
                    _ => self.stray(in_block, l004),
                }
            }
            T::Arrow | T::BiArrow => self.relation(),
            _ => self.stray(in_block, l004),
        }
    }

    /// A line that starts no statement; after `prop: a, b` it is an unquoted value (L004).
    fn stray(&mut self, in_block: bool, l004: Option<(usize, usize)>) -> Stmt {
        let (_, end) = self.junk(
            in_block,
            if l004.is_some() {
                None
            } else {
                Some(Code::L001)
            },
        );
        if let Some((vs, _)) = l004 {
            let raw = &self.text[vs..end];
            let idx = self.diag(Code::L004, vs, end, format!("value `{raw}` needs quotes"));
            let quoted = format!("\"{}\"", raw.replace('\\', "\\\\").replace('"', "\\\""));
            let d = self.diags.remove(idx);
            self.diags.push(
                d.with_hint("a value with a comma must be quoted, or written as a list `[a, b]`")
                    .with_fix(quoted),
            );
        }
        Stmt::Done
    }

    fn landscape(&mut self, start: usize) -> Stmt {
        self.start(K::Landscape);
        self.bump();
        self.ws();
        if self.sig_kind(0) == Some(T::String) {
            self.string();
            self.ws();
        }
        self.require_block(start);
        self.finish();
        Stmt::Ok
    }

    fn decl(&mut self, start: usize, word: &str) -> Stmt {
        let kind = match word {
            "team" => K::Team,
            "process" => K::Process,
            "view" => K::View,
            _ => K::Element,
        };
        self.start(kind);
        self.bump();
        self.ws();
        self.path();
        self.ws();
        if self.sig_kind(0) == Some(T::String) {
            self.string();
            self.ws();
        }
        if matches!(kind, K::Process | K::View) {
            self.require_block(start);
        } else if self.sig_kind(0) == Some(T::LBrace) {
            self.block(start);
        }
        self.finish();
        Stmt::Ok
    }

    fn require_block(&mut self, start: usize) {
        if self.sig_kind(0) == Some(T::LBrace) {
            self.block(start);
        } else {
            let at = self
                .peek()
                .map_or(self.text.len(), |t| t.span.start as usize);
            self.diag(Code::L001, at, at, "expected `{`");
        }
    }

    /// `{ items }`; `start` is the statement's first byte, where an unclosed block is reported.
    fn block(&mut self, start: usize) {
        self.start(K::Block);
        let open = self.bump();
        if self.depth >= MAX_DEPTH {
            // Recursing further would overflow the stack on hostile input; swallow the
            // balanced rest of the block instead.
            self.diag(
                Code::L005,
                open.span.start as usize,
                open.span.end as usize,
                format!("blocks nest deeper than {MAX_DEPTH} levels"),
            );
            let mut open_braces = 1usize;
            while open_braces > 0 {
                match self.peek().map(|t| t.kind) {
                    Some(T::LBrace) => open_braces += 1,
                    Some(T::RBrace) => open_braces -= 1,
                    Some(_) => {}
                    None => break,
                }
                if self.peek().is_some() {
                    self.bump();
                }
            }
            self.finish();
            return;
        }
        self.depth += 1;
        let outer = self.inline;
        let rest = &self.text[open.span.end as usize..];
        let line = rest.split('\n').next().unwrap_or("").trim();
        self.inline = !line.is_empty() && !line.starts_with('#');
        self.items(true);
        self.inline = outer;
        self.depth -= 1;
        if self.peek().is_some_and(|t| t.kind == T::RBrace) {
            self.bump();
        } else {
            self.diag(
                Code::L002,
                start,
                open.span.end as usize,
                "block is never closed, expected `}`",
            );
        }
        self.finish();
    }

    fn property(&mut self) -> Stmt {
        self.start(K::Property);
        self.bump();
        self.ws();
        let colon = self.bump();
        self.ws();
        let bare = self.value(colon.span.end as usize);
        self.finish();
        Stmt::Property(bare)
    }

    /// Property value: string, list or bare run. Returns the range when it is bare.
    fn value(&mut self, after: usize) -> Option<(usize, usize)> {
        match self.peek().map(|t| t.kind) {
            Some(T::String) => {
                self.start(K::Value);
                self.string();
                self.finish();
                None
            }
            Some(T::LBracket) => {
                self.start(K::Value);
                self.list();
                self.finish();
                None
            }
            _ => {
                let start = self.pos;
                let end = bare_end(self.text, start, &[',', ']', '}']);
                if end == start {
                    self.diag(Code::L001, after, after, "expected a value");
                    return None;
                }
                self.start(K::Value);
                self.bump_raw(T::Bare, end);
                self.finish();
                Some((start, end))
            }
        }
    }

    fn list(&mut self) {
        self.start(K::List);
        let open = self.bump();
        loop {
            self.ws();
            match self.peek().map(|t| t.kind) {
                Some(T::RBracket) => {
                    self.bump();
                    break;
                }
                Some(T::Comma) => {
                    self.bump();
                }
                Some(T::String) => {
                    self.start(K::Value);
                    self.string();
                    self.finish();
                }
                None | Some(T::Newline | T::RBrace | T::Comment) => {
                    let s = open.span.start as usize;
                    self.diag(
                        Code::L001,
                        s,
                        open.span.end as usize,
                        "list is never closed, expected `]`",
                    );
                    break;
                }
                Some(_) => {
                    let start = self.pos;
                    let end = bare_end(self.text, start, &[',', ']', '}']);
                    if end == start {
                        self.bump();
                        continue;
                    }
                    self.start(K::Value);
                    self.bump_raw(T::Bare, end);
                    self.finish();
                }
            }
        }
        self.finish();
    }

    /// Relation or step label: string or a bare run up to `{`, `}`, ` #` or the line end.
    fn label(&mut self, colon_end: usize) {
        self.ws();
        if self.peek().is_some_and(|t| t.kind == T::String) {
            self.start(K::Value);
            self.string();
            self.finish();
            return;
        }
        let start = self.pos;
        let end = bare_end(self.text, start, &['{', '}']);
        if end == start {
            self.diag(
                Code::L001,
                colon_end,
                colon_end,
                "expected a label after `:`",
            );
            return;
        }
        self.start(K::Value);
        self.bump_raw(T::Bare, end);
        self.finish();
    }

    /// String token with its L003 check: single quotes get a fix, a missing close does not.
    fn string(&mut self) {
        let t = self.bump();
        let raw = self.tok_text(t);
        let (start, end) = (t.span.start as usize, t.span.end as usize);
        let (_, closed) = scan_string(raw);
        if raw.starts_with('\'') {
            let inner = raw.strip_prefix('\'').unwrap_or(raw);
            let inner = if closed {
                inner.strip_suffix('\'').unwrap_or(inner)
            } else {
                inner
            };
            let inner = requote(inner);
            let idx = self.diag(Code::L003, start, end, "strings use double quotes");
            let d = self.diags.remove(idx);
            self.diags.push(d.with_fix(format!("\"{inner}\"")));
        } else if !closed {
            self.diag(Code::L003, start, end, "string is not closed");
        }
    }

    /// `ID { . ID }`, no spaces.
    fn path(&mut self) {
        if self.peek().is_none_or(|t| t.kind != T::Ident) {
            let at = self.pos;
            self.unexpected(at, at, "expected a name");
            return;
        }
        self.start(K::Path);
        self.bump();
        while self.peek().is_some_and(|t| t.kind == T::Dot) {
            self.bump();
            if self.peek().is_some_and(|t| t.kind == T::Ident) {
                self.bump();
            } else {
                let at = self.pos;
                self.unexpected(at, at, "expected a name after `.`");
                break;
            }
        }
        self.finish();
    }

    /// `path { , path }`; a comma only continues the list when a name follows.
    ///
    /// On a one-line `{ a -> b, tech: REST }` the name after the comma is a property key, not a
    /// target (`a -> b, c -> d` is a valid list-then-chain, so only a colon decides).
    fn refs(&mut self) {
        self.start(K::Refs);
        self.path();
        while self.sig_kind(0) == Some(T::Comma)
            && self.sig_kind(1) == Some(T::Ident)
            && !(self.inline && self.sig_kind(2) == Some(T::Colon))
        {
            self.ws();
            self.bump();
            self.ws();
            self.path();
        }
        self.finish();
    }

    fn relation(&mut self) -> Stmt {
        let start = self.pos;
        self.start(K::Relation);
        if self.peek().is_some_and(|t| t.kind == T::Ident) {
            self.refs();
            self.ws();
        }
        let mut arrows = 0;
        let mut failed = false;
        while matches!(self.peek().map(|t| t.kind), Some(T::Arrow | T::BiArrow)) {
            arrows += 1;
            self.bump();
            self.ws();
            if self.peek().is_some_and(|t| t.kind == T::Ident) {
                self.refs();
                self.ws();
            } else {
                let at = self.pos;
                self.unexpected(at, at, "expected an element after the arrow");
                failed = true;
                break;
            }
        }
        if arrows == 0 {
            let at = self.pos;
            self.unexpected(at, at, "expected `->`");
            failed = true;
        }
        if !failed && self.peek().is_some_and(|t| t.kind == T::Colon) {
            let colon = self.bump();
            self.label(colon.span.end as usize);
            self.ws();
        }
        if !failed && self.peek().is_some_and(|t| t.kind == T::LBrace) {
            self.block(start);
        }
        self.finish();
        if failed {
            self.rest_of_line();
            Stmt::Done
        } else {
            Stmt::Ok
        }
    }

    fn step(&mut self) -> Stmt {
        self.start(K::Step);
        self.bump();
        self.ws();
        if self.peek().is_some_and(|t| t.kind == T::String) {
            self.string();
        } else {
            self.path();
        }
        self.ws();
        let mut failed = false;
        if self.peek().is_some_and(|t| t.kind == T::Arrow) {
            self.bump();
            self.ws();
            if self.peek().is_some_and(|t| t.kind == T::Ident) {
                self.refs();
            } else {
                let at = self.pos;
                self.unexpected(at, at, "expected an element after the arrow");
                failed = true;
            }
        } else {
            let at = self.pos;
            self.unexpected(at, at, "expected `->` after the step id");
            failed = true;
        }
        self.ws();
        if !failed && self.peek().is_some_and(|t| t.kind == T::Colon) {
            let colon = self.bump();
            self.label(colon.span.end as usize);
        }
        self.finish();
        if failed {
            self.rest_of_line();
            Stmt::Done
        } else {
            Stmt::Ok
        }
    }

    /// Silently swallows the rest of the line after a statement that already reported.
    fn rest_of_line(&mut self) {
        self.ws();
        if self
            .peek()
            .is_some_and(|t| !matches!(t.kind, T::Newline | T::Comment))
        {
            self.junk(true, None);
        }
    }
}

/// Single-quoted body to double-quoted body with the same value: `\'` loses its escape, a bare
/// `"` gains one, and every other escape pair (including `\"`) is kept as written.
fn requote(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut cs = inner.chars();
    while let Some(c) = cs.next() {
        match c {
            '\\' => match cs.next() {
                Some('\'') => out.push('\''),
                Some(n) => {
                    out.push('\\');
                    out.push(n);
                }
                None => out.push_str("\\\\"),
            },
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
    out
}
