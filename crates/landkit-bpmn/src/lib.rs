//! landkit BPMN bridge: binds `process` steps to `.bpmn` files (job types, `landkit:uses`),
//! lists the links of one file and suggests `process` blocks (design D20, D21).

pub mod bind;
pub mod links;
pub mod scan;

use std::collections::{HashMap, HashSet, VecDeque};

use bpmnkit_bpmn::zeebe::get_zeebe_extensions;
use bpmnkit_bpmn::{BpmnFlowElement, BpmnProcess, BpmnProcessContents};
use landkit_core::model::{Kind, Model, Origin, Step};

/// One flow element of a BPMN process, in flow order.
pub(crate) struct Task {
    pub id: String,
    pub name: Option<String>,
    pub ty: &'static str,
    /// Tasks, call activities and sub-processes; only these get an `order`.
    pub activity: bool,
    /// 1-based position among activities; `None` for events and gateways.
    pub order: Option<u32>,
    pub job: Option<String>,
    /// Raw comma-separated values of `zeebe:property landkit:uses`, trimmed.
    pub uses: Vec<String>,
    /// Connector secret names (`{{secrets.NAME}}`, FEEL `secrets.NAME`) in document order.
    pub secrets: Vec<String>,
}

/// Every BPMN read goes through here: credentials are masked (same length, so the XML stays
/// well-formed) before any name, value or id can reach the model, a diagnostic or `links`.
pub(crate) fn parse_masked(
    xml: &str,
) -> Result<bpmnkit_bpmn::BpmnDefinitions, bpmnkit_bpmn::ParseError> {
    bpmnkit_bpmn::parse_bpmn(&landkit_core::secret::redact(xml))
}

/// Appends the secret names `text` references: `{{secrets.NAME}}` templates, and `secrets.NAME`
/// in a FEEL expression (text starting with `=`) outside its string literals. `NAME` is letters,
/// digits and `_` (`-` too inside `{{ }}`, where FEEL subtraction cannot occur). Paths and prose
/// such as `/secrets.json` are neither.
pub(crate) fn secret_refs(text: &str, out: &mut Vec<String>) {
    let feel = text.trim_start().starts_with('=');
    let mut from = 0;
    while let Some(at) = text[from..].find("secrets.") {
        let start = from + at;
        from = start + "secrets.".len();
        let before = &text[..start];
        let templated = before.trim_end().ends_with("{{");
        let take = |dash: bool| -> String {
            text[from..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || (dash && *c == '-'))
                .collect()
        };
        let name = if templated {
            let name = take(true);
            let closed = text[from + name.len()..].trim_start().starts_with("}}");
            if closed {
                name
            } else {
                String::new()
            }
        } else {
            let prev = before.chars().next_back();
            let in_string = before.matches('"').count() % 2 == 1;
            let standalone =
                !prev.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '/'));
            if feel && standalone && !in_string {
                take(false)
            } else {
                String::new()
            }
        };
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
}

fn contents(e: &BpmnFlowElement) -> Option<&BpmnProcessContents> {
    use BpmnFlowElement::*;
    match e {
        SubProcess(s) => Some(&s.contents),
        AdHocSubProcess(s) => Some(&s.contents),
        EventSubProcess(s) => Some(&s.contents),
        Transaction(s) => Some(&s.contents),
        _ => None,
    }
}

fn is_activity(e: &BpmnFlowElement) -> bool {
    use BpmnFlowElement::*;
    matches!(
        e,
        Task(_)
            | ServiceTask(_)
            | ScriptTask(_)
            | UserTask(_)
            | SendTask(_)
            | ReceiveTask(_)
            | BusinessRuleTask(_)
            | ManualTask(_)
            | CallActivity(_)
            | SubProcess(_)
            | AdHocSubProcess(_)
            | EventSubProcess(_)
            | Transaction(_)
    )
}

