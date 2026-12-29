//! Разбор и запись `commands.yaml` (формат `CommandManager.writeCommands`/`loadCommands`).
//!
//! Java-оригинал использует snakeyaml с описанием bean-класса `Command`:
//!
//! ```yaml
//! commands:
//! - value: open $f
//!   display: open
//!   alias: open
//!   type: NORMAL_COMMAND
//! ```
//!
//! Поддерживается ровно это подмножество YAML: ключ `commands` со списком
//! отображений; ключи `alias`, `value`/`command`, `display`/`displayName`,
//! `type` (`NORMAL_COMMAND`/`SYSTEM_COMMAND`/`INVISIBLE_COMMAND`); тег
//! `!!com.mucommander.desktop.windows.WindowsCmdCommand` перед элементом;
//! простые, одинарные и двойные кавычки, блочные литералы `|`/`|-`/`|+`,
//! комментарии и перенос длинных строк (snakeyaml режет их по ширине 80).
//!
//! Отличия от Java-оригинала:
//!
//! - запись не переносит длинные строки по 80 колонкам (наш вывод — валидный
//!   YAML, читаемый snakeyaml; побайтовое совпадение на длинных строках не
//!   гарантируется, см. бэклог);
//! - fold-скаляры (`>`) и flow-коллекции с элементами не поддерживаются —
//!   ошибка [`CommandError::Yaml`];
//! - битые файлы (пустой файл, отсутствие `alias`/`value`, неизвестный ключ
//!   или тип) возвращают ошибку вместо `NullPointerException`/исключения
//!   snakeyaml; `null`-значения `display`/`type` допустимы (значение по
//!   умолчанию);
//! - кодировка — только UTF-8 (Java `FileReader` использовал платформенную).

use std::fmt::Write as _;

use crate::command::{Command, CommandType};
use crate::error::CommandError;

const WINDOWS_COMMAND_TAG: &str = "!!com.mucommander.desktop.windows.WindowsCmdCommand";

fn yaml_error(message: impl Into<String>) -> CommandError {
    CommandError::Yaml(message.into())
}

/// Разбирает `commands.yaml` в список команд.
///
/// # Errors
///
/// [`CommandError::Yaml`] при любой ошибке синтаксиса/схемы.
pub fn parse_commands_yaml(text: &str) -> Result<Vec<Command>, CommandError> {
    let source = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut parser = Parser::new(source);
    parser.parse()
}

/// Сериализует команды в `commands.yaml` в порядке переданного среза.
#[must_use]
pub fn write_commands_yaml(commands: &[Command]) -> String {
    if commands.is_empty() {
        return "commands: [\n  ]\n".to_owned();
    }
    let mut out = String::from("commands:\n");
    for command in commands {
        out.push_str("- value: ");
        write_scalar(&mut out, command.command());
        out.push_str("\n  display: ");
        write_scalar(&mut out, command.display_name());
        out.push_str("\n  alias: ");
        write_scalar(&mut out, command.alias());
        out.push_str("\n  type: ");
        out.push_str(command.command_type().yaml_name());
        out.push('\n');
    }
    out
}

fn write_scalar(out: &mut String, value: &str) {
    if is_block_candidate(value) {
        write_block_scalar(out, value);
    } else if needs_double_quote(value) {
        write_double_quoted(out, value);
    } else if needs_single_quote(value) {
        write_single_quoted(out, value);
    } else {
        out.push_str(value);
    }
}

fn is_block_candidate(value: &str) -> bool {
    if !value.contains('\n') {
        return false;
    }
    let mut has_content = false;
    for line in value.strip_suffix('\n').unwrap_or(value).split('\n') {
        if line.is_empty() {
            continue;
        }
        has_content = true;
        if line.starts_with([' ', '\t']) || line.chars().any(is_control_char) {
            return false;
        }
    }
    has_content
}

fn is_control_char(ch: char) -> bool {
    let code = u32::from(ch);
    code < 0x20 || (0x7f..=0x9f).contains(&code)
}

fn needs_double_quote(value: &str) -> bool {
    value.chars().any(is_control_char)
}

fn needs_single_quote(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return true;
    };
    if first.is_whitespace() || value.chars().last().is_some_and(char::is_whitespace) {
        return true;
    }
    if matches!(
        first,
        '#' | '&'
            | '*'
            | '!'
            | '|'
            | '>'
            | '\''
            | '"'
            | '%'
            | '@'
            | '`'
            | '['
            | ']'
            | '{'
            | '}'
            | ','
    ) {
        return true;
    }
    if matches!(first, '-' | '?' | ':') {
        let second = value.chars().nth(1);
        if second.is_none_or(|ch| ch == ' ') {
            return true;
        }
    }
    if value.contains(": ") || value.ends_with(':') || value.contains(" #") {
        return true;
    }
    looks_special(value)
}

