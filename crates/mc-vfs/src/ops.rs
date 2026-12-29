//! Операции копирования и перемещения файлов с прогрессом, лимитом скорости,
//! проверкой целостности и сохранением метаданных (этап 4.6).
//!
//! Модуль переносит ядро `TransferFileJob.copyFile` Java-оригинала:
//!
//! - серверное копирование `copyRemotelyTo`, если провайдер его поддерживает;
//! - быстрый путь провайдера (`File::copy_file_fast` — для локальной ФС это
//!   [`mc_vfs_local::copy`] с `clonefile`/`copy_file_range`/fallback);
//! - потоковое копирование с буфером [`CopyOptions::effective_buffer_size`],
//!   лимитом пропускной способности [`mc_io::ThroughputLimitInputStream`] и
//!   дозаписью (resume) с пропуском уже скопитых байт;
//! - сохранение даты и прав с игнорированием ошибок (как в Java);
//! - необязательная проверка целостности по Adler32
//!   ([`CopyOptions::integrity_check`]).
//!
//! Отличия от Java-оригинала:
//!
//! - вместо статических счётчиков и `ProgressDialog` — трейт [`CopyMonitor`]:
//!   вызывающий код получает `(processed, total)` и может отменить операцию;
//! - отмена возвращает [`std::io::ErrorKind::Interrupted`], а не закрытие
//!   потока из другого потока;
//! - копирование большого файла быстрым путём не сообщает промежуточный
//!   прогресс (системный вызов неделим), только итоговый; при заданном лимите
//!   скорости или дозаписи быстрый путь не используется;
//! - рекурсивные копирование/перемещение и разрешение коллизий имён остаются
//!   за `mc-job` (этап 8.5), здесь — операции над одним файлом.

use std::io::{self, Read, Write};

use mc_io::{
    Adler32, FileTransferError, FileTransferException, ThroughputLimitInputStream,
    ThroughputLimiter,
};

use crate::error::FileError;
use crate::file::{FileHandle, FileOperation, calculate_checksum};
use crate::permissions::DEFAULT_FILE_PERMISSIONS;

/// Размер буфера потокового копирования по умолчанию — 128 `КиБ`.
pub const DEFAULT_COPY_BUFFER_SIZE: usize = 128 * 1024;

/// Минимальный размер буфера потокового копирования — 64 `КиБ`.
pub const MIN_COPY_BUFFER_SIZE: usize = 64 * 1024;

/// Максимальный размер буфера потокового копирования — 256 `КиБ`.
pub const MAX_COPY_BUFFER_SIZE: usize = 256 * 1024;

/// Стратегия выбора быстрого пути копирования.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CopyStrategy {
    /// Пробовать реф-линк, затем системное копирование, затем буферный поток
    /// (по фактическому результату вызова, а не по `cfg!`).
    #[default]
    Auto,
    /// Только реф-линк (`clonefile`/`FICLONE`); ошибка, если ФС его не
    /// поддерживает. При дозаписи или лимите скорости используется буферный
    /// поток, как и в [`CopyStrategy::Auto`].
    Reflink,
    /// Всегда буферный поток (64–256 `КиБ`) с прогрессом по чанкам.
    Buffered,
}

/// Метод, которым выполнено копирование или перемещение.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CopyMethod {
    /// Реф-линк (`clonefile` на macOS, `FICLONE` на Linux).
    Reflink,
    /// `copy_file_range(2)` (Linux).
    CopyFileRange,
    /// `CopyFileExW` (Windows).
    CopyFileEx,
    /// Буферное потоковое копирование.
    Buffered,
    /// Серверное копирование (`copyRemotelyTo`).
    Remote,
    /// Переименование (`renameTo`) при перемещении.
    Rename,
}

/// Параметры копирования файла.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct CopyOptions {
    /// Стратегия выбора быстрого пути (по умолчанию [`CopyStrategy::Auto`]).
    pub strategy: CopyStrategy,
    /// Дозапись в существующий приёмник с пропуском уже скопитых байт
    /// (resume, как `append` в `TransferFileJob`).
    pub append: bool,
    /// Желаемый размер буфера потокового копирования; приводится к
    /// диапазону 64–256 `КиБ` методом [`CopyOptions::effective_buffer_size`].
    pub buffer_size: usize,
    /// Лимит пропускной способности чтения в байтах в секунду (`None` — без
    /// лимита); при лимите быстрый путь не используется.
    pub throughput_limit: Option<u64>,
    /// Проверять совпадение контрольных сумм Adler32 источника и приёмника
    /// после копирования.
    pub integrity_check: bool,
    /// Сохранять дату модификации источника (ошибки игнорируются).
    pub preserve_date: bool,
    /// Сохранять права источника (ошибки игнорируются).
    pub preserve_permissions: bool,
}

impl Default for CopyOptions {
    fn default() -> Self {
        Self {
            strategy: CopyStrategy::Auto,
            append: false,
            buffer_size: DEFAULT_COPY_BUFFER_SIZE,
            throughput_limit: None,
            integrity_check: false,
            preserve_date: true,
            preserve_permissions: true,
        }
    }
}

impl CopyOptions {
    /// Фактический размер буфера: `buffer_size`, зажатый в
    /// `64..=256 КиБ`.
    #[must_use]
    pub fn effective_buffer_size(&self) -> usize {
        self.buffer_size.clamp(MIN_COPY_BUFFER_SIZE, MAX_COPY_BUFFER_SIZE)
    }
}

/// Итог копирования/перемещения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyStats {
    /// Число байт, записанных в приёмник в этом вызове (без пропущенных при
    /// дозаписи).
    pub bytes_written: u64,
    /// Число байт источника, пропущенных при дозаписи.
    pub bytes_skipped: u64,
    /// Использованный метод.
    pub method: CopyMethod,
}

