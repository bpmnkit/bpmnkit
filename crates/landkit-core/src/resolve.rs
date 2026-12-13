//! Name resolution: syntax trees of all files to the §4 model (S2).
//!
//! Three passes so declaration order never matters (D9): literal FQNs of all declarations, then
//! the declaration walk (elements, teams, processes, views, properties), then the deferred
//! references (relations, steps) once every declared element exists. Policy checks run last
//! (`check::run`). Output order is source order (files sorted by path), never hash order.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use crate::check;
use crate::cst::{Child, Node, SyntaxKind as K, Token, TokenKind as T};
use crate::diag::{sort_diagnostics, Code, Diagnostic, Severity};
use crate::model::{
    relation_id, BpmnRef, Direction, Element, Kind, Landscape, Model, Origin, Process, Relation,
    Status, Step, Team, ViewDef,
};
use crate::parse::{parse, Parsed};
use crate::source::{SourceFile, Span, Workspace};
use crate::views;

pub struct Analysis {
    pub files: Vec<Parsed>,
    pub model: Model,
}

/// Spans the checks need; the model itself keeps only `(file, line)`.
#[derive(Default)]
pub(crate) struct Index {
    /// Keyword of the first declaration; the reference path for implicit elements.
    pub elem: HashMap<String, Span>,
    /// Declared property keys per element (for `require`).
    pub declared: HashMap<String, Vec<String>>,
    /// Value span of a declared `owner`, keyed by element FQN or `process:<id>`.
    pub owner: Vec<(String, Span)>,
    pub team: HashMap<String, Span>,
    /// Statement span per relation, parallel to `Model::relations`.
    pub rel: Vec<Span>,
    /// Explicit views: keyword span and selector item spans.
    pub views: Vec<ViewSpans>,
}

pub(crate) struct ViewSpans {
    pub id: String,
    pub kw: Span,
    pub id_span: Span,
    pub include: Vec<Span>,
    pub exclude: Vec<Span>,
}

pub fn analyze(ws: &Workspace) -> Analysis {
    // Credentials are masked before anything reads the text, so no model string, diagnostic or
    // export can hold one; the masks keep byte lengths, so every span still fits the real text.
    let mut creds = vec![];
    for (i, f) in ws.files.iter().enumerate() {
        for (start, end) in crate::secret::credential_ranges(&f.text) {
            let sp = Span {
                file: i as u32,
                start: start as u32,
                end: end as u32,
            };
            creds.push((sp, false));
        }
    }
    let masked;
    let ws = if creds.is_empty() {
        ws
    } else {
        masked = Workspace {
            files: ws
                .files
                .iter()
                .map(|f| {
                    SourceFile::new(f.path.clone(), crate::secret::redact(&f.text).into_owned())
                })
                .collect(),
        };
        &masked
    };
    let mut files: Vec<Parsed> = ws
        .files
        .iter()
        .enumerate()
        .map(|(i, f)| parse(i as u32, &f.text))
        .collect();
    for (p, f) in files.iter_mut().zip(&ws.files) {
        for d in &mut p.diagnostics {
            d.file.clone_from(&f.path);
            if let Some(fix) = &mut d.fix {
                fix.file.clone_from(&f.path);
            }
        }
    }
    let mut r = R::new(ws);
    r.creds = creds;
    for p in &files {
        r.diags.extend(p.diagnostics.iter().cloned());
    }
    let roots: Vec<&Node> = files.iter().map(|p| &p.root).collect();
    r.literal(&roots);
    for root in &roots {
        r.walk(root, &Scope::Root);
    }
    r.finish_tree(true);
    let deferred = std::mem::take(&mut r.deferred);
    for d in deferred {
        match d {
            Deferred::Relation(n, scope) => r.relation(n, &scope),
            Deferred::Step(n, process) => r.step(n, &process),
            Deferred::ViewOf(view, path) => r.view_of(&view, path),
            Deferred::SecretIn(fqn, v) => r.secret_in(&fqn, v),
        }
    }
    // Credentials outside a property value (titles, labels, ids, comments) get their L306 here.
    for (sp, keyed) in std::mem::take(&mut r.creds) {
        if !keyed {
            r.diag(
                Code::L306,
                sp,
                "this looks like a credential; it is masked in every output",
            )
            .hint = Some(CRED_HINT.into());
        }
    }
    r.finish_tree(false);
    r.views();
    let R {
        mut model,
        idx,
        mut diags,
        ..
    } = r;
    check::run(&model, &idx, ws, &mut diags);
    if model.landscape.strict {
        for d in diags
            .iter_mut()
            .filter(|d| matches!(d.code, Code::L101 | Code::L307))
        {
            d.severity = Severity::Error;
        }
    }
    sort_diagnostics(&mut diags);
    model.diagnostics = diags;
    Analysis { files, model }
}

#[derive(Clone)]
enum Scope {
    Root,
    Elem(String),
    Process(String),
    /// Team, view, landscape or relation block: properties only.
    Other,
}

