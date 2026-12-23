//! The `.../search` endpoints and process-definition reads (C8 REST v2), answered from memory:
//! every route builds all its items, then one generic pass filters, sorts and pages them as JSON.

use std::cmp::Ordering;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bpmnkit_c8_types::key;
use bpmnkit_c8_types::search::{
    ElementInstanceResult, IncidentResult, JobResult, ProcessDefinitionResult,
    ProcessInstanceResult, SearchPageResult, SearchQuery, SearchResult, VariableResult,
};
use serde::Serialize;
use serde_json::Value;

use super::util::{bad_request, body, iso, not_found, Res, TENANT};
use crate::api::Process;
use crate::engine::Engine;

const DEFAULT_LIMIT: i64 = 100;
const MAX_LIMIT: i64 = 10_000;

// --- generic filter / sort / page -------------------------------------------------------------

enum Cond {
    Eq(Value),
    Neq(Value),
    In(Vec<Value>),
    Exists(bool),
    Like(String),
    Cmp(Ordering, bool, Value),
}

fn scalar_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Keys are strings on the wire but numbers in a hand-written filter, so scalars compare by
/// their text when they are not equal as JSON.
fn loose_eq(a: &Value, b: &Value) -> bool {
    a == b
        || match (scalar_str(a), scalar_str(b)) {
            (Some(x), Some(y)) => x == y,
            _ => false,
        }
}

fn as_int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// Numbers (and numeric strings, i.e. keys) numerically, everything else by text.
fn ord(a: &Value, b: &Value) -> Ordering {
    if let (Some(x), Some(y)) = (as_int(a), as_int(b)) {
        return x.cmp(&y);
    }
    if let (Value::Number(x), Value::Number(y)) = (a, b) {
        return x
            .as_f64()
            .partial_cmp(&y.as_f64())
            .unwrap_or(Ordering::Equal);
    }
    scalar_str(a).cmp(&scalar_str(b))
}

/// `*` matches any run, `?` one character. On a mismatch only the last `*` takes one more
/// character: trying the earlier ones again too would be exponential in their number.
fn like(pat: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        match pat.get(p) {
            Some('*') => {
                p += 1;
                star = Some((p, t));
            }
            Some(c) if *c == '?' || *c == text[t] => {
                p += 1;
                t += 1;
            }
            _ => {
                let Some((after, from)) = star else {
                    return false;
                };
                star = Some((after, from + 1));
                (p, t) = (after, from + 1);
            }
        }
    }
    pat[p..].iter().all(|c| *c == '*')
}

fn parse_conds(field: &str, f: &Value) -> Res<Vec<Cond>> {
    match f {
        Value::Object(ops) => ops
            .iter()
            .map(|(op, v)| {
                let bad = |what: &str| bad_request(format!("filter {field}: {op} expects {what}"));
                Ok(match op.as_str() {
                    "$eq" => Cond::Eq(v.clone()),
                    "$neq" => Cond::Neq(v.clone()),
                    "$in" => Cond::In(v.as_array().ok_or_else(|| bad("an array"))?.clone()),
                    "$exists" => Cond::Exists(v.as_bool().ok_or_else(|| bad("a boolean"))?),
                    "$like" => Cond::Like(v.as_str().ok_or_else(|| bad("a string"))?.to_owned()),
                    "$gt" => Cond::Cmp(Ordering::Greater, false, v.clone()),
                    "$gte" => Cond::Cmp(Ordering::Greater, true, v.clone()),
                    "$lt" => Cond::Cmp(Ordering::Less, false, v.clone()),
                    "$lte" => Cond::Cmp(Ordering::Less, true, v.clone()),
                    other => {
                        return Err(bad_request(format!(
                            "filter {field}: unknown operator {other:?}"
                        )))
                    }
                })
            })
            .collect(),
        Value::Array(_) => Err(bad_request(format!(
            "filter {field}: use {{\"$in\": [...]}} for several values"
        ))),
        v => Ok(vec![Cond::Eq(v.clone())]),
    }
}

fn cond_holds(c: &Cond, v: Option<&Value>) -> bool {
    if let Cond::Exists(want) = c {
        return *want == v.is_some_and(|v| !v.is_null());
    }
    // A field the item does not have matches nothing.
    let Some(v) = v else { return false };
    match c {
        Cond::Eq(x) => loose_eq(v, x),
        Cond::Neq(x) => !loose_eq(v, x),
        Cond::In(xs) => xs.iter().any(|x| loose_eq(v, x)),
        Cond::Like(p) => scalar_str(v).is_some_and(|s| {
            like(
                &p.chars().collect::<Vec<_>>(),
                &s.chars().collect::<Vec<_>>(),
            )
        }),
        Cond::Cmp(dir, or_eq, x) => {
            let o = ord(v, x);
            o == *dir || (*or_eq && o == Ordering::Equal)
        }
        Cond::Exists(_) => true,
    }
}