/// Приёмник прогресса и отмены операции копирования.
pub trait CopyMonitor {
    /// Вызывается при изменении прогресса: `processed` байт обработано из
    /// `total` (если размер источника известен). В `processed` входят и
    /// пропущенные при дозаписи байты.
    fn on_progress(&mut self, processed: u64, total: Option<u64>);

    /// Запрошена ли отмена; проверяется до начала и между чанками.
    fn is_cancelled(&self) -> bool {
        false
    }

    /// Общий ограничитель пропускной способности (`ThroughputLimiter`).
    ///
    /// Если задан, потоковое копирование использует его вместо собственного
    /// ограничителя из [`CopyOptions::throughput_limit`] — это позволяет менять
    /// лимит и ставить передачу на паузу во время копирования. При наличии
    /// ограничителя быстрые пути не используются.
    fn throughput_limiter(&mut self) -> Option<ThroughputLimiter> {
        None
    }
}

/// Монитор-заглушка, ничего не делающий и не отменяющий операцию.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopMonitor;

impl CopyMonitor for NoopMonitor {
    fn on_progress(&mut self, _processed: u64, _total: Option<u64>) {}
}

/// Копирует один файл `source` в `dest` (`TransferFileJob.copyFile`).
///
/// Сначала проверяет совпадение канонических путей, затем пробует серверное
/// копирование, быстрый путь провайдера
/// ([`crate::file::File::copy_file_fast`]) и потоковый fallback. После
/// успешного копирования сохраняет дату/права (если включено) и при
/// необходимости сверяет контрольные суммы Adler32.
///
/// # Errors
///
/// [`FileError::Transfer`] с причинами `SOURCE_AND_DESTINATION_IDENTICAL`,
/// `OPENING_SOURCE`, `OPENING_DESTINATION`, `READING_SOURCE`,
/// `WRITING_DESTINATION`, `CLOSING_DESTINATION`, `READING_DESTINATION`,
/// `CHECKSUM_MISMATCH`; [`FileError::Io`] с `Interrupted` при отмене и
/// `InvalidInput` при дозаписи в файл больше источника; ошибки быстрого пути
/// провайдера.
pub fn copy_file(
    source: &FileHandle,
    dest: &FileHandle,
    options: &CopyOptions,
    monitor: &mut dyn CopyMonitor,
) -> Result<CopyStats, FileError> {
    if monitor.is_cancelled() {
        return Err(cancelled());
    }
    if source.equals_canonical(dest) {
        return Err(transfer_error(FileTransferError::SourceAndDestinationIdentical));
    }

    let stats = if source.is_file_operation_supported(FileOperation::CopyRemotely)
        && source.copy_remotely_to(dest).is_ok()
    {
        let written = u64::try_from(dest.size().max(0)).unwrap_or(0);
        monitor.on_progress(written, Some(written));
        CopyStats { bytes_written: written, bytes_skipped: 0, method: CopyMethod::Remote }
    } else if let Some(result) = source.copy_file_fast(dest, options, monitor) {
        result?
    } else {
        copy_stream_file(source, dest, options, monitor)?
    };

    preserve_metadata(source, dest, options);
    if options.integrity_check {
        verify_integrity(source, dest)?;
    }
    Ok(stats)
}

/// Перемещает один файл `source` в `dest`: сначала пробует
/// [`crate::file::File::rename_to`], при неудаче копирует и удаляет источник.
///
/// # Errors
///
/// Ошибки [`copy_file`] или [`FileError::Transfer`] с причиной
/// `DELETING_SOURCE`; [`FileError::Io`] с `Interrupted` при отмене.
pub fn move_file(
    source: &FileHandle,
    dest: &FileHandle,
    options: &CopyOptions,
    monitor: &mut dyn CopyMonitor,
) -> Result<CopyStats, FileError> {
    if monitor.is_cancelled() {
        return Err(cancelled());
    }
    if source.is_file_operation_supported(FileOperation::Rename) && source.rename_to(dest).is_ok() {
        return Ok(CopyStats { bytes_written: 0, bytes_skipped: 0, method: CopyMethod::Rename });
    }
    let stats = copy_file(source, dest, options, monitor)?;
    if monitor.is_cancelled() {
        return Err(cancelled());
    }
    source.delete().map_err(|_| transfer_error(FileTransferError::DeletingSource))?;
    Ok(stats)
}

fn copy_stream_file(
    source: &FileHandle,
    dest: &FileHandle,
    options: &CopyOptions,
    monitor: &mut dyn CopyMonitor,
) -> Result<CopyStats, FileError> {
    let source_size = source.size();
    let total = if source_size >= 0 { Some(u64::try_from(source_size).unwrap_or(0)) } else { None };
    let mut skip = 0_u64;
    if options.append {
        let dest_size = dest.size();
        if dest_size > 0 {
            skip = u64::try_from(dest_size).unwrap_or(0);
            if let Some(total) = total
                && skip > total
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "destination is larger than source",
                )
                .into());
            }
        }
    }

    let input = if skip > 0 { source.input_stream_at(skip) } else { source.input_stream() }
        .map_err(|_| transfer_error(FileTransferError::OpeningSource))?;
    let limiter = monitor.throughput_limiter();
    let mut input: Box<dyn Read + Send> = match limiter {
        Some(limiter) => Box::new(ThroughputLimitInputStream::with_limiter(input, limiter)),
        None => match options.throughput_limit {
            Some(limit) => Box::new(ThroughputLimitInputStream::with_limit(input, Some(limit))),
            None => input,
        },
    };
    let mut output =
        if options.append { dest.append_output_stream() } else { dest.output_stream() }
            .map_err(|_| transfer_error(FileTransferError::OpeningDestination))?;

    monitor.on_progress(skip, total);
    if monitor.is_cancelled() {
        return Err(cancelled());
    }
    let mut buffer = vec![0_u8; options.effective_buffer_size()];
    let mut written = 0_u64;
    loop {
        if monitor.is_cancelled() {
            return Err(cancelled());
        }
        let read = match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) => {
                return Err(FileError::Transfer(FileTransferException::with_source(
                    FileTransferError::ReadingSource,
                    written,
                    error,
                )));
            }
        };
        if let Err(error) = output.write_all(&buffer[..read]) {
            return Err(FileError::Transfer(FileTransferException::with_source(
                FileTransferError::WritingDestination,
                written,
                error,
            )));
        }
        let read = u64::try_from(read).unwrap_or(u64::MAX);
        written = written.saturating_add(read);
        monitor.on_progress(skip.saturating_add(written), total);
        if monitor.is_cancelled() {
            return Err(cancelled());
        }
    }
    output.flush().map_err(|_| transfer_error(FileTransferError::ClosingDestination))?;
    Ok(CopyStats { bytes_written: written, bytes_skipped: skip, method: CopyMethod::Buffered })
}

