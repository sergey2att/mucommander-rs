//! Контрольные суммы и потоки с подсчётом (`ChecksumInputStream`,
//! `ChecksumOutputStream`).
//!
//! В Java потоки принимают `java.security.MessageDigest`, а `CRC32`/`Adler32`
//! подключаются через `security/ChecksumMessageDigest` и `MuProvider`. В Rust
//! нет JCA и провайдеров: [`Digest`] — минимальный трейт с `update`/`digest`/
//! `reset`, а [`Crc32`] и [`Adler32`] реализуют его напрямую (и заменяют
//! `CRC32MessageDigest`/`Adler32MessageDigest`; `MuProvider` не нужен).
//!
//! Шестнадцатеричная строка — в нижнем регистре, как `Integer.toHexString`
//! в `ByteUtils.toHexString` Java-оригинала.

use std::io::{self, Read, Write};

/// Алгоритм контрольной суммы/дайджеста.
///
/// Семантика `digest` повторяет `java.security.MessageDigest.digest()`:
/// возвращает результат и сбрасывает состояние.
pub trait Digest {
    /// Добавляет данные в расчёт.
    fn update(&mut self, data: &[u8]);

    /// Возвращает дайджест (старшие байты вперёд) и сбрасывает состояние.
    fn digest(&mut self) -> Vec<u8>;

    /// Сбрасывает состояние в начальное.
    fn reset(&mut self);
}

#[allow(clippy::cast_possible_truncation)] // index < 256 в цикле по таблице
fn crc32_table() -> [u32; 256] {
    let mut table = [0_u32; 256];
    for (index, slot) in table.iter_mut().enumerate() {
        let mut crc = u32::try_from(index).unwrap_or(0);
        for _ in 0..8 {
            if crc & 1 == 0 {
                crc >>= 1;
            } else {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            }
        }
        *slot = crc;
    }
    table
}

fn crc32_lookup_table() -> &'static [u32; 256] {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(crc32_table)
}

/// CRC-32 (IEEE 802.3, как `java.util.zip.CRC32`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Crc32 {
    state: u32,
}

impl Crc32 {
    /// Создаёт новый расчёт CRC-32.
    #[must_use]
    pub const fn new() -> Self {
        Self { state: 0 }
    }

    /// Текущее значение CRC-32.
    #[must_use]
    pub const fn value(&self) -> u32 {
        self.state
    }

    /// Добавляет данные в расчёт.
    pub fn update(&mut self, data: &[u8]) {
        let table = crc32_lookup_table();
        let mut crc = !self.state;
        for &byte in data {
            let index = usize::try_from((crc ^ u32::from(byte)) & 0xFF).unwrap_or(0);
            crc = (crc >> 8) ^ table[index];
        }
        self.state = !crc;
    }

    /// Сбрасывает расчёт в начальное состояние.
    pub const fn reset(&mut self) {
        self.state = 0;
    }
}

impl Digest for Crc32 {
    fn update(&mut self, data: &[u8]) {
        Self::update(self, data);
    }

    fn digest(&mut self) -> Vec<u8> {
        let bytes = self.state.to_be_bytes().to_vec();
        self.reset();
        bytes
    }

    fn reset(&mut self) {
        Self::reset(self);
    }
}

const ADLER_MOD: u32 = 65521;
const ADLER_CHUNK: usize = 5552;

/// Adler-32 (как `java.util.zip.Adler32`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adler32 {
    a: u32,
    b: u32,
}

impl Default for Adler32 {
    fn default() -> Self {
        Self::new()
    }
}

impl Adler32 {
    /// Создаёт новый расчёт Adler-32.
    #[must_use]
    pub const fn new() -> Self {
        Self { a: 1, b: 0 }
    }

    /// Текущее значение Adler-32.
    #[must_use]
    pub const fn value(&self) -> u32 {
        (self.b << 16) | self.a
    }

    /// Добавляет данные в расчёт.
    pub fn update(&mut self, data: &[u8]) {
        let mut a = self.a;
        let mut b = self.b;
        for chunk in data.chunks(ADLER_CHUNK) {
            for &byte in chunk {
                a += u32::from(byte);
                b += a;
            }
            a %= ADLER_MOD;
            b %= ADLER_MOD;
        }
        self.a = a;
        self.b = b;
    }

    /// Сбрасывает расчёт в начальное состояние.
    pub const fn reset(&mut self) {
        self.a = 1;
        self.b = 0;
    }
}

impl Digest for Adler32 {
    fn update(&mut self, data: &[u8]) {
        Self::update(self, data);
    }

    fn digest(&mut self) -> Vec<u8> {
        let bytes = self.value().to_be_bytes().to_vec();
        self.reset();
        bytes
    }

