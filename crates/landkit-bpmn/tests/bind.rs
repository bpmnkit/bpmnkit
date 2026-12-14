//! S6: bind, links, scan.

use std::fs;
use std::path::{Path, PathBuf};

use landkit_bpmn::bind::bind;
use landkit_bpmn::links::{links, links_for};
use landkit_bpmn::scan::scan;
use landkit_core::query::impact_set;
use landkit_core::resolve::{analyze, Analysis};
use landkit_core::{Code, Model, Severity, SourceFile, Workspace};
use serde_json::{json, Value};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../landkit-core/tests/fixtures")
}

fn read_in(dir: PathBuf) -> impl Fn(&str) -> Option<String> {
    move |p| fs::read_to_string(dir.join(p)).ok()
}

fn bound(files: &[(&str, &str)], dir: PathBuf) -> Analysis {
    let ws = Workspace::new(files.iter().map(|(p, t)| SourceFile::new(*p, *t)).collect());
    let mut a = analyze(&ws);
    bind(&mut a, &ws, &read_in(dir));
    a
}

fn detailed() -> Analysis {
    let dir = fixtures().join("detailed");
    let text = fs::read_to_string(dir.join("main.land")).unwrap();
    bound(&[("main.land", &text)], dir)
}

fn l4(m: &Model) -> Vec<(Code, u32, u32)> {
    m.diagnostics
        .iter()
        .filter(|d| format!("{:?}", d.code).starts_with("L4"))
        .map(|d| (d.code, d.line, d.col))
        .collect()
}

