//! Ограниченные потоки (`Bounded`, `BoundedInputStream`, `BoundedOutputStream`).
//!
//! Java `BoundedReader` (над `Reader<char>`) не портирован: в Rust строки —
//! UTF-8-байты, а аналог `Reader` из stdlib отсутствует; ограничение байт
//! даёт [`BoundedInputStream`]. `mark`/`reset`/`available` из
//! `BoundedInputStream` также не портированы — у [`std::io::Read`] таких
//! методов нет.

use std::io::{self, Read, Write};

use crate::error::StreamOutOfBoundException;

/// Общие методы ограниченных потоков (`Bounded`).
///
/// Предел `None` соответствует `-1` в Java-оригинале (поток без ограничения).
pub trait Bounded {
    /// Сколько всего байт разрешено прочитать/записать; `None` — без предела.
    fn allowed_bytes(&self) -> Option<u64>;

    /// Сколько байт уже прочитано/записано.
    fn processed_bytes(&self) -> u64;

    /// Сколько байт осталось до предела; `u64::MAX` для потока без предела.
    fn remaining_bytes(&self) -> u64;
}

fn limit_to_len(remaining: u64, len: usize) -> usize {
    let len_u64 = u64::try_from(len).unwrap_or(u64::MAX);
    let cap = remaining.min(len_u64);
    usize::try_from(cap).unwrap_or(len)
}

fn to_u64(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Поток чтения с пределом байт (`BoundedInputStream`).
///
/// При исчерпании предела `read`/`skip` либо возвращают конец потока
/// (`Ok(0)`), либо ошибку [`StreamOutOfBoundException`] в зависимости от
/// `throw_on_out_of_bound`. В отличие от Java, `HandleStreamOutOfBound`
/// возвращает `Ok(0)` только по контракту [`Read`], а чтение с пустым буфером
/// всегда даёт `Ok(0)`.
#[derive(Debug)]
pub struct BoundedInputStream<R> {
    inner: R,
    total_read: u64,
    allowed_bytes: Option<u64>,
    throw_on_out_of_bound: bool,
}

impl<R> BoundedInputStream<R> {
    /// Создаёт поток над `inner` с пределом `allowed_bytes` (`None` — без предела).
    ///
    /// Если `throw_on_out_of_bound` равно `true`, чтение/пропуск за пределами
    /// вернёт [`StreamOutOfBoundException`], иначе — конец потока.
    pub const fn new(inner: R, allowed_bytes: Option<u64>, throw_on_out_of_bound: bool) -> Self {
        Self { inner, total_read: 0, allowed_bytes, throw_on_out_of_bound }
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

    fn out_of_bound(&self) -> io::Result<()> {
        if self.throw_on_out_of_bound {
            return Err(
                StreamOutOfBoundException::new(self.allowed_bytes.unwrap_or(u64::MAX)).into()
            );
        }
        Ok(())
    }
}

impl<R> Bounded for BoundedInputStream<R> {
    fn allowed_bytes(&self) -> Option<u64> {
        self.allowed_bytes
    }

    fn processed_bytes(&self) -> u64 {
        self.total_read
    }

    fn remaining_bytes(&self) -> u64 {
        self.allowed_bytes.map_or(u64::MAX, |allowed| allowed.saturating_sub(self.total_read))
    }
}

impl<R: Read> BoundedInputStream<R> {
    /// Пропускает до `n` байт, не выходя за предел; возвращает число
    /// фактически пропущенных байт.
    ///
    /// Чтение с диска/сети заменяет `InputStream.skip`: у [`Read`] нет метода
    /// пропуска, поэтому байты вычитываются и отбрасываются.
    ///
    /// # Errors
    ///
    /// Ошибка внутреннего потока или [`StreamOutOfBoundException`], если
    /// предел уже исчерпан и поток создан с `throw_on_out_of_bound = true`.
    pub fn skip(&mut self, n: u64) -> io::Result<u64> {
        if n == 0 {
            return Ok(0);
        }
        let remaining = self.remaining_bytes();
        if remaining == 0 {
            self.out_of_bound()?;
            return Ok(0);
        }
        let mut remaining = remaining.min(n);
        let mut skipped = 0u64;
        let mut discard = [0_u8; 8192];
        while remaining > 0 {
            let want = limit_to_len(remaining, discard.len());
            let read = self.inner.read(&mut discard[..want])?;
            if read == 0 {
                break;
            }
            let read_u64 = to_u64(read);
            skipped = skipped.saturating_add(read_u64);
            remaining -= read_u64;
        }
        self.total_read = self.total_read.saturating_add(skipped);
        Ok(skipped)
    }
}

impl<R: Read> Read for BoundedInputStream<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let remaining = self.remaining_bytes();
        if remaining == 0 {
            self.out_of_bound()?;
            return Ok(0);
        }
        let can_read = limit_to_len(remaining, buf.len());
        let read = self.inner.read(&mut buf[..can_read])?;
        if read > 0 {
            self.total_read = self.total_read.saturating_add(to_u64(read));
        }
        Ok(read)
    }
}

