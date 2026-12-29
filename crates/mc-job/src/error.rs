//! Ошибки задания (`FileJobException`).

use std::fmt;

/// Исключение `FileJobException` Java-оригинала: причина ошибки операции.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileJobException {
    /// Не удалось открыть источник (`CANNOT_OPEN_SOURCE = 1`).
    CannotOpenSource,
    /// Не удалось открыть приёмник (`CANNOT_OPEN_DESTINATION = 2`).
    CannotOpenDestination,
    /// Ошибка во время передачи (`ERROR_WHILE_TRANSFERRING = 3`).
    ErrorWhileTransferring,
}

impl FileJobException {
    /// Числовой код причины, как `getReason()` в Java-оригинале.
    #[must_use]
    pub const fn reason(self) -> i32 {
        match self {
            Self::CannotOpenSource => 1,
            Self::CannotOpenDestination => 2,
            Self::ErrorWhileTransferring => 3,
        }
    }

    /// Восстанавливает исключение по числовому коду (`new FileJobException(int)`).
    #[must_use]
    pub const fn from_reason(reason: i32) -> Option<Self> {
        match reason {
            1 => Some(Self::CannotOpenSource),
            2 => Some(Self::CannotOpenDestination),
            3 => Some(Self::ErrorWhileTransferring),
            _ => None,
        }
    }
}

impl fmt::Display for FileJobException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CannotOpenSource => f.write_str("cannot open source"),
            Self::CannotOpenDestination => f.write_str("cannot open destination"),
            Self::ErrorWhileTransferring => f.write_str("error while transferring"),
        }
    }
}

impl std::error::Error for FileJobException {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reason_and_from_reason__constants__round_trip() {
        let all = [
            FileJobException::CannotOpenSource,
            FileJobException::CannotOpenDestination,
            FileJobException::ErrorWhileTransferring,
        ];
        for (index, error) in all.into_iter().enumerate() {
            let code = i32::try_from(index + 1).expect("code");
            assert_eq!(error.reason(), code);
            assert_eq!(FileJobException::from_reason(code), Some(error));
        }
        assert_eq!(FileJobException::from_reason(0), None);
        assert_eq!(FileJobException::from_reason(4), None);
    }

    #[test]
    fn display__every_reason__describes_error() {
        assert_eq!(FileJobException::CannotOpenSource.to_string(), "cannot open source");
        assert_eq!(FileJobException::CannotOpenDestination.to_string(), "cannot open destination");
        assert_eq!(
            FileJobException::ErrorWhileTransferring.to_string(),
            "error while transferring"
        );
    }
}
