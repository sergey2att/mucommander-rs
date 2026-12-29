//! Конфигурация muCommander: модель дерева значений, типизированный доступ и события.
//!
//! Порт модели `commons-conf`: [`Configuration`] хранит переменные в дереве секций
//! ([`ConfigurationSection`]), имена переменных разделяются точками
//! (`startup_folder.right.last_folder`). Значения хранятся строками, как в
//! Java-оригинале, — это сохраняет круговую совместимость файлов настроек;
//! списки ([`ValueList`]) — это представление строки, разбитой разделителями,
//! а типизированные методы разбирают примитивы (`i32`, `i64`, `f32`, `f64`,
//! `bool`).
//!
//! Отличия от Java-версии:
//!
//! - рефлексии и `ConfigurationReaderFactory`/`WriterFactory` нет: формат
//!   передаётся явно в [`Configuration::read_with`] / [`Configuration::write_with`],
//!   по умолчанию используется XML;
//! - вместо `ConfigurationListener` с синхронными callback-ами —
//!   [`Configuration::subscribe`], возвращающий [`std::sync::mpsc::Receiver`]
//!   ограниченного канала событий [`ConfigurationEvent`];
//! - событие не хранит ссылку на конфигурацию (в Rust это потребовало бы
//!   циклических ссылок); подписчик знает, на какую конфигурацию он подписан;
//! - порядок обхода секций и переменных — лексикографический (`BTreeMap`),
//!   а не произвольный порядок `HashMap`, чтобы вывод писателей был
//!   детерминированным.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

mod config;
mod error;
mod event;
mod io;
mod properties;
mod section;
mod value;
mod xml;

pub use config::{Configuration, EVENT_CHANNEL_CAPACITY};
pub use error::ConfError;
pub use event::ConfigurationEvent;
pub use io::{
    ConfIoError, ConfigurationBuilder, ConfigurationReader, ConfigurationSource,
    DEFAULT_ROOT_ELEMENT, DefaultConfigurationBuilder, FileConfigurationSource,
};
pub use properties::{PropertiesReader, PropertiesWriter, parse_properties};
pub use section::ConfigurationSection;
pub use value::{ValueIterator, ValueList};
pub use xml::{XmlConfigurationReader, XmlConfigurationWriter};
