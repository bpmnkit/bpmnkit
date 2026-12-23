//! Limits on nesting, value size and work: input beyond them is a parse error or
//! null, and input below them keeps its result.

use bpmnkit_feel::{
    evaluate, evaluate_with_diagnostics, parse, parse_unary_tests, Context, ParseOptions, Value,
    WarningKind,
};

/// Debug builds have large stack frames; the limits are set for a release build on 2 MiB.
fn on_large_stack(test: fn()) {
    std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(test)
        .unwrap()
        .join()
        .unwrap();
}

fn eval(src: &str) -> Value {
    evaluate(src, &Context::new()).unwrap_or_else(|e| panic!("{e}"))
}

/// Null, with a warning that a limit was exceeded.
fn is_limited(src: &str) {
    let r = evaluate_with_diagnostics(src, &Context::new()).unwrap();
    assert_eq!(r.value, Value::Null, "{src}");
    assert!(
        r.warnings
            .iter()
            .any(|w| w.kind == WarningKind::IterationLimitExceeded),
        "{src}: {:?}",
        r.warnings.first()
    );
}

fn nested(open: &str, close: &str, n: usize) -> String {
    format!("{}1{}", open.repeat(n), close.repeat(n))
}

const NESTING: &[(&str, &str)] = &[
    ("(", ")"),
    ("[", "]"),
    ("{a: ", "}"),
    ("-", ""),
    ("not(", ")"),
    ("if true then ", " else 0"),
    ("if true then 0 else ", ""),
    ("function() ", ""),
    ("for i in [1] return ", ""),
    ("1 in (", ")"),
];

#[test]
fn deep_nesting_is_an_error() {
    on_large_stack(|| {
        let options = ParseOptions::default();
        for (open, close) in NESTING {
            let e = parse(&nested(open, close, 20_000), &options).unwrap_err();
            assert!(e.to_string().contains("levels deep"), "{open}: {e}");
        }
        for tail in [" + 1", " and true", ".a", "[1]", "()"] {
            let e = parse(&format!("a{}", tail.repeat(20_000)), &options).unwrap_err();
            assert!(e.to_string().contains("levels deep"), "{tail}: {e}");
        }
        let e = parse_unary_tests(&nested("not(", ")", 20_000), &options).unwrap_err();
        assert!(e.to_string().contains("levels deep"), "{e}");
    });
}

#[test]
fn moderate_nesting_still_evaluates() {
    on_large_stack(|| {
        for (open, close) in NESTING {
            evaluate(&nested(open, close, 100), &Context::new())
                .unwrap_or_else(|e| panic!("{open}: {e}"));
        }
        assert_eq!(eval(&format!("1{}", " + 1".repeat(900))), Value::from(901));
    });
}

#[test]
fn nested_lists_and_contexts_format_quickly() {
    on_large_stack(|| {
        for (open, close) in [("[", "]"), ("{a: ", "}")] {
            let src = nested(open, close, 200);
            let out = parse(&src, &ParseOptions::default()).unwrap().format();
            let strip = |s: &str| s.replace(char::is_whitespace, "");
            assert_eq!(strip(&out), strip(&src));
        }
    });
}

#[test]
fn unbounded_calls_are_null() {
    on_large_stack(|| {
        assert_eq!(eval("(function(g) g(g))(function(g) g(g))"), Value::Null);
    });
}

