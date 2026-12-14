//! Checks and the diagnostics report (S2): L210, L3xx and the selector checks of views (L501,
//! L502 and the L201/L111 of selector items). Reference and declaration checks run during
//! resolution (`resolve`), where the spans are at hand.

use std::collections::{HashMap, HashSet};

use crate::diag::{Code, Diagnostic, Report, Severity};
use crate::model::{Kind, Model, Status};
use crate::resolve::Index;
use crate::select::select;
use crate::source::{Span, Workspace};

/// The `check` report; `strict` (CLI flag or `landscape { strict: true }`) makes `L101` and
/// `L307` errors, `L405` a warning, and fails on warnings.
pub fn report(model: &Model, strict: bool) -> Report {
    let mut diags = model.diagnostics.clone();
    if strict {
        for d in diags.iter_mut() {
            match d.code {
                Code::L101 => d.severity = Severity::Error,
                // The CLI flag reaches here too, not only `landscape { strict: true }`, which
                // the BPMN binder already applied.
                Code::L405 => d.severity = Severity::Warning,
                Code::L307 => d.severity = Severity::Error,
                _ => {}
            }
        }
    }
    Report::new(diags, strict)
}

pub(crate) fn diag_at(ws: &Workspace, code: Code, sp: Span, msg: impl Into<String>) -> Diagnostic {
    let f = &ws.files[sp.file as usize];
    Diagnostic::new(
        code,
        f.path.clone(),
        f.line_col(sp.start),
        f.line_col(sp.end),
        msg,
    )
}

pub(crate) fn run(m: &Model, idx: &Index, ws: &Workspace, out: &mut Vec<Diagnostic>) {
    let at = |code, sp, msg: String| diag_at(ws, code, sp, msg);
    cycles(m, idx, ws, out);

    // L301: `require` on structural elements at the root or directly in a group.
    for (f, e) in &m.elements {
        let top = match &e.parent {
            None => true,
            Some(p) => m.elements[p].kind == Kind::Group,
        };
        if e.implicit
            || !top
            || !matches!(
                e.kind,
                Kind::System | Kind::Component | Kind::Store | Kind::Queue
            )
        {
            continue;
        }
        for key in &m.landscape.require {
            let has = match key.as_str() {
                "owner" => e.owner.is_some(),
                k => idx
                    .declared
                    .get(f)
                    .is_some_and(|d| d.iter().any(|x| x == k)),
            };
            if !has {
                let d = at(Code::L301, idx.elem[f], format!("`{f}` has no `{key}`"));
                out.push(d.with_hint(format!("the landscape requires `{key}`")));
            }
        }
    }

    // L302: owners that are not teams.
    for (who, sp) in &idx.owner {
        let owner = match who.strip_prefix("process:") {
            Some(p) => m.processes[p].owner.as_deref(),
            None => m.elements[who].owner.as_deref(),
        };
        if let Some(o) = owner.filter(|o| !m.teams.contains_key(*o)) {
            out.push(at(Code::L302, *sp, format!("unknown team `{o}`")));
        }
    }

    // L303 (features are offers of their parent and secrets its needs, never reported).
    let related = related(m);
    for (f, e) in &m.elements {
        if !matches!(e.kind, Kind::Feature | Kind::Secret) && !related.contains(f.as_str()) {
            out.push(at(
                Code::L303,
                idx.elem[f],
                format!("`{f}` has no relations"),
            ));
        }
    }

    secrets(m, idx, ws, out);

    // L304: a live element depends on a retired one.
    for (r, sp) in m.relations.iter().zip(&idx.rel) {
        let status = |id: &str| m.elements.get(id).map(|e| e.status);
        if status(&r.from) == Some(Status::Live) && status(&r.to) == Some(Status::Retired) {
            let sp = Span {
                end: sp.start + 1,
                ..*sp
            };
            out.push(at(
                Code::L304,
                sp,
                format!("`{}` depends on retired `{}`", r.from, r.to),
            ));
        }
    }

    // L305: teams that own no element or process.
    let owners: HashSet<&str> = m
        .elements
        .values()
        .filter_map(|e| e.owner.as_deref())
        .chain(m.processes.values().filter_map(|p| p.owner.as_deref()))
        .collect();
    for t in m.teams.keys() {
        if !owners.contains(t.as_str()) {
            out.push(at(
                Code::L305,
                idx.team[t],
                format!("team `{t}` owns nothing"),
            ));
        }
    }

    // Views: each selector item on its own, so the diagnostic points at the item.
    for v in &idx.views {
        let def = &m.views[&v.id];
        let mut bad = false;
        for (item, sp) in def
            .include
            .iter()
            .zip(&v.include)
            .chain(def.exclude.iter().zip(&v.exclude))
        {
            if let Err(e) = select(m, std::slice::from_ref(item)) {
                let mut d = at(e.code, *sp, e.message);
                d.hint = e.hint;
                out.push(d);
                bad = true;
            }
        }
        if bad {
            continue;
        }
        // Same computation as rendering, so `exclude`-only and `depth`-only views (empty `include`
        // means everything) are not reported as empty.
        if def.of.is_none() && crate::views::explicit(m, def).is_empty() {
            let d = at(
                Code::L501,
                v.kw,
                format!("view `{}` selects no element", v.id),
            );
            out.push(d.with_hint("check `include` and `exclude`"));
        }
    }
}

