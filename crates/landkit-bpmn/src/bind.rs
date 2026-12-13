//! Binds process steps to BPMN files; fills steps, derived relations and L401–L408 (S6).

use std::collections::HashSet;

use bpmnkit_bpmn::BpmnProcess;
use landkit_core::diag::sort_diagnostics;
use landkit_core::model::{relation_id, Model, Origin, Relation, Step};
use landkit_core::resolve::Analysis;
use landkit_core::{Code, Diagnostic, Severity, SourceFile, Workspace};

use crate::{job_map, link, tasks, Task};

type Pos = ((u32, u32), (u32, u32));

/// Where diagnostics land in the `.land` text: lines are found by text, since the model keeps
/// only `(file, line)`.
struct Lines<'a> {
    file: &'a SourceFile,
}

impl Lines<'_> {
    fn line(&self, n: u32) -> &str {
        self.file.text.lines().nth(n as usize - 1).unwrap_or("")
    }

    /// The first non-blank part of line `n`.
    fn whole(&self, n: u32) -> Pos {
        let l = self.line(n);
        let lead = l.chars().take_while(|c| c.is_whitespace()).count() as u32;
        let len = l.trim_end().chars().count() as u32;
        ((n, lead + 1), (n, len.max(lead) + 1))
    }

    /// `needle` in the first line from `from` on that starts with `prefix` (after blanks) and
    /// holds it; falls back to the process line.
    fn find(&self, from: u32, prefix: &str, needle: &str) -> Pos {
        for n in from..=from + 200 {
            if n as usize > self.file.text.lines().count() {
                break;
            }
            let l = self.line(n);
            if n > from && l.trim_start().starts_with("process ") {
                break;
            }
            if l.trim_start().starts_with(prefix) {
                if let Some(at) = l.find(needle) {
                    let col = l[..at].chars().count() as u32 + 1;
                    return ((n, col), (n, col + needle.chars().count() as u32));
                }
            }
        }
        self.whole(from)
    }

    /// The value of `bpmn:` in the block starting at `from`.
    fn bpmn(&self, from: u32) -> Pos {
        for n in from..=from + 200 {
            if n as usize > self.file.text.lines().count() {
                break;
            }
            let l = self.line(n);
            if n > from && l.trim_start().starts_with("process ") {
                break;
            }
            if let Some(rest) = l.trim_start().strip_prefix("bpmn:") {
                let at = l.len() - l.trim_start().len() + "bpmn:".len();
                let gap = rest.len() - rest.trim_start().len();
                let col = l[..at + gap].chars().count() as u32 + 1;
                let len = rest.trim().chars().count() as u32;
                return ((n, col), (n, col + len));
            }
        }
        self.whole(from)
    }
}

/// 1-based line and column (in chars) of byte offset `at`.
fn line_col(text: &str, at: usize) -> (u32, u32) {
    let head = &text[..at];
    let line_start = head.rfind('\n').map_or(0, |i| i + 1);
    (
        head.matches('\n').count() as u32 + 1,
        head[line_start..].chars().count() as u32 + 1,
    )
}

fn diag(file: &str, code: Code, p: Pos, msg: String) -> Diagnostic {
    Diagnostic::new(code, file, p.0, p.1, msg)
}

/// A step id that looks like a task the author renamed or mistyped: tokens (camel and snake case,
/// without `task`/`step` noise) share a prefix, and exactly one task qualifies.
fn rename_hint<'t>(step: &str, free: &[&'t Task]) -> Option<&'t Task> {
    fn tokens(s: &str) -> Vec<String> {
        let mut out = vec![];
        let mut cur = String::new();
        let mut prev_lower = false;
        for c in s.chars() {
            let boundary = !c.is_alphanumeric() || (c.is_uppercase() && prev_lower);
            if boundary && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            if c.is_alphanumeric() {
                cur.extend(c.to_lowercase());
            }
            prev_lower = c.is_lowercase();
        }
        if !cur.is_empty() {
            out.push(cur);
        }
        out.retain(|t| t.len() >= 3 && !matches!(t.as_str(), "task" | "step" | "activity"));
        out
    }
    let want = tokens(step);
    let mut hits = free.iter().filter(|t| {
        let have: Vec<String> = tokens(&t.id)
            .into_iter()
            .chain(t.name.iter().flat_map(|n| tokens(n)))
            .collect();
        want.iter().any(|w| {
            have.iter()
                .any(|h| w.starts_with(h.as_str()) || h.starts_with(w.as_str()))
        })
    });
    let first = hits.next()?;
    hits.next().is_none().then_some(*first)
}

