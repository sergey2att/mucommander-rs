//! Строковые утилиты (порт `StringUtils` из `commons-util`).
//!
//! Позиционные Java-варианты `matches(a, b, posA)` и `matchesIgnoreCase(...)`
//! не портировались: они существуют только ради `char[]`-суффиксов и полностью
//! покрываются [`ends_with_ignore_case`] и стандартным `str::ends_with`.
//! Локаль-зависимое сравнение `equals(s1, s2, Locale)` требует `Collator` и
//! появится вместе с сортировкой имён (фаза 11) или `mc-translator` (фаза 8.3).
//! Сравнение и смена регистра — Unicode (`char::to_lowercase`/`to_uppercase`),
//! без учёта локали; для турецкой `İ`/`ı` и подобных исключений поведение может
//! отличаться от Java `String.toLowerCase()` с default-locale.

/// Возвращает `true`, если строка `None` или пустая.
///
/// # Examples
///
/// ```
/// use mc_util::string::is_null_or_empty;
///
/// assert!(is_null_or_empty(None));
/// assert!(is_null_or_empty(Some("")));
/// assert!(!is_null_or_empty(Some("x")));
/// ```
#[must_use]
pub fn is_null_or_empty(s: Option<&str>) -> bool {
    s.is_none_or(str::is_empty)
}

/// Сравнивает две строки с учётом `None`; при `case_sensitive == false`
/// сравнивает без учёта регистра (посимвольно, Unicode `to_lowercase`).
///
/// # Examples
///
/// ```
/// use mc_util::string::equals;
///
/// assert!(equals(None, None, true));
/// assert!(equals(Some("Ab"), Some("aB"), false));
/// assert!(!equals(Some("Ab"), Some("aB"), true));
/// ```
#[must_use]
pub fn equals(s1: Option<&str>, s2: Option<&str>, case_sensitive: bool) -> bool {
    match (s1, s2) {
        (None, None) => true,
        (Some(a), Some(b)) if case_sensitive => a == b,
        (Some(a), Some(b)) => chars_eq_ignore_case(a, b),
        _ => false,
    }
}

/// Разбирает десятичное целое; при ошибке возвращает `default`.
///
/// # Examples
///
/// ```
/// use mc_util::string::parse_int_def;
///
/// assert_eq!(parse_int_def("42", 0), 42);
/// assert_eq!(parse_int_def("foobar", 7), 7);
/// ```
#[must_use]
pub fn parse_int_def(s: &str, default: i32) -> i32 {
    s.parse::<i32>().unwrap_or(default)
}

/// Делает первый символ заглавным, остальные — строчными.
///
/// Для `None` и пустой строки возвращает пустую строку.
///
/// # Examples
///
/// ```
/// use mc_util::string::capitalize;
///
/// assert_eq!(capitalize(Some("bOB")), "Bob");
/// assert_eq!(capitalize(None), "");
/// ```
#[must_use]
pub fn capitalize(s: Option<&str>) -> String {
    let Some(s) = s else {
        return String::new();
    };
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out: String = first.to_uppercase().collect();
    out.extend(chars.flat_map(char::to_lowercase));
    out
}

/// Склеивает непустые элементы через `separator`, пропуская `None` и пустые строки.
///
/// # Examples
///
/// ```
/// use mc_util::string::flatten;
///
/// assert_eq!(flatten([Some("a"), None, Some(""), Some("c")], "*"), "a*c");
/// assert_eq!(flatten([None::<&str>; 3], " "), "");
/// ```
#[must_use]
pub fn flatten<'a, I>(items: I, separator: &str) -> String
where
    I: IntoIterator<Item = Option<&'a str>>,
{
    let mut out = String::new();
    let mut first = true;
    for item in items {
        let Some(item) = item else {
            continue;
        };
        if item.is_empty() {
            continue;
        }
        if first {
            first = false;
        } else {
            out.push_str(separator);
        }
        out.push_str(item);
    }
    out
}

/// Возвращает `true`, если `a` заканчивается на `b` без учёта регистра.
///
/// Пустой `b` всегда даёт `true`.
///
/// # Examples
///
/// ```
/// use mc_util::string::ends_with_ignore_case;
///
/// assert!(ends_with_ignore_case("this is a test", "A TeSt"));
/// assert!(ends_with_ignore_case("abc", "BC"));
/// assert!(!ends_with_ignore_case("abc", "d"));
/// ```
#[must_use]
pub fn ends_with_ignore_case(a: &str, b: &str) -> bool {
    let mut a_chars = a.chars().rev();
    for b_char in b.chars().rev() {
        let Some(a_char) = a_chars.next() else {
            return false;
        };
        if !a_char.to_lowercase().eq(b_char.to_lowercase()) {
            return false;
        }
    }
    true
}

/// Возвращает `true`, если `a` начинается с `b` без учёта регистра.
///
/// Пустой `b` всегда даёт `true`.
///
/// # Examples
///
/// ```
/// use mc_util::string::starts_with_ignore_case;
///
/// assert!(starts_with_ignore_case("this is a test", "THIS IS"));
/// assert!(!starts_with_ignore_case("this is a test", "test a is this"));
/// ```
#[must_use]
pub fn starts_with_ignore_case(a: &str, b: &str) -> bool {
    let mut a_chars = a.chars();
    for b_char in b.chars() {
        let Some(a_char) = a_chars.next() else {
            return false;
        };
        if !a_char.to_lowercase().eq(b_char.to_lowercase()) {
            return false;
        }
    }
    true
}

