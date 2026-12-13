//! Read queries (S4, design §5): seven questions over the model, each answered in landkit text.
//!
//! Every output line is valid `.land` (declarations, relations, comments), so an answer can be
//! pasted into a file. Derived process relations and declared steps both count as relations.

use std::collections::{BTreeSet, HashSet, VecDeque};

use serde_json::{json, Map, Value};

use crate::answer::{Answer, Line};
use crate::diag::Counts;
use crate::model::{relation_id, Element, Kind, Model, Process, Status};
use crate::resolve::nearest;
use crate::select::select;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    In,
    Out,
    Both,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum QueryError {
    Unknown { id: String, suggest: Option<String> },
}

impl std::fmt::Display for QueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let QueryError::Unknown { id, suggest } = self;
        write!(f, "unknown id `{id}`")?;
        if let Some(s) = suggest {
            write!(f, "; did you mean `{s}`?")?;
        }
        Ok(())
    }
}

impl std::error::Error for QueryError {}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ImpactSet {
    pub hard: Vec<String>,
    pub soft: Vec<String>,
    pub processes: Vec<String>,
    pub teams: Vec<String>,
}

// ---- text helpers -------------------------------------------------------------------------

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn is_id(s: &str) -> bool {
    let mut cs = s.chars();
    cs.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && s.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        && !s.ends_with('-')
}