/// Поток записи с пределом байт (`BoundedOutputStream`).
///
/// При достижении предела запись ненулевого буфера возвращает
/// [`StreamOutOfBoundException`]. Запись буфера больше остатка усекается до
/// остатка (как в Java-оригинале).
#[derive(Debug)]
pub struct BoundedOutputStream<W> {
    inner: W,
    total_written: u64,
    allowed_bytes: Option<u64>,
}

impl<W> BoundedOutputStream<W> {
    /// Создаёт поток над `inner` с пределом `allowed_bytes` (`None` — без предела).
    pub const fn new(inner: W, allowed_bytes: Option<u64>) -> Self {
        Self { inner, total_written: 0, allowed_bytes }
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
}

impl<W> Bounded for BoundedOutputStream<W> {
    fn allowed_bytes(&self) -> Option<u64> {
        self.allowed_bytes
    }

    fn processed_bytes(&self) -> u64 {
        self.total_written
    }

    fn remaining_bytes(&self) -> u64 {
        self.allowed_bytes.map_or(u64::MAX, |allowed| allowed.saturating_sub(self.total_written))
    }
}

impl<W: Write> Write for BoundedOutputStream<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let remaining = self.remaining_bytes();
        if remaining == 0 {
            return Err(
                StreamOutOfBoundException::new(self.allowed_bytes.unwrap_or(u64::MAX)).into()
            );
        }
        let can_write = limit_to_len(remaining, buf.len());
        let written = self.inner.write(&buf[..can_write])?;
        if written > 0 {
            self.total_written = self.total_written.saturating_add(to_u64(written));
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

    const TEST_BYTES: &[u8] = b"mucommander";

    #[test]
    fn bounded_input__counters__track_reads_and_skips() {
        let mut stream = BoundedInputStream::new(Cursor::new(TEST_BYTES), Some(4), true);
        assert_eq!(stream.allowed_bytes(), Some(4));
        assert_eq!(stream.processed_bytes(), 0);
        assert_eq!(stream.remaining_bytes(), 4);

        let mut byte = [0_u8; 1];
        assert_eq!(stream.read(&mut byte).unwrap(), 1);
        assert_eq!(byte, [b'm']);
        assert_eq!(stream.processed_bytes(), 1);
        assert_eq!(stream.remaining_bytes(), 3);

        let mut two = [0_u8; 2];
        assert_eq!(stream.read(&mut two).unwrap(), 2);
        assert_eq!(&two, b"uc");
        assert_eq!(stream.processed_bytes(), 3);
        assert_eq!(stream.remaining_bytes(), 1);

        assert_eq!(stream.skip(1).unwrap(), 1);
        assert_eq!(stream.processed_bytes(), 4);
        assert_eq!(stream.remaining_bytes(), 0);
        assert_eq!(stream.allowed_bytes(), Some(4));
    }

    #[test]
    fn bounded_input__limit_reached_with_throw__errors() {
        let mut stream = BoundedInputStream::new(Cursor::new(TEST_BYTES), Some(1), true);
        let mut byte = [0_u8; 1];
        assert_eq!(stream.read(&mut byte).unwrap(), 1);

        let error = stream.read(&mut byte).unwrap_err();
        assert_eq!(
            error.get_ref().and_then(|e| e.downcast_ref::<StreamOutOfBoundException>()),
            Some(&StreamOutOfBoundException::new(1))
        );
        assert_eq!(stream.processed_bytes(), 1);

        let skip_error = stream.skip(1).unwrap_err();
        assert!(
            skip_error
                .get_ref()
                .and_then(|e| e.downcast_ref::<StreamOutOfBoundException>())
                .is_some()
        );
    }

    #[test]
    fn bounded_input__limit_reached_without_throw__returns_eof() {
        let mut stream = BoundedInputStream::new(Cursor::new(TEST_BYTES), Some(1), false);
        let mut byte = [0_u8; 1];
        assert_eq!(stream.read(&mut byte).unwrap(), 1);
        assert_eq!(stream.read(&mut byte).unwrap(), 0);
        assert_eq!(stream.skip(1).unwrap(), 0);
        assert_eq!(stream.processed_bytes(), 1);
    }

    #[test]
    fn bounded_input__chunk_larger_than_remaining__reads_only_remaining() {
        let mut stream = BoundedInputStream::new(Cursor::new(TEST_BYTES), Some(4), true);
        let mut buffer = [0_u8; 6];
        let read = stream.read(&mut buffer).unwrap();
        assert_eq!(read, 4);
        assert_eq!(&buffer[..4], b"muco");
        assert_eq!(stream.processed_bytes(), 4);
        assert_eq!(stream.remaining_bytes(), 0);
    }

    #[test]
    fn bounded_input__unbounded__reads_all() {
        let mut stream = BoundedInputStream::new(Cursor::new(TEST_BYTES), None, true);
        assert_eq!(stream.allowed_bytes(), None);
        assert_eq!(stream.remaining_bytes(), u64::MAX);
        let mut out = Vec::new();
        stream.read_to_end(&mut out).unwrap();
        assert_eq!(out, TEST_BYTES);
        assert_eq!(stream.processed_bytes(), 11);
        assert_eq!(stream.remaining_bytes(), u64::MAX);
    }

    #[test]
    fn bounded_input__empty_buffer__returns_zero_even_at_limit() {
        let mut stream = BoundedInputStream::new(Cursor::new(TEST_BYTES), Some(0), true);
        assert_eq!(stream.read(&mut []).unwrap(), 0);
        assert_eq!(stream.skip(0).unwrap(), 0);
    }

    #[test]
    fn bounded_input__skip_more_than_available__stops_at_eof() {
        let mut stream = BoundedInputStream::new(Cursor::new(TEST_BYTES), Some(20), false);
        assert_eq!(stream.skip(100).unwrap(), 11);
        assert_eq!(stream.processed_bytes(), 11);
    }

    #[test]
    fn bounded_input__accessors__expose_inner() {
        let mut stream = BoundedInputStream::new(Cursor::new(TEST_BYTES), None, false);
        assert_eq!(stream.get_ref().position(), 0);
        stream.get_mut().set_position(2);
        assert_eq!(stream.read(&mut [0_u8; 1]).unwrap(), 1);
        assert_eq!(stream.get_ref().position(), 3);
        let inner = stream.into_inner();
        assert_eq!(inner.position(), 3);
    }

    #[test]
    fn bounded_output__write__truncates_to_remaining() {
        let mut stream = BoundedOutputStream::new(Vec::new(), Some(4));
        assert_eq!(stream.allowed_bytes(), Some(4));
        assert_eq!(stream.write(b"a").unwrap(), 1);
        assert_eq!(stream.write(b"bc").unwrap(), 2);
        assert_eq!(stream.processed_bytes(), 3);
        assert_eq!(stream.remaining_bytes(), 1);
        // Буфер больше остатка: записывается только остаток.
        assert_eq!(stream.write(b"def").unwrap(), 1);
        assert_eq!(stream.processed_bytes(), 4);
        assert_eq!(stream.remaining_bytes(), 0);
        stream.flush().unwrap();
        assert_eq!(stream.get_ref(), b"abcd");
    }

    #[test]
    fn bounded_output__limit_reached__errors() {
        let mut stream = BoundedOutputStream::new(Vec::new(), Some(2));
        stream.write_all(b"xy").unwrap();
        let error = stream.write(b"z").unwrap_err();
        assert_eq!(
            error.get_ref().and_then(|e| e.downcast_ref::<StreamOutOfBoundException>()),
            Some(&StreamOutOfBoundException::new(2))
        );
        assert_eq!(stream.write(&[]).unwrap(), 0);
        assert_eq!(stream.processed_bytes(), 2);
    }

    #[test]
    fn bounded_output__write_all_beyond_limit__errors_after_partial_write() {
        let mut stream = BoundedOutputStream::new(Vec::new(), Some(2));
        let error = stream.write_all(b"xyz").unwrap_err();
        assert!(
            error.get_ref().and_then(|e| e.downcast_ref::<StreamOutOfBoundException>()).is_some()
        );
        assert_eq!(stream.get_ref(), b"xy");
    }

    #[test]
    fn bounded_output__unbounded__writes_all() {
        let mut stream = BoundedOutputStream::new(Vec::new(), None);
        assert_eq!(stream.allowed_bytes(), None);
        assert_eq!(stream.remaining_bytes(), u64::MAX);
        stream.write_all(b"hello").unwrap();
        assert_eq!(stream.processed_bytes(), 5);
        assert_eq!(stream.remaining_bytes(), u64::MAX);
        stream.flush().unwrap();
        assert_eq!(stream.into_inner(), b"hello");
    }

    #[test]
    fn bounded_output__zero_byte_write__does_not_increment() {
        struct ZeroWriter;
        impl Write for ZeroWriter {
            fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
                Ok(0)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut stream = BoundedOutputStream::new(ZeroWriter, None);
        assert_eq!(stream.write(b"abc").unwrap(), 0);
        assert_eq!(stream.processed_bytes(), 0);
        stream.flush().unwrap();
    }

    #[test]
    fn bounded_output__accessors__expose_inner() {
        let mut stream = BoundedOutputStream::new(Vec::new(), None);
        stream.write_all(b"ab").unwrap();
        assert_eq!(stream.get_ref(), b"ab");
        stream.get_mut().push(b'c');
        assert_eq!(stream.into_inner(), b"abc");
    }
}
