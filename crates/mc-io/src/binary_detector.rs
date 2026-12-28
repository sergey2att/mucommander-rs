//! Определение двоичных данных (`BinaryDetector`).
//!
//! Эвристика повторяет Java-оригинал: двоичными считаются данные, в которых
//! встречается байт `0x00`, кроме потоков с BOM UTF-16/UTF-32 (они заведомо
//! текстовые и содержат нулевые байты). UTF-8 BOM поглощается, как в
//! `BOMInputStream`, после чего остаток также проверяется на `0x00`.

use std::io::{self, Read};

use crate::bom::{Bom, UTF16_BE_BOM, UTF16_LE_BOM, UTF32_BE_BOM, UTF32_LE_BOM, detect_bom};
use crate::stream_utils::read_up_to;

/// Рекомендуемый объём данных для уверенного определения
/// (`BinaryDetector.RECOMMENDED_BYTE_SIZE`).
pub const RECOMMENDED_BYTE_SIZE: usize = 1024;

fn is_wide_text_bom(bom: &Bom) -> bool {
    *bom == UTF16_BE_BOM || *bom == UTF16_LE_BOM || *bom == UTF32_BE_BOM || *bom == UTF32_LE_BOM
}

/// Проверяет, считаются ли байты двоичными (`BinaryDetector.guessBinary(byte[])`).
///
/// Срез просматривается целиком; для ограничения объёма используйте
/// [`guess_binary_reader`].
#[must_use]
pub fn guess_binary(bytes: &[u8]) -> bool {
    if let Some(bom) = detect_bom(bytes) {
        if is_wide_text_bom(bom) {
            return false;
        }
        return bytes[bom.signature().len()..].contains(&0);
    }
    bytes.contains(&0)
}

/// Проверяет, считаются ли двоичными первые [`RECOMMENDED_BYTE_SIZE`] байт
/// потока (`BinaryDetector.guessBinary(InputStream)`).
///
/// Поток не закрывается и не позиционируется обратно.
///
/// # Errors
///
/// Ошибка чтения потока.
pub fn guess_binary_reader<R: Read + ?Sized>(reader: &mut R) -> io::Result<bool> {
    let mut buffer = [0u8; RECOMMENDED_BYTE_SIZE];
    let read = read_up_to(reader, &mut buffer)?;
    Ok(guess_binary(&buffer[..read]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct FailingReader;

    impl Read for FailingReader {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("read failed"))
        }
    }

    #[test]
    fn guess_binary__text_and_nul__detects_zero_byte() {
        assert!(!guess_binary(&[]));
        assert!(!guess_binary(b"plain text without zeros"));
        assert!(guess_binary(&[0x00]));
        assert!(guess_binary(b"text\0text"));
        assert!(guess_binary(&[b'a', b'b', 0x00]));
        // Только проверка на NUL: невалидный UTF-8 без нулей — «текст».
        assert!(!guess_binary(&[0xE9, 0xE0, 0xE8, 0xE0]));
    }

    #[test]
    fn guess_binary__utf16_and_utf32_bom__always_text() {
        assert!(!guess_binary(&[0xFE, 0xFF, 0x00, 0x41]));
        assert!(!guess_binary(&[0xFF, 0xFE, 0x41, 0x00]));
        assert!(!guess_binary(&[0x00, 0x00, 0xFE, 0xFF, 0x00, 0x00, 0x00, 0x41]));
        assert!(!guess_binary(&[0xFF, 0xFE, 0x00, 0x00, 0x41, 0x00, 0x00, 0x00]));
        assert!(!guess_binary(&[0xFF, 0xFE, 0x00, 0x00, 0x00]));
    }

    #[test]
    fn guess_binary__utf8_bom__scans_after_signature() {
        assert!(!guess_binary(&[0xEF, 0xBB, 0xBF, b'a']));
        assert!(guess_binary(&[0xEF, 0xBB, 0xBF, 0x00]));
        // Частичный BOM не поглощается и нулевой байт находится.
        assert!(guess_binary(&[0xEF, 0xBB, 0x00]));
        assert!(!guess_binary(&[0xEF, 0xBB, 0xBF]));
    }

    #[test]
    fn guess_binary_reader__reads_up_to_limit__and_propagates_errors() {
        let mut text = vec![b'a'; 2048];
        assert!(!guess_binary_reader(&mut Cursor::new(&text)).unwrap());
        text[1023] = 0;
        assert!(guess_binary_reader(&mut Cursor::new(&text)).unwrap());
        let mut cursor = Cursor::new(&text);
        assert!(guess_binary_reader(&mut cursor).unwrap());
        assert_eq!(cursor.position(), 1024);

        let mut late_nul = vec![b'a'; 1024];
        late_nul.push(0);
        assert!(!guess_binary_reader(&mut Cursor::new(late_nul)).unwrap());

        let error = guess_binary_reader(&mut FailingReader).unwrap_err();
        assert_eq!(error.to_string(), "read failed");
    }
}
