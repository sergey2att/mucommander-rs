//! Ошибки `mc-archive`: ввод-вывод, небезопасные пути, лимиты распаковки,
//! неизвестный формат и ограничения однозаписных форматов.

use std::fmt;
use std::io;

use crate::format::ArchiverFormat;

/// Причина отклонения пути записи архива (`sanitize_entry_path`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PathErrorKind {
    /// Путь пуст или состоит только из `.`/разделителей.
    Empty,
    /// Путь абсолютный (`/…`, `\\…`).
    Absolute,
    /// Путь начинается с диска Windows (`C:…`).
    DrivePrefix,
    /// В пути есть компонент `..` (zip-slip).
    Traversal,
    /// В пути есть NUL-байт.
    Nul,
}

impl PathErrorKind {
    /// Короткое машинное имя причины (`empty`, `absolute`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Absolute => "absolute",
            Self::DrivePrefix => "drive_prefix",
            Self::Traversal => "traversal",
            Self::Nul => "nul",
        }
    }
}

impl fmt::Display for PathErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Вид превышенного лимита распаковки (`ArchiveLimits`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LimitKind {
    /// Число записей архива (`max_entries`).
    Entries,
    /// Размер одной записи (`max_entry_size`).
    EntrySize,
    /// Суммарный распакованный размер (`max_total_size`).
    TotalSize,
    /// Глубина пути записи (`max_depth`).
    Depth,
}

impl LimitKind {
    /// Короткое машинное имя вида лимита (`entries`, `entry_size`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Entries => "entries",
            Self::EntrySize => "entry_size",
            Self::TotalSize => "total_size",
            Self::Depth => "depth",
        }
    }
}

impl fmt::Display for LimitKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Ошибка операций с архивами.
#[derive(Debug)]
#[non_exhaustive]
pub enum ArchiveError {
    /// Ошибка ввода-вывода.
    Io(io::Error),
    /// Неизвестный формат архива (по имени файла или формата).
    UnknownFormat(String),
    /// Формат не поддерживает пароль (Java `IllegalArgumentException`
    /// в `Archiver.checkPasswordSupported`).
    UnsupportedPassword(ArchiverFormat),
    /// Однозаписный писатель получил формат с несколькими записями.
    UnsupportedWriterFormat(ArchiverFormat),
    /// Однозаписный писатель получил вторую запись
    /// (`SingleFileArchiver.createEntry`).
    MultipleEntries(ArchiverFormat),
    /// Запись не найдена в архиве.
    EntryNotFound(String),
    /// Архив зашифрован, а пароль не задан.
    PasswordRequired,
    /// Пароль не подошёл к зашифрованному архиву.
    WrongPassword,
    /// Путь записи небезопасен (zip-slip, абсолютный путь и т.п.).
    UnsafePath {
        /// Исходный путь записи.
        path: String,
        /// Причина отказа.
        reason: PathErrorKind,
    },
    /// Цель символической ссылки выходит за пределы каталога распаковки или
    /// абсолютна.
    UnsafeLinkTarget {
        /// Путь записи-ссылки.
        path: String,
        /// Недопустимая цель ссылки.
        target: String,
    },
    /// Попытка записать через уже существующую символическую ссылку
    /// (в каталоге распаковки или созданную этим же архивом).
    SymlinkTraversal {
        /// Абсолютный путь, на котором обнаружена ссылка.
        path: String,
    },
    /// Превышен лимит распаковки.
    LimitExceeded {
        /// Какой лимит превышен.
        kind: LimitKind,
        /// Значение лимита.
        limit: u64,
        /// Фактическое значение.
        observed: u64,
    },
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::UnknownFormat(format) => write!(f, "Unknown archive format: {format}"),
            Self::UnsupportedPassword(format) => {
                write!(f, "Archive format {} does not support encryption", format.java_id())
            }
            Self::UnsupportedWriterFormat(format) => {
                write!(f, "Single entry writer cannot write format {format:?}")
            }
            Self::MultipleEntries(format) => {
                write!(f, "Single entry format {format:?} accepts only one entry")
            }
            Self::EntryNotFound(entry) => write!(f, "Unknown archive entry: {entry}"),
            Self::PasswordRequired => f.write_str("Archive is password-protected"),
            Self::WrongPassword => f.write_str("Wrong archive password"),
            Self::UnsafePath { path, reason } => {
                write!(f, "Unsafe archive entry path '{path}': {reason}")
            }
            Self::UnsafeLinkTarget { path, target } => {
                write!(f, "Unsafe symlink target '{target}' for entry '{path}'")
            }
            Self::SymlinkTraversal { path } => {
                write!(f, "Refusing to traverse symlink at '{path}'")
            }
            Self::LimitExceeded { kind, limit, observed } => {
                write!(f, "Archive limit exceeded: {kind} limit={limit}, observed={observed}")
            }
        }
    }
}

