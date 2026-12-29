//! Локализация порта muCommander — порт `mucommander-translator` (этап 8.3).
//!
//! Крейт переносит:
//!
//! - [`locale`] — [`Locale`]: разбор и канонизация языковых тегов
//!   (`LocaleUtils.forLanguageTag` / `Locale.forLanguageTag`);
//! - [`message`] — [`format_message`]: подмножество `java.text.MessageFormat`
//!   (позиционные аргументы `{n}` и экранирование `''`), используемое
//!   словарями;
//! - [`dictionary`] — [`Dictionary`]: разбор `.properties` без разбиения
//!   ключей по точкам (`mc_conf::parse_properties`) и раскрытие переменных
//!   `$[key]` (`ResolveVariableResourceBundle`);
//! - [`service`] — [`Translator`], [`TranslationService`] и
//!   [`TranslationServiceProvider`]: 28 встроенных словарей
//!   `dictionary_*.properties` + `languages.properties` (копия ресурсов
//!   Java-оригинала, встроена через `include_str!`), выбор локали
//!   (настройка `language` → системная → `en`), `get`/`has_value`.
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md`):
//!
//! - нет глобального статического `Translator.init`: [`Translator`] и
//!   [`TranslationServiceProvider`] создаются явно; настройки передаются
//!   аргументом [`TranslationServiceProvider::with_preferences`];
//! - системная локаль не читается из JVM: `system_locale` передаёт
//!   вызывающий код (`Locale::default()` даёт fallback на `en`);
//! - сообщения об ошибках встроенных ресурсов типизированы
//!   ([`TranslatorError`]), `unwrap`/паники отсутствуют;
//! - цикл переменных `$[a]`/`$[b]` оставляет литерал вместо `StackOverflowError`.
//!
//! [`locale`]: mod@locale
//! [`message`]: mod@message
//! [`dictionary`]: mod@dictionary
//! [`service`]: mod@service
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod dictionary;
pub mod error;
pub mod locale;
pub mod message;
pub mod service;

#[cfg(test)]
mod fixture_tests;

pub use dictionary::Dictionary;
pub use error::TranslatorError;
pub use locale::Locale;
pub use message::format_message;
pub use service::{
    LANGUAGE_TAGS, TranslationService, TranslationServiceProvider, Translator, available_languages,
    parse_dictionary,
};
