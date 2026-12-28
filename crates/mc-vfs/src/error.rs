//! Ошибки разбора URL и операций с файлами (`UrlError`, `FileError`).

use std::fmt;
use std::io;

use mc_io::FileTransferException;

use crate::file::FileOperation;

/// Ошибка разбора локации (`MalformedURLException` Java-оригинала).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum UrlError {
    /// Локация без схемы не является абсолютным локальным или UNC-путём.
    NotAbsolute(String),
    /// Порт в authority не является целым числом `i32`.
    InvalidPort(String),
    /// Некорректное percent-кодирование login/password (`URLDecoder`).
    InvalidUrlDecoding(String),
    /// Локальный путь требует зарегистрированного обработчика схемы `file`.
    MissingFileHandler,
    /// Неожиданная ошибка разбора (аналог `MalformedURLException("URL parser error")`).
    ParserError,
}

impl fmt::Display for UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAbsolute(location) => {
                write!(f, "Path not absolute or malformed: {location}")
            }
            Self::InvalidPort(port) => write!(f, "URL contains an invalid port: {port}"),
            Self::InvalidUrlDecoding(input) => {
                write!(f, "URLDecoder: Illegal hex characters in escape (%) pattern: {input}")
            }
            Self::MissingFileHandler => f.write_str("file scheme handler is not registered"),
            Self::ParserError => f.write_str("URL parser error"),
        }
    }
}

impl std::error::Error for UrlError {}

/// Ошибка операции с файлом (`IOException`, `UnsupportedFileOperationException`
/// и `FileTransferException` Java-оригинала).
#[derive(Debug)]
#[non_exhaustive]
pub enum FileError {
    /// Ошибка ввода-вывода.
    Io(io::Error),
    /// Ошибка разбора или построения URL.
    Url(UrlError),
    /// Операция не поддерживается файловой системой
    /// (`UnsupportedFileOperationException`).
    UnsupportedOperation(FileOperation),
    /// Ошибка передачи файла/потока (`FileTransferException`).
    Transfer(FileTransferException),
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::Url(error) => error.fmt(f),
            Self::UnsupportedOperation(operation) => {
                write!(f, "unsupported file operation: {}", operation.as_str())
            }
            Self::Transfer(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for FileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Url(error) => Some(error),
            Self::UnsupportedOperation(_) => None,
            Self::Transfer(error) => Some(error),
        }
    }
}

impl From<io::Error> for FileError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<UrlError> for FileError {
    fn from(error: UrlError) -> Self {
        Self::Url(error)
    }
}

impl From<FileTransferException> for FileError {
    fn from(error: FileTransferException) -> Self {
        Self::Transfer(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display__not_absolute__mentions_location() {
        let error = UrlError::NotAbsolute("relative".to_owned());
        assert_eq!(error.to_string(), "Path not absolute or malformed: relative");
    }

    #[test]
    fn display__invalid_port__mentions_port() {
        let error = UrlError::InvalidPort("port".to_owned());
        assert_eq!(error.to_string(), "URL contains an invalid port: port");
    }

    #[test]
    fn display__invalid_decoding__mentions_input() {
        let error = UrlError::InvalidUrlDecoding("%ZZ".to_owned());
        assert!(error.to_string().contains("%ZZ"));
    }

    #[test]
    fn display__missing_file_handler__explains_problem() {
        assert_eq!(
            UrlError::MissingFileHandler.to_string(),
            "file scheme handler is not registered"
        );
    }

    #[test]
    fn display__parser_error__uses_java_message() {
        assert_eq!(UrlError::ParserError.to_string(), "URL parser error");
    }

    #[test]
    fn clone_and_eq__error__preserve_variant_and_value() {
        let error = UrlError::InvalidPort("x".to_owned());
        let copy = error.clone();
        assert_eq!(copy, error);
        assert!(format!("{error:?}").contains("InvalidPort"));
    }

    #[test]
    fn file_error__io__display_and_source() {
        let error = FileError::from(io::Error::new(io::ErrorKind::NotFound, "missing"));
        assert!(error.to_string().contains("missing"));
        assert!(std::error::Error::source(&error).is_some());
    }

    #[test]
    fn file_error__url__display_and_source() {
        let error = FileError::from(UrlError::ParserError);
        assert_eq!(error.to_string(), "URL parser error");
        assert!(std::error::Error::source(&error).is_some());
    }

    #[test]
    fn file_error__unsupported__display_without_source() {
        let error = FileError::UnsupportedOperation(crate::file::FileOperation::Rename);
        assert_eq!(error.to_string(), "unsupported file operation: RENAME");
        assert!(std::error::Error::source(&error).is_none());
    }

    #[test]
    fn file_error__transfer__display_and_source() {
        let error = FileError::from(mc_io::FileTransferException::new(
            mc_io::FileTransferError::ReadingSource,
        ));
        assert!(error.to_string().contains("READING_SOURCE"));
        assert!(std::error::Error::source(&error).is_some());
    }

    #[test]
    fn file_error__debug__contains_variant() {
        let error = FileError::UnsupportedOperation(crate::file::FileOperation::Delete);
        assert!(format!("{error:?}").contains("UnsupportedOperation"));
    }
}
