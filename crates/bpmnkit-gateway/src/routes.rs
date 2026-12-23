//! Request routing. One fallback handler matches on method + path segments.

use crate::backend::{Backends, Reply};
use crate::problem::{bad_gateway, bad_request, not_found, unauthorized, unavailable};
use axum::body::{to_bytes, Body};
use axum::extract::{Path, State as AxState};
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::Router;
use bpmnkit_c8_types::key::partition_of_str as partition_of;
use bytes::Bytes;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;

pub type State = Arc<Backends>;

const MAX_BODY: usize = 32 * 1024 * 1024;

/// The C8 routes only. The Flycast pass-through is added by `router_with_token` when a token is
/// set: without one it would let anyone reach any `<app>.flycast` in the Fly org.
pub fn router(state: State) -> Router {
    Router::new().fallback(handle).with_state(state)
}

fn router_with_passthrough(state: State) -> Router {
    Router::new()
        // The Worker cannot reach Flycast, so deploy health checks and Waker `/_bpmnkit/meta`
        // polls go through the gateway. Registered before the C8 fallback.
        .route("/_bpmnkit/backends/{app}", any(passthrough))
        .route("/_bpmnkit/backends/{app}/{*rest}", any(passthrough))
        .fallback(handle)
        .with_state(state)
}

const PASSTHROUGH_TIMEOUT: Duration = Duration::from_secs(30);

/// Response headers that describe the upstream connection, not the payload.
fn hop_by_hop(name: &str) -> bool {
    matches!(
        name,
        "connection" | "keep-alive" | "transfer-encoding" | "te" | "trailer" | "upgrade"
    ) || name.starts_with("proxy-")
}

