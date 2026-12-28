//! Golden-фикстуры этапа 4.8 (`docs/fixtures/util/`), снятые с Java-оригинала.

use std::collections::BTreeSet;
use std::fs;
use std::sync::Arc;

use mc_testkit::fixture_path;

use super::file_comparator::{Criterion, FileComparator, Mode};
use super::path_tokenizer::PathTokenizer;
use super::path_utils;
use crate::file::FileHandle;
use crate::file_url::FileUrl;
use crate::mac_os_system_folder::{self, MacOsSystemFolder};
use crate::mime_types::mime_type;
use crate::permissions::SimpleFilePermissions;
use crate::scheme::SchemeRegistry;
use crate::test_support::CountingFile;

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

fn optional_field(value: &str) -> Option<String> {
    if value == "-" { None } else { Some(text_field(value)) }
}

fn flag(value: bool) -> &'static str {
    if value { "1" } else { "0" }
}

#[test]
fn path_utils_fixture__operations__match_java() {
    let rows = fixture_rows("util/path_utils.tsv");
    assert!(rows.len() > 1, "fixture must have data rows");
    for cols in rows {
        assert_eq!(cols.len(), 7, "row: {cols:?}");
        let case_id = &cols[0];
        let operation = cols[1].as_str();
        let a = optional_field(&cols[2]);
        let b = optional_field(&cols[3]);
        let separator = optional_field(&cols[4]);
        let count =
            if cols[5] == "-" { None } else { Some(cols[5].parse::<i32>().expect("count")) };
        let expected = text_field(&cols[6]);
        let actual = match operation {
            "remove_leading_separator" => {
                path_utils::remove_leading_separator(a.as_deref().expect("a")).to_owned()
            }
            "remove_leading_separator_with" => path_utils::remove_leading_separator_with(
                a.as_deref().expect("a"),
                separator.as_deref().expect("separator"),
            )
            .to_owned(),
            "remove_trailing_separator" => {
                path_utils::remove_trailing_separator(a.as_deref().expect("a")).to_owned()
            }
            "remove_trailing_separator_with" => path_utils::remove_trailing_separator_with(
                a.as_deref().expect("a"),
                separator.as_deref().expect("separator"),
            )
            .to_owned(),
            "path_equals" => flag(path_utils::path_equals(
                a.as_deref(),
                b.as_deref(),
                separator.as_deref().expect("separator"),
            ))
            .to_owned(),
            "get_path_hash_code" => path_utils::get_path_hash_code(
                a.as_deref().expect("a"),
                separator.as_deref().expect("separator"),
            )
            .to_string(),
            "remove_leading_fragments" => path_utils::remove_leading_fragments(
                a.as_deref().expect("a"),
                separator.as_deref().unwrap_or(""),
                count.expect("count"),
            ),
            "get_depth" => path_utils::get_depth(
                a.as_deref().expect("a"),
                separator.as_deref().expect("separator"),
            )
            .to_string(),
            other => panic!("unknown operation {other} in {case_id}"),
        };
        assert_eq!(actual, expected, "case {case_id} ({operation})");
    }
}

#[test]
fn path_tokenizer_fixture__tokens__match_java() {
    let rows = fixture_rows("util/path_tokenizer.tsv");
    assert!(rows.len() > 1, "fixture must have data rows");
    for cols in rows {
        assert_eq!(cols.len(), 7, "row: {cols:?}");
        let case_id = &cols[0];
        let path = text_field(&cols[1]);
        let separators = text_field(&cols[2]);
        let reverse = cols[3] == "1";
        let expected_last = text_field(&cols[4]);
        let expected_current = text_field(&cols[5]);
        let expected_tokens = text_field(&cols[6]);

        let mut tokenizer = PathTokenizer::with_options(&path, &separators, reverse);
        assert_eq!(tokenizer.last_separator(), expected_last, "case {case_id} initial last");
        assert_eq!(tokenizer.current_path(), expected_current, "case {case_id} initial current");
        let mut actual = String::new();
        while tokenizer.has_more_filenames() {
            let name = tokenizer.next_filename().expect("next filename");
            if !actual.is_empty() {
                actual.push(';');
            }
            actual.push_str(&name);
            actual.push('|');
            actual.push_str(tokenizer.last_separator());
            actual.push('|');
            actual.push_str(tokenizer.current_path());
        }
        assert_eq!(actual, expected_tokens, "case {case_id} tokens");
        assert_eq!(tokenizer.next_filename(), None, "case {case_id} exhausted");
    }
}

struct ComparatorSpec {
    name: &'static str,
    directory: bool,
    size: i64,
    date: i64,
    permissions: i32,
    owner: Option<&'static str>,
    group: Option<&'static str>,
}

