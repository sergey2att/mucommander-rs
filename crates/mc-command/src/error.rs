//! Ошибки `mc-command` (`CommandException` Java-оригинала).

use std::fmt;
use std::io;

use mc_filter::FilterError;

/// Ошибка построения/загрузки команд и ассоциаций.
#[derive(Debug)]
#[non_exhaustive]
pub enum CommandError {
    /// Ошибка ввода-вывода при чтении или записи файла настроек.
    Io(io::Error),
    /// Ошибка разбора XML (`commands.xml`/`associations.xml`).
    Xml(String),
    /// Ошибка разбора YAML (`commands.yaml`).
    Yaml(String),
    /// Команда с указанным alias не зарегистрирована (`"<alias> not found"`).
    UnknownCommand(String),
    /// Невалидное регулярное выражение в маске ассоциации.
    InvalidFilter(FilterError),
    /// Команда использует ключевое слово файла, но ничего не выбрано.
    NoSelectedFiles(String),
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::Xml(message) => write!(f, "XML error: {message}"),
            Self::Yaml(message) => write!(f, "YAML error: {message}"),
            Self::UnknownCommand(alias) => write!(f, "{alias} not found"),
            Self::InvalidFilter(error) => write!(f, "invalid file filter: {error}"),
            Self::NoSelectedFiles(alias) => {
                write!(f, "command '{alias}' requires selected files")
            }
        }
    }
}

impl std::error::Error for CommandError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::InvalidFilter(error) => Some(error),
            Self::Xml(_) | Self::Yaml(_) | Self::UnknownCommand(_) | Self::NoSelectedFiles(_) => {
                None
            }
        }
    }
}

impl From<io::Error> for CommandError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<FilterError> for CommandError {
    fn from(error: FilterError) -> Self {
        Self::InvalidFilter(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    fn bad_filter() -> FilterError {
        mc_filter::StringFilter::regex(mc_filter::Criterion::Name, "(", true, false)
            .expect_err("regex must be invalid")
    }

    #[test]
    fn display__variants__describes_error() {
        assert_eq!(
            CommandError::Io(io::Error::new(io::ErrorKind::NotFound, "gone")).to_string(),
            "I/O error: gone"
        );
        assert_eq!(CommandError::Xml("bad".to_owned()).to_string(), "XML error: bad");
        assert_eq!(CommandError::Yaml("bad".to_owned()).to_string(), "YAML error: bad");
        assert_eq!(CommandError::UnknownCommand("x".to_owned()).to_string(), "x not found");
        assert_eq!(
            CommandError::NoSelectedFiles("edit".to_owned()).to_string(),
            "command 'edit' requires selected files"
        );
        let filter = bad_filter();
        let message = CommandError::InvalidFilter(filter).to_string();
        assert!(message.starts_with("invalid file filter: invalid regular expression '(':"));
        assert!(message.contains("unclosed group"));
    }

    #[test]
    fn source__io_and_filter__returns_cause() {
        let io_error = CommandError::from(io::Error::other("boom"));
        assert!(io_error.source().is_some());
        let filter = CommandError::InvalidFilter(bad_filter());
        assert!(filter.source().is_some());
        assert!(CommandError::Xml("x".to_owned()).source().is_none());
        assert!(CommandError::Yaml("x".to_owned()).source().is_none());
        assert!(CommandError::UnknownCommand("x".to_owned()).source().is_none());
        assert!(CommandError::NoSelectedFiles("x".to_owned()).source().is_none());
    }
}
