//! Builder agent: `POST /build` runs `bpmnkit compile … --build`, streams NDJSON progress and uploads the binary.
//!
//! Contract with the compile command (override with `BPMNKIT_BUILDER_CMD`): it is invoked as
//! `<cmd> compile <bpmn> [<dmn>…] --out <dir>/crate --build --profile <p> --target x86_64-unknown-linux-musl`
//! and must write `<dir>/artifact.json` = `{binary, definitionHash, processIds, jobTypes, diagnostics}`
//! (`binary` is an absolute path) before exiting 0.

use axum::{
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::post,
    Router,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::mpsc,
};
use tokio_stream::wrappers::ReceiverStream;

const DEFAULT_TARGET: &str = "x86_64-unknown-linux-musl";
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Clone)]
pub struct Config {
    pub token: String,
    pub cmd: String,
    pub idle_secs: u64,
    /// Cargo target triple; `None` builds for the host (local end-to-end).
    pub target: Option<String>,
}

impl Config {
    pub fn from_env() -> Self {
        Self {
            token: std::env::var("BPMNKIT_BUILD_TOKEN").unwrap_or_default(),
            cmd: std::env::var("BPMNKIT_BUILDER_CMD").unwrap_or_else(|_| "bpmnkit".into()),
            idle_secs: std::env::var("BPMNKIT_IDLE_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(120),
            // `BPMNKIT_BUILD_TARGET=host` (or empty) builds for the host instead of musl.
            target: match std::env::var("BPMNKIT_BUILD_TARGET") {
                Ok(t) if t.is_empty() || t == "host" => None,
                Ok(t) => Some(t),
                Err(_) => Some(DEFAULT_TARGET.into()),
            },
        }
    }
}

pub struct State_ {
    cfg: Config,
    busy: AtomicBool,
    last: Mutex<Instant>,
    http: reqwest::Client,
}

impl State_ {
    /// Zero while a build runs, so the machine is never stopped mid-build.
    pub fn idle_for(&self) -> Duration {
        if self.busy.load(Ordering::SeqCst) {
            return Duration::ZERO;
        }
        self.last.lock().expect("lock").elapsed()
    }
    fn touch(&self) {
        *self.last.lock().expect("lock") = Instant::now();
    }
}

pub fn app(cfg: Config) -> (Router, Arc<State_>) {
    let state = Arc::new(State_ {
        cfg,
        busy: AtomicBool::new(false),
        last: Mutex::new(Instant::now()),
        http: reqwest::Client::new(),
    });
    let router = Router::new()
        .route("/build", post(build))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_token))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .with_state(state.clone());
    (router, state)
}

fn problem(status: StatusCode, title: &str) -> Response {
    let body = json!({"type": "about:blank", "title": title, "status": status.as_u16()});
    (
        status,
        [(header::CONTENT_TYPE, "application/problem+json")],
        body.to_string(),
    )
        .into_response()
}

#[derive(Default)]
struct Form {
    bpmn: Option<Vec<u8>>,
    dmn: Vec<Vec<u8>>,
    profile: Option<String>,
    upload_url: Option<String>,
    upload_token: Option<String>,
}

/// Minimal multipart/form-data reader (buffered; sources are small). Avoids a multer dependency.
fn parse_multipart(content_type: &str, body: &[u8]) -> Option<Form> {
    let boundary = content_type
        .split(';')
        .filter_map(|p| p.trim().strip_prefix("boundary="))
        .next()?
        .trim_matches('"');
    let delim = format!("--{boundary}").into_bytes();
    let mut form = Form::default();
    let mut rest = body;
    while let Some(i) = find(rest, &delim) {
        rest = &rest[i + delim.len()..];
        if rest.starts_with(b"--") {
            break;
        }
        let rest_after = rest.strip_prefix(b"\r\n")?;
        let hdr_end = find(rest_after, b"\r\n\r\n")?;
        let headers = std::str::from_utf8(&rest_after[..hdr_end]).ok()?;
        let data_start = hdr_end + 4;
        let next = find(&rest_after[data_start..], &delim)?;
        let data = rest_after[data_start..data_start + next].strip_suffix(b"\r\n")?;
        let name = headers
            .split(';')
            .filter_map(|p| p.trim().strip_prefix("name=\""))
            .next()?
            .split('"')
            .next()?;
        match name {
            "bpmn" => form.bpmn = Some(data.to_vec()),
            "dmn" => form.dmn.push(data.to_vec()),
            "profile" => form.profile = Some(String::from_utf8_lossy(data).trim().into()),
            "upload_url" => form.upload_url = Some(String::from_utf8_lossy(data).trim().into()),
            "upload_token" => form.upload_token = Some(String::from_utf8_lossy(data).trim().into()),
            _ => {}
        }
        rest = &rest_after[data_start + next..];
    }
    Some(form)
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

/// Checked before the handler, so a caller without the token cannot make the agent buffer a body.
async fn require_token(State(st): State<Arc<State_>>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    // The control plane sends a per-build bearer plus the shared secret in `x-bpmnkit-builder-token`;
    // a caller holding the shared secret as the bearer is accepted too.
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let secret = headers
        .get("x-bpmnkit-builder-token")
        .and_then(|v| v.to_str().ok());
    let authed = !st.cfg.token.is_empty()
        && [bearer, secret]
            .into_iter()
            .flatten()
            .any(|t| ct_eq(t.as_bytes(), st.cfg.token.as_bytes()));
    if !authed {
        return problem(StatusCode::UNAUTHORIZED, "invalid build token");
    }
    next.run(req).await
}

async fn build(State(st): State<Arc<State_>>, headers: HeaderMap, body: Bytes) -> Response {
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let Some(form) = parse_multipart(ct, &body) else {
        return problem(StatusCode::BAD_REQUEST, "malformed multipart body");
    };
    // No fallback to the shared build token for the upload: it would go to whatever
    // `upload_url` the caller named. The Worker always sends a per-build `upload_token`.
    let (Some(bpmn), Some(upload_url), Some(upload_token)) = (
        form.bpmn.clone(),
        form.upload_url.clone(),
        form.upload_token.clone(),
    ) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "bpmn, upload_url and upload_token are required",
        );
    };
    let profile = form.profile.clone().unwrap_or_else(|| "cloud".into());
    if !matches!(profile.as_str(), "cloud" | "release") {
        return problem(StatusCode::BAD_REQUEST, "profile must be cloud or release");
    }
    if st.busy.swap(true, Ordering::SeqCst) {
        return problem(StatusCode::TOO_MANY_REQUESTS, "a build is already running");
    }
    let (tx, rx) = mpsc::channel::<String>(256);
    let st2 = st.clone();
    tokio::spawn(async move {
        let result = run_build(
            &st2,
            &tx,
            bpmn,
            form.dmn,
            &profile,
            &upload_url,
            &upload_token,
        )
        .await;
        let fin = match result {
            Ok(v) => v,
            Err(e) => {
                json!({"status": "failed", "diagnostics": [{"severity": "error", "message": e}]})
            }
        };
        let _ = tx.send(format!("{fin}\n")).await;
        st2.touch();
        st2.busy.store(false, Ordering::SeqCst);
    });
    let stream = ReceiverStream::new(rx).map(Ok::<_, std::convert::Infallible>);
    Response::builder()
        .header(header::CONTENT_TYPE, "application/x-ndjson")
        .body(Body::from_stream(stream))
        .expect("response")
}

