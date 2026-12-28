//! Значения-списки и их типизированный разбор (порт `ValueList` и `ValueIterator`).
//!
//! В Java-оригинале списки — это строки, разбитые `java.util.StringTokenizer`
//! на токены. Семантика токенайзера сохранена: разделитель — *множество*
//! символов, пустые токены пропускаются, пробелы вокруг токенов не срезаются,
//! при пустом разделителе вся непустая строка становится одним токеном.

use std::ops::Deref;

use crate::error::ConfError;

/// Разбирает строку как `i32`; `None` даёт `0`, как `getIntegerValue(null)`.
pub fn parse_integer(value: Option<&str>) -> Result<i32, ConfError> {
    value.map_or(Ok(0), parse_i32)
}

/// Разбирает строку как `i64`; `None` даёт `0`.
pub fn parse_long(value: Option<&str>) -> Result<i64, ConfError> {
    value.map_or(Ok(0), parse_i64)
}

/// Разбирает строку как `f32`; `None` даёт `0.0`.
pub fn parse_float(value: Option<&str>) -> Result<f32, ConfError> {
    value.map_or(Ok(0.0), parse_f32)
}

/// Разбирает строку как `f64`; `None` даёт `0.0`.
pub fn parse_double(value: Option<&str>) -> Result<f64, ConfError> {
    value.map_or(Ok(0.0), parse_f64)
}

/// Разбирает строку как `bool`: `true` только при точном совпадении `"true"`.
pub fn parse_boolean(value: Option<&str>) -> bool {
    value == Some("true")
}

/// Разбивает строку на [`ValueList`]; `None` остаётся `None`.
pub fn parse_list(value: Option<&str>, separator: &str) -> Option<ValueList> {
    value.map(|data| ValueList::parse(data, separator))
}

/// Форматирует `f32` как `Float.toString` Java-оригинала.
///
/// Конечные значения печатаются кратчайшим представлением, которое
/// круглым образом разбирается обратно (`Debug` для float); `NaN` и
/// бесконечности — в Java-написании.
// ponytail: для |x| >= 1e7 и < 1e-3 Java использует запись вида 1.0E7, а
// `Debug` — десятичную; если это проявится в файлах настроек, заменить на
// Java-совместимый форматтер.
pub fn format_float(value: f32) -> String {
    if value.is_nan() {
        "NaN".to_owned()
    } else if value == f32::INFINITY {
        "Infinity".to_owned()
    } else if value == f32::NEG_INFINITY {
        "-Infinity".to_owned()
    } else {
        format!("{value:?}")
    }
}

/// Форматирует `f64` как `Double.toString` Java-оригинала (см. [`format_float`]).
pub fn format_double(value: f64) -> String {
    if value.is_nan() {
        "NaN".to_owned()
    } else if value == f64::INFINITY {
        "Infinity".to_owned()
    } else if value == f64::NEG_INFINITY {
        "-Infinity".to_owned()
    } else {
        format!("{value:?}")
    }
}

fn parse_i32(text: &str) -> Result<i32, ConfError> {
    text.parse::<i32>().map_err(|_| ConfError::InvalidInteger(text.to_owned()))
}

fn parse_i64(text: &str) -> Result<i64, ConfError> {
    text.parse::<i64>().map_err(|_| ConfError::InvalidInteger(text.to_owned()))
}

/// Срезает пробелы так же, как `String.trim()` Java: символы `<= U+0020`.
fn trim_java(text: &str) -> &str {
    text.trim_matches(|ch: char| ch <= ' ')
}

/// Отделяет знак `+`/`-`: возвращает длину знака и остаток строки.
fn split_sign(text: &str) -> (usize, &str) {
    match text.as_bytes().first() {
        Some(b'+' | b'-') => (1, &text[1..]),
        _ => (0, text),
    }
}

enum FloatSpecial {
    Nan,
    Infinite(bool),
}

/// Разбирает `NaN`/`Infinity` с необязательным знаком (как `Double.parseDouble`).
fn parse_float_special(text: &str) -> Option<FloatSpecial> {
    let (sign_len, body) = split_sign(text);
    let negative = sign_len == 1 && matches!(text.as_bytes().first(), Some(b'-'));
    match body {
        "NaN" => Some(FloatSpecial::Nan),
        "Infinity" => Some(FloatSpecial::Infinite(negative)),
        _ => None,
    }
}

