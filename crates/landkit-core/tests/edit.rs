//! S5 edits: every op is an "ensure", `apply` is all or nothing, untouched bytes survive.

use std::fs;
use std::path::Path;

use landkit_core::edit::{apply, ApplyOptions, EditError, EditResult};
use landkit_core::fmt::format;
use landkit_core::parse::parse;
use landkit_core::resolve::analyze;
use landkit_core::{EditOp, SourceFile, Workspace};

fn fixture(rel: &str) -> String {
    fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(rel),
    )
    .unwrap()
}

fn ws(files: &[(&str, &str)]) -> Workspace {
    Workspace::new(files.iter().map(|(p, t)| SourceFile::new(*p, *t)).collect())
}

fn ops(lines: &str) -> Vec<EditOp> {
    lines
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{l}: {e}")))
        .collect()
}

fn run(text: &str, lines: &str) -> Result<EditResult, EditError> {
    apply(
        &ws(&[("main.land", text)]),
        &ops(lines),
        &ApplyOptions::default(),
    )
}

fn text_of(r: &EditResult, path: &str) -> String {
    r.files
        .iter()
        .find(|f| f.path == path)
        .unwrap()
        .text
        .clone()
}

/// Applies `lines` to `main.land`, checks the shared invariants and returns the new text:
/// the result parses, `fmt` leaves it alone, and applying the same ops again changes nothing.
fn edit(text: &str, lines: &str) -> String {
    let r = run(text, lines).unwrap_or_else(|e| panic!("{lines}: {e:?}"));
    assert!(r.changed, "{lines}: no change");
    let out = text_of(&r, "main.land");
    assert!(parse(0, &out).diagnostics.is_empty(), "{out}");
    if format(text) == text {
        assert_eq!(format(&out), out, "fmt changes the result");
    }
    let again = run(&out, lines).unwrap();
    assert!(
        !again.changed,
        "{lines}: second apply changed\n{}",
        again.diff
    );
    out
}

fn mid() -> String {
    fixture("mid.land")
}

#[test]
fn add_into_an_existing_block() {
    let out = edit(
        &mid(),
        r#"{"op":"add","kind":"component","id":"shop.cart","title":"Cart","props":{"tech":"Rust"}}"#,
    );
    let want = mid().replace(
        "  store db \"Orders DB\" { tech: Postgres }\n",
        "  store db \"Orders DB\" { tech: Postgres }\n  component cart \"Cart\" { tech: Rust }\n",
    );
    assert_eq!(out, want);
}

#[test]
fn add_expands_a_one_line_block() {
    let out = edit(
        &mid(),
        r#"{"op":"add","kind":"feature","id":"shop.api.refund"}"#,
    );
    assert!(
        out.contains("  component api \"Shop API\" {\n    tech: Rust\n    feature refund\n  }\n")
    );
}

