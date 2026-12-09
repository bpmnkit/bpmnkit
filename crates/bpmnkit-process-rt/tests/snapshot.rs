#[macro_use]
mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bpmnkit_process_rt::*;
use common::vars;
use serde_json::{json, Value};
use tokio::time::{sleep, timeout, Instant};

nodes!(Node {
    Start,
    Fork,
    Task,
    Timer,
    Msg,
    Gate,
    Cancelled,
    TaskDone,
    TimerDone,
    MsgDone,
    GateMsg,
    GateTimeout,
    Join,
    Slow,
    End
});

static TABLES: Tables<Node> = Tables {
    element_id: Node::id,
    scopes: &[ScopeDef { start: &[] }],
    boundaries: &[
        // Armed while the user task waits: a snapshot must carry the arm.
        Boundary {
            attached_to: Node::Task,
            trigger: Trigger::Message {
                name: Arg::Lit("cancel"),
                key: None,
            },
            interrupting: false,
            target: Node::Cancelled,
        },
        Boundary {
            attached_to: Node::Task,
            trigger: Trigger::Timer(Timer::Duration(Arg::Lit("PT1H"))),
            interrupting: true,
            target: Node::Cancelled,
        },
    ],
    joins: &[JoinDef::Parallel { arity: 4 }],
};

/// Four branches: a user task with boundaries, a timer, a message, an event gateway.
struct Snap {
    runs: AtomicUsize,
}

impl Snap {
    fn new() -> Self {
        Snap {
            runs: AtomicUsize::new(0),
        }
    }
}

impl Process for Snap {
    type Node = Node;
    const ID: &'static str = "snap";
    fn start(&self) -> &'static [Node] {
        &[Node::Start]
    }
    fn tables(&self) -> &'static Tables<Node> {
        &TABLES
    }
    async fn step(&self, node: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
        let join = Step::Join(JoinId(0), Node::End);
        Ok(match node {
            Node::Start => Step::To(Node::Fork),
            Node::Fork => Step::Fork(&[Node::Task, Node::Timer, Node::Msg, Node::Gate]),
            Node::Task => Step::Wait(Wait::UserTask { name: "review" }, Node::TaskDone),
            Node::Timer => Step::Wait(
                Wait::Timer(Timer::Duration(Arg::Lit("PT10S"))),
                Node::TimerDone,
            ),
            Node::Msg => Step::Wait(
                Wait::Message {
                    name: Arg::Lit("go"),
                    key: None,
                },
                Node::MsgDone,
            ),
            Node::Gate => Step::Race(&[
                (
                    Wait::Timer(Timer::Duration(Arg::Lit("PT1H"))),
                    Node::GateTimeout,
                ),
                (
                    Wait::Message {
                        name: Arg::Lit("alt"),
                        key: None,
                    },
                    Node::GateMsg,
                ),
            ]),
            Node::Cancelled => {
                cx.set("cancelled", json!(true));
                Step::End
            }
            Node::TaskDone => {
                cx.set("task", json!("done"));
                join
            }
            Node::TimerDone => {
                cx.set("timer", json!("done"));
                join
            }
            Node::MsgDone => {
                cx.set("msg", json!("done"));
                join
            }
            Node::GateMsg => {
                cx.set("gate", json!("msg"));
                join
            }
            Node::GateTimeout => {
                cx.set("gate", json!("timeout"));
                join
            }
            Node::Slow => {
                self.runs.fetch_add(1, Ordering::SeqCst);
                sleep(Duration::from_secs(60)).await;
                cx.set("slow", json!(true));
                Step::End
            }
            Node::Join | Node::End => Step::End,
        })
    }
}

/// Everything up to the point the snapshots are taken: tasks/timer/message/gate waiting, the task
/// branch already through to the join.
async fn prepare() -> Instance<Snap> {
    let mut i = Instance::new(Arc::new(Snap::new()), vars(json!({"order": 7})));
    // The 10 s timer is pending, so run() would wait for it.
    assert!(timeout(Duration::from_secs(1), i.run()).await.is_err());
    assert_eq!(i.tasks().len(), 1);
    assert!(i.complete_task(i.tasks()[0].id, vars(json!({"approved": true}))));
    assert!(timeout(Duration::from_secs(1), i.run()).await.is_err());
    i
}

