//! Helpers shared by the integration tests. Each test file compiles its own copy, so unused
//! items are expected.
#![allow(dead_code, unused_macros)]

use bpmnkit_process_rt::Vars;

/// Declares a node enum with `id()` giving the BPMN element id (the variant name).
macro_rules! nodes {
    ($name:ident { $($v:ident),* $(,)? }) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
        enum $name { $($v),* }
        impl $name {
            fn id(self) -> &'static str {
                match self { $($name::$v => stringify!($v)),* }
            }
        }
    };
}

/// A FEEL expression parsed on first use, for `static E: Expr = feel!("x > 1");`.
macro_rules! feel {
    ($src:expr) => {
        std::sync::LazyLock::new(|| {
            bpmnkit_feel::parse($src, &bpmnkit_feel::ParseOptions::default()).unwrap()
        })
    };
}

pub fn vars(v: serde_json::Value) -> Vars {
    match v {
        serde_json::Value::Object(m) => m,
        _ => panic!("vars() takes a JSON object"),
    }
}
