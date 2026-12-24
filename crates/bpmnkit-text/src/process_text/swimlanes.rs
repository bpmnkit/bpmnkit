//! Port of `bpmn/process-text.ts`'s `readLanes`, `clashOwner`, `keepBoundariesWithHosts`,
//! `fillLanes`, `readPools`, `messageEnds` and `readMessages`: the `lane`, `pool` and `msg`
//! lines as compact lanes, participants and message flows.
//!
//! TS shares lane objects between maps and mutates them; here lanes are a `Vec` and the
//! maps hold indices into it. A lane's members are keyed by the order they were listed in,
//! so that one moving to another lane does not cost a pass over the list.

use bpmnkit_bpmn::slug::unique_id;
use bpmnkit_bpmn::swimlanes::message_end_problem;
use indexmap::{IndexMap, IndexSet};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use super::assemble::problem;
use super::flow_edges::FlowEdges;
use super::reader::{Reader, WrittenRef};
use super::tokens::{name_from_id, Node};
use super::ProcessTextProblem;
use crate::compact::{CompactElement, CompactLane, CompactMessageFlow, CompactParticipant};

/// A lane being read: every one has a member list, possibly empty.
struct Lane {
    id: String,
    name: Option<String>,
    members: BTreeMap<usize, String>,
}

/// The lane each listed node is in, and its key among that lane's members.
type Placed = IndexMap<String, (usize, usize)>;

/// `clashOwner`: what an id already in use names, for a problem.
fn clash_owner<'a>(
    id: &str,
    nodes: &IndexMap<String, Node>,
    mut lane_ids: impl Iterator<Item = &'a str>,
) -> &'static str {
    if nodes.contains_key(id) {
        "a node's"
    } else if lane_ids.any(|lane| lane == id) {
        "a lane's"
    } else {
        "already used"
    }
}

/// `readLanes`: the `lane` lines as compact lanes, in the order first written. A lane
/// written twice gathers both lines' members; a node listed in two lanes stays in the later
/// one. Members that are not top-level nodes are left out: while streaming silently, since
/// they may yet be declared.
pub(crate) fn read_lanes(
    reader: &Reader,
    nodes: &IndexMap<String, Node>,
    child_nodes: &[Node],
    taken: &mut IndexSet<String>,
    final_: bool,
    problems: &mut Vec<ProcessTextProblem>,
) -> Vec<CompactLane> {
    let mut lanes: Vec<Lane> = Vec::new();
    let mut by_written: IndexMap<&str, usize> = IndexMap::new();
    let mut lane_of_node: Placed = IndexMap::new();
    let mut listed = 0;
    let mut containers: HashMap<&str, Option<&str>> = HashMap::new();
    for child in child_nodes {
        containers
            .entry(&child.element.id)
            .or_insert(child.inside.as_deref());
    }
    let mut listed_on: IndexMap<String, u32> = IndexMap::new();
    for line in &reader.lanes {
        let lane = match by_written.get(line.written.as_str()) {
            Some(&index) => {
                if let Some(name) = &line.name {
                    lanes[index].name = Some(name.clone());
                }
                index
            }
            None => {
                let mut id = line.written.clone();
                if taken.contains(&id) {
                    id = unique_id(&format!("{}_lane", line.written), taken);
                    let owner = clash_owner(
                        &line.written,
                        nodes,
                        lanes.iter().map(|lane| lane.id.as_str()),
                    );
                    problems.push(problem(
                        line.line,
                        format!(
                            "lane {}: the id is {owner}; wrote the lane as \"{id}\"",
                            line.written
                        ),
                    ));
                } else {
                    taken.insert(id.clone());
                }
                let name = if line.unnamed {
                    None
                } else {
                    Some(
                        line.name
                            .clone()
                            .unwrap_or_else(|| name_from_id(&line.written)),
                    )
                };
                lanes.push(Lane {
                    id,
                    name,
                    members: BTreeMap::new(),
                });
                by_written.insert(&line.written, lanes.len() - 1);
                lanes.len() - 1
            }
        };
        for r in &line.members {
            let id = reader.resolve(r);
            if !nodes.contains_key(&id) {
                let container = containers.get(id.as_str()).copied().flatten();
                if let Some(container) = container {
                    problems.push(problem(
                        line.line,
                        format!(
                            "lane {}: \"{}\" is inside \"{container}\", and a lane holds only top-level nodes; left out",
                            line.written, r.written
                        ),
                    ));
                } else if final_ {
                    problems.push(problem(
                        line.line,
                        format!(
                            "lane {}: \"{}\" is not a node of the diagram; left out",
                            line.written, r.written
                        ),
                    ));
                }
                continue;
            }
            let before = lane_of_node.get(&id).copied();
            if before.is_some_and(|(before, _)| before == lane) {
                continue;
            }
            if let Some((before, at)) = before {
                lanes[before].members.remove(&at);
                problems.push(problem(
                    line.line,
                    format!(
                        "lane {}: \"{}\" is already in lane {}; moved it to {}",
                        line.written, r.written, lanes[before].id, lanes[lane].id
                    ),
                ));
            }
            listed += 1;
            lanes[lane].members.insert(listed, id.clone());
            lane_of_node.insert(id.clone(), (lane, listed));
            listed_on.insert(id, line.line);
        }
    }
    keep_boundaries_with_hosts(
        &mut lanes,
        &mut lane_of_node,
        listed,
        nodes,
        &listed_on,
        problems,
    );
    lanes
        .into_iter()
        .map(|lane| CompactLane {
            id: lane.id,
            name: lane.name,
            members: Some(lane.members.into_values().collect()),
            lanes: None,
        })
        .collect()
}

