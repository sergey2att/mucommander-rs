//! Сервис переводов: [`Translator`], [`TranslationService`] и
//! [`TranslationServiceProvider`] (`mucommander-translator`).
//!
//! Встроенные словари `dictionary_*.properties` и `languages.properties`
//! копируются из ресурсов Java-оригинала в `resources/` и встраиваются через
//! `include_str!`. Выбор локали повторяет `TranslationServiceProvider`:
//! точное совпадение языка и страны, затем совпадение языка, затем `en`.

use mc_conf::ConfIoError;
use mc_prefs::{MuPreference, Preferences};

use crate::dictionary::Dictionary;
use crate::error::TranslatorError;
use crate::locale::Locale;
use crate::message::format_message;

/// Список доступных языковых тегов в порядке `TranslationServiceProvider`
/// Java-оригинала (28 локалей).
pub const LANGUAGE_TAGS: [&str; 28] = [
    "af", "ar", "be", "ca", "cs", "da", "de", "en", "en-GB", "es", "fr", "it", "hu", "ja", "ko",
    "nb", "nl", "pl", "pt-BR", "ro", "ru", "sk", "sl", "sv", "tr", "uk", "zh-CN", "zh-TW",
];

const ROOT_DICTIONARY_RESOURCE: &str = include_str!("../resources/dictionary.properties");
const LANGUAGES_RESOURCE: &str = include_str!("../resources/languages.properties");

fn specific_dictionary_resource(tag: &str) -> Option<(&'static str, &'static str)> {
    Some(match tag {
        "af" => ("dictionary_af.properties", include_str!("../resources/dictionary_af.properties")),
        "ar" => ("dictionary_ar.properties", include_str!("../resources/dictionary_ar.properties")),
        "be" => ("dictionary_be.properties", include_str!("../resources/dictionary_be.properties")),
        "ca" => ("dictionary_ca.properties", include_str!("../resources/dictionary_ca.properties")),
        "cs" => ("dictionary_cs.properties", include_str!("../resources/dictionary_cs.properties")),
        "da" => ("dictionary_da.properties", include_str!("../resources/dictionary_da.properties")),
        "de" => ("dictionary_de.properties", include_str!("../resources/dictionary_de.properties")),
        "en" => ("dictionary_en.properties", include_str!("../resources/dictionary_en.properties")),
        "en-GB" => (
            "dictionary_en_GB.properties",
            include_str!("../resources/dictionary_en_GB.properties"),
        ),
        "es" => ("dictionary_es.properties", include_str!("../resources/dictionary_es.properties")),
        "fr" => ("dictionary_fr.properties", include_str!("../resources/dictionary_fr.properties")),
        "hu" => ("dictionary_hu.properties", include_str!("../resources/dictionary_hu.properties")),
        "it" => ("dictionary_it.properties", include_str!("../resources/dictionary_it.properties")),
        "ja" => ("dictionary_ja.properties", include_str!("../resources/dictionary_ja.properties")),
        "ko" => ("dictionary_ko.properties", include_str!("../resources/dictionary_ko.properties")),
        "nb" => ("dictionary_nb.properties", include_str!("../resources/dictionary_nb.properties")),
        "nl" => ("dictionary_nl.properties", include_str!("../resources/dictionary_nl.properties")),
        "pl" => ("dictionary_pl.properties", include_str!("../resources/dictionary_pl.properties")),
        "pt-BR" => (
            "dictionary_pt_BR.properties",
            include_str!("../resources/dictionary_pt_BR.properties"),
        ),
        "ro" => ("dictionary_ro.properties", include_str!("../resources/dictionary_ro.properties")),
        "ru" => ("dictionary_ru.properties", include_str!("../resources/dictionary_ru.properties")),
        "sk" => ("dictionary_sk.properties", include_str!("../resources/dictionary_sk.properties")),
        "sl" => ("dictionary_sl.properties", include_str!("../resources/dictionary_sl.properties")),
        "sv" => ("dictionary_sv.properties", include_str!("../resources/dictionary_sv.properties")),
        "tr" => ("dictionary_tr.properties", include_str!("../resources/dictionary_tr.properties")),
        "uk" => ("dictionary_uk.properties", include_str!("../resources/dictionary_uk.properties")),
        "zh-CN" => (
            "dictionary_zh_CN.properties",
            include_str!("../resources/dictionary_zh_CN.properties"),
        ),
        "zh-TW" => (
            "dictionary_zh_TW.properties",
            include_str!("../resources/dictionary_zh_TW.properties"),
        ),
        _ => return None,
    })
}

