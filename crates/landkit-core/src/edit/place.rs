//! Deterministic placement of new statements, deletion with blank-line tidying, and value
//! rendering (S5, design §6). New text follows `fmt`, so a formatted file stays formatted.

use std::collections::HashSet;

use serde_json::Value;

use super::{child, invalid, parent_of, Cont, Doc, EditError, Edits, What};
use crate::cst::{Child, Node, SyntaxKind as K, TokenKind as T};
use crate::ops::Props;

/// Statement groups in placement order: at the root landscape, teams, elements, relations,
/// processes, views; in a block properties, elements, then relations and steps.
pub(crate) fn cat(w: &What, root: bool) -> u8 {
    match (root, w) {
        (true, What::Landscape) => 0,
        (true, What::Team(_)) => 1,
        (true, What::Elem(_)) => 2,
        (true, What::Relation) => 3,
        (true, What::Process(_)) => 4,
        (true, What::View(_)) => 5,
        (true, _) => 6,
        (false, What::Prop(_) | What::Meta) => 0,
        (false, What::Elem(_)) => 1,
        (false, _) => 2,
    }
}

// ---- values ------------------------------------------------------------------------------

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Want {
    One(String),
    List(Vec<String>),
}

fn json_scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A key is written verbatim into `.land` text, so anything but an identifier (optionally
/// `meta.`-prefixed) could smuggle in statements.
fn check_key(key: &str) -> Result<(), EditError> {
    let ident = |s: &str| {
        let mut c = s.chars();
        c.next()
            .is_some_and(|f| f.is_ascii_alphabetic() || f == '_')
            && c.all(|x| x.is_ascii_alphanumeric() || x == '_' || x == '-')
    };
    if ident(key.strip_prefix("meta.").unwrap_or(key)) {
        Ok(())
    } else {
        Err(invalid(format!(
            "`{key}` is not a valid property key (an identifier, or `meta.<identifier>`)"
        )))
    }
}

pub(crate) fn want(key: &str, v: &Value) -> Result<Want, EditError> {
    check_key(key)?;
    let bad = || {
        invalid(format!(
            "`{key}`: a value is a string, bool, number or list of them"
        ))
    };
    match v {
        Value::Array(a) => a
            .iter()
            .map(|x| json_scalar(x).ok_or_else(bad))
            .collect::<Result<_, _>>()
            .map(Want::List),
        v => json_scalar(v).map(Want::One).ok_or_else(bad),
    }
}

pub(crate) fn render(w: &Want) -> String {
    match w {
        Want::One(s) => scalar_text(s),
        Want::List(l) => {
            let items: Vec<String> = l.iter().map(|s| scalar_text(s)).collect();
            format!("[{}]", items.join(", "))
        }
    }
}

/// `k: v` items for a new block; `meta.k` keys gather into one `meta { … }`.
pub(crate) fn prop_lines(props: &Props) -> Result<Vec<String>, EditError> {
    let mut plain = vec![];
    let mut meta = vec![];
    for (k, v) in props {
        if k == "title" {
            return Err(invalid("pass `title` as the title, not as a property"));
        }
        let line = |k: &str| want(k, v).map(|w| format!("{k}: {}", render(&w)));
        match k.strip_prefix("meta.") {
            Some(mk) => meta.push(line(mk)?),
            None => plain.push(line(k)?),
        }
    }
    if !meta.is_empty() {
        plain.push(format!("meta {{ {} }}", meta.join(", ")));
    }
    Ok(plain)
}

/// Value of an existing `Value` node, quotes removed.
pub(crate) fn have(v: &Node, src: &str) -> Want {
    match child(v, K::List) {
        Some(l) => Want::List(l.nodes().filter_map(|i| scalar_of(i, src)).collect()),
        None => Want::One(scalar_of(v, src).unwrap_or_default()),
    }
}

pub(crate) fn scalar_of(v: &Node, src: &str) -> Option<String> {
    let t = v.child_tokens().find(|t| t.kind != T::Whitespace)?;
    match t.kind {
        T::String => Some(unquote(t.text(src))),
        T::Bare => Some(t.text(src).to_string()),
        _ => None,
    }
}

pub(crate) fn unquote(raw: &str) -> String {
    let q = raw.chars().next().unwrap_or('"');
    let inner = raw.get(1..).unwrap_or("");
    let inner = inner.strip_suffix(q).unwrap_or(inner);
    let mut out = String::new();
    let mut cs = inner.chars();
    while let Some(c) = cs.next() {
        match (c, c == '\\') {
            (_, true) => match cs.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(o) => out.push(o),
                None => {}
            },
            (c, false) => out.push(c),
        }
    }
    out
}

