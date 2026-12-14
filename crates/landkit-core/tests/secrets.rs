//! `secret` elements: declaration, `in` resolution, strict completeness, duplicate `env`, the
//! credential guard on every property value, and the `secrets` query.

use landkit_core::check::report;
use landkit_core::query::{describe, secrets, secrets_env, summary};
use landkit_core::resolve::analyze;
use landkit_core::{Code, Kind, Model, Severity, SourceFile, Workspace};

fn one(text: &str) -> Model {
    analyze(&Workspace::new(vec![SourceFile::new("main.land", text)])).model
}

fn codes(m: &Model) -> Vec<Code> {
    m.diagnostics.iter().map(|d| d.code).collect()
}

const BASE: &str = r#"team payments "Payments"
system vault "Vault" { external: true }
system billing "Billing" {
  owner: payments
  component api "API" {
    secret db-pass "DB password" { in: vault, env: DB_PASSWORD }
  }
  secret stripe-key "Stripe API key" {
    in: vault
    path: secret/data/billing/stripe
    env: STRIPE_API_KEY
    create: "Stripe dashboard > Developers > API keys"
    rotate: 90d
    links: [https://dashboard.stripe.com/apikeys]
    desc: "Restricted key, charges only"
    tags: [pci]
  }
  api -> stripe-key
}
"#;

#[test]
fn secret_declares_with_its_properties_and_resolved_store() {
    let m = one(BASE);
    let s = &m.elements["billing.stripe-key"];
    assert_eq!(s.kind, Kind::Secret);
    assert_eq!(s.stored_in.as_deref(), Some("vault"));
    assert_eq!(s.path.as_deref(), Some("secret/data/billing/stripe"));
    assert_eq!(s.env.as_deref(), Some("STRIPE_API_KEY"));
    assert_eq!(
        s.create.as_deref(),
        Some("Stripe dashboard > Developers > API keys")
    );
    assert_eq!(s.rotate.as_deref(), Some("90d"));
    assert_eq!(s.owner.as_deref(), Some("payments"));
    assert_eq!(s.owner_from.as_deref(), Some("billing"));
    assert_eq!(m.elements["billing.api.db-pass"].kind, Kind::Secret);
    // Relations may target a secret; the store and the secrets count as related.
    assert!(m.relations.iter().any(|r| r.to == "billing.stripe-key"));
    // Only the incomplete one (no `create`) is noted.
    assert_eq!(codes(&m), [Code::L307], "{:?}", m.diagnostics);
    let json = m.to_json();
    assert!(json.contains("\"in\": \"vault\""));
    assert!(json.contains("\"kind\": \"secret\""));
}

#[test]
fn secret_store_must_resolve_and_never_becomes_implicit() {
    let m = one("system a \"A\" {\n  secret k \"K\" { in: vaultt }\n}\nsystem vault \"V\"\n");
    let d = m.diagnostics.iter().find(|d| d.code == Code::L201).unwrap();
    assert_eq!(d.severity, Severity::Error);
    assert_eq!((d.line, d.col), (2, 22));
    assert_eq!(d.fix.as_ref().unwrap().text, "vault");
    assert!(!m.elements.contains_key("vaultt"));
    assert_eq!(m.elements["a.k"].stored_in, None);
    // A team is not a store.
    let m = one("team t \"T\"\nsystem a \"A\" {\n  secret k \"K\" { in: t }\n}\n");
    assert!(codes(&m).contains(&Code::L205));
}

#[test]
fn secret_containment() {
    assert!(codes(&one("secret k \"K\"\n")).contains(&Code::L104));
    assert!(codes(&one("group g \"G\" {\n  secret k \"K\"\n}\n")).contains(&Code::L104));
    assert!(codes(&one(
        "system s \"S\" {\n  secret k \"K\" {\n    secret j \"J\"\n  }\n}\n"
    ))
    .contains(&Code::L104));
    let m = one("system s \"S\" {\n  component c \"C\" {\n    secret k \"K\"\n  }\n}\n");
    assert!(!codes(&m).contains(&Code::L104));
}

#[test]
fn secret_rotate_is_a_duration() {
    let m = one("system s \"S\" {\n  secret k \"K\" { rotate: often }\n}\n");
    let d = m.diagnostics.iter().find(|d| d.code == Code::L111).unwrap();
    assert!(d.message.contains("rotate"), "{}", d.message);
    for ok in ["90d", "12h", "4w", "6m", "1y"] {
        let m = one(&format!(
            "system s \"S\" {{\n  secret k \"K\" {{ rotate: {ok} }}\n}}\n"
        ));
        assert!(!codes(&m).contains(&Code::L111), "{ok}");
    }
    // Secret keys stay secret-only.
    let m = one("system s \"S\" { env: X }\n");
    assert!(codes(&m).contains(&Code::L110));
}

#[test]
fn strict_requires_in_and_create() {
    let src = "system s \"S\" {\n  secret k \"K\" { env: K }\n}\nsystem t \"T\"\ns -> t\n";
    let m = one(src);
    let d = m.diagnostics.iter().find(|d| d.code == Code::L307).unwrap();
    assert_eq!(d.severity, Severity::Info);
    assert!(d.message.contains("`in`") && d.message.contains("`create`"));
    assert_eq!(
        report(&m, true)
            .diagnostics
            .iter()
            .find(|d| d.code == Code::L307)
            .unwrap()
            .severity,
        Severity::Error
    );
    let m = one(&format!("landscape {{ strict: true }}\n{src}"));
    let d = m.diagnostics.iter().find(|d| d.code == Code::L307).unwrap();
    assert_eq!(d.severity, Severity::Error);
    // Complete secrets pass strict mode.
    let m = one(&format!(
        "landscape {{ strict: true }}\n{}",
        BASE.replace(
            "{ in: vault, env: DB_PASSWORD }",
            "{ in: vault, env: DB_PASSWORD, create: \"pg role\" }"
        )
    ));
    assert!(!codes(&m).contains(&Code::L307), "{:?}", m.diagnostics);
}

#[test]
fn duplicate_env_in_one_system_warns() {
    let m = one(
        "system s \"S\" {\n  secret a \"A\" { env: KEY }\n  component c \"C\" {\n    secret b \"B\" { env: KEY }\n  }\n}\n",
    );
    let d = m.diagnostics.iter().find(|d| d.code == Code::L308).unwrap();
    assert_eq!(d.severity, Severity::Warning);
    assert_eq!(d.line, 4);
    // The same name in two systems is two processes' environments: fine.
    let m = one("system s \"S\" {\n  secret a \"A\" { env: KEY }\n}\nsystem t \"T\" {\n  secret b \"B\" { env: KEY }\n}\n");
    assert!(!codes(&m).contains(&Code::L308));
}

const LEAKS: [&str; 10] = [
    "sk_live_FAKEFAKE",
    "sk_test_FAKEFAKE",
    "ghp_FAKEFAKEFAKEFAKEFAKE",
    "gho_FAKEFAKEFAKEFAKEFAKE",
    "github_pat_FAKEFAKEFAKEFAKEFAKE",
    // Intentionally fake placeholder for the L306 detector test; not a credential.
    "xoxb-FAKE-PLACEHOLDER",
    // Intentionally fake placeholder for the L306 detector test; not a credential.
    "AKIAFAKEFAKEFAKEFAKE",
    "\"-----BEGIN FAKE KEY-----\"",
    "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
    "q8Zt3Vw9Lr2Kp7Xy4Bn6Mj1Hc5Gd0Fs8Ea",
];

#[test]
fn credential_values_are_errors_that_never_echo_the_value() {
    for leak in LEAKS {
        let raw = leak.trim_matches('"');
        for src in [
            format!("system s \"S\" {{ desc: {leak} }}\n"),
            format!("system s \"S\" {{\n  secret k \"K\" {{ path: {leak} }}\n}}\n"),
            format!("system s \"S\" {{ meta {{ token: {leak} }} }}\n"),
            format!("team t \"T\" {{ contact: {leak} }}\n"),
            format!("system a \"A\"\nsystem b \"B\"\na -> b {{ desc: {leak} }}\n"),
        ] {
            let m = one(&src);
            let d = m
                .diagnostics
                .iter()
                .find(|d| d.code == Code::L306)
                .unwrap_or_else(|| panic!("no L306 for {src}"));
            assert_eq!(d.severity, Severity::Error);
            assert!(d.fix.is_none());
            // Neither the diagnostic nor the model holds the value.
            let json = m.to_json();
            assert!(!json.contains(raw), "{json}");
            assert!(!json.contains(&raw[..10.min(raw.len())]), "{json}");
        }
    }
}

/// The detector reads decoded strings: an escape before or inside a key hides nothing.
#[test]
fn escaped_credentials_are_l306_and_never_in_the_model() {
    // Intentionally fake placeholders for the L306 detector test; not credentials.
    for v in [
        r#""a\nsk_live_FAKEFAKEZZ""#,
        r#""a\tsk_live_FAKEFAKEZZ""#,
        r#""a\"sk_live_FAKEFAKEZZ""#,
        r#""a\\sk_live_FAKEFAKEZZ""#,
        r#""sk_live_FA\KEFAKEZZ""#,
        r#"'a\nsk_live_FAKEFAKEZZ'"#,
    ] {
        for src in [
            format!("system pay {v} {{}}\n"),
            format!("system s \"S\" {{ desc: {v} }}\n"),
        ] {
            let m = one(&src);
            let d = m.diagnostics.iter().find(|d| d.code == Code::L306);
            let d = d.unwrap_or_else(|| panic!("no L306 for {src}"));
            assert_eq!((d.line, d.file.as_str()), (1, "main.land"));
            let json = m.to_json();
            assert!(!json.contains("FAKEFAKE"), "{json}");
        }
    }
}

#[test]
fn ordinary_values_are_not_credentials() {
    for v in [
        "https://github.com/acme/shop/commit/9fceb02d0ae598e95dc970b74767f19372d61af8",
        "secret/data/billing/stripe",
        "9fceb02d0ae598e95dc970b74767f19372d61af8",
        "123e4567-e89b-12d3-a456-426614174000",
        "very-long-feature-name-for-the-checkout-flow-v2",
        "STRIPE_API_KEY",
        "\"Stripe dashboard > Developers > API keys, restricted key\"",
        "sk_live_",
        "\"use a sk_test_ key locally\"",
    ] {
        let m = one(&format!("system s \"S\" {{ desc: {v} }}\n"));
        assert!(!codes(&m).contains(&Code::L306), "{v}");
    }
}

#[test]
fn describe_and_summary_show_secrets() {
    let m = one(BASE);
    let a = describe(&m, "billing.stripe-key").unwrap();
    let text: Vec<&str> = a.lines.iter().map(|l| l.text.as_str()).collect();
    assert!(text.contains(&"  in: vault"), "{text:?}");
    assert!(text.contains(&"  env: STRIPE_API_KEY"), "{text:?}");
    assert!(text.contains(&"  rotate: 90d"), "{text:?}");
    let a = describe(&m, "billing").unwrap();
    assert!(a
        .lines
        .iter()
        .any(|l| l.text.starts_with("secret billing.stripe-key")));
    let s = summary(&m, 1);
    assert!(s.head.contains("2 secrets"), "{}", s.head);
    assert_eq!(s.json["counts"]["kinds"]["secret"], 2);
}

#[test]
fn secrets_query_groups_by_system() {
    let m = one(&format!(
        "{BASE}system shop \"Shop\" {{\n  secret k \"K\" {{ env: K }}\n}}\nshop -> billing\n"
    ));
    let a = secrets(&m, None).unwrap();
    let text: Vec<String> = a.lines.iter().map(|l| l.text.clone()).collect();
    assert_eq!(text[0], "# system billing \"Billing\"");
    assert!(text[1].starts_with("secret billing.api.db-pass \"DB password\" { "));
    assert!(text.iter().any(|t| t == "# system shop \"Shop\""));
    let stripe = a.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == "billing.stripe-key")
        .unwrap();
    assert_eq!(stripe["system"], "billing");
    assert_eq!(stripe["env"], "STRIPE_API_KEY");
    assert_eq!(stripe["in"], "vault");
    assert_eq!(stripe["usedBy"], serde_json::json!(["billing.api"]));
    let k = a.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == "shop.k")
        .unwrap();
    assert_eq!(k["missing"], serde_json::json!(["in", "create"]));
    // A selector narrows to a system.
    let a = secrets(&m, Some("shop")).unwrap();
    let ids: Vec<&serde_json::Value> = a.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i.get("id"))
        .collect();
    assert_eq!(ids, ["shop.k"]);
    assert!(secrets(&m, Some("nope")).is_err());
}

