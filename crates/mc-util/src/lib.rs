//! Базовые утилиты порта muCommander (`commons-util` без Swing-части).
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

/// Возвращает строку без ведущих и завершающих процедурных пробелов,
/// либо `None`, если после обрезки строка пуста.
///
/// # Examples
///
/// ```
/// use mc_util::non_blank;
///
/// assert_eq!(non_blank("  foo  "), Some("foo"));
/// assert_eq!(non_blank(" \t\n"), None);
/// ```
#[must_use]
pub fn non_blank(s: &str) -> Option<&str> {
    let trimmed = s.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_blank__padded_text__returns_trimmed() {
        assert_eq!(non_blank("  foo  "), Some("foo"));
    }

    #[test]
    fn non_blank__blank__returns_none() {
        assert_eq!(non_blank(" \t\n"), None);
        assert_eq!(non_blank(""), None);
    }
}