/// Кодирует байты в шестнадцатеричную строку верхним регистром.
///
/// # Examples
///
/// ```
/// use mc_util::string::bytes_to_hex_str;
///
/// assert_eq!(bytes_to_hex_str(&[0x00, 0xFF, 0x0A]), "00FF0A");
/// ```
#[must_use]
pub fn bytes_to_hex_str(bytes: &[u8]) -> String {
    const HEX_CHARS: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX_CHARS[usize::from(byte >> 4)]));
        out.push(char::from(HEX_CHARS[usize::from(byte & 0x0F)]));
    }
    out
}

fn chars_eq_ignore_case(a: &str, b: &str) -> bool {
    let mut a_chars = a.chars();
    let mut b_chars = b.chars();
    loop {
        match (a_chars.next(), b_chars.next()) {
            (None, None) => return true,
            (Some(a_char), Some(b_char)) if a_char.to_lowercase().eq(b_char.to_lowercase()) => {}
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_null_or_empty__none__true() {
        assert!(is_null_or_empty(None));
    }

    #[test]
    fn is_null_or_empty__empty__true() {
        assert!(is_null_or_empty(Some("")));
    }

    #[test]
    fn is_null_or_empty__text__false() {
        assert!(!is_null_or_empty(Some("x")));
    }

    #[test]
    fn equals__both_none__true() {
        assert!(equals(None, None, true));
    }

    #[test]
    fn equals__one_none__false() {
        assert!(!equals(None, Some("a"), true));
        assert!(!equals(Some("a"), None, false));
    }

    #[test]
    fn equals__case_sensitive__distinguishes_case() {
        assert!(equals(Some("a"), Some("a"), true));
        assert!(!equals(Some("a"), Some("A"), true));
    }

    #[test]
    fn equals__case_insensitive__ignores_case() {
        assert!(equals(Some("a"), Some("A"), false));
        assert!(equals(Some("AbC"), Some("aBc"), false));
        assert!(!equals(Some("a"), Some("z"), false));
        assert!(!equals(Some("ab"), Some("a"), false));
    }

    #[test]
    fn parse_int_def__valid_number__returns_value() {
        assert_eq!(parse_int_def("42", 0), 42);
        assert_eq!(parse_int_def("-7", 0), -7);
        assert_eq!(parse_int_def("+3", 0), 3);
    }

    #[test]
    fn parse_int_def__invalid__returns_default() {
        assert_eq!(parse_int_def("foobar", 9), 9);
        assert_eq!(parse_int_def("", 9), 9);
        assert_eq!(parse_int_def("999999999999999999999", 9), 9);
    }

    #[test]
    fn capitalize__mixed_case__first_upper_rest_lower() {
        assert_eq!(capitalize(Some("bob")), "Bob");
        assert_eq!(capitalize(Some("BOB")), "Bob");
        assert_eq!(capitalize(Some("Bob Servant")), "Bob servant");
        assert_eq!(capitalize(Some("7")), "7");
    }

    #[test]
    fn capitalize__empty_or_none__empty() {
        assert_eq!(capitalize(Some("")), "");
        assert_eq!(capitalize(None), "");
    }

    #[test]
    fn flatten__items_with_separator__joins_non_empty() {
        assert_eq!(flatten([Some("a"), Some("b"), Some("c")], " "), "a b c");
        assert_eq!(flatten([Some("a"), Some("b"), Some("c")], "*"), "a*b*c");
        assert_eq!(flatten([Some("a"), None, Some(""), Some("c")], "*"), "a*c");
    }

    #[test]
    fn flatten__all_empty__empty_string() {
        assert_eq!(flatten([None::<&str>, None, None], "*"), "");
        assert_eq!(flatten(std::iter::empty::<Option<&str>>(), "*"), "");
    }

    #[test]
    fn ends_with_ignore_case__matching_suffix__true() {
        assert!(ends_with_ignore_case("abc", "c"));
        assert!(ends_with_ignore_case("abc", "bc"));
        assert!(ends_with_ignore_case("abc", "ABC"));
        assert!(ends_with_ignore_case("this is a test", "A TeSt"));
        assert!(ends_with_ignore_case("abc", ""));
    }

    #[test]
    fn ends_with_ignore_case__mismatch__false() {
        assert!(!ends_with_ignore_case("abc", "d"));
        assert!(!ends_with_ignore_case("abc", "abcd"));
        assert!(!ends_with_ignore_case("bc", "abc"));
        assert!(!ends_with_ignore_case("this is a test", "test a is this"));
    }

    #[test]
    fn starts_with_ignore_case__matching_prefix__true() {
        assert!(starts_with_ignore_case("abc", "a"));
        assert!(starts_with_ignore_case("this is a test", "ThIs Is"));
        assert!(starts_with_ignore_case("ABC", "abc"));
        assert!(starts_with_ignore_case("abc", ""));
    }

    #[test]
    fn starts_with_ignore_case__mismatch__false() {
        assert!(!starts_with_ignore_case("abc", "b"));
        assert!(!starts_with_ignore_case("abc", "abcd"));
        assert!(!starts_with_ignore_case("this is a test", "test a is this"));
    }

    #[test]
    fn bytes_to_hex_str__bytes__uppercase_hex() {
        assert_eq!(bytes_to_hex_str(&[0x00, 0xFF, 0x0A]), "00FF0A");
        assert_eq!(bytes_to_hex_str(&[]), "");
        assert_eq!(bytes_to_hex_str(&[0xDE, 0xAD, 0xBE, 0xEF]), "DEADBEEF");
    }

    #[test]
    fn ends_with_ignore_case__unicode_case__matches() {
        assert!(ends_with_ignore_case("Привет", "ВЕТ"));
        assert!(starts_with_ignore_case("Привет", "прив"));
    }
}
