//! Словарь `.properties` и разрешение переменных `$[key]`.
//!
//! Каждый словарь читается `java.util.Properties`-совместимым парсером
//! (`mc_conf::parse_properties`) как UTF-8 без разбиения ключей по точкам.
//! [`Dictionary::resolve_variables`] повторяет `ResolveVariableResourceBundle`
//! из `TranslationServiceProvider`: переменные `$[имя]` раскрываются
//! рекурсивно, отсутствующие имена остаются литералом `$[имя]`.

use std::collections::BTreeMap;

use mc_conf::ConfIoError;

/// Разобранный словарь локали (пары ключ → значение).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dictionary {
    entries: BTreeMap<String, String>,
}

impl Dictionary {
    /// Разбирает текст `.properties` (UTF-8, семантика
    /// `java.util.Properties.load(Reader)`). При повторяющемся ключе побеждает
    /// последнее значение.
    ///
    /// # Errors
    ///
    /// [`ConfIoError::Format`] с номером строки при битой `\uXXXX`-
    /// последовательности или непарном суррогате.
    pub fn parse(text: &str) -> Result<Self, ConfIoError> {
        let mut dictionary = Self::default();
        for (key, value) in mc_conf::parse_properties(text)? {
            dictionary.insert(key, value);
        }
        Ok(dictionary)
    }

    /// Вставляет пару ключ → значение, перекрывая прежнее значение ключа.
    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.entries.insert(key.into(), value.into());
    }

    /// Перекрывает значения этого словаря значениями `other` (потребляя его
    /// без копирования строк).
    pub fn merge(&mut self, other: Self) {
        self.entries.extend(other.entries);
    }

    /// Значение ключа или `None`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    /// `true`, если ключ есть в словаре.
    #[must_use]
    pub fn contains_key(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    /// Ключи словаря в лексикографическом порядке.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    /// Число пар в словаре.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true`, если словарь пуст.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Возвращает копию словаря с раскрытыми переменными `$[key]`
    /// (`ResolveVariableResourceBundle`).
    ///
    /// - отсутствующая переменная остаётся литералом `$[key]`;
    /// - цикл (`a = $[b]`, `b = $[a]`) не приводит к переполнению стека:
    ///   повторно встреченная переменная остаётся литералом;
    /// - если значение целиком состоит из переменной, раскрывшейся в пустую
    ///   строку, сохраняется исходный литерал (как в Java, где такая запись не
    ///   попадает в кэш разрешённых значений).
    #[must_use]
    pub fn resolve_variables(&self) -> Self {
        let mut resolved = Self::default();
        let mut visiting = Vec::new();
        for key in self.entries.keys() {
            let value = resolve_key(&self.entries, key, &mut resolved.entries, &mut visiting);
            resolved.entries.insert(key.clone(), value);
        }
        resolved
    }
}