fn quoted(s: &str) -> String {
    let mut o = String::from('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            // The lexer's only escapes are \n and \r; a raw CR would end the string.
            '\r' => o.push_str("\\r"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Bare when it round-trips as a value, quoted otherwise.
fn scalar(s: &str) -> String {
    let plain = !s.is_empty()
        && s == s.trim()
        && !s.starts_with(['[', '\''])
        && !s.contains([',', ']', '}', '{', '"', '#', '\n', '\\']);
    if plain {
        s.to_string()
    } else {
        quoted(s)
    }
}

fn value(v: &Value) -> String {
    match v {
        Value::String(s) => scalar(s),
        Value::Array(a) => format!("[{}]", a.iter().map(value).collect::<Vec<_>>().join(", ")),
        other => other.to_string(),
    }
}

fn list(items: &[String]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|s| scalar(s))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn label_text(s: &str) -> String {
    crate::edit::place::label_text(s)
}

fn step_ref(s: &str) -> String {
    if is_id(s) {
        s.to_string()
    } else {
        quoted(s)
    }
}

// ---- edges --------------------------------------------------------------------------------

struct Edge {
    id: String,
    from: String,
    to: String,
    label: Option<String>,
    is_async: bool,
    tech: Option<String>,
}

impl Edge {
    fn text(&self) -> String {
        match &self.label {
            Some(l) => format!("{} -> {}: {}", self.from, self.to, label_text(l)),
            None => format!("{} -> {}", self.from, self.to),
        }
    }

    fn note(&self) -> Vec<String> {
        let mut n = vec![];
        if self.is_async {
            n.push("async".to_string());
        }
        if let Some(t) = &self.tech {
            n.push(format!("tech {t}"));
        }
        n
    }
}

/// Written and derived relations, then the process steps no derived relation covers yet (the
/// BPMN bridge adds those; without it a declared step still links a process to its target).
fn edges(m: &Model) -> Vec<Edge> {
    let mut out: Vec<Edge> = m
        .relations
        .iter()
        .map(|r| Edge {
            id: r.id.clone(),
            from: r.from.clone(),
            to: r.to.clone(),
            label: r.label.clone(),
            is_async: r.is_async,
            tech: r.tech.clone(),
        })
        .collect();
    let mut seen: HashSet<(String, String)> =
        out.iter().map(|e| (e.from.clone(), e.to.clone())).collect();
    for (pid, p) in &m.processes {
        let from = format!("process:{pid}");
        for t in p.steps.iter().flat_map(|s| &s.uses) {
            if seen.insert((from.clone(), t.clone())) {
                out.push(Edge {
                    id: relation_id(&from, t, None),
                    from: from.clone(),
                    to: t.clone(),
                    label: None,
                    is_async: false,
                    tech: None,
                });
            }
        }
    }
    out
}

/// `x` is `root` or below it.
fn within(x: &str, root: &str) -> bool {
    x == root || (x.starts_with(root) && x.as_bytes().get(root.len()) == Some(&b'.'))
}

fn element_rank(m: &Model, fqn: &str) -> usize {
    m.elements.get_index_of(fqn).unwrap_or(usize::MAX)
}

// ---- id resolution ------------------------------------------------------------------------

enum Target {
    Element(String),
    Process(String),
}

impl Target {
    /// The id edges use: the FQN, or `process:<id>`.
    fn node(&self) -> String {
        match self {
            Target::Element(f) => f.clone(),
            Target::Process(p) => format!("process:{p}"),
        }
    }
}

/// An FQN, `process:<id>`, a process id, or a path suffix that names one element.
fn resolve_id(m: &Model, id: &str) -> Result<Target, QueryError> {
    if m.elements.contains_key(id) {
        return Ok(Target::Element(id.to_string()));
    }
    let pid = id.strip_prefix("process:").unwrap_or(id);
    if m.processes.contains_key(pid) {
        return Ok(Target::Process(pid.to_string()));
    }
    let suffix = format!(".{id}");
    let mut hits = m.elements.keys().filter(|f| f.ends_with(&suffix));
    if let (Some(h), None) = (hits.next(), hits.next()) {
        return Ok(Target::Element(h.clone()));
    }
    let cands = m
        .elements
        .keys()
        .map(String::as_str)
        .chain(m.processes.keys().map(String::as_str));
    Err(QueryError::Unknown {
        id: id.to_string(),
        suggest: nearest(id, cands).map(str::to_string),
    })
}

// ---- answer builder -----------------------------------------------------------------------

#[derive(Default)]
struct Build {
    lines: Vec<Line>,
    items: Vec<Value>,
    keys: HashSet<String>,
}

impl Build {
    fn push(&mut self, text: String, note: Vec<String>, key: String, item: Value) {
        let mut k = key;
        let mut n = 2;
        while !self.keys.insert(k.clone()) {
            k = format!("{k}~{n}");
            n += 1;
        }
        let mut item = item;
        if let Value::Object(o) = &mut item {
            o.insert("key".into(), Value::String(k.clone()));
        }
        self.items.push(item);
        self.lines.push(Line {
            text,
            note: (!note.is_empty()).then(|| note.join(", ")),
            key: k,
        });
    }

    fn finish(self, head: String, extra: Value) -> Answer {
        let mut o = Map::new();
        o.insert("head".into(), Value::String(head.clone()));
        o.insert("items".into(), Value::Array(self.items));
        if let Value::Object(e) = extra {
            o.extend(e);
        }
        Answer {
            head,
            lines: self.lines,
            json: Value::Object(o),
        }
    }
}

fn decl(fqn: &str, e: &Element) -> String {
    format!("{} {fqn} {}", e.kind.as_str(), quoted(&e.title))
}

fn proc_decl(id: &str, p: &Process) -> String {
    format!("process {id} {} {{}}", quoted(&p.title))
}

fn edge_item(e: &Edge, extra: Value) -> Value {
    let mut o = json!({ "id": e.id, "from": e.from, "to": e.to, "async": e.is_async });
    if let Some(l) = &e.label {
        o["label"] = json!(l);
    }
    if let (Value::Object(a), Value::Object(b)) = (&mut o, extra) {
        a.extend(b);
    }
    o
}

fn owner_of(m: &Model, node: &str) -> Option<String> {
    match node.strip_prefix("process:") {
        Some(p) => m.processes.get(p).and_then(|p| p.owner.clone()),
        None => m.elements.get(node).and_then(|e| e.owner.clone()),
    }
}

// ---- summary ------------------------------------------------------------------------------

pub fn summary(m: &Model, depth: u32) -> Answer {
    let depth = depth.max(1) as usize;
    let c = Counts::of(&m.diagnostics);
    let mut b = Build::default();
    for (f, e) in &m.elements {
        let level = f.matches('.').count() + 1;
        if level > depth {
            continue;
        }
        let below = m
            .elements
            .keys()
            .filter(|k| k.len() > f.len() && within(k, f))
            .count();
        let note = if below > 0 {
            vec![plural(below, "element", "elements") + " below"]
        } else {
            vec![]
        };
        b.push(
            decl(f, e),
            note,
            f.clone(),
            json!({ "id": f, "kind": e.kind, "title": e.title, "below": below }),
        );
    }
    for (id, t) in &m.teams {
        let owns = m
            .elements
            .values()
            .filter(|e| e.owner.as_deref() == Some(id))
            .count();
        b.push(
            format!("team {id} {}", quoted(&t.title)),
            vec![format!("owns {owns}")],
            format!("team:{id}"),
            json!({ "id": id, "title": t.title, "owns": owns }),
        );
    }
    for (id, p) in &m.processes {
        b.push(
            proc_decl(id, p),
            vec![plural(p.steps.len(), "step", "steps")],
            format!("process:{id}"),
            json!({ "id": id, "title": p.title, "steps": p.steps.len() }),
        );
    }
    let mut kinds = Map::new();
    for k in Kind::ALL {
        let n = m.elements.values().filter(|e| e.kind == k).count();
        if n > 0 {
            kinds.insert(k.as_str().into(), json!(n));
        }
    }
    let title = m.landscape.title.as_deref().map(quoted).unwrap_or_default();
    let n_secrets = m
        .elements
        .values()
        .filter(|e| e.kind == Kind::Secret)
        .count();
    let secrets_part = if n_secrets > 0 {
        format!(", {}", plural(n_secrets, "secret", "secrets"))
    } else {
        String::new()
    };
    let head = format!(
        "summary {title}: {}, {}, {}{secrets_part}; {}, {}",
        plural(m.elements.len(), "element", "elements"),
        plural(m.teams.len(), "team", "teams"),
        plural(m.processes.len(), "process", "processes"),
        plural(c.error as usize, "error", "errors"),
        plural(c.warning as usize, "warning", "warnings"),
    )
    .replace("summary :", "summary:");
    b.finish(head, json!({ "counts": { "elements": m.elements.len(), "kinds": kinds, "teams": m.teams.len(), "processes": m.processes.len(), "errors": c.error, "warnings": c.warning, "infos": c.info } }))
}

// ---- describe -----------------------------------------------------------------------------

pub fn describe(m: &Model, id: &str) -> Result<Answer, QueryError> {
    let fqn = match resolve_id(m, id)? {
        // Re-enter with the prefix: a bare id would resolve to an element that shares it.
        Target::Process(p) => return process(m, &format!("process:{p}")),
        Target::Element(f) => f,
    };
    let e = &m.elements[&fqn];
    let all = edges(m);
    let mut b = Build::default();

    let mut props: Vec<(&str, String)> = vec![];
    if let Some(v) = &e.tech {
        props.push(("tech", scalar(v)));
    }
    if e.owner_from.is_none() {
        if let Some(v) = &e.owner {
            props.push(("owner", scalar(v)));
        }
    }
    if e.status != Status::Live {
        props.push(("status", format!("{:?}", e.status).to_lowercase()));
    }
    if e.external {
        props.push(("external", "true".into()));
    }
    if !e.tags.is_empty() {
        props.push(("tags", list(&e.tags)));
    }
    if !e.job.is_empty() {
        props.push(("job", list(&e.job)));
    }
    for (k, v) in secret_props(e) {
        props.push((k, v));
    }
    if let Some(v) = &e.repo {
        props.push(("repo", scalar(v)));
    }
    if !e.links.is_empty() {
        props.push(("links", list(&e.links)));
    }
    if let Some(v) = &e.desc {
        props.push(("desc", quoted(v)));
    }
    let note = match (&e.owner_from, &e.owner) {
        (Some(from), Some(o)) => vec![format!("owner {o} from {from}")],
        _ => vec![],
    };
    let mut item = serde_json::to_value(e).unwrap_or(Value::Null);
    item["id"] = json!(fqn);
    if props.is_empty() && e.meta.is_empty() {
        b.push(decl(&fqn, e), note, fqn.clone(), item);
    } else {
        b.push(format!("{} {{", decl(&fqn, e)), note, fqn.clone(), item);
        for (k, v) in props {
            b.push(
                format!("  {k}: {v}"),
                vec![],
                format!("{fqn}/{k}"),
                json!({ "prop": k }),
            );
        }
        if !e.meta.is_empty() {
            let kv: Vec<String> = e
                .meta
                .iter()
                .map(|(k, v)| format!("{k}: {}", value(v)))
                .collect();
            b.push(
                format!("  meta {{ {} }}", kv.join(", ")),
                vec![],
                format!("{fqn}/meta"),
                json!({ "prop": "meta" }),
            );
        }
        b.push(
            "}".into(),
            vec![],
            format!("{fqn}/end"),
            json!({ "end": true }),
        );
    }
    for c in &e.children {
        if let Some(ce) = m.elements.get(c) {
            let note = if ce.status == Status::Live {
                vec![]
            } else {
                vec![format!("{:?}", ce.status).to_lowercase()]
            };
            b.push(
                decl(c, ce),
                note,
                c.clone(),
                json!({ "id": c, "kind": ce.kind, "title": ce.title }),
            );
        }
    }
    let mut rels = 0;
    for x in all.iter().filter(|x| !x.from.starts_with("process:")) {
        let out = m.structural(&x.from) == fqn || x.from == fqn;
        let inn = m.structural(&x.to) == fqn || x.to == fqn;
        if !(out || inn) {
            continue;
        }
        rels += 1;
        let mut note = x.note();
        if inn && !out {
            note.insert(0, "in".into());
        }
        b.push(
            x.text(),
            note,
            x.id.clone(),
            edge_item(x, json!({ "dir": if out { "out" } else { "in" } })),
        );
    }
    let procs = touching(m, &all, &[&fqn]);
    for (pid, via) in &procs {
        b.push(
            proc_decl(pid, &m.processes[pid]),
            vec![via.clone()],
            format!("process:{pid}"),
            json!({ "process": pid, "via": via }),
        );
    }
    let head = format!(
        "describe {fqn}: {}, {}, {}, {}",
        e.kind.as_str(),
        plural(e.children.len(), "child", "children"),
        plural(rels, "relation", "relations"),
        plural(procs.len(), "process", "processes"),
    );
    Ok(b.finish(head, json!({})))
}

/// Processes with a step or derived relation reaching any of `roots` (or below them), each with
/// the first step that does so.
fn touching(m: &Model, all: &[Edge], roots: &[&str]) -> Vec<(String, String)> {
    let mut out = vec![];
    for (pid, p) in &m.processes {
        let from = format!("process:{pid}");
        let hit = |t: &str| roots.iter().any(|r| within(t, r));
        let via = p
            .steps
            .iter()
            .find_map(|s| {
                s.uses
                    .iter()
                    .find(|t| hit(t))
                    .map(|t| format!("step {} via {t}", s.element))
            })
            .or_else(|| {
                all.iter()
                    .find(|e| e.from == from && hit(&e.to))
                    .map(|e| format!("via {}", e.to))
            });
        if let Some(v) = via {
            out.push((pid.clone(), v));
        }
    }
    out
}

// ---- find ---------------------------------------------------------------------------------

pub fn find(m: &Model, q: &str) -> Answer {
    let q = q.trim();
    let selectorish = q.contains(['=', '*']) || q.contains(',');
    let hits: Option<Vec<String>> = if selectorish {
        let items: Vec<String> = q.split(',').map(|s| s.trim().to_string()).collect();
        select(m, &items).ok()
    } else {
        None
    };
    let needle = q.to_lowercase();
    let text = |s: &str| s.to_lowercase().contains(&needle);
    let mut b = Build::default();
    for (f, e) in &m.elements {
        let ok = match &hits {
            Some(h) => h.contains(f),
            None => {
                f == q
                    || text(f)
                    || text(&e.title)
                    || e.tech.as_deref().is_some_and(text)
                    || e.desc.as_deref().is_some_and(text)
                    || e.tags.iter().any(|t| text(t))
            }
        };
        if ok {
            b.push(
                decl(f, e),
                vec![],
                f.clone(),
                json!({ "id": f, "kind": e.kind, "title": e.title }),
            );
        }
    }
    if hits.is_none() {
        for (id, p) in &m.processes {
            if text(id) || text(&p.title) {
                b.push(
                    proc_decl(id, p),
                    vec![],
                    format!("process:{id}"),
                    json!({ "id": id, "kind": "process", "title": p.title }),
                );
            }
        }
        for (id, t) in &m.teams {
            if text(id) || text(&t.title) {
                b.push(
                    format!("team {id} {}", quoted(&t.title)),
                    vec![],
                    format!("team:{id}"),
                    json!({ "id": id, "kind": "team", "title": t.title }),
                );
            }
        }
    }
    let head = format!(
        "find {}: {}",
        scalar(q),
        plural(b.lines.len(), "match", "matches")
    );
    b.finish(head, json!({}))
}

// ---- deps ---------------------------------------------------------------------------------

/// Largest `deps` depth; deeper requests (MCP arguments are unbounded) are clamped.
pub const DEPS_MAX_DEPTH: u32 = 32;

pub fn deps(m: &Model, id: &str, dir: Dir, depth: u32) -> Result<Answer, QueryError> {
    let root = resolve_id(m, id)?.node();
    let all = edges(m);
    let depth = depth.clamp(1, DEPS_MAX_DEPTH);
    let mut b = Build::default();
    let mut used: HashSet<usize> = HashSet::new();
    let mut seen: Vec<String> = vec![root.clone()];
    let mut frontier = vec![root.clone()];
    for level in 1..=depth {
        if frontier.is_empty() {
            break;
        }
        let mut next: Vec<String> = vec![];
        for s in &frontier {
            for (i, e) in all.iter().enumerate() {
                if used.contains(&i) {
                    continue;
                }
                let out = within(&e.from, s) && !within(&e.to, s);
                let inn = within(&e.to, s) && !within(&e.from, s);
                let (take, other) = match dir {
                    Dir::Out => (out, &e.to),
                    Dir::In => (inn, &e.from),
                    Dir::Both if out => (true, &e.to),
                    Dir::Both => (inn, &e.from),
                };
                if !take {
                    continue;
                }
                used.insert(i);
                let mut note = e.note();
                if level > 1 {
                    note.insert(0, format!("d{level}"));
                }
                if dir == Dir::Both && !out {
                    note.insert(0, "in".into());
                }
                b.push(
                    e.text(),
                    note,
                    e.id.clone(),
                    edge_item(e, json!({ "depth": level })),
                );
                let n = m.structural(other).to_string();
                if !seen.iter().any(|v| within(&n, v)) {
                    seen.push(n.clone());
                    next.push(n);
                }
            }
        }
        frontier = next;
    }
    let d = match dir {
        Dir::In => "in",
        Dir::Out => "out",
        Dir::Both => "both",
    };
    let head = format!(
        "deps {root} ({d}, depth {depth}): {}",
        plural(b.lines.len(), "relation", "relations")
    );
    Ok(b.finish(head, json!({})))
}

// ---- impact -------------------------------------------------------------------------------

/// Dependents of `roots` in discovery order, each with the edge that reached it. An edge counts
/// when its target is a root, below a root, or below an element already found.
fn dependents(m: &Model, all: &[Edge], roots: &[String], sync_only: bool) -> Vec<(String, usize)> {
    let mut scopes: Vec<String> = roots.to_vec();
    let mut found = vec![];
    let mut queue: VecDeque<String> = roots.iter().cloned().collect();
    while let Some(s) = queue.pop_front() {
        for (i, e) in all.iter().enumerate() {
            if (sync_only && e.is_async) || e.from.starts_with("process:") || !within(&e.to, &s) {
                continue;
            }
            let dep = m.structural(&e.from).to_string();
            if scopes.iter().any(|x| within(&dep, x)) {
                continue;
            }
            scopes.push(dep.clone());
            found.push((dep.clone(), i));
            queue.push_back(dep);
        }
    }
    found
}

struct Impact {
    set: ImpactSet,
    hard_edge: Vec<usize>,
    soft_edge: Vec<usize>,
    via: Vec<(String, String)>,
}

fn compute(m: &Model, all: &[Edge], node: &str) -> Impact {
    let roots = vec![node.to_string()];
    let mut hard = dependents(m, all, &roots, true);
    let every = dependents(m, all, &roots, false);
    let hard_ids: HashSet<String> = hard.iter().map(|h| h.0.clone()).collect();
    let mut soft: Vec<(String, usize)> = every
        .into_iter()
        .filter(|(d, _)| !hard_ids.contains(d))
        .collect();
    hard.sort_by_key(|(d, _)| element_rank(m, d));
    soft.sort_by_key(|(d, _)| element_rank(m, d));
    let mut reach: Vec<String> = roots;
    reach.extend(hard.iter().chain(&soft).map(|(d, _)| d.clone()));
    let refs: Vec<&str> = reach.iter().map(String::as_str).collect();
    let via = touching(m, all, &refs);
    let mut teams: BTreeSet<String> = BTreeSet::new();
    for n in &reach {
        if let Some(o) = owner_of(m, n) {
            teams.insert(o);
        }
    }
    Impact {
        hard_edge: hard.iter().map(|h| h.1).collect(),
        soft_edge: soft.iter().map(|h| h.1).collect(),
        set: ImpactSet {
            hard: hard.into_iter().map(|h| h.0).collect(),
            soft: soft.into_iter().map(|h| h.0).collect(),
            processes: via.iter().map(|v| v.0.clone()).collect(),
            teams: teams.into_iter().collect(),
        },
        via,
    }
}

/// Transitive dependents of `id` (an unknown id gives an empty set).
pub fn impact_set(m: &Model, id: &str) -> ImpactSet {
    match resolve_id(m, id) {
        Ok(t) => compute(m, &edges(m), &t.node()).set,
        Err(_) => ImpactSet::default(),
    }
}

pub fn impact(m: &Model, id: &str) -> Result<Answer, QueryError> {
    let t = resolve_id(m, id)?;
    let node = t.node();
    let all = edges(m);
    let imp = compute(m, &all, &node);
    let mut b = Build::default();
    for (kind, ids, idx) in [
        ("hard", &imp.set.hard, &imp.hard_edge),
        ("soft", &imp.set.soft, &imp.soft_edge),
    ] {
        for (d, i) in ids.iter().zip(idx) {
            let e = &all[*i];
            let mut note = vec![kind.to_string()];
            if let Some(o) = owner_of(m, d) {
                note.push(format!("owner {o}"));
            }
            b.push(
                e.text(),
                note,
                e.id.clone(),
                edge_item(e, json!({ "dependent": d, "kind": kind })),
            );
        }
    }
    for (pid, via) in &imp.via {
        b.push(
            proc_decl(pid, &m.processes[pid]),
            vec![via.clone()],
            format!("process:{pid}"),
            json!({ "process": pid, "via": via }),
        );
    }
    for t in &imp.set.teams {
        b.push(
            format!("team {t}"),
            vec![],
            format!("team:{t}"),
            json!({ "team": t }),
        );
    }
    let n = imp.set.hard.len() + imp.set.soft.len();
    let head = format!(
        "impact {node}: {}, {}, {}",
        plural(n, "element", "elements"),
        plural(imp.set.processes.len(), "process", "processes"),
        plural(imp.set.teams.len(), "team", "teams"),
    );
    let s = &imp.set;
    Ok(b.finish(
        head,
        json!({ "hard": s.hard, "soft": s.soft, "processes": s.processes, "teams": s.teams }),
    ))
}

// ---- path ---------------------------------------------------------------------------------

const MAX_PATHS: usize = 5;

/// Shortest dependency paths from `a` to `b` (`a` depends on `b`, directly or through others).
pub fn path(m: &Model, a: &str, b: &str) -> Result<Answer, QueryError> {
    let from = resolve_id(m, a)?.node();
    let to = resolve_id(m, b)?.node();
    let all = edges(m);
    // BFS over scopes; a node reached "inside" `to` ends the walk.
    let mut dist: Vec<(String, usize)> = vec![(from.clone(), 0)];
    let mut preds: Vec<Vec<(usize, usize)>> = vec![vec![]]; // per node: (pred node, edge)
    let mut q: VecDeque<usize> = VecDeque::from([0]);
    let mut goals: Vec<usize> = vec![];
    let mut goal_dist = usize::MAX;
    while let Some(u) = q.pop_front() {
        let (name, d) = dist[u].clone();
        if d >= goal_dist {
            break;
        }
        for (i, e) in all.iter().enumerate() {
            if !within(&e.from, &name) || within(&e.to, &name) {
                continue;
            }
            let n = m.structural(&e.to).to_string();
            let hit = within(&e.to, &to);
            let idx = match dist.iter().position(|x| x.0 == n) {
                Some(x) if dist[x].1 == d + 1 => x,
                Some(_) => continue,
                None => {
                    dist.push((n, d + 1));
                    preds.push(vec![]);
                    q.push_back(dist.len() - 1);
                    dist.len() - 1
                }
            };
            preds[idx].push((u, i));
            if hit {
                if !goals.contains(&idx) {
                    goals.push(idx);
                }
                goal_dist = d + 1;
            }
        }
    }
    let mut paths: Vec<Vec<usize>> = vec![];
    if !goals.is_empty() {
        // Walk back from the goal to keep only nodes on a shortest path, then enumerate forward
        // in edge order and stop at the limit: lexicographic order is the sorted order, and a
        // dense graph (exponentially many paths) is never fully expanded.
        let mut succ: Vec<Vec<(usize, usize)>> = vec![vec![]; preds.len()];
        let mut seen = vec![false; preds.len()];
        let mut todo = goals.clone();
        for &g in &goals {
            seen[g] = true;
        }
        while let Some(n) = todo.pop() {
            for &(pn, e) in &preds[n] {
                succ[pn].push((n, e));
                if !seen[pn] {
                    seen[pn] = true;
                    todo.push(pn);
                }
            }
        }
        for s in &mut succ {
            s.sort_by_key(|x| x.1);
        }
        let mut stack: Vec<(usize, usize, Vec<usize>)> = vec![(0, 0, vec![])];
        // Each frame is (node, next successor to try, edges so far).
        while let Some((n, k, acc)) = stack.pop() {
            if paths.len() >= MAX_PATHS {
                break;
            }
            if goals.contains(&n) {
                paths.push(acc);
                continue;
            }
            let Some(&(next, e)) = succ[n].get(k) else {
                continue;
            };
            stack.push((n, k + 1, acc.clone()));
            let mut a = acc;
            a.push(e);
            stack.push((next, 0, a));
        }
    }
    let mut bd = Build::default();
    let mut tags: Vec<(usize, Vec<usize>)> = vec![];
    for (pi, p) in paths.iter().enumerate() {
        for &e in p {
            match tags.iter_mut().find(|t| t.0 == e) {
                Some(t) => t.1.push(pi + 1),
                None => tags.push((e, vec![pi + 1])),
            }
        }
    }
    let many = paths.len() > 1;
    for (e, ps) in &tags {
        let x = &all[*e];
        let mut note = x.note();
        if many {
            note.insert(
                0,
                format!(
                    "path {}",
                    ps.iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join("+")
                ),
            );
        }
        bd.push(
            x.text(),
            note,
            x.id.clone(),
            edge_item(x, json!({ "paths": ps })),
        );
    }
    let head = if paths.is_empty() {
        format!("path {from} -> {to}: none")
    } else {
        format!(
            "path {from} -> {to}: {}, {} each",
            plural(paths.len(), "path", "paths"),
            plural(paths[0].len(), "hop", "hops")
        )
    };
    let jp: Vec<Vec<String>> = paths
        .iter()
        .map(|p| p.iter().map(|e| all[*e].id.clone()).collect())
        .collect();
    Ok(bd.finish(head, json!({ "paths": jp })))
}

// ---- process ------------------------------------------------------------------------------

pub fn process(m: &Model, id: &str) -> Result<Answer, QueryError> {
    // A process id wins here: resolve_id prefers an element with the same FQN.
    let direct = id.strip_prefix("process:").unwrap_or(id);
    let target = if m.processes.contains_key(direct) {
        Target::Process(direct.to_string())
    } else {
        resolve_id(m, id)?
    };
    let pid = match target {
        Target::Process(p) => p,
        Target::Element(f) => {
            return Err(QueryError::Unknown {
                id: f,
                suggest: nearest(id, m.processes.keys().map(String::as_str)).map(str::to_string),
            })
        }
    };
    let p = &m.processes[&pid];
    let mut steps: Vec<_> = p.steps.iter().collect();
    steps.sort_by_key(|s| s.order.unwrap_or(u32::MAX)); // stable: declared order for unordered
    let mut b = Build::default();
    let mut note = vec![];
    if let Some(o) = &p.owner {
        note.push(format!("owner {o}"));
    }
    if let Some(r) = &p.bpmn {
        note.push(format!(
            "{}#{}{}",
            r.file,
            r.process_id,
            if r.found { "" } else { " (unread)" }
        ));
    }
    b.push(
        format!("process {pid} {} {{", quoted(&p.title)),
        note,
        format!("process:{pid}"),
        json!({ "id": pid, "title": p.title }),
    );
    let mut unlinked = 0;
    for s in &steps {
        let mut note = vec![];
        if let Some(o) = s.order {
            note.push(o.to_string());
        }
        if let Some(n) = &s.name {
            note.push(n.clone());
        }
        if let Some(t) = &s.r#type {
            note.push(t.clone());
        }
        let item = serde_json::to_value(s).unwrap_or(Value::Null);
        if s.uses.is_empty() {
            unlinked += 1;
            b.push(
                format!("  # unlinked: {}", s.element),
                note,
                format!("step:{}", s.element),
                item,
            );
            continue;
        }
        note.push(format!("{:?}", s.origin).to_lowercase());
        let mut text = format!("  step {} -> {}", step_ref(&s.element), s.uses.join(", "));
        if let Some(n) = &s.note {
            text.push_str(&format!(": {}", label_text(n)));
        }
        b.push(text, note, format!("step:{}", s.element), item);
    }
    b.push(
        "}".into(),
        vec![],
        format!("process:{pid}/end"),
        json!({ "end": true }),
    );
    let head = format!(
        "process {pid}: {}, {} unlinked",
        plural(p.steps.len(), "step", "steps"),
        unlinked
    );
    Ok(b.finish(head, json!({})))
}

// ---- secrets ------------------------------------------------------------------------------

/// The secret properties of an element, in declaration-key order, as `.land` values.
fn secret_props(e: &Element) -> Vec<(&'static str, String)> {
    [
        ("in", &e.stored_in),
        ("path", &e.path),
        ("env", &e.env),
        ("create", &e.create),
        ("rotate", &e.rotate),
    ]
    .into_iter()
    .filter_map(|(k, v)| v.as_ref().map(|v| (k, scalar(v))))
    .collect()
}

/// One secret of the checklist.
struct SecretRow<'a> {
    fqn: &'a str,
    e: &'a Element,
    system: &'a str,
    used_by: Vec<String>,
    /// `(process, step element, step name)` of steps that use the secret.
    steps: Vec<(String, String, Option<String>)>,
    missing: Vec<&'static str>,
}

/// Secrets under `selector` (an id, or a selector such as `owner=payments` / `shop.**`; all when
/// `None`), grouped by system, each group in model order.
fn secret_rows<'a>(m: &'a Model, selector: Option<&str>) -> Result<Vec<SecretRow<'a>>, QueryError> {
    let roots: Option<Vec<String>> = match selector.map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(sel) if sel.contains(['=', '*', ',']) => {
            let items: Vec<String> = sel.split(',').map(|i| i.trim().to_string()).collect();
            Some(select(m, &items).map_err(|_| QueryError::Unknown {
                id: sel.to_string(),
                suggest: None,
            })?)
        }
        Some(sel) => match resolve_id(m, sel)? {
            Target::Element(f) => Some(vec![f]),
            Target::Process(p) => {
                // A process selects the secrets its steps use.
                let p = &m.processes[&p];
                Some(p.steps.iter().flat_map(|s| s.uses.clone()).collect())
            }
        },
    };
    let mut rows: Vec<SecretRow> = vec![];
    for (f, e) in m.elements.iter().filter(|(_, e)| e.kind == Kind::Secret) {
        if roots
            .as_ref()
            .is_some_and(|r| !r.iter().any(|r| within(f, r)))
        {
            continue;
        }
        let used_by = m
            .relations
            .iter()
            .filter(|r| r.to == *f && r.derived.is_none())
            .map(|r| r.from.clone())
            .collect();
        let steps = m
            .processes
            .iter()
            .flat_map(|(pid, p)| {
                p.steps
                    .iter()
                    .filter(|s| s.uses.contains(f))
                    .map(|s| (pid.clone(), s.element.clone(), s.name.clone()))
            })
            .collect();
        let missing = [("in", &e.stored_in), ("create", &e.create)]
            .into_iter()
            .filter(|(_, v)| v.is_none())
            .map(|(k, _)| k)
            .collect();
        rows.push(SecretRow {
            fqn: f,
            e,
            system: crate::check::secret_system(m, f),
            used_by,
            steps,
            missing,
        });
    }
    // Stable grouping: systems in model order, secrets in model order inside each.
    rows.sort_by_key(|r| element_rank(m, r.system));
    Ok(rows)
}

