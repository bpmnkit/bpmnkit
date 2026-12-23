use std::process::{Child, Command};
use std::sync::Mutex;

use tauri::Manager;

/// The running AI server. It would outlive the app, keep its port, and so leave an old
/// version answering after an update.
struct AiServer(Mutex<Option<Child>>);

impl AiServer {
    fn stop(&self) {
        let child = self.0.lock().ok().and_then(|mut child| child.take());
        if let Some(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let server = spawn_ai_server(app);
            app.manage(AiServer(Mutex::new(server)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(server) = app.try_state::<AiServer>() {
                    server.stop();
                }
            }
        });
}

/// Spawns the bundled native AI server binary as a background process.
/// Silently skipped if the binary is not present (e.g. during `tauri dev`
/// without a prior Rust release build).
fn spawn_ai_server(app: &tauri::App) -> Option<Child> {
    let resource_dir = app.path().resource_dir().ok()?;
    let exe = std::env::consts::EXE_SUFFIX;
    let server_path = resource_dir.join(format!("ai-server{exe}"));
    let mcp_path = resource_dir.join(format!("bpmn-mcp{exe}"));
    if !server_path.exists() {
        return None;
    }
    Command::new(&server_path)
        .env("BPMN_MCP_PATH", &mcp_path)
        .spawn()
        .ok()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn stop_ends_the_server_process() {
        let child = Command::new("sleep").arg("60").spawn().unwrap();
        let pid = child.id().to_string();
        let server = AiServer(Mutex::new(Some(child)));
        server.stop();
        let alive = Command::new("kill").args(["-0", &pid]).status().unwrap();
        assert!(!alive.success());
        // A second call has nothing left to stop.
        server.stop();
    }
}
