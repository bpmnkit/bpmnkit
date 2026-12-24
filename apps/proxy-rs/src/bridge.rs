//! CoreBridge — wraps the QuickJS runtime containing the compiled bridge.bundle.js.
//!
//! QuickJS is single-threaded and `!Send`, so all JS calls run on a dedicated OS thread.
//! The HTTP server (tokio multi-thread) sends commands via `std::sync::mpsc`.
//! The MCP server (single-thread) uses the sync helper methods directly.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

static BRIDGE_JS: &str = include_str!(concat!(env!("OUT_DIR"), "/bridge.bundle.js"));

/// How long one bridge call may run. All requests share the one JS thread, so a diagram
/// that takes minutes to lay out would stop every other request too.
const CALL_TIME_LIMIT: Duration = Duration::from_secs(30);

/// How long `execute_code` may run: model-written code, same limit as the TS proxy's sandbox.
const CODE_TIME_LIMIT: Duration = Duration::from_secs(5);

/// Heap of the JS runtime. Past it a call fails with a JS error instead of the process
/// taking all memory; the largest diagram a request can carry (2 MB) needs far less.
const MEMORY_LIMIT: usize = 512 * 1024 * 1024;

// ── Command enum ───────────────────────────────────────────────────────────────

type Reply<T> = oneshot::Sender<anyhow::Result<T>>;

enum BridgeCmd {
    ExpandAndExport {
        compact_json: String,
        reply: Reply<String>,
    },
    OptimizeFindings {
        compact_json: String,
        reply: Reply<String>,
    },
    FinalDiagram {
        xml: String,
        gate_json: String,
        reply: Reply<String>,
    },
    McpDeployCheck {
        reply: Reply<String>,
    },
    McpInit {
        xml: Option<String>,
        reply: Reply<()>,
    },
    McpGetDiagram {
        reply: Reply<String>,
    },
    McpExportXml {
        reply: Reply<String>,
    },
    McpAddElements {
        process_id: String,
        elements_json: String,
        flows_json: String,
        reply: Reply<String>,
    },
    McpRemoveElements {
        process_id: String,
        element_ids_json: String,
        flow_ids_json: String,
        reply: Reply<String>,
    },
    McpUpdateElement {
        process_id: String,
        element_id: String,
        changes_json: String,
        reply: Reply<String>,
    },
    McpSetCondition {
        process_id: String,
        flow_id: String,
        condition_json: String,
        reply: Reply<String>,
    },
    McpReplaceDiagram {
        compact_json: String,
        reply: Reply<String>,
    },
    McpAddHttpCall {
        process_id: String,
        config_json: String,
        reply: Reply<String>,
    },
    McpExecuteCode {
        code: String,
        reply: Reply<String>,
    },
}

// ── JS evaluation helpers ──────────────────────────────────────────────────────

/// Evaluate a JS expression that returns a string.
fn js_call_str(ctx: &rquickjs::Ctx<'_>, expr: &str) -> anyhow::Result<String> {
    ctx.eval::<String, _>(expr).map_err(|e| anyhow::anyhow!("{e}"))
}

/// Set a JS global to a parsed JSON object (avoids injection: value is JSON-encoded first).
fn js_set_json(ctx: &rquickjs::Ctx<'_>, name: &str, json_value: &str) -> anyhow::Result<()> {
    // json_value is already a JSON string; JSON.parse it directly in JS.
    // We embed it as a JS string literal via serde_json quoting so special chars are escaped.
    let quoted = serde_json::to_string(json_value).map_err(|e| anyhow::anyhow!("{e}"))?;
    ctx.eval::<(), _>(format!("globalThis.{name}=JSON.parse({quoted});"))
        .map_err(|e| anyhow::anyhow!("js_set_json {name}: {e}"))
}

/// Set a JS global to undefined (for optional args).
fn js_set_undefined(ctx: &rquickjs::Ctx<'_>, name: &str) -> anyhow::Result<()> {
    ctx.eval::<(), _>(format!("globalThis.{name}=undefined;"))
        .map_err(|e| anyhow::anyhow!("js_set_undefined {name}: {e}"))
}