/// Breadth-first from the start events, ties in document order; a sub-process is followed by its
/// own content; elements no flow reaches come last in document order.
fn walk<'a>(c: &'a BpmnProcessContents, out: &mut Vec<&'a BpmnFlowElement>) {
    let mut next: HashMap<&str, Vec<&str>> = HashMap::new();
    for f in &c.sequence_flows {
        next.entry(f.source_ref.as_str())
            .or_default()
            .push(f.target_ref.as_str());
    }
    let by_id: HashMap<&str, &BpmnFlowElement> = c
        .flow_elements
        .iter()
        .map(|e| (e.base().id.as_str(), e))
        .collect();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut queue: VecDeque<&BpmnFlowElement> = VecDeque::new();
    for e in &c.flow_elements {
        if matches!(e, BpmnFlowElement::StartEvent(_)) && seen.insert(e.base().id.as_str()) {
            queue.push_back(e);
        }
    }
    loop {
        while let Some(e) = queue.pop_front() {
            out.push(e);
            if let Some(sub) = contents(e) {
                walk(sub, out);
            }
            for t in next.get(e.base().id.as_str()).into_iter().flatten() {
                if let Some(t) = by_id.get(t) {
                    if seen.insert(t.base().id.as_str()) {
                        queue.push_back(t);
                    }
                }
            }
        }
        // An element no flow reaches: place it and let its successors follow.
        match c
            .flow_elements
            .iter()
            .find(|e| !seen.contains(e.base().id.as_str()))
        {
            Some(e) => {
                seen.insert(e.base().id.as_str());
                queue.push_back(e);
            }
            None => break,
        }
    }
}

pub(crate) fn tasks(p: &BpmnProcess) -> Vec<Task> {
    let mut flat = vec![];
    walk(&p.contents, &mut flat);
    let mut n = 0;
    flat.into_iter()
        .map(|e| {
            let base = e.base();
            let ext = get_zeebe_extensions(&base.extension_elements);
            let activity = is_activity(e);
            let order = activity.then(|| {
                n += 1;
                n
            });
            let uses = ext
                .properties
                .iter()
                .flat_map(|p| &p.properties)
                .filter(|p| p.name == "landkit:uses")
                .flat_map(|p| p.value.split(','))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let mut secrets = vec![];
            let io = ext
                .io_mapping
                .iter()
                .flat_map(|m| m.inputs.iter().chain(&m.outputs));
            for x in io {
                secret_refs(&x.source, &mut secrets);
            }
            for h in ext.task_headers.iter().flat_map(|h| &h.headers) {
                secret_refs(&h.value, &mut secrets);
            }
            for p in ext.properties.iter().flat_map(|p| &p.properties) {
                secret_refs(&p.value, &mut secrets);
            }
            Task {
                id: base.id.clone(),
                name: base.name.clone(),
                ty: e.type_name(),
                activity,
                order,
                job: ext.task_definition.map(|t| t.type_),
                uses,
                secrets,
            }
        })
        .collect()
}

/// Job type to the elements declaring it (document order).
pub(crate) fn job_map(m: &Model) -> HashMap<String, Vec<String>> {
    let mut jobs: HashMap<String, Vec<String>> = HashMap::new();
    for (fqn, e) in &m.elements {
        for j in &e.job {
            let list = jobs.entry(j.clone()).or_default();
            if !list.contains(fqn) {
                list.push(fqn.clone());
            }
        }
    }
    jobs
}

/// An element FQN, or a dotted suffix naming exactly one element.
pub(crate) fn resolve_target(m: &Model, raw: &str) -> Option<String> {
    if m.elements.contains_key(raw) {
        return Some(raw.to_string());
    }
    let suffix = format!(".{raw}");
    let mut hits = m.elements.keys().filter(|k| k.ends_with(&suffix));
    let first = hits.next()?;
    hits.next().is_none().then(|| first.clone())
}

