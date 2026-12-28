//! Кодирование и декодирование Base64 (`base64/Base64Table`,
//! `Base64Encoder`, `Base64Decoder`, `Base64InputStream`, `Base64OutputStream`).
//!
//! Своего рода компромисс между простотой и совместимостью с Java-оригиналом:
//!
//! - поддержаны все четыре таблицы оригинала (`STANDARD_TABLE`,
//!   `URL_SAFE_TABLE`, `FILENAME_SAFE_TABLE`, `REGEXP_SAFE_TABLE`) и
//!   произвольные таблицы с собственным символом padding;
//! - [`encode_string`]/[`decode`] работают с UTF-8, как Java-умолчание
//!   (`Base64Encoder.encode(String)` использует UTF-8);
//! - [`Base64InputStream`] отбрасывает символы вне таблицы (включая `\r`/`\n`),
//!   как Java-оригинал; при этом padding проверяется строже: допустимы только
//!   `xxxx`, `xxx=` и `xx==` в конце потока, данные после padding и неверное
//!   его положение дают [`std::io::ErrorKind::InvalidData`];
//! - `mark`/`reset`/`available`/`close` не портированы (в Rust закрытие —
//!   `Drop`, а `writePadding` + закрытие заменены [`Base64OutputStream::finish`]).

use std::fmt;
use std::io::{self, BufRead, BufReader, Cursor, Read, Write};

/// Символ, которым в таблице декодирования помечены недопустимые байты.
const INVALID: u8 = 0xFF;

/// Максимальная длина строки перед вставкой `\r\n`
/// (`Base64OutputStream` в оригинале проверяет `lineLength >= 76`).
const LINE_LENGTH: usize = 76;

/// Размер буфера, после которого накопленный вывод сбрасывается в поток.
const SCRATCH_FLUSH_SIZE: usize = 8192;

/// Ошибка создания [`Base64Table`] (в Java —
/// `IllegalArgumentException` из конструктора `Base64Table`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base64Error {
    /// Длина таблицы не равна 64 байтам.
    InvalidTableLength(usize),
    /// В таблице повторяется символ.
    DuplicateTableValue(u8),
    /// Символ padding уже присутствует в таблице.
    PaddingInTable(u8),
}

impl fmt::Display for Base64Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTableLength(_) => f.write_str("Base64 table is not 64 bytes long"),
            Self::DuplicateTableValue(_) => f.write_str("Base64 table contains duplicate values"),
            Self::PaddingInTable(_) => f.write_str("Padding char is already used in Base64 table"),
        }
    }
}

impl std::error::Error for Base64Error {}

/// Таблица Base64: 64 символа кодирования, обратная таблица и padding
/// (`Base64Table`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Base64Table {
    encoding: [u8; 64],
    decoding: [u8; 256],
    padding: u8,
}

impl Base64Table {
    /// Создаёт таблицу из 64 байт и символа padding
    /// (`Base64Table(byte[], byte)`).
    ///
    /// # Errors
    ///
    /// [`Base64Error::InvalidTableLength`] при длине не 64,
    /// [`Base64Error::DuplicateTableValue`] при повторе символа,
    /// [`Base64Error::PaddingInTable`] если padding уже есть в таблице.
    pub fn new(table: &[u8], padding: u8) -> Result<Self, Base64Error> {
        if table.len() != 64 {
            return Err(Base64Error::InvalidTableLength(table.len()));
        }
        let mut decoding = [INVALID; 256];
        for (value, &byte) in (0u8..).zip(table) {
            let index = usize::from(byte);
            if decoding[index] != INVALID {
                return Err(Base64Error::DuplicateTableValue(byte));
            }
            decoding[index] = value;
        }
        if decoding[usize::from(padding)] != INVALID {
            return Err(Base64Error::PaddingInTable(padding));
        }
        let mut encoding = [0u8; 64];
        encoding.copy_from_slice(table);
        Ok(Self { encoding, decoding, padding })
    }

    /// Создаёт таблицу из стандартного алфавита A–Z, a–z, 0–9 и символов
    /// `char62`/`char63` (`Base64Table.createTable`).
    ///
    /// # Errors
    ///
    /// Те же, что у [`Base64Table::new`].
    pub fn create_table(char62: u8, char63: u8, padding: u8) -> Result<Self, Base64Error> {
        let mut table = *b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        table[62] = char62;
        table[63] = char63;
        Self::new(&table, padding)
    }