#[test]
fn env_format_has_empty_values_and_comments() {
    let m = one(BASE);
    let env = secrets_env(&m, None).unwrap();
    assert!(env.lines().any(|l| l == "STRIPE_API_KEY="));
    assert!(env.lines().any(|l| l == "DB_PASSWORD="));
    assert!(env.lines().any(|l| l.starts_with("# Stripe API key")));
    assert!(env
        .lines()
        .filter(|l| !l.is_empty())
        .all(|l| l.starts_with('#') || l.ends_with('=')));
}

/// Every string position of the language, `{K}` standing for the credential.
const POSITIONS: [&str; 18] = [
    "landscape \"{K}\"\nsystem s \"S\"\n",
    "system s \"{K}\"\n",
    "actor a \"{K}\"\n",
    "group g \"{K}\" {\n  system s \"S\"\n}\n",
    "system s \"S\" {\n  component c \"{K}\"\n  store d \"{K}\"\n  queue q \"{K}\"\n}\n",
    "system s \"S\" {\n  secret k \"{K}\"\n  feature f \"{K}\"\n}\n",
    "team t \"{K}\"\nsystem s \"S\" { owner: t }\n",
    "team t \"T\" { contact: \"{K}\" }\n",
    "system a \"A\"\nsystem b \"B\"\na -> b: {K}\n",
    "system a \"A\"\nsystem b \"B\"\na -> b: \"pay {K} now\"\n",
    "system a \"A\"\nprocess p \"{K}\" {\n  step S1 -> a: {K}\n}\n",
    "system a \"A\"\nview v \"{K}\" { include: [a] }\n",
    "system s {K}\n",
    "system {K} \"S\"\n",
    "system s \"S\" { {K}: x }\n",
    "system s \"S\" { status: {K} }\n",
    "system a \"A\"\na -> {K}\n",
    "# note {K}\nsystem s \"S\"\n",
];

