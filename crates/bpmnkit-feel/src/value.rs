//! FEEL values. Mirrors `packages/feel/src/types.ts`; numbers are exact decimals.

use crate::Decimal;
use indexmap::IndexMap;
use std::fmt;
use std::sync::Arc;

/// A FEEL value. Evaluation errors are `Null`, as in FEEL.
#[derive(Debug, Clone, Default)]
pub enum Value {
    #[default]
    Null,
    Boolean(bool),
    Number(Decimal),
    String(String),
    Date(Date),
    Time(Time),
    DateTime(DateTime),
    DaysTimeDuration(DaysTimeDuration),
    YearsMonthsDuration(YearsMonthsDuration),
    Range(Box<Range>),
    List(Vec<Value>),
    Context(Context),
    Function(Function),
}

/// A calendar date. `year` spans XSD's range (±999 999 999).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

/// A time of day. `second` may carry a fraction. With neither `offset` nor
/// `timezone` it is a local time; `timezone` is an IANA zone name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Time {
    pub hour: u8,
    pub minute: u8,
    pub second: Decimal,
    /// Fixed UTC offset in seconds.
    pub offset: Option<i32>,
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DateTime {
    pub date: Date,
    pub time: Time,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DaysTimeDuration {
    pub seconds: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct YearsMonthsDuration {
    pub months: i64,
}

/// A range; an unbounded side has a `Null` endpoint (`< 10`).
#[derive(Debug, Clone, PartialEq)]
pub struct Range {
    pub start: Value,
    pub start_included: bool,
    pub end: Value,
    pub end_included: bool,
}

/// Most nodes a value built by an evaluation may hold: ten for each of the
/// [`MAX_ITERATIONS`](crate::MAX_ITERATIONS) items a loop may yield. Values are plain trees, so
/// without a bound `{a: [1, 1], b: [a, a], c: [b, b], ...}` doubles in memory with each entry.
pub(crate) const MAX_VALUE_SIZE: usize = 10 * crate::MAX_ITERATIONS;

/// Longest string a built-in or `+` produces, in bytes.
pub(crate) const MAX_STRING_LEN: usize = 64 << 20;

/// String bytes that count as one node: about the memory a node takes.
const BYTES_PER_NODE: usize = 64;

/// The nodes in `v`, or `None` past `limit` or when it nests deeper than `depth` (which
/// recursion over it could not follow).
pub(crate) fn size_of_value(v: &Value, limit: usize, depth: usize) -> Option<usize> {
    fn walk(v: &Value, left: &mut usize, depth: usize) -> Option<()> {
        let depth = depth.checked_sub(1)?;
        let own = match v {
            Value::String(s) => 1 + s.len() / BYTES_PER_NODE,
            Value::Function(f) => {
                depth.checked_sub(f.captured_depth)?;
                1 + f.captured
            }
            // An entry also holds its key.
            Value::Context(c) => 1 + c.len(),
            _ => 1,
        };
        *left = left.checked_sub(own)?;
        match v {
            Value::List(items) => items.iter().try_for_each(|i| walk(i, left, depth)),
            Value::Context(c) => c.iter().try_for_each(|(k, i)| {
                *left = left.checked_sub(k.len() / BYTES_PER_NODE)?;
                walk(i, left, depth)
            }),
            Value::Range(r) => {
                walk(&r.start, left, depth)?;
                walk(&r.end, left, depth)
            }
            _ => Some(()),
        }
    }
    let mut left = limit;
    walk(v, &mut left, depth)?;
    Some(limit - left)
}

type Call = dyn Fn(&[Value]) -> Value + Send + Sync;

/// A callable value: a built-in, a `function(..)` literal, or a host function.
#[derive(Clone)]
pub struct Function {
    call: Arc<Call>,
    params: Option<Arc<[String]>>,
    /// Nodes and nesting of the variables a `function(..)` literal copied, for
    /// [`size_of_value`].
    captured: usize,
    captured_depth: usize,
}

impl Function {
    /// A host function. `params` enables named invocation (`f(a: 1)`).
    pub fn new(
        params: Option<Vec<String>>,
        call: impl Fn(&[Value]) -> Value + Send + Sync + 'static,
    ) -> Self {
        Function {
            call: Arc::new(call),
            params: params.map(Into::into),
            captured: 0,
            captured_depth: 0,
        }
    }

    pub(crate) fn captured_depth(&self) -> usize {
        self.captured_depth
    }

    pub(crate) fn capturing(mut self, nodes: usize, depth: usize) -> Self {
        self.captured = nodes;
        self.captured_depth = depth;
        self
    }

    pub fn call(&self, args: &[Value]) -> Value {
        (self.call)(args)
    }

    pub fn params(&self) -> Option<&[String]> {
        self.params.as_deref()
    }
}

impl fmt::Debug for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "function({:?})", self.params)
    }
}

