//! CLI tests on temp copies of the `detailed` fixture (plan S10).

use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;
use tempfile::TempDir;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../landkit-core/tests/fixtures")
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            fs::copy(e.path(), t).unwrap();
        }
    }
}

fn detailed() -> TempDir {
    let d = TempDir::new().unwrap();
    copy_dir(&fixtures().join("detailed"), d.path());
    d
}

fn lk(dir: &Path) -> Command {
    let mut c = Command::cargo_bin("landkit").unwrap();
    c.arg("--root").arg(dir);
    c
}

fn run(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let o = lk(dir).args(args).output().unwrap();
    (
        o.status.code().unwrap(),
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
    )
}

fn json(dir: &Path, args: &[&str]) -> Value {
    let mut a = vec!["--json"];
    a.extend_from_slice(args);
    serde_json::from_str(&run(dir, &a).1).unwrap()
}

#[test]
fn check_exit_codes() {
    let d = detailed();
    let (c, out, _) = run(d.path(), &["check"]);
    assert_eq!(c, 0);
    assert!(out.starts_with("# ok"));
    let v = json(d.path(), &["check"]);
    assert_eq!(v["ok"], true);
    assert_eq!(v["counts"]["error"], 0);

    // An error: a relation to an unknown element.
    let main = d.path().join("main.land");
    let mut t = fs::read_to_string(&main).unwrap();
    t.push_str("\nshop -> nowhere.x\n");
    fs::write(&main, t).unwrap();
    let (c, out, err) = run(d.path(), &["--json", "check"]);
    assert_eq!(c, 1);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["ok"], false);
    assert!(v["diagnostics"][0]["code"]
        .as_str()
        .unwrap()
        .starts_with('L'));
    assert!(err.contains("main.land:"));
}

#[test]
fn check_strict_fails_on_warnings() {
    let d = TempDir::new().unwrap();
    fs::write(d.path().join("a.land"), "A -> B\n").unwrap();
    assert_eq!(run(d.path(), &["check"]).0, 0);
    // L101 (implicit element) becomes an error in strict mode.
    assert_eq!(run(d.path(), &["check", "--strict"]).0, 1);
}

#[test]
fn no_land_file_exits_2_with_hint() {
    let d = TempDir::new().unwrap();
    let (c, _, err) = run(d.path(), &["check"]);
    assert_eq!(c, 2);
    assert!(err.contains("landkit init"));
    let (c, out, _) = run(d.path(), &["--json", "summary"]);
    assert_eq!(c, 2);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["error"]["kind"], "no-land-files");
}

#[test]
fn loader_skips_hidden_node_modules_target() {
    let d = detailed();
    for dir in ["node_modules", "target", ".hidden"] {
        fs::create_dir_all(d.path().join(dir)).unwrap();
        fs::write(d.path().join(dir).join("bad.land"), "system !!! {\n").unwrap();
    }
    assert_eq!(run(d.path(), &["check"]).0, 0);
}

#[test]
fn fmt_check_and_write() {
    let d = detailed();
    assert_eq!(run(d.path(), &["fmt", "--check"]).0, 0);
    let main = d.path().join("main.land");
    let t = fs::read_to_string(&main)
        .unwrap()
        .replace("    api -> db", "        api -> db");
    fs::write(&main, &t).unwrap();
    let (c, out, _) = run(d.path(), &["fmt", "--check"]);
    assert_eq!(c, 1);
    assert_eq!(out, "main.land\n");
    assert_eq!(fs::read_to_string(&main).unwrap(), t);
    assert_eq!(run(d.path(), &["fmt"]).0, 0);
    assert_eq!(run(d.path(), &["fmt", "--check"]).0, 0);
    let v = json(d.path(), &["fmt", "--check"]);
    assert_eq!(v["changed"].as_array().unwrap().len(), 0);
}

