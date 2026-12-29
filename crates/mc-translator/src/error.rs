//! Ошибки загрузки словарей (`mc-translator`).

use std::fmt;

use mc_conf::ConfIoError;

/// Ошибка загрузки встроенного словаря или `languages.properties`.
#[derive(Debug)]
#[non_exhaustive]
pub enum TranslatorError {
    /// Встроенный `.properties`-ресурс не разобран.
    Properties {
        /// Имя встроенного файла ресурса.
        file: &'static str,
        /// Ошибка парсера `.properties` с номером строки.
        source: ConfIoError,
    },
}

impl fmt::Display for TranslatorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Properties { file, source } => {
                write!(f, "failed to parse translation resource {file}: {source}")
            }
        }
    }
}

impl std::error::Error for TranslatorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Properties { source, .. } => Some(source),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    #[test]
    fn display_and_source__properties__mentions_file_and_line() {
        let source = mc_conf::parse_properties("a=\\u00ZZ").expect_err("malformed");
        let error = TranslatorError::Properties { file: "dictionary.properties", source };
        assert!(
            error
                .to_string()
                .starts_with("failed to parse translation resource dictionary.properties:")
        );
        assert!(error.source().is_some());
    }
}
