//! Shared helpers: a temp copy of the `detailed` fixture.
#![allow(dead_code)]
use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../landkit-core/tests/fixtures")
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            fs::copy(e.path(), t).unwrap();
        }
    }
}

pub fn detailed() -> TempDir {
    let d = TempDir::new().unwrap();
    copy_dir(&fixtures().join("detailed"), d.path());
    d
}