#[test]
fn read_commands() {
    let d = detailed();
    let p = d.path();
    assert!(run(p, &["summary"]).1.starts_with("# summary"));
    assert!(run(p, &["describe", "commerce.shop.api"]).1.contains("api"));
    assert!(run(p, &["find", "kind=component"])
        .1
        .contains("commerce.shop.api"));
    let deps = run(p, &["deps", "commerce.shop.api", "--out"]).1;
    assert!(deps.contains("-> commerce.shop.db"));
    assert!(run(p, &["impact", "psp"])
        .1
        .contains("commerce.billing -> psp"));
    assert!(run(p, &["path", "commerce.billing", "psp"]).0 == 0);
    assert!(run(p, &["process", "order-to-cash"])
        .1
        .contains("Task_Ship"));
    for cmd in [
        vec!["summary"],
        vec!["describe", "psp"],
        vec!["find", "psp"],
        vec!["deps", "psp", "--in"],
        vec!["impact", "psp"],
        vec!["process", "order-to-cash"],
    ] {
        let v = json(p, &cmd);
        assert!(v["head"].is_string(), "{cmd:?}: {v}");
        assert!(v["items"].is_array(), "{cmd:?}");
    }
}

#[test]
fn max_tokens_truncates_and_after_continues() {
    let d = detailed();
    let p = d.path();
    let (_, out, _) = run(p, &["--max-tokens", "30", "summary", "--depth", "2"]);
    assert!(out.contains("truncated"), "{out}");
    let key = out.split("--after ").nth(1).unwrap().trim();
    let (_, next, _) = run(
        p,
        &[
            "--max-tokens",
            "30",
            "summary",
            "--depth",
            "2",
            "--after",
            key,
        ],
    );
    assert!(!next.contains(out.lines().nth(1).unwrap()));
}

#[test]
fn unknown_id_json_error() {
    let d = detailed();
    let (c, out, err) = run(d.path(), &["--json", "describe", "commerce.shop.apii"]);
    assert_eq!(c, 2);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["error"]["kind"], "unknown");
    assert_eq!(v["error"]["suggest"], "commerce.shop.api");
    assert!(err.contains("unknown id"));
}

#[test]
fn write_commands_change_files_and_dry_run_does_not() {
    let d = detailed();
    let p = d.path();
    let before = fs::read_to_string(p.join("main.land")).unwrap();
    let (c, out, _) = run(
        p,
        &[
            "add",
            "component",
            "commerce.shop.cart",
            "Cart",
            "tech=Rust",
            "tags=[a,b]",
            "--dry-run",
        ],
    );
    assert_eq!(c, 0);
    assert!(out.contains("+    component cart"));
    assert_eq!(fs::read_to_string(p.join("main.land")).unwrap(), before);

    let v = json(
        p,
        &[
            "add",
            "component",
            "commerce.shop.cart",
            "Cart",
            "tech=Rust",
        ],
    );
    assert_eq!(v["ok"], true);
    assert_eq!(v["changed"], true);
    let after = fs::read_to_string(p.join("main.land")).unwrap();
    assert!(after.contains("component cart \"Cart\""));
    // Idempotent: second run changes nothing.
    assert_eq!(
        json(
            p,
            &[
                "add",
                "component",
                "commerce.shop.cart",
                "Cart",
                "tech=Rust"
            ]
        )["changed"],
        false
    );

    assert_eq!(
        run(
            p,
            &[
                "connect",
                "commerce.shop.cart",
                "commerce.shop.api",
                "--label",
                "reads"
            ]
        )
        .0,
        0
    );
    assert_eq!(run(p, &["set", "commerce.shop.cart", "tech=Go"]).0, 0);
    assert_eq!(run(p, &["unset", "commerce.shop.cart", "tech"]).0, 0);
    assert_eq!(
        run(
            p,
            &["disconnect", "commerce.shop.cart", "commerce.shop.api"]
        )
        .0,
        0
    );
    assert_eq!(
        run(p, &["rename", "commerce.shop.cart", "commerce.shop.basket"]).0,
        0
    );
    assert!(fs::read_to_string(p.join("main.land"))
        .unwrap()
        .contains("basket"));
    assert_eq!(run(p, &["remove", "commerce.shop.basket"]).0, 0);
    assert_eq!(fs::read_to_string(p.join("main.land")).unwrap(), before);
}

