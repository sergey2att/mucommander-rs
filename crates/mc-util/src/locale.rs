//! Нормализация языковых тегов (замена `LocaleUtils` из `commons-util`).
//!
//! В Java `LocaleUtils.forLanguageTag` возвращает `java.util.Locale`; в Rust
//! тип локали появится в `mc-translator` (этап 8.3), поэтому здесь остаётся
//! только нормализация тега: `_` заменяется на `-`.

/// Нормализует языковой тег: заменяет все `_` на `-`.
///
/// # Examples
///
/// ```
/// use mc_util::locale::normalize_language_tag;
///
/// assert_eq!(normalize_language_tag("ru_RU"), "ru-RU");
/// assert_eq!(normalize_language_tag("en-US"), "en-US");
/// ```
#[must_use]
pub fn normalize_language_tag(language_tag: &str) -> String {
    language_tag.replace('_', "-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_language_tag__underscore__replaced_with_dash() {
        assert_eq!(normalize_language_tag("ru_RU"), "ru-RU");
        assert_eq!(normalize_language_tag("zh_Hans_CN"), "zh-Hans-CN");
    }

    #[test]
    fn normalize_language_tag__already_normalized__unchanged() {
        assert_eq!(normalize_language_tag("en-US"), "en-US");
        assert_eq!(normalize_language_tag(""), "");
    }
}