fn valid_app(app: &str) -> bool {
    let b = app.as_bytes();
    (1..=63).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

async fn passthrough(
    AxState(st): AxState<State>,
    Path(params): Path<HashMap<String, String>>,
    req: Request<Body>,
) -> Response {
    let app = params.get("app").map_or("", String::as_str);
    if !valid_app(app) {
        return bad_request(format!("invalid app name {app:?}"));
    }
    let rest = params.get("rest").map_or("", String::as_str);
    let (parts, body) = req.into_parts();
    let Ok(body) = to_bytes(body, MAX_BODY).await else {
        return bad_request("request body too large");
    };
    let mut url = format!("{}/{rest}", st.flycast_url(app));
    if let Some(q) = parts.uri.query() {
        url.push('?');
        url.push_str(q);
    }
    match st
        .send_to(
            parts.method,
            &url,
            &parts.headers,
            body,
            PASSTHROUGH_TIMEOUT,
        )
        .await
    {
        Ok(r) => {
            let mut resp = Response::new(Body::from(r.body));
            *resp.status_mut() = r.status;
            for (k, v) in &r.headers {
                // Body length is recomputed from the buffered body.
                if !hop_by_hop(k.as_str()) && k != header::CONTENT_LENGTH {
                    resp.headers_mut().append(k.clone(), v.clone());
                }
            }
            resp
        }
        Err(e) => bad_gateway(format!("upstream {app}: {e}")),
    }
}

/// With `Some(token)` every request but `GET /actuator/health` needs `Authorization: Bearer <token>`.
pub fn router_with_token(state: State, token: Option<String>) -> Router {
    match token {
        Some(t) => {
            router_with_passthrough(state).layer(axum::middleware::from_fn(move |req, next| {
                let t = t.clone();
                async move { check_token(&t, req, next).await }
            }))
        }
        None => router(state),
    }
}

async fn check_token(token: &str, req: Request<Body>, next: axum::middleware::Next) -> Response {
    let open = req.method() == Method::GET && req.uri().path() == "/actuator/health";
    let ok = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|v| constant_eq(v.as_bytes(), token.as_bytes()));
    if open || ok {
        next.run(req).await
    } else {
        unauthorized()
    }
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

async fn handle(AxState(st): AxState<State>, req: Request<Body>) -> Response {
    let (parts, body) = req.into_parts();
    let Ok(body) = to_bytes(body, MAX_BODY).await else {
        return bad_request("request body too large");
    };
    let path = parts.uri.path().to_string();
    let pq = parts
        .uri
        .path_and_query()
        .map_or(path.clone(), |p| p.as_str().to_string());
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let (m, h) = (&parts.method, &parts.headers);

    match (m, segs.as_slice()) {
        (&Method::GET, ["actuator", "health"]) => health(&st).await,
        (&Method::GET, ["v2", "topology"]) => topology(&st, h).await,
        (&Method::POST, ["v2", "process-instances"]) => {
            let id = json_str(&body, &["processDefinitionId", "bpmnProcessId"]);
            by_process(&st, h, &pq, body, id).await
        }
        (&Method::POST, ["v2", "deployments"]) => {
            let ids = process_ids_in(&body);
            deploy(&st, h, &pq, body, ids).await
        }
        (&Method::POST, ["v2", "jobs", "activation"]) => activate(&st, h, &pq, body).await,
        (&Method::POST, ["v2", "messages", "publication" | "correlation"]) => {
            let name = json_str(&body, &["name", "messageName"]);
            message(&st, h, &pq, body, name).await
        }
        (
            &Method::POST,
            ["v2", "user-tasks"
            | "process-instances"
            | "process-definitions"
            | "element-instances"
            | "variables"
            | "incidents"
            | "jobs", "search"],
        ) => search(&st, h, &pq, body).await,
        (
            _,
            ["v2", "process-instances"
            | "jobs"
            | "user-tasks"
            | "process-definitions"
            | "incidents"
            | "element-instances"
            | "variables", key, ..],
        ) => by_key(&st, m, h, &pq, body, key).await,
        _ => not_found(format!("no route for {m} {path}")),
    }
}

fn json_str(body: &[u8], fields: &[&str]) -> Option<String> {
    let v: Value = serde_json::from_slice(body).ok()?;
    fields
        .iter()
        .find_map(|f| v.get(f)?.as_str().map(str::to_string))
}

/// Process ids of every `<…process id="x">` in a deployment upload. A byte scan, not an XML parse:
/// the multipart body is not decoded, and a false positive only adds a candidate backend.
///
/// The next `>` and `id=` are remembered across matches: searching for them from every match is
/// quadratic when they are far away or missing.
fn process_ids_in(body: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(body);
    let next = |pat: &str, from: usize| text[from..].find(pat).map_or(text.len(), |i| from + i);
    let mut out = vec![];
    let (mut end, mut id) = (0, 0);
    let mut last_id = None;
    for (at, m) in text.match_indices("process ") {
        let start = at + m.len();
        if end < start {
            end = next(">", start);
        }
        if id < start {
            id = next("id=", start);
        }
        // Several matches in one tag share its first `id=`.
        if id >= end || last_id == Some(id) {
            continue;
        }
        last_id = Some(id);
        let v = &text[id + 3..end];
        if let Some(q) = v.chars().next().filter(|c| *c == '"' || *c == '\'') {
            if let Some(e) = v[1..].find(q) {
                out.push(v[1..1 + e].to_string());
            }
        }
    }
    out
}

fn into_response(r: Reply) -> Response {
    let mut resp = Response::new(Body::from(r.body));
    *resp.status_mut() = r.status;
    if let Some(ct) = r.headers.get(header::CONTENT_TYPE) {
        resp.headers_mut().insert(header::CONTENT_TYPE, ct.clone());
    }
    resp
}

/// Candidates for `pred`; if none, refresh metadata once (a backend may have just started).
/// `open_only` drops draining backends (new instances, deployments); fan-out keeps them.
async fn candidates(
    st: &State,
    open_only: bool,
    pred: impl Fn(&crate::Meta) -> bool + Copy,
) -> Vec<usize> {
    let find = || {
        if open_only {
            st.matching_open(pred)
        } else {
            st.matching(pred)
        }
    };
    let c = find();
    if !c.is_empty() {
        return c;
    }
    st.refresh().await;
    find()
}

async fn forward(
    st: &State,
    idx: usize,
    m: &Method,
    h: &HeaderMap,
    pq: &str,
    body: Bytes,
) -> Response {
    match st.send(idx, m.clone(), pq, h, body).await {
        Ok(r) => into_response(r),
        Err(e) => unavailable(format!("backend {}: {e}", st.url(idx))),
    }
}

/// All requests run concurrently; results keep the order of `idxs`.
async fn fan_out(
    st: &State,
    idxs: &[usize],
    m: &Method,
    h: &HeaderMap,
    pq: &str,
    body: &Bytes,
) -> Vec<Result<Reply, String>> {
    let mut set = JoinSet::new();
    for (pos, &i) in idxs.iter().enumerate() {
        let (st, m, h, pq, body) = (
            st.clone(),
            m.clone(),
            h.clone(),
            pq.to_string(),
            body.clone(),
        );
        set.spawn(async move { (pos, st.send(i, m, &pq, &h, body).await) });
    }
    let mut out: Vec<Option<Result<Reply, String>>> = (0..idxs.len()).map(|_| None).collect();
    while let Some(Ok((pos, r))) = set.join_next().await {
        out[pos] = Some(r);
    }
    out.into_iter()
        .map(|r| r.unwrap_or_else(|| Err("task failed".into())))
        .collect()
}

async fn by_process(
    st: &State,
    h: &HeaderMap,
    pq: &str,
    body: Bytes,
    id: Option<String>,
) -> Response {
    let Some(id) = id else {
        return bad_request("processDefinitionId is required");
    };
    let c = candidates(st, true, |m| m.process_ids.contains(&id)).await;
    match st.pick(&c) {
        Some(i) => forward(st, i, &Method::POST, h, pq, body).await,
        None => not_found(format!("no backend serves process definition '{id}'")),
    }
}

async fn deploy(st: &State, h: &HeaderMap, pq: &str, body: Bytes, ids: Vec<String>) -> Response {
    if ids.is_empty() {
        return bad_request("no process id found in the deployment");
    }
    let c = candidates(st, true, |m| ids.iter().any(|i| m.process_ids.contains(i))).await;
    if c.is_empty() {
        return not_found(format!(
            "no backend serves process definition(s) {ids:?}; recompile and deploy a new service"
        ));
    }
    let mut first = None;
    for r in fan_out(st, &c, &Method::POST, h, pq, &body).await {
        match r {
            Ok(r) if r.status.is_success() => return into_response(r),
            Ok(r) => {
                first.get_or_insert(r);
            }
            Err(_) => {}
        }
    }
    first.map_or_else(|| unavailable("no backend answered"), into_response)
}

async fn by_key(
    st: &State,
    m: &Method,
    h: &HeaderMap,
    pq: &str,
    body: Bytes,
    key: &str,
) -> Response {
    let Some(p) = partition_of(key) else {
        return bad_request(format!("invalid key '{key}'"));
    };
    let mut idx = st.by_partition(p);
    if idx.is_none() {
        st.refresh().await;
        idx = st.by_partition(p);
    }
    match idx {
        Some(i) => forward(st, i, m, h, pq, body).await,
        None => not_found(format!("no backend serves partition {p} (key {key})")),
    }
}

async fn activate(st: &State, h: &HeaderMap, pq: &str, body: Bytes) -> Response {
    let Ok(req) = serde_json::from_slice::<Value>(&body) else {
        return bad_request("invalid JSON body");
    };
    let Some(ty) = req.get("type").and_then(Value::as_str) else {
        return bad_request("type is required");
    };
    let max = req
        .get("maxJobsToActivate")
        .and_then(Value::as_u64)
        .unwrap_or(1) as usize;
    let c = candidates(st, false, |m| m.job_types.iter().any(|t| t == ty)).await;
    if c.is_empty() {
        return not_found(format!("no backend advertises job type '{ty}'"));
    }
    // An idle app (no active instances) cannot have jobs; skipping it lets Fly stop the machine
    // instead of every long poll waking it. A missing field means an old app: poll it.
    let live: Vec<usize> = c
        .iter()
        .copied()
        .filter(|&i| st.meta_of(i).is_none_or(|m| m.active_instances != Some(0)))
        .collect();
    if live.is_empty() {
        return json_ok(json!({ "jobs": [] }));
    }
    let c = live;
    // Every backend may return up to `max`; the surplus is dropped and its jobs become
    // activatable again when their timeout expires (documented assumption).
    let mut jobs = vec![];
    let mut answered = false;
    for r in fan_out(st, &c, &Method::POST, h, pq, &body)
        .await
        .into_iter()
        .flatten()
    {
        if !r.status.is_success() {
            continue;
        }
        answered = true;
        if let Some(Value::Array(a)) = serde_json::from_slice::<Value>(&r.body)
            .ok()
            .and_then(|mut v| v.get_mut("jobs").map(Value::take))
        {
            jobs.extend(a);
        }
    }
    if !answered {
        return unavailable("no backend answered the activation");
    }
    jobs.truncate(max);
    json_ok(json!({ "jobs": jobs }))
}

async fn message(
    st: &State,
    h: &HeaderMap,
    pq: &str,
    body: Bytes,
    name: Option<String>,
) -> Response {
    let Some(name) = name else {
        return bad_request("name is required");
    };
    let c = candidates(st, false, |m| m.message_names.contains(&name)).await;
    if c.is_empty() {
        return not_found(format!("no backend subscribes to message '{name}'"));
    }
    let mut first = None;
    for r in fan_out(st, &c, &Method::POST, h, pq, &body)
        .await
        .into_iter()
        .flatten()
    {
        if r.status.is_success() {
            return into_response(r);
        }
        first.get_or_insert(r);
    }
    first.map_or_else(|| unavailable("no backend answered"), into_response)
}

/// Merges each backend's page. Sort and cursors stay per backend (a merged sort would need every
/// backend's full result); the merged page is cut to the requested `page.limit` (C8 default 100).
async fn search(st: &State, h: &HeaderMap, pq: &str, body: Bytes) -> Response {
    let limit = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v["page"]["limit"].as_u64())
        .unwrap_or(100) as usize;
    let all = st.live();
    let mut items = vec![];
    let (mut total, mut ok) = (0u64, false);
    for r in fan_out(st, &all, &Method::POST, h, pq, &body)
        .await
        .into_iter()
        .flatten()
    {
        let Ok(v) = serde_json::from_slice::<Value>(&r.body) else {
            continue;
        };
        if !r.status.is_success() {
            continue;
        }
        ok = true;
        if let Some(a) = v.get("items").and_then(Value::as_array) {
            items.extend(a.iter().cloned());
        }
        total += v["page"]["totalItems"].as_u64().unwrap_or(0);
    }
    if !ok {
        return unavailable("no backend answered the search");
    }
    items.truncate(limit);
    json_ok(json!({ "items": items, "page": { "totalItems": total } }))
}

