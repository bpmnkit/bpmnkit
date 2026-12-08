//! `bpmnkit-gateway`: one Camunda 8 REST v2 endpoint in front of several compiled BPMN apps.
//! See `doc/bpmn-to-rust/speed-and-deploy.md` §3.3.

mod backend;
pub mod config;
mod problem;
mod routes;

pub use backend::{Backends, Meta};
pub use config::Config;
pub use routes::{router, router_with_token, State};

use std::sync::Arc;

/// Build the shared state and fetch every backend's meta once.
pub async fn init(cfg: &Config) -> State {
    let backends =
        Arc::new(Backends::new(&cfg.backends).with_flycast_template(&cfg.flycast_template));
    if let Some(u) = &cfg.backends_url {
        backends.pull(u, cfg.backends_token.as_deref()).await;
    }
    backends.refresh().await;
    backends
}

/// Keep metadata fresh; new backends or process versions appear without a gateway restart.
pub fn spawn_refresh(
    state: State,
    every: std::time::Duration,
    pull: Option<(String, Option<String>)>,
) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            if let Some((url, token)) = &pull {
                state.pull(url, token.as_deref()).await;
            }
            state.refresh().await;
        }
    });
}

pub async fn serve(cfg: Config) -> std::io::Result<()> {
    let state = init(&cfg).await;
    spawn_refresh(
        state.clone(),
        cfg.refresh(),
        cfg.backends_url
            .clone()
            .map(|u| (u, cfg.backends_token.clone())),
    );
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", cfg.port)).await?;
    eprintln!(
        "bpmnkit-gateway on :{} -> {} backends",
        cfg.port,
        state.len()
    );
    axum::serve(listener, router_with_token(state, cfg.token.clone())).await
}