pub fn quote(s: &str) -> String {
    let e = s
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    format!("\"{e}\"")
}

fn bare_ok(s: &str, extra: &[char]) -> bool {
    !s.is_empty()
        && s.trim() == s
        && !s.starts_with(['"', '\'', '[', '#'])
        && !s.contains(" #")
        && !s
            .chars()
            .any(|c| matches!(c, '"' | '\\' | '\n' | '\r' | '\t' | '{' | '}') || extra.contains(&c))
}

/// A property value: bare when it reads back the same, else quoted.
pub fn scalar_text(s: &str) -> String {
    if bare_ok(s, &[',', ']']) {
        s.to_string()
    } else {
        quote(s)
    }
}

/// A relation label or step note (commas are fine there).
pub fn label_text(s: &str) -> String {
    if bare_ok(s, &[]) {
        s.to_string()
    } else {
        quote(s)
    }
}

// ---- lines -------------------------------------------------------------------------------

pub(crate) fn line_start(t: &str, p: usize) -> usize {
    t[..p].rfind('\n').map_or(0, |i| i + 1)
}

/// Offset of the line break ending the line of `p` (before `\r\n`), or the text end.
pub(crate) fn eol(t: &str, p: usize) -> usize {
    match t[p..].find('\n') {
        Some(i) if t[..p + i].ends_with('\r') => p + i - 1,
        Some(i) => p + i,
        None => t.len(),
    }
}

/// Offset just after the line break ending the line of `p`.
fn next_line(t: &str, p: usize) -> usize {
    t[p..].find('\n').map_or(t.len(), |i| p + i + 1)
}

pub(crate) fn indent_at(t: &str, p: usize) -> &str {
    let l = &t[line_start(t, p)..];
    &l[..l.len() - l.trim_start_matches([' ', '\t']).len()]
}

