//! Golden-сверка `LocalFile` с Java-оригиналом (этап 4.5).
//!
//! - `local_fixture__listing_tree__matches_java_listing`: `LocalFile.children()`
//!   и атрибуты против `docs/fixtures/listing/listing.tsv` (снято с
//!   `LocalFile.ls()`).
//! - `local_fixture__methods__match_java_local_fixture`: `getName`,
//!   `getAbsolutePath`, `getCanonicalPath`, права, `isRoot`, `getParent`,
//!   `getRoot` против `docs/fixtures/local/local.tsv`.
//! - `local_fixture__change_permission__matches_java_modes`:
//!   `changePermission` против `docs/fixtures/local/permissions_ops.tsv`.
#![cfg(unix)]
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use std::fmt::Write as _;
use std::fs::{self, File as FsFile, FileTimes, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use mc_testkit::{TempDir, fixture_path};
use mc_vfs::FileHandle;
use mc_vfs::file::java_string_compare;
use mc_vfs::permissions::{PermissionAccess, PermissionType};
use mc_vfs_local::LocalFile;

struct TreeRow {
    path: String,
    kind: String,
    mode: u32,
    mtime_ms: Option<u64>,
    content_or_target: String,
}

fn parse_tree() -> Vec<TreeRow> {
    let text = fs::read_to_string(fixture_path("listing/tree.tsv")).expect("read tree.tsv");
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .skip(1)
        .map(|line| {
            let cols: Vec<&str> = line.split('\t').collect();
            assert_eq!(cols.len(), 5, "tree.tsv row: {line}");
            TreeRow {
                path: cols[0].to_owned(),
                kind: cols[1].to_owned(),
                mode: u32::from_str_radix(cols[2], 8).expect("octal mode"),
                mtime_ms: if cols[3] == "-" { None } else { Some(cols[3].parse().expect("mtime")) },
                content_or_target: cols[4].to_owned(),
            }
        })
        .collect()
}

fn set_mtime(path: &Path, millis: u64) {
    let file = FsFile::open(path).expect("open path for set_times");
    let time = UNIX_EPOCH + Duration::from_millis(millis);
    file.set_times(FileTimes::new().set_modified(time)).expect("set mtime");
}

fn build_tree(root: &Path, rows: &[TreeRow]) {
    for row in rows {
        if row.kind == "dir" {
            fs::create_dir_all(root.join(&row.path)).expect("create dir");
        }
    }
    for row in rows {
        if row.kind == "file" {
            let path = root.join(&row.path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create parent dir");
            }
            let content =
                if row.content_or_target == "-" { "" } else { row.content_or_target.as_str() };
            fs::write(&path, content).expect("write file");
        }
    }
    for row in rows {
        if row.kind == "symlink" {
            symlink(&row.content_or_target, root.join(&row.path)).expect("create symlink");
        }
    }
    for row in rows {
        if row.kind == "file" {
            if let Some(millis) = row.mtime_ms {
                set_mtime(&root.join(&row.path), millis);
            }
        }
    }
    let mut dirs: Vec<&TreeRow> = rows.iter().filter(|row| row.kind == "dir").collect();
    dirs.sort_by_key(|row| std::cmp::Reverse(row.path.len()));
    for row in dirs {
        if let Some(millis) = row.mtime_ms {
            set_mtime(&root.join(&row.path), millis);
        }
    }
    for row in rows {
        if row.kind != "symlink" {
            fs::set_permissions(root.join(&row.path), Permissions::from_mode(row.mode))
                .expect("set mode");
        }
    }
}

fn local_file(path: &Path) -> FileHandle {
    let location = path.to_str().expect("utf-8 path");
    FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
}

fn normalize_path(value: &str, root: &Path) -> String {
    let mut out = value.to_owned();
    let real_root = fs::canonicalize(root).expect("canonical root");
    out = out.replace(&real_root.to_string_lossy().into_owned(), "<ROOT>");
    out = out.replace(&root.to_string_lossy().into_owned(), "<ROOT>");
    let parent = root.parent().expect("root parent");
    let real_parent = fs::canonicalize(parent).expect("canonical temp");
    out = out.replace(&real_parent.to_string_lossy().into_owned(), "<TMP>");
    out = out.replace(&parent.to_string_lossy().into_owned(), "<TMP>");
    out
}

fn golden_lines(relative: &str) -> Vec<String> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines().filter(|line| !line.starts_with('#')).map(str::to_owned).collect()
}

const fn flag(value: bool) -> &'static str {
    if value { "1" } else { "0" }
}

fn build_fixture_tree() -> (TempDir, PathBuf, Vec<TreeRow>) {
    let rows = parse_tree();
    let dir = TempDir::new("local-fixture").expect("create temp dir");
    let root = dir.path().join("root");
    fs::create_dir(&root).expect("create root");
    build_tree(&root, &rows);
    (dir, root, rows)
}