fn js_set_opt_xml(ctx: &rquickjs::Ctx<'_>, name: &str, value: &Option<String>) -> anyhow::Result<()> {
    match value {
        Some(xml) => {
            // XML is not JSON — pass as a JS string literal using JSON quoting.
            let quoted = serde_json::to_string(xml).map_err(|e| anyhow::anyhow!("{e}"))?;
            ctx.eval::<(), _>(format!("globalThis.{name}={quoted};"))
                .map_err(|e| anyhow::anyhow!("js_set_opt_xml {name}: {e}"))
        }
        None => js_set_undefined(ctx, name),
    }
}

fn dispatch(ctx: &rquickjs::Ctx<'_>, cmd: BridgeCmd) {
    match cmd {
        BridgeCmd::ExpandAndExport { compact_json, reply } => {
            // compact_json is a JSON string → set as JS object, stringify back for bridge fn
            let result = js_set_json(ctx, "__a", &compact_json)
                .and_then(|_| js_call_str(ctx, "Bridge.expandAndExport(JSON.stringify(__a))"));
            let _ = reply.send(result);
        }

        BridgeCmd::OptimizeFindings { compact_json, reply } => {
            let result = js_set_json(ctx, "__a", &compact_json)
                .and_then(|_| js_call_str(ctx, "Bridge.optimizeFindings(JSON.stringify(__a))"));
            let _ = reply.send(result);
        }

        BridgeCmd::FinalDiagram {
            xml,
            gate_json,
            reply,
        } => {
            let result = js_set_opt_xml(ctx, "__a", &Some(xml))
                .and_then(|_| js_set_opt_xml(ctx, "__b", &Some(gate_json)))
                .and_then(|_| js_call_str(ctx, "Bridge.finalDiagram(__a, __b)"));
            let _ = reply.send(result);
        }

        BridgeCmd::McpDeployCheck { reply } => {
            let _ = reply.send(js_call_str(ctx, "Bridge.mcpDeployCheck()"));
        }

        BridgeCmd::McpInit { xml, reply } => {
            // xml is a raw XML string (not JSON) — or undefined
            let result = js_set_opt_xml(ctx, "__a", &xml).and_then(|_| {
                ctx.eval::<(), _>("Bridge.mcpInit(__a);")
                    .map_err(|e| anyhow::anyhow!("mcpInit: {e}"))
            });
            let _ = reply.send(result);
        }

        BridgeCmd::McpGetDiagram { reply } => {
            let _ = reply.send(js_call_str(ctx, "Bridge.mcpGetDiagram()"));
        }

        BridgeCmd::McpExportXml { reply } => {
            let _ = reply.send(js_call_str(ctx, "Bridge.mcpExportXml()"));
        }

        BridgeCmd::McpAddElements { process_id, elements_json, flows_json, reply } => {
            // process_id is a plain string; elements/flows are JSON arrays
            let result = js_set_opt_xml(ctx, "__a", &Some(process_id))
                .and_then(|_| js_set_json(ctx, "__b", &elements_json))
                .and_then(|_| js_set_json(ctx, "__c", &flows_json))
                .and_then(|_| {
                    js_call_str(ctx, "Bridge.mcpAddElements(__a, JSON.stringify(__b), JSON.stringify(__c))")
                });
            let _ = reply.send(result);
        }

        BridgeCmd::McpRemoveElements { process_id, element_ids_json, flow_ids_json, reply } => {
            let result = js_set_opt_xml(ctx, "__a", &Some(process_id))
                .and_then(|_| js_set_json(ctx, "__b", &element_ids_json))
                .and_then(|_| js_set_json(ctx, "__c", &flow_ids_json))
                .and_then(|_| {
                    js_call_str(ctx, "Bridge.mcpRemoveElements(__a, JSON.stringify(__b), JSON.stringify(__c))")
                });
            let _ = reply.send(result);
        }

        BridgeCmd::McpUpdateElement { process_id, element_id, changes_json, reply } => {
            let result = js_set_opt_xml(ctx, "__a", &Some(process_id))
                .and_then(|_| js_set_opt_xml(ctx, "__b", &Some(element_id)))
                .and_then(|_| js_set_json(ctx, "__c", &changes_json))
                .and_then(|_| {
                    js_call_str(ctx, "Bridge.mcpUpdateElement(__a, __b, JSON.stringify(__c))")
                });
            let _ = reply.send(result);
        }

        BridgeCmd::McpSetCondition { process_id, flow_id, condition_json, reply } => {
            // condition_json is either a JSON string ("\"expr\"") or "null"
            let result = js_set_opt_xml(ctx, "__a", &Some(process_id))
                .and_then(|_| js_set_opt_xml(ctx, "__b", &Some(flow_id)))
                .and_then(|_| js_set_json(ctx, "__c", &condition_json))
                .and_then(|_| {
                    js_call_str(ctx, "Bridge.mcpSetCondition(__a, __b, JSON.stringify(__c))")
                });
            let _ = reply.send(result);
        }

        BridgeCmd::McpReplaceDiagram { compact_json, reply } => {
            let result = js_set_json(ctx, "__a", &compact_json)
                .and_then(|_| js_call_str(ctx, "Bridge.mcpReplaceDiagram(JSON.stringify(__a))"));
            let _ = reply.send(result);
        }

        BridgeCmd::McpAddHttpCall { process_id, config_json, reply } => {
            let result = js_set_opt_xml(ctx, "__a", &Some(process_id))
                .and_then(|_| js_set_json(ctx, "__b", &config_json))
                .and_then(|_| {
                    js_call_str(ctx, "Bridge.mcpAddHttpCall(__a, JSON.stringify(__b))")
                });
            let _ = reply.send(result);
        }

        BridgeCmd::McpExecuteCode { code, reply } => {
            // Pass the code as a JSON-quoted string to Bridge.mcpExecuteCode().
            // Bridge.mcpExecuteCode evals it inside the QuickJS closure, giving the LLM
            // access to Bridge.*, __state, Bpmn, expand, compactify, etc.
            let quoted = serde_json::to_string(&code).unwrap_or_default();
            let result = js_call_str(ctx, &format!("Bridge.mcpExecuteCode({quoted})"));
            let _ = reply.send(result);
        }
    }
}

