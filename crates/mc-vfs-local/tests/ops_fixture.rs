//! Приёмка VFS (этап 4.9): операции дерева и канонизация несуществующих путей
//! против Java-оригинала.
//!
//! - `docs/fixtures/ops/operations.tsv`: `copyTo`/`moveTo`/
//!   `deleteRecursively` — статус и состояние дерева после операции;
//! - `docs/fixtures/ops/canonical_missing.tsv`: `getCanonicalPath`, в том
//!   числе для несуществующих путей за симлинком.
#![cfg(unix)]
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mc_testkit::{TempDir, fixture_path};
use mc_vfs::file::java_string_compare;
use mc_vfs::{FileError, FileHandle};
use mc_vfs_local::LocalFile;

fn build_tree() -> (TempDir, PathBuf) {
    let temp = TempDir::new("ops-fixture").expect("temp dir");
    let root = fs::canonicalize(temp.path()).expect("canonical temp");
    for dir in ["dir/sub", "dir/empty", "other"] {
        fs::create_dir_all(root.join(dir)).expect("mkdir");
    }
    for (path, content) in [
        ("dir/a.txt", "alpha"),
        ("dir/sub/b.txt", "beta"),
        ("file.txt", "file"),
        ("existing.txt", "old-content"),
    ] {
        fs::write(root.join(path), content).expect("write");
    }
    symlink("a.txt", root.join("dir/link")).expect("symlink file");
    symlink("dir", root.join("dl")).expect("symlink dir");
    (temp, root)
}

fn handle(path: &Path) -> FileHandle {
    let location = path.to_str().expect("utf-8 path");
    FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
}

fn collect(root: &Path, dir: &Path, entries: &mut Vec<String>) {
    for entry in fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("entry").path();
        let rel = path.strip_prefix(root).expect("relative").to_string_lossy().into_owned();
        let kind = fs::symlink_metadata(&path).expect("metadata").file_type();
        if kind.is_symlink() {
            let target = fs::read_link(&path).expect("read link");
            entries.push(format!("{rel}@{}", target.display()));
        } else if kind.is_dir() {
            entries.push(format!("{rel}/"));
            collect(root, &path, entries);
        } else {
            entries.push(format!("{rel}={}", fs::read_to_string(&path).expect("content")));
        }
    }
}

fn snapshot(root: &Path) -> String {
    let mut entries = Vec::new();
    collect(root, root, &mut entries);
    entries.sort_by(|left, right| java_string_compare(left, right));
    entries.join(";")
}

fn status(result: Result<(), FileError>) -> String {
    match result {
        Ok(()) => "ok".to_owned(),
        Err(FileError::Transfer(error)) => error.reason().as_str().to_owned(),
        Err(_) => "err".to_owned(),
    }
}

fn golden_rows(relative: &str) -> Vec<Vec<String>> {
    fs::read_to_string(fixture_path(relative))
        .expect("read fixture")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect()
}

#[test]
fn ops_fixture__copy_move_delete__match_java_status_and_tree() {
    let rows = golden_rows("ops/operations.tsv");
    assert_eq!(rows.len(), 21);
    let mut mismatches = Vec::new();
    for row in rows {
        let [case_id, op, source, dest, expected_status, expected_tree] = row.as_slice() else {
            panic!("operations.tsv row: {row:?}");
        };
        let (_temp, root) = build_tree();
        let source = handle(&root.join(source));
        let result = match op.as_str() {
            "copy" => source.copy_to(&handle(&root.join(dest))),
            "move" => source.move_to(&handle(&root.join(dest))),
            "delete" => source.delete_recursively(),
            other => panic!("unknown op: {other}"),
        };
        let actual = (status(result), snapshot(&root));
        if actual != (expected_status.clone(), expected_tree.clone()) {
            mismatches.push(format!("{case_id}: {actual:?}"));
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:#?}");
}

#[test]
fn ops_fixture__canonical_path__matches_java_for_missing_paths() {
    let rows = golden_rows("ops/canonical_missing.tsv");
    assert_eq!(rows.len(), 10);
    let (_temp, root) = build_tree();
    let mut mismatches = Vec::new();
    for row in rows {
        let actual = handle(&root.join(&row[0]))
            .canonical_path()
            .replace(&root.to_string_lossy().into_owned(), "<ROOT>");
        if actual != row[1] {
            mismatches.push(format!("{}: {actual} != {}", row[0], row[1]));
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:#?}");
}