    fn reset(&mut self) {
        Self::reset(self);
    }
}

fn to_hex_lowercase(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0F)]));
    }
    out
}

/// Поток чтения, обновляющий дайджест прочитанными байтами
/// (`ChecksumInputStream`).
///
/// `get_checksum_bytes`/`get_checksum_string` завершают и сбрасывают дайджест
/// (как `MessageDigest.digest()` в Java): повторный вызов вернёт сумму пустых
/// данных.
#[derive(Debug)]
pub struct ChecksumInputStream<R, D> {
    inner: R,
    digest: D,
}

impl<R, D: Digest> ChecksumInputStream<R, D> {
    /// Оборачивает `inner` с указанным дайджестом.
    pub const fn new(inner: R, digest: D) -> Self {
        Self { inner, digest }
    }

    /// Ссылка на внутренний поток.
    pub const fn get_ref(&self) -> &R {
        &self.inner
    }

    /// Изменяемая ссылка на внутренний поток.
    pub const fn get_mut(&mut self) -> &mut R {
        &mut self.inner
    }

    /// Возвращает внутренний поток.
    pub fn into_inner(self) -> R {
        self.inner
    }

    /// Возвращает дайджест байтами и сбрасывает его.
    pub fn get_checksum_bytes(&mut self) -> Vec<u8> {
        self.digest.digest()
    }

    /// Возвращает дайджест шестнадцатеричной строкой в нижнем регистре и
    /// сбрасывает его.
    pub fn get_checksum_string(&mut self) -> String {
        to_hex_lowercase(&self.get_checksum_bytes())
    }
}

impl<R: Read, D: Digest> Read for ChecksumInputStream<R, D> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buf)?;
        if read > 0 {
            self.digest.update(&buf[..read]);
        }
        Ok(read)
    }
}

/// Поток записи, обновляющий дайджест записанными байтами
/// (`ChecksumOutputStream`).
///
/// В отличие от Java-оригинала, дайджест обновляется только фактически
/// записанными байтами (`Write::write` может записать меньше запрошенного).
#[derive(Debug)]
pub struct ChecksumOutputStream<W, D> {
    inner: W,
    digest: D,
}

impl<W, D: Digest> ChecksumOutputStream<W, D> {
    /// Оборачивает `inner` с указанным дайджестом.
    pub const fn new(inner: W, digest: D) -> Self {
        Self { inner, digest }
    }

    /// Ссылка на внутренний поток.
    pub const fn get_ref(&self) -> &W {
        &self.inner
    }

    /// Изменяемая ссылка на внутренний поток.
    pub const fn get_mut(&mut self) -> &mut W {
        &mut self.inner
    }

    /// Возвращает внутренний поток.
    pub fn into_inner(self) -> W {
        self.inner
    }

    /// Возвращает дайджест байтами и сбрасывает его.
    pub fn get_checksum_bytes(&mut self) -> Vec<u8> {
        self.digest.digest()
    }

    /// Возвращает дайджест шестнадцатеричной строкой в нижнем регистре и
    /// сбрасывает его.
    pub fn get_checksum_string(&mut self) -> String {
        to_hex_lowercase(&self.get_checksum_bytes())
    }
}

impl<W: Write, D: Digest> Write for ChecksumOutputStream<W, D> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        if written > 0 {
            self.digest.update(&buf[..written]);
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct ZeroOnceWriter {
        called: bool,
    }

    impl Write for ZeroOnceWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.called {
                self.called = false;
                return Ok(buf.len());
            }
            self.called = true;
            Ok(0)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn crc32__known_vector__matches() {
        let mut crc = Crc32::new();
        crc.update(b"123456789");
        assert_eq!(crc.value(), 0xCBF4_3926);
        crc.reset();
        assert_eq!(crc.value(), 0);
        assert_eq!(Crc32::default().value(), 0);
    }

    #[test]
    fn crc32__digest__big_endian_and_resets() {
        let mut crc = Crc32::new();
        crc.update(b"123456789");
        assert_eq!(crc.digest(), vec![0xCB, 0xF4, 0x39, 0x26]);
        assert_eq!(crc.value(), 0);
        assert_eq!(crc.digest(), vec![0, 0, 0, 0]);
    }

    #[test]
    fn crc32__digest_trait__delegates() {
        let mut crc = Crc32::new();
        Digest::update(&mut crc, b"abc");
        let first = Digest::digest(&mut crc);
        assert_eq!(first, 0x3524_41C2_u32.to_be_bytes());
        Digest::update(&mut crc, b"abc");
        Digest::reset(&mut crc);
        assert_eq!(crc.value(), 0);
    }

