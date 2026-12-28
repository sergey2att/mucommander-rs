//! ОС, версия ОС, архитектура и окружение (порт `commons-runtime`).
//!
//! В Java-оригинале `OsFamily` и `OsVersion` определялись через системные
//! свойства JVM (`os.name`/`os.version`), а `JavaVersion` — через
//! `java.version`. В Rust JVM нет: [`Os::current`] берёт семейство из
//! `std::env::consts::OS`, [`OsVersion::current`] — из платформенных вызовов
//! ОС, а вместо `JavaVersion` есть [`RuntimeInfo`] с версией ОС, архитектурой
//! и числом ядер.
//!
//! Разбор строк версий отделён от опроса ОС, поэтому тесты проверяют любые
//! платформы на подставленных строках, не завися от реальной ОС.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod os;
mod platform;
pub mod runtime;
pub mod version;

pub use os::Os;
pub use runtime::{Arch, RuntimeInfo};
pub use version::{OsVersion, Version};
