//! Лимиты распаковки и защита от zip-slip / zip-бомб.
//!
//! [`ArchiveLimits`] задаёт пределы по числу записей, размеру записи,
//! суммарному распакованному размеру и глубине пути. [`sanitize_entry_path`]
//! нормализует путь записи и отклоняет абсолютные пути, `..`, префиксы дисков
//! Windows и NUL-байты. [`ExtractionGuard`] считает записи и фактически
//! прочитанные байты (декларированный в заголовке размер может врать), а
//! [`copy_entry_limited`] копирует поток записи с проверкой лимитов по ходу
//! чтения.

use std::io::{Read, Write};

use mc_vfs::IO_BUFFER_SIZE;

use crate::entry::ArchiveEntry;
use crate::error::{ArchiveError, LimitKind, PathErrorKind};

/// Максимум записей в архиве по умолчанию.
pub const DEFAULT_MAX_ENTRIES: u64 = 100_000;
/// Максимальный размер одной записи по умолчанию (64 `ГиБ`).
pub const DEFAULT_MAX_ENTRY_SIZE: u64 = 64 * 1024 * 1024 * 1024;
/// Максимальный суммарный распакованный размер по умолчанию (256 `ГиБ`).
pub const DEFAULT_MAX_TOTAL_SIZE: u64 = 256 * 1024 * 1024 * 1024;
/// Максимальная глубина пути записи по умолчанию.
pub const DEFAULT_MAX_DEPTH: usize = 64;

/// Лимиты распаковки архива.
///
/// Значения по умолчанию защищают от типичных архивных бомб, но допускают
/// большие образы дисков; вызывающий код может уменьшить или увеличить
/// пределы. `max_depth = usize::MAX` отключает проверку глубины.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ArchiveLimits {
    /// Максимальное число записей архива.
    pub max_entries: u64,
    /// Максимальный размер одной записи в байтах.
    pub max_entry_size: u64,
    /// Максимальный суммарный распакованный размер в байтах.
    pub max_total_size: u64,
    /// Максимальная глубина пути (число компонентов).
    pub max_depth: usize,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_entries: DEFAULT_MAX_ENTRIES,
            max_entry_size: DEFAULT_MAX_ENTRY_SIZE,
            max_total_size: DEFAULT_MAX_TOTAL_SIZE,
            max_depth: DEFAULT_MAX_DEPTH,
        }
    }
}

/// Префикс диска Windows (`C:`, `d:`).
pub(crate) const fn is_drive_prefix(component: &str) -> bool {
    let bytes = component.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Нормализует путь записи архива и проверяет его безопасность.
///
/// Возвращает путь с `/` в качестве разделителя, без пустых компонентов и
/// `.`; для каталога добавляет завершающий `/`. Отклоняет:
///
/// - пустой путь или путь только из `.`/разделителей;
/// - абсолютные пути (`/…`, `\\…` после замены `\` на `/`);
/// - префикс диска Windows (`C:…`);
/// - компонент `..` в любой позиции (zip-slip);
/// - NUL-байт;
/// - глубину больше `max_depth`.
///
/// # Errors
///
/// [`ArchiveError::UnsafePath`] или [`ArchiveError::LimitExceeded`] с
/// [`LimitKind::Depth`].
pub fn sanitize_entry_path(
    path: &str,
    directory: bool,
    max_depth: usize,
) -> Result<String, ArchiveError> {
    if path.is_empty() {
        return Err(ArchiveError::UnsafePath {
            path: path.to_owned(),
            reason: PathErrorKind::Empty,
        });
    }
    if path.contains('\0') {
        return Err(ArchiveError::UnsafePath { path: path.to_owned(), reason: PathErrorKind::Nul });
    }
    let normalized = path.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(ArchiveError::UnsafePath {
            path: path.to_owned(),
            reason: PathErrorKind::Absolute,
        });
    }

    let mut components: Vec<&str> = Vec::new();
    for component in normalized.split('/') {
        if component.is_empty() || component == "." {
            continue;
        }
        if component == ".." {
            return Err(ArchiveError::UnsafePath {
                path: path.to_owned(),
                reason: PathErrorKind::Traversal,
            });
        }
        if components.is_empty() && is_drive_prefix(component) {
            return Err(ArchiveError::UnsafePath {
                path: path.to_owned(),
                reason: PathErrorKind::DrivePrefix,
            });
        }
        components.push(component);
    }
    if components.is_empty() {
        return Err(ArchiveError::UnsafePath {
            path: path.to_owned(),
            reason: PathErrorKind::Empty,
        });
    }
    let depth = u64::try_from(components.len()).unwrap_or(u64::MAX);
    let max_depth_u64 = u64::try_from(max_depth).unwrap_or(u64::MAX);
    if components.len() > max_depth {
        return Err(ArchiveError::LimitExceeded {
            kind: LimitKind::Depth,
            limit: max_depth_u64,
            observed: depth,
        });
    }

    let mut out = components.join("/");
    if directory {
        out.push('/');
    }
    Ok(out)
}

