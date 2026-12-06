//! Snapshots and where they are kept.
//!
//! A [`Snapshot`] holds nodes as JSON values so it needs no type parameter and can sit behind a
//! `dyn Store`. Timer deadlines are wall-clock millis (tokio instants mean nothing after a
//! restart). Steps in flight are re-run on restore (at-least-once), and so is a multi-instance
//! activity: its [`MultiSpec`](crate::MultiSpec) holds `static` expressions that cannot be
//! serialised, so it restarts from its node with its instances dropped.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::{Fault, JoinDef, JoinId, Process, ScopeId};
use crate::join::Joins;
use crate::sched::{Arm, Instance, Outcome, Slot, Token, TokenState};
use crate::scope::{ScopeInst, Scopes, ROOT};
use crate::vars::Vars;
use crate::wait::{Armed, Clock};

/// The serialisable state of an instance.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Snapshot {
    process: String,
    tokens: Vec<TokenSnap>,
    scopes: Vec<ScopeSnap>,
    /// Parallel joins: (scope instance, join, arrivals).
    arrived: Vec<(u64, u32, u32)>,
    /// Inclusive joins with arrivals: (scope instance, join, arrivals, continuation).
    pending: Vec<(u64, u32, u32, Value)>,
    trace: Vec<String>,
    next_token: u64,
    next_scope: u64,
    next_task: u64,
    done: Option<DoneSnap>,
    /// [`definition_hash`] of the process that saved this; absent in older snapshots (accepted).
    #[serde(default)]
    definition: Option<String>,
}

