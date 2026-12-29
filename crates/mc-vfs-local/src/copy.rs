//! Быстрые пути копирования локальных файлов (этап 4.6).
//!
//! Порядок выбора в [`CopyStrategy::Auto`] определяется фактическим
//! результатом системного вызова, а не `cfg!`:
//!
//! 1. реф-линк: `clonefile(2)` на macOS, `ioctl(FICLONE)` на Linux;
//! 2. системное копирование: `copy_file_range(2)` на Linux, `CopyFileExW` на
//!    Windows;
//! 3. буферный fallback 64–256 `КиБ` (по умолчанию 128 `КиБ`).
//!
//! На macOS шага 2 нет: `fcopyfile(3)` на внешнем APFS-томе оказался в десятки
//! раз медленнее буферного цикла (256 `МиБ`: 35–46 с против 0,27 с), а на
//! мелких файлах проигрывал ему и на внутреннем SSD (замеры этапа 4.9).
//!
//! Для реф-линка создаётся временный файл в каталоге приёмника и
//! атомарно переименовывается поверх него: так существующий приёмник не
//! теряется при ошибке и не мешает `clonefile`/`create_new`.
//!
//! Реф-линк — это copy-on-write копия: последующая запись в приёмник не
//! изменяет источник. При дозаписи (`CopyOptions::append`), заданном лимите
//! скорости или `CopyStrategy::Buffered` быстрые пути не используются, а
//! буферный поток сообщает прогресс по чанкам и проверяет отмену.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use mc_io::{
    FileTransferError, FileTransferException, ThroughputLimitInputStream, ThroughputLimiter,
};
use mc_vfs::FileError;
use mc_vfs::ops::{CopyMethod, CopyMonitor, CopyOptions, CopyStats, CopyStrategy};

/// Минимальный размер файла, для которого `CopyStrategy::Auto` пробует
/// реф-линк: на мелких файлах `clonefile`/`FICLONE` с временным файлом и
/// переименованием медленнее буферного копирования.
pub const REFLINK_MIN_SIZE: u64 = 1024 * 1024;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Копирует локальный файл `src` в `dst` с учётом [`CopyOptions`].
///
/// `strategy` влияет только на перезапись целого файла: для дозаписи и
/// лимита пропускной способности всегда используется буферный поток.
/// Метаданные (дата, права) не сохраняются — это делает [`mc_vfs::ops::copy_file`].
///
/// # Errors
///
/// [`FileError::Transfer`] с причинами `SOURCE_AND_DESTINATION_IDENTICAL`
/// (приёмник — тот же inode: жёсткая ссылка), `OPENING_SOURCE` (в том числе
/// для именованного канала), `OPENING_DESTINATION`, `READING_SOURCE`, `WRITING_DESTINATION`,
/// `CLOSING_DESTINATION`; [`FileError::Io`] с `Interrupted` при отмене и
/// `InvalidInput` при дозаписи в файл больше источника; ошибка реф-линка
/// [`FileError::Io`] для [`CopyStrategy::Reflink`].
pub fn copy_file(
    src: &Path,
    dst: &Path,
    options: &CopyOptions,
    monitor: &mut dyn CopyMonitor,
) -> Result<CopyStats, FileError> {
    if monitor.is_cancelled() {
        return Err(cancelled());
    }
    check_pair(src, dst)?;
    let limiter = monitor.throughput_limiter();
    let stream_only = options.append || options.throughput_limit.is_some() || limiter.is_some();
    match options.strategy {
        CopyStrategy::Buffered => copy_buffered(src, dst, options, monitor, limiter),
        CopyStrategy::Reflink | CopyStrategy::Auto if stream_only => {
            copy_buffered(src, dst, options, monitor, limiter)
        }
        CopyStrategy::Reflink => {
            try_reflink(src, dst).map_err(FileError::Io)?;
            Ok(finish_fast(src, monitor, CopyMethod::Reflink))
        }
        CopyStrategy::Auto => {
            let source_size = fs::metadata(src).map_or(0, |metadata| metadata.len());
            if source_size >= REFLINK_MIN_SIZE && try_reflink(src, dst).is_ok() {
                return Ok(finish_fast(src, monitor, CopyMethod::Reflink));
            }
            match try_system_copy(src, dst) {
                Ok(method) => Ok(finish_fast(src, monitor, method)),
                Err(_) => copy_buffered(src, dst, options, monitor, limiter),
            }
        }
    }
}

