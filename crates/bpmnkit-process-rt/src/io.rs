//! Helpers generated code calls for ioMappings and the few evaluations that `Cx` does not cover.
//! Mappings are `static` tables of `(variable, Arg)`; nothing here allocates a model.

use bpmnkit_feel::{Context, Expression, ParseOptions};
use serde_json::Value;

use crate::api::{Arg, Expr, Fault};
use crate::vars::{Cx, Vars};

/// An ioMapping table: target variable and the value it is evaluated from, in document order.
pub type Mapping = &'static [(&'static str, Arg)];

/// Parses FEEL for a generated `static`. The compiler parse-checked the source, so a failure
/// here is a bug in the generated crate; it panics with the source in the message.
pub fn feel(src: &str) -> Expression {
    match bpmnkit_feel::parse(src, &ParseOptions::default()) {
        Ok(e) => e,
        Err(e) => panic!("invalid FEEL {src:?}: {e}"),
    }
}

/// The FEEL context of plain variables (values JSON cannot map are dropped).
pub fn context(vars: &Vars) -> Context {
    Context::from_json(&Value::Object(vars.clone())).unwrap_or_default()
}

/// A FEEL value as JSON; what JSON cannot hold (ranges, functions) becomes `Null`.
pub fn to_json(v: &bpmnkit_feel::Value) -> Value {
    v.to_json().unwrap_or(Value::Null)
}

/// Evaluates FEEL against the given variables instead of a token's scope.
pub fn eval_in(expr: &Expr, vars: &Vars) -> Value {
    to_json(&expr.evaluate(&context(vars)))
}

/// Like [`eval_in`] for a literal or an expression.
pub fn eval_arg_in(arg: Arg, vars: &Vars) -> Value {
    match arg {
        Arg::Lit(s) => Value::String(s.to_owned()),
        Arg::Expr(e) => eval_in(e, vars),
    }
}

/// Input mappings, all evaluated against the token's scope before any is applied.
pub fn inputs(cx: &Cx<'_>, map: Mapping) -> Vars {
    map.iter()
        .map(|(name, arg)| ((*name).to_owned(), cx.eval_arg(*arg)))
        .collect()
}

/// The variables a script or decision sees: everything visible plus the input mappings.
pub fn scope(cx: &Cx<'_>, map: Mapping) -> Vars {
    let mut vars = cx.vars();
    vars.extend(inputs(cx, map));
    vars
}

/// Applies input mappings as variables local to the token's scope instance.
pub fn set_local(cx: &mut Cx<'_>, map: Mapping) {
    for (name, value) in inputs(cx, map) {
        cx.set_local(&name, value);
    }
}

/// Applies a task's result: merged as it is without output mappings, else the mappings are
/// evaluated against the visible variables plus `result` and written with `cx.set`.
pub fn outputs(cx: &mut Cx<'_>, map: Mapping, result: Vars) {
    if map.is_empty() {
        cx.merge(result);
        return;
    }
    for (name, value) in mapped(map, cx.vars(), result) {
        cx.set(&name, value);
    }
}

/// Output mappings evaluated against `vars` plus `result`, in document order.
pub fn mapped(map: Mapping, mut vars: Vars, result: Vars) -> Vec<(String, Value)> {
    vars.extend(result);
    map.iter()
        .map(|(name, arg)| ((*name).to_owned(), eval_arg_in(*arg, &vars)))
        .collect()
}

/// A single result variable, as a script or decision hands it to [`outputs`].
pub fn single(name: &str, value: Value) -> Vars {
    let mut v = Vars::new();
    v.insert(name.to_owned(), value);
    v
}

/// The items of a multi-instance `inputCollection`; anything but a list is an incident.
pub fn items(value: Value, element_id: &str) -> Result<Vec<Value>, Fault> {
    match value {
        Value::Array(a) => Ok(a),
        other => Err(Fault::Incident(format!(
            "{element_id}: input collection is not a list: {other}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use serde_json::json;

    use super::*;

    static SUM: Expr = LazyLock::new(|| feel("a + b"));
    static DOUBLE: Expr = LazyLock::new(|| feel("r * 2"));
    static IN: [(&str, Arg); 2] = [("b", Arg::Expr(&SUM)), ("tag", Arg::Lit("x"))];
    static OUT: [(&str, Arg); 1] = [("out", Arg::Expr(&DOUBLE))];

    fn vars(v: Value) -> Vars {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn evaluates_against_given_vars() {
        assert_eq!(eval_in(&SUM, &vars(json!({"a": 1, "b": 2}))), json!(3));
        assert_eq!(eval_arg_in(Arg::Lit("t"), &Vars::new()), json!("t"));
        assert_eq!(eval_in(&SUM, &Vars::new()), Value::Null);
    }

    #[test]
    fn inputs_see_the_scope_not_each_other() {
        let view = vars(json!({"a": 1, "b": 5}));
        let cx = Cx::new(&view, "t", 1);
        let got = inputs(&cx, &IN);
        assert_eq!(got["b"], json!(6));
        assert_eq!(got["tag"], json!("x"));
        let s = scope(&cx, &IN);
        assert_eq!((s["a"].clone(), s["b"].clone()), (json!(1), json!(6)));
    }

    #[test]
    fn set_local_writes_the_token_scope() {
        let view = vars(json!({"a": 1, "b": 5}));
        let mut cx = Cx::new(&view, "t", 1);
        set_local(&mut cx, &IN);
        assert_eq!(cx.get("b"), Some(&json!(6)));
        let (writes, _) = cx.into_parts();
        assert!(writes.iter().all(|w| w.local));
    }

    #[test]
    fn outputs_merge_without_a_mapping() {
        let view = Vars::new();
        let mut cx = Cx::new(&view, "t", 1);
        outputs(&mut cx, &[], vars(json!({"k": 1})));
        assert_eq!(cx.get("k"), Some(&json!(1)));
    }

    #[test]
    fn outputs_evaluate_against_the_result() {
        let view = vars(json!({"keep": 1}));
        let mut cx = Cx::new(&view, "t", 1);
        outputs(&mut cx, &OUT, vars(json!({"r": 4})));
        assert_eq!(cx.get("out"), Some(&json!(8)));
        // Unmapped result variables are not written.
        assert_eq!(cx.get("r"), None);
    }

    #[test]
    fn mapped_keeps_document_order() {
        let got = mapped(&OUT, Vars::new(), vars(json!({"r": 2})));
        assert_eq!(got, vec![("out".to_owned(), json!(4))]);
    }

    #[test]
    fn items_require_a_list() {
        assert_eq!(items(json!([1, 2]), "m").unwrap(), vec![json!(1), json!(2)]);
        let Err(Fault::Incident(m)) = items(json!(null), "m") else {
            panic!("expected an incident");
        };
        assert!(m.starts_with("m: "));
    }

    #[test]
    fn single_names_one_variable() {
        assert_eq!(single("x", json!(1)), vars(json!({"x": 1})));
    }
}
