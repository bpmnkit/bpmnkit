//! S2 checks: every error fixture, fixes, strict mode and the report.

use std::fs;
use std::path::{Path, PathBuf};

use landkit_core::check::report;
use landkit_core::resolve::analyze;
use landkit_core::{Code, Model, Severity, SourceFile, Workspace};
use serde_json::Value;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn one(text: &str) -> Model {
    analyze(&Workspace::new(vec![SourceFile::new("main.land", text)])).model
}

fn codes(m: &Model) -> Vec<Code> {
    m.diagnostics.iter().map(|d| d.code).collect()
}

#[test]
fn every_error_fixture_gives_exactly_its_diagnostics() {
    let dir = fixtures().join("errors");
    let mut names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "land"))
        .collect();
    names.sort();
    assert!(names.len() >= 25);
    for p in names {
        let m = one(&fs::read_to_string(&p).unwrap());
        let got: Vec<Value> = m
            .diagnostics
            .iter()
            .map(|d| {
                serde_json::json!({ "code": d.code, "severity": d.severity, "line": d.line, "col": d.col })
            })
            .collect();
        let want: Value =
            serde_json::from_str(&fs::read_to_string(p.with_extension("json")).unwrap()).unwrap();
        assert_eq!(Value::Array(got), want, "{}", p.display());
        assert!(m.diagnostics.iter().all(|d| d.file == "main.land"));
    }
}

#[test]
fn l102_near_miss_has_a_fix() {
    let m = one("system shop \"Shop\"\nsystem psp \"PSP\"\nshop -> pspp\n");
    let d = m.diagnostics.iter().find(|d| d.code == Code::L102).unwrap();
    assert_eq!(d.fix.as_ref().unwrap().text, "psp");
    assert_eq!(d.fix.as_ref().unwrap().range, [3, 9, 3, 13]);
    // Far from every declared id: a plain implicit element.
    assert_eq!(codes(&one("system a \"A\"\na -> b\n")), [Code::L101]);
}

#[test]
fn l110_did_you_mean_fix() {
    let m = one("system a \"A\" { tehc: Rust }\nsystem b \"B\"\na -> b\n");
    let d = &m.diagnostics[0];
    assert_eq!(d.code, Code::L110);
    assert_eq!(d.hint.as_deref(), Some("did you mean `tech`?"));
    assert_eq!(d.fix.as_ref().unwrap().text, "tech");
    assert_eq!(d.fix.as_ref().unwrap().range, [1, 16, 1, 20]);
}

#[test]
fn l201_did_you_mean_fix() {
    let m = one(
        "system shop \"S\" { component api \"A\" }\nsystem b \"B\"\nb -> shop.apo\nb -> shop.api\n",
    );
    let d = &m.diagnostics[0];
    assert_eq!(d.code, Code::L201);
    assert_eq!(d.fix.as_ref().unwrap().text, "shop.api");
    assert_eq!(m.relations.len(), 1);
}

#[test]
fn l111_bad_values() {
    for bad in [
        "status: sleepy",
        "external: maybe",
        "tech: [a, b]",
        "owner: [t]",
        "tags: [\"two words\"]",
    ] {
        let m = one(&format!(
            "team t \"T\"\nsystem a \"A\" {{ {bad} }}\nsystem b \"B\" {{ owner: t }}\na -> b\n"
        ));
        assert!(
            codes(&m).contains(&Code::L111),
            "{bad}: {:?}",
            m.diagnostics
        );
    }
    let m = one("process p \"P\" { bpmn: no-hash.bpmn }\n");
    assert_eq!(codes(&m), [Code::L111]);
    let m =
        one("system a \"A\"\nsystem b \"B\"\na -> b\nview v \"V\" { include: [a], depth: zero }\n");
    assert_eq!(codes(&m), [Code::L111]);
}

#[test]
fn l203_quoted_label_equals_bare_label() {
    let m = one("system a \"A\"\nsystem b \"B\"\na -> b: Calls\na -> b: \"calls\"\n");
    assert_eq!(codes(&m), [Code::L203]);
    assert_eq!(m.relations.len(), 1);
}

#[test]
fn l205_team_endpoint_and_process_endpoint() {
    let m = one("system a \"A\"\nprocess p \"P\" { -> a }\na -> p\n");
    assert_eq!(m.relations[1].to, "process:p");
    assert!(m.diagnostics.is_empty(), "{:?}", m.diagnostics);
}

#[test]
fn l210_is_info_and_ignores_async() {
    let m = one("system a \"A\"\nsystem b \"B\"\na -> b\nb -> a { async: true }\n");
    assert!(m.diagnostics.is_empty(), "{:?}", m.diagnostics);
}

