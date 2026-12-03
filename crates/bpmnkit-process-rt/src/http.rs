//! The process behind an HTTP API (feature `http`). Instances live in memory (and in a
//! [`JsonFileStore`] when a state dir is given); each external input re-runs the instance until
//! idle and a background task per input waits for the next timer, so timers fire without
//! requests.
//!
//! - `POST /instances` `{vars?, id?}` starts an instance: `{id, status, vars}`
//! - `GET /instances/{id}`: the same shape, 404 when unknown
//! - `GET /tasks`: waiting user tasks of all instances `[{instance, id, element, name, vars}]`
//! - `POST /tasks/{id}/complete` `{instance, vars?}`
//! - `POST /messages` `{name, key?, vars?}` delivers to every instance waiting for it: `{matched}`

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::api::Process;
use crate::sched::{Instance, Status};
use crate::store::JsonFileStore;
use crate::vars::Vars;

struct App<P: Process> {
    process: Arc<P>,
    store_dir: Option<PathBuf>,
    instances: Mutex<BTreeMap<String, Instance<P>>>,
    next: std::sync::atomic::AtomicU64,
}

type Shared<P> = Arc<App<P>>;
type Reply = (StatusCode, Json<Value>);

fn err(code: StatusCode, msg: impl Into<String>) -> Reply {
    (code, Json(json!({ "error": msg.into() })))
}

fn view<P: Process>(id: &str, status: &Status, i: &Instance<P>) -> Value {
    let (name, error) = match status {
        Status::Completed => ("completed", None),
        Status::Terminated => ("terminated", None),
        Status::Waiting => ("waiting", None),
        Status::Failed(f) => ("failed", Some(f.to_string())),
    };
    let mut v = json!({ "id": id, "status": name, "vars": i.vars() });
    if let Some(e) = error {
        v["error"] = json!(e);
    }
    v
}

/// Runs the instance until idle, then keeps firing its timers from a background task.
async fn settle<P: Process>(app: &Shared<P>, id: &str, i: &mut Instance<P>) -> Status {
    let status = i.run_until_idle().await;
    if status == Status::Waiting && i.next_timer().is_some() {
        let (app, id) = (app.clone(), id.to_owned());
        tokio::spawn(async move { pump(app, id).await });
    }
    status
}

