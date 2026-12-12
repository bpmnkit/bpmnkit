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
    let head = format!(
        "summary {title}: {}, {}, {}; {}, {}",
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