/// L307 (strict needs `in` and `create`; raised by strict mode) and L308 (one `env` twice in a
/// system: the second would shadow the first).
fn secrets(m: &Model, idx: &Index, ws: &Workspace, out: &mut Vec<Diagnostic>) {
    let mut envs: HashMap<(&str, &str), &str> = HashMap::new();
    for (f, e) in m.elements.iter().filter(|(_, e)| e.kind == Kind::Secret) {
        let declared = |k: &str| {
            idx.declared
                .get(f)
                .is_some_and(|d| d.iter().any(|x| x == k))
        };
        let missing: Vec<String> = ["in", "create"]
            .into_iter()
            .filter(|k| !declared(k))
            .map(|k| format!("`{k}`"))
            .collect();
        if !missing.is_empty() {
            let d = diag_at(
                ws,
                Code::L307,
                idx.elem[f],
                format!("secret `{f}` has no {}", missing.join(" and ")),
            );
            out.push(
                d.with_hint("say where the value lives (`in`) and how to create it (`create`)"),
            );
        }
        if let Some(env) = &e.env {
            let sys = secret_system(m, f);
            match envs.get(&(sys, env.as_str())) {
                Some(first) => {
                    let d = diag_at(
                        ws,
                        Code::L308,
                        idx.elem[f],
                        format!("`{env}` is also the `env` of `{first}` in `{sys}`"),
                    );
                    out.push(d.with_hint("one name, one value per system: rename one `env`"));
                }
                None => {
                    envs.insert((sys, env.as_str()), f);
                }
            }
        }
    }
}

/// The system whose environment holds a secret: its nearest `system` ancestor, else its
/// top-most ancestor.
pub fn secret_system<'a>(m: &'a Model, fqn: &'a str) -> &'a str {
    let mut cur = fqn;
    let mut top = fqn;
    for _ in 0..=m.elements.len() {
        let Some(p) = m.elements.get(cur).and_then(|e| e.parent.as_deref()) else {
            break;
        };
        if m.elements[p].kind == Kind::System {
            return p;
        }
        top = p;
        cur = p;
    }
    top
}

/// Elements that count as related: they or a descendant are a relation endpoint or a step target.
/// Process bindings add step targets after `check`, so the binder re-prunes L303 with this.
pub fn related(m: &Model) -> HashSet<&str> {
    let mut related: HashSet<&str> = HashSet::new();
    let targets = m
        .relations
        .iter()
        .flat_map(|r| [r.from.as_str(), r.to.as_str()])
        .chain(m.processes.values().flat_map(|p| {
            p.steps
                .iter()
                .flat_map(|s| s.uses.iter().map(String::as_str))
        }))
        // A secret's store is used through it.
        .chain(m.elements.values().filter_map(|e| e.stored_in.as_deref()));
    for t in targets {
        let mut cur = Some(t);
        while let Some(c) = cur {
            if !related.insert(c) {
                break;
            }
            cur = m.elements.get(c).and_then(|e| e.parent.as_deref());
        }
    }
    related
}

