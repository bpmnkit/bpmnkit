//! `bpmnkit compile` (design `doc/bpmn-to-rust/design.md` §7): a BPMN process to a standalone
//! Rust crate.

use std::path::{Path, PathBuf};

use bpmnkit_codegen::process::{emit, lower, DiagKind, ProcessOptions};
use bpmnkit_codegen::write::{check, write};
use clap::Args;

#[derive(Args)]
pub struct CompileArgs {
    /// The BPMN file
    bpmn: PathBuf,
    /// Output directory of the generated crate (default `./<process-id>`)
    #[arg(long)]
    out: Option<PathBuf>,
    /// The process to compile when the file has several executable ones
    #[arg(long)]
    process: Option<String>,
    /// DMN file for the business rule tasks; repeatable
    #[arg(long)]
    dmn: Vec<PathBuf>,
    /// Directory holding the `bpmnkit-*` crates: path dependencies instead of version ones
    #[arg(long)]
    rt_path: Option<String>,
    /// Also emit `serve [--addr A] [--state-dir D]`: the process behind an HTTP API
    #[arg(long)]
    http: bool,
    /// Exit 1 when generated files differ from what would be written; writes nothing
    #[arg(long)]
    check: bool,
    /// Build, then run the binary; arguments after `--` go to it
    #[arg(long)]
    run: bool,
    /// Build the generated crate (debug unless `--release`)
    #[arg(long)]
    build: bool,
    /// Build with the release profile (implies `--build`; same as `--profile release`)
    #[arg(long)]
    release: bool,
    /// Build with this cargo profile, e.g. `cloud` (faster link, a little slower binary), `release`
    /// or `dev` (implies `--build`)
    #[arg(long, value_name = "NAME")]
    profile: Option<String>,
    /// Build for this target triple, e.g. `x86_64-unknown-linux-musl` (implies `--build`)
    #[arg(long)]
    target: Option<String>,
    /// A container image: implies `--http --release --target x86_64-unknown-linux-musl`, then
    /// `docker build -t <name>:latest` when docker is installed
    #[arg(long)]
    image: bool,
    /// Regenerate, rebuild and restart whenever the BPMN or a DMN file changes (implies `--run`)
    #[arg(long)]
    watch: bool,
    /// Arguments for the compiled binary (with `--run`)
    #[arg(last = true)]
    args: Vec<String>,
}

/// Static, so the image can be `FROM scratch`.
const IMAGE_TARGET: &str = "x86_64-unknown-linux-musl";

impl CompileArgs {
    fn building(&self) -> bool {
        self.build
            || self.release
            || self.profile.is_some()
            || self.target.is_some()
            || self.run
            || self.watch
            || self.image
    }
    /// The cargo profile to build with; `--image` means release unless `--profile` says otherwise.
    fn profile(&self) -> &str {
        match self.profile.as_deref() {
            Some(p) => p,
            None if self.release || self.image => "release",
            None => "dev",
        }
    }
    /// Cargo's output dir differs from the profile name for the two built-in ones.
    fn profile_dir(&self) -> &str {
        match self.profile() {
            "dev" => "debug",
            p => p,
        }
    }
    fn target(&self) -> Option<&str> {
        self.target
            .as_deref()
            .or(self.image.then_some(IMAGE_TARGET))
    }
    /// The image's entrypoint is `serve`.
    fn http(&self) -> bool {
        // The cloud runner always execs `<binary> serve`, and the artifact probe needs it too.
        self.http || self.image || build_dir().is_some()
    }
    fn running(&self) -> bool {
        self.run || (self.watch && !self.build)
    }
}

