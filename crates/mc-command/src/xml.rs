//! Чтение XML-файлов команд и ассоциаций (`CommandReader`,
//! `AssociationReader` и минимальный потоковый XML-парсер).
//!
//! Java-оригинал использует SAX-парсер JDK и в обработчиках реагирует только
//! на нужные элементы/атрибуты, игнорируя остальные. Здесь тот же контракт:
//! парсер проверяет корректность XML (как SAX), а читатели пропускают
//! неизвестные элементы и атрибуты. Поддерживаются объявления, комментарии,
//! CDATA, DOCTYPE (включая внутреннее подмножество) и сущности.
//!
//! Отличия от Java-оригинала:
//!
//! - ошибки возвращаются как [`CommandError::Xml`] с текстовым описанием
//!   (в Java — `CommandException` вокруг `SAXException`);
//! - устаревшая команда `open -a Finder $f` в `commands.xml` просто
//!   пропускается: ветка `wereCommandsModified = true` в Java всё равно
//!   перекрывается безусловной установкой флага после загрузки XML.

use std::io::Read;

use crate::builder::{AssociationBuilder, CommandBuilder};
use crate::command::{Command, CommandType};
use crate::error::CommandError;

const ELEMENT_COMMAND: &str = "command";
const ATTRIBUTE_ALIAS: &str = "alias";
const ATTRIBUTE_VALUE: &str = "value";
const ATTRIBUTE_TYPE: &str = "type";
const ATTRIBUTE_DISPLAY: &str = "display";
const LEGACY_MAC_FINDER_COMMAND: &str = "open -a Finder $f";

const ELEMENT_ASSOCIATION: &str = "association";
const ATTRIBUTE_COMMAND: &str = "command";
const ATTRIBUTE_CASE_SENSITIVE: &str = "case_sensitive";

/// Событие XML-парсера (аналог `startElement`/`endElement` SAX).
///
/// Для самозакрывающегося `<x/>` выдаются оба события `Start` и `End`, как в
/// SAX.
#[derive(Debug)]
pub enum XmlEvent {
    Start { name: String, attributes: Vec<(String, String)> },
    End { name: String },
}

/// Читатель устаревшего `commands.xml` (`CommandReader`).
pub struct CommandReader;

impl CommandReader {
    /// Разбирает `commands.xml` из `reader` и передаёт команды в `builder`
    /// (`CommandReader.read`).
    ///
    /// `start_building` вызывается до разбора; `end_building` вызывается
    /// всегда после него, даже при ошибке (ошибка `end_building` имеет
    /// приоритет, как исключение из `finally` в Java).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода/UTF-8, ошибка XML, ошибка приёмника.
    pub fn read_xml<R: Read>(
        reader: &mut R,
        builder: &mut dyn CommandBuilder,
    ) -> Result<(), CommandError> {
        let text = read_text(reader)?;
        builder.start_building()?;
        let mut callback =
            |event: XmlEvent| -> Result<(), CommandError> { apply_command_event(&event, builder) };
        let result = parse(&text, &mut callback);
        let end = builder.end_building();
        match end {
            Err(error) => Err(error),
            Ok(()) => result,
        }
    }
}

/// Читатель `associations.xml` (`AssociationReader`).
pub struct AssociationReader;

impl AssociationReader {
    /// Разбирает `associations.xml` из `reader` и передаёт события в `builder`
    /// (`AssociationReader.read`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода/UTF-8, ошибка XML, ошибка приёмника (включая
    /// неизвестную команду в `end_association`).
    pub fn read_xml<R: Read>(
        reader: &mut R,
        builder: &mut dyn AssociationBuilder,
    ) -> Result<(), CommandError> {
        let text = read_text(reader)?;
        builder.start_building()?;
        let result = parse_association_events(&text, builder);
        let end = builder.end_building();
        match end {
            Err(error) => Err(error),
            Ok(()) => result,
        }
    }
}

fn read_text<R: Read>(reader: &mut R) -> Result<String, CommandError> {
    let mut text = String::new();
    reader.read_to_string(&mut text)?;
    Ok(text)
}