fn locale_resources(tag: &str) -> Vec<(&'static str, &'static str)> {
    let mut resources = vec![("dictionary.properties", ROOT_DICTIONARY_RESOURCE)];
    // ResourceBundle для en-GB поднимается по цепочке en_GB → en → root.
    if tag == "en-GB"
        && let Some(parent) = specific_dictionary_resource("en")
    {
        resources.push(parent);
    }
    if let Some(specific) = specific_dictionary_resource(tag) {
        resources.push(specific);
    }
    resources
}

fn parse_resource(text: &'static str, file: &'static str) -> Result<Dictionary, TranslatorError> {
    Dictionary::parse(text).map_err(|source| TranslatorError::Properties { file, source })
}

fn load_dictionary(tag: &str) -> Result<Dictionary, TranslatorError> {
    let mut dictionary = Dictionary::default();
    for (file, text) in locale_resources(tag) {
        let parsed = parse_resource(text, file)?;
        dictionary.merge(parsed);
    }
    Ok(dictionary.resolve_variables())
}

fn load_languages() -> Result<Dictionary, TranslatorError> {
    parse_resource(LANGUAGES_RESOURCE, "languages.properties")
}

/// Доступные локали в порядке [`LANGUAGE_TAGS`].
#[must_use]
pub fn available_languages() -> Vec<Locale> {
    LANGUAGE_TAGS.iter().map(|tag| Locale::for_language_tag(tag)).collect()
}

fn match_locale(loaded: &Locale, available: &[Locale]) -> Locale {
    if let Some(exact) = available.iter().find(|locale| {
        locale.language() == loaded.language() && locale.country() == loaded.country()
    }) {
        // Локаль выбирается один раз при инициализации переводчика (не горячий путь).
        return exact.clone();
    }
    if let Some(close) = available.iter().find(|locale| locale.language() == loaded.language()) {
        return close.clone();
    }
    available
        .iter()
        .find(|locale| locale.language() == "en" && locale.country().is_none())
        .cloned()
        .unwrap_or_else(Locale::english)
}

/// Порт статического `Translator` без глобального состояния.
///
/// Словарь уже содержит раскрытые переменные `$[...]`; метод [`Translator::get`]
/// дополнительно применяет подмножество `MessageFormat`.
#[derive(Debug, Clone)]
pub struct Translator {
    locale: Locale,
    available_languages: Vec<Locale>,
    dictionary: Dictionary,
    languages: Dictionary,
}

impl Translator {
    /// Создаёт переводчик для локали из встроенных ресурсов (после
    /// сопоставления с [`LANGUAGE_TAGS`]).
    ///
    /// # Errors
    ///
    /// [`TranslatorError::Properties`], если встроенный ресурс не разбирается
    /// (возможно только при порче встроенных файлов).
    pub fn bundled(locale: &Locale) -> Result<Self, TranslatorError> {
        let available = available_languages();
        let matched = match_locale(locale, &available);
        let dictionary = load_dictionary(matched.tag())?;
        let languages = load_languages()?;
        Ok(Self { locale: matched, available_languages: available, dictionary, languages })
    }

    /// Собирает переводчик из произвольных разобранных словарей (словарь
    /// разрешается от переменных `$[...]`).
    ///
    /// Нужен тестам и будущим пользовательским словарям; в Java-оригинале
    /// аналога нет (там `Translator.init` принимает готовые bundles).
    #[must_use]
    pub fn from_bundles(locale: Locale, dictionary: &Dictionary, languages: Dictionary) -> Self {
        Self {
            locale,
            available_languages: available_languages(),
            dictionary: dictionary.resolve_variables(),
            languages,
        }
    }

    /// Выбранная (сопоставленная) локаль.
    #[must_use]
    pub const fn locale(&self) -> &Locale {
        &self.locale
    }

    /// Доступные локали в порядке [`LANGUAGE_TAGS`].
    #[must_use]
    pub fn available_languages(&self) -> &[Locale] {
        &self.available_languages
    }