#[test]
fn detailed_binds_five_steps_in_flow_order() {
    let m = detailed().model;
    let p = &m.processes["order-to-cash"];
    assert!(p.bpmn.as_ref().unwrap().found);
    let got: Vec<_> = p
        .steps
        .iter()
        .map(|s| {
            (
                s.element.as_str(),
                s.name.as_deref(),
                s.r#type.as_deref(),
                s.order,
                s.uses.iter().map(String::as_str).collect(),
                match s.origin {
                    landkit_core::model::Origin::Land => "land",
                    landkit_core::model::Origin::Job => "job",
                    landkit_core::model::Origin::Bpmn => "bpmn",
                },
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (
                "Task_PlaceOrder",
                Some("Place order"),
                Some("task"),
                Some(1),
                vec!["commerce.shop.api.place-order"],
                "land"
            ),
            (
                "Task_Review",
                Some("Review order"),
                Some("userTask"),
                Some(2),
                vec!["backoffice"],
                "land"
            ),
            (
                "Task_Charge",
                Some("Charge card"),
                Some("serviceTask"),
                Some(3),
                vec!["commerce.billing.charge", "commerce.billing.stripe-key"],
                "job"
            ),
            (
                "Task_Invoice",
                Some("Create invoice"),
                Some("serviceTask"),
                Some(4),
                vec!["commerce.billing.invoice"],
                "job"
            ),
            (
                "Task_Ship",
                Some("Ship order"),
                Some("serviceTask"),
                Some(5),
                vec!["wms.ship"],
                "land"
            ),
        ]
    );
    assert!(l4(&m).is_empty(), "{:?}", l4(&m));
}

#[test]
fn bound_model_matches_the_fixture() {
    let got = detailed().model;
    let path = fixtures().join("detailed.bound.model.json");
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() {
        fs::write(&path, got.to_json()).unwrap();
    }
    let want = fs::read_to_string(&path).unwrap();
    // Views included: they are recomputed from the bound steps, so a stale list shows up here.
    let want: Model = serde_json::from_str(&want).unwrap();
    assert_eq!(got.to_json(), want.to_json());
}

#[test]
fn derived_relations_are_added_once() {
    let m = detailed().model;
    let derived: Vec<(&str, &str, &str)> = m
        .relations
        .iter()
        .filter_map(|r| {
            r.derived
                .as_deref()
                .map(|d| (d, r.from.as_str(), r.to.as_str()))
        })
        .collect();
    assert_eq!(
        derived,
        [
            (
                "order-to-cash",
                "process:order-to-cash",
                "commerce.shop.api.place-order"
            ),
            ("order-to-cash", "process:order-to-cash", "backoffice"),
            (
                "order-to-cash",
                "process:order-to-cash",
                "commerce.billing.charge"
            ),
            (
                "order-to-cash",
                "process:order-to-cash",
                "commerce.billing.stripe-key"
            ),
            (
                "order-to-cash",
                "process:order-to-cash",
                "commerce.billing.invoice"
            ),
            ("order-to-cash", "process:order-to-cash", "wms.ship"),
        ]
    );
}

#[test]
fn binding_twice_changes_nothing() {
    let dir = fixtures().join("detailed");
    let text = fs::read_to_string(dir.join("main.land")).unwrap();
    let ws = Workspace::new(vec![SourceFile::new("main.land", text)]);
    let mut a = analyze(&ws);
    bind(&mut a, &ws, &read_in(dir.clone()));
    let once = a.model.to_json();
    bind(&mut a, &ws, &read_in(dir));
    assert_eq!(a.model.to_json(), once);
}

#[test]
fn impact_of_psp_reaches_the_process_once_bound() {
    // Plan section 5 example: the process runs on psp through billing's job-bound steps.
    let m = detailed().model;
    let set = impact_set(&m, "psp");
    assert_eq!(set.hard, ["commerce.billing"]);
    assert_eq!(set.processes, ["order-to-cash"]);
    assert_eq!(set.teams, ["payments"]);
}

#[test]
fn job_list_binds_every_type() {
    // `invoice` declares `job: [create-invoice, send-invoice]`; the second type binds too.
    let land = "system s \"S\" { job: [a, b] }\nprocess p \"P\" {\n  bpmn: j.bpmn#P1\n}\n";
    let xml = |ty: &str, id: &str| {
        format!(
            r#"<bpmn:serviceTask id="{id}" name="{id}"><bpmn:extensionElements><zeebe:taskDefinition type="{ty}"/></bpmn:extensionElements></bpmn:serviceTask>"#
        )
    };
    let bpmn = format!(
        r#"<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" id="D" targetNamespace="x"><bpmn:process id="P1">{}{}</bpmn:process></bpmn:definitions>"#,
        xml("a", "T1"),
        xml("b", "T2")
    );
    let ws = Workspace::new(vec![SourceFile::new("main.land", land)]);
    let mut a = analyze(&ws);
    bind(&mut a, &ws, &|p| (p == "j.bpmn").then(|| bpmn.clone()));
    let steps = &a.model.processes["p"].steps;
    assert_eq!(steps.len(), 2);
    assert!(steps
        .iter()
        .all(|s| s.uses == ["s"] && s.origin == landkit_core::model::Origin::Job));
}

#[test]
fn job_bound_element_is_not_reported_unrelated() {
    // `s` has no relation in the `.land` text; only the job binding reaches it, so L303 (computed
    // before the bind) would be false.
    let land = "system s \"S\" { job: a }\nprocess p \"P\" {\n  bpmn: j.bpmn#P1\n}\n";
    let bpmn = r#"<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" id="D" targetNamespace="x"><bpmn:process id="P1"><bpmn:serviceTask id="T1" name="T1"><bpmn:extensionElements><zeebe:taskDefinition type="a"/></bpmn:extensionElements></bpmn:serviceTask></bpmn:process></bpmn:definitions>"#;
    let ws = Workspace::new(vec![SourceFile::new("main.land", land)]);
    let mut a = analyze(&ws);
    assert!(a.model.diagnostics.iter().any(|d| d.code == Code::L303));
    bind(&mut a, &ws, &|p| (p == "j.bpmn").then(|| bpmn.to_string()));
    assert!(
        a.model.diagnostics.iter().all(|d| d.code != Code::L303),
        "{:?}",
        a.model.diagnostics
    );
}

#[test]
fn path_is_relative_to_the_land_file() {
    let land = "system pay \"Pay\" { job: pay }\nprocess p \"P\" {\n  bpmn: ../errors/bpmn/flow.bpmn#P1\n}\n";
    let a = bound(&[("sub/x.land", land)], fixtures().join("detailed"));
    // `sub/../errors/bpmn/flow.bpmn` is normalised to the workspace-relative `errors/bpmn/flow.bpmn`.
    let r = a.model.processes["p"].bpmn.as_ref().unwrap();
    assert_eq!(r.file, "errors/bpmn/flow.bpmn");
    assert_eq!(l4(&a.model), [(Code::L401, 3, 9)]);
}

#[test]
fn error_fixtures_give_their_diagnostics() {
    let dir = fixtures().join("errors/bpmn");
    let mut names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "land"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 7);
    for p in names {
        let text = fs::read_to_string(&p).unwrap();
        let a = bound(&[("main.land", &text)], dir.clone());
        let got: Vec<Value> = a
            .model
            .diagnostics
            .iter()
            .filter(|d| format!("{:?}", d.code).starts_with("L4"))
            .map(
                |d| json!({ "code": d.code, "severity": d.severity, "line": d.line, "col": d.col }),
            )
            .collect();
        let want: Value =
            serde_json::from_str(&fs::read_to_string(p.with_extension("json")).unwrap()).unwrap();
        assert_eq!(Value::Array(got), want, "{}", p.display());
    }
}

