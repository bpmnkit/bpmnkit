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

/// Model with BPMN binding (steps, derived relations, L4xx).
pub fn analysis(root: &Path, ws: &Workspace) -> Analysis {
    let mut a = analyze(ws);
    let base: PathBuf = root.to_path_buf();
    landkit_bpmn::bind::bind(&mut a, ws, &|p| fs::read_to_string(base.join(p)).ok());
    a
}
