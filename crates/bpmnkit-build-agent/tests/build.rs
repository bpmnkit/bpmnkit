use axum::{body::Bytes, http::HeaderMap, routing::put, Router};
use bpmnkit_build_agent::{app, Config};
use std::{
    os::unix::fs::PermissionsExt,
    sync::{Arc, Mutex},
};
use tokio::net::TcpListener;

async fn serve(r: Router) -> String {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, r).await.unwrap() });
    format!("http://{a}")
}

/// Stub control plane: records uploaded bodies.
async fn stub() -> (String, Arc<Mutex<Vec<Vec<u8>>>>) {
    let got = Arc::new(Mutex::new(vec![]));
    let g = got.clone();
    let r = Router::new()
        .route(
            "/up",
            put(move |b: Bytes| async move {
                g.lock().unwrap().push(b.to_vec());
            }),
        )
        // A real release binary is several MB; axum's default body limit is 2 MB.
        .layer(axum::extract::DefaultBodyLimit::max(64 * 1024 * 1024));
    (format!("{}/up", serve(r).await), got)
}

fn fake_cmd(dir: &std::path::Path, body: &str) -> String {
    let p = dir.join("fake.sh");
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p.display().to_string()
}

fn multipart(upload: &str, profile: &str) -> (String, Vec<u8>) {
    let b = "XBOUND";
    let mut s = String::new();
    for (n, v) in [
        ("bpmn", "<definitions/>"),
        ("dmn", "<d/>"),
        ("profile", profile),
        ("upload_url", upload),
        ("upload_token", "bkb_test"),
    ] {
        s.push_str(&format!(
            "--{b}\r\nContent-Disposition: form-data; name=\"{n}\"\r\n\r\n{v}\r\n"
        ));
    }
    s.push_str(&format!("--{b}--\r\n"));
    (format!("multipart/form-data; boundary={b}"), s.into_bytes())
}

const OK: &str = r#"echo compiling; echo warn >&2
printf 'BIN' > "$BPMNKIT_BUILD_DIR/bin"
printf '{"binary":"%s/bin","definitionHash":"dh","processIds":["p"],"jobTypes":["j"],"diagnostics":[]}' "$BPMNKIT_BUILD_DIR" > "$BPMNKIT_BUILD_DIR/artifact.json""#;

async fn post(base: &str, token: &str, ct: String, body: Vec<u8>) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{base}/build"))
        .bearer_auth(token)
        .header("content-type", ct)
        .body(body)
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn builds_streams_and_uploads() {
    let tmp = tempfile::tempdir().unwrap();
    let (up, got) = stub().await;
    let cfg = Config {
        token: "t".into(),
        cmd: fake_cmd(tmp.path(), OK),
        idle_secs: 60,
        target: Some("x86_64-unknown-linux-musl".into()),
    };
    let base = serve(app(cfg).0).await;
    let (ct, body) = multipart(&up, "cloud");
    let r = post(&base, "t", ct, body).await;
    assert_eq!(r.status(), 200);
    let text = r.text().await.unwrap();
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(lines
        .iter()
        .any(|l| l["stream"] == "stdout" && l["line"] == "compiling"));
    assert!(lines
        .iter()
        .any(|l| l["stream"] == "stderr" && l["line"] == "warn"));
    let fin = lines.last().unwrap();
    assert_eq!(fin["status"], "succeeded");
    assert_eq!(fin["definitionHash"], "dh");
    assert_eq!(fin["artifact"].as_str().unwrap().len(), 64);
    assert_eq!(got.lock().unwrap()[0], b"BIN");
}

#[tokio::test]
async fn failing_compile_reports_failed() {
    let tmp = tempfile::tempdir().unwrap();
    let (up, got) = stub().await;
    let cfg = Config {
        token: "t".into(),
        cmd: fake_cmd(tmp.path(), "echo boom >&2; exit 3"),
        idle_secs: 60,
        target: Some("x86_64-unknown-linux-musl".into()),
    };
    let base = serve(app(cfg).0).await;
    let (ct, body) = multipart(&up, "cloud");
    let text = post(&base, "t", ct, body).await.text().await.unwrap();
    let fin: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(fin["status"], "failed");
    assert!(got.lock().unwrap().is_empty());
}

