//! Emitter goldens: the generated crate of every case under `tests/process/` that lowers. The
//! files that compile and run are checked by the scratch workspace test of `process_e2e`
//! (later); here the text is reviewed.

use std::path::Path;

use bpmnkit_codegen::process::{emit, lower, ProcessIr, ProcessOptions};

fn load(case: &str) -> (Vec<ProcessIr>, Vec<(String, String)>) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/process")
        .join(case);
    let xml = std::fs::read_to_string(dir.join("input.bpmn")).unwrap();
    let defs = vec![bpmnkit_bpmn::parse_bpmn(&xml).unwrap()];
    let mut dmn = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "dmn") {
            dmn.push((
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            ));
        }
    }
    dmn.sort();
    (lower(&defs, &dmn).unwrap(), dmn)
}

fn run(case: &str) -> String {
    // The call-activity input holds a caller and its callee.
    let process = (case == "call-activity").then(|| "main".to_owned());
    let (irs, dmn) = load(case);
    match emit(
        &irs,
        &dmn,
        &ProcessOptions {
            process,
            rt_path: None,
            http: false,
            bpmn: None,
        },
    ) {
        Ok(files) => files
            .iter()
            .map(|f| {
                let body = if f.path.ends_with(".dmn") {
                    "(copy of the input)\n".to_owned()
                } else if f.path == "Cargo.lock" {
                    // The pinned template is checked by `process_lock`.
                    "(pinned template)\n".to_owned()
                } else {
                    // Like rust.rs: a release bump must not rewrite every golden.
                    String::from_utf8(f.content.clone())
                        .unwrap()
                        .replace(env!("CARGO_PKG_VERSION"), "<version>")
                };
                format!("=== {} ({:?}) ===\n{body}", f.path, f.kind)
            })
            .collect(),
        Err(diags) => diags.iter().map(|d| format!("{d}\n")).collect(),
    }
}

fn manifest(files: &[bpmnkit_codegen::GenFile]) -> String {
    let f = files.iter().find(|f| f.path == "Cargo.toml").unwrap();
    String::from_utf8(f.content.clone()).unwrap()
}

macro_rules! cases {
    ($($name:ident => $dir:literal),* $(,)?) => {
        $(#[test]
        fn $name() {
            insta::assert_snapshot!($dir, run($dir));
        })*
    };
}

cases! {
    sequence => "sequence",
    xor_default => "xor-default",
    loop_back_edge => "loop",
    and_fork_join => "and-fork-join",
    or_join => "or-join",
    mixed_gateway => "mixed-gateway",
    timer_catch => "timer-catch",
    message_catch => "message-catch",
    event_gw => "event-gw",
    boundary_timer => "boundary-timer",
    boundary_error => "boundary-error",
    subprocess => "subprocess",
    call_activity => "call-activity",
    usertask_output => "usertask-output",
    message_output => "message-output",
    subprocess_output => "subprocess-output",
    mi_seq => "mi-seq",
    mi_par => "mi-par",
    script_rule => "script-rule",
}

#[test]
fn several_processes_need_a_choice() {
    let (mut irs, _) = load("sequence");
    let mut other = irs[0].clone();
    other.id = "other".to_owned();
    irs.push(other);
    let err = emit(&irs, &[], &ProcessOptions::default()).unwrap_err();
    assert!(
        err[0].msg.contains("--process") && err[0].msg.contains("other"),
        "{err:?}"
    );
    let opts = ProcessOptions {
        process: Some("other".to_owned()),
        ..Default::default()
    };
    let files = emit(&irs, &[], &opts).unwrap();
    assert!(manifest(&files).contains("name = \"other\""));
    let opts = ProcessOptions {
        process: Some("nope".to_owned()),
        ..Default::default()
    };
    assert!(emit(&irs, &[], &opts).is_err());
}

#[test]
fn rt_path_switches_to_path_dependencies() {
    let (irs, dmn) = load("script-rule");
    let opts = ProcessOptions {
        rt_path: Some("/x/crates/".to_owned()),
        ..Default::default()
    };
    let files = emit(&irs, &dmn, &opts).unwrap();
    let toml = manifest(&files);
    assert!(
        toml.contains("bpmnkit-process-rt = { path = \"/x/crates/bpmnkit-process-rt\" }"),
        "{toml}"
    );
    assert!(
        toml.contains("bpmnkit-dmn = { path = \"/x/crates/bpmnkit-dmn\" }"),
        "{toml}"
    );
}

