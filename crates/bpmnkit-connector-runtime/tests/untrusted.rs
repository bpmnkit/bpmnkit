//! Responses and job variables are untrusted: sizes, durations and redirects stay bounded.

use std::sync::{Arc, Mutex};

use axum::http::{header, HeaderMap, StatusCode};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use bpmnkit_connector_runtime::mapping::{evaluate_inputs, job};
use bpmnkit_connector_runtime::{
    command_json, run_job, HttpJsonConnector, Options, Secrets, HTTP_JSON,
};
use serde_json::{json, Map, Value};
use tokio::net::TcpListener;

async fn serve(r: Router) -> String {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, r).await.unwrap() });
    format!("http://{a}")
}

fn object(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => unreachable!(),
    }
}

async fn run(c: &HttpJsonConnector, vars: Value, headers: Value) -> Value {
    command_json(&run_job(c, &job(HTTP_JSON, object(vars), object(headers), 3)).await)
}

#[tokio::test]
async fn a_chunked_response_stops_at_the_size_limit() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    const CHUNKS: usize = 512;
    const CHUNK: usize = 64 * 1024;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let _ = s.read(&mut [0u8; 4096]).await;
        s.write_all(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n")
            .await
            .unwrap();
        let chunk = [format!("{CHUNK:x}\r\n").as_bytes(), &[b'x'; CHUNK], b"\r\n"].concat();
        for sent in 0..CHUNKS {
            if s.write_all(&chunk).await.is_err() {
                return sent;
            }
        }
        let _ = s.write_all(b"0\r\n\r\n").await;
        CHUNKS
    });
    let c = HttpJsonConnector::new(Secrets::from_lookup("", |_| None)).options(Options {
        max_response_bytes: Some(1000),
    });
    let out = run(&c, json!({ "url": base }), json!({})).await;
    let msg = out["fail"]["errorMessage"].as_str().unwrap();
    assert!(msg.contains("max_response_bytes"), "{msg}");
    // What sockets buffer is sent; the rest of the 32 MiB is not.
    let sent = server.await.unwrap();
    assert!(sent < CHUNKS, "{sent} chunks sent");
}

#[tokio::test]
async fn any_positive_timeout_is_accepted() {
    let base = serve(Router::new().route("/", get(|| async { "ok" }))).await;
    let c = HttpJsonConnector::new(Secrets::from_lookup("", |_| None));
    for t in [
        json!(1e300),
        json!("1e19"),
        json!(1e18),
        json!(1e10),
        json!(1e-300),
    ] {
        let out = run(
            &c,
            json!({ "url": base, "connectionTimeoutInSeconds": t, "readTimeoutInSeconds": 20 }),
            json!({}),
        );
        assert!(out.await.is_object(), "{t}");
        let vars = json!({ "url": base, "readTimeoutInSeconds": t });
        assert!(run(&c, vars, json!({})).await.is_object(), "{t}");
    }
}

#[tokio::test]
async fn a_redirect_does_not_forward_the_query_as_referer() {
    let seen: Arc<Mutex<Vec<HeaderMap>>> = Arc::default();
    let s = seen.clone();
    let other = serve(Router::new().route(
        "/",
        get(move |h: HeaderMap| async move {
            s.lock().unwrap().push(h);
            "ok"
        }),
    ))
    .await;
    let first = serve(Router::new().route(
        "/",
        get(move || async move { (StatusCode::FOUND, [(header::LOCATION, other)]) }),
    ))
    .await;
    let c = HttpJsonConnector::new(Secrets::from_lookup("", |_| None));
    run(
        &c,
        json!({
            "url": first,
            "followRedirects": true,
            "authentication": {"type": "apiKey", "apiKeyLocation": "query", "name": "key", "value": "k3y"},
        }),
        json!({}),
    )
    .await;
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert!(!format!("{:?}", seen[0]).contains("k3y"), "{:?}", seen[0]);
}

