//! Gateway config: `BPMNKIT_BACKENDS=http://a:8080,http://b:8080` or a TOML file
//! (`BPMNKIT_GATEWAY_CONFIG=gateway.toml`: `backends = [...]`, `port`, `refresh_secs`).

use serde::Deserialize;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Config {
    pub backends: Vec<String>,
    pub port: u16,
    pub refresh_secs: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            backends: vec![],
            port: 8080,
            refresh_secs: 10,
        }
    }
}

impl Config {
    pub fn refresh(&self) -> Duration {
        Duration::from_secs(self.refresh_secs.max(1))
    }

    pub fn from_toml(text: &str) -> Result<Self, String> {
        let mut c: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        c.normalize();
        c.validate()
    }

    /// `get` abstracts the environment so tests need no process-global state.
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let mut c = match get("BPMNKIT_GATEWAY_CONFIG") {
            Some(path) => Self::from_toml(
                &std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?,
            )?,
            None => Config::default(),
        };
        if let Some(list) = get("BPMNKIT_BACKENDS") {
            c.backends = list.split(',').map(str::to_string).collect();
        }
        if let Some(p) = get("PORT") {
            c.port = p.parse().map_err(|_| format!("bad PORT {p:?}"))?;
        }
        c.normalize();
        c.validate()
    }

    fn normalize(&mut self) {
        for b in &mut self.backends {
            *b = b.trim().trim_end_matches('/').to_string();
        }
        self.backends.retain(|b| !b.is_empty());
    }

    fn validate(self) -> Result<Self, String> {
        if self.backends.is_empty() {
            return Err("no backends: set BPMNKIT_BACKENDS or backends in the TOML file".into());
        }
        if let Some(b) = self.backends.iter().find(|b| !b.starts_with("http://")) {
            return Err(format!("backend {b:?} must start with http://"));
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_list_is_trimmed() {
        let c = Config::from_env(|k| {
            (k == "BPMNKIT_BACKENDS").then(|| " http://a:1/ , http://b:2".to_string())
        })
        .unwrap();
        assert_eq!(c.backends, ["http://a:1", "http://b:2"]);
        assert_eq!(c.port, 8080);
    }

    #[test]
    fn toml_and_errors() {
        let c = Config::from_toml("backends=['http://a:1']\nport=9000").unwrap();
        assert_eq!(c.port, 9000);
        assert!(Config::from_toml("port=1").is_err());
        assert!(Config::from_toml("backends=['https://a']").is_err());
    }
}
