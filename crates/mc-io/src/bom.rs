//! Byte-Order Mark: константы, определение и потоки чтения/записи
//! (`bom/BOM`, `BOMConstants`, `BOMInputStream`, `BOMReader`, `BOMWriter`).
//!
//! Отличия от Java-оригинала:
//!
//! - констант пять, как в `BOMConstants` Java (UTF-8, UTF-16BE/LE,
//!   UTF-32BE/LE), сигнатуры и алиасы совпадают;
//! - нет реестра `java.nio.charset.Charset`: [`Bom::get_instance`] знает
//!   канонические имена и алиасы из констант; произвольные charset-алиасы JVM
//!   не поддерживаются;
//! - [`BomReader`]/[`BomWriter`] работают с пятью Unicode-кодировками BOM;
//!   остальные кодировки (ISO-8859-1 и т.п.) — после `mc-encoding` (этап 8.3);
//! - [`BomReader`] декодирует весь остаток потока в `String`
//!   ([`BomReader::read_to_string`]), а не реализует `Reader<char>`;
//! - `mark`/`close` не портированы (в Rust закрытие — `Drop`).

use std::io::{self, Read, Write};

/// Максимальная длина сигнатуры BOM (UTF-32: 4 байта).
pub const MAX_BOM_LENGTH: usize = 4;

/// Byte-Order Mark: сигнатура, кодировка и её алиасы (`BOM`).
#[derive(Debug, Clone, Copy)]
pub struct Bom {
    signature: &'static [u8],
    encoding: &'static str,
    aliases: &'static [&'static str],
}

impl Bom {
    /// Сигнатура BOM в начале потока.
    #[must_use]
    pub const fn signature(&self) -> &'static [u8] {
        self.signature
    }

    /// Каноническое имя кодировки, обозначаемой этим BOM.
    #[must_use]
    pub const fn encoding(&self) -> &'static str {
        self.encoding
    }

    /// Алиасы кодировки (`BOM.getAliases`).
    #[must_use]
    pub const fn aliases(&self) -> &'static [&'static str] {
        self.aliases
    }

    /// `true`, если сигнатура BOM начинается с `bytes` (`BOM.sigStartsWith`).
    ///
    /// Пустой срез даёт `true`; срез длиннее сигнатуры — `false`.
    #[must_use]
    pub fn sig_starts_with(&self, bytes: &[u8]) -> bool {
        self.signature.starts_with(bytes)
    }

    /// `true`, если сигнатура BOM в точности равна `bytes` (`BOM.sigEquals`).
    #[must_use]
    pub fn sig_equals(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.signature.len() && self.sig_starts_with(bytes)
    }

    /// Возвращает BOM для кодировки `encoding` без учёта регистра
    /// (`BOM.getInstance`); `None` для кодировок без BOM и неизвестных имён.
    #[must_use]
    pub fn get_instance(encoding: &str) -> Option<&'static Self> {
        for bom in SUPPORTED_BOMS {
            if bom.encoding.eq_ignore_ascii_case(encoding) {
                return Some(bom);
            }
            let mut index = 0;
            while index < bom.aliases.len() {
                if bom.aliases[index].eq_ignore_ascii_case(encoding) {
                    return Some(bom);
                }
                index += 1;
            }
        }
        None
    }
}

impl PartialEq for Bom {
    fn eq(&self, other: &Self) -> bool {
        self.sig_equals(other.signature)
    }
}

impl Eq for Bom {}

/// UTF-8 BOM: `EF BB BF`.
pub static UTF8_BOM: Bom = Bom { signature: &[0xEF, 0xBB, 0xBF], encoding: "UTF-8", aliases: &[] };

/// UTF-16 Big Endian BOM: `FE FF`.
pub static UTF16_BE_BOM: Bom = Bom {
    signature: &[0xFE, 0xFF],
    encoding: "UTF-16BE",
    aliases: &["UTF-16", "x-UTF-16BE-BOM", "UnicodeBig", "UnicodeBigUnmarked"],
};

