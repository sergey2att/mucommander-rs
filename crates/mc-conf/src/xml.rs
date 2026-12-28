//! XML-формат конфигурации: читатель и писатель (порты
//! `XmlConfigurationReader` и `XmlConfigurationWriter`).
//!
//! Формат: первый элемент — корень (`prefs` по умолчанию), он не входит в
//! имена секций. Элемент без вложенных элементов — переменная, её значение
//! равно обрезанному (по правилам Java `String.trim()`) тексту; пустые
//! значения игнорируются. Элемент с вложенными элементами — секция, текст
//! внутри неё игнорируется. Атрибуты читаются и отбрасываются.
//!
//! Вывод писателя побайтово повторяет SAX-трансформер Java-оригинала:
//! декларация с `standalone="yes"`, отступ 4 пробела, пустые элементы и
//! секции самозакрываются, `& < >` и `\r` экранируются, не-ASCII из
//! диапазонов `0x7F..=0x9F` и выше `U+FFFF` пишутся десятичными
//! символьными ссылками. Порядок переменных/секций — лексикографический
//! (`BTreeMap` в модели).

use std::io::{Read, Write};

use crate::io::{ConfIoError, ConfigurationBuilder, ConfigurationReader, read_utf8};

const XML_DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const INDENT: usize = 4;

/// Читатель XML-конфигурации (порт `XmlConfigurationReader`).
#[derive(Debug, Clone, Copy, Default)]
pub struct XmlConfigurationReader;

impl XmlConfigurationReader {
    /// Создаёт читатель XML.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl ConfigurationReader for XmlConfigurationReader {
    fn read(
        &mut self,
        input: &mut dyn Read,
        builder: &mut dyn ConfigurationBuilder,
    ) -> Result<(), ConfIoError> {
        let text = read_utf8(input)?;
        if text.contains('\r') {
            let normalized = normalize_newlines(&text);
            Parser::new(&normalized, builder).parse()
        } else {
            Parser::new(&text, builder).parse()
        }
    }
}

/// Писатель XML-конфигурации (порт `XmlConfigurationWriter`).
///
/// Реализует [`ConfigurationBuilder`]: его вызывает
/// [`crate::Configuration::write_with`] или [`crate::Configuration::write_xml`].
pub struct XmlConfigurationWriter<W: Write> {
    out: W,
    root: String,
    depth: usize,
    pending: Option<String>,
    at_line_start: bool,
}

impl<W: Write> XmlConfigurationWriter<W> {
    /// Создаёт писатель с корневым элементом `prefs`.
    #[must_use]
    pub fn new(out: W) -> Self {
        Self::with_root(out, "prefs")
    }

    /// Создаёт писатель с указанным корневым элементом.
    #[must_use]
    pub fn with_root(out: W, root: impl Into<String>) -> Self {
        Self { out, root: root.into(), depth: 0, pending: None, at_line_start: true }
    }

    fn start_element(&mut self, name: &str) -> Result<(), ConfIoError> {
        if self.pending.take().is_some() {
            self.out.write_all(b">\n")?;
            self.at_line_start = true;
        }
        if self.at_line_start {
            for _ in 0..self.depth.saturating_mul(INDENT) {
                self.out.write_all(b" ")?;
            }
        }
        self.out.write_all(b"<")?;
        self.out.write_all(name.as_bytes())?;
        self.pending = Some(name.to_owned());
        self.depth += 1;
        self.at_line_start = false;
        Ok(())
    }

    fn end_element(&mut self, name: &str) -> Result<(), ConfIoError> {
        if self.pending.take().is_some() {
            self.out.write_all(b"/>\n")?;
            self.depth = self.depth.saturating_sub(1);
            self.at_line_start = true;
            return Ok(());
        }
        self.depth = self.depth.saturating_sub(1);
        if self.at_line_start {
            for _ in 0..self.depth.saturating_mul(INDENT) {
                self.out.write_all(b" ")?;
            }
        }
        self.out.write_all(b"</")?;
        self.out.write_all(name.as_bytes())?;
        self.out.write_all(b">\n")?;
        self.at_line_start = true;
        Ok(())
    }

    fn write_text(&mut self, text: &str) -> Result<(), ConfIoError> {
        if text.is_empty() {
            return Ok(());
        }
        if let Some(bad) = find_invalid_xml_char(text) {
            return Err(ConfIoError::Writer(format!(
                "An invalid XML character (Unicode: 0x{:x}) was found in the node's character data content.",
                u32::from(bad)
            )));
        }
        if self.pending.take().is_some() {
            self.out.write_all(b">")?;
        }
        for ch in text.chars() {
            match ch {
                '&' => self.out.write_all(b"&amp;")?,
                '<' => self.out.write_all(b"&lt;")?,
                '>' => self.out.write_all(b"&gt;")?,
                '\r' => self.out.write_all(b"&#13;")?,
                ch if (0x7F..=0x9F).contains(&u32::from(ch)) || u32::from(ch) > 0xFFFF => {
                    write!(self.out, "&#{};", u32::from(ch))?;
                }
                other => {
                    let mut buffer = [0_u8; 4];
                    self.out.write_all(other.encode_utf8(&mut buffer).as_bytes())?;
                }
            }
        }
        self.at_line_start = false;
        Ok(())
    }
}