#[test]
fn referenced_remove_is_refused_with_json() {
    let d = detailed();
    let (c, out, _) = run(d.path(), &["--json", "remove", "psp"]);
    assert_eq!(c, 1);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["kind"], "referenced");
    assert!(v["error"]["by"].is_array());
}

#[test]
fn link_unlink_and_move() {
    let d = detailed();
    let p = d.path();
    assert_eq!(
        run(
            p,
            &[
                "link",
                "order-to-cash",
                "Task_Charge",
                "psp",
                "--note",
                "direct"
            ]
        )
        .0,
        0
    );
    assert!(fs::read_to_string(p.join("main.land"))
        .unwrap()
        .contains("Task_Charge"));
    assert_eq!(run(p, &["unlink", "order-to-cash", "Task_Charge"]).0, 0);
    assert_eq!(run(p, &["move", "wms", "-"]).0, 0);
}

#[test]
fn apply_from_stdin() {
    let d = detailed();
    let ops = concat!(
        r#"{"op":"add","kind":"component","id":"commerce.shop.cart","title":"Cart"}"#,
        "\n",
        r#"{"op":"connect","from":"commerce.shop.cart","to":"commerce.shop.api"}"#,
        "\n"
    );
    let o = lk(d.path())
        .args(["--json", "apply"])
        .write_stdin(ops)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["changed"], true);
    assert!(fs::read_to_string(d.path().join("main.land"))
        .unwrap()
        .contains("cart -> "));
    let o = lk(d.path())
        .arg("apply")
        .write_stdin("not json\n")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn views_and_layout() {
    let d = detailed();
    let v = json(d.path(), &["views"]);
    let ids: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"index") && ids.contains(&"payments-scope"));
    let (c, out, _) = run(d.path(), &["layout", "index", "--json"]);
    assert_eq!(c, 0);
    let l: Value = serde_json::from_str(&out).unwrap();
    assert!(!l["nodes"].as_array().unwrap().is_empty());
    assert!(!out.contains('.') || !out.contains("0.5"), "integers only");
    assert!(!regex_float(&out), "integers only: {out}");
    assert_eq!(run(d.path(), &["layout", "nope"]).0, 2);
}

fn regex_float(s: &str) -> bool {
    let b = s.as_bytes();
    b.windows(3)
        .any(|w| w[0].is_ascii_digit() && w[1] == b'.' && w[2].is_ascii_digit())
}

#[test]
fn export_json_equals_bound_fixture() {
    let d = detailed();
    let out = run(d.path(), &["export", "json"]).1;
    let want = fs::read_to_string(fixtures().join("detailed.bound.model.json")).unwrap();
    assert_eq!(out, want);
}

#[test]
fn export_svg_writes_one_file_per_view() {
    let d = detailed();
    let out = d.path().join("out");
    assert_eq!(
        run(d.path(), &["export", "svg", "-o", out.to_str().unwrap()]).0,
        0
    );
    let names: Vec<String> = fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    let views = json(d.path(), &["views"]);
    assert_eq!(names.len(), views.as_array().unwrap().len());
    assert!(names.contains(&"index.svg".to_string()));
    assert!(names.contains(&"process-order-to-cash.svg".to_string()));
    let svg = fs::read_to_string(out.join("index.svg")).unwrap();
    assert!(svg.contains("<svg") && svg.contains("xmlns"));
    // Deterministic.
    let again = run(d.path(), &["export", "svg", "--view", "index"]).1;
    assert_eq!(again, svg);
}

#[test]
fn export_mermaid() {
    let d = detailed();
    let out = run(d.path(), &["export", "mermaid"]).1;
    assert!(out.starts_with("flowchart"), "{out}");
}