async fn finish<P: Process>(mut i: Instance<P>) -> (Status, Vars, Vec<&'static str>) {
    assert!(i.correlate("go", None, vars(json!({"payload": 1}))));
    assert!(i.correlate("alt", None, vars(json!({}))));
    let s = i.run().await;
    (s, i.vars().clone(), i.trace().to_vec())
}

#[tokio::test(start_paused = true)]
async fn restored_instance_finishes_like_the_uninterrupted_one() {
    let control = prepare().await;
    let taken = prepare().await;
    let snap = taken.snapshot();

    // The JSON a store would keep.
    let text = serde_json::to_string(&snap).unwrap();
    let back: Snapshot = serde_json::from_str(&text).unwrap();
    assert_eq!(back, snap);

    let restored = Instance::restore(Arc::new(Snap::new()), back).unwrap();
    assert_eq!(restored.trace(), taken.trace());
    assert_eq!(restored.vars(), taken.vars());

    let expected = finish(control).await;
    assert_eq!(expected.0, Status::Completed);
    assert_eq!(finish(restored).await, expected);
    // The original is unaffected by having been snapshotted.
    assert_eq!(finish(taken).await, expected);
}

#[tokio::test(start_paused = true)]
async fn restored_waits_keep_their_ids_and_boundary_arms() {
    let mut a = Instance::new(Arc::new(Snap::new()), vars(json!({})));
    assert!(timeout(Duration::from_secs(1), a.run()).await.is_err());
    let before = a.tasks();
    let mut b = Instance::restore(Arc::new(Snap::new()), a.snapshot()).unwrap();
    assert_eq!(b.tasks(), before);

    // The non-interrupting message boundary of the task survived: it spawns a Cancelled token and
    // the task keeps waiting.
    assert!(b.correlate("cancel", None, vars(json!({}))));
    assert!(timeout(Duration::from_secs(1), b.run()).await.is_err());
    assert_eq!(b.vars()["cancelled"], json!(true));
    let ids = |i: &Instance<Snap>| i.tasks().iter().map(|t| t.id).collect::<Vec<_>>();
    assert_eq!(ids(&b), ids(&a));

    // The interrupting 1 h timer boundary survived too and still fires at its original deadline.
    let t0 = Instant::now();
    assert!(b.correlate("go", None, vars(json!({}))));
    // The boundary cancels the task, so the 4-way join never completes and the scope just ends.
    assert_eq!(b.run().await, Status::Completed);
    assert!(b.tasks().is_empty());
    assert!(
        t0.elapsed() >= Duration::from_secs(3590),
        "{:?}",
        t0.elapsed()
    );
}

fn zero_deadlines(v: &mut Value) {
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if k == "at" {
                    *x = json!(0);
                } else {
                    zero_deadlines(x);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(zero_deadlines),
        _ => {}
    }
}

#[tokio::test(start_paused = true)]
async fn a_restored_timer_that_is_already_due_fires_on_the_next_run() {
    let mut a = Instance::new(Arc::new(Snap::new()), vars(json!({})));
    assert!(timeout(Duration::from_secs(1), a.run()).await.is_err());
    let mut json = serde_json::to_value(a.snapshot()).unwrap();
    zero_deadlines(&mut json);
    let snap: Snapshot = serde_json::from_value(json).unwrap();

    let mut b = Instance::restore(Arc::new(Snap::new()), snap).unwrap();
    let t0 = Instant::now();
    // Every timer is overdue: the 10 s timer, the gate's 1 h timer and the task's boundary timer.
    assert_eq!(b.run().await, Status::Waiting);
    assert_eq!(t0.elapsed(), Duration::ZERO);
    assert_eq!(b.vars()["timer"], json!("done"));
    assert_eq!(b.vars()["gate"], json!("timeout"));
    assert!(
        b.tasks().is_empty(),
        "the due boundary timer interrupted the task"
    );
}