/// `keepBoundariesWithHosts`: moves a boundary event a lane line put apart from its host
/// into the host's lane. Layout draws it on the host's border, so any other lane would claim
/// a node it does not contain.
fn keep_boundaries_with_hosts(
    lanes: &mut [Lane],
    lane_of_node: &mut Placed,
    mut listed: usize,
    nodes: &IndexMap<String, Node>,
    listed_on: &IndexMap<String, u32>,
    problems: &mut Vec<ProcessTextProblem>,
) {
    for lane in 0..lanes.len() {
        for (at, id) in lanes[lane].members.clone() {
            let Some(host) = nodes
                .get(&id)
                .and_then(|node| node.element.attached_to.as_deref())
            else {
                continue;
            };
            let Some(&(host_lane, _)) = lane_of_node.get(host).filter(|&&(h, _)| h != lane) else {
                continue;
            };
            lanes[lane].members.remove(&at);
            listed += 1;
            lanes[host_lane].members.insert(listed, id.clone());
            lane_of_node.insert(id.clone(), (host_lane, listed));
            problems.push(problem(
                listed_on.get(&id).copied().unwrap_or(0),
                format!(
                    "lane {}: \"{id}\" is a boundary event on \"{host}\"; put it in {host}'s lane {}",
                    lanes[lane].id, lanes[host_lane].id
                ),
            ));
        }
    }
}

/// `fillLanes`: puts every node no lane names in a neighbour's lane: a boundary event in
/// its host's, anything else in its first predecessor's, else its first successor's, else
/// the first lane. Join gateways and end events the parser added are such nodes, so they
/// land beside what they connect.
pub(crate) fn fill_lanes(
    lanes: &mut [CompactLane],
    nodes: &IndexMap<String, Node>,
    edges: &FlowEdges,
    fixes: &mut Vec<String>,
) {
    let count = nodes.len();
    let mut fill = Filling {
        lanes,
        nodes,
        edges,
        fixes,
        lane_of: HashMap::new(),
        attached: HashMap::new(),
        ready: BinaryHeap::new(),
        leading: BinaryHeap::new(),
    };
    for (index, lane) in fill.lanes.iter().enumerate() {
        for id in lane.members.iter().flatten() {
            fill.lane_of.insert(id.clone(), index);
        }
    }
    for (id, node) in nodes {
        if let Some(host) = node.element.attached_to.as_deref() {
            fill.attached.entry(host).or_default().push(id);
        }
    }
    // Passes over the nodes in order, each placing every node with a placed neighbour,
    // until none is left. `ready` holds only the nodes a pass would place, by the pass and
    // position it would reach them at (`pass * count + position`), so a pass costs what it
    // places. `after` is the first such time still to come.
    for id in nodes.keys() {
        if fill.lane_of.contains_key(id) {
            fill.ready_neighbours(id, 0);
        }
    }
    let mut after = 0;
    loop {
        while let Some(Reverse(time)) = fill.ready.pop() {
            after = time + 1;
            let Some((id, node)) = nodes.get_index(time % count) else {
                continue;
            };
            if fill.lane_of.contains_key(id) {
                continue;
            }
            let lane = match node.element.attached_to.as_deref() {
                Some(host) => fill.lane_of.get(host).copied(),
                None => fill.by_neighbour(id, true),
            };
            let Some(lane) = lane else {
                continue;
            };
            fill.put(id, lane);
            fill.ready_neighbours(id, after);
        }
        // No predecessor left to follow: the first node with a placed successor
        let next = std::iter::from_fn(|| fill.leading.pop())
            .filter_map(|Reverse(index)| nodes.get_index(index))
            .map(|(id, _)| id)
            .find(|id| !fill.lane_of.contains_key(*id));
        let Some(id) = next else {
            break;
        };
        let Some(lane) = fill.by_neighbour(id, false) else {
            continue;
        };
        fill.put(id, lane);
        // From the start of the next pass.
        after = after.div_ceil(count) * count;
        fill.ready_neighbours(id, after);
    }
    if !fill.lanes.is_empty() {
        for id in nodes.keys() {
            if !fill.lane_of.contains_key(id) {
                fill.put(id, 0);
            }
        }
    }
}

