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
    /// Bearer token required on every request except `GET /actuator/health`.
    pub token: Option<String>,
    /// Control-plane backend list, polled with ETag (`http://` or `https://`).
    pub backends_url: Option<String>,
    /// Bearer token sent to `backends_url`.
    pub backends_token: Option<String>,
    /// Flycast URL of a per-process app for `/_bpmnkit/backends/{app}`; `{app}` is replaced.
    pub flycast_template: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            backends: vec![],
            port: 8080,
            refresh_secs: 10,
            token: None,
            backends_url: None,
            backends_token: None,
            flycast_template: "http://{app}.flycast:8080".into(),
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
        let nonempty = |k: &str| get(k).filter(|v| !v.is_empty());
        if let Some(t) = nonempty("BPMNKIT_GATEWAY_TOKEN") {
            c.token = Some(t);
        }
        if let Some(u) = nonempty("BPMNKIT_BACKENDS_URL") {
            c.backends_url = Some(u);
        }
        if let Some(t) = nonempty("BPMNKIT_BACKENDS_TOKEN") {
            c.backends_token = Some(t);
        }
        if let Some(t) = nonempty("BPMNKIT_FLYCAST_TEMPLATE") {
            c.flycast_template = t;
        }
        if let Some(s) = get("BPMNKIT_REFRESH_SECS") {
            c.refresh_secs = s
                .parse()
                .map_err(|_| format!("bad BPMNKIT_REFRESH_SECS {s:?}"))?;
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
        if self.backends.is_empty() && self.backends_url.is_none() {
            return Err(
                "no backends: set BPMNKIT_BACKENDS, BPMNKIT_BACKENDS_URL or backends in the TOML file"
                    .into(),
            );
        }
        if let Some(u) = self
            .backends_url
            .as_ref()
            .filter(|u| !u.starts_with("http://") && !u.starts_with("https://"))
        {
            return Err(format!(
                "backends_url {u:?} must start with http:// or https://"
            ));
        }
        // Flycast is private to Fly (WireGuard), so static backends and the template stay plain http.
        if !self.flycast_template.starts_with("http://") || !self.flycast_template.contains("{app}")
        {
            return Err(format!(
                "flycast_template {:?} must start with http:// and contain {{app}}",
                self.flycast_template
            ));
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

    #[test]
    fn token_and_pull_url() {
        let c = Config::from_env(|k| match k {
            "BPMNKIT_BACKENDS_URL" => Some("http://cp/internal/backends".into()),
            "BPMNKIT_GATEWAY_TOKEN" => Some("s3".into()),
            "BPMNKIT_REFRESH_SECS" => Some("2".into()),
            _ => None,
        })
        .unwrap();
        assert!(c.backends.is_empty());
        assert_eq!(c.token.as_deref(), Some("s3"));
        assert_eq!(c.refresh_secs, 2);
        assert!(Config::from_toml("backends_url='ftp://x'").is_err());
    }

    #[test]
    fn https_backends_url_is_accepted() {
        let c = Config::from_env(|k| {
            (k == "BPMNKIT_BACKENDS_URL").then(|| "https://cp.example/internal/backends".into())
        })
        .unwrap();
        assert_eq!(
            c.backends_url.as_deref(),
            Some("https://cp.example/internal/backends")
        );
    }

    #[test]
    fn flycast_template_default_override_and_validation() {
        let with = |v: &'static str| {
            Config::from_env(move |key| match key {
                "BPMNKIT_BACKENDS" => Some("http://a:1".into()),
                "BPMNKIT_FLYCAST_TEMPLATE" => Some(v.to_string()),
                _ => None,
            })
        };
        let c = Config::from_toml("backends=['http://a:1']").unwrap();
        assert_eq!(c.flycast_template, "http://{app}.flycast:8080");
        assert_eq!(
            with("http://127.0.0.1:9/{app}").unwrap().flycast_template,
            "http://127.0.0.1:9/{app}"
        );
        assert!(with("http://nohost:8080").is_err());
        assert!(with("https://{app}.x").is_err());
    }
}