/// Снимает необязательный Java-суффикс `f`/`F`/`d`/`D` с числового литерала.
fn strip_float_suffix(text: &str) -> &str {
    match text.as_bytes().last() {
        Some(b'f' | b'F' | b'd' | b'D') => &text[..text.len() - 1],
        _ => text,
    }
}

/// Отсекает Rust-расширения (`inf`, `infinity`, `nan`), которых нет в Java.
///
/// Синтаксис самого числа уже проверил `str::parse`; у валидного десятичного
/// литерала первый символ после знака — цифра или точка.
///
/// // ponytail: шестнадцатеричные float-литералы Java (`0x1p3`) не
/// поддерживаются — в файлах настроек muCommander не встречаются; добавить,
/// если понадобятся.
const fn is_java_decimal(text: &str) -> bool {
    matches!(text.as_bytes().first(), Some(b'0'..=b'9' | b'.'))
}

/// Разбирает десятичный литерал Java в `f32`: сначала синтаксис Rust, затем
/// отсечение Rust-расширений (`inf`, `nan`), которых нет в Java.
fn parse_f32(text: &str) -> Result<f32, ConfError> {
    let trimmed = trim_java(text);
    if let Some(special) = parse_float_special(trimmed) {
        return Ok(match special {
            FloatSpecial::Nan => f32::NAN,
            FloatSpecial::Infinite(negative) => {
                if negative {
                    f32::NEG_INFINITY
                } else {
                    f32::INFINITY
                }
            }
        });
    }
    let (sign_len, body) = split_sign(trimmed);
    let body = strip_float_suffix(body);
    let Ok(value) = trimmed[..sign_len + body.len()].parse::<f32>() else {
        return Err(ConfError::InvalidFloat(text.to_owned()));
    };
    if !is_java_decimal(body) {
        return Err(ConfError::InvalidFloat(text.to_owned()));
    }
    Ok(value)
}

/// Разбирает десятичный литерал Java в `f64` (см. [`parse_f32`]).
fn parse_f64(text: &str) -> Result<f64, ConfError> {
    let trimmed = trim_java(text);
    if let Some(special) = parse_float_special(trimmed) {
        return Ok(match special {
            FloatSpecial::Nan => f64::NAN,
            FloatSpecial::Infinite(negative) => {
                if negative {
                    f64::NEG_INFINITY
                } else {
                    f64::INFINITY
                }
            }
        });
    }
    let (sign_len, body) = split_sign(trimmed);
    let body = strip_float_suffix(body);
    let Ok(value) = trimmed[..sign_len + body.len()].parse::<f64>() else {
        return Err(ConfError::InvalidFloat(text.to_owned()));
    };
    if !is_java_decimal(body) {
        return Err(ConfError::InvalidFloat(text.to_owned()));
    }
    Ok(value)
}

/// Список строк-значений (порт `ValueList`).
///
/// Создаётся разбиением строки разделителями ([`ValueList::parse`]) или из
/// готового вектора; поддерживает типизированный доступ по индексу и
/// итератор [`ValueList::value_iterator`]. Реализует [`Deref`] до
/// `[String]`, поэтому доступны `len()`, `is_empty()`, `iter()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ValueList {
    values: Vec<String>,
}

impl ValueList {
    /// Разбивает `data` на токены по любому символу из `separator`
    /// (`java.util.StringTokenizer`).
    ///
    /// Пустые токены пропускаются; если `separator` пуст, непустая `data`
    /// становится единственным токеном.
    #[must_use]
    pub fn parse(data: &str, separator: &str) -> Self {
        let values = if separator.is_empty() {
            if data.is_empty() { Vec::new() } else { vec![data.to_owned()] }
        } else {
            data.split(|ch| separator.contains(ch))
                .filter(|token| !token.is_empty())
                .map(str::to_owned)
                .collect()
        };
        Self { values }
    }

    /// Возвращает значение по индексу или `None`, если индекса нет.
    #[must_use]
    pub fn value_at(&self, index: usize) -> Option<&str> {
        self.values.get(index).map(String::as_str)
    }

    /// Возвращает значение по индексу как `i32`.
    ///
    /// # Errors
    ///
    /// [`ConfError::IndexOutOfBounds`] при отсутствующем индексе,
    /// [`ConfError::InvalidInteger`] при нечисловом значении.
    pub fn integer_value_at(&self, index: usize) -> Result<i32, ConfError> {
        parse_i32(self.required(index)?)
    }