/// Отсекает пары, на которых копирование разрушает источник или зависает:
/// один и тот же inode (открытие приёмника с усечением обнулило бы источник)
/// и именованный канал в качестве источника (`open` ждёт писателя).
#[cfg(unix)]
fn check_pair(src: &Path, dst: &Path) -> Result<(), FileError> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};

    let Ok(source) = fs::metadata(src) else {
        return Ok(());
    };
    if source.file_type().is_fifo() {
        return Err(opening_source(io::Error::other("source is a named pipe")));
    }
    if fs::metadata(dst).is_ok_and(|dest| dest.dev() == source.dev() && dest.ino() == source.ino())
    {
        return Err(FileError::Transfer(FileTransferException::new(
            FileTransferError::SourceAndDestinationIdentical,
        )));
    }
    Ok(())
}

// ponytail: на Windows индекс файла и каналы требуют WinAPI — вместе с
// поддержкой Windows после MVP.
#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
const fn check_pair(_src: &Path, _dst: &Path) -> Result<(), FileError> {
    Ok(())
}

fn copy_buffered(
    src: &Path,
    dst: &Path,
    options: &CopyOptions,
    monitor: &mut dyn CopyMonitor,
    limiter: Option<ThroughputLimiter>,
) -> Result<CopyStats, FileError> {
    let source_metadata = fs::metadata(src).map_err(opening_source)?;
    let source_len = source_metadata.len();
    let mut skip = 0_u64;
    if options.append {
        match fs::metadata(dst) {
            Ok(metadata) => {
                skip = metadata.len();
                if skip > source_len {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "destination is larger than source",
                    )
                    .into());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(opening_destination(error)),
        }
    }

    let mut source = File::open(src).map_err(opening_source)?;
    if skip > 0 {
        source.seek(SeekFrom::Start(skip)).map_err(opening_source)?;
    }
    let output_file = if options.append {
        OpenOptions::new().append(true).create(true).open(dst)
    } else {
        File::create(dst)
    }
    .map_err(opening_destination)?;

    let mut reader: Box<dyn Read> = match limiter {
        Some(limiter) => Box::new(ThroughputLimitInputStream::with_limiter(source, limiter)),
        None => match options.throughput_limit {
            Some(limit) => Box::new(ThroughputLimitInputStream::with_limit(source, Some(limit))),
            None => Box::new(source),
        },
    };
    let mut writer = output_file;
    monitor.on_progress(skip, Some(source_len));
    if monitor.is_cancelled() {
        return Err(cancelled());
    }

    let mut buffer = vec![0_u8; options.effective_buffer_size()];
    let mut written = 0_u64;
    loop {
        if monitor.is_cancelled() {
            return Err(cancelled());
        }
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) => {
                return Err(transfer_with_source(FileTransferError::ReadingSource, error));
            }
        };
        if let Err(error) = writer.write_all(&buffer[..read]) {
            return Err(FileError::Transfer(FileTransferException::with_source(
                FileTransferError::WritingDestination,
                written,
                error,
            )));
        }
        written = written.saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
        monitor.on_progress(skip.saturating_add(written), Some(source_len));
        if monitor.is_cancelled() {
            return Err(cancelled());
        }
    }
    writer.flush().map_err(closing_destination)?;
    Ok(CopyStats { bytes_written: written, bytes_skipped: skip, method: CopyMethod::Buffered })
}