#[test]
fn bpmn_links_refuses_files_outside_the_root() {
    let d = detailed();
    let outside = tempfile::TempDir::new().unwrap();
    let f = outside.path().join("x.bpmn");
    fs::write(&f, "<definitions/>").unwrap();
    let abs = f.to_str().unwrap();
    // Each rejected spelling: exit 2, nothing on stdout, and the message names that exact path.
    for bad in [abs, "../x.bpmn", "sub/../../x.bpmn"] {
        let (c, out, err) = run(d.path(), &["bpmn", "links", bad]);
        assert_eq!(c, 2, "{bad}: {err}");
        assert_eq!(out, "", "{bad}");
        assert_eq!(
            err.trim(),
            format!("error: `{bad}` must be a relative path inside the root"),
            "{bad}"
        );
    }
    let v = json(d.path(), &["bpmn", "links", "../x.bpmn"]);
    assert_eq!(v["error"]["kind"], "path", "{v}");
    assert_eq!(
        v["error"]["message"],
        "`../x.bpmn` must be a relative path inside the root"
    );
    // A symlink inside the root that leaves it is refused too, and the outside file is intact.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&f, d.path().join("link.bpmn")).unwrap();
        let (c, out, err) = run(d.path(), &["bpmn", "links", "link.bpmn"]);
        assert_eq!(c, 2, "{err}");
        assert_eq!(out, "");
    }
    assert_eq!(fs::read_to_string(&f).unwrap(), "<definitions/>");
}

#[test]
fn bpmn_links_and_scan() {
    let d = detailed();
    let (c, out, _) = run(d.path(), &["bpmn", "links", "processes/order-to-cash.bpmn"]);
    assert_eq!(c, 0);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["process"], "order-to-cash");
    assert!(v["tasks"].as_array().unwrap().len() >= 5);
    // Everything is declared: scan suggests nothing; remove the process block and it suggests one.
    assert_eq!(run(d.path(), &["bpmn", "scan"]).1.trim(), "");
    let main = d.path().join("main.land");
    let t = fs::read_to_string(&main).unwrap();
    let cut = t.find("process order-to-cash").unwrap();
    let end = t.find("view payments-scope").unwrap();
    fs::write(&main, format!("{}{}", &t[..cut], &t[end..])).unwrap();
    assert!(run(d.path(), &["bpmn", "scan"]).1.contains("process"));
}

#[test]
fn guide_is_short_and_its_examples_pass_check() {
    let g = run(Path::new("."), &["guide"]).1;
    assert!(g.len() / 4 <= 1200, "{} tokens", g.len() / 4);
    let mut n = 0;
    for part in g.split("```land\n").skip(1) {
        let code = part.split("```").next().unwrap();
        let d = TempDir::new().unwrap();
        fs::write(d.path().join("main.land"), code).unwrap();
        let (c, _, err) = run(d.path(), &["check"]);
        assert_eq!(c, 0, "{code}\n{err}");
        n += 1;
    }
    // Three language examples and the secrets one.
    assert_eq!(n, 4);
}

#[test]
fn schema_equals_schema_file() {
    let out = run(Path::new("."), &["schema"]).1;
    let want = fs::read_to_string(fixtures().join("../../schema/landkit.schema.json")).unwrap();
    assert_eq!(out, want);
}

#[test]
fn init_and_init_ai_are_idempotent() {
    let d = TempDir::new().unwrap();
    assert_eq!(run(d.path(), &["init"]).0, 0);
    let main = fs::read_to_string(d.path().join("main.land")).unwrap();
    assert!(main.contains("user -> example"));
    assert_eq!(run(d.path(), &["check"]).0, 0);
    assert_eq!(run(d.path(), &["init", "--ai"]).0, 0);
    let agents = fs::read_to_string(d.path().join("AGENTS.md")).unwrap();
    assert!(agents.contains("landkit guide"));
    assert_eq!(run(d.path(), &["init", "--ai"]).0, 0);
    assert_eq!(
        fs::read_to_string(d.path().join("AGENTS.md")).unwrap(),
        agents
    );
    assert_eq!(
        fs::read_to_string(d.path().join("main.land")).unwrap(),
        main
    );

    // CLAUDE.md is preferred over a new AGENTS.md.
    let e = TempDir::new().unwrap();
    fs::write(e.path().join("CLAUDE.md"), "# Rules\n").unwrap();
    run(e.path(), &["init", "--ai"]);
    assert!(fs::read_to_string(e.path().join("CLAUDE.md"))
        .unwrap()
        .contains("## landkit"));
    assert!(!e.path().join("AGENTS.md").exists());
}

