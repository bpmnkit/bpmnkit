//! `/chat` over a real socket, with a stand-in `claude` CLI on `PATH`.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use bpmn_proxy::access::AccessPolicy;
use bpmn_proxy::ai_server::{router, AppState};
use bpmn_proxy::bridge::CoreBridge;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// A `claude` that writes its process id to `pid` next to it and never answers.
fn fake_cli() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("fake-cli");
        std::fs::create_dir_all(&dir).unwrap();
        let _ = std::fs::remove_file(dir.join("pid"));
        let bin = dir.join("claude");
        let script = format!(
            "#!/bin/sh\n[ \"$1\" = --version ] && exit 0\necho $$ > {0}/pid.new && mv {0}/pid.new {0}/pid\nexec sleep 60\n",
            dir.display()
        );
        std::fs::write(&bin, script).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{}:{path}", dir.display()));
        dir
    })
}

async fn serve() -> u16 {
    fake_cli();
    let state = AppState {
        bridge: CoreBridge::new(),
        mcp_bin: PathBuf::from("/nonexistent"),
    };
    let app = router(state, AccessPolicy::new(vec![], vec![]));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    port
}

async fn post_chat(port: u16, body: &str) -> TcpStream {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "POST /chat HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(body.as_bytes()).await.unwrap();
    stream
}

/// JSON nested past the parser's depth limit through re-parsed string values.
fn deep_context(layers: usize) -> String {
    let mut nested = "1".to_string();
    for _ in 0..layers {
        let text = format!("{}{nested}{}", "[".repeat(120), "]".repeat(120))
            .replace('\\', "\\u005c")
            .replace('"', "\\u0022");
        nested = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
    }
    format!(r#"{{"messages":[],"context":{nested}}}"#)
}

#[tokio::test(flavor = "multi_thread")]
async fn deep_nesting_is_an_error() {
    let port = serve().await;
    let mut stream = post_chat(port, &deep_context(400)).await;
    let mut head = [0u8; 12];
    stream.read_exact(&mut head).await.unwrap();
    assert_eq!(
        &head[..10],
        b"HTTP/1.1 4",
        "{}",
        String::from_utf8_lossy(&head)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn disconnect_stops_the_cli() {
    let port = serve().await;
    let stream = post_chat(port, r#"{"messages":[{"role":"user","content":"hi"}]}"#).await;
    let pid_file = fake_cli().join("pid");
    let mut pid = None;
    for _ in 0..100 {
        if let Ok(text) = std::fs::read_to_string(&pid_file) {
            pid = Some(text.trim().to_string());
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let pid = pid.expect("the CLI started");
    drop(stream);

    let running = || {
        std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &pid])
            .output()
            .is_ok_and(|o| {
                let stat = String::from_utf8_lossy(&o.stdout).trim().to_string();
                !stat.is_empty() && !stat.starts_with('Z')
            })
    };
    for _ in 0..50 {
        if !running() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let _ = std::process::Command::new("kill").arg(&pid).status();
    panic!("the CLI still runs after the client disconnected");
}
