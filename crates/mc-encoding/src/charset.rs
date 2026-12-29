//! Charset-слой: имена кодировок, декодирование и кодирование строк.
//!
//! Замена `java.nio.charset.Charset` в объёме, нужном порту:
//!
//! - [`Charset::for_name`] понимает имена и алиасы Java (`UTF-8`, `UTF-16`,
//!   `ISO-8859-1`, `windows-1252`, `KOI8-R`, `Big5`, `GB18030`, `EUC-KR`,
//!   `Shift_JIS`, `ISO-2022-JP`, `EUC-JP`) и legacy-кодировки из WHATWG
//!   Encoding Standard через `encoding_rs`;
//! - `UTF-16` (generic) — BOM-aware: `FE FF`/`FF FE` определяют порядок байт и
//!   поглощаются, без BOM используется big-endian (как `Charset.forName("UTF-16")`);
//!   `UTF-16BE`/`UTF-16LE` BOM не поглощают;
//! - `ISO-8859-1` и `US-ASCII` реализованы точно по Java (`ISO-8859-1` — прямое
//!   отображение байт ↔ U+0000..U+00FF, не windows-1252);
//! - декодирование заменяет битые последовательности на `U+FFFD`, кодирование
//!   заменяет непредставимые символы на `?` (как `String(byte[], charset)` и
//!   `String.getBytes(charset)`), строгие варианты возвращают [`CharsetError`];
//! - в `windows-1252` неопределённые байты `0x81/0x8D/0x8F/0x90/0x9D`
//!   декодируются в `U+FFFD`, как в Java (WHATWG-таблица `encoding_rs` даёт
//!   управляющие C1-символы).

use encoding_rs::{
    BIG5, EUC_JP, EUC_KR, EncoderResult, Encoding, GB18030, GBK, IBM866, ISO_2022_JP, ISO_8859_2,
    ISO_8859_3, ISO_8859_4, ISO_8859_5, ISO_8859_6, ISO_8859_7, ISO_8859_8, ISO_8859_8_I,
    ISO_8859_10, ISO_8859_13, ISO_8859_14, ISO_8859_15, ISO_8859_16, KOI8_R, KOI8_U, MACINTOSH,
    SHIFT_JIS, UTF_8, WINDOWS_874, WINDOWS_1250, WINDOWS_1251, WINDOWS_1252, WINDOWS_1253,
    WINDOWS_1254, WINDOWS_1255, WINDOWS_1256, WINDOWS_1257, WINDOWS_1258, X_MAC_CYRILLIC,
    X_USER_DEFINED,
};

use crate::error::CharsetError;

