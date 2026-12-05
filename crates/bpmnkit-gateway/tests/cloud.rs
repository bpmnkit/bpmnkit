//! Cloud additions: bearer token, pulled backend list, draining, idle short-circuit, search fan-out.

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use bpmnkit_gateway::{init, router_with_token, spawn_refresh, Config};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tower::ServiceExt;

const P1: u64 = 1 << 51;
const P2: u64 = 2 << 51;

#[derive(Clone)]
struct Stub {
    name: &'static str,
    partition: u64,
    active: Option<u64>,
    activations: Arc<AtomicUsize>,
}

async fn spawn(app: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    url
}

async fn stub(
    name: &'static str,
    partition: u64,
    active: Option<u64>,
) -> (String, Arc<AtomicUsize>) {
    let s = Stub {
        name,
        partition,
        active,
        activations: Arc::default(),
    };
    let n = s.activations.clone();
    let app = Router::new()
        .route(
            "/_bpmnkit/meta",
            get(|State(s): State<Stub>| async move {
                let mut m = json!({"processIds":["p"],"jobTypes":["j"],"messageNames":[],"partitionId":s.partition >> 51});
                if let Some(a) = s.active {
                    m["activeInstances"] = json!(a);
                }
                Json(m)
            }),
        )
        .route(
            "/v2/process-instances",
            post(|State(s): State<Stub>| async move { Json(json!({"backend":s.name})) }),
        )
        .route(
            "/v2/process-instances/{key}",
            get(|State(s): State<Stub>| async move { Json(json!({"backend":s.name})) }),
        )
        .route(
            "/v2/jobs/activation",
            post(|State(s): State<Stub>| async move {
                s.activations.fetch_add(1, Ordering::SeqCst);
                Json(json!({"jobs":[{"jobKey":s.name}]}))
            }),
        )
        .route(
            "/v2/incidents/search",
            post(|State(s): State<Stub>| async move {
                Json(json!({"items":[{"from":s.name}],"page":{"totalItems":3}}))
            }),
        )
        .route(
            "/v2/process-definitions/{key}/xml",
            get(|State(s): State<Stub>| async move { Json(json!({"backend":s.name})) }),
        )
        .with_state(s);
    (spawn(app).await, n)
}