#[test]
fn add_as_a_flat_dotted_statement() {
    let src = "system shop \"Shop\"\n# payments\nsystem psp\n";
    let out = edit(src, r#"{"op":"add","kind":"component","id":"shop.api"}"#);
    assert_eq!(
        out,
        "system shop \"Shop\"\ncomponent shop.api\n# payments\nsystem psp\n"
    );
}

#[test]
fn add_into_a_new_file() {
    let opts = ApplyOptions {
        file: Some("extra.land".into()),
        ..ApplyOptions::default()
    };
    let w = ws(&[("main.land", &mid())]);
    let lines = ops(r#"{"op":"add","kind":"component","id":"shop.cart","title":"Cart"}"#);
    let r = apply(&w, &lines, &opts).unwrap();
    assert_eq!(r.files.len(), 1);
    assert_eq!(text_of(&r, "extra.land"), "component shop.cart \"Cart\"\n");
    assert!(r.diff.contains("--- /dev/null\n+++ b/extra.land\n"));
}

#[test]
fn add_at_the_root_keeps_statement_groups() {
    assert_eq!(
        edit("A -> B\n", r#"{"op":"add","kind":"team","id":"ops"}"#),
        "team ops\n\nA -> B\n"
    );
    assert_eq!(
        edit(
            "A -> B\n",
            r#"{"op":"add","kind":"system","id":"A","title":"Alpha"}"#
        ),
        "system A \"Alpha\"\n\nA -> B\n"
    );
    let out = edit(
        &mid(),
        r#"{"op":"add","kind":"process","id":"checkout","props":{"owner":"payments"}}"#,
    );
    assert!(out.ends_with("{ tech: REST }\n\nprocess checkout { owner: payments }\n"));
}

#[test]
fn add_existing_sets_props_or_refuses_another_kind() {
    let out = edit(
        &mid(),
        r#"{"op":"add","kind":"system","id":"psp","props":{"tech":"REST"}}"#,
    );
    assert!(out.contains("system psp \"Payment provider\" { external: true, tech: REST }\n"));
    let e = run(&mid(), r#"{"op":"add","kind":"store","id":"psp"}"#).unwrap_err();
    assert!(matches!(e, EditError::Invalid { .. }), "{e:?}");
    let e = run(&mid(), r#"{"op":"add","kind":"component","id":"nope.x"}"#).unwrap_err();
    assert!(
        matches!(e, EditError::Unknown { ref id, .. } if id == "nope"),
        "{e:?}"
    );
}

#[test]
fn set_replaces_in_place_and_adds_blocks() {
    let m = mid();
    let out = edit(
        &m,
        r#"{"op":"set","id":"shop.web","props":{"tech":"React"}}"#,
    );
    assert_eq!(out, m.replace("{ tech: Next.js }", "{ tech: React }"));
    let out = edit(
        &m,
        r#"{"op":"set","id":"customer","props":{"desc":"Buys things"}}"#,
    );
    assert!(out.contains("actor customer \"Customer\" { desc: Buys things }\n"));
    let out = edit(
        &m,
        r#"{"op":"set","id":"shop","props":{"status":"deprecated","title":"Shop"}}"#,
    );
    assert!(out.contains(
        "system shop \"Shop\" {\n  owner: payments\n  status: deprecated\n  component web"
    ));
    let out = edit(&m, r#"{"op":"set","id":"psp","props":{"meta.tier":1}}"#);
    assert!(out.contains("{ external: true, meta { tier: 1 } }"));
    let out = edit(
        &out,
        r#"{"op":"set","id":"psp","props":{"meta.tier":2,"meta.zone":"eu west"}}"#,
    );
    assert!(out.contains("{ external: true, meta { tier: 2, zone: eu west } }"));
    let out = edit(
        &m,
        r#"{"op":"set","id":"shop.api->psp#charge-card","props":{"async":true,"tags":["pci","ext"]}}"#,
    );
    assert!(out
        .contains("shop.api -> psp: charge card { tech: REST, async: true, tags: [pci, ext] }\n"));
    // A quoted value equal to the wanted one is left alone.
    let q = "system a { tech: \"Rust\" }\n";
    let r = run(q, r#"{"op":"set","id":"a","props":{"tech":"Rust"}}"#).unwrap();
    assert!(!r.changed);
}

#[test]
fn unset_removes_lines_blocks_and_meta() {
    let m = mid();
    let out = edit(&m, r#"{"op":"unset","id":"shop","keys":["owner"]}"#);
    assert_eq!(out, m.replace("  owner: payments\n", ""));
    let out = edit(&m, r#"{"op":"unset","id":"shop.web","keys":["tech"]}"#);
    assert!(out.contains("  component web \"Storefront\"\n"));
    let src = "system a {\n  tech: Rust\n  meta { tier: 1 }\n}\n";
    assert_eq!(
        edit(src, r#"{"op":"unset","id":"a","keys":["meta.tier"]}"#),
        "system a {\n  tech: Rust\n}\n"
    );
    assert_eq!(
        edit(
            src,
            r#"{"op":"unset","id":"a","keys":["meta.tier","tech"]}"#
        ),
        "system a\n"
    );
}

#[test]
fn connect_has_an_identity_and_a_place() {
    let m = mid();
    let r = run(
        &m,
        r#"{"op":"connect","from":"shop.web","to":"shop.api","label":"Place Order"}"#,
    )
    .unwrap();
    assert!(!r.changed);
    let out = edit(&m, r#"{"op":"connect","from":"shop.web","to":"shop.db"}"#);
    assert!(out.contains("  web -> api: place order\n  web -> db\n  api -> db\n"));
    let out = edit(
        &m,
        r#"{"op":"connect","from":"shop.api","to":"psp","label":"refund"}"#,
    );
    assert!(out.ends_with("{ tech: REST }\nshop.api -> psp: refund\n"));
    let out = edit(
        &m,
        r#"{"op":"connect","from":"customer","to":"shop.web","label":"browses","props":{"tech":"HTTPS"}}"#,
    );
    assert!(out.contains("customer -> shop.web: browses { tech: HTTPS }\n"));
    let e = run(&m, r#"{"op":"connect","from":"shop.wbe","to":"psp"}"#).unwrap_err();
    assert_eq!(
        e,
        EditError::Unknown {
            id: "shop.wbe".into(),
            suggest: Some("shop.web".into())
        }
    );
}

#[test]
fn disconnect_removes_statements_or_list_items() {
    let m = mid();
    let out = edit(
        &m,
        r#"{"op":"disconnect","from":"customer","to":"shop.web"}"#,
    );
    assert_eq!(out, m.replace("customer -> shop.web: browses\n", ""));
    let src = "system a\nsystem b\nsystem c\n\na -> b, c: uses\n";
    assert_eq!(
        edit(
            src,
            r#"{"op":"disconnect","from":"a","to":"c","label":"uses"}"#
        ),
        "system a\nsystem b\nsystem c\n\na -> b: uses\n"
    );
    let chain = "system a\nsystem b\nsystem c\na -> b -> c\n";
    let e = run(chain, r#"{"op":"disconnect","from":"a","to":"b"}"#).unwrap_err();
    assert!(matches!(e, EditError::Invalid { .. }));
}

#[test]
fn link_and_unlink_steps() {
    let d = fixture("detailed.land");
    let out = edit(
        &d,
        r#"{"op":"link","process":"order-to-cash","element":"Task_Ship","targets":["wms.ship","psp"]}"#,
    );
    assert!(out.contains("  step Task_Ship -> wms.ship, psp\n"));
    let out = edit(
        &d,
        r#"{"op":"link","process":"order-to-cash","element":"Task_Charge","targets":["commerce.billing.charge"],"note":"card"}"#,
    );
    assert!(out.contains(
        "  step Task_Ship -> wms.ship\n  step Task_Charge -> commerce.billing.charge: card\n"
    ));
    let out = edit(
        &d,
        r#"{"op":"unlink","process":"order-to-cash","element":"Task_Review"}"#,
    );
    assert!(!out.contains("Task_Review ->"));
    let two = out.replace("-> wms.ship\n", "-> wms.ship, psp\n");
    let out = edit(
        &two,
        r#"{"op":"unlink","process":"order-to-cash","element":"Task_Ship","targets":["psp"]}"#,
    );
    assert!(out.contains("  step Task_Ship -> wms.ship\n"));
}

#[test]
fn rename_updates_every_reference() {
    let m = mid();
    let out = edit(&m, r#"{"op":"rename","id":"shop.db","to":"shop.orders"}"#);
    assert_eq!(
        out,
        m.replace("store db", "store orders")
            .replace("api -> db", "api -> orders")
    );
    let out = edit(&m, r#"{"op":"rename","id":"shop","to":"web-shop"}"#);
    assert!(out.contains("system web-shop \"Web shop\" {"));
    assert!(out.contains("customer -> web-shop.web: browses\nweb-shop.api -> psp"));
    assert!(out.contains("  web -> api: place order\n"));

    let d = fixture("detailed.land");
    let out = edit(&d, r#"{"op":"rename","id":"wms","to":"warehouse"}"#);
    assert!(out.contains("system warehouse \"Warehouse\" {"));
    assert!(out.contains("step Task_Ship -> warehouse.ship"));
    let out = edit(&d, r#"{"op":"rename","id":"psp","to":"acquirer"}"#);
    assert!(out.contains("include: [owner=payments, acquirer]"));
    assert!(out.contains("  -> acquirer: charge { tech: REST }"));
    let out = edit(&d, r#"{"op":"rename","id":"payments","to":"pay"}"#);
    assert!(out.contains("team pay \"Payments\""));
    assert_eq!(out.matches("owner: pay\n").count(), 3);
    assert!(out.contains("owner: pay }") && out.contains("[owner=pay, psp]"));
    assert!(!out.contains("payments\n"));
    let flat = fixture("writers/flat.land");
    let out = edit(
        &flat,
        r#"{"op":"rename","id":"commerce.shop","to":"commerce.store"}"#,
    );
    assert!(out.contains("feature commerce.store.api.refund"));
    assert!(out.contains("commerce.store.api -> commerce.store.db\n"));
}

#[test]
fn move_rewrites_paths() {
    let m = mid();
    let out = edit(&m, r#"{"op":"move","id":"psp","parent":"shop"}"#);
    assert!(out.contains(
        "  store db \"Orders DB\" { tech: Postgres }\n  system psp \"Payment provider\" { external: true }\n  web -> api"
    ));
    assert!(!out.contains("\nsystem psp"));
    assert!(out.contains("shop.api -> shop.psp: charge card"));
    let out = edit(&m, r#"{"op":"move","id":"shop.db"}"#);
    assert!(!out.contains("  store db"));
    assert!(out.contains("store db \"Orders DB\" { tech: Postgres }\n"));
    assert!(out.contains("  api -> db\n"));
}

#[test]
fn remove_refuses_while_referenced() {
    let m = mid();
    let e = run(&m, r#"{"op":"remove","id":"shop.db"}"#).unwrap_err();
    assert_eq!(
        e,
        EditError::Referenced {
            id: "shop.db".into(),
            by: vec!["shop.api->shop.db".into()]
        }
    );
    let out = edit(&m, r#"{"op":"remove","id":"shop.db","cascade":true}"#);
    assert_eq!(
        out,
        m.replace("  store db \"Orders DB\" { tech: Postgres }\n", "")
            .replace("  api -> db\n", "")
    );
    let out = edit(&m, r#"{"op":"remove","id":"psp","cascade":true}"#);
    assert!(!out.contains("psp"));
    assert!(out.ends_with("customer -> shop.web: browses\n"));
    let d = fixture("detailed.land");
    let e = run(&d, r#"{"op":"remove","id":"wms"}"#).unwrap_err();
    assert!(
        matches!(e, EditError::Referenced { ref by, .. } if by.contains(&"process:order-to-cash/Task_Ship".to_string())),
        "{e:?}"
    );
}

#[test]
fn untouched_lines_and_comments_survive() {
    let src = "# landscape\nsystem a   \"A\"   # odd spacing\n\n# relations\na ->   b # why\n";
    let out = edit(src, r#"{"op":"add","kind":"system","id":"c"}"#);
    assert_eq!(
        out,
        "# landscape\nsystem a   \"A\"   # odd spacing\nsystem c\n\n# relations\na ->   b # why\n"
    );
}

#[test]
fn diff_is_a_valid_unified_diff() {
    let m = mid();
    let r = run(
        &m,
        r#"{"op":"rename","id":"shop","to":"store"}
{"op":"set","id":"psp","props":{"tech":"REST"}}"#,
    )
    .unwrap();
    assert!(r.diff.starts_with("--- a/main.land\n+++ b/main.land\n@@ -"));
    assert_eq!(patch(&m, &r.diff), text_of(&r, "main.land"));
}

/// Minimal unified-diff applier for one file, to prove the hunks are consistent.
fn patch(old: &str, diff: &str) -> String {
    let old: Vec<&str> = old.lines().collect();
    let mut out: Vec<String> = vec![];
    let mut at = 0usize;
    for line in diff.lines().skip(2) {
        if let Some(h) = line.strip_prefix("@@ -") {
            let start: usize = h.split([',', ' ']).next().unwrap().parse().unwrap();
            while at + 1 < start {
                out.push(old[at].into());
                at += 1;
            }
        } else if let Some(l) = line.strip_prefix(' ') {
            assert_eq!(old[at], l);
            out.push(l.into());
            at += 1;
        } else if let Some(l) = line.strip_prefix('-') {
            assert_eq!(old[at], l);
            at += 1;
        } else if let Some(l) = line.strip_prefix('+') {
            out.push(l.into());
        }
    }
    out.extend(old[at..].iter().map(|s| s.to_string()));
    out.join("\n") + "\n"
}

#[test]
fn a_write_that_adds_an_error_is_refused_unless_forced() {
    let m = mid();
    let lines = r#"{"op":"set","id":"shop","props":{"status":"bogus"}}"#;
    let e = run(&m, lines).unwrap_err();
    assert!(
        matches!(e, EditError::AddsErrors { ref diagnostics } if diagnostics[0].code == landkit_core::Code::L111),
        "{e:?}"
    );
    let opts = ApplyOptions {
        force: true,
        ..ApplyOptions::default()
    };
    let r = apply(&ws(&[("main.land", &m)]), &ops(lines), &opts).unwrap();
    assert_eq!(r.after.error, 1);
    assert_eq!(r.files.len(), 1);
}

#[test]
fn dry_run_returns_the_diff_only() {
    let opts = ApplyOptions {
        dry_run: true,
        ..ApplyOptions::default()
    };
    let lines = ops(r#"{"op":"set","id":"psp","props":{"tech":"REST"}}"#);
    let r = apply(&ws(&[("main.land", &mid())]), &lines, &opts).unwrap();
    assert!(r.changed && r.files.is_empty());
    assert!(r
        .diff
        .contains("+system psp \"Payment provider\" { external: true, tech: REST }"));
}

#[test]
fn a_failing_batch_changes_nothing() {
    let lines = r#"{"op":"add","kind":"system","id":"x"}
{"op":"set","id":"x","props":{"tech":"Go"}}
{"op":"connect","from":"x","to":"psp"}
{"op":"connect","from":"x","to":"pps"}
{"op":"add","kind":"system","id":"y"}"#;
    let e = run(&mid(), lines).unwrap_err();
    assert_eq!(
        e,
        EditError::Unknown {
            id: "pps".into(),
            suggest: Some("psp".into())
        }
    );
}

#[test]
fn building_mid_from_nothing_gives_mids_model() {
    let lines = r#"{"op":"add","kind":"team","id":"payments","title":"Payments team"}
{"op":"add","kind":"actor","id":"customer","title":"Customer"}
{"op":"add","kind":"system","id":"shop","title":"Web shop","props":{"owner":"payments"}}
{"op":"add","kind":"component","id":"shop.web","title":"Storefront","props":{"tech":"Next.js"}}
{"op":"add","kind":"component","id":"shop.api","title":"Shop API","props":{"tech":"Rust"}}
{"op":"add","kind":"store","id":"shop.db","title":"Orders DB","props":{"tech":"Postgres"}}
{"op":"connect","from":"shop.web","to":"shop.api","label":"place order"}
{"op":"connect","from":"shop.api","to":"shop.db"}
{"op":"add","kind":"system","id":"psp","title":"Payment provider"}
{"op":"set","id":"psp","props":{"external":true}}
{"op":"connect","from":"customer","to":"shop.web","label":"browses"}
{"op":"connect","from":"shop.api","to":"psp","label":"charge card","props":{"tech":"REST"}}"#;
    let r = apply(&Workspace::default(), &ops(lines), &ApplyOptions::default()).unwrap();
    let built = ws(&[("main.land", &text_of(&r, "main.land"))]);
    let want = ws(&[("main.land", &mid())]);
    assert_eq!(
        analyze(&built).model.to_json(),
        analyze(&want).model.to_json()
    );
    assert_eq!(text_of(&r, "main.land"), mid());
}

#[test]
fn remove_teams_processes_and_views() {
    let d = fixture("detailed.land");
    let e = run(&d, r#"{"op":"remove","id":"logistics"}"#).unwrap_err();
    assert_eq!(
        e,
        EditError::Referenced {
            id: "logistics".into(),
            by: vec!["wms".into()]
        }
    );
    // The landscape requires `owner`, so dropping wms's owner adds an L301 error.
    let e = run(&d, r#"{"op":"remove","id":"logistics","cascade":true}"#).unwrap_err();
    assert!(
        matches!(e, EditError::AddsErrors { ref diagnostics } if diagnostics[0].code == landkit_core::Code::L301)
    );
    let loose = d.replace("  require: [owner]\n", "");
    let out = edit(&loose, r#"{"op":"remove","id":"logistics","cascade":true}"#);
    assert!(!out.contains("logistics"));
    let out = edit(&d, r#"{"op":"remove","id":"process:order-to-cash"}"#);
    assert!(!out.contains("process order-to-cash") && !out.contains("step "));
    let out = edit(&d, r#"{"op":"remove","id":"payments-scope"}"#);
    assert!(out.ends_with("step Task_Ship -> wms.ship\n  # Task_Charge and Task_Invoice bind through their job types (billing.charge, billing.invoice)\n}\n"));
}

#[test]
fn crlf_files_stay_crlf() {
    let src = "system a {\r\n  tech: Rust\r\n}\r\n";
    let out = edit(src, r#"{"op":"add","kind":"component","id":"a.b"}"#);
    assert_eq!(out, "system a {\r\n  tech: Rust\r\n  component b\r\n}\r\n");
}

#[test]
fn move_updates_view_selectors_and_other_files() {
    let d = fixture("detailed.land");
    let other = "commerce.shop.api -> psp: refund\n";
    let w = ws(&[("main.land", &d), ("more.land", other)]);
    let r = apply(
        &w,
        &ops(r#"{"op":"move","id":"psp","parent":"commerce"}"#),
        &ApplyOptions::default(),
    )
    .unwrap();
    let main = text_of(&r, "main.land");
    assert!(main.contains("include: [owner=payments, commerce.psp]"));
    assert!(main.contains("    -> psp: charge { tech: REST }"));
    assert_eq!(
        text_of(&r, "more.land"),
        "commerce.shop.api -> commerce.psp: refund\n"
    );
}

#[test]
fn move_on_crlf_files_keeps_line_endings_and_bytes() {
    let crlf = mid().replace('\n', "\r\n");
    let r = run(&crlf, r#"{"op":"move","id":"psp","parent":"shop"}"#).unwrap();
    let out = text_of(&r, "main.land");
    assert!(out.contains("system psp \"Payment provider\" { external: true }\r\n"));
    assert!(
        !out.replace("\r\n", "").contains('\n'),
        "mixed line endings"
    );
    assert!(out.contains("shop.api -> shop.psp: charge card"));
    let r = run(&crlf, r#"{"op":"move","id":"shop","parent":"psp"}"#).unwrap();
    let out = text_of(&r, "main.land");
    assert!(
        !out.replace("\r\n", "").contains('\n'),
        "mixed line endings"
    );
    assert!(out.contains("  system shop \"Web shop\" {\r\n"), "{out:?}");
    assert!(out.contains("    web -> api: place order\r\n"), "{out:?}");
    let r = run(&crlf, r#"{"op":"move","id":"shop.db"}"#).unwrap();
    let out = text_of(&r, "main.land");
    assert!(
        !out.replace("\r\n", "").contains('\n'),
        "mixed line endings"
    );
    assert!(out.contains("  api -> db\r\n"));
}

#[test]
fn set_quotes_values_that_would_read_as_a_comment() {
    let out = edit(
        &mid(),
        r##"{"op":"set","id":"shop","props":{"contact":"#payments"}}"##,
    );
    assert!(out.contains("\"#payments\""), "{out}");
}

#[test]
fn move_rewrites_inner_paths_on_crlf_files() {
    let src = "system p {\n  component a\n  system s {\n    component c\n    component d\n    c -> a\n    c -> d\n  }\n}\n";
    let lf = edit(src, r#"{"op":"move","id":"p.s"}"#);
    assert!(lf.contains("c -> p.a"), "{lf}");
    let crlf = src.replace('\n', "\r\n");
    let r = run(&crlf, r#"{"op":"move","id":"p.s"}"#).unwrap();
    let out = text_of(&r, "main.land");
    assert_eq!(out.replace("\r\n", "\n"), lf);
    assert!(
        !out.replace("\r\n", "").contains('\n'),
        "mixed line endings"
    );
}

#[test]
fn carriage_return_in_a_title_is_escaped_and_reads_back() {
    let r = run(
        "",
        r#"{"op":"add","kind":"system","id":"a","title":"x\ry"}"#,
    )
    .unwrap();
    let t = text_of(&r, "main.land");
    assert!(!t.contains('\r'), "{t:?}");
    let m = analyze(&ws(&[("main.land", &t)])).model;
    assert!(
        m.diagnostics
            .iter()
            .all(|d| d.severity != landkit_core::Severity::Error),
        "{t:?}"
    );
    assert_eq!(m.elements["a"].title, "x\ry");
}

#[test]
fn prop_keys_that_are_not_identifiers_are_refused() {
    let base = "system a \"A\"\n";
    for key in ["x\\ny: z", "a: b", "a{", "meta.x\\nq", "", "meta.", "a b"] {
        for op in [
            format!(r#"{{"op":"set","id":"a","props":{{"{key}":"v"}}}}"#),
            format!(r#"{{"op":"add","kind":"system","id":"b","props":{{"{key}":"v"}}}}"#),
        ] {
            assert!(run(base, &op).is_err(), "{op} accepted");
        }
    }
    edit(
        base,
        r#"{"op":"set","id":"a","props":{"tech":"x","meta.k-1":"v"}}"#,
    );
}

const PROC: &str = "system a\nsystem b2\nprocess b2 {\n  step T -> b2\n}\n";

#[test]
fn rename_rejects_collisions_that_retarget_references() {
    // A process renamed onto an element id: the bare step target would resolve to the element.
    let e = run(PROC, r#"{"op":"rename","id":"process:b2","to":"a"}"#).unwrap_err();
    assert!(matches!(e, EditError::Invalid { .. }), "{e:?}");
    // Inner scope: `s.y` renamed to `s.a` would capture references to the outer `a` made inside `s`.
    let nested = "system a\nsystem s {\n  component y\n  component x\n  x -> a\n}\n";
    let e = run(nested, r#"{"op":"rename","id":"s.y","to":"s.a"}"#).unwrap_err();
    assert!(matches!(e, EditError::Invalid { .. }), "{e:?}");
    // Outer rename onto a name an inner scope already uses.
    let outer = "system s {\n  component a\n  component x\n  x -> y\n}\nsystem y\n";
    let e = run(outer, r#"{"op":"rename","id":"y","to":"x"}"#).unwrap_err();
    assert!(matches!(e, EditError::Invalid { .. }), "{e:?}");
    // Sibling collision stays rejected; a name used only in an unrelated branch is fine.
    let ok = "system s1 {\n  component p\n}\nsystem s2 {\n  component q\n}\n";
    edit(ok, r#"{"op":"rename","id":"s1.p","to":"s1.q"}"#);
}

#[test]
fn unset_refuses_shared_relation_statements() {
    let src = "system a\nsystem b\nsystem c\na -> b, c: hi { tech: REST }\n";
    let e = run(src, r#"{"op":"unset","id":"a->b#hi","keys":["tech"]}"#);
    assert!(matches!(e, Err(EditError::Invalid { .. })), "{e:?}");
}

#[test]
fn meta_aliases_are_canonical_for_set_and_unset() {
    let src = "system a { meta { desc: old, tech: Go } }\n";
    let set =
        r#"{"op":"set","id":"a","props":{"meta.description":"new","meta.technology":"Rust"}}"#;
    let once = edit(src, set);
    assert_eq!(once.matches("desc").count(), 1, "{once}");
    assert!(!run(&once, set).unwrap().changed, "set is idempotent");
    let gone = edit(
        &once,
        r#"{"op":"unset","id":"a","keys":["meta.description","meta.technology"]}"#,
    );
    assert!(!gone.contains("desc") && !gone.contains("tech"), "{gone}");
}

#[test]
fn unlink_keeps_unrelated_targetless_steps() {
    let src = "system a\nprocess p {\n  step s -> a\n}\nprocess q {\n  step t ->\n}\n";
    let out = run(src, r#"{"op":"unlink","process":"p","element":"s"}"#).unwrap();
    assert!(text_of(&out, "main.land").contains("step t"));
}

#[test]
fn secrets_add_set_and_rename_their_store() {
    let src = "system vault \"Vault\"\nsystem shop \"Shop\" {\n  secret key \"Key\" { in: vault, env: KEY }\n}\nshop -> vault\n";
    let out = edit(src, r#"{"op":"rename","id":"vault","to":"kms"}"#);
    assert!(
        out.contains("secret key \"Key\" { in: kms, env: KEY }"),
        "{out}"
    );
    let out = edit(
        src,
        r#"{"op":"add","kind":"secret","id":"shop.db-pass","title":"DB password","props":{"in":"vault","env":"DB_PASS","rotate":"90d"}}"#,
    );
    let m = analyze(&ws(&[("main.land", &out)])).model;
    assert_eq!(
        m.elements["shop.db-pass"].stored_in.as_deref(),
        Some("vault")
    );
    // A pasted credential is refused, and the refusal does not repeat it.
    let e = run(
        src,
        r#"{"op":"set","id":"shop.key","props":{"path":"sk_live_FAKEFAKE"}}"#,
    )
    .unwrap_err();
    assert!(!format!("{e:?}").contains("FAKEFAKE"), "{e:?}");
}

/// L306 is not an ordinary error: no `force` or dry run writes or echoes a credential.
#[test]
fn a_credential_is_never_written_even_forced() {
    // Intentionally fake placeholders for the L306 guard; not credentials.
    let writes = [
        r#"{"op":"set","id":"a","props":{"desc":"sk_live_FAKEFAKEZZ"}}"#,
        r#"{"op":"set","id":"a","props":{"title":"a\nsk_live_FAKEFAKEZZ"}}"#,
        r#"{"op":"add","kind":"system","id":"b","title":"x\tsk_live_FAKEFAKEZZ"}"#,
        r#"{"op":"connect","from":"a","to":"a","label":"sk_live_FAKEFAKEZZ"}"#,
    ];
    for w in writes {
        for (force, dry_run) in [(false, false), (true, false), (true, true)] {
            let opts = ApplyOptions {
                force,
                dry_run,
                ..ApplyOptions::default()
            };
            let e = apply(&ws(&[("main.land", "system a \"A\"\n")]), &ops(w), &opts).expect_err(w);
            assert!(matches!(e, EditError::Credential { .. }), "{w}: {e:?}");
            assert!(!format!("{e} {e:?}").contains("FAKEFAKE"), "{w}: {e}");
        }
    }
    // A credential already in the file is not added by an unrelated edit, so that edit runs.
    let text = "system a \"A\" { desc: sk_live_FAKEFAKEZZ }\n";
    let r = run(text, r#"{"op":"set","id":"a","props":{"tech":"Go"}}"#).unwrap();
    assert!(r.changed);
}
