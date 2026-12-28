//! Базовые утилиты порта muCommander (`commons-util` без Swing-части и
//! `commons-collections`).
//!
//! Модули повторяют назначение Java-классов, но используют идиомы Rust:
//! строковые функции — свободные функции модуля [`string`], кольцевой буфер —
//! `producer`/`consumer`-половины через [`CircularByteBuffer::split`],
//! LRU-кэш — один тип [`cache::LruCache`] вместо пары `LRUCache`/`FastLRUCache`.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod cache;
pub mod circular_buffer;
pub mod collections;
pub mod error;
pub mod locale;
pub mod string;
pub mod xml;

pub use circular_buffer::{CircularByteBuffer, CircularByteBufferReader, CircularByteBufferWriter};
pub use collections::Pair;
pub use error::BufferOverflowException;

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