    /// Разобранный словарь текущей локали с раскрытыми переменными.
    #[must_use]
    pub const fn dictionary(&self) -> &Dictionary {
        &self.dictionary
    }

    /// Отображаемые имена языков (`languages.properties`).
    #[must_use]
    pub const fn languages(&self) -> &Dictionary {
        &self.languages
    }

    /// `true`, если в словаре текущей локали (включая корневой fallback) есть
    /// ключ (`Translator.hasValue`).
    ///
    /// Параметр `use_default_language` в Java-оригинале игнорируется — здесь
    /// тоже; он оставлен для совместимости сигнатуры.
    #[must_use]
    pub fn has_value(&self, key: &str, use_default_language: bool) -> bool {
        let _ = use_default_language;
        self.dictionary.contains_key(key)
    }

    /// Локализованный текст без параметров (`Translator.get(key)`).
    #[must_use]
    pub fn get(&self, key: &str) -> String {
        self.get_with_params(key, &[])
    }

    /// Локализованный текст с параметрами (`Translator.get(key, params...)`).
    ///
    /// Порядок поиска как в Java: словарь (с `MessageFormat`) → отображаемые
    /// имена языков (без форматирования) → сам ключ.
    #[must_use]
    pub fn get_with_params(&self, key: &str, params: &[&str]) -> String {
        if let Some(pattern) = self.dictionary.get(key) {
            return format_message(pattern, params);
        }
        if let Some(name) = self.languages.get(key) {
            return name.to_owned();
        }
        key.to_owned()
    }
}

/// Порт интерфейса `TranslationService`: доступ к ресурсам локализации.
pub trait TranslationService {
    /// Отображаемые имена языков (`getLanguagesBundle`).
    fn languages_bundle(&self) -> &Dictionary;
    /// Словарь текущей локали (`getDictionaryBundle`).
    fn dictionary_bundle(&self) -> &Dictionary;
    /// Доступные локали (`getAvailableLanguages`).
    fn available_languages(&self) -> &[Locale];
}

impl TranslationService for Translator {
    fn languages_bundle(&self) -> &Dictionary {
        &self.languages
    }

    fn dictionary_bundle(&self) -> &Dictionary {
        &self.dictionary
    }

    fn available_languages(&self) -> &[Locale] {
        &self.available_languages
    }
}

/// Порт `TranslationServiceProvider`: выбирает локаль из настроек/системы,
/// записывает её в настройки и загружает словари.
#[derive(Debug, Clone)]
pub struct TranslationServiceProvider {
    translator: Translator,
}

impl TranslationServiceProvider {
    /// Создаёт провайдер для явной локали (без настроек).
    ///
    /// # Errors
    ///
    /// [`TranslatorError::Properties`] при ошибке разбора встроенных файлов.
    pub fn new(locale: &Locale) -> Result<Self, TranslatorError> {
        Ok(Self { translator: Translator::bundled(locale)? })
    }

    /// Создаёт провайдер как `TranslationServiceProvider` Java: локаль берётся
    /// из настройки [`MuPreference::Language`], а при её отсутствии — из
    /// `system_locale`; выбранный тег записывается обратно в настройку.
    ///
    /// # Errors
    ///
    /// [`TranslatorError::Properties`] при ошибке разбора встроенных файлов.
    pub fn with_preferences(
        preferences: &Preferences,
        system_locale: &Locale,
    ) -> Result<Self, TranslatorError> {
        let requested = preferences
            .get_string(MuPreference::Language)
            .map_or_else(|| system_locale.clone(), |tag| Locale::for_language_tag(&tag));
        let provider = Self::new(&requested)?;
        let language_tag = provider.locale().tag().to_owned();
        let _ = preferences.set_string(MuPreference::Language, &language_tag);
        Ok(provider)
    }

    /// Внутренний [`Translator`].
    #[must_use]
    pub const fn translator(&self) -> &Translator {
        &self.translator
    }

    /// Выбранная локаль.
    #[must_use]
    pub const fn locale(&self) -> &Locale {
        self.translator.locale()
    }
}

impl TranslationService for TranslationServiceProvider {
    fn languages_bundle(&self) -> &Dictionary {
        self.translator.languages_bundle()
    }