/// Счётчик и проверка лимитов при распаковке.
///
/// Запись проверяется до чтения содержимого ([`Self::check_entry`]), а
/// фактически прочитанные байты учитываются в [`Self::consume`] — это ловит
/// бомбы с заниженным размером в заголовке.
#[derive(Debug, Clone)]
pub struct ExtractionGuard {
    limits: ArchiveLimits,
    entries: u64,
    total_bytes: u64,
    current_entry_bytes: u64,
}

impl ExtractionGuard {
    /// Создаёт счётчик с заданными лимитами.
    #[must_use]
    pub const fn new(limits: ArchiveLimits) -> Self {
        Self { limits, entries: 0, total_bytes: 0, current_entry_bytes: 0 }
    }

    /// Сколько записей уже прошло проверку.
    #[must_use]
    pub const fn entries(&self) -> u64 {
        self.entries
    }

    /// Сколько байт фактически прочитано из записей.
    #[must_use]
    pub const fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// Сколько байт прочитано из текущей записи.
    #[must_use]
    pub const fn current_entry_bytes(&self) -> u64 {
        self.current_entry_bytes
    }

    /// Проверяет запись и её путь, сбрасывая счётчик текущей записи.
    ///
    /// # Errors
    ///
    /// [`ArchiveError::UnsafePath`], [`ArchiveError::LimitExceeded`] по числу
    /// записей, размеру записи/сумме или глубине.
    pub fn check_entry(&mut self, mut entry: ArchiveEntry) -> Result<ArchiveEntry, ArchiveError> {
        let normalized =
            sanitize_entry_path(entry.path(), entry.is_directory(), self.limits.max_depth)?;
        if let Ok(size) = u64::try_from(entry.size()) {
            if size > self.limits.max_entry_size {
                return Err(ArchiveError::LimitExceeded {
                    kind: LimitKind::EntrySize,
                    limit: self.limits.max_entry_size,
                    observed: size,
                });
            }
            let declared_total = self.total_bytes.saturating_add(size);
            if declared_total > self.limits.max_total_size {
                return Err(ArchiveError::LimitExceeded {
                    kind: LimitKind::TotalSize,
                    limit: self.limits.max_total_size,
                    observed: declared_total,
                });
            }
        }
        let entries = self.entries.saturating_add(1);
        if entries > self.limits.max_entries {
            return Err(ArchiveError::LimitExceeded {
                kind: LimitKind::Entries,
                limit: self.limits.max_entries,
                observed: entries,
            });
        }
        self.entries = entries;
        self.current_entry_bytes = 0;
        entry.set_path(normalized);
        Ok(entry)
    }

    /// Учитывает `bytes` фактически прочитанных байт текущей записи.
    ///
    /// # Errors
    ///
    /// [`ArchiveError::LimitExceeded`] с [`LimitKind::EntrySize`] или
    /// [`LimitKind::TotalSize`]; счётчики при ошибке не изменяются.
    pub const fn consume(&mut self, bytes: u64) -> Result<(), ArchiveError> {
        let entry_bytes = self.current_entry_bytes.saturating_add(bytes);
        if entry_bytes > self.limits.max_entry_size {
            return Err(ArchiveError::LimitExceeded {
                kind: LimitKind::EntrySize,
                limit: self.limits.max_entry_size,
                observed: entry_bytes,
            });
        }
        let total_bytes = self.total_bytes.saturating_add(bytes);
        if total_bytes > self.limits.max_total_size {
            return Err(ArchiveError::LimitExceeded {
                kind: LimitKind::TotalSize,
                limit: self.limits.max_total_size,
                observed: total_bytes,
            });
        }
        self.current_entry_bytes = entry_bytes;
        self.total_bytes = total_bytes;
        Ok(())
    }
}