    /// Таблица символов кодирования (64 байта).
    #[must_use]
    pub const fn encoding_table(&self) -> &[u8; 64] {
        &self.encoding
    }

    /// Символ padding.
    #[must_use]
    pub const fn padding_char(&self) -> u8 {
        self.padding
    }
}

macro_rules! preset_table {
    ($encoding:expr, $padding:expr) => {{
        let encoding: [u8; 64] = $encoding;
        let mut decoding = [INVALID; 256];
        let mut index = 0usize;
        let mut value = 0u8;
        while index < 64 {
            decoding[encoding[index] as usize] = value;
            index += 1;
            value += 1;
        }
        Base64Table { encoding, decoding, padding: $padding }
    }};
}

/// Стандартная таблица Base64: `+`, `/` и `=`.
#[allow(clippy::cast_lossless)]
pub static STANDARD_TABLE: Base64Table =
    preset_table!(*b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/", b'=');

/// URL-безопасная таблица: `-`, `_` и `.` в качестве padding.
#[allow(clippy::cast_lossless)]
pub static URL_SAFE_TABLE: Base64Table =
    preset_table!(*b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_", b'.');

/// Безопасная для имён файлов таблица: `+`, `-` и `=`.
#[allow(clippy::cast_lossless)]
pub static FILENAME_SAFE_TABLE: Base64Table =
    preset_table!(*b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+-", b'=');

/// Безопасная для регулярных выражений таблица: `!`, `-` и `=`.
#[allow(clippy::cast_lossless)]
pub static REGEXP_SAFE_TABLE: Base64Table =
    preset_table!(*b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!-", b'=');

fn invalid_data(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn encode_group(table: &Base64Table, b0: u8, b1: u8, b2: u8) -> [u8; 4] {
    let encoding = &table.encoding;
    [
        encoding[usize::from(b0 >> 2)],
        encoding[usize::from(((b0 & 0x03) << 4) | (b1 >> 4))],
        encoding[usize::from(((b1 & 0x0F) << 2) | (b2 >> 6))],
        encoding[usize::from(b2 & 0x3F)],
    ]
}

#[allow(clippy::option_if_let_else)] // две ветки читаются проще, чем map_or_else
fn encode_tail(table: &Base64Table, b0: u8, b1: Option<u8>) -> [u8; 4] {
    let encoding = &table.encoding;
    let padding = table.padding;
    match b1 {
        Some(b1) => [
            encoding[usize::from(b0 >> 2)],
            encoding[usize::from(((b0 & 0x03) << 4) | (b1 >> 4))],
            encoding[usize::from((b1 & 0x0F) << 2)],
            padding,
        ],
        None => [
            encoding[usize::from(b0 >> 2)],
            encoding[usize::from((b0 & 0x03) << 4)],
            padding,
            padding,
        ],
    }
}

/// Кодирует байты стандартной таблицей без переносов строк
/// (`Base64Encoder.encode(byte[])`).
#[must_use]
pub fn encode(bytes: &[u8]) -> String {
    encode_with_table(bytes, &STANDARD_TABLE)
}

/// Кодирует байты указанной таблицей без переносов строк
/// (`Base64Encoder.encode(byte[], Base64Table)`).
#[must_use]
pub fn encode_with_table(bytes: &[u8], table: &Base64Table) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3).saturating_mul(4));
    let mut chunks = bytes.chunks_exact(3);
    for chunk in &mut chunks {
        let group = encode_group(table, chunk[0], chunk[1], chunk[2]);
        for byte in group {
            out.push(char::from(byte));
        }
    }
    let remainder = chunks.remainder();
    if let Some((&first, rest)) = remainder.split_first() {
        let tail = encode_tail(table, first, rest.first().copied());
        for byte in tail {
            out.push(char::from(byte));
        }
    }
    out
}

/// Кодирует UTF-8-байты строки стандартной таблицей
/// (`Base64Encoder.encode(String)`).
#[must_use]
pub fn encode_string(text: &str) -> String {
    encode(text.as_bytes())
}

/// Кодирует UTF-8-байты строки указанной таблицей
/// (`Base64Encoder.encode(String, "UTF-8", Base64Table)`).
#[must_use]
pub fn encode_string_with_table(text: &str, table: &Base64Table) -> String {
    encode_with_table(text.as_bytes(), table)
}

/// Декодирует Base64-строку в байты стандартной таблицей
/// (`Base64Decoder.decodeAsBytes(String)`).
///
/// # Errors
///
/// [`std::io::ErrorKind::InvalidData`], если длина строки (в UTF-8-байтах)
/// не кратна 4 или данные не являются корректным Base64.
pub fn decode_as_bytes(input: &str) -> io::Result<Vec<u8>> {
    decode_as_bytes_with_table(input, &STANDARD_TABLE)
}

/// Декодирует Base64-строку в байты указанной таблицей
/// (`Base64Decoder.decodeAsBytes(String, Base64Table)`).
///
/// # Errors
///
/// [`std::io::ErrorKind::InvalidData`] при ошибке формата.
pub fn decode_as_bytes_with_table(input: &str, table: &Base64Table) -> io::Result<Vec<u8>> {
    let bytes = input.as_bytes();
    if bytes.len() % 4 != 0 {
        return Err(invalid_data("Byte array length is not a multiple of 4"));
    }
    let mut stream = Base64InputStream::new(Cursor::new(bytes), table);
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    stream.read_to_end(&mut out)?;
    Ok(out)
}

/// Декодирует Base64-строку в UTF-8-текст стандартной таблицей
/// (`Base64Decoder.decode(String)`).
///
/// Некорректные UTF-8-последовательности заменяются `U+FFFD`, как
/// `InputStreamReader` в Java.
///
/// # Errors
///
/// [`std::io::ErrorKind::InvalidData`] при ошибке формата Base64.
pub fn decode(input: &str) -> io::Result<String> {
    decode_with_table(input, &STANDARD_TABLE)
}

/// Декодирует Base64-строку в UTF-8-текст указанной таблицей
/// (`Base64Decoder.decode(String, "UTF-8", Base64Table)`).
///
/// # Errors
///
/// [`std::io::ErrorKind::InvalidData`] при ошибке формата Base64.
pub fn decode_with_table(input: &str, table: &Base64Table) -> io::Result<String> {
    let bytes = decode_as_bytes_with_table(input, table)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Поток чтения, декодирующий Base64 из нижележащего потока
/// (`Base64InputStream`).
///
/// Символы вне таблицы (включая переводы строк) пропускаются, как в
/// Java-оригинале. Конец потока посреди 4-символьной группы, неверное
/// положение padding и данные после padding дают
/// [`std::io::ErrorKind::InvalidData`].
pub struct Base64InputStream<'a, R> {
    inner: BufReader<R>,
    table: &'a Base64Table,
    read_buffer: [u8; 3],
    read_offset: usize,
    bytes_left: usize,
    finished: bool,
    pending_error: Option<io::Error>,
}

impl<'a, R: Read> Base64InputStream<'a, R> {
    /// Создаёт декодирующий поток с указанной таблицей.
    pub fn new(inner: R, table: &'a Base64Table) -> Self {
        Self {
            inner: BufReader::new(inner),
            table,
            read_buffer: [0u8; 3],
            read_offset: 0,
            bytes_left: 0,
            finished: false,
            pending_error: None,
        }
    }

    fn next_char(&mut self) -> io::Result<Option<u8>> {
        let buffer = self.inner.fill_buf()?;
        if buffer.is_empty() {
            return Ok(None);
        }
        let byte = buffer[0];
        self.inner.consume(1);
        Ok(Some(byte))
    }

    fn decode_group(&mut self) -> io::Result<bool> {
        let mut group = [0u8; 4];
        let mut is_padding = [false; 4];
        let mut count = 0usize;
        let mut padding_count = 0usize;

        while count < 4 {
            let Some(byte) = self.next_char()? else {
                if count == 0 {
                    return Ok(false);
                }
                return Err(invalid_data("InputStream did not end on a multiple of 4 bytes"));
            };
            let value = self.table.decoding[usize::from(byte)];
            if value == INVALID && byte != self.table.padding {
                continue;
            }
            if self.finished {
                return Err(invalid_data("unexpected data after padding"));
            }
            if byte == self.table.padding {
                is_padding[count] = true;
                padding_count += 1;
            } else {
                group[count] = value;
            }
            count += 1;
        }

        if padding_count > 0
            && (is_padding[0] || is_padding[1] || (is_padding[2] && !is_padding[3]))
        {
            return Err(invalid_data("invalid base64 padding"));
        }

        self.read_buffer[0] = (group[0] << 2) | (group[1] >> 4);
        let mut decoded_len = 1usize;
        if !is_padding[2] {
            self.read_buffer[1] = ((group[1] & 0x0F) << 4) | (group[2] >> 2);
            decoded_len = 2;
            if !is_padding[3] {
                self.read_buffer[2] = ((group[2] & 0x03) << 6) | group[3];
                decoded_len = 3;
            }
        }
        self.read_offset = 0;
        self.bytes_left = decoded_len;
        if padding_count > 0 {
            self.finished = true;
        }
        Ok(true)
    }
}

impl<R: Read> Read for Base64InputStream<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if let Some(error) = self.pending_error.take() {
            return Err(error);
        }
        let mut written = 0usize;
        while written < buf.len() {
            if self.bytes_left == 0 {
                let has_group = match self.decode_group() {
                    Ok(has_group) => has_group,
                    Err(error) => {
                        if written > 0 {
                            self.pending_error = Some(error);
                            break;
                        }
                        return Err(error);
                    }
                };
                if !has_group {
                    break;
                }
            }
            let take = self.bytes_left.min(buf.len() - written);
            let end = self.read_offset + take;
            buf[written..written + take].copy_from_slice(&self.read_buffer[self.read_offset..end]);
            self.read_offset = end;
            self.bytes_left -= take;
            written += take;
        }
        Ok(written)
    }
}