/// UTF-16 Little Endian BOM: `FF FE`.
pub static UTF16_LE_BOM: Bom = Bom {
    signature: &[0xFF, 0xFE],
    encoding: "UTF-16LE",
    aliases: &["x-UTF-16LE-BOM", "UnicodeLittle", "UnicodeLittleUnmarked"],
};

/// UTF-32 Big Endian BOM: `00 00 FE FF`.
pub static UTF32_BE_BOM: Bom = Bom {
    signature: &[0x00, 0x00, 0xFE, 0xFF],
    encoding: "UTF-32BE",
    aliases: &["UTF-32", "x-UTF-32BE-BOM"],
};

/// UTF-32 Little Endian BOM: `FF FE 00 00`.
pub static UTF32_LE_BOM: Bom = Bom {
    signature: &[0xFF, 0xFE, 0x00, 0x00],
    encoding: "UTF-32LE",
    aliases: &["x-UTF-32LE-BOM"],
};

/// Список поддерживаемых BOM (`BOMConstants.SUPPORTED_BOMS`).
pub static SUPPORTED_BOMS: [&Bom; 5] =
    [&UTF8_BOM, &UTF16_BE_BOM, &UTF16_LE_BOM, &UTF32_BE_BOM, &UTF32_LE_BOM];

/// Находит самый длинный BOM, с которого начинаются `bytes`.
///
/// Порядок проверки и выбор longest match повторяют конструктор
/// `BOMInputStream`: для `FF FE 00 00` побеждает UTF-32LE, а не UTF-16LE.
#[must_use]
pub fn detect_bom(bytes: &[u8]) -> Option<&'static Bom> {
    let mut best: Option<&'static Bom> = None;
    for bom in SUPPORTED_BOMS {
        let signature = bom.signature;
        if bytes.starts_with(signature)
            && best.is_none_or(|current| signature.len() > current.signature.len())
        {
            best = Some(bom);
        }
    }
    best
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextEncoding {
    Utf8,
    Utf16Be,
    Utf16Le,
    Utf32Be,
    Utf32Le,
}

impl TextEncoding {
    fn from_name(name: &str) -> Option<Self> {
        let bom = Bom::get_instance(name)?;
        Some(Self::from_bom(bom))
    }

    fn from_bom(bom: &Bom) -> Self {
        match bom.encoding() {
            "UTF-16BE" => Self::Utf16Be,
            "UTF-16LE" => Self::Utf16Le,
            "UTF-32BE" => Self::Utf32Be,
            "UTF-32LE" => Self::Utf32Le,
            // UTF-8 и (по инварианту) только константы этого модуля.
            _ => Self::Utf8,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16Be => "UTF-16BE",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf32Be => "UTF-32BE",
            Self::Utf32Le => "UTF-32LE",
        }
    }

    fn encode(self, text: &str) -> Vec<u8> {
        match self {
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Utf16Be | Self::Utf16Le => {
                let big_endian = self == Self::Utf16Be;
                let mut out = Vec::with_capacity(text.len().saturating_mul(2));
                for unit in text.encode_utf16() {
                    let bytes = if big_endian { unit.to_be_bytes() } else { unit.to_le_bytes() };
                    out.extend_from_slice(&bytes);
                }
                out
            }
            Self::Utf32Be | Self::Utf32Le => {
                let big_endian = self == Self::Utf32Be;
                let mut out = Vec::with_capacity(text.len().saturating_mul(4));
                for ch in text.chars() {
                    let code = u32::from(ch);
                    let bytes = if big_endian { code.to_be_bytes() } else { code.to_le_bytes() };
                    out.extend_from_slice(&bytes);
                }
                out
            }
        }
    }

