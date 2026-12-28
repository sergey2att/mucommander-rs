//! Минимальное определение кодировки (`EncodingDetector`).
//!
//! Java-оригинал использует ICU4J (`CharsetDetector`) и умеет угадывать
//! десятки кодировок (`Shift_JIS`, `CP1251`, `KOI8-R` и т.д.). В порте ICU не
//! подключается: детектор детерминированно различает только Unicode-кодировки
//! из [`DETECTABLE_ENCODINGS`]:
//!
//! - BOM (`UTF-8`, `UTF-16BE/LE`, `UTF-32BE/LE`) — по сигнатуре;
//! - UTF-16 без BOM — простая эвристика по нулевым байтам в нечётных/чётных
//!   позициях (ASCII-доминирующий текст);
//! - иначе валидный UTF-8 (включая неполную многобайтовую последовательность
//!   на границе 4096 байт) → `UTF-8`; иначе `None`.
//!
//! Отличия от ICU: чистый ASCII классифицируется как `UTF-8` (ICU может
//! вернуть `ISO-8859-1`), однобайтовые и восточноазиатские кодировки не
//! распознаются (возвращается `None`) — расширение отложено в бэклог до
//! `mc-encoding`/просмотрщика. Как и в Java-оригинале, вход короче 4 байт
//! даёт `None` даже при наличии короткого BOM.

use std::io::{self, Read};

use crate::bom::detect_bom;
use crate::stream_utils::read_up_to;

/// Рекомендуемый максимум обрабатываемых байт
/// (`EncodingDetector.MAX_RECOMMENDED_BYTE_SIZE`).
pub const MAX_RECOMMENDED_BYTE_SIZE: usize = 4096;

/// Кодировки, которые может вернуть этот детектор
/// (`EncodingDetector.getDetectableEncodings`).
pub const DETECTABLE_ENCODINGS: &[&str] =
    &["UTF-8", "UTF-16BE", "UTF-16LE", "UTF-32BE", "UTF-32LE"];

const fn is_valid_utf8_prefix(bytes: &[u8]) -> bool {
    match std::str::from_utf8(bytes) {
        Ok(_) => true,
        Err(error) => error.error_len().is_none(),
    }
}

fn guess_utf16_without_bom(data: &[u8]) -> Option<&'static str> {
    let pairs = data.len() / 2;
    if pairs == 0 {
        return None;
    }
    let mut even_zeros = 0usize;
    let mut odd_zeros = 0usize;
    for (index, &byte) in data.iter().take(pairs * 2).enumerate() {
        if byte == 0 {
            if index % 2 == 0 {
                even_zeros += 1;
            } else {
                odd_zeros += 1;
            }
        }
    }
    if odd_zeros > even_zeros && odd_zeros * 2 >= pairs {
        Some("UTF-16LE")
    } else if even_zeros > odd_zeros && even_zeros * 2 >= pairs {
        Some("UTF-16BE")
    } else {
        None
    }
}

/// Пытается определить кодировку `bytes` (`EncodingDetector.detectEncoding(byte[])`).
///
/// Обрабатывается не более [`MAX_RECOMMENDED_BYTE_SIZE`] байт; `None` —
/// не удалось определить (мало данных или кодировка не Unicode).
#[must_use]
pub fn detect_encoding(bytes: &[u8]) -> Option<&'static str> {
    let len = bytes.len().min(MAX_RECOMMENDED_BYTE_SIZE);
    if len < 4 {
        return None;
    }
    let data = &bytes[..len];
    if let Some(bom) = detect_bom(data) {
        return Some(bom.encoding());
    }
    if let Some(guess) = guess_utf16_without_bom(data) {
        return Some(guess);
    }
    if is_valid_utf8_prefix(data) { Some("UTF-8") } else { None }
}

/// Пытается определить кодировку первых [`MAX_RECOMMENDED_BYTE_SIZE`] байт
/// потока (`EncodingDetector.detectEncoding(InputStream)`).
///
/// Поток не закрывается и не позиционируется обратно.
///
/// # Errors
///
/// Ошибка чтения потока.
pub fn detect_encoding_reader<R: Read + ?Sized>(
    reader: &mut R,
) -> io::Result<Option<&'static str>> {
    let mut buffer = [0u8; MAX_RECOMMENDED_BYTE_SIZE];
    let read = read_up_to(reader, &mut buffer)?;
    Ok(detect_encoding(&buffer[..read]))
}

