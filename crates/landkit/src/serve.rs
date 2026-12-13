//! `serve`: live viewer over `std::net` and SSE (S11). Binds 127.0.0.1 only; one thread per
//! connection; a poller compares file mtimes every 300 ms and bumps a version the `/events`
//! streams watch.

use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use landkit_core::secret::Redacted;

use crate::html::{page, payload, payload_json};
use crate::load::{analysis, find_files, load};

const POLL: Duration = Duration::from_millis(300);

type Stamp = Vec<(String, Option<SystemTime>, u64)>;

fn stamp(root: &Path) -> Stamp {
    let mut out = vec![];
    for ext in [".land", ".bpmn"] {
        for p in find_files(root, ext).unwrap_or_default() {
            let m = fs::metadata(root.join(&p)).ok();
            out.push((
                p,
                m.as_ref().and_then(|m| m.modified().ok()),
                m.map_or(0, |m| m.len()),
            ));
        }
    }
    out
}

/// Binds and starts serving in background threads; returns the port (useful with `port` 0).
pub fn start(root: PathBuf, port: u16) -> io::Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let port = listener.local_addr()?.port();
    let version = Arc::new(AtomicU64::new(0));
    {
        let (root, version) = (root.clone(), version.clone());
        thread::spawn(move || {
            let mut last = stamp(&root);
            loop {
                thread::sleep(POLL);
                let now = stamp(&root);
                if now != last {
                    last = now;
                    version.fetch_add(1, Ordering::SeqCst);
                }
            }
        });
    }
    let live = Arc::new(AtomicUsize::new(0));
    thread::spawn(move || {
        for mut conn in listener.incoming().flatten() {
            // One thread per connection (SSE holds its thread), so bound them: past the cap
            // the connection is refused instead of spawning without limit.
            // A stalled peer must not pin a thread (and a slot) in a blocked write.
            let _ = conn.set_write_timeout(Some(WRITE_TIMEOUT));
            let _ = conn.set_read_timeout(Some(HEAD_DEADLINE));
            let Some(slot) = Slot::acquire(&live, MAX_CONNS) else {
                let _ = respond(&mut conn, "503 Service Unavailable", "text/plain", "busy\n");
                continue;
            };
            let (root, version) = (root.clone(), version.clone());
            thread::spawn(move || {
                // Moved in so the drop releases the slot even if `handle` panics.
                let _slot = slot;
                let _ = handle(conn, &root, &version, port);
            });
        }
    });
    Ok(port)
}

/// Blocks forever (until the process is stopped).
pub fn serve(root: PathBuf, port: u16) -> io::Result<()> {
    let port = start(root, port)?;
    crate::out::stderr(&Redacted::new(&format!(
        "landkit: serving http://127.0.0.1:{port}  (Ctrl-C to stop)\n"
    )));
    loop {
        thread::park();
    }
}

/// Every HTTP body passes here, redacted like stdout.
/// Redaction keeps byte lengths, so `Content-Length` holds for the masked body.
fn respond(s: &mut TcpStream, status: &str, ctype: &str, body: &str) -> io::Result<()> {
    let text = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    crate::out::send(s, &Redacted::new(&text))
}

/// Only loopback names with our own port: a rebinding page reaches 127.0.0.1 under its own host.
fn host_ok(host: &str, port: u16) -> bool {
    let Some((name, p)) = host.trim().rsplit_once(':') else {
        return false;
    };
    p == port.to_string() && matches!(name, "localhost" | "127.0.0.1" | "[::1]")
}

