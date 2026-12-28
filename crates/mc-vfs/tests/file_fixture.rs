//! Golden-фикстуры `mc-vfs` для `AbstractFile` (`docs/fixtures/file/`).
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_testkit::fixture_path;
use mc_vfs::{DummyFile, FileHandle, FileUrl, SchemeRegistry, java_string_compare};
use std::fs;
use std::sync::Arc;

fn fixture_rows(relative: &str) -> Vec<String> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines().filter(|line| !line.starts_with('#')).skip(1).map(str::to_owned).collect()
}

fn registry() -> SchemeRegistry {
    SchemeRegistry::with_builtin_handlers("/home/fixture")
}

fn escape_field(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

fn field(value: Option<&str>) -> String {
    match value {
        None => "-".to_owned(),
        Some("") => "<empty>".to_owned(),
        Some(text) => escape_field(text),
    }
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

fn input_from_field(value: &str) -> String {
    if value == "<empty>" { String::new() } else { unescape_field(value) }
}

fn fixture_file(location: &str, props: &str) -> FileHandle {
    let mut url = FileUrl::parse(location, &registry()).expect("parse fixture url");
    if props != "-" && !props.is_empty() {
        for pair in props.split(',') {
            let (key, value) = pair.split_once('=').expect("property pair");
            url.set_property(key, Some(value));
        }
    }
    FileHandle::new(Arc::new(DummyFile::new(url)))
}

fn sign_of(ordering: std::cmp::Ordering) -> String {
    match ordering {
        std::cmp::Ordering::Less => "-1".to_owned(),
        std::cmp::Ordering::Equal => "0".to_owned(),
        std::cmp::Ordering::Greater => "1".to_owned(),
    }
}

#[test]
fn file_methods_fixture__java_abstractfile_defaults__match() {
    let rows = fixture_rows("file/methods.tsv");
    assert_ne!(rows.len(), 0);
    for line in rows {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 21, "bad methods row: {line}");
        let location = input_from_field(cols[1]);
        let props = if cols[2] == "<empty>" { "" } else { cols[2] };
        let handle = fixture_file(&location, props);
        let actual = [
            field(Some(&location)),
            field(Some(props)),
            field(Some(handle.name())),
            field(handle.extension()),
            field(Some(handle.base_name())),
            field(Some(handle.name_without_extension())),
            field(Some(&handle.absolute_path())),
            field(Some(&handle.canonical_path())),
            field(Some(&handle.path())),
            field(Some(&handle.absolute_path_with(true))),
            field(Some(&handle.absolute_path_with(false))),
            field(Some(&handle.canonical_path_with(true))),
            field(Some(&handle.canonical_path_with(false))),
            field(Some(handle.separator())),
            u8::from(handle.is_hidden()).to_string(),
            u8::from(handle.can_read()).to_string(),
            u8::from(handle.is_root()).to_string(),
            u8::from(handle.is_browsable()).to_string(),
            field(Some(&handle.to_string())),
            handle.java_hash_code().to_string(),
        ];
        assert_eq!(actual.join("\t"), cols[1..].join("\t"), "{}", cols[0]);
    }
}

#[test]
fn file_pairs_fixture__equals_hash_and_java_compare_order__match() {
    let rows = fixture_rows("file/pairs.tsv");
    assert_ne!(rows.len(), 0);
    for line in rows {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 11, "bad pairs row: {line}");
        let left_location = input_from_field(cols[1]);
        let right_location = input_from_field(cols[2]);
        let left_props = if cols[3] == "-" { "-" } else { cols[3] };
        let right_props = if cols[4] == "-" { "-" } else { cols[4] };
        let left = fixture_file(&left_location, left_props);
        let right = fixture_file(&right_location, right_props);
        let actual = [
            u8::from(left == right).to_string(),
            u8::from(left.equals_canonical(&right)).to_string(),
            u8::from(left.java_hash_code() == right.java_hash_code()).to_string(),
            sign_of(java_string_compare(left.name(), right.name())),
            sign_of(left.compare_paths(&right)),
            sign_of(java_string_compare(&left.canonical_path(), &right.canonical_path())),
        ];
        assert_eq!(actual.join("\t"), cols[5..].join("\t"), "{}", cols[0]);
    }
}

#[test]
fn extensions_fixture__java_extension_of__match() {
    let rows = fixture_rows("file/extensions.tsv");
    assert_ne!(rows.len(), 0);
    for line in rows {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 3, "bad extensions row: {line}");
        let filename = input_from_field(cols[1]);
        assert_eq!(field(mc_vfs::extension_of(&filename)), cols[2], "{}", cols[0]);
    }
}