// ── CoreBridge (async API for HTTP server) ─────────────────────────────────────

#[derive(Clone)]
pub struct CoreBridge {
    tx: mpsc::SyncSender<BridgeCmd>,
}

impl CoreBridge {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel::<BridgeCmd>(64);
        std::thread::spawn(move || {
            let rt = rquickjs::Runtime::new().expect("QuickJS runtime init failed");
            rt.set_memory_limit(MEMORY_LIMIT);
            let deadline = Rc::new(Cell::new(None::<Instant>));
            let stop_at = deadline.clone();
            rt.set_interrupt_handler(Some(Box::new(move || {
                stop_at.get().is_some_and(|at| Instant::now() >= at)
            })));
            let ctx = rquickjs::Context::full(&rt).expect("QuickJS context init failed");
            ctx.with(|ctx| {
                ctx.eval::<(), _>(BRIDGE_JS).expect("bridge.bundle.js eval failed");
            });
            while let Ok(cmd) = rx.recv() {
                let limit = match cmd {
                    BridgeCmd::McpExecuteCode { .. } => CODE_TIME_LIMIT,
                    _ => CALL_TIME_LIMIT,
                };
                deadline.set(Some(Instant::now() + limit));
                ctx.with(|ctx| dispatch(&ctx, cmd));
            }
        });
        CoreBridge { tx }
    }

    // ── async methods (used by HTTP server) ───────────────────────────────────

    async fn send<T>(&self, make_cmd: impl FnOnce(Reply<T>) -> BridgeCmd) -> anyhow::Result<T> {
        let (tx, rx) = oneshot::channel();
        // Not `send`: on a full queue it would block a thread of the async runtime.
        self.tx.try_send(make_cmd(tx)).map_err(|e| match e {
            mpsc::TrySendError::Full(_) => anyhow::anyhow!("bridge is busy, try again later"),
            mpsc::TrySendError::Disconnected(_) => anyhow::anyhow!("bridge thread disconnected"),
        })?;
        rx.await.map_err(|_| anyhow::anyhow!("bridge reply channel closed"))?
    }

    pub async fn expand_and_export(&self, compact_json: String) -> anyhow::Result<String> {
        self.send(|reply| BridgeCmd::ExpandAndExport { compact_json, reply }).await
    }

    pub async fn optimize_findings(&self, compact_json: String) -> anyhow::Result<String> {
        self.send(|reply| BridgeCmd::OptimizeFindings { compact_json, reply }).await
    }

    /// The deploy gate on the diagram `/chat` returns: a JSON array of SSE events
    /// (`xml`, `deployability`, `placeholders` or `error`), as the TS proxy writes them.
    pub async fn final_diagram(&self, xml: String, gate_json: String) -> anyhow::Result<String> {
        self.send(|reply| BridgeCmd::FinalDiagram {
            xml,
            gate_json,
            reply,
        })
        .await
    }

    // ── sync methods (used by MCP server on its own thread) ───────────────────

    fn send_sync<T>(&self, make_cmd: impl FnOnce(Reply<T>) -> BridgeCmd) -> anyhow::Result<T> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(make_cmd(tx))
            .map_err(|_| anyhow::anyhow!("bridge thread disconnected"))?;
        rx.blocking_recv()
            .map_err(|_| anyhow::anyhow!("bridge reply channel closed"))?
    }

    pub fn mcp_init_sync(&self, xml: Option<String>) -> anyhow::Result<()> {
        self.send_sync(|reply| BridgeCmd::McpInit { xml, reply })
    }

    pub fn mcp_get_diagram_sync(&self) -> anyhow::Result<String> {
        self.send_sync(|reply| BridgeCmd::McpGetDiagram { reply })
    }

    pub fn mcp_export_xml_sync(&self) -> anyhow::Result<String> {
        self.send_sync(|reply| BridgeCmd::McpExportXml { reply })
    }

    /// The deploy check line appended to a tool result that changed the diagram.
    pub fn mcp_deploy_check_sync(&self) -> anyhow::Result<String> {
        self.send_sync(|reply| BridgeCmd::McpDeployCheck { reply })
    }

    pub fn mcp_add_elements_sync(
        &self,
        process_id: String,
        elements_json: String,
        flows_json: String,
    ) -> anyhow::Result<String> {
        self.send_sync(|reply| BridgeCmd::McpAddElements {
            process_id,
            elements_json,
            flows_json,
            reply,
        })
    }

    pub fn mcp_remove_elements_sync(
        &self,
        process_id: String,
        element_ids_json: String,
        flow_ids_json: String,
    ) -> anyhow::Result<String> {
        self.send_sync(|reply| BridgeCmd::McpRemoveElements {
            process_id,
            element_ids_json,
            flow_ids_json,
            reply,
        })
    }

    pub fn mcp_update_element_sync(
        &self,
        process_id: String,
        element_id: String,
        changes_json: String,
    ) -> anyhow::Result<String> {
        self.send_sync(|reply| BridgeCmd::McpUpdateElement {
            process_id,
            element_id,
            changes_json,
            reply,
        })
    }

    pub fn mcp_set_condition_sync(
        &self,
        process_id: String,
        flow_id: String,
        condition_json: String,
    ) -> anyhow::Result<String> {
        self.send_sync(|reply| BridgeCmd::McpSetCondition {
            process_id,
            flow_id,
            condition_json,
            reply,
        })
    }

    pub fn mcp_replace_diagram_sync(&self, compact_json: String) -> anyhow::Result<String> {
        self.send_sync(|reply| BridgeCmd::McpReplaceDiagram { compact_json, reply })
    }

    pub fn mcp_add_http_call_sync(
        &self,
        process_id: String,
        config_json: String,
    ) -> anyhow::Result<String> {
        self.send_sync(|reply| BridgeCmd::McpAddHttpCall { process_id, config_json, reply })
    }

    pub fn mcp_execute_code_sync(&self, code: String) -> anyhow::Result<String> {
        self.send_sync(|reply| BridgeCmd::McpExecuteCode { code, reply })
    }
}

