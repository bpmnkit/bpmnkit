//! `bpmnkit compile`: files written, handlers kept, `--check` drift, diagnostics.

use assert_cmd::Command;
use std::fs;
use std::path::Path;

const OK: &str = r#"<?xml version="1.0"?>
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" id="D" targetNamespace="x">
  <bpmn:process id="p" isExecutable="true">
    <bpmn:startEvent id="s"/>
    <bpmn:serviceTask id="a"><bpmn:extensionElements><zeebe:taskDefinition type="work"/></bpmn:extensionElements></bpmn:serviceTask>
    <bpmn:endEvent id="e"/>
    <bpmn:sequenceFlow id="f1" sourceRef="s" targetRef="a"/>
    <bpmn:sequenceFlow id="f2" sourceRef="a" targetRef="e"/>
  </bpmn:process>
</bpmn:definitions>"#;

fn compile(dir: &Path, bpmn: &str) -> Command {
    let mut c = Command::cargo_bin("bpmnkit").unwrap();
    c.env("BPMNKIT_NO_LEGACY", "1")
        .arg("compile")
        .arg(dir.join(bpmn))
        .arg("--out")
        .arg(dir.join("out"));
    c
}

#[test]
fn writes_files_and_keeps_handlers() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("p.bpmn"), OK).unwrap();
    compile(d.path(), "p.bpmn").assert().success();
    for f in [
        "Cargo.toml",
        "src/main.rs",
        "src/process.rs",
        "src/handlers.rs",
    ] {
        assert!(d.path().join("out").join(f).exists(), "{f}");
    }
    let h = d.path().join("out/src/handlers.rs");
    fs::write(&h, "// mine\n").unwrap();
    compile(d.path(), "p.bpmn").assert().success();
    assert_eq!(fs::read_to_string(&h).unwrap(), "// mine\n");
}

#[test]
fn check_reports_drift() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("p.bpmn"), OK).unwrap();
    compile(d.path(), "p.bpmn").assert().success();
    compile(d.path(), "p.bpmn").arg("--check").assert().code(0);
    fs::write(d.path().join("out/src/process.rs"), "// edited\n").unwrap();
    let out = compile(d.path(), "p.bpmn").arg("--check").assert().code(1);
    let err = String::from_utf8_lossy(&out.get_output().stderr).into_owned();
    assert!(err.contains("changed: src/process.rs"), "{err}");
    // --check writes nothing.
    assert_eq!(
        fs::read_to_string(d.path().join("out/src/process.rs")).unwrap(),
        "// edited\n"
    );
}

#[test]
fn unsupported_element_exits_2_with_diagnostics() {
    let d = tempfile::tempdir().unwrap();
    let bad = OK.replace(
        "<bpmn:endEvent id=\"e\"/>",
        "<bpmn:endEvent id=\"e\"><bpmn:compensateEventDefinition/></bpmn:endEvent>",
    );
    fs::write(d.path().join("bad.bpmn"), bad).unwrap();
    let out = compile(d.path(), "bad.bpmn").assert().code(2);
    let err = String::from_utf8_lossy(&out.get_output().stderr).into_owned();
    assert!(err.contains("e: unsupported:"), "{err}");
    assert!(!d.path().join("out").exists());
}

#[test]
fn relative_rt_path_is_written_absolute() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("p.bpmn"), OK).unwrap();
    fs::create_dir(d.path().join("crates")).unwrap();
    compile(d.path(), "p.bpmn")
        .current_dir(d.path())
        .args(["--rt-path", "crates"])
        .assert()
        .success();
    let toml = fs::read_to_string(d.path().join("out/Cargo.toml")).unwrap();
    let abs = fs::canonicalize(d.path().join("crates")).unwrap();
    assert!(toml.contains(abs.to_str().unwrap()), "{toml}");
}

#[test]
fn http_flag_emits_serve() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("p.bpmn"), OK).unwrap();
    compile(d.path(), "p.bpmn").arg("--http").assert().success();
    let toml = fs::read_to_string(d.path().join("out/Cargo.toml")).unwrap();
    assert!(toml.contains("features = [\"http\"]"), "{toml}");
    let main = fs::read_to_string(d.path().join("out/src/main.rs")).unwrap();
    assert!(main.contains("\"serve\""), "{main}");
}