struct Filling<'a> {
    lanes: &'a mut [CompactLane],
    nodes: &'a IndexMap<String, Node>,
    edges: &'a FlowEdges,
    fixes: &'a mut Vec<String>,
    lane_of: HashMap<String, usize>,
    /// The boundary events on each host.
    attached: HashMap<&'a str, Vec<&'a str>>,
    ready: BinaryHeap<Reverse<usize>>,
    /// Positions of the nodes with a placed successor, which count once `ready` is empty.
    leading: BinaryHeap<Reverse<usize>>,
}

impl Filling<'_> {
    fn put(&mut self, id: &str, lane: usize) {
        self.lanes[lane]
            .members
            .get_or_insert_with(Vec::new)
            .push(id.to_owned());
        self.lane_of.insert(id.to_owned(), lane);
        self.fixes.push(format!(
            "put \"{id}\", which no lane named, in lane {}",
            self.lanes[lane].id
        ));
    }

    /// The lane of the first edge end on the predecessor (`before`) or successor side of
    /// `id` that has one.
    fn by_neighbour(&self, id: &str, before: bool) -> Option<usize> {
        let edges = if before {
            self.edges.in_to(id)
        } else {
            self.edges.out_of(id)
        };
        edges.into_iter().find_map(|e| {
            let edge = &self.edges[e];
            let other = if before { &edge.from } else { &edge.to };
            self.lane_of.get(other).copied()
        })
    }

    /// Queues what placing `id` made placeable, at or after the time `after`.
    fn ready_neighbours(&mut self, id: &str, after: usize) {
        let count = self.nodes.len();
        let hosted = self.attached.get(id).into_iter().flatten().copied();
        let following: Vec<usize> = self.edges.out_of(id);
        let following = following
            .iter()
            .map(|&e| self.edges[e].to.as_str())
            .filter(|to| {
                self.nodes
                    .get(*to)
                    .is_none_or(|n| n.element.attached_to.is_none())
            });
        for other in hosted.chain(following) {
            let Some(index) = self.nodes.get_index_of(other) else {
                continue;
            };
            if self.lane_of.contains_key(other) {
                continue;
            }
            // The first time from `after` on that a pass is at this position
            let pass = after.saturating_sub(index).div_ceil(count);
            self.ready.push(Reverse(pass * count + index));
        }
        for e in self.edges.in_to(id) {
            let from = &self.edges[e].from;
            if let Some(index) = self.nodes.get_index_of(from) {
                if !self.lane_of.contains_key(from) {
                    self.leading.push(Reverse(index));
                }
            }
        }
    }
}

/// `readPools`: the `pool` lines as black-box participants, keyed by the id they were
/// written with.
pub(crate) fn read_pools(
    reader: &Reader,
    nodes: &IndexMap<String, Node>,
    lanes: &[CompactLane],
    taken: &mut IndexSet<String>,
    problems: &mut Vec<ProcessTextProblem>,
) -> IndexMap<String, CompactParticipant> {
    let mut pools: IndexMap<String, CompactParticipant> = IndexMap::new();
    for line in &reader.pools {
        if let Some(known) = pools.get_mut(&line.written) {
            if let Some(name) = &line.name {
                known.name = Some(name.clone());
            }
            continue;
        }
        let mut id = line.written.clone();
        if taken.contains(&id) {
            id = unique_id(&format!("{}_pool", line.written), taken);
            let owner = clash_owner(
                &line.written,
                nodes,
                lanes.iter().map(|lane| lane.id.as_str()),
            );
            problems.push(problem(
                line.line,
                format!(
                    "pool {}: the id is {owner}; wrote the pool as \"{id}\"",
                    line.written
                ),
            ));
        } else {
            taken.insert(id.clone());
        }
        pools.insert(
            line.written.clone(),
            CompactParticipant {
                id,
                name: line.name.clone(),
                process_id: None,
            },
        );
    }
    pools
}

