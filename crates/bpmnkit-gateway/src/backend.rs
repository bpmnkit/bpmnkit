//! Backends, their advertised metadata (`GET /_bpmnkit/meta`) and the HTTP client used to reach them.

use axum::http::{HeaderMap, Method, StatusCode};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::{connect::HttpConnector, Client};
use hyper_util::rt::TokioExecutor;
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Meta {
    pub process_ids: Vec<String>,
    pub job_types: Vec<String>,
    pub message_names: Vec<String>,
    pub partition_id: u16,
    /// Absent on old apps: treated as "may have work" so they keep being polled.
    pub active_instances: Option<u64>,
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

pub struct Backend {
    pub url: String,
    meta: RwLock<Option<Meta>>,
    /// Kept for key routes and fan-out, excluded from instance creation and deployments.
    draining: AtomicBool,
    /// Backends from the pulled list that vanished stay in the (append-only) list, disabled,
    /// so indices held across awaits remain valid.
    enabled: AtomicBool,
    pulled: bool,
}

impl Backend {
    pub fn meta(&self) -> Option<Meta> {
        if !self.enabled.load(Ordering::Relaxed) {
            return None;
        }
        self.meta.read().unwrap().clone()
    }

    pub fn draining(&self) -> bool {
        self.draining.load(Ordering::Relaxed)
    }
}

/// `{version, backends:[{url, partitionId, draining}]}` from the control plane.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackendList {
    #[serde(default)]
    backends: Vec<ListedBackend>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListedBackend {
    url: String,
    #[serde(default)]
    draining: bool,
}

pub struct Backends {
    list: RwLock<Vec<Arc<Backend>>>,
    etag: Mutex<Option<String>>,
    client: Client<HttpsConnector<HttpConnector>, Full<Bytes>>,
    rr: AtomicUsize,
    flycast_template: String,
}

impl Backends {
    pub fn new(urls: &[String]) -> Self {
        Self {
            list: RwLock::new(urls.iter().map(|u| Self::entry(u, false)).collect()),
            etag: Mutex::new(None),
            // https only matters for the control-plane pull; backends are plain-http Flycast.
            client: Client::builder(TokioExecutor::new()).build(
                // Explicit provider: workspace feature unification can enable aws-lc-rs as well,
                // and rustls then refuses to pick a process default (panic at startup).
                HttpsConnectorBuilder::new()
                    .with_provider_and_webpki_roots(rustls::crypto::ring::default_provider())
                    .expect("ring supports the default TLS versions")
                    .https_or_http()
                    .enable_http1()
                    .build(),
            ),
            rr: AtomicUsize::new(0),
            flycast_template: "http://{app}.flycast:8080".into(),
        }
    }

    pub fn with_flycast_template(mut self, template: &str) -> Self {
        self.flycast_template = template.to_string();
        self
    }

    /// Base URL of a per-process app (no trailing slash).
    pub fn flycast_url(&self, app: &str) -> String {
        self.flycast_template
            .replace("{app}", app)
            .trim_end_matches('/')
            .to_string()
    }

    /// One request to an absolute URL (pass-through to a Flycast app), bounded by `timeout`.
    pub async fn send_to(
        &self,
        method: Method,
        url: &str,
        headers: &HeaderMap,
        body: Bytes,
        timeout: std::time::Duration,
    ) -> Result<Reply, String> {
        let mut req = axum::http::Request::builder().method(method).uri(url);
        // Never `authorization`: the gateway token must not reach the process app.
        for name in ["content-type", "accept", "last-event-id"] {
            if let Some(v) = headers.get(name) {
                req = req.header(name, v);
            }
        }
        let req = req.body(Full::new(body)).map_err(|e| e.to_string())?;
        let fut = async {
            let resp = self.client.request(req).await.map_err(|e| e.to_string())?;
            let (parts, body) = resp.into_parts();
            let body = body.collect().await.map_err(|e| e.to_string())?.to_bytes();
            Ok(Reply {
                status: parts.status,
                headers: parts.headers,
                body,
            })
        };
        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| "upstream timed out".to_string())?
    }

    fn entry(url: &str, pulled: bool) -> Arc<Backend> {
        Arc::new(Backend {
            url: url.to_string(),
            meta: RwLock::new(None),
            draining: AtomicBool::new(false),
            enabled: AtomicBool::new(true),
            pulled,
        })
    }

    pub fn len(&self) -> usize {
        self.list.read().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn meta_of(&self, idx: usize) -> Option<Meta> {
        self.list.read().unwrap()[idx].meta()
    }

    pub fn url(&self, idx: usize) -> String {
        self.list.read().unwrap()[idx].url.clone()
    }

    fn snapshot(&self) -> Vec<Arc<Backend>> {
        self.list.read().unwrap().clone()
    }

    /// Indices of backends whose meta passes `pred`; backends with no meta yet never match.
    pub fn matching(&self, pred: impl Fn(&Meta) -> bool) -> Vec<usize> {
        self.matching_where(|_, m| pred(m))
    }

    /// Like `matching`, minus draining backends (instance creation, deployments).
    pub fn matching_open(&self, pred: impl Fn(&Meta) -> bool) -> Vec<usize> {
        self.matching_where(|b, m| !b.draining() && pred(m))
    }

    fn matching_where(&self, pred: impl Fn(&Backend, &Meta) -> bool) -> Vec<usize> {
        self.snapshot()
            .iter()
            .enumerate()
            .filter(|(_, b)| b.meta().is_some_and(|m| pred(b, &m)))
            .map(|(i, _)| i)
            .collect()
    }

    pub fn by_partition(&self, p: u16) -> Option<usize> {
        self.matching(|m| m.partition_id == p).first().copied()
    }

    /// Round-robin over candidates (instance creation spreads across partitions).
    pub fn pick(&self, cands: &[usize]) -> Option<usize> {
        if cands.is_empty() {
            return None;
        }
        Some(cands[self.rr.fetch_add(1, Ordering::Relaxed) % cands.len()])
    }

    pub async fn refresh(&self) {
        for (i, b) in self.snapshot().into_iter().enumerate() {
            let fetched = match self
                .send(
                    i,
                    Method::GET,
                    "/_bpmnkit/meta",
                    &HeaderMap::new(),
                    Bytes::new(),
                )
                .await
            {
                Ok(r) if r.status.is_success() => serde_json::from_slice::<Meta>(&r.body).ok(),
                _ => None,
            };
            // A backend that stops answering is dropped from routing until it returns.
            *b.meta.write().unwrap() = fetched;
        }
    }

    /// Poll the control plane's backend list (`http://` or `https://`).
    /// Returns true when the list changed. `304` and any failure keep the current list.
    pub async fn pull(&self, url: &str, token: Option<&str>) -> bool {
        let mut req = axum::http::Request::builder().method(Method::GET).uri(url);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        if let Some(e) = self.etag.lock().unwrap().clone() {
            req = req.header("if-none-match", e);
        }
        let Ok(req) = req.body(Full::new(Bytes::new())) else {
            return false;
        };
        let Ok(resp) = self.client.request(req).await else {
            return false;
        };
        let (parts, body) = resp.into_parts();
        if !parts.status.is_success() {
            return false;
        }
        let Ok(body) = body.collect().await.map(|b| b.to_bytes()) else {
            return false;
        };
        let Ok(list) = serde_json::from_slice::<BackendList>(&body) else {
            return false;
        };
        self.apply(&list);
        *self.etag.lock().unwrap() = parts
            .headers
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        true
    }

    fn apply(&self, l: &BackendList) {
        let mut list = self.list.write().unwrap();
        for b in list.iter().filter(|b| b.pulled) {
            let listed = l.backends.iter().find(|x| trim(&x.url) == b.url);
            b.enabled.store(listed.is_some(), Ordering::Relaxed);
            b.draining
                .store(listed.is_some_and(|x| x.draining), Ordering::Relaxed);
        }
        for x in &l.backends {
            let u = trim(&x.url);
            if !list.iter().any(|b| b.url == u) {
                let e = Self::entry(&u, true);
                e.draining.store(x.draining, Ordering::Relaxed);
                list.push(e);
            }
        }
    }

    pub async fn send(
        &self,
        idx: usize,
        method: Method,
        path_and_query: &str,
        headers: &HeaderMap,
        body: Bytes,
    ) -> Result<Reply, String> {
        let mut req = axum::http::Request::builder().method(method).uri(format!(
            "{}{}",
            self.url(idx),
            path_and_query
        ));
        // Only what the C8 API needs; hop-by-hop and host headers must not be forwarded.
        for name in ["content-type", "authorization", "accept"] {
            if let Some(v) = headers.get(name) {
                req = req.header(name, v);
            }
        }
        let req = req.body(Full::new(body)).map_err(|e| e.to_string())?;
        let resp = self.client.request(req).await.map_err(|e| e.to_string())?;
        let (parts, body) = resp.into_parts();
        let body = body.collect().await.map_err(|e| e.to_string())?.to_bytes();
        Ok(Reply {
            status: parts.status,
            headers: parts.headers,
            body,
        })
    }
}

fn trim(u: &str) -> String {
    u.trim().trim_end_matches('/').to_string()
}