/// Set by the cloud builder agent: where `artifact.json` goes.
fn build_dir() -> Option<PathBuf> {
    std::env::var_os("BPMNKIT_BUILD_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn absolute(p: &str) -> String {
    std::fs::canonicalize(p)
        .or_else(|_| std::path::absolute(p))
        .map_or_else(|_| p.to_owned(), |x| x.to_string_lossy().into_owned())
}

pub fn run(a: &CompileArgs) -> i32 {
    if a.release && a.profile.as_deref().is_some_and(|p| p != "release") {
        return crate::fail("--release conflicts with --profile; use one of them");
    }
    if a.check && a.building() {
        return crate::fail("--check writes nothing, so it cannot be combined with building");
    }
    if a.watch {
        return watch(a);
    }
    match compile(a).and_then(|g| after(a, g)) {
        Ok(code) => code,
        Err(e) => crate::fail(&e),
    }
}

/// What a successful generation leaves behind.
enum Generated {
    /// `--check` ran, with this exit code.
    Checked(i32),
    /// Diagnostics were printed; nothing was written.
    Rejected,
    /// The crate is on disk.
    Written { out: PathBuf, bin: String },
}

fn after(a: &CompileArgs, g: Generated) -> Result<i32, String> {
    match g {
        Generated::Checked(c) => Ok(c),
        Generated::Rejected => Ok(2),
        Generated::Written { out, bin } => {
            if !a.building() {
                return Ok(0);
            }
            let exe = build(a, &out, &bin)?;
            if let Some(dir) = build_dir() {
                crate::artifact::write(&dir, &exe)?;
            }
            if a.image {
                return image(&out, &exe, &bin);
            }
            if a.running() {
                let status = std::process::Command::new(&exe)
                    .args(&a.args)
                    .status()
                    .map_err(|e| format!("{}: {e}", exe.display()))?;
                return Ok(status.code().unwrap_or(1));
            }
            println!("{}", exe.display());
            Ok(0)
        }
    }
}

/// One cache for every generated project: identical dependency versions (pinned by the emitted
/// lock) mean each project after the first reuses the compiled dependencies. Set by environment, not
/// by a `.cargo/config.toml`, so the generated crate stays a plain portable crate.
fn target_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CARGO_TARGET_DIR") {
        return PathBuf::from(d);
    }
    let home = std::env::var_os("BPMNKIT_HOME").map_or_else(
        || {
            let h = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
            PathBuf::from(h.unwrap_or_default()).join(".cache/bpmnkit")
        },
        PathBuf::from,
    );
    home.join("target")
}

