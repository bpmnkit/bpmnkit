//! BPMN model to `ProcessIr`. Collects every diagnostic instead of stopping at the first, so
//! one run reports everything that blocks compilation.

use std::collections::{BTreeMap, BTreeSet};

use bpmnkit_bpmn::zeebe::{get_zeebe_extensions, ZeebeExtensions, ZeebeFormDefinition};
use bpmnkit_bpmn::{
    BpmnBoundaryEvent, BpmnDefinitions, BpmnEventDefinition, BpmnFlowElement, BpmnFlowNodeBase,
    BpmnMultiInstanceLoopCharacteristics, BpmnProcess, BpmnProcessContents,
    BpmnTimerEventDefinition, XmlElement,
};
use bpmnkit_feel::ParseOptions;

use super::analyze;
use super::diag::Diag;
use super::ir::*;

pub(super) fn process(
    defs: &BpmnDefinitions,
    p: &BpmnProcess,
    dmn: &[(String, String)],
    known: &BTreeSet<String>,
) -> (ProcessIr, Vec<Diag>) {
    let mut cx = Ctx {
        defs,
        dmn,
        diags: Vec::new(),
        nodes: Vec::new(),
        scopes: vec![Scope {
            id: ScopeId(0),
            parent: None,
            owner: None,
            start: Vec::new(),
        }],
        exprs: Vec::new(),
        expr_ix: BTreeMap::new(),
        messages: BTreeSet::new(),
        decisions: BTreeSet::new(),
    };
    let start = cx.container(&p.contents, ScopeId(0));
    if start.is_empty() {
        cx.diags
            .push(Diag::invalid(&p.id, "process has no start event"));
    }
    cx.scopes[0].start = start.iter().map(|s| s.node).collect();
    analyze::classify_or_joins(&mut cx.nodes);
    analyze::check_event_gateways(&cx.nodes, &mut cx.diags);
    analyze::check_calls(&cx.nodes, known, &mut cx.diags);
    let ir = ProcessIr {
        id: p.id.clone(),
        name: p.name.clone(),
        nodes: cx.nodes,
        scopes: cx.scopes,
        start,
        messages: cx.messages.into_iter().collect(),
        decisions: cx.decisions.into_iter().collect(),
        exprs: cx.exprs,
    };
    (ir, cx.diags)
}

struct Ctx<'a> {
    defs: &'a BpmnDefinitions,
    dmn: &'a [(String, String)],
    diags: Vec<Diag>,
    nodes: Vec<Node>,
    scopes: Vec<Scope>,
    exprs: Vec<Expr>,
    expr_ix: BTreeMap<(ExprKind, String), ExprId>,
    messages: BTreeSet<String>,
    decisions: BTreeSet<String>,
}

#[derive(Clone, Copy)]
enum Gw {
    Xor,
    And,
    Or,
}

/// Per-container bookkeeping (process or sub-process body).
#[derive(Default)]
struct Cont<'a> {
    incoming: BTreeMap<&'a str, usize>,
    outgoing: BTreeMap<&'a str, usize>,
    /// Sources that have at least one conditional flow.
    cond_src: BTreeSet<&'a str>,
    /// element id to (entry, exit): they differ for a split mixed gateway.
    map: BTreeMap<String, (NodeId, NodeId)>,
    /// Gateways whose flows may carry conditions: exclusive and inclusive.
    cond_ok: BTreeSet<String>,
    /// Gateways with more than one outgoing flow: each needs a condition or the default.
    multi: BTreeSet<String>,
    defaults: BTreeMap<String, String>,
    boundaries: Vec<(&'a BpmnBoundaryEvent, NodeId)>,
    /// Elements already reported as unsupported: flows touching them are dropped silently
    /// instead of piling a second diagnostic on top.
    skipped: BTreeSet<String>,
    starts: Vec<Start>,
}

/// Job type, retries and task headers.
type JobParts = (String, Option<String>, Vec<(String, String)>);

fn child<'a>(els: &'a [XmlElement], local: &str) -> Option<&'a XmlElement> {
    els.iter().find(|e| e.local_name() == local)
}