/// Список кодировок, детектируемых этим минимальным детектором
/// (`EncodingDetector.getDetectableEncodings`).
#[must_use]
pub const fn detectable_encodings() -> &'static [&'static str] {
    DETECTABLE_ENCODINGS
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
    fn detect_encoding__short_input__returns_none() {
        assert_eq!(detect_encoding(&[]), None);
        assert_eq!(detect_encoding(b"abc"), None);
        // Даже короткий BOM UTF-16 не детектируется: как и в Java, len < 4.
        assert_eq!(detect_encoding(&[0xFF, 0xFE]), None);
    }

    #[test]
    fn detect_encoding__bom__returns_bom_encoding() {
        assert_eq!(detect_encoding(&[0xEF, 0xBB, 0xBF, b'a']), Some("UTF-8"));
        assert_eq!(detect_encoding(&[0xFE, 0xFF, 0x00, 0x41]), Some("UTF-16BE"));
        assert_eq!(detect_encoding(&[0xFF, 0xFE, 0x41, 0x00]), Some("UTF-16LE"));
        assert_eq!(detect_encoding(&[0x00, 0x00, 0xFE, 0xFF]), Some("UTF-32BE"));
        assert_eq!(detect_encoding(&[0xFF, 0xFE, 0x00, 0x00]), Some("UTF-32LE"));
    }

    #[test]
    fn detect_encoding__utf16_without_bom__uses_zero_byte_pattern() {
        assert_eq!(detect_encoding(&[b'A', 0x00, b'B', 0x00]), Some("UTF-16LE"));
        assert_eq!(detect_encoding(&[0x00, b'A', 0x00, b'B']), Some("UTF-16BE"));
        // Нулей нет — валидный ASCII/UTF-8.
        assert_eq!(detect_encoding(b"plain ascii"), Some("UTF-8"));
        // Смешанные нули без перевеса не дают UTF-16, а невалидный UTF-8 — None.
        assert_eq!(detect_encoding(&[0x00, 0x00, 0xFF, 0xFE]), None);
    }

    #[test]
    fn guess_utf16_without_bom__edge_cases__covered() {
        assert_eq!(guess_utf16_without_bom(&[]), None);
        assert_eq!(guess_utf16_without_bom(&[0x00, 0x00, 0x00, 0x00]), None);
        assert_eq!(guess_utf16_without_bom(&[0x41, 0x00, 0x42, 0x00, 0x43]), Some("UTF-16LE"));
        assert_eq!(guess_utf16_without_bom(&[0x00, 0x41, 0x00, 0x42, 0x43]), Some("UTF-16BE"));
    }

    #[test]
    fn detect_encoding__utf8__accepts_valid_and_rejects_invalid() {
        assert_eq!(detect_encoding("привет".as_bytes()), Some("UTF-8"));
        assert_eq!(detect_encoding(&[0xFF, 0x41, 0x41, 0x41]), None);
        // Неполная последовательность на границе 4096 допустима.
        let mut truncated = vec![b'a'; 4095];
        truncated.push(0xC3);
        truncated.push(0xA9);
        assert_eq!(detect_encoding(&truncated), Some("UTF-8"));
    }

    #[test]
    fn detect_encoding__len_limit__ignores_tail() {
        let mut data = vec![b'a'; MAX_RECOMMENDED_BYTE_SIZE];
        assert_eq!(detect_encoding(&data), Some("UTF-8"));
        data.extend_from_slice(&[0xFF, 0xFE, 0xFF, 0xFE]);
        assert_eq!(detect_encoding(&data), Some("UTF-8"));

        // BOM в самом начале всё ещё виден при длине > лимита.
        let mut with_bom = vec![0xFE, 0xFF, 0x00, b'A'];
        with_bom.resize(MAX_RECOMMENDED_BYTE_SIZE + 10, b'a');
        assert_eq!(detect_encoding(&with_bom), Some("UTF-16BE"));
    }

    #[test]
    fn detect_encoding_reader__reads_up_to_limit__and_propagates_errors() {
        let mut short = Cursor::new(b"abc".to_vec());
        assert_eq!(detect_encoding_reader(&mut short).unwrap(), None);

        let mut data = vec![b'a'; MAX_RECOMMENDED_BYTE_SIZE + 100];
        data[0] = 0xEF;
        data[1] = 0xBB;
        data[2] = 0xBF;
        let mut cursor = Cursor::new(data);
        assert_eq!(detect_encoding_reader(&mut cursor).unwrap(), Some("UTF-8"));
        assert_eq!(cursor.position(), MAX_RECOMMENDED_BYTE_SIZE as u64);

        let error = detect_encoding_reader(&mut FailingReader).unwrap_err();
        assert_eq!(error.to_string(), "read failed");
    }

    #[test]
    fn detectable_encodings__matches_const() {
        assert_eq!(detectable_encodings(), DETECTABLE_ENCODINGS);
        assert_eq!(detectable_encodings().len(), 5);
    }
}