/// One end of a `msg` line, resolved.
#[derive(Clone, Copy)]
enum MessageEnd<'a> {
    Pool(&'a str),
    Node(&'a str, &'a CompactElement),
}

/// `messageEnds`: resolves the two ends of a `msg` line. An id that names both a node and a
/// pool (the pool was renamed `<id>_pool`) means whichever makes one end a node and the
/// other a pool; when both ends are such ids, a node sends to a pool.
fn message_ends<'a>(
    reader: &Reader,
    nodes: &'a IndexMap<String, Node>,
    pools: &'a IndexMap<String, CompactParticipant>,
    from: &WrittenRef,
    to: &WrittenRef,
) -> (Option<MessageEnd<'a>>, Option<MessageEnd<'a>>) {
    let candidates = |r: &WrittenRef| {
        let pool = pools.get(&r.written).map(|pool| MessageEnd::Pool(&pool.id));
        let node = nodes
            .get_key_value(&reader.resolve(r))
            .map(|(id, node)| MessageEnd::Node(id, &node.element));
        (pool, node)
    };
    let (a_pool, a_node) = candidates(from);
    let (b_pool, b_node) = candidates(to);
    match (a_pool, a_node, b_pool, b_node) {
        (Some(_), Some(_), Some(_), Some(_)) => (a_node, b_pool),
        (Some(_), Some(_), _, _) => (
            if b_pool.is_some() && b_node.is_none() {
                a_node
            } else {
                a_pool
            },
            b_pool.or(b_node),
        ),
        (_, _, Some(_), Some(_)) => (
            a_pool.or(a_node),
            if a_pool.is_some() && a_node.is_none() {
                b_node
            } else {
                b_pool
            },
        ),
        _ => (a_pool.or(a_node), b_pool.or(b_node)),
    }
}

/// `readMessages`: the `msg` lines as message flows. One end is a node of the process and
/// the other a pool: the process's own pool has no line, so a message inside it would be a
/// sequence flow drawn the wrong way.
pub(crate) fn read_messages(
    reader: &Reader,
    nodes: &IndexMap<String, Node>,
    pools: &IndexMap<String, CompactParticipant>,
    taken: &mut IndexSet<String>,
    final_: bool,
    problems: &mut Vec<ProcessTextProblem>,
) -> Vec<CompactMessageFlow> {
    let mut flows: Vec<CompactMessageFlow> = Vec::new();
    let mut seen: IndexSet<String> = IndexSet::new();
    let mut number = 0u32;
    for line in &reader.messages {
        let what = format!("msg {} > {}", line.from.written, line.to.written);
        let mut refuse = |reason: &str| {
            problems.push(problem(line.line, format!("{what}: {reason}; left out")));
        };
        let (from, to) = message_ends(reader, nodes, pools, &line.from, &line.to);
        let (Some(from), Some(to)) = (from, to) else {
            let missing = if from.is_none() {
                &line.from.written
            } else {
                &line.to.written
            };
            if final_ {
                refuse(&format!("\"{missing}\" is not a node or a pool"));
            }
            continue;
        };
        let (source, target) = match (from, to) {
            (MessageEnd::Pool(_), MessageEnd::Pool(_)) => {
                refuse("both ends are pools; one end must be a node of the process");
                continue;
            }
            (MessageEnd::Node(..), MessageEnd::Node(..)) => {
                refuse(
                    "both ends are in this process; a message goes to or comes from a pool line",
                );
                continue;
            }
            (MessageEnd::Node(source, element), MessageEnd::Pool(target)) => {
                let trigger = element.event_type.as_deref();
                if let Some(reason) = message_end_problem(&element.type_, trigger, true) {
                    refuse(&reason);
                    continue;
                }
                (source, target)
            }
            (MessageEnd::Pool(source), MessageEnd::Node(target, element)) => {
                let trigger = element.event_type.as_deref();
                if let Some(reason) = message_end_problem(&element.type_, trigger, false) {
                    refuse(&reason);
                    continue;
                }
                (source, target)
            }
        };
        if !seen.insert(format!("{source}>{target}")) {
            continue;
        }
        let id = loop {
            number += 1;
            let id = format!("MessageFlow_{number}");
            if !taken.contains(&id) {
                break id;
            }
        };
        taken.insert(id.clone());
        flows.push(CompactMessageFlow {
            id,
            source: source.to_owned(),
            target: target.to_owned(),
            name: line.name.clone(),
        });
    }
    flows
}
