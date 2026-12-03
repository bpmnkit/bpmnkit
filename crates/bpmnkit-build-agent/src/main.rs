use bpmnkit_build_agent::{app, Config};
use std::time::Duration;

#[tokio::main]
async fn main() {
    let cfg = Config::from_env();
    let idle = cfg.idle_secs;
    let port = std::env::var("PORT").unwrap_or_else(|_| "8080".into());
    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}"))
        .await
        .expect("bind");
    let (router, state) = app(cfg);
    // Exiting stops the Fly machine (restart policy "no"), so an idle builder costs only storage.
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if state.idle_for() >= Duration::from_secs(idle) {
                std::process::exit(0);
            }
        }
    });
    axum::serve(listener, router).await.expect("serve");
}
