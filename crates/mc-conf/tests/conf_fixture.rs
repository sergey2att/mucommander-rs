//! Golden-фикстуры модели `mc-conf`, снятые с Java-оригинала.
//!
//! `docs/fixtures/conf/values.tsv` проверяет разбор и форматирование значений
//! (`Configuration`, `ValueList`), `docs/fixtures/conf/operations.tsv` —
//! операции над деревом и последовательность событий `ConfigurationEvent`.
//! Эталон переснимается `scripts/gen-fixtures.sh` (режим `conf`).
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_conf::{ConfError, Configuration, ConfigurationEvent, ValueList};
use mc_testkit::fixture_path;
use std::fmt::Write as _;
use std::fs;
use std::sync::mpsc::Receiver;

fn golden_rows(relative: &str) -> String {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines().filter(|line| !line.starts_with('#')).collect::<Vec<_>>().join("\n") + "\n"
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

const fn bool_text(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn describe(value: Option<String>) -> String {
    match value {
        None => "<none>".to_owned(),
        Some(text) if text.is_empty() => "<empty>".to_owned(),
        Some(text) => text,
    }
}

fn join_tokens(list: &ValueList) -> String {
    if list.is_empty() {
        "<empty>".to_owned()
    } else {
        list.iter().map(String::as_str).collect::<Vec<_>>().join("|")
    }
}

fn fmt_f32(value: f32) -> String {
    let scratch = Configuration::new();
    scratch.set_float_variable("v", value);
    scratch.get_variable("v").expect("stored float")
}

fn fmt_f64(value: f64) -> String {
    let scratch = Configuration::new();
    scratch.set_double_variable("v", value);
    scratch.get_variable("v").expect("stored double")
}

fn int_text(result: Result<i32, ConfError>) -> String {
    result.map_or_else(|_| "err".to_owned(), |value| value.to_string())
}

fn long_text(result: Result<i64, ConfError>) -> String {
    result.map_or_else(|_| "err".to_owned(), |value| value.to_string())
}

fn float_text(result: Result<f32, ConfError>) -> String {
    result.map_or_else(|_| "err".to_owned(), fmt_f32)
}

fn double_text(result: Result<f64, ConfError>) -> String {
    result.map_or_else(|_| "err".to_owned(), fmt_f64)
}

fn value_result(kind: &str, input: &str, separator: &str) -> String {
    match kind {
        "int_parse" => {
            let conf = Configuration::new();
            conf.set_variable("v", input);
            int_text(conf.get_integer_variable("v"))
        }
        "int_missing" => int_text(Configuration::new().get_integer_variable("v")),
        "long_parse" => {
            let conf = Configuration::new();
            conf.set_variable("v", input);
            long_text(conf.get_long_variable("v"))
        }
        "long_missing" => long_text(Configuration::new().get_long_variable("v")),
        "float_parse" => {
            let conf = Configuration::new();
            conf.set_variable("v", input);
            float_text(conf.get_float_variable("v"))
        }
        "float_missing" => float_text(Configuration::new().get_float_variable("v")),
        "double_parse" => {
            let conf = Configuration::new();
            conf.set_variable("v", input);
            double_text(conf.get_double_variable("v"))
        }
        "double_missing" => double_text(Configuration::new().get_double_variable("v")),
        "float_format" => {
            let value = input.parse::<f32>().expect("f32 input");
            let conf = Configuration::new();
            conf.set_float_variable("v", value);
            conf.get_variable("v").expect("stored float")
        }
        "double_format" => {
            let value = input.parse::<f64>().expect("f64 input");
            let conf = Configuration::new();
            conf.set_double_variable("v", value);
            conf.get_variable("v").expect("stored double")
        }
        "bool_parse" => {
            let conf = Configuration::new();
            conf.set_variable("v", input);
            bool_text(conf.get_boolean_variable("v")).to_owned()
        }
        "bool_missing" => bool_text(Configuration::new().get_boolean_variable("v")).to_owned(),
        "bool_format" => {
            let conf = Configuration::new();
            conf.set_boolean_variable("v", input == "true");
            conf.get_variable("v").expect("stored bool")
        }
        "list_split" => join_tokens(&ValueList::parse(input, separator)),
        "list_join" => {
            let tokens = if input == "<empty>" {
                Vec::new()
            } else {
                input.split('|').map(str::to_owned).collect()
            };
            let joined = ValueList::join(&tokens, separator);
            if joined.is_empty() { "<empty>".to_owned() } else { joined }
        }
        other => panic!("unknown value kind: {other}"),
    }
}

#[test]
fn values_fixture__conversions__match_java_golden() {
    let text = fs::read_to_string(fixture_path("conf/values.tsv")).expect("read values.tsv");
    let mut out = String::from("case_id\tkind\tinput\tseparator\tresult\n");
    for line in text.lines().filter(|line| !line.is_empty() && !line.starts_with('#')).skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 5, "values.tsv row: {line}");
        let result = value_result(cols[1], cols[2], cols[3]);
        writeln!(out, "{}\t{}\t{}\t{}\t{result}", cols[0], cols[1], cols[2], cols[3])
            .expect("write values row");
    }
    assert_eq!(out, golden_rows("conf/values.tsv"));
}

