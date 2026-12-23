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
fn the_bpmn_source_is_embedded_as_a_resource() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("p.bpmn"), OK).unwrap();
    compile(d.path(), "p.bpmn").assert().success();
    assert_eq!(
        fs::read_to_string(d.path().join("out/resources/process.bpmn")).unwrap(),
        OK
    );
    let p = fs::read_to_string(d.path().join("out/src/process.rs")).unwrap();
    assert!(p.contains("fn bpmn_xml"), "{p}");
    let t = fs::read_to_string(d.path().join("out/Cargo.toml")).unwrap();
    assert!(t.contains("[profile.cloud]"), "{t}");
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

#[cfg(unix)]
mod build {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in for cargo: logs its arguments and target dir, and leaves a runnable binary.
    fn fake_cargo(dir: &Path) -> std::path::PathBuf {
        let p = dir.join("fake-cargo");
        fs::write(
            &p,
            r#"#!/bin/sh
echo "$@ | $CARGO_TARGET_DIR" >> "$(dirname "$0")/cargo.log"
sub=debug; prev=; t=
for a in "$@"; do
  [ "$prev" = --profile ] && { sub=$a; [ "$a" = dev ] && sub=debug; }
  [ "$prev" = --target ] && t=$a/
  prev=$a
done
sub=$t$sub
mkdir -p "$CARGO_TARGET_DIR/$sub"
printf '#!/bin/sh\necho ran "$@"\n' > "$CARGO_TARGET_DIR/$sub/p"
chmod +x "$CARGO_TARGET_DIR/$sub/p"
"#,
        )
        .unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    fn cmd(d: &Path) -> Command {
        let mut c = Command::cargo_bin("bpmnkit").unwrap();
        c.env("BPMNKIT_NO_LEGACY", "1")
            .env("CARGO", fake_cargo(d))
            .env("BPMNKIT_HOME", d.join("home"))
            .env_remove("CARGO_TARGET_DIR")
            .current_dir(d)
            .arg("compile")
            .arg("p.bpmn");
        c
    }

    #[test]
    fn default_out_is_the_process_id() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("p.bpmn"), OK).unwrap();
        cmd(d.path()).assert().success();
        assert!(d.path().join("p/Cargo.toml").exists());
        assert!(d.path().join("p/Cargo.lock").exists());
        assert!(
            !d.path().join("cargo.log").exists(),
            "plain compile must not build"
        );
    }

    #[test]
    fn build_uses_the_shared_target_dir_and_flags() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("p.bpmn"), OK).unwrap();
        let out = cmd(d.path())
            .args(["--release", "--target", "x86_64-unknown-linux-musl"])
            .assert()
            .success();
        let stdout = String::from_utf8_lossy(&out.get_output().stdout).into_owned();
        let target = d.path().join("home/target");
        let log = fs::read_to_string(d.path().join("cargo.log")).unwrap();
        assert!(log.starts_with("build --manifest-path "), "{log}");
        assert!(
            log.contains("--profile release") && log.contains("--target x86_64-unknown-linux-musl"),
            "{log}"
        );
        assert!(
            log.trim_end().ends_with(&format!("| {}", target.display())),
            "{log}"
        );
        assert!(
            stdout.contains(&format!(
                "{}/x86_64-unknown-linux-musl/release/p",
                target.display()
            )),
            "{stdout}"
        );
    }

    #[test]
    fn profile_implies_build_and_names_the_output_dir() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("p.bpmn"), OK).unwrap();
        let out = cmd(d.path())
            .args(["--profile", "cloud"])
            .assert()
            .success();
        let stdout = String::from_utf8_lossy(&out.get_output().stdout).into_owned();
        let log = fs::read_to_string(d.path().join("cargo.log")).unwrap();
        assert!(log.contains("--profile cloud"), "{log}");
        assert!(
            stdout.contains(&format!(
                "{}/cloud/p",
                d.path().join("home/target").display()
            )),
            "{stdout}"
        );
        // Default builds are dev, whose directory is `debug`.
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("p.bpmn"), OK).unwrap();
        let out = cmd(d.path()).arg("--build").assert().success();
        let stdout = String::from_utf8_lossy(&out.get_output().stdout).into_owned();
        assert!(stdout.contains("/debug/p"), "{stdout}");
    }

    #[test]
    fn release_conflicting_with_another_profile_is_rejected() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("p.bpmn"), OK).unwrap();
        cmd(d.path())
            .args(["--release", "--profile", "cloud"])
            .assert()
            .failure();
        assert!(!d.path().join("cargo.log").exists());
        cmd(d.path())
            .args(["--release", "--profile", "release"])
            .assert()
            .success();
    }

    #[test]
    fn image_keeps_release_unless_a_profile_is_given() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("p.bpmn"), OK).unwrap();
        cmd(d.path())
            .args(["--image", "--profile", "cloud"])
            .env("BPMNKIT_DOCKER", d.path().join("no-such-docker"))
            .assert()
            .success();
        let log = fs::read_to_string(d.path().join("cargo.log")).unwrap();
        assert!(log.contains("--profile cloud"), "{log}");
    }

    /// A stand-in for docker: logs its arguments and whether the binary sits in the context.
    fn fake_docker(dir: &Path) -> std::path::PathBuf {
        let p = dir.join("fake-docker");
        fs::write(
            &p,
            "#!/bin/sh\necho \"$@\" >> \"$(dirname \"$0\")/docker.log\"\nls \"$4\" >> \"$(dirname \"$0\")/docker.log\"\n",
        )
        .unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[test]
    fn image_builds_a_static_release_serve_app_and_calls_docker() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("p.bpmn"), OK).unwrap();
        cmd(d.path())
            .arg("--image")
            .env("BPMNKIT_DOCKER", fake_docker(d.path()))
            .assert()
            .success();
        let log = fs::read_to_string(d.path().join("cargo.log")).unwrap();
        assert!(
            log.contains("--profile release") && log.contains("--target x86_64-unknown-linux-musl"),
            "{log}"
        );
        let docker = fs::read_to_string(d.path().join("docker.log")).unwrap();
        assert!(docker.starts_with("build -t p:latest "), "{docker}");
        assert!(
            docker.contains("Dockerfile") && docker.contains("app"),
            "{docker}"
        );
        let df = fs::read_to_string(d.path().join("p/Dockerfile")).unwrap();
        assert!(df.starts_with("FROM scratch\n"), "{df}");
    }

    #[test]
    fn image_without_docker_prints_a_note_and_exits_0() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("p.bpmn"), OK).unwrap();
        let out = cmd(d.path())
            .arg("--image")
            .env("BPMNKIT_DOCKER", d.path().join("no-such-docker"))
            .assert()
            .success();
        let err = String::from_utf8_lossy(&out.get_output().stderr).into_owned();
        assert!(err.contains("docker not found"), "{err}");
        assert!(d.path().join("p/Dockerfile").exists());
        assert!(d.path().join("p/app").exists());
    }

    #[test]
    fn run_passes_arguments_to_the_binary() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("p.bpmn"), OK).unwrap();
        let out = cmd(d.path())
            .args(["--run", "--", "a", "b"])
            .assert()
            .success();
        let stdout = String::from_utf8_lossy(&out.get_output().stdout).into_owned();
        assert!(stdout.contains("ran a b"), "{stdout}");
    }

    #[test]
    fn check_cannot_build() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("p.bpmn"), OK).unwrap();
        cmd(d.path())
            .args(["--check", "--build"])
            .assert()
            .failure();
    }

    #[test]
    fn watch_rebuilds_after_the_bpmn_changes() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("p.bpmn"), OK).unwrap();
        let mut c = std::process::Command::new(assert_cmd::cargo::cargo_bin("bpmnkit"));
        c.env("BPMNKIT_NO_LEGACY", "1")
            .env("CARGO", fake_cargo(d.path()))
            .env("BPMNKIT_HOME", d.path().join("home"))
            .env_remove("CARGO_TARGET_DIR")
            .current_dir(d.path())
            .args(["compile", "p.bpmn", "--watch"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let mut child = c.spawn().unwrap();
        let builds =
            || fs::read_to_string(d.path().join("cargo.log")).map_or(0, |l| l.lines().count());
        let wait = |n: usize| {
            let t = std::time::Instant::now();
            while builds() < n && t.elapsed().as_secs() < 20 {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            builds()
        };
        let first = wait(1);
        // Mtime granularity: make sure the edit gets a newer stamp.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        fs::write(d.path().join("p.bpmn"), OK.replace("work", "work2")).unwrap();
        let second = wait(2);
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!((first, second), (1, 2));
    }
}

#[test]
fn bpmnkit_rt_path_env_and_build_dir_select_path_deps_and_http() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("p.bpmn"), OK).unwrap();
    let rt = d.path().join("crates");
    fs::create_dir(&rt).unwrap();
    // BPMNKIT_BUILD_DIR alone (no --build) writes the crate with the http feature and no artifact.
    compile(d.path(), "p.bpmn")
        .env("BPMNKIT_RT_PATH", &rt)
        .env("BPMNKIT_BUILD_DIR", d.path())
        .assert()
        .success();
    let t = fs::read_to_string(d.path().join("out/Cargo.toml")).unwrap();
    assert!(t.contains("bpmnkit-process-rt = { path = "), "{t}");
    assert!(t.contains("features = [\"http\"]"), "{t}");
    assert!(!d.path().join("artifact.json").exists());
}

#[test]
fn a_process_id_with_a_path_needs_an_explicit_out_dir() {
    for id in ["../other", "sub/dir", "..", "/tmp/bpmnkit-abs", "a\\b"] {
        let d = tempfile::tempdir().unwrap();
        let cwd = d.path().join("cwd");
        fs::create_dir(&cwd).unwrap();
        let bpmn = OK.replace(r#"process id="p""#, &format!(r#"process id="{id}""#));
        fs::write(d.path().join("p.bpmn"), bpmn).unwrap();
        Command::cargo_bin("bpmnkit")
            .unwrap()
            .env("BPMNKIT_NO_LEGACY", "1")
            .current_dir(&cwd)
            .arg("compile")
            .arg("../p.bpmn")
            .assert()
            .failure();
        assert_eq!(fs::read_dir(&cwd).unwrap().count(), 0, "{id}");
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2, "{id}");
        // Named by the user, any id compiles.
        compile(d.path(), "p.bpmn").assert().success();
    }
}
