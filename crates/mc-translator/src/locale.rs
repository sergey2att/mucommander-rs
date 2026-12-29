//! Тип локали (`java.util.Locale` в объёме, нужном для выбора словаря).
//!
//! Java `Locale` хранит язык и страну (плюс script/варианты); для
//! `TranslationServiceProvider` нужны `getLanguage()`, `getCountry()` и
//! `toLanguageTag()`. Здесь поддерживаются язык, script и страна BCP 47;
//! расширения (`-u-...`) и варианты отбрасываются, как и в
//! `Locale.toLanguageTag()` для базовой локали.

use std::fmt;

use mc_util::locale::normalize_language_tag;

/// Локаль: нормализованный тег BCP 47 и разобранные язык/script/страна.
///
/// `Locale::for_language_tag` повторяет `LocaleUtils.forLanguageTag`
/// (`_` заменяется на `-`, затем `Locale.forLanguageTag`): язык приводится к
/// нижнему регистру, script — к `Titlecase`, страна — к верхнему регистру.
/// Некорректный тег даёт пустую локаль (`tag() == ""`), как в Java.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Locale {
    tag: String,
    language: String,
    country: Option<String>,
}

impl Locale {
    /// Разбирает языковой тег (`LocaleUtils.forLanguageTag`).
    ///
    /// # Examples
    ///
    /// ```
    /// use mc_translator::Locale;
    ///
    /// let locale = Locale::for_language_tag("pt_BR");
    /// assert_eq!(locale.tag(), "pt-BR");
    /// assert_eq!(locale.language(), "pt");
    /// assert_eq!(locale.country(), Some("BR"));
    /// ```
    #[must_use]
    pub fn for_language_tag(tag: &str) -> Self {
        let normalized = normalize_language_tag(tag);
        let mut parts = normalized.split('-').filter(|part| !part.is_empty());
        let Some(language_part) = parts.next() else {
            return Self::default();
        };
        if !(2..=8).contains(&language_part.len())
            || !language_part.bytes().all(|byte| byte.is_ascii_alphabetic())
        {
            return Self::default();
        }
        let language = language_part.to_ascii_lowercase();
        let mut script: Option<String> = None;
        let mut country: Option<String> = None;
        for part in parts {
            if part.len() == 1 {
                // Одиночный подтег — начало расширения/private use (`-u-`, `-x-`).
                break;
            }
            if script.is_none() && part.len() == 4 && part.bytes().all(|b| b.is_ascii_alphabetic())
            {
                let mut normalized_script: String =
                    part.chars().take(1).map(|ch| ch.to_ascii_uppercase()).collect();
                normalized_script.extend(part.chars().skip(1).map(|ch| ch.to_ascii_lowercase()));
                script = Some(normalized_script);
            } else if country.is_none()
                && ((part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic()))
                    || (part.len() == 3 && part.bytes().all(|b| b.is_ascii_digit())))
            {
                country = Some(part.to_ascii_uppercase());
            }
            // Варианты и прочие подтеги в модели языка/страны не участвуют.
        }
        let mut canonical = language.clone();
        if let Some(script) = &script {
            canonical.push('-');
            canonical.push_str(script);
        }
        if let Some(country) = &country {
            canonical.push('-');
            canonical.push_str(country);
        }
        Self { tag: canonical, language, country }
    }

    /// Английская локаль (`Locale.ENGLISH`): `en` без страны.
    #[must_use]
    pub fn english() -> Self {
        Self::for_language_tag("en")
    }

    /// Канонический языковой тег (`Locale.toLanguageTag`).
    #[must_use]
    pub fn tag(&self) -> &str {
        &self.tag
    }

    /// Код языка в нижнем регистре (`Locale.getLanguage`).
    #[must_use]
    pub fn language(&self) -> &str {
        &self.language
    }

    /// Код страны в верхнем регистре или `None` (`Locale.getCountry` возвращает `""`).
    #[must_use]
    pub fn country(&self) -> Option<&str> {
        self.country.as_deref()
    }

    /// `true`, если тег не разобран (язык пуст).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.language.is_empty()
    }
}

impl fmt::Display for Locale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.tag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn for_language_tag__language_country_script_and_underscores__canonicalized() {
        let ru = Locale::for_language_tag("RU_ru");
        assert_eq!((ru.tag(), ru.language(), ru.country()), ("ru-RU", "ru", Some("RU")));
        let zh = Locale::for_language_tag("zh_hans_cn");
        assert_eq!((zh.tag(), zh.language(), zh.country()), ("zh-Hans-CN", "zh", Some("CN")));
        let es = Locale::for_language_tag("es-419");
        assert_eq!((es.tag(), es.country()), ("es-419", Some("419")));
        let en = Locale::english();
        assert_eq!((en.tag(), en.language(), en.country()), ("en", "en", None));
    }

    #[test]
    fn for_language_tag__extensions_variants_and_garbage__ignored_or_empty() {
        let locale = Locale::for_language_tag("en-US-u-ca-gregory-x-private");
        assert_eq!(locale.tag(), "en-US");
        let with_variant = Locale::for_language_tag("de-CH-1996");
        assert_eq!(with_variant.tag(), "de-CH");
        for garbage in ["", "123", "x-private", "-"] {
            let locale = Locale::for_language_tag(garbage);
            assert!(locale.is_empty(), "expected empty for {garbage:?}");
            assert_eq!(locale.tag(), "");
            assert_eq!(locale.country(), None);
        }
        assert_eq!(Locale::default(), Locale::for_language_tag(""));
    }

    #[test]
    fn display__locale__prints_tag() {
        assert_eq!(Locale::for_language_tag("en_GB").to_string(), "en-GB");
    }
}
