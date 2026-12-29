//! Ошибки charset-слоя (`mc-encoding`).

use std::fmt;

/// Ошибка разрешения имени кодировки или необратимого кодирования.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CharsetError {
    /// Кодировка с таким именем не поддерживается.
    Unsupported {
        /// Запрошенное имя кодировки.
        name: String,
    },
    /// Символ нельзя представить в кодировке (строгое кодирование).
    Unmappable {
        /// Каноническое имя кодировки.
        encoding: &'static str,
        /// Непредставимый символ.
        character: char,
    },
}

impl fmt::Display for CharsetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported { name } => write!(f, "unsupported charset: {name}"),
            Self::Unmappable { encoding, character } => {
                write!(f, "character U+{:04X} is unmappable in {encoding}", u32::from(*character))
            }
        }
    }
}

impl std::error::Error for CharsetError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_and_error__variants__describe_problem() {
        let unsupported = CharsetError::Unsupported { name: "NO-SUCH".to_owned() };
        assert_eq!(unsupported.to_string(), "unsupported charset: NO-SUCH");
        assert!(std::error::Error::source(&unsupported).is_none());
        let unmappable = CharsetError::Unmappable { encoding: "US-ASCII", character: 'Ж' };
        assert_eq!(unmappable.to_string(), "character U+0416 is unmappable in US-ASCII");
        assert_eq!(unmappable.clone(), unmappable);
        assert!(format!("{unmappable:?}").contains("Unmappable"));
    }
}
