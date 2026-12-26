//! Fetches the compiled process binary named by `ARTIFACT_SHA`, caches it under
//! `$BPMNKIT_STATE_DIR/.bin`, verifies the digest, and keeps the previous binary so a rollback
//! (control plane sets the old `ARTIFACT_SHA`) needs no download.

use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

/// For the whole artifact, body included.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

pub struct Config {
    pub sha: String,
    pub url: Option<String>,
    pub token: Option<String>,
    pub state_dir: PathBuf,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let sha = std::env::var("ARTIFACT_SHA").map_err(|_| "ARTIFACT_SHA is not set")?;
        Ok(Self {
            sha,
            url: std::env::var("ARTIFACT_URL").ok(),
            token: std::env::var("ARTIFACT_TOKEN").ok(),
            state_dir: std::env::var("BPMNKIT_STATE_DIR")
                .unwrap_or_else(|_| "/state".into())
                .into(),
        })
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn digest_file(p: &Path) -> std::io::Result<String> {
    Ok(hex(&Sha256::digest(fs::read(p)?)))
}

/// Returns the path of a verified executable for `cfg.sha`, downloading it when not cached.
pub async fn ensure_artifact(cfg: &Config) -> Result<PathBuf, String> {
    // The sha becomes a file name: accept only a hex digest.
    if cfg.sha.len() != 64 || !cfg.sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("ARTIFACT_SHA must be 64 hex characters".into());
    }
    let sha = cfg.sha.to_ascii_lowercase();
    let dir = cfg.state_dir.join(".bin");
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(&sha);
    // A cached file that no longer matches (torn write, disk damage) is refetched, not trusted.
    if path.exists() && digest_file(&path).is_ok_and(|d| d == sha) {
        record(&dir, &sha);
        return Ok(path);
    }
    let url = cfg
        .url
        .as_deref()
        .ok_or("artifact not cached and ARTIFACT_URL is not set")?;
    let mut req = reqwest::Client::new().get(url).timeout(DOWNLOAD_TIMEOUT);
    if let Some(t) = &cfg.token {
        req = req.bearer_auth(t);
    }
    let resp = req.send().await.map_err(|e| format!("download: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("download failed: {}", resp.status()));
    }
    let bytes = resp.bytes().await.map_err(|e| format!("download: {e}"))?;
    let got = hex(&Sha256::digest(&bytes));
    if got != sha {
        return Err(format!("sha256 mismatch: expected {sha}, got {got}"));
    }
    let tmp = dir.join(format!("{sha}.part"));
    fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    record(&dir, &sha);
    Ok(path)
}

/// Tracks `current`/`previous` and deletes every other cached binary.
fn record(dir: &Path, sha: &str) {
    let read = |n: &str| {
        fs::read_to_string(dir.join(n))
            .ok()
            .map(|s| s.trim().to_string())
    };
    let cur = read("current");
    let mut prev = read("previous");
    if cur.as_deref() != Some(sha) {
        prev = cur;
        let _ = fs::write(dir.join("current"), sha);
        if let Some(p) = &prev {
            let _ = fs::write(dir.join("previous"), p);
        }
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let keep = matches!(name.as_str(), "current" | "previous")
            || name == sha
            || prev.as_deref() == Some(name.as_str());
        if !keep {
            let _ = fs::remove_file(e.path());
        }
    }
}