/// `landkit secrets`: the checklist of what each system needs, as `.land` declarations grouped
/// under a `# system …` comment. Values never appear; only where they live and how to make them.
pub fn secrets(m: &Model, selector: Option<&str>) -> Result<Answer, QueryError> {
    let rows = secret_rows(m, selector)?;
    let mut b = Build::default();
    let mut systems = 0;
    let mut last: Option<&str> = None;
    for r in &rows {
        if last != Some(r.system) {
            systems += 1;
            let title = m
                .elements
                .get(r.system)
                .map(|e| format!(" {}", quoted(&e.title)))
                .unwrap_or_default();
            let kind = m
                .elements
                .get(r.system)
                .map_or("system", |e| e.kind.as_str());
            b.push(
                format!("# {kind} {}{title}", r.system),
                vec![],
                format!("system:{}", r.system),
                json!({ "system": r.system }),
            );
            last = Some(r.system);
        }
        let props: Vec<String> = secret_props(r.e)
            .into_iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect();
        let text = if props.is_empty() {
            decl(r.fqn, r.e)
        } else {
            format!("{} {{ {} }}", decl(r.fqn, r.e), props.join(", "))
        };
        let mut note = vec![];
        if let Some(o) = &r.e.owner {
            note.push(format!("owner {o}"));
        }
        if !r.used_by.is_empty() {
            note.push(format!("used by {}", r.used_by.join(" ")));
        }
        for (p, step, _) in &r.steps {
            note.push(format!("bpmn {p}/{step}"));
        }
        if !r.missing.is_empty() {
            note.push(format!("missing {}", r.missing.join(" ")));
        }
        let mut item = json!({
            "id": r.fqn, "title": r.e.title, "system": r.system,
            "usedBy": r.used_by,
            "bpmn": r.steps.iter().map(|(p, s, n)| {
                let mut o = json!({ "process": p, "step": s });
                if let Some(n) = n { o["name"] = json!(n); }
                o
            }).collect::<Vec<_>>(),
            "missing": r.missing,
        });
        for (k, v) in [
            ("in", &r.e.stored_in),
            ("path", &r.e.path),
            ("env", &r.e.env),
            ("create", &r.e.create),
            ("owner", &r.e.owner),
            ("rotate", &r.e.rotate),
        ] {
            if let Some(v) = v {
                item[k] = json!(v);
            }
        }
        b.push(text, vec![], r.fqn.to_string(), item);
        // Declarations are never cut, so a long one would drop a trailing note: own line.
        if !note.is_empty() {
            b.push(
                format!("#   {}", note.join("; ")),
                vec![],
                format!("{}/notes", r.fqn),
                json!({ "notes": r.fqn }),
            );
        }
    }
    let head = format!(
        "secrets: {} in {}",
        plural(rows.len(), "secret", "secrets"),
        plural(systems, "system", "systems")
    );
    Ok(b.finish(head, json!({})))
}