/// Кодировка текста (`java.nio.charset.Charset`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Charset {
    kind: CharsetKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharsetKind {
    Utf16,
    Utf16Le,
    Utf16Be,
    Latin1,
    Ascii,
    Legacy(&'static Encoding),
}

/// Legacy-кодировки `encoding_rs` (все, кроме `REPLACEMENT` и собственных
/// универсальных кодировок). Список используется для
/// [`available_charsets`].
const LEGACY_ENCODINGS: [&Encoding; 37] = [
    BIG5,
    EUC_JP,
    EUC_KR,
    GBK,
    IBM866,
    ISO_2022_JP,
    ISO_8859_10,
    ISO_8859_13,
    ISO_8859_14,
    ISO_8859_15,
    ISO_8859_16,
    ISO_8859_2,
    ISO_8859_3,
    ISO_8859_4,
    ISO_8859_5,
    ISO_8859_6,
    ISO_8859_7,
    ISO_8859_8,
    ISO_8859_8_I,
    KOI8_R,
    KOI8_U,
    SHIFT_JIS,
    GB18030,
    MACINTOSH,
    WINDOWS_1250,
    WINDOWS_1251,
    WINDOWS_1253,
    WINDOWS_1254,
    WINDOWS_1255,
    WINDOWS_1256,
    WINDOWS_1257,
    WINDOWS_1258,
    WINDOWS_874,
    X_MAC_CYRILLIC,
    X_USER_DEFINED,
    UTF_8,
    WINDOWS_1252,
];

impl Charset {
    /// Разрешает имя или алиас кодировки (`Charset.forName`/`isSupported`).
    ///
    /// Возвращает `None` для неизвестных имён и для WHATWG-метки `replacement`
    /// (у Java такой кодировки нет).
    #[must_use]
    pub fn for_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        let kind = match lower.as_str() {
            "utf-16" | "utf16" | "utf_16" | "unicode" | "unicodebig" => CharsetKind::Utf16,
            "utf-16le" | "utf16le" | "utf_16le" | "unicodelittleunmarked" => CharsetKind::Utf16Le,
            "utf-16be" | "utf16be" | "utf_16be" | "unicodebigunmarked" => CharsetKind::Utf16Be,
            "iso-8859-1" | "iso8859-1" | "iso8859_1" | "iso_8859-1" | "iso_8859_1"
            | "iso_8859-1:1987" | "iso88591" | "8859_1" | "819" | "cp819" | "ibm819"
            | "ibm-819" | "l1" | "latin1" | "csisolatin1" | "iso-ir-100" => CharsetKind::Latin1,
            "us-ascii" | "ascii" | "ansi_x3.4-1968" | "ansi_x3.4-1986" | "iso646-us"
            | "iso_646.irv:1991" | "iso_646.irv:1983" | "csascii" | "ibm367" | "cp367"
            | "ascii7" | "iso-ir-6" | "us" | "646" => CharsetKind::Ascii,
            _ => {
                let encoding = Encoding::for_label_no_replacement(name.as_bytes())?;
                if encoding == UTF_8 {
                    CharsetKind::Legacy(encoding)
                } else if encoding == encoding_rs::UTF_16LE {
                    CharsetKind::Utf16Le
                } else if encoding == encoding_rs::UTF_16BE {
                    CharsetKind::Utf16Be
                } else {
                    CharsetKind::Legacy(encoding)
                }
            }
        };
        Some(Self { kind })
    }

    /// `true`, если имя кодировки поддерживается (нестрогий аналог
    /// `Charset.isSupported`).
    #[must_use]
    pub fn is_supported(name: &str) -> bool {
        Self::for_name(name).is_some()
    }

    /// Каноническое имя кодировки (`Charset.name`).
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self.kind {
            CharsetKind::Utf16 => "UTF-16",
            CharsetKind::Utf16Le => "UTF-16LE",
            CharsetKind::Utf16Be => "UTF-16BE",
            CharsetKind::Latin1 => "ISO-8859-1",
            CharsetKind::Ascii => "US-ASCII",
            CharsetKind::Legacy(encoding) => canonical_name(encoding),
        }
    }

    /// Декодирует байты в строку с заменой битых последовательностей на
    /// `U+FFFD` (`new String(bytes, charset)`).
    #[must_use]
    pub fn decode(&self, bytes: &[u8]) -> String {
        match self.kind {
            CharsetKind::Utf16 => decode_utf16(bytes, None),
            CharsetKind::Utf16Le => decode_utf16(bytes, Some(true)),
            CharsetKind::Utf16Be => decode_utf16(bytes, Some(false)),
            CharsetKind::Latin1 => bytes.iter().map(|&byte| char::from(byte)).collect(),
            CharsetKind::Ascii => bytes
                .iter()
                .map(|&byte| if byte <= 0x7F { char::from(byte) } else { '\u{FFFD}' })
                .collect(),
            CharsetKind::Legacy(encoding) => {
                let (text, _) = encoding.decode_without_bom_handling(bytes);
                if encoding == WINDOWS_1252 {
                    text.chars()
                        .map(|ch| {
                            if matches!(
                                ch,
                                '\u{0081}' | '\u{008D}' | '\u{008F}' | '\u{0090}' | '\u{009D}'
                            ) {
                                '\u{FFFD}'
                            } else {
                                ch
                            }
                        })
                        .collect()
                } else {
                    text.into_owned()
                }
            }
        }
    }

    /// Кодирует строку с заменой непредставимых символов на `?`
    /// (`String.getBytes(charset)`).
    #[must_use]
    pub fn encode(&self, text: &str) -> Vec<u8> {
        let mut out = Vec::new();
        let _ = self.encode_into(text, &mut out, false);
        out
    }

    /// Строгое кодирование: непредставимый символ — ошибка
    /// [`CharsetError::Unmappable`].
    ///
    /// # Errors
    ///
    /// [`CharsetError::Unmappable`], если кодировка не может представить символ.
    pub fn encode_strict(&self, text: &str) -> Result<Vec<u8>, CharsetError> {
        let mut out = Vec::new();
        self.encode_into(text, &mut out, true)?;
        Ok(out)
    }

    fn encode_into(&self, text: &str, out: &mut Vec<u8>, strict: bool) -> Result<(), CharsetError> {
        match self.kind {
            CharsetKind::Utf16 => {
                out.extend_from_slice(&[0xFE, 0xFF]);
                for unit in text.encode_utf16() {
                    out.extend_from_slice(&unit.to_be_bytes());
                }
                Ok(())
            }
            CharsetKind::Utf16Le => {
                for unit in text.encode_utf16() {
                    out.extend_from_slice(&unit.to_le_bytes());
                }
                Ok(())
            }
            CharsetKind::Utf16Be => {
                for unit in text.encode_utf16() {
                    out.extend_from_slice(&unit.to_be_bytes());
                }
                Ok(())
            }
            CharsetKind::Latin1 => {
                for ch in text.chars() {
                    if let Ok(byte) = u8::try_from(u32::from(ch)) {
                        out.push(byte);
                    } else if strict {
                        return Err(CharsetError::Unmappable {
                            encoding: "ISO-8859-1",
                            character: ch,
                        });
                    } else {
                        out.push(b'?');
                    }
                }
                Ok(())
            }
            CharsetKind::Ascii => {
                for ch in text.chars() {
                    if ch.is_ascii() {
                        out.push(u8::try_from(u32::from(ch)).unwrap_or(b'?'));
                    } else if strict {
                        return Err(CharsetError::Unmappable {
                            encoding: "US-ASCII",
                            character: ch,
                        });
                    } else {
                        out.push(b'?');
                    }
                }
                Ok(())
            }
            CharsetKind::Legacy(encoding) => encode_legacy(encoding, text, out, strict),
        }
    }
}