use tokio_stream::StreamExt;

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

async fn log(tx: &mpsc::Sender<String>, stream: &str, line: &str) {
    let _ = tx
        .send(format!(
            "{}\n",
            json!({"t": now_ms(), "stream": stream, "line": line})
        ))
        .await;
}

async fn run_build(
    st: &State_,
    tx: &mpsc::Sender<String>,
    bpmn: Vec<u8>,
    dmn: Vec<Vec<u8>>,
    profile: &str,
    upload_url: &str,
    upload_token: &str,
) -> Result<Value, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let root = dir.path();
    let mut args = vec!["compile".to_string()];
    std::fs::write(root.join("process.bpmn"), bpmn).map_err(|e| e.to_string())?;
    args.push(root.join("process.bpmn").display().to_string());
    for (i, d) in dmn.iter().enumerate() {
        let p = root.join(format!("decision{i}.dmn"));
        std::fs::write(&p, d).map_err(|e| e.to_string())?;
        args.push(p.display().to_string());
    }
    args.extend([
        "--out".into(),
        root.join("crate").display().to_string(),
        "--build".into(),
        "--profile".into(),
        profile.into(),
    ]);
    if let Some(t) = &st.cfg.target {
        args.extend(["--target".into(), t.clone()]);
    }
    let mut child = tokio::process::Command::new(&st.cfg.cmd)
        .args(&args)
        .env("BPMNKIT_BUILD_DIR", root)
        // Compiling runs code derived from the upload; it has no use for the agent's secret.
        .env_remove("BPMNKIT_BUILD_TOKEN")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", st.cfg.cmd))?;
    let started = Instant::now();
    let pump = |name: &'static str, r: Box<dyn tokio::io::AsyncRead + Unpin + Send>| {
        let tx = tx.clone();
        async move {
            let mut lines = BufReader::new(r).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                log(&tx, name, &l).await;
            }
        }
    };
    let out = pump("stdout", Box::new(child.stdout.take().expect("piped")));
    let err = pump("stderr", Box::new(child.stderr.take().expect("piped")));
    let (_, _, status) = tokio::join!(out, err, child.wait());
    let status = status.map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("compile exited with {status}"));
    }
    let meta: Value = serde_json::from_slice(
        &std::fs::read(root.join("artifact.json")).map_err(|e| format!("artifact.json: {e}"))?,
    )
    .map_err(|e| format!("artifact.json: {e}"))?;
    let bin = meta["binary"]
        .as_str()
        .ok_or("artifact.json: binary missing")?;
    let bytes = std::fs::read(Path::new(bin)).map_err(|e| format!("binary: {e}"))?;
    let sha = Sha256::digest(&bytes)
        .iter()
        .fold(String::new(), |mut s, b| {
            s.push_str(&format!("{b:02x}"));
            s
        });
    log(
        tx,
        "stdout",
        &format!("uploading {} bytes ({sha})", bytes.len()),
    )
    .await;
    let resp = st
        .http
        .put(upload_url)
        .bearer_auth(upload_token)
        .header("content-type", "application/octet-stream")
        .body(bytes)
        .timeout(UPLOAD_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("upload: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("upload rejected: {}", resp.status()));
    }
    Ok(json!({
        "status": "succeeded",
        "artifact": sha,
        "definitionHash": meta["definitionHash"],
        "processIds": meta.get("processIds").cloned().unwrap_or(json!([])),
        "jobTypes": meta.get("jobTypes").cloned().unwrap_or(json!([])),
        "diagnostics": meta.get("diagnostics").cloned().unwrap_or(json!([])),
        "durationMs": started.elapsed().as_millis() as u64,
    }))
}

/// Equality whose time does not depend on where the inputs differ (the length is not secret).
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod ct_eq_tests {
    use super::ct_eq;

    #[test]
    fn equal_only_for_identical_bytes() {
        assert!(ct_eq(b"secret", b"secret"));
        assert!(!ct_eq(b"secret", b"secreT"));
        assert!(!ct_eq(b"secret", b"secrets"));
        assert!(!ct_eq(b"", b"x"));
    }
}