fn finish_fast(src: &Path, monitor: &mut dyn CopyMonitor, method: CopyMethod) -> CopyStats {
    let written = fs::metadata(src).map_or(0, |metadata| metadata.len());
    monitor.on_progress(written, Some(written));
    CopyStats { bytes_written: written, bytes_skipped: 0, method }
}

fn try_reflink(src: &Path, dst: &Path) -> io::Result<()> {
    // Переименование заменило бы саму ссылку, а не файл, на который она
    // указывает, — в отличие от остальных путей копирования.
    if fs::symlink_metadata(dst).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "destination is a symbolic link"));
    }
    let temp = temp_sibling(dst);
    match mc_sys_fs::clone_file(src, &temp) {
        Ok(()) => match fs::rename(&temp, dst) {
            Ok(()) => Ok(()),
            Err(error) => {
                let _ = fs::remove_file(&temp);
                Err(error)
            }
        },
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error)
        }
    }
}

fn temp_sibling(dst: &Path) -> PathBuf {
    let parent =
        dst.parent().filter(|path| !path.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let name = dst
        .file_name()
        .map_or_else(|| "copy".to_owned(), |name| name.to_string_lossy().into_owned());
    let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".{name}.mc-copy-{}-{id}", std::process::id()))
}

#[cfg(target_os = "linux")]
fn try_system_copy(src: &Path, dst: &Path) -> io::Result<CopyMethod> {
    let src_file = File::open(src)?;
    let expected = src_file.metadata()?.len();
    let dst_file = OpenOptions::new().write(true).create(true).truncate(true).open(dst)?;
    let mut copied = 0_u64;
    while copied < expected {
        let chunk = mc_sys_fs::copy_file_range(&src_file, &dst_file, expected - copied)?;
        if chunk == 0 {
            break;
        }
        copied = copied.saturating_add(chunk);
    }
    if copied != expected {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "copy_file_range copied fewer bytes than expected",
        ));
    }
    Ok(CopyMethod::CopyFileRange)
}

#[cfg(windows)]
fn try_system_copy(src: &Path, dst: &Path) -> io::Result<CopyMethod> {
    mc_sys_fs::copy_file_ex(src, dst, true)?;
    Ok(CopyMethod::CopyFileEx)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn try_system_copy(_src: &Path, _dst: &Path) -> io::Result<CopyMethod> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "system copy is not available"))
}

const fn transfer_with_source(reason: FileTransferError, error: io::Error) -> FileError {
    FileError::Transfer(FileTransferException::with_source(reason, 0, error))
}

const fn opening_source(error: io::Error) -> FileError {
    transfer_with_source(FileTransferError::OpeningSource, error)
}

const fn opening_destination(error: io::Error) -> FileError {
    transfer_with_source(FileTransferError::OpeningDestination, error)
}

const fn closing_destination(error: io::Error) -> FileError {
    transfer_with_source(FileTransferError::ClosingDestination, error)
}

fn cancelled() -> FileError {
    io::Error::new(io::ErrorKind::Interrupted, "copy cancelled").into()
}

#[cfg(test)]
#[allow(clippy::significant_drop_tightening)]
mod tests {
    use super::*;
    use mc_sys_fs;
    use mc_testkit::TempDir;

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

    fn setup(name: &str, content: &[u8]) -> (TempDir, PathBuf, PathBuf) {
        let dir = TempDir::new(name).expect("temp dir");
        let src = dir.path().join("src.bin");
        let dst = dir.path().join("dst.bin");
        fs::write(&src, content).expect("write src");
        (dir, src, dst)
    }

    fn reason_of(error: &FileError) -> Option<FileTransferError> {
        match error {
            FileError::Transfer(transfer) => Some(transfer.reason()),
            _ => None,
        }
    }

