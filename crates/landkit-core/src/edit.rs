//! Edits on the lossless tree (S5, design §6). Every op is an "ensure" (repeating it is a no-op),
//! `apply` is all or nothing, and an op only touches the bytes it must, so comments and layout of
//! untouched lines survive. Each op re-analyses the workspace, so later ops see earlier ones.

pub mod diff;
pub mod place;
pub mod rename;

use std::cell::Cell;
use std::collections::HashSet;
use std::fmt;

use crate::cst::{Node, SyntaxKind as K, TokenKind as T};
use crate::diag::{Code, Counts, Diagnostic, Severity};
use crate::model::{relation_id, Kind, Model};
use crate::ops::{EditOp, Props};
use crate::resolve::{analyze, contains, is_id, nearest, Analysis};
use crate::source::{SourceFile, Workspace};

use place::{label_text, quote, scalar_of, unquote, want, Want};

#[derive(Clone, Debug, Default)]
pub struct ApplyOptions {
    pub dry_run: bool,
    pub force: bool,
    /// Target file for new statements (`--file`); created when missing.
    pub file: Option<String>,
}

#[derive(Clone, Debug)]
pub struct EditResult {
    pub changed: bool,
    /// New text of the changed files; empty on a dry run.
    pub files: Vec<SourceFile>,
    /// Unified diff of all changed files.
    pub diff: String,
    pub before: Counts,
    pub after: Counts,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EditError {
    Unknown {
        id: String,
        suggest: Option<String>,
    },
    Referenced {
        id: String,
        by: Vec<String>,
    },
    AddsErrors {
        diagnostics: Vec<Diagnostic>,
    },
    Invalid {
        message: String,
    },
    /// The edit would write a credential-looking value (L306) into `file`. Never forceable; the
    /// value itself is not carried, so no error path can echo it.
    Credential {
        file: String,
    },
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EditError::Unknown { id, suggest } => {
                write!(f, "unknown `{id}`")?;
                match suggest {
                    Some(s) => write!(f, "; did you mean `{s}`?"),
                    None => Ok(()),
                }
            }
            EditError::Referenced { id, by } => {
                write!(f, "`{id}` is still referenced by {}", by.join(", "))
            }
            EditError::AddsErrors { diagnostics } => {
                write!(f, "the edit adds {} error(s)", diagnostics.len())
            }
            EditError::Invalid { message } => f.write_str(message),
            EditError::Credential { file } => write!(
                f,
                "refused: the edit writes a credential-looking value into `{file}` (L306); \
                 store it in a secret manager and describe it with a `secret` element"
            ),
        }
    }
}

pub(crate) fn invalid(message: impl Into<String>) -> EditError {
    EditError::Invalid {
        message: message.into(),
    }
}

/// Applies `ops` in order; any failure leaves every file as it was.
pub fn apply(ws: &Workspace, ops: &[EditOp], opts: &ApplyOptions) -> Result<EditResult, EditError> {
    let before = analyze(ws).model.diagnostics;
    let mut cur = ws.clone();
    for op in ops {
        let an = analyze(&cur);
        let doc = Doc::new(&cur, &an, opts.file.as_deref());
        let mut ed = Edits::default();
        doc.op(op, &mut ed)?;
        cur = ed.apply(&cur)?;
    }
    let after = analyze(&cur).model.diagnostics;
    let old = |p: &str| {
        ws.files
            .iter()
            .find(|f| f.path == p)
            .map(|f| f.text.as_str())
    };
    let files: Vec<SourceFile> = cur
        .files
        .into_iter()
        .filter(|f| old(&f.path) != Some(f.text.as_str()))
        .collect();
    // Before `force` and dry runs: L306 is the one error no flag may write.
    if let Some(f) = files
        .iter()
        .find(|f| crate::secret::adds_credential(old(&f.path), &f.text))
    {
        return Err(EditError::Credential {
            file: f.path.clone(),
        });
    }
    let added = added_errors(&before, &after);
    if !added.is_empty() && !opts.force {
        return Err(EditError::AddsErrors { diagnostics: added });
    }
    let diff = files
        .iter()
        .map(|f| diff::unified(&f.path, old(&f.path), &f.text))
        .collect();
    Ok(EditResult {
        changed: !files.is_empty(),
        files: if opts.dry_run { vec![] } else { files },
        diff,
        before: Counts::of(&before),
        after: Counts::of(&after),
        diagnostics: after,
    })
}

/// Errors of `after` with no equal (code, message) error in `before`; positions shift on edits.
fn added_errors(before: &[Diagnostic], after: &[Diagnostic]) -> Vec<Diagnostic> {
    let err = |d: &&Diagnostic| d.severity == Severity::Error;
    let mut pool: Vec<(Code, &str)> = before
        .iter()
        .filter(err)
        .map(|d| (d.code, d.message.as_str()))
        .collect();
    after
        .iter()
        .filter(err)
        .filter(
            |d| match pool.iter().position(|p| *p == (d.code, d.message.as_str())) {
                Some(i) => {
                    pool.swap_remove(i);
                    false
                }
                None => true,
            },
        )
        .cloned()
        .collect()
}

// ---- text edits ------------------------------------------------------------------------

struct Ed {
    path: String,
    start: usize,
    end: usize,
    text: String,
}

/// Byte edits of one op. Overlapping deletions merge; inserts at one offset keep their order.
#[derive(Default)]
pub(crate) struct Edits {
    v: Vec<Ed>,
}

impl Edits {
    pub(crate) fn put(&mut self, path: &str, start: usize, end: usize, text: impl Into<String>) {
        self.v.push(Ed {
            path: path.to_string(),
            start,
            end,
            text: text.into(),
        });
    }

