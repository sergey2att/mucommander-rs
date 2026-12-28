//! Golden-сверка `PathUtils.resolveDestination` с Java-оригиналом (этап 4.8,
//! `docs/fixtures/util/resolve.tsv`).
#![cfg(unix)]
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use std::fs;
use std::path::Path;
use std::sync::Arc;

use mc_testkit::{TempDir, fixture_path};
use mc_vfs::util::path_utils::{resolve_destination, resolve_destination_with_parent};
use mc_vfs::{FileHandle, SchemeRegistry};
use mc_vfs_local::{LocalFile, LocalProtocolProvider};

fn fixture_rows(relative: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect()
}

fn unescape_field(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('\\') | None => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

fn text_field(value: &str) -> String {
    if value == "<empty>" { String::new() } else { unescape_field(value) }
}

fn normalize_path(value: &str, root: &Path) -> String {
    let mut out = value.to_owned();
    let real_root = fs::canonicalize(root).expect("canonical root");
    out = out.replace(&real_root.to_string_lossy().into_owned(), "<ROOT>");
    out = out.replace(&root.to_string_lossy().into_owned(), "<ROOT>");
    let parent = root.parent().expect("root parent");
    let real_parent = fs::canonicalize(parent).expect("canonical parent");
    out = out.replace(&real_parent.to_string_lossy().into_owned(), "<TMP>");
    out = out.replace(&parent.to_string_lossy().into_owned(), "<TMP>");
    out
}

fn local_handle(path: &Path) -> FileHandle {
    let location = path.to_str().expect("utf-8 path");
    FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
}

#[test]
fn resolve_fixture__destinations__match_java() {
    let root = TempDir::new("util-resolve").expect("temp dir");
    let folder_path = root.path().join("folder");
    fs::create_dir_all(folder_path.join("sub")).expect("create sub");
    fs::write(folder_path.join("existing.txt"), "x").expect("write existing");
    fs::write(folder_path.join("archive.zip"), "x").expect("write archive");

    let mut registry = SchemeRegistry::with_builtin_handlers("");
    LocalProtocolProvider::register(&mut registry);

    let base_folder = local_handle(&folder_path);
    let base_parent = base_folder.parent().expect("parent");
    let base_root = base_folder.root().expect("root");
    let root_string = root.path().to_string_lossy().into_owned();

    let rows = fixture_rows("util/resolve.tsv");
    assert!(rows.len() > 1, "fixture must have data rows");
    for cols in rows {
        assert_eq!(cols.len(), 8, "row: {cols:?}");
        let case_id = &cols[0];
        let input = text_field(&cols[1]).replace("<ROOT>", &root_string);
        let base = match cols[2].as_str() {
            "folder" => Some(&base_folder),
            "parent" => Some(&base_parent),
            "root" => Some(&base_root),
            "-" => None,
            other => panic!("unknown base {other}"),
        };
        let parent = match cols[3].as_str() {
            "folder" => Some(&base_folder),
            "-" => None,
            other => panic!("unknown parent {other}"),
        };
        let resolved = parent.map_or_else(
            || resolve_destination(&registry, &input, base),
            |parent| resolve_destination_with_parent(&registry, &input, base, Some(parent)),
        );

        let expected_status = cols[4].as_str();
        if expected_status == "none" {
            assert!(resolved.is_none(), "case {case_id}: expected none");
            assert_eq!(cols[5], "-", "case {case_id}: type");
            assert_eq!(cols[6], "-", "case {case_id}: dest");
            assert_eq!(cols[7], "-", "case {case_id}: folder");
            continue;
        }
        assert_eq!(expected_status, "ok", "case {case_id}: unknown status");
        let resolved = resolved.unwrap_or_else(|| panic!("case {case_id}: expected ok"));
        let actual_type = resolved.destination_type().as_str();
        let actual_dest = normalize_path(&resolved.destination_file().absolute_path(), root.path());
        let actual_folder =
            normalize_path(&resolved.destination_folder().absolute_path(), root.path());
        assert_eq!(actual_type, cols[5], "case {case_id}: type");
        assert_eq!(actual_dest, text_field(&cols[6]), "case {case_id}: dest");
        assert_eq!(actual_folder, text_field(&cols[7]), "case {case_id}: folder");
    }
}
