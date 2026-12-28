//! Мониторинг изменений файла (`MonitoredFile` и
//! `ModificationDateBasedMonitoredFile` Java-оригинала).
//!
//! В Java `MonitoredFile` — абстрактный подкласс `ProxyFile` с методами
//! `startWatch`/`isChanged`/`stopWatch`, а `ModificationDateBasedMonitoredFile`
//! сравнивает дату модификации. В Rust нет наследования, поэтому стратегия
//! слежения вынесена в трейт [`FileMonitor`]: её возвращает
//! [`File::monitor`](crate::file::File::monitor) (по умолчанию —
//! [`ModificationDateMonitor`], локальная ФС подменяет её платформенным
//! наблюдением за каталогом), а [`FileHandle::to_monitored_file`] собирает
//! [`MonitoredFile`] поверх конкретного файла.
//!
//! Отличия от Java-оригинала:
//!
//! - [`MonitoredFile`] не реализует [`File`]: Java-наследование `ProxyFile`
//!   заменено хранением [`FileHandle`] (доступен через
//!   [`MonitoredFile::proxied`]); для операций с файлом используется сам
//!   хендл;
//! - [`FileHandle::to_monitored_file`] разворачивает цепочку `ProxyFile`/
//!   `CachedFile` (в Java `ProxyFile.toMonitoredFile` делегирует проксируемому
//!   файлу), чтобы проверка даты не читала закэшированное значение;
//! - ошибки платформенного наблюдателя не логируются и трактуются как «нет
//!   изменений» (в Java — `LOGGER.warn` + `false`).

use std::fmt;

use crate::file::FileHandle;

/// Стратегия слежения за изменениями файла (`MonitoredFile` Java-оригинала).
///
/// Объект живёт столько же, сколько [`MonitoredFile`], и хранит состояние
/// между вызовами `start_watch`/`is_changed`.
pub trait FileMonitor: Send + fmt::Debug {
    /// Изменилось ли содержимое файла с прошлого `true` или с `start_watch`
    /// (`isChanged(boolean)`).
    ///
    /// `periodic_check == false` — разовая проверка по требованию (в
    /// Java-реализации сначала сравнивается дата модификации), `true` —
    /// периодический опрос.
    fn is_changed(&mut self, file: &FileHandle, periodic_check: bool) -> bool;

    /// Начинает слежение (`startWatch`).
    fn start_watch(&mut self, file: &FileHandle);

    /// Останавливает слежение (`stopWatch`); по умолчанию ничего не делает.
    fn stop_watch(&mut self) {}
}

/// Слежение по дате модификации (`ModificationDateBasedMonitoredFile`).
///
/// Хранит исходную дату файла на момент [`FileMonitor::start_watch`]; дата `0`
/// (файл пропал) считается изменением, как в Java-оригинале.
#[derive(Debug, Default, Clone, Copy)]
pub struct ModificationDateMonitor {
    original_modification_date: i64,
}

impl ModificationDateMonitor {
    /// Создаёт наблюдатель с исходной датой `0` (как поле Java по умолчанию).
    #[must_use]
    pub const fn new() -> Self {
        Self { original_modification_date: 0 }
    }

    /// Исходная дата модификации, запомненная в `start_watch` (миллисекунды).
    #[must_use]
    pub const fn original_modification_date(&self) -> i64 {
        self.original_modification_date
    }
}

impl FileMonitor for ModificationDateMonitor {
    fn is_changed(&mut self, file: &FileHandle, _periodic_check: bool) -> bool {
        self.original_modification_date != file.date()
    }

    fn start_watch(&mut self, file: &FileHandle) {
        self.original_modification_date = file.date();
    }
}

/// Отслеживаемый файл (`MonitoredFile` Java-оригинала).
///
/// Обёртка над [`FileHandle`] со стратегией [`FileMonitor`]; методы
/// `start_watch`/`is_changed`/`stop_watch` сохраняют имена Java-оригинала.
#[derive(Debug)]
pub struct MonitoredFile {
    file: FileHandle,
    monitor: Box<dyn FileMonitor>,
}

impl MonitoredFile {
    /// Создаёт мониторинг файла `file` со стратегией `monitor`.
    #[must_use]
    pub fn new(file: FileHandle, monitor: Box<dyn FileMonitor>) -> Self {
        Self { file, monitor }
    }

    /// Проксируемый файл (`ProxyFile.getProxiedFile`).
    #[must_use]
    pub const fn proxied(&self) -> &FileHandle {
        &self.file
    }

    /// Изменилось ли содержимое файла (`isChanged(boolean)`).
    pub fn is_changed(&mut self, periodic_check: bool) -> bool {
        self.monitor.is_changed(&self.file, periodic_check)
    }

    /// Начинает слежение (`startWatch`).
    pub fn start_watch(&mut self) {
        self.monitor.start_watch(&self.file);
    }