#[test]
fn doubling_values_are_null() {
    for (first, next) in [
        ("[1]", "[P, P]"),
        (r#""abcdefgh""#, "P + P"),
        ("[1]", "concatenate(P, P)"),
    ] {
        let mut src = format!("{{k0: {first}");
        for i in 1..45 {
            let previous = format!("k{}", i - 1);
            src += &format!(", k{i}: {}", next.replace('P', &previous));
        }
        is_limited(&(src + "}"));
    }
    is_limited("for i in 1..45 return partial");
}

#[test]
fn partial_reads_earlier_results() {
    assert_eq!(
        eval("for i in 1..8 return if i < 3 then 1 else partial[-1] + partial[-2]"),
        eval("[1, 1, 2, 3, 5, 8, 13, 21]")
    );
    assert_eq!(
        eval("for i in 1..3 return partial"),
        eval("[[], [[]], [[], [[]]]]")
    );
}

#[test]
fn oversized_strings_are_null() {
    let text = r#"string join(for i in 1..20000 return "a", "")"#;
    assert_eq!(eval(&format!("string length({text})")), Value::from(20_000));
    for src in [
        "string(for i in 1..20000 return 1e6000)".to_string(),
        format!(r#"{{s: {text}, r: replace(s, "", "$'")}}.r"#),
        format!(r#"{{s: {text}, r: string join(for i in 1..20000 return "", s)}}.r"#),
    ] {
        assert_eq!(eval(&src), Value::Null, "{src}");
    }
}

#[test]
fn large_lists_of_distinct_items() {
    assert_eq!(
        eval("count(distinct values(for i in 1..200000 return i))"),
        Value::from(200_000)
    );
    assert_eq!(
        eval("count(duplicate values(for i in 1..200000 return i))"),
        Value::from(0)
    );
    assert_eq!(
        eval("count(union(for i in 1..100000 return i, for i in 1..100001 return i))"),
        Value::from(100_001)
    );
}

#[test]
fn distinct_items_compare_as_feel_does() {
    for (src, expected) in [
        ("distinct values([1, 1.0, 1.00, \"1\"])", "[1, \"1\"]"),
        ("distinct values([null, 2, null])", "[null, 2]"),
        (
            "distinct values([{a: 1, b: 2}, {b: 2, a: 1}, {a: 1}])",
            "[{a: 1, b: 2}, {a: 1}]",
        ),
        (
            "distinct values([[1, 2], [1.0, 2], [2, 1]])",
            "[[1, 2], [2, 1]]",
        ),
        (
            r#"distinct values([time("12:00:00Z"), time("13:00:00+01:00")]) = [time("12:00:00Z")]"#,
            r#"count(distinct values([time("12:00:00Z"), time("13:00:00+01:00")])) = 1"#,
        ),
        ("duplicate values([1, 2, 1.0, 3, 2])", "[1, 2]"),
        ("union([1, 2], [2.0, 3])", "[1, 2, 3]"),
    ] {
        assert_eq!(eval(src), eval(expected), "{src}");
    }
}

#[test]
fn a_name_of_many_words_parses() {
    let name = vec!["w"; 20_000].join(" ");
    let mut ctx = Context::new();
    ctx.insert(name.clone(), Value::from(7));
    ctx.insert("w w", Value::from(3));
    assert_eq!(evaluate(&name, &ctx).unwrap(), Value::from(7));
    assert_eq!(evaluate("w w + 1", &ctx).unwrap(), Value::from(4));
}

#[test]
fn warnings_are_capped() {
    let r = evaluate_with_diagnostics("for i in 1..50000 return nope", &Context::new()).unwrap();
    assert!(!r.warnings.is_empty());
    assert!(r.warnings.len() <= 1_000, "{}", r.warnings.len());
}

#[test]
fn unterminated_literals_do_not_panic() {
    for src in [
        "\"", "@\"", "\"é", "@\"é", "a = \"", "\"\\", "[\"😀", "`", "`é",
    ] {
        let _ = evaluate(src, &Context::new());
    }
}

#[test]
fn loops_without_combinations_count_their_steps() {
    for src in [
        "for a in 1..2000, b in 1..2000, c in [] return 1",
        "some a in 1..2000, b in 1..2000, c in [] satisfies true",
        "every a in 1..2000, b in 1..2000, c in [] satisfies true",
    ] {
        assert_eq!(
            evaluate(src, &Context::new()).unwrap(),
            Value::Null,
            "{src}"
        );
    }
    // 1000 + 1,000,000 values visited: within three million.
    assert_eq!(
        eval("for a in 1..1000, b in 1..1000, c in [] return 1"),
        eval("[]")
    );
}