#[test]
fn a_missing_decision_file_is_reported() {
    let (irs, _) = load("script-rule");
    let err = emit(&irs, &[], &ProcessOptions::default()).unwrap_err();
    assert!(err[0].msg.contains("--dmn"), "{err:?}");
}

#[test]
fn deterministic() {
    for case in ["or-join", "boundary-error", "mi-par", "event-gw"] {
        assert_eq!(run(case), run(case));
    }
}

#[test]
fn http_adds_the_feature_and_a_serve_command() {
    let (irs, dmn) = load("script-rule");
    let opts = |rt_path| ProcessOptions {
        http: true,
        rt_path,
        ..Default::default()
    };
    let text = |f: &[bpmnkit_codegen::GenFile], p: &str| {
        String::from_utf8(f.iter().find(|f| f.path == p).unwrap().content.clone()).unwrap()
    };
    let files = emit(&irs, &dmn, &opts(None)).unwrap();
    let toml = text(&files, "Cargo.toml");
    assert!(
        toml.contains(&format!(
            "bpmnkit-process-rt = {{ version = \"{}\", features = [\"http\"] }}",
            env!("CARGO_PKG_VERSION")
        )),
        "{toml}"
    );
    assert!(text(&files, "src/main.rs").contains("bpmnkit_process_rt::http::main"));
    let files = emit(&irs, &dmn, &opts(Some("/x".to_owned()))).unwrap();
    let toml = text(&files, "Cargo.toml");
    assert!(
        toml.contains(
            "bpmnkit-process-rt = { path = \"/x/bpmnkit-process-rt\", features = [\"http\"] }"
        ),
        "{toml}"
    );
}

#[test]
fn stubs_default_to_external_jobs_and_lists_are_static() {
    let (irs, dmn) = load("sequence");
    let opts = ProcessOptions {
        http: true,
        ..Default::default()
    };
    let files = emit(&irs, &dmn, &opts).unwrap();
    let text = |p: &str| {
        String::from_utf8(files.iter().find(|f| f.path == p).unwrap().content.clone()).unwrap()
    };
    assert!(text("src/handlers.rs").contains("job.external().await"));
    assert!(text("src/process.rs").contains("fn job_types"));
    let docker = text("Dockerfile");
    assert!(docker.starts_with("FROM scratch\n"), "{docker}");
    assert!(docker.contains("EXPOSE 8080") && docker.contains("ENTRYPOINT"));
}

#[test]
fn bpmn_source_is_embedded_verbatim_when_given() {
    let (irs, dmn) = load("script-rule");
    let text = |f: &[bpmnkit_codegen::GenFile], p: &str| {
        f.iter()
            .find(|f| f.path == p)
            .map(|f| String::from_utf8(f.content.clone()).unwrap())
    };
    let xml = "<definitions>\n  <!-- odd   spacing -->\n</definitions>";
    let opts = ProcessOptions {
        bpmn: Some(xml.to_owned()),
        ..Default::default()
    };
    let files = emit(&irs, &dmn, &opts).unwrap();
    assert_eq!(text(&files, "resources/process.bpmn").as_deref(), Some(xml));
    let process = text(&files, "src/process.rs").unwrap();
    assert!(
        process.contains("fn bpmn_xml(&self) -> Option<&'static str>")
            && process.contains("include_str!(\"../resources/process.bpmn\")"),
        "{process}"
    );

    let files = emit(&irs, &dmn, &ProcessOptions::default()).unwrap();
    assert!(text(&files, "resources/process.bpmn").is_none());
    assert!(!text(&files, "src/process.rs").unwrap().contains("bpmn_xml"));
}

#[test]
fn manifest_has_a_cloud_profile_after_release() {
    let (irs, dmn) = load("script-rule");
    let files = emit(&irs, &dmn, &ProcessOptions::default()).unwrap();
    let toml = manifest(&files);
    let rel = toml.find("[profile.release]").unwrap();
    let cloud = toml.find("[profile.cloud]").unwrap();
    assert!(rel < cloud, "{toml}");
    let sect = &toml[cloud..];
    for l in [
        "inherits = \"release\"",
        "lto = \"off\"",
        "codegen-units = 16",
        "strip = true",
    ] {
        assert!(sect.contains(l), "{l}: {toml}");
    }
}