    #[test]
    fn adler32__known_vector__matches() {
        let mut adler = Adler32::new();
        assert_eq!(adler.value(), 1);
        adler.update(b"123456789");
        assert_eq!(adler.value(), 0x091E_01DE);
        adler.reset();
        assert_eq!(adler.value(), 1);
        assert_eq!(Adler32::default().value(), 1);
    }

    #[test]
    fn adler32__long_input_across_chunks__matches_incremental_reference() {
        let data: Vec<u8> = (0..12_000_u32).map(|value| (value % 251) as u8).collect();
        let mut adler = Adler32::new();
        adler.update(&data);

        let mut a = 1u32;
        let mut b = 0u32;
        for &byte in &data {
            a = (a + u32::from(byte)) % ADLER_MOD;
            b = (b + a) % ADLER_MOD;
        }
        assert_eq!(adler.value(), (b << 16) | a);
    }

    #[test]
    fn adler32__digest_trait__big_endian_and_resets() {
        let mut adler = Adler32::new();
        Digest::update(&mut adler, b"123456789");
        assert_eq!(Digest::digest(&mut adler), vec![0x09, 0x1E, 0x01, 0xDE]);
        assert_eq!(adler.value(), 1);
        Digest::reset(&mut adler);
        assert_eq!(adler.value(), 1);
    }

    #[test]
    fn to_hex_lowercase__bytes__matches_java_byte_utils() {
        assert_eq!(to_hex_lowercase(&[0x6D, 0x75, 0x0A, 0xFF]), "6d750aff");
        assert_eq!(to_hex_lowercase(&[]), "");
    }

    #[test]
    fn checksum_input__read__accumulates_digest_and_string() {
        let mut stream = ChecksumInputStream::new(Cursor::new(b"123456789"), Crc32::new());
        let mut out = Vec::new();
        stream.read_to_end(&mut out).unwrap();
        assert_eq!(out, b"123456789");
        assert_eq!(stream.get_checksum_string(), "cbf43926");
        // digest() сбрасывает состояние — как MessageDigest.digest() в Java.
        assert_eq!(stream.get_checksum_bytes(), vec![0, 0, 0, 0]);

        let mut fresh = ChecksumInputStream::new(Cursor::new(b"123456789"), Adler32::new());
        let mut out = Vec::new();
        fresh.read_to_end(&mut out).unwrap();
        assert_eq!(fresh.get_checksum_bytes(), vec![0x09, 0x1E, 0x01, 0xDE]);
    }

    #[test]
    fn checksum_input__empty_read__does_not_update() {
        let mut stream = ChecksumInputStream::new(Cursor::new(b"ab"), Crc32::new());
        assert_eq!(stream.read(&mut []).unwrap(), 0);
        assert_eq!(stream.get_checksum_bytes(), vec![0, 0, 0, 0]);
    }

    #[test]
    fn checksum_input__accessors__expose_inner() {
        let mut stream = ChecksumInputStream::new(Cursor::new(b"abc"), Crc32::new());
        assert_eq!(stream.get_ref().position(), 0);
        stream.get_mut().set_position(1);
        let mut buffer = [0_u8; 2];
        assert_eq!(stream.read(&mut buffer).unwrap(), 2);
        assert_eq!(stream.get_ref().position(), 3);
        assert_eq!(stream.into_inner().position(), 3);
    }

    #[test]
    fn checksum_output__write__accumulates_digest() {
        let mut stream = ChecksumOutputStream::new(Vec::new(), Crc32::new());
        stream.write_all(b"123456789").unwrap();
        stream.flush().unwrap();
        assert_eq!(stream.get_ref(), b"123456789");
        assert_eq!(stream.get_checksum_bytes(), vec![0xCB, 0xF4, 0x39, 0x26]);
        assert_eq!(stream.into_inner(), b"123456789");
    }

    #[test]
    fn checksum_output__string_and_accessors__work() {
        let mut stream = ChecksumOutputStream::new(Vec::new(), Adler32::new());
        stream.write_all(b"123456789").unwrap();
        assert_eq!(stream.get_checksum_string(), "091e01de");
        stream.get_mut().push(b'!');
        assert_eq!(stream.into_inner(), b"123456789!");
    }

    #[test]
    fn checksum_output__partial_and_zero_writes__count_only_written() {
        let mut stream = ChecksumOutputStream::new(ZeroOnceWriter { called: false }, Crc32::new());
        assert_eq!(stream.write(b"ab").unwrap(), 0);
        stream.write_all(b"123456789").unwrap();
        stream.flush().unwrap();
        assert_eq!(stream.get_checksum_string(), "cbf43926");
    }
}
