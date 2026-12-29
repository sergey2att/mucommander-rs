//! Golden-фикстуры `mc-command` (этап 8.1): `docs/fixtures/command/*`.

use std::fs;
use std::sync::Arc;

use mc_testkit::{TempDir, fixture_path};
use mc_vfs::{DummyFile, FileHandle, FileUrl, SchemeRegistry};

use crate::association::AssociationWriter;
use crate::builder::{AssociationBuilder, CommandBuilder};
use crate::command::{Command, CommandType};
use crate::error::CommandError;
use crate::registry::CommandRegistry;
use crate::xml::{AssociationReader, CommandReader};

fn fixture_rows(relative: &str) -> Vec<Vec<String>> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect()
}

fn fixture_text(relative: &str) -> String {
    fs::read_to_string(fixture_path(relative)).expect("read fixture")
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

fn field(value: &str) -> String {
    if value.is_empty() { "<empty>".to_owned() } else { escape_field(value) }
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

fn fixture_file(location: &str) -> FileHandle {
    let registry = SchemeRegistry::with_builtin_handlers("");
    let url = FileUrl::parse(location, &registry).expect("parse fixture url");
    FileHandle::new(Arc::new(DummyFile::new(url)))
}

fn fixture_files() -> Vec<FileHandle> {
    vec![
        fixture_file("unknown://host/home/user/test.txt"),
        fixture_file("unknown://host/home/user/archive.tar.gz"),
        fixture_file("unknown://host/home/user/README"),
        fixture_file("unknown://host/orphan.txt"),
        fixture_file("unknown://host/home/user/dir"),
    ]
}

fn type_name(command_type: CommandType) -> &'static str {
    match command_type {
        CommandType::Normal => "normal",
        CommandType::System => "system",
        CommandType::Invisible => "invisible",
    }
}

#[test]
fn tokens_fixture__java_tokenization__matches() {
    let files = fixture_files();
    let rows = fixture_rows("command/tokens.tsv");
    assert_eq!(rows.len(), 43);
    for cols in rows {
        assert_eq!(cols.len(), 6, "row: {cols:?}");
        let case_id = &cols[0];
        let command = input_field(&cols[1]);
        let files_mode = &cols[2];
        let cwd = input_field(&cols[3]);
        let expected: Vec<String> = cols[4]
            .split('|')
            .map(|part| if part == "<empty>" { String::new() } else { unescape_field(part) })
            .collect();
        let actual = match files_mode.as_str() {
            "-" => Command::tokenize(&command, None, &cwd),
            "all" => Command::tokenize(&command, Some(&files), &cwd),
            index => {
                let file = &files[index.parse::<usize>().expect("file index")];
                Command::tokenize(&command, Some(std::slice::from_ref(file)), &cwd)
            }
        };
        assert_eq!(actual, expected, "{case_id}");
        let has_selected = Command::new("alias", command).has_selected_file_keyword();
        assert_eq!(if has_selected { "1" } else { "0" }, cols[5], "{case_id}");
    }
}

struct CommandCollector {
    rows: Vec<String>,
}

impl CommandBuilder for CommandCollector {
    fn start_building(&mut self) -> Result<(), CommandError> {
        Ok(())
    }

    fn end_building(&mut self) -> Result<(), CommandError> {
        Ok(())
    }

    fn add_command(&mut self, command: Command) -> Result<(), CommandError> {
        self.rows.push(
            [
                field(command.alias()),
                field(command.display_name()),
                field(command.command()),
                type_name(command.command_type()).to_owned(),
            ]
            .join("\t"),
        );
        Ok(())
    }
}

#[test]
fn commands_xml_fixture__java_reader__matches() {
    let bytes = fs::read(fixture_path("command/commands-legacy.xml")).expect("read input xml");
    let mut input: &[u8] = &bytes;
    let mut collector = CommandCollector { rows: Vec::new() };
    CommandReader::read_xml(&mut input, &mut collector).expect("read legacy xml");
    let expected: Vec<String> =
        fixture_rows("command/commands_xml.tsv").into_iter().map(|cols| cols.join("\t")).collect();
    assert_eq!(collector.rows, expected);
}

#[test]
fn commands_loaded_fixture__java_load_commands__matches() {
    let dir = TempDir::new("mc-command-fixture-load").expect("temp dir");
    let commands_path = dir.path().join("commands.yaml");
    fs::copy(fixture_path("command/commands.yaml"), &commands_path).expect("copy input");
    let mut registry = CommandRegistry::new(dir.path());
    registry.set_commands_file(&commands_path);
    registry.load_commands().expect("load commands");
    let actual: Vec<String> = registry
        .commands()
        .iter()
        .map(|command| {
            [
                field(command.alias()),
                field(command.display_name()),
                field(command.command()),
                type_name(command.command_type()).to_owned(),
            ]
            .join("\t")
        })
        .collect();
    let expected: Vec<String> = fixture_rows("command/commands_loaded.tsv")
        .into_iter()
        .map(|cols| cols.join("\t"))
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn commands_written_fixture__java_yaml_writer__matches() {
    let dir = TempDir::new("mc-command-fixture-write").expect("temp dir");
    let output = dir.path().join("commands.yaml");
    let mut registry = CommandRegistry::new(dir.path());
    registry.set_commands_file(&output);
    registry.register_command(Command::new("extraNormal", "custom $f"));
    registry.register_command(
        Command::with_type("extraSystem", "system $f", CommandType::System)
            .with_display_name("System Display"),
    );
    registry.register_command(
        Command::with_type("extraInvisible", "true", CommandType::Invisible)
            .with_display_name("Null"),
    );
    registry.register_command(Command::new("extraQuoted", "sed -e 's/a/b/' \"$f\" # note: x"));
    registry.register_command(Command::new("extraBlock", "line1\nline2"));
    registry.register_command(Command::new("extraClip", "line1\nline2\n"));
    registry.register_command(Command::new("extraEmpty", ""));
    registry.write_commands().expect("write commands");
    let actual = fs::read_to_string(&output).expect("read output");
    assert_eq!(actual, fixture_text("command/commands_written.yaml"));
    assert_eq!(crate::yaml::write_commands_yaml(&[]), fixture_text("command/commands_empty.yaml"));
}

struct AssociationCollector {
    rows: Vec<String>,
}

impl AssociationCollector {
    fn add(&mut self, event: &str, value1: &str, value2: &str) {
        let seq = self.rows.len() + 1;
        self.rows.push(
            [seq.to_string(), event.to_owned(), value1.to_owned(), value2.to_owned()].join("\t"),
        );
    }
}

impl AssociationBuilder for AssociationCollector {
    fn start_building(&mut self) -> Result<(), CommandError> {
        self.add("start_building", "-", "-");
        Ok(())
    }

    fn end_building(&mut self) -> Result<(), CommandError> {
        self.add("end_building", "-", "-");
        Ok(())
    }

    fn start_association(&mut self, command: &str) -> Result<(), CommandError> {
        self.add("start_association", &field(command), "-");
        Ok(())
    }

    fn end_association(&mut self) -> Result<(), CommandError> {
        self.add("end_association", "-", "-");
        Ok(())
    }

    fn set_mask(&mut self, mask: &str, case_sensitive: bool) -> Result<(), CommandError> {
        self.add("set_mask", &field(mask), if case_sensitive { "true" } else { "false" });
        Ok(())
    }

    fn set_is_symlink(&mut self, is_symlink: bool) -> Result<(), CommandError> {
        self.add("set_is_symlink", if is_symlink { "true" } else { "false" }, "-");
        Ok(())
    }

    fn set_is_hidden(&mut self, is_hidden: bool) -> Result<(), CommandError> {
        self.add("set_is_hidden", if is_hidden { "true" } else { "false" }, "-");
        Ok(())
    }

    fn set_is_readable(&mut self, is_readable: bool) -> Result<(), CommandError> {
        self.add("set_is_readable", if is_readable { "true" } else { "false" }, "-");
        Ok(())
    }

    fn set_is_writable(&mut self, is_writable: bool) -> Result<(), CommandError> {
        self.add("set_is_writable", if is_writable { "true" } else { "false" }, "-");
        Ok(())
    }

    fn set_is_executable(&mut self, is_executable: bool) -> Result<(), CommandError> {
        self.add("set_is_executable", if is_executable { "true" } else { "false" }, "-");
        Ok(())
    }
}

#[test]
fn associations_events_fixture__java_reader__matches() {
    let bytes = fs::read(fixture_path("command/associations.xml")).expect("read input xml");
    let mut input: &[u8] = &bytes;
    let mut collector = AssociationCollector { rows: Vec::new() };
    AssociationReader::read_xml(&mut input, &mut collector).expect("read associations");
    let expected: Vec<String> = fixture_rows("command/associations_events.tsv")
        .into_iter()
        .map(|cols| cols.join("\t"))
        .collect();
    assert_eq!(collector.rows, expected);
}

#[test]
fn associations_written_fixture__java_writer__matches() {
    let mut registry = CommandRegistry::new("/prefs");
    for alias in ["open", "view", "edit"] {
        registry.register_default_command(Command::with_type(
            alias,
            format!("{alias} $f"),
            CommandType::System,
        ));
    }
    registry.set_association_file(fixture_path("command/associations.xml"));
    registry.load_associations().expect("load associations");
    let mut writer = AssociationWriter::new(Vec::new()).expect("writer");
    registry.build_associations(&mut writer).expect("build associations");
    let actual = String::from_utf8(writer.into_inner()).expect("utf8");
    assert_eq!(actual, fixture_text("command/associations_written.xml"));
}