fn cursor(s: &str, what: &str) -> Res<usize> {
    s.parse()
        .map_err(|_| bad_request(format!("invalid {what} cursor {s:?}")))
}

/// Filters, sorts and pages `items`; `default_sort` is the key field.
fn apply(mut items: Vec<Value>, q: SearchQuery, default_sort: &str) -> Res<SearchResult<Value>> {
    let mut filter = Vec::new();
    for (field, f) in q.filter.iter().flatten() {
        filter.push((field.as_str(), parse_conds(field, f)?));
    }
    items.retain(|it| {
        filter
            .iter()
            .all(|(f, cs)| cs.iter().all(|c| cond_holds(c, it.get(*f))))
    });

    let sorts: Vec<(String, bool)> = match q.sort.as_deref() {
        Some(s) if !s.is_empty() => s
            .iter()
            .map(
                |s| match s.order.as_deref().map(str::to_ascii_uppercase).as_deref() {
                    None | Some("ASC") => Ok((s.field.clone(), false)),
                    Some("DESC") => Ok((s.field.clone(), true)),
                    Some(o) => Err(bad_request(format!("unknown sort order {o:?}"))),
                },
            )
            .collect::<Res<_>>()?,
        _ => vec![(default_sort.to_owned(), false)],
    };
    items.sort_by(|a, b| {
        for (field, desc) in &sorts {
            let o = match (a.get(field), b.get(field)) {
                (Some(x), Some(y)) => ord(x, y),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            };
            let o = if *desc { o.reverse() } else { o };
            if o != Ordering::Equal {
                return o;
            }
        }
        Ordering::Equal
    });

    let total = items.len();
    let page = q.page.unwrap_or_default();
    let limit = page.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT) as usize;
    let (start, end) = if let Some(b) = &page.before {
        let end = cursor(b, "before")?.min(total);
        (end.saturating_sub(limit), end)
    } else {
        let start = match &page.after {
            Some(a) => cursor(a, "after")?,
            None => page.from.unwrap_or(0).max(0) as usize,
        }
        .min(total);
        (start, (start + limit).min(total))
    };
    let items: Vec<Value> = items.drain(start..end).collect();
    Ok(SearchResult {
        page: SearchPageResult {
            total_items: total as i64,
            start_cursor: (!items.is_empty()).then(|| start.to_string()),
            end_cursor: (!items.is_empty()).then(|| end.to_string()),
        },
        items,
    })
}

fn run(items: Vec<Value>, b: &Bytes, default_sort: &str) -> Res<Json<SearchResult<Value>>> {
    Ok(Json(apply(items, body(b)?, default_sort)?))
}

fn val<T: Serialize>(t: T) -> Value {
    serde_json::to_value(t).unwrap_or(Value::Null)
}

// --- routes -----------------------------------------------------------------------------------

fn definition<P: Process>(e: &Engine<P>) -> ProcessDefinitionResult {
    ProcessDefinitionResult {
        process_definition_key: e.definition_key().to_string(),
        process_definition_id: P::ID.to_owned(),
        name: Some(e.process_name().to_owned()),
        version: 1,
        resource_name: "process.bpmn".to_owned(),
        tenant_id: TENANT.to_owned(),
        version_tag: Some(e.definition_hash().to_owned()),
    }
}

pub(super) async fn definitions<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    b: Bytes,
) -> Res<Json<SearchResult<Value>>> {
    run(vec![val(definition(&e))], &b, "processDefinitionKey")
}

fn known_definition<P: Process>(e: &Engine<P>, key: &str) -> Res<()> {
    if key == e.definition_key().to_string() {
        Ok(())
    } else {
        Err(not_found(format!("process definition {key} not found")))
    }
}

pub(super) async fn definition_get<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    Path(key): Path<String>,
) -> Res<Json<ProcessDefinitionResult>> {
    known_definition(&e, &key)?;
    Ok(Json(definition(&e)))
}

pub(super) async fn definition_xml<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    Path(key): Path<String>,
) -> Res<Response> {
    known_definition(&e, &key)?;
    let xml = e
        .bpmn_xml()
        .ok_or_else(|| not_found("this app was compiled without its BPMN document; recompile"))?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/xml; charset=utf-8")],
        xml,
    )
        .into_response())
}

