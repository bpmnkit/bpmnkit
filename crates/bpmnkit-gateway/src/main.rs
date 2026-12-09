#[tokio::main]
async fn main() {
    let cfg = match bpmnkit_gateway::Config::from_env(|k| std::env::var(k).ok()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("bpmnkit-gateway: {e}");
            std::process::exit(2);
        }
    };
    if let Err(e) = bpmnkit_gateway::serve(cfg).await {
        eprintln!("bpmnkit-gateway: {e}");
        std::process::exit(1);
    }
}
