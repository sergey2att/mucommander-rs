//! Подмножество `java.text.MessageFormat`, используемое словарями.
//!
//! Словари содержат только позиционные аргументы `{0}`, `{1}` и экранирование
//! одинарной кавычки (`''` → `'`). Правила обработки кавычек повторяют
//! `MessageFormat.applyPattern`:
//!
//! - `''` вне и внутри кавычек даёт один `'`;
//! - одиночный `'` переключает режим литерала: внутри него `{...}` и текст
//!   выводятся как есть, а незакрытая кавычка делает литералом остаток строки
//!   (`it's {0}` → `its {0}`);
//! - вне кавычек `{n}` подставляется из `params[n]`; отсутствующий аргумент
//!   остаётся в виде `{n}` (с нормализованным номером, как `{01}` → `{1}`).
//!
//! Форматные суффиксы (`{0,number}` и т.п.) и битые скобки не поддерживаются:
//! такой блок остаётся в тексте как есть (в Java они бросают
//! `IllegalArgumentException`); словари muCommander их не используют.

/// Форматирует строку словаря с позиционными параметрами
/// (`MessageFormat.format` для подмножества словарей).
#[must_use]
pub fn format_message(pattern: &str, params: &[&str]) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::with_capacity(pattern.len());
    let mut index = 0_usize;
    let mut quoted = false;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '\'' {
            if chars.get(index + 1) == Some(&'\'') {
                out.push('\'');
                index += 2;
            } else {
                quoted = !quoted;
                index += 1;
            }
        } else if ch == '{' && !quoted {
            if let Some(relative_end) = chars[index + 1..].iter().position(|&c| c == '}') {
                let end = index + 1 + relative_end;
                match parse_argument(&chars, index, end) {
                    Some(argument_index) => {
                        if let Some(value) = params.get(argument_index) {
                            out.push_str(value);
                        } else {
                            out.push('{');
                            out.push_str(&argument_index.to_string());
                            out.push('}');
                        }
                    }
                    None => out.extend(&chars[index..=end]),
                }
                index = end + 1;
            } else {
                out.push('{');
                index += 1;
            }
        } else {
            out.push(ch);
            index += 1;
        }
    }
    out
}

fn parse_argument(chars: &[char], start: usize, end: usize) -> Option<usize> {
    if end == start + 1 {
        return None;
    }
    let mut digits = String::with_capacity(end - start - 1);
    for &ch in &chars[start + 1..end] {
        if !ch.is_ascii_digit() {
            return None;
        }
        digits.push(ch);
    }
    digits.parse::<usize>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_message__java_message_format_examples__match() {
        let cases: &[(&str, &[&str], &str)] = &[
            ("Don''t save", &[], "Don't save"),
            ("Set action to 'COPY'", &[], "Set action to COPY"),
            ("it's {0}", &["X"], "its {0}"),
            ("'Hello' {0}", &["COPY"], "Hello COPY"),
            ("'{0}'", &["P"], "{0}"),
            ("x ''{0}'' y", &["P"], "x 'P' y"),
            ("'a''b'", &[], "a'b"),
            ("''", &[], "'"),
            ("'", &[], ""),
            ("a'b", &[], "ab"),
            ("{0} and {1}", &["a", "b"], "a and b"),
            ("{1} before {0}", &["a", "b"], "b before a"),
            ("{0}}", &["P"], "P}"),
            ("{01}", &["only0"], "{1}"),
            ("{01}", &["a", "b"], "b"),
            ("{0} {0}", &["P"], "P P"),
            ("x {1} y", &["P"], "x {1} y"),
            ("{2}", &[], "{2}"),
            ("unmatched {0", &["P"], "unmatched {0"),
            ("{}", &["P"], "{}"),
            ("{-1}", &["P"], "{-1}"),
            ("{{0}}", &["P"], "{{0}}"),
            ("{0,number}", &["P"], "{0,number}"),
        ];
        for (pattern, params, expected) in cases {
            assert_eq!(format_message(pattern, params), *expected, "pattern {pattern:?}");
        }
    }

    #[test]
    fn parse_argument__valid_and_invalid_elements__parsed_or_none() {
        let chars: Vec<char> = "{12}".chars().collect();
        assert_eq!(parse_argument(&chars, 0, 3), Some(12));
        let chars: Vec<char> = "{999999999999999999999999}".chars().collect();
        assert_eq!(parse_argument(&chars, 0, chars.len() - 1), None);
        let chars: Vec<char> = "{}".chars().collect();
        assert_eq!(parse_argument(&chars, 0, 1), None);
        let chars: Vec<char> = "{x}".chars().collect();
        assert_eq!(parse_argument(&chars, 0, 2), None);
    }
}
