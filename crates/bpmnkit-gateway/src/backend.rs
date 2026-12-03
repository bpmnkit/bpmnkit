//! Backends, their advertised metadata (`GET /_bpmnkit/meta`) and the HTTP client used to reach them.

use axum::http::{HeaderMap, Method, StatusCode};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper_util::client::legacy::{connect::HttpConnector, Client};
use hyper_util::rt::TokioExecutor;
use serde::Deserialize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::RwLock;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Meta {
    pub process_ids: Vec<String>,
    pub job_types: Vec<String>,
    pub message_names: Vec<String>,
    pub partition_id: u16,
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

pub struct Backend {
    pub url: String,
    meta: RwLock<Option<Meta>>,
}

impl Backend {
    pub fn meta(&self) -> Option<Meta> {
        self.meta.read().unwrap().clone()
    }
}

pub struct Backends {
    list: Vec<Backend>,
    client: Client<HttpConnector, Full<Bytes>>,
    rr: AtomicUsize,
}

impl Backends {
    pub fn new(urls: &[String]) -> Self {
        Self {
            list: urls
                .iter()
                .map(|u| Backend {
                    url: u.clone(),
                    meta: RwLock::new(None),
                })
                .collect(),
            client: Client::builder(TokioExecutor::new()).build_http(),
            rr: AtomicUsize::new(0),
        }
    }

    pub fn all(&self) -> &[Backend] {
        &self.list
    }

    /// Indices of backends whose meta passes `pred`; backends with no meta yet never match.
    pub fn matching(&self, pred: impl Fn(&Meta) -> bool) -> Vec<usize> {
        (0..self.list.len())
            .filter(|&i| self.list[i].meta().is_some_and(|m| pred(&m)))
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
        for (i, b) in self.list.iter().enumerate() {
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

    pub async fn send(
        &self,
        idx: usize,
        method: Method,
        path_and_query: &str,
        headers: &HeaderMap,
        body: Bytes,
    ) -> Result<Reply, String> {
        let mut req = axum::http::Request::builder()
            .method(method)
            .uri(format!("{}{}", self.list[idx].url, path_and_query));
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
