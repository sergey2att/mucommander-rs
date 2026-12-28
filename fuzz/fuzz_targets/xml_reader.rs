#![no_main]

use libfuzzer_sys::fuzz_target;
use mc_conf::{Configuration, ConfigurationReader, XmlConfigurationReader};

fuzz_target!(|data: &[u8]| {
    let config = Configuration::new();
    let mut reader = XmlConfigurationReader::new();
    let mut input = data;
    let _ = config.read_with(&mut reader, &mut input);
});