/// The secret a connector secret name refers to: `env` equal to `name`, else an id equal to it
/// ignoring case and `_`/`-` (`SLACK_TOKEN` ~ `slack-token`); the first in model order.
pub(crate) fn resolve_secret(m: &Model, name: &str) -> Option<String> {
    let secrets = || m.elements.iter().filter(|(_, e)| e.kind == Kind::Secret);
    let norm = |s: &str| s.to_ascii_lowercase().replace('-', "_");
    secrets()
        .find(|(_, e)| e.env.as_deref() == Some(name))
        .or_else(|| secrets().find(|(f, _)| norm(f.rsplit('.').next().unwrap_or(f)) == norm(name)))
        .map(|(f, _)| f.clone())
}

pub(crate) struct Linked {
    pub uses: Vec<String>,
    pub origin: Option<Origin>,
    /// `landkit:uses` values that name no element.
    pub bad: Vec<String>,
    /// Connector secret names that match no `secret`.
    pub bad_secrets: Vec<String>,
    /// Written step targets and resolved `landkit:uses` disagree.
    pub differ: bool,
}

/// Merges the three sources: `.land` step (origin `land`), job type (`job`), `landkit:uses` (`bpmn`).
/// A job type declared by two elements binds nothing (reported as L406).
pub(crate) fn link(
    m: &Model,
    jobs: &HashMap<String, Vec<String>>,
    t: &Task,
    declared: Option<&Step>,
) -> Linked {
    let land: Vec<String> = declared.map(|s| s.uses.clone()).unwrap_or_default();
    let job: Vec<String> = t
        .job
        .as_ref()
        .and_then(|j| jobs.get(j))
        .filter(|l| l.len() == 1)
        .cloned()
        .unwrap_or_default();
    let mut bpmn = vec![];
    let mut bad = vec![];
    for raw in &t.uses {
        match resolve_target(m, raw) {
            Some(f) => {
                if !bpmn.contains(&f) {
                    bpmn.push(f);
                }
            }
            None => bad.push(raw.clone()),
        }
    }
    let mut secret = vec![];
    let mut bad_secrets = vec![];
    for name in &t.secrets {
        match resolve_secret(m, name) {
            Some(f) => {
                if !secret.contains(&f) {
                    secret.push(f);
                }
            }
            None => bad_secrets.push(name.clone()),
        }
    }
    let differ = !land.is_empty()
        && !bpmn.is_empty()
        && (land.iter().any(|l| !bpmn.contains(l)) || bpmn.iter().any(|b| !land.contains(b)));
    let origin = if declared.is_some() {
        Some(Origin::Land)
    } else if !job.is_empty() {
        Some(Origin::Job)
    } else if !bpmn.is_empty() || !secret.is_empty() {
        Some(Origin::Bpmn)
    } else {
        None
    };
    let mut uses = land;
    for x in job.into_iter().chain(bpmn).chain(secret) {
        if !uses.contains(&x) {
            uses.push(x);
        }
    }
    Linked {
        uses,
        origin,
        bad,
        bad_secrets,
        differ,
    }
}

#[cfg(test)]
mod tests {
    use super::secret_refs;

    #[test]
    fn secret_refs_in_templates_and_feel() {
        let mut out = vec![];
        secret_refs("{{secrets.MY-KEY}} and", &mut out);
        secret_refs("= secrets.TOKEN_2 + x", &mut out);
        secret_refs(
            "mysecrets.NOPE vars.secrets.NO {{ secrets.MY-KEY }}",
            &mut out,
        );
        assert_eq!(out, ["MY-KEY", "TOKEN_2"]);
        let mut feel = vec![];
        secret_refs("=secrets.A-1", &mut feel);
        assert_eq!(feel, ["A"]);
    }

    #[test]
    fn paths_prose_and_feel_strings_are_not_refs() {
        let mut out = vec![];
        for text in [
            "https://cfg.example/secrets.json",
            "see secrets.json for keys",
            "=\"/etc/secrets.conf\"",
            "= concat(\"a secrets.B\", x)",
        ] {
            secret_refs(text, &mut out);
        }
        assert!(out.is_empty(), "{out:?}");
    }
}
