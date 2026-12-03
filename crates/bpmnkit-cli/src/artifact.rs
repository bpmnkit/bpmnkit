//! `artifact.json` for the cloud builder (`crates/bpmnkit-build-agent`): when `BPMNKIT_BUILD_DIR` is
//! set, `bpmnkit compile --build` reports what it built. The definition hash exists only inside the
//! runtime, so the fresh binary is started once and asked at `/_bpmnkit/meta`, the same answer the
//! deployed machine gives.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// `{binary, definitionHash, processIds, jobTypes, diagnostics}` from the runtime's meta document.
pub fn artifact_json(binary: &Path, meta: &Value) -> Result<Value, String> {
    let hash = meta
        .get("definitionHash")
        .and_then(Value::as_str)
        .ok_or("meta has no definitionHash")?;
    Ok(json!({
        "binary": binary,
        "definitionHash": hash,
        "processIds": meta.get("processIds").cloned().unwrap_or_else(|| json!([])),
        "jobTypes": meta.get("jobTypes").cloned().unwrap_or_else(|| json!([])),
        "diagnostics": [],
    }))
}

/// `GET <path>` over plain HTTP/1.0; the JSON body of a 200 answer.
fn get_json(addr: SocketAddr, path: &str) -> Result<Value, String> {
    let mut s =
        TcpStream::connect_timeout(&addr, Duration::from_millis(500)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    write!(s, "GET {path} HTTP/1.0\r\nhost: {addr}\r\n\r\n").map_err(|e| e.to_string())?;
    let mut raw = String::new();
    s.read_to_string(&mut raw).map_err(|e| e.to_string())?;
    let (head, body) = raw.split_once("\r\n\r\n").ok_or("no HTTP response")?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return Err(format!(
            "unexpected response: {}",
            head.lines().next().unwrap_or("")
        ));
    }
    serde_json::from_str(body).map_err(|e| e.to_string())
}

struct Reaper(Child);
impl Drop for Reaper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts `exe serve` on a free loopback port with a scratch state dir and reads `/_bpmnkit/meta`.
pub fn probe(exe: &Path, scratch: &Path) -> Result<Value, String> {
    let port = TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map_err(|e| e.to_string())?
        .port();
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let state = scratch.join("probe-state");
    let child = Command::new(exe)
        .args(["serve", "--addr", &addr.to_string(), "--state-dir"])
        .arg(&state)
        // The agent's environment (PORT, state dir) must not leak into the probe.
        .env_remove("PORT")
        .env_remove("BPMNKIT_STATE_DIR")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{}: {e}", exe.display()))?;
    let mut guard = Reaper(child);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match get_json(addr, "/_bpmnkit/meta") {
            Ok(v) => return Ok(v),
            Err(e) => {
                if matches!(guard.0.try_wait(), Ok(Some(_))) {
                    return Err("the built binary exited before answering /_bpmnkit/meta (compiled without --http?)".into());
                }
                if Instant::now() > deadline {
                    return Err(format!("meta probe timed out: {e}"));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// Probes `exe` and writes `<dir>/artifact.json`.
pub fn write(dir: &Path, exe: &Path) -> Result<(), String> {
    let meta = probe(exe, dir)?;
    let doc = artifact_json(exe, &meta)?;
    let path = dir.join("artifact.json");
    std::fs::write(&path, doc.to_string()).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artifact_json_carries_the_runtime_meta() {
        let meta = json!({"processIds": ["p"], "jobTypes": ["j"], "definitionHash": "abc", "partitionId": 1});
        let doc = artifact_json(Path::new("/x/bin"), &meta).unwrap();
        assert_eq!(
            doc,
            json!({"binary": "/x/bin", "definitionHash": "abc", "processIds": ["p"], "jobTypes": ["j"], "diagnostics": []})
        );
    }

    #[test]
    fn artifact_json_requires_a_hash() {
        assert!(artifact_json(Path::new("/x"), &json!({"processIds": []})).is_err());
    }

    #[test]
    fn get_json_reads_a_200_body_and_rejects_others() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            for reply in [
                "HTTP/1.1 200 OK\r\n\r\n{\"a\":1}",
                "HTTP/1.1 404 Not Found\r\n\r\n{}",
            ] {
                let (mut c, _) = l.accept().unwrap();
                // Read the whole request first: closing with unread bytes sends RST, and the
                // client then sees "connection reset" instead of the reply.
                let mut req = Vec::new();
                let mut buf = [0u8; 512];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match c.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&buf[..n]),
                    }
                }
                let _ = c.write_all(reply.as_bytes());
            }
        });
        assert_eq!(get_json(addr, "/m").unwrap(), json!({"a": 1}));
        assert!(get_json(addr, "/m").is_err());
        t.join().unwrap();
    }

    #[test]
    fn probe_reports_a_binary_that_exits_at_once() {
        let d = tempfile::tempdir().unwrap();
        let err = probe(Path::new("/bin/false"), d.path()).unwrap_err();
        assert!(err.contains("exited"), "{err}");
    }
}