#[test]
fn missing_file_keeps_the_declared_steps() {
    let text =
        fs::read_to_string(fixtures().join("errors/bpmn/L401-bpmn-unreadable.land")).unwrap();
    let a = bound(&[("main.land", &text)], fixtures());
    let p = &a.model.processes["p"];
    assert!(!p.bpmn.as_ref().unwrap().found);
    assert_eq!(p.steps.len(), 1);
    assert_eq!(p.steps[0].origin, landkit_core::model::Origin::Land);
}

#[test]
fn l403_hints_a_rename_when_a_task_name_matches() {
    let text = "system pay \"Pay\"\nprocess p \"P\" {\n  bpmn: flow.bpmn#P1\n  step Task_Paying -> pay\n}\n";
    let a = bound(&[("main.land", text)], fixtures().join("errors/bpmn"));
    let d = a
        .model
        .diagnostics
        .iter()
        .find(|d| d.code == Code::L403)
        .unwrap();
    assert!(
        d.hint.as_deref().unwrap().contains("Task_Pay"),
        "{:?}",
        d.hint
    );
}

#[test]
fn l405_is_a_warning_in_strict_mode() {
    let text = "landscape { strict: true }\nsystem pay \"Pay\" { job: pay }\nprocess p \"P\" {\n  bpmn: flow.bpmn#P1\n}\n";
    let a = bound(&[("main.land", text)], fixtures().join("errors/bpmn"));
    let d = a
        .model
        .diagnostics
        .iter()
        .find(|d| d.code == Code::L405)
        .unwrap();
    assert_eq!(d.severity, Severity::Warning);
}

#[test]
fn links_json_for_the_fixture() {
    let m = detailed().model;
    let xml = fs::read_to_string(fixtures().join("detailed/processes/order-to-cash.bpmn")).unwrap();
    let got = links(&m, "processes/order-to-cash.bpmn", &xml);
    let want: Value =
        serde_json::from_str(&fs::read_to_string(fixtures().join("detailed.links.json")).unwrap())
            .unwrap();
    assert_eq!(got, want);
}

#[test]
fn links_without_a_land_process_uses_jobs_and_properties_only() {
    let text = "system pay \"Pay\" { job: pay }\n";
    let ws = Workspace::new(vec![SourceFile::new("main.land", text)]);
    let m = analyze(&ws).model;
    let xml = fs::read_to_string(fixtures().join("errors/bpmn/flow.bpmn")).unwrap();
    let v = links(&m, "flow.bpmn", &xml);
    assert_eq!(v["process"], Value::Null);
    assert_eq!(v["tasks"][0]["id"], "Task_Pay");
    assert_eq!(v["tasks"][0]["origin"], "job");
    assert_eq!(v["tasks"][1]["uses"], json!([]));
    assert_eq!(v["tasks"][1]["origin"], Value::Null);
}

