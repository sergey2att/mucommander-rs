//! Property-подобный формат (Java `.properties`): читатель и писатель.
//!
//! Ключи свойств отображаются на дерево конфигурации по точкам: `a.b.c=1`
//! становится переменной `c` в секции `a.b` (пустые сегменты игнорируются,
//! как в [`crate::Configuration`]). Читатель повторяет семантику
//! `java.util.Properties.load(Reader)`: комментарии `#`/`!`, продолжение
//! строки обратной косой чертой, разделители `=`, `:` или пробел, escape-
//! последовательности `\t \n \r \f \uXXXX`. Писатель экранирует ключи и
//! значения по правилам `Properties.store(Writer)` без комментария с датой,
//! чтобы вывод был детерминированным.

use std::io::Write;

use crate::config::split_variable_name;
use crate::io::{ConfIoError, ConfigurationBuilder, ConfigurationReader, read_utf8};

/// Читатель property-подобного формата.
#[derive(Debug, Clone, Copy, Default)]
pub struct PropertiesReader;

impl PropertiesReader {
    /// Создаёт читатель свойств.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl ConfigurationReader for PropertiesReader {
    fn read(
        &mut self,
        input: &mut dyn std::io::Read,
        builder: &mut dyn ConfigurationBuilder,
    ) -> Result<(), ConfIoError> {
        let text = read_utf8(input)?;
        builder.start_configuration()?;
        for (key, value) in parse_properties(&text)? {
            let (sections, variable) = split_variable_name(&key);
            for section in &sections {
                builder.start_section(section)?;
            }
            builder.add_variable(variable, &value)?;
            for section in sections.iter().rev() {
                builder.end_section(section)?;
            }
        }
        builder.end_configuration()
    }
}

/// Разбирает property-подобный текст в упорядоченный список пар ключ/значение
/// без разбиения ключей по точкам (как `java.util.Properties.load(Reader)`).
///
/// Повторяет семантику [`PropertiesReader`]: комментарии `#`/`!`, продолжение
/// строк обратной косой чертой, разделители `=`, `:` или пробел, escape-
/// последовательности `\t \n \r \f \uXXXX`; при нескольких значениях одного
/// ключа сохраняются все пары в порядке появления (как в Java `Properties`,
/// где последнее значение перекрывает предыдущие).
///
/// # Errors
///
/// [`ConfIoError::Format`] с номером строки при некорректной `\uXXXX`-
/// последовательности или непарном суррогате (Rust `String` не хранит
/// непарные суррогаты UTF-16).
///
/// # Examples
///
/// ```
/// use mc_conf::parse_properties;
///
/// let pairs = parse_properties("a.b=1\n! comment\nc = \\u0416\n").expect("parse");
/// assert_eq!(pairs, vec![
///     ("a.b".to_owned(), "1".to_owned()),
///     ("c".to_owned(), "Ж".to_owned()),
/// ]);
/// ```
pub fn parse_properties(text: &str) -> Result<Vec<(String, String)>, ConfIoError> {
    let chars: Vec<char> = text.chars().collect();
    let mut pairs = Vec::new();
    let mut pos = 0_usize;
    let mut line = 1_usize;
    while let Some((logical, start_line)) = next_logical_line(&chars, &mut pos, &mut line)? {
        pairs.push(split_property(&logical, start_line)?);
    }
    Ok(pairs)
}

/// Писатель property-подобного формата.
pub struct PropertiesWriter<W: Write> {
    out: W,
    path: Vec<String>,
}

impl<W: Write> PropertiesWriter<W> {
    /// Создаёт писатель свойств в поток `out`.
    #[must_use]
    pub const fn new(out: W) -> Self {
        Self { out, path: Vec::new() }
    }
}

impl<W: Write> ConfigurationBuilder for PropertiesWriter<W> {
    fn start_configuration(&mut self) -> Result<(), ConfIoError> {
        self.path.clear();
        Ok(())
    }

    fn end_configuration(&mut self) -> Result<(), ConfIoError> {
        self.out.flush()?;
        Ok(())
    }

    fn start_section(&mut self, name: &str) -> Result<(), ConfIoError> {
        self.path.push(name.to_owned());
        Ok(())
    }