    /// Возвращает значение по индексу как `i64`.
    ///
    /// # Errors
    ///
    /// [`ConfError::IndexOutOfBounds`] или [`ConfError::InvalidInteger`].
    pub fn long_value_at(&self, index: usize) -> Result<i64, ConfError> {
        parse_i64(self.required(index)?)
    }

    /// Возвращает значение по индексу как `f32`.
    ///
    /// # Errors
    ///
    /// [`ConfError::IndexOutOfBounds`] или [`ConfError::InvalidFloat`].
    pub fn float_value_at(&self, index: usize) -> Result<f32, ConfError> {
        parse_f32(self.required(index)?)
    }

    /// Возвращает значение по индексу как `f64`.
    ///
    /// # Errors
    ///
    /// [`ConfError::IndexOutOfBounds`] или [`ConfError::InvalidFloat`].
    pub fn double_value_at(&self, index: usize) -> Result<f64, ConfError> {
        parse_f64(self.required(index)?)
    }

    /// Возвращает значение по индексу как `bool` (`true` только для `"true"`).
    ///
    /// # Errors
    ///
    /// [`ConfError::IndexOutOfBounds`] при отсутствующем индексе.
    pub fn boolean_value_at(&self, index: usize) -> Result<bool, ConfError> {
        Ok(parse_boolean(Some(self.required(index)?)))
    }

    /// Возвращает значение по индексу, разбитое разделителями `separator`.
    ///
    /// # Errors
    ///
    /// [`ConfError::IndexOutOfBounds`] при отсутствующем индексе.
    pub fn list_value_at(&self, index: usize, separator: &str) -> Result<Self, ConfError> {
        Ok(Self::parse(self.required(index)?, separator))
    }

    /// Возвращает итератор по значениям списка.
    #[must_use]
    pub fn value_iterator(&self) -> ValueIterator<'_> {
        ValueIterator { inner: self.values.iter() }
    }

    /// Склеивает значения через `separator` (порт `ValueList.toString`).
    #[must_use]
    pub fn join(values: &[String], separator: &str) -> String {
        values.join(separator)
    }

    fn required(&self, index: usize) -> Result<&str, ConfError> {
        self.value_at(index).ok_or(ConfError::IndexOutOfBounds { index, len: self.values.len() })
    }
}

impl Deref for ValueList {
    type Target = [String];

    fn deref(&self) -> &Self::Target {
        &self.values
    }
}

impl From<Vec<String>> for ValueList {
    fn from(values: Vec<String>) -> Self {
        Self { values }
    }
}

/// Итератор по значениям [`ValueList`] с типизированным разбором
/// (порт `ValueIterator`).
///
/// Как и [`Iterator`], возвращает `None` после конца списка; в отличие от
/// Java-версии, бросавшей `NoSuchElementException`, ошибки конца итерации
/// видны в типе `Option`.
#[derive(Debug)]
pub struct ValueIterator<'a> {
    inner: std::slice::Iter<'a, String>,
}

impl ValueIterator<'_> {
    /// Следующее значение как `i32`.
    pub fn next_integer_value(&mut self) -> Option<Result<i32, ConfError>> {
        self.next().map(parse_i32)
    }

    /// Следующее значение как `i64`.
    pub fn next_long_value(&mut self) -> Option<Result<i64, ConfError>> {
        self.next().map(parse_i64)
    }

    /// Следующее значение как `f32`.
    pub fn next_float_value(&mut self) -> Option<Result<f32, ConfError>> {
        self.next().map(parse_f32)
    }

    /// Следующее значение как `f64`.
    pub fn next_double_value(&mut self) -> Option<Result<f64, ConfError>> {
        self.next().map(parse_f64)
    }

    /// Следующее значение как `bool` (`true` только для `"true"`).
    pub fn next_boolean_value(&mut self) -> Option<bool> {
        self.next().map(|value| parse_boolean(Some(value)))
    }

    /// Следующее значение, разбитое разделителями `separator`.
    pub fn next_list_value(&mut self, separator: &str) -> Option<ValueList> {
        self.next().map(|value| ValueList::parse(value, separator))
    }
}

