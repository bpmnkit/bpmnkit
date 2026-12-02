//! Variables as a step sees them.

use std::borrow::Cow;

use bpmnkit_feel::Context;
use serde_json::Value;

use crate::api::{Arg, Expr};
use crate::job::Job;

pub type Vars = serde_json::Map<String, Value>;

/// Evaluates FEEL against plain variables, for the runtime's own expressions (multi-instance
/// output and completion) that run outside any step.
pub(crate) fn eval_in(expr: &Expr, vars: &Vars) -> Value {
    let ctx = Context::from_json(&Value::Object(vars.clone())).unwrap_or_default();
    expr.evaluate(&ctx).to_json().unwrap_or(Value::Null)
}

/// A variable write recorded by a step; the scheduler applies it after the step returns.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Write {
    pub name: String,
    pub value: Value,
    /// `set_local`: the token's own scope instance. Otherwise the write propagates.
    pub local: bool,
}

/// The step's window onto the instance: a read view of the variables visible to the token (scope
/// chain flattened, inner shadows outer) plus its own pending writes. The view is borrowed so the
/// scheduler can hand a snapshot to a spawned task without a lock; nothing a step does is visible
/// to other tokens until the scheduler applies the writes.
pub struct Cx<'a> {
    view: &'a Vars,
    writes: Vec<Write>,
    element_id: &'static str,
    attempt: u32,
    retries: Option<u32>,
}

impl<'a> Cx<'a> {
    pub(crate) fn new(view: &'a Vars, element_id: &'static str, attempt: u32) -> Self {
        Cx {
            view,
            writes: Vec::new(),
            element_id,
            attempt,
            retries: None,
        }
    }

    /// Consumed by the scheduler: the writes in order, and the retries a `job()` call declared.
    pub(crate) fn into_parts(self) -> (Vec<Write>, Option<u32>) {
        (self.writes, self.retries)
    }

    pub fn element_id(&self) -> &'static str {
        self.element_id
    }

    /// 1-based attempt number of this step.
    pub fn attempt(&self) -> u32 {
        self.attempt
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.writes
            .iter()
            .rev()
            .find(|w| w.name == name)
            .map(|w| &w.value)
            .or_else(|| self.view.get(name))
    }

    /// Every visible variable, pending writes included.
    pub fn vars(&self) -> Vars {
        self.merged().into_owned()
    }

    fn merged(&self) -> Cow<'_, Vars> {
        if self.writes.is_empty() {
            return Cow::Borrowed(self.view);
        }
        let mut all = self.view.clone();
        for w in &self.writes {
            all.insert(w.name.clone(), w.value.clone());
        }
        Cow::Owned(all)
    }

    fn context(&self) -> Context {
        let json = Value::Object(self.merged().into_owned());
        Context::from_json(&json).unwrap_or_default()
    }

    /// Evaluates FEEL in the token's scope. Null and values JSON cannot hold (ranges, functions)
    /// become `Null`: FEEL itself never fails at evaluation.
    pub fn eval(&self, expr: &Expr) -> Value {
        expr.evaluate(&self.context())
            .to_json()
            .unwrap_or(Value::Null)
    }

    /// True only for the boolean `true`, as a sequence-flow condition requires.
    pub fn test(&self, expr: &Expr) -> bool {
        matches!(self.eval(expr), Value::Bool(true))
    }

    pub fn eval_arg(&self, arg: Arg) -> Value {
        match arg {
            Arg::Lit(s) => Value::String(s.to_owned()),
            Arg::Expr(e) => self.eval(e),
        }
    }

    /// Sets a variable the way Zeebe's output mapping does: in the nearest scope instance that
    /// already defines it, else in the root.
    pub fn set(&mut self, name: &str, value: Value) {
        self.push(name, value, false);
    }

    pub fn merge(&mut self, vars: Vars) {
        for (k, v) in vars {
            self.push(&k, v, false);
        }
    }

    /// Sets a variable in the token's own scope instance, shadowing outer ones.
    pub fn set_local(&mut self, name: &str, value: Value) {
        self.push(name, value, true);
    }

    fn push(&mut self, name: &str, value: Value, local: bool) {
        self.writes.push(Write {
            name: name.to_owned(),
            value,
            local,
        });
    }

    /// Describes the job for a service task and records its `retries` so a failing handler is
    /// retried that many times.
    pub fn job(&mut self, ty: &'static str, retries: u32) -> Job {
        self.retries = Some(retries);
        Job {
            job_type: ty,
            element_id: self.element_id,
            attempt: self.attempt,
            retries,
            vars: self.vars(),
            headers: &[],
        }
    }
}
