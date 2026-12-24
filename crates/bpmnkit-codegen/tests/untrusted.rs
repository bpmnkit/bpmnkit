//! Names from the model stay text in the generated source, and inlining is bounded.

use bpmnkit_codegen::java::JavaEmitter;
use bpmnkit_codegen::process::{emit, lower, ProcessOptions};
use bpmnkit_codegen::rust::RustEmitter;
use bpmnkit_codegen::{Emitter, GenFile};
use bpmnkit_jobspec::{analyze, ApiIndex, Catalog, Inputs, WorkerConfig, WorkerProject};

const HEAD: &str = r#"<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL" xmlns:zeebe="http://camunda.org/schema/zeebe/1.0" id="d" targetNamespace="t">"#;

fn task_model(job_type: &str) -> bpmnkit_bpmn::BpmnDefinitions {
    let xml = format!(
        r#"{HEAD}<bpmn:process id="p" isExecutable="true"><bpmn:startEvent id="s"/><bpmn:sequenceFlow id="f1" sourceRef="s" targetRef="t"/><bpmn:serviceTask id="t"><bpmn:extensionElements><zeebe:taskDefinition type="{job_type}"/></bpmn:extensionElements></bpmn:serviceTask><bpmn:sequenceFlow id="f2" sourceRef="t" targetRef="e"/><bpmn:endEvent id="e"/></bpmn:process></bpmn:definitions>"#
    );
    bpmnkit_bpmn::parse_bpmn(&xml).unwrap()
}

fn project(job_type: &str) -> WorkerProject {
    analyze(Inputs {
        name: "w",
        definitions: &[task_model(job_type)],
        apis: &ApiIndex::default(),
        catalog: &Catalog::builtin(),
        config: &WorkerConfig::default(),
    })
    .project
}

fn functions(files: &[GenFile]) -> Vec<String> {
    files
        .iter()
        .filter(|f| f.path.ends_with(".rs"))
        .flat_map(|f| {
            let src = std::str::from_utf8(&f.content).unwrap();
            let ast = syn::parse_file(src).unwrap_or_else(|e| panic!("{}: {e}\n{src}", f.path));
            ast.items.into_iter().filter_map(|i| match i {
                syn::Item::Fn(f) => Some(f.sig.ident.to_string()),
                _ => None,
            })
        })
        .collect()
}

#[test]
fn process_job_types_stay_in_their_comment() {
    for nl in ["&#10;", "&#13;", "&#13;&#10;"] {
        let defs = task_model(&format!("a{nl}fn b();{nl}//"));
        let irs = lower(&[defs], &[]).unwrap();
        let files = emit(&irs, &[], &ProcessOptions::default()).unwrap();
        for f in files.iter().filter(|f| f.path.ends_with(".rs")) {
            let src = std::str::from_utf8(&f.content).unwrap();
            assert!(syn::parse_file(src).is_ok(), "{}: {src}", f.path);
            assert!(!src.lines().any(|l| l.trim().starts_with("fn b(")), "{src}");
        }
    }
}

#[test]
fn worker_job_types_stay_in_their_comment() {
    let files = RustEmitter::default()
        .emit(&project("a&#10;fn added() {}&#10;//"))
        .unwrap();
    assert!(!functions(&files).contains(&"added".to_owned()));
}

#[test]
fn java_job_types_stay_in_their_comment() {
    // Java reads `\u002f` as `/` even inside a comment.
    for ty in [
        "a*\\u002f class Added {} /*",
        "a\\u002a/ class Added {} /*",
        "a**// class Added {} /*",
    ] {
        let files = JavaEmitter::default().emit(&project(ty)).unwrap();
        let stub = files
            .iter()
            .find(|f| f.path.ends_with("Handler.java") && f.path.contains("handlers"))
            .unwrap();
        let src = String::from_utf8(stub.content.clone()).unwrap();
        let line = src.lines().find(|l| l.contains("class Added")).unwrap();
        assert!(!line.contains("*/") && !line.contains("\\u"), "{line}");
    }
}

#[test]
fn java_string_literals_have_no_raw_control_characters() {
    let files = JavaEmitter::default().emit(&project("a&#10;b")).unwrap();
    let types = files
        .iter()
        .find(|f| f.path.ends_with("JobTypes.java"))
        .unwrap();
    let src = String::from_utf8(types.content.clone()).unwrap();
    assert!(src.contains(r#""a\nb""#), "{src}");
}

fn calls(n: usize, per_process: usize) -> Vec<bpmnkit_codegen::process::ProcessIr> {
    let mut xml = HEAD.to_owned();
    for i in 0..n {
        xml +=
            &format!(r#"<bpmn:process id="p{i}" isExecutable="true"><bpmn:startEvent id="s{i}"/>"#);
        let mut prev = format!("s{i}");
        if i + 1 < n {
            for k in 0..per_process {
                let id = format!("c{i}_{k}");
                xml += &format!(
                    r#"<bpmn:sequenceFlow id="f{id}" sourceRef="{prev}" targetRef="{id}"/><bpmn:callActivity id="{id}"><bpmn:extensionElements><zeebe:calledElement processId="p{}"/></bpmn:extensionElements></bpmn:callActivity>"#,
                    i + 1
                );
                prev = id;
            }
        }
        xml += &format!(
            r#"<bpmn:sequenceFlow id="fe{i}" sourceRef="{prev}" targetRef="e{i}"/><bpmn:endEvent id="e{i}"/></bpmn:process>"#
        );
    }
    xml += "</bpmn:definitions>";
    lower(&[bpmnkit_bpmn::parse_bpmn(&xml).unwrap()], &[]).unwrap()
}

fn emit_p0(irs: &[bpmnkit_codegen::process::ProcessIr]) -> Result<Vec<GenFile>, String> {
    let opts = ProcessOptions {
        process: Some("p0".to_owned()),
        ..ProcessOptions::default()
    };
    emit(irs, &[], &opts).map_err(|d| d[0].msg.clone())
}

#[test]
fn nested_calls_that_multiply_are_an_error() {
    let e = emit_p0(&calls(22, 2)).unwrap_err();
    assert!(e.contains("nodes"), "{e}");
}

#[test]
fn long_call_chains_are_an_error() {
    assert!(emit_p0(&calls(20, 1)).is_ok());
    let e = emit_p0(&calls(3_000, 1)).unwrap_err();
    assert!(e.contains("levels"), "{e}");
}
