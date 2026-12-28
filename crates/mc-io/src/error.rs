//! Ошибки ввода-вывода `mc-io`: выход за границу потока и ошибки передачи.

use std::fmt;
use std::io;

/// Ошибка попытки чтения/записи за границей ограниченного потока
/// (`StreamOutOfBoundException`).
///
/// Конвертируется в [`std::io::Error`] через [`From`]; исходное значение
/// доступно через `err.get_ref().and_then(|e| e.downcast_ref::<StreamOutOfBoundException>())`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StreamOutOfBoundException {
    limit: u64,
}

impl StreamOutOfBoundException {
    /// Создаёт ошибку с пределом `limit` байт.
    #[must_use]
    pub const fn new(limit: u64) -> Self {
        Self { limit }
    }

    /// Предел в байтах, за который попытались выйти.
    #[must_use]
    pub const fn limit(&self) -> u64 {
        self.limit
    }
}

impl fmt::Display for StreamOutOfBoundException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Attempt to read out of bounds, limit={}", self.limit)
    }
}

impl std::error::Error for StreamOutOfBoundException {}

impl From<StreamOutOfBoundException> for io::Error {
    fn from(error: StreamOutOfBoundException) -> Self {
        Self::other(error)
    }
}

/// Причина ошибки передачи файла (`FileTransferError`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileTransferError {
    /// Причина не известна.
    Unknown,
    /// Источник и приёмник совпадают.
    SourceAndDestinationIdentical,
    /// Не удалось открыть источник.
    OpeningSource,
    /// Не удалось открыть приёмник.
    OpeningDestination,
    /// Ошибка чтения источника.
    ReadingSource,
    /// Ошибка записи приёмника.
    WritingDestination,
    /// Ошибка удаления источника (при перемещении).
    DeletingSource,
    /// Не удалось закрыть источник.
    ClosingSource,
    /// Не удалось закрыть приёмник.
    ClosingDestination,
    /// Приёмник уже существует.
    DestinationExists,
    /// Файл не найден.
    FileNotFound,
    /// Источник является родителем приёмника.
    SourceParentOfDestination,
    /// Ошибка чтения приёмника.
    ReadingDestination,
    /// Контрольные суммы источника и приёмника не совпадают.
    ChecksumMismatch,
}

impl FileTransferError {
    /// Имя константы в стиле Java-оригинала (`READING_SOURCE`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "UNKNOWN",
            Self::SourceAndDestinationIdentical => "SOURCE_AND_DESTINATION_IDENTICAL",
            Self::OpeningSource => "OPENING_SOURCE",
            Self::OpeningDestination => "OPENING_DESTINATION",
            Self::ReadingSource => "READING_SOURCE",
            Self::WritingDestination => "WRITING_DESTINATION",
            Self::DeletingSource => "DELETING_SOURCE",
            Self::ClosingSource => "CLOSING_SOURCE",
            Self::ClosingDestination => "CLOSING_DESTINATION",
            Self::DestinationExists => "DESTINATION_EXISTS",
            Self::FileNotFound => "FILE_NOT_FOUND",
            Self::SourceParentOfDestination => "SOURCE_PARENT_OF_DESTINATION",
            Self::ReadingDestination => "READING_DESTINATION",
            Self::ChecksumMismatch => "CHECKSUM_MISMATCH",
        }
    }
}

impl fmt::Display for FileTransferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Ошибка передачи файла (`FileTransferException`): причина и число уже
/// записанных байт.
#[derive(Debug)]
pub struct FileTransferException {
    reason: FileTransferError,
    bytes_written: u64,
    source: Option<io::Error>,
}

impl FileTransferException {
    /// Создаёт ошибку без счётчика записанных байт.
    #[must_use]
    pub const fn new(reason: FileTransferError) -> Self {
        Self { reason, bytes_written: 0, source: None }
    }

    /// Создаёт ошибку с числом уже записанных байт.
    #[must_use]
    pub const fn with_bytes_written(reason: FileTransferError, bytes_written: u64) -> Self {
        Self { reason, bytes_written, source: None }
    }

    /// Создаёт ошибку с исходной ошибкой ввода-вывода (доступна через
    /// [`std::error::Error::source`]).
    #[must_use]
    pub const fn with_source(
        reason: FileTransferError,
        bytes_written: u64,
        source: io::Error,
    ) -> Self {
        Self { reason, bytes_written, source: Some(source) }
    }