fn resolve_key(
    raw: &BTreeMap<String, String>,
    key: &str,
    cache: &mut BTreeMap<String, String>,
    visiting: &mut Vec<String>,
) -> String {
    if let Some(cached) = cache.get(key) {
        // Кэш разрешённых значений общий для всех ключей; вернуть владеющую
        // строку без повторного разрешения требует копии (инициализация, не горячий путь).
        return cached.clone();
    }
    let Some(value) = raw.get(key) else {
        return format!("$[{key}]");
    };
    if !value.contains("$[") {
        return value.clone();
    }
    visiting.push(key.to_owned());
    let mut out = String::with_capacity(value.len());
    let mut rest = value.as_str();
    while let Some(open) = rest.find("$[") {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 2..];
        let Some(close) = after_open.find(']') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let target = &after_open[..close];
        let literal = &rest[open..=open + 2 + close];
        if target.is_empty()
            || !raw.contains_key(target)
            || visiting.iter().any(|visiting_key| visiting_key == target)
        {
            out.push_str(literal);
        } else {
            out.push_str(&resolve_key(raw, target, cache, visiting));
        }
        rest = &after_open[close + 1..];
    }
    out.push_str(rest);
    visiting.pop();
    let result = if out.is_empty() && !value.is_empty() { value.clone() } else { out };
    cache.insert(key.to_owned(), result.clone());
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse__properties_with_dots_escapes_and_duplicates__keeps_last() {
        let dictionary =
            Dictionary::parse("# comment\na.b=1\na.b=2\nc = \\u0416\\t\\n\n").expect("parse");
        assert_eq!(dictionary.get("a.b"), Some("2"));
        assert_eq!(dictionary.get("c"), Some("Ж\t\n"));
        assert_eq!(dictionary.len(), 2);
        assert!(!dictionary.is_empty());
        assert_eq!(dictionary.keys().collect::<Vec<_>>(), ["a.b", "c"]);
        assert!(dictionary.contains_key("c"));
        assert!(!dictionary.contains_key("missing"));
        assert_eq!(dictionary.get("missing"), None);
    }

    #[test]
    fn parse__empty_and_malformed__empty_dictionary_or_error() {
        let empty = Dictionary::parse("").expect("empty");
        assert!(empty.is_empty());
        assert_eq!(empty, Dictionary::default());
        assert!(Dictionary::parse("a=\\u00ZZ").is_err());
    }

    #[test]
    fn insert_and_merge__override_values() {
        let mut base = Dictionary::default();
        base.insert("a", "1");
        base.insert("b", "2");
        let mut other = Dictionary::default();
        other.insert("a", "3");
        other.insert("c", "4");
        base.merge(other);
        assert_eq!(base.get("a"), Some("3"));
        assert_eq!(base.get("b"), Some("2"));
        assert_eq!(base.get("c"), Some("4"));
    }

    #[test]
    fn resolve_variables__nested_missing_cycle_and_empty__match_java_plus_cycle_guard() {
        let mut raw = Dictionary::default();
        raw.insert("key1", "Hello");
        raw.insert("key2", "World");
        raw.insert("key3", "$[key1]");
        raw.insert("key4", "\"$[key1] the $[key2]!\"");
        raw.insert("key5", "\"$[key1] the $[key0]!\"");
        raw.insert("key6", "-$[key4]-$[key5]-$[key7]-");
        raw.insert("cycle_a", "$[cycle_b]");
        raw.insert("cycle_b", "$[cycle_a]");
        raw.insert("empty", "");
        raw.insert("to_empty", "$[empty]");
        raw.insert("broken", "$[no_close");
        let resolved = raw.resolve_variables();
        assert_eq!(resolved.get("key1"), Some("Hello"));
        assert_eq!(resolved.get("key3"), Some("Hello"));
        assert_eq!(resolved.get("key4"), Some("\"Hello the World!\""));
        assert_eq!(resolved.get("key5"), Some("\"Hello the $[key0]!\""));
        assert_eq!(
            resolved.get("key6"),
            Some("-\"Hello the World!\"-\"Hello the $[key0]!\"-$[key7]-")
        );
        assert_eq!(resolved.get("cycle_a"), Some("$[cycle_a]"));
        assert_eq!(resolved.get("cycle_b"), Some("$[cycle_a]"));
        assert_eq!(resolved.get("empty"), Some(""));
        assert_eq!(resolved.get("to_empty"), Some("$[empty]"));
        assert_eq!(resolved.get("broken"), Some("$[no_close"));
        assert_eq!(resolved.get("missing"), None);
    }

    #[test]
    fn resolve_key__empty_target_or_invalid_text__left_literal() {
        let mut raw = BTreeMap::new();
        raw.insert("a".to_owned(), "$[] $[ ] tail".to_owned());
        let mut cache = BTreeMap::new();
        let mut visiting = Vec::new();
        let value = resolve_key(&raw, "a", &mut cache, &mut visiting);
        assert_eq!(value, "$[] $[ ] tail");
        assert_eq!(resolve_key(&raw, "missing", &mut cache, &mut visiting), "$[missing]");
        assert_eq!(cache.get("a").map(String::as_str), Some("$[] $[ ] tail"));
    }
}
