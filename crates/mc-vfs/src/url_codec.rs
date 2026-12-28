//! `URLEncoder`/`URLDecoder` Java-оригинала для части URL (UTF-8).
//!
//! `encode` оставляет буквы, цифры и `. - * _`, пробел кодирует как `+`,
//! остальные байты — как `%XX` в верхнем регистре. `decode` превращает `+` в
//! пробел и раскодирует `%XX` в UTF-8 (невалидные последовательности
//! заменяются на `U+FFFD`, как в Java).

use crate::error::UrlError;

const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

/// Кодирует строку как `java.net.URLEncoder.encode(s, "UTF-8")`.
#[must_use]
pub fn encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'*' | b'_' => {
                out.push(char::from(byte));
            }
            b' ' => out.push('+'),
            other => {
                out.push('%');
                out.push(char::from(HEX_DIGITS[usize::from(other >> 4)]));
                out.push(char::from(HEX_DIGITS[usize::from(other & 0x0F)]));
            }
        }
    }
    out
}

/// Декодирует строку как `java.net.URLDecoder.decode(s, "UTF-8")`.
///
/// # Errors
///
/// Возвращает [`UrlError::InvalidUrlDecoding`] при неверной hex-паре или
/// оборванной последовательности `%`.
pub fn decode(input: &str) -> Result<String, UrlError> {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(' ');
                index += 1;
            }
            b'%' => {
                let mut decoded = Vec::new();
                while index + 2 < bytes.len() && bytes[index] == b'%' {
                    let Some(high) = hex_value(bytes[index + 1]) else {
                        return Err(UrlError::InvalidUrlDecoding(input.to_owned()));
                    };
                    let Some(low) = hex_value(bytes[index + 2]) else {
                        return Err(UrlError::InvalidUrlDecoding(input.to_owned()));
                    };
                    decoded.push((high << 4) | low);
                    index += 3;
                }
                if index < bytes.len() && bytes[index] == b'%' {
                    return Err(UrlError::InvalidUrlDecoding(input.to_owned()));
                }
                out.push_str(&String::from_utf8_lossy(&decoded));
            }
            _ => {
                let ch = input[index..].chars().next().unwrap_or(char::REPLACEMENT_CHARACTER);
                out.push(ch);
                index += ch.len_utf8().max(1);
            }
        }
    }
    Ok(out)
}

const fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode__safe_chars_and_space__matches_java() {
        assert_eq!(encode(":@&=+$,/?t%#[]"), "%3A%40%26%3D%2B%24%2C%2F%3Ft%25%23%5B%5D");
        assert_eq!(encode("hello world"), "hello+world");
        assert_eq!(encode("a b~c*d-e_f.g"), "a+b%7Ec*d-e_f.g");
    }

    #[test]
    fn encode__unicode__uses_utf8_bytes() {
        assert_eq!(encode("привет"), "%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82");
    }

    #[test]
    fn encode__empty__empty() {
        assert_eq!(encode(""), "");
    }

    #[test]
    fn decode__percent_and_plus__decodes_utf8() {
        assert_eq!(decode("%D0%BF+%D0%B0").expect("decode"), "п а");
        assert_eq!(
            decode("%3A%40%26%3D%2B%24%2C%2F%3Ft%25%23%5B%5D").expect("decode"),
            ":@&=+$,/?t%#[]"
        );
        assert_eq!(decode("plain").expect("decode"), "plain");
        assert_eq!(decode("").expect("decode"), "");
    }

    #[test]
    fn decode__lowercase_hex__decodes() {
        assert_eq!(decode("abc%2fd").expect("decode"), "abc/d");
    }

    #[test]
    fn decode__invalid_utf8__replaces_with_replacement_char() {
        assert_eq!(decode("%C3%28").expect("decode"), "\u{FFFD}(");
    }

    #[test]
    fn decode__bad_escape__err() {
        for input in ["%", "%4", "%ZZ", "%2G", "a%", "%%41", "%41%"] {
            let error = decode(input).expect_err("must fail");
            assert!(matches!(error, UrlError::InvalidUrlDecoding(_)), "{input}: {error:?}");
        }
    }

    #[test]
    fn decode__multibyte_literal_char__passes_through() {
        assert_eq!(decode("путь/%20x").expect("decode"), "путь/ x");
    }
}