fn apply_command_event(
    event: &XmlEvent,
    builder: &mut dyn CommandBuilder,
) -> Result<(), CommandError> {
    let XmlEvent::Start { name, attributes } = event else {
        return Ok(());
    };
    if name != ELEMENT_COMMAND {
        return Ok(());
    }
    let (Some(alias), Some(value)) =
        (attribute(attributes, ATTRIBUTE_ALIAS), attribute(attributes, ATTRIBUTE_VALUE))
    else {
        return Ok(());
    };
    if value == LEGACY_MAC_FINDER_COMMAND {
        return Ok(());
    }
    let command_type = CommandType::parse_xml(attribute(attributes, ATTRIBUTE_TYPE));
    let mut command = Command::with_type(alias.to_owned(), value.to_owned(), command_type);
    if let Some(display) = attribute(attributes, ATTRIBUTE_DISPLAY) {
        command = command.with_display_name(display.to_owned());
    }
    builder.add_command(command)
}

fn parse_association_events(
    text: &str,
    builder: &mut dyn AssociationBuilder,
) -> Result<(), CommandError> {
    let mut in_association = false;
    let mut callback = |event: XmlEvent| -> Result<(), CommandError> {
        match event {
            XmlEvent::Start { name, attributes } => {
                if in_association {
                    apply_association_element(&name, &attributes, builder)?;
                } else if name == ELEMENT_ASSOCIATION
                    && let Some(command) = attribute(&attributes, ATTRIBUTE_COMMAND)
                {
                    in_association = true;
                    builder.start_association(command)?;
                }
            }
            XmlEvent::End { name } => {
                if name == ELEMENT_ASSOCIATION && in_association {
                    builder.end_association()?;
                    in_association = false;
                }
            }
        }
        Ok(())
    };
    parse(text, &mut callback)
}

fn apply_association_element(
    name: &str,
    attributes: &[(String, String)],
    builder: &mut dyn AssociationBuilder,
) -> Result<(), CommandError> {
    let Some(value) = attribute(attributes, ATTRIBUTE_VALUE) else {
        return Ok(());
    };
    match name {
        "filename" => {
            let case_sensitive =
                attribute(attributes, ATTRIBUTE_CASE_SENSITIVE).is_none_or(|flag| flag == "true");
            builder.set_mask(value, case_sensitive)
        }
        "hidden" => builder.set_is_hidden(value == "true"),
        "symlink" => builder.set_is_symlink(value == "true"),
        "readable" => builder.set_is_readable(value == "true"),
        "writable" => builder.set_is_writable(value == "true"),
        "executable" => builder.set_is_executable(value == "true"),
        _ => Ok(()),
    }
}

fn attribute<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
}

fn xml_error(message: impl Into<String>) -> CommandError {
    CommandError::Xml(message.into())
}