/// `landkit secrets --format env`: a `.env.example` with one empty `NAME=` per secret `env`,
/// commented with what the secret is, where it lives and how to create it.
pub fn secrets_env(m: &Model, selector: Option<&str>) -> Result<String, QueryError> {
    secrets_env_page(m, selector, u32::MAX, None, "")
}

/// [`secrets_env`] cut like [`render`](crate::answer::render): the header, the entries that fit
/// `max_tokens` (at least one) behind the secret `after`, then a `# truncated:` line naming the
/// next cursor (`next_cmd --after <fqn>`) when entries are left.
pub fn secrets_env_page(
    m: &Model,
    selector: Option<&str>,
    max_tokens: u32,
    after: Option<&str>,
    next_cmd: &str,
) -> Result<String, QueryError> {
    let rows = secret_rows(m, selector)?;
    // `seen` must still know the env names of skipped rows, so a repeat stays a comment.
    let skip = after
        .and_then(|k| rows.iter().position(|r| r.fqn == k))
        .map_or(0, |i| i + 1);
    let mut o = String::from(
        "# .env.example generated by `landkit secrets --format env`\n# Values are never stored in landkit; fill them from the store named on each entry.\n",
    );
    let mut last: Option<&str> = None;
    let mut seen: HashSet<&str> = HashSet::new();
    for r in &rows[..skip] {
        if let Some(env) = &r.e.env {
            seen.insert(env);
        }
    }
    let budget = (max_tokens as usize).saturating_mul(4);
    let total = rows.len();
    let mut prev = "";
    for (shown, r) in (skip..).zip(&rows[skip..]) {
        let mut entry = String::new();
        if last != Some(r.system) {
            let title = m
                .elements
                .get(r.system)
                .map(|e| format!(" ({})", e.title))
                .unwrap_or_default();
            entry.push_str(&format!("\n# {}{title}\n", r.system));
            last = Some(r.system);
        }
        let mut what = vec![r.e.title.clone()];
        match (&r.e.stored_in, &r.e.path) {
            (Some(i), Some(p)) => what.push(format!("in {i} at {p}")),
            (Some(i), None) => what.push(format!("in {i}")),
            (None, Some(p)) => what.push(format!("at {p}")),
            (None, None) => {}
        }
        if let Some(c) = &r.e.create {
            what.push(format!("create: {c}"));
        }
        if let Some(rot) = &r.e.rotate {
            what.push(format!("rotate every {rot}"));
        }
        if let Some(ow) = &r.e.owner {
            what.push(format!("owner {ow}"));
        }
        let comment = what.join("; ").replace('\n', " ");
        entry.push_str(&format!("# {comment}\n"));
        match &r.e.env {
            Some(env) if seen.insert(env) => entry.push_str(&format!("{env}=\n")),
            Some(env) => entry.push_str(&format!("# {env} is listed above\n")),
            None => entry.push_str(&format!("# {} has no `env`\n", r.fqn)),
        }
        let left = total - shown - 1;
        let tail = format!(
            "# truncated: {left} more; next: {next_cmd} --after {}\n",
            r.fqn
        );
        if shown > skip && o.len() + entry.len() + tail.len() > budget {
            o.push_str(&format!(
                "# truncated: {} more; next: {next_cmd} --after {prev}\n",
                total - shown
            ));
            return Ok(o);
        }
        o.push_str(&entry);
        prev = r.fqn;
    }
    Ok(o)
}