/// FNV-1a 64 (hand-written: `DefaultHasher` is not stable across releases).
fn fnv(h: &mut u64, bytes: &[u8]) {
    for b in bytes.iter().chain(&[0xff]) {
        *h ^= u64::from(*b);
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// Hash of the process definition: id, node element ids (sorted) and the table structure
/// (scope starts, boundaries, joins), as 16 hex digits.
pub fn definition_hash<P: Process>(p: &P) -> String {
    let t = p.tables();
    let id = |n: P::Node| (t.element_id)(n);
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    fnv(&mut h, P::ID.as_bytes());
    let mut ids = p.node_ids().to_vec();
    ids.sort_unstable();
    for i in ids {
        fnv(&mut h, i.as_bytes());
    }
    for sc in t.scopes {
        fnv(&mut h, b"scope");
        for n in sc.start {
            fnv(&mut h, id(*n).as_bytes());
        }
    }
    for b in t.boundaries {
        fnv(&mut h, b"boundary");
        fnv(&mut h, id(b.attached_to).as_bytes());
        fnv(&mut h, id(b.target).as_bytes());
        fnv(&mut h, &[u8::from(b.interrupting)]);
    }
    for j in t.joins {
        match j {
            JoinDef::Parallel { arity } => fnv(&mut h, format!("and{arity}").as_bytes()),
            JoinDef::Inclusive { upstream } => {
                fnv(&mut h, b"or");
                for n in *upstream {
                    fnv(&mut h, id(*n).as_bytes());
                }
            }
        }
    }
    format!("{h:016x}")
}

impl Snapshot {
    /// Refuses a snapshot of another process or of a different definition of it. Snapshots
    /// without a recorded hash (older ones) pass.
    pub fn check_definition<P: Process>(&self, p: &P) -> Result<(), String> {
        if self.process != P::ID {
            return Err(format!(
                "snapshot is of process {:?}, not {:?}",
                self.process,
                P::ID
            ));
        }
        match &self.definition {
            Some(h) if *h != definition_hash(p) => Err(format!(
                "snapshot was saved by a different definition of process {:?} (hash {h}, this build {}); \
                 it cannot be resumed",
                P::ID,
                definition_hash(p)
            )),
            _ => Ok(()),
        }
    }

    /// The id of the process this snapshot belongs to.
    pub fn process_id(&self) -> &str {
        &self.process
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct TokenSnap {
    id: u64,
    node: Value,
    scope: u64,
    attempt: u32,
    state: StateSnap,
    arms: Vec<ArmSnap>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
enum StateSnap {
    /// Also what a token whose step was in flight becomes.
    Ready,
    Waiting(Vec<SlotSnap>),
    Owning(Value),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct SlotSnap {
    armed: ArmedSnap,
    next: Value,
    retry: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct ArmSnap {
    boundary: usize,
    armed: ArmedSnap,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
enum ArmedSnap {
    Timer {
        /// Wall-clock millis since the epoch.
        at: u64,
        repeat: Option<RepeatSnap>,
    },
    Message {
        name: String,
        key: Option<String>,
    },
    Task {
        id: u64,
        name: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct RepeatSnap {
    period_ms: u64,
    left: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct ScopeSnap {
    id: u64,
    def: u32,
    parent: Option<u64>,
    owner: Option<Value>,
    owner_token: Option<u64>,
    vars: Vars,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
enum DoneSnap {
    Completed,
    Terminated,
    Failed(String),
}

/// Where snapshots are kept, keyed by instance id.
pub trait Store: Send {
    fn save(&mut self, id: &str, s: &Snapshot) -> io::Result<()>;
    fn load(&self, id: &str) -> io::Result<Option<Snapshot>>;
}

#[derive(Debug, Default)]
pub struct MemoryStore {
    map: HashMap<String, Snapshot>,
}

impl Store for MemoryStore {
    fn save(&mut self, id: &str, s: &Snapshot) -> io::Result<()> {
        self.map.insert(id.to_owned(), s.clone());
        Ok(())
    }

    fn load(&self, id: &str) -> io::Result<Option<Snapshot>> {
        Ok(self.map.get(id).cloned())
    }
}

/// One `<dir>/<id>.json` per instance, replaced atomically (temp file + rename) so a crash while
/// saving leaves the previous snapshot intact.
#[derive(Debug)]
pub struct JsonFileStore {
    pub dir: PathBuf,
}

impl JsonFileStore {
    pub fn new(dir: impl AsRef<Path>) -> Self {
        JsonFileStore {
            dir: dir.as_ref().to_owned(),
        }
    }

    fn path(&self, id: &str) -> io::Result<PathBuf> {
        // The id becomes a file name: keep it inside `dir`.
        if id.is_empty() || id == "." || id.contains(['/', '\\', '\0']) || id.contains("..") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid instance id {id:?}"),
            ));
        }
        Ok(self.dir.join(format!("{id}.json")))
    }
}

impl Store for JsonFileStore {
    fn save(&mut self, id: &str, s: &Snapshot) -> io::Result<()> {
        let path = self.path(id)?;
        std::fs::create_dir_all(&self.dir)?;
        let tmp = path.with_extension("json.tmp");
        // fsync before the rename: otherwise a crash can leave a renamed but truncated snapshot,
        // and resume would fail on it. The directory sync (unix) makes the rename itself durable.
        let mut f = std::fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut f, &serde_json::to_vec(s)?)?;
        f.sync_all()?;
        std::fs::rename(&tmp, &path)?;
        // Windows cannot open a directory as a file; NTFS journals the rename itself.
        #[cfg(unix)]
        std::fs::File::open(&self.dir)?.sync_all()?;
        Ok(())
    }

    fn load(&self, id: &str) -> io::Result<Option<Snapshot>> {
        match std::fs::read(self.path(id)?) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// Element ids and task names come back from a snapshot as owned strings but the API hands out
/// `&'static str`. Leaking each distinct string once is bounded by the process's element count.
fn intern(s: &str) -> &'static str {
    static SEEN: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut seen = SEEN
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(known) = seen.get(s) {
        return known;
    }
    let leaked: &'static str = Box::leak(s.to_owned().into_boxed_str());
    seen.insert(leaked);
    leaked
}

fn armed_snap(a: &Armed, clock: &Clock) -> ArmedSnap {
    match a {
        Armed::Timer { at, repeat } => ArmedSnap::Timer {
            at: clock.millis_of(*at),
            repeat: repeat.map(|(period, left)| RepeatSnap {
                period_ms: period.as_millis() as u64,
                left,
            }),
        },
        Armed::Message { name, key } => ArmedSnap::Message {
            name: name.clone(),
            key: key.clone(),
        },
        Armed::Task { id, name } => ArmedSnap::Task {
            id: *id,
            name: (*name).to_owned(),
        },
    }
}

fn armed_of(a: ArmedSnap, clock: &Clock) -> Armed {
    match a {
        ArmedSnap::Timer { at, repeat } => Armed::Timer {
            at: clock.instant_of(UNIX_EPOCH + Duration::from_millis(at)),
            repeat: repeat.map(|r| (Duration::from_millis(r.period_ms), r.left)),
        },
        ArmedSnap::Message { name, key } => Armed::Message { name, key },
        ArmedSnap::Task { id, name } => Armed::Task {
            id,
            name: intern(&name),
        },
    }
}

fn incident(msg: impl Into<String>) -> Fault {
    Fault::Incident(msg.into())
}

impl<P: Process> Instance<P> {
    /// The instance's state as of now.
    pub fn snapshot(&self) -> Snapshot {
        let node = |n: &P::Node| serde_json::to_value(n).unwrap_or(Value::Null);
        // Instances of a running multi-instance activity are left out, see the module docs.
        let mut skipped = BTreeSet::new();
        for owner in self.multis.keys() {
            if let Some(scope) = self.tokens.get(owner).map(|t| t.scope) {
                for child in self.scopes.owned_by(scope, *owner) {
                    skipped.insert(child);
                    skipped.extend(self.scopes.descendants(child));
                }
            }
        }
        let tokens = self
            .tokens
            .iter()
            .filter(|(_, t)| !skipped.contains(&t.scope))
            .map(|(id, t)| TokenSnap {
                id: *id,
                node: node(&t.node),
                scope: t.scope,
                attempt: t.attempt,
                state: match &t.state {
                    TokenState::Ready | TokenState::Running(_) => StateSnap::Ready,
                    TokenState::Waiting(slots) => StateSnap::Waiting(
                        slots
                            .iter()
                            .map(|s| SlotSnap {
                                armed: armed_snap(&s.armed, &self.clock),
                                next: node(&s.next),
                                retry: s.retry,
                            })
                            .collect(),
                    ),
                    TokenState::Owning(_) if self.multis.contains_key(id) => StateSnap::Ready,
                    TokenState::Owning(next) => {
                        StateSnap::Owning(next.as_ref().map_or(Value::Null, node))
                    }
                },
                arms: t
                    .arms
                    .iter()
                    .map(|a| ArmSnap {
                        boundary: a.boundary,
                        armed: armed_snap(&a.armed, &self.clock),
                    })
                    .collect(),
            })
            .collect();
        Snapshot {
            process: P::ID.to_owned(),
            tokens,
            scopes: self
                .scopes
                .iter()
                .filter(|(id, _)| !skipped.contains(id))
                .map(|(id, s)| ScopeSnap {
                    id: *id,
                    def: s.def.0,
                    parent: s.parent,
                    owner: s.owner.as_ref().map(node),
                    owner_token: s.owner_token,
                    vars: s.vars.clone(),
                })
                .collect(),
            arrived: self
                .joins
                .arrived
                .iter()
                .filter(|((s, _), _)| !skipped.contains(s))
                .map(|((s, j), n)| (*s, j.0, *n))
                .collect(),
            pending: self
                .joins
                .pending
                .iter()
                .filter(|((s, _), _)| !skipped.contains(s))
                .map(|((s, j), (n, next))| (*s, j.0, *n, node(next)))
                .collect(),
            trace: self.trace.iter().map(|e| (*e).to_owned()).collect(),
            next_token: self.next_token,
            next_scope: self.scopes.next_id(),
            next_task: self.next_task,
            definition: Some(definition_hash(&*self.process)),
            done: match (&self.failed, self.outcome) {
                (Some(f), _) => Some(DoneSnap::Failed(f.to_string())),
                (None, Some(Outcome::Completed)) => Some(DoneSnap::Completed),
                (None, Some(Outcome::Terminated)) => Some(DoneSnap::Terminated),
                (None, None) => None,
            },
        }
    }

    /// Rebuilds an instance from a snapshot of the same process. Timers that came due meanwhile
    /// fire on the next [`run`](Instance::run).
    pub fn restore(process: std::sync::Arc<P>, s: Snapshot) -> Result<Self, Fault> {
        s.check_definition(&*process).map_err(incident)?;
        let tables = process.tables();
        let clock = Clock::start();
        let node = |v: Value| {
            serde_json::from_value::<P::Node>(v)
                .map_err(|e| incident(format!("snapshot node does not fit {}: {e}", P::ID)))
        };

        let mut scope_list = Vec::with_capacity(s.scopes.len());
        for sc in s.scopes {
            if tables.scopes.get(sc.def as usize).is_none() {
                return Err(incident(format!("snapshot has unknown scope {}", sc.def)));
            }
            scope_list.push((
                sc.id,
                ScopeInst {
                    def: ScopeId(sc.def),
                    parent: sc.parent,
                    owner: sc.owner.map(node).transpose()?,
                    owner_token: sc.owner_token,
                    vars: sc.vars,
                    tokens: BTreeSet::new(),
                    children: BTreeSet::new(),
                },
            ));
        }
        let mut scopes = Scopes::from_parts(scope_list, s.next_scope);
        if scopes.get(ROOT).is_none() {
            return Err(incident("snapshot has no root scope"));
        }

        let mut tokens = std::collections::BTreeMap::new();
        let mut ready = std::collections::VecDeque::new();
        for t in s.tokens {
            let Some(sc) = scopes.get_mut(t.scope) else {
                return Err(incident(format!("token {} is in a missing scope", t.id)));
            };
            sc.tokens.insert(t.id);
            let state = match t.state {
                StateSnap::Ready => {
                    ready.push_back(t.id);
                    TokenState::Ready
                }
                StateSnap::Waiting(slots) => TokenState::Waiting(
                    slots
                        .into_iter()
                        .map(|sl| {
                            Ok(Slot {
                                armed: armed_of(sl.armed, &clock),
                                next: node(sl.next)?,
                                retry: sl.retry,
                            })
                        })
                        .collect::<Result<_, Fault>>()?,
                ),
                StateSnap::Owning(next) => TokenState::Owning(Some(node(next)?)),
            };
            let mut arms = Vec::with_capacity(t.arms.len());
            for a in t.arms {
                if tables.boundaries.get(a.boundary).is_none() {
                    return Err(incident(format!(
                        "snapshot has unknown boundary {}",
                        a.boundary
                    )));
                }
                arms.push(Arm {
                    boundary: a.boundary,
                    armed: armed_of(a.armed, &clock),
                });
            }
            tokens.insert(
                t.id,
                Token {
                    node: node(t.node)?,
                    scope: t.scope,
                    attempt: t.attempt,
                    run: 0,
                    state,
                    arms,
                },
            );
        }

        let mut joins = Joins::default();
        for (scope, j, n) in s.arrived {
            joins.arrived.insert((scope, JoinId(j)), n);
        }
        for (scope, j, n, next) in s.pending {
            joins.pending.insert((scope, JoinId(j)), (n, node(next)?));
        }

        let mut i = Instance::new_empty(process, scopes, tokens, joins, clock);
        i.ready = ready;
        i.trace = s.trace.iter().map(|e| intern(e)).collect();
        i.next_token = s.next_token;
        i.next_task = s.next_task;
        match s.done {
            Some(DoneSnap::Completed) => i.outcome = Some(Outcome::Completed),
            Some(DoneSnap::Terminated) => i.outcome = Some(Outcome::Terminated),
            Some(DoneSnap::Failed(m)) => i.failed = Some(Fault::Incident(m)),
            None => {}
        }
        Ok(i)
    }
}