fn canonical_name(encoding: &'static Encoding) -> &'static str {
    match encoding.name() {
        "gb18030" => "GB18030",
        name => name,
    }
}

fn encode_legacy(
    encoding: &'static Encoding,
    text: &str,
    out: &mut Vec<u8>,
    strict: bool,
) -> Result<(), CharsetError> {
    let mut encoder = encoding.new_encoder();
    let mut remaining = text;
    loop {
        let mut buffer = [0_u8; 1024];
        let (result, read, written) =
            encoder.encode_from_utf8_without_replacement(remaining, &mut buffer, true);
        out.extend_from_slice(&buffer[..written]);
        remaining = &remaining[read..];
        match result {
            EncoderResult::InputEmpty => return Ok(()),
            EncoderResult::OutputFull => {}
            EncoderResult::Unmappable(character) => {
                if strict {
                    return Err(CharsetError::Unmappable {
                        encoding: canonical_name(encoding),
                        character,
                    });
                }
                out.push(b'?');
            }
        }
    }
}

fn decode_utf16(bytes: &[u8], little_endian: Option<bool>) -> String {
    let (little, data) = little_endian.map_or_else(
        || {
            if bytes.starts_with(&[0xFE, 0xFF]) {
                (false, &bytes[2..])
            } else if bytes.starts_with(&[0xFF, 0xFE]) {
                (true, &bytes[2..])
            } else {
                (false, bytes)
            }
        },
        |little| (little, bytes),
    );
    let (chunks, remainder) = data.as_chunks::<2>();
    let units: Vec<u16> = chunks
        .iter()
        .map(|&pair| if little { u16::from_le_bytes(pair) } else { u16::from_be_bytes(pair) })
        .collect();
    let mut out = String::new();
    for decoded in char::decode_utf16(units) {
        out.push(decoded.unwrap_or('\u{FFFD}'));
    }
    if !remainder.is_empty() {
        out.push('\u{FFFD}');
    }
    out
}

/// Список канонических имён поддерживаемых кодировок в лексикографическом
/// порядке (`Charset.availableCharsets().keySet()` в объёме `encoding_rs`).
///
/// Отличается от JDK: доступны WHATWG-кодировки плюс собственные `UTF-16`,
/// `ISO-8859-1` и `US-ASCII`; экзотические charset'ы JVM (например, `IBM*`,
/// `TIS-620`) отсутствуют.
#[must_use]
pub fn available_charsets() -> Vec<&'static str> {
    let mut names = std::collections::BTreeSet::new();
    names.insert("UTF-16");
    names.insert("ISO-8859-1");
    names.insert("US-ASCII");
    names.insert("UTF-16LE");
    names.insert("UTF-16BE");
    for encoding in LEGACY_ENCODINGS {
        names.insert(canonical_name(encoding));
    }
    names.into_iter().collect()
}