    fn dictionary_bundle(&self) -> &Dictionary {
        self.translator.dictionary_bundle()
    }

    fn available_languages(&self) -> &[Locale] {
        self.translator.available_languages()
    }
}

/// Разбирает произвольный `.properties` в [`Dictionary`] (для внешних
/// словарей); ошибка — [`ConfIoError`].
///
/// # Errors
///
/// [`ConfIoError::Format`] при битой `\uXXXX`-последовательности.
pub fn parse_dictionary(text: &str) -> Result<Dictionary, ConfIoError> {
    Dictionary::parse(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::Dictionary;

    fn test_dictionary() -> Dictionary {
        let mut dictionary = Dictionary::default();
        dictionary.insert("key1", "Hello");
        dictionary.insert("key2", "World");
        dictionary.insert("key3", "$[key1]");
        dictionary.insert("key4", "\"$[key1] the $[key2]!\"");
        dictionary.insert("key5", "\"$[key1] the $[key0]!\"");
        dictionary.insert("key6", "-$[key4]-$[key5]-$[key7]-");
        dictionary.insert("with_param", "File {0} of {1}");
        dictionary.insert("shared", "from dictionary");
        dictionary
    }

    fn test_languages() -> Dictionary {
        let mut languages = Dictionary::default();
        languages.insert("key1", "Language name");
        languages.insert("shared", "from languages");
        languages
    }

    #[test]
    fn language_tags__match_java_provider_order_and_count() {
        assert_eq!(LANGUAGE_TAGS.len(), 28);
        assert_eq!(&LANGUAGE_TAGS[11..14], ["it", "hu", "ja"]);
        let available = available_languages();
        assert_eq!(available.len(), 28);
        assert_eq!(available[0].tag(), "af");
        assert_eq!(available[8].tag(), "en-GB");
        assert_eq!(available[18].tag(), "pt-BR");
        assert_eq!(available[27].tag(), "zh-TW");
    }

    #[test]
    fn bundled__every_language_tag__loads_dictionary_and_names() {
        for tag in LANGUAGE_TAGS {
            let translator = Translator::bundled(&Locale::for_language_tag(tag)).expect("bundled");
            assert_eq!(translator.locale().tag(), tag);
            assert!(translator.dictionary().len() > 800, "dictionary too small for {tag}");
            assert!(translator.languages().get(tag).is_some(), "missing language name for {tag}");
        }
    }

    #[test]
    fn match_locale__exact_language_country_fallback_and_unknown__matches_java() {
        let available = available_languages();
        assert_eq!(match_locale(&Locale::for_language_tag("en-GB"), &available).tag(), "en-GB");
        assert_eq!(match_locale(&Locale::for_language_tag("en_US"), &available).tag(), "en");
        assert_eq!(
            match_locale(&Locale::for_language_tag("zh_Hans_CN"), &available).tag(),
            "zh-CN"
        );
        assert_eq!(match_locale(&Locale::for_language_tag("ru_RU"), &available).tag(), "ru");
        assert_eq!(match_locale(&Locale::for_language_tag("pt-PT"), &available).tag(), "pt-BR");
        assert_eq!(match_locale(&Locale::for_language_tag("xx-YY"), &available).tag(), "en");
        assert_eq!(match_locale(&Locale::default(), &available).tag(), "en");
        assert_eq!(match_locale(&Locale::english(), &[]).tag(), "en");
    }

    #[test]
    fn locale_resources__en_gb_includes_parent_en_and_root__other_tags_only_root_and_specific() {
        let en_gb: Vec<_> = locale_resources("en-GB").into_iter().map(|(f, _)| f).collect();
        assert_eq!(
            en_gb,
            ["dictionary.properties", "dictionary_en.properties", "dictionary_en_GB.properties"]
        );
        let de: Vec<_> = locale_resources("de").into_iter().map(|(f, _)| f).collect();
        assert_eq!(de, ["dictionary.properties", "dictionary_de.properties"]);
        let unknown: Vec<_> = locale_resources("unknown").into_iter().map(|(f, _)| f).collect();
        assert_eq!(unknown, ["dictionary.properties"]);
    }

    #[test]
    fn translator__get_and_has_value_and_fallback_to_languages_and_key() {
        let translator = Translator::from_bundles(
            Locale::for_language_tag("en"),
            &test_dictionary(),
            test_languages(),
        );
        assert_eq!(translator.get("key1"), "Hello");
        assert_eq!(translator.get("key2"), "World");
        assert_eq!(translator.get("key3"), "Hello");
        assert_eq!(translator.get("key4"), "\"Hello the World!\"");
        assert_eq!(translator.get("key5"), "\"Hello the $[key0]!\"");
        assert_eq!(translator.get("key6"), "-\"Hello the World!\"-\"Hello the $[key0]!\"-$[key7]-");
        assert_eq!(translator.get_with_params("with_param", &["a.txt", "3"]), "File a.txt of 3");
        assert_eq!(translator.get("with_param"), "File {0} of {1}");
        assert_eq!(translator.get("shared"), "from dictionary");
        assert_eq!(translator.get("language_only"), "language_only");
        assert_eq!(translator.get("key1"), "Hello");
        assert_eq!(translator.get("missing"), "missing");
        assert!(translator.has_value("key1", false));
        assert!(translator.has_value("key1", true));
        assert!(!translator.has_value("language_only", false));
    }

    #[test]
    fn translator__languages_fallback_and_translation_service_trait() {
        let mut dictionary = Dictionary::default();
        dictionary.insert("only_dict", "dict");
        let translator = Translator::from_bundles(Locale::english(), &dictionary, test_languages());
        assert_eq!(translator.get("key1"), "Language name");
        assert_eq!(translator.get("shared"), "from languages");
        assert_eq!(translator.languages_bundle().get("key1"), Some("Language name"));
        assert_eq!(translator.dictionary_bundle().get("only_dict"), Some("dict"));
        assert_eq!(translator.available_languages().len(), 28);
        assert_eq!(<Translator as TranslationService>::available_languages(&translator).len(), 28);
        assert_eq!(translator.dictionary().get("only_dict"), Some("dict"));
        assert_eq!(translator.languages().get("key1"), Some("Language name"));
        assert_eq!(translator.locale().tag(), "en");
    }

    #[test]
    fn provider__new_and_with_preferences__matches_locale_and_writes_preference() {
        let provider =
            TranslationServiceProvider::new(&Locale::for_language_tag("de-AT")).expect("provider");
        assert_eq!(provider.locale().tag(), "de");
        assert_eq!(provider.translator().locale().tag(), "de");
        assert_eq!(provider.dictionary_bundle().len(), provider.translator().dictionary().len());
        assert_eq!(provider.languages_bundle().get("de"), Some("Deutsch"));
        assert_eq!(provider.available_languages().len(), 28);

        let dir = mc_testkit::TempDir::new("translator-provider").expect("tempdir");
        let preferences = Preferences::new(dir.path().join("preferences.xml")).expect("prefs");
        let provider = TranslationServiceProvider::with_preferences(
            &preferences,
            &Locale::for_language_tag("ru_RU"),
        )
        .expect("provider");
        assert_eq!(provider.locale().tag(), "ru");
        assert_eq!(preferences.get_string(MuPreference::Language), Some("ru".to_owned()));

        preferences.set_string(MuPreference::Language, "pt_BR");
        let provider =
            TranslationServiceProvider::with_preferences(&preferences, &Locale::english())
                .expect("provider");
        assert_eq!(provider.locale().tag(), "pt-BR");
        assert_eq!(preferences.get_string(MuPreference::Language), Some("pt-BR".to_owned()));

        preferences.set_string(MuPreference::Language, "zz");
        let provider =
            TranslationServiceProvider::with_preferences(&preferences, &Locale::english())
                .expect("provider");
        assert_eq!(provider.locale().tag(), "en");
        assert_eq!(preferences.get_string(MuPreference::Language), Some("en".to_owned()));
    }

    #[test]
    fn parse_dictionary_and_parse_resource__valid_and_invalid_input() {
        assert_eq!(parse_dictionary("a=1").expect("parse").get("a"), Some("1"));
        assert!(parse_dictionary("a=\\u00ZZ").is_err());
        assert_eq!(parse_resource("a=1", "f").expect("parse").get("a"), Some("1"));
        let error = parse_resource("a=\\u00ZZ", "bad.properties").expect_err("invalid");
        assert!(error.to_string().contains("bad.properties"));
    }
}