    fn decode(self, bytes: &[u8]) -> String {
        match self {
            Self::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
            Self::Utf16Be | Self::Utf16Le => {
                let big_endian = self == Self::Utf16Be;
                let mut units = Vec::with_capacity(bytes.len() / 2);
                for pair in bytes.chunks_exact(2) {
                    let raw = [pair[0], pair[1]];
                    units.push(if big_endian {
                        u16::from_be_bytes(raw)
                    } else {
                        u16::from_le_bytes(raw)
                    });
                }
                let mut out = String::from_utf16_lossy(&units);
                if bytes.len() % 2 != 0 {
                    out.push('\u{FFFD}');
                }
                out
            }
            Self::Utf32Be | Self::Utf32Le => {
                let big_endian = self == Self::Utf32Be;
                let mut out = String::new();
                let mut chunks = bytes.chunks_exact(4);
                for chunk in &mut chunks {
                    let raw = [chunk[0], chunk[1], chunk[2], chunk[3]];
                    let code =
                        if big_endian { u32::from_be_bytes(raw) } else { u32::from_le_bytes(raw) };
                    out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                }
                if !chunks.remainder().is_empty() {
                    out.push('\u{FFFD}');
                }
                out
            }
        }
    }
}

/// Поток чтения, определяющий BOM в начале и поглощающий его байты
/// (`BOMInputStream`).
///
/// Если BOM не найден, прочитанные при поиске байты (до 4) возвращаются
/// обычным чтением, поэтому данные не теряются.
pub struct BomInputStream<R> {
    inner: R,
    bom: Option<&'static Bom>,
    leading: [u8; MAX_BOM_LENGTH],
    leading_offset: usize,
    leading_len: usize,
}

impl<R: Read> BomInputStream<R> {
    /// Создаёт поток, читая до [`MAX_BOM_LENGTH`] байт для поиска BOM.
    ///
    /// # Errors
    ///
    /// Ошибка чтения внутреннего потока.
    pub fn new(mut inner: R) -> io::Result<Self> {
        let mut leading = [0u8; MAX_BOM_LENGTH];
        let mut total = 0usize;
        while total < MAX_BOM_LENGTH {
            match inner.read(&mut leading[total..]) {
                Ok(0) => break,
                Ok(read) => total += read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        let bom = detect_bom(&leading[..total]);
        let (leading_offset, leading_len) = match bom {
            Some(found) if found.signature().len() >= MAX_BOM_LENGTH => (0, 0),
            Some(found) => (found.signature().len(), total),
            None => (0, total),
        };
        Ok(Self { inner, bom, leading, leading_offset, leading_len })
    }

    /// Найденный BOM или `None`.
    #[must_use]
    pub const fn bom(&self) -> Option<&'static Bom> {
        self.bom
    }

    /// Возвращает внутренний поток (непрочитанные ведущие байты теряются).
    pub fn into_inner(self) -> R {
        self.inner
    }
}

impl<R: Read> Read for BomInputStream<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.leading_offset < self.leading_len {
            let remaining = self.leading_len - self.leading_offset;
            let take = remaining.min(buf.len());
            let end = self.leading_offset + take;
            buf[..take].copy_from_slice(&self.leading[self.leading_offset..end]);
            self.leading_offset = end;
            return Ok(take);
        }
        self.inner.read(buf)
    }
}

/// Поток записи текста с BOM в начале (`BOMWriter`).
///
/// BOM пишется лениво перед первой записью (даже если строка пустая), затем
/// текст кодируется в кодировку BOM. Поддерживаются пять Unicode-кодировок
/// из [`SUPPORTED_BOMS`].
pub struct BomWriter<W> {
    inner: W,
    bom: &'static Bom,
    encoding: TextEncoding,
    bom_written: bool,
}

impl<W: Write> BomWriter<W> {
    /// Создаёт писатель для указанного BOM.
    pub fn new(inner: W, bom: &'static Bom) -> Self {
        Self { inner, bom, encoding: TextEncoding::from_bom(bom), bom_written: false }
    }