#[tokio::test(start_paused = true)]
async fn steps_in_flight_are_rerun_after_restore() {
    // A process whose only step is slow; snapshot while it runs.
    struct Once(Arc<Snap>);
    impl Process for Once {
        type Node = Node;
        const ID: &'static str = "once";
        fn start(&self) -> &'static [Node] {
            &[Node::Slow]
        }
        fn tables(&self) -> &'static Tables<Node> {
            &TABLES
        }
        async fn step(&self, n: Node, cx: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
            self.0.step(n, cx).await
        }
    }
    let inner = Arc::new(Snap::new());
    let mut a = Instance::new(Arc::new(Once(Arc::clone(&inner))), vars(json!({})));
    assert!(timeout(Duration::from_secs(1), a.run()).await.is_err());
    assert_eq!(inner.runs.load(Ordering::SeqCst), 1);
    let snap = a.snapshot();

    let mut b = Instance::restore(Arc::new(Once(Arc::clone(&inner))), snap).unwrap();
    assert_eq!(b.run().await, Status::Completed);
    assert_eq!(inner.runs.load(Ordering::SeqCst), 2);
    assert_eq!(b.vars()["slow"], json!(true));
}

#[tokio::test(start_paused = true)]
async fn restore_rejects_another_process() {
    struct Other;
    impl Process for Other {
        type Node = Node;
        const ID: &'static str = "other";
        fn start(&self) -> &'static [Node] {
            &[]
        }
        fn tables(&self) -> &'static Tables<Node> {
            &TABLES
        }
        async fn step(&self, _: Node, _: &mut Cx<'_>) -> Result<Step<Node>, Fault> {
            Ok(Step::End)
        }
    }
    let a = Instance::new(Arc::new(Snap::new()), vars(json!({})));
    let Err(Fault::Incident(msg)) = Instance::restore(Arc::new(Other), a.snapshot()) else {
        panic!("a snapshot of another process must be rejected");
    };
    assert!(msg.contains("snap") && msg.contains("other"), "{msg}");
}

#[test]
fn memory_store_round_trips() {
    let mut s = MemoryStore::default();
    assert_eq!(s.load("x").unwrap(), None);
    let a = Instance::new(Arc::new(Snap::new()), vars(json!({"k": 1})));
    let snap = a.snapshot();
    s.save("x", &snap).unwrap();
    assert_eq!(s.load("x").unwrap(), Some(snap));
    assert_eq!(s.load("y").unwrap(), None);
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bpmnkit-rt-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[tokio::test(start_paused = true)]
async fn json_file_store_saves_after_each_turn_and_loads() {
    let dir = temp_dir("store");
    let mut i = Instance::new(Arc::new(Snap::new()), vars(json!({"order": 1})))
        .with_store(Box::new(JsonFileStore::new(&dir)), "case-1");
    assert!(timeout(Duration::from_secs(1), i.run()).await.is_err());

    let store = JsonFileStore::new(&dir);
    let saved = store.load("case-1").unwrap().expect("saved during the run");
    assert_eq!(saved, i.snapshot());
    assert!(dir.join("case-1.json").is_file());
    assert_eq!(store.load("missing").unwrap(), None);

    // Resume from the file and finish.
    let mut r = Instance::restore(Arc::new(Snap::new()), saved).unwrap();
    assert!(r.complete_task(r.tasks()[0].id, vars(json!({}))));
    let (s, end_vars, _) = finish(r).await;
    assert_eq!(s, Status::Completed);
    assert_eq!(end_vars["order"], json!(1));

    // The finished original saves its terminal state, and no temp files stay behind.
    assert!(i.complete_task(i.tasks()[0].id, vars(json!({}))));
    assert_eq!(finish_keep(&mut i).await, Status::Completed);
    let last = store.load("case-1").unwrap().unwrap();
    assert_eq!(last, i.snapshot());
    let names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, ["case-1.json"]);
    let _ = std::fs::remove_dir_all(&dir);
}

async fn finish_keep(i: &mut Instance<Snap>) -> Status {
    assert!(i.correlate("go", None, Vars::new()));
    assert!(i.correlate("alt", None, Vars::new()));
    i.run().await
}

#[test]
fn json_file_store_rejects_ids_that_escape_the_directory() {
    let dir = temp_dir("ids");
    let mut s = JsonFileStore::new(&dir);
    let snap = Instance::new(Arc::new(Snap::new()), Vars::new()).snapshot();
    assert!(s.save("../evil", &snap).is_err());
    assert!(s.load("a/b").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
