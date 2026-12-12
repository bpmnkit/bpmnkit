//! `bpmnkit land`: bpmnkit-cli runs `bpmnkit-<name>` from PATH as a plugin.

fn main() {
    std::process::exit(landkit::run());
}