    fn apply(self, ws: &Workspace) -> Result<Workspace, EditError> {
        let mut files = ws.files.clone();
        let mut paths: Vec<&str> = self.v.iter().map(|e| e.path.as_str()).collect();
        paths.sort_unstable();
        paths.dedup();
        for path in paths {
            let i = match files.iter().position(|f| f.path == path) {
                Some(i) => i,
                None => {
                    files.push(SourceFile::new(path, ""));
                    files.len() - 1
                }
            };
            let text = &files[i].text;
            let crlf = text.contains("\r\n");
            let mut eds: Vec<(usize, &Ed)> = self
                .v
                .iter()
                .enumerate()
                .filter(|(_, e)| e.path == path)
                .collect();
            eds.sort_by_key(|(n, e)| (e.start, e.end > e.start, *n));
            eds.dedup_by(|a, b| (a.1.start, a.1.end, &a.1.text) == (b.1.start, b.1.end, &b.1.text));
            let mut out = String::with_capacity(text.len());
            let mut pos = 0;
            for (_, e) in eds {
                if e.start < pos {
                    if e.text.is_empty() {
                        pos = pos.max(e.end);
                        continue;
                    }
                    return Err(invalid("internal: overlapping edits"));
                }
                out.push_str(&text[pos..e.start]);
                if crlf {
                    out.push_str(&e.text.replace('\n', "\r\n"));
                } else {
                    out.push_str(&e.text);
                }
                pos = e.end;
            }
            out.push_str(&text[pos..]);
            files[i].text = out;
        }
        Ok(Workspace::new(files))
    }
}

// ---- statement index -------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum What {
    Elem(String),
    Team(String),
    Process(String),
    View(String),
    Landscape,
    Relation,
    /// BPMN element id of the step.
    Step(String),
    /// Canonical key.
    Prop(String),
    Meta,
}

pub(crate) struct St<'a> {
    pub file: u32,
    pub node: &'a Node,
    /// Index of the statement whose block holds this one; `None` at the file root.
    pub owner: Option<usize>,
    /// Enclosing element for name lookup (`""` outside elements).
    pub scope: String,
    /// Enclosing process (steps, source-less relations).
    pub process: Option<String>,
    pub what: What,
}

/// Where a statement goes: a file root or the block of a statement.
pub(crate) enum Cont {
    Root(String),
    Block(usize),
}

/// One endpoint group of a relation; `None` node = the implicit source of `-> x`.
pub(crate) struct Group<'a> {
    pub bi: bool,
    pub paths: Vec<(Option<&'a Node>, Option<String>)>,
}

/// A written path and what it names (FQN or `process:<id>`).
pub(crate) struct PathRef<'a> {
    pub st: usize,
    pub node: &'a Node,
    pub target: Option<String>,
    pub decl: bool,
}

pub(crate) enum Tgt {
    Elem(String),
    Team(String),
    Process(String),
    View(String),
    Rel(String),
}

pub(crate) struct Doc<'a> {
    pub ws: &'a Workspace,
    pub m: &'a Model,
    pub st: Vec<St<'a>>,
    pub roots: Vec<&'a Node>,
    /// `--file`.
    pub file: Option<&'a str>,
    /// A statement being moved: never an insertion anchor.
    pub hidden: Cell<Option<usize>>,
}

pub(crate) fn child(n: &Node, kind: K) -> Option<&Node> {
    n.nodes().find(|c| c.kind == kind)
}

pub(crate) fn join(scope: &str, rest: &str) -> String {
    if scope.is_empty() {
        rest.to_string()
    } else {
        format!("{scope}.{rest}")
    }
}

pub(crate) fn parent_of(fqn: &str) -> &str {
    fqn.rfind('.').map_or("", |i| &fqn[..i])
}

pub(crate) fn last_seg(fqn: &str) -> &str {
    fqn.rfind('.').map_or(fqn, |i| &fqn[i + 1..])
}

pub(crate) fn in_sub(x: &str, root: &str) -> bool {
    x == root || x.strip_prefix(root).is_some_and(|r| r.starts_with('.'))
}

pub(crate) fn segs(path: &Node, src: &str) -> Vec<String> {
    path.child_tokens()
        .filter(|t| t.kind == T::Ident)
        .map(|t| t.text(src).to_string())
        .collect()
}

fn canonical(key: &str) -> &str {
    match key {
        "description" => "desc",
        "technology" => "tech",
        k => k,
    }
}

/// Name lookup of design §2.3: the first segment in `scope`, then each enclosing element
/// outward, then the root; the rest must exist below it.
pub(crate) fn lookup(has: &dyn Fn(&str) -> bool, scope: &str, segs: &[String]) -> Option<String> {
    let mut base = scope;
    loop {
        if has(&join(base, &segs[0])) {
            let full = join(base, &segs.join("."));
            return has(&full).then_some(full);
        }
        if base.is_empty() {
            return None;
        }
        base = parent_of(base);
    }
}

/// FQN a declaration path names (the literal pass of `resolve`).
fn decl_fqn(lit: &HashSet<String>, scope: &str, segs: &[String]) -> String {
    if segs.len() == 1 {
        return join(scope, &segs[0]);
    }
    let mut base = scope;
    while !lit.contains(&join(base, &segs[0])) && !base.is_empty() {
        base = parent_of(base);
    }
    if !lit.contains(&join(base, &segs[0])) {
        base = scope;
    }
    join(base, &segs.join("."))
}

fn literal(n: &Node, scope: &str, src: &str, out: &mut HashSet<String>) {
    for c in n.nodes() {
        match c.kind {
            K::Element => {
                let Some(p) = child(c, K::Path) else { continue };
                let fqn = join(scope, &segs(p, src).join("."));
                if let Some(b) = child(c, K::Block) {
                    literal(b, &fqn, src, out);
                }
                out.insert(fqn);
            }
            K::Block => literal(c, scope, src, out),
            _ => {}
        }
    }
}