/// Поток записи, кодирующий байты в Base64 (`Base64OutputStream`).
///
/// [`Base64OutputStream::write_padding`] дописывает padding для неполной
/// группы из 3 байт; [`Base64OutputStream::finish`] делает это автоматически
/// и возвращает внутренний поток.
pub struct Base64OutputStream<'a, W> {
    inner: W,
    table: &'a Base64Table,
    pending: [u8; 2],
    pending_len: usize,
    insert_line_breaks: bool,
    line_length: usize,
    scratch: Vec<u8>,
}

impl<'a, W: Write> Base64OutputStream<'a, W> {
    /// Создаёт кодирующий поток; при `insert_line_breaks` после каждых 76
    /// символов вставляется `\r\n`.
    pub fn new(inner: W, insert_line_breaks: bool, table: &'a Base64Table) -> Self {
        Self {
            inner,
            table,
            pending: [0u8; 2],
            pending_len: 0,
            insert_line_breaks,
            line_length: 0,
            scratch: Vec::with_capacity(SCRATCH_FLUSH_SIZE),
        }
    }

    fn flush_scratch(&mut self) -> io::Result<()> {
        if self.scratch.is_empty() {
            return Ok(());
        }
        let result = self.inner.write_all(&self.scratch);
        if result.is_ok() {
            self.scratch.clear();
        }
        result
    }