#[test]
fn local_fixture__listing_tree__matches_java_listing() {
    let (_dir, root, _rows) = build_fixture_tree();
    let root_handle = local_file(&root);
    let mut children = root_handle.children().expect("list children");
    children.sort_by(|left, right| java_string_compare(left.name(), right.name()));

    let mut actual = String::from(
        "name\tdir\tsymlink\thidden\texists\tsize\tdate_ms\tperms\tperm_int\tperm_mask\n",
    );
    for child in children {
        let is_dir = child.is_directory();
        let size = if is_dir { "-".to_owned() } else { child.size().to_string() };
        writeln!(
            actual,
            "{}\t{}\t{}\t{}\t{}\t{size}\t{}\t{}\t{:04o}\t{:04o}",
            child.name(),
            flag(is_dir),
            flag(child.is_symlink()),
            flag(child.is_hidden()),
            flag(child.exists()),
            child.date(),
            child.permissions_string(),
            child.permissions().int_value(),
            child.permissions().mask().int_value(),
        )
        .expect("write listing row");
    }
    let expected = golden_lines("listing/listing.tsv").join("\n") + "\n";
    assert_eq!(actual, expected);
}

#[test]
fn local_fixture__methods__match_java_local_fixture() {
    let (_dir, root, rows) = build_fixture_tree();
    let mut rel_paths: Vec<String> = rows.iter().map(|row| row.path.clone()).collect();
    rel_paths.sort_by(|left, right| java_string_compare(left, right));

    let mut cases = vec![".".to_owned()];
    cases.extend(rel_paths);

    let mut actual = String::from(
        "path\tname\tabsolute_path\tabsolute_path_no_append\tcanonical_path\tseparator\t\
         is_root\tis_browsable\tis_archive\tis_system\tcan_read\tis_hidden\tis_directory\t\
         is_symlink\tperm_int\tperm_mask\tperms\tchangeable_mask\texists\tparent_absolute\troot_url\n",
    );
    for rel in cases {
        let path = if rel == "." { root.clone() } else { root.join(&rel) };
        let handle = local_file(&path);
        let parent = handle.parent().map_or_else(
            || "-".to_owned(),
            |parent| normalize_path(&parent.absolute_path(), &root),
        );
        let root_url = handle.root().expect("root").url().to_string_with(false, false);
        writeln!(
            actual,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:04o}\t{:04o}\t{}\t{:04o}\t{}\t{}\t{}",
            rel,
            handle.name(),
            normalize_path(&handle.absolute_path(), &root),
            normalize_path(&handle.absolute_path_with(false), &root),
            normalize_path(&handle.canonical_path(), &root),
            handle.separator(),
            flag(handle.is_root()),
            flag(handle.is_directory() || handle.is_archive()),
            flag(handle.is_archive()),
            flag(handle.is_system()),
            flag(handle.can_read()),
            flag(handle.is_hidden()),
            flag(handle.is_directory()),
            flag(handle.is_symlink()),
            handle.permissions().int_value(),
            handle.permissions().mask().int_value(),
            handle.permissions_string(),
            handle.changeable_permissions().int_value(),
            flag(handle.exists()),
            parent,
            root_url,
        )
        .expect("write local row");
    }
    let expected = golden_lines("local/local.tsv").join("\n") + "\n";
    assert_eq!(actual, expected);
}

#[test]
fn local_fixture__change_permission__matches_java_modes() {
    let dir = TempDir::new("local-perm-ops").expect("temp dir");
    let file = dir.path().join("perm-ops.txt");
    fs::write(&file, b"x").expect("write");
    let handle = local_file(&file);

    let mut actual = String::from("case_id\taccess\ttype\tenabled\tstatus\tmode\n");
    for line in golden_lines("local/permissions_ops.tsv").into_iter().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 6, "permissions_ops row: {line}");
        let access = match cols[1] {
            "USER" => PermissionAccess::User,
            "GROUP" => PermissionAccess::Group,
            "OTHER" => PermissionAccess::Other,
            other => panic!("unexpected access: {other}"),
        };
        let permission = match cols[2] {
            "READ" => PermissionType::Read,
            "WRITE" => PermissionType::Write,
            "EXECUTE" => PermissionType::Execute,
            other => panic!("unexpected type: {other}"),
        };
        let enabled = cols[3] == "1";
        fs::set_permissions(&file, Permissions::from_mode(0o644)).expect("reset mode");
        let status = if handle.change_permission(access, permission, enabled).is_ok() {
            "ok"
        } else {
            "err"
        };
        let mode = fs::metadata(&file).expect("metadata").permissions().mode() & 0o777;
        writeln!(
            actual,
            "{}\t{}\t{}\t{}\t{status}\t{mode:04o}",
            cols[0], cols[1], cols[2], cols[3]
        )
        .expect("write permissions row");
    }
    let expected = golden_lines("local/permissions_ops.tsv").join("\n") + "\n";
    assert_eq!(actual, expected);
}
