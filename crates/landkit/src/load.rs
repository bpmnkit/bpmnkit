//! Workspace loading from disk (S10).

use std::fs;
use std::path::{Path, PathBuf};

use landkit_core::resolve::{analyze, Analysis};
use landkit_core::{SourceFile, Workspace};

const SKIP: [&str; 2] = ["node_modules", "target"];

/// Files with `ext` below `root` (relative, `/` separators), sorted; dot-directories,
/// `node_modules` and `target` are skipped.
pub fn find_files(root: &Path, ext: &str) -> std::io::Result<Vec<String>> {
    let mut out = vec![];
    walk(root, "", ext, &mut out)?;
    out.sort();
    Ok(out)
}

fn walk(dir: &Path, rel: &str, ext: &str, out: &mut Vec<String>) -> std::io::Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        let path = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        if e.file_type()?.is_dir() {
            if !name.starts_with('.') && !SKIP.contains(&name.as_str()) {
                walk(&e.path(), &path, ext, out)?;
            }
        } else if name.ends_with(ext) && !name.starts_with('.') {
            out.push(path);
        }
    }
    Ok(())
}

pub enum LoadError {
    NoLand,
    Io(String),
}

pub fn load(root: &Path) -> Result<Workspace, LoadError> {
    let paths =
        find_files(root, ".land").map_err(|e| LoadError::Io(format!("{}: {e}", root.display())))?;
    if paths.is_empty() {
        return Err(LoadError::NoLand);
    }
    let mut files = vec![];
    for p in paths {
        let text =
            fs::read_to_string(root.join(&p)).map_err(|e| LoadError::Io(format!("{p}: {e}")))?;
        files.push(SourceFile::new(p, text));
    }
    Ok(Workspace::new(files))
}

/// Resolves a workspace-relative path for reading or writing, refusing anything outside `root`:
/// absolute paths, `..` that climbs out, and symlinks whose target leaves the root. `land_only`
/// additionally requires a `.land` file name (the write paths).
pub fn confine(root: &Path, rel: &str, land_only: bool) -> Result<PathBuf, String> {
    use std::path::Component;
    let mut depth = 0usize;
    let mut out = root.to_path_buf();
    for c in Path::new(rel).components() {
        match c {
            Component::Normal(n) => {
                depth += 1;
                out.push(n);
            }
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => {
                depth -= 1;
                out.pop();
            }
            _ => return Err(format!("`{rel}` must be a relative path inside the root")),
        }
    }
    if depth == 0 {
        return Err(format!("`{rel}` must name a file inside the root"));
    }
    if land_only && out.extension().is_none_or(|e| e != "land") {
        return Err(format!("`{rel}` must be a .land file"));
    }
    // The deepest existing ancestor decides: a symlinked directory must stay under the root.
    let real_root = root.canonicalize().map_err(|e| format!("root: {e}"))?;
    let mut probe = out.as_path();
    while !probe.exists() {
        probe = probe.parent().unwrap_or(root);
    }
    let real = probe.canonicalize().map_err(|e| format!("{rel}: {e}"))?;
    if !real.starts_with(&real_root) {
        return Err(format!("`{rel}` resolves outside the root"));
    }
    Ok(out)
}

/// Model with BPMN binding (steps, derived relations, L4xx).
pub fn analysis(root: &Path, ws: &Workspace) -> Analysis {
    let mut a = analyze(ws);
    let base: PathBuf = root.to_path_buf();
    landkit_bpmn::bind::bind(&mut a, ws, &|p| {
        confine(&base, p, false)
            .ok()
            .and_then(|f| fs::read_to_string(f).ok())
    });
    a
}

#[cfg(test)]
mod tests {
    use super::confine;

    #[test]
    fn confine_keeps_reads_inside_root() {
        let d = std::env::temp_dir().join(format!("lk-confine-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a")).unwrap();
        assert!(confine(&d, "a/x.bpmn", false).is_ok());
        assert!(confine(&d, "a/../x.bpmn", false).is_ok());
        for bad in ["../x.bpmn", "a/../../x.bpmn", "/etc/passwd", ""] {
            assert!(confine(&d, bad, false).is_err(), "{bad}");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