fn parse<F>(input: &str, on_event: &mut F) -> Result<(), CommandError>
where
    F: FnMut(XmlEvent) -> Result<(), CommandError>,
{
    let source = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut parser = Parser::new(source);
    parser.parse(on_event)
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn new(source: &str) -> Self {
        Self { chars: source.chars().collect(), pos: 0 }
    }

    fn parse<F>(&mut self, on_event: &mut F) -> Result<(), CommandError>
    where
        F: FnMut(XmlEvent) -> Result<(), CommandError>,
    {
        let mut stack: Vec<String> = Vec::new();
        while self.pos < self.chars.len() {
            if self.chars[self.pos] != '<' {
                self.pos += 1;
                continue;
            }
            self.pos += 1;
            let Some(ch) = self.chars.get(self.pos).copied() else {
                return Err(xml_error("unexpected end after '<'"));
            };
            match ch {
                '!' => self.parse_bang()?,
                '?' => {
                    self.pos += 1;
                    self.skip_until("?>", "processing instruction")?;
                }
                '/' => {
                    self.pos += 1;
                    let name = self.read_name("element")?;
                    self.skip_whitespace();
                    if self.chars.get(self.pos) != Some(&'>') {
                        return Err(xml_error(format!(
                            "expected '>' after closing tag '</{name}'"
                        )));
                    }
                    self.pos += 1;
                    let Some(open) = stack.pop() else {
                        return Err(xml_error(format!("unexpected closing tag '</{name}>'")));
                    };
                    if open != name {
                        return Err(xml_error(format!(
                            "mismatched closing tag '</{name}>', expected '</{open}>'"
                        )));
                    }
                    on_event(XmlEvent::End { name })?;
                }
                _ => {
                    let name = self.read_name("element")?;
                    let (attributes, self_closing) = self.parse_attributes(&name)?;
                    on_event(XmlEvent::Start { name: name.clone(), attributes })?;
                    if self_closing {
                        on_event(XmlEvent::End { name })?;
                    } else {
                        stack.push(name);
                    }
                }
            }
        }
        if let Some(name) = stack.pop() {
            return Err(xml_error(format!("unclosed element '<{name}>'")));
        }
        Ok(())
    }

    fn parse_bang(&mut self) -> Result<(), CommandError> {
        self.pos += 1;
        if self.starts_with_at(self.pos, "--") {
            self.pos += 2;
            self.skip_until("-->", "comment")
        } else if self.starts_with_at(self.pos, "[CDATA[") {
            self.pos += 7;
            self.skip_until("]]>", "CDATA section")
        } else {
            self.skip_declaration()
        }
    }

    fn skip_declaration(&mut self) -> Result<(), CommandError> {
        let mut quote: Option<char> = None;
        let mut brackets = 0_usize;
        while let Some(ch) = self.chars.get(self.pos).copied() {
            self.pos += 1;
            if let Some(open_quote) = quote {
                if ch == open_quote {
                    quote = None;
                }
                continue;
            }
            match ch {
                '"' | '\'' => quote = Some(ch),
                '[' => brackets += 1,
                ']' => brackets = brackets.saturating_sub(1),
                '>' if brackets == 0 => return Ok(()),
                _ => {}
            }
        }
        Err(xml_error("unterminated declaration"))
    }

    fn skip_until(&mut self, terminator: &str, kind: &str) -> Result<(), CommandError> {
        while self.pos < self.chars.len() {
            if self.starts_with_at(self.pos, terminator) {
                self.pos += terminator.chars().count();
                return Ok(());
            }
            self.pos += 1;
        }
        Err(xml_error(format!("unterminated {kind}")))
    }

    fn starts_with_at(&self, pos: usize, pattern: &str) -> bool {
        pattern.chars().enumerate().all(|(offset, ch)| self.chars.get(pos + offset) == Some(&ch))
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.chars.get(self.pos), Some(' ' | '\t' | '\r' | '\n')) {
            self.pos += 1;
        }
    }

    fn read_name(&mut self, kind: &str) -> Result<String, CommandError> {
        let mut name = String::new();
        while let Some(ch) = self.chars.get(self.pos).copied() {
            if ch.is_ascii_whitespace() || matches!(ch, '/' | '>' | '=' | '<') {
                break;
            }
            name.push(ch);
            self.pos += 1;
        }
        if name.is_empty() {
            return Err(xml_error(format!("expected {kind} name")));
        }
        Ok(name)
    }

    fn parse_attributes(
        &mut self,
        element: &str,
    ) -> Result<(Vec<(String, String)>, bool), CommandError> {
        let mut attributes = Vec::new();
        loop {
            self.skip_whitespace();
            let Some(ch) = self.chars.get(self.pos).copied() else {
                return Err(xml_error(format!("unexpected end in tag '<{element}>'")));
            };
            match ch {
                '>' => {
                    self.pos += 1;
                    return Ok((attributes, false));
                }
                '/' => {
                    self.pos += 1;
                    if self.chars.get(self.pos) != Some(&'>') {
                        return Err(xml_error(format!(
                            "expected '>' after '/' in tag '<{element}>'"
                        )));
                    }
                    self.pos += 1;
                    return Ok((attributes, true));
                }
                _ => {
                    let attribute_name = self.read_name("attribute")?;
                    self.skip_whitespace();
                    if self.chars.get(self.pos) != Some(&'=') {
                        return Err(xml_error(format!(
                            "expected '=' after attribute '{attribute_name}'"
                        )));
                    }
                    self.pos += 1;
                    self.skip_whitespace();
                    let value = self.read_attribute_value()?;
                    if attributes.iter().any(|(existing, _)| existing == &attribute_name) {
                        return Err(xml_error(format!("duplicate attribute '{attribute_name}'")));
                    }
                    attributes.push((attribute_name, value));
                }
            }
        }
    }

    fn read_attribute_value(&mut self) -> Result<String, CommandError> {
        let Some(quote) = self.chars.get(self.pos).copied().filter(|ch| *ch == '"' || *ch == '\'')
        else {
            return Err(xml_error("attribute value must be quoted"));
        };
        self.pos += 1;
        let mut raw = String::new();
        loop {
            let Some(ch) = self.chars.get(self.pos).copied() else {
                return Err(xml_error("unterminated attribute value"));
            };
            if ch == quote {
                self.pos += 1;
                break;
            }
            if ch == '<' {
                return Err(xml_error("'<' is not allowed in attribute value"));
            }
            raw.push(ch);
            self.pos += 1;
        }
        decode_entities(&raw)
    }
}

