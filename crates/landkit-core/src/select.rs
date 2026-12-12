//! Selectors (S2): the item lists of views, `find` and lenses (design §2.3).
//!
//! An item is a path, `path.*` (children), `path.**` (descendants) or `key=value` with keys
//! `kind tag owner status process external`. Items are a union; the result is in model order.

use std::collections::HashSet;

use crate::diag::{Code, Diagnostic};
use crate::model::{Kind, Model, Status};
use crate::resolve::nearest;

pub const KEYS: [&str; 7] = [
    "kind", "tag", "owner", "status", "process", "external", "tech",
];

/// FQNs matched by any item, in model order. The first bad item is the error; its diagnostic
/// has no position (the caller knows where the item was written).
// The error type is the plan's contract (§2.4); a diagnostic is rare and short-lived.
#[allow(clippy::result_large_err)]
pub fn select(model: &Model, items: &[String]) -> Result<Vec<String>, Diagnostic> {
    let mut hit: HashSet<&str> = HashSet::new();
    for item in items {
        for (f, _) in model
            .elements
            .iter()
            .filter(|(f, e)| matches(model, f, e, item))
        {
            hit.insert(f);
        }
        check(model, item)?;
    }
    Ok(model
        .elements
        .keys()
        .filter(|f| hit.contains(f.as_str()))
        .cloned()
        .collect())
}

fn err(code: Code, msg: String) -> Diagnostic {
    Diagnostic::new(code, "", (0, 0), (0, 0), msg)
}

fn status(s: &str) -> Option<Status> {
    serde_json::from_value(serde_json::Value::from(s)).ok()
}

#[allow(clippy::result_large_err)]
fn check(model: &Model, item: &str) -> Result<(), Diagnostic> {
    if let Some((key, val)) = item.split_once('=') {
        let (key, val) = (key.trim(), val.trim());
        let ok = match key {
            "kind" => Kind::parse(val).is_some(),
            "status" => status(val).is_some(),
            "external" => matches!(val, "true" | "false"),
            "process" => {
                if !model.processes.contains_key(val) {
                    return Err(err(Code::L201, format!("unknown process `{val}`")));
                }
                true
            }
            "tag" | "owner" | "tech" => true,
            _ => {
                let mut d = err(Code::L502, format!("unknown selector key `{key}`"));
                d.hint = Some(match nearest(key, KEYS.iter().copied()) {
                    Some(n) => format!("did you mean `{n}`?"),
                    None => format!("keys: {}", KEYS.join(", ")),
                });
                return Err(d);
            }
        };
        if !ok {
            return Err(err(Code::L111, format!("bad value `{val}` for `{key}`")));
        }
        return Ok(());
    }
    // One suffix only: `a.*.*` matches nothing, so it must name an unknown element, not pass.
    let path = item
        .strip_suffix(".**")
        .or_else(|| item.strip_suffix(".*"))
        .unwrap_or(item);
    if model.elements.contains_key(path) {
        return Ok(());
    }
    let mut d = err(Code::L201, format!("unknown element `{path}`"));
    if let Some(n) = nearest(path, model.elements.keys().map(String::as_str)) {
        d.hint = Some(format!("did you mean `{n}`?"));
    }
    Err(d)
}

fn matches(model: &Model, fqn: &str, e: &crate::model::Element, item: &str) -> bool {
    if let Some((key, val)) = item.split_once('=') {
        let val = val.trim();
        return match key.trim() {
            "kind" => e.kind.as_str() == val,
            "tag" => e.tags.iter().any(|t| t == val),
            "owner" => e.owner.as_deref() == Some(val),
            "tech" => e.tech.as_deref() == Some(val),
            "status" => status(val) == Some(e.status),
            "external" => e.external.to_string() == val,
            "process" => model
                .processes
                .get(val)
                .is_some_and(|p| p.steps.iter().any(|s| s.uses.iter().any(|u| u == fqn))),
            _ => false,
        };
    }
    if let Some(p) = item.strip_suffix(".**") {
        fqn.len() > p.len() + 1 && fqn.starts_with(p) && fqn.as_bytes()[p.len()] == b'.'
    } else if let Some(p) = item.strip_suffix(".*") {
        e.parent.as_deref() == Some(p)
    } else {
        fqn == item
    }
}