fn looks_special(value: &str) -> bool {
    if matches!(
        value,
        "~" | "null"
            | "Null"
            | "NULL"
            | "true"
            | "True"
            | "TRUE"
            | "false"
            | "False"
            | "FALSE"
            | "yes"
            | "Yes"
            | "YES"
            | "no"
            | "No"
            | "NO"
            | "on"
            | "On"
            | "ON"
            | "off"
            | "Off"
            | "OFF"
            | "y"
            | "Y"
            | "n"
            | "N"
            | ".nan"
            | ".NaN"
            | ".NAN"
            | ".inf"
            | ".Inf"
            | ".INF"
            | "-.inf"
            | "-.Inf"
            | "-.INF"
            | "+.inf"
            | "+.Inf"
            | "+.INF"
            | "<<"
    ) {
        return true;
    }
    let stripped = value.strip_prefix(['+', '-']).unwrap_or(value).replace('_', "");
    if stripped.is_empty() {
        return false;
    }
    if stripped.parse::<i64>().is_ok() || stripped.parse::<f64>().is_ok() {
        return true;
    }
    if let Some(hex) = stripped.strip_prefix("0x").or_else(|| stripped.strip_prefix("0X")) {
        return !hex.is_empty() && hex.chars().all(|ch| ch.is_ascii_hexdigit());
    }
    if let Some(binary) = stripped.strip_prefix("0b").or_else(|| stripped.strip_prefix("0B")) {
        return !binary.is_empty() && binary.chars().all(|ch| ch == '0' || ch == '1');
    }
    if let Some(octal) = stripped.strip_prefix("0o").or_else(|| stripped.strip_prefix("0O")) {
        return !octal.is_empty() && octal.chars().all(|ch| ('0'..='7').contains(&ch));
    }
    false
}