fn comparator_specs() -> [ComparatorSpec; 11] {
    [
        ComparatorSpec {
            name: "alpha.txt",
            directory: false,
            size: 500,
            date: 1000,
            permissions: 0o644,
            owner: Some("alice"),
            group: Some("staff"),
        },
        ComparatorSpec {
            name: "beta.txt",
            directory: false,
            size: 100,
            date: 2000,
            permissions: 0o600,
            owner: Some("Bob"),
            group: Some("staff"),
        },
        ComparatorSpec {
            name: "gamma.md",
            directory: false,
            size: 100,
            date: 1000,
            permissions: 0o755,
            owner: Some("charlie"),
            group: Some("users"),
        },
        ComparatorSpec {
            name: "delta.bin",
            directory: false,
            size: -1,
            date: 500,
            permissions: 0o644,
            owner: None,
            group: Some("staff"),
        },
        ComparatorSpec {
            name: "data.csv",
            directory: false,
            size: 50,
            date: 1500,
            permissions: 0o644,
            owner: Some("alice"),
            group: Some("users"),
        },
        ComparatorSpec {
            name: "file1.txt",
            directory: false,
            size: 50,
            date: 1500,
            permissions: 0o644,
            owner: Some("alice"),
            group: Some("staff"),
        },
        ComparatorSpec {
            name: "file2.txt",
            directory: false,
            size: 50,
            date: 1500,
            permissions: 0o644,
            owner: Some("alice"),
            group: Some("staff"),
        },
        ComparatorSpec {
            name: "file10.txt",
            directory: false,
            size: 50,
            date: 1500,
            permissions: 0o644,
            owner: Some("alice"),
            group: Some("staff"),
        },
        ComparatorSpec {
            name: "file02.txt",
            directory: false,
            size: 50,
            date: 1500,
            permissions: 0o644,
            owner: Some("alice"),
            group: Some("staff"),
        },
        ComparatorSpec {
            name: "adir",
            directory: true,
            size: 999,
            date: 3000,
            permissions: 0o755,
            owner: Some("alice"),
            group: Some("staff"),
        },
        ComparatorSpec {
            name: "bdir",
            directory: true,
            size: 10,
            date: 4000,
            permissions: 0o700,
            owner: Some("bob"),
            group: Some("staff"),
        },
    ]
}

fn comparator_files() -> Vec<FileHandle> {
    let registry = SchemeRegistry::with_builtin_handlers("");
    comparator_specs()
        .into_iter()
        .map(|spec| {
            let url = FileUrl::parse(&format!("file:///probe/{}", spec.name), &registry)
                .expect("probe url");
            let file = CountingFile::new(url, true)
                .with_directory(spec.directory)
                .with_size(spec.size)
                .with_permissions(SimpleFilePermissions::with_mask(spec.permissions, 0o777))
                .with_owner(spec.owner)
                .with_group(spec.group);
            let file = Arc::new(file);
            file.set_date(spec.date);
            FileHandle::new(file)
        })
        .collect()
}

#[test]
fn comparator_fixture__sorted_orders__match_java() {
    let rows = fixture_rows("util/comparator.tsv");
    assert!(rows.len() > 1, "fixture must have data rows");
    for cols in rows {
        assert_eq!(cols.len(), 7, "row: {cols:?}");
        let case_id = &cols[0];
        let criterion = match cols[1].as_str() {
            "NAME" => Criterion::Name,
            "SIZE" => Criterion::Size,
            "DATE" => Criterion::Date,
            "EXTENSION" => Criterion::Extension,
            "PERMISSIONS" => Criterion::Permissions,
            "OWNER" => Criterion::Owner,
            "GROUP" => Criterion::Group,
            other => panic!("unknown criterion {other}"),
        };
        let ascending = cols[2] == "1";
        let directories_first = cols[3] == "1";
        let mode = match cols[4].as_str() {
            "NATURAL" => Mode::Natural,
            "LEXICOGRAPHIC" => Mode::Lexicographic,
            other => panic!("unknown mode {other}"),
        };
        let custom_name = cols[5] == "1";
        let expected = text_field(&cols[6]);

        let mut comparator =
            FileComparator::new(criterion, ascending, directories_first).with_mode(mode);
        if custom_name {
            comparator = comparator.with_name_func(|file| file.name().replace('.', "z"));
        }
        let mut files = comparator_files();
        comparator.sort(&mut files);
        let actual = files.iter().map(|file| file.name().to_owned()).collect::<Vec<_>>().join("|");
        assert_eq!(actual, expected, "case {case_id}");
    }
}

#[test]
fn mime_types_fixture__mime_types__match_java() {
    let rows = fixture_rows("util/mime_types.tsv");
    assert!(rows.len() > 1, "fixture must have data rows");
    let registry = SchemeRegistry::with_builtin_handlers("");
    for cols in rows {
        assert_eq!(cols.len(), 4, "row: {cols:?}");
        let case_id = &cols[0];
        let name = text_field(&cols[1]);
        let directory = cols[2] == "1";
        let expected = optional_field(&cols[3]);
        let url = FileUrl::parse(&format!("file:///probe/{name}"), &registry).expect("probe url");
        let file = CountingFile::new(url, true).with_directory(directory);
        let handle = FileHandle::new(Arc::new(file));
        let actual = mime_type(&handle).map(str::to_owned);
        assert_eq!(actual, expected, "case {case_id} ({name})");
    }
}

#[test]
fn macos_system_folders_fixture__paths__match_java() {
    let rows = fixture_rows("util/macos_system_folders.tsv");
    assert!(rows.len() > 1, "fixture must have data rows");
    let home = Some("/Users/fixture");
    let mut enum_paths = BTreeSet::new();
    for cols in rows {
        assert_eq!(cols.len(), 3, "row: {cols:?}");
        let path = text_field(&cols[0]);
        let is_system = cols[2] == "1";
        let actual = mac_os_system_folder::is_system_path_with_home(&path, home);
        assert_eq!(actual, is_system, "path {path} ({})", cols[1]);
        if cols[1] == "enum" {
            assert!(is_system, "enum path must be a system path: {path}");
            enum_paths.insert(path);
        }
    }
    let rust_paths: BTreeSet<String> =
        MacOsSystemFolder::ALL.iter().filter_map(|folder| folder.path(home)).collect();
    assert_eq!(rust_paths, enum_paths);
}
