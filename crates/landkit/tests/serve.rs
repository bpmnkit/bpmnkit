//! `serve` (S11): page, data, SSE reload, loopback only.
mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use common::detailed;
use serde_json::Value;

fn get(port: u16, path: &str) -> (String, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (h, b) = out.split_once("\r\n\r\n").unwrap();
    (h.to_string(), b.to_string())
}

#[test]
fn page_and_data_are_live() {
    let d = detailed();
    let port = landkit::serve::start(d.path().to_path_buf(), 0).unwrap();
    assert_ne!(port, 0);
    let (h, body) = get(port, "/");
    assert!(h.starts_with("HTTP/1.1 200"), "{h}");
    assert!(h.contains("text/html"));
    assert!(body.contains("id=\"lk-app\""));
    assert!(body.contains("\"live\":true"));
    let (h, body) = get(port, "/data.json");
    assert!(h.contains("application/json"));
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["live"], true);
    assert!(v["views"]["index"]["svg"].is_string());
    assert!(get(port, "/nope").0.starts_with("HTTP/1.1 404"));
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(s, "POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    assert!(out.starts_with("HTTP/1.1 405"));
}

#[test]
fn reload_event_after_a_file_change() {
    let d = detailed();
    let port = landkit::serve::start(d.path().to_path_buf(), 0).unwrap();
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut w = s.try_clone().unwrap();
    write!(w, "GET /events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
    let mut r = BufReader::new(s);
    let mut line = String::new();
    r.read_line(&mut line).unwrap();
    assert!(line.starts_with("HTTP/1.1 200"));
    // Let the poller take its first snapshot, then change a file (size changes with it).
    std::thread::sleep(Duration::from_millis(700));
    let f = d.path().join("main.land");
    let t = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, format!("{t}\n# changed\n")).unwrap();
    let start = Instant::now();
    loop {
        line.clear();
        r.read_line(&mut line).expect("event within timeout");
        if line.starts_with("event: reload") {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}

#[test]
fn binds_loopback_only() {
    let d = detailed();
    let port = landkit::serve::start(d.path().to_path_buf(), 0).unwrap();
    // Find this host's non-loopback address (a UDP connect sends nothing); skip when it has none.
    let ip = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|u| u.connect("192.0.2.1:9").map(|()| u))
        .and_then(|u| u.local_addr())
        .map(|a| a.ip())
        .ok()
        .filter(|ip| !ip.is_loopback() && !ip.is_unspecified());
    let Some(ip) = ip else { return };
    let r = TcpStream::connect_timeout(&(ip, port).into(), Duration::from_millis(500));
    assert!(r.is_err(), "reachable on {ip}: server is not loopback-only");
}

#[test]
fn foreign_host_header_is_forbidden() {
    let d = detailed();
    let port = landkit::serve::start(d.path().to_path_buf(), 0).unwrap();
    let req = |host: &str| {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET /data.json HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    };
    for h in [
        "evil.example",
        "evil.example:1",
        "localhost.evil.com",
        "127.0.0.1:1",
    ] {
        assert!(req(h).starts_with("HTTP/1.1 403"), "{h}");
    }
    for h in [
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
    ] {
        assert!(req(&h).starts_with("HTTP/1.1 200"), "{h}");
    }
}

#[test]
fn connections_are_capped() {
    let d = detailed();
    let port = landkit::serve::start(d.path().to_path_buf(), 0).unwrap();
    // Idle sockets hold a handler thread each until the read timeout.
    let held: Vec<TcpStream> = (0..80)
        .map(|_| TcpStream::connect(("127.0.0.1", port)).unwrap())
        .collect();
    std::thread::sleep(Duration::from_millis(300));
    let mut busy = 0;
    for mut s in held {
        s.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        if out.starts_with("HTTP/1.1 503") {
            busy += 1;
        }
    }
    assert!(busy > 0, "no connection was refused");
}

#[test]
fn trickled_request_head_is_dropped_at_the_deadline() {
    let d = detailed();
    let port = landkit::serve::start(d.path().to_path_buf(), 0).unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    let start = Instant::now();
    s.write_all(b"GET / HTTP/1.1\r\nX-Slow: ").unwrap();
    // One byte every 400 ms never trips a per-read timeout; the head deadline must close it.
    let closed = loop {
        if start.elapsed() > Duration::from_secs(9) {
            break false;
        }
        std::thread::sleep(Duration::from_millis(400));
        if s.write_all(b"x").is_err() {
            break true;
        }
        let mut b = [0u8; 64];
        if matches!(s.read(&mut b), Ok(0)) {
            break true;
        }
    };
    assert!(closed, "a trickling client still holds its slot after 9 s");
}