enum Deferred<'a> {
    Relation(&'a Node, Scope),
    /// A secret's `in` value, resolved once every element exists.
    SecretIn(String, &'a Node),
    Step(&'a Node, String),
    ViewOf(String, &'a Node),
}

enum Target {
    Elem(String),
    Process(String),
}

const STRUCTURAL: [&str; 9] = [
    "desc", "tech", "owner", "tags", "status", "external", "links", "repo", "meta",
];

fn allowed_keys(target: &str) -> &'static [&'static str] {
    match target {
        "feature" => &["desc", "owner", "tags", "status", "links", "repo", "job"],
        "secret" => &[
            "desc", "owner", "tags", "status", "links", "in", "path", "env", "create", "rotate",
        ],
        "system" | "component" => &[
            "desc", "tech", "owner", "tags", "status", "external", "links", "repo", "job",
        ],
        "team" => &["desc", "tags", "links", "repo", "contact"],
        "process" => &["desc", "owner", "tags", "bpmn"],
        "relation" => &["desc", "tech", "tags", "async"],
        "landscape" => &["strict", "require"],
        "view" => &["of", "include", "exclude", "depth", "direction"],
        _ => &STRUCTURAL[..8],
    }
}

fn canonical(key: &str) -> &str {
    match key {
        "description" => "desc",
        "technology" => "tech",
        k => k,
    }
}

/// Can `parent` hold `child` (design §2.3 containment)?
pub(crate) fn contains(parent: Kind, child: Kind) -> bool {
    use Kind::*;
    match parent {
        Group => !matches!(child, Feature | Secret),
        System => matches!(child, System | Component | Store | Queue | Feature | Secret),
        Component => matches!(child, Component | Feature | Secret),
        Actor | Store | Queue | Feature | Secret => false,
    }
}

pub(crate) fn is_id(s: &str) -> bool {
    let mut cs = s.chars();
    cs.next().is_some_and(|c| c.is_alphanumeric() || c == '_')
        && s.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        && !s.ends_with('-')
}

/// Edit distance with adjacent transpositions (optimal string alignment), so `tehc` is one
/// edit from `tech`.
pub(crate) fn levenshtein(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, v) in d[0].iter_mut().enumerate() {
        *v = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[a.len()][b.len()]
}

/// A plausible typo: at most two edits, and at most half of the longer word.
pub(crate) fn near(a: &str, b: &str) -> bool {
    // The table is O(n*m) and the words come from untrusted input: a length gap above two,
    // or a very long word, cannot be a plausible typo, so skip the table.
    let (la, lb) = (a.chars().count(), b.chars().count());
    if la.abs_diff(lb) > 2 || la.max(lb) > 128 {
        return false;
    }
    let d = levenshtein(a, b);
    d > 0 && d <= 2 && d * 2 <= a.chars().count().max(b.chars().count())
}

/// The first nearest candidate, if any is near.
pub(crate) fn nearest<'c>(word: &str, cands: impl Iterator<Item = &'c str>) -> Option<&'c str> {
    cands
        .filter(|c| near(word, c))
        .min_by_key(|c| levenshtein(word, c))
}

fn join(scope: &str, rest: &str) -> String {
    if scope.is_empty() {
        rest.to_string()
    } else {
        format!("{scope}.{rest}")
    }
}

fn parent_of(fqn: &str) -> &str {
    fqn.rfind('.').map_or("", |i| &fqn[..i])
}

fn last_seg(fqn: &str) -> &str {
    fqn.rfind('.').map_or(fqn, |i| &fqn[i + 1..])
}

