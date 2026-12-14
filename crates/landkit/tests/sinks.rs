//! Structure of the never-echo invariant: bytes leave the process only through `src/out.rs`,
//! whose functions take a `Redacted`. A new output path written anywhere else fails here.
use std::fs;
use std::path::Path;

/// Ways to write to stdout, stderr, a socket or a file.
const SINKS: [&str; 10] = [
    "println!",
    "print!(",
    "eprintln!",
    "eprint!(",
    "stdout()",
    "stderr()",
    ".write_all(",
    "write!(",
    "writeln!(",
    "fs::write(",
];

/// Writes that are not output: `.land` files through `load::write_all` (which refuses any
/// credential it would add), and `init`'s fixed scaffold appended to the user's own files.
const ALLOWED: [(&str, &str); 2] = [("load.rs", "fs::write("), ("misc.rs", "fs::write(")];

fn rs_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `code` names `sink` as a whole word (`stderr()`, not `use_stderr()`).
fn called(code: &str, sink: &str) -> bool {
    code.match_indices(sink).any(|(i, _)| {
        sink.starts_with('.')
            || !code[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

#[test]
fn only_the_out_module_writes_output() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![];
    rs_files(&src, &mut files);
    assert!(
        files.iter().any(|f| f.ends_with("out.rs")),
        "src/out.rs is missing"
    );
    let mut bad = vec![];
    for f in files.iter().filter(|f| !f.ends_with("out.rs")) {
        let name = f.file_name().unwrap().to_str().unwrap();
        for (n, line) in fs::read_to_string(f).unwrap().lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for s in SINKS {
                if called(code, s) && !ALLOWED.contains(&(name, s)) {
                    bad.push(format!("{}:{}: {}", f.display(), n + 1, line.trim()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "write through `out`:\n{}", bad.join("\n"));
}
