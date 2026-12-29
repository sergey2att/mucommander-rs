//! Golden-фикстуры `mc-text` (этап 8.9): `docs/fixtures/text/*`.

use std::fs;

use mc_prefs::{MuPreference, Preferences};
use mc_testkit::{TempDir, fixture_path};
use mc_translator::{Locale, Translator};

use crate::date::{CustomDateFormat, replace_date_separator};
use crate::duration::format_duration;
use crate::size::{format_size, get_unit_bytes, get_unit_string};

fn fixture_rows(relative: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .map(|line| line.split('\t').map(unescape_field).collect())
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

fn english() -> Translator {
    Translator::bundled(&Locale::english()).expect("translator")
}

/// Пустая строка в TSV записывается как `<empty>` (`field` в `Fixtures.java`).
fn field_value(value: &str) -> String {
    if value == "<empty>" { String::new() } else { value.to_owned() }
}

#[test]
fn duration_fixture__java_duration_format__matches() {
    let rows = fixture_rows("text/duration.tsv");
    assert_eq!(rows.len(), 14);
    let translator = english();
    for row in rows {
        let ms: i64 = row[1].parse().expect("duration ms");
        assert_eq!(format_duration(ms, &translator), row[2], "case {}", row[0]);
    }
}

#[test]
fn size_format_fixture__java_size_format__matches() {
    let rows = fixture_rows("text/size_format.tsv");
    assert!(rows.len() >= 25, "unexpected fixture size {}", rows.len());
    let translator = english();
    for row in rows {
        let size: i64 = row[1].parse().expect("size");
        let format: u32 = row[2].parse().expect("format mask");
        assert_eq!(format_size(size, format, &translator), row[3], "case {}", row[0]);
    }
}

#[test]
fn size_units_fixture__java_unit_strings_and_bytes__match() {
    let rows = fixture_rows("text/size_units.tsv");
    let translator = english();
    for row in rows {
        let unit: u32 = row[2].parse().expect("unit");
        match row[1].as_str() {
            "unit_string" => {
                let speed = row[3] == "1";
                assert_eq!(
                    get_unit_string(unit, speed, &translator),
                    field_value(&row[4]),
                    "case {}",
                    row[0]
                );
            }
            "unit_bytes" => {
                assert_eq!(
                    get_unit_bytes(unit).to_string(),
                    field_value(&row[4]),
                    "case {}",
                    row[0]
                );
            }
            other => panic!("unknown operation {other}"),
        }
    }
}

#[test]
fn date_fixture__java_custom_date_format__matches() {
    let dir = TempDir::new("text-date-fixture").expect("temp dir");
    let preferences = Preferences::new(dir.path().join("preferences.xml")).expect("prefs");
    let rows = fixture_rows("text/date_format.tsv");
    assert!(rows.len() >= 20, "unexpected fixture size {}", rows.len());
    for row in rows {
        preferences.set_string(MuPreference::DateFormat, &row[1]);
        preferences.set_string(MuPreference::DateSeparator, &row[2]);
        preferences.set_string(MuPreference::TimeFormat, &row[3]);
        let format = CustomDateFormat::from_preferences(&preferences);
        let date_ms: i64 = row[4].parse().expect("date ms");
        assert_eq!(format.format_with_offset(date_ms, 0), row[5], "case {}", row[0]);
    }
}

#[test]
fn date_separator_fixture__java_replace_date_separator__matches() {
    let rows = fixture_rows("text/date_separator.tsv");
    for row in rows {
        let separator = match row[2].as_str() {
            "<null>" => None,
            "<empty>" => Some(""),
            other => Some(other),
        };
        assert_eq!(replace_date_separator(&row[1], separator), row[3], "case {}", row[0]);
    }
}
