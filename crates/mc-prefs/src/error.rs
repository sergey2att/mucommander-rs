//! Ошибки настроек ([`PrefsError`]).

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use mc_conf::ConfIoError;

/// Ошибка работы с файлом настроек.
#[derive(Debug)]
#[non_exhaustive]
pub enum PrefsError {
    /// Ошибка ввода-вывода при открытии/создании файла.
    Io(io::Error),
    /// Ошибка разбора или сериализации конфигурации.
    Config(ConfIoError),
    /// Указанный путь является каталогом, а не файлом настроек.
    NotAFile(PathBuf),
}

impl fmt::Display for PrefsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::Config(error) => write!(f, "{error}"),
            Self::NotAFile(path) => write!(f, "Not a valid file: {}", path.display()),
        }
    }
}

impl std::error::Error for PrefsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Config(error) => Some(error),
            Self::NotAFile(_) => None,
        }
    }
}

impl From<io::Error> for PrefsError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ConfIoError> for PrefsError {
    fn from(error: ConfIoError) -> Self {
        Self::Config(error)
    }
}

/// Проверяет, что путь не является каталогом (как `MuConfigurationFile`:
/// `if (file.isBrowsable()) throw new FileNotFoundException(...)`).
pub(crate) fn validate_file(path: &Path) -> Result<(), PrefsError> {
    if path.is_dir() { Err(PrefsError::NotAFile(path.to_path_buf())) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    #[test]
    fn display__every_variant__prints_message() {
        let io = PrefsError::Io(io::Error::new(io::ErrorKind::NotFound, "gone"));
        assert_eq!(io.to_string(), "I/O error: gone");
        let config = PrefsError::Config(ConfIoError::Structure("bad".to_owned()));
        assert_eq!(config.to_string(), "bad");
        let not_file = PrefsError::NotAFile(PathBuf::from("/tmp/prefs.xml"));
        assert_eq!(not_file.to_string(), "Not a valid file: /tmp/prefs.xml");
    }

    #[test]
    fn source__variants__returns_inner_only_for_io_and_config() {
        let io = PrefsError::from(io::Error::other("x"));
        assert!(io.source().is_some());
        let config = PrefsError::from(ConfIoError::Writer("w".to_owned()));
        assert!(config.source().is_some());
        assert!(PrefsError::NotAFile(PathBuf::from("x")).source().is_none());
    }

    #[test]
    fn validate_file__missing_path__ok() {
        assert!(validate_file(Path::new("/no/such/mc-prefs-file.xml")).is_ok());
    }

    #[test]
    fn validate_file__directory__not_a_file() {
        let error = validate_file(Path::new("/")).expect_err("dir must be rejected");
        assert!(matches!(error, PrefsError::NotAFile(_)));
    }
}
