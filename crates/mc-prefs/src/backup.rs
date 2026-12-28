//! Отказоустойчивая запись файлов (порт `BackupOutputStream` и
//! `BackupInputStream` из `com.mucommander.io.backup`).
//!
//! Запись идёт в файл `<target>~`; при успешном завершении
//! ([`BackupWriter::finish`]) он копируется поверх целевого файла и
//! удаляется. Если запись завершилась ошибкой (`Write`/`flush`), флаг
//! ошибки запрещает перезапись цели в [`BackupWriter::finish`] — целевой
//! файл остаётся нетронутым, а резервная копия сохраняется.
//!
//! При чтении [`open_reader`] выбирает `<target>~`, если он существует и
//! строго больше целевого файла (как `BackupInputStream`), иначе читает
//! цель.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Суффикс резервной копии (`BackupConstants.BACKUP_SUFFIX`).
pub const BACKUP_SUFFIX: char = '~';

/// Возвращает путь к резервной копии файла `target`: `<target>~`.
#[must_use]
pub fn backup_path(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_os_string();
    name.push(BACKUP_SUFFIX.to_string());
    PathBuf::from(name)
}

/// Открывает файл для чтения с учётом резервной копии.
///
/// Если файл `<path>~` существует, является обычным файлом и его размер
/// строго больше размера `path` (отсутствующий `path` считается размером 0),
/// открывается резервная копия. Иначе открывается `path`.
///
/// # Errors
///
/// Ошибка ввода-вывода, если выбранный файл не открылся.
pub fn open_reader(path: &Path) -> io::Result<File> {
    let backup = backup_path(path);
    if let Ok(metadata) = fs::metadata(&backup)
        && metadata.is_file()
    {
        let target_size = fs::metadata(path).map_or(0, |meta| meta.len());
        if target_size < metadata.len() {
            return File::open(&backup);
        }
    }
    File::open(path)
}

/// Поток записи с резервной копией (порт `BackupOutputStream`).
///
/// Создаётся через [`BackupWriter::create`] — открывает `<target>~` на
/// запись. После записи обязательно вызывается [`BackupWriter::finish`] или
/// [`BackupWriter::finish_with_backup`].
pub struct BackupWriter {
    out: Box<dyn Write>,
    target: PathBuf,
    backup: PathBuf,
    error: bool,
}

impl BackupWriter {
    /// Открывает резервный файл `<target>~` для записи (усекая его).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода при создании резервного файла.
    pub fn create(target: &Path) -> io::Result<Self> {
        let backup = backup_path(target);
        let file = File::create(&backup)?;
        Ok(Self { out: Box::new(file), target: target.to_path_buf(), backup, error: false })
    }

    #[cfg(test)]
    fn with_writer(target: &Path, out: Box<dyn Write>) -> Self {
        let backup = backup_path(target);
        Self { out, target: target.to_path_buf(), backup, error: false }
    }

    /// Закрывает поток и, если ошибок записи не было, переносит резервную
    /// копию поверх целевого файла (порт `close()`).
    ///
    /// # Errors
    ///
    /// Ошибка сброса/закрытия потока или копирования резервной копии.
    pub fn finish(self) -> io::Result<()> {
        let backup = !self.error;
        self.finish_with_backup(backup)
    }

    /// Закрывает поток; при `backup == true` и отсутствии ошибок записи
    /// перезаписывает целевой файл резервной копией (порт `close(boolean)`).
    ///
    /// # Errors
    ///
    /// Ошибка сброса потока или копирования резервной копии.
    pub fn finish_with_backup(self, backup: bool) -> io::Result<()> {
        let Self { mut out, target, backup: backup_file, error } = self;
        let flushed = out.flush();
        drop(out);
        flushed?;
        if backup && !error {
            propagate(&target, &backup_file)?;
        }
        Ok(())
    }
}

impl Write for BackupWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.out.write(buf) {
            Ok(written) => Ok(written),
            Err(error) => {
                self.error = true;
                Err(error)
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.out.flush() {
            Ok(()) => Ok(()),
            Err(error) => {
                self.error = true;
                Err(error)
            }
        }
    }
}