impl std::error::Error for ArchiveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for ArchiveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ArchiveError> for io::Error {
    fn from(error: ArchiveError) -> Self {
        Self::other(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    fn sample_errors() -> Vec<ArchiveError> {
        vec![
            ArchiveError::Io(io::Error::other("boom")),
            ArchiveError::UnknownFormat("foo.xyz".to_owned()),
            ArchiveError::UnsupportedPassword(ArchiverFormat::Tar),
            ArchiveError::UnsupportedWriterFormat(ArchiverFormat::Zip),
            ArchiveError::MultipleEntries(ArchiverFormat::Gzip),
            ArchiveError::EntryNotFound("a/b".to_owned()),
            ArchiveError::PasswordRequired,
            ArchiveError::WrongPassword,
            ArchiveError::UnsafePath { path: "../x".to_owned(), reason: PathErrorKind::Traversal },
            ArchiveError::UnsafeLinkTarget {
                path: "link".to_owned(),
                target: "/etc/passwd".to_owned(),
            },
            ArchiveError::SymlinkTraversal { path: "/tmp/out/sub".to_owned() },
            ArchiveError::LimitExceeded { kind: LimitKind::TotalSize, limit: 10, observed: 11 },
        ]
    }

    #[test]
    fn path_error_kind__as_str_and_display__match_variants() {
        let cases = [
            (PathErrorKind::Empty, "empty"),
            (PathErrorKind::Absolute, "absolute"),
            (PathErrorKind::DrivePrefix, "drive_prefix"),
            (PathErrorKind::Traversal, "traversal"),
            (PathErrorKind::Nul, "nul"),
        ];
        for (kind, expected) in cases {
            assert_eq!(kind.as_str(), expected);
            assert_eq!(kind.to_string(), expected);
        }
    }

    #[test]
    fn limit_kind__as_str_and_display__match_variants() {
        let cases = [
            (LimitKind::Entries, "entries"),
            (LimitKind::EntrySize, "entry_size"),
            (LimitKind::TotalSize, "total_size"),
            (LimitKind::Depth, "depth"),
        ];
        for (kind, expected) in cases {
            assert_eq!(kind.as_str(), expected);
            assert_eq!(kind.to_string(), expected);
        }
    }

    #[test]
    fn archive_error__display__mentions_subject() {
        let errors = sample_errors();
        assert!(errors[0].to_string().contains("boom"));
        assert!(errors[1].to_string().contains("foo.xyz"));
        assert!(errors[2].to_string().contains("does not support encryption"));
        assert!(errors[3].to_string().contains("Zip"));
        assert!(errors[4].to_string().contains("Gzip"));
        assert!(errors[5].to_string().contains("a/b"));
        assert!(errors[6].to_string().contains("password-protected"));
        assert!(errors[7].to_string().contains("Wrong archive password"));
        assert!(errors[8].to_string().contains("traversal"));
        assert!(errors[9].to_string().contains("/etc/passwd"));
        assert!(errors[10].to_string().contains("/tmp/out/sub"));
        assert_eq!(
            errors[11].to_string(),
            "Archive limit exceeded: total_size limit=10, observed=11"
        );
    }

    #[test]
    fn archive_error__source__only_io_has_cause() {
        let errors = sample_errors();
        assert!(errors[0].source().is_some());
        for error in &errors[1..] {
            assert!(error.source().is_none());
        }
    }

    #[test]
    fn archive_error__into_io_error__preserves_value() {
        let error = io::Error::from(ArchiveError::EntryNotFound("x".to_owned()));
        let inner = error.get_ref().and_then(|inner| inner.downcast_ref::<ArchiveError>());
        assert!(matches!(inner, Some(ArchiveError::EntryNotFound(path)) if path == "x"));
    }
}