#[test]
fn scan_suggests_blocks_that_parse_clean_and_skips_declared_processes() {
    let m = detailed().model;
    let xml = fs::read_to_string(fixtures().join("detailed/processes/order-to-cash.bpmn")).unwrap();
    let other = fs::read_to_string(fixtures().join("errors/bpmn/flow.bpmn")).unwrap();
    let out = scan(
        &m,
        &[
            ("processes/order-to-cash.bpmn".into(), xml),
            ("flow.bpmn".into(), other),
        ],
    );
    assert!(!out.contains("order-to-cash"), "{out}");
    assert!(out.contains("process flow \"Flow\" {"), "{out}");
    assert!(out.contains("bpmn: flow.bpmn#P1"), "{out}");
    // The suggestion is valid `.land`: no parse errors.
    let ws = Workspace::new(vec![SourceFile::new(
        "main.land",
        format!("system pay \"Pay\"\n{out}"),
    )]);
    let errs: Vec<_> = analyze(&ws)
        .model
        .diagnostics
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errs.is_empty(), "{errs:?}\n{out}");
}

#[test]
fn scan_quotes_hostile_titles_and_paths_so_the_output_reparses() {
    let xml = fs::read_to_string(fixtures().join("errors/bpmn/flow.bpmn"))
        .unwrap()
        .replace("name=\"Flow\"", "name=\"Pay \\ &quot;A&quot; {x} # y }\"");
    let path = "a b/\"q\" {x} #1.bpmn";
    let out = scan(&detailed().model, &[(path.into(), xml)]);
    let ws = Workspace::new(vec![SourceFile::new(
        "main.land",
        format!("system pay \"Pay\"\n{out}"),
    )]);
    let m = analyze(&ws).model;
    let bad: Vec<_> = m
        .diagnostics
        .iter()
        .filter(|d| d.severity != Severity::Info)
        .collect();
    assert!(bad.is_empty(), "{bad:?}\n{out}");
    let p = m.processes.values().find(|p| p.bpmn.is_some()).expect(&out);
    assert_eq!(p.title, "Pay \\ \"A\" {x} # y }", "{out}");
    let b = p.bpmn.as_ref().unwrap();
    assert_eq!((b.file.as_str(), b.process_id.as_str()), (path, "P1"));
}

#[test]
fn rebind_resets_found_when_the_file_disappears() {
    let mut a = detailed();
    assert!(
        a.model.processes["order-to-cash"]
            .bpmn
            .as_ref()
            .unwrap()
            .found
    );
    let text = fs::read_to_string(fixtures().join("detailed/main.land")).unwrap();
    let ws = Workspace::new(vec![SourceFile::new("main.land", text)]);
    bind(&mut a, &ws, &|_| None);
    assert!(
        !a.model.processes["order-to-cash"]
            .bpmn
            .as_ref()
            .unwrap()
            .found
    );
}

#[test]
fn links_for_a_file_shared_by_two_processes() {
    // `a` points at a BPMN process the file does not hold; `b` and `c` bind P1 and P2.
    let land = "system s \"S\" { job: x }\nprocess a \"A\" { bpmn: j.bpmn#GONE }\nprocess b \"B\" { bpmn: j.bpmn#P1 }\nprocess c \"C\" { bpmn: j.bpmn#P2 }\n";
    let task = |id: &str| {
        format!(
            r#"<bpmn:serviceTask id="{id}" name="{id}"><bpmn:extensionElements><zeebe:taskDefinition type="x"/></bpmn:extensionElements></bpmn:serviceTask>"#
        )
    };
    let xml = format!(
        r#"<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" id="D" targetNamespace="x"><bpmn:process id="P1">{}</bpmn:process><bpmn:process id="P2">{}</bpmn:process></bpmn:definitions>"#,
        task("T1"),
        task("T2")
    );
    let m = analyze(&Workspace::new(vec![SourceFile::new("main.land", land)])).model;
    let first = links(&m, "j.bpmn", &xml);
    assert_eq!(first["process"], "b", "{first}");
    assert_eq!(first["tasks"][0]["id"], "T1");
    let c = links_for(&m, "j.bpmn", &xml, Some("c"));
    assert_eq!(c["process"], "c", "{c}");
    assert_eq!(c["tasks"][0]["id"], "T2");
}