    /// Останавливает слежение (`stopWatch`).
    pub fn stop_watch(&mut self) {
        self.monitor.stop_watch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::DummyFile;
    use crate::file_url::FileUrl;
    use crate::proxy::{CachedFile, ProxyFile};
    use crate::scheme::SchemeRegistry;
    use crate::test_support::CountingFile;
    use std::sync::Arc;

    fn registry() -> SchemeRegistry {
        SchemeRegistry::with_builtin_handlers("/home/fixture")
    }

    fn handle(
        registry: &SchemeRegistry,
        location: &str,
        date: i64,
    ) -> (FileHandle, Arc<CountingFile>) {
        let url = FileUrl::parse(location, registry).expect("parse url");
        let file = Arc::new(CountingFile::new(url, true));
        file.set_date(date);
        (FileHandle::new(file.clone()), file)
    }

    #[test]
    fn modification_date_monitor__new__starts_with_zero() {
        let monitor = ModificationDateMonitor::new();
        assert_eq!(monitor.original_modification_date(), 0);
        assert_eq!(ModificationDateMonitor::default().original_modification_date(), 0);
    }

    #[test]
    fn modification_date_monitor__start_watch_and_is_changed__tracks_date() {
        let registry = registry();
        let (file, source) = handle(&registry, "file:///tmp/a", 100);
        let mut monitor = ModificationDateMonitor::new();
        assert!(monitor.is_changed(&file, true), "date 100 differs from initial 0");
        monitor.start_watch(&file);
        assert_eq!(monitor.original_modification_date(), 100);
        assert!(!monitor.is_changed(&file, false));
        source.set_date(0);
        assert!(monitor.is_changed(&file, true), "disappearing file yields date 0");
        source.set_date(101);
        assert!(monitor.is_changed(&file, false));
        monitor.stop_watch();
    }

    #[test]
    fn monitored_file__default_monitor__delegates_and_detects_changes() {
        let registry = registry();
        let (file, source) = handle(&registry, "file:///tmp/a", 10);
        let mut monitored = file.to_monitored_file();
        assert_eq!(monitored.proxied().url(), file.url());
        assert!(monitored.is_changed(false));
        monitored.start_watch();
        assert!(!monitored.is_changed(true));
        source.set_date(11);
        assert!(monitored.is_changed(true));
        monitored.stop_watch();
    }

    #[test]
    fn monitored_file__proxy_and_cached_chain__unwraps_to_underlying_file() {
        let registry = registry();
        let (file, source) = handle(&registry, "file:///tmp/a", 5);
        let cached = FileHandle::new(Arc::new(CachedFile::new(file.clone(), false)));
        let proxied = FileHandle::new(Arc::new(ProxyFile::new(cached)));
        let mut monitored = proxied.to_monitored_file();
        assert_eq!(monitored.proxied().url(), file.url());
        monitored.start_watch();
        assert!(!monitored.is_changed(false));
        source.set_date(6);
        assert!(monitored.is_changed(false));
        monitored.stop_watch();
    }

    #[test]
    fn monitored_file__custom_monitor__receives_file_handle() {
        #[derive(Debug, Default)]
        struct RecordingMonitor {
            started: usize,
            checks: Vec<bool>,
            stopped: usize,
        }

        impl FileMonitor for RecordingMonitor {
            fn is_changed(&mut self, _file: &FileHandle, periodic_check: bool) -> bool {
                self.checks.push(periodic_check);
                periodic_check
            }

            fn start_watch(&mut self, _file: &FileHandle) {
                self.started += 1;
            }

            fn stop_watch(&mut self) {
                self.stopped += 1;
            }
        }

        let registry = registry();
        let (file, _source) = handle(&registry, "file:///tmp/a", 0);
        let mut monitored = MonitoredFile::new(file, Box::new(RecordingMonitor::default()));
        assert!(!monitored.is_changed(false));
        assert!(monitored.is_changed(true));
        monitored.start_watch();
        monitored.stop_watch();
        assert_eq!(monitored.proxied().url().path(), "/tmp/a");
    }

    #[test]
    fn monitored_file__dummy_file_default_monitor__uses_zero_date() {
        let registry = registry();
        let url = FileUrl::parse("file:///tmp/dummy", &registry).expect("parse");
        let dummy = FileHandle::new(Arc::new(DummyFile::new(url)));
        let mut monitored = dummy.to_monitored_file();
        monitored.start_watch();
        assert!(!monitored.is_changed(false));
    }

    #[test]
    fn monitored_file__debug__contains_fields() {
        let registry = registry();
        let (file, _source) = handle(&registry, "file:///tmp/a", 0);
        let monitored = file.to_monitored_file();
        assert!(format!("{monitored:?}").contains("MonitoredFile"));
    }

    #[test]
    fn file_trait__monitor_default__is_modification_date_monitor() {
        let registry = registry();
        let (file, _source) = handle(&registry, "file:///tmp/a", 7);
        let mut monitor = file.monitor();
        monitor.start_watch(&file);
        assert!(!monitor.is_changed(&file, false));
    }
}