impl PartialEq for Function {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.call, &other.call)
    }
}

/// Structural equality, the Rust-side counterpart of the conformance
/// comparison: numbers compare by value (`1.0 == 1`), contexts by entries with
/// key order ignored, functions by identity. FEEL's own `=` is in the evaluator.
impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        use Value::*;
        match (self, other) {
            (Null, Null) => true,
            (Boolean(a), Boolean(b)) => a == b,
            (Number(a), Number(b)) => a == b,
            (String(a), String(b)) => a == b,
            (Date(a), Date(b)) => a == b,
            (Time(a), Time(b)) => a == b,
            (DateTime(a), DateTime(b)) => a == b,
            (DaysTimeDuration(a), DaysTimeDuration(b)) => a == b,
            (YearsMonthsDuration(a), YearsMonthsDuration(b)) => a == b,
            (Range(a), Range(b)) => a == b,
            (List(a), List(b)) => a == b,
            (Context(a), Context(b)) => a == b,
            (Function(a), Function(b)) => a == b,
            _ => false,
        }
    }
}

impl Value {
    /// FEEL's type name, as `instance of` spells it.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Boolean(_) => "boolean",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Date(_) => "date",
            Value::Time(_) => "time",
            Value::DateTime(_) => "date and time",
            Value::DaysTimeDuration(_) => "days and time duration",
            Value::YearsMonthsDuration(_) => "years and months duration",
            Value::Range(_) => "range",
            Value::List(_) => "list",
            Value::Context(_) => "context",
            Value::Function(_) => "function",
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// FEEL's `string()` of the value: the text to show a person. A top-level string is
    /// unquoted, strings inside lists and contexts are quoted. `None` for null, ranges and
    /// functions (use [`Display`](fmt::Display) to get `null` for those).
    pub fn to_feel_string(&self) -> Option<String> {
        crate::ops::to_feel_string(self)
    }

    /// FEEL's `to json()`: compact JSON text, numbers exact, temporal values as ISO strings.
    /// `None` for ranges and functions, which JSON has no form for.
    pub fn to_json_string(&self) -> Option<String> {
        crate::builtins::string::json_text(self)
    }

    /// The value as a `serde_json::Value` (numbers become f64; use [`to_json_string`](Self::to_json_string)
    /// to keep every digit); `None` as for it.
    pub fn to_json(&self) -> Option<serde_json::Value> {
        serde_json::from_str(&self.to_json_string()?).ok()
    }

    /// Parses JSON text (FEEL's `from json()`); numbers stay exact decimals and object key
    /// order is kept. `None` if `text` is not one JSON value.
    pub fn from_json_str(text: &str) -> Option<Value> {
        crate::builtins::string::parse_json_text(text)
    }

    /// Converts a parsed JSON value. Numbers go through their text, so they stay exact.
    pub fn from_json(json: &serde_json::Value) -> Value {
        Value::from_json_str(&json.to_string()).unwrap_or_default()
    }
}

/// Renders the value as FEEL's `string()` does (`null` for `Null`).
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match crate::ops::to_feel_string(self) {
            Some(s) => f.write_str(&s),
            None => f.write_str("null"),
        }
    }
}

macro_rules! from_int {
    ($($t:ty),*) => {$(
        impl From<$t> for Value {
            fn from(n: $t) -> Self {
                Value::Number(Decimal::from(n))
            }
        }
    )*};
}
from_int!(i32, i64, u32, u64, usize);

