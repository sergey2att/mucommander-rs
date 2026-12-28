//! Очистка имён файлов для Windows (`WindowsFilenameSanitizer` Java-оригинала).
//!
//! Запрещённые в Windows символы (`<`, `>`, `:`, `"`, `/`, `\`, `|`, `?`, `*`,
//! обратная кавычка) заменяются на `_`.

/// Символы, недопустимые в именах файлов Windows.
const ILLEGAL_CHARS: [char; 10] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*', '`'];

/// Заменяет недопустимые в Windows символы на `_`
/// (`WindowsFilenameSanitizer.sanitizeFileName`).
#[must_use]
pub fn sanitize_windows_filename(input: &str) -> String {
    input.chars().map(|ch| if ILLEGAL_CHARS.contains(&ch) { '_' } else { ch }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_windows_filename__java_example__replaces_illegal_chars() {
        assert_eq!(
            sanitize_windows_filename("report<final>*version?.txt"),
            "report_final__version_.txt"
        );
    }

    #[test]
    fn sanitize_windows_filename__each_illegal_char__becomes_underscore() {
        assert_eq!(sanitize_windows_filename("<>:\"/\\|?*`"), "__________");
    }

    #[test]
    fn sanitize_windows_filename__legal_names__unchanged() {
        assert_eq!(sanitize_windows_filename(""), "");
        assert_eq!(sanitize_windows_filename("обычное_имя-1.txt"), "обычное_имя-1.txt");
        assert_eq!(sanitize_windows_filename("a b\tc"), "a b\tc");
    }
}
