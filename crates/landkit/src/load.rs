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
        // Reads follow the same confinement as writes: a symlink must not leave the root.
        let abs = confine(root, &p, false).map_err(|e| LoadError::Io(format!("{p}: {e}")))?;
        let text = fs::read_to_string(abs).map_err(|e| LoadError::Io(format!("{p}: {e}")))?;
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
    // `symlink_metadata` sees a dangling symlink that `exists()` would skip past; canonicalising
    // it then fails, so a link cannot be used to create files outside the root.
    let mut probe = out.as_path();
    while probe.symlink_metadata().is_err() {
        probe = probe.parent().unwrap_or(root);
    }
    let real = probe
        .canonicalize()
        .map_err(|_| format!("`{rel}` is a symlink that does not resolve inside the root"))?;
    if !real.starts_with(&real_root) {
        return Err(format!("`{rel}` resolves outside the root"));
    }
    Ok(out)
}

/// Writes every file or none that it can help: all are confined and staged to temp files first,
/// then renamed into place, so a failing path or full disk leaves the workspace untouched.
/// Errors are `(kind, message)`.
pub fn write_all(root: &Path, files: &[(String, String)]) -> Result<(), (&'static str, String)> {
    let mut staged: Vec<(PathBuf, PathBuf)> = vec![];
    let cleanup = |s: &[(PathBuf, PathBuf)]| {
        for (t, _) in s {
            let _ = fs::remove_file(t);
        }
    };
    let mut targets = vec![];
    for (rel, text) in files {
        let p = confine(root, rel, true).map_err(|m| ("path", m))?;
        // L306 is never forceable: no caller can store a credential the file did not hold.
        let old = fs::read_to_string(&p).ok();
        if landkit_core::secret::adds_credential(old.as_deref(), text) {
            return Err((
                "credential",
                format!("refused: `{rel}` would gain a credential-looking value (L306)"),
            ));
        }
        targets.push(p);
    }
    for (i, ((rel, text), p)) in files.iter().zip(&targets).enumerate() {
        let io = |e: std::io::Error| ("io", format!("{rel}: {e}"));
        let tmp = p.with_extension(format!("land.tmp{}-{i}", std::process::id()));
        let r = p
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&tmp, text));
        if let Err(e) = r {
            cleanup(&staged);
            let _ = fs::remove_file(&tmp);
            return Err(io(e));
        }
        staged.push((tmp, p.clone()));
    }
    // Renames can still fail (e.g. the target is a directory): undo the ones already done.
    let mut done: Vec<(&PathBuf, Option<Vec<u8>>)> = vec![];
    for (n, (tmp, to)) in staged.iter().enumerate() {
        let old = fs::read(to).ok();
        if let Err(e) = fs::rename(tmp, to) {
            cleanup(&staged[n..]);
            for (p, old) in done {
                let _ = match old {
                    Some(b) => fs::write(p, b),
                    None => fs::remove_file(p),
                };
            }
            return Err(("io", format!("{}: {e}", to.display())));
        }
        done.push((to, old));
    }
    Ok(())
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

    #[cfg(unix)]
    #[test]
    fn confine_rejects_dangling_symlinks() {
        let d = std::env::temp_dir().join(format!("lk-dangle-{}", std::process::id()));
        let out = std::env::temp_dir().join(format!("lk-dangle-out-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::os::unix::fs::symlink(out.join("x.land"), d.join("link.land")).unwrap();
        std::os::unix::fs::symlink(&out, d.join("dir")).unwrap();
        assert!(confine(&d, "link.land", true).is_err());
        assert!(confine(&d, "dir/x.land", true).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn load_refuses_land_symlinks_that_leave_the_root() {
        let d = std::env::temp_dir().join(format!("lk-loadlink-{}", std::process::id()));
        let out = std::env::temp_dir().join(format!("lk-loadlink-out-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("secret.land"), "system s\n").unwrap();
        std::os::unix::fs::symlink(out.join("secret.land"), d.join("x.land")).unwrap();
        assert!(matches!(super::load(&d), Err(super::LoadError::Io(_))));
        std::fs::remove_dir_all(&d).unwrap();
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn write_all_is_all_or_nothing() {
        let d = std::env::temp_dir().join(format!("lk-wall-{}", std::process::id()));
        std::fs::create_dir_all(d.join("blocked")).unwrap();
        std::fs::write(d.join("a.land"), "old").unwrap();
        // The second target is a directory, so its rename fails after the first was staged.
        let files = [
            ("a.land".to_string(), "new".to_string()),
            ("blocked".to_string() + ".land", "x".to_string()),
        ];
        std::fs::create_dir_all(d.join("blocked.land")).unwrap();
        assert!(super::write_all(&d, &files).is_err());
        assert_eq!(std::fs::read_to_string(d.join("a.land")).unwrap(), "old");
        let left: Vec<_> = std::fs::read_dir(&d).unwrap().collect();
        assert_eq!(left.len(), 3, "temp files left behind: {left:?}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The last guard under every write path: no file gains a credential, whatever called it.
    #[test]
    fn write_all_never_adds_a_credential() {
        let d = std::env::temp_dir().join(format!("lk-wcred-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // Intentionally fake placeholder for the L306 guard; not a credential.
        let key = "sk_live_FAKEFAKEZZ";
        std::fs::write(d.join("a.land"), "old").unwrap();
        let files = [("a.land".to_string(), format!("system a \"x\\n{key}\"\n"))];
        let (kind, message) = super::write_all(&d, &files).unwrap_err();
        assert_eq!(kind, "credential");
        assert!(!message.contains("FAKE"), "{message}");
        assert_eq!(std::fs::read_to_string(d.join("a.land")).unwrap(), "old");
        // A credential the file already holds may stay through an unrelated edit.
        std::fs::write(d.join("a.land"), format!("# {key}\n")).unwrap();
        let files = [("a.land".to_string(), format!("# {key}\nsystem b\n"))];
        assert!(super::write_all(&d, &files).is_ok());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