impl<'a> Ctx<'a> {
    fn container(&mut self, c: &'a BpmnProcessContents, scope: ScopeId) -> Vec<Start> {
        let mut st = Cont::default();
        for f in &c.sequence_flows {
            *st.outgoing.entry(&f.source_ref).or_default() += 1;
            *st.incoming.entry(&f.target_ref).or_default() += 1;
            if f.condition_expression.is_some() {
                st.cond_src.insert(&f.source_ref);
            }
        }
        for el in &c.flow_elements {
            self.element(el, scope, &mut st);
        }
        self.attach_boundaries(&mut st);
        self.wire_flows(c, &mut st);
        st.starts
    }

    fn add(
        &mut self,
        bpmn_id: &str,
        name: Option<&String>,
        scope: ScopeId,
        kind: NodeKind,
    ) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(Node {
            id,
            bpmn_id: bpmn_id.to_owned(),
            name: name.cloned(),
            scope,
            kind,
            out: Vec::new(),
            boundaries: Vec::new(),
            input: Vec::new(),
            output: Vec::new(),
            mi: None,
        });
        id
    }

    /// `=expr` is FEEL and parse-checked; anything else is a literal unless `feel_only`.
    fn expr(&mut self, element: &str, text: &str, feel_only: bool) -> Option<ExprId> {
        let t = text.trim();
        let (kind, src) = match t.strip_prefix('=') {
            Some(rest) => (ExprKind::Feel, rest.trim()),
            None => (ExprKind::Literal, t),
        };
        if kind == ExprKind::Literal && feel_only {
            self.diags.push(Diag::invalid(
                element,
                format!("expected a FEEL expression starting with '=', got {t:?}"),
            ));
            return None;
        }
        if kind == ExprKind::Feel {
            if let Err(e) = bpmnkit_feel::parse(src, &ParseOptions::default()) {
                self.diags.push(Diag::invalid(
                    element,
                    format!("invalid FEEL expression {src:?}: {e}"),
                ));
                return None;
            }
        }
        let next = ExprId(self.exprs.len() as u32);
        let id = *self.expr_ix.entry((kind, src.to_owned())).or_insert(next);
        if id == next {
            self.exprs.push(Expr {
                source: src.to_owned(),
                kind,
            });
        }
        Some(id)
    }

    fn element(&mut self, el: &'a BpmnFlowElement, scope: ScopeId, st: &mut Cont<'a>) {
        use BpmnFlowElement as E;
        let base = el.base();
        let id = base.id.as_str();
        let ext = get_zeebe_extensions(&base.extension_elements);
        if base.is_for_compensation == Some(true) {
            self.diags
                .push(Diag::unsupported(id, "compensation activity"));
            st.skipped.insert(id.to_owned());
            return;
        }
        if ext
            .execution_listeners
            .as_ref()
            .is_some_and(|l| !l.is_empty())
            || ext.task_listeners.as_ref().is_some_and(|l| !l.is_empty())
        {
            self.diags
                .push(Diag::unsupported(id, "execution/task listeners"));
        }
        let name = base.name.as_ref();
        let kind = match el {
            E::DataObject(_) | E::DataObjectReference(_) | E::DataStoreReference(_) => return,
            E::AdHocSubProcess(_)
            | E::EventSubProcess(_)
            | E::Transaction(_)
            | E::ComplexGateway(_) => {
                self.diags.push(Diag::unsupported(id, el.type_name()));
                st.skipped.insert(id.to_owned());
                return;
            }
            E::SubProcess(s) if s.triggered_by_event == Some(true) => {
                self.diags.push(Diag::unsupported(id, "event sub-process"));
                st.skipped.insert(id.to_owned());
                return;
            }
            E::ExclusiveGateway(g) => {
                return self.gateway(base, scope, Gw::Xor, g.default.as_ref(), st)
            }
            E::InclusiveGateway(g) => {
                return self.gateway(base, scope, Gw::Or, g.default.as_ref(), st)
            }
            E::ParallelGateway(b) => return self.gateway(b, scope, Gw::And, None, st),
            E::EventBasedGateway(_) => NodeKind::EventGw,
            E::BoundaryEvent(b) => {
                let n = self.add(id, name, scope, NodeKind::Pass);
                self.decorate(n, id, &ext, None);
                st.map.insert(id.to_owned(), (n, n));
                st.boundaries.push((b, n));
                return;
            }
            E::StartEvent(e) => {
                let sk = self.start_event(id, &e.event_definitions, scope);
                let n = self.add(id, name, scope, NodeKind::Pass);
                self.decorate(n, id, &ext, None);
                st.map.insert(id.to_owned(), (n, n));
                st.starts.push(Start { node: n, kind: sk });
                return;
            }
            E::EndEvent(e) => self.end_event(id, &e.event_definitions, &ext),
            E::IntermediateCatchEvent(e) => self.catch_event(id, &e.event_definitions),
            E::IntermediateThrowEvent(e) => match e.event_definitions.as_slice() {
                [] => NodeKind::Pass,
                [BpmnEventDefinition::Message(_)] => self.throw(id, &ext),
                [d] => self.unsupported_def(id, d),
                _ => self.multiple_defs(id),
            },
            E::Task(_) | E::ManualTask(_) => NodeKind::Pass,
            E::UserTask(_) => NodeKind::UserTask {
                form: ext.form_definition.as_ref().map(|f| match f {
                    ZeebeFormDefinition::FormId { form_id, .. } => form_id.clone(),
                    ZeebeFormDefinition::FormKey { form_key } => form_key.clone(),
                    ZeebeFormDefinition::ExternalReference { external_reference } => {
                        external_reference.clone()
                    }
                }),
                assignee: ext
                    .assignment_definition
                    .as_ref()
                    .and_then(|a| a.assignee.clone()),
                candidate_groups: ext
                    .assignment_definition
                    .as_ref()
                    .and_then(|a| a.candidate_groups.clone()),
                candidate_users: ext
                    .assignment_definition
                    .as_ref()
                    .and_then(|a| a.candidate_users.clone()),
            },
            E::ServiceTask(_) => self.job(id, &ext),
            E::SendTask(_) => self.throw(id, &ext),
            E::ReceiveTask(t) => match self.message(id, t.message_ref.as_deref(), true) {
                Some((name, key)) => NodeKind::CatchMessage { name, key },
                None => NodeKind::Pass,
            },
            E::ScriptTask(_) => self.script(id, base, &ext),
            E::BusinessRuleTask(_) => self.business_rule(id, &ext),
            E::CallActivity(_) => self.call(id, &ext),
            E::SubProcess(s) => {
                let sid = ScopeId(self.scopes.len() as u32);
                let n = self.add(id, name, scope, NodeKind::SubProcess { scope: sid });
                self.scopes.push(Scope {
                    id: sid,
                    parent: Some(scope),
                    owner: Some(n),
                    start: Vec::new(),
                });
                let mi = self.mi(id, s.loop_characteristics.as_ref());
                self.decorate(n, id, &ext, mi);
                st.map.insert(id.to_owned(), (n, n));
                let starts = self.container(&s.contents, sid);
                if starts.is_empty() {
                    self.diags
                        .push(Diag::invalid(id, "sub-process has no start event"));
                }
                self.scopes[sid.0 as usize].start = starts.iter().map(|s| s.node).collect();
                return;
            }
        };
        let lc = match el {
            E::Task(a)
            | E::ServiceTask(a)
            | E::ScriptTask(a)
            | E::UserTask(a)
            | E::BusinessRuleTask(a)
            | E::ManualTask(a)
            | E::CallActivity(a) => a.loop_characteristics.as_ref(),
            E::SendTask(t) | E::ReceiveTask(t) => t.loop_characteristics.as_ref(),
            _ => None,
        };
        let mi = self.mi(id, lc);
        let n = self.add(id, name, scope, kind);
        self.decorate(n, id, &ext, mi);
        st.map.insert(id.to_owned(), (n, n));
    }

    /// ioMapping and multi-instance info shared by every non-gateway node.
    fn decorate(&mut self, n: NodeId, id: &str, ext: &ZeebeExtensions, mi: Option<Mi>) {
        let mut input = Vec::new();
        let mut output = Vec::new();
        if let Some(io) = &ext.io_mapping {
            for e in &io.inputs {
                if let Some(expr) = self.expr(id, &e.source, false) {
                    input.push(IoMap {
                        expr,
                        target: e.target.clone(),
                    });
                }
            }
            for e in &io.outputs {
                if let Some(expr) = self.expr(id, &e.source, false) {
                    output.push(IoMap {
                        expr,
                        target: e.target.clone(),
                    });
                }
            }
        }
        let node = &mut self.nodes[n.0 as usize];
        node.input = input;
        node.output = output;
        node.mi = mi;
    }

    fn gateway(
        &mut self,
        base: &BpmnFlowNodeBase,
        scope: ScopeId,
        gw: Gw,
        default: Option<&String>,
        st: &mut Cont<'a>,
    ) {
        let id = base.id.as_str();
        let n_in = st.incoming.get(id).copied().unwrap_or(0);
        let n_out = st.outgoing.get(id).copied().unwrap_or(0);
        let has_cond = st.cond_src.contains(id);
        // An exclusive merge needs no join node: any arriving token just continues.
        let (join, fork) = match gw {
            Gw::Xor => (
                None,
                if n_out > 1 || has_cond {
                    NodeKind::Xor
                } else {
                    NodeKind::Pass
                },
            ),
            Gw::And => (
                (n_in > 1).then_some(NodeKind::AndJoin { arity: n_in as u32 }),
                if n_out > 1 {
                    NodeKind::AndFork
                } else {
                    NodeKind::Pass
                },
            ),
            Gw::Or => (
                (n_in > 1).then(|| NodeKind::OrJoin {
                    upstream: Vec::new(),
                }),
                if n_out > 1 || has_cond {
                    NodeKind::OrFork
                } else {
                    NodeKind::Pass
                },
            ),
        };
        let name = base.name.as_ref();
        let (entry, exit) = match (join, fork) {
            (Some(j), NodeKind::Pass) => {
                let n = self.add(id, name, scope, j);
                (n, n)
            }
            (Some(j), f) => {
                let a = self.add(id, name, scope, j);
                let b = self.add(&format!("{id}#fork"), name, scope, f);
                self.nodes[a.0 as usize].out.push(Flow {
                    target: b,
                    cond: None,
                    default: false,
                });
                (a, b)
            }
            (None, f) => {
                let n = self.add(id, name, scope, f);
                (n, n)
            }
        };
        st.map.insert(id.to_owned(), (entry, exit));
        if matches!(gw, Gw::Xor | Gw::Or) {
            st.cond_ok.insert(id.to_owned());
            if n_out > 1 {
                st.multi.insert(id.to_owned());
            }
            if let Some(d) = default {
                st.defaults.insert(id.to_owned(), d.clone());
            }
        }
    }

    fn wire_flows(&mut self, c: &'a BpmnProcessContents, st: &mut Cont<'a>) {
        let mut default_seen: BTreeSet<&str> = BTreeSet::new();
        for f in &c.sequence_flows {
            let (src, tgt) = (
                st.map.get(&f.source_ref).copied(),
                st.map.get(&f.target_ref).copied(),
            );
            let (Some((_, exit)), Some((entry, _))) = (src, tgt) else {
                if !st.skipped.contains(&f.source_ref) && !st.skipped.contains(&f.target_ref) {
                    let missing = if src.is_none() {
                        &f.source_ref
                    } else {
                        &f.target_ref
                    };
                    self.diags.push(Diag::invalid(
                        &f.id,
                        format!("flow refers to unknown element {missing:?}"),
                    ));
                }
                continue;
            };
            let default = st.defaults.get(&f.source_ref).is_some_and(|d| *d == f.id);
            if default {
                default_seen.insert(&f.source_ref);
            }
            let cond = match &f.condition_expression {
                // Zeebe ignores a condition on the default flow.
                Some(_) if default => None,
                Some(ce) if st.cond_ok.contains(&f.source_ref) => self.expr(&f.id, &ce.text, true),
                Some(_) => {
                    self.diags.push(Diag::invalid(
                        &f.id,
                        "condition on a flow that does not leave an exclusive or inclusive gateway",
                    ));
                    None
                }
                None => {
                    if st.multi.contains(&f.source_ref) && !default {
                        self.diags.push(Diag::invalid(&f.id, "flow out of a gateway with several outgoing flows needs a condition or must be the default flow"));
                    }
                    None
                }
            };
            self.nodes[exit.0 as usize].out.push(Flow {
                target: entry,
                cond,
                default,
            });
        }
        for (gw, flow) in &st.defaults {
            if !default_seen.contains(gw.as_str()) {
                self.diags.push(Diag::invalid(
                    gw,
                    format!("default flow {flow:?} is not an outgoing flow of the gateway"),
                ));
            }
        }
    }

    fn attach_boundaries(&mut self, st: &mut Cont<'a>) {
        for (b, bn) in std::mem::take(&mut st.boundaries) {
            let id = b.base.id.as_str();
            let Some(&(host, _)) = st.map.get(&b.attached_to_ref) else {
                if !st.skipped.contains(&b.attached_to_ref) {
                    self.diags.push(Diag::invalid(
                        id,
                        format!("attached to unknown activity {:?}", b.attached_to_ref),
                    ));
                }
                continue;
            };
            let kind = match b.event_definitions.as_slice() {
                [] => {
                    self.diags
                        .push(Diag::invalid(id, "boundary event has no event definition"));
                    None
                }
                [BpmnEventDefinition::Timer(t)] => self.timer(id, t).map(BoundaryKind::Timer),
                [BpmnEventDefinition::Message(m)] => self
                    .message(id, m.message_ref.as_deref(), true)
                    .map(|(name, key)| BoundaryKind::Message { name, key }),
                [BpmnEventDefinition::Error(e)] => self
                    .error_code(id, e.error_ref.as_deref(), false)
                    .map(|code| BoundaryKind::Error { code }),
                [d] => {
                    self.unsupported_def(id, d);
                    None
                }
                _ => {
                    self.multiple_defs(id);
                    None
                }
            };
            if let Some(kind) = kind {
                self.nodes[host.0 as usize].boundaries.push(Boundary {
                    node: bn,
                    kind,
                    interrupting: b.cancel_activity != Some(false),
                });
            }
        }
    }

    fn unsupported_def(&mut self, id: &str, d: &BpmnEventDefinition) -> NodeKind {
        self.diags
            .push(Diag::unsupported(id, format!("{} event", d.type_name())));
        NodeKind::Pass
    }

    fn multiple_defs(&mut self, id: &str) -> NodeKind {
        self.diags.push(Diag::unsupported(
            id,
            "event with several event definitions",
        ));
        NodeKind::Pass
    }

    fn start_event(&mut self, id: &str, defs: &[BpmnEventDefinition], scope: ScopeId) -> StartKind {
        let kind = match defs {
            [] => StartKind::None,
            [BpmnEventDefinition::Timer(t)] => {
                self.timer(id, t).map_or(StartKind::None, StartKind::Timer)
            }
            [BpmnEventDefinition::Message(m)] => self
                .message(id, m.message_ref.as_deref(), false)
                .map_or(StartKind::None, |(name, _)| StartKind::Message { name }),
            [d] => {
                self.unsupported_def(id, d);
                StartKind::None
            }
            _ => {
                self.multiple_defs(id);
                StartKind::None
            }
        };
        if scope.0 != 0 && kind != StartKind::None {
            self.diags.push(Diag::unsupported(
                id,
                "timer or message start event inside a sub-process",
            ));
        }
        kind
    }

    fn end_event(
        &mut self,
        id: &str,
        defs: &[BpmnEventDefinition],
        ext: &ZeebeExtensions,
    ) -> NodeKind {
        match defs {
            [] => NodeKind::End,
            [BpmnEventDefinition::Terminate(_)] => NodeKind::Terminate,
            [BpmnEventDefinition::Message(_)] => self.throw(id, ext),
            [BpmnEventDefinition::Error(e)] => {
                match self.error_code(id, e.error_ref.as_deref(), true).flatten() {
                    Some(code) => NodeKind::ErrorEnd { code },
                    None => NodeKind::End,
                }
            }
            [d] => self.unsupported_def(id, d),
            _ => self.multiple_defs(id),
        }
    }

    fn catch_event(&mut self, id: &str, defs: &[BpmnEventDefinition]) -> NodeKind {
        match defs {
            [] => {
                self.diags
                    .push(Diag::invalid(id, "catch event has no event definition"));
                NodeKind::Pass
            }
            [BpmnEventDefinition::Timer(t)] => self
                .timer(id, t)
                .map_or(NodeKind::Pass, NodeKind::CatchTimer),
            [BpmnEventDefinition::Message(m)] => {
                match self.message(id, m.message_ref.as_deref(), true) {
                    Some((name, key)) => NodeKind::CatchMessage { name, key },
                    None => NodeKind::Pass,
                }
            }
            [d] => self.unsupported_def(id, d),
            _ => self.multiple_defs(id),
        }
    }

    fn timer(&mut self, id: &str, t: &BpmnTimerEventDefinition) -> Option<Timer> {
        let set = [&t.time_duration, &t.time_date, &t.time_cycle];
        if set.iter().filter(|s| s.is_some()).count() != 1 {
            self.diags.push(Diag::invalid(
                id,
                "timer needs exactly one of timeDuration, timeDate, timeCycle",
            ));
            return None;
        }
        if let Some(d) = &t.time_duration {
            return self.expr(id, d, false).map(Timer::Duration);
        }
        if let Some(d) = &t.time_date {
            return self.expr(id, d, false).map(Timer::Date);
        }
        let c = t.time_cycle.as_deref().unwrap_or_default();
        let e = self.expr(id, c, false)?;
        let x = &self.exprs[e.0 as usize];
        // ISO 8601 repeating intervals (`R3/PT10S`) are supported; cron is not.
        if x.kind == ExprKind::Literal && !x.source.starts_with('R') {
            self.diags.push(Diag::unsupported(id, "cron timer cycle"));
            return None;
        }
        Some(Timer::Cycle(e))
    }

    /// Resolves a message reference to its name and, when `need_key`, its correlation key.
    fn message(
        &mut self,
        id: &str,
        r: Option<&str>,
        need_key: bool,
    ) -> Option<(String, Option<ExprId>)> {
        let Some(m) = r.and_then(|r| self.defs.messages.iter().find(|m| m.id == r)) else {
            self.diags.push(Diag::invalid(
                id,
                format!("unknown message reference {r:?}"),
            ));
            return None;
        };
        let name = match m.name.as_deref() {
            Some(n) if n.starts_with('=') => {
                self.diags
                    .push(Diag::unsupported(id, "message name given as an expression"));
                return None;
            }
            Some(n) if !n.is_empty() => n.to_owned(),
            _ => {
                self.diags.push(Diag::invalid(id, "message has no name"));
                return None;
            }
        };
        let sub = m
            .extension_elements
            .as_deref()
            .and_then(|e| get_zeebe_extensions(e).subscription);
        let key = match sub {
            Some(s) => self.expr(id, &s.correlation_key, false),
            None => {
                if need_key {
                    self.diags.push(Diag::invalid(
                        id,
                        "message has no zeebe:subscription correlationKey",
                    ));
                }
                None
            }
        };
        self.messages.insert(name.clone());
        Some((name, key))
    }

    /// `Some(None)` is a catch-all boundary (no errorRef or no errorCode); `required` is for
    /// error end events, which must name the code they throw.
    fn error_code(&mut self, id: &str, r: Option<&str>, required: bool) -> Option<Option<String>> {
        let found = match r {
            None => None,
            Some(r) => match self.defs.errors.iter().find(|e| e.id == r) {
                Some(e) => Some(e.error_code.clone()),
                None => {
                    self.diags
                        .push(Diag::invalid(id, format!("unknown error reference {r:?}")));
                    return None;
                }
            },
        };
        match found.flatten() {
            None if required => {
                self.diags.push(Diag::invalid(
                    id,
                    "error end event needs an error with an errorCode",
                ));
                None
            }
            code => Some(code),
        }
    }

    fn job_parts(&mut self, id: &str, ext: &ZeebeExtensions) -> Option<JobParts> {
        let Some(td) = &ext.task_definition else {
            self.diags
                .push(Diag::invalid(id, "missing zeebe:taskDefinition type"));
            return None;
        };
        if td.type_.starts_with('=') {
            self.diags
                .push(Diag::unsupported(id, "job type given as an expression"));
            return None;
        }
        if td.type_.is_empty() {
            self.diags.push(Diag::invalid(id, "empty job type"));
            return None;
        }
        let headers = ext
            .task_headers
            .as_ref()
            .map(|h| {
                h.headers
                    .iter()
                    .map(|e| (e.key.clone(), e.value.clone()))
                    .collect()
            })
            .unwrap_or_default();
        Some((td.type_.clone(), td.retries.clone(), headers))
    }

    fn job(&mut self, id: &str, ext: &ZeebeExtensions) -> NodeKind {
        match self.job_parts(id, ext) {
            Some((ty, retries, headers)) => NodeKind::Job {
                ty,
                retries,
                headers,
            },
            None => NodeKind::Pass,
        }
    }

    fn throw(&mut self, id: &str, ext: &ZeebeExtensions) -> NodeKind {
        match self.job_parts(id, ext) {
            Some((ty, retries, headers)) => NodeKind::Throw {
                ty,
                retries,
                headers,
            },
            None => NodeKind::Pass,
        }
    }

    fn script(&mut self, id: &str, base: &BpmnFlowNodeBase, ext: &ZeebeExtensions) -> NodeKind {
        // A job-worker script task (taskDefinition) is just a job.
        if ext.task_definition.is_some() {
            return self.job(id, ext);
        }
        let Some(s) = child(&base.extension_elements, "script") else {
            self.diags.push(Diag::invalid(
                id,
                "script task needs zeebe:script or zeebe:taskDefinition",
            ));
            return NodeKind::Pass;
        };
        let (Some(src), Some(result)) = (s.attr("expression"), s.attr("resultVariable")) else {
            self.diags.push(Diag::invalid(
                id,
                "zeebe:script needs expression and resultVariable",
            ));
            return NodeKind::Pass;
        };
        match self.expr(id, src, true) {
            Some(expr) => NodeKind::Script {
                expr,
                result: result.to_owned(),
            },
            None => NodeKind::Pass,
        }
    }

    fn business_rule(&mut self, id: &str, ext: &ZeebeExtensions) -> NodeKind {
        let Some(d) = &ext.called_decision else {
            return self.job(id, ext);
        };
        // The decision must exist when DMN files are supplied; with none, the emitter
        // cannot embed anything and the check is skipped.
        if !self.dmn.is_empty()
            && !self
                .dmn
                .iter()
                .any(|(_, c)| c.contains(&format!("id=\"{}\"", d.decision_id)))
        {
            self.diags.push(Diag::invalid(
                id,
                format!("decision {:?} not found in the DMN files", d.decision_id),
            ));
        }
        self.decisions.insert(d.decision_id.clone());
        NodeKind::Decision {
            decision_id: d.decision_id.clone(),
            result: d.result_variable.clone(),
        }
    }

    fn call(&mut self, id: &str, ext: &ZeebeExtensions) -> NodeKind {
        let Some(c) = &ext.called_element else {
            self.diags
                .push(Diag::invalid(id, "call activity needs zeebe:calledElement"));
            return NodeKind::Pass;
        };
        if c.process_id.starts_with('=') {
            self.diags.push(Diag::unsupported(
                id,
                "called process given as an expression",
            ));
            return NodeKind::Pass;
        }
        NodeKind::Call {
            process_id: c.process_id.clone(),
            propagate_all_child: c.propagate_all_child_variables.unwrap_or(true),
            propagate_all_parent: c.propagate_all_parent_variables.unwrap_or(true),
        }
    }

    fn mi(&mut self, id: &str, lc: Option<&BpmnMultiInstanceLoopCharacteristics>) -> Option<Mi> {
        let lc = lc?;
        let Some(z) = child(&lc.extension_elements, "loopCharacteristics") else {
            self.diags.push(Diag::invalid(
                id,
                "multi-instance needs zeebe:loopCharacteristics with an inputCollection",
            ));
            return None;
        };
        let Some(coll) = z.attr("inputCollection") else {
            self.diags
                .push(Diag::invalid(id, "multi-instance has no inputCollection"));
            return None;
        };
        let input_collection = self.expr(id, coll, true)?;
        let output_element = match z.attr("outputElement") {
            Some(e) => self.expr(id, e, true),
            None => None,
        };
        let completion = match &lc.completion_condition {
            Some(c) => self.expr(id, &c.text, true),
            None => None,
        };
        Some(Mi {
            sequential: lc.is_sequential == Some(true),
            input_collection,
            input_element: z.attr("inputElement").map(str::to_owned),
            output_collection: z.attr("outputCollection").map(str::to_owned),
            output_element,
            completion,
        })
    }
}
