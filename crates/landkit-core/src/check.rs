//! Checks and the diagnostics report (S2): L210, L3xx and the selector checks of views (L501,
//! L502 and the L201/L111 of selector items). Reference and declaration checks run during
//! resolution (`resolve`), where the spans are at hand.

use std::collections::{HashMap, HashSet};

use crate::diag::{Code, Diagnostic, Report, Severity};
use crate::model::{Kind, Model, Status};
use crate::resolve::Index;
use crate::select::select;
use crate::source::{Span, Workspace};

/// The `check` report; `strict` (CLI flag or `landscape { strict: true }`) makes `L101` an
/// error, `L405` a warning, and fails on warnings.
pub fn report(model: &Model, strict: bool) -> Report {
    let mut diags = model.diagnostics.clone();
    if strict {
        for d in diags.iter_mut() {
            match d.code {
                Code::L101 => d.severity = Severity::Error,
                // The CLI flag reaches here too, not only `landscape { strict: true }`, which
                // the BPMN binder already applied.
                Code::L405 => d.severity = Severity::Warning,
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

    // L303 (features are offers of their parent, never reported).
    let related = related(m);
    for (f, e) in &m.elements {
        if e.kind != Kind::Feature && !related.contains(f.as_str()) {
            out.push(at(
                Code::L303,
                idx.elem[f],
                format!("`{f}` has no relations"),
            ));
        }
    }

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
        }));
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
    // Tarjan, started from nodes in model order, so the output never depends on hashing.
    struct T<'g> {
        adj: &'g [Vec<usize>],
        index: Vec<Option<usize>>,
        low: Vec<usize>,
        on: Vec<bool>,
        stack: Vec<usize>,
        next: usize,
        sccs: Vec<Vec<usize>>,
    }
    impl T<'_> {
        fn visit(&mut self, v: usize) {
            self.index[v] = Some(self.next);
            self.low[v] = self.next;
            self.next += 1;
            self.stack.push(v);
            self.on[v] = true;
            for i in 0..self.adj[v].len() {
                let w = self.adj[v][i];
                match self.index[w] {
                    None => {
                        self.visit(w);
                        self.low[v] = self.low[v].min(self.low[w]);
                    }
                    Some(iw) if self.on[w] => self.low[v] = self.low[v].min(iw),
                    _ => {}
                }
            }
            if Some(self.low[v]) == self.index[v] {
                let mut scc = vec![];
                while let Some(w) = self.stack.pop() {
                    self.on[w] = false;
                    scc.push(w);
                    if w == v {
                        break;
                    }
                }
                if scc.len() > 1 {
                    scc.sort_unstable();
                    self.sccs.push(scc);
                }
            }
        }
    }
    let n = ids.len();
    let mut t = T {
        adj: &adj,
        index: vec![None; n],
        low: vec![0; n],
        on: vec![false; n],
        stack: vec![],
        next: 0,
        sccs: vec![],
    };
    for v in 0..n {
        if t.index[v].is_none() {
            t.visit(v);
        }
    }
    for scc in t.sccs {
        let names: Vec<&str> = scc.iter().map(|&i| ids[i]).collect();
        let msg = format!("dependency cycle: {}", names.join(", "));
        let d = diag_at(ws, Code::L210, idx.elem[ids[scc[0]]], msg);
        out.push(d.with_hint("mark one relation `async: true` if it is an event"));
    }
}
