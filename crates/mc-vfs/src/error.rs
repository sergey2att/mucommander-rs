//! Ошибки разбора URL и локальных путей.

use std::fmt;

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
}