#[test]
fn bpmnkit_land_bin_runs_the_same_commands() {
    let d = detailed();
    let o = Command::cargo_bin("bpmnkit-land")
        .unwrap()
        .arg("--root")
        .arg(d.path())
        .arg("check")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn empty_dir_end_to_end() {
    let d = TempDir::new().unwrap();
    let p = d.path();
    assert_eq!(run(p, &["init"]).0, 0);
    fs::write(p.join("main.land"), "").unwrap();
    for args in [
        vec!["add", "team", "ops", "Operations"],
        vec!["add", "system", "shop", "Web shop", "owner=ops"],
        vec!["add", "component", "shop.api", "API", "tech=Rust"],
        vec!["add", "system", "psp", "PSP", "external=true", "owner=ops"],
        vec!["connect", "shop.api", "psp", "--label", "charge"],
        vec!["set", "shop.api", "status=live"],
    ] {
        let (c, _, err) = run(p, &args);
        assert_eq!(c, 0, "{args:?}: {err}");
    }
    assert_eq!(run(p, &["check"]).0, 0);
    let out = p.join("svg");
    assert_eq!(run(p, &["export", "svg", "-o", out.to_str().unwrap()]).0, 0);
    assert!(out.join("index.svg").exists());
}

#[test]
fn every_subcommand_has_help_text() {
    use clap::CommandFactory;
    fn walk(c: &clap::Command, path: &str, bad: &mut Vec<String>) {
        for s in c.get_subcommands().filter(|s| s.get_name() != "help") {
            let p = format!("{path} {}", s.get_name());
            if s.get_about()
                .is_none_or(|a| a.to_string().trim().is_empty())
            {
                bad.push(p.clone());
            }
            walk(s, &p, bad);
        }
    }
    let mut bad = vec![];
    walk(&landkit::cli::Cli::command(), "landkit", &mut bad);
    assert!(bad.is_empty(), "no help: {bad:?}");
}

#[test]
fn write_file_outside_root_is_rejected() {
    let d = detailed();
    let outer = TempDir::new().unwrap();
    let target = outer.path().join("evil.land");
    for file in [
        target.to_str().unwrap().to_string(),
        "../evil.land".to_string(),
        "a/../../evil.land".to_string(),
        "ok.txt".to_string(),
    ] {
        let (c, _, err) = run(
            d.path(),
            &[
                "add", "system", "evil", "Evil", "owner=x", "--file", &file, "--json",
            ],
        );
        assert_eq!(c, 2, "{file}: {err}");
        assert!(err.contains("must be"), "{file}: {err}");
    }
    assert!(!target.exists());
    assert!(!d.path().parent().unwrap().join("evil.land").exists());
}

#[cfg(unix)]
#[test]
fn write_through_symlink_out_of_root_is_rejected() {
    let d = detailed();
    let outer = TempDir::new().unwrap();
    std::os::unix::fs::symlink(outer.path(), d.path().join("link")).unwrap();
    let (c, _, _) = run(
        d.path(),
        &[
            "add",
            "system",
            "evil",
            "Evil",
            "owner=x",
            "--file",
            "link/x.land",
        ],
    );
    assert_eq!(c, 2);
    assert!(!outer.path().join("x.land").exists());
}

#[cfg(unix)]
#[test]
fn fmt_refuses_a_symlink_that_leaves_the_root() {
    let d = TempDir::new().unwrap();
    let out = TempDir::new().unwrap();
    let target = out.path().join("x.land");
    let messy = "system  a \"A\"\nsystem b \"B\"\na -> b\n";
    fs::write(&target, messy).unwrap();
    std::os::unix::fs::symlink(&target, d.path().join("main.land")).unwrap();
    let (c, _, _) = run(d.path(), &["fmt"]);
    assert_eq!(c, 2);
    assert_eq!(fs::read_to_string(&target).unwrap(), messy);
}

#[test]
fn init_ai_does_not_truncate_an_unreadable_agents_file() {
    let d = TempDir::new().unwrap();
    assert_eq!(run(d.path(), &["init"]).0, 0);
    let p = d.path().join("AGENTS.md");
    fs::write(&p, [0xff, 0xfe, 0x00, 0x41]).unwrap();
    assert_eq!(run(d.path(), &["init", "--ai"]).0, 2);
    assert_eq!(fs::read(&p).unwrap(), [0xff, 0xfe, 0x00, 0x41]);
}

#[test]
fn apply_refuses_injecting_prop_keys() {
    let d = detailed();
    let before = fs::read_to_string(d.path().join("main.land")).unwrap();
    let ops = "{\"op\":\"set\",\"id\":\"psp\",\"props\":{\"a: b\":\"v\"}}\n";
    let o = lk(d.path()).arg("apply").write_stdin(ops).output().unwrap();
    assert_ne!(o.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&o.stderr).contains("property key"));
    assert_eq!(
        fs::read_to_string(d.path().join("main.land")).unwrap(),
        before
    );
}