fn unquote(raw: &str) -> String {
    let inner = raw.get(1..).unwrap_or("");
    let q = raw.chars().next().unwrap_or('"');
    let inner = inner.strip_suffix(q).unwrap_or(inner);
    let mut out = String::new();
    let mut cs = inner.chars();
    while let Some(c) = cs.next() {
        if c == '\\' {
            match cs.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Path segments with the span of the whole path.
fn path_of(n: &Node, src: &str) -> (Vec<String>, Span) {
    let segs = n
        .child_tokens()
        .filter(|t| t.kind == T::Ident)
        .map(|t| t.text(src).to_string())
        .collect();
    (segs, n.span)
}

fn first_token(n: &Node, kind: T) -> Option<Token> {
    n.child_tokens().find(|t| t.kind == kind).copied()
}

fn child(n: &Node, kind: K) -> Option<&Node> {
    n.nodes().find(|c| c.kind == kind)
}

/// Scalar text of a `Value` node; `None` for a list.
fn scalar(v: &Node, src: &str) -> Option<String> {
    let t = v.child_tokens().find(|t| t.kind != T::Whitespace)?;
    match t.kind {
        T::String => Some(unquote(t.text(src))),
        T::Bare => Some(t.text(src).to_string()),
        _ => None,
    }
}

/// Items of a value: list items, or the one scalar.
fn items(v: &Node, src: &str) -> Vec<(String, Span)> {
    match child(v, K::List) {
        Some(list) => list
            .nodes()
            .filter_map(|i| scalar(i, src).map(|s| (s, i.span)))
            .collect(),
        None => scalar(v, src).map(|s| (s, v.span)).into_iter().collect(),
    }
}

struct R<'a> {
    ws: &'a Workspace,
    model: Model,
    idx: Index,
    diags: Vec<Diagnostic>,
    literal: HashSet<String>,
    deferred: Vec<Deferred<'a>>,
    /// Explicit views in source order, inserted after the automatic ones.
    explicit: Vec<(String, ViewDef)>,
    rel_keys: HashSet<String>,
    /// Masked credential spans; `true` once a property value reported it by key.
    creds: Vec<(Span, bool)>,
}

const CRED_HINT: &str = "keep the value in a secret store and describe it with `secret … { in: <store>, env: … }`; rotate it if it was committed";

impl<'a> R<'a> {
    fn new(ws: &'a Workspace) -> Self {
        R {
            ws,
            model: Model {
                landkit: 1,
                landscape: Landscape::default(),
                teams: IndexMap::new(),
                elements: IndexMap::new(),
                relations: vec![],
                processes: IndexMap::new(),
                views: IndexMap::new(),
                diagnostics: vec![],
            },
            idx: Index::default(),
            diags: vec![],
            literal: HashSet::new(),
            deferred: vec![],
            explicit: vec![],
            rel_keys: HashSet::new(),
            creds: vec![],
        }
    }

    fn src(&self, sp: Span) -> &'a str {
        &self.ws.files[sp.file as usize].text
    }

    fn line(&self, sp: Span) -> (String, u32) {
        let f = &self.ws.files[sp.file as usize];
        (f.path.clone(), f.line_col(sp.start).0)
    }

    fn diag(&mut self, code: Code, sp: Span, msg: impl Into<String>) -> &mut Diagnostic {
        let d = check::diag_at(self.ws, code, sp, msg);
        self.diags.push(d);
        self.diags.last_mut().expect("pushed")
    }

    // ---- pass 1: literal FQNs ----------------------------------------------------------

    fn literal(&mut self, roots: &[&Node]) {
        fn go(n: &Node, scope: &str, src: &str, out: &mut HashSet<String>) {
            for c in n.nodes() {
                match c.kind {
                    K::Element => {
                        let Some(p) = child(c, K::Path) else { continue };
                        let fqn = join(scope, &path_of(p, src).0.join("."));
                        if let Some(b) = child(c, K::Block) {
                            go(b, &fqn, src, out);
                        }
                        out.insert(fqn);
                    }
                    K::Block => go(c, scope, src, out),
                    _ => {}
                }
            }
        }
        for r in roots {
            go(r, "", self.src(r.span), &mut self.literal);
        }
    }

    // ---- pass 2: declarations ----------------------------------------------------------

    fn walk(&mut self, n: &'a Node, scope: &Scope) {
        for c in n.nodes() {
            self.item(c, scope);
        }
    }

    fn item(&mut self, c: &'a Node, scope: &Scope) {
        let top = matches!(scope, Scope::Root);
        let src = self.src(c.span);
        match c.kind {
            // Elements nest only in elements; in a process/team/view block they would otherwise
            // land at the root unnoticed.
            K::Element if matches!(scope, Scope::Process(_) | Scope::Other) => {
                let kw = first_token(c, T::Ident).map_or(c.span, |t| t.span);
                let word = kw_text(kw, src);
                self.diag(
                    Code::L104,
                    kw,
                    format!("`{word}` elements can only be declared at the top level or inside an element"),
                );
            }
            K::Element => self.element(c, scope),
            K::Team | K::Process | K::View | K::Landscape if !top => {
                let kw = first_token(c, T::Ident).map_or(c.span, |t| t.span);
                let word = kw_text(kw, src);
                self.diag(
                    Code::L104,
                    kw,
                    format!("`{word}` is allowed at the top level only"),
                );
            }
            K::Team => self.team(c),
            K::Process => self.process(c),
            K::View => self.view(c),
            K::Landscape => self.landscape(c),
            K::Relation => match scope {
                Scope::Other => self.misplaced(c, "a relation"),
                s => self.deferred.push(Deferred::Relation(c, s.clone())),
            },
            K::Step => match scope {
                Scope::Process(p) => self.deferred.push(Deferred::Step(c, p.clone())),
                _ => self.misplaced(c, "`step`"),
            },
            K::Property if top => self.misplaced(c, "a property"),
            // Properties and meta of a block are read by their statement.
            _ => {}
        }
    }

    fn misplaced(&mut self, c: &Node, what: &str) {
        self.diag(Code::L001, c.span, format!("{what} is not allowed here"));
    }

    fn element(&mut self, c: &'a Node, scope: &Scope) {
        let src = self.src(c.span);
        let Some(kw) = first_token(c, T::Ident) else {
            return;
        };
        let Some(kind) = Kind::parse(kw.text(src)) else {
            return;
        };
        let Some(pn) = child(c, K::Path) else { return };
        let (segs, _) = path_of(pn, src);
        let enclosing = match scope {
            Scope::Elem(e) => e.as_str(),
            _ => "",
        };
        let fqn = if segs.len() == 1 {
            join(enclosing, &segs[0])
        } else {
            // Flat dotted form: the prefix resolves lexically like a reference (D9).
            let mut base = enclosing;
            loop {
                if self.literal.contains(&join(base, &segs[0])) || base.is_empty() {
                    break;
                }
                base = parent_of(base);
            }
            if !self.literal.contains(&join(base, &segs[0])) {
                base = enclosing;
            }
            join(base, &segs.join("."))
        };
        let title = first_token(c, T::String).map(|t| (unquote(t.text(src)), t.span));
        if let Some(e) = self.model.elements.get(&fqn) {
            if e.kind != kind {
                let msg = format!(
                    "`{fqn}` is already declared as {} at line {}",
                    e.kind.as_str(),
                    e.src.1
                );
                self.diag(Code::L103, kw.span, msg);
                return;
            }
            if let Some((t, sp)) = title {
                let e = &self.model.elements[&fqn];
                if e.title != t && self.idx.declared[&fqn].iter().any(|k| k == "title") {
                    self.diag(Code::L103, sp, format!("conflicting title for `{fqn}`"));
                } else {
                    self.model.elements[&fqn].title = t;
                    self.idx
                        .declared
                        .get_mut(&fqn)
                        .expect("declared")
                        .push("title".into());
                }
            }
        } else {
            let parent = parent_of(&fqn);
            let src_line = self.line(kw.span);
            self.idx.elem.insert(fqn.clone(), kw.span);
            let mut declared = vec![];
            if title.is_some() {
                declared.push("title".to_string());
            }
            self.idx.declared.insert(fqn.clone(), declared);
            self.model.elements.insert(
                fqn.clone(),
                Element {
                    kind,
                    title: title.map_or_else(|| last_seg(&fqn).to_string(), |t| t.0),
                    parent: (!parent.is_empty()).then(|| parent.to_string()),
                    children: vec![],
                    desc: None,
                    tech: None,
                    owner: None,
                    owner_from: None,
                    tags: vec![],
                    status: Status::Live,
                    external: false,
                    implicit: false,
                    job: vec![],
                    links: vec![],
                    repo: None,
                    stored_in: None,
                    path: None,
                    env: None,
                    create: None,
                    rotate: None,
                    meta: IndexMap::new(),
                    src: src_line,
                },
            );
        }
        if let Some(b) = child(c, K::Block) {
            self.props(b, &Owner::Elem(fqn.clone(), kind));
            self.walk(b, &Scope::Elem(fqn));
        }
    }

    fn decl_head(&self, c: &Node) -> Option<(String, Span, Option<String>)> {
        let src = self.src(c.span);
        let (segs, sp) = path_of(child(c, K::Path)?, src);
        let title = first_token(c, T::String).map(|t| unquote(t.text(src)));
        Some((segs.join("."), sp, title))
    }

    fn team(&mut self, c: &'a Node) {
        let Some((id, _, title)) = self.decl_head(c) else {
            return;
        };
        let kw = first_token(c, T::Ident).map_or(c.span, |t| t.span);
        if !self.model.teams.contains_key(&id) {
            self.idx.team.insert(id.clone(), kw);
            let src = self.line(kw);
            self.model.teams.insert(
                id.clone(),
                Team {
                    title: id.clone(),
                    contact: None,
                    desc: None,
                    tags: vec![],
                    links: vec![],
                    meta: IndexMap::new(),
                    src,
                },
            );
        }
        if let Some(t) = title {
            self.model.teams[&id].title = t;
        }
        if let Some(b) = child(c, K::Block) {
            self.props(b, &Owner::Team(id));
            self.walk(b, &Scope::Other);
        }
    }

    fn process(&mut self, c: &'a Node) {
        let Some((id, _, title)) = self.decl_head(c) else {
            return;
        };
        let kw = first_token(c, T::Ident).map_or(c.span, |t| t.span);
        if !self.model.processes.contains_key(&id) {
            let src = self.line(kw);
            self.model.processes.insert(
                id.clone(),
                Process {
                    title: id.clone(),
                    owner: None,
                    desc: None,
                    tags: vec![],
                    bpmn: None,
                    steps: vec![],
                    meta: IndexMap::new(),
                    src,
                },
            );
        }
        if let Some(t) = title {
            self.model.processes[&id].title = t;
        }
        if let Some(b) = child(c, K::Block) {
            self.props(b, &Owner::Process(id.clone()));
            self.walk(b, &Scope::Process(id));
        }
    }

    fn view(&mut self, c: &'a Node) {
        let Some((id, sp, title)) = self.decl_head(c) else {
            return;
        };
        let kw = first_token(c, T::Ident).map_or(c.span, |t| t.span);
        if self.explicit.iter().any(|(v, _)| *v == id) {
            self.diag(Code::L103, sp, format!("view `{id}` is already declared"));
            return;
        }
        self.explicit.push((
            id.clone(),
            ViewDef {
                auto: false,
                title: title.unwrap_or_else(|| id.clone()),
                of: None,
                include: vec![],
                exclude: vec![],
                depth: 1,
                direction: Direction::Down,
                elements: vec![],
            },
        ));
        self.idx.views.push(ViewSpans {
            id: id.clone(),
            kw,
            id_span: sp,
            include: vec![],
            exclude: vec![],
        });
        if let Some(b) = child(c, K::Block) {
            self.props(b, &Owner::View(id));
            self.walk(b, &Scope::Other);
        }
    }

    fn landscape(&mut self, c: &'a Node) {
        let src = self.src(c.span);
        if let Some(t) = first_token(c, T::String) {
            self.model.landscape.title = Some(unquote(t.text(src)));
        }
        if let Some(b) = child(c, K::Block) {
            self.props(b, &Owner::Landscape);
            self.walk(b, &Scope::Other);
        }
    }

    // ---- properties --------------------------------------------------------------------

    fn props(&mut self, block: &'a Node, owner: &Owner) {
        let src = self.src(block.span);
        let target = owner.target();
        let mut seen: Vec<String> = vec![];
        for p in block.nodes() {
            match p.kind {
                K::Meta => {
                    if target == "landscape" || target == "view" || target == "relation" {
                        self.misplaced(p, "`meta`");
                    } else if let Some(mb) = child(p, K::Block) {
                        self.meta(mb, owner);
                    }
                }
                K::Property => {
                    let Some(kt) = first_token(p, T::Ident) else {
                        continue;
                    };
                    let key = canonical(kt.text(src)).to_string();
                    let allowed = allowed_keys(target);
                    if !allowed.contains(&key.as_str()) {
                        let shown = kt.text(src);
                        let near = nearest(shown, allowed.iter().copied());
                        let d = self.diag(
                            Code::L110,
                            kt.span,
                            format!("unknown property `{shown}` on {target}"),
                        );
                        match near {
                            Some(n) => {
                                *d = d
                                    .clone()
                                    .with_hint(format!("did you mean `{n}`?"))
                                    .with_fix(n)
                            }
                            None => {
                                d.hint = Some("free keys go into `meta { … }`".into());
                            }
                        }
                        continue;
                    }
                    if seen.contains(&key) {
                        self.diag(
                            Code::L112,
                            kt.span,
                            format!("`{key}` is set twice; the first wins"),
                        );
                        continue;
                    }
                    seen.push(key.clone());
                    let Some(v) = child(p, K::Value) else {
                        continue;
                    };
                    if self.leak(&key, v) {
                        continue;
                    }
                    self.prop(owner, &key, kt.span, v, src);
                }
                _ => {}
            }
        }
    }

    fn meta(&mut self, block: &Node, owner: &Owner) {
        let src = self.src(block.span);
        let mut out = IndexMap::new();
        for p in block.nodes().filter(|p| p.kind == K::Property) {
            let Some(kt) = first_token(p, T::Ident) else {
                continue;
            };
            let key = kt.text(src).to_string();
            let Some(v) = child(p, K::Value) else {
                continue;
            };
            if self.leak(&format!("meta.{key}"), v) {
                continue;
            }
            let val = match child(v, K::List) {
                Some(_) => serde_json::Value::from(
                    items(v, src).into_iter().map(|i| i.0).collect::<Vec<_>>(),
                ),
                None => serde_json::Value::from(scalar(v, src).unwrap_or_default()),
            };
            if out.contains_key(&key) {
                self.diag(
                    Code::L112,
                    kt.span,
                    format!("meta key `{key}` is set twice"),
                );
                continue;
            }
            out.insert(key, val);
        }
        let meta = match owner {
            Owner::Elem(f, _) => &mut self.model.elements[f].meta,
            Owner::Team(t) => &mut self.model.teams[t].meta,
            Owner::Process(p) => &mut self.model.processes[p].meta,
            _ => return,
        };
        for (k, v) in out {
            meta.entry(k).or_insert(v);
        }
    }

    fn prop(&mut self, owner: &Owner, key: &str, ksp: Span, v: &'a Node, src: &str) {
        let one = scalar(v, src);
        let list = items(v, src);
        let vsp = v.span;
        let bad = |r: &mut Self, msg: String| {
            r.diag(Code::L111, vsp, msg);
        };
        // Single-value keys reject lists.
        let single = matches!(
            key,
            "desc"
                | "tech"
                | "owner"
                | "status"
                | "external"
                | "repo"
                | "contact"
                | "bpmn"
                | "strict"
                | "of"
                | "depth"
                | "direction"
                | "async"
                | "in"
                | "path"
                | "env"
                | "create"
                | "rotate"
        );
        if single && one.is_none() {
            return bad(self, format!("`{key}` takes one value, not a list"));
        }
        let text = one.clone().unwrap_or_default();
        let boolean = |r: &mut Self| match text.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => {
                bad(r, format!("`{key}` is `true` or `false`, not `{text}`"));
                None
            }
        };
        if matches!(key, "tags") {
            if let Some((t, sp)) = list.iter().find(|(t, _)| !is_id(t)) {
                self.diag(Code::L111, *sp, format!("tag `{t}` is not an id"));
                return;
            }
        }
        if key == "owner" && !is_id(&text) {
            return bad(self, format!("owner `{text}` is not a team id"));
        }
        if key == "rotate" && !crate::secret::is_duration(&text) {
            return bad(
                self,
                format!(
                    "`rotate` is a duration such as `90d`, `12h`, `4w`, `6m` or `1y`, not `{text}`"
                ),
            );
        }
        let texts: Vec<String> = list.iter().map(|i| i.0.clone()).collect();
        match owner {
            Owner::Elem(f, _) => {
                let f = f.clone();
                let status = match key {
                    "status" => match text.as_str() {
                        "planned" => Some(Status::Planned),
                        "live" => Some(Status::Live),
                        "deprecated" => Some(Status::Deprecated),
                        "retired" => Some(Status::Retired),
                        _ => {
                            return bad(
                                self,
                                format!("status is `planned`, `live`, `deprecated` or `retired`, not `{text}`"),
                            )
                        }
                    },
                    _ => None,
                };
                let ext = if key == "external" {
                    match boolean(self) {
                        Some(b) => Some(b),
                        None => return,
                    }
                } else {
                    None
                };
                let first = !self.idx.declared[&f].iter().any(|k| k == key);
                let e = &mut self.model.elements[&f];
                let conflict = match key {
                    "desc" => set_text(&mut e.desc, &text, first),
                    "tech" => set_text(&mut e.tech, &text, first),
                    "repo" => set_text(&mut e.repo, &text, first),
                    "owner" => set_text(&mut e.owner, &text, first),
                    "path" => set_text(&mut e.path, &text, first),
                    "env" => set_text(&mut e.env, &text, first),
                    "create" => set_text(&mut e.create, &text, first),
                    "rotate" => set_text(&mut e.rotate, &text, first),
                    "status" => set_val(&mut e.status, status.expect("status"), first),
                    "external" => set_val(&mut e.external, ext.expect("bool"), first),
                    // Lists merge across declarations; never a conflict.
                    "tags" => (union(&mut e.tags, texts), false).1,
                    "links" => (union(&mut e.links, texts), false).1,
                    "job" => (union(&mut e.job, texts), false).1,
                    _ => false,
                };
                if conflict {
                    self.diag(Code::L103, ksp, format!("conflicting `{key}` for `{f}`"));
                    return;
                }
                if key == "owner" && first {
                    self.idx.owner.push((f.clone(), vsp));
                }
                if key == "in" && first {
                    self.deferred.push(Deferred::SecretIn(f.clone(), v));
                }
                self.idx
                    .declared
                    .get_mut(&f)
                    .expect("declared")
                    .push(key.into());
            }
            Owner::Team(t) => {
                let team = &mut self.model.teams[t];
                match key {
                    "desc" => team.desc = Some(text),
                    "contact" => team.contact = Some(text),
                    "tags" => union(&mut team.tags, texts),
                    // A team has no `repo` field; it is one more link.
                    _ => union(&mut team.links, texts),
                };
            }
            Owner::Process(p) => {
                let p = p.clone();
                match key {
                    "desc" => self.model.processes[&p].desc = Some(text),
                    "owner" => {
                        self.model.processes[&p].owner = Some(text);
                        self.idx.owner.push((format!("process:{p}"), vsp));
                    }
                    "tags" => {
                        union(&mut self.model.processes[&p].tags, texts);
                    }
                    _ => match bpmn_ref(&self.ws.files[vsp.file as usize].path, &text) {
                        Some(b) => self.model.processes[&p].bpmn = Some(b),
                        None => bad(
                            self,
                            format!("`bpmn` is `file.bpmn#ProcessId`, not `{text}`"),
                        ),
                    },
                }
            }
            Owner::Relation(cell) => {
                let flag = if key == "async" { boolean(self) } else { None };
                let mut r = cell.borrow_mut();
                match key {
                    "desc" => r.desc = Some(text),
                    "tech" => r.tech = Some(text),
                    "tags" => {
                        union(&mut r.tags, texts);
                    }
                    _ => r.is_async = flag.unwrap_or(r.is_async),
                }
            }
            Owner::Landscape => match key {
                "strict" => {
                    if let Some(b) = boolean(self) {
                        self.model.landscape.strict = b;
                    }
                }
                _ => union(&mut self.model.landscape.require, texts),
            },
            Owner::View(id) => {
                let Some(i) = self.explicit.iter().position(|(v, _)| v == id) else {
                    return;
                };
                let spans: Vec<Span> = list.iter().map(|i| i.1).collect();
                match key {
                    "include" => {
                        self.explicit[i].1.include = texts;
                        self.idx.views[i].include = spans;
                    }
                    "exclude" => {
                        self.explicit[i].1.exclude = texts;
                        self.idx.views[i].exclude = spans;
                    }
                    "depth" => match text.parse::<u32>() {
                        Ok(d) if d > 0 => self.explicit[i].1.depth = d,
                        _ => bad(self, format!("`depth` is a positive number, not `{text}`")),
                    },
                    "direction" => match text.as_str() {
                        "down" => self.explicit[i].1.direction = Direction::Down,
                        "right" => self.explicit[i].1.direction = Direction::Right,
                        _ => bad(
                            self,
                            format!("`direction` is `down` or `right`, not `{text}`"),
                        ),
                    },
                    _ => self.deferred.push(Deferred::ViewOf(id.clone(), v)),
                }
            }
        }
    }

    /// L306 when a property value holds a masked credential. The message names the key only
    /// and the value is dropped, so the model keeps no trace of it.
    fn leak(&mut self, key: &str, v: &Node) -> bool {
        let mut hit = false;
        for (sp, keyed) in &mut self.creds {
            if sp.file == v.span.file && sp.start < v.span.end && sp.end > v.span.start {
                *keyed = true;
                hit = true;
            }
        }
        if hit {
            self.diag(
                Code::L306,
                v.span,
                format!("the value of `{key}` looks like a credential; it is not shown or stored"),
            )
            .hint = Some(CRED_HINT.into());
        }
        hit
    }

    // ---- tree --------------------------------------------------------------------------

    /// Children lists and owner inheritance; with `report`, missing parents (L201) and
    /// containment (L104). Runs again after implicit elements exist, which never break either.
    fn finish_tree(&mut self, report: bool) {
        let fqns: Vec<String> = self.model.elements.keys().cloned().collect();
        for e in self.model.elements.values_mut() {
            e.children.clear();
        }
        for f in &fqns {
            let (kind, parent) = {
                let e = &self.model.elements[f];
                (e.kind, e.parent.clone())
            };
            match parent {
                Some(p) => match self.model.elements.get_mut(&p) {
                    Some(pe) => {
                        pe.children.push(f.clone());
                    }
                    None => {
                        self.model.elements[f].parent = None;
                        let sp = self.idx.elem[f];
                        self.diag(Code::L201, sp, format!("unknown parent `{p}` of `{f}`"));
                    }
                },
                None if report && matches!(kind, Kind::Feature | Kind::Secret) => {
                    let sp = self.idx.elem[f];
                    let msg = format!("a {} belongs to a system or component", kind.as_str());
                    self.diag(Code::L104, sp, msg);
                }
                None => {}
            }
        }
        // Containment and inheritance, once the tree is complete; parents precede children
        // only in nested sources, so resolve owners by walking up.
        for f in &fqns {
            let e = &self.model.elements[f];
            if let Some(p) = &e.parent {
                let pk = self.model.elements[p].kind;
                if report && !contains(pk, e.kind) {
                    let msg = format!("{} cannot hold {}", pk.as_str(), e.kind.as_str());
                    let sp = self.idx.elem[f];
                    self.diag(Code::L104, sp, msg);
                }
            }
            let declared = self
                .idx
                .declared
                .get(f)
                .is_some_and(|d| d.iter().any(|k| k == "owner"));
            if !declared {
                let mut up = self.model.elements[f].parent.clone();
                let mut found = None;
                while let Some(p) = up {
                    let pe = &self.model.elements[&p];
                    if self
                        .idx
                        .declared
                        .get(&p)
                        .is_some_and(|d| d.iter().any(|k| k == "owner"))
                    {
                        found = Some((pe.owner.clone(), p.clone()));
                        break;
                    }
                    up = pe.parent.clone();
                }
                let e = &mut self.model.elements[f];
                (e.owner, e.owner_from) = match found {
                    Some((o, p)) => (o, Some(p)),
                    None => (None, None),
                };
            }
        }
    }

    // ---- pass 3: references ------------------------------------------------------------

    fn resolve(&mut self, pn: &Node, scope: &Scope) -> Option<Target> {
        let (segs, sp) = path_of(pn, self.src(pn.span));
        self.resolve_segs(&segs, sp, scope, true)
    }

    /// `implicit`: an unknown single name declares an implicit element (relations, steps);
    /// otherwise it is L201 with the nearest declared element as fix.
    fn resolve_segs(
        &mut self,
        segs: &[String],
        sp: Span,
        scope: &Scope,
        implicit: bool,
    ) -> Option<Target> {
        let enclosing = match scope {
            Scope::Elem(e) => e.clone(),
            _ => String::new(),
        };
        let mut base = enclosing.as_str();
        let found = loop {
            let cand = join(base, &segs[0]);
            if self.model.elements.contains_key(&cand) {
                break Some(cand);
            }
            if base.is_empty() {
                break None;
            }
            base = parent_of(base);
        };
        if let Some(mut fqn) = found {
            for s in &segs[1..] {
                let next = format!("{fqn}.{s}");
                if !self.model.elements.contains_key(&next) {
                    let kids = self.model.elements[&fqn].children.clone();
                    let near = nearest(s, kids.iter().map(|k| last_seg(k)));
                    let near = near.map(|n| format!("{fqn}.{n}"));
                    let d = self.diag(
                        Code::L201,
                        sp,
                        format!("unknown element `{}`", segs.join(".")),
                    );
                    if let Some(n) = near {
                        *d = d
                            .clone()
                            .with_hint(format!("did you mean `{n}`?"))
                            .with_fix(n);
                    }
                    return None;
                }
                fqn = next;
            }
            return Some(Target::Elem(fqn));
        }
        let name = &segs[0];
        if segs.len() == 1 {
            if self.model.processes.contains_key(name) {
                return Some(Target::Process(name.clone()));
            }
            if self.model.teams.contains_key(name) {
                self.diag(
                    Code::L205,
                    sp,
                    format!("`{name}` is a team, not an element"),
                )
                .hint = Some("teams own elements through `owner:`".into());
                return None;
            }
        }
        let nested: Vec<String> = self
            .model
            .elements
            .iter()
            .filter(|(f, e)| last_seg(f) == name.as_str() && !e.implicit)
            .map(|(f, _)| f.clone())
            .collect();
        let shown = segs.join(".");
        match nested.len() {
            0 if segs.len() == 1 && implicit => {
                Some(Target::Elem(self.implicit(name, &enclosing, sp)))
            }
            0 if segs.len() == 1 => {
                let near = nearest(
                    name,
                    self.model
                        .elements
                        .iter()
                        .filter(|(_, e)| !e.implicit)
                        .map(|(f, _)| last_seg(f)),
                )
                .and_then(|n| {
                    self.model
                        .elements
                        .iter()
                        .find(|(f, e)| !e.implicit && last_seg(f) == n)
                        .map(|(f, _)| f.clone())
                });
                let d = self.diag(Code::L201, sp, format!("unknown element `{name}`"));
                if let Some(n) = near {
                    *d = d
                        .clone()
                        .with_hint(format!("did you mean `{n}`?"))
                        .with_fix(n);
                }
                None
            }
            0 => {
                self.diag(Code::L201, sp, format!("unknown element `{shown}`"));
                None
            }
            1 => {
                let full = join(&nested[0], &segs[1..].join("."));
                let full = if segs.len() == 1 {
                    nested[0].clone()
                } else {
                    full
                };
                let d = self.diag(Code::L201, sp, format!("unknown element `{shown}` here"));
                *d = d
                    .clone()
                    .with_hint(format!("did you mean `{full}`?"))
                    .with_fix(full);
                None
            }
            _ => {
                let list = nested
                    .iter()
                    .map(|n| format!("`{n}`"))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.diag(Code::L202, sp, format!("`{shown}` is ambiguous"))
                    .hint = Some(format!("write the full name: {list}"));
                None
            }
        }
    }

    fn implicit(&mut self, name: &str, enclosing: &str, sp: Span) -> String {
        let parent = self
            .model
            .elements
            .get(enclosing)
            .filter(|e| contains(e.kind, Kind::Component))
            .map(|_| enclosing.to_string());
        let kind = if parent.is_some() {
            Kind::Component
        } else {
            Kind::System
        };
        let fqn = join(parent.as_deref().unwrap_or(""), name);
        let near = nearest(
            name,
            self.model
                .elements
                .iter()
                .filter(|(_, e)| !e.implicit)
                .map(|(f, _)| last_seg(f)),
        )
        .map(str::to_string);
        let src = self.line(sp);
        self.idx.elem.insert(fqn.clone(), sp);
        self.idx.declared.insert(fqn.clone(), vec![]);
        self.model.elements.insert(
            fqn.clone(),
            Element {
                kind,
                title: name.to_string(),
                parent: parent.clone(),
                children: vec![],
                desc: None,
                tech: None,
                owner: None,
                owner_from: None,
                tags: vec![],
                status: Status::Live,
                external: false,
                implicit: true,
                job: vec![],
                links: vec![],
                repo: None,
                stored_in: None,
                path: None,
                env: None,
                create: None,
                rotate: None,
                meta: IndexMap::new(),
                src,
            },
        );
        let k = kind.as_str();
        match near {
            Some(n) => {
                let fix = self
                    .model
                    .elements
                    .iter()
                    .find(|(f, e)| !e.implicit && last_seg(f) == n)
                    .map(|(f, _)| f.clone())
                    .unwrap_or(n);
                let d = self.diag(
                    Code::L102,
                    sp,
                    format!("implicit {k} `{name}` is close to `{fix}`"),
                );
                *d = d
                    .clone()
                    .with_hint(format!("did you mean `{fix}`?"))
                    .with_fix(fix);
            }
            None => {
                self.diag(Code::L101, sp, format!("implicit {k} `{fqn}`"))
                    .hint = Some(format!("declare it: `{k} {name} \"…\"`"));
            }
        }
        fqn
    }

    fn endpoint(&mut self, pn: &Node, scope: &Scope) -> Option<String> {
        match self.resolve(pn, scope)? {
            Target::Elem(f) => Some(f),
            Target::Process(p) => Some(format!("process:{p}")),
        }
    }

    fn relation(&mut self, n: &'a Node, scope: &Scope) {
        let src = self.src(n.span);
        // Groups of endpoints, separated by arrows; `true` marks `<->` before a group.
        let mut groups: Vec<(bool, Vec<String>)> = vec![];
        let mut pending_bi = false;
        for c in &n.children {
            match c {
                Child::Token(t) if matches!(t.kind, T::Arrow | T::BiArrow) => {
                    if groups.is_empty() {
                        let own = match scope {
                            Scope::Elem(e) => e.clone(),
                            Scope::Process(p) => format!("process:{p}"),
                            _ => {
                                self.diag(
                                    Code::L001,
                                    t.span,
                                    "a relation without a source needs an enclosing element",
                                );
                                return;
                            }
                        };
                        groups.push((false, vec![own]));
                    }
                    pending_bi = t.kind == T::BiArrow;
                }
                Child::Node(r) if r.kind == K::Refs => {
                    let mut ends = vec![];
                    for p in r.nodes().filter(|p| p.kind == K::Path) {
                        if let Some(e) = self.endpoint(p, scope) {
                            ends.push(e);
                        }
                    }
                    groups.push((pending_bi, ends));
                }
                _ => {}
            }
        }
        let label = child(n, K::Value).and_then(|v| scalar(v, src));
        let base = Relation {
            id: String::new(),
            from: String::new(),
            to: String::new(),
            label,
            is_async: false,
            tech: None,
            tags: vec![],
            desc: None,
            derived: None,
            src: self.line(n.span),
        };
        let cell = std::cell::RefCell::new(base);
        if let Some(b) = child(n, K::Block) {
            self.props(b, &Owner::Relation(&cell));
            self.walk(b, &Scope::Other);
        }
        let base = cell.into_inner();
        for w in groups.windows(2) {
            let (_, froms) = &w[0];
            let (bi, tos) = &w[1];
            for f in froms {
                for t in tos {
                    self.add_relation(&base, f, t, n.span);
                    if *bi {
                        self.add_relation(&base, t, f, n.span);
                    }
                }
            }
        }
    }

    fn add_relation(&mut self, base: &Relation, from: &str, to: &str, sp: Span) {
        let stmt = Span {
            end: sp.start + 1,
            ..sp
        };
        if from == to {
            self.diag(Code::L204, stmt, format!("`{from}` depends on itself"));
            return;
        }
        // The id is what edits, lenses and SVG address, so identity is the id, not the raw label.
        let id = relation_id(from, to, base.label.as_deref());
        if !self.rel_keys.insert(id.clone()) {
            self.diag(
                Code::L203,
                stmt,
                format!("duplicate relation `{from} -> {to}`"),
            );
            return;
        }
        let mut r = base.clone();
        r.id = id;
        r.from = from.to_string();
        r.to = to.to_string();
        self.model.relations.push(r);
        self.idx.rel.push(sp);
    }

    fn step(&mut self, n: &'a Node, process: &str) {
        let src = self.src(n.span);
        let id = match (child(n, K::Path), first_token(n, T::String)) {
            (Some(p), _) => path_of(p, src).0.join("."),
            (None, Some(t)) => unquote(t.text(src)),
            _ => return,
        };
        let mut uses = vec![];
        if let Some(r) = child(n, K::Refs) {
            for p in r.nodes().filter(|p| p.kind == K::Path) {
                match self.resolve(p, &Scope::Root) {
                    Some(Target::Elem(f)) => uses.push(f),
                    Some(Target::Process(x)) => {
                        self.diag(
                            Code::L205,
                            p.span,
                            format!("step target `{x}` is a process, not an element"),
                        );
                    }
                    None => {}
                }
            }
        }
        let note = child(n, K::Value).and_then(|v| scalar(v, src));
        let steps = &mut self.model.processes[process].steps;
        match steps.iter_mut().find(|s| s.element == id) {
            Some(s) => union(&mut s.uses, uses),
            None => steps.push(Step {
                element: id,
                name: None,
                r#type: None,
                order: None,
                uses,
                note,
                origin: Origin::Land,
            }),
        }
    }

    /// A secret's `in`: resolved lexically from the secret like a relation endpoint, but an
    /// unknown name is an error, never an implicit element.
    fn secret_in(&mut self, fqn: &str, v: &Node) {
        let src = self.src(v.span);
        let Some(text) = scalar(v, src) else { return };
        let segs: Vec<String> = text.split('.').map(str::to_string).collect();
        if !segs.iter().all(|s| is_id(s)) {
            self.diag(
                Code::L111,
                v.span,
                format!("`in` names an element, not `{text}`"),
            );
            return;
        }
        let scope = Scope::Elem(fqn.to_string());
        let stored = match self.resolve_segs(&segs, v.span, &scope, false) {
            Some(Target::Elem(f)) => Some(f),
            Some(Target::Process(p)) => {
                self.diag(
                    Code::L205,
                    v.span,
                    format!("`{p}` is a process, not a store"),
                );
                None
            }
            None => None,
        };
        self.model.elements[fqn].stored_in = stored;
    }

    fn view_of(&mut self, view: &str, v: &Node) {
        let src = self.src(v.span);
        let Some(text) = scalar(v, src) else { return };
        let fqn = if self.model.elements.contains_key(&text) {
            Some(text.clone())
        } else {
            self.diag(Code::L201, v.span, format!("unknown element `{text}`"));
            None
        };
        if let Some((_, def)) = self.explicit.iter_mut().find(|(id, _)| id == view) {
            def.of = fqn;
        }
    }

    /// Automatic views, then the explicit ones; `elements` from `views::visible`.
    fn views(&mut self) {
        let m = &mut self.model;
        let auto = |title: &str, of: Option<String>| ViewDef {
            auto: true,
            title: title.to_string(),
            of,
            include: vec![],
            exclude: vec![],
            depth: 1,
            direction: Direction::Down,
            elements: vec![],
        };
        let index_title = m.landscape.title.clone().unwrap_or_else(|| "index".into());
        m.views.insert("index".into(), auto(&index_title, None));
        let mut clashes = vec![];
        for (f, e) in &m.elements {
            let scoped = e
                .children
                .iter()
                .any(|c| m.elements[c].kind != Kind::Feature);
            if !scoped {
                continue;
            }
            // `index` is the whole-landscape view: an element of that id must not replace it.
            if m.views.contains_key(f) {
                clashes.push(f.clone());
            } else {
                m.views.insert(f.clone(), auto(&e.title, Some(f.clone())));
            }
        }
        for f in clashes {
            let msg = format!("element id `{f}` clashes with an automatic view");
            let d = check::diag_at(self.ws, Code::L503, self.idx.elem[&f], msg);
            self.diags
                .push(d.with_hint("rename the element; its own view is not generated"));
        }
        for (id, p) in &m.processes {
            m.views
                .insert(format!("process:{id}"), auto(&p.title, None));
        }
        for (id, def) in std::mem::take(&mut self.explicit) {
            if m.views.contains_key(&id) {
                let sp = self
                    .idx
                    .views
                    .iter()
                    .find(|v| v.id == id)
                    .map(|v| v.id_span);
                if let Some(sp) = sp {
                    let msg = format!("view id `{id}` clashes with an automatic view");
                    let d = check::diag_at(self.ws, Code::L503, sp, msg);
                    self.diags.push(d.with_hint("choose another id"));
                }
                self.idx.views.retain(|v| v.id != id);
                continue;
            }
            m.views.insert(id, def);
        }
        let ids: Vec<String> = self.model.views.keys().cloned().collect();
        for id in ids {
            let els = views::visible(&self.model, &id);
            self.model.views[&id].elements = els;
        }
    }
}