fn decode_entities(raw: &str) -> Result<String, CommandError> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        let after = &rest[index + 1..];
        let Some(end) = after.find(';') else {
            return Err(xml_error("unterminated entity"));
        };
        out.push(decode_entity(&after[..end])?);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn decode_entity(entity: &str) -> Result<char, CommandError> {
    match entity {
        "amp" => Ok('&'),
        "lt" => Ok('<'),
        "gt" => Ok('>'),
        "quot" => Ok('"'),
        "apos" => Ok('\''),
        _ => {
            let code = if let Some(hex) =
                entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X"))
            {
                u32::from_str_radix(hex, 16)
                    .map_err(|_| xml_error(format!("invalid character reference '&{entity};'")))?
            } else if let Some(decimal) = entity.strip_prefix('#') {
                decimal
                    .parse::<u32>()
                    .map_err(|_| xml_error(format!("invalid character reference '&{entity};'")))?
            } else {
                return Err(xml_error(format!("unknown entity '&{entity};'")));
            };
            let Some(ch) = char::from_u32(code) else {
                return Err(xml_error(format!("invalid character reference '&{entity};'")));
            };
            if ch == '\0' {
                return Err(xml_error(format!("invalid character reference '&{entity};'")));
            }
            Ok(ch)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct RecordingCommandBuilder {
        events: Vec<String>,
        fail_start: bool,
        fail_add: bool,
        fail_end: bool,
    }

    impl RecordingCommandBuilder {
        fn new() -> Self {
            Self { events: Vec::new(), fail_start: false, fail_add: false, fail_end: false }
        }
    }

    impl CommandBuilder for RecordingCommandBuilder {
        fn start_building(&mut self) -> Result<(), CommandError> {
            self.events.push("start".to_owned());
            if self.fail_start {
                return Err(CommandError::Yaml("start failed".to_owned()));
            }
            Ok(())
        }

        fn end_building(&mut self) -> Result<(), CommandError> {
            self.events.push("end".to_owned());
            if self.fail_end {
                return Err(CommandError::Yaml("end failed".to_owned()));
            }
            Ok(())
        }

        fn add_command(&mut self, command: Command) -> Result<(), CommandError> {
            self.events.push(format!(
                "command:{}:{}:{}:{}",
                command.alias(),
                command.display_name(),
                command.command(),
                command.command_type().yaml_name()
            ));
            if self.fail_add {
                return Err(CommandError::Yaml("add failed".to_owned()));
            }
            Ok(())
        }
    }

    struct RecordingAssociationBuilder {
        events: Vec<String>,
        fail_on: Option<&'static str>,
    }

    impl RecordingAssociationBuilder {
        fn new() -> Self {
            Self { events: Vec::new(), fail_on: None }
        }

        fn record(&mut self, event: &str, text: String) -> Result<(), CommandError> {
            self.events.push(text);
            if self.fail_on == Some(event) {
                return Err(CommandError::Yaml(format!("{event} failed")));
            }
            Ok(())
        }
    }

    impl AssociationBuilder for RecordingAssociationBuilder {
        fn start_building(&mut self) -> Result<(), CommandError> {
            self.record("start_building", "start".to_owned())
        }

        fn end_building(&mut self) -> Result<(), CommandError> {
            self.record("end_building", "end".to_owned())
        }

        fn start_association(&mut self, command: &str) -> Result<(), CommandError> {
            self.record("start_association", format!("start_association:{command}"))
        }

        fn end_association(&mut self) -> Result<(), CommandError> {
            self.record("end_association", "end_association".to_owned())
        }

        fn set_mask(&mut self, mask: &str, case_sensitive: bool) -> Result<(), CommandError> {
            self.record("set_mask", format!("mask:{mask}:{case_sensitive}"))
        }

        fn set_is_symlink(&mut self, is_symlink: bool) -> Result<(), CommandError> {
            self.record("set_is_symlink", format!("symlink:{is_symlink}"))
        }

        fn set_is_hidden(&mut self, is_hidden: bool) -> Result<(), CommandError> {
            self.record("set_is_hidden", format!("hidden:{is_hidden}"))
        }

        fn set_is_readable(&mut self, is_readable: bool) -> Result<(), CommandError> {
            self.record("set_is_readable", format!("readable:{is_readable}"))
        }

        fn set_is_writable(&mut self, is_writable: bool) -> Result<(), CommandError> {
            self.record("set_is_writable", format!("writable:{is_writable}"))
        }

        fn set_is_executable(&mut self, is_executable: bool) -> Result<(), CommandError> {
            self.record("set_is_executable", format!("executable:{is_executable}"))
        }
    }

    fn read_commands(xml: &str) -> (Result<(), CommandError>, Vec<String>) {
        let mut builder = RecordingCommandBuilder::new();
        let result = CommandReader::read_xml(&mut xml.as_bytes(), &mut builder);
        (result, builder.events)
    }

    fn read_associations(xml: &str) -> (Result<(), CommandError>, Vec<String>) {
        let mut builder = RecordingAssociationBuilder::new();
        let result = AssociationReader::read_xml(&mut xml.as_bytes(), &mut builder);
        (result, builder.events)
    }

    #[test]
    fn decode_entities__named_and_numeric__decodes() {
        assert_eq!(decode_entities("a &amp; &lt;&gt;&quot;&apos; b").expect("ok"), "a & <>\"' b");
        assert_eq!(decode_entities("&#65;&#x42;&#X43;").expect("ok"), "ABC");
        assert_eq!(decode_entities("plain").expect("ok"), "plain");
        assert_eq!(decode_entities("").expect("ok"), "");
    }

    #[test]
    fn decode_entities__malformed__xml_errors() {
        for raw in
            ["&amp", "&unknown;", "&#;", "&#x;", "&#xZZ;", "&#99999999;", "&#0;", "&#x110000;"]
        {
            let error = decode_entities(raw).expect_err(raw);
            assert!(matches!(error, CommandError::Xml(_)), "{raw}: {error}");
        }
    }

    #[test]
    fn parse__events__handles_comments_cdata_declarations_and_entities() {
        let xml = "\u{feff}<?xml version=\"1.0\"?>\n<!-- c --><root a=\"1 &amp; 2\" b='&#65;'>text<![CDATA[<ignored>]]><child/><?pi x?></root>";
        let mut events = Vec::new();
        let mut callback = |event: XmlEvent| -> Result<(), CommandError> {
            match event {
                XmlEvent::Start { name, attributes } => {
                    events.push(format!("s:{name}:{attributes:?}"));
                }
                XmlEvent::End { name } => events.push(format!("e:{name}")),
            }
            Ok(())
        };
        parse(xml, &mut callback).expect("parse");
        assert_eq!(
            events,
            ["s:root:[(\"a\", \"1 & 2\"), (\"b\", \"A\")]", "s:child:[]", "e:child", "e:root"]
        );
    }

    #[test]
    fn parse__doctype_internal_subset__skipped() {
        let xml = "<!DOCTYPE root [ <!ELEMENT root EMPTY> ] > <root/>";
        let mut names = Vec::new();
        let mut callback = |event: XmlEvent| -> Result<(), CommandError> {
            if let XmlEvent::Start { name, .. } = event {
                names.push(name);
            }
            Ok(())
        };
        parse(xml, &mut callback).expect("parse");
        assert_eq!(names, ["root"]);
    }

    #[test]
    fn parse__malformed_inputs__return_xml_error() {
        let cases = [
            ("<", "unexpected end"),
            ("<a", "unexpected end in tag"),
            ("<a></b>", "mismatched closing tag"),
            ("</a>", "unexpected closing tag"),
            ("<a>", "unclosed element"),
            ("<a x='1' x='2'/>", "duplicate attribute"),
            ("<a x/>", "expected '='"),
            ("<a x=1/>", "must be quoted"),
            ("<a x='1/>", "unterminated attribute value"),
            ("<a x='</a>", "'<' is not allowed"),
            ("<a x='bad &bogus;'/>", "unknown entity"),
            ("<a x='bad &amp'/>", "unterminated entity"),
            ("<!-- open", "unterminated comment"),
            ("<![CDATA[ open", "unterminated CDATA"),
            ("<?pi open", "unterminated processing instruction"),
            ("<!DOCTYPE open", "unterminated declaration"),
            ("<>", "expected element name"),
            ("<a ='v'/>", "expected attribute name"),
            ("<a/ >", "expected '>' after '/'"),
        ];
        for (xml, needle) in cases {
            let mut counter = 0_usize;
            let mut callback = |_event: XmlEvent| -> Result<(), CommandError> {
                counter += 1;
                Ok(())
            };
            let error = parse(xml, &mut callback).expect_err(xml);
            match error {
                CommandError::Xml(message) => {
                    assert!(message.contains(needle), "{xml}: {message} != {needle}");
                }
                other => panic!("{xml}: unexpected error {other}"),
            }
        }
    }

    #[test]
    fn parse__callback_error__propagates_unchanged() {
        let mut callback = |_event: XmlEvent| -> Result<(), CommandError> {
            Err(CommandError::Yaml("callback".to_owned()))
        };
        let error = parse("<a/>", &mut callback).expect_err("callback");
        assert!(matches!(error, CommandError::Yaml(message) if message == "callback"));
    }

    #[test]
    fn command_reader__valid_file__emits_commands_like_java() {
        let xml = r#"<?xml version="1.0"?>
<commands>
    <command alias="open" value="open $f" type="system" display="Open"/>
    <command alias="view" value="less $f"/>
    <command alias="invis" value="run $f" type="invisible"/>
    <command alias="weird" value="do $f" type="other"/>
    <command alias="mac" value="open -a Finder $f"/>
    <command alias="missingValue"/>
    <command value="missing alias"/>
    <command alias="entities" value="echo &quot;$f&quot; &amp; &#65;" display="A &amp; B"/>
    <unknown alias="x" value="y"/>
    <command alias="nested" value="n"/>
</commands>
"#;
        let (result, events) = read_commands(xml);
        result.expect("read");
        assert_eq!(
            events,
            [
                "start",
                "command:open:Open:open $f:SYSTEM_COMMAND",
                "command:view:view:less $f:NORMAL_COMMAND",
                "command:invis:invis:run $f:INVISIBLE_COMMAND",
                "command:weird:weird:do $f:NORMAL_COMMAND",
                "command:entities:A & B:echo \"$f\" & A:NORMAL_COMMAND",
                "command:nested:nested:n:NORMAL_COMMAND",
                "end"
            ]
        );
    }

    #[test]
    fn command_reader__builder_failures__call_end_and_report_error() {
        let mut builder = RecordingCommandBuilder::new();
        builder.fail_add = true;
        let mut input: &[u8] = b"<commands><command alias='a' value='b'/></commands>";
        let result = CommandReader::read_xml(&mut input, &mut builder);
        assert!(matches!(result, Err(CommandError::Yaml(message)) if message == "add failed"));
        assert_eq!(builder.events, ["start", "command:a:a:b:NORMAL_COMMAND", "end"]);

        let mut builder = RecordingCommandBuilder::new();
        builder.fail_end = true;
        let mut input: &[u8] = b"<commands/>";
        let result = CommandReader::read_xml(&mut input, &mut builder);
        assert!(matches!(result, Err(CommandError::Yaml(message)) if message == "end failed"));

        let mut builder = RecordingCommandBuilder::new();
        builder.fail_start = true;
        let mut input: &[u8] = b"<commands/>";
        let result = CommandReader::read_xml(&mut input, &mut builder);
        assert!(matches!(result, Err(CommandError::Yaml(message)) if message == "start failed"));
        assert_eq!(builder.events, ["start"]);
    }

    #[test]
    fn command_reader__invalid_xml_and_utf8__errors() {
        let (result, events) = read_commands("<commands><command></commands>");
        assert!(matches!(result, Err(CommandError::Xml(_))));
        assert_eq!(events, ["start", "end"]);

        let mut builder = RecordingCommandBuilder::new();
        let result = CommandReader::read_xml(&mut [0xff_u8].as_slice(), &mut builder);
        assert!(matches!(result, Err(CommandError::Io(_))));
        assert_eq!(builder.events.len(), 0);
    }

    #[test]
    fn association_reader__valid_file__emits_events_like_java() {
        let xml = r#"<?xml version="1.0"?>
<associations>
    <association command="open">
        <filename value=".*\.txt" case_sensitive="false"/>
        <filename value="^a" case_sensitive="true"/>
        <filename value="no-attr"/>
        <hidden value="true"/>
        <symlink value="false"/>
        <readable value="true"/>
        <writable value="false"/>
        <executable value="TRUE"/>
        <unknown value="x"/>
        <unknown/>
        <filename/>
    </association>
    <association/>
    <association command="empty"></association>
    <association command="self"/>
    <nested><association command="inside"/></nested>
</associations>
"#;
        let (result, events) = read_associations(xml);
        result.expect("read");
        assert_eq!(
            events,
            [
                "start",
                "start_association:open",
                "mask:.*\\.txt:false",
                "mask:^a:true",
                "mask:no-attr:true",
                "hidden:true",
                "symlink:false",
                "readable:true",
                "writable:false",
                "executable:false",
                "end_association",
                "start_association:empty",
                "end_association",
                "start_association:self",
                "end_association",
                "start_association:inside",
                "end_association",
                "end"
            ]
        );
    }

    #[test]
    fn association_reader__builder_failures__call_end_and_report_error() {
        for event_name in [
            "start_association",
            "end_association",
            "set_mask",
            "set_is_hidden",
            "set_is_symlink",
            "set_is_readable",
            "set_is_writable",
            "set_is_executable",
        ] {
            let mut builder = RecordingAssociationBuilder::new();
            builder.fail_on = Some(event_name);
            let xml = "<associations><association command='c'><filename value='x'/><hidden value='true'/><symlink value='true'/><readable value='true'/><writable value='true'/><executable value='true'/></association></associations>";
            let mut input = xml.as_bytes();
            let result = AssociationReader::read_xml(&mut input, &mut builder);
            assert!(result.is_err(), "{event_name}");
            assert_eq!(builder.events.last().map(String::as_str), Some("end"), "{event_name}");
        }

        let mut builder = RecordingAssociationBuilder::new();
        builder.fail_on = Some("start_building");
        let mut input: &[u8] = b"<associations/>";
        let result = AssociationReader::read_xml(&mut input, &mut builder);
        assert!(result.is_err());
        assert_eq!(builder.events, ["start"]);

        let mut builder = RecordingAssociationBuilder::new();
        builder.fail_on = Some("end_building");
        let mut input: &[u8] = b"<associations/>";
        let result = AssociationReader::read_xml(&mut input, &mut builder);
        assert!(result.is_err());
    }

    #[test]
    fn association_reader__invalid_xml__xml_error() {
        let (result, events) = read_associations("<associations><association></associations>");
        assert!(matches!(result, Err(CommandError::Xml(_))));
        assert_eq!(events, ["start", "end"]);
    }
}
