//! Ошибки запуска и обслуживания внешних процессов (`mc-process`).

use std::fmt;
use std::io;

/// Ошибка запуска или обслуживания внешнего процесса.
#[derive(Debug)]
#[non_exhaustive]
pub enum ProcessError {
    /// Ошибка ввода-вывода: создание каналов, запуск процесса, запись в
    /// stdin.
    Io(io::Error),
    /// Пустой список токенов команды (в Java-оригинале `tokens[0]` в
    /// `ProcessRunner.execute` падал `ArrayIndexOutOfBoundsException`).
    EmptyCommand,
}

impl fmt::Display for ProcessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::EmptyCommand => f.write_str("empty command"),
        }
    }
}

impl std::error::Error for ProcessError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::EmptyCommand => None,
        }
    }
}

impl From<io::Error> for ProcessError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn display__variants__describes_error() {
        let io_error = ProcessError::from(io::Error::new(io::ErrorKind::NotFound, "gone"));
        assert_eq!(io_error.to_string(), "I/O error: gone");
        assert_eq!(ProcessError::EmptyCommand.to_string(), "empty command");
    }

    #[test]
    fn source__io__returns_cause_and_empty_command__none() {
        assert!(ProcessError::from(io::Error::other("boom")).source().is_some());
        assert!(ProcessError::EmptyCommand.source().is_none());
    }
}