/// Переносит резервную копию поверх целевого файла и удаляет её.
///
/// Порядок как в Java `BackupOutputStream.backup`: удалить цель (если есть),
/// скопировать резервную копию, удалить резервную копию. Если копирование
/// прервётся, резервная копия остаётся на диске.
fn propagate(target: &Path, backup: &Path) -> io::Result<()> {
    match fs::remove_file(target) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fs::copy(backup, target)?;
    fs::remove_file(backup)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;
    use std::io::{ErrorKind, Read};

    struct FailingWriter {
        fail_write: bool,
        fail_flush: bool,
    }

    impl Write for FailingWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.fail_write { Err(io::Error::other("write failed")) } else { Ok(buf.len()) }
        }

        fn flush(&mut self) -> io::Result<()> {
            if self.fail_flush { Err(io::Error::other("flush failed")) } else { Ok(()) }
        }
    }

    fn read_all(path: &Path) -> Option<Vec<u8>> {
        if !path.exists() {
            return None;
        }
        let mut data = Vec::new();
        File::open(path).expect("open").read_to_end(&mut data).expect("read");
        Some(data)
    }

    #[test]
    fn backup_path__regular_file__appends_tilde() {
        assert_eq!(
            backup_path(Path::new("/a/b/preferences.xml")),
            PathBuf::from("/a/b/preferences.xml~")
        );
        assert_eq!(BACKUP_SUFFIX, '~');
    }

    #[test]
    fn create_and_finish__new_file__writes_target_and_removes_backup() {
        let dir = TempDir::new("backup-new").expect("temp");
        let target = dir.path().join("preferences.xml");
        let mut writer = BackupWriter::create(&target).expect("create");
        writer.write_all(b"alpha").expect("write");
        assert_eq!(read_all(&backup_path(&target)).as_deref(), Some(&b"alpha"[..]));
        assert_eq!(read_all(&target), None);
        writer.finish().expect("finish");
        assert_eq!(read_all(&target).as_deref(), Some(&b"alpha"[..]));
        assert_eq!(read_all(&backup_path(&target)), None);
    }

    #[test]
    fn create_and_finish__existing_target__replaces_content() {
        let dir = TempDir::new("backup-replace").expect("temp");
        let target = dir.path().join("preferences.xml");
        fs::write(&target, b"old-long-content").expect("seed");
        let mut writer = BackupWriter::create(&target).expect("create");
        writer.write_all(b"new").expect("write");
        writer.finish().expect("finish");
        assert_eq!(read_all(&target).as_deref(), Some(&b"new"[..]));
        assert_eq!(read_all(&backup_path(&target)), None);
    }

    #[test]
    fn finish_with_backup__false__keeps_target_and_backup() {
        let dir = TempDir::new("backup-abort").expect("temp");
        let target = dir.path().join("preferences.xml");
        fs::write(&target, b"old").expect("seed");
        let mut writer = BackupWriter::create(&target).expect("create");
        writer.write_all(b"draft").expect("write");
        writer.finish_with_backup(false).expect("finish");
        assert_eq!(read_all(&target).as_deref(), Some(&b"old"[..]));
        assert_eq!(read_all(&backup_path(&target)).as_deref(), Some(&b"draft"[..]));
    }

    #[test]
    fn write_error__marks_error_and_finish_keeps_target() {
        let dir = TempDir::new("backup-write-err").expect("temp");
        let target = dir.path().join("preferences.xml");
        fs::write(&target, b"old").expect("seed");
        let mut writer = BackupWriter::with_writer(
            &target,
            Box::new(FailingWriter { fail_write: true, fail_flush: false }),
        );
        let error = writer.write(b"x").expect_err("write must fail");
        assert_eq!(error.to_string(), "write failed");
        writer.finish().expect("finish ignores backup after error");
        assert_eq!(read_all(&target).as_deref(), Some(&b"old"[..]));
        assert_eq!(read_all(&backup_path(&target)), None);
    }

    #[test]
    fn flush_error__marks_error_and_finish_keeps_target() {
        let dir = TempDir::new("backup-flush-err").expect("temp");
        let target = dir.path().join("preferences.xml");
        fs::write(&target, b"old").expect("seed");
        let mut writer = BackupWriter::with_writer(
            &target,
            Box::new(FailingWriter { fail_write: false, fail_flush: true }),
        );
        let error = writer.flush().expect_err("flush must fail");
        assert_eq!(error.to_string(), "flush failed");
        assert!(writer.error);
        drop(writer);
        assert_eq!(read_all(&target).as_deref(), Some(&b"old"[..]));
    }

    #[test]
    fn finish_with_backup__target_is_directory__propagates_error_and_keeps_backup() {
        let dir = TempDir::new("backup-dir-target").expect("temp");
        let target = dir.path().join("preferences.xml");
        fs::create_dir(&target).expect("target dir");
        let mut writer = BackupWriter::create(&target).expect("create");
        writer.write_all(b"data").expect("write");
        let result = writer.finish();
        assert!(result.is_err(), "cannot replace directory");
        assert_eq!(read_all(&backup_path(&target)).as_deref(), Some(&b"data"[..]));
    }

    #[test]
    fn create__missing_parent__returns_io_error() {
        let dir = TempDir::new("backup-no-parent").expect("temp");
        let target = dir.path().join("missing/preferences.xml");
        let Err(error) = BackupWriter::create(&target) else {
            panic!("create must fail");
        };
        assert_eq!(error.kind(), ErrorKind::NotFound);
    }

    #[test]
    fn open_reader__target_only__reads_target() {
        let dir = TempDir::new("reader-target").expect("temp");
        let target = dir.path().join("preferences.xml");
        fs::write(&target, b"target").expect("seed");
        let mut data = Vec::new();
        open_reader(&target).expect("open").read_to_end(&mut data).expect("read");
        assert_eq!(data, b"target");
    }

    #[test]
    fn open_reader__larger_backup__reads_backup() {
        let dir = TempDir::new("reader-backup").expect("temp");
        let target = dir.path().join("preferences.xml");
        fs::write(&target, b"short").expect("seed target");
        fs::write(backup_path(&target), b"much longer backup").expect("seed backup");
        let mut data = Vec::new();
        open_reader(&target).expect("open").read_to_end(&mut data).expect("read");
        assert_eq!(data, b"much longer backup");
    }

    #[test]
    fn open_reader__equal_or_smaller_backup__reads_target() {
        let dir = TempDir::new("reader-target-wins").expect("temp");
        let target = dir.path().join("preferences.xml");
        fs::write(&target, b"aaaa").expect("seed target");
        fs::write(backup_path(&target), b"bbbb").expect("seed equal backup");
        let mut data = Vec::new();
        open_reader(&target).expect("open").read_to_end(&mut data).expect("read");
        assert_eq!(data, b"aaaa");
        fs::write(backup_path(&target), b"b").expect("seed smaller backup");
        data.clear();
        open_reader(&target).expect("open").read_to_end(&mut data).expect("read");
        assert_eq!(data, b"aaaa");
    }

    #[test]
    fn open_reader__missing_target_with_backup__reads_backup() {
        let dir = TempDir::new("reader-missing-target").expect("temp");
        let target = dir.path().join("preferences.xml");
        fs::write(backup_path(&target), b"rescue").expect("seed backup");
        let mut data = Vec::new();
        open_reader(&target).expect("open").read_to_end(&mut data).expect("read");
        assert_eq!(data, b"rescue");
    }

    #[test]
    fn open_reader__backup_is_directory__reads_target() {
        let dir = TempDir::new("reader-dir-backup").expect("temp");
        let target = dir.path().join("preferences.xml");
        fs::write(&target, b"target").expect("seed target");
        fs::create_dir(backup_path(&target)).expect("backup dir");
        let mut data = Vec::new();
        open_reader(&target).expect("open").read_to_end(&mut data).expect("read");
        assert_eq!(data, b"target");
    }

    #[test]
    fn open_reader__missing_both__returns_not_found() {
        let dir = TempDir::new("reader-missing").expect("temp");
        let target = dir.path().join("preferences.xml");
        let error = open_reader(&target).expect_err("must fail");
        assert_eq!(error.kind(), ErrorKind::NotFound);
    }
}
