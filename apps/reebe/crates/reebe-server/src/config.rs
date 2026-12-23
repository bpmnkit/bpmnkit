use reebe_api::AuthConfig;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct Config {
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    pub engine: EngineConfig,
    /// Authentication configuration. Disabled by default.
    #[serde(default)]
    pub auth: AuthConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ServerConfig {
    /// The address to listen on. Anything but a loopback address lets other machines in.
    pub host: String,
    pub port: u16,
    /// Browser origins that may use the REST API, besides bpmnkit.com, Studio, the desktop
    /// app and loopback ones. `*` allows every website.
    #[serde(default)]
    pub allowed_origins: Vec<String>,
    /// `Host` names the REST API answers to, besides loopback ones. Only when this is set
    /// are the names checked on a server that does not listen on a loopback address.
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 8080,
            allowed_origins: Vec::new(),
            allowed_hosts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DatabaseConfig {
    pub url: String,
    pub max_connections: u32,
    /// Optional read replica URL. When set, read-only API handlers route
    /// queries here to keep the primary dedicated to engine writes.
    #[serde(default)]
    pub replica_url: Option<String>,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            url: "postgres://reebe:reebe@localhost:5432/reebe".to_string(),
            max_connections: 20,
            replica_url: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EngineConfig {
    pub partition_count: u32,
    pub node_id: u32,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            partition_count: 1,
            node_id: 0,
        }
    }
}

impl From<&DatabaseConfig> for reebe_db::DbConfig {
    fn from(c: &DatabaseConfig) -> Self {
        reebe_db::DbConfig {
            url: c.url.clone(),
            max_connections: c.max_connections,
            min_connections: 2,
            connection_timeout_secs: 30,
        }
    }
}