fn take_events(receiver: &Receiver<ConfigurationEvent>) -> String {
    let mut parts = Vec::new();
    while let Ok(event) = receiver.try_recv() {
        let value = match event.value() {
            None => "<none>".to_owned(),
            Some("") => "<empty>".to_owned(),
            Some(text) => text.to_owned(),
        };
        parts.push(format!("{}={value}", event.variable()));
    }
    if parts.is_empty() { "-".to_owned() } else { parts.join("|") }
}

fn record(out: &mut String, receiver: &Receiver<ConfigurationEvent>, step: &str, result: &str) {
    writeln!(out, "{step}\t{result}\t{}", take_events(receiver)).expect("write operations row");
}

#[test]
fn operations_fixture__configuration_and_events__match_java_golden() {
    let conf = Configuration::new();
    let receiver = conf.subscribe();
    let mut out = String::from("step\tresult\tevents\n");

    let result = conf.set_variable("a.b.c", "1");
    record(&mut out, &receiver, "set_nested", bool_text(result));
    record(&mut out, &receiver, "get_nested", &describe(conf.get_variable("a.b.c")));
    let result = conf.set_variable("a.b.c", "1");
    record(&mut out, &receiver, "set_nested_same", bool_text(result));
    let result = conf.set_variable("a.b.c", "2");
    record(&mut out, &receiver, "set_nested_changed", bool_text(result));
    record(&mut out, &receiver, "get_missing", &describe(conf.get_variable("a.b.missing")));
    let result = conf.set_variable("a.b.blank", "   ");
    record(&mut out, &receiver, "set_blank_missing", bool_text(result));
    let result = conf.set_variable("a.b.blank", "");
    record(&mut out, &receiver, "set_blank_missing_empty", bool_text(result));
    let result = conf.set_variable("a.b.drop", "x");
    record(&mut out, &receiver, "set_drop", bool_text(result));
    let result = conf.set_variable("a.b.drop", "");
    record(&mut out, &receiver, "set_drop_blank", bool_text(result));
    record(&mut out, &receiver, "get_drop", &describe(conf.get_variable("a.b.drop")));
    record(&mut out, &receiver, "remove_drop", &describe(conf.remove_variable("a.b.drop")));
    let result = conf.set_variable("a.b.drop2", "y");
    record(&mut out, &receiver, "set_drop2", bool_text(result));
    record(&mut out, &receiver, "remove_drop2", &describe(conf.remove_variable("a.b.drop2")));
    conf.rename_variable("a.b.c", "x.y");
    record(&mut out, &receiver, "rename", "-");
    record(&mut out, &receiver, "get_old_after_rename", &describe(conf.get_variable("a.b.c")));
    record(&mut out, &receiver, "get_new_after_rename", &describe(conf.get_variable("x.y")));
    record(&mut out, &receiver, "remove_new", &describe(conf.remove_variable("x.y")));
    record(&mut out, &receiver, "remove_new_again", &describe(conf.remove_variable("x.y")));
    let result = conf.set_variable("..w..v.", "7");
    record(&mut out, &receiver, "set_dotted_edge", bool_text(result));
    record(&mut out, &receiver, "get_dotted_edge", &describe(conf.get_variable("w.v")));
    record(&mut out, &receiver, "get_dotted_edge_alt", &describe(conf.get_variable("w..v")));
    let value = conf.get_or_set_variable("p.q", "def");
    record(&mut out, &receiver, "get_or_set_string_missing", &describe(Some(value)));
    let value = conf.get_or_set_variable("p.q", "other");
    record(&mut out, &receiver, "get_or_set_string_existing", &describe(Some(value)));
    let value = conf.get_or_set_variable("p.blank", "");
    record(&mut out, &receiver, "get_or_set_string_blank", &describe(Some(value)));
    record(&mut out, &receiver, "get_blank_after", &describe(conf.get_variable("p.blank")));
    let value = conf.get_or_set_integer_variable("n.int", 0);
    record(&mut out, &receiver, "get_or_set_int_missing", &int_text(value));
    record(&mut out, &receiver, "get_int_existing", &int_text(conf.get_integer_variable("n.int")));
    let result = conf.set_variable("badint", "abc");
    record(&mut out, &receiver, "set_badint", bool_text(result));
    record(&mut out, &receiver, "get_int_invalid", &int_text(conf.get_integer_variable("badint")));
    let value = conf.get_or_set_long_variable("n.long", 15);
    record(&mut out, &receiver, "get_or_set_long_missing", &long_text(value));
    record(&mut out, &receiver, "get_long_existing", &long_text(conf.get_long_variable("n.long")));
    let result = conf.set_float_variable("n.float", -0.25_f32);
    record(&mut out, &receiver, "set_float", bool_text(result));
    record(&mut out, &receiver, "get_float", &float_text(conf.get_float_variable("n.float")));
    let value = conf.get_or_set_float_variable("n.float2", 10.5_f32);
    record(&mut out, &receiver, "get_or_set_float_missing", &float_text(value));
    let result = conf.set_double_variable("n.double", 1.0_f64);
    record(&mut out, &receiver, "set_double", bool_text(result));
    record(&mut out, &receiver, "get_double", &double_text(conf.get_double_variable("n.double")));
    let value = conf.get_or_set_double_variable("n.double2", 15.5_f64);
    record(&mut out, &receiver, "get_or_set_double_missing", &double_text(value));
    let value = conf.get_or_set_boolean_variable("n.bool", true);
    record(&mut out, &receiver, "get_or_set_bool_missing", bool_text(value));
    let value = conf.get_boolean_variable("n.bool");
    record(&mut out, &receiver, "get_bool_existing", bool_text(value));
    let result = conf.set_boolean_variable("n.bool2", false);
    record(&mut out, &receiver, "set_bool_false", bool_text(result));
    let value = conf.get_boolean_variable("n.bool2");
    record(&mut out, &receiver, "get_bool_false", bool_text(value));
    let defaults = strings(&["a", "b"]);
    let value = conf.get_or_set_list_variable("l.list", &defaults, ",");
    record(&mut out, &receiver, "get_or_set_list_missing", &join_tokens(&value));
    let value = conf.get_list_variable("l.list", ",").expect("list present");
    record(&mut out, &receiver, "get_list_existing", &join_tokens(&value));
    let result = conf.set_list_variable("l.list2", &strings(&["c", "d", "e"]), ";");
    record(&mut out, &receiver, "set_list", bool_text(result));
    let value = conf.get_list_variable("l.list2", ";").expect("list present");
    record(&mut out, &receiver, "get_list2", &join_tokens(&value));
    let result = conf.set_list_variable("l.list2", &[], ";");
    record(&mut out, &receiver, "set_list_empty", bool_text(result));
    record(&mut out, &receiver, "get_list2_after_empty", &describe(conf.get_variable("l.list2")));
    record(&mut out, &receiver, "remove_missing", &describe(conf.remove_variable("nope")));
    let result = conf.set_variable("keep.dst", "old");
    record(&mut out, &receiver, "set_keep_dst", bool_text(result));
    conf.rename_variable("missing", "keep.dst");
    record(&mut out, &receiver, "rename_missing", "-");
    record(&mut out, &receiver, "get_keep_dst", &describe(conf.get_variable("keep.dst")));
    conf.clear();
    record(&mut out, &receiver, "clear", "-");
    record(&mut out, &receiver, "get_after_clear", &describe(conf.get_variable("w.v")));
    record(&mut out, &receiver, "remove_after_clear", &describe(conf.remove_variable("n.int")));

    assert_eq!(out, golden_rows("conf/operations.tsv"));
}