#[test]
fn a_credential_in_any_position_is_l306_and_never_echoed() {
    // Intentionally fake placeholders; not credentials.
    for k in [
        "sk_live_FAKEFAKE",
        "FAKEq8Zt3Vw9Lr2Kp/7Xy4Bn6Mj1Hc5G+d0Fs8EaTu3QFAKE",
    ] {
        for pos in POSITIONS {
            let src = pos.replace("{K}", k);
            let m = one(&src);
            assert!(codes(&m).contains(&Code::L306), "no L306 for {src}");
            let r = report(&m, true);
            let mut out = m.to_json();
            out.push_str(&serde_json::to_string(&r).unwrap());
            for d in &m.diagnostics {
                out.push_str(&format!("{} {:?} {:?}", d.message, d.hint, d.fix));
            }
            out.push_str(&summary(&m, 9).json.to_string());
            for id in m.elements.keys().chain(m.processes.keys()) {
                if let Ok(a) = describe(&m, id) {
                    out.push_str(&a.json.to_string());
                }
            }
            for bit in [k, &k[..12]] {
                assert!(!out.contains(bit), "{src}\n{out}");
            }
        }
    }
}

#[test]
fn diagnostics_redact_whatever_they_quote() {
    let d = landkit_core::Diagnostic::new(
        Code::L001,
        "a.land",
        (1, 1),
        (1, 2),
        "unexpected token: sk_live_FAKEFAKE",
    )
    .with_hint("did you mean sk_live_FAKEFAKE?")
    .with_fix("sk_live_FAKEFAKE");
    let all = format!("{} {:?} {:?}", d.message, d.hint, d.fix);
    assert!(!all.contains("sk_live_FAKEFAKE"), "{all}");
}