#[tokio::test]
async fn rejects_bad_token_and_concurrent_build() {
    let tmp = tempfile::tempdir().unwrap();
    let (up, _) = stub().await;
    let cfg = Config {
        token: "t".into(),
        cmd: fake_cmd(tmp.path(), &format!("sleep 1\n{OK}")),
        idle_secs: 60,
        target: Some("x86_64-unknown-linux-musl".into()),
    };
    let base = serve(app(cfg).0).await;
    let (ct, body) = multipart(&up, "cloud");
    assert_eq!(
        post(&base, "bad", ct.clone(), body.clone()).await.status(),
        401
    );
    let first = tokio::spawn({
        let (b, c, d) = (base.clone(), ct.clone(), body.clone());
        async move { post(&b, "t", c, d).await.text().await.unwrap() }
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(
        post(&base, "t", ct.clone(), body.clone()).await.status(),
        429
    );
    assert!(first.await.unwrap().contains("succeeded"));
    // free again afterwards
    assert_eq!(post(&base, "t", ct, body).await.status(), 200);
}

#[tokio::test]
async fn rejects_missing_fields_and_bad_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = Config {
        token: "t".into(),
        cmd: fake_cmd(tmp.path(), OK),
        idle_secs: 60,
        target: Some("x86_64-unknown-linux-musl".into()),
    };
    let base = serve(app(cfg).0).await;
    let (ct, body) = multipart("http://x/up", "debug");
    assert_eq!(post(&base, "t", ct, body).await.status(), 400);
    let ct = "multipart/form-data; boundary=Z".to_string();
    assert_eq!(
        post(&base, "t", ct, b"--Z--\r\n".to_vec()).await.status(),
        400
    );
    // Without upload_token the build token must not be sent to the caller's upload_url.
    let no_token = b"--Z\r\nContent-Disposition: form-data; name=\"bpmn\"\r\n\r\n<d/>\r\n--Z\r\nContent-Disposition: form-data; name=\"upload_url\"\r\n\r\nhttp://x/up\r\n--Z--\r\n";
    let ct = "multipart/form-data; boundary=Z".to_string();
    assert_eq!(post(&base, "t", ct, no_token.to_vec()).await.status(), 400);
}

#[tokio::test]
async fn idle_clock_resets_after_build() {
    let tmp = tempfile::tempdir().unwrap();
    let (up, _) = stub().await;
    let cfg = Config {
        token: "t".into(),
        cmd: fake_cmd(tmp.path(), OK),
        idle_secs: 60,
        target: Some("x86_64-unknown-linux-musl".into()),
    };
    let (router, st) = app(cfg);
    let base = serve(router).await;
    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
    assert!(st.idle_for() >= std::time::Duration::from_secs(1));
    let (ct, body) = multipart(&up, "cloud");
    post(&base, "t", ct, body).await.text().await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(st.idle_for() < std::time::Duration::from_secs(1));
}

/// The real `bpmnkit compile` to a musl binary: needs the musl target and `bpmnkit` on PATH, so it
/// is built only with `--features real-toolchain` (CI: cloud-e2e.yml).
#[cfg(feature = "real-toolchain")]
#[tokio::test]
async fn real_toolchain() {
    let (up, got) = stub().await;
    let cfg = Config {
        token: "t".into(),
        cmd: "bpmnkit".into(),
        idle_secs: 60,
        target: Some("x86_64-unknown-linux-musl".into()),
    };
    let base = serve(app(cfg).0).await;
    let bpmn = std::fs::read_to_string("../../tools/compiled-showcase/order.bpmn").unwrap();
    let b = "B";
    let body = format!(
        "--{b}\r\nContent-Disposition: form-data; name=\"bpmn\"\r\n\r\n{bpmn}\r\n--{b}\r\nContent-Disposition: form-data; name=\"profile\"\r\n\r\ncloud\r\n--{b}\r\nContent-Disposition: form-data; name=\"upload_url\"\r\n\r\n{up}\r\n--{b}\r\nContent-Disposition: form-data; name=\"upload_token\"\r\n\r\nbkb_test\r\n--{b}--\r\n"
    );
    let text = post(
        &base,
        "t",
        format!("multipart/form-data; boundary={b}"),
        body.into_bytes(),
    )
    .await
    .text()
    .await
    .unwrap();
    assert!(text.lines().last().unwrap().contains("succeeded"), "{text}");
    assert!(!got.lock().unwrap().is_empty());
}

/// What the Worker really sends: a per-build bearer, the shared secret in `x-bpmnkit-builder-token`
/// and the upload credential as the `upload_token` field.
#[tokio::test]
async fn accepts_the_workers_shared_secret_header_and_uploads_with_upload_token() {
    let tmp = tempfile::tempdir().unwrap();
    let auth = Arc::new(Mutex::new(vec![]));
    let a = auth.clone();
    let up = format!(
        "{}/up",
        serve(Router::new().route(
            "/up",
            put(move |h: HeaderMap| async move {
                a.lock()
                    .unwrap()
                    .push(h["authorization"].to_str().unwrap().to_string());
            }),
        ))
        .await
    );
    let cfg = Config {
        token: "shared".into(),
        cmd: fake_cmd(tmp.path(), OK),
        idle_secs: 60,
        target: None,
    };
    let base = serve(app(cfg).0).await;
    let (ct, mut body) = multipart(&up, "cloud");
    let tail = b"--XBOUND--\r\n".len();
    body.truncate(body.len() - tail);
    body.extend_from_slice(
        b"--XBOUND\r\nContent-Disposition: form-data; name=\"upload_token\"\r\n\r\nbkb_one\r\n--XBOUND--\r\n",
    );
    let send = |bearer: &str, secret: Option<&str>| {
        let mut r = reqwest::Client::new()
            .post(format!("{base}/build"))
            .bearer_auth(bearer)
            .header("content-type", ct.clone())
            .body(body.clone());
        if let Some(s) = secret {
            r = r.header("x-bpmnkit-builder-token", s);
        }
        r.send()
    };
    assert_eq!(send("bkb_one", Some("wrong")).await.unwrap().status(), 401);
    assert_eq!(send("bkb_one", None).await.unwrap().status(), 401);
    let r = send("bkb_one", Some("shared")).await.unwrap();
    assert_eq!(r.status(), 200);
    assert!(r.text().await.unwrap().contains("succeeded"));
    assert_eq!(auth.lock().unwrap().as_slice(), ["Bearer bkb_one"]);
}

#[tokio::test]
async fn a_bad_token_is_refused_before_the_body_is_read() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let base = serve(
        app(Config {
            token: "t".into(),
            cmd: "true".into(),
            idle_secs: 60,
            target: None,
        })
        .0,
    )
    .await;
    let mut s = tokio::net::TcpStream::connect(base.trim_start_matches("http://"))
        .await
        .unwrap();
    s.write_all(b"POST /build HTTP/1.1\r\nhost: x\r\nauthorization: Bearer no\r\ncontent-length: 1000000\r\n\r\n")
        .await
        .unwrap();
    let mut buf = [0u8; 64];
    let n = tokio::time::timeout(std::time::Duration::from_secs(5), s.read(&mut buf))
        .await
        .expect("answered without the body")
        .unwrap();
    assert!(buf[..n].starts_with(b"HTTP/1.1 401"));
}

#[tokio::test]
async fn the_compile_command_does_not_inherit_the_build_token() {
    let tmp = tempfile::tempdir().unwrap();
    let (up, _) = stub().await;
    // No other test reads this variable; `Config` is built by hand.
    std::env::set_var("BPMNKIT_BUILD_TOKEN", "inherited-value");
    let cfg = Config {
        token: "t".into(),
        cmd: fake_cmd(
            tmp.path(),
            &format!("echo \"token=[$BPMNKIT_BUILD_TOKEN]\"\n{OK}"),
        ),
        idle_secs: 60,
        target: None,
    };
    let base = serve(app(cfg).0).await;
    let (ct, body) = multipart(&up, "cloud");
    let text = post(&base, "t", ct, body).await.text().await.unwrap();
    assert!(text.contains("token=[]"), "{text}");
}