/// Reads each process's `.bpmn` through `read` (workspace-relative path, `None` when unreadable)
/// and fills `Step::{name, type, order, uses, origin}` in flow order, `BpmnRef::found`, one
/// derived relation per process step target and L401–L407. Calling it again recomputes the same
/// result.
pub fn bind(a: &mut Analysis, ws: &Workspace, read: &dyn Fn(&str) -> Option<String>) {
    let m = &mut a.model;
    m.diagnostics
        .retain(|d| !format!("{:?}", d.code).starts_with("L4"));
    m.relations.retain(|r| r.derived.is_none());
    let strict = m.landscape.strict;
    let mut diags: Vec<Diagnostic> = vec![];
    let jobs = job_map(m);

    // L406: one job type, two elements.
    let mut types: Vec<&String> = jobs.keys().collect();
    types.sort();
    for ty in types {
        let owners = &jobs[ty];
        if owners.len() < 2 {
            continue;
        }
        let (file, line) = m.elements[&owners[1]].src.clone();
        if let Some(f) = ws.files.iter().find(|f| f.path == file) {
            diags.push(diag(
                &file,
                Code::L406,
                Lines { file: f }.whole(line),
                format!(
                    "job type `{ty}` is bound by `{}` and `{}`: neither is linked",
                    owners[0], owners[1]
                ),
            ));
        }
    }

    let mut fresh: Option<Analysis> = None;
    let ids: Vec<String> = m.processes.keys().cloned().collect();
    for pid in ids {
        let (file, line, bpmn) = {
            let p = &m.processes[&pid];
            (p.src.0.clone(), p.src.1, p.bpmn.clone())
        };
        let Some(bpmn) = bpmn else { continue };
        let Some(sf) = ws.files.iter().find(|f| f.path == file) else {
            continue;
        };
        let at = Lines { file: sf };
        let here = at.bpmn(line);

        let p = m.processes.get_mut(&pid).unwrap();
        // A bound step's `uses` holds the merge of `.land`, job and `landkit:uses` targets, so
        // after an earlier bind it can no longer tell which targets `.land` wrote: take the
        // declared steps from a fresh analysis, or removed targets would stay and L407 never refire.
        if bpmn.found {
            let fresh = fresh.get_or_insert_with(|| landkit_core::resolve::analyze(ws));
            p.steps = fresh
                .model
                .processes
                .get(&pid)
                .map(|q| q.steps.clone())
                .unwrap_or_default();
        }
        // Only the steps written in `.land`; a rebind recomputes the rest.
        p.steps.retain(|s| s.origin == Origin::Land);
        if let Some(b) = p.bpmn.as_mut() {
            b.found = false;
        }
        let Some(xml) = read(&bpmn.file) else {
            diags.push(diag(
                &file,
                Code::L401,
                here,
                format!(
                    "`{}` is not readable; declared steps are kept unchecked",
                    bpmn.file
                ),
            ));
            continue;
        };
        // Hits in the decoded names and values are reported where the XML spells them.
        for (start, end) in landkit_core::secret::credential_ranges(&xml) {
            diags.push(
                Diagnostic::new(
                    Code::L306,
                    &bpmn.file,
                    line_col(&xml, start),
                    line_col(&xml, end),
                    "this looks like a credential; it is masked in every output".to_string(),
                )
                .with_hint(
                    "remove it from the BPMN; reference it as `{{secrets.NAME}}` and describe \
                     it with a `secret` element",
                ),
            );
        }
        let def = match crate::parse_masked(&xml) {
            Ok(def) => def,
            Err(e) => {
                diags.push(diag(
                    &file,
                    Code::L401,
                    here,
                    format!("`{}` does not parse: {e}", bpmn.file),
                ));
                continue;
            }
        };
        let Some(proc): Option<&BpmnProcess> =
            def.processes.iter().find(|x| x.id == bpmn.process_id)
        else {
            let have: Vec<&str> = def.processes.iter().map(|x| x.id.as_str()).collect();
            diags.push(
                diag(
                    &file,
                    Code::L402,
                    here,
                    format!("process `{}` is not in `{}`", bpmn.process_id, bpmn.file),
                )
                .with_hint(format!("the file has: {}", have.join(", "))),
            );
            continue;
        };
        p.bpmn.as_mut().unwrap().found = true;

        let all = tasks(proc);
        let declared = std::mem::take(&mut p.steps);
        let known: HashSet<&str> = all.iter().map(|t| t.id.as_str()).collect();
        let free: Vec<&Task> = all
            .iter()
            .filter(|t| t.activity && !declared.iter().any(|s| s.element == t.id))
            .collect();

        let mut steps: Vec<Step> = vec![];
        for t in &all {
            let decl = declared.iter().find(|s| s.element == t.id);
            let l = link(m, &jobs, t, decl);
            let step_at = |a: &Lines| a.find(line, "step ", &t.id);
            for raw in &l.bad {
                diags.push(diag(
                    &file,
                    Code::L404,
                    here,
                    format!("`landkit:uses` on `{}` names no element: `{raw}`", t.id),
                ));
            }
            for raw in &l.bad_secrets {
                diags.push(
                    diag(
                        &file,
                        Code::L408,
                        here,
                        format!(
                            "connector secret `{raw}` on `{}` matches no `secret` (by `env` or id)",
                            t.id
                        ),
                    )
                    .with_hint(format!(
                        "declare `secret <id> \"…\" {{ env: {raw}, in: <store> }}` in the system that runs it"
                    )),
                );
            }
            if l.differ {
                let pos = if decl.is_some() { step_at(&at) } else { here };
                diags.push(diag(
                    &file,
                    Code::L407,
                    pos,
                    format!(
                        "step `{}`: `.land` targets and `landkit:uses` in the BPMN differ; both are kept",
                        t.id
                    ),
                ));
            }
            let conflict = t
                .job
                .as_ref()
                .is_some_and(|j| jobs.get(j).is_some_and(|o| o.len() > 1));
            if t.ty == "serviceTask"
                && l.uses.is_empty()
                && !conflict
                && l.bad.is_empty()
                && l.bad_secrets.is_empty()
            {
                let mut x = diag(
                    &file,
                    Code::L405,
                    here,
                    format!("service task `{}` has no link to an element", t.id),
                );
                x = x.with_hint(format!(
                    "add `step {} -> <target>` or `job: <type>` on the element",
                    t.id
                ));
                if strict {
                    x.severity = Severity::Warning;
                }
                diags.push(x);
            }
            let Some(origin) = l.origin else { continue };
            steps.push(Step {
                element: t.id.clone(),
                name: t.name.clone(),
                r#type: Some(t.ty.to_string()),
                order: t.order,
                uses: l.uses,
                note: decl.and_then(|s| s.note.clone()),
                origin,
            });
        }
        // Declared steps the file does not know: kept at the end, reported.
        for s in declared
            .iter()
            .filter(|s| !known.contains(s.element.as_str()))
        {
            let pos = at.find(line, "step ", &s.element);
            let mut x = diag(
                &file,
                Code::L403,
                pos,
                format!(
                    "step `{}` is not an element of `{}`",
                    s.element, bpmn.process_id
                ),
            );
            if let Some(t) = rename_hint(&s.element, &free) {
                x = x
                    .with_hint(format!(
                        "did you mean `{}`{}?",
                        t.id,
                        t.name
                            .as_ref()
                            .map(|n| format!(" (\"{n}\")"))
                            .unwrap_or_default()
                    ))
                    .with_fix(t.id.clone());
            }
            diags.push(x);
            steps.push(s.clone());
        }
        m.processes.get_mut(&pid).unwrap().steps = steps;
    }
    derive(m);
    // An earlier bind dropped L303 for elements its bindings reached; they may be unrelated
    // again, so take the unbound L303s back before filtering them anew.
    if let Some(f) = &fresh {
        for d in f.model.diagnostics.iter().filter(|d| d.code == Code::L303) {
            if !m.diagnostics.contains(d) {
                m.diagnostics.push(d.clone());
            }
        }
    }
    // L303 ran before the bindings: an element only a job/uses binding reaches is related now.
    let related: std::collections::HashSet<String> = landkit_core::check::related(m)
        .into_iter()
        .map(str::to_string)
        .collect();
    m.diagnostics.retain(|d| {
        d.code != Code::L303
            || !d
                .message
                .split('`')
                .nth(1)
                .is_some_and(|id| related.contains(id))
    });
    // Process views list what their steps touch, and the steps just changed.
    let views: Vec<String> = m.views.keys().cloned().collect();
    for id in views {
        let els = landkit_core::views::visible(m, &id);
        m.views[&id].elements = els;
    }
    m.diagnostics.extend(diags);
    sort_diagnostics(&mut m.diagnostics);
}

/// One relation per distinct process step target, in process and step order.
fn derive(m: &mut Model) {
    let mut add = vec![];
    for (pid, p) in &m.processes {
        let from = format!("process:{pid}");
        let mut seen = HashSet::new();
        for t in p.steps.iter().flat_map(|s| &s.uses) {
            if seen.insert(t.clone()) {
                add.push(Relation {
                    id: relation_id(&from, t, None),
                    from: from.clone(),
                    to: t.clone(),
                    label: None,
                    is_async: false,
                    tech: None,
                    tags: vec![],
                    desc: None,
                    derived: Some(pid.clone()),
                    src: p.src.clone(),
                });
            }
        }
    }
    m.relations.extend(add);
}
