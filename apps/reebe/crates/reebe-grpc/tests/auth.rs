//! The gRPC gateway asks for the same credentials as the REST API.
//!
//! These tests need PostgreSQL, like the other suites of this crate: they skip themselves
//! unless `REEBE_DATABASE__URL` is set (see `reebe-engine/tests/common/mod.rs`).

// The engine suites' Postgres setup; this suite does not stop or restart engines.
#[path = "../../reebe-engine/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use reebe_api::auth::{basic::hash_password, AuthConfig, AuthMethod, AuthState};
use reebe_db::state::identity::{User, UserRepository};
use reebe_grpc::service::proto::gateway_protocol::{TopologyRequest, TopologyResponse};
use reebe_grpc::GatewayState;
use tonic::transport::Channel;
use tonic::{Code, Request, Status};

async fn serve(auth: AuthConfig) -> Option<Channel> {
    let pool = common::setup_db(5).await?;
    UserRepository::new(&pool)
        .insert(&User {
            username: "ann".into(),
            name: None,
            email: None,
            password_hash: Some(hash_password("right").unwrap()),
            enabled: true,
            created_at: chrono::Utc::now(),
        })
        .await
        .unwrap();
    let state = GatewayState {
        engine: Arc::new(common::start_engine(pool.clone())),
        pool: pool.clone(),
        partition_count: 1,
    };
    let auth = Arc::new(AuthState::new(auth, pool).await);
    // `serve` binds the address itself, so take a free port and give it back.
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    tokio::spawn(reebe_grpc::serve(state, auth, addr));
    let endpoint = Channel::from_shared(format!("http://{addr}")).unwrap();
    for _ in 0..100 {
        if let Ok(channel) = endpoint.connect().await {
            return Some(channel);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the gateway does not listen on {addr}");
}

async fn topology(channel: &Channel, credentials: Option<&str>) -> Result<i32, Status> {
    let mut request = Request::new(TopologyRequest {});
    if let Some(credentials) = credentials {
        let encoded = base64::engine::general_purpose::STANDARD.encode(credentials);
        let value = format!("Basic {encoded}").parse().unwrap();
        request.metadata_mut().insert("authorization", value);
    }
    let mut client = tonic::client::Grpc::new(channel.clone());
    client.ready().await.unwrap();
    let path = "/gateway_protocol.Gateway/Topology".parse().unwrap();
    let codec = tonic::codec::ProstCodec::<TopologyRequest, TopologyResponse>::default();
    let response = client.unary(request, path, codec).await?;
    Ok(response.into_inner().cluster_size)
}

#[tokio::test]
async fn calls_need_credentials_when_authentication_is_on() {
    let auth = AuthConfig {
        enabled: true,
        method: AuthMethod::Basic,
        ..Default::default()
    };
    let Some(channel) = serve(auth).await else {
        return;
    };
    for credentials in [None, Some("ann:wrong"), Some("nobody:right")] {
        let status = topology(&channel, credentials).await.unwrap_err();
        assert_eq!(status.code(), Code::Unauthenticated, "{credentials:?}");
    }
    assert_eq!(topology(&channel, Some("ann:right")).await.unwrap(), 1);
}

#[tokio::test]
async fn calls_need_no_credentials_when_authentication_is_off() {
    let Some(channel) = serve(AuthConfig::default()).await else {
        return;
    };
    assert_eq!(topology(&channel, None).await.unwrap(), 1);
}