    #[cfg(unix)]
    #[test]
    fn copy_file__hard_linked_destination__keeps_source_intact() {
        for (strategy, size) in [
            (CopyStrategy::Auto, 5),
            (CopyStrategy::Auto, 2 * 1024 * 1024),
            (CopyStrategy::Buffered, 5),
            (CopyStrategy::Reflink, 5),
        ] {
            let (_dir, src, dst) = setup("copy-hardlink", &vec![7_u8; size]);
            fs::hard_link(&src, &dst).expect("hard link");
            let options = CopyOptions { strategy, ..CopyOptions::default() };
            let error =
                copy_file(&src, &dst, &options, &mut Recorder::default()).expect_err("same inode");
            assert_eq!(reason_of(&error), Some(FileTransferError::SourceAndDestinationIdentical));
            assert_eq!(fs::read(&src).expect("read src").len(), size, "{strategy:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn copy_file__symlink_destination__writes_through_link_for_any_size() {
        for size in [5, 2 * 1024 * 1024] {
            let (dir, src, dst) = setup("copy-link-dst", &vec![7_u8; size]);
            let target = dir.path().join("target.bin");
            fs::write(&target, b"old").expect("write target");
            std::os::unix::fs::symlink(&target, &dst).expect("symlink");
            copy_file(&src, &dst, &CopyOptions::default(), &mut Recorder::default()).expect("copy");
            assert!(fs::symlink_metadata(&dst).expect("meta").file_type().is_symlink());
            assert_eq!(fs::read(&target).expect("read target").len(), size);
        }
    }

    #[cfg(unix)]
    #[test]
    fn copy_file__named_pipe_source__fails_without_blocking() {
        let (dir, _src, dst) = setup("copy-fifo", b"x");
        let fifo = dir.path().join("fifo");
        let status = std::process::Command::new("mkfifo").arg(&fifo).status().expect("mkfifo");
        assert!(status.success());
        let error = copy_file(&fifo, &dst, &CopyOptions::default(), &mut Recorder::default())
            .expect_err("fifo");
        assert_eq!(reason_of(&error), Some(FileTransferError::OpeningSource));
    }

    #[test]
    fn copy_file__auto__copies_content_and_reports_final_progress() {
        let (_dir, src, dst) = setup("copy-auto", b"hello");
        let mut monitor = Recorder::default();
        let stats = copy_file(&src, &dst, &CopyOptions::default(), &mut monitor).expect("copy");
        assert_eq!(fs::read(&dst).expect("read dst"), b"hello");
        assert_eq!(stats.bytes_written, 5);
        assert_eq!(stats.bytes_skipped, 0);
        assert_eq!(monitor.events.last().copied(), Some((5, Some(5))));
        assert!(matches!(
            stats.method,
            CopyMethod::Reflink
                | CopyMethod::CopyFileRange
                | CopyMethod::CopyFileEx
                | CopyMethod::Buffered
        ));
    }

    #[test]
    fn copy_file__buffered__overwrites_existing_and_reports_chunks() {
        let (_dir, src, dst) = setup("copy-buffered", &vec![9_u8; 150_000]);
        fs::write(&dst, b"old longer content").expect("write old dst");
        let options = CopyOptions {
            strategy: CopyStrategy::Buffered,
            buffer_size: 64 * 1024,
            ..CopyOptions::default()
        };
        let mut monitor = Recorder::default();
        let stats = copy_file(&src, &dst, &options, &mut monitor).expect("copy");
        assert_eq!(stats.method, CopyMethod::Buffered);
        assert_eq!(stats.bytes_written, 150_000);
        assert_eq!(fs::read(&dst).expect("read dst").len(), 150_000);
        assert!(monitor.events.len() >= 3);
        assert_eq!(monitor.events.last().copied(), Some((150_000, Some(150_000))));
    }

    #[test]
    fn copy_file__append__resumes_from_destination_length() {
        let (_dir, src, dst) = setup("copy-append", b"abcdefgh");
        fs::write(&dst, b"abcd").expect("write dst");
        let options = CopyOptions { append: true, ..CopyOptions::default() };
        let mut monitor = Recorder::default();
        let stats = copy_file(&src, &dst, &options, &mut monitor).expect("append");
        assert_eq!(stats.method, CopyMethod::Buffered);
        assert_eq!(stats.bytes_skipped, 4);
        assert_eq!(stats.bytes_written, 4);
        assert_eq!(fs::read(&dst).expect("read dst"), b"abcdefgh");
        assert!(monitor.events.contains(&(4, Some(8))));
        assert!(monitor.events.contains(&(8, Some(8))));
    }

    #[test]
    fn copy_file__append_destination_larger__returns_invalid_input() {
        let (_dir, src, dst) = setup("copy-append-big", b"abc");
        fs::write(&dst, b"12345").expect("write dst");
        let options = CopyOptions { append: true, ..CopyOptions::default() };
        let mut monitor = Recorder::default();
        let error = copy_file(&src, &dst, &options, &mut monitor).expect_err("larger dst");
        assert!(
            matches!(&error, FileError::Io(io_error) if io_error.kind() == io::ErrorKind::InvalidInput)
        );
    }

    #[test]
    fn copy_file__throughput_limit__uses_buffered_stream() {
        let (_dir, src, dst) = setup("copy-limit", b"0123456789");
        let options = CopyOptions { throughput_limit: Some(1_000_000), ..CopyOptions::default() };
        let mut monitor = Recorder::default();
        let stats = copy_file(&src, &dst, &options, &mut monitor).expect("limited");
        assert_eq!(stats.method, CopyMethod::Buffered);
        assert_eq!(fs::read(&dst).expect("read dst"), b"0123456789");
    }

    #[test]
    fn copy_file__cancelled__stops_before_and_mid_copy() {
        let (_dir, src, dst) = setup("copy-cancel", b"data");
        let mut pre = Recorder { cancelled: true, ..Recorder::default() };
        let error = copy_file(&src, &dst, &CopyOptions::default(), &mut pre).expect_err("pre");
        assert!(
            matches!(&error, FileError::Io(io_error) if io_error.kind() == io::ErrorKind::Interrupted)
        );
        assert!(!dst.exists());

        let (_dir2, src2, dst2) = setup("copy-cancel-mid", &vec![3_u8; 200_000]);
        let options = CopyOptions {
            strategy: CopyStrategy::Buffered,
            buffer_size: 64 * 1024,
            ..CopyOptions::default()
        };
        let mut mid = Recorder { cancel_after: Some(2), ..Recorder::default() };
        let error = copy_file(&src2, &dst2, &options, &mut mid).expect_err("mid");
        assert!(
            matches!(&error, FileError::Io(io_error) if io_error.kind() == io::ErrorKind::Interrupted)
        );
        assert_eq!(fs::metadata(&dst2).expect("dst").len(), 64 * 1024);
    }

    #[test]
    fn copy_file__missing_source_and_directory_destination__map_errors() {
        let (dir, src, dst) = setup("copy-errors", b"x");
        let mut monitor = Recorder::default();
        let missing = dir.path().join("missing");
        let error =
            copy_file(&missing, &dst, &CopyOptions::default(), &mut monitor).expect_err("missing");
        assert_eq!(reason_of(&error), Some(FileTransferError::OpeningSource));

        let directory_dst = dir.path().join("subdir");
        fs::create_dir(&directory_dst).expect("mkdir");
        let error = copy_file(&src, &directory_dst, &CopyOptions::default(), &mut monitor)
            .expect_err("directory dst");
        assert_eq!(reason_of(&error), Some(FileTransferError::OpeningDestination));
    }

    #[test]
    fn copy_file__auto_fallback_on_missing_destination_directory__reaches_buffered() {
        let (dir, src, _dst) = setup("copy-fallback", b"payload");
        let missing_parent = dir.path().join("no-such-dir").join("dst");
        let mut monitor = Recorder::default();
        let error = copy_file(&src, &missing_parent, &CopyOptions::default(), &mut monitor)
            .expect_err("missing parent");
        assert_eq!(reason_of(&error), Some(FileTransferError::OpeningDestination));
    }

    #[test]
    fn copy_file__reflink_strategy__matches_filesystem_support() {
        let (dir, src, dst) = setup("copy-reflink", b"reflink-content");
        let mut monitor = Recorder::default();
        let options = CopyOptions { strategy: CopyStrategy::Reflink, ..CopyOptions::default() };
        match copy_file(&src, &dst, &options, &mut monitor) {
            Ok(stats) => {
                assert_eq!(stats.method, CopyMethod::Reflink);
                assert_eq!(fs::read(&dst).expect("read dst"), b"reflink-content");
                // Реф-линк — copy-on-write: запись в приёмник не меняет источник.
                fs::write(&dst, b"changed").expect("write dst");
                assert_eq!(fs::read(&src).expect("read src"), b"reflink-content");
            }
            Err(FileError::Io(_)) => {
                assert!(!dst.exists());
                assert!(mc_sys_fs::clone_file(&src, &dir.path().join("probe")).is_err());
            }
            Err(other) => panic!("unexpected reflink error: {other}"),
        }
        // Ошибка реф-линка при отсутствии источника.
        let error = copy_file(
            &dir.path().join("missing"),
            &dir.path().join("dst2"),
            &options,
            &mut monitor,
        )
        .expect_err("missing source");
        assert!(matches!(error, FileError::Io(_)));
    }

    #[test]
    fn try_system_copy__platform__copies_bytes_and_reports_errors() {
        let dir = TempDir::new("copy-system").expect("temp dir");
        let src = dir.path().join("src");
        let dst = dir.path().join("dst");
        fs::write(&src, b"system-data").expect("write src");
        let result = try_system_copy(&src, &dst);
        #[cfg(any(target_os = "linux", windows))]
        {
            let method = result.expect("system copy");
            assert!(matches!(method, CopyMethod::CopyFileRange | CopyMethod::CopyFileEx));
            assert_eq!(fs::read(&dst).expect("read dst"), b"system-data");
            assert!(try_system_copy(&dir.path().join("missing"), &dst).is_err());
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let error = result.expect_err("unsupported");
            assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        }
    }

    #[test]
    fn temp_sibling__uses_destination_parent_and_unique_names() {
        let dir = TempDir::new("copy-temp").expect("temp dir");
        let dst = dir.path().join("file.txt");
        let first = temp_sibling(&dst);
        let second = temp_sibling(&dst);
        assert_eq!(first.parent(), dst.parent());
        assert_eq!(second.parent(), dst.parent());
        assert_ne!(first, second);
        let first_name = first.file_name().and_then(|name| name.to_str()).expect("name");
        assert!(first_name.contains("file.txt"));
        assert!(first_name.contains(&std::process::id().to_string()));
        assert_eq!(temp_sibling(Path::new("plain")).parent(), Some(Path::new(".")));
        let root_temp = temp_sibling(Path::new("/"));
        assert!(root_temp.to_string_lossy().contains(".copy.mc-copy-"));
    }

    #[test]
    fn error_helpers__reasons__map_to_transfer_errors() {
        let source = opening_source(io::Error::other("x"));
        assert_eq!(reason_of(&source), Some(FileTransferError::OpeningSource));
        let destination = opening_destination(io::Error::other("x"));
        assert_eq!(reason_of(&destination), Some(FileTransferError::OpeningDestination));
        let closing = closing_destination(io::Error::other("x"));
        assert_eq!(reason_of(&closing), Some(FileTransferError::ClosingDestination));
    }

    #[test]
    fn copy_file__reflink_with_append__uses_buffered_path() {
        let (_dir, src, dst) = setup("copy-reflink-append", b"abcdef");
        fs::write(&dst, b"abc").expect("write dst");
        let options =
            CopyOptions { strategy: CopyStrategy::Reflink, append: true, ..CopyOptions::default() };
        let mut monitor = Recorder::default();
        let stats = copy_file(&src, &dst, &options, &mut monitor).expect("append");
        assert_eq!(stats.method, CopyMethod::Buffered);
        assert_eq!(fs::read(&dst).expect("read"), b"abcdef");
    }
}
