//! Golden-сверка абстракции архива с Java-оригиналом (этап 5.1):
//! `docs/fixtures/archives/{formats,normalize,entries,tree_nodes,tree_find}.tsv`.

use std::fs;

use mc_testkit::fixture_path;
use mc_vfs::{FilePermissions, PermissionBits, SimpleFilePermissions};

use crate::entry::ArchiveEntry;
use crate::format::{ArchiverFormat, normalize_entry_path};
use crate::tree::ArchiveEntryTree;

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

fn optional_field(value: &str) -> Option<String> {
    if value == "-" { None } else { Some(unescape_field(value)) }
}

fn flag(value: &str) -> bool {
    value == "1"
}

#[test]
fn formats_fixture__archiver_table__matches_java() {
    let rows = fixture_rows("archives/formats.tsv");
    assert_eq!(rows.len(), 8);
    for cols in rows {
        assert_eq!(cols.len(), 8, "row: {cols:?}");
        let format = ArchiverFormat::from_java_id(cols[0].parse().expect("id")).expect("format");
        assert_eq!(format.name(), cols[1]);
        assert_eq!(format.extension(), cols[2]);
        assert_eq!(format.supports_many_entries(), flag(&cols[3]));
        assert_eq!(format.supports_comment(), flag(&cols[4]));
        assert_eq!(format.supports_password(), flag(&cols[5]));
        assert_eq!(ArchiverFormat::single_entry_formats().contains(&format), flag(&cols[6]));
        assert_eq!(ArchiverFormat::many_entries_formats().contains(&format), flag(&cols[7]));
    }
}

#[test]
fn normalize_fixture__entry_paths__match_java() {
    for cols in fixture_rows("archives/normalize.tsv") {
        assert_eq!(cols.len(), 4, "row: {cols:?}");
        let path = unescape_field(&cols[1]);
        let directory = flag(&cols[2]);
        let expected = unescape_field(&cols[3]);
        assert_eq!(normalize_entry_path(&path, directory), expected, "case {}", cols[0]);
    }
}

#[test]
fn entries_fixture__archive_entry__matches_java() {
    let rows = fixture_rows("archives/entries.tsv");
    assert_eq!(rows.len(), 7);
    for cols in rows {
        assert_eq!(cols.len(), 16, "row: {cols:?}");
        let case_id = cols[0].as_str();
        let entry = match case_id {
            "e0" => ArchiveEntry::new("top.txt", false, 1_700_000_000_000, 42, true),
            "e1" => ArchiveEntry::new("dir/", true, 1_700_000_001_000, 0, true),
            "e2" => ArchiveEntry::new("dir/sub/file.bin", false, 10, -1, false),
            "e3" => {
                let mut entry = ArchiveEntry::new("custom.txt", false, 5, 6, true);
                entry.set_permissions(SimpleFilePermissions::new(0o640));
                entry.set_owner(Some("alice".to_owned()));
                entry.set_group(Some("staff".to_owned()));
                entry.set_symlink(true);
                entry.set_link_target(Some("target.txt".to_owned()));
                entry.set_date(7);
                entry.set_size(8);
                entry.set_path("renamed/custom.txt");
                entry
            }
            "e4" => ArchiveEntry::new("папка/файл.txt", false, 0, 0, true),
            "e5" => ArchiveEntry::new("a//b", false, 0, 0, true),
            "e6" => ArchiveEntry::new("./a", false, 0, 0, true),
            other => panic!("unknown case {other}"),
        };
        assert_eq!(entry.path(), unescape_field(&cols[1]), "case {case_id} path");
        assert_eq!(entry.exists(), flag(&cols[5]), "case {case_id} exists");
        assert_eq!(entry.is_directory(), flag(&cols[2]), "case {case_id} dir");
        assert_eq!(entry.date().to_string(), cols[3], "case {case_id} date");
        assert_eq!(entry.size().to_string(), cols[4], "case {case_id} size");
        assert_eq!(
            entry.permissions().int_value(),
            i32::from_str_radix(&cols[6], 8).expect("perm")
        );
        assert_eq!(
            entry.permissions().mask().int_value(),
            i32::from_str_radix(&cols[7], 8).expect("mask")
        );
        assert_eq!(entry.owner().map(str::to_owned), optional_field(&cols[8]));
        assert_eq!(entry.group().map(str::to_owned), optional_field(&cols[9]));
        assert_eq!(entry.is_symlink(), flag(&cols[10]));
        assert_eq!(entry.link_target().map(str::to_owned), optional_field(&cols[11]));
        assert_eq!(entry.name(), unescape_field(&cols[12]));
        assert_eq!(entry.depth().to_string(), cols[13]);
        let slash_comparison =
            ArchiveEntry::new(format!("{}/", entry.path()), entry.is_directory(), 0, 0, true);
        assert_eq!(entry == slash_comparison, flag(&cols[14]), "case {case_id} equals slash");
        let other = ArchiveEntry::new("other", false, 0, 0, true);
        assert_eq!(entry == other, flag(&cols[15]), "case {case_id} equals other");
    }
}

fn build_tree() -> ArchiveEntryTree {
    let mut tree = ArchiveEntryTree::new();
    let entries = [
        ArchiveEntry::new("dir/hello.txt", false, 10, 2, true),
        ArchiveEntry::new("dir/sub/deep.txt", false, 20, 3, true),
        ArchiveEntry::new("dir/", true, 99, 0, false),
        ArchiveEntry::new("top.txt", false, 30, 1, true),
        ArchiveEntry::new("dup.txt", false, 40, 4, true),
        ArchiveEntry::new("dup.txt", false, 41, 5, true),
        ArchiveEntry::new("ghost/child.txt", false, 50, 6, true),
    ];
    for entry in entries {
        tree.add_archive_entry(entry);
    }
    tree
}

fn collect_nodes(tree: &ArchiveEntryTree, path: &str, rows: &mut Vec<Vec<String>>) {
    let Some(children) = tree.children_of(path) else {
        return;
    };
    let children: Vec<ArchiveEntry> = children.into_iter().cloned().collect();
    for entry in children {
        rows.push(vec![
            entry.path().to_owned(),
            if entry.is_directory() { "1" } else { "0" }.to_owned(),
            if entry.exists() { "1" } else { "0" }.to_owned(),
            entry.date().to_string(),
            entry.size().to_string(),
        ]);
        collect_nodes(tree, entry.path(), rows);
    }
}

#[test]
fn tree_nodes_fixture__tree_structure__matches_java() {
    let tree = build_tree();
    let mut actual = Vec::new();
    collect_nodes(&tree, "", &mut actual);
    let expected: Vec<Vec<String>> = fixture_rows("archives/tree_nodes.tsv");
    assert_eq!(actual, expected);
}

#[test]
fn tree_find_fixture__lookups__match_java() {
    let tree = build_tree();
    for cols in fixture_rows("archives/tree_find.tsv") {
        assert_eq!(cols.len(), 5, "row: {cols:?}");
        let probe = unescape_field(&cols[0]);
        match tree.find_entry(&probe) {
            Some(entry) => {
                assert_eq!(entry.path(), unescape_field(&cols[1]), "probe {probe:?}");
                assert_eq!(entry.is_directory(), flag(&cols[2]), "probe {probe:?}");
                assert_eq!(entry.date().to_string(), cols[3], "probe {probe:?}");
                assert_eq!(entry.size().to_string(), cols[4], "probe {probe:?}");
            }
            None => assert_eq!(cols[1], "-", "probe {probe:?} should be missing"),
        }
    }
}
