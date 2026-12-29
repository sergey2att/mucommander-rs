//! Property-based проверки `mc-command`: устойчивость парсеров конфигов и
//! round-trip `write_commands → load_commands`.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![allow(non_snake_case)]
#![allow(clippy::option_if_let_else)]

use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;

use mc_command::{
    AssociationBuilder, AssociationReader, Command, CommandBuilder, CommandError, CommandReader,
    CommandRegistry, CommandType,
};
use mc_testkit::TempDir;
use mc_vfs::{DummyFile, FileHandle, FileUrl, SchemeRegistry};
use proptest::prelude::*;

struct NoopCommandBuilder;

impl CommandBuilder for NoopCommandBuilder {
    fn start_building(&mut self) -> Result<(), CommandError> {
        Ok(())
    }

    fn end_building(&mut self) -> Result<(), CommandError> {
        Ok(())
    }

    fn add_command(&mut self, _command: Command) -> Result<(), CommandError> {
        Ok(())
    }
}

struct NoopAssociationBuilder;

impl AssociationBuilder for NoopAssociationBuilder {
    fn start_building(&mut self) -> Result<(), CommandError> {
        Ok(())
    }

    fn end_building(&mut self) -> Result<(), CommandError> {
        Ok(())
    }

    fn start_association(&mut self, _command: &str) -> Result<(), CommandError> {
        Ok(())
    }

    fn end_association(&mut self) -> Result<(), CommandError> {
        Ok(())
    }

    fn set_mask(&mut self, _mask: &str, _case_sensitive: bool) -> Result<(), CommandError> {
        Ok(())
    }

    fn set_is_symlink(&mut self, _is_symlink: bool) -> Result<(), CommandError> {
        Ok(())
    }

    fn set_is_hidden(&mut self, _is_hidden: bool) -> Result<(), CommandError> {
        Ok(())
    }

    fn set_is_readable(&mut self, _is_readable: bool) -> Result<(), CommandError> {
        Ok(())
    }

    fn set_is_writable(&mut self, _is_writable: bool) -> Result<(), CommandError> {
        Ok(())
    }

    fn set_is_executable(&mut self, _is_executable: bool) -> Result<(), CommandError> {
        Ok(())
    }
}

const fn command_type(index: usize) -> CommandType {
    match index % 3 {
        0 => CommandType::Normal,
        1 => CommandType::System,
        _ => CommandType::Invisible,
    }
}

fn markup_string() -> impl Strategy<Value = String> {
    let alphabet = vec![
        '<', '>', '/', '!', '?', '-', '[', ']', '&', ';', '"', '\'', '=', ' ', 'a', '#', '\\', ':',
        '\n', '\t', '1',
    ];
    prop::collection::vec(prop::sample::select(alphabet), 0..80)
        .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn yaml_roundtrip__arbitrary_commands__preserved(
        entries in prop::collection::vec(
            (any::<String>(), any::<String>(), prop::option::of(any::<String>()), 0_usize..3),
            1..6,
        )
    ) {
        let dir = TempDir::new("mc-command-prop-yaml").expect("temp dir");
        let path = dir.path().join("commands.yaml");
        let mut registry = CommandRegistry::new(dir.path());
        registry.set_commands_file(&path);
        let mut expected = BTreeMap::new();
        for (alias, value, display, kind) in entries {
            let command_type = command_type(kind);
            let command = match display {
                Some(display) => Command::with_type(&alias, &value, command_type)
                    .with_display_name(&display),
                None => Command::with_type(&alias, &value, command_type),
            };
            expected.insert(
                alias,
                (value, command.display_name().to_owned(), command_type),
            );
            registry.register_command(command);
        }
        registry.write_commands().expect("write");
        let mut loaded = CommandRegistry::new(dir.path());
        loaded.set_commands_file(&path);
        loaded.load_commands().expect("load");
        let actual: BTreeMap<String, (String, String, CommandType)> = loaded
            .commands()
            .into_iter()
            .map(|command| {
                (
                    command.alias().to_owned(),
                    (
                        command.command().to_owned(),
                        command.display_name().to_owned(),
                        command.command_type(),
                    ),
                )
            })
            .collect();
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn xml_readers__arbitrary_markup__never_panic(input in markup_string()) {
        let bytes = input.as_bytes();
        let mut reader: &[u8] = bytes;
        let mut builder = NoopCommandBuilder;
        let _ = CommandReader::read_xml(&mut reader, &mut builder);
        let mut reader: &[u8] = bytes;
        let mut builder = NoopAssociationBuilder;
        let _ = AssociationReader::read_xml(&mut reader, &mut builder);
    }

    #[test]
    fn yaml_loader__arbitrary_markup__never_panics(input in markup_string()) {
        let dir = TempDir::new("mc-command-prop-robust").expect("temp dir");
        let path = dir.path().join("commands.yaml");
        fs::write(&path, input.as_bytes()).expect("write");
        let mut registry = CommandRegistry::new(dir.path());
        registry.set_commands_file(&path);
        let _ = registry.load_commands();
    }

    #[test]
    fn yaml_loader__arbitrary_bytes__never_panics(input in prop::collection::vec(any::<u8>(), 0..200)) {
        let dir = TempDir::new("mc-command-prop-bytes").expect("temp dir");
        let path = dir.path().join("commands.yaml");
        fs::write(&path, &input).expect("write");
        let mut registry = CommandRegistry::new(dir.path());
        registry.set_commands_file(&path);
        let _ = registry.load_commands();
    }

    #[test]
    fn tokenize__arbitrary_command__never_panics(command in any::<String>()) {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let parse = |location: &str| {
            let url = FileUrl::parse(location, &registry).expect("url");
            FileHandle::new(Arc::new(DummyFile::new(url)))
        };
        let files = [parse("unknown://host/dir/a.txt"), parse("unknown://host/dir/b.txt")];
        let raw = Command::tokenize(&command, None, "/cwd");
        let single = Command::tokenize(&command, Some(std::slice::from_ref(&files[0])), "/cwd");
        let many = Command::tokenize(&command, Some(&files), "/cwd");
        prop_assert!(!raw.is_empty());
        prop_assert!(!single.is_empty());
        prop_assert!(!many.is_empty());
    }
}