    fn end_section(&mut self, _name: &str) -> Result<(), ConfIoError> {
        let _ = self.path.pop();
        Ok(())
    }

    fn add_variable(&mut self, name: &str, value: &str) -> Result<(), ConfIoError> {
        let mut key = String::new();
        for section in &self.path {
            key.push_str(section);
            key.push('.');
        }
        key.push_str(name);
        let escaped_key = escape_property(&key, true);
        let escaped_value = escape_property(value, false);
        self.out.write_all(escaped_key.as_bytes())?;
        self.out.write_all(b"=")?;
        self.out.write_all(escaped_value.as_bytes())?;
        self.out.write_all(b"\n")?;
        Ok(())
    }
}

fn at(chars: &[char], pos: usize) -> Option<char> {
    chars.get(pos).copied()
}

fn consume_line_end(chars: &[char], pos: &mut usize, line: &mut usize) -> bool {
    match at(chars, *pos) {
        Some('\n') => {
            *pos += 1;
            *line += 1;
            true
        }
        Some('\r') => {
            *pos += 1;
            if at(chars, *pos) == Some('\n') {
                *pos += 1;
            }
            *line += 1;
            true
        }
        _ => false,
    }
}

fn trailing_backslashes_odd(text: &str) -> bool {
    let mut count = 0_usize;
    for ch in text.chars().rev() {
        if ch == '\\' {
            count += 1;
        } else {
            break;
        }
    }
    count % 2 == 1
}

fn next_logical_line(
    chars: &[char],
    pos: &mut usize,
    line: &mut usize,
) -> Result<Option<(String, usize)>, ConfIoError> {
    'outer: loop {
        loop {
            match at(chars, *pos) {
                Some(' ' | '\t' | '\u{000C}') => *pos += 1,
                Some('\n' | '\r') => {
                    consume_line_end(chars, pos, line);
                }
                None => return Ok(None),
                Some(_) => break,
            }
        }
        let start_line = *line;
        if matches!(at(chars, *pos), Some('#' | '!')) {
            loop {
                match at(chars, *pos) {
                    None => return Ok(None),
                    Some('\n' | '\r') => {
                        consume_line_end(chars, pos, line);
                        break;
                    }
                    Some(_) => *pos += 1,
                }
            }
            continue 'outer;
        }
        let mut text = String::new();
        loop {
            match at(chars, *pos) {
                None => {
                    if trailing_backslashes_odd(&text) {
                        let _ = text.pop();
                    }
                    return Ok(Some((text, start_line)));
                }
                Some('\n' | '\r') => {
                    consume_line_end(chars, pos, line);
                    if trailing_backslashes_odd(&text) {
                        let _ = text.pop();
                        while matches!(at(chars, *pos), Some(' ' | '\t' | '\u{000C}')) {
                            *pos += 1;
                        }
                        if matches!(at(chars, *pos), None | Some('\n' | '\r')) {
                            return Ok(Some((text, start_line)));
                        }
                    } else {
                        return Ok(Some((text, start_line)));
                    }
                }
                Some(ch) => {
                    text.push(ch);
                    *pos += 1;
                }
            }
        }
    }
}

fn load_convert(chars: &[char], line: usize) -> Result<String, ConfIoError> {
    let mut out = String::new();
    let mut index = 0_usize;
    while let Some(&ch) = chars.get(index) {
        index += 1;
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let Some(&escaped) = chars.get(index) else {
            break;
        };
        index += 1;
        match escaped {
            't' => out.push('\t'),
            'r' => out.push('\r'),
            'n' => out.push('\n'),
            'f' => out.push('\u{000C}'),
            'u' => {
                let code = parse_unicode_escape(chars, &mut index, line)?;
                if (0xD800..=0xDBFF).contains(&code) {
                    let next_u =
                        chars.get(index) == Some(&'\\') && chars.get(index + 1) == Some(&'u');
                    if next_u {
                        index += 2;
                        let low = parse_unicode_escape(chars, &mut index, line)?;
                        if (0xDC00..=0xDFFF).contains(&low) {
                            let scalar = 0x10000
                                + ((u32::from(code) - 0xD800) << 10)
                                + (u32::from(low) - 0xDC00);
                            // Инвариант: пара суррогатов всегда даёт скаляр <= U+10FFFF.
                            out.push(char::from_u32(scalar).unwrap_or('\u{FFFD}'));
                        } else {
                            return Err(malformed(line, "Unpaired surrogate in \\uxxxx escape."));
                        }
                    } else {
                        return Err(malformed(line, "Unpaired surrogate in \\uxxxx escape."));
                    }
                } else if (0xDC00..=0xDFFF).contains(&code) {
                    return Err(malformed(line, "Unpaired surrogate in \\uxxxx escape."));
                } else {
                    // Инвариант: не-суррогатная единица UTF-16 — валидный скаляр.
                    out.push(char::from_u32(u32::from(code)).unwrap_or('\u{FFFD}'));
                }
            }
            other => out.push(other),
        }
    }
    Ok(out)
}

