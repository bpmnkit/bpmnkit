use bpmnkit_runner::{ensure_artifact, Config};
use std::process::Command;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let cfg = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("bpmnkit-runner: {e}");
            std::process::exit(2);
        }
    };
    let bin = match ensure_artifact(&cfg).await {
        Ok(b) => b,
        Err(e) => {
            eprintln!("bpmnkit-runner: {e}");
            std::process::exit(1);
        }
    };
    let mut cmd = Command::new(&bin);
    // The download credential is the runner's alone; the process app never needs it.
    cmd.arg("serve")
        .args(std::env::args().skip(1))
        .env_remove("ARTIFACT_TOKEN");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let e = cmd.exec();
        eprintln!("bpmnkit-runner: exec {}: {e}", bin.display());
        std::process::exit(1);
    }
    #[cfg(not(unix))]
    {
        let s = cmd.status().expect("spawn");
        std::process::exit(s.code().unwrap_or(1));
    }
}
