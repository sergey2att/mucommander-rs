//! Текст порта muCommander — порт `com.mucommander.text` (этап 8.9).
//!
//! Крейт переносит:
//!
//! - [`duration`] — [`format_duration`] и [`infinite_symbol`]
//!   (`DurationFormat`): локализованная длительность в миллисекундах;
//! - [`size`] — [`format_size`], [`format_size_with_symbols`],
//!   [`get_unit_string`], [`get_unit_bytes`] и [`NumberSymbols`]
//!   (`SizeFormat`): размеры в байтах/КБ/МБ/ГБ/ТБ с масками формата;
//! - [`date`] — [`CustomDateFormat`], [`date_format_string`],
//!   [`replace_date_separator`] и [`format_date_pattern`]: формат даты из
//!   настроек и форматирование момента времени (подмножество
//!   `SimpleDateFormat`).
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md` #78):
//!
//! - переводчик передаётся явно ([`Translator`] в параметрах), а не берётся из
//!   статического `Translator.get`;
//! - нет статического `SimpleDateFormat`/`CustomDateFormat.init`: состояние
//!   формата живёт в [`CustomDateFormat`], обновление по событиям настроек
//!   вызывающий делает через [`CustomDateFormat::configuration_changed`] или
//!   [`CustomDateFormat::update_from_preferences`];
//! - разделители дробной части и групп чисел ([`NumberSymbols`]) не зависят от
//!   системной локали JVM; по умолчанию — английские (`.` и `,`);
//! - `SimpleDateFormat` поддержан в объёме форматов даты/времени из
//!   muCommander (`y`, `M`, `d`, `H`, `h`, `m`, `s`, `S`, `a`) с кавычками
//!   `'...'`; остальные буквенные шаблоны остаются литералами;
//! - дата до 1582 года считается по пролептическому григорианскому
//!   календарю, а не по юлианскому календарю `GregorianCalendar` до реформы.
//!
//! [`Translator`]: mc_translator::Translator
//! [`duration`]: mod@duration
//! [`size`]: mod@size
//! [`date`]: mod@date
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod date;
pub mod duration;
pub mod size;

#[cfg(test)]
mod fixture_tests;

pub use date::{CustomDateFormat, date_format_string, format_date_pattern, replace_date_separator};
pub use duration::{format_duration, infinite_symbol};
pub use size::{
    BYTE_UNIT, DIGITS_FULL, DIGITS_MEDIUM, DIGITS_SHORT, GIGABYTE_UNIT, INCLUDE_SPACE,
    KILOBYTE_UNIT, MEGABYTE_UNIT, NumberSymbols, ROUND_TO_KB, TERABYTE_UNIT, UNIT_LONG, UNIT_NONE,
    UNIT_SHORT, UNIT_SPEED, format_size, format_size_with_symbols, get_unit_bytes, get_unit_string,
};