fn preserve_metadata(source: &FileHandle, dest: &FileHandle, options: &CopyOptions) {
    if options.preserve_date && dest.is_file_operation_supported(FileOperation::ChangeDate) {
        let _ = dest.change_date(source.date());
    }
    if options.preserve_permissions
        && dest.is_file_operation_supported(FileOperation::ChangePermission)
    {
        let _ = dest.import_permissions_with(source, &DEFAULT_FILE_PERMISSIONS);
    }
}

fn verify_integrity(source: &FileHandle, dest: &FileHandle) -> Result<(), FileError> {
    let source_checksum = file_checksum(source, FileTransferError::ReadingSource)?;
    let dest_checksum = file_checksum(dest, FileTransferError::ReadingDestination)?;
    if source_checksum != dest_checksum {
        return Err(transfer_error(FileTransferError::ChecksumMismatch));
    }
    Ok(())
}

fn file_checksum(file: &FileHandle, reason: FileTransferError) -> Result<String, FileError> {
    let mut input = file.input_stream().map_err(|_| transfer_error(reason))?;
    let mut digest = Adler32::new();
    calculate_checksum(&mut *input, &mut digest).map_err(|_| transfer_error(reason))
}

const fn transfer_error(reason: FileTransferError) -> FileError {
    FileError::Transfer(FileTransferException::new(reason))
}

fn cancelled() -> FileError {
    io::Error::new(io::ErrorKind::Interrupted, "copy cancelled").into()
}

