//! Golden-фикстуры `mc-vfs`, снятые с Java-оригинала (`docs/fixtures/url/`,
//! `docs/fixtures/canonizer/`).
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_testkit::fixture_path;
use mc_vfs::file_url::LOCALHOST;
use mc_vfs::{Credentials, DefaultPathCanonizer, FileUrl, PathCanonizer, SchemeRegistry};
use std::fs;

fn fixture_rows(relative: &str) -> Vec<String> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines().filter(|line| !line.starts_with('#')).skip(1).map(str::to_owned).collect()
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

fn actual_url_fields(url: &FileUrl) -> String {
    let parent = url.parent().map(|parent| parent.to_string());
    let realm = url.realm().to_string();
    let guest = url.guest_credentials();
    [
        field(Some(url.scheme())),
        field(url.host()),
        url.port().to_string(),
        field(Some(url.path())),
        field(url.filename()),
        field(url.query()),
        field(url.login()),
        field(url.password()),
        url.authentication_type().as_str().to_owned(),
        url.standard_port().to_string(),
        field(Some(url.path_separator())),
        field(guest.map(Credentials::login)),
        field(guest.map(Credentials::password)),
        field(Some(&url.to_string_with(false, false))),
        field(Some(&url.to_string_with(true, false))),
        field(Some(&url.to_string_with(true, true))),
        parent.as_deref().map_or_else(|| "-".to_owned(), |text| field(Some(text))),
        field(Some(&realm)),
    ]
    .join("\t")
}

#[test]
fn url_fixture__java_cases__match_parts_and_strings() {
    let registry = SchemeRegistry::with_builtin_handlers("/home/fixture");
    let rows = fixture_rows("url/urls.tsv");
    assert_ne!(rows.len(), 0);
    for line in rows {
        let cols: Vec<&str> = line.split('\t').collect();
        assert!(cols.len() >= 3, "bad fixture row: {line}");
        let case_id = cols[0];
        let input = input_from_field(cols[1]);
        let result = FileUrl::parse(&input, &registry);
        match cols[2] {
            "err" => {
                assert_eq!(cols.len(), 3, "{case_id}: err row has extra columns");
                assert!(result.is_err(), "{case_id}: expected error for {input:?}");
            }
            "ok" => {
                assert_eq!(cols.len(), 21, "{case_id}: expected 21 columns");
                let url = result.unwrap_or_else(|error| panic!("{case_id}: {input:?}: {error}"));
                assert_eq!(field(Some(&input)), cols[1], "{case_id}: input field");
                assert_eq!(actual_url_fields(&url), cols[3..].join("\t"), "{case_id}: {input:?}");
            }
            other => panic!("{case_id}: unknown status {other}"),
        }
    }
}

#[test]
fn codec_fixture__java_encoder_decoder__match() {
    let rows = fixture_rows("url/codec.tsv");
    assert_ne!(rows.len(), 0);
    for line in rows {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 5, "bad codec row: {line}");
        let input = input_from_field(cols[2]);
        assert_eq!(field(Some(&input)), cols[2], "{}: input", cols[0]);
        match cols[1] {
            "encode" => {
                let output = mc_vfs::url_codec::encode(&input);
                assert_eq!(cols[3], "ok", "{}", cols[0]);
                assert_eq!(field(Some(&output)), cols[4], "{}", cols[0]);
            }
            "decode" => {
                if let Ok(output) = mc_vfs::url_codec::decode(&input) {
                    assert_eq!(cols[3], "ok", "{}", cols[0]);
                    assert_eq!(field(Some(&output)), cols[4], "{}", cols[0]);
                } else {
                    assert_eq!(cols[3], "err", "{}", cols[0]);
                    assert_eq!(cols[4], field(Some("")), "{}", cols[0]);
                }
            }
            other => panic!("unknown codec operation: {other}"),
        }
    }
}

#[test]
fn canonizer_fixture__java_cases__match() {
    let rows = fixture_rows("canonizer/canonizer.tsv");
    assert_ne!(rows.len(), 0);
    for line in rows {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 5, "bad canonizer row: {line}");
        let tilde = if cols[2] == "-" { None } else { Some(cols[2]) };
        let canonizer = DefaultPathCanonizer::new(cols[1], tilde);
        assert_eq!(canonizer.canonize(cols[3]), cols[4], "{}", cols[0]);
    }
}

#[test]
fn url_fixture__local_host_constant__matches_java() {
    let registry = SchemeRegistry::with_builtin_handlers("/home/fixture");
    let url = FileUrl::parse("/tmp/file", &registry).expect("parse local");
    assert_eq!(url.host(), Some(LOCALHOST));
}