/// Prefixes every non-empty line with `ind`.
pub(crate) fn indented(s: &str, ind: &str) -> String {
    s.split('\n')
        .map(|l| {
            if l.is_empty() {
                String::new()
            } else {
                format!("{ind}{l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn blank(t: &str, start: usize) -> bool {
    start < t.len() && t[start..eol(t, start)].trim().is_empty()
}

impl Doc<'_> {
    /// Inserts `lines` (relative indentation) into `cont` by category: after `prefer`, else
    /// after the last statement of the category, else after the last earlier one or before the
    /// first later one (a blank line between groups at the root).
    pub(crate) fn insert(
        &self,
        cont: &Cont,
        c: u8,
        lines: &[String],
        prefer: Option<usize>,
        ed: &mut Edits,
    ) {
        let root = matches!(cont, Cont::Root(_));
        let items = self.items(cont);
        let k = |i: usize| cat(&self.st[i].what, root);
        let (anchor, before, gap) =
            if let Some(a) = prefer.or_else(|| items.iter().rev().copied().find(|&i| k(i) == c)) {
                (Some(a), false, false)
            } else if let Some(a) = items.iter().rev().copied().find(|&i| k(i) < c) {
                (Some(a), false, root)
            } else if let Some(a) = items.iter().copied().find(|&i| k(i) > c) {
                (Some(a), true, root)
            } else {
                (None, false, false)
            };
        let text = lines.join("\n");
        match cont {
            Cont::Root(path) => {
                let Some(f) = self.ws.id_of(path) else {
                    ed.put(path, 0, 0, format!("{text}\n"));
                    return;
                };
                let t = self.src(f);
                match anchor {
                    Some(a) => self.beside(a, before, gap, &text, ed),
                    None => {
                        let mut s = String::new();
                        if !t.is_empty() && !t.ends_with('\n') {
                            s.push('\n');
                        }
                        if !t.trim().is_empty() {
                            s.push('\n');
                        }
                        ed.put(path, t.len(), t.len(), format!("{s}{text}\n"));
                    }
                }
            }
            Cont::Block(o) => {
                let s = &self.st[*o];
                let t = self.src(s.file);
                let path = self.path(s.file);
                let Some(b) = child(s.node, K::Block) else {
                    return;
                };
                let outer = indent_at(t, s.node.span.start as usize);
                let ind = format!("{outer}  ");
                if b.text(t).contains('\n') {
                    match anchor {
                        Some(a) => self.beside(a, before, false, &text, ed),
                        None => {
                            let at = eol(t, b.span.start as usize);
                            ed.put(path, at, at, format!("\n{}", indented(&text, &ind)));
                        }
                    }
                    return;
                }
                // One-line or empty block: rewrite it over several lines.
                let all = self.items(cont);
                let mut rows: Vec<String> = all
                    .iter()
                    .map(|&i| self.st[i].node.text(t).to_string())
                    .collect();
                let at = match anchor {
                    Some(a) => all
                        .iter()
                        .position(|&i| i == a)
                        .map_or(rows.len(), |p| p + usize::from(!before)),
                    None => 0,
                };
                rows.insert(at, text);
                let body: Vec<String> = rows.iter().map(|r| indented(r, &ind)).collect();
                ed.put(
                    path,
                    b.span.start as usize,
                    b.span.end as usize,
                    format!("{{\n{}\n{outer}}}", body.join("\n")),
                );
            }
        }
    }

    /// Puts `text` on its own line(s) after or before statement `a`, at its indentation.
    fn beside(&self, a: usize, before: bool, gap: bool, text: &str, ed: &mut Edits) {
        let s = &self.st[a];
        let t = self.src(s.file);
        let ind = indent_at(t, s.node.span.start as usize);
        let body = indented(text, ind);
        let g = if gap { "\n" } else { "" };
        if before {
            let at = line_start(t, s.node.span.start as usize);
            ed.put(self.path(s.file), at, at, format!("{body}\n{g}"));
        } else {
            let at = eol(t, s.node.span.end as usize);
            ed.put(self.path(s.file), at, at, format!("\n{g}{body}"));
        }
    }

    /// Adds property items to statement `o`: into its block (kept one-line when it is), or as a
    /// new one-line block.
    pub(crate) fn insert_props(&self, o: usize, lines: Vec<String>, ed: &mut Edits) {
        let s = &self.st[o];
        let t = self.src(s.file);
        let path = self.path(s.file);
        let joined = lines.join(", ");
        let Some(b) = child(s.node, K::Block) else {
            let at = s.node.span.end as usize;
            ed.put(path, at, at, format!(" {{ {joined} }}"));
            return;
        };
        if b.text(t).contains('\n') {
            self.insert(&Cont::Block(o), 0, &lines, None, ed);
            return;
        }
        let items = self.items(&Cont::Block(o));
        let last_prop = items
            .iter()
            .rev()
            .find(|&&i| cat(&self.st[i].what, false) == 0);
        match (last_prop, items.first()) {
            (Some(&p), _) => {
                let at = self.st[p].node.span.end as usize;
                ed.put(path, at, at, format!(", {joined}"));
            }
            (None, Some(&f)) => {
                let at = self.st[f].node.span.start as usize;
                ed.put(path, at, at, format!("{joined}, "));
            }
            (None, None) => ed.put(
                path,
                b.span.start as usize,
                b.span.end as usize,
                format!("{{ {joined} }}"),
            ),
        }
    }

    /// Places a new element declaration `id` (`make(path)` gives the line): inside a block of
    /// its parent, else as a flat dotted statement after the parent's declaration, else at a
    /// root with the full name.
    pub(crate) fn place_elem(&self, id: &str, make: &dyn Fn(&str) -> String, ed: &mut Edits) {
        let parent = parent_of(id);
        let last = super::last_seg(id);
        if parent.is_empty() {
            let line = make(id);
            self.insert(&Cont::Root(self.root_file(2)), 2, &[line], None, ed);
            return;
        }
        if let Some(d) = self.decl_with_block(parent) {
            self.insert(&Cont::Block(d), 1, &[make(last)], None, ed);
            return;
        }
        let hidden = self.hidden.get();
        let pd = (0..self.st.len()).find(|&i| {
            Some(i) != hidden
                && self.st[i].what == What::Elem(parent.to_string())
                && self.file.is_none_or(|p| self.path(self.st[i].file) == p)
        });
        if let Some(d) = pd {
            let s = &self.st[d];
            let ptext = child(s.node, K::Path).map_or(parent, |p| p.text(self.src(s.file)));
            let cont = self.cont_of(d);
            let prefix = format!("{parent}.");
            let anchor = self
                .items(&cont)
                .into_iter()
                .filter(|&i| {
                    i == d || matches!(&self.st[i].what, What::Elem(f) if f.starts_with(&prefix))
                })
                .last();
            let c = cat(&What::Elem(String::new()), matches!(cont, Cont::Root(_)));
            self.insert(&cont, c, &[make(&format!("{ptext}.{last}"))], anchor, ed);
            return;
        }
        let line = make(id);
        self.insert(&Cont::Root(self.root_file(2)), 2, &[line], None, ed);
    }

    /// Deletes statements: whole lines (tidying blank lines) or a comma-separated item. A block
    /// left empty goes too (`{}` for processes and views, which need one); an empty `meta` goes.
    pub(crate) fn delete(&self, idxs: Vec<usize>, ed: &mut Edits) {
        let mut del: HashSet<usize> = idxs.into_iter().collect();
        let mut emptied: Vec<usize> = vec![];
        loop {
            let owners: HashSet<usize> = del
                .iter()
                .filter_map(|&i| self.st[i].owner)
                .filter(|o| !self.under(*o, &del) && !emptied.contains(o))
                .collect();
            let mut grew = false;
            for o in owners {
                let kids = self.items(&Cont::Block(o));
                let b = child(self.st[o].node, K::Block).expect("block");
                let comment = b.child_tokens().any(|t| t.kind == T::Comment);
                if comment || !kids.iter().all(|k| del.contains(k)) {
                    continue;
                }
                if self.st[o].what == What::Meta {
                    del.insert(o);
                    grew = true;
                } else {
                    emptied.push(o);
                }
            }
            if !grew {
                break;
            }
        }
        for &o in &emptied {
            let s = &self.st[o];
            let t = self.src(s.file);
            let b = child(s.node, K::Block).expect("block");
            let (start, end) = (b.span.start as usize, b.span.end as usize);
            let path = self.path(s.file);
            if matches!(s.what, What::Process(_) | What::View(_) | What::Landscape) {
                ed.put(path, start, end, "{}");
            } else {
                let from = t[..start].trim_end_matches([' ', '\t']).len();
                ed.put(path, from, end, "");
            }
        }
        let mut list: Vec<usize> = del
            .iter()
            .copied()
            .filter(|&i| {
                let up = self.st[i].owner;
                !up.is_some_and(|o| self.under(o, &del) || emptied.contains(&o))
            })
            .collect();
        list.sort_unstable();
        for i in list {
            self.delete_one(i, ed);
        }
    }

    fn delete_one(&self, i: usize, ed: &mut Edits) {
        let s = &self.st[i];
        let t = self.src(s.file);
        let path = self.path(s.file);
        let (start, end) = (s.node.span.start as usize, s.node.span.end as usize);
        let container = match s.owner {
            Some(o) => child(self.st[o].node, K::Block).expect("block"),
            None => self.root_of(s.file),
        };
        let one_line = s.owner.is_some() && !container.text(t).contains('\n');
        let ls = line_start(t, start);
        let tail = t[end..eol(t, end)].trim();
        let alone = t[ls..start].trim().is_empty() && (tail.is_empty() || tail.starts_with('#'));
        if !one_line && alone {
            let (mut a, mut b) = (ls, next_line(t, end));
            let prev_blank = a > 0 && blank(t, line_start(t, a - 1)) && a >= 2;
            let prev_open = a == 0 || t[..a].trim_end().ends_with('{');
            let next_close =
                b >= t.len() || t[b..].trim_start_matches([' ', '\t']).starts_with('}');
            if blank(t, b) && (prev_blank || prev_open) {
                b = next_line(t, b);
            } else if prev_blank && next_close {
                a = line_start(t, a - 1);
            }
            ed.put(path, a, b, "");
            return;
        }
        // An item among others on one line: take a neighbouring comma with it.
        let kids = &container.children;
        let at = kids
            .iter()
            .position(|c| matches!(c, Child::Node(n) if n.span == s.node.span))
            .expect("in container");
        let next = kids[at + 1..]
            .iter()
            .find(|c| !matches!(c, Child::Token(x) if x.kind == T::Whitespace));
        if let Some(Child::Token(c)) =
            next.filter(|c| matches!(c, Child::Token(x) if x.kind == T::Comma))
        {
            let after = kids[at + 1..]
                .iter()
                .map(Child::span)
                .find(|sp| {
                    sp.start > c.span.start
                        && !t[sp.start as usize..sp.end as usize].trim().is_empty()
                })
                .map_or(c.span.end as usize, |sp| sp.start as usize);
            ed.put(path, start, after, "");
            return;
        }
        let prev_end = kids[..at]
            .iter()
            .rev()
            .find_map(|c| match c {
                Child::Node(n) => Some(n.span.end as usize),
                Child::Token(x) if x.kind == T::LBrace => Some(x.span.end as usize),
                _ => None,
            })
            .unwrap_or(ls);
        ed.put(path, prev_end, end, "");
    }

    fn root_of(&self, file: u32) -> &Node {
        self.roots[file as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lex::lex;
    use serde_json::json;

    #[test]
    fn quote_round_trips_through_the_lexer() {
        // A raw CR or LF inside a string is an unterminated-string error, so both must be escaped.
        for s in [
            "a\rb",
            "a\nb",
            "a\tb",
            "say \"hi\"",
            "back\\slash",
            "\r\n\"\\\t",
        ] {
            let q = quote(s);
            let toks = lex(0, &q);
            assert_eq!(toks.len(), 1, "{q:?}");
            assert_eq!(toks[0].kind, T::String, "{q:?}");
            assert_eq!(unquote(&q), s);
        }
    }

    #[test]
    fn scalar_text_quotes_only_when_needed() {
        assert_eq!(scalar_text("plain value"), "plain value");
        for s in ["", " pad", "a, b", "a]", "#x", "[x", "a #c", "a\tb", "{x}"] {
            assert!(scalar_text(s).starts_with('"'), "{s:?}");
        }
        // Commas are fine in labels, not in list items.
        assert_eq!(label_text("a, b"), "a, b");
        assert_eq!(label_text("a\nb"), "\"a\\nb\"");
    }

    #[test]
    fn want_and_render() {
        assert_eq!(want("k", &json!(true)).unwrap(), Want::One("true".into()));
        assert_eq!(want("k", &json!(3)).unwrap(), Want::One("3".into()));
        let l = want("k", &json!(["a", "b c", "d,e"])).unwrap();
        assert_eq!(render(&l), "[a, b c, \"d,e\"]");
        assert!(want("k", &json!({"a": 1})).is_err());
        assert!(want("k", &json!([[1]])).is_err());
        assert!(want("bad key", &json!("x")).is_err());
        assert!(want("meta.ok", &json!("x")).is_ok());
    }

    #[test]
    fn prop_lines_gather_meta_and_reject_title() {
        let mut p = Props::new();
        p.insert("owner".into(), json!("team"));
        p.insert("meta.a".into(), json!("1"));
        p.insert("meta.b".into(), json!("x y"));
        assert_eq!(
            prop_lines(&p).unwrap(),
            vec![
                "owner: team".to_string(),
                "meta { a: 1, b: x y }".to_string()
            ]
        );
        let mut t = Props::new();
        t.insert("title".into(), json!("T"));
        assert!(prop_lines(&t).is_err());
    }

    #[test]
    fn cat_orders_root_and_block_statements() {
        let e = || What::Elem(String::new());
        assert!(cat(&What::Landscape, true) < cat(&e(), true));
        assert!(cat(&e(), true) < cat(&What::Relation, true));
        assert!(cat(&What::Relation, true) < cat(&What::Process(String::new()), true));
        assert!(cat(&What::Meta, false) < cat(&e(), false));
        assert!(cat(&e(), false) < cat(&What::Relation, false));
    }

    #[test]
    fn line_helpers_handle_crlf_and_indent() {
        let t = "a\r\n  b\r\nc";
        assert_eq!(line_start(t, 6), 3);
        assert_eq!(line_start(t, 1), 0);
        assert_eq!(eol(t, 0), 1);
        assert_eq!(eol(t, 3), 6);
        assert_eq!(eol(t, 8), t.len());
        assert_eq!(next_line(t, 0), 3);
        assert_eq!(next_line(t, 8), t.len());
        assert_eq!(indent_at(t, 6), "  ");
        assert_eq!(indent_at(t, 0), "");
        assert_eq!(indented("a\n\nb", "  "), "  a\n\n  b");
        assert!(blank("a\n  \nb", 2));
        assert!(!blank("a\nb", 2));
    }
}