pub(super) async fn instances<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    b: Bytes,
) -> Res<Json<SearchResult<Value>>> {
    let items = e
        .views()
        .into_iter()
        .map(|(k, v)| {
            val(ProcessInstanceResult {
                process_instance_key: k.to_string(),
                process_definition_key: e.definition_key().to_string(),
                process_definition_id: P::ID.to_owned(),
                process_definition_name: e.process_name().to_owned(),
                process_definition_version: 1,
                state: v.state.as_str().to_owned(),
                start_date: iso(v.start_ms),
                end_date: v.end_ms.map(iso),
                has_incident: v.incident.is_some(),
                tenant_id: TENANT.to_owned(),
            })
        })
        .collect();
    run(items, &b, "processInstanceKey")
}

pub(super) async fn elements<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    b: Bytes,
) -> Res<Json<SearchResult<Value>>> {
    let items = e
        .elements()
        .into_iter()
        .map(|r| {
            let is_process = r.key == r.instance;
            let ty = if is_process {
                "PROCESS"
            } else {
                e.element_type(r.element_id)
            };
            let name = if is_process {
                Some(e.process_name())
            } else {
                e.element_name(r.element_id)
            };
            val(ElementInstanceResult {
                element_instance_key: r.key.to_string(),
                process_instance_key: r.instance.to_string(),
                process_definition_key: e.definition_key().to_string(),
                process_definition_id: P::ID.to_owned(),
                element_id: r.element_id.to_owned(),
                element_name: name.map(str::to_owned),
                type_: ty.to_owned(),
                element_type: ty.to_owned(),
                state: r.state.as_str().to_owned(),
                start_date: iso(r.start_ms),
                end_date: r.end_ms.map(iso),
                has_incident: r.incident_key.is_some(),
                incident_key: r.incident_key.map(|k| k.to_string()),
                tenant_id: TENANT.to_owned(),
            })
        })
        .collect();
    run(items, &b, "elementInstanceKey")
}

/// FNV-1a: variable keys must be stable across requests and restarts without being stored.
fn fnv(instance: i64, name: &str) -> u64 {
    instance
        .to_le_bytes()
        .iter()
        .chain(name.as_bytes())
        .fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
        })
}

pub(super) async fn variables<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    b: Bytes,
) -> Res<Json<SearchResult<Value>>> {
    let mut items = Vec::new();
    for (k, v) in e.views() {
        for (name, value) in &v.vars {
            items.push(val(VariableResult {
                variable_key: key::encode(e.partition(), fnv(k, name)).to_string(),
                name: name.clone(),
                value: value.to_string(),
                process_instance_key: k.to_string(),
                scope_key: k.to_string(),
                tenant_id: TENANT.to_owned(),
                is_truncated: false,
            }));
        }
    }
    run(items, &b, "variableKey")
}

pub(super) async fn incidents<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    b: Bytes,
) -> Res<Json<SearchResult<Value>>> {
    let items = e
        .incidents()
        .into_iter()
        .map(|i| {
            val(IncidentResult {
                incident_key: i.key.to_string(),
                process_definition_key: e.definition_key().to_string(),
                process_definition_id: P::ID.to_owned(),
                process_instance_key: i.instance.to_string(),
                element_instance_key: i.element_key.to_string(),
                element_id: i.element_id.to_owned(),
                error_type: i.error_type.to_owned(),
                error_message: i.message,
                state: "ACTIVE".to_owned(),
                creation_time: iso(i.created_ms),
                tenant_id: TENANT.to_owned(),
            })
        })
        .collect();
    run(items, &b, "incidentKey")
}