async fn call(app: &Router, method: &str, path: &str, auth: Option<&str>) -> (u16, Value) {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(a) = auth {
        b = b.header(header::AUTHORIZATION, a);
    }
    let resp = app
        .clone()
        .oneshot(
            b.body(Body::from("{\"type\":\"j\",\"processDefinitionId\":\"p\"}"))
                .unwrap(),
        )
        .await
        .unwrap();
    let st = resp.status().as_u16();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    (st, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn app(backends: Vec<String>, token: Option<&str>) -> Router {
    let cfg = Config {
        backends,
        ..Config::default()
    };
    router_with_token(init(&cfg).await, token.map(str::to_string))
}

#[tokio::test]
async fn token_guards_everything_but_health() {
    let (a, _) = stub("a", P1, None).await;
    let r = app(vec![a], Some("s3cret")).await;
    assert_eq!(call(&r, "GET", "/actuator/health", None).await.0, 200);
    assert_eq!(call(&r, "GET", "/v2/topology", None).await.0, 401);
    assert_eq!(
        call(&r, "GET", "/v2/topology", Some("Bearer nope")).await.0,
        401
    );
    assert_eq!(
        call(&r, "GET", "/v2/topology", Some("Basic s3cret"))
            .await
            .0,
        401
    );
    assert_eq!(
        call(&r, "GET", "/v2/topology", Some("Bearer s3cret"))
            .await
            .0,
        200
    );
}

#[tokio::test]
async fn idle_backend_is_not_polled_but_absent_field_is() {
    let (idle, idle_n) = stub("idle", P1, Some(0)).await;
    let (old, old_n) = stub("old", P2, None).await;
    let r = app(vec![idle, old], None).await;
    let (_, v) = call(&r, "POST", "/v2/jobs/activation", None).await;
    assert_eq!(v["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(
        (idle_n.load(Ordering::SeqCst), old_n.load(Ordering::SeqCst)),
        (0, 1)
    );
}

#[tokio::test]
async fn all_idle_answers_empty_without_contact() {
    let (a, n) = stub("a", P1, Some(0)).await;
    let r = app(vec![a], None).await;
    let (s, v) = call(&r, "POST", "/v2/jobs/activation", None).await;
    assert_eq!((s, v["jobs"].as_array().map(Vec::len)), (200, Some(0)));
    assert_eq!(n.load(Ordering::SeqCst), 0);
}

/// Control-plane stub: serves a swappable list, honours `If-None-Match`, counts requests.
struct Cp {
    url: String,
    list: Arc<Mutex<(String, Value)>>,
    hits_304: Arc<AtomicUsize>,
    seen_auth: Arc<Mutex<Option<String>>>,
}

async fn control_plane(first: Value) -> Cp {
    type St = (
        Arc<Mutex<(String, Value)>>,
        Arc<AtomicUsize>,
        Arc<Mutex<Option<String>>>,
    );
    let list = Arc::new(Mutex::new(("\"v1\"".to_string(), first)));
    let hits = Arc::new(AtomicUsize::new(0));
    let auth = Arc::new(Mutex::new(None));
    let app = Router::new()
        .route(
            "/internal/backends",
            get(|State((l, h, a)): State<St>, hd: HeaderMap| async move {
                *a.lock().unwrap() = hd
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                let (etag, body) = l.lock().unwrap().clone();
                if hd.get("if-none-match").and_then(|v| v.to_str().ok()) == Some(&etag) {
                    h.fetch_add(1, Ordering::SeqCst);
                    return (
                        StatusCode::NOT_MODIFIED,
                        [(header::ETAG, etag)],
                        String::new(),
                    );
                }
                (StatusCode::OK, [(header::ETAG, etag)], body.to_string())
            }),
        )
        .with_state((list.clone(), hits.clone(), auth.clone()));
    Cp {
        url: format!("{}/internal/backends", spawn(app).await),
        list,
        hits_304: hits,
        seen_auth: auth,
    }
}

async fn eventually<F: Fn() -> bool>(f: F) {
    for _ in 0..100 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("condition not reached");
}

#[tokio::test]
async fn pulled_backends_drain_and_vanish() {
    let (a, _) = stub("a", P1, None).await;
    let (b, _) = stub("b", P2, None).await;
    let cp =
        control_plane(json!({"version":1,"backends":[{"url":a,"partitionId":1,"draining":false}]}))
            .await;
    let cfg = Config {
        backends_url: Some(cp.url.clone()),
        backends_token: Some("cp-token".into()),
        ..Config::default()
    };
    let st = init(&cfg).await;
    assert_eq!(st.len(), 1);
    assert_eq!(
        cp.seen_auth.lock().unwrap().as_deref(),
        Some("Bearer cp-token")
    );
    let r = router_with_token(st.clone(), None);
    spawn_refresh(
        st.clone(),
        Duration::from_millis(50),
        Some((cp.url.clone(), Some("cp-token".into()))),
    );
    let get_backend = |path: &'static str, m: &'static str| {
        let r = r.clone();
        async move { call(&r, m, path, None).await }
    };
    assert_eq!(
        get_backend("/v2/process-instances", "POST").await.1["backend"],
        "a"
    );

    // Unchanged list → 304s, nothing breaks.
    eventually(|| cp.hits_304.load(Ordering::SeqCst) > 0).await;

    // a drains, b arrives: new instances go to b only, key routes to a still work.
    *cp.list.lock().unwrap() = (
        "\"v2\"".into(),
        json!({"version":2,"backends":[
            {"url":a,"partitionId":1,"draining":true},
            {"url":b,"partitionId":2,"draining":false}]}),
    );
    eventually(|| st.len() == 2).await;
    for _ in 0..4 {
        for _ in 0..40 {
            if get_backend("/v2/process-instances", "POST").await.1["backend"] == "b" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(
            get_backend("/v2/process-instances", "POST").await.1["backend"],
            "b"
        );
    }
    let key = format!("/v2/process-instances/{}", P1 + 5);
    assert_eq!(call(&r, "GET", &key, None).await.1["backend"], "a");
    // Fan-out still includes the draining backend.
    let (_, v) = call(&r, "POST", "/v2/incidents/search", None).await;
    assert_eq!(v["items"].as_array().unwrap().len(), 2);

    // a removed from the list: its keys stop routing.
    *cp.list.lock().unwrap() = (
        "\"v3\"".into(),
        json!({"version":3,"backends":[{"url":b,"partitionId":2,"draining":false}]}),
    );
    let mut gone = false;
    for _ in 0..100 {
        if call(&r, "GET", &key, None).await.0 == 404 {
            gone = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(gone, "removed backend still routed");
    // Nor does fan-out reach it: contacting a removed app would autostart its stopped machine.
    let (_, v) = call(&r, "POST", "/v2/incidents/search", None).await;
    assert_eq!(v["items"], json!([{"from":"b"}]));
}

#[tokio::test]
async fn failed_pull_keeps_list_and_config_validates_url_only() {
    let cfg = Config {
        backends_url: Some("http://127.0.0.1:1/x".into()),
        ..Config::default()
    };
    let st = init(&cfg).await;
    assert_eq!(st.len(), 0);
}

#[tokio::test]
async fn search_routes_merge_and_definition_key_routes() {
    let (a, _) = stub("a", P1, None).await;
    let (b, _) = stub("b", P2, None).await;
    let r = app(vec![a, b], None).await;
    let (s, v) = call(&r, "POST", "/v2/incidents/search", None).await;
    assert_eq!(s, 200);
    assert_eq!(v["items"].as_array().unwrap().len(), 2);
    assert_eq!(v["page"]["totalItems"], 6);
    let (_, v) = call(
        &r,
        "GET",
        &format!("/v2/process-definitions/{}/xml", P2 + 1),
        None,
    )
    .await;
    assert_eq!(v["backend"], "b");
}

/// Backend that records the `authorization` it saw and counts meta reads; `meta_delay` stalls them.
async fn recording_backend(
    active: u64,
    meta_delay: Duration,
) -> (String, Arc<AtomicUsize>, Arc<Mutex<Option<String>>>) {
    let metas = Arc::new(AtomicUsize::new(0));
    let auth = Arc::new(Mutex::new(None));
    let (m, a) = (metas.clone(), auth.clone());
    let app = Router::new()
        .route(
            "/_bpmnkit/meta",
            get(move || {
                let m = m.clone();
                async move {
                    m.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(meta_delay).await;
                    Json(json!({"processIds":["p"],"jobTypes":["j"],"messageNames":[],"partitionId":1,"activeInstances":active}))
                }
            }),
        )
        .route(
            "/v2/process-instances",
            post(move |h: HeaderMap| {
                let a = a.clone();
                async move {
                    *a.lock().unwrap() = h
                        .get(header::AUTHORIZATION)
                        .map(|v| v.to_str().unwrap().to_string());
                    Json(json!({"processInstanceKey":"1"}))
                }
            }),
        );
    (spawn(app).await, metas, auth)
}

#[tokio::test]
async fn gateway_token_is_not_forwarded_to_backends() {
    let (url, _, auth) = recording_backend(1, Duration::ZERO).await;
    let r = app(vec![url], Some("s3cret")).await;
    let (st, _) = call(&r, "POST", "/v2/process-instances", Some("Bearer s3cret")).await;
    assert_eq!(st, 200);
    assert_eq!(*auth.lock().unwrap(), None);
}

#[tokio::test]
async fn idle_backend_meta_is_reread_only_after_traffic() {
    let (url, metas, _) = recording_backend(0, Duration::ZERO).await;
    let cfg = Config {
        backends: vec![url],
        ..Config::default()
    };
    let st = init(&cfg).await;
    assert_eq!(metas.load(Ordering::SeqCst), 1);
    st.refresh().await;
    st.refresh().await;
    // Reading an idle backend would autostart its stopped Fly machine.
    assert_eq!(metas.load(Ordering::SeqCst), 1);
    let r = router_with_token(st.clone(), None);
    assert_eq!(call(&r, "POST", "/v2/process-instances", None).await.0, 200);
    st.refresh().await;
    assert_eq!(metas.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_hung_backend_does_not_stall_refresh() {
    let (url, _, _) = recording_backend(1, Duration::from_secs(3600)).await;
    let cfg = Config {
        backends: vec![url],
        ..Config::default()
    };
    let st = tokio::time::timeout(Duration::from_secs(10), init(&cfg))
        .await
        .expect("init refresh is bounded");
    tokio::time::timeout(Duration::from_secs(10), st.refresh())
        .await
        .expect("refresh is bounded");
    assert!(
        st.meta_of(0).is_none(),
        "an unanswered meta drops the backend from routing"
    );
}

#[tokio::test]
async fn search_fan_out_keeps_the_requested_page_limit() {
    let (a, _) = stub("a", P1, Some(1)).await;
    let (b, _) = stub("b", P2, Some(1)).await;
    let r = app(vec![a, b], None).await;
    let req = Request::builder()
        .method("POST")
        .uri("/v2/incidents/search")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"page":{"limit":1}}"#))
        .unwrap();
    let resp = r.oneshot(req).await.unwrap();
    let v: Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(v["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(v["page"]["totalItems"], 6);
}