fn write_double_quoted(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if is_control_char(ch) => {
                let _ = write!(out, "\\x{:02x}", u32::from(ch));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

fn write_single_quoted(out: &mut String, value: &str) {
    out.push('\'');
    for ch in value.chars() {
        if ch == '\'' {
            out.push_str("''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
}

fn write_block_scalar(out: &mut String, value: &str) {
    let trailing_newlines = value.chars().rev().take_while(|ch| *ch == '\n').count();
    let content = value.trim_end_matches('\n');
    out.push_str(match trailing_newlines {
        0 => "|-",
        1 => "|",
        _ => "|+",
    });
    for line in content.split('\n') {
        out.push('\n');
        if !line.is_empty() {
            out.push_str("    ");
            out.push_str(line);
        }
    }
    for _ in 1..trailing_newlines {
        out.push('\n');
    }
}

#[derive(Debug)]
struct RawCommand {
    alias: Option<String>,
    value: Option<String>,
    display: Option<String>,
    command_type: CommandType,
}

impl Default for RawCommand {
    fn default() -> Self {
        Self { alias: None, value: None, display: None, command_type: CommandType::Normal }
    }
}

struct Parser<'a> {
    lines: Vec<&'a str>,
    index: usize,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str) -> Self {
        Self { lines: source.lines().collect(), index: 0 }
    }

    fn parse(&mut self) -> Result<Vec<Command>, CommandError> {
        let mut commands = Vec::new();
        let mut found_commands = false;
        while self.index < self.lines.len() {
            let line = self.lines[self.index];
            if is_ignorable(line) {
                self.index += 1;
                continue;
            }
            let trimmed = line.trim_start_matches(' ');
            let Some(rest) = trimmed.strip_prefix("commands:") else {
                return Err(yaml_error("expected 'commands' key"));
            };
            found_commands = true;
            let rest = strip_comment(rest).trim();
            if rest == "[]" {
                self.index += 1;
                continue;
            }
            if rest == "[" {
                self.consume_empty_flow_list()?;
                continue;
            }
            if !rest.is_empty() {
                return Err(yaml_error("unsupported value for 'commands'"));
            }
            self.index += 1;
            self.parse_items(&mut commands)?;
        }
        if found_commands { Ok(commands) } else { Err(yaml_error("missing 'commands' key")) }
    }

    fn consume_empty_flow_list(&mut self) -> Result<(), CommandError> {
        self.index += 1;
        loop {
            let Some(line) = self.lines.get(self.index).copied() else {
                return Err(yaml_error("unterminated flow list"));
            };
            let trimmed = line.trim_matches([' ', '\t']);
            if let Some(after) = trimmed.strip_prefix(']') {
                let after = strip_comment(after).trim_matches([' ', '\t']);
                if !after.is_empty() {
                    return Err(yaml_error("unexpected content after ']'"));
                }
                self.index += 1;
                return Ok(());
            }
            if !strip_comment(trimmed).trim_matches([' ', '\t']).is_empty() {
                return Err(yaml_error("flow collections are not supported"));
            }
            self.index += 1;
        }
    }

    fn parse_items(&mut self, commands: &mut Vec<Command>) -> Result<(), CommandError> {
        loop {
            if self.index >= self.lines.len() {
                return Ok(());
            }
            let line = self.lines[self.index];
            if is_ignorable(line) {
                self.index += 1;
                continue;
            }
            let trimmed = line.trim_start_matches(' ');
            if !trimmed.starts_with('-')
                || trimmed.as_bytes().get(1).is_some_and(|byte| !byte.is_ascii_whitespace())
            {
                return Err(yaml_error("expected list item"));
            }
            let dash_indent = line.len() - trimmed.len();
            let after_dash = &trimmed[1..];
            let rest = after_dash.trim_start_matches([' ', '\t']);
            let key_indent = dash_indent + 2;
            if rest.starts_with('!') {
                let tag_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                let tag = &rest[..tag_end];
                if tag != WINDOWS_COMMAND_TAG {
                    return Err(yaml_error(format!("unsupported YAML tag '{tag}'")));
                }
                let after = strip_comment(&rest[tag_end..]).trim();
                if !after.is_empty() {
                    return Err(yaml_error("unsupported content after YAML tag"));
                }
                self.index += 1;
                let mut raw = RawCommand::default();
                self.parse_mapping_lines(dash_indent, key_indent, &mut raw)?;
                commands.push(finish_command(raw)?);
            } else if rest.is_empty() || rest.starts_with('#') {
                self.index += 1;
                let mut raw = RawCommand::default();
                self.parse_mapping_lines(dash_indent, key_indent, &mut raw)?;
                commands.push(finish_command(raw)?);
            } else {
                let mut raw = RawCommand::default();
                self.parse_key_line(rest, key_indent, &mut raw)?;
                self.index += 1;
                self.parse_mapping_lines(dash_indent, key_indent, &mut raw)?;
                commands.push(finish_command(raw)?);
            }
        }
    }

    fn parse_mapping_lines(
        &mut self,
        dash_indent: usize,
        key_indent: usize,
        raw: &mut RawCommand,
    ) -> Result<(), CommandError> {
        while self.index < self.lines.len() {
            let line = self.lines[self.index];
            if is_ignorable(line) {
                self.index += 1;
                continue;
            }
            let indent = leading_spaces(line);
            if indent <= dash_indent {
                return Ok(());
            }
            if indent != key_indent {
                return Err(yaml_error("unexpected indentation in command entry"));
            }
            let text = &line[key_indent..];
            self.parse_key_line(text, key_indent, raw)?;
            self.index += 1;
        }
        Ok(())
    }

    fn parse_key_line(
        &mut self,
        text: &'a str,
        key_indent: usize,
        raw: &mut RawCommand,
    ) -> Result<(), CommandError> {
        let Some(colon) = text.find(':') else {
            return Err(yaml_error("expected 'key: value' in command entry"));
        };
        let key = text[..colon].trim();
        let value_text = &text[colon + 1..];
        let value = self.parse_value(value_text, key_indent)?;
        match key {
            "alias" => raw.alias = value,
            "value" | "command" => raw.value = value,
            "display" | "displayName" => raw.display = value,
            "type" => {
                raw.command_type = match value.as_deref() {
                    None => CommandType::Normal,
                    Some(name) => CommandType::from_yaml_name(name)
                        .ok_or_else(|| yaml_error(format!("unknown command type '{name}'")))?,
                };
            }
            _ => return Err(yaml_error(format!("unknown command key '{key}'"))),
        }
        Ok(())
    }

    fn parse_value(
        &mut self,
        value_text: &'a str,
        key_indent: usize,
    ) -> Result<Option<String>, CommandError> {
        let trimmed = value_text.trim_start_matches([' ', '\t']);
        if trimmed.starts_with(['\'', '"']) {
            return Ok(Some(self.parse_quoted(trimmed, key_indent)?));
        }
        let trimmed = strip_comment(trimmed).trim_end_matches([' ', '\t']);
        if trimmed.starts_with(['|', '>']) {
            return self.parse_block_scalar(trimmed, key_indent);
        }
        if trimmed.is_empty() || is_yaml_null(trimmed) {
            return Ok(None);
        }
        let mut plain = trimmed.to_owned();
        while let Some(next) = self.lines.get(self.index + 1).copied() {
            if next.trim_matches([' ', '\t']).is_empty() || leading_spaces(next) <= key_indent {
                break;
            }
            let candidate = strip_comment(next).trim_matches([' ', '\t']);
            if candidate.is_empty() || candidate.starts_with('#') || candidate.contains(": ") {
                break;
            }
            self.index += 1;
            plain.push(' ');
            plain.push_str(candidate);
        }
        if is_yaml_null(&plain) { Ok(None) } else { Ok(Some(plain)) }
    }

    fn parse_block_scalar(
        &mut self,
        header: &'a str,
        key_indent: usize,
    ) -> Result<Option<String>, CommandError> {
        let mut chars = header.chars();
        let indicator = chars.next().unwrap_or('|');
        if indicator == '>' {
            return Err(yaml_error("folded block scalars are not supported"));
        }
        let mut chomp = Chomp::Clip;
        let mut explicit_indent: Option<usize> = None;
        for ch in chars {
            match ch {
                '-' => chomp = Chomp::Strip,
                '+' => chomp = Chomp::Keep,
                '1'..='9' => explicit_indent = Some(ch.to_digit(10).unwrap_or(0) as usize),
                ' ' | '\t' | '#' => break,
                other => return Err(yaml_error(format!("invalid block scalar header '{other}'"))),
            }
        }
        let mut raw_lines: Vec<&'a str> = Vec::new();
        let mut pending_blanks = 0_usize;
        let mut base_indent = explicit_indent.map(|extra| key_indent + extra);
        let mut scan = self.index + 1;
        while let Some(line) = self.lines.get(scan).copied() {
            if line.trim_matches([' ', '\t']).is_empty() {
                pending_blanks += 1;
                scan += 1;
                continue;
            }
            let indent = leading_spaces(line);
            if indent <= key_indent {
                break;
            }
            let base = *base_indent.get_or_insert(indent);
            if indent < base {
                return Err(yaml_error("invalid block scalar indentation"));
            }
            raw_lines.extend(std::iter::repeat_n("", pending_blanks));
            pending_blanks = 0;
            raw_lines.push(&line[base..]);
            scan += 1;
        }
        if base_indent.is_some() && matches!(chomp, Chomp::Keep) {
            raw_lines.extend(std::iter::repeat_n("", pending_blanks));
        }
        self.index = scan - 1;
        let mut value = raw_lines.join("\n");
        if !value.is_empty() {
            value.push('\n');
        }
        match chomp {
            Chomp::Strip => {
                let length = value.trim_end_matches('\n').len();
                value.truncate(length);
            }
            Chomp::Clip => {
                let stripped = value.trim_end_matches('\n').len();
                value.truncate(stripped);
                if !value.is_empty() {
                    value.push('\n');
                }
            }
            Chomp::Keep => {}
        }
        Ok(Some(value))
    }

    fn parse_quoted(&mut self, text: &'a str, key_indent: usize) -> Result<String, CommandError> {
        let quote = text.chars().next().unwrap_or('"');
        if quote == '\'' {
            self.parse_single_quoted(text, key_indent)
        } else {
            self.parse_double_quoted(text, key_indent)
        }
    }

    fn parse_single_quoted(
        &mut self,
        text: &'a str,
        key_indent: usize,
    ) -> Result<String, CommandError> {
        let mut value = String::new();
        let mut line = text;
        let mut skip_open = true;
        loop {
            let chars: Vec<char> = line.chars().collect();
            let mut index = usize::from(skip_open);
            skip_open = false;
            let mut closed = false;
            while index < chars.len() {
                let ch = chars[index];
                if ch == '\'' {
                    if chars.get(index + 1) == Some(&'\'') {
                        value.push('\'');
                        index += 2;
                        continue;
                    }
                    let remainder: String = chars[index + 1..].iter().collect();
                    if !is_comment_or_space(&remainder) {
                        return Err(yaml_error("unexpected content after single-quoted scalar"));
                    }
                    closed = true;
                    break;
                }
                value.push(ch);
                index += 1;
            }
            if closed {
                return Ok(value);
            }
            let Some(next) = self.quoted_continuation(key_indent) else {
                return Err(yaml_error("unterminated single-quoted scalar"));
            };
            line = if fold_line_break(&mut value, next) {
                ""
            } else {
                next.trim_start_matches([' ', '\t'])
            };
        }
    }

    fn parse_double_quoted(
        &mut self,
        text: &'a str,
        key_indent: usize,
    ) -> Result<String, CommandError> {
        let mut value = String::new();
        let mut line = text;
        let mut skip_open = true;
        loop {
            let chars: Vec<char> = line.chars().collect();
            let mut index = usize::from(skip_open);
            skip_open = false;
            let mut closed = false;
            let mut escaped_break = false;
            while index < chars.len() {
                let ch = chars[index];
                if ch == '"' {
                    let remainder: String = chars[index + 1..].iter().collect();
                    if !is_comment_or_space(&remainder) {
                        return Err(yaml_error("unexpected content after double-quoted scalar"));
                    }
                    closed = true;
                    break;
                }
                if ch == '\\' {
                    if index + 1 == chars.len() {
                        escaped_break = true;
                        index += 1;
                        break;
                    }
                    index += 1;
                    let escaped = chars[index];
                    index += 1;
                    match escaped {
                        '\\' => value.push('\\'),
                        '"' => value.push('"'),
                        'n' => value.push('\n'),
                        'r' => value.push('\r'),
                        't' => value.push('\t'),
                        '0' => value.push('\0'),
                        'a' => value.push('\u{7}'),
                        'b' => value.push('\u{8}'),
                        'v' => value.push('\u{b}'),
                        'f' => value.push('\u{c}'),
                        'e' => value.push('\u{1b}'),
                        ' ' => value.push(' '),
                        '/' => value.push('/'),
                        'x' => {
                            let code = parse_hex(&chars, index, 2)?;
                            index += 2;
                            value.push(char_from_code(code)?);
                        }
                        'u' => {
                            let code = parse_hex(&chars, index, 4)?;
                            index += 4;
                            value.push(char_from_code(code)?);
                        }
                        'U' => {
                            let code = parse_hex(&chars, index, 8)?;
                            index += 8;
                            value.push(char_from_code(code)?);
                        }
                        other => {
                            return Err(yaml_error(format!("invalid escape sequence '\\{other}'")));
                        }
                    }
                    continue;
                }
                value.push(ch);
                index += 1;
            }
            if closed {
                return Ok(value);
            }
            let Some(next) = self.quoted_continuation(key_indent) else {
                return Err(yaml_error("unterminated double-quoted scalar"));
            };
            if escaped_break {
                line = next.trim_start_matches([' ', '\t']);
            } else {
                line = if fold_line_break(&mut value, next) {
                    ""
                } else {
                    next.trim_start_matches([' ', '\t'])
                };
            }
        }
    }

    fn quoted_continuation(&mut self, key_indent: usize) -> Option<&'a str> {
        let next = self.lines.get(self.index + 1).copied()?;
        if !next.trim_matches([' ', '\t']).is_empty() && leading_spaces(next) <= key_indent {
            return None;
        }
        self.index += 1;
        Some(next)
    }
}

#[derive(Debug, Clone, Copy)]
enum Chomp {
    Strip,
    Clip,
    Keep,
}

fn finish_command(raw: RawCommand) -> Result<Command, CommandError> {
    let Some(alias) = raw.alias else {
        return Err(yaml_error("command entry is missing 'alias'"));
    };
    let Some(value) = raw.value else {
        return Err(yaml_error("command entry is missing 'value'"));
    };
    let command = Command::with_type(alias, value, raw.command_type);
    Ok(match raw.display {
        Some(display) => command.with_display_name(display),
        None => command,
    })
}

fn leading_spaces(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn is_ignorable(line: &str) -> bool {
    let trimmed = line.trim_matches([' ', '\t']);
    trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" || trimmed == "..."
}

fn strip_comment(text: &str) -> &str {
    let mut previous: Option<char> = None;
    for (index, ch) in text.char_indices() {
        if ch == '#' && previous.is_none_or(|prev| prev == ' ' || prev == '\t') {
            return &text[..index];
        }
        previous = Some(ch);
    }
    text
}

fn is_comment_or_space(text: &str) -> bool {
    let trimmed = text.trim_start_matches([' ', '\t']);
    trimmed.is_empty() || trimmed.starts_with('#')
}

fn is_yaml_null(value: &str) -> bool {
    matches!(value, "~" | "null" | "Null" | "NULL")
}

/// Сворачивает перевод строки в кавычковом скаляре: пустая следующая строка
/// даёт `\n`, непустая — одиночный пробел (с удалением хвостовых пробелов).
/// Возвращает `true`, если следующая строка пустая.
fn fold_line_break(value: &mut String, next: &str) -> bool {
    let length = value.trim_end_matches([' ', '\t']).len();
    value.truncate(length);
    if next.trim_matches([' ', '\t']).is_empty() {
        value.push('\n');
        true
    } else {
        if !value.is_empty() && !value.ends_with('\n') {
            value.push(' ');
        }
        false
    }
}

fn parse_hex(chars: &[char], start: usize, length: usize) -> Result<u32, CommandError> {
    let Some(slice) = chars.get(start..start + length) else {
        return Err(yaml_error("truncated hexadecimal escape"));
    };
    let text: String = slice.iter().collect();
    u32::from_str_radix(&text, 16)
        .map_err(|_| yaml_error(format!("invalid hexadecimal escape '{text}'")))
}

fn char_from_code(code: u32) -> Result<char, CommandError> {
    char::from_u32(code).ok_or_else(|| yaml_error(format!("invalid Unicode scalar 0x{code:x}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scalar(value: &str) -> String {
        let mut out = String::new();
        write_scalar(&mut out, value);
        out
    }

    #[test]
    fn write_scalar__plain_and_quoted_cases__match_snakeyaml_probe() {
        let cases = [
            ("simple $f", "simple $f"),
            ("", "''"),
            (" leading", "' leading'"),
            ("trailing ", "'trailing '"),
            ("a: b", "'a: b'"),
            ("a:b", "a:b"),
            ("a # b", "'a # b'"),
            ("a#b", "a#b"),
            ("#start", "'#start'"),
            ("-dash", "-dash"),
            ("?quest", "?quest"),
            (":colon", ":colon"),
            ("- dash", "'- dash'"),
            ("?", "'?'"),
            ("a'b", "a'b"),
            ("a\"b", "a\"b"),
            ("true", "'true'"),
            ("null", "'null'"),
            ("yes", "'yes'"),
            ("123", "'123'"),
            ("1.5", "'1.5'"),
            ("0x1f", "'0x1f'"),
            ("0b101", "'0b101'"),
            ("0o17", "'0o17'"),
            ("+5", "'+5'"),
            (".inf", "'.inf'"),
            ("<<", "'<<'"),
            ("abc:", "'abc:'"),
            ("tab\there", "\"tab\\there\""),
            ("line1\nline2", "|-\n    line1\n    line2"),
            ("line1\nline2\n", "|\n    line1\n    line2"),
            ("line1\nline2\n\n", "|+\n    line1\n    line2\n"),
            ("a\n\nb", "|-\n    a\n\n    b"),
            ("  indented\nline", "\"  indented\\nline\""),
            ("\n\n", "\"\\n\\n\""),
            ("привет $f", "привет $f"),
            ("a\\b", "a\\b"),
            ("[x]", "'[x]'"),
            ("{y}", "'{y}'"),
            ("it's", "it's"),
            ("say \"hi\"", "say \"hi\""),
            ("@at", "'@at'"),
            ("`tick", "'`tick'"),
            ("%pct", "'%pct'"),
            ("!bang", "'!bang'"),
            ("&amp", "'&amp'"),
            ("*star", "'*star'"),
            (">gt", "'>gt'"),
            ("|pipe", "'|pipe'"),
            ("a, b", "a, b"),
            ("a; b", "a; b"),
            ("a / b", "a / b"),
            ("$f", "$f"),
            ("x  y", "x  y"),
            ("\u{1}", "\"\\x01\""),
            ("\u{7f}", "\"\\x7f\""),
            ("it's: ok", "'it''s: ok'"),
        ];
        for (input, expected) in cases {
            assert_eq!(scalar(input), expected, "input {input:?}");
        }
    }

    #[test]
    fn looks_special__values__detects_reserved_scalars() {
        for special in [
            "~", "null", "True", "FALSE", "No", "ON", "n", "12", "-3.5", "1e3", "0XFF", "0B1",
            "0O7", ".NaN", "+.INF", "<<",
        ] {
            assert!(looks_special(special), "{special}");
        }
        for plain in ["hello", "1.2.3", "0xZZ", "0b2", "0o8", "about", "<<x"] {
            assert!(!looks_special(plain), "{plain}");
        }
        assert!(!looks_special("+"));
        assert!(!looks_special("0x"));
        assert!(!looks_special("0b"));
        assert!(!looks_special("0o"));
    }

    #[test]
    fn write_commands_yaml__commands__emits_java_layout() {
        let commands = [
            Command::new("b", "custom $f"),
            Command::with_type("a", "system $f", CommandType::System).with_display_name("A"),
        ];
        let yaml = write_commands_yaml(&commands);
        assert_eq!(
            yaml,
            "commands:\n\
             - value: custom $f\n\
             \x20 display: b\n\
             \x20 alias: b\n\
             \x20 type: NORMAL_COMMAND\n\
             - value: system $f\n\
             \x20 display: A\n\
             \x20 alias: a\n\
             \x20 type: SYSTEM_COMMAND\n"
        );
    }

    #[test]
    fn write_commands_yaml__empty__matches_snakeyaml_empty_list() {
        assert_eq!(write_commands_yaml(&[]), "commands: [\n  ]\n");
    }

    #[test]
    fn parse_commands_yaml__valid_document__loads_entries() {
        let yaml = r#"# comment
---
commands:
  # first
- value: open $f # trailing
  display: Open
  alias: open
  type: SYSTEM_COMMAND
- value: 'sed -e ''s/a/b/'' "$f"'
  display: "A\tB"
  alias: sed
  type: INVISIBLE_COMMAND
- !!com.mucommander.desktop.windows.WindowsCmdCommand
  alias: notepad
  command: notepad $f
  displayName: Notepad
  type: NORMAL_COMMAND
- value: |-
    line1
    line2
  display: lines
  alias: lines
"#;
        let commands = parse_commands_yaml(yaml).expect("parse");
        assert_eq!(commands.len(), 4);
        assert_eq!(commands[0].alias(), "open");
        assert_eq!(commands[0].display_name(), "Open");
        assert_eq!(commands[0].command(), "open $f");
        assert_eq!(commands[0].command_type(), CommandType::System);
        assert_eq!(commands[1].command(), "sed -e 's/a/b/' \"$f\"");
        assert_eq!(commands[1].display_name(), "A\tB");
        assert_eq!(commands[1].command_type(), CommandType::Invisible);
        assert_eq!(commands[2].display_name(), "Notepad");
        assert_eq!(commands[2].command(), "notepad $f");
        assert_eq!(commands[3].command(), "line1\nline2");
        assert_eq!(commands[3].command_type(), CommandType::Normal);
    }

    #[test]
    fn parse_commands_yaml__empty_forms__return_empty_list() {
        assert_eq!(parse_commands_yaml("commands: []\n").expect("empty").len(), 0);
        assert_eq!(parse_commands_yaml("commands: [\n  ]\n").expect("empty flow").len(), 0);
        assert_eq!(
            parse_commands_yaml("# only comment\n---\n...\ncommands: []\n").expect("doc").len(),
            0
        );
        assert_eq!(parse_commands_yaml("commands:\n").expect("null list").len(), 0);
    }

    #[test]
    fn parse_commands_yaml__block_chomping_and_blanks__match_yaml() {
        for (yaml, expected) in [
            ("commands:\n- value: |-\n    a\n    b\n  alias: x\n", "a\nb"),
            ("commands:\n- value: |\n    a\n    b\n  alias: x\n", "a\nb\n"),
            ("commands:\n- value: |+\n    a\n    b\n\n  alias: x\n", "a\nb\n\n"),
            ("commands:\n- value: |-\n    a\n\n    b\n  alias: x\n", "a\n\nb"),
            ("commands:\n- value: |2-\n    a\n  alias: x\n", "a"),
            ("commands:\n- value: |1-\n    a\n  alias: x\n", " a"),
            ("commands:\n- value: ''\n  alias: x\n", ""),
        ] {
            let commands = parse_commands_yaml(yaml).expect(yaml);
            assert_eq!(commands[0].command(), expected, "{yaml}");
        }
    }

    #[test]
    fn parse_commands_yaml__wrapped_long_lines__fold_like_snakeyaml() {
        let yaml = concat!(
            "commands:\n",
            "- value: open -a /Applications/Some Very Long Application Name.app --args word word\n",
            "    word word $f\n",
            "  display: long\n",
            "  alias: long\n",
            "- value: 'echo ''a: b a: b a: b a: b\n",
            "    a: b '' $f'\n",
            "  display: quoted\n",
            "  alias: quoted\n",
            "- value: \"line with \\\n",
            "    continuation and \\t tab\"\n",
            "  display: double\n",
            "  alias: double\n",
        );
        let commands = parse_commands_yaml(yaml).expect("parse");
        assert_eq!(
            commands[0].command(),
            "open -a /Applications/Some Very Long Application Name.app --args word word word word $f"
        );
        assert_eq!(commands[1].command(), "echo 'a: b a: b a: b a: b a: b ' $f");
        assert_eq!(commands[2].command(), "line with continuation and \t tab");
    }

    #[test]
    fn parse_commands_yaml__double_quoted_escapes__decoded() {
        let yaml = "commands:\n- value: \"\\\\ \\\" \\n \\r \\t \\0 \\a \\b \\v \\f \\e \\  \\/ \\x41 \\u0042 \\U00000043\"\n  alias: x\n";
        let commands = parse_commands_yaml(yaml).expect("parse");
        assert_eq!(
            commands[0].command(),
            "\\ \" \n \r \t \0 \u{7} \u{8} \u{b} \u{c} \u{1b}   / A B C"
        );
    }

    #[test]
    fn parse_commands_yaml__null_scalars_and_types__use_defaults() {
        let yaml = "commands:\n- alias: a\n  value: x\n  display: null\n  type: ~\n- alias: b\n  value: y\n  command: last\n  displayName: B\n";
        let commands = parse_commands_yaml(yaml).expect("parse");
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].display_name(), "a");
        assert_eq!(commands[0].command_type(), CommandType::Normal);
        assert_eq!(commands[1].command(), "last");
        assert_eq!(commands[1].display_name(), "B");
    }

    #[test]
    fn parse_commands_yaml__tag_and_empty_item_forms__accepted() {
        let yaml = "commands:\n- !!com.mucommander.desktop.windows.WindowsCmdCommand\n  alias: tagged\n  value: x\n- \n  alias: next\n  value: y\n- alias: inline\n  value: z\n";
        let commands = parse_commands_yaml(yaml).expect("parse");
        assert_eq!(commands.len(), 3);
        assert_eq!(commands[0].alias(), "tagged");
        assert_eq!(commands[1].alias(), "next");
        assert_eq!(commands[2].alias(), "inline");
    }

    #[test]
    fn parse_commands_yaml__errors__return_yaml_error() {
        let cases = [
            ("foo: bar\n", "expected 'commands' key"),
            ("commands: x\n", "unsupported value"),
            ("commands: [1]\n", "unsupported value"),
            ("commands: [\n", "unterminated flow list"),
            ("commands: [\n  x\n", "flow collections"),
            ("commands: [\n  ] trailing\n", "unexpected content"),
            ("commands:\n- alias: a\n", "missing 'value'"),
            ("commands:\n- value: v\n", "missing 'alias'"),
            ("commands:\n- alias: a\n  value: v\n  foo: bar\n", "unknown command key"),
            ("commands:\n- alias: a\n  value: v\n  type: weird\n", "unknown command type"),
            ("commands:\n- !!bad.tag\n  alias: a\n  value: v\n", "unsupported YAML tag"),
            (
                "commands:\n- !!com.mucommander.desktop.windows.WindowsCmdCommand x\n",
                "after YAML tag",
            ),
            ("commands:\n- alias: a\n  value: >\n    x\n", "folded block scalars"),
            ("commands:\n- alias: a\n  value: |x\n", "invalid block scalar header"),
            ("commands:\n- alias: a\n  value: 'unterminated\n", "single-quoted"),
            ("commands:\n- alias: a\n  value: \"unterminated\n", "double-quoted"),
            ("commands:\n- alias: a\n  value: 'x' trailing\n", "after single-quoted"),
            ("commands:\n- alias: a\n  value: \"x\" trailing\n", "after double-quoted"),
            ("commands:\n- alias: a\n  value: \"\\q\"\n", "invalid escape"),
            ("commands:\n- alias: a\n  value: \"\\u12\"\n", "truncated hexadecimal"),
            ("commands:\n- alias: a\n  value: \"\\xZZ\"\n", "invalid hexadecimal"),
            ("commands:\n- alias: a\n  value: \"\\uD800\"\n", "invalid Unicode scalar"),
            ("commands:\n- alias: a\n  bad indentation\n", "expected 'key: value'"),
            ("commands:\n- alias: a\n  bad: x\n", "unknown command key"),
            ("commands:\n- alias: a\n    value: v\n", "unexpected indentation"),
            ("commands:\nnot-an-item\n", "expected list item"),
            ("commands:\n- alias: a\nvalue: v\n", "missing 'value'"),
            ("commands:\n- alias: a\n  value: v\ncommands: []\n", "expected list item"),
            ("", "missing 'commands' key"),
            ("commands:\n- alias: a\n  value: |\n      x\n    y\n", "block scalar"),
        ];
        for (yaml, needle) in cases {
            let error = parse_commands_yaml(yaml).expect_err(yaml);
            match error {
                CommandError::Yaml(message) => {
                    assert!(message.contains(needle), "{yaml:?}: {message} != {needle}");
                }
                other => panic!("{yaml:?}: unexpected error {other}"),
            }
        }
    }

    #[test]
    fn parse_commands_yaml__block_scalar_with_trailing_blank_and_comment__stops() {
        let yaml =
            "commands:\n- alias: a\n  value: |-\n    x\n  # comment\n- alias: b\n  value: y\n";
        let commands = parse_commands_yaml(yaml).expect("parse");
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].command(), "x");
    }

    #[test]
    fn parser_helpers__fold_and_comment__behave() {
        let mut value = String::from("a ");
        assert!(!fold_line_break(&mut value, "  b  "));
        assert_eq!(value, "a ");
        value.push('b');
        assert!(fold_line_break(&mut value, "   "));
        assert_eq!(value, "a b\n");
        assert!(!fold_line_break(&mut value, "x"));
        assert_eq!(value, "a b\n");
        value.push('x');
        assert_eq!(value, "a b\nx");
        let mut empty = String::new();
        assert!(!fold_line_break(&mut empty, "x"));
        assert_eq!(empty, "");
        assert_eq!(strip_comment("a # b"), "a ");
        assert_eq!(strip_comment("# c"), "");
        assert_eq!(strip_comment("a#b"), "a#b");
        assert_eq!(strip_comment("a\t# b"), "a\t");
        assert!(is_comment_or_space(" # c"));
        assert!(is_comment_or_space("  "));
        assert!(!is_comment_or_space("x"));
        assert!(is_ignorable("  # c"));
        assert!(is_ignorable("---"));
        assert!(is_ignorable(""));
        assert_eq!(leading_spaces("   x"), 3);
        assert_eq!(leading_spaces("x"), 0);
        assert!(is_yaml_null("null"));
        assert!(!is_yaml_null("Nullish"));
    }

    #[test]
    fn write_scalar__unicode_whitespace__quoted_to_preserve() {
        assert_eq!(scalar("0\u{2000}"), "'0\u{2000}'");
        let yaml = "commands:\n- alias: '0\u{2000}'\n  value: x\n";
        let commands = parse_commands_yaml(yaml).expect("parse");
        assert_eq!(commands[0].alias(), "0\u{2000}");
    }

    #[test]
    fn roundtrip__tricky_commands__parse_after_write() {
        let commands = [
            Command::new("a", "simple $f"),
            Command::new("b", "line1\nline2"),
            Command::new("c", "line1\nline2\n"),
            Command::new("d", "line1\nline2\n\n"),
            Command::new("e", "tab\tand\nnewline"),
            Command::new("f", "  leading spaces\nline"),
            Command::new("g", "'single' \"double\": #hash"),
            Command::new("h", "\u{1}\u{7f}control"),
            Command::new("i", "привет 😀 $f"),
            Command::new("j", ""),
            Command::new("k", "\n\n"),
        ];
        let yaml = write_commands_yaml(&commands);
        let parsed = parse_commands_yaml(&yaml).expect("parse written yaml");
        assert_eq!(parsed.len(), commands.len());
        for (expected, actual) in commands.iter().zip(&parsed) {
            assert_eq!(actual.alias(), expected.alias());
            assert_eq!(actual.command(), expected.command());
            assert_eq!(actual.display_name(), expected.display_name());
        }
    }
}