/// Waits for the instance's next timer and runs it, until none is pending. A pump started by
/// an earlier input may run alongside: `run_until_idle` is idempotent, so extra pumps are
/// harmless.
async fn pump<P: Process>(app: Shared<P>, id: String) {
    loop {
        let deadline = {
            let map = app.instances.lock().await;
            match map.get(&id).and_then(Instance::next_timer) {
                Some(d) => d,
                None => return,
            }
        };
        tokio::time::sleep_until(deadline).await;
        let mut map = app.instances.lock().await;
        let Some(i) = map.get_mut(&id) else { return };
        if i.run_until_idle().await != Status::Waiting {
            return;
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Start {
    vars: Option<Vars>,
    id: Option<String>,
}

async fn start<P: Process>(State(app): State<Shared<P>>, body: Option<Json<Start>>) -> Reply {
    let Json(b) = body.unwrap_or_default();
    let id = b.id.unwrap_or_else(|| {
        let n = app.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        format!("{}-{n}", P::ID)
    });
    let mut map = app.instances.lock().await;
    if map.contains_key(&id) {
        return err(StatusCode::CONFLICT, format!("instance {id:?} exists"));
    }
    let mut i = Instance::new(app.process.clone(), b.vars.unwrap_or_default());
    if let Some(dir) = &app.store_dir {
        i = i.with_store(Box::new(JsonFileStore::new(dir)), id.clone());
    }
    let status = settle(&app, &id, &mut i).await;
    let v = view(&id, &status, &i);
    map.insert(id, i);
    (StatusCode::OK, Json(v))
}

async fn get_instance<P: Process>(State(app): State<Shared<P>>, Path(id): Path<String>) -> Reply {
    let map = app.instances.lock().await;
    match map.get(&id) {
        Some(i) => (StatusCode::OK, Json(view(&id, &i.status(), i))),
        None => err(StatusCode::NOT_FOUND, format!("no instance {id:?}")),
    }
}

async fn tasks<P: Process>(State(app): State<Shared<P>>) -> Json<Value> {
    let map = app.instances.lock().await;
    let mut out = Vec::new();
    for (id, i) in map.iter() {
        for t in i.tasks() {
            out.push(json!({
                "instance": id, "id": t.id, "element": t.element_id,
                "name": t.name, "vars": t.vars,
            }));
        }
    }
    Json(Value::Array(out))
}

#[derive(Deserialize)]
struct Complete {
    instance: String,
    #[serde(default)]
    vars: Option<Vars>,
}

async fn complete<P: Process>(
    State(app): State<Shared<P>>,
    Path(task): Path<u64>,
    Json(b): Json<Complete>,
) -> Reply {
    let mut map = app.instances.lock().await;
    let Some(i) = map.get_mut(&b.instance) else {
        return err(
            StatusCode::NOT_FOUND,
            format!("no instance {:?}", b.instance),
        );
    };
    if !i.complete_task(task, b.vars.unwrap_or_default()) {
        return err(StatusCode::NOT_FOUND, format!("no waiting task {task}"));
    }
    let status = settle(&app, &b.instance, i).await;
    (StatusCode::OK, Json(view(&b.instance, &status, i)))
}

#[derive(Deserialize)]
struct Message {
    name: String,
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    vars: Option<Vars>,
}

async fn message<P: Process>(State(app): State<Shared<P>>, Json(b): Json<Message>) -> Json<Value> {
    let mut map = app.instances.lock().await;
    let mut matched = 0;
    for (id, i) in map.iter_mut() {
        if i.correlate(
            &b.name,
            b.key.as_deref(),
            b.vars.clone().unwrap_or_default(),
        ) {
            matched += 1;
            settle(&app, id, i).await;
        }
    }
    Json(json!({ "matched": matched }))
}

/// The API as an axum router. `store_dir`: snapshots are saved there per instance.
pub fn router<P: Process>(p: Arc<P>, store_dir: Option<PathBuf>) -> Router {
    let app: Shared<P> = Arc::new(App {
        process: p,
        store_dir,
        instances: Mutex::new(BTreeMap::new()),
        next: std::sync::atomic::AtomicU64::new(1),
    });
    Router::new()
        .route("/instances", post(start::<P>))
        .route("/instances/{id}", get(get_instance::<P>))
        .route("/tasks", get(tasks::<P>))
        .route("/tasks/{id}/complete", post(complete::<P>))
        .route("/messages", post(message::<P>))
        .with_state(app)
}

/// Serves [`router`] on `addr` until the process ends.
pub async fn serve<P: Process>(
    p: Arc<P>,
    addr: SocketAddr,
    store_dir: Option<PathBuf>,
) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, router(p, store_dir)).await
}

const USAGE: &str = "usage: serve [--addr 127.0.0.1:8080] [--state-dir DIR]";

/// `serve` of a generated `main.rs`: `args` are the arguments after `serve`.
pub async fn main<P: Process>(p: P, args: &[String]) -> ExitCode {
    let (mut addr, mut dir) = ("127.0.0.1:8080".to_owned(), None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match (a.as_str(), it.next()) {
            ("--addr", Some(v)) => addr = v.clone(),
            ("--state-dir", Some(v)) => dir = Some(PathBuf::from(v)),
            _ => {
                eprintln!("error: bad argument {a:?}\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Ok(addr) = addr.parse::<SocketAddr>() else {
        eprintln!("error: --addr {addr:?} is not host:port\n{USAGE}");
        return ExitCode::from(2);
    };
    eprintln!("listening on {addr}");
    match serve(Arc::new(p), addr, dir).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}