/// Concurrent connections served at once.
const MAX_CONNS: usize = 64;
/// Longest a single response write may block on a peer that stopped reading.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// One of the `MAX_CONNS` connection slots; released on drop so a panicking handler cannot
/// leak it (a leaked slot would turn into permanent 503s after enough panics).
struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn acquire(live: &Arc<AtomicUsize>, max: usize) -> Option<Slot> {
        if live.fetch_add(1, Ordering::SeqCst) >= max {
            live.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Slot(live.clone()))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Header lines read before the request is dropped.
const MAX_HEADERS: usize = 100;

/// Cap per request/header line; the read timeout alone does not bound memory.
const MAX_HEAD: u64 = 16 << 10;

/// The whole request head must arrive within this; a per-read timeout alone lets a client that
/// sends one byte at a time hold a slot for `MAX_HEADERS × timeout`.
const HEAD_DEADLINE: Duration = Duration::from_secs(5);

/// A stream whose every read waits at most what is left of one overall deadline. `read_line`
/// loops over reads, so a check around it would never run while bytes keep trickling in.
struct Bounded {
    s: TcpStream,
    deadline: Instant,
}

impl Read for Bounded {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.s.set_read_timeout(Some(left))?;
        self.s.read(buf)
    }
}

fn handle(mut s: TcpStream, root: &Path, version: &AtomicU64, port: u16) -> io::Result<()> {
    let deadline = Instant::now() + HEAD_DEADLINE;
    let mut r = BufReader::new(Bounded {
        s: s.try_clone()?,
        deadline,
    });
    let mut line = String::new();
    (&mut r).take(MAX_HEAD).read_line(&mut line)?;
    let mut host_good = false;
    for _ in 0..MAX_HEADERS {
        let mut h = String::new();
        if (&mut r).take(MAX_HEAD).read_line(&mut h)? == 0 || h == "\r\n" || h == "\n" {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.eq_ignore_ascii_case("host") {
                host_good = host_ok(v, port);
            }
        }
    }
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let path = target.split(['?', '#']).next().unwrap_or("");
    if !host_good {
        return respond(&mut s, "403 Forbidden", "text/plain", "bad Host header\n");
    }
    if method != "GET" {
        return respond(&mut s, "405 Method Not Allowed", "text/plain", "GET only\n");
    }
    match path {
        "/" | "/index.html" => match payload_of(root) {
            Ok(p) => respond(&mut s, "200 OK", "text/html; charset=utf-8", &page(&p)),
            Err(m) => respond(&mut s, "500 Internal Server Error", "text/plain", &m),
        },
        "/data.json" => match payload_of(root) {
            Ok(p) => respond(&mut s, "200 OK", "application/json", &payload_json(&p)),
            Err(m) => respond(&mut s, "500 Internal Server Error", "text/plain", &m),
        },
        "/events" => events(s, version),
        "/favicon.ico" => respond(&mut s, "204 No Content", "image/x-icon", ""),
        _ => respond(&mut s, "404 Not Found", "text/plain", "not found\n"),
    }
}

fn payload_of(root: &Path) -> Result<serde_json::Value, String> {
    let ws = load(root).map_err(|_| format!("no .land file under {}\n", root.display()))?;
    Ok(payload(&analysis(root, &ws), true))
}

fn events(mut s: TcpStream, version: &AtomicU64) -> io::Result<()> {
    let send = |s: &mut TcpStream, text: &str| crate::out::send(s, &Redacted::new(text));
    send(
        &mut s,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n: ok\r\n\r\n",
    )?;
    let mut seen = version.load(Ordering::SeqCst);
    let mut idle = 0u32;
    loop {
        thread::sleep(Duration::from_millis(100));
        let v = version.load(Ordering::SeqCst);
        if v != seen {
            seen = v;
            idle = 0;
            send(&mut s, &format!("event: reload\r\ndata: {v}\r\n\r\n"))?;
        } else {
            idle += 1;
            // Heartbeat: also how a closed browser tab ends this thread.
            if idle.is_multiple_of(150) {
                send(&mut s, ": ping\r\n\r\n")?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_is_released_when_the_handler_panics() {
        let live = Arc::new(AtomicUsize::new(0));
        let slot = Slot::acquire(&live, 1).expect("free slot");
        assert!(Slot::acquire(&live, 1).is_none(), "cap enforced");
        assert_eq!(live.load(Ordering::SeqCst), 1);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _slot = slot;
            panic!("handler boom");
        }));
        assert!(r.is_err());
        assert_eq!(live.load(Ordering::SeqCst), 0, "slot leaked by the panic");
        assert!(Slot::acquire(&live, 1).is_some());
    }
}