/// L210: strongly connected components of the synchronous element graph (features drawn on
/// their box; async and process edges are soft and never block). One info per cycle, at its
/// first element in model order.
fn cycles(m: &Model, idx: &Index, ws: &Workspace, out: &mut Vec<Diagnostic>) {
    let ids: Vec<&str> = m.elements.keys().map(String::as_str).collect();
    let pos: HashMap<&str, usize> = ids.iter().enumerate().map(|(i, f)| (*f, i)).collect();
    let mut adj = vec![vec![]; ids.len()];
    for r in m
        .relations
        .iter()
        .filter(|r| !r.is_async && r.derived.is_none())
    {
        let (a, b) = (m.structural(&r.from), m.structural(&r.to));
        if let (Some(&a), Some(&b)) = (pos.get(a), pos.get(b)) {
            if a != b && !adj[a].contains(&b) {
                adj[a].push(b);
            }
        }
    }
    let sccs = cyclic_sccs(&adj);
    for scc in sccs {
        let names: Vec<&str> = scc.iter().map(|&i| ids[i]).collect();
        let msg = format!("dependency cycle: {}", names.join(", "));
        let d = diag_at(ws, Code::L210, idx.elem[ids[scc[0]]], msg);
        out.push(d.with_hint("mark one relation `async: true` if it is an event"));
    }
}

/// Strongly connected components of size > 1, each sorted. Tarjan, started from nodes in index
/// order so the output never depends on hashing. Iterative: a chain of 100k elements would
/// overflow the stack of a recursive walk.
fn cyclic_sccs(adj: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let n = adj.len();
    let mut index: Vec<Option<usize>> = vec![None; n];
    let mut low = vec![0usize; n];
    let mut on = vec![false; n];
    let mut stack = vec![];
    let mut next = 0;
    let mut sccs = vec![];
    // (node, next edge to look at)
    let mut work: Vec<(usize, usize)> = vec![];
    for root in 0..n {
        if index[root].is_some() {
            continue;
        }
        work.push((root, 0));
        while let Some(&mut (v, ref mut ei)) = work.last_mut() {
            if *ei == 0 && index[v].is_none() {
                index[v] = Some(next);
                low[v] = next;
                next += 1;
                stack.push(v);
                on[v] = true;
            }
            if let Some(&w) = adj[v].get(*ei) {
                *ei += 1;
                match index[w] {
                    None => work.push((w, 0)),
                    Some(iw) if on[w] => low[v] = low[v].min(iw),
                    _ => {}
                }
                continue;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if Some(low[v]) == index[v] {
                let mut scc = vec![];
                while let Some(w) = stack.pop() {
                    on[w] = false;
                    scc.push(w);
                    if w == v {
                        break;
                    }
                }
                if scc.len() > 1 {
                    scc.sort_unstable();
                    sccs.push(scc);
                }
            }
        }
    }
    sccs
}

#[cfg(test)]
mod tests {
    use super::cyclic_sccs;

    #[test]
    fn long_chain_does_not_overflow_the_stack() {
        // One frame per link in a recursive walk; the cycle closes only at the very end.
        let n = 200_000;
        let adj: Vec<Vec<usize>> = (0..n).map(|i| vec![(i + 1) % n]).collect();
        let sccs = cyclic_sccs(&adj);
        assert_eq!(sccs.len(), 1);
        assert_eq!(sccs[0].len(), n);
    }

    #[test]
    fn finds_separate_cycles_only() {
        let adj = vec![vec![1], vec![0], vec![3], vec![], vec![4]];
        assert_eq!(cyclic_sccs(&adj), vec![vec![0, 1]]);
    }
}