#[cfg(test)]
mod tests {
    use super::CoreBridge;
    use serde_json::Value;

    /// A service task with no job type: Zeebe refuses the deployment.
    const REFUSED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" id="d" targetNamespace="http://bpmn.io/schema/bpmn">
  <bpmn:process id="p" isExecutable="true">
    <bpmn:startEvent id="s"><bpmn:outgoing>f</bpmn:outgoing></bpmn:startEvent>
    <bpmn:sequenceFlow id="f" sourceRef="s" targetRef="charge"/>
    <bpmn:serviceTask id="charge"><bpmn:incoming>f</bpmn:incoming></bpmn:serviceTask>
  </bpmn:process>
</bpmn:definitions>"#;

    fn events(json: &str) -> Vec<Value> {
        serde_json::from_str(json).expect("a JSON array of events")
    }

    #[tokio::test]
    async fn final_diagram_refuses_with_the_gate_message() {
        let bridge = CoreBridge::new();
        let out = events(
            &bridge
                .final_diagram(REFUSED.into(), "{}".into())
                .await
                .unwrap(),
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["type"], "error");
        let message = out[0]["message"].as_str().unwrap();
        assert!(
            message.starts_with("Not deployable on Camunda "),
            "{message}"
        );
        assert!(message.contains("- charge: "), "{message}");
        assert!(
            message.contains("(zeebe/service-task-definition)"),
            "{message}"
        );
    }