#[cfg(test)]
#[allow(clippy::significant_drop_tightening, clippy::struct_excessive_bools)]
mod tests {
    use super::*;
    use crate::file_url::FileUrl;
    use crate::permissions::{
        FilePermissions, GroupedPermissionBits, PermissionAccess, PermissionBits, PermissionType,
    };
    use crate::scheme::SchemeRegistry;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex, PoisonError};

    #[derive(Debug, Clone)]
    struct Node {
        exists: bool,
        is_dir: bool,
        content: Vec<u8>,
        date: i64,
        permissions: i32,
        fail_open_input: bool,
        fail_open_output: bool,
        fail_open_append: bool,
        fail_read: bool,
        fail_write: bool,
        fail_flush: bool,
        fail_change_date: bool,
        fail_change_permission: bool,
        size: i64,
        fail_copy_fast: bool,
        fast_ok: bool,
        remote_ok: bool,
        rename_ok: bool,
        fail_delete: bool,
        supports: BTreeMap<FileOperation, bool>,
    }

    impl Default for Node {
        fn default() -> Self {
            Self {
                exists: true,
                is_dir: false,
                content: Vec::new(),
                date: 1_700_000_000_123,
                permissions: 0o640,
                fail_open_input: false,
                fail_open_output: false,
                fail_open_append: false,
                fail_read: false,
                fail_write: false,
                fail_flush: false,
                fail_change_date: false,
                fail_change_permission: false,
                size: 42,
                fail_copy_fast: false,
                fast_ok: false,
                remote_ok: false,
                rename_ok: false,
                fail_delete: false,
                supports: BTreeMap::new(),
            }
        }
    }

    #[derive(Debug, Default)]
    struct Fs {
        nodes: BTreeMap<String, Node>,
    }

    type FsRef = Arc<Mutex<Fs>>;

    fn new_fs() -> FsRef {
        Arc::new(Mutex::new(Fs::default()))
    }

    fn add_file(fs: &FsRef, path: &str, content: &[u8]) {
        fs.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .nodes
            .insert(path.to_owned(), Node { content: content.to_vec(), ..Node::default() });
    }

    fn update(fs: &FsRef, path: &str, change: impl FnOnce(&mut Node)) {
        let mut guard = fs.lock().unwrap_or_else(PoisonError::into_inner);
        let node = guard.nodes.entry(path.to_owned()).or_default();
        change(node);
    }

    fn parse_url(path: &str) -> FileUrl {
        FileUrl::parse(&format!("http://host{path}"), &SchemeRegistry::with_builtin_handlers(""))
            .expect("url")
    }

    #[derive(Debug)]
    struct TestPermissions {
        value: i32,
        mask: GroupedPermissionBits,
    }

    impl PermissionBits for TestPermissions {
        fn int_value(&self) -> i32 {
            self.value
        }

        fn bit_value(&self, access: PermissionAccess, permission: PermissionType) -> bool {
            (self.value & (permission.as_int() << (access.as_int() * 3))) != 0
        }
    }

    impl FilePermissions for TestPermissions {
        fn mask(&self) -> &dyn PermissionBits {
            &self.mask
        }
    }

    #[derive(Debug)]
    struct TestFile {
        url: FileUrl,
        fs: FsRef,
        permissions: TestPermissions,
        changeable: GroupedPermissionBits,
    }

    impl TestFile {
        fn node<T>(&self, f: impl FnOnce(&Node) -> T, default: T) -> T {
            let guard = self.fs.lock().unwrap_or_else(PoisonError::into_inner);
            guard.nodes.get(self.url.path()).map_or(default, f)
        }

        fn node_mut(&self) -> std::sync::MutexGuard<'_, Fs> {
            self.fs.lock().unwrap_or_else(PoisonError::into_inner)
        }
    }

    #[derive(Debug)]
    struct TestReader {
        content: Vec<u8>,
        position: usize,
        fail: bool,
    }

    impl Read for TestReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.fail {
                return Err(io::Error::other("read boom"));
            }
            if self.position >= self.content.len() || buf.is_empty() {
                return Ok(0);
            }
            let count = (self.content.len() - self.position).min(buf.len());
            buf[..count].copy_from_slice(&self.content[self.position..self.position + count]);
            self.position += count;
            Ok(count)
        }
    }

    impl mc_io::RandomAccess for TestReader {
        fn get_offset(&mut self) -> io::Result<u64> {
            Ok(u64::try_from(self.position).unwrap_or(0))
        }

        fn get_length(&mut self) -> io::Result<u64> {
            Ok(u64::try_from(self.content.len()).unwrap_or(0))
        }

        fn seek(&mut self, offset: u64) -> io::Result<()> {
            self.position = usize::try_from(offset).unwrap_or(usize::MAX).min(self.content.len());
            Ok(())
        }
    }

    #[derive(Debug)]
    struct TestWriter {
        fs: FsRef,
        path: String,
        fail_write: bool,
        fail_flush: bool,
    }

    impl Write for TestWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.fail_write {
                return Err(io::Error::other("write boom"));
            }
            let mut guard = self.fs.lock().unwrap_or_else(PoisonError::into_inner);
            let node = guard.nodes.entry(self.path.clone()).or_default();
            node.exists = true;
            node.content.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            if self.fail_flush { Err(io::Error::other("flush boom")) } else { Ok(()) }
        }
    }

    impl crate::file::File for TestFile {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }

        fn url(&self) -> &FileUrl {
            &self.url
        }

        fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
            Ok(handle_with_fs(&self.fs, url))
        }

        fn resolve_canonical(&self, location: &str) -> Result<FileHandle, FileError> {
            let url = FileUrl::parse(location, &SchemeRegistry::with_builtin_handlers(""))?;
            self.resolve_url(url)
        }

        fn is_file_operation_supported(&self, operation: FileOperation) -> bool {
            self.node(|node| node.supports.get(&operation).copied(), None)
                .unwrap_or(!matches!(operation, FileOperation::CopyRemotely))
        }

        fn copy_file_fast(
            &self,
            dest: &FileHandle,
            _options: &CopyOptions,
            monitor: &mut dyn CopyMonitor,
        ) -> Option<Result<CopyStats, FileError>> {
            let node = self.node(|node| Some(node.clone()), None)?;
            if node.fail_copy_fast {
                let _ = dest;
                monitor.on_progress(0, Some(0));
                return Some(Err(io::Error::other("fast path boom").into()));
            }
            if node.fast_ok {
                monitor.on_progress(3, Some(3));
                return Some(Ok(CopyStats {
                    bytes_written: 3,
                    bytes_skipped: 0,
                    method: CopyMethod::Buffered,
                }));
            }
            None
        }

        fn date(&self) -> i64 {
            self.node(|node| node.date, 0)
        }

        fn change_date(&self, last_modified_ms: i64) -> Result<(), FileError> {
            let mut guard = self.node_mut();
            let node = guard.nodes.entry(self.url.path().to_owned()).or_default();
            if node.fail_change_date {
                return Err(io::Error::other("change date boom").into());
            }
            node.date = last_modified_ms;
            Ok(())
        }

        fn size(&self) -> i64 {
            self.node(|node| node.size, -1)
        }

        fn parent(&self) -> Option<FileHandle> {
            None
        }

        fn set_parent(&self, _parent: Option<FileHandle>) {}

        fn exists(&self) -> bool {
            self.node(|node| node.exists, false)
        }

        fn owner(&self) -> Option<&str> {
            None
        }

        fn can_get_owner(&self) -> bool {
            false
        }

        fn group(&self) -> Option<&str> {
            None
        }

        fn can_get_group(&self) -> bool {
            false
        }

        fn permissions(&self) -> &dyn FilePermissions {
            &self.permissions
        }

        fn changeable_permissions(&self) -> &dyn PermissionBits {
            &self.changeable
        }

        fn change_permission(
            &self,
            access: PermissionAccess,
            permission: PermissionType,
            enabled: bool,
        ) -> Result<(), FileError> {
            let mut guard = self.node_mut();
            let node = guard.nodes.entry(self.url.path().to_owned()).or_default();
            if node.fail_change_permission {
                return Err(io::Error::other("change permission boom").into());
            }
            let bit = permission.as_int() << (access.as_int() * 3);
            if enabled {
                node.permissions |= bit;
            } else {
                node.permissions &= !bit;
            }
            Ok(())
        }

        fn is_directory(&self) -> bool {
            self.node(|node| node.is_dir, false)
        }

        fn is_archive(&self) -> bool {
            false
        }

        fn is_symlink(&self) -> bool {
            false
        }

        fn is_system(&self) -> bool {
            false
        }

        fn children(&self) -> Result<Vec<FileHandle>, FileError> {
            Ok(Vec::new())
        }

        fn mkdir(&self) -> Result<(), FileError> {
            Ok(())
        }

        fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
            let (exists, fail_open, fail_read, content) = self.node(
                |node| (node.exists, node.fail_open_input, node.fail_read, node.content.clone()),
                (false, false, false, Vec::new()),
            );
            if !exists || fail_open {
                return Err(io::Error::new(io::ErrorKind::NotFound, "no input").into());
            }
            Ok(Box::new(TestReader { content, position: 0, fail: fail_read }))
        }

        fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
            let mut guard = self.node_mut();
            let path = self.url.path().to_owned();
            let node = guard.nodes.entry(path.clone()).or_default();
            if node.fail_open_output {
                return Err(io::Error::other("open output boom").into());
            }
            node.exists = true;
            node.content.clear();
            Ok(Box::new(TestWriter {
                fs: Arc::clone(&self.fs),
                path,
                fail_write: node.fail_write,
                fail_flush: node.fail_flush,
            }))
        }

        fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
            let mut guard = self.node_mut();
            let path = self.url.path().to_owned();
            let node = guard.nodes.entry(path.clone()).or_default();
            if node.fail_open_append {
                return Err(io::Error::other("open append boom").into());
            }
            node.exists = true;
            Ok(Box::new(TestWriter {
                fs: Arc::clone(&self.fs),
                path,
                fail_write: node.fail_write,
                fail_flush: node.fail_flush,
            }))
        }

        fn random_access_input_stream(
            &self,
        ) -> Result<Box<dyn mc_io::RandomAccessRead + Send>, FileError> {
            let content = self.node(|node| node.content.clone(), Vec::new());
            Ok(Box::new(TestReader { content, position: 0, fail: false }))
        }

        fn random_access_output_stream(
            &self,
        ) -> Result<Box<dyn mc_io::RandomAccessWrite + Send>, FileError> {
            Err(FileError::UnsupportedOperation(FileOperation::RandomWriteFile))
        }

        fn delete(&self) -> Result<(), FileError> {
            let mut guard = self.node_mut();
            let path = self.url.path().to_owned();
            if guard.nodes.get(&path).is_some_and(|node| node.fail_delete) {
                return Err(io::Error::other("delete boom").into());
            }
            guard.nodes.remove(&path);
            Ok(())
        }

        fn rename_to(&self, dest: &FileHandle) -> Result<(), FileError> {
            let mut guard = self.node_mut();
            let source = self.url.path().to_owned();
            if !guard.nodes.get(&source).is_some_and(|node| node.rename_ok) {
                return Err(io::Error::other("rename refused").into());
            }
            let node = guard.nodes.remove(&source).unwrap_or_default();
            guard.nodes.insert(dest.url().path().to_owned(), node);
            Ok(())
        }

        fn copy_remotely_to(&self, dest: &FileHandle) -> Result<(), FileError> {
            let mut guard = self.node_mut();
            let source = self.url.path().to_owned();
            if !guard.nodes.get(&source).is_some_and(|node| node.remote_ok) {
                return Err(io::Error::other("remote refused").into());
            }
            let node = guard.nodes.get(&source).cloned().unwrap_or_default();
            guard.nodes.insert(dest.url().path().to_owned(), node);
            Ok(())
        }

        fn free_space(&self) -> Result<i64, FileError> {
            Ok(0)
        }

        fn total_space(&self) -> Result<i64, FileError> {
            Ok(0)
        }
    }

    fn handle_with_fs(fs: &FsRef, url: FileUrl) -> FileHandle {
        let permissions = fs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .nodes
            .get(url.path())
            .map_or(0o644, |node| node.permissions);
        FileHandle::new(Arc::new(TestFile {
            url,
            fs: Arc::clone(fs),
            permissions: TestPermissions {
                value: permissions,
                mask: GroupedPermissionBits::new(0o777),
            },
            changeable: GroupedPermissionBits::new(0o777),
        }))
    }

    fn handle(fs: &FsRef, path: &str) -> FileHandle {
        handle_with_fs(fs, parse_url(path))
    }

    #[derive(Debug, Default)]
    struct Recorder {
        events: Vec<(u64, Option<u64>)>,
        cancel_after: Option<usize>,
        cancelled: bool,
    }

    impl CopyMonitor for Recorder {
        fn on_progress(&mut self, processed: u64, total: Option<u64>) {
            self.events.push((processed, total));
            if let Some(limit) = self.cancel_after
                && self.events.len() >= limit
            {
                self.cancelled = true;
            }
        }

        fn is_cancelled(&self) -> bool {
            self.cancelled
        }
    }

    fn reason_of(error: &FileError) -> Option<FileTransferError> {
        match error {
            FileError::Transfer(transfer) => Some(transfer.reason()),
            _ => None,
        }
    }

    fn kind_of(error: &FileError) -> Option<io::ErrorKind> {
        match error {
            FileError::Io(io_error) => Some(io_error.kind()),
            _ => None,
        }
    }

    #[test]
    fn effective_buffer_size__below_default_above__clamps_to_range() {
        let mut options = CopyOptions::default();
        assert_eq!(options.effective_buffer_size(), DEFAULT_COPY_BUFFER_SIZE);
        options.buffer_size = 1;
        assert_eq!(options.effective_buffer_size(), MIN_COPY_BUFFER_SIZE);
        options.buffer_size = usize::MAX;
        assert_eq!(options.effective_buffer_size(), MAX_COPY_BUFFER_SIZE);
        options.buffer_size = 100_000;
        assert_eq!(options.effective_buffer_size(), 100_000);
    }

    #[test]
    fn copy_file__same_file__returns_identical_error() {
        let fs = new_fs();
        add_file(&fs, "/a", b"x");
        let source = handle(&fs, "/a");
        let mut monitor = NoopMonitor;
        let error = copy_file(&source, &source, &CopyOptions::default(), &mut monitor)
            .expect_err("identical");
        assert_eq!(reason_of(&error), Some(FileTransferError::SourceAndDestinationIdentical));
    }

    #[test]
    fn copy_file__generic_stream__copies_with_progress_and_preserves_metadata() {
        let fs = new_fs();
        add_file(&fs, "/src", b"hello world");
        update(&fs, "/src", |node| node.permissions = 0o640);
        let source = handle(&fs, "/src");
        let dest = handle(&fs, "/dst");
        let mut monitor = Recorder::default();
        let stats = copy_file(&source, &dest, &CopyOptions::default(), &mut monitor).expect("copy");
        assert_eq!(stats.method, CopyMethod::Buffered);
        assert_eq!(stats.bytes_written, 11);
        assert_eq!(stats.bytes_skipped, 0);
        assert_eq!(monitor.events.last().copied(), Some((11, Some(42))));
        assert_eq!(fs.lock().expect("fs").nodes["/dst"].content, b"hello world");
        assert_eq!(fs.lock().expect("fs").nodes["/dst"].date, 1_700_000_000_123);
        assert_eq!(fs.lock().expect("fs").nodes["/dst"].permissions, 0o640);
    }

    #[test]
    fn copy_file__fast_path_hook__propagates_error_and_success() {
        let fs = new_fs();
        add_file(&fs, "/src", b"x");
        update(&fs, "/src", |node| node.fail_copy_fast = true);
        let source = handle(&fs, "/src");
        let dest = handle(&fs, "/dst");
        let mut monitor = Recorder::default();
        let error = copy_file(&source, &dest, &CopyOptions::default(), &mut monitor)
            .expect_err("fast error");
        assert_eq!(kind_of(&error), Some(io::ErrorKind::Other));

        let fs2 = new_fs();
        add_file(&fs2, "/src", b"x");
        update(&fs2, "/src", |node| node.fast_ok = true);
        let source2 = handle(&fs2, "/src");
        let dest2 = handle(&fs2, "/dst");
        let stats = copy_file(
            &source2,
            &dest2,
            &CopyOptions {
                preserve_date: false,
                preserve_permissions: false,
                ..CopyOptions::default()
            },
            &mut monitor,
        )
        .expect("fast ok");
        assert_eq!(stats.bytes_written, 3);
        assert_eq!(monitor.events.last().copied(), Some((3, Some(3))));
    }

    #[test]
    fn copy_file__remote_supported__uses_remote_copy() {
        let fs = new_fs();
        add_file(&fs, "/src", b"payload");
        update(&fs, "/src", |node| {
            node.remote_ok = true;
            node.supports.insert(FileOperation::CopyRemotely, true);
        });
        let source = handle(&fs, "/src");
        let dest = handle(&fs, "/dst");
        let mut monitor = Recorder::default();
        let stats =
            copy_file(&source, &dest, &CopyOptions::default(), &mut monitor).expect("remote");
        assert_eq!(stats.method, CopyMethod::Remote);
        assert_eq!(stats.bytes_written, 42);
        assert_eq!(monitor.events.last().copied(), Some((42, Some(42))));
        assert_eq!(fs.lock().expect("fs").nodes["/dst"].content, b"payload");
    }

    #[test]
    fn copy_file__append__skips_existing_prefix_and_reports_progress() {
        let fs = new_fs();
        add_file(&fs, "/src", b"abcdefghij");
        add_file(&fs, "/dst", b"abcd");
        update(&fs, "/src", |node| node.size = 10);
        update(&fs, "/dst", |node| node.size = 4);
        let source = handle(&fs, "/src");
        let dest = handle(&fs, "/dst");
        let options = CopyOptions {
            append: true,
            preserve_date: false,
            preserve_permissions: false,
            ..CopyOptions::default()
        };
        let mut monitor = Recorder::default();
        update(&fs, "/dst", |node| node.date = 0);
        let stats = copy_file(&source, &dest, &options, &mut monitor).expect("append");
        assert_eq!(stats.bytes_skipped, 4);
        assert_eq!(stats.bytes_written, 6);
        assert_eq!(fs.lock().expect("fs").nodes["/dst"].content, b"abcdefghij");
        assert!(monitor.events.contains(&(4, Some(10))));
        assert!(monitor.events.contains(&(10, Some(10))));
        assert_eq!(fs.lock().expect("fs").nodes["/dst"].date, 0);
    }

    #[test]
    fn copy_file__append_destination_larger__returns_invalid_input() {
        let fs = new_fs();
        add_file(&fs, "/src", b"abc");
        add_file(&fs, "/dst", b"12345");
        update(&fs, "/src", |node| node.size = 3);
        update(&fs, "/dst", |node| node.size = 5);
        let source = handle(&fs, "/src");
        let dest = handle(&fs, "/dst");
        let options = CopyOptions { append: true, ..CopyOptions::default() };
        let mut monitor = NoopMonitor;
        let error = copy_file(&source, &dest, &options, &mut monitor).expect_err("larger");
        assert_eq!(kind_of(&error), Some(io::ErrorKind::InvalidInput));
    }

    #[test]
    fn copy_file__throughput_limit_and_unknown_size__copies_without_total() {
        let fs = new_fs();
        add_file(&fs, "/src", b"limited");
        update(&fs, "/src", |node| node.size = -1);
        let source = handle(&fs, "/src");
        let dest = handle(&fs, "/dst");
        let options = CopyOptions { throughput_limit: Some(1_000_000), ..CopyOptions::default() };
        let mut monitor = Recorder::default();
        let stats = copy_file(&source, &dest, &options, &mut monitor).expect("limited");
        assert_eq!(stats.bytes_written, 7);
        assert_eq!(monitor.events.last().copied(), Some((7, None)));
    }

    #[test]
    fn copy_file__metadata_errors_and_disable_flags__are_ignored() {
        let fs = new_fs();
        add_file(&fs, "/src", b"x");
        update(&fs, "/src", |node| node.permissions = 0o600);
        update(&fs, "/dst", |node| {
            node.fail_change_date = true;
            node.fail_change_permission = true;
        });
        let source = handle(&fs, "/src");
        let dest = handle(&fs, "/dst");
        let mut monitor = NoopMonitor;
        copy_file(&source, &dest, &CopyOptions::default(), &mut monitor).expect("ignored");
        assert_eq!(fs.lock().expect("fs").nodes["/dst"].content, b"x");

        let options = CopyOptions {
            preserve_date: false,
            preserve_permissions: false,
            ..CopyOptions::default()
        };
        update(&fs, "/dst", |node| {
            node.fail_change_date = false;
            node.fail_change_permission = false;
            node.date = 1;
            node.permissions = 0o600;
        });
        copy_file(&source, &dest, &options, &mut monitor).expect("no metadata");
        assert_eq!(fs.lock().expect("fs").nodes["/dst"].date, 1);
        assert_eq!(fs.lock().expect("fs").nodes["/dst"].permissions, 0o600);
    }

    #[test]
    fn copy_file__integrity_check__passes_and_detects_mismatch_and_read_errors() {
        let fs = new_fs();
        add_file(&fs, "/src", b"data");
        let source = handle(&fs, "/src");
        let dest = handle(&fs, "/dst");
        let options = CopyOptions { integrity_check: true, ..CopyOptions::default() };
        let mut monitor = NoopMonitor;
        copy_file(&source, &dest, &options, &mut monitor).expect("integrity ok");

        // Приёмник с другим содержимым: подменяем после копирования через
        // несовпадение размера при повторном копировании невозможно, поэтому
        // проверяем verify_integrity напрямую.
        update(&fs, "/dst", |node| node.content = b"other".to_vec());
        let error = verify_integrity(&source, &dest).expect_err("mismatch");
        assert_eq!(reason_of(&error), Some(FileTransferError::ChecksumMismatch));

        update(&fs, "/dst", |node| node.fail_open_input = true);
        let error = verify_integrity(&source, &dest).expect_err("dest read");
        assert_eq!(reason_of(&error), Some(FileTransferError::ReadingDestination));

        update(&fs, "/src", |node| node.fail_open_input = true);
        let error = verify_integrity(&source, &dest).expect_err("src read");
        assert_eq!(reason_of(&error), Some(FileTransferError::ReadingSource));

        update(&fs, "/src", |node| {
            node.fail_open_input = false;
            node.fail_read = true;
        });
        update(&fs, "/dst", |node| {
            node.fail_open_input = false;
            node.fail_read = false;
        });
        let error = verify_integrity(&source, &dest).expect_err("src checksum read");
        assert_eq!(reason_of(&error), Some(FileTransferError::ReadingSource));
    }

    #[test]
    fn copy_file__stream_errors__map_to_transfer_reasons() {
        let fs = new_fs();
        add_file(&fs, "/src", b"data");
        let source = handle(&fs, "/src");
        let dest = handle(&fs, "/dst");
        let mut monitor = NoopMonitor;

        update(&fs, "/src", |node| node.fail_open_input = true);
        let error =
            copy_file(&source, &dest, &CopyOptions::default(), &mut monitor).expect_err("open src");
        assert_eq!(reason_of(&error), Some(FileTransferError::OpeningSource));

        update(&fs, "/src", |node| node.fail_open_input = false);
        update(&fs, "/dst", |node| node.fail_open_output = true);
        let error =
            copy_file(&source, &dest, &CopyOptions::default(), &mut monitor).expect_err("open dst");
        assert_eq!(reason_of(&error), Some(FileTransferError::OpeningDestination));

        update(&fs, "/dst", |node| node.fail_open_output = false);
        update(&fs, "/src", |node| node.fail_read = true);
        let error =
            copy_file(&source, &dest, &CopyOptions::default(), &mut monitor).expect_err("read");
        assert_eq!(reason_of(&error), Some(FileTransferError::ReadingSource));

        update(&fs, "/src", |node| node.fail_read = false);
        update(&fs, "/dst", |node| node.fail_write = true);
        let error =
            copy_file(&source, &dest, &CopyOptions::default(), &mut monitor).expect_err("write");
        assert_eq!(reason_of(&error), Some(FileTransferError::WritingDestination));

        update(&fs, "/dst", |node| {
            node.fail_write = false;
            node.fail_flush = true;
        });
        let error =
            copy_file(&source, &dest, &CopyOptions::default(), &mut monitor).expect_err("flush");
        assert_eq!(reason_of(&error), Some(FileTransferError::ClosingDestination));
    }

    #[test]
    fn copy_file__cancellation__stops_before_midway_and_between_chunks() {
        let fs = new_fs();
        add_file(&fs, "/src", &vec![7_u8; 200_000]);
        let source = handle(&fs, "/src");
        let dest = handle(&fs, "/dst");
        let options = CopyOptions { buffer_size: MIN_COPY_BUFFER_SIZE, ..CopyOptions::default() };

        let mut cancelled = Recorder { cancelled: true, ..Recorder::default() };
        let error = copy_file(&source, &dest, &options, &mut cancelled).expect_err("pre cancelled");
        assert_eq!(kind_of(&error), Some(io::ErrorKind::Interrupted));

        let mut mid = Recorder { cancel_after: Some(2), ..Recorder::default() };
        let error = copy_file(&source, &dest, &options, &mut mid).expect_err("mid cancelled");
        assert_eq!(kind_of(&error), Some(io::ErrorKind::Interrupted));
        assert_eq!(fs.lock().expect("fs").nodes["/dst"].content.len(), MIN_COPY_BUFFER_SIZE);
    }

    #[test]
    fn move_file__rename_and_copy_fallback_and_delete_errors() {
        let fs = new_fs();
        add_file(&fs, "/src", b"data");
        update(&fs, "/src", |node| node.rename_ok = true);
        let source = handle(&fs, "/src");
        let dest = handle(&fs, "/dst");
        let mut monitor = NoopMonitor;
        let stats =
            move_file(&source, &dest, &CopyOptions::default(), &mut monitor).expect("rename");
        assert_eq!(stats.method, CopyMethod::Rename);
        assert_eq!(fs.lock().expect("fs").nodes["/dst"].content, b"data");
        assert!(!fs.lock().expect("fs").nodes.contains_key("/src"));

        let fs2 = new_fs();
        add_file(&fs2, "/src", b"data");
        let source2 = handle(&fs2, "/src");
        let dest2 = handle(&fs2, "/dst");
        let stats = move_file(&source2, &dest2, &CopyOptions::default(), &mut monitor)
            .expect("copy fallback");
        assert_eq!(stats.method, CopyMethod::Buffered);
        assert_eq!(fs2.lock().expect("fs").nodes["/dst"].content, b"data");
        assert!(!fs2.lock().expect("fs").nodes.contains_key("/src"));

        let fs3 = new_fs();
        add_file(&fs3, "/src", b"data");
        update(&fs3, "/src", |node| node.fail_delete = true);
        let error = move_file(
            &handle(&fs3, "/src"),
            &handle(&fs3, "/dst"),
            &CopyOptions::default(),
            &mut monitor,
        )
        .expect_err("delete");
        assert_eq!(reason_of(&error), Some(FileTransferError::DeletingSource));

        let fs4 = new_fs();
        add_file(&fs4, "/src", b"data");
        let mut cancelled = Recorder { cancelled: true, ..Recorder::default() };
        let error = move_file(
            &handle(&fs4, "/src"),
            &handle(&fs4, "/dst"),
            &CopyOptions::default(),
            &mut cancelled,
        )
        .expect_err("cancelled");
        assert_eq!(kind_of(&error), Some(io::ErrorKind::Interrupted));

        let fs5 = new_fs();
        add_file(&fs5, "/src", b"data");
        let source5 = handle(&fs5, "/src");
        let dest5 = handle(&fs5, "/dst");
        let mut cancel_on_progress = Recorder { cancel_after: Some(2), ..Recorder::default() };
        let error = move_file(&source5, &dest5, &CopyOptions::default(), &mut cancel_on_progress)
            .expect_err("cancelled before delete");
        assert_eq!(kind_of(&error), Some(io::ErrorKind::Interrupted));
        assert!(fs5.lock().expect("fs").nodes.contains_key("/src"));
    }

    #[test]
    fn test_file_mock__remaining_methods__are_covered() {
        let fs = new_fs();
        add_file(&fs, "/mock", b"x");
        let file = handle(&fs, "/mock");
        assert!(file.as_any().is::<TestFile>());
        let sibling = file.resolve_url(parse_url("/other")).expect("resolve");
        assert_eq!(sibling.name(), "other");
        let canonical = file.resolve_canonical("http://host/canonical").expect("canonical");
        assert_eq!(canonical.name(), "canonical");
        assert!(file.parent().is_none());
        file.set_parent(Some(sibling));
        assert!(file.owner().is_none());
        assert!(!file.can_get_owner());
        assert!(file.group().is_none());
        assert!(!file.can_get_group());
        assert!(!file.is_directory());
        assert!(!file.is_archive());
        assert!(!file.is_symlink());
        assert!(!file.is_system());
        assert_eq!(file.children().expect("children").len(), 0);
        file.mkdir().expect("mkdir");
        assert!(file.random_access_output_stream().is_err());
        assert_eq!(file.free_space().expect("free"), 0);
        assert_eq!(file.total_space().expect("total"), 0);
        assert!(file.exists());
        let reader = TestReader { content: b"abc".to_vec(), position: 0, fail: false };
        let mut reader = reader;
        assert_eq!(mc_io::RandomAccess::get_offset(&mut reader).expect("offset"), 0);
        assert_eq!(mc_io::RandomAccess::get_length(&mut reader).expect("length"), 3);
        let permissions = TestPermissions { value: 0o400, mask: GroupedPermissionBits::new(0o777) };
        assert!(permissions.bit_value(PermissionAccess::User, PermissionType::Read));
        assert!(!permissions.bit_value(PermissionAccess::Group, PermissionType::Read));
    }

    #[test]
    fn noop_monitor__default_methods__do_nothing() {
        let mut monitor = NoopMonitor;
        monitor.on_progress(1, Some(2));
        assert!(!monitor.is_cancelled());
    }

    #[test]
    fn copy_stats_and_options__defaults__match_contract() {
        let options = CopyOptions::default();
        assert_eq!(options.strategy, CopyStrategy::Auto);
        assert!(!options.append);
        assert_eq!(options.buffer_size, DEFAULT_COPY_BUFFER_SIZE);
        assert_eq!(options.throughput_limit, None);
        assert!(!options.integrity_check);
        assert!(options.preserve_date);
        assert!(options.preserve_permissions);
        let stats = CopyStats { bytes_written: 1, bytes_skipped: 2, method: CopyMethod::Buffered };
        assert_eq!(stats.bytes_written, 1);
    }
}
