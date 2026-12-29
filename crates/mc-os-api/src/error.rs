//! Ошибки API интеграции с ОС (`DesktopInitialisationException` и ошибки
//! операций `DesktopOperation`).

use std::fmt;

use mc_command::CommandError;

/// Ошибка инициализации рабочего стола или выполнения desktop-операции.
#[derive(Debug)]
#[non_exhaustive]
pub enum DesktopError {
    /// Ошибка реестра команд/ассоциаций (`CommandException`/`CommandError`).
    Command(CommandError),
    /// Ошибка выполнения операции (аналог `IOException` в Java).
    Execution(String),
    /// Операция не поддерживается для данного окружения/файла
    /// (`UnsupportedOperationException`).
    Unsupported,
}

impl fmt::Display for DesktopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Command(error) => write!(f, "command error: {error}"),
            Self::Execution(message) => write!(f, "desktop operation failed: {message}"),
            Self::Unsupported => f.write_str("desktop operation is not supported"),
        }
    }
}

impl std::error::Error for DesktopError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Command(error) => Some(error),
            Self::Execution(_) | Self::Unsupported => None,
        }
    }
}

impl From<CommandError> for DesktopError {
    fn from(error: CommandError) -> Self {
        Self::Command(error)
    }
}
