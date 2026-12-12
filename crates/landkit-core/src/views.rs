//! View computation: which elements a view shows (`visible`) and the lifted, merged graph of them
//! (`view_graph`).

use std::collections::{HashMap, HashSet};

use crate::graph::{lifted_edge_id, VEdge, VNode, ViewGraph};
use crate::model::{Kind, Model, ViewDef};
use crate::select::select;

/// Id of `view` inside `model.views`. `ViewDef` cannot tell `index` from `process:<id>` (both
/// automatic, no scope), so the id comes from where the reference points; resolve passes
/// `&model.views[id]`. A detached copy falls back to the first equal definition.
fn view_id<'m>(model: &'m Model, view: &ViewDef) -> Option<&'m str> {
    model
        .views
        .iter()
        .find(|(_, v)| std::ptr::eq(*v, view))
        .or_else(|| model.views.iter().find(|(_, v)| *v == view))
        .map(|(k, _)| k.as_str())
}

/// Visible FQNs of a view, features never included.
pub fn visible(model: &Model, view: &ViewDef) -> Vec<String> {
    if !view.auto {
        return explicit(model, view);
    }
    if let Some(scope) = &view.of {
        return scoped(model, scope);
    }
    match view_id(model, view).and_then(|id| id.strip_prefix("process:")) {
        Some(pid) => process(model, pid),
        None => roots(model),
    }
}

fn roots(model: &Model) -> Vec<String> {
    model
        .elements
        .iter()
        .filter(|(_, e)| e.parent.is_none())
        .map(|(f, _)| f.clone())
        .collect()
}

/// Ancestors of `fqn`, nearest first, then `fqn` itself reversed to root-first.
fn chain(model: &Model, fqn: &str) -> Vec<String> {
    let mut out = vec![fqn.to_string()];
    let mut cur = fqn;
    while let Some(p) = model.elements.get(cur).and_then(|e| e.parent.as_deref()) {
        out.push(p.to_string());
        cur = p;
    }
    out.reverse();
    out
}

/// The scope, its non-feature children, then outside neighbours collapsed to the child of the
/// lowest common ancestor; each block in source order.
fn scoped(model: &Model, scope: &str) -> Vec<String> {
    let Some(se) = model.elements.get(scope) else {
        return vec![];
    };
    let mut out = vec![scope.to_string()];
    out.extend(
        se.children
            .iter()
            .filter(|c| model.elements[*c].kind != Kind::Feature)
            .cloned(),
    );
    let scope_chain = chain(model, scope);
    let inside = |f: &str| f == scope || f.starts_with(&format!("{scope}."));
    let mut neighbours: HashSet<String> = HashSet::new();
    for r in &model.relations {
        let (a, b) = (model.structural(&r.from), model.structural(&r.to));
        let other = match (inside(a), inside(b)) {
            (true, false) => b,
            (false, true) => a,
            _ => continue,
        };
        if !model.elements.contains_key(other) {
            continue;
        }
        if let Some(n) = chain(model, other)
            .into_iter()
            .find(|c| !scope_chain.contains(c))
        {
            neighbours.insert(n);
        }
    }
    out.extend(
        model
            .elements
            .keys()
            .filter(|f| neighbours.contains(*f))
            .cloned(),
    );
    out
}

/// Elements the process touches plus their non-group ancestors (the owning systems), model order.
fn process(model: &Model, pid: &str) -> Vec<String> {
    let Some(p) = model.processes.get(pid) else {
        return vec![];
    };
    let mut set: HashSet<String> = HashSet::new();
    for u in p.steps.iter().flat_map(|s| &s.uses) {
        let t = model.structural(u);
        if !model.elements.contains_key(t) {
            continue;
        }
        for c in chain(model, t) {
            if c == t || model.elements[&c].kind != Kind::Group {
                set.insert(c);
            }
        }
    }
    model
        .elements
        .keys()
        .filter(|f| set.contains(*f))
        .cloned()
        .collect()
}

/// `of` scope (as frame), then `include` minus `exclude` restricted to `depth` levels. Levels count
/// from the scope (its children are 1), or from the root level (= 1) without a scope.
fn explicit(model: &Model, view: &ViewDef) -> Vec<String> {
    let pick = |items: &[String]| select(model, items).unwrap_or_default();
    let mut set: Option<HashSet<String>> = None;
    if !view.include.is_empty() {
        set = Some(pick(&view.include).into_iter().collect());
    }
    let excluded: HashSet<String> = pick(&view.exclude).into_iter().collect();
    let base = view.of.as_deref().map_or(0, |s| chain(model, s).len());
    let mut out = vec![];
    for (f, e) in &model.elements {
        if e.kind == Kind::Feature || excluded.contains(f) {
            continue;
        }
        if set.as_ref().is_some_and(|s| !s.contains(f)) {
            continue;
        }
        let depth = chain(model, f).len();
        match &view.of {
            Some(s) if f == s => {
                out.push(f.clone());
                continue;
            }
            Some(s) if !f.starts_with(&format!("{s}.")) => continue,
            _ => {}
        }
        let level = if view.of.is_some() {
            depth - base
        } else {
            depth
        };
        if level <= view.depth as usize {
            out.push(f.clone());
        }
    }
    out
}