fn parse_unicode_escape(
    chars: &[char],
    index: &mut usize,
    line: usize,
) -> Result<u16, ConfIoError> {
    let mut value = 0_u16;
    for _ in 0..4 {
        let Some(&ch) = chars.get(*index) else {
            return Err(malformed(line, "Malformed \\uxxxx encoding."));
        };
        let Some(digit) = ch.to_digit(16) else {
            return Err(malformed(line, "Malformed \\uxxxx encoding."));
        };
        *index += 1;
        value = (value << 4) | u16::try_from(digit).unwrap_or(0);
    }
    Ok(value)
}

fn malformed(line: usize, message: &str) -> ConfIoError {
    ConfIoError::format(message, Some(line), None)
}

fn split_property(line: &str, start_line: usize) -> Result<(String, String), ConfIoError> {
    let chars: Vec<char> = line.chars().collect();
    let limit = chars.len();
    let mut key_len = 0_usize;
    let mut value_start = limit;
    let mut has_separator = false;
    let mut preceding_backslash = false;
    while key_len < limit {
        let ch = chars[key_len];
        if (ch == '=' || ch == ':') && !preceding_backslash {
            value_start = key_len + 1;
            has_separator = true;
            break;
        }
        if matches!(ch, ' ' | '\t' | '\u{000C}') && !preceding_backslash {
            value_start = key_len + 1;
            break;
        }
        if ch == '\\' {
            preceding_backslash = !preceding_backslash;
        } else {
            preceding_backslash = false;
        }
        key_len += 1;
    }
    while value_start < limit {
        let ch = chars[value_start];
        if !matches!(ch, ' ' | '\t' | '\u{000C}') {
            if !has_separator && (ch == '=' || ch == ':') {
                has_separator = true;
            } else {
                break;
            }
        }
        value_start += 1;
    }
    let key = load_convert(&chars[..key_len], start_line)?;
    let value = load_convert(&chars[value_start..limit], start_line)?;
    Ok((key, value))
}

