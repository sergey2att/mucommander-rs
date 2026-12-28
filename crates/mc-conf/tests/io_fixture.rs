//! Golden-фикстуры I/O `mc-conf`: XML и property-формат.
//!
//! `docs/fixtures/conf/xml/*.xml` — побайтовый вывод Java
//! `XmlConfigurationWriter`; `xml_reader.tsv`, `properties_reader.tsv`,
//! `properties_writer.tsv` сняты с `XmlConfigurationReader` и
//! `java.util.Properties`. Эталон переснимается `scripts/gen-fixtures.sh`.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use mc_conf::{
    ConfIoError, Configuration, ConfigurationBuilder, ConfigurationReader, ConfigurationSource,
    FileConfigurationSource, PropertiesReader, PropertiesWriter, XmlConfigurationWriter,
};
use mc_testkit::{TempDir, fixture_path};
use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;

fn unescape(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    let mut chars = field.chars();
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

struct DumpBuilder {
    sections: Vec<String>,
    variables: BTreeMap<String, String>,
}

impl DumpBuilder {
    const fn new() -> Self {
        Self { sections: Vec::new(), variables: BTreeMap::new() }
    }

    fn dump(&self) -> String {
        if self.variables.is_empty() {
            return "<empty>".to_owned();
        }
        self.variables
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
            .join("|")
    }
}

impl ConfigurationBuilder for DumpBuilder {
    fn start_section(&mut self, name: &str) -> Result<(), ConfIoError> {
        self.sections.push(name.to_owned());
        Ok(())
    }

    fn end_section(&mut self, _name: &str) -> Result<(), ConfIoError> {
        let _ = self.sections.pop();
        Ok(())
    }

    fn add_variable(&mut self, name: &str, value: &str) -> Result<(), ConfIoError> {
        let full = if self.sections.is_empty() {
            name.to_owned()
        } else {
            format!("{}.{}", self.sections.join("."), name)
        };
        self.variables.insert(full, value.to_owned());
        Ok(())
    }
}

fn dump(conf: &Configuration) -> String {
    let mut builder = DumpBuilder::new();
    conf.write_with(&mut builder).expect("dump write");
    builder.dump()
}

fn read_rows(relative: &str) -> Vec<(String, String, String)> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    let mut rows = Vec::new();
    for line in text.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let cols: Vec<&str> = line.split('\t').collect();
        rows.push((cols[0].to_owned(), unescape(cols[1]), unescape(cols[2])));
    }
    rows.remove(0);
    rows
}

#[test]
fn xml_reader_fixture__java_semantics__match() {
    let rows = read_rows("conf/xml_reader.tsv");
    assert_ne!(rows.len(), 0);
    for (case_id, input, expected) in rows {
        let conf = Configuration::new();
        let mut reader = Cursor::new(input.as_bytes());
        let result = if conf.read(&mut reader).is_ok() { dump(&conf) } else { "err".to_owned() };
        assert_eq!(result, expected, "case {case_id}");
    }
}

#[test]
fn xml_writer_fixture__basic_configuration__byte_identical_to_java() {
    let conf = Configuration::new();
    conf.set_variable("emoji", "😀");
    conf.set_variable("esc", "hello & <world> \"q\" 'x' > end");
    conf.set_variable("top", "value");
    conf.set_variable("ws", "line1\nline2\ttab\rprod");
    conf.set_variable("a.x", "пробел");
    conf.set_variable("a.b.c", "1");
    conf.set_variable("a.b.d", "data");

    let mut out = Vec::new();
    conf.write_xml(&mut out, "prefs").expect("write basic");
    let expected = fs::read(fixture_path("conf/xml/basic.xml")).expect("read basic.xml");
    assert_eq!(
        String::from_utf8(out.clone()).expect("utf8"),
        String::from_utf8(expected.clone()).expect("utf8")
    );
    assert_eq!(out, expected);

    let loaded = Configuration::new();
    let mut input = Cursor::new(expected.as_slice());
    loaded.read(&mut input).expect("read basic.xml");
    assert_eq!(loaded.get_variable("a.b.c"), Some("1".to_owned()));
    assert_eq!(loaded.get_variable("a.x"), Some("пробел".to_owned()));
    let mut rewritten = Vec::new();
    loaded.write_xml(&mut rewritten, "prefs").expect("rewrite basic");
    assert_eq!(rewritten, expected);
}