/// Декодирует байты кодировкой с указанным именем.
///
/// # Errors
///
/// [`CharsetError::Unsupported`] для неизвестного имени кодировки.
pub fn decode(bytes: &[u8], charset: &str) -> Result<String, CharsetError> {
    let charset = Charset::for_name(charset)
        .ok_or_else(|| CharsetError::Unsupported { name: charset.to_owned() })?;
    Ok(charset.decode(bytes))
}

/// Кодирует строку кодировкой с указанным именем (замена на `?`).
///
/// # Errors
///
/// [`CharsetError::Unsupported`] для неизвестного имени кодировки.
pub fn encode(text: &str, charset: &str) -> Result<Vec<u8>, CharsetError> {
    let charset = Charset::for_name(charset)
        .ok_or_else(|| CharsetError::Unsupported { name: charset.to_owned() })?;
    Ok(charset.encode(text))
}

/// Перекодирует байты из одной кодировки в другую через Unicode.
///
/// # Errors
///
/// [`CharsetError::Unsupported`], если исходная или целевая кодировка
/// неизвестна.
pub fn transcode(bytes: &[u8], from: &str, to: &str) -> Result<Vec<u8>, CharsetError> {
    let from = Charset::for_name(from)
        .ok_or_else(|| CharsetError::Unsupported { name: from.to_owned() })?;
    let to =
        Charset::for_name(to).ok_or_else(|| CharsetError::Unsupported { name: to.to_owned() })?;
    Ok(to.encode(&from.decode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        use std::fmt::Write as _;
        let mut out = String::with_capacity(bytes.len() * 2);
        for byte in bytes {
            let _ = write!(out, "{byte:02x}");
        }
        out
    }

    #[test]
    fn for_name__default_encodings_aliases_and_unknown__resolved() {
        for name in [
            "UTF-8",
            "UTF-16",
            "ISO-8859-1",
            "windows-1252",
            "KOI8-R",
            "Big5",
            "GB18030",
            "EUC-KR",
            "Shift_JIS",
            "ISO-2022-JP",
            "EUC-JP",
        ] {
            assert!(Charset::is_supported(name), "{name}");
            assert!(Charset::for_name(name).is_some(), "{name}");
        }
        assert_eq!(Charset::for_name("latin1").expect("latin1").name(), "ISO-8859-1");
        assert_eq!(Charset::for_name("UTF_16").expect("utf16").name(), "UTF-16");
        assert_eq!(Charset::for_name("gb18030").expect("gb18030").name(), "GB18030");
        assert_eq!(Charset::for_name("utf16le").expect("le").name(), "UTF-16LE");
        assert_eq!(Charset::for_name("ucs-2").expect("ucs-2").name(), "UTF-16LE");
        assert_eq!(Charset::for_name("unicodefffe").expect("be").name(), "UTF-16BE");
        assert_eq!(Charset::for_name("us-ascii").expect("ascii").name(), "US-ASCII");
        assert!(Charset::for_name("NO-SUCH").is_none());
        assert!(Charset::for_name("").is_none());
        assert!(Charset::for_name("hz-gb-2312").is_none());
        assert!(!Charset::is_supported("NO-SUCH"));
    }

    #[test]
    fn available_charsets__sorted_unique_and_contains_defaults() {
        let names = available_charsets();
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
        for name in crate::preferences::DEFAULT_PREFERRED_ENCODINGS {
            assert!(names.contains(&name), "missing {name}");
        }
        assert!(names.contains(&"UTF-16"));
        assert!(names.contains(&"ISO-8859-1"));
        assert!(!names.contains(&"replacement"));
        assert!(!names.contains(&"gb18030"));
    }

    #[test]
    fn decode_and_encode__java_samples__match_bytes() {
        let samples: &[(&str, &str, &str)] = &[
            ("UTF-8", "Привет", "d09fd180d0b8d0b2d0b5d182"),
            ("UTF-8", "A\u{20AC}B\u{80}", "41e282ac42c280"),
            ("UTF-16", "hello", "feff00680065006c006c006f"),
            ("UTF-16", "日本語", "feff65e5672c8a9e"),
            ("UTF-16LE", "hello", "680065006c006c006f00"),
            ("UTF-16BE", "€", "20ac"),
            ("ISO-8859-1", "café", "636166e9"),
            ("ISO-8859-1", "A\u{80}", "4180"),
            ("windows-1252", "€", "80"),
            ("windows-1252", "café", "636166e9"),
            ("KOI8-R", "Привет", "f0d2c9d7c5d4"),
        ];
        for (encoding, text, expected) in samples {
            let charset = Charset::for_name(encoding).expect("charset");
            assert_eq!(hex(&charset.encode(text)), *expected, "encode {encoding} {text:?}");
            let bytes: Vec<u8> = (0..expected.len() / 2)
                .map(|i| u8::from_str_radix(&expected[i * 2..i * 2 + 2], 16).expect("hex"))
                .collect();
            assert_eq!(charset.decode(&bytes), *text, "decode {encoding} {text:?}");
        }
    }

    #[test]
    fn encode__unmappable_characters__replaced_with_question_mark() {
        let checks: &[(&str, &str, &[u8])] = &[
            ("ISO-8859-1", "Привет", b"??????"),
            ("ISO-8859-1", "€", b"?"),
            ("US-ASCII", "café", b"caf?"),
            ("KOI8-R", "café", b"caf?"),
            ("windows-1252", "€", &[0x80]),
        ];
        for (encoding, text, expected) in checks {
            let charset = Charset::for_name(encoding).expect("charset");
            assert_eq!(charset.encode(text), *expected, "{encoding} {text:?}");
        }
    }

    #[test]
    fn decode__invalid_sequences_and_bom__match_java() {
        let utf16 = Charset::for_name("UTF-16").expect("utf16");
        assert_eq!(utf16.decode(&[0x80]), "\u{FFFD}");
        assert_eq!(utf16.decode(&[0xFE, 0xFF]), "");
        assert_eq!(utf16.decode(&[0xFE, 0xFF, 0, 0x41]), "A");
        assert_eq!(utf16.decode(&[0xFF, 0xFE, 0x41, 0]), "A");
        assert_eq!(utf16.decode(&[0, 0x41]), "A");
        assert_eq!(utf16.decode(&[0xD8, 0]), "\u{FFFD}");
        let le = Charset::for_name("UTF-16LE").expect("le");
        assert_eq!(le.decode(&[0xFF, 0xFE]), "\u{FEFF}");
        assert_eq!(le.decode(&[0x41, 0, 0xFF]), "A\u{FFFD}");
        let be = Charset::for_name("UTF-16BE").expect("be");
        assert_eq!(be.decode(&[0xFE, 0xFF]), "\u{FEFF}");
        let latin1 = Charset::for_name("ISO-8859-1").expect("latin1");
        assert_eq!(latin1.decode(&[0x80, 0xFF]), "\u{80}ÿ");
        let ascii = Charset::for_name("US-ASCII").expect("ascii");
        assert_eq!(ascii.decode(&[0x80, 0x41]), "\u{FFFD}A");
        let win = Charset::for_name("windows-1252").expect("win");
        assert_eq!(win.decode(&[0x80]), "€");
        assert_eq!(
            win.decode(&[0x81, 0x8D, 0x8F, 0x90, 0x9D]),
            "\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}"
        );
        let utf8 = Charset::for_name("UTF-8").expect("utf8");
        assert_eq!(utf8.decode(&[0xC3, 0x28]), "\u{FFFD}(");
    }

    #[test]
    fn encode_strict__unmappable_and_mappable__errors_or_bytes() {
        let ascii = Charset::for_name("US-ASCII").expect("ascii");
        assert_eq!(ascii.encode_strict("abc").expect("strict"), b"abc");
        assert_eq!(
            ascii.encode_strict("é").expect_err("unmappable"),
            CharsetError::Unmappable { encoding: "US-ASCII", character: 'é' }
        );
        let latin1 = Charset::for_name("ISO-8859-1").expect("latin1");
        assert_eq!(latin1.encode_strict("ÿ").expect("strict"), vec![0xFF]);
        assert_eq!(
            latin1.encode_strict("Ж").expect_err("unmappable"),
            CharsetError::Unmappable { encoding: "ISO-8859-1", character: 'Ж' }
        );
        let koi = Charset::for_name("KOI8-R").expect("koi");
        assert_eq!(koi.encode_strict("Привет").expect("strict"), koi.encode("Привет"));
        assert_eq!(
            koi.encode_strict("€").expect_err("unmappable"),
            CharsetError::Unmappable { encoding: "KOI8-R", character: '€' }
        );
        assert_eq!(koi.encode("café"), b"caf?");
        let big = Charset::for_name("Big5").expect("big5");
        assert!(big.encode_strict("日本語").is_ok());
        assert!(big.encode_strict("😀").is_err());
    }

    #[test]
    fn decode_and_encode_helpers_and_transcode__match_charset_methods() {
        assert_eq!(decode(&[0xC0, 0xC1], "KOI8-R").expect("decode"), "юа");
        assert_eq!(encode("юа", "KOI8-R").expect("encode"), vec![0xC0, 0xC1]);
        assert_eq!(
            transcode(&[0xC0, 0xC1], "KOI8-R", "UTF-8").expect("transcode"),
            "юа".as_bytes()
        );
        assert_eq!(
            decode(&[], "NO-SUCH").expect_err("unsupported"),
            CharsetError::Unsupported { name: "NO-SUCH".to_owned() }
        );
        assert_eq!(
            encode("x", "NO-SUCH").expect_err("unsupported"),
            CharsetError::Unsupported { name: "NO-SUCH".to_owned() }
        );
        assert_eq!(
            transcode(&[], "NO-SUCH", "UTF-8").expect_err("unsupported"),
            CharsetError::Unsupported { name: "NO-SUCH".to_owned() }
        );
        assert_eq!(
            transcode(&[], "UTF-8", "NO-SUCH").expect_err("unsupported"),
            CharsetError::Unsupported { name: "NO-SUCH".to_owned() }
        );
    }

    #[test]
    fn encode_legacy__large_text__refills_encoder_output() {
        let charset = Charset::for_name("Shift_JIS").expect("shift_jis");
        let text = "日本語".repeat(600);
        let encoded = charset.encode(&text);
        assert_eq!(encoded.len(), 600 * 6);
        assert_eq!(charset.decode(&encoded), text);
        let big5 = Charset::for_name("Big5").expect("big5");
        let text = "日本語".repeat(600);
        let encoded = big5.encode(&text);
        assert_eq!(big5.decode(&encoded), text);
    }

    #[test]
    fn decode_utf16__endianness_and_trailing_byte__handled() {
        assert_eq!(decode_utf16(&[0x00, 0x41], Some(true)), "\u{4100}");
        assert_eq!(decode_utf16(&[0x00, 0x41], Some(false)), "A");
        assert_eq!(decode_utf16(&[0xFE, 0xFF, 0x00, 0x41], None), "A");
        assert_eq!(decode_utf16(&[0xFF, 0xFE, 0x41, 0x00], None), "A");
        assert_eq!(decode_utf16(&[0x00, 0x41, 0x00], None), "A\u{FFFD}");
        assert_eq!(decode_utf16(&[0xD8, 0x00], None), "\u{FFFD}");
        assert_eq!(decode_utf16(&[0xD8, 0x00, 0x00, 0x41], None), "\u{FFFD}A");
        assert_eq!(decode_utf16(&[0xD8, 0x3D, 0xDE, 0x00], None), "😀");
    }
}
