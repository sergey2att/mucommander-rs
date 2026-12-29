//! Golden-фикстуры `mc-process` (этап 8.2): `docs/fixtures/process/*`.

use std::fs;

use mc_testkit::fixture_path;

use crate::listener::{AsyncProcessListener, ProcessListener};
use crate::runner::split_command;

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

fn input_field(value: &str) -> String {
    if value == "<empty>" { String::new() } else { unescape_field(value) }
}

#[test]
fn tokens_fixture__java_string_tokenizer__matches_split_command() {
    let rows = fixture_rows("process/tokens.tsv");
    assert_eq!(rows.len(), 11, "tokens fixture must contain all cases");
    for row in rows {
        let case_id = &row[0];
        let command = input_field(&row[1]);
        let expected: Vec<String> = if row[2] == "<empty>" {
            Vec::new()
        } else {
            unescape_field(&row[2]).split('|').map(str::to_owned).collect()
        };
        assert_eq!(split_command(&command), expected, "case {case_id}");
    }
}

#[test]
fn async_listener_fixture__java_behaviour__matches() {
    let rows = fixture_rows("process/async_listener.tsv");
    assert_eq!(rows.len(), 8, "async listener fixture must contain all cases");
    for row in rows {
        let case_id = &row[0];
        let return_value: i32 = row[1].parse().expect("return value");
        let output = input_field(&row[2]);
        let listener = AsyncProcessListener::new();
        if !output.is_empty() {
            listener.process_output(&output);
        }
        listener.process_died(return_value);
        let expected = match row[3].as_str() {
            "<none>" => None,
            other => Some(input_field(other)),
        };
        assert_eq!(listener.wait(), expected, "case {case_id}");
    }
}