impl<'a> Iterator for ValueIterator<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        self.inner.next().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn list(items: &[&str]) -> ValueList {
        ValueList::from(items.iter().map(|item| (*item).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn parse__comma_separated__tokens() {
        let parsed = ValueList::parse("1,2,3,4", ",");
        assert_eq!(parsed.value_at(0), Some("1"));
        assert_eq!(parsed.value_at(3), Some("4"));
        assert_eq!(parsed.value_at(4), None);
        assert_eq!(parsed.len(), 4);
    }

    #[test]
    fn parse__empty_tokens_skipped__like_string_tokenizer() {
        assert_eq!(ValueList::parse("a,,b", ","), list(&["a", "b"]));
        assert_eq!(ValueList::parse(",a,", ","), list(&["a"]));
        assert_eq!(ValueList::parse(" a , b ", ","), list(&[" a ", " b "]));
    }

    #[test]
    fn parse__separator_char_set__splits_on_any_char() {
        assert_eq!(ValueList::parse("a - b", " - "), list(&["a", "b"]));
        assert_eq!(ValueList::parse("a;b:c", ";:"), list(&["a", "b", "c"]));
    }

    #[test]
    fn parse__empty_separator__keeps_non_empty_data_as_single_token() {
        assert_eq!(ValueList::parse("abc", ""), list(&["abc"]));
        assert_eq!(ValueList::parse("", ""), ValueList::default());
    }

    #[test]
    fn parse__empty_data__empty_list() {
        assert!(ValueList::parse("", ",").is_empty());
    }

    #[test]
    fn value_at__index__returns_token_or_none() {
        let values = list(&["x", "y"]);
        assert_eq!(values.value_at(0), Some("x"));
        assert_eq!(values.value_at(2), None);
    }

    #[test]
    fn integer_value_at__token__parsed_or_error() {
        let values = list(&["10", "bad"]);
        assert_eq!(values.integer_value_at(0), Ok(10));
        assert_eq!(values.integer_value_at(1), Err(ConfError::InvalidInteger("bad".to_owned())));
        assert_eq!(
            values.integer_value_at(2),
            Err(ConfError::IndexOutOfBounds { index: 2, len: 2 })
        );
    }

    #[test]
    fn long_value_at__token__parsed_or_error() {
        let values = list(&["9223372036854775807", "bad"]);
        assert_eq!(values.long_value_at(0), Ok(i64::MAX));
        assert_eq!(values.long_value_at(1), Err(ConfError::InvalidInteger("bad".to_owned())));
        assert_eq!(values.long_value_at(9), Err(ConfError::IndexOutOfBounds { index: 9, len: 2 }));
    }

    #[test]
    fn float_value_at__token__parsed_or_error() {
        let values = list(&["10.5", "bad"]);
        assert_eq!(values.float_value_at(0), Ok(10.5));
        assert_eq!(values.float_value_at(1), Err(ConfError::InvalidFloat("bad".to_owned())));
        assert_eq!(values.float_value_at(9), Err(ConfError::IndexOutOfBounds { index: 9, len: 2 }));
    }

    #[test]
    fn double_value_at__token__parsed_or_error() {
        let values = list(&["15.5", "bad"]);
        assert_eq!(values.double_value_at(0), Ok(15.5));
        assert_eq!(values.double_value_at(1), Err(ConfError::InvalidFloat("bad".to_owned())));
        assert_eq!(
            values.double_value_at(9),
            Err(ConfError::IndexOutOfBounds { index: 9, len: 2 })
        );
    }

    #[test]
    fn boolean_value_at__token__only_lowercase_true() {
        let values = list(&["true", "false", "TRUE"]);
        assert_eq!(values.boolean_value_at(0), Ok(true));
        assert_eq!(values.boolean_value_at(1), Ok(false));
        assert_eq!(values.boolean_value_at(2), Ok(false));
        assert_eq!(
            values.boolean_value_at(3),
            Err(ConfError::IndexOutOfBounds { index: 3, len: 3 })
        );
    }

    #[test]
    fn list_value_at__nested_tokens__parsed_with_separator() {
        let values = list(&["1,2;3,4"]);
        let nested = values.list_value_at(0, ";").unwrap();
        assert_eq!(nested.len(), 2);
        assert_eq!(nested.list_value_at(1, ",").unwrap(), list(&["3", "4"]));
        assert_eq!(
            values.list_value_at(1, ";"),
            Err(ConfError::IndexOutOfBounds { index: 1, len: 1 })
        );
    }

    #[test]
    fn value_iterator__raw_next__string_values() {
        let values = list(&["1", "2"]);
        let mut iterator = values.value_iterator();
        assert_eq!(iterator.next(), Some("1"));
        assert_eq!(iterator.next(), Some("2"));
        assert_eq!(iterator.next(), None);
    }

    #[test]
    fn next_integer_value__list__parsed_and_end_none() {
        let values = list(&["1", "bad"]);
        let mut iterator = values.value_iterator();
        assert_eq!(iterator.next_integer_value(), Some(Ok(1)));
        assert_eq!(
            iterator.next_integer_value(),
            Some(Err(ConfError::InvalidInteger("bad".to_owned())))
        );
        assert_eq!(iterator.next_integer_value(), None);
    }

    #[test]
    fn next_long_value__list__parsed_and_end_none() {
        let values = list(&["15"]);
        let mut iterator = values.value_iterator();
        assert_eq!(iterator.next_long_value(), Some(Ok(15)));
        assert_eq!(iterator.next_long_value(), None);
    }

    #[test]
    fn next_float_value__list__parsed_and_end_none() {
        let values = list(&["1.5"]);
        let mut iterator = values.value_iterator();
        assert_eq!(iterator.next_float_value(), Some(Ok(1.5)));
        assert_eq!(iterator.next_float_value(), None);
    }

    #[test]
    fn next_double_value__list__parsed_and_end_none() {
        let values = list(&["2.5"]);
        let mut iterator = values.value_iterator();
        assert_eq!(iterator.next_double_value(), Some(Ok(2.5)));
        assert_eq!(iterator.next_double_value(), None);
    }

    #[test]
    fn next_boolean_value__list__matches_true_and_end_none() {
        let values = list(&["true", "false"]);
        let mut iterator = values.value_iterator();
        assert_eq!(iterator.next_boolean_value(), Some(true));
        assert_eq!(iterator.next_boolean_value(), Some(false));
        assert_eq!(iterator.next_boolean_value(), None);
    }

    #[test]
    fn next_list_value__list__parsed_and_end_none() {
        let values = list(&["a,b"]);
        let mut iterator = values.value_iterator();
        assert_eq!(iterator.next_list_value(","), Some(list(&["a", "b"])));
        assert_eq!(iterator.next_list_value(","), None);
    }

    #[test]
    fn join__values_and_separator__concatenated() {
        assert_eq!(
            ValueList::join(&["a".to_owned(), "b".to_owned(), "c".to_owned()], ";"),
            "a;b;c"
        );
        assert_eq!(ValueList::join(&[], ";"), "");
    }

    #[test]
    fn deref_and_from__vec__slice_access() {
        let values = list(&["a", "b"]);
        assert_eq!(values.len(), 2);
        assert!(!values.is_empty());
        assert_eq!(values.iter().map(String::as_str).collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn clone_and_debug__value_list__preserve_content() {
        let values = list(&["a"]);
        let copy = values.clone();
        assert_eq!(copy, values);
        assert!(format!("{values:?}").contains('a'));
    }

    #[test]
    fn format_float__special_and_finite__java_style() {
        assert_eq!(format_float(0.0), "0.0");
        assert_eq!(format_float(-0.25), "-0.25");
        assert_eq!(format_float(f32::NAN), "NaN");
        assert_eq!(format_float(f32::INFINITY), "Infinity");
        assert_eq!(format_float(f32::NEG_INFINITY), "-Infinity");
    }

    #[test]
    fn format_double__special_and_finite__java_style() {
        assert_eq!(format_double(0.0), "0.0");
        assert_eq!(format_double(10.5), "10.5");
        assert_eq!(format_double(f64::NAN), "NaN");
        assert_eq!(format_double(f64::INFINITY), "Infinity");
        assert_eq!(format_double(f64::NEG_INFINITY), "-Infinity");
    }

    #[test]
    fn parse_integer__none_and_invalid__zero_or_error() {
        assert_eq!(parse_integer(None), Ok(0));
        assert_eq!(parse_integer(Some("42")), Ok(42));
        assert_eq!(parse_integer(Some("x")), Err(ConfError::InvalidInteger("x".to_owned())));
    }

    #[test]
    fn parse_long__none_and_invalid__zero_or_error() {
        assert_eq!(parse_long(None), Ok(0));
        assert_eq!(parse_long(Some("15")), Ok(15));
        assert_eq!(parse_long(Some("x")), Err(ConfError::InvalidInteger("x".to_owned())));
    }

    #[test]
    fn parse_float__none_and_invalid__zero_or_error() {
        assert_eq!(parse_float(None), Ok(0.0));
        assert_eq!(parse_float(Some("1.5")), Ok(1.5));
        assert_eq!(parse_float(Some("x")), Err(ConfError::InvalidFloat("x".to_owned())));
    }

    #[test]
    fn parse_double__none_and_invalid__zero_or_error() {
        assert_eq!(parse_double(None), Ok(0.0));
        assert_eq!(parse_double(Some("2.5")), Ok(2.5));
        assert_eq!(parse_double(Some("x")), Err(ConfError::InvalidFloat("x".to_owned())));
    }

    #[test]
    fn parse_boolean__values__only_exact_true() {
        assert!(parse_boolean(Some("true")));
        assert!(!parse_boolean(Some("false")));
        assert!(!parse_boolean(Some("TRUE")));
        assert!(!parse_boolean(None));
    }

    #[test]
    fn parse_list__none_and_some__option_preserved() {
        assert_eq!(parse_list(None, ","), None);
        assert_eq!(parse_list(Some("a,b"), ","), Some(list(&["a", "b"])));
    }

    #[test]
    fn parse_float__java_whitespace_suffix_and_specials__accepted_or_rejected() {
        assert_eq!(parse_float(Some(" 1.5 ")), Ok(1.5));
        assert_eq!(parse_float(Some("\t2.5\n")), Ok(2.5));
        assert_eq!(parse_float(Some("1.5d")), Ok(1.5));
        assert_eq!(parse_float(Some("1.5F")), Ok(1.5));
        assert_eq!(parse_float(Some(".5")), Ok(0.5));
        assert_eq!(parse_float(Some("1.")), Ok(1.0));
        assert_eq!(parse_float(Some("+Infinity")), Ok(f32::INFINITY));
        assert!(parse_float(Some("-NaN")).expect("nan").is_nan());
        assert!(parse_float(Some("NaNf")).is_err());
        assert!(parse_float(Some("inf")).is_err());
        assert!(parse_float(Some("Infinityf")).is_err());
        assert!(parse_float(Some("nan")).is_err());
        assert!(parse_float(Some("1e")).is_err());
        assert!(parse_float(Some(".")).is_err());
        assert!(parse_float(Some("1.5x")).is_err());
        assert!(parse_float(Some("f")).is_err());
    }

    #[test]
    fn parse_double__java_whitespace_suffix_and_specials__accepted_or_rejected() {
        assert_eq!(parse_double(Some(" 1.5 ")), Ok(1.5));
        assert_eq!(parse_double(Some("1e3d")), Ok(1000.0));
        assert_eq!(parse_double(Some("1e+3")), Ok(1000.0));
        assert_eq!(parse_double(Some("1e-3")), Ok(1e-3));
        assert_eq!(parse_double(Some("1.5f")), Ok(1.5));
        assert_eq!(parse_double(Some("Infinity")), Ok(f64::INFINITY));
        assert_eq!(parse_double(Some("-Infinity")), Ok(f64::NEG_INFINITY));
        assert_eq!(parse_double(Some("+Infinity")), Ok(f64::INFINITY));
        assert!(parse_double(Some("NaN")).expect("nan").is_nan());
        assert!(parse_double(Some("Infinityf")).is_err());
        assert!(parse_double(Some("1e+")).is_err());
        assert!(parse_double(Some("-.",)).is_err());
    }

    proptest! {
        #[test]
        fn parse__matches_naive_tokenizer(data in ".*", separator in "[,;: ]{0,4}") {
            let parsed = ValueList::parse(&data, &separator);
            let expected: Vec<String> = if separator.is_empty() {
                if data.is_empty() { Vec::new() } else { vec![data] }
            } else {
                data.split(|ch| separator.contains(ch))
                    .filter(|token| !token.is_empty())
                    .map(str::to_owned)
                    .collect()
            };
            prop_assert_eq!(parsed.iter().cloned().collect::<Vec<_>>(), expected);
        }
    }
}
