//! Слежение за локальным каталогом (`LocalMonitoredFile` Java-оригинала).
//!
//! Если платформенный наблюдатель (`mc_sys_watch::DirWatcher`: `inotify` на
//! Linux, `kqueue` на macOS) доступен, `start_watch` регистрирует каталог и
//! `is_changed` опрашивает события; при `periodic_check == false` сначала (как в
//! Java) сравнивается дата модификации каталога — это дешевле на macOS. Если
//! наблюдение не поддерживается или не удалось, используется сравнение даты
//! (`ModificationDateBasedMonitoredFile`).
//!
//! Отличия от Java-оригинала:
//!
//! - вместо `java.nio.file.WatchService` — [`mc_sys_watch::DirWatcher`];
//! - ошибки наблюдателя не логируются и трактуются как «изменений нет» (как
//!   `catch (Exception) { return false; }` в Java);
//! - `stop_watch` освобождает дескриптор наблюдателя (в Java `watchKey.cancel()`
//!   + `watchService.close()`).

use std::path::PathBuf;

use mc_sys_watch::DirWatcher;
use mc_vfs::file::FileHandle;
use mc_vfs::monitor::FileMonitor;

/// Наблюдатель за локальным каталогом (аналог `LocalMonitoredFile`).
#[derive(Debug)]
pub struct LocalMonitoredFile {
    path: PathBuf,
    watcher: Option<DirWatcher>,
    original_modification_date: i64,
}

impl LocalMonitoredFile {
    /// Создаёт наблюдатель для пути `path`; слежение начинается в
    /// [`FileMonitor::start_watch`].
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self { path, watcher: None, original_modification_date: 0 }
    }

    fn modification_date_changed(&self, file: &FileHandle) -> bool {
        self.original_modification_date != file.date()
    }
}

impl FileMonitor for LocalMonitoredFile {
    fn is_changed(&mut self, file: &FileHandle, periodic_check: bool) -> bool {
        if self.watcher.is_none() {
            return self.modification_date_changed(file);
        }
        // Разовая проверка (не периодическая): дата каталога быстрее опроса
        // событий на macOS (как в Java-оригинале).
        if !periodic_check && self.modification_date_changed(file) {
            return true;
        }
        self.watcher.as_mut().is_some_and(|watcher| watcher.poll_change().unwrap_or(false))
    }

    fn start_watch(&mut self, file: &FileHandle) {
        if file.is_directory() {
            self.watcher = DirWatcher::watch(&self.path).ok();
        }
        self.original_modification_date = file.date();
    }

    fn stop_watch(&mut self) {
        self.watcher = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_file::LocalFile;
    use mc_testkit::TempDir;
    use std::fs;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    fn local_handle(path: &std::path::Path) -> FileHandle {
        FileHandle::new(Arc::new(
            LocalFile::from_absolute_location(&path.to_string_lossy()).expect("local file"),
        ))
    }

    fn poll_until(monitor: &mut LocalMonitoredFile, file: &FileHandle) -> bool {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if monitor.is_changed(file, true) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn start_watch__directory__registers_watcher_and_records_date() {
        let dir = TempDir::new("local-monitor-dir").expect("temp dir");
        let handle = local_handle(dir.path());
        let mut monitor = LocalMonitoredFile::new(dir.path().to_path_buf());
        monitor.start_watch(&handle);
        assert!(monitor.watcher.is_some());
        assert_eq!(monitor.original_modification_date, handle.date());
        assert!(!monitor.is_changed(&handle, false));
    }

    #[test]
    fn is_changed__directory_entry_created__returns_true() {
        let dir = TempDir::new("local-monitor-create").expect("temp dir");
        let handle = local_handle(dir.path());
        let mut monitor = LocalMonitoredFile::new(dir.path().to_path_buf());
        monitor.start_watch(&handle);
        fs::write(dir.path().join("new.txt"), b"x").expect("write");
        assert!(poll_until(&mut monitor, &handle));
        monitor.stop_watch();
        assert!(monitor.watcher.is_none());
    }

    #[test]
    fn is_changed__non_directory__falls_back_to_modification_date() {
        let dir = TempDir::new("local-monitor-file").expect("temp dir");
        let path = dir.path().join("file.txt");
        fs::write(&path, b"x").expect("write");
        let handle = local_handle(&path);
        let mut monitor = LocalMonitoredFile::new(path);
        monitor.start_watch(&handle);
        assert!(monitor.watcher.is_none());
        assert!(!monitor.is_changed(&handle, true));
        handle.change_date(handle.date() + 5_000).expect("change date");
        assert!(monitor.is_changed(&handle, true));
        assert!(monitor.is_changed(&handle, false));
    }

    #[test]
    fn is_changed__before_start_watch__compares_with_zero_date() {
        let dir = TempDir::new("local-monitor-before").expect("temp dir");
        let handle = local_handle(dir.path());
        let mut monitor = LocalMonitoredFile::new(dir.path().to_path_buf());
        assert!(monitor.is_changed(&handle, true));
    }

    #[test]
    fn start_watch__missing_directory_target__falls_back_without_watcher() {
        // Файл-хэндл указывает на несуществующий путь: is_directory() == false,
        // watcher не создаётся, дата 0 совпадает с исходной.
        let dir = TempDir::new("local-monitor-missing").expect("temp dir");
        let missing = dir.path().join("missing");
        let handle = local_handle(&missing);
        let mut monitor = LocalMonitoredFile::new(missing);
        monitor.start_watch(&handle);
        assert!(monitor.watcher.is_none());
        assert!(!monitor.is_changed(&handle, true));
    }

    #[test]
    fn stop_watch__after_start__drops_watcher() {
        let dir = TempDir::new("local-monitor-stop").expect("temp dir");
        let handle = local_handle(dir.path());
        let mut monitor = LocalMonitoredFile::new(dir.path().to_path_buf());
        monitor.start_watch(&handle);
        monitor.stop_watch();
        assert!(monitor.watcher.is_none());
        assert!(!monitor.is_changed(&handle, true));
    }
}