    #[tokio::test]
    async fn final_diagram_fills_placeholders_or_returns_a_draft_when_asked() {
        let bridge = CoreBridge::new();
        let filled = events(
            &bridge
                .final_diagram(REFUSED.into(), r#"{"placeholders":true}"#.into())
                .await
                .unwrap(),
        );
        assert_eq!(filled[0]["type"], "xml");
        assert!(filled[0]["xml"]
            .as_str()
            .unwrap()
            .contains("placeholder-charge"));
        assert_eq!(filled[1]["type"], "placeholders");

        let draft = events(
            &bridge
                .final_diagram(REFUSED.into(), r#"{"validate":false}"#.into())
                .await
                .unwrap(),
        );
        assert_eq!(
            draft[0],
            serde_json::json!({ "type": "xml", "xml": REFUSED })
        );
        assert_eq!(draft[1]["type"], "deployability");
    }

    #[test]
    fn code_that_does_not_end_is_stopped() {
        let bridge = CoreBridge::new();
        bridge.mcp_init_sync(None).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = bridge.clone();
        std::thread::spawn(move || {
            let _ = tx.send(worker.mcp_execute_code_sync("for (;;) {}".into()).is_err());
        });
        let stopped = rx.recv_timeout(super::CODE_TIME_LIMIT * 4);
        assert_eq!(stopped, Ok(true));
        // The runtime is still usable.
        assert!(bridge.mcp_get_diagram_sync().is_ok());
    }

    #[test]
    fn code_that_fills_the_heap_is_an_error() {
        let bridge = CoreBridge::new();
        bridge.mcp_init_sync(None).unwrap();
        let code = "const a = []; for (;;) a.push(new Uint8Array(1 << 24).fill(1));";
        assert!(bridge.mcp_execute_code_sync(code.into()).is_err());
        assert!(bridge.mcp_get_diagram_sync().is_ok());
    }

    #[test]
    fn mcp_deploy_check_reports_the_gate_lines() {
        let bridge = CoreBridge::new();
        bridge.mcp_init_sync(Some(REFUSED.into())).unwrap();
        let check = bridge.mcp_deploy_check_sync().unwrap();
        assert!(
            check.starts_with("Deploy check: Not deployable on Camunda "),
            "{check}"
        );
        assert!(check.contains("(zeebe/service-task-definition)"), "{check}");
    }
}