fn uses_bpmn(value: &str) -> String {
    format!(
        r#"<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" id="D" targetNamespace="x"><bpmn:process id="P1"><bpmn:serviceTask id="T1" name="T1"><bpmn:extensionElements><zeebe:properties><zeebe:property name="landkit:uses" value="{value}" /></zeebe:properties></bpmn:extensionElements></bpmn:serviceTask></bpmn:process></bpmn:definitions>"#
    )
}

#[test]
fn rebind_drops_targets_the_bpmn_no_longer_names() {
    // `a` is written in `.land`; `b` and `c` only come from `landkit:uses`. Binding again with
    // `b` and `c` gone from the file must not keep them as if they had been declared.
    let land = "system a \"A\"\nsystem b \"B\"\nsystem c \"C\"\nprocess p \"P\" {\n  bpmn: j.bpmn#P1\n  step T1 -> a\n}\n";
    let ws = Workspace::new(vec![SourceFile::new("main.land", land)]);
    let mut a = analyze(&ws);
    let first = uses_bpmn("a,b,c");
    bind(&mut a, &ws, &|p| (p == "j.bpmn").then(|| first.clone()));
    let uses = |a: &Analysis| a.model.processes["p"].steps[0].uses.clone();
    assert_eq!(uses(&a), ["a", "b", "c"]);
    assert!(a.model.diagnostics.iter().any(|d| d.code == Code::L407));

    let second = uses_bpmn("a");
    bind(&mut a, &ws, &|p| (p == "j.bpmn").then(|| second.clone()));
    assert_eq!(uses(&a), ["a"], "stale targets kept");
    assert!(
        a.model.diagnostics.iter().all(|d| d.code != Code::L407),
        "{:?}",
        a.model.diagnostics
    );
    let rels: Vec<&str> = a
        .model
        .relations
        .iter()
        .filter(|r| r.derived.is_some())
        .map(|r| r.to.as_str())
        .collect();
    assert_eq!(rels, ["a"]);

    // The same result as a first bind against the new file.
    let mut fresh = analyze(&ws);
    bind(&mut fresh, &ws, &|p| {
        (p == "j.bpmn").then(|| second.clone())
    });
    assert_eq!(a.model.to_json(), fresh.model.to_json());
}

const SECRETS_LAND: &str = r#"system vault "Vault"
system billing "Billing" {
  secret stripe-key "Stripe key" { in: vault, env: STRIPE_API_KEY, create: "Stripe dashboard" }
}
system chat "Chat" {
  secret slack-token "Slack bot token" { in: vault, create: "Slack app settings" }
}
billing -> vault
chat -> vault
process pay "Pay" {
  bpmn: pay.bpmn#Process_Pay
}
"#;

fn secrets_bound() -> Analysis {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/secrets");
    bound(&[("main.land", SECRETS_LAND)], dir)
}

#[test]
fn connector_secret_refs_bind_to_secrets_by_env_or_id() {
    let m = secrets_bound().model;
    let p = &m.processes["pay"];
    let charge = p.steps.iter().find(|s| s.element == "Task_Charge").unwrap();
    assert_eq!(charge.uses, ["billing.stripe-key"]);
    assert_eq!(charge.origin, landkit_core::model::Origin::Bpmn);
    // FEEL `secrets.NAME` and the id fallback (`SLACK_TOKEN` ~ `slack-token`).
    let notify = p.steps.iter().find(|s| s.element == "Task_Notify").unwrap();
    assert_eq!(notify.uses, ["chat.slack-token"]);
    // Derived relation, so impact reaches the process step.
    assert!(m
        .relations
        .iter()
        .any(|r| r.from == "process:pay" && r.to == "billing.stripe-key"));
    assert_eq!(impact_set(&m, "billing.stripe-key").processes, ["pay"]);
}