impl<'a> Doc<'a> {
    pub(crate) fn new(ws: &'a Workspace, an: &'a Analysis, file: Option<&'a str>) -> Self {
        let mut lit = HashSet::new();
        for (p, f) in an.files.iter().zip(&ws.files) {
            literal(&p.root, "", &f.text, &mut lit);
        }
        let mut d = Doc {
            ws,
            m: &an.model,
            st: vec![],
            roots: an.files.iter().map(|p| &p.root).collect(),
            file,
            hidden: Cell::new(None),
        };
        for (i, p) in an.files.iter().enumerate() {
            d.walk(i as u32, &p.root, None, "", None, &lit);
        }
        d
    }

    fn walk(
        &mut self,
        file: u32,
        container: &'a Node,
        owner: Option<usize>,
        scope: &str,
        process: Option<&str>,
        lit: &HashSet<String>,
    ) {
        let src = self.src(file);
        let head = |c: &Node| child(c, K::Path).map(|p| segs(p, src).join("."));
        for c in container.nodes() {
            let what = match c.kind {
                K::Element => match child(c, K::Path) {
                    Some(p) => What::Elem(decl_fqn(lit, scope, &segs(p, src))),
                    None => continue,
                },
                K::Team => What::Team(head(c).unwrap_or_default()),
                K::Process => What::Process(head(c).unwrap_or_default()),
                K::View => What::View(head(c).unwrap_or_default()),
                K::Landscape => What::Landscape,
                K::Relation => What::Relation,
                K::Step => What::Step(
                    match (
                        child(c, K::Path),
                        c.child_tokens().find(|t| t.kind == T::String),
                    ) {
                        (Some(p), _) => segs(p, src).join("."),
                        (None, Some(t)) => unquote(t.text(src)),
                        _ => continue,
                    },
                ),
                K::Property => match c.child_tokens().find(|t| t.kind == T::Ident) {
                    Some(t) => What::Prop(canonical(t.text(src)).to_string()),
                    None => continue,
                },
                K::Meta => What::Meta,
                _ => continue,
            };
            let i = self.st.len();
            let (inner_scope, inner_proc) = match &what {
                What::Elem(f) => (f.clone(), None),
                What::Process(p) => (String::new(), Some(p.clone())),
                _ => (scope.to_string(), process.map(str::to_string)),
            };
            self.st.push(St {
                file,
                node: c,
                owner,
                scope: scope.to_string(),
                process: process.map(str::to_string),
                what,
            });
            if let Some(b) = child(c, K::Block) {
                self.walk(file, b, Some(i), &inner_scope, inner_proc.as_deref(), lit);
            }
        }
    }