    /// Создаёт писатель по имени кодировки (`BOMWriter(OutputStream, String)`).
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::InvalidInput`], если у кодировки нет поддерживаемого
    /// BOM (в оригинале для не-Unicode кодировок писатель просто не пишет BOM).
    pub fn with_encoding(inner: W, encoding: &str) -> io::Result<Self> {
        let Some(bom) = Bom::get_instance(encoding) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("unsupported encoding: {encoding}"),
            ));
        };
        Ok(Self::new(inner, bom))
    }

    /// Записывает строку, предварительно записав BOM при первом вызове.
    ///
    /// # Errors
    ///
    /// Ошибка записи во внутренний поток.
    pub fn write_str(&mut self, text: &str) -> io::Result<()> {
        if !self.bom_written {
            self.inner.write_all(self.bom.signature())?;
            self.bom_written = true;
        }
        let bytes = self.encoding.encode(text);
        self.inner.write_all(&bytes)
    }

    /// Сбрасывает буферы внутреннего потока.
    ///
    /// # Errors
    ///
    /// Ошибка сброса внутреннего потока.
    pub fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }

    /// Возвращает внутренний поток.
    pub fn into_inner(self) -> W {
        self.inner
    }
}

/// Читатель текста с автоопределением BOM (`BOMReader`).
///
/// Определяет BOM через [`BomInputStream`] и декодирует остаток потока
/// указанной кодировкой; если BOM нет, используется кодировка по умолчанию.
pub struct BomReader<R> {
    inner: BomInputStream<R>,
    encoding: TextEncoding,
}

impl<R: Read> BomReader<R> {
    /// Создаёт читатель с кодировкой по умолчанию `UTF-8` (`BOMReader(InputStream)`).
    ///
    /// # Errors
    ///
    /// Ошибка чтения при поиске BOM.
    pub fn new(inner: R) -> io::Result<Self> {
        Self::with_default_encoding(inner, "UTF-8")
    }

    /// Создаёт читатель с указанной кодировкой по умолчанию
    /// (`BOMReader(InputStream, String)`).
    ///
    /// # Errors
    ///
    /// Ошибка чтения при поиске BOM или неподдерживаемая кодировка.
    pub fn with_default_encoding(inner: R, default_encoding: &str) -> io::Result<Self> {
        let bom_input = BomInputStream::new(inner)?;
        Self::from_bom_input(bom_input, default_encoding)
    }

    /// Создаёт читатель поверх готового [`BomInputStream`]
    /// (`BOMReader(BOMInputStream, String)`).
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::InvalidInput`] для неподдерживаемой кодировки.
    pub fn from_bom_input(
        bom_input: BomInputStream<R>,
        default_encoding: &str,
    ) -> io::Result<Self> {
        let encoding_name = bom_input.bom().map_or(default_encoding, |bom| bom.encoding());
        let Some(encoding) = TextEncoding::from_name(encoding_name) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("unsupported encoding: {encoding_name}"),
            ));
        };
        Ok(Self { inner: bom_input, encoding })
    }

    /// Найденный BOM или `None`.
    #[must_use]
    pub const fn bom(&self) -> Option<&'static Bom> {
        self.inner.bom()
    }

    /// Фактически используемая кодировка.
    #[must_use]
    pub const fn encoding(&self) -> &'static str {
        self.encoding.name()
    }

    /// Читает и декодирует весь остаток потока.
    ///
    /// Некорректные последовательности заменяются `U+FFFD`, как декодером
    /// Java по умолчанию.
    ///
    /// # Errors
    ///
    /// Ошибка чтения внутреннего потока.
    pub fn read_to_string(&mut self) -> io::Result<String> {
        let mut bytes = Vec::new();
        self.inner.read_to_end(&mut bytes)?;
        Ok(self.encoding.decode(&bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct InterruptedOnceReader {
        data: Vec<u8>,
        interrupted: bool,
    }

    impl Read for InterruptedOnceReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if !self.interrupted {
                self.interrupted = true;
                return Err(io::Error::new(io::ErrorKind::Interrupted, "interrupted"));
            }
            let take = self.data.len().min(buf.len());
            buf[..take].copy_from_slice(&self.data[..take]);
            self.data.drain(..take);
            Ok(take)
        }
    }

    struct FailingReader;

    impl Read for FailingReader {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("read failed"))
        }
    }

    struct ReadThenFail {
        data: Vec<u8>,
        remaining: usize,
    }

    impl Read for ReadThenFail {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.remaining == 0 {
                return Err(io::Error::other("late read failed"));
            }
            let take = self.remaining.min(buf.len()).min(self.data.len());
            buf[..take].copy_from_slice(&self.data[..take]);
            self.data.drain(..take);
            self.remaining -= take;
            Ok(take)
        }
    }

    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("write failed"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("flush failed"))
        }
    }

    #[test]
    fn bom__constants__match_java_signatures_and_aliases() {
        assert_eq!(UTF8_BOM.signature(), &[0xEF, 0xBB, 0xBF]);
        assert_eq!(UTF8_BOM.encoding(), "UTF-8");
        assert_eq!(UTF8_BOM.aliases().len(), 0);

        assert_eq!(UTF16_BE_BOM.signature(), &[0xFE, 0xFF]);
        assert_eq!(UTF16_BE_BOM.encoding(), "UTF-16BE");
        assert_eq!(UTF16_BE_BOM.aliases().len(), 4);

        assert_eq!(UTF16_LE_BOM.signature(), &[0xFF, 0xFE]);
        assert_eq!(UTF16_LE_BOM.encoding(), "UTF-16LE");
        assert_eq!(UTF16_LE_BOM.aliases().len(), 3);

        assert_eq!(UTF32_BE_BOM.signature(), &[0x00, 0x00, 0xFE, 0xFF]);
        assert_eq!(UTF32_BE_BOM.encoding(), "UTF-32BE");
        assert_eq!(UTF32_BE_BOM.aliases().len(), 2);

        assert_eq!(UTF32_LE_BOM.signature(), &[0xFF, 0xFE, 0x00, 0x00]);
        assert_eq!(UTF32_LE_BOM.encoding(), "UTF-32LE");
        assert_eq!(UTF32_LE_BOM.aliases(), &["x-UTF-32LE-BOM"]);
        assert_eq!(
            SUPPORTED_BOMS,
            [&UTF8_BOM, &UTF16_BE_BOM, &UTF16_LE_BOM, &UTF32_BE_BOM, &UTF32_LE_BOM]
        );
    }

    #[test]
    fn bom__signature_comparisons__match_java_semantics() {
        assert!(UTF8_BOM.sig_starts_with(&[0xEF, 0xBB]));
        assert!(UTF8_BOM.sig_starts_with(&[0xEF, 0xBB, 0xBF]));
        assert!(UTF8_BOM.sig_starts_with(&[]));
        assert!(!UTF8_BOM.sig_starts_with(&[0xAA]));
        assert!(!UTF8_BOM.sig_starts_with(&[0xEF, 0xBB, 0xBF, 0xAA]));
        assert!(UTF8_BOM.sig_equals(&[0xEF, 0xBB, 0xBF]));
        assert!(!UTF8_BOM.sig_equals(&[0xFE, 0xFF]));
        assert!(!UTF8_BOM.sig_equals(&[0xEF, 0xBB]));
    }

    #[test]
    fn bom__equality__compares_signature() {
        assert_eq!(UTF8_BOM, UTF8_BOM);
        assert_ne!(UTF8_BOM, UTF16_LE_BOM);
        assert_ne!(UTF16_LE_BOM, UTF32_LE_BOM);
    }

    #[test]
    fn get_instance__canonical_and_aliases__resolves() {
        for bom in SUPPORTED_BOMS {
            assert_eq!(Bom::get_instance(bom.encoding()), Some(bom));
            assert_eq!(Bom::get_instance(&bom.encoding().to_lowercase()), Some(bom));
            assert_eq!(Bom::get_instance(&bom.encoding().to_uppercase()), Some(bom));
        }
        assert_eq!(Bom::get_instance("UnicodeBig"), Some(&UTF16_BE_BOM));
        assert_eq!(Bom::get_instance("UnicodeBigUnmarked"), Some(&UTF16_BE_BOM));
        assert_eq!(Bom::get_instance("UTF-16"), Some(&UTF16_BE_BOM));
        assert_eq!(Bom::get_instance("UnicodeLittle"), Some(&UTF16_LE_BOM));
        assert_eq!(Bom::get_instance("UTF-32"), Some(&UTF32_BE_BOM));
        assert_eq!(Bom::get_instance("x-UTF-32LE-BOM"), Some(&UTF32_LE_BOM));
        assert_eq!(Bom::get_instance("ISO-8859-1"), None);
        assert_eq!(Bom::get_instance("Shift_JIS"), None);
        assert_eq!(Bom::get_instance("unknown"), None);
    }

    #[test]
    fn detect_bom__prefixes__longest_match_wins() {
        assert_eq!(detect_bom(&[]), None);
        assert_eq!(detect_bom(&[0xEF, 0xBB, 0x27]), None);
        assert_eq!(detect_bom(&[0xEF, 0xBB, 0xBF, 0x27]), Some(&UTF8_BOM));
        assert_eq!(detect_bom(&[0xFE, 0xFF, 0x00, 0x41]), Some(&UTF16_BE_BOM));
        assert_eq!(detect_bom(&[0xFF, 0xFE, 0x41, 0x00]), Some(&UTF16_LE_BOM));
        assert_eq!(detect_bom(&[0x00, 0x00, 0xFE, 0xFF]), Some(&UTF32_BE_BOM));
        assert_eq!(detect_bom(&[0xFF, 0xFE, 0x00, 0x00]), Some(&UTF32_LE_BOM));
        assert_eq!(detect_bom(&[0xFF, 0xFE, 0x00, 0x41]), Some(&UTF16_LE_BOM));
    }

    #[test]
    fn input_stream__bom_only__detects_and_reaches_eof() {
        for bom in SUPPORTED_BOMS {
            let mut stream = BomInputStream::new(Cursor::new(bom.signature())).unwrap();
            assert_eq!(stream.bom(), Some(bom));
            let mut out = [0u8; 4];
            assert_eq!(stream.read(&mut out).unwrap(), 0);
            assert_eq!(stream.read(&mut out).unwrap(), 0);
        }
    }

    #[test]
    fn input_stream__bom_with_data__replays_data() {
        let data = [0xEF, 0xBB, 0xBF, 0x27, 0x28];
        let mut stream = BomInputStream::new(Cursor::new(data)).unwrap();
        assert_eq!(stream.bom(), Some(&UTF8_BOM));
        let mut out = Vec::new();
        stream.read_to_end(&mut out).unwrap();
        assert_eq!(out, [0x27, 0x28]);

        let mut stream = BomInputStream::new(Cursor::new([0xFF, 0xFE, 0x00, 0x00, b'A'])).unwrap();
        assert_eq!(stream.bom(), Some(&UTF32_LE_BOM));
        let mut out = Vec::new();
        stream.read_to_end(&mut out).unwrap();
        assert_eq!(out, [b'A']);
    }

    #[test]
    fn input_stream__no_bom__replays_leading_bytes_including_partial_reads() {
        let data = [0xEF, 0xBB, 0x27, 0x28, 0x29];
        let mut stream = BomInputStream::new(Cursor::new(data)).unwrap();
        assert_eq!(stream.bom(), None);
        let mut first = [0u8; 2];
        assert_eq!(stream.read(&mut first).unwrap(), 2);
        assert_eq!(first, [0xEF, 0xBB]);
        assert_eq!(stream.read(&mut []).unwrap(), 0);
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, [0x27, 0x28, 0x29]);
    }

    #[test]
    fn input_stream__empty_and_short__handles_eof() {
        let mut stream = BomInputStream::new(Cursor::new(Vec::<u8>::new())).unwrap();
        assert_eq!(stream.bom(), None);
        assert_eq!(stream.read(&mut [0u8; 1]).unwrap(), 0);

        let mut stream = BomInputStream::new(Cursor::new([0xFE, 0xFF])).unwrap();
        assert_eq!(stream.bom(), Some(&UTF16_BE_BOM));
        let mut out = Vec::new();
        stream.read_to_end(&mut out).unwrap();
        assert_eq!(out.len(), 0);
        assert_eq!(stream.into_inner().into_inner(), [0xFE, 0xFF]);
    }

    #[test]
    fn input_stream__interrupted_and_errors__propagate_correctly() {
        let reader =
            InterruptedOnceReader { data: vec![0xEF, 0xBB, 0xBF, 0x41], interrupted: false };
        let mut stream = BomInputStream::new(reader).unwrap();
        assert_eq!(stream.bom(), Some(&UTF8_BOM));
        let mut out = Vec::new();
        stream.read_to_end(&mut out).unwrap();
        assert_eq!(out, [0x41]);

        let mut error = BomInputStream::new(FailingReader).err().unwrap();
        assert_eq!(error.to_string(), "read failed");
        error = BomInputStream::new(ReadThenFail { data: Vec::new(), remaining: 0 }).err().unwrap();
        assert_eq!(error.to_string(), "late read failed");
    }

    #[test]
    fn input_stream__delegated_read_error__propagates() {
        // Первые 4 байта читаются в конструкторе, ошибка возникает при
        // следующем чтении.
        let reader = ReadThenFail { data: vec![b'A', b'B', b'C', b'D'], remaining: 4 };
        let mut stream = BomInputStream::new(reader).unwrap();
        assert_eq!(stream.bom(), None);
        let mut out = [0u8; 4];
        assert_eq!(stream.read(&mut out).unwrap(), 4);
        assert_eq!(stream.read(&mut out).unwrap_err().to_string(), "late read failed");
    }

    #[test]
    fn writer__all_boms__writes_signature_and_encoded_text() {
        let text = "This is a test";
        let expected = [
            (&UTF8_BOM, {
                let mut v = vec![0xEF, 0xBB, 0xBF];
                v.extend_from_slice(text.as_bytes());
                v
            }),
            (&UTF16_BE_BOM, {
                let mut v = vec![0xFE, 0xFF];
                for unit in text.encode_utf16() {
                    v.extend_from_slice(&unit.to_be_bytes());
                }
                v
            }),
            (&UTF16_LE_BOM, {
                let mut v = vec![0xFF, 0xFE];
                for unit in text.encode_utf16() {
                    v.extend_from_slice(&unit.to_le_bytes());
                }
                v
            }),
            (&UTF32_BE_BOM, {
                let mut v = vec![0x00, 0x00, 0xFE, 0xFF];
                for ch in text.chars() {
                    v.extend_from_slice(&u32::from(ch).to_be_bytes());
                }
                v
            }),
            (&UTF32_LE_BOM, {
                let mut v = vec![0xFF, 0xFE, 0x00, 0x00];
                for ch in text.chars() {
                    v.extend_from_slice(&u32::from(ch).to_le_bytes());
                }
                v
            }),
        ];
        for (bom, bytes) in expected {
            let mut writer = BomWriter::new(Vec::new(), bom);
            writer.write_str(text).unwrap();
            writer.flush().unwrap();
            assert_eq!(writer.into_inner(), bytes, "encoding {}", bom.encoding());
        }
    }

    #[test]
    fn writer__empty_and_repeated_writes__bom_only_once() {
        let mut writer = BomWriter::new(Vec::new(), &UTF8_BOM);
        writer.write_str("").unwrap();
        writer.write_str("ab").unwrap();
        assert_eq!(writer.into_inner(), b"\xEF\xBB\xBFab");
    }

    #[test]
    fn writer__with_encoding__resolves_aliases_and_rejects_unknown() {
        let mut writer = BomWriter::with_encoding(Vec::new(), "unicodeLittle").unwrap();
        writer.write_str("A").unwrap();
        assert_eq!(writer.into_inner(), [0xFF, 0xFE, b'A', 0]);
        assert!(BomWriter::with_encoding(Vec::new(), "ISO-8859-1").is_err());
    }

    #[test]
    fn writer__write_and_flush_errors__propagate() {
        let mut writer = BomWriter::new(FailingWriter, &UTF8_BOM);
        assert_eq!(writer.write_str("a").unwrap_err().to_string(), "write failed");

        let mut writer = BomWriter::new(Vec::new(), &UTF8_BOM);
        writer.write_str("a").unwrap();
        writer.flush().unwrap();
        assert_eq!(writer.into_inner(), b"\xEF\xBB\xBFa");

        let mut writer = BomWriter::new(FailingWriter, &UTF8_BOM);
        assert_eq!(writer.flush().unwrap_err().to_string(), "flush failed");
    }

    #[test]
    fn reader__bom_and_default__decodes_all_encodings() {
        for bom in SUPPORTED_BOMS {
            let text = "Привет, мир! \u{1F600}";
            let bytes = TextEncoding::from_bom(bom).encode(text);
            let mut encoded = bom.signature().to_vec();
            encoded.extend_from_slice(&bytes);
            let mut reader = BomReader::new(Cursor::new(encoded)).unwrap();
            assert_eq!(reader.bom(), Some(bom));
            assert_eq!(reader.encoding(), bom.encoding());
            assert_eq!(reader.read_to_string().unwrap(), text);
        }

        let text = "hello";
        let bytes = TextEncoding::Utf16Be.encode(text);
        let mut reader = BomReader::with_default_encoding(Cursor::new(bytes), "UTF-16BE").unwrap();
        assert_eq!(reader.bom(), None);
        assert_eq!(reader.encoding(), "UTF-16BE");
        assert_eq!(reader.read_to_string().unwrap(), text);

        let mut reader = BomReader::new(Cursor::new(b"plain")).unwrap();
        assert_eq!(reader.bom(), None);
        assert_eq!(reader.encoding(), "UTF-8");
        assert_eq!(reader.read_to_string().unwrap(), "plain");
    }

    #[test]
    fn reader__unsupported_default_encoding__returns_error() {
        let error =
            BomReader::with_default_encoding(Cursor::new(Vec::new()), "ISO-8859-1").err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(error.to_string(), "unsupported encoding: ISO-8859-1");
    }

    #[test]
    fn reader__from_bom_input_and_read_errors__covered() {
        let bom_input = BomInputStream::new(Cursor::new(b"\xFE\xFF\x00A")).unwrap();
        let mut reader = BomReader::from_bom_input(bom_input, "UTF-8").unwrap();
        assert_eq!(reader.encoding(), "UTF-16BE");
        assert_eq!(reader.read_to_string().unwrap(), "A");

        let mut reader = BomReader::from_bom_input(
            BomInputStream::new(ReadThenFail { data: vec![b'a', b'b', b'c', b'd'], remaining: 4 })
                .unwrap(),
            "UTF-8",
        )
        .unwrap();
        let error = reader.read_to_string().unwrap_err();
        assert_eq!(error.to_string(), "late read failed");
    }

    #[test]
    fn text_encoding__encode_decode__roundtrips_and_replaces_malformed() {
        let text = "aЯ\u{1F600}";
        for encoding in [
            TextEncoding::Utf8,
            TextEncoding::Utf16Be,
            TextEncoding::Utf16Le,
            TextEncoding::Utf32Be,
            TextEncoding::Utf32Le,
        ] {
            let encoded = encoding.encode(text);
            assert_eq!(encoding.decode(&encoded), text);
            assert_eq!(TextEncoding::from_name(encoding.name()), Some(encoding));
        }
        assert_eq!(TextEncoding::Utf8.decode(&[0xFF]), "\u{FFFD}");
        assert_eq!(TextEncoding::Utf16Be.decode(&[0x00]), "\u{FFFD}");
        assert_eq!(TextEncoding::Utf16Le.decode(&[0x00, 0xD8]), "\u{FFFD}");
        assert_eq!(TextEncoding::Utf32Be.decode(&[0xFF, 0xFF, 0xFF, 0xFF]), "\u{FFFD}");
        assert_eq!(TextEncoding::Utf32Le.decode(&[0x00, 0x00]), "\u{FFFD}");
        assert_eq!(TextEncoding::from_name("unknown"), None);
        assert_eq!(TextEncoding::from_bom(&UTF32_BE_BOM), TextEncoding::Utf32Be);
    }
}