    /// Причина ошибки.
    #[must_use]
    pub const fn reason(&self) -> FileTransferError {
        self.reason
    }

    /// Число байт, записанных к моменту ошибки.
    #[must_use]
    pub const fn bytes_written(&self) -> u64 {
        self.bytes_written
    }
}

impl fmt::Display for FileTransferException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "file transfer error: reason={}", self.reason)?;
        if self.bytes_written > 0 {
            write!(f, ", bytes_written={}", self.bytes_written)?;
        }
        Ok(())
    }
}

impl std::error::Error for FileTransferException {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source.as_ref().map(|error| error as &(dyn std::error::Error + 'static))
    }
}

impl From<FileTransferException> for io::Error {
    fn from(error: FileTransferException) -> Self {
        Self::other(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn stream_out_of_bound__new__stores_limit() {
        let error = StreamOutOfBoundException::new(42);
        assert_eq!(error.limit(), 42);
    }

    #[test]
    fn stream_out_of_bound__display__matches_java_message() {
        assert_eq!(
            StreamOutOfBoundException::new(4).to_string(),
            "Attempt to read out of bounds, limit=4"
        );
    }

    #[test]
    fn stream_out_of_bound__into_io_error__preserves_value() {
        let error = io::Error::from(StreamOutOfBoundException::new(7));
        assert_eq!(
            error.get_ref().and_then(|inner| inner.downcast_ref::<StreamOutOfBoundException>()),
            Some(&StreamOutOfBoundException::new(7))
        );
    }

    #[test]
    fn file_transfer_error__all_variants__java_names() {
        let cases = [
            (FileTransferError::Unknown, "UNKNOWN"),
            (FileTransferError::SourceAndDestinationIdentical, "SOURCE_AND_DESTINATION_IDENTICAL"),
            (FileTransferError::OpeningSource, "OPENING_SOURCE"),
            (FileTransferError::OpeningDestination, "OPENING_DESTINATION"),
            (FileTransferError::ReadingSource, "READING_SOURCE"),
            (FileTransferError::WritingDestination, "WRITING_DESTINATION"),
            (FileTransferError::DeletingSource, "DELETING_SOURCE"),
            (FileTransferError::ClosingSource, "CLOSING_SOURCE"),
            (FileTransferError::ClosingDestination, "CLOSING_DESTINATION"),
            (FileTransferError::DestinationExists, "DESTINATION_EXISTS"),
            (FileTransferError::FileNotFound, "FILE_NOT_FOUND"),
            (FileTransferError::SourceParentOfDestination, "SOURCE_PARENT_OF_DESTINATION"),
            (FileTransferError::ReadingDestination, "READING_DESTINATION"),
            (FileTransferError::ChecksumMismatch, "CHECKSUM_MISMATCH"),
        ];
        for (error, expected) in cases {
            assert_eq!(error.as_str(), expected);
            assert_eq!(error.to_string(), expected);
        }
    }

    #[test]
    fn file_transfer_exception__new__zero_bytes_and_no_source() {
        let error = FileTransferException::new(FileTransferError::Unknown);
        assert_eq!(error.reason(), FileTransferError::Unknown);
        assert_eq!(error.bytes_written(), 0);
        assert!(error.source().is_none());
        assert_eq!(error.to_string(), "file transfer error: reason=UNKNOWN");
    }

    #[test]
    fn file_transfer_exception__with_bytes_written__keeps_count_in_display() {
        let error =
            FileTransferException::with_bytes_written(FileTransferError::WritingDestination, 12);
        assert_eq!(error.reason(), FileTransferError::WritingDestination);
        assert_eq!(error.bytes_written(), 12);
        assert_eq!(
            error.to_string(),
            "file transfer error: reason=WRITING_DESTINATION, bytes_written=12"
        );
    }

    #[test]
    fn file_transfer_exception__with_source__exposes_cause() {
        let error = FileTransferException::with_source(
            FileTransferError::ReadingSource,
            3,
            io::Error::other("boom"),
        );
        assert!(error.source().is_some());
        assert!(error.to_string().contains("bytes_written=3"));
    }

    #[test]
    fn file_transfer_exception__into_io_error__preserves_value() {
        let error = io::Error::from(FileTransferException::new(FileTransferError::FileNotFound));
        let inner = error.get_ref().and_then(|e| e.downcast_ref::<FileTransferException>());
        assert_eq!(inner.map(FileTransferException::reason), Some(FileTransferError::FileNotFound));
    }
}