async fn topology(st: &State, h: &HeaderMap) -> Response {
    let all = st.live();
    let mut brokers = vec![];
    for r in fan_out(st, &all, &Method::GET, h, "/v2/topology", &Bytes::new())
        .await
        .into_iter()
        .flatten()
    {
        if let Some(Value::Array(b)) = serde_json::from_slice::<Value>(&r.body)
            .ok()
            .and_then(|mut v| v.get_mut("brokers").map(Value::take))
        {
            brokers.extend(b);
        }
    }
    let partitions: usize = brokers
        .iter()
        .map(|b| {
            b.get("partitions")
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        })
        .sum();
    json_ok(json!({
        "brokers": brokers,
        "clusterSize": brokers.len(),
        "partitionsCount": partitions,
        "replicationFactor": 1,
        "gatewayVersion": env!("CARGO_PKG_VERSION"),
    }))
}

/// Cached meta only: the route is unauthenticated, so it must not let anyone trigger backend
/// traffic (the refresh loop keeps the meta current).
async fn health(st: &State) -> Response {
    let up = st.matching(|_| true).len();
    let (status, s) = if up > 0 {
        (StatusCode::OK, "UP")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "DOWN")
    };
    (
        status,
        axum::Json(json!({ "status": s, "backendsUp": up, "backends": st.len() })),
    )
        .into_response()
}

fn json_ok(v: Value) -> Response {
    axum::Json(v).into_response()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::process_ids_in;

    #[test]
    fn process_ids_of_an_upload() {
        let ids = |s: &str| process_ids_in(s.as_bytes());
        assert_eq!(
            ids(r#"<bpmn:process id="a" name="x"/><process name='n' id='b'><process>id="c""#),
            ["a", "b"]
        );
        assert_eq!(ids(r#"process id="unclosed"#), Vec::<String>::new());
    }

    #[test]
    fn upload_scan_is_linear() {
        let long = "x".repeat(1_000);
        for body in [
            "process ".repeat(500_000),
            format!("{}id=\"{long}\"", "process ".repeat(500_000)),
        ] {
            let t = Instant::now();
            let ids = process_ids_in(body.as_bytes());
            assert!(ids.len() <= 1, "{} ids", ids.len());
            assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
        }
    }
}