impl From<Decimal> for Value {
    fn from(n: Decimal) -> Self {
        Value::Number(n)
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Value::Boolean(b)
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::String(s.to_owned())
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::String(s)
    }
}

impl From<Vec<Value>> for Value {
    fn from(l: Vec<Value>) -> Self {
        Value::List(l)
    }
}

impl From<Context> for Value {
    fn from(c: Context) -> Self {
        Value::Context(c)
    }
}

impl TryFrom<f64> for Value {
    type Error = ();
    /// Fails for NaN, infinities and magnitudes beyond the decimal range.
    fn try_from(n: f64) -> Result<Self, ()> {
        Decimal::try_from(n).map(Value::Number).map_err(|_| ())
    }
}

/// An ordered context: entries keep insertion order (`get entries`, `string()`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Context(IndexMap<String, Value>);

impl Context {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    /// Inserts or replaces; a replaced key keeps its position.
    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<Value>) -> Option<Value> {
        self.0.insert(key.into(), value.into())
    }

    /// Removes a key, keeping the order of the rest.
    pub fn remove(&mut self, key: &str) -> Option<Value> {
        self.0.shift_remove(key)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The variables of a JSON object (a chat or CLI request body); `None` for any other JSON.
    pub fn from_json(json: &serde_json::Value) -> Option<Self> {
        match Value::from_json(json) {
            Value::Context(c) => Some(c),
            _ => None,
        }
    }

    /// Like [`from_json`](Self::from_json) for JSON text.
    pub fn from_json_str(text: &str) -> Option<Self> {
        match Value::from_json_str(text)? {
            Value::Context(c) => Some(c),
            _ => None,
        }
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.0.keys()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.0.iter()
    }
}

impl FromIterator<(String, Value)> for Context {
    fn from_iter<I: IntoIterator<Item = (String, Value)>>(iter: I) -> Self {
        Context(iter.into_iter().collect())
    }
}

impl IntoIterator for Context {
    type Item = (String, Value);
    type IntoIter = indexmap::map::IntoIter<String, Value>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'a> IntoIterator for &'a Context {
    type Item = (&'a String, &'a Value);
    type IntoIter = indexmap::map::Iter<'a, String, Value>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

#[cfg(test)]
mod display_tests {
    use super::*;

    #[test]
    fn feel_string_matches_string_builtin() {
        let v = crate::evaluate(r#"{a: "x", b: [1, "y", 2.50]}"#, &Context::new()).unwrap();
        assert_eq!(
            v.to_feel_string().unwrap(),
            r#"{a: "x", b: [1, "y", 2.50]}"#
        );
        assert_eq!(Value::from("hi").to_feel_string().as_deref(), Some("hi"));
        assert_eq!(Value::Null.to_feel_string(), None);
        assert_eq!(Value::Null.to_string(), "null");
    }

    #[test]
    fn json_roundtrip_keeps_precision_and_order() {
        let ctx = Context::from_json_str(r#"{"z": 1, "a": [0.1000000000000000055511, null, "s"]}"#)
            .unwrap();
        assert_eq!(ctx.keys().collect::<Vec<_>>(), ["z", "a"]);
        let v = Value::Context(ctx);
        assert_eq!(
            v.to_json_string().unwrap(),
            r#"{"z":1,"a":[0.1000000000000000055511,null,"s"]}"#
        );
        assert_eq!(v.to_json().unwrap()["z"], serde_json::json!(1));
        // serde_json holds numbers as f64, so only the text forms keep every digit.
        let small = Value::from_json_str(r#"{"a":[1,2.5,"s",null]}"#).unwrap();
        assert_eq!(Value::from_json(&small.to_json().unwrap()), small);
    }

    #[test]
    fn json_edge_cases() {
        assert!(Context::from_json_str("[1]").is_none());
        assert!(Value::from_json_str("{").is_none());
        assert!(crate::evaluate("[1..2]", &Context::new())
            .unwrap()
            .to_json()
            .is_none());
        let date = crate::evaluate("date(\"2025-01-02\")", &Context::new()).unwrap();
        assert_eq!(date.to_json_string().as_deref(), Some("\"2025-01-02\""));
    }
}