    fn write_encoded_group(&mut self, group: [u8; 4]) -> io::Result<()> {
        self.scratch.extend_from_slice(&group);
        if self.insert_line_breaks {
            self.line_length += 4;
            if self.line_length >= LINE_LENGTH {
                self.scratch.extend_from_slice(b"\r\n");
                self.line_length = 0;
            }
        }
        if self.scratch.len() >= SCRATCH_FLUSH_SIZE {
            self.flush_scratch()?;
        }
        Ok(())
    }

    /// Дописывает padding, если накопилась неполная группа; повторный вызов
    /// ничего не делает (`Base64OutputStream.writePadding`).
    ///
    /// # Errors
    ///
    /// Ошибка записи во внутренний поток.
    pub fn write_padding(&mut self) -> io::Result<()> {
        if self.pending_len == 0 {
            return Ok(());
        }
        let second = if self.pending_len == 2 { Some(self.pending[1]) } else { None };
        let tail = encode_tail(self.table, self.pending[0], second);
        self.pending_len = 0;
        self.scratch.extend_from_slice(&tail);
        self.flush_scratch()
    }

    /// Дописывает padding, сбрасывает буфер и возвращает внутренний поток.
    ///
    /// # Errors
    ///
    /// Ошибка записи или сброса внутреннего потока.
    pub fn finish(mut self) -> io::Result<W> {
        self.write_padding()?;
        self.flush_scratch()?;
        self.inner.flush()?;
        Ok(self.inner)
    }
}

