//! Утилиты путей (`FileUtils`).

use std::borrow::Cow;

use unicode_normalization::{UnicodeNormalization, is_nfd};

/// Возвращает `path` в Unicode-нормализации NFD (`FileUtils.normalizeWithNFD`).
///
/// Если строка уже в NFD, возвращает её без выделения памяти
/// ([`Cow::Borrowed`]).
#[must_use]
pub fn normalize_with_nfd(path: &str) -> Cow<'_, str> {
    if is_nfd(path) { Cow::Borrowed(path) } else { Cow::Owned(path.nfd().collect()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_with_nfd__ascii__borrows_unchanged() {
        let normalized = normalize_with_nfd("plain/file.txt");
        assert!(matches!(normalized, Cow::Borrowed(_)));
        assert_eq!(normalized, "plain/file.txt");
    }

    #[test]
    fn normalize_with_nfd__already_nfd__borrows_unchanged() {
        let nfd = "e\u{0301}";
        let normalized = normalize_with_nfd(nfd);
        assert!(matches!(normalized, Cow::Borrowed(_)));
        assert_eq!(normalized, nfd);
    }

    #[test]
    fn normalize_with_nfd__composed__decomposes() {
        let normalized = normalize_with_nfd("caf\u{00E9}");
        assert!(matches!(normalized, Cow::Owned(_)));
        assert_eq!(normalized, "cafe\u{0301}");
    }

    #[test]
    fn normalize_with_nfd__hangul_syllable__decomposes_jamo() {
        let normalized = normalize_with_nfd("\u{D55C}");
        assert_eq!(normalized, "\u{1112}\u{1161}\u{11AB}");
    }
}