    pub(crate) fn src(&self, file: u32) -> &'a str {
        &self.ws.files[file as usize].text
    }

    pub(crate) fn path(&self, file: u32) -> &'a str {
        &self.ws.files[file as usize].path
    }

    pub(crate) fn has_elem(&self) -> impl Fn(&str) -> bool + '_ {
        |f: &str| self.m.elements.contains_key(f)
    }

    /// Statements directly in a container, in source order (a moved statement excluded).
    pub(crate) fn items(&self, cont: &Cont) -> Vec<usize> {
        let hidden = self.hidden.get();
        (0..self.st.len())
            .filter(|&i| Some(i) != hidden)
            .filter(|&i| {
                let s = &self.st[i];
                match cont {
                    Cont::Root(p) => s.owner.is_none() && self.path(s.file) == p,
                    Cont::Block(o) => s.owner == Some(*o),
                }
            })
            .collect()
    }

    pub(crate) fn cont_of(&self, i: usize) -> Cont {
        match self.st[i].owner {
            Some(o) => Cont::Block(o),
            None => Cont::Root(self.path(self.st[i].file).to_string()),
        }
    }

    /// Is a statement of `set`, or below one?
    pub(crate) fn under(&self, i: usize, set: &HashSet<usize>) -> bool {
        let mut o = Some(i);
        while let Some(x) = o {
            if set.contains(&x) {
                return true;
            }
            o = self.st[x].owner;
        }
        false
    }

    /// Resolves a reference like `resolve` does for relations and steps.
    pub(crate) fn resolve(&self, scope: &str, segs: &[String]) -> Option<String> {
        lookup(&self.has_elem(), scope, segs).or_else(|| {
            (segs.len() == 1 && self.m.processes.contains_key(&segs[0]))
                .then(|| format!("process:{}", segs[0]))
        })
    }

    pub(crate) fn groups(&self, i: usize) -> Vec<Group<'a>> {
        let s = &self.st[i];
        let src = self.src(s.file);
        let mut out: Vec<Group<'a>> = vec![];
        let mut bi = false;
        for c in &s.node.children {
            match c {
                crate::cst::Child::Token(t) if matches!(t.kind, T::Arrow | T::BiArrow) => {
                    if out.is_empty() {
                        let own = match &s.process {
                            Some(p) if s.scope.is_empty() => Some(format!("process:{p}")),
                            _ => (!s.scope.is_empty()).then(|| s.scope.clone()),
                        };
                        out.push(Group {
                            bi: false,
                            paths: vec![(None, own)],
                        });
                    }
                    bi = t.kind == T::BiArrow;
                }
                crate::cst::Child::Node(r) if r.kind == K::Refs => {
                    let paths = r
                        .nodes()
                        .filter(|p| p.kind == K::Path)
                        .map(|p| (Some(p), self.resolve(&s.scope, &segs(p, src))))
                        .collect();
                    out.push(Group { bi, paths });
                }
                _ => {}
            }
        }
        out
    }

    pub(crate) fn label(&self, i: usize) -> Option<String> {
        let s = &self.st[i];
        child(s.node, K::Value).and_then(|v| scalar_of(v, self.src(s.file)))
    }

    /// (from, to) pairs a relation statement creates.
    pub(crate) fn pairs(&self, i: usize) -> Vec<(String, String)> {
        let g = self.groups(i);
        let mut out = vec![];
        for w in g.windows(2) {
            for f in w[0].paths.iter().filter_map(|p| p.1.clone()) {
                for t in w[1].paths.iter().filter_map(|p| p.1.clone()) {
                    out.push((f.clone(), t.clone()));
                    if w[1].bi {
                        out.push((t, f.clone()));
                    }
                }
            }
        }
        out
    }

    fn rel_ids(&self, i: usize) -> Vec<String> {
        let label = self.label(i);
        self.pairs(i)
            .iter()
            .map(|(f, t)| relation_id(f, t, label.as_deref()))
            .collect()
    }

    /// Resolved targets of a step.
    pub(crate) fn step_paths(&self, i: usize) -> Vec<(&'a Node, Option<String>)> {
        let s = &self.st[i];
        let src = self.src(s.file);
        child(s.node, K::Refs)
            .map(|r| {
                r.nodes()
                    .filter(|p| p.kind == K::Path)
                    .map(|p| (p, lookup(&self.has_elem(), "", &segs(p, src))))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Every written element or process path: declarations, relation endpoints, step targets.
    pub(crate) fn paths(&self) -> Vec<PathRef<'a>> {
        let mut out = vec![];
        for (i, s) in self.st.iter().enumerate() {
            match &s.what {
                What::Elem(f) => {
                    if let Some(p) = child(s.node, K::Path) {
                        out.push(PathRef {
                            st: i,
                            node: p,
                            target: Some(f.clone()),
                            decl: true,
                        });
                    }
                }
                What::Relation => {
                    for g in self.groups(i) {
                        for (n, t) in g.paths {
                            if let Some(node) = n {
                                out.push(PathRef {
                                    st: i,
                                    node,
                                    target: t,
                                    decl: false,
                                });
                            }
                        }
                    }
                }
                What::Step(_) => {
                    for (node, t) in self.step_paths(i) {
                        out.push(PathRef {
                            st: i,
                            node,
                            target: t,
                            decl: false,
                        });
                    }
                }
                _ => {}
            }
        }
        out
    }

    pub(crate) fn unknown(&self, id: &str) -> EditError {
        let m = self.m;
        let cands = m
            .elements
            .keys()
            .map(String::as_str)
            .chain(m.teams.keys().map(String::as_str))
            .chain(m.views.iter().filter(|v| !v.1.auto).map(|v| v.0.as_str()))
            .chain(m.relations.iter().map(|r| r.id.as_str()));
        let suggest = match id.strip_prefix("process:") {
            Some(p) => {
                nearest(p, m.processes.keys().map(String::as_str)).map(|p| format!("process:{p}"))
            }
            None => nearest(id, cands).map(str::to_string),
        };
        EditError::Unknown {
            id: id.to_string(),
            suggest,
        }
    }

    pub(crate) fn target(&self, id: &str) -> Result<Tgt, EditError> {
        let m = self.m;
        if let Some(p) = id.strip_prefix("process:") {
            if m.processes.contains_key(p) {
                return Ok(Tgt::Process(p.to_string()));
            }
        } else if m.elements.contains_key(id) {
            return Ok(Tgt::Elem(id.to_string()));
        } else if m.teams.contains_key(id) {
            return Ok(Tgt::Team(id.to_string()));
        } else if m
            .relations
            .iter()
            .any(|r| r.id == id && r.derived.is_none())
        {
            return Ok(Tgt::Rel(id.to_string()));
        } else if m.views.get(id).is_some_and(|v| !v.auto) {
            return Ok(Tgt::View(id.to_string()));
        }
        Err(self.unknown(id))
    }

    /// Statements that declare a target (for a relation: the statements that create it).
    pub(crate) fn decls(&self, t: &Tgt) -> Vec<usize> {
        (0..self.st.len())
            .filter(|&i| match (t, &self.st[i].what) {
                (Tgt::Elem(a), What::Elem(b))
                | (Tgt::Team(a), What::Team(b))
                | (Tgt::Process(a), What::Process(b))
                | (Tgt::View(a), What::View(b)) => a == b,
                (Tgt::Rel(r), What::Relation) => self.rel_ids(i).contains(r),
                _ => false,
            })
            .collect()
    }

    /// Property statements with canonical `key` in the blocks of `owners`.
    fn props_in(&self, owners: &[usize], key: &str) -> Vec<usize> {
        owners
            .iter()
            .flat_map(|&o| self.items(&Cont::Block(o)))
            .filter(|&i| self.st[i].what == What::Prop(key.to_string()))
            .collect()
    }

    fn metas_in(&self, owners: &[usize]) -> Vec<usize> {
        owners
            .iter()
            .flat_map(|&o| self.items(&Cont::Block(o)))
            .filter(|&i| self.st[i].what == What::Meta)
            .collect()
    }

    /// The root file for a new top-level statement of category `cat`.
    pub(crate) fn root_file(&self, cat: u8) -> String {
        if let Some(f) = self.file {
            return f.to_string();
        }
        let last = (0..self.st.len())
            .rev()
            .find(|&i| self.st[i].owner.is_none() && place::cat(&self.st[i].what, true) == cat);
        match (last, self.ws.files.first()) {
            (Some(i), _) => self.path(self.st[i].file).to_string(),
            (None, Some(f)) => f.path.clone(),
            (None, None) => "main.land".to_string(),
        }
    }

    // ---- ops ---------------------------------------------------------------------------

    fn op(&self, op: &EditOp, ed: &mut Edits) -> Result<(), EditError> {
        match op {
            EditOp::Add {
                kind,
                id,
                title,
                props,
            } => self.add(kind, id, title.as_deref(), props, ed),
            EditOp::Set { id, props } => {
                let t = self.target(id)?;
                let decls = self.decls(&t);
                if decls.is_empty() {
                    return Err(invalid(format!(
                        "`{id}` is implicit; declare it with `add` first"
                    )));
                }
                if matches!(t, Tgt::Rel(_)) && decls.iter().any(|&d| self.pairs(d).len() > 1) {
                    return Err(invalid(format!(
                        "relation `{id}` shares its statement with others; split it first"
                    )));
                }
                self.set_on(&decls, None, props, ed)
            }
            EditOp::Unset { id, keys } => self.unset(id, keys, ed),
            EditOp::Connect {
                from,
                to,
                label,
                props,
            } => self.connect(from, to, label.as_deref(), props, ed),
            EditOp::Disconnect { from, to, label } => {
                self.endpoint(from)?;
                self.endpoint(to)?;
                let low = label.as_deref().map(str::to_lowercase);
                let dels = self.drop_pairs(
                    &|f, t, l| {
                        f == from
                            && t == to
                            && low
                                .as_ref()
                                .is_none_or(|w| l.map(str::to_lowercase).as_ref() == Some(w))
                    },
                    &HashSet::new(),
                    ed,
                )?;
                self.delete(dels, ed);
                Ok(())
            }
            EditOp::Link {
                process,
                element,
                targets,
                note,
            } => self.link(process, element, targets, note.as_deref(), ed),
            EditOp::Unlink {
                process,
                element,
                targets,
            } => {
                let p = process.strip_prefix("process:").unwrap_or(process);
                if !self.m.processes.contains_key(p) {
                    return Err(self.unknown(&format!("process:{p}")));
                }
                let dels = self.unlink(
                    &|pr, el, t| {
                        pr == p
                            && el == element
                            && targets
                                .as_ref()
                                .is_none_or(|ts| ts.iter().any(|x| Some(x.as_str()) == t))
                    },
                    ed,
                );
                self.delete(dels, ed);
                Ok(())
            }
            EditOp::Rename { id, to } => self.rename(id, to, ed),
            EditOp::Move { id, parent } => self.move_to(id, parent.as_deref(), ed),
            EditOp::Remove { id, cascade } => self.remove(id, *cascade, ed),
        }
    }

    fn endpoint(&self, id: &str) -> Result<(), EditError> {
        let ok = match id.strip_prefix("process:") {
            Some(p) => self.m.processes.contains_key(p),
            None => self.m.elements.contains_key(id),
        };
        if ok {
            Ok(())
        } else {
            Err(self.unknown(id))
        }
    }

    fn add(
        &self,
        kind: &str,
        id: &str,
        title: Option<&str>,
        props: &Props,
        ed: &mut Edits,
    ) -> Result<(), EditError> {
        let id = if kind == "process" {
            id.strip_prefix("process:").unwrap_or(id)
        } else {
            id
        };
        if id.is_empty() || !id.split('.').all(is_id) {
            return Err(invalid(format!("`{id}` is not a valid id")));
        }
        let lines = place::prop_lines(props)?;
        let block = if lines.is_empty() {
            String::new()
        } else {
            format!(" {{ {} }}", lines.join(", "))
        };
        let title_s = title.map(|t| format!(" {}", quote(t))).unwrap_or_default();
        let mut top = |cat: u8, exists: bool, t: Tgt, empty: &str| {
            if exists {
                return self.set_on(&self.decls(&t), title, props, ed);
            }
            if id.contains('.') {
                return Err(invalid(format!("a {kind} id has no `.`: `{id}`")));
            }
            let block = if block.is_empty() { empty } else { &block };
            let line = format!("{kind} {id}{title_s}{block}");
            self.insert(&Cont::Root(self.root_file(cat)), cat, &[line], None, ed);
            Ok(())
        };
        let m = self.m;
        match kind {
            "team" => return top(1, m.teams.contains_key(id), Tgt::Team(id.into()), ""),
            "process" => {
                let t = Tgt::Process(id.into());
                return top(4, m.processes.contains_key(id), t, " {}");
            }
            "view" => {
                let exists = m.views.get(id).is_some_and(|v| !v.auto);
                return top(5, exists, Tgt::View(id.into()), " {}");
            }
            _ => {}
        }
        let k = Kind::parse(kind).ok_or_else(|| {
            invalid(format!(
                "unknown kind `{kind}`; use an element kind, `team`, `process` or `view`"
            ))
        })?;
        if let Some(e) = m.elements.get(id).filter(|e| !e.implicit) {
            if e.kind != k {
                return Err(invalid(format!(
                    "`{id}` is a {}, not a {kind}",
                    e.kind.as_str()
                )));
            }
            return self.set_on(&self.decls(&Tgt::Elem(id.into())), title, props, ed);
        }
        let parent = parent_of(id);
        let make = |path: &str| format!("{kind} {path}{title_s}{block}");
        if !parent.is_empty() {
            let Some(pe) = m.elements.get(parent) else {
                return Err(self.unknown(parent));
            };
            if !contains(pe.kind, k) {
                return Err(invalid(format!(
                    "a {} cannot hold a {kind}",
                    pe.kind.as_str()
                )));
            }
        }
        self.place_elem(id, &make, ed);
        Ok(())
    }

    /// Sets the title and properties on existing declarations `decls`.
    pub(crate) fn set_on(
        &self,
        decls: &[usize],
        title: Option<&str>,
        props: &Props,
        ed: &mut Edits,
    ) -> Result<(), EditError> {
        let mut title = title.map(str::to_string);
        let mut plain: Vec<(String, Want)> = vec![];
        let mut meta: Vec<(String, Want)> = vec![];
        for (k, v) in props {
            if k == "title" {
                title = Some(
                    v.as_str()
                        .ok_or_else(|| invalid("`title` is a string"))?
                        .to_string(),
                );
            } else if let Some(mk) = k.strip_prefix("meta.") {
                meta.push((canonical(mk).to_string(), want(k, v)?));
            } else {
                plain.push((canonical(k).to_string(), want(k, v)?));
            }
        }
        if let Some(t) = title {
            self.set_title(decls, &t, ed)?;
        }
        let mut new_lines = vec![];
        for (k, w) in plain {
            match self.props_in(decls, &k).first() {
                Some(&p) => self.replace_value(p, &w, ed),
                None => new_lines.push(format!("{k}: {}", place::render(&w))),
            }
        }
        if !meta.is_empty() {
            match self.metas_in(decls).first() {
                Some(&mi) => {
                    let mut add = vec![];
                    for (k, w) in meta {
                        match self.props_in(&[mi], &k).first() {
                            Some(&p) => self.replace_value(p, &w, ed),
                            None => add.push(format!("{k}: {}", place::render(&w))),
                        }
                    }
                    if !add.is_empty() {
                        self.insert_props(mi, add, ed);
                    }
                }
                None => {
                    let items: Vec<String> = meta
                        .iter()
                        .map(|(k, w)| format!("{k}: {}", place::render(w)))
                        .collect();
                    new_lines.push(format!("meta {{ {} }}", items.join(", ")));
                }
            }
        }
        if !new_lines.is_empty() {
            let d = decls
                .iter()
                .copied()
                .find(|&d| child(self.st[d].node, K::Block).is_some())
                .unwrap_or(decls[0]);
            self.insert_props(d, new_lines, ed);
        }
        Ok(())
    }

    fn set_title(&self, decls: &[usize], title: &str, ed: &mut Edits) -> Result<(), EditError> {
        let s = &self.st[decls[0]];
        let path = self.path(s.file);
        let current = decls.iter().find_map(|&d| {
            let n = self.st[d].node;
            n.child_tokens()
                .find(|t| t.kind == T::String)
                .map(|t| (d, *t))
        });
        match (&s.what, current) {
            (What::Relation | What::Landscape, _) => Err(invalid("relations have no title")),
            (_, Some((d, t))) => {
                let st = &self.st[d];
                if unquote(t.text(self.src(st.file))) != title {
                    ed.put(
                        self.path(st.file),
                        t.span.start as usize,
                        t.span.end as usize,
                        quote(title),
                    );
                }
                Ok(())
            }
            (_, None) => {
                if let What::Elem(f) = &s.what {
                    if last_seg(f) == title {
                        return Ok(());
                    }
                }
                let p = child(s.node, K::Path).ok_or_else(|| invalid("no name"))?;
                let at = p.span.end as usize;
                ed.put(path, at, at, format!(" {}", quote(title)));
                Ok(())
            }
        }
    }

    fn replace_value(&self, prop: usize, w: &Want, ed: &mut Edits) {
        let s = &self.st[prop];
        let src = self.src(s.file);
        let Some(v) = child(s.node, K::Value) else {
            return;
        };
        if place::have(v, src) != *w {
            ed.put(
                self.path(s.file),
                v.span.start as usize,
                v.span.end as usize,
                place::render(w),
            );
        }
    }

    fn unset(&self, id: &str, keys: &[String], ed: &mut Edits) -> Result<(), EditError> {
        let t = self.target(id)?;
        let decls = self.decls(&t);
        if matches!(t, Tgt::Rel(_)) && decls.iter().any(|&d| self.pairs(d).len() > 1) {
            return Err(invalid(format!(
                "relation `{id}` shares its statement with others; split it first"
            )));
        }
        let mut dels = vec![];
        for k in keys {
            if k == "title" {
                return Err(invalid("`title` cannot be unset; set another one"));
            }
            match k.strip_prefix("meta.") {
                Some(mk) => dels.extend(self.props_in(&self.metas_in(&decls), canonical(mk))),
                None => dels.extend(self.props_in(&decls, canonical(k))),
            }
        }
        self.delete(dels, ed);
        Ok(())
    }

    fn connect(
        &self,
        from: &str,
        to: &str,
        label: Option<&str>,
        props: &Props,
        ed: &mut Edits,
    ) -> Result<(), EditError> {
        self.endpoint(from)?;
        self.endpoint(to)?;
        let low = label.map(str::to_lowercase);
        if let Some(r) = self.m.relations.iter().find(|r| {
            r.derived.is_none()
                && r.from == from
                && r.to == to
                && r.label.as_deref().map(str::to_lowercase) == low
        }) {
            if props.is_empty() {
                return Ok(());
            }
            return self.op(
                &EditOp::Set {
                    id: r.id.clone(),
                    props: props.clone(),
                },
                ed,
            );
        }
        let (cont, scope) = self.rel_home(from, to);
        let lines = place::prop_lines(props)?;
        let mut text = format!(
            "{} -> {}",
            self.short(&scope, from)?,
            self.short(&scope, to)?
        );
        if let Some(l) = label {
            text.push_str(&format!(": {}", label_text(l)));
        }
        if !lines.is_empty() {
            text.push_str(&format!(" {{ {} }}", lines.join(", ")));
        }
        let anchor = self
            .items(&cont)
            .into_iter()
            .filter(|&i| {
                self.st[i].what == What::Relation && self.pairs(i).iter().any(|p| p.0 == from)
            })
            .last();
        let cat = place::cat(&What::Relation, matches!(cont, Cont::Root(_)));
        self.insert(&cont, cat, &[text], anchor, ed);
        Ok(())
    }

    /// Block of the nearest common ancestor with a block, else a file root, plus its scope.
    fn rel_home(&self, from: &str, to: &str) -> (Cont, String) {
        let mut common = String::new();
        if !from.starts_with("process:") && !to.starts_with("process:") {
            let (a, b): (Vec<&str>, Vec<&str>) =
                (from.split('.').collect(), to.split('.').collect());
            let n = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
            common = a[..n].join(".");
        }
        let mut c = common.as_str();
        while !c.is_empty() {
            if let Some(d) = self.decl_with_block(c) {
                return (Cont::Block(d), c.to_string());
            }
            c = parent_of(c);
        }
        let file = self.file.map(str::to_string).unwrap_or_else(|| {
            let same = (0..self.st.len()).rev().find(|&i| {
                self.st[i].owner.is_none()
                    && self.st[i].what == What::Relation
                    && self.pairs(i).iter().any(|p| p.0 == from)
            });
            let decl = (0..self.st.len()).find(|&i| self.st[i].what == What::Elem(from.into()));
            match same.or(decl) {
                Some(i) => self.path(self.st[i].file).to_string(),
                None => self.root_file(3),
            }
        });
        (Cont::Root(file), String::new())
    }

    /// First declaration of element `f` with a block, in `--file` when given.
    pub(crate) fn decl_with_block(&self, f: &str) -> Option<usize> {
        (0..self.st.len()).find(|&i| {
            self.st[i].what == What::Elem(f.to_string())
                && Some(i) != self.hidden.get()
                && child(self.st[i].node, K::Block).is_some()
                && self.file.is_none_or(|p| self.path(self.st[i].file) == p)
        })
    }

    /// Shortest path naming `target` from `scope`.
    pub(crate) fn short(&self, scope: &str, target: &str) -> Result<String, EditError> {
        self.short_in(&self.has_elem(), scope, target)
    }

    pub(crate) fn short_in(
        &self,
        has: &dyn Fn(&str) -> bool,
        scope: &str,
        target: &str,
    ) -> Result<String, EditError> {
        if let Some(p) = target.strip_prefix("process:") {
            if lookup(has, scope, &[p.to_string()]).is_none() {
                return Ok(p.to_string());
            }
        } else {
            let segs: Vec<String> = target.split('.').map(str::to_string).collect();
            for k in 1..=segs.len() {
                let cand = &segs[segs.len() - k..];
                if lookup(has, scope, cand).as_deref() == Some(target) {
                    return Ok(cand.join("."));
                }
            }
        }
        Err(invalid(format!("`{target}` cannot be named from here")))
    }

    /// Drops the relation pairs matching `hit` from statements outside `skip`; returns the
    /// statements to delete whole.
    pub(crate) fn drop_pairs(
        &self,
        hit: &dyn Fn(&str, &str, Option<&str>) -> bool,
        skip: &HashSet<usize>,
        ed: &mut Edits,
    ) -> Result<Vec<usize>, EditError> {
        let mut dels = vec![];
        for i in 0..self.st.len() {
            if self.st[i].what != What::Relation || self.under(i, skip) {
                continue;
            }
            let label = self.label(i);
            let all = self.pairs(i);
            let gone: Vec<&(String, String)> = all
                .iter()
                .filter(|(f, t)| hit(f, t, label.as_deref()))
                .collect();
            if gone.is_empty() {
                continue;
            }
            if gone.len() == all.len() {
                dels.push(i);
                continue;
            }
            let g = self.groups(i);
            let s = &self.st[i];
            let where_ = format!(
                "{}:{}",
                self.path(s.file),
                self.ws.files[s.file as usize].line_col(s.node.span.start).0
            );
            if g.len() != 2 || g[1].bi {
                return Err(invalid(format!(
                    "the relation at {where_} is a chain or two-way; edit it by hand"
                )));
            }
            // Keep the endpoints of a list that still have a pair left.
            let mut done = false;
            for (side, other) in [(1usize, 0usize), (0, 1)] {
                let keep: Vec<_> = g[side]
                    .paths
                    .iter()
                    .filter(|(_, x)| {
                        !g[other].paths.iter().all(|(_, y)| {
                            let (f, t) = if side == 1 { (y, x) } else { (x, y) };
                            match (f, t) {
                                (Some(f), Some(t)) => hit(f, t, label.as_deref()),
                                _ => false,
                            }
                        })
                    })
                    .collect();
                let rest_ok = all.len() - gone.len() == keep.len() * g[other].paths.len();
                if keep.len() < g[side].paths.len() && rest_ok {
                    let refs = keep
                        .iter()
                        .filter_map(|(n, _)| n.map(|n| n.text(self.src(s.file))))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let first = g[side].paths.iter().find_map(|p| p.0).expect("path");
                    let last = g[side].paths.iter().rev().find_map(|p| p.0).expect("path");
                    ed.put(
                        self.path(s.file),
                        first.span.start as usize,
                        last.span.end as usize,
                        refs,
                    );
                    done = true;
                    break;
                }
            }
            if !done {
                return Err(invalid(format!(
                    "the relation at {where_} creates other relations too; edit it by hand"
                )));
            }
        }
        Ok(dels)
    }

    fn link(
        &self,
        process: &str,
        element: &str,
        targets: &[String],
        note: Option<&str>,
        ed: &mut Edits,
    ) -> Result<(), EditError> {
        let p = process.strip_prefix("process:").unwrap_or(process);
        if !self.m.processes.contains_key(p) {
            return Err(self.unknown(&format!("process:{p}")));
        }
        for t in targets {
            if !self.m.elements.contains_key(t) {
                return Err(self.unknown(t));
            }
        }
        let steps: Vec<usize> = (0..self.st.len())
            .filter(|&i| {
                self.st[i].what == What::Step(element.to_string())
                    && self.st[i].process.as_deref() == Some(p)
            })
            .collect();
        let have: HashSet<String> = steps
            .iter()
            .flat_map(|&i| self.step_paths(i))
            .filter_map(|x| x.1)
            .collect();
        let mut add = vec![];
        for t in targets.iter().filter(|t| !have.contains(*t)) {
            add.push(self.short("", t)?);
        }
        let note_text = note.map(|n| format!(": {}", label_text(n)));
        if let Some(&s0) = steps.first() {
            let s = &self.st[s0];
            let path = self.path(s.file);
            let refs = child(s.node, K::Refs).ok_or_else(|| invalid("step without targets"))?;
            let at = refs.span.end as usize;
            if !add.is_empty() {
                ed.put(path, at, at, format!(", {}", add.join(", ")));
            }
            if let Some(n) = note {
                match child(s.node, K::Value) {
                    Some(v) if scalar_of(v, self.src(s.file)).as_deref() != Some(n) => ed.put(
                        path,
                        v.span.start as usize,
                        v.span.end as usize,
                        label_text(n),
                    ),
                    Some(_) => {}
                    None => ed.put(path, at, at, note_text.unwrap_or_default()),
                }
            }
            return Ok(());
        }
        if add.is_empty() {
            return Err(invalid("`link` needs at least one target"));
        }
        let d = (0..self.st.len())
            .find(|&i| {
                self.st[i].what == What::Process(p.to_string())
                    && child(self.st[i].node, K::Block).is_some()
            })
            .ok_or_else(|| invalid(format!("process `{p}` has no block")))?;
        let id = if element.split('.').all(is_id) {
            element.to_string()
        } else {
            quote(element)
        };
        let line = format!(
            "step {id} -> {}{}",
            add.join(", "),
            note_text.unwrap_or_default()
        );
        let anchor = self
            .items(&Cont::Block(d))
            .into_iter()
            .filter(|&i| matches!(self.st[i].what, What::Step(_)))
            .last();
        self.insert(&Cont::Block(d), 2, &[line], anchor, ed);
        Ok(())
    }

    /// Drops step targets for which `hit(process, element, target)` holds; returns the steps
    /// left without targets.
    pub(crate) fn unlink(
        &self,
        hit: &dyn Fn(&str, &str, Option<&str>) -> bool,
        ed: &mut Edits,
    ) -> Vec<usize> {
        let mut dels = vec![];
        for i in 0..self.st.len() {
            let s = &self.st[i];
            let (What::Step(el), Some(p)) = (&s.what, &s.process) else {
                continue;
            };
            let paths = self.step_paths(i);
            let keep: Vec<&Node> = paths
                .iter()
                .filter(|(_, t)| !hit(p, el, t.as_deref()))
                .map(|x| x.0)
                .collect();
            if keep.is_empty() {
                // A step with no target paths is only ours when the predicate names it.
                if paths.is_empty() && !hit(p, el, None) {
                    continue;
                }
                dels.push(i);
            } else if keep.len() < paths.len() {
                let src = self.src(s.file);
                let refs = child(s.node, K::Refs).expect("refs");
                let text: Vec<&str> = keep.iter().map(|n| n.text(src)).collect();
                ed.put(
                    self.path(s.file),
                    refs.span.start as usize,
                    refs.span.end as usize,
                    text.join(", "),
                );
            }
        }
        dels
    }

    fn remove(&self, id: &str, cascade: bool, ed: &mut Edits) -> Result<(), EditError> {
        let Ok(t) = self.target(id) else {
            return Ok(());
        };
        let mut decls: HashSet<usize> = self.decls(&t).into_iter().collect();
        let mut by: Vec<String> = vec![];
        let mut dels: Vec<usize> = vec![];
        match &t {
            Tgt::Rel(r) => {
                let r = r.clone();
                dels.extend(self.drop_pairs(
                    &|f, to, l| relation_id(f, to, l) == r,
                    &HashSet::new(),
                    ed,
                )?);
                decls.clear();
            }
            Tgt::Elem(f) => {
                decls.extend(
                    (0..self.st.len())
                        .filter(|&i| matches!(&self.st[i].what, What::Elem(e) if in_sub(e, f))),
                );
                let refd = |x: &str| in_sub(x, f);
                for i in 0..self.st.len() {
                    if self.under(i, &decls) {
                        continue;
                    }
                    if self.st[i].what == What::Relation {
                        let l = self.label(i);
                        for (a, b) in self.pairs(i) {
                            if refd(&a) || refd(&b) {
                                by.push(relation_id(&a, &b, l.as_deref()));
                            }
                        }
                    }
                    if let (What::Step(el), Some(p)) = (&self.st[i].what, &self.st[i].process) {
                        if self
                            .step_paths(i)
                            .iter()
                            .any(|x| x.1.as_deref().is_some_and(refd))
                        {
                            by.push(format!("process:{p}/{el}"));
                        }
                    }
                }
                if cascade {
                    dels.extend(self.drop_pairs(&|a, b, _| refd(a) || refd(b), &decls, ed)?);
                    dels.extend(self.unlink(&|_, _, x| x.is_some_and(refd), ed));
                }
            }
            Tgt::Team(team) => {
                for i in 0..self.st.len() {
                    let s = &self.st[i];
                    if s.what != What::Prop("owner".into()) {
                        continue;
                    }
                    let v = child(s.node, K::Value).and_then(|v| scalar_of(v, self.src(s.file)));
                    let owner = s.owner.map(|o| &self.st[o].what);
                    if v.as_deref() == Some(team)
                        && matches!(owner, Some(What::Elem(_) | What::Process(_)))
                    {
                        by.push(match owner {
                            Some(What::Elem(e)) => e.clone(),
                            Some(What::Process(p)) => format!("process:{p}"),
                            _ => unreachable!(),
                        });
                        dels.push(i);
                    }
                }
            }
            Tgt::Process(p) => {
                let me = format!("process:{p}");
                for r in &self.m.relations {
                    if r.derived.is_none() && (r.from == me || r.to == me) {
                        by.push(r.id.clone());
                    }
                }
                if cascade {
                    dels.extend(self.drop_pairs(&|a, b, _| a == me || b == me, &decls, ed)?);
                }
            }
            Tgt::View(_) => {}
        }
        by.dedup();
        if !by.is_empty() && !cascade {
            return Err(EditError::Referenced {
                id: id.to_string(),
                by,
            });
        }
        dels.extend(decls);
        self.delete(dels, ed);
        Ok(())
    }
}