#[test]
fn unknown_connector_secret_is_l408() {
    let m = secrets_bound().model;
    let d: Vec<_> = m
        .diagnostics
        .iter()
        .filter(|d| d.code == Code::L408)
        .collect();
    assert_eq!(d.len(), 1, "{:?}", m.diagnostics);
    assert_eq!(d[0].severity, Severity::Warning);
    assert!(d[0].message.contains("PAGER_KEY") && d[0].message.contains("Task_Notify"));
    assert_eq!(d[0].line, 11);
    // `bpmn links` lists the secret targets too.
    let xml = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/secrets/pay.bpmn"),
    )
    .unwrap();
    let v = links(&m, "pay.bpmn", &xml);
    assert_eq!(v["tasks"][0]["uses"], json!(["billing.stripe-key"]));
    assert_eq!(
        v["tasks"][1]["secrets"],
        json!(["SLACK_TOKEN", "PAGER_KEY"])
    );
}

#[test]
fn bpmn_text_never_echoes_a_credential() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/leak");
    let a = bound(
        &[(
            "main.land",
            "system vault \"Vault\"\nprocess pay \"Pay\" {\n  bpmn: pay.bpmn#Process_Pay\n}\n",
        )],
        dir.clone(),
    );
    let m = &a.model;
    let xml = fs::read_to_string(dir.join("pay.bpmn")).unwrap();
    let mut out = m.to_json();
    for d in &m.diagnostics {
        out.push_str(&format!("{} {:?} {:?}", d.message, d.hint, d.fix));
    }
    out.push_str(&links(m, "pay.bpmn", &xml).to_string());
    out.push_str(&landkit_bpmn::scan::scan(
        &landkit_core::resolve::analyze(&Workspace::default()).model,
        &[("pay.bpmn".into(), xml)],
    ));
    assert!(!out.contains("sk_live_FAKEFAKE"), "{out}");
    // A URL path is not a connector secret reference.
    assert!(
        !m.diagnostics
            .iter()
            .any(|d| d.code == Code::L408 && d.message.contains("json")),
        "{:?}",
        m.diagnostics
    );
}

/// Entities hide nothing: the decoded names and values are checked, the hit is an L306 at its
/// place in the `.bpmn` file, and nothing downstream echoes it.
#[test]
fn entity_spelled_bpmn_credentials_are_l306_and_never_echoed() {
    let leak = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/leak/pay.bpmn");
    let plain = fs::read_to_string(leak).unwrap();
    for spelled in [
        "&#10;&#115;k_live_FAKEFAKE",
        "&#x73;k_live_FAKEFAKE",
        "&quot;sk_live_FAKEFAKE",
        "x&#10;sk_live_FAKEFAKE",
    ] {
        let dir =
            std::env::temp_dir().join(format!("lk-ent-{}-{}", std::process::id(), spelled.len()));
        fs::create_dir_all(&dir).unwrap();
        let xml = plain.replace("sk_live_FAKEFAKE", spelled);
        fs::write(dir.join("pay.bpmn"), &xml).unwrap();
        let a = bound(
            &[(
                "main.land",
                "system vault \"Vault\"\nprocess pay \"Pay\" {\n  bpmn: pay.bpmn#Process_Pay\n}\n",
            )],
            dir.clone(),
        );
        let m = &a.model;
        // Line 4 is the process name.
        let at = |d: &&landkit_core::Diagnostic| {
            d.code == Code::L306 && d.file == "pay.bpmn" && d.line == 4
        };
        assert!(
            m.diagnostics.iter().any(|d| at(&d)),
            "{spelled}: {:?}",
            m.diagnostics
        );
        let mut out = m.to_json();
        out.push_str(&links(m, "pay.bpmn", &xml).to_string());
        out.push_str(&landkit_bpmn::scan::scan(
            m,
            &[("pay.bpmn".into(), xml.clone())],
        ));
        assert!(!out.contains("k_live_FAKEFAKE"), "{spelled}: {out}");
        fs::remove_dir_all(&dir).unwrap();
    }
}