#[test]
fn strict_turns_l101_into_an_error() {
    let m = one("A -> B\n");
    assert!(m.diagnostics.iter().all(|d| d.severity == Severity::Info));
    assert!(report(&m, false).ok);
    let r = report(&m, true);
    assert!(!r.ok);
    assert_eq!(r.counts.error, 2);

    let m = one("landscape { strict: true }\nA -> B\n");
    assert!(m.diagnostics.iter().all(|d| d.severity == Severity::Error));
}

#[test]
fn strict_report_fails_on_warnings() {
    let m = one("system a \"A\"\nsystem b \"B\"\na -> b\na -> a\n");
    assert!(report(&m, false).ok);
    assert!(!report(&m, true).ok);
}

#[test]
fn require_owner_gives_l301_on_top_level_structural_only() {
    let m = one("landscape { require: [owner] }\nteam t \"T\"\ngroup g \"G\" { system s \"S\" }\nactor a \"A\"\nsystem o \"O\" { owner: t, component c \"C\" }\na -> g.s\ng.s -> o.c\n");
    let d: Vec<_> = m.diagnostics.iter().map(|d| (d.code, d.line)).collect();
    assert_eq!(d, [(Code::L301, 3)]);
}

#[test]
fn policy_checks() {
    // L302 on a process owner, L305 for a team that owns nothing.
    let m = one(
        "team t \"T\"\nsystem a \"A\"\nsystem b \"B\"\na -> b\nprocess p \"P\" { owner: ghost }\n",
    );
    assert_eq!(codes(&m), [Code::L305, Code::L302]);
    // L304 only when the source is live.
    let m =
        one("system a \"A\" { status: deprecated }\nsystem b \"B\" { status: retired }\na -> b\n");
    assert!(m.diagnostics.is_empty(), "{:?}", m.diagnostics);
}

#[test]
fn view_checks() {
    let base = "system a \"A\"\nsystem b \"B\"\na -> b\n";
    let m = one(&format!(
        "{base}view v \"V\" {{ include: [a], exclude: [a] }}\n"
    ));
    assert_eq!(codes(&m), [Code::L501]);
    // An empty `include` means everything: exclude-only and depth-only views show elements.
    for body in ["exclude: [b]", "depth: 2", "exclude: [b], depth: 1"] {
        let m = one(&format!("{base}view v \"V\" {{ {body} }}\n"));
        assert!(codes(&m).is_empty(), "{body}: {:?}", m.diagnostics);
    }
    let m = one(&format!("{base}view v \"V\" {{ include: [nope] }}\n"));
    assert_eq!(codes(&m), [Code::L201]);
    let m = one(&format!(
        "{base}view v \"V\" {{ of: a, include: [a.*], direction: up }}\n"
    ));
    assert!(codes(&m).contains(&Code::L111));
}

#[test]
fn report_json_is_stable() {
    let mut out = String::new();
    for name in ["tiny", "mid", "detailed"] {
        let m = one(&fs::read_to_string(fixtures().join(format!("{name}.land"))).unwrap());
        out += &format!(
            "== {name}\n{}\n",
            serde_json::to_string_pretty(&report(&m, m.landscape.strict)).unwrap()
        );
    }
    let mut errors: Vec<_> = fs::read_dir(fixtures().join("errors"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "land"))
        .collect();
    errors.sort();
    for p in errors {
        let m = one(&fs::read_to_string(&p).unwrap());
        out += &format!(
            "== {}\n{}\n",
            p.file_name().unwrap().to_string_lossy(),
            serde_json::to_string_pretty(&report(&m, false)).unwrap()
        );
    }
    // Hand-rolled snapshot: landkit-core has no `insta` dev-dependency (shared Cargo.toml).
    let snap = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots/report.txt");
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        fs::create_dir_all(snap.parent().unwrap()).unwrap();
        fs::write(&snap, &out).unwrap();
    }
    assert_eq!(
        out,
        fs::read_to_string(&snap).expect("UPDATE_SNAPSHOTS=1 to create")
    );
}

#[test]
fn strict_report_includes_l405_as_a_warning() {
    let mut m = one("system a \"A\"\nsystem b \"B\"\na -> b\n");
    m.diagnostics.push(landkit_core::Diagnostic::new(
        Code::L405,
        "main.land",
        (1, 1),
        (1, 2),
        "service task `t` has no link to an element",
    ));
    let loose = report(&m, false);
    assert!(loose.ok);
    let strict = report(&m, true);
    assert!(!strict.ok);
    assert_eq!(strict.counts.warning, 1);
}

#[test]
fn l203_labels_that_slug_to_one_id_are_duplicates() {
    let m = one(
        "system a \"A\"\nsystem b \"B\"\na -> b: \"place order\"\na -> b: \"place-order\"\na -> b: \"Place  Order\"\n",
    );
    assert_eq!(codes(&m), [Code::L203, Code::L203]);
    assert_eq!(m.relations.len(), 1);
}