/// The graph of one view: nodes (parents first, then source order) and edges lifted to the visible
/// ancestors and merged per (from, to).
pub fn view_graph(model: &Model, view_id: &str) -> Option<ViewGraph> {
    let def = model.views.get(view_id)?;
    let shown = visible(model, def);
    let set: HashSet<&str> = shown.iter().map(String::as_str).collect();
    let nearest = |f: &str| -> Option<String> {
        let mut cur = f;
        loop {
            if set.contains(cur) {
                return Some(cur.to_string());
            }
            cur = model.elements.get(cur)?.parent.as_deref()?;
        }
    };

    let mut parent_of: HashMap<&str, Option<String>> = HashMap::new();
    for f in &shown {
        let p = model.elements[f].parent.as_deref().and_then(&nearest);
        parent_of.insert(f, p);
    }
    // Parents before children: depth-first over the visible tree, siblings in `shown` order.
    let mut order: Vec<&String> = vec![];
    fn walk<'a>(
        shown: &'a [String],
        parent_of: &HashMap<&str, Option<String>>,
        at: Option<&str>,
        out: &mut Vec<&'a String>,
    ) {
        for f in shown {
            if parent_of[f.as_str()].as_deref() == at {
                out.push(f);
                walk(shown, parent_of, Some(f), out);
            }
        }
    }
    walk(&shown, &parent_of, None, &mut order);

    let nodes = order
        .into_iter()
        .map(|f| {
            let e = &model.elements[f];
            let prefix = format!("{f}.");
            let touches = |x: &str| x == f || x.starts_with(&prefix);
            let processes = model
                .processes
                .values()
                .filter(|p| p.steps.iter().flat_map(|s| &s.uses).any(|u| touches(u)))
                .count() as u32;
            VNode {
                id: f.clone(),
                parent: parent_of[f.as_str()].clone(),
                kind: e.kind,
                title: e.title.clone(),
                tech: e.tech.clone(),
                desc: e.desc.clone(),
                owner: e.owner.clone(),
                status: e.status,
                external: e.external,
                implicit: e.implicit,
                compound: parent_of.values().any(|p| p.as_deref() == Some(f)),
                drill: (f != view_id && model.views.contains_key(f)).then(|| f.clone()),
                features: e
                    .children
                    .iter()
                    .filter(|c| model.elements[*c].kind == Kind::Feature)
                    .count() as u32,
                processes,
            }
        })
        .collect();

    struct Acc {
        from: String,
        to: String,
        rels: Vec<usize>,
        lifted: bool,
    }
    let mut accs: Vec<Acc> = vec![];
    let mut index: HashMap<(String, String), usize> = HashMap::new();
    for (i, r) in model.relations.iter().enumerate() {
        let (Some(a), Some(b)) = (
            model
                .elements
                .contains_key(&r.from)
                .then(|| nearest(&r.from))
                .flatten(),
            model
                .elements
                .contains_key(&r.to)
                .then(|| nearest(&r.to))
                .flatten(),
        ) else {
            continue;
        };
        if a == b {
            continue;
        }
        let lifted = a != r.from || b != r.to;
        let k = index.entry((a.clone(), b.clone())).or_insert_with(|| {
            accs.push(Acc {
                from: a,
                to: b,
                rels: vec![],
                lifted: false,
            });
            accs.len() - 1
        });
        accs[*k].rels.push(i);
        accs[*k].lifted |= lifted;
    }
    let edges = accs
        .into_iter()
        .map(|a| {
            let rs: Vec<_> = a.rels.iter().map(|&i| &model.relations[i]).collect();
            let single = rs.len() == 1 && !a.lifted;
            let label = rs
                .first()
                .and_then(|r| r.label.clone())
                .filter(|l| rs.iter().all(|r| r.label.as_deref() == Some(l.as_str())));
            VEdge {
                id: if single {
                    rs[0].id.clone()
                } else {
                    lifted_edge_id(&a.from, &a.to)
                },
                from: a.from,
                to: a.to,
                label,
                is_async: rs.iter().all(|r| r.is_async),
                count: rs.len() as u32,
                rels: rs.iter().map(|r| r.id.clone()).collect(),
            }
        })
        .collect();

    Some(ViewGraph {
        id: view_id.to_string(),
        title: def.title.clone(),
        direction: def.direction,
        nodes,
        edges,
    })
}