fn escape_property(raw: &str, escape_space: bool) -> String {
    let mut out = String::with_capacity(raw.len());
    for (index, ch) in raw.chars().enumerate() {
        match ch {
            ' ' => {
                if index == 0 || escape_space {
                    out.push('\\');
                }
                out.push(' ');
            }
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{000C}' => out.push_str("\\f"),
            '=' | ':' | '#' | '!' => {
                out.push('\\');
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::ConfigurationReader;
    use std::io;

    struct RecordingBuilder {
        events: Vec<String>,
        fail_on: &'static str,
    }

    impl RecordingBuilder {
        fn new() -> Self {
            Self { events: Vec::new(), fail_on: "" }
        }

        fn failing(fail_on: &'static str) -> Self {
            Self { events: Vec::new(), fail_on }
        }

        fn maybe_fail(&self, on: &'static str) -> Result<(), ConfIoError> {
            if self.fail_on == on {
                Err(ConfIoError::Structure(format!("failed {on}")))
            } else {
                Ok(())
            }
        }
    }

    impl ConfigurationBuilder for RecordingBuilder {
        fn start_configuration(&mut self) -> Result<(), ConfIoError> {
            self.maybe_fail("start_configuration")?;
            self.events.push("start".to_owned());
            Ok(())
        }

        fn end_configuration(&mut self) -> Result<(), ConfIoError> {
            self.maybe_fail("end_configuration")?;
            self.events.push("end".to_owned());
            Ok(())
        }

        fn start_section(&mut self, name: &str) -> Result<(), ConfIoError> {
            self.maybe_fail("start_section")?;
            self.events.push(format!("+{name}"));
            Ok(())
        }

        fn end_section(&mut self, name: &str) -> Result<(), ConfIoError> {
            self.maybe_fail("end_section")?;
            self.events.push(format!("-{name}"));
            Ok(())
        }

        fn add_variable(&mut self, name: &str, value: &str) -> Result<(), ConfIoError> {
            self.maybe_fail("add_variable")?;
            self.events.push(format!("{name}={value}"));
            Ok(())
        }
    }

    fn parse_props(input: &str) -> Result<Vec<String>, ConfIoError> {
        let mut reader = PropertiesReader::new();
        let mut builder = RecordingBuilder::new();
        reader.read(&mut input.as_bytes(), &mut builder)?;
        Ok(builder.events)
    }

    #[test]
    fn new_and_default__reader__are_equal() {
        assert_eq!(format!("{:?}", PropertiesReader::new()), "PropertiesReader");
        assert_eq!(
            format!("{:?}", <PropertiesReader as Default>::default()),
            format!("{:?}", PropertiesReader::new())
        );
    }

    #[test]
    fn parse_properties__dotted_keys_and_duplicates__keeps_raw_pairs() {
        assert_eq!(
            parse_properties("a.b=1\na.b=2\n!comment\n").expect("parse"),
            vec![("a.b".to_owned(), "1".to_owned()), ("a.b".to_owned(), "2".to_owned()),]
        );
        assert!(parse_properties("a=\\u00ZZ").is_err());
    }

    #[test]
    fn read__simple_and_dotted_keys__maps_sections() {
        let events = parse_props("a=1\nb.c=2\na.b:c\n").expect("parse");
        assert_eq!(events, ["start", "a=1", "+b", "c=2", "-b", "+a", "b=c", "-a", "end"]);
    }

    #[test]
    fn read__comments_blank_lines_and_whitespace__ignored() {
        let events =
            parse_props("  # comment\n ! second\n\n   a : b\nc d\ne\\ f= v\\ with\\ space\n")
                .expect("parse");
        assert_eq!(events, ["start", "a=b", "c=d", "e f=v with space", "end"]);
    }

    #[test]
    fn read__continuations__join_lines() {
        assert_eq!(
            parse_props("a=1\\\n   2\nb=3\n").expect("parse"),
            ["start", "a=12", "b=3", "end"]
        );
        assert_eq!(parse_props("a=1\\\\\nb=2\n").expect("parse"), ["start", "a=1\\", "b=2", "end"]);
        assert_eq!(parse_props("a\\\n\\\nb=1\n").expect("parse"), ["start", "ab=1", "end"]);
        assert_eq!(parse_props("a=1\\").expect("parse"), ["start", "a=1", "end"]);
        assert_eq!(parse_props("a=1\\\n\nb=2\n").expect("parse"), ["start", "a=1", "b=2", "end"]);
        assert_eq!(
            parse_props("a=1\\\n# not comment\n").expect("parse"),
            ["start", "a=1# not comment", "end"]
        );
        assert_eq!(
            parse_props("# comment\\\nstill comment\na=1\n").expect("parse"),
            ["start", "still=comment", "a=1", "end"]
        );
    }

    #[test]
    fn read__escapes_and_unicode__decoded() {
        assert_eq!(
            parse_props("a\\u0041=\\u0416\\t\\n\\r\\f\n").expect("parse"),
            ["start", "aA=Ж\t\n\r\u{000C}", "end"]
        );
        assert_eq!(parse_props("a=\\uD83D\\uDE00\n").expect("parse"), ["start", "a=😀", "end"]);
        assert_eq!(parse_props("a\\q=b\\z\n").expect("parse"), ["start", "aq=bz", "end"]);
        assert_eq!(parse_props("a=b\\:c\\=d\n").expect("parse"), ["start", "a=b:c=d", "end"]);
        assert_eq!(
            parse_props("\\#notcomment=1\n").expect("parse"),
            ["start", "#notcomment=1", "end"]
        );
    }

    #[test]
    fn read__line_endings_and_last_duplicate__matches_java() {
        assert_eq!(
            parse_props("a=1\r\nb=2\rc=3\r\n").expect("parse"),
            ["start", "a=1", "b=2", "c=3", "end"]
        );
        assert_eq!(parse_props("a=1\na=2\n").expect("parse"), ["start", "a=1", "a=2", "end"]);
        assert_eq!(parse_props("a=foo\\ bar\n").expect("parse"), ["start", "a=foo bar", "end"]);
    }

    #[test]
    fn read__empty_inputs_and_edge_keys__match_java() {
        assert_eq!(parse_props("").expect("parse"), ["start", "end"]);
        assert_eq!(parse_props("#x\n!y\n\n  \n").expect("parse"), ["start", "end"]);
        assert_eq!(parse_props("a\n").expect("parse"), ["start", "a=", "end"]);
        assert_eq!(parse_props("=v\n").expect("parse"), ["start", "=v", "end"]);
        assert_eq!(parse_props(":\n").expect("parse"), ["start", "=", "end"]);
        assert_eq!(parse_props("  a  =  b  \n").expect("parse"), ["start", "a=b  ", "end"]);
        assert_eq!(parse_props("\u{FEFF}a=1\n").expect("parse"), ["start", "\u{FEFF}a=1", "end"]);
        assert_eq!(parse_props(".").expect("parse"), ["start", ".=", "end"]);
    }

    #[test]
    fn read__malformed_unicode__format_error_with_line() {
        let input = "a=\\u12\nerror\n";
        let error = PropertiesReader::new()
            .read(&mut input.as_bytes(), &mut RecordingBuilder::new())
            .expect_err("malformed");
        assert!(matches!(error, ConfIoError::Format { line: Some(1), column: None, .. }));
        for input in [
            "a=\\u00ZZ\n",
            "a=\\uD800\n",
            "a=\\uDC00\n",
            "a=\\uD800\\u0041\n",
            "a=\\uD800x\n",
            "a=\\u12",
        ] {
            let result =
                PropertiesReader::new().read(&mut input.as_bytes(), &mut RecordingBuilder::new());
            assert!(result.is_err(), "expected error for {input:?}");
        }
    }

    struct FailingRead;

    impl std::io::Read for FailingRead {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("read boom"))
        }
    }

    #[test]
    fn read__invalid_utf8_and_io_error__propagated() {
        let input = "# trailing comment without newline";
        assert_eq!(parse_props(input).expect("comment only"), ["start", "end"]);
        let error = PropertiesReader::new()
            .read(&mut [0xFF_u8].as_slice(), &mut RecordingBuilder::new())
            .expect_err("utf8");
        assert!(matches!(error, ConfIoError::Format { line: None, column: None, .. }));
        let error = PropertiesReader::new()
            .read(&mut FailingRead, &mut RecordingBuilder::new())
            .expect_err("io");
        assert!(matches!(error, ConfIoError::Io(_)));
    }

    #[test]
    fn read__builder_errors__propagated_from_every_callback() {
        let input = "a.b=1\n";
        for fail_on in [
            "start_configuration",
            "start_section",
            "add_variable",
            "end_section",
            "end_configuration",
        ] {
            let mut reader = PropertiesReader::new();
            let mut builder = RecordingBuilder::failing(fail_on);
            let error = reader.read(&mut input.as_bytes(), &mut builder).expect_err("must fail");
            assert_eq!(error.to_string(), format!("failed {fail_on}"));
        }
    }

    #[test]
    fn read__configuration_builder__maps_dotted_keys_into_tree() {
        let conf = crate::Configuration::new();
        let mut reader = PropertiesReader::new();
        let input = "a.b.c=1\nflag=true\n";
        conf.read_with(&mut reader, &mut input.as_bytes()).expect("read");
        assert_eq!(conf.get_variable("a.b.c"), Some("1".to_owned()));
        assert_eq!(conf.get_variable("flag"), Some("true".to_owned()));
    }

    #[test]
    fn helpers__logical_line_predicates_and_split__behave_as_expected() {
        assert!(trailing_backslashes_odd("a\\"));
        assert!(!trailing_backslashes_odd("a\\\\"));
        assert!(trailing_backslashes_odd("\\\\\\"));
        assert!(!trailing_backslashes_odd("abc"));
        assert_eq!(at(&['a', 'b'], 1), Some('b'));
        assert_eq!(at(&['a'], 5), None);
        let chars: Vec<char> = "a\r\n".chars().collect();
        let mut pos = 1;
        let mut line = 1;
        assert!(consume_line_end(&chars, &mut pos, &mut line));
        assert_eq!((pos, line), (3, 2));
        let chars: Vec<char> = "a\r".chars().collect();
        let mut pos = 1;
        let mut line = 1;
        assert!(consume_line_end(&chars, &mut pos, &mut line));
        assert_eq!((pos, line), (2, 2));
        let mut pos = 0;
        let mut line = 1;
        assert!(!consume_line_end(&chars, &mut pos, &mut line));
        assert_eq!(split_property("k=v", 1).expect("split"), ("k".to_owned(), "v".to_owned()));
        assert_eq!(split_property("k", 1).expect("split"), ("k".to_owned(), String::new()));
    }

    #[test]
    fn escape_property__special_chars__match_java_properties_store() {
        assert_eq!(escape_property("key", true), "key");
        assert_eq!(escape_property("a b", true), "a\\ b");
        assert_eq!(escape_property(" c d ", false), "\\ c d ");
        assert_eq!(escape_property("a=b:c#d!e", true), "a\\=b\\:c\\#d\\!e");
        assert_eq!(escape_property("x=y:z#w!v", false), "x\\=y\\:z\\#w\\!v");
        assert_eq!(escape_property("tab\tkey", true), "tab\\tkey");
        assert_eq!(escape_property("line1\nline2\t\r\u{000C}", false), "line1\\nline2\\t\\r\\f");
        assert_eq!(escape_property("back\\slash", true), "back\\\\slash");
        assert_eq!(escape_property("юникод", true), "юникод");
        assert_eq!(escape_property("emoji😀", false), "emoji😀");
    }

    #[test]
    fn load_convert__trailing_backslash_only__drops_backslash() {
        let chars: Vec<char> = "abc\\".chars().collect();
        assert_eq!(load_convert(&chars, 1).expect("convert"), "abc");
    }

    #[test]
    fn writer__nested_callbacks_and_escaping__outputs_properties() {
        let mut out = Vec::new();
        let mut writer = PropertiesWriter::new(&mut out);
        writer.start_configuration().expect("start");
        writer.add_variable("top", "a b").expect("var");
        writer.start_section("s").expect("section");
        writer.add_variable("k", "x=y").expect("var");
        writer.start_section("nested").expect("section");
        writer.add_variable("v", " line ").expect("var");
        writer.end_section("nested").expect("end");
        writer.end_section("s").expect("end");
        writer.end_section("extra").expect("extra end");
        writer.end_configuration().expect("end");
        assert_eq!(
            String::from_utf8(out).expect("utf8"),
            "top=a b\ns.k=x\\=y\ns.nested.v=\\ line \n"
        );
    }

    #[test]
    fn writer__start_configuration__clears_stale_path() {
        let mut out = Vec::new();
        let mut writer = PropertiesWriter::new(&mut out);
        writer.start_section("stale").expect("section");
        writer.start_configuration().expect("start");
        writer.add_variable("v", "1").expect("var");
        writer.end_configuration().expect("end");
        assert_eq!(String::from_utf8(out).expect("utf8"), "v=1\n");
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

    #[test]
    fn writer__write_and_flush_errors__propagated() {
        for fail_after in 0..7 {
            let failing = FailingWriter { fail_after, written: 0, fail_flush: false };
            let mut writer = PropertiesWriter::new(failing);
            writer.start_configuration().expect("start");
            assert!(writer.add_variable("a", "b=c").is_err(), "fail_after={fail_after}");
        }
        let failing = FailingWriter { fail_after: usize::MAX, written: 0, fail_flush: true };
        let mut writer = PropertiesWriter::new(failing);
        let error = writer.end_configuration().expect_err("flush");
        assert_eq!(error.to_string(), "I/O error: flush boom");
    }
}