impl<W: Write> Write for Base64OutputStream<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        for &byte in buf {
            if self.pending_len == 2 {
                let group = encode_group(self.table, self.pending[0], self.pending[1], byte);
                self.pending_len = 0;
                self.write_encoded_group(group)?;
            } else {
                self.pending[self.pending_len] = byte;
                self.pending_len += 1;
            }
        }
        self.flush_scratch()?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_scratch()?;
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("write failed"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("flush failed"))
        }
    }

    #[derive(Debug)]
    struct FailingReader;

    impl Read for FailingReader {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("read failed"))
        }
    }

    fn encode_stream(data: &[u8], line_breaks: bool, table: &Base64Table) -> Vec<u8> {
        let mut encoder = Base64OutputStream::new(Vec::new(), line_breaks, table);
        encoder.write_all(data).unwrap();
        encoder.write_padding().unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn table__new__builds_valid_custom_table() {
        let table = Base64Table::new(
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789@!",
            b'%',
        )
        .unwrap();
        assert_eq!(table.padding_char(), b'%');
        assert_eq!(table.encoding_table().len(), 64);
        let custom = Base64Table::create_table(b'@', b'!', b'%').unwrap();
        assert_eq!(custom, table);
    }

    #[test]
    fn table__new__rejects_invalid_length() {
        assert_eq!(Base64Table::new(&[], b'='), Err(Base64Error::InvalidTableLength(0)));
        assert_eq!(Base64Table::new(&[b'A'; 63], b'='), Err(Base64Error::InvalidTableLength(63)));
        assert_eq!(
            Base64Table::new(&[b'A'; 65], b'=').unwrap_err().to_string(),
            "Base64 table is not 64 bytes long"
        );
    }

    #[test]
    fn table__new__rejects_duplicate_value() {
        let mut encoding = *STANDARD_TABLE.encoding_table();
        encoding[63] = b'A';
        assert_eq!(Base64Table::new(&encoding, b'='), Err(Base64Error::DuplicateTableValue(b'A')));
        let error = Base64Table::new(&encoding, b'=').unwrap_err();
        assert_eq!(error.to_string(), "Base64 table contains duplicate values");
    }

    #[test]
    fn table__new__rejects_padding_in_table() {
        let error = Base64Table::new(STANDARD_TABLE.encoding_table(), b'A').unwrap_err();
        assert_eq!(error, Base64Error::PaddingInTable(b'A'));
        assert_eq!(error.to_string(), "Padding char is already used in Base64 table");
    }

    #[test]
    fn create_table__preset_characters__matches_standard_tables() {
        let standard = Base64Table::create_table(b'+', b'/', b'=').unwrap();
        assert_eq!(standard, STANDARD_TABLE);
        assert_eq!(Base64Table::create_table(b'-', b'_', b'.').unwrap(), URL_SAFE_TABLE);
        assert_eq!(Base64Table::create_table(b'+', b'-', b'=').unwrap(), FILENAME_SAFE_TABLE);
        assert_eq!(Base64Table::create_table(b'!', b'-', b'=').unwrap(), REGEXP_SAFE_TABLE);
        assert_eq!(STANDARD_TABLE.padding_char(), b'=');
        assert_eq!(URL_SAFE_TABLE.padding_char(), b'.');
    }

    #[test]
    fn encode__known_sequences__matches_java() {
        assert_eq!(
            encode_string("The quick brown fox jumps over the lazy dog."),
            "VGhlIHF1aWNrIGJyb3duIGZveCBqdW1wcyBvdmVyIHRoZSBsYXp5IGRvZy4="
        );
        assert_eq!(
            encode_string("どうもありがとうミスターロボット"),
            "44Gp44GG44KC44GC44KK44GM44Go44GG44Of44K544K/44O844Ot44Oc44OD44OI"
        );
    }

    #[test]
    fn encode__empty__returns_empty() {
        assert_eq!(encode(&[]), "");
        assert_eq!(encode_string(""), "");
    }

    #[test]
    fn encode_with_table__padding_and_tail__covered() {
        assert_eq!(encode(b"a"), "YQ==");
        assert_eq!(encode(b"ab"), "YWI=");
        assert_eq!(encode(&[0xFB, 0xEF, 0xBE, 0xFF]), "++++/w==");
        assert_eq!(encode_string_with_table("abc", &URL_SAFE_TABLE), encode_string("abc"));
        assert_eq!(encode_with_table(&[0xFF], &URL_SAFE_TABLE), "_w..");
    }

    #[test]
    fn decode__known_sequences__matches_java() {
        assert_eq!(
            decode("VGhlIHF1aWNrIGJyb3duIGZveCBqdW1wcyBvdmVyIHRoZSBsYXp5IGRvZy4=").unwrap(),
            "The quick brown fox jumps over the lazy dog."
        );
        assert_eq!(
            decode("44Gp44GG44KC44GC44KK44GM44Go44GG44Of44K544K/44O844Ot44Oc44OD44OI").unwrap(),
            "どうもありがとうミスターロボット"
        );
        assert_eq!(decode("").unwrap(), "");
        assert_eq!(decode_as_bytes("").unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn decode__tables__roundtrip_through_encoding() {
        let sample = b"The quick brown fox jumps over the lazy dog.";
        for table in [&STANDARD_TABLE, &URL_SAFE_TABLE, &FILENAME_SAFE_TABLE, &REGEXP_SAFE_TABLE] {
            let encoded = encode_with_table(sample, table);
            assert_eq!(decode_as_bytes_with_table(&encoded, table).unwrap(), sample);
        }
        assert_eq!(decode_with_table("_w..", &URL_SAFE_TABLE).unwrap(), "\u{FFFD}");
    }

    #[test]
    fn decode__invalid_length__returns_invalid_data() {
        for input in ["a", "ab", "abc", "=", "a=", "a==", "ab=", "0000a"] {
            let error = decode_as_bytes(input).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "input: {input}");
            assert_eq!(error.to_string(), "Byte array length is not a multiple of 4");
        }
    }

    #[test]
    fn decode__invalid_characters__return_error_or_are_discarded() {
        assert_eq!(decode_as_bytes("YQ==").unwrap(), b"a");
        let error = decode_as_bytes("!aGVsbG8=").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        // Как в Java: символ вне таблицы отбрасывается; если валидных символов
        // не осталось, поток пуст.
        assert_eq!(decode_as_bytes("!!!!").unwrap(), Vec::<u8>::new());
        assert_eq!(decode_as_bytes_with_table("_w..", &URL_SAFE_TABLE).unwrap(), [0xFF]);
    }

    #[test]
    fn decode__strict_padding__rejects_malformed() {
        for input in ["====", "AA=A", "A===", "=AAA", "AA==AAAA"] {
            let error = decode_as_bytes(input).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "input: {input}");
        }
        assert_eq!(decode_as_bytes("AA==").unwrap(), [0x00]);
        assert_eq!(decode_as_bytes("AAA=").unwrap(), [0x00, 0x00]);
        // Мусор/пробелы после padding игнорируются, как в Java (длина строки
        // при этом должна быть кратна 4 из-за проверки decodeAsBytes).
        assert_eq!(decode_as_bytes("AA== \r\n!").unwrap(), [0x00]);
    }

    #[test]
    fn decode__non_utf8_bytes__uses_replacement_character() {
        assert_eq!(decode("/w==").unwrap(), "\u{FFFD}");
    }

    #[test]
    fn input_stream__whitespace_and_small_reads__decodes() {
        let mut decoder = Base64InputStream::new(Cursor::new(b"aGVs\r\nbG8="), &STANDARD_TABLE);
        let mut out = Vec::new();
        let mut one = [0u8; 1];
        loop {
            let read = decoder.read(&mut one).unwrap();
            if read == 0 {
                break;
            }
            out.push(one[0]);
        }
        assert_eq!(out, b"hello");
        assert_eq!(decoder.read(&mut []).unwrap(), 0);
        assert_eq!(decoder.read(&mut one).unwrap(), 0);
    }

    #[test]
    fn input_stream__read_into_large_buffer__returns_all_bytes() {
        let mut decoder = Base64InputStream::new(Cursor::new(b"YWJjZGVm"), &STANDARD_TABLE);
        let mut out = [0u8; 6];
        assert_eq!(decoder.read(&mut out).unwrap(), 6);
        assert_eq!(&out, b"abcdef");
        assert_eq!(decoder.read(&mut out).unwrap(), 0);
    }

    #[test]
    fn input_stream__truncated_group__returns_error() {
        let mut decoder = Base64InputStream::new(Cursor::new(b"aGVsb"), &STANDARD_TABLE);
        let mut out = [0u8; 4];
        assert_eq!(decoder.read(&mut out).unwrap(), 3);
        let error = decoder.read(&mut out).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "InputStream did not end on a multiple of 4 bytes");
    }

    #[test]
    fn input_stream__read_error__propagates() {
        let mut decoder = Base64InputStream::new(FailingReader, &STANDARD_TABLE);
        let mut out = [0u8; 4];
        let error = decoder.read(&mut out).unwrap_err();
        assert_eq!(error.to_string(), "read failed");
    }

    #[test]
    fn output_stream__partial_writes_and_padding__matches_encode() {
        let mut encoder = Base64OutputStream::new(Vec::new(), false, &STANDARD_TABLE);
        encoder.write_all(b"a").unwrap();
        encoder.write_all(b"b").unwrap();
        encoder.write_all(b"c").unwrap();
        encoder.write_all(&[]).unwrap();
        assert_eq!(encoder.finish().unwrap(), b"YWJj");
    }

    #[test]
    fn output_stream__line_breaks__matches_java_boundaries() {
        // 58 байт: 19 полных групп (76 chars -> CRLF) + 1 остаточный байт.
        let data: Vec<u8> = (0..58u8).collect();
        let output = encode_stream(&data, true, &STANDARD_TABLE);
        let mut expected = encode_with_table(&data[..57], &STANDARD_TABLE);
        expected.push_str("\r\n");
        let tail = encode_with_table(&data[57..], &STANDARD_TABLE);
        expected.push_str(&tail);
        assert_eq!(String::from_utf8(output).unwrap(), expected);

        let no_break = encode_stream(&data, false, &STANDARD_TABLE);
        assert_eq!(no_break, encode_with_table(&data, &STANDARD_TABLE).into_bytes());
    }

    #[test]
    fn output_stream__write_padding_twice__second_is_noop() {
        let mut encoder = Base64OutputStream::new(Vec::new(), false, &STANDARD_TABLE);
        encoder.write_all(&[0xFF]).unwrap();
        encoder.write_padding().unwrap();
        encoder.write_padding().unwrap();
        encoder.flush().unwrap();
        assert_eq!(encoder.finish().unwrap(), b"/w==");
    }

    #[test]
    fn output_stream__write_error__propagates() {
        let mut encoder = Base64OutputStream::new(FailingWriter, false, &STANDARD_TABLE);
        let error = encoder.write_all(b"abc").unwrap_err();
        assert_eq!(error.to_string(), "write failed");

        let mut encoder = Base64OutputStream::new(FailingWriter, false, &STANDARD_TABLE);
        encoder.pending[0] = b'a';
        encoder.pending_len = 1;
        let error = encoder.write_padding().unwrap_err();
        assert_eq!(error.to_string(), "write failed");
    }

    #[test]
    fn output_stream__flush_error__propagates() {
        let encoder = Base64OutputStream::new(FailingWriter, false, &STANDARD_TABLE);
        let error = encoder.finish().unwrap_err();
        assert!(matches!(error.kind(), io::ErrorKind::Other));
    }

    #[test]
    fn output_stream__scratch_threshold__flushes_incrementally() {
        let data = vec![b'A'; SCRATCH_FLUSH_SIZE / 4 * 3];
        let mut encoder = Base64OutputStream::new(Vec::new(), false, &STANDARD_TABLE);
        encoder.write_all(&data).unwrap();
        encoder.flush().unwrap();
        assert_eq!(
            encoder.finish().unwrap(),
            encode_with_table(&data, &STANDARD_TABLE).into_bytes()
        );
    }

    #[test]
    fn decode_as_bytes_with_table__url_safe__decodes_without_padding_match() {
        assert_eq!(decode_with_table("YQ..", &URL_SAFE_TABLE).unwrap(), "a");
    }
}
