use assert_cmd::Command;

#[test]
fn both_bins_print_the_version() {
    for bin in ["landkit", "bpmnkit-land"] {
        let out = Command::cargo_bin(bin)
            .unwrap()
            .arg("--version")
            .assert()
            .success();
        let text = String::from_utf8(out.get_output().stdout.clone()).unwrap();
        assert_eq!(text, format!("landkit {}\n", env!("CARGO_PKG_VERSION")));
    }
}