impl<W: Write> ConfigurationBuilder for XmlConfigurationWriter<W> {
    fn start_configuration(&mut self) -> Result<(), ConfIoError> {
        self.out.write_all(XML_DECLARATION.as_bytes())?;
        self.at_line_start = true;
        let root = self.root.clone();
        self.start_element(&root)
    }

    fn end_configuration(&mut self) -> Result<(), ConfIoError> {
        let root = self.root.clone();
        self.end_element(&root)?;
        self.out.flush()?;
        Ok(())
    }

    fn start_section(&mut self, name: &str) -> Result<(), ConfIoError> {
        self.start_element(name)
    }

    fn end_section(&mut self, name: &str) -> Result<(), ConfIoError> {
        self.end_element(name)
    }

    fn add_variable(&mut self, name: &str, value: &str) -> Result<(), ConfIoError> {
        self.start_element(name)?;
        self.write_text(value)?;
        self.end_element(name)
    }
}

const fn is_xml_whitespace_byte(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

fn is_xml_char(ch: char) -> bool {
    matches!(ch, '\t' | '\n' | '\r')
        || matches!(u32::from(ch), 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x0010_FFFF)
}

fn find_invalid_xml_char(text: &str) -> Option<char> {
    text.chars().find(|&ch| !is_xml_char(ch))
}

fn is_name_start(ch: char) -> bool {
    ch == '_' || ch == ':' || ch.is_alphabetic()
}

fn is_name_char(ch: char) -> bool {
    is_name_start(ch) || ch.is_ascii_digit() || matches!(ch, '-' | '.')
}

const fn is_java_space(ch: char) -> bool {
    ch <= ' '
}

fn java_trim(value: &str) -> &str {
    value.trim_matches(is_java_space)
}

fn normalize_newlines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

struct Parser<'a> {
    input: &'a str,
    pos: usize,
    builder: &'a mut dyn ConfigurationBuilder,
    depth: usize,
    buffer: String,
    item_name: Option<&'a str>,
    is_variable: bool,
    root_seen: bool,
    open_elements: Vec<&'a str>,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str, builder: &'a mut dyn ConfigurationBuilder) -> Self {
        Self {
            input,
            pos: 0,
            builder,
            depth: 0,
            buffer: String::new(),
            item_name: None,
            is_variable: false,
            root_seen: false,
            open_elements: Vec::new(),
        }
    }

    const fn bytes(&self) -> &'a [u8] {
        self.input.as_bytes()
    }

    fn peek_char(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }

    fn next_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn starts_with(&self, literal: &str) -> bool {
        self.input[self.pos..].starts_with(literal)
    }

    fn expect(&mut self, literal: &str) -> Result<(), ConfIoError> {
        if self.starts_with(literal) {
            self.pos += literal.len();
            Ok(())
        } else {
            Err(self.error(format!("expected {literal:?}")))
        }
    }

    fn error(&self, message: impl Into<String>) -> ConfIoError {
        let prefix = &self.input[..self.pos];
        let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let column = prefix.rsplit('\n').next().map_or(1, |last| last.chars().count() + 1);
        ConfIoError::format(message, Some(line), Some(column))
    }

    fn skip_whitespace(&mut self) {
        let bytes = self.bytes();
        while let Some(&byte) = bytes.get(self.pos) {
            if is_xml_whitespace_byte(byte) {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse(mut self) -> Result<(), ConfIoError> {
        self.builder.start_configuration()?;
        self.parse_document()?;
        self.builder.end_configuration()
    }

    fn parse_document(&mut self) -> Result<(), ConfIoError> {
        let len = self.input.len();
        while self.pos < len {
            let byte = self.bytes()[self.pos];
            if byte == b'<' {
                self.parse_markup()?;
            } else if self.depth > 0 {
                self.parse_characters()?;
            } else if is_xml_whitespace_byte(byte) {
                self.pos += 1;
            } else if self.root_seen {
                return Err(self.error("Content is not allowed in epilog."));
            } else {
                return Err(self.error("Content is not allowed in prolog."));
            }
        }
        if !self.root_seen {
            return Err(self.error("Premature end of file."));
        }
        if let Some(open) = self.open_elements.last() {
            return Err(self.error(format!(
                "The element type \"{open}\" must be terminated by the matching end-tag \"</{open}>\"."
            )));
        }
        Ok(())
    }

    fn parse_markup(&mut self) -> Result<(), ConfIoError> {
        match self.bytes().get(self.pos + 1).copied() {
            Some(b'!') => {
                if self.starts_with("<!--") {
                    self.parse_comment()
                } else if self.starts_with("<![CDATA[") {
                    if self.depth == 0 {
                        Err(self.error("CDATA is not allowed outside the root element."))
                    } else {
                        self.parse_cdata()
                    }
                } else if self.starts_with("<!DOCTYPE") {
                    if self.root_seen {
                        Err(self.error("DOCTYPE is only allowed before the root element."))
                    } else {
                        self.parse_doctype()
                    }
                } else {
                    Err(self.error("Unsupported markup declaration."))
                }
            }
            Some(b'?') => self.parse_processing_instruction(),
            Some(b'/') => self.parse_end_tag(),
            _ => {
                if self.depth == 0 && self.root_seen {
                    Err(self.error(
                        "The markup in the document following the root element must be well-formed.",
                    ))
                } else {
                    self.parse_start_tag()
                }
            }
        }
    }

    fn parse_comment(&mut self) -> Result<(), ConfIoError> {
        self.expect("<!--")?;
        while self.pos < self.input.len() {
            if self.starts_with("-->") {
                return self.expect("-->");
            }
            self.next_char();
        }
        Err(self.error("Unterminated comment."))
    }

    fn parse_processing_instruction(&mut self) -> Result<(), ConfIoError> {
        self.expect("<?")?;
        while self.pos < self.input.len() {
            if self.starts_with("?>") {
                return self.expect("?>");
            }
            self.next_char();
        }
        Err(self.error("Unterminated processing instruction."))
    }

    fn parse_doctype(&mut self) -> Result<(), ConfIoError> {
        self.expect("<!DOCTYPE")?;
        let mut quote: Option<char> = None;
        let mut subset_depth: usize = 0;
        while let Some(ch) = self.next_char() {
            if let Some(active) = quote {
                if ch == active {
                    quote = None;
                }
            } else {
                match ch {
                    '"' | '\'' => quote = Some(ch),
                    '[' => subset_depth += 1,
                    ']' => subset_depth = subset_depth.saturating_sub(1),
                    '>' if subset_depth == 0 => return Ok(()),
                    _ => {}
                }
            }
        }
        Err(self.error("Unterminated DOCTYPE declaration."))
    }

    fn validate_text_range(&mut self, start: usize, end: usize) -> Result<(), ConfIoError> {
        let chunk = &self.input[start..end];
        let bytes = chunk.as_bytes();
        if bytes.iter().all(|byte| *byte < 0x80) {
            for (offset, &byte) in bytes.iter().enumerate() {
                if byte < 0x20 && !matches!(byte, b'\t' | b'\n' | b'\r') {
                    self.pos = start + offset;
                    return Err(self.error(format!(
                        "An invalid XML character (Unicode: 0x{byte:x}) was found."
                    )));
                }
            }
            return Ok(());
        }
        for (offset, ch) in chunk.char_indices() {
            if !is_xml_char(ch) {
                self.pos = start + offset;
                return Err(self.error(format!(
                    "An invalid XML character (Unicode: 0x{:x}) was found.",
                    u32::from(ch)
                )));
            }
        }
        Ok(())
    }

    fn parse_cdata(&mut self) -> Result<(), ConfIoError> {
        self.expect("<![CDATA[")?;
        let start = self.pos;
        let bytes = self.bytes();
        let mut end = start;
        let len = bytes.len();
        while end + 2 < len {
            if bytes[end] == b']' && bytes[end + 1] == b']' && bytes[end + 2] == b'>' {
                self.validate_text_range(start, end)?;
                self.buffer.push_str(&self.input[start..end]);
                self.pos = end + 3;
                return Ok(());
            }
            end += 1;
        }
        self.pos = len;
        Err(self.error("Unterminated CDATA section."))
    }

    fn parse_characters(&mut self) -> Result<(), ConfIoError> {
        let len = self.input.len();
        loop {
            let start = self.pos;
            let bytes = self.bytes();
            let mut end = start;
            while end < len {
                let byte = bytes[end];
                if byte == b'<' || byte == b'&' {
                    break;
                }
                if byte == b']' && end + 2 < len && bytes[end + 1] == b']' && bytes[end + 2] == b'>'
                {
                    self.pos = end;
                    return Err(
                        self.error("The character sequence \"]]>\" is not allowed in text.")
                    );
                }
                if byte < 0x80 {
                    end += 1;
                } else {
                    let Some(ch) = self.input[end..].chars().next() else { break };
                    end += ch.len_utf8();
                }
            }
            self.validate_text_range(start, end)?;
            self.buffer.push_str(&self.input[start..end]);
            self.pos = end;
            if end >= len || bytes[end] == b'<' {
                return Ok(());
            }
            let decoded = self.parse_entity()?;
            self.buffer.push(decoded);
        }
    }

    fn parse_entity(&mut self) -> Result<char, ConfIoError> {
        self.expect("&")?;
        let start = self.pos;
        let bytes = self.bytes();
        let mut end = start;
        let mut count = 0_usize;
        loop {
            let Some(&byte) = bytes.get(end) else {
                return Err(self.error("Unterminated entity reference."));
            };
            if byte == b';' {
                break;
            }
            count += 1;
            if count > 16 {
                return Err(self.error("Entity reference is too long."));
            }
            if byte < 0x80 {
                end += 1;
            } else {
                let Some(ch) = self.input[end..].chars().next() else { break };
                end += ch.len_utf8();
            }
        }
        let body = &self.input[start..end];
        self.pos = end + 1;
        if let Some(reference) = body.strip_prefix('#') {
            let (digits, radix) = reference
                .strip_prefix('x')
                .or_else(|| reference.strip_prefix('X'))
                .map_or((reference, 10), |hex| (hex, 16));
            let Ok(value) = u32::from_str_radix(digits, radix) else {
                return Err(self.error(format!("Invalid character reference \"&#{reference};\".")));
            };
            let Some(ch) = char::from_u32(value) else {
                return Err(self.error(format!("Invalid character reference \"&#{reference};\".")));
            };
            if !is_xml_char(ch) {
                return Err(self.error(format!("Invalid character reference \"&#{reference};\".")));
            }
            return Ok(ch);
        }
        match body {
            "amp" => Ok('&'),
            "lt" => Ok('<'),
            "gt" => Ok('>'),
            "quot" => Ok('"'),
            "apos" => Ok('\''),
            _ => {
                Err(self.error(format!("The entity \"{body}\" was referenced, but not declared.")))
            }
        }
    }

    fn parse_name(&mut self) -> Result<&'a str, ConfIoError> {
        let start = self.pos;
        let Some(first) = self.peek_char() else {
            return Err(self.error("Unexpected end of file in XML name."));
        };
        if !is_name_start(first) {
            return Err(self.error(format!("Invalid XML name character {first:?}.")));
        }
        self.pos += first.len_utf8();
        let bytes = self.bytes();
        while self.pos < bytes.len() {
            let byte = bytes[self.pos];
            if byte < 0x80 {
                if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'-' | b'.') {
                    self.pos += 1;
                } else {
                    break;
                }
            } else {
                let Some(ch) = self.input[self.pos..].chars().next() else { break };
                if is_name_char(ch) {
                    self.pos += ch.len_utf8();
                } else {
                    break;
                }
            }
        }
        Ok(&self.input[start..self.pos])
    }

    fn parse_attribute_value(&mut self) -> Result<(), ConfIoError> {
        let quote = match self.next_char() {
            Some('"') => '"',
            Some('\'') => '\'',
            Some(other) => {
                return Err(self.error(format!("Expected attribute quote, got {other:?}.")));
            }
            None => return Err(self.error("Unexpected end of file in attribute value.")),
        };
        loop {
            let Some(ch) = self.peek_char() else {
                return Err(self.error("Unterminated attribute value."));
            };
            if ch == quote {
                self.pos += ch.len_utf8();
                return Ok(());
            }
            if ch == '<' {
                return Err(self.error("`<` is not allowed in attribute value."));
            }
            if ch == '&' {
                let _decoded = self.parse_entity()?;
            } else {
                if !is_xml_char(ch) {
                    return Err(self.error(format!(
                        "An invalid XML character (Unicode: 0x{:x}) was found.",
                        u32::from(ch)
                    )));
                }
                self.pos += ch.len_utf8();
            }
        }
    }

    fn parse_start_tag(&mut self) -> Result<(), ConfIoError> {
        self.expect("<")?;
        let name = self.parse_name()?;
        let self_closing = loop {
            self.skip_whitespace();
            if self.starts_with("/>") {
                self.expect("/>")?;
                break true;
            }
            if self.starts_with(">") {
                self.expect(">")?;
                break false;
            }
            if self.pos >= self.input.len() {
                return Err(self.error("Unterminated start tag."));
            }
            let _attribute = self.parse_name()?;
            self.skip_whitespace();
            self.expect("=")?;
            self.skip_whitespace();
            self.parse_attribute_value()?;
        };
        if !self_closing {
            self.open_elements.push(name);
        }
        if self.depth == 0 {
            self.root_seen = true;
        }
        self.handle_start(name, self_closing)
    }

    fn parse_end_tag(&mut self) -> Result<(), ConfIoError> {
        self.expect("</")?;
        let name = self.parse_name()?;
        self.skip_whitespace();
        self.expect(">")?;
        let Some(open) = self.open_elements.pop() else {
            return Err(self.error("Unexpected end tag."));
        };
        if open != name {
            return Err(self.error(format!(
                "The element type \"{open}\" must be terminated by the matching end-tag \"</{open}>\"."
            )));
        }
        self.handle_end(name)
    }

    fn handle_start(&mut self, name: &'a str, self_closing: bool) -> Result<(), ConfIoError> {
        self.depth += 1;
        if self.depth != 1 {
            if let Some(previous) = self.item_name.take() {
                self.builder.start_section(previous)?;
            }
            self.buffer.clear();
            self.item_name = Some(name);
            self.is_variable = true;
        }
        if self_closing {
            self.handle_end(name)?;
        }
        Ok(())
    }

    fn handle_end(&mut self, name: &'a str) -> Result<(), ConfIoError> {
        self.depth = self.depth.saturating_sub(1);
        if self.depth == 0 {
            return Ok(());
        }
        if self.is_variable {
            let trimmed = java_trim(&self.buffer);
            if !trimmed.is_empty() {
                self.builder.add_variable(name, trimmed)?;
            }
        } else {
            self.builder.end_section(name)?;
        }
        self.is_variable = false;
        self.item_name = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::ConfigurationReader;
    use std::io;

    struct FailingBuilder {
        fail_on: &'static str,
        calls: Vec<String>,
    }

    impl FailingBuilder {
        fn new(fail_on: &'static str) -> Self {
            Self { fail_on, calls: Vec::new() }
        }

        fn maybe_fail(&self, on: &'static str) -> Result<(), ConfIoError> {
            if self.fail_on == on {
                Err(ConfIoError::Structure(format!("builder failed on {on}")))
            } else {
                Ok(())
            }
        }
    }

    impl ConfigurationBuilder for FailingBuilder {
        fn start_configuration(&mut self) -> Result<(), ConfIoError> {
            self.maybe_fail("start_configuration")?;
            self.calls.push("start".to_owned());
            Ok(())
        }

        fn end_configuration(&mut self) -> Result<(), ConfIoError> {
            self.maybe_fail("end_configuration")?;
            self.calls.push("end".to_owned());
            Ok(())
        }

        fn start_section(&mut self, name: &str) -> Result<(), ConfIoError> {
            self.maybe_fail("start_section")?;
            self.calls.push(format!("+{name}"));
            Ok(())
        }

        fn end_section(&mut self, name: &str) -> Result<(), ConfIoError> {
            self.maybe_fail("end_section")?;
            self.calls.push(format!("-{name}"));
            Ok(())
        }

        fn add_variable(&mut self, name: &str, value: &str) -> Result<(), ConfIoError> {
            self.maybe_fail("add_variable")?;
            self.calls.push(format!("{name}={value}"));
            Ok(())
        }
    }

    fn parse_calls(xml: &str) -> Result<Vec<String>, ConfIoError> {
        let mut reader = XmlConfigurationReader::new();
        let mut builder = FailingBuilder::new("");
        reader.read(&mut xml.as_bytes(), &mut builder)?;
        Ok(builder.calls)
    }

    fn parse_error(xml: &str) -> ConfIoError {
        parse_calls(xml).expect_err("xml must fail")
    }

    #[test]
    fn new_and_default__reader__are_equal() {
        let reader = XmlConfigurationReader::new();
        let default = <XmlConfigurationReader as Default>::default();
        assert_eq!(format!("{reader:?}"), format!("{default:?}"));
        assert_eq!(format!("{reader:?}"), "XmlConfigurationReader");
    }

    #[test]
    fn read__nested_and_root_text__follows_java_state_machine() {
        let calls = parse_calls(
            "<prefs>root text<a>before<b>1</b>after<c>2</c></a><top>value</top></prefs>",
        )
        .expect("parse");
        assert_eq!(calls, ["start", "+a", "b=1", "c=2", "-a", "top=value", "end"]);
    }

    #[test]
    fn read__trimming_and_empty_leaves__skips_blank_values() {
        let calls =
            parse_calls("<prefs><a>  x  </a><b>   </b><c/><d>\u{00A0}</d></prefs>").expect("parse");
        assert_eq!(calls, ["start", "a=x", "d=\u{00A0}", "end"]);
    }

    #[test]
    fn read__entities_cdata_comments_attributes_and_doctype__decoded() {
        let xml = concat!(
            "<?xml version=\"1.0\"?>\n",
            "<!DOCTYPE prefs [ <!ENTITY x \"y\"> ]>\n",
            "<!-- comment -->",
            "<prefs attr=\"1\"><a>&lt;&gt;&amp;&quot;&apos;&#65;&#x42;</a>",
            "<b><![CDATA[<raw> & text]]></b></prefs>",
            "<?pi ignored?>"
        );
        let calls = parse_calls(xml).expect("parse");
        assert_eq!(calls, ["start", "a=<>&\"'AB", "b=<raw> & text", "end"]);
    }

    #[test]
    fn read__self_closing_sections_and_nested_empty__matches_java() {
        let calls = parse_calls("<prefs><a><b/></a><c/></prefs>").expect("parse");
        assert_eq!(calls, ["start", "+a", "-a", "end"]);
        let calls = parse_calls("<prefs/>").expect("parse");
        assert_eq!(calls, ["start", "end"]);
    }

    #[test]
    fn read__crlf_and_lone_cr__normalized_to_lf() {
        let calls = parse_calls("<prefs><a>line1\r\nline2\rline3</a></prefs>").expect("parse");
        assert_eq!(calls, ["start", "a=line1\nline2\nline3", "end"]);
    }

    #[test]
    fn read__duplicates__last_value_wins_and_sections_merge() {
        let calls = parse_calls("<prefs><a>1</a><a>2</a></prefs>").expect("parse");
        assert_eq!(calls, ["start", "a=1", "a=2", "end"]);
        let calls = parse_calls("<prefs><a><b>1</b></a><a><c>2</c></a></prefs>").expect("parse");
        assert_eq!(calls, ["start", "+a", "b=1", "-a", "+a", "c=2", "-a", "end"]);
    }

    #[test]
    fn read__entity_variants__decoded() {
        assert_eq!(parse_calls("<p><a>&#x1F600;</a></p>").expect("parse")[1], "a=😀");
        assert_eq!(parse_calls("<p><a>x&#10;y</a></p>").expect("parse")[1], "a=x\ny");
        assert_eq!(parse_calls("<p><a>&#10;</a></p>").expect("parse"), ["start", "end"]);
    }

    #[test]
    fn read__builder_errors__propagated_from_every_callback() {
        let xml = "<prefs><a><b>1</b></a></prefs>";
        for fail_on in [
            "start_configuration",
            "start_section",
            "add_variable",
            "end_section",
            "end_configuration",
        ] {
            let mut reader = XmlConfigurationReader::new();
            let mut builder = FailingBuilder::new(fail_on);
            let error = reader.read(&mut xml.as_bytes(), &mut builder).expect_err("must fail");
            assert_eq!(error.to_string(), format!("builder failed on {fail_on}"));
        }
    }

    #[test]
    fn read__invalid_utf8__format_error_without_location() {
        let mut reader = XmlConfigurationReader::new();
        let mut builder = FailingBuilder::new("");
        let mut input: &[u8] = &[0xFF];
        let error = reader.read(&mut input, &mut builder).expect_err("invalid utf8");
        assert!(matches!(error, ConfIoError::Format { line: None, column: None, .. }));
    }

    #[test]
    fn read__io_error__propagated() {
        struct FailingRead;
        impl Read for FailingRead {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("read boom"))
            }
        }
        let mut reader = XmlConfigurationReader::new();
        let mut builder = FailingBuilder::new("");
        let mut input = FailingRead;
        let error = reader.read(&mut input, &mut builder).expect_err("io");
        assert!(matches!(error, ConfIoError::Io(_)));
    }

    #[test]
    fn read__empty_and_prolog_epilog_errors__format_with_line() {
        for xml in ["", "   ", "\u{FEFF}<prefs/>", "text<prefs/>"] {
            let error = parse_error(xml);
            assert!(matches!(error, ConfIoError::Format { line: Some(_), column: Some(_), .. }));
        }
        let error = parse_error("<prefs/>trailing");
        assert!(error.to_string().contains("epilog"));
        let error = parse_error("<prefs/><prefs/>");
        assert!(error.to_string().contains("following the root element"));
        let error = parse_error("<prefs/><!DOCTYPE prefs>");
        assert!(error.to_string().contains("DOCTYPE"));
    }

    #[test]
    fn read__malformed_markup__format_errors() {
        let cases = [
            ("<", "Unexpected end of file in XML name"),
            ("<prefs><a>1</b></prefs>", "must be terminated"),
            ("<prefs><a>1</prefs>", "must be terminated"),
            ("<prefs><a>1</a>", "must be terminated"),
            ("<prefs></prefs", "expected"),
            ("<prefs><a x=1></a></prefs>", "Expected attribute quote"),
            ("<prefs><a x=\"1", "Unterminated attribute value"),
            ("<prefs><a x=\"<\"/></prefs>", "not allowed in attribute value"),
            ("<prefs><a x=\"1\" y/></prefs>", "expected"),
            ("<prefs><a x=", "Unexpected end of file in attribute value"),
            ("<prefs><a", "Unterminated start tag"),
            ("<prefs><a>&nbsp;</a></prefs>", "not declared"),
            ("<prefs><a>&amp</a></prefs>", "Unterminated entity reference"),
            ("<prefs><a>&#;</a></prefs>", "Invalid character reference"),
            ("<prefs><a>&#xZZ;</a></prefs>", "Invalid character reference"),
            ("<prefs><a>&#0;</a></prefs>", "Invalid character reference"),
            ("<prefs><a>&#xD800;</a></prefs>", "Invalid character reference"),
            ("<prefs><a>&#x110000;</a></prefs>", "Invalid character reference"),
            ("<prefs><a>&abcdefghijklmnopqrstuvwxyz;</a></prefs>", "too long"),
            ("<prefs><a>]]></a></prefs>", "]]>"),
            ("<prefs><!-- open</prefs>", "Unterminated comment"),
            ("<prefs><?pi</prefs>", "Unterminated processing instruction"),
            ("<!DOCTYPE prefs", "Unterminated DOCTYPE"),
            ("<prefs><![CDATA[x</prefs>", "Unterminated CDATA"),
            ("<![CDATA[x]]>", "CDATA is not allowed"),
            ("<prefs><!ELEMENT x></prefs>", "Unsupported markup declaration"),
            ("<prefs></wrong>", "must be terminated"),
            ("<prefs><a x=\"1\" x=\"2\"/></prefs>", "ok"),
            ("<prefs><><a/></prefs>", "Invalid XML name character"),
            ("<prefs><a><b>1</b></a></prefs>", "ok"),
        ];
        for (xml, needle) in cases {
            if needle == "ok" {
                assert!(parse_calls(xml).is_ok(), "expected ok for {xml}");
            } else {
                let error = parse_error(xml);
                assert!(
                    error.to_string().contains(needle),
                    "for {xml}: {error} (expected {needle})"
                );
            }
        }
    }

    #[test]
    fn read__invalid_literal_and_cdata_chars__format_errors() {
        let error = parse_error("<prefs><a>\u{0001}</a></prefs>");
        assert!(error.to_string().contains("invalid XML character"));
        let error = parse_error("<prefs><a x=\"\u{0001}\"/></prefs>");
        assert!(error.to_string().contains("invalid XML character"));
        let error = parse_error("<prefs><![CDATA[\u{0001}]]></prefs>");
        assert!(error.to_string().contains("invalid XML character"));
        let error = parse_error("<prefs><a>&#1;</a></prefs>");
        assert!(error.to_string().contains("Invalid character reference"));
        let error = parse_error("</prefs>");
        assert!(error.to_string().contains("Unexpected end tag"));
        let error = parse_error("<prefs><a>&#x;</a></prefs>");
        assert!(error.to_string().contains("Invalid character reference"));
    }

    #[test]
    fn normalize_newlines__no_cr_crlf_lone_cr__normalizes() {
        assert_eq!(normalize_newlines("abc"), "abc");
        assert_eq!(normalize_newlines("a\r\nb\rc\n"), "a\nb\nc\n");
        assert_eq!(normalize_newlines("a\r\rb"), "a\n\nb");
    }

    #[test]
    fn helpers__trim_names_and_chars__behave_as_expected() {
        assert!(is_xml_whitespace_byte(b' '));
        assert!(!is_xml_whitespace_byte(b'x'));
        assert!(is_xml_char('\t'));
        assert!(!is_xml_char('\u{0001}'));
        assert!(!is_xml_char('\u{FFFE}'));
        assert_eq!(find_invalid_xml_char("ok"), None);
        assert_eq!(find_invalid_xml_char("a\u{0001}"), Some('\u{0001}'));
        assert!(is_name_start('_'));
        assert!(is_name_start(':'));
        assert!(is_name_start('a'));
        assert!(is_name_start('я'));
        assert!(!is_name_start('1'));
        assert!(is_name_char('1'));
        assert!(is_name_char('-'));
        assert!(is_name_char('.'));
        assert!(!is_name_char(' '));
        assert!(is_java_space(' '));
        assert!(is_java_space('\u{001F}'));
        assert!(!is_java_space('\u{00A0}'));
        assert_eq!(java_trim(" \t x \u{00A0} "), "x \u{00A0}");
    }

    #[test]
    fn writer__empty_root__prints_declaration_and_self_closing_root() {
        let mut out = Vec::new();
        let mut writer = XmlConfigurationWriter::new(&mut out);
        writer.start_configuration().expect("start");
        writer.end_configuration().expect("end");
        assert_eq!(
            String::from_utf8(out).expect("utf8"),
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<prefs/>\n"
        );
    }

    #[test]
    fn writer__with_root__uses_custom_root_name() {
        let mut out = Vec::new();
        let mut writer = XmlConfigurationWriter::with_root(&mut out, "preferences");
        writer.start_configuration().expect("start");
        writer.end_configuration().expect("end");
        assert!(String::from_utf8(out).expect("utf8").ends_with("<preferences/>\n"));
    }

    #[test]
    fn writer__nested_callbacks__match_java_indentation() {
        let mut out = Vec::new();
        let mut writer = XmlConfigurationWriter::new(&mut out);
        writer.start_configuration().expect("start");
        writer.add_variable("top", "value").expect("var");
        writer.start_section("a").expect("section");
        writer.add_variable("x", "1").expect("var");
        writer.start_section("b").expect("section");
        writer.add_variable("c", "line1\nline2\ttab").expect("var");
        writer.end_section("b").expect("end");
        writer.end_section("a").expect("end");
        writer.end_configuration().expect("end");
        assert_eq!(
            String::from_utf8(out).expect("utf8"),
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
             <prefs>\n\
             \x20   <top>value</top>\n\
             \x20   <a>\n\
             \x20       <x>1</x>\n\
             \x20       <b>\n\
             \x20           <c>line1\nline2\ttab</c>\n\
             \x20       </b>\n\
             \x20   </a>\n\
             </prefs>\n"
        );
    }

    #[test]
    fn writer__escaping_and_unicode__matches_java_serializer() {
        let mut out = Vec::new();
        let mut writer = XmlConfigurationWriter::new(&mut out);
        writer.start_configuration().expect("start");
        writer.add_variable("esc", "hello & <world> \"q\" 'x' > end").expect("var");
        writer.add_variable("ctrl", "a\rb\u{007F}\u{0080}\u{2028}").expect("var");
        writer.add_variable("emoji", "😀пробел").expect("var");
        writer.end_configuration().expect("end");
        let got = String::from_utf8(out).expect("utf8");
        assert!(got.contains("<esc>hello &amp; &lt;world&gt; \"q\" 'x' &gt; end</esc>"));
        assert!(got.contains("<ctrl>a&#13;b&#127;&#128;\u{2028}</ctrl>"));
        assert!(got.contains("<emoji>&#128512;пробел</emoji>"));
    }

    #[test]
    fn writer__empty_section_and_empty_value__self_close() {
        let mut out = Vec::new();
        let mut writer = XmlConfigurationWriter::new(&mut out);
        writer.start_configuration().expect("start");
        writer.start_section("empty").expect("section");
        writer.end_section("empty").expect("end");
        writer.add_variable("emptyval", "").expect("var");
        writer.end_configuration().expect("end");
        let got = String::from_utf8(out).expect("utf8");
        assert!(got.contains("    <empty/>\n    <emptyval/>\n"));
    }

    #[test]
    fn writer__invalid_xml_char__returns_writer_error() {
        let mut out = Vec::new();
        let mut writer = XmlConfigurationWriter::new(&mut out);
        writer.start_configuration().expect("start");
        let error = writer.add_variable("bad", "x\u{0001}y").expect_err("invalid");
        assert!(matches!(error, ConfIoError::Writer(_)));
        let error = writer.add_variable("bad", "x\u{000B}y").expect_err("invalid");
        assert!(matches!(error, ConfIoError::Writer(_)));
    }

    #[test]
    fn writer__unbalanced_end_calls__do_not_panic() {
        let mut out = Vec::new();
        let mut writer = XmlConfigurationWriter::new(&mut out);
        writer.start_configuration().expect("start");
        writer.start_section("a").expect("section");
        writer.end_section("ignored-name").expect("end");
        writer.end_configuration().expect("end");
        writer.end_configuration().expect("extra end");
        assert_ne!(out.len(), 0);
    }

    struct FailingWriter {
        fail_after: usize,
        written: usize,
        fail_flush: bool,
    }

    impl Write for FailingWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let remaining = self.fail_after.saturating_sub(self.written);
            if remaining == 0 {
                return Err(io::Error::other("write boom"));
            }
            let take = buf.len().min(remaining);
            self.written += take;
            Ok(take)
        }

        fn flush(&mut self) -> io::Result<()> {
            if self.fail_flush { Err(io::Error::other("flush boom")) } else { Ok(()) }
        }
    }

    fn write_sample<W: Write>(writer: &mut XmlConfigurationWriter<W>) -> Result<(), ConfIoError> {
        writer.start_configuration()?;
        writer.add_variable("a", "value & <x>")?;
        writer.start_section("s")?;
        writer.add_variable("b", "😀")?;
        writer.end_section("s")?;
        writer.end_configuration()
    }

    #[test]
    fn writer__io_errors_at_every_write_boundary__propagated() {
        let mut full = Vec::new();
        let mut writer = XmlConfigurationWriter::new(&mut full);
        write_sample(&mut writer).expect("sample");
        for fail_after in 0..full.len() {
            let failing = FailingWriter { fail_after, written: 0, fail_flush: false };
            let mut writer = XmlConfigurationWriter::new(failing);
            let error = write_sample(&mut writer).expect_err("must fail");
            assert!(matches!(error, ConfIoError::Io(_)), "fail_after={fail_after}");
        }
    }

    #[test]
    fn writer__flush_error__propagated() {
        let failing = FailingWriter { fail_after: usize::MAX, written: 0, fail_flush: true };
        let mut writer = XmlConfigurationWriter::new(failing);
        let error = write_sample(&mut writer).expect_err("flush must fail");
        assert_eq!(error.to_string(), "I/O error: flush boom");
    }
}
