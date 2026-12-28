//! Proptest-проверки устойчивости парсеров I/O: произвольные входы не
//! должны паниковать. Полноценный fuzz-прогон — в `fuzz/` (`cargo-fuzz`).
#![forbid(unsafe_code)]
#![allow(non_snake_case)]

use mc_conf::{
    ConfIoError, Configuration, ConfigurationBuilder, ConfigurationReader, PropertiesReader,
    PropertiesWriter, XmlConfigurationReader,
};
use proptest::prelude::*;

fn parse_xml_bytes(bytes: &[u8]) {
    let config = Configuration::new();
    let mut reader = XmlConfigurationReader::new();
    let mut input = bytes;
    let _ = config.read_with(&mut reader, &mut input);
}

fn parse_properties_bytes(bytes: &[u8]) {
    let config = Configuration::new();
    let mut reader = PropertiesReader::new();
    let mut input = bytes;
    let _ = config.read_with(&mut reader, &mut input);
}

struct FlatRecorder {
    sections: Vec<String>,
    entries: Vec<(String, String)>,
}

impl FlatRecorder {
    const fn new() -> Self {
        Self { sections: Vec::new(), entries: Vec::new() }
    }
}

impl ConfigurationBuilder for FlatRecorder {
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
        self.entries.push((full, value.to_owned()));
        Ok(())
    }
}

#[test]
fn properties_reader__dotted_key__passes_sections_to_builder() {
    let mut reader = PropertiesReader::new();
    let mut input = b"a.b=1\n".as_slice();
    let mut recorder = FlatRecorder::new();
    reader.read(&mut input, &mut recorder).expect("read");
    assert_eq!(recorder.entries, vec![("a.b".to_owned(), "1".to_owned())]);
}

proptest! {
    #[test]
    fn xml_reader__arbitrary_unicode_text__never_panics(input in ".{0,512}") {
        parse_xml_bytes(input.as_bytes());
    }

    #[test]
    fn xml_reader__arbitrary_bytes__never_panics(input in proptest::collection::vec(any::<u8>(), 0..512)) {
        parse_xml_bytes(&input);
    }

    #[test]
    fn properties_reader__arbitrary_unicode_text__never_panics(input in ".{0,512}") {
        parse_properties_bytes(input.as_bytes());
    }

    #[test]
    fn properties_reader__arbitrary_bytes__never_panics(input in proptest::collection::vec(any::<u8>(), 0..512)) {
        parse_properties_bytes(&input);
    }

    #[test]
    fn properties_writer__escaped_entry__roundtrips_via_reader(
        key in "[^.\\n\\r]{0,32}",
        value in "[^.\\n\\r]{0,32}",
    ) {
        let mut out = Vec::new();
        let mut writer = PropertiesWriter::new(&mut out);
        writer.start_configuration().expect("start");
        writer.add_variable(&key, &value).expect("variable");
        writer.end_configuration().expect("end");

        let mut reader = PropertiesReader::new();
        let mut input = out.as_slice();
        let mut recorder = FlatRecorder::new();
        reader.read(&mut input, &mut recorder).expect("read back");
        prop_assert_eq!(recorder.entries, vec![(key, value)]);
    }
}