/// Копирует поток записи в приёмник, проверяя лимиты по мере чтения
/// (`copyEntry` с лимитами).
///
/// Буфер — [`IO_BUFFER_SIZE`] (64 `КиБ`). При превышении лимита возвращается
/// ошибка до записи превышающего чанка; уже записанные байты остаются в
/// приёмнике (вызывающий код решает, удалять ли частичный файл).
///
/// # Errors
///
/// [`ArchiveError::LimitExceeded`] или [`ArchiveError::Io`].
pub fn copy_entry_limited<R: Read + ?Sized, W: Write + ?Sized>(
    reader: &mut R,
    writer: &mut W,
    guard: &mut ExtractionGuard,
) -> Result<u64, ArchiveError> {
    let mut buffer = vec![0_u8; IO_BUFFER_SIZE];
    let mut copied = 0_u64;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            return Ok(copied);
        }
        let count = u64::try_from(read).unwrap_or(u64::MAX);
        guard.consume(count)?;
        writer.write_all(&buffer[..read])?;
        copied = copied.saturating_add(count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn default_limits__constants__match_documented_values() {
        let limits = ArchiveLimits::default();
        assert_eq!(limits.max_entries, DEFAULT_MAX_ENTRIES);
        assert_eq!(limits.max_entry_size, DEFAULT_MAX_ENTRY_SIZE);
        assert_eq!(limits.max_total_size, DEFAULT_MAX_TOTAL_SIZE);
        assert_eq!(limits.max_depth, DEFAULT_MAX_DEPTH);
    }

    #[test]
    fn sanitize_entry_path__normalization__joins_components() {
        assert_eq!(sanitize_entry_path("a/b.txt", false, 64).expect("path"), "a/b.txt");
        assert_eq!(sanitize_entry_path("a\\b\\c.txt", false, 64).expect("path"), "a/b/c.txt");
        assert_eq!(sanitize_entry_path("./a/./b/", false, 64).expect("path"), "a/b");
        assert_eq!(sanitize_entry_path("a//b", false, 64).expect("path"), "a/b");
        assert_eq!(sanitize_entry_path("dir", true, 64).expect("path"), "dir/");
        assert_eq!(sanitize_entry_path("dir/", true, 64).expect("path"), "dir/");
        assert_eq!(sanitize_entry_path("file/", false, 64).expect("path"), "file");
    }

    #[test]
    fn sanitize_entry_path__attacks__rejected_with_reason() {
        let cases = [
            ("", PathErrorKind::Empty),
            (".", PathErrorKind::Empty),
            ("///", PathErrorKind::Absolute),
            ("/etc/passwd", PathErrorKind::Absolute),
            ("\\\\server\\share", PathErrorKind::Absolute),
            ("../evil", PathErrorKind::Traversal),
            ("dir/../../evil", PathErrorKind::Traversal),
            ("dir/..", PathErrorKind::Traversal),
            ("C:\\Windows\\evil", PathErrorKind::DrivePrefix),
            ("C:/Windows/evil", PathErrorKind::DrivePrefix),
            ("./D:evil", PathErrorKind::DrivePrefix),
            ("a\0b", PathErrorKind::Nul),
            (".//", PathErrorKind::Empty),
        ];
        for (path, reason) in cases {
            let error = sanitize_entry_path(path, false, 64).expect_err(path);
            assert!(
                matches!(&error, ArchiveError::UnsafePath { reason: actual, .. } if *actual == reason),
                "path {path:?}: {error}"
            );
        }
    }

    #[test]
    fn sanitize_entry_path__depth_limit__rejects_deep_path() {
        assert_eq!(sanitize_entry_path("a/b", false, 2).expect("path"), "a/b");
        let error = sanitize_entry_path("a/b/c", false, 2).expect_err("too deep");
        assert!(matches!(
            error,
            ArchiveError::LimitExceeded { kind: LimitKind::Depth, limit: 2, observed: 3 }
        ));
        assert_eq!(sanitize_entry_path("a/b/c", false, usize::MAX).expect("unlimited"), "a/b/c");
    }

    #[test]
    fn extraction_guard__check_entry__normalizes_and_counts() {
        let limits = ArchiveLimits { max_entries: 2, max_depth: 2, ..ArchiveLimits::default() };
        let mut guard = ExtractionGuard::new(limits);
        let entry = guard
            .check_entry(ArchiveEntry::new("./dir/file.txt", false, 0, 5, true))
            .expect("entry");
        assert_eq!(entry.path(), "dir/file.txt");
        assert_eq!(guard.entries(), 1);
        assert_eq!(guard.current_entry_bytes(), 0);
        assert_eq!(guard.total_bytes(), 0);
        guard.consume(3).expect("consume");
        assert_eq!(guard.current_entry_bytes(), 3);
        assert_eq!(guard.total_bytes(), 3);
        guard.check_entry(ArchiveEntry::new("dir/", true, 0, 0, true)).expect("dir entry");
        assert_eq!(guard.entries(), 2);
        assert_eq!(guard.current_entry_bytes(), 0);
        let error = guard
            .check_entry(ArchiveEntry::new("third", false, 0, 0, true))
            .expect_err("entries limit");
        assert!(matches!(
            error,
            ArchiveError::LimitExceeded { kind: LimitKind::Entries, limit: 2, observed: 3 }
        ));
        assert_eq!(guard.entries(), 2);
    }

    #[test]
    fn extraction_guard__check_entry__rejects_declared_sizes() {
        let limits = ArchiveLimits {
            max_entries: 10,
            max_entry_size: 10,
            max_total_size: 12,
            max_depth: 10,
        };
        let mut guard = ExtractionGuard::new(limits);
        let error = guard
            .check_entry(ArchiveEntry::new("big", false, 0, 11, true))
            .expect_err("entry size");
        assert!(matches!(
            error,
            ArchiveError::LimitExceeded { kind: LimitKind::EntrySize, limit: 10, observed: 11 }
        ));
        guard.consume(7).expect("consume");
        let error = guard
            .check_entry(ArchiveEntry::new("second", false, 0, 6, true))
            .expect_err("total size");
        assert!(matches!(
            error,
            ArchiveError::LimitExceeded { kind: LimitKind::TotalSize, limit: 12, observed: 13 }
        ));
        // Неизвестный размер (-1) проверяется только по фактическим байтам.
        guard
            .check_entry(ArchiveEntry::new("unknown", false, 0, -1, true))
            .expect("unknown size allowed");
    }

    #[test]
    fn extraction_guard__consume__enforces_actual_entry_and_total_limits() {
        let limits =
            ArchiveLimits { max_entries: 10, max_entry_size: 5, max_total_size: 7, max_depth: 10 };
        let mut guard = ExtractionGuard::new(limits);
        guard.check_entry(ArchiveEntry::new("a", false, 0, 1, true)).expect("entry");
        guard.consume(4).expect("within entry");
        let error = guard.consume(2).expect_err("entry limit");
        assert!(matches!(
            error,
            ArchiveError::LimitExceeded { kind: LimitKind::EntrySize, limit: 5, observed: 6 }
        ));
        assert_eq!(guard.total_bytes(), 4);
        guard.consume(1).expect("entry limit reached");
        guard.check_entry(ArchiveEntry::new("b", false, 0, -1, true)).expect("entry b");
        let error = guard.consume(3).expect_err("total limit");
        assert!(matches!(
            error,
            ArchiveError::LimitExceeded { kind: LimitKind::TotalSize, limit: 7, observed: 8 }
        ));
        assert_eq!(guard.total_bytes(), 5);
    }

    #[test]
    fn copy_entry_limited__content__copies_and_counts_bytes() {
        let limits =
            ArchiveLimits { max_entry_size: 70_000, max_total_size: 70_000, ..Default::default() };
        let mut guard = ExtractionGuard::new(limits);
        guard.check_entry(ArchiveEntry::new("f", false, 0, -1, true)).expect("entry");
        let mut input = Cursor::new(vec![7_u8; 70_000]);
        let mut output = Vec::new();
        let copied = copy_entry_limited(&mut input, &mut output, &mut guard).expect("copied");
        assert_eq!(copied, 70_000);
        assert_eq!(output.len(), 70_000);
        assert_eq!(guard.total_bytes(), 70_000);
    }

    #[test]
    fn copy_entry_limited__bomb_with_lying_header__stops_at_limit() {
        let limits = ArchiveLimits {
            max_entries: 1,
            max_entry_size: 10,
            max_total_size: 100,
            max_depth: 10,
        };
        let mut guard = ExtractionGuard::new(limits);
        guard
            .check_entry(ArchiveEntry::new("bomb", false, 0, 1, true))
            .expect("header lies about size");
        let mut input = Cursor::new(vec![0_u8; 25]);
        let mut output = Vec::new();
        let error = copy_entry_limited(&mut input, &mut output, &mut guard).expect_err("bomb");
        assert!(matches!(
            error,
            ArchiveError::LimitExceeded { kind: LimitKind::EntrySize, limit: 10, .. }
        ));
        assert_eq!(output.len(), 0);
    }

    #[test]
    fn copy_entry_limited__io_errors__propagated() {
        struct FailRead;
        impl Read for FailRead {
            fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("read failed"))
            }
        }
        struct FailWrite;
        impl Write for FailWrite {
            fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("write failed"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut guard = ExtractionGuard::new(ArchiveLimits::default());
        guard.check_entry(ArchiveEntry::new("f", false, 0, -1, true)).expect("entry");
        let error =
            copy_entry_limited(&mut FailRead, &mut Vec::new(), &mut guard).expect_err("read error");
        assert!(matches!(error, ArchiveError::Io(_)));
        let mut input = Cursor::new(b"data".to_vec());
        let mut fail_write = FailWrite;
        fail_write.flush().expect("flush");
        let error =
            copy_entry_limited(&mut input, &mut fail_write, &mut guard).expect_err("write error");
        assert!(matches!(error, ArchiveError::Io(_)));
    }

    #[test]
    fn is_drive_prefix__windows_and_plain__matches() {
        assert!(is_drive_prefix("C:"));
        assert!(is_drive_prefix("d:rest"));
        assert!(!is_drive_prefix("C"));
        assert!(!is_drive_prefix("1:"));
        assert!(!is_drive_prefix("dir"));
    }
}