fn build(a: &CompileArgs, out: &Path, bin: &str) -> Result<PathBuf, String> {
    let target_dir = target_dir();
    let mut cmd =
        std::process::Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cmd.arg("build")
        .arg("--manifest-path")
        .arg(out.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", &target_dir);
    let mut exe = target_dir.clone();
    if let Some(t) = a.target() {
        cmd.args(["--target", t]);
        exe.push(t);
    }
    // `--profile dev` is spelled out too: it is what the user asked for, and cargo accepts it.
    cmd.args(["--profile", a.profile()]);
    exe.push(a.profile_dir());
    exe.push(
        if cfg!(windows) || a.target().is_some_and(|t| t.contains("windows")) {
            format!("{bin}.exe")
        } else {
            bin.to_owned()
        },
    );
    let status = cmd.status().map_err(|e| format!("cargo: {e}"))?;
    if status.success() {
        Ok(exe)
    } else {
        Err(format!("cargo build failed ({status})"))
    }
}

/// Puts the binary where the emitted Dockerfile expects it (`app`) and builds the image. A missing
/// docker is not an error: the Dockerfile is on disk and the build is one command away.
fn image(out: &Path, exe: &Path, name: &str) -> Result<i32, String> {
    std::fs::copy(exe, out.join("app")).map_err(|e| format!("{}: {e}", exe.display()))?;
    let docker = std::env::var_os("BPMNKIT_DOCKER").unwrap_or_else(|| "docker".into());
    let tag = format!("{name}:latest");
    match std::process::Command::new(&docker)
        .args(["build", "-t", &tag])
        .arg(out)
        .status()
    {
        Ok(s) if s.success() => {
            println!("{tag}");
            Ok(0)
        }
        Ok(s) => Err(format!("docker build failed ({s})")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!(
                "bpmnkit: docker not found; the Dockerfile and binary are in {}. Build the image with: docker build -t {tag} {}",
                out.display(),
                out.display()
            );
            Ok(0)
        }
        Err(e) => Err(format!("docker: {e}")),
    }
}

/// Polls modification times; no watcher dependency for a loop that only needs a few files.
fn stamp(paths: &[&Path]) -> Vec<Option<std::time::SystemTime>> {
    paths
        .iter()
        .map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
        .collect()
}

fn watch(a: &CompileArgs) -> i32 {
    let inputs: Vec<&Path> = std::iter::once(a.bpmn.as_path())
        .chain(a.dmn.iter().map(PathBuf::as_path))
        .collect();
    loop {
        let seen = stamp(&inputs);
        let mut child = None;
        match compile(a) {
            Ok(Generated::Written { out, bin }) => match build(a, &out, &bin) {
                Ok(exe) if a.running() => {
                    child = std::process::Command::new(&exe)
                        .args(&a.args)
                        .spawn()
                        .map_err(|e| eprintln!("bpmnkit: {}: {e}", exe.display()))
                        .ok();
                }
                Ok(exe) => println!("{}", exe.display()),
                Err(e) => eprintln!("bpmnkit: {e}"),
            },
            Ok(_) => {}
            Err(e) => eprintln!("bpmnkit: {e}"),
        }
        eprintln!("bpmnkit: watching {} (Ctrl-C to stop)", a.bpmn.display());
        while stamp(&inputs) == seen {
            if let Some(c) = child.as_mut() {
                if matches!(c.try_wait(), Ok(Some(_))) {
                    child = None;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if let Some(mut c) = child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// `./<process id>`. The id comes from the document, so it must be one plain directory name: one
/// with separators or `..` would write the crate over files elsewhere.
fn default_out(id: &str) -> Result<PathBuf, String> {
    let mut parts = Path::new(id).components();
    let plain = matches!(parts.next(), Some(std::path::Component::Normal(n)) if n == id)
        && parts.next().is_none()
        && !id.contains('\\');
    if !plain {
        return Err(format!(
            "process id {id:?} is not a directory name; pass --out <dir>"
        ));
    }
    Ok(PathBuf::from(format!("./{id}")))
}

fn compile(a: &CompileArgs) -> Result<Generated, String> {
    let xml = read(&a.bpmn)?;
    let defs = bpmnkit_bpmn::parse_bpmn(&xml).map_err(|e| format!("{}: {e}", a.bpmn.display()))?;
    let mut dmn = Vec::new();
    for p in &a.dmn {
        let name = p
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        dmn.push((name, read(p)?));
    }
    let opts = ProcessOptions {
        process: a.process.clone(),
        // Cargo resolves path deps from the generated crate, not the cwd, so a relative path breaks.
        // `BPMNKIT_RT_PATH` lets the builder image point every compile at its vendored crates.
        rt_path: a
            .rt_path
            .clone()
            .or_else(|| {
                std::env::var("BPMNKIT_RT_PATH")
                    .ok()
                    .filter(|v| !v.is_empty())
            })
            .as_deref()
            .map(absolute),
        http: a.http(),
        bpmn: Some(xml),
    };
    let files = lower(&[defs], &dmn)
        .and_then(|ir| {
            let id = match (&a.process, ir.as_slice()) {
                (Some(p), _) => Some(p.clone()),
                (None, [one]) => Some(one.id.clone()),
                _ => None,
            };
            emit(&ir, &dmn, &opts).map(|f| (id, f))
        })
        .map_err(|diags| {
            for d in &diags {
                let kind = match d.kind {
                    DiagKind::Unsupported => "unsupported",
                    DiagKind::Invalid => "invalid",
                };
                eprintln!("{}: {kind}: {}", d.element_id, d.msg);
            }
            diags.len()
        });
    let (id, files) = match files {
        Ok(f) => f,
        Err(n) => {
            eprintln!("bpmnkit: {n} diagnostic(s); nothing written");
            return Ok(Generated::Rejected);
        }
    };
    let out = match &a.out {
        Some(out) => out.clone(),
        None => default_out(&id.unwrap_or_else(|| "app".to_owned()))?,
    };
    if a.check {
        let drift = check(&out, &files);
        for d in &drift {
            eprintln!("{d}");
        }
        if drift.is_empty() {
            println!("{}: up to date", out.display());
            return Ok(Generated::Checked(0));
        }
        eprintln!(
            "bpmnkit: {} file(s) drifted; run `bpmnkit compile` again",
            drift.len()
        );
        return Ok(Generated::Checked(1));
    }
    let done = write(&out, &files).map_err(|e| format!("{}: {e}", out.display()))?;
    println!(
        "{}: {} created, {} updated, {} unchanged, {} kept (yours)",
        out.display(),
        done.created.len(),
        done.updated.len(),
        done.unchanged.len(),
        done.kept.len()
    );
    let bin = files
        .iter()
        .find(|f| f.path == "Cargo.toml")
        .and_then(|f| {
            String::from_utf8_lossy(&f.content)
                .lines()
                .find_map(|l| l.strip_prefix("name = \""))
                .map(|r| r.trim_end_matches('"').to_owned())
        })
        .unwrap_or_default();
    Ok(Generated::Written { out, bin })
}