pub(super) async fn jobs<P: Process>(
    State(e): State<Arc<Engine<P>>>,
    b: Bytes,
) -> Res<Json<SearchResult<Value>>> {
    let items = e
        .jobs_snapshot()
        .into_iter()
        .map(|j| {
            val(JobResult {
                job_key: j.key.to_string(),
                type_: j.job_type.to_owned(),
                state: "CREATED".to_owned(),
                process_instance_key: j.instance.to_string(),
                process_definition_id: P::ID.to_owned(),
                process_definition_key: e.definition_key().to_string(),
                element_id: Some(j.element_id.to_owned()),
                retries: j.retries as i32,
                worker: j.worker,
                deadline: j.deadline_ms.map(iso),
                tenant_id: TENANT.to_owned(),
            })
        })
        .collect();
    run(items, &b, "jobKey")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn q(v: Value) -> SearchQuery {
        serde_json::from_value(v).unwrap()
    }

    fn items() -> Vec<Value> {
        (1..=5)
            .map(|i| json!({"key": i.to_string(), "n": i, "name": format!("job-{i}"), "opt": if i > 3 { json!(i) } else { Value::Null }}))
            .map(|mut v| {
                if v["n"] == 1 {
                    v.as_object_mut().unwrap().remove("opt");
                }
                v
            })
            .collect()
    }

    fn keys(r: &SearchResult<Value>) -> Vec<&str> {
        r.items.iter().map(|i| i["key"].as_str().unwrap()).collect()
    }

    #[test]
    fn scalar_filter_is_lenient_about_numbers_and_strings() {
        let r = apply(items(), q(json!({"filter": {"key": 3}})), "key").unwrap();
        assert_eq!(keys(&r), ["3"]);
        let r = apply(items(), q(json!({"filter": {"n": "4"}})), "key").unwrap();
        assert_eq!(keys(&r), ["4"]);
    }

    #[test]
    fn operators() {
        let f = |v: Value| keys_of(apply(items(), q(json!({"filter": v})), "key").unwrap());
        assert_eq!(f(json!({"n": {"$neq": 2}})), ["1", "3", "4", "5"]);
        assert_eq!(f(json!({"n": {"$in": [1, "5"]}})), ["1", "5"]);
        assert_eq!(f(json!({"name": {"$like": "job-*"}})).len(), 5);
        assert_eq!(f(json!({"name": {"$like": "job-?"}})).len(), 5);
        assert_eq!(f(json!({"name": {"$like": "*-3"}})), ["3"]);
        assert_eq!(f(json!({"opt": {"$exists": true}})), ["4", "5"]);
        assert_eq!(f(json!({"opt": {"$exists": false}})), ["1", "2", "3"]);
        assert_eq!(f(json!({"n": {"$gt": 3, "$lte": 4}})), ["4"]);
        assert!(f(json!({"nope": 1})).is_empty());
        assert!(f(json!({"nope": {"$neq": 1}})).is_empty());
    }

    fn keys_of(r: SearchResult<Value>) -> Vec<String> {
        r.items
            .iter()
            .map(|i| i["key"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn unknown_operator_is_a_bad_request() {
        let e = apply(items(), q(json!({"filter": {"n": {"$regex": "x"}}})), "key");
        assert_eq!(e.err().unwrap().0.status, 400);
    }

    #[test]
    fn sort_and_paging() {
        let r = apply(
            items(),
            q(json!({"sort": [{"field": "n", "order": "DESC"}], "page": {"from": 1, "limit": 2}})),
            "key",
        )
        .unwrap();
        assert_eq!(keys(&r), ["4", "3"]);
        assert_eq!(r.page.total_items, 5);
        assert_eq!(r.page.end_cursor.as_deref(), Some("3"));
        let next = apply(
            items(),
            q(json!({"sort": [{"field": "n", "order": "DESC"}], "page": {"limit": 2, "after": "3"}})),
            "key",
        )
        .unwrap();
        assert_eq!(keys(&next), ["2", "1"]);
        let prev = apply(
            items(),
            q(json!({"page": {"limit": 2, "before": "3"}})),
            "key",
        )
        .unwrap();
        assert_eq!(keys(&prev), ["2", "3"]);
    }

    #[test]
    fn keys_sort_numerically() {
        let it = vec![json!({"key": "9"}), json!({"key": "10"})];
        let r = apply(it, q(json!({})), "key").unwrap();
        assert_eq!(keys(&r), ["9", "10"]);
    }

    #[test]
    fn variable_keys_are_stable() {
        assert_eq!(fnv(1, "a"), fnv(1, "a"));
        assert_ne!(fnv(1, "a"), fnv(2, "a"));
    }

    #[test]
    fn like_matches_globs() {
        let m = |p: &str, t: &str| {
            like(
                &p.chars().collect::<Vec<_>>(),
                &t.chars().collect::<Vec<_>>(),
            )
        };
        for (p, t) in [
            ("", ""),
            ("*", ""),
            ("a*", "a"),
            ("*b*d", "abcbd"),
            ("a?c", "abc"),
            ("**", "x"),
            ("*ab", "aab"),
        ] {
            assert!(m(p, t), "{p} {t}");
        }
        for (p, t) in [
            ("", "a"),
            ("?", ""),
            ("a*b", "abc"),
            ("ab", "a"),
            ("*?", ""),
        ] {
            assert!(!m(p, t), "{p} {t}");
        }
    }

    #[test]
    fn like_with_many_wildcards_is_fast_and_flat() {
        let text: Vec<char> = "a".repeat(20_000).chars().collect();
        let pat: Vec<char> = format!("{}b", "a*".repeat(30)).chars().collect();
        let t = std::time::Instant::now();
        assert!(!like(&pat, &text));
        assert!(like(&text, &text));
        assert!(t.elapsed().as_secs() < 5, "{:?}", t.elapsed());
    }
}
