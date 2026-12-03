use axum::{routing::get, Router};
use bpmnkit_runner::{ensure_artifact, Config};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

async fn serve(body: &'static [u8], hits: Arc<AtomicUsize>) -> String {
    let r = Router::new().route(
        "/a",
        get(move || async move {
            hits.fetch_add(1, Ordering::SeqCst);
            body
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, r).await.unwrap() });
    format!("http://{a}/a")
}

fn cfg(sha: String, url: Option<String>, dir: &Path) -> Config {
    Config {
        sha,
        url,
        token: Some("tok".into()),
        state_dir: dir.into(),
    }
}

const S1: &[u8] = b"#!/bin/sh\necho v1 \"$@\"\n";
const S2: &[u8] = b"#!/bin/sh\necho v2 \"$@\"\n";

#[tokio::test]
async fn downloads_verifies_and_caches() {
    let d = tempfile::tempdir().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let url = serve(S1, hits.clone()).await;
    let p = ensure_artifact(&cfg(sha(S1), Some(url.clone()), d.path()))
        .await
        .unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), S1);
    ensure_artifact(&cfg(sha(S1), Some(url), d.path()))
        .await
        .unwrap();
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "second start must hit the cache"
    );
}

#[tokio::test]
async fn rejects_sha_mismatch_and_leaves_nothing() {
    let d = tempfile::tempdir().unwrap();
    let url = serve(S1, Arc::default()).await;
    let want = sha(S2);
    let e = ensure_artifact(&cfg(want.clone(), Some(url), d.path()))
        .await
        .unwrap_err();
    assert!(e.contains("mismatch"), "{e}");
    assert!(!d.path().join(".bin").join(&want).exists());
}

#[tokio::test]
async fn corrupt_cache_is_refetched() {
    let d = tempfile::tempdir().unwrap();
    let url = serve(S1, Arc::default()).await;
    let p = ensure_artifact(&cfg(sha(S1), Some(url.clone()), d.path()))
        .await
        .unwrap();
    std::fs::write(&p, b"junk").unwrap();
    ensure_artifact(&cfg(sha(S1), Some(url), d.path()))
        .await
        .unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), S1);
}

#[tokio::test]
async fn keeps_previous_binary_for_rollback() {
    let d = tempfile::tempdir().unwrap();
    let u1 = serve(S1, Arc::default()).await;
    let u2 = serve(S2, Arc::default()).await;
    let p1 = ensure_artifact(&cfg(sha(S1), Some(u1), d.path()))
        .await
        .unwrap();
    let p2 = ensure_artifact(&cfg(sha(S2), Some(u2), d.path()))
        .await
        .unwrap();
    assert!(p1.exists() && p2.exists());
    // Rollback: old sha, no URL needed.
    assert_eq!(
        ensure_artifact(&cfg(sha(S1), None, d.path()))
            .await
            .unwrap(),
        p1
    );
    // A third version evicts the oldest only.
    let s3: &'static [u8] = b"#!/bin/sh\necho v3\n";
    let u3 = serve(s3, Arc::default()).await;
    let p3 = ensure_artifact(&cfg(sha(s3), Some(u3), d.path()))
        .await
        .unwrap();
    assert!(p3.exists() && p1.exists() && !p2.exists());
}

#[tokio::test]
async fn bad_sha_is_rejected() {
    let d = tempfile::tempdir().unwrap();
    assert!(ensure_artifact(&cfg("../x".into(), None, d.path()))
        .await
        .is_err());
    assert!(ensure_artifact(&cfg(sha(S1), None, d.path()))
        .await
        .is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn binary_execs_artifact_with_serve() {
    let d = tempfile::tempdir().unwrap();
    let url = serve(S1, Arc::default()).await;
    let out = tokio::task::spawn_blocking({
        let dir = d.path().to_path_buf();
        let s = sha(S1);
        move || {
            std::process::Command::new(env!("CARGO_BIN_EXE_bpmnkit-runner"))
                .env("ARTIFACT_SHA", s)
                .env("ARTIFACT_URL", url)
                .env("ARTIFACT_TOKEN", "t")
                .env("BPMNKIT_STATE_DIR", dir)
                .output()
                .unwrap()
        }
    })
    .await
    .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "v1 serve");
}
