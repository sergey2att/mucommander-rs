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
//! - рефлексии и `ConfigurationReaderFactory`/`WriterFactory` в модели нет
//!   (I/O добавится на этапе 2.2);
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
mod section;
mod value;

pub use config::{Configuration, EVENT_CHANNEL_CAPACITY};
pub use error::ConfError;
pub use event::ConfigurationEvent;
pub use section::ConfigurationSection;
pub use value::{ValueIterator, ValueList};