/// The §5 example in the design doc is real output (plan S4: `impact psp` equals it).
#[test]
fn design_doc_impact_example_is_the_real_output() {
    let doc = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../doc/landkit/02-design.md"),
    )
    .unwrap();
    let head = "$ landkit impact psp --max-tokens 300\n";
    let rest = &doc[doc.find(head).expect("example in doc") + head.len()..];
    let want = &rest[..rest.find("```").unwrap()];
    let d = detailed();
    assert_eq!(
        run(d.path(), &["impact", "psp", "--max-tokens", "300"]).1,
        want
    );
}

#[test]
fn closed_stdout_pipe_is_not_a_panic() {
    let d = detailed();
    for args in [vec!["guide"], vec!["summary"], vec!["--json", "summary"]] {
        let mut c = std::process::Command::new(assert_cmd::cargo::cargo_bin("landkit"))
            .current_dir(d.path())
            .args(&args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // The reader goes away before the child writes (`landkit … | head -c0`).
        drop(c.stdout.take());
        let o = c.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(!err.contains("panicked"), "{args:?}: {err}");
        assert_eq!(o.status.code(), Some(0), "{args:?}: {err}");
    }
}

#[test]
fn fmt_rejects_a_file_argument_that_matches_nothing() {
    let d = detailed();
    for check in [true, false] {
        let mut args = vec!["fmt"];
        if check {
            args.push("--check");
        }
        args.push("typo.land");
        let (c, _, err) = run(d.path(), &args);
        assert_eq!(c, 2, "{args:?}: {err}");
        assert!(err.contains("typo.land"), "{err}");
    }
    // A real file (with or without `./`) still works.
    let first = json(d.path(), &["fmt", "--check"]);
    assert!(first["changed"].is_array());
    let (c, _, err) = run(d.path(), &["fmt", "--check", "./main.land"]);
    assert!(c <= 1, "{err}");
}

#[test]
fn fresh_init_is_clean_under_check() {
    let d = TempDir::new().unwrap();
    assert_eq!(run(d.path(), &["init"]).0, 0);
    let v = json(d.path(), &["check"]);
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["counts"]["error"], 0, "{v}");
    assert_eq!(v["counts"]["warning"], 0, "{v}");
    assert_eq!(v["counts"]["info"], 0, "{v}");
}

#[test]
fn add_title_containing_equals_is_a_title_not_a_prop() {
    let d = TempDir::new().unwrap();
    fs::write(d.path().join("main.land"), "").unwrap();
    let (c, _, err) = run(d.path(), &["add", "system", "s1", "Rate = high"]);
    assert_eq!(c, 0, "{err}");
    let (c, _, err) = run(
        d.path(),
        &["add", "system", "s2", "Cost = low", "external=true"],
    );
    assert_eq!(c, 0, "{err}");
    let text = fs::read_to_string(d.path().join("main.land")).unwrap();
    assert!(text.contains("system s1 \"Rate = high\""), "{text}");
    assert!(text.contains("system s2 \"Cost = low\""), "{text}");
    assert!(text.contains("external"), "{text}");
}

