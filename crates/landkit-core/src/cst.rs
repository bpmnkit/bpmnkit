//! Lossless syntax tree (S1): every byte of the input sits in exactly one token, trivia included,
//! so concatenating `tokens()` gives the input back. Edits (S5) and `fmt` work on this tree.

use crate::source::Span;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SyntaxKind {
    File,
    Landscape,
    Team,
    Element,
    Process,
    View,
    Relation,
    Step,
    Property,
    Meta,
    Block,
    Path,
    Refs,
    Value,
    List,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TokenKind {
    Ident,
    String,
    Bare,
    Arrow,
    BiArrow,
    Colon,
    Comma,
    Dot,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Newline,
    Whitespace,
    Comment,
    Error,
}

impl TokenKind {
    pub fn is_trivia(self) -> bool {
        matches!(
            self,
            TokenKind::Newline | TokenKind::Whitespace | TokenKind::Comment
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub fn text<'a>(&self, src: &'a str) -> &'a str {
        &src[self.span.start as usize..self.span.end as usize]
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Child {
    Node(Node),
    Token(Token),
}

impl Child {
    pub fn span(&self) -> Span {
        match self {
            Child::Node(n) => n.span,
            Child::Token(t) => t.span,
        }
    }
}

/// A node spans from its first to its last child; trailing trivia belongs to the parent.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Node {
    pub kind: SyntaxKind,
    pub span: Span,
    pub children: Vec<Child>,
}

impl Node {
    pub fn text<'a>(&self, src: &'a str) -> &'a str {
        &src[self.span.start as usize..self.span.end as usize]
    }

    /// Child nodes, in order.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.children.iter().filter_map(|c| match c {
            Child::Node(n) => Some(n),
            Child::Token(_) => None,
        })
    }

    /// Direct child tokens, in order.
    pub fn child_tokens(&self) -> impl Iterator<Item = &Token> {
        self.children.iter().filter_map(|c| match c {
            Child::Token(t) => Some(t),
            Child::Node(_) => None,
        })
    }

    /// All tokens below this node, in source order.
    pub fn tokens(&self) -> Vec<&Token> {
        let mut out = vec![];
        self.collect_tokens(&mut out);
        out
    }

    fn collect_tokens<'a>(&'a self, out: &mut Vec<&'a Token>) {
        for c in &self.children {
            match c {
                Child::Token(t) => out.push(t),
                Child::Node(n) => n.collect_tokens(out),
            }
        }
    }

    /// Every node of `kind` below (and including) this one, pre-order.
    pub fn find_all(&self, kind: SyntaxKind) -> Vec<&Node> {
        let mut out = vec![];
        self.collect_nodes(kind, &mut out);
        out
    }

    fn collect_nodes<'a>(&'a self, kind: SyntaxKind, out: &mut Vec<&'a Node>) {
        if self.kind == kind {
            out.push(self);
        }
        for n in self.nodes() {
            n.collect_nodes(kind, out);
        }
    }
}
