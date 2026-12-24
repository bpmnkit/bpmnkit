//! The compiled process as a Camunda 8 REST v2 subset (feature `http`), backed by an
//! [`Engine`] of many instances. Errors are `application/problem+json` `ProblemDetail`s; keys
//! are strings; there is no auth and one tenant, `<default>`.
//!
//! | Endpoint | |
//! |---|---|
//! | `GET /v2/topology`, `GET /actuator/health`, `GET /v2/status` | one broker and partition |
//! | `POST /v2/deployments` | accepts the embedded BPMN document (or, without one, the process id); 400 `recompile` otherwise |
//! | `POST /v2/process-instances` | `processDefinitionId`, `variables`, `awaitCompletion`, `requestTimeout` |
//! | `GET /v2/process-instances/{key}`, `POST .../{key}/cancellation` | |
//! | `POST /v2/jobs/activation`, `POST /v2/jobs/{key}/completion\|failure\|error` | external jobs |
//! | `POST /v2/messages/publication\|correlation` | |
//! | `POST /v2/user-tasks/search`, `POST /v2/user-tasks/{key}/completion\|assignment` | |
//! | `POST /v2/process-definitions\|process-instances\|element-instances\|variables\|incidents\|jobs/search` | in-memory `filter` / `sort` / `page{from,limit,after,before}`; operators `$eq $neq $in $exists $like $gt $gte $lt $lte` |
//! | `GET /v2/process-definitions/{key}`, `.../{key}/xml` | the one definition; the embedded BPMN document (404 without) |
//! | `GET /_bpmnkit/meta` | process ids, job types seen, message names, partition, `activeInstances`, `nextTimerAt`, `definitionHash` (for a gateway) |
//!
//! Anything but `GET`, `HEAD` and `OPTIONS` that a browser sends for a page of another origin is
//! refused with 403: a body is read whatever its content type, so such a page needs no CORS
//! answer to start an instance. Clients that send no `Origin` are not affected.
//!
//! Terminal instances stay readable up to `BPMNKIT_RETAIN_TERMINAL` (default 1000); the oldest
//! are evicted from memory and from the state dir.

mod access;
mod instances;
mod jobs;
mod messages;
mod search;
mod system;
mod tasks;
mod util;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use axum::routing::{get, post};
use axum::Router;

use crate::api::Process;
use crate::engine::Engine;

fn partition_from_env() -> u32 {
    std::env::var("BPMNKIT_PARTITION_ID")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
}

/// The API over a fresh [`Engine`] (partition from `BPMNKIT_PARTITION_ID`, default 1) that
/// resumes the snapshots in `store_dir`. Needs a running tokio runtime.
pub fn router<P: Process>(p: Arc<P>, store_dir: Option<PathBuf>) -> Router {
    router_with(Engine::start(p, partition_from_env(), store_dir))
}

/// The API over an existing engine.
pub fn router_with<P: Process>(engine: Arc<Engine<P>>) -> Router {
    Router::new()
        .route("/v2/topology", get(system::topology::<P>))
        .route("/actuator/health", get(system::health))
        .route("/v2/status", get(system::status))
        .route("/v2/deployments", post(system::deployments::<P>))
        .route("/_bpmnkit/meta", get(system::meta::<P>))
        .route("/v2/process-instances", post(instances::create::<P>))
        .route("/v2/process-instances/{key}", get(instances::get::<P>))
        .route(
            "/v2/process-instances/{key}/cancellation",
            post(instances::cancel::<P>),
        )
        .route("/v2/jobs/activation", post(jobs::activate::<P>))
        .route("/v2/jobs/{key}/completion", post(jobs::complete::<P>))
        .route("/v2/jobs/{key}/failure", post(jobs::fail::<P>))
        .route("/v2/jobs/{key}/error", post(jobs::error::<P>))
        .route("/v2/messages/publication", post(messages::publish::<P>))
        .route("/v2/messages/correlation", post(messages::correlate::<P>))
        .route("/v2/user-tasks/search", post(tasks::search::<P>))
        .route(
            "/v2/user-tasks/{key}/completion",
            post(tasks::complete::<P>),
        )
        .route("/v2/user-tasks/{key}/assignment", post(tasks::assign::<P>))
        .route(
            "/v2/process-definitions/search",
            post(search::definitions::<P>),
        )
        .route(
            "/v2/process-definitions/{key}",
            get(search::definition_get::<P>),
        )
        .route(
            "/v2/process-definitions/{key}/xml",
            get(search::definition_xml::<P>),
        )
        .route("/v2/process-instances/search", post(search::instances::<P>))
        .route("/v2/element-instances/search", post(search::elements::<P>))
        .route("/v2/variables/search", post(search::variables::<P>))
        .route("/v2/incidents/search", post(search::incidents::<P>))
        .route("/v2/jobs/search", post(search::jobs::<P>))
        .fallback(system::not_found_any)
        .method_not_allowed_fallback(system::method_not_allowed)
        .layer(axum::middleware::from_fn(access::guard))
        .with_state(engine)
}

/// Serves [`router`] on `addr` until the process ends.
pub async fn serve<P: Process>(
    p: Arc<P>,
    addr: SocketAddr,
    store_dir: Option<PathBuf>,
) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, router(p, store_dir)).await
}

const USAGE: &str = "usage: serve [--addr HOST:PORT] [--state-dir DIR]\n  defaults: env PORT (0.0.0.0:$PORT, else 127.0.0.1:8080), BPMNKIT_STATE_DIR; BPMNKIT_PARTITION_ID (1)";

/// `serve` of a generated `main.rs`: `args` are the arguments after `serve`.
pub async fn main<P: Process>(p: P, args: &[String]) -> ExitCode {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let mut addr =
        env("PORT").map_or_else(|| "127.0.0.1:8080".to_owned(), |p| format!("0.0.0.0:{p}"));
    let mut dir = env("BPMNKIT_STATE_DIR").map(PathBuf::from);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match (a.as_str(), it.next()) {
            ("--addr", Some(v)) => addr = v.clone(),
            ("--state-dir", Some(v)) => dir = Some(PathBuf::from(v)),
            _ => {
                eprintln!("error: bad argument {a:?}\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Ok(addr) = addr.parse::<SocketAddr>() else {
        eprintln!("error: --addr {addr:?} is not host:port\n{USAGE}");
        return ExitCode::from(2);
    };
    eprintln!("listening on {addr}");
    match serve(Arc::new(p), addr, dir).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}
