//! Golden-фикстуры `mc-encoding` (этап 8.3): `docs/fixtures/encoding/*`.

use std::fs;

use mc_testkit::fixture_path;

use crate::charset::{Charset, available_charsets};
use crate::preferences::{DEFAULT_PREFERRED_ENCODINGS, default_preferred_encodings};

fn fixture_rows(relative: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect()
}

fn parse_hex(value: &str) -> Vec<u8> {
    (0..value.len() / 2)
        .map(|index| u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).expect("hex"))
        .collect()
}

fn format_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[test]
fn defaults_fixture__java_support_and_canonical_names__match() {
    let rows = fixture_rows("encoding/defaults.tsv");
    let mut fixture_defaults = Vec::new();
    for row in rows {
        let case_id = &row[0];
        let name = &row[1];
        let supported = row[2] == "true";
        let canonical = &row[3];
        assert_eq!(Charset::is_supported(name), supported, "case {case_id} supported {name}");
        if supported {
            assert_eq!(
                Charset::for_name(name).expect("supported").name(),
                canonical,
                "case {case_id}"
            );
        }
        if row[4] == "true" {
            fixture_defaults.push(name.clone());
        }
    }
    assert_eq!(fixture_defaults, DEFAULT_PREFERRED_ENCODINGS);
    assert_eq!(default_preferred_encodings(), DEFAULT_PREFERRED_ENCODINGS);
    let available = available_charsets();
    for encoding in DEFAULT_PREFERRED_ENCODINGS {
        assert!(available.contains(&encoding), "available missing {encoding}");
    }
}

#[test]
fn charsets_fixture__java_encode_and_decode__match() {
    let rows = fixture_rows("encoding/charsets.tsv");
    assert!(rows.len() > 100, "unexpected fixture size");
    let mut mismatches = Vec::new();
    for row in rows {
        let case_id = &row[0];
        let encoding = &row[1];
        let operation = &row[2];
        let input = parse_hex(&row[3]);
        let expected = parse_hex(&row[4]);
        assert_eq!(row[5], "ok");
        let charset =
            Charset::for_name(encoding).unwrap_or_else(|| panic!("unsupported {encoding}"));
        let actual = match operation.as_str() {
            "encode" => {
                let text = String::from_utf8(input).expect("utf8 input");
                format_hex(&charset.encode(&text))
            }
            "decode" => format_hex(charset.decode(&input).as_bytes()),
            other => panic!("unknown operation {other}"),
        };
        let exp = format_hex(&expected);
        if actual != exp {
            mismatches.push(format!("{case_id} {encoding} {operation}: left={actual} right={exp}"));
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}