enum Owner<'c> {
    Elem(String, Kind),
    Team(String),
    Process(String),
    Relation(&'c std::cell::RefCell<Relation>),
    Landscape,
    View(String),
}

impl Owner<'_> {
    fn target(&self) -> &'static str {
        match self {
            Owner::Elem(_, k) => k.as_str(),
            Owner::Team(_) => "team",
            Owner::Process(_) => "process",
            Owner::Relation(_) => "relation",
            Owner::Landscape => "landscape",
            Owner::View(_) => "view",
        }
    }
}

fn kw_text(sp: Span, src: &str) -> &str {
    &src[sp.start as usize..sp.end as usize]
}

/// Sets a text field; `true` when an earlier declaration set a different value.
fn set_text(slot: &mut Option<String>, v: &str, first: bool) -> bool {
    match slot {
        Some(old) if !first => old != v,
        _ => {
            *slot = Some(v.to_string());
            false
        }
    }
}

fn set_val<V: PartialEq>(slot: &mut V, v: V, first: bool) -> bool {
    if first {
        *slot = v;
        false
    } else {
        *slot != v
    }
}

/// Appends values not yet present.
fn union(list: &mut Vec<String>, add: Vec<String>) {
    for a in add {
        if !list.contains(&a) {
            list.push(a);
        }
    }
}

/// `rel/path.bpmn#Id` relative to the `.land` file, to a root-relative path.
fn bpmn_ref(land_path: &str, value: &str) -> Option<BpmnRef> {
    let (file, id) = value.rsplit_once('#')?;
    if file.is_empty() || id.is_empty() {
        return None;
    }
    let mut parts: Vec<&str> = land_path.split('/').collect();
    parts.pop();
    for seg in file.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    Some(BpmnRef {
        file: parts.join("/"),
        process_id: id.to_string(),
        found: false,
    })
}

#[cfg(test)]
mod tests {
    use super::near;

    #[test]
    fn near_skips_far_off_and_huge_words() {
        let long = "q".repeat(100_000);
        assert!(!near("abc", &long));
        assert!(!near(&long, &format!("{long}z")));
        assert!(near("tehc", "tech"));
    }
}
