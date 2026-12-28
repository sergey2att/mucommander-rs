//! Ошибки разбора и доступа к значениям конфигурации.

use std::fmt;

/// Ошибка преобразования значения конфигурации.
///
/// Соответствует `NumberFormatException` и `IndexOutOfBoundsException`
/// Java-оригинала (`ConfigurationSection.getValue`, `ValueList.valueAt`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConfError {
    /// Индекс выходит за пределы списка значений.
    IndexOutOfBounds {
        /// Запрошенный индекс.
        index: usize,
        /// Длина списка.
        len: usize,
    },
    /// Строку не удалось разобрать как целое (`i32`/`i64`).
    InvalidInteger(String),
    /// Строку не удалось разобрать как число с плавающей точкой (`f32`/`f64`).
    InvalidFloat(String),
}

impl fmt::Display for ConfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IndexOutOfBounds { index, len } => {
                write!(f, "index {index} out of bounds for list of length {len}")
            }
            Self::InvalidInteger(value) => write!(f, "invalid integer value: {value:?}"),
            Self::InvalidFloat(value) => write!(f, "invalid float value: {value:?}"),
        }
    }
}

impl std::error::Error for ConfError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display__index_out_of_bounds__mentions_index_and_len() {
        let error = ConfError::IndexOutOfBounds { index: 3, len: 2 };
        assert_eq!(error.to_string(), "index 3 out of bounds for list of length 2");
    }

    #[test]
    fn display__invalid_integer__mentions_value() {
        let error = ConfError::InvalidInteger("abc".to_owned());
        assert_eq!(error.to_string(), "invalid integer value: \"abc\"");
    }

    #[test]
    fn display__invalid_float__mentions_value() {
        let error = ConfError::InvalidFloat("x.y".to_owned());
        assert_eq!(error.to_string(), "invalid float value: \"x.y\"");
    }

    #[test]
    fn clone_and_debug__error__preserve_value() {
        let error = ConfError::InvalidInteger("7x".to_owned());
        let copy = error.clone();
        assert_eq!(copy, error);
        assert!(format!("{error:?}").contains("InvalidInteger"));
    }
}