#[test]
fn xml_writer_fixture__empty_root_and_empty_items__byte_identical_to_java() {
    let empty = Configuration::new();
    let mut out = Vec::new();
    empty.write_xml(&mut out, "preferences").expect("write empty");
    let expected = fs::read(fixture_path("conf/xml/empty.xml")).expect("read empty.xml");
    assert_eq!(out, expected);

    let mut out = Vec::new();
    let mut writer = XmlConfigurationWriter::new(&mut out);
    writer.start_configuration().expect("start");
    writer.start_section("empty").expect("section");
    writer.end_section("empty").expect("end section");
    writer.add_variable("emptyval", "").expect("empty variable");
    writer.end_configuration().expect("end");
    let expected = fs::read(fixture_path("conf/xml/empty_items.xml")).expect("read empty_items");
    assert_eq!(out, expected);
}

#[test]
fn properties_reader_fixture__java_properties_load__matches() {
    let rows = read_rows("conf/properties_reader.tsv");
    assert_ne!(rows.len(), 0);
    for (case_id, input, expected) in rows {
        let mut reader = PropertiesReader::new();
        let mut builder = DumpBuilder::new();
        let mut cursor = Cursor::new(input.as_bytes());
        let result = if reader.read(&mut cursor, &mut builder).is_ok() {
            builder.dump()
        } else {
            "err".to_owned()
        };
        assert_eq!(result, expected, "case {case_id}");
    }
}

#[test]
fn properties_writer_fixture__java_properties_store_escaping__matches() {
    let text =
        fs::read_to_string(fixture_path("conf/properties_writer.tsv")).expect("read fixture");
    let mut cases = 0_usize;
    for line in text.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols[0] == "case_id" {
            continue;
        }
        assert_eq!(cols.len(), 4, "row: {line}");
        let case_id = cols[0];
        let key = unescape(cols[1]);
        let value = unescape(cols[2]);
        let expected_line = unescape(cols[3]);
        let mut out = Vec::new();
        let mut writer = PropertiesWriter::new(&mut out);
        writer.start_configuration().expect("start");
        writer.add_variable(&key, &value).expect("variable");
        writer.end_configuration().expect("end");
        assert_eq!(
            String::from_utf8(out).expect("utf8"),
            format!("{expected_line}\n"),
            "case {case_id}"
        );
        cases += 1;
    }
    assert!(cases > 0);
}

#[test]
fn file_source_and_configuration__roundtrip_with_root_preferences() {
    let dir = TempDir::new("conf-io").expect("temp dir");
    let path = dir.path().join("preferences.xml");
    let source = FileConfigurationSource::new(&path);
    assert!(!source.exists().expect("exists"));

    let conf = Configuration::new();
    conf.set_variable("view.show_hidden", "true");
    conf.set_variable("top", "value");
    conf.write_to_xml(&source, "preferences").expect("write");
    assert!(source.exists().expect("exists"));

    let text = fs::read_to_string(&path).expect("read file");
    assert!(text.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n"));
    assert!(text.contains("<preferences>"));

    let loaded = Configuration::new();
    loaded.read_from(&source).expect("read source");
    assert_eq!(loaded.get_variable("view.show_hidden"), Some("true".to_owned()));
    assert_eq!(loaded.get_variable("top"), Some("value".to_owned()));

    conf.write_to(&source).expect("write default root");
    let text = fs::read_to_string(&path).expect("read default");
    assert!(text.contains("<prefs>"));
}