#[test]
fn secrets_checklist_text_json_and_env() {
    let d = detailed();
    let (code, out, _) = run(d.path(), &["secrets"]);
    assert_eq!(code, 0);
    assert!(
        out.starts_with("# secrets: 2 secrets in 2 systems"),
        "{out}"
    );
    assert!(out.contains("# system commerce.shop \"Web shop\""), "{out}");
    assert!(out.contains("secret commerce.billing.stripe-key \"Stripe API key\" { in: vault,"));
    assert!(out.contains("bpmn order-to-cash/Task_Charge"), "{out}");
    let v = json(d.path(), &["secrets", "commerce.billing"]);
    let items: Vec<&Value> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i.get("id").is_some())
        .collect();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["env"], "STRIPE_API_KEY");
    assert_eq!(
        items[0]["usedBy"],
        serde_json::json!(["commerce.billing.charge"])
    );
    assert_eq!(items[0]["bpmn"][0]["step"], "Task_Charge");
    let v2 = json(d.path(), &["secrets", "--format", "json"]);
    assert_eq!(v2["head"], "secrets: 2 secrets in 2 systems");
    let (code, env, _) = run(d.path(), &["secrets", "--format", "env"]);
    assert_eq!(code, 0);
    assert!(
        env.contains("\nSTRIPE_API_KEY=\n") && env.contains("\nDATABASE_URL=\n"),
        "{env}"
    );
    let (code, _, err) = run(d.path(), &["secrets", "nope"]);
    assert_eq!(code, 2, "{err}");
}

#[test]
fn credential_in_a_value_is_reported_without_the_value() {
    let d = TempDir::new().unwrap();
    fs::write(
        d.path().join("main.land"),
        "system a \"A\" { desc: ghp_FAKEFAKEFAKEFAKEFAKE }\n",
    )
    .unwrap();
    let (code, out, err) = run(d.path(), &["--json", "check"]);
    assert_eq!(code, 1);
    assert!(out.contains("L306") && !out.contains("FAKEFAKE") && !err.contains("FAKEFAKE"));
    let (_, out, _) = run(d.path(), &["export", "json"]);
    assert!(!out.contains("FAKEFAKE"));
}

#[test]
fn secrets_json_and_env_honour_the_budget_and_cursor() {
    let d = detailed();
    let all = json(d.path(), &["secrets", "--format", "json"]);
    let n = all["items"].as_array().unwrap().len();
    assert!(n > 2, "{all}");
    assert!(all.get("truncated").is_none(), "{all}");
    let v = json(
        d.path(),
        &["--max-tokens", "1", "secrets", "--format", "json"],
    );
    assert_eq!(v["items"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!(v["truncated"]["more"], n - 1, "{v}");
    let key = v["truncated"]["after"].as_str().unwrap().to_string();
    let rest = json(d.path(), &["secrets", "--format", "json", "--after", &key]);
    assert_eq!(rest["items"].as_array().unwrap().len(), n - 1, "{rest}");

    let (code, env, _) = run(
        d.path(),
        &["--max-tokens", "1", "secrets", "--format", "env"],
    );
    assert_eq!(code, 0);
    assert_eq!(env.matches("=\n").count(), 1, "{env}");
    let next = env
        .lines()
        .find_map(|l| l.strip_prefix("# truncated: 1 more; next: "))
        .unwrap_or_else(|| panic!("{env}"));
    let after = next.rsplit(' ').next().unwrap();
    let (_, env2, _) = run(d.path(), &["secrets", "--format", "env", "--after", after]);
    assert_eq!(env2.matches("=\n").count(), 1, "{env2}");
    assert!(!env2.contains("truncated"), "{env2}");
    // `--json` with `env` is the env text in JSON, not the land answer.
    let v = json(d.path(), &["secrets", "--format", "env"]);
    assert!(
        v["env"].as_str().unwrap().contains("STRIPE_API_KEY="),
        "{v}"
    );
}
