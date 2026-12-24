//! Zeebe-compatible gRPC gateway for the Reebe workflow engine.
//!
//! Listens on port 26500 (the standard Zeebe gRPC port) and implements
//! the `gateway_protocol.Gateway` service using the same `EngineHandle`
//! and DB pool as the REST API.

// tonic handlers return `Result<_, Status>`; boxing Status everywhere would fight the generated trait signatures.
#![allow(clippy::result_large_err)]

pub mod service;

pub use service::{GatewayService, GatewayState};

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use reebe_api::auth::AuthState;
use tonic::service::Routes;
use tonic::transport::Server;
use tonic::Status;

/// Start the gRPC server on the given address. Calls need the credentials that REST
/// requests need, in the `authorization` metadata.
pub async fn serve(
    state: GatewayState,
    auth: Arc<AuthState>,
    addr: SocketAddr,
) -> Result<(), tonic::transport::Error> {
    use crate::service::proto::gateway_protocol::gateway_server::GatewayServer;
    let router = Routes::new(GatewayServer::new(GatewayService::new(state)))
        .into_axum_router()
        .layer(axum::middleware::from_fn_with_state(auth, authenticate));
    Server::builder()
        .add_routes(Routes::from(router))
        .serve(addr)
        .await
}

/// Refuse a call without valid credentials with `UNAUTHENTICATED`, as Zeebe's gateway does.
async fn authenticate(
    State(auth): State<Arc<AuthState>>,
    mut request: Request,
    next: Next,
) -> Response {
    match auth.authenticate(request.headers()).await {
        Ok(user) => {
            if let Some(user) = user {
                request.extensions_mut().insert(user);
            }
            next.run(request).await
        }
        Err(e) => {
            tracing::warn!(error = %e, "Authentication failed");
            Status::unauthenticated(e.to_string())
                .into_http()
                .map(axum::body::Body::new)
        }
    }
}