/// `followRedirects` with a credential reqwest does not drop at another host.
#[tokio::test]
async fn a_redirect_does_not_hand_credentials_to_another_host() {
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let s = seen.clone();
    let other = serve(
        Router::new().fallback(move |h: HeaderMap, body: String| async move {
            s.lock().unwrap().push(format!("{h:?} {body}"));
            Json(json!({ "access_token": "t" }))
        }),
    )
    .await;
    let to_other =
        move || async move { (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, other)]) };
    let first = serve(
        Router::new()
            .route("/away", any(to_other))
            .route(
                "/near",
                any(|| async {
                    (
                        StatusCode::TEMPORARY_REDIRECT,
                        [(header::LOCATION, "/here")],
                    )
                }),
            )
            .route(
                "/here",
                any(|h: HeaderMap| async move { h.contains_key("x-key").to_string() }),
            ),
    )
    .await;
    let c = HttpJsonConnector::new(Secrets::from_lookup("", |n| {
        (n == "KEY").then(|| "s3cr3t".to_owned())
    }));
    let request = |path: &str, more: Value| {
        let mut vars =
            json!({ "url": format!("{first}{path}"), "method": "POST", "followRedirects": true });
        vars.as_object_mut().unwrap().extend(object(more));
        vars
    };
    let api_key = json!({ "authentication": { "type": "apiKey", "apiKeyLocation": "headers", "name": "x-key", "value": "s3cr3t" } });
    for more in [
        api_key.clone(),
        json!({ "headers": { "x-key": "{{secrets.KEY}}" } }),
        json!({ "body": { "key": "{{secrets.KEY}}" } }),
        json!({ "authentication": {
            "type": "oauth-client-credentials-flow",
            "oauthTokenEndpoint": format!("{first}/away"),
            "clientId": "id",
            "clientSecret": "s3cr3t",
            "clientAuthentication": "credentialsBody",
        } }),
    ] {
        let out = run(&c, request("/away", more.clone()), json!({})).await;
        let message = out["fail"]["errorMessage"].as_str().unwrap_or_default();
        assert!(message.contains("another host"), "{more}: {out}");
    }
    assert_eq!(*seen.lock().unwrap(), Vec::<String>::new());

    // Within the host, and without a credential, redirects are followed as before.
    let result = json!({ "resultVariable": "r" });
    let out = run(&c, request("/near", api_key), result.clone()).await;
    assert!(out.to_string().contains(r#""body":true"#), "{out}");
    run(&c, request("/away", json!({ "body": "plain" })), result).await;
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_fetched_access_token_is_redacted() {
    let base = serve(
        Router::new()
            .route(
                "/token",
                post(|| async { Json(json!({"access_token": "fetched-t0ken"})) }),
            )
            .route(
                "/echo",
                get(|h: HeaderMap| async move {
                    let auth = h[header::AUTHORIZATION].to_str().unwrap().to_owned();
                    (StatusCode::BAD_REQUEST, Json(json!({ "auth": auth })))
                }),
            ),
    )
    .await;
    let c = HttpJsonConnector::new(Secrets::from_lookup("", |_| None));
    let out = run(
        &c,
        json!({
            "url": format!("{base}/echo"),
            "authentication": {
                "type": "oauth-client-credentials-flow",
                "oauthTokenEndpoint": format!("{base}/token"),
                "clientId": "id",
                "clientSecret": "s",
            },
        }),
        json!({"errorExpression": "=bpmnError(\"E\", \"m\", {r: error})"}),
    )
    .await
    .to_string();
    assert!(!out.contains("fetched-t0ken"), "{out}");
    assert!(out.contains("***"), "{out}");
}

#[test]
fn a_deeply_nested_input_target_is_an_error() {
    let target = "a.".repeat(200_000) + "a";
    assert!(evaluate_inputs(&[(target, "1".to_owned())], &Map::new()).is_err());
}
