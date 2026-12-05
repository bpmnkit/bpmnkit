//! Issue #365: DMN TCK cases.

use bpmnkit_feel::{evaluate, Context, Value};

fn ev(src: &str) -> Value {
    evaluate(src, &Context::new()).unwrap_or_else(|e| panic!("{src}: {e}"))
}

fn is_true(src: &str) {
    assert_eq!(ev(src), Value::Boolean(true), "{src}");
}

#[test]
fn list_replace_by_position() {
    assert_eq!(ev("list replace([1,2,3], 2, 4)"), ev("[1,4,3]"));
    assert_eq!(ev("list replace([1,2,3], -1, 9)"), ev("[1,2,9]"));
    assert_eq!(ev("list replace([1,2,3], 4, 9)"), Value::Null);
    assert_eq!(ev("list replace([1,2,3], 0, 9)"), Value::Null);
}

#[test]
fn list_replace_by_match_function() {
    assert_eq!(
        ev("list replace([2,4,7,8], function(item, newItem) item < newItem, 5)"),
        ev("[5,5,7,8]")
    );
}

#[test]
fn range_value_equality() {
    is_true("range(\"[18..21]\") = [18..21]");
    is_true("range(\"(18..21]\") != [18..21]");
}

#[test]
fn membership_in_range_values() {
    is_true("2 in range(\"[1..3]\")");
    is_true("not(1 in range(\"(1..3]\"))");
    is_true("1000 in range(\"[1..null)\")");
    is_true("-5 in range(\"(..3]\")");
    is_true("not(4 in range(\"(..3]\"))");
    is_true("5 in range(\"(null..9]\")");
    is_true("1000 in range(\"[1..)\")");
    is_true("not(0 in range(\"[1..null)\"))");
    is_true("1000 in range(\"[1e3..2e3]\")");
    is_true("-5 in range(\"[-10..-1]\")");
}

#[test]
fn zoned_date_time_subtraction_uses_instants() {
    assert_eq!(
        ev("@\"2021-01-02T10:10:10@Europe/Paris\" - @\"2021-01-01T10:10:10@Asia/Dhaka\""),
        ev("duration(\"P1DT5H\")")
    );
}

#[test]
fn local_minus_zoned_date_time_is_null() {
    assert_eq!(
        ev(r#"@"2021-01-02T10:10:10" - @"2021-01-01T10:10:10@Asia/Dhaka""#),
        Value::Null
    );
    assert_eq!(
        ev(r#"@"2021-01-02T10:10:10" - @"2021-01-01T10:10:10+01:00""#),
        Value::Null
    );
    assert_eq!(
        ev(r#"@"2021-01-02T10:10:10" - @"2021-01-01T10:10:10""#),
        ev(r#"duration("P1D")"#)
    );
}
