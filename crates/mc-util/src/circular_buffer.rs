//! Кольцевой байтовый буфер producer/consumer (порт `CircularByteBuffer` из
//! `commons-util`, оригинал Stephen Ostermiller).
//!
//! В Java один объект `CircularByteBuffer` отдаёт связанные `InputStream` и
//! `OutputStream`; в Rust буфер разделяется на [`CircularByteBufferReader`] и
//! [`CircularByteBufferWriter`] через [`CircularByteBuffer::split`]. Обе
//! половины потокобезопасны (`Mutex` + `Condvar`; ожидание вместо
//! `Thread.sleep(100)`), поддерживают ограниченный и растущий
//! (`INFINITE_SIZE`) режимы, блокирующую и неблокирующую запись, `mark`/`reset`.
//!
//! Ёмкость ограниченного буфера — это длина массива; полезно доступно
//! `capacity - 1` байт (один слот резервируется, чтобы отличать пустой буфер
//! от полного, как в оригинале). `capacity < 2` поднимается до 2.

use std::io::{self, Read, Write};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use crate::error::BufferOverflowException;

/// Размер буфера по умолчанию (как в Java-оригинале).
pub const DEFAULT_SIZE: usize = 1024;

struct Config {
    infinite: bool,
    blocking_write: bool,
}

struct State {
    buffer: Vec<u8>,
    read_position: usize,
    write_position: usize,
    mark_position: usize,
    mark_size: usize,
    config: Config,
    input_stream_closed: bool,
    output_stream_closed: bool,
}

impl State {
    const fn available(&self) -> usize {
        if self.read_position <= self.write_position {
            self.write_position - self.read_position
        } else {
            self.buffer.len() - (self.read_position - self.write_position)
        }
    }

    const fn marked(&self) -> usize {
        if self.mark_position <= self.read_position {
            self.read_position - self.mark_position
        } else {
            self.buffer.len() - (self.mark_position - self.read_position)
        }
    }

    const fn space_left(&self) -> usize {
        let used = self.marked() + self.available();
        self.buffer.len() - 1 - used
    }

    const fn ensure_mark(&mut self) {
        if self.marked() > self.mark_size {
            self.mark_position = self.read_position;
            self.mark_size = 0;
        }
    }

    fn resize(&mut self) {
        let old_len = self.buffer.len();
        let marked = self.marked();
        let available = self.available();
        let mut new_buffer = vec![0_u8; old_len * 2];
        if self.mark_position <= self.write_position {
            let length = self.write_position - self.mark_position;
            new_buffer[..length]
                .copy_from_slice(&self.buffer[self.mark_position..self.write_position]);
        } else {
            let first_len = old_len - self.mark_position;
            new_buffer[..first_len].copy_from_slice(&self.buffer[self.mark_position..]);
            let second_len = self.write_position;
            new_buffer[first_len..first_len + second_len]
                .copy_from_slice(&self.buffer[..second_len]);
        }
        self.buffer = new_buffer;
        self.mark_position = 0;
        self.read_position = marked;
        self.write_position = marked + available;
    }
}

struct Inner {
    state: Mutex<State>,
    readable: Condvar,
    writable: Condvar,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Кольцевой байтовый буфер; после [`split`](CircularByteBuffer::split) даёт
/// связанные половины для чтения и записи.
pub struct CircularByteBuffer {
    inner: Arc<Inner>,
}

impl CircularByteBuffer {
    /// Создаёт ограниченный буфер ёмкостью `size` с блокирующей записью.
    #[must_use]
    pub fn new(size: usize) -> Self {
        Self::with_blocking(size, true)
    }

    /// Создаёт ограниченный буфер ёмкостью `size` с заданным поведением записи.
    #[must_use]
    pub fn with_blocking(size: usize, blocking_write: bool) -> Self {
        Self::from_state(size.max(2), false, blocking_write)
    }

    /// Создаёт растущий буфер (`INFINITE_SIZE`) с блокирующей записью.
    #[must_use]
    pub fn infinite() -> Self {
        Self::infinite_with_blocking(true)
    }

    /// Создаёт растущий буфер (`INFINITE_SIZE`) с заданным поведением записи.
    #[must_use]
    pub fn infinite_with_blocking(blocking_write: bool) -> Self {
        Self::from_state(DEFAULT_SIZE, true, blocking_write)
    }

    fn from_state(size: usize, infinite: bool, blocking_write: bool) -> Self {
        let state = State {
            buffer: vec![0_u8; size],
            read_position: 0,
            write_position: 0,
            mark_position: 0,
            mark_size: 0,
            config: Config { infinite, blocking_write },
            input_stream_closed: false,
            output_stream_closed: false,
        };
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(state),
                readable: Condvar::new(),
                writable: Condvar::new(),
            }),
        }
    }

    /// Создаёт связанные половины чтения и записи.
    #[must_use]
    pub fn split(&self) -> (CircularByteBufferReader, CircularByteBufferWriter) {
        (
            CircularByteBufferReader { inner: Arc::clone(&self.inner) },
            CircularByteBufferWriter { inner: Arc::clone(&self.inner) },
        )
    }

    /// Очищает буфер, сбрасывает позиции и заново открывает потоки.
    pub fn clear(&self) {
        let mut state = self.inner.lock();
        state.read_position = 0;
        state.write_position = 0;
        state.mark_position = 0;
        state.mark_size = 0;
        state.input_stream_closed = false;
        state.output_stream_closed = false;
        drop(state);
        self.inner.readable.notify_all();
        self.inner.writable.notify_all();
    }

    /// Число байт, доступных для чтения.
    #[must_use]
    pub fn available(&self) -> usize {
        self.inner.lock().available()
    }

    /// Число байт, свободных для записи.
    #[must_use]
    pub fn space_left(&self) -> usize {
        self.inner.lock().space_left()
    }

    /// Текущая длина массива буфера (ёмкость ограниченного буфера или
    /// текущая аллокация растущего).
    #[must_use]
    pub fn size(&self) -> usize {
        self.inner.lock().buffer.len()
    }
}

/// Читающая половина [`CircularByteBuffer`].
pub struct CircularByteBufferReader {
    inner: Arc<Inner>,
}

impl CircularByteBufferReader {
    /// Число байт, доступных для чтения без блокировки.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку, если поток чтения закрыт.
    pub fn available(&self) -> io::Result<usize> {
        let state = self.inner.lock();
        if state.input_stream_closed {
            return Err(input_closed_error());
        }
        Ok(state.available())
    }

    /// Закрывает поток чтения; повторный вызов без эффекта.
    pub fn close(&mut self) {
        let mut state = self.inner.lock();
        state.input_stream_closed = true;
        drop(state);
        self.inner.writable.notify_all();
    }

    /// Ставит метку с ограничением `read_ahead_limit` байт.
    ///
    /// Как и в оригинале, метка игнорируется, если `size - 1 <= read_ahead_limit`.
    pub fn mark(&mut self, read_ahead_limit: usize) {
        let mut state = self.inner.lock();
        if state.buffer.len() - 1 > read_ahead_limit {
            state.mark_size = read_ahead_limit;
            state.mark_position = state.read_position;
        }
    }

    /// Возвращает позицию чтения к последней метке.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку, если поток чтения закрыт.
    pub fn reset(&mut self) -> io::Result<()> {
        let mut state = self.inner.lock();
        if state.input_stream_closed {
            return Err(input_closed_error());
        }
        state.read_position = state.mark_position;
        drop(state);
        Ok(())
    }

    /// Пропускает до `n` доступных байт, блокируясь при необходимости.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку, если поток чтения закрыт.
    pub fn skip(&mut self, n: usize) -> io::Result<usize> {
        let mut state = self.inner.lock();
        loop {
            if state.input_stream_closed {
                return Err(input_closed_error());
            }
            if n == 0 {
                return Ok(0);
            }
            let available = state.available();
            if available > 0 {
                let length = n.min(available);
                let first_len = length.min(state.buffer.len() - state.read_position);
                let second_len = length - first_len;
                if second_len > 0 {
                    state.read_position = second_len;
                } else {
                    state.read_position += length;
                }
                if state.read_position == state.buffer.len() {
                    state.read_position = 0;
                }
                state.ensure_mark();
                self.inner.writable.notify_all();
                return Ok(length);
            }
            if state.output_stream_closed {
                return Ok(0);
            }
            state = self.inner.readable.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Read for CircularByteBufferReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut state = self.inner.lock();
        loop {
            if state.input_stream_closed {
                return Err(input_closed_error());
            }
            if buf.is_empty() {
                return Ok(0);
            }
            let available = state.available();
            if available > 0 {
                let length = buf.len().min(available);
                let read_position = state.read_position;
                let first_len = length.min(state.buffer.len() - read_position);
                let second_len = length - first_len;
                buf[..first_len]
                    .copy_from_slice(&state.buffer[read_position..read_position + first_len]);
                if second_len > 0 {
                    buf[first_len..length].copy_from_slice(&state.buffer[..second_len]);
                    state.read_position = second_len;
                } else {
                    state.read_position += length;
                }
                if state.read_position == state.buffer.len() {
                    state.read_position = 0;
                }
                state.ensure_mark();
                self.inner.writable.notify_all();
                return Ok(length);
            }
            if state.output_stream_closed {
                return Ok(0);
            }
            state = self.inner.readable.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for CircularByteBufferReader {
    fn drop(&mut self) {
        self.close();
    }
}

/// Пишущая половина [`CircularByteBuffer`].
pub struct CircularByteBufferWriter {
    inner: Arc<Inner>,
}

impl CircularByteBufferWriter {
    /// Закрывает поток записи; читатель получит оставшиеся данные и затем EOF.
    ///
    /// Повторный вызов без эффекта.
    pub fn close(&mut self) {
        let mut state = self.inner.lock();
        state.output_stream_closed = true;
        drop(state);
        self.inner.readable.notify_all();
    }
}

impl Write for CircularByteBufferWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut state = self.inner.lock();
        let mut offset = 0_usize;
        let mut remaining = buf.len();
        while remaining > 0 {
            if state.output_stream_closed {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "OutputStream has been closed; cannot write to a closed OutputStream.",
                ));
            }
            if state.input_stream_closed {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "Buffer closed by InputStream; cannot write to a closed buffer.",
                ));
            }
            let mut space = state.space_left();
            if state.config.infinite {
                while space < remaining {
                    state.resize();
                    space = state.space_left();
                }
            } else if !state.config.blocking_write && space < remaining {
                return Err(BufferOverflowException.into());
            }
            let real_len = remaining.min(space);
            let write_position = state.write_position;
            let first_len = real_len.min(state.buffer.len() - write_position);
            let second_len = (real_len - first_len).min(state.mark_position.saturating_sub(1));
            let written = first_len + second_len;
            state.buffer[write_position..write_position + first_len]
                .copy_from_slice(&buf[offset..offset + first_len]);
            if second_len > 0 {
                state.buffer[..second_len]
                    .copy_from_slice(&buf[offset + first_len..offset + first_len + second_len]);
                state.write_position = second_len;
            } else {
                state.write_position += written;
            }
            if state.write_position == state.buffer.len() {
                state.write_position = 0;
            }
            offset += written;
            remaining -= written;
            self.inner.readable.notify_all();
            if remaining > 0 {
                state = self.inner.writable.wait(state).unwrap_or_else(PoisonError::into_inner);
            }
        }
        drop(state);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let state = self.inner.lock();
        if state.output_stream_closed {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "OutputStream has been closed; cannot flush a closed OutputStream.",
            ));
        }
        if state.input_stream_closed {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "Buffer closed by inputStream; cannot flush.",
            ));
        }
        drop(state);
        Ok(())
    }
}

impl Drop for CircularByteBufferWriter {
    fn drop(&mut self) {
        self.close();
    }
}

fn input_closed_error() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "InputStream has been closed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::VecDeque;
    use std::thread;

    fn is_overflow(error: &io::Error) -> bool {
        error.get_ref().and_then(|inner| inner.downcast_ref::<BufferOverflowException>()).is_some()
    }

    #[test]
    fn new__default_size_and_clamp__reported() {
        let buffer = CircularByteBuffer::new(DEFAULT_SIZE);
        assert_eq!(buffer.size(), DEFAULT_SIZE);
        assert_eq!(buffer.available(), 0);
        assert_eq!(buffer.space_left(), DEFAULT_SIZE - 1);

        let small = CircularByteBuffer::with_blocking(1, false);
        assert_eq!(small.size(), 2);
        assert_eq!(small.space_left(), 1);

        let infinite = CircularByteBuffer::infinite();
        assert_eq!(infinite.size(), DEFAULT_SIZE);
        assert_eq!(infinite.available(), 0);

        let infinite_non_blocking = CircularByteBuffer::infinite_with_blocking(false);
        assert_eq!(infinite_non_blocking.size(), DEFAULT_SIZE);
    }

    #[test]
    fn write__bounded__read_returns_bytes_in_order() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, mut writer) = buffer.split();
        assert_eq!(writer.write(b"hello").expect("write fits"), 5);
        assert_eq!(buffer.available(), 5);
        assert_eq!(buffer.space_left(), 2);
        let mut out = [0_u8; 3];
        assert_eq!(reader.read(&mut out).expect("read"), 3);
        assert_eq!(&out, b"hel");
        let mut out = [0_u8; 8];
        assert_eq!(reader.read(&mut out).expect("read"), 2);
        assert_eq!(&out[..2], b"lo");
        assert_eq!(buffer.available(), 0);
    }

    #[test]
    fn resize__infinite_with_mark_wrapped__preserves_data() {
        let buffer = CircularByteBuffer::infinite_with_blocking(false);
        let (mut reader, mut writer) = buffer.split();
        let initial: Vec<u8> = (0..100_u8).collect();
        writer.write_all(&initial).expect("write initial");
        let mut drained = vec![0_u8; initial.len()];
        reader.read_exact(&mut drained).expect("drain initial");
        reader.mark(50);
        let first: Vec<u8> = (0..=250_u8).cycle().take(1000).collect();
        writer.write_all(&first).expect("write wraps and fills");
        let second: Vec<u8> = (0..=200_u8).cycle().take(100).collect();
        // Эта запись не помещается в остаток буфера и вызывает resize при
        // mark_position > write_position (данные пересекли границу массива).
        writer.write_all(&second).expect("write triggers resize");
        assert!(buffer.size() > DEFAULT_SIZE);
        let mut out = vec![0_u8; first.len() + second.len()];
        reader.read_exact(&mut out).expect("read all");
        let mut expected = first;
        expected.extend(second);
        assert_eq!(out, expected);
    }

    #[test]
    fn write__non_blocking_full__returns_overflow_and_keeps_data() {
        let buffer = CircularByteBuffer::with_blocking(4, false);
        let (mut reader, mut writer) = buffer.split();
        writer.write_all(b"abc").expect("fits exactly");
        let error = writer.write(b"d").expect_err("full buffer must overflow");
        assert!(is_overflow(&error));
        assert!(error.to_string().contains("full"));
        assert_eq!(buffer.available(), 3);
        let mut out = [0_u8; 3];
        reader.read_exact(&mut out).expect("read");
        assert_eq!(&out, b"abc");
    }

    #[test]
    fn write__non_blocking_partial_request__nothing_written() {
        let buffer = CircularByteBuffer::with_blocking(4, false);
        let (mut reader, mut writer) = buffer.split();
        assert!(is_overflow(&writer.write(b"abcd").expect_err("too big")));
        assert_eq!(buffer.available(), 0);
        writer.write_all(b"ab").expect("fits");
        assert!(is_overflow(&writer.write(b"bc").expect_err("only one free slot")));
        let mut out = [0_u8; 2];
        reader.read_exact(&mut out).expect("read");
        assert_eq!(&out, b"ab");
    }

    #[test]
    fn write__empty_buffer__ok_zero_even_after_close() {
        let buffer = CircularByteBuffer::with_blocking(4, false);
        let (_reader, mut writer) = buffer.split();
        writer.close();
        assert_eq!(writer.write(b"").expect("empty write"), 0);
    }

    #[test]
    fn write__blocking__waits_for_reader_and_delivers_all() {
        let buffer = CircularByteBuffer::new(4);
        let (mut reader, mut writer) = buffer.split();
        thread::scope(|scope| {
            scope.spawn(|| {
                writer.write_all(b"hello world").expect("blocking write");
                writer.close();
            });
            let mut out = Vec::new();
            reader.read_to_end(&mut out).expect("read to end");
            assert_eq!(out, b"hello world");
        });
    }

    #[test]
    fn write__infinite__grows_and_preserves_data() {
        let buffer = CircularByteBuffer::infinite_with_blocking(false);
        let (mut reader, mut writer) = buffer.split();
        let data: Vec<u8> = (0..5000_u32).map(|value| (value % 251) as u8).collect();
        writer.write_all(&data).expect("infinite write");
        assert!(buffer.size() > DEFAULT_SIZE);
        assert_eq!(buffer.available(), data.len());
        let mut out = vec![0_u8; data.len()];
        reader.read_exact(&mut out).expect("read");
        assert_eq!(out, data);
    }

    #[test]
    fn write__reader_closed__returns_error() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, mut writer) = buffer.split();
        reader.close();
        let error = writer.write(b"x").expect_err("reader closed");
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn write__writer_closed__returns_error() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (_reader, mut writer) = buffer.split();
        writer.close();
        writer.close();
        let error = writer.write(b"x").expect_err("writer closed");
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn flush__open_closed_output_and_closed_input__behave() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (_reader, mut writer) = buffer.split();
        writer.flush().expect("open flush");
        writer.close();
        assert_eq!(writer.flush().expect_err("closed output").kind(), io::ErrorKind::BrokenPipe);

        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, mut writer) = buffer.split();
        reader.close();
        assert_eq!(writer.flush().expect_err("input closed").kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn read__writer_closed_after_data__returns_data_then_eof() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, mut writer) = buffer.split();
        writer.write_all(b"ab").expect("write");
        writer.close();
        let mut out = [0_u8; 4];
        assert_eq!(reader.read(&mut out).expect("first read"), 2);
        assert_eq!(&out[..2], b"ab");
        assert_eq!(reader.read(&mut out).expect("eof"), 0);
        assert_eq!(reader.available().expect("open"), 0);
    }

    #[test]
    fn read__closed_reader__returns_error_and_available_errors() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, _writer) = buffer.split();
        reader.close();
        let mut out = [0_u8; 1];
        assert_eq!(reader.read(&mut out).expect_err("closed").kind(), io::ErrorKind::BrokenPipe);
        assert_eq!(reader.available().expect_err("closed").kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn read__empty_buffer__returns_zero_without_blocking() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, _writer) = buffer.split();
        let mut out = [];
        assert_eq!(reader.read(&mut out).expect("empty read"), 0);
    }

    #[test]
    fn mark_and_reset__within_limit__replays_bytes() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, mut writer) = buffer.split();
        writer.write_all(b"abcdef").expect("write");
        reader.mark(3);
        let mut out = [0_u8; 3];
        reader.read_exact(&mut out).expect("read");
        assert_eq!(&out, b"abc");
        reader.reset().expect("reset");
        let mut replay = [0_u8; 6];
        reader.read_exact(&mut replay).expect("replay");
        assert_eq!(&replay, b"abcdef");
    }

    #[test]
    fn mark__limit_too_large__ignored() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, mut writer) = buffer.split();
        writer.write_all(b"abcdef").expect("write");
        // size - 1 == 7, условие 7 > limit не выполняется при limit == 7.
        reader.mark(7);
        let mut out = [0_u8; 2];
        reader.read_exact(&mut out).expect("read");
        reader.reset().expect("reset no mark");
        let mut next = [0_u8; 1];
        reader.read_exact(&mut next).expect("read next");
        assert_eq!(&next, b"c");
    }

    #[test]
    fn mark_and_reset__past_limit__reset_is_noop() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, mut writer) = buffer.split();
        writer.write_all(b"abcdef").expect("write");
        reader.mark(2);
        let mut out = [0_u8; 4];
        reader.read_exact(&mut out).expect("read past limit");
        reader.reset().expect("reset noop");
        let mut next = [0_u8; 1];
        reader.read_exact(&mut next).expect("read after reset");
        assert_eq!(&next, b"e");
    }

    #[test]
    fn mark_and_reset__after_close__reset_errors() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, _writer) = buffer.split();
        reader.mark(2);
        reader.close();
        assert_eq!(reader.reset().expect_err("closed").kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn mark_and_reset__wrapped_buffer__replays_marked_data() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, mut writer) = buffer.split();
        writer.write_all(b"abcd").expect("write");
        let mut out = [0_u8; 4];
        reader.read_exact(&mut out).expect("drain");
        // read == write == 4; пишем с переносом через границу массива.
        writer.write_all(b"efgh").expect("write wrap");
        reader.mark(4);
        let mut first = [0_u8; 4];
        reader.read_exact(&mut first).expect("read");
        assert_eq!(&first, b"efgh");
        reader.reset().expect("reset");
        let mut replay = [0_u8; 4];
        reader.read_exact(&mut replay).expect("replay");
        assert_eq!(&replay, b"efgh");
    }

    #[test]
    fn skip__available_data__advances_reader() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, mut writer) = buffer.split();
        writer.write_all(b"abcdef").expect("write");
        assert_eq!(reader.skip(0).expect("skip zero"), 0);
        assert_eq!(reader.skip(2).expect("skip two"), 2);
        let mut out = [0_u8; 4];
        reader.read_exact(&mut out).expect("read rest");
        assert_eq!(&out, b"cdef");
    }

    #[test]
    fn skip__more_than_available__returns_available() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, mut writer) = buffer.split();
        writer.write_all(b"abc").expect("write");
        assert_eq!(reader.skip(10).expect("skip all"), 3);
        writer.close();
        assert_eq!(reader.skip(10).expect("skip at eof"), 0);
    }

    #[test]
    fn skip__closed_reader__returns_error() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, _writer) = buffer.split();
        reader.close();
        assert_eq!(reader.skip(1).expect_err("closed").kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn skip__blocking__waits_for_data() {
        let buffer = CircularByteBuffer::new(8);
        let (mut reader, mut writer) = buffer.split();
        thread::scope(|scope| {
            scope.spawn(|| {
                writer.write_all(b"abc").expect("write");
                writer.close();
            });
            assert_eq!(reader.skip(2).expect("skip blocks then returns"), 2);
            let mut out = Vec::new();
            reader.read_to_end(&mut out).expect("read rest");
            assert_eq!(out, b"c");
        });
    }

    #[test]
    fn clear__resets_data_and_reopens_streams() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, mut writer) = buffer.split();
        writer.write_all(b"abc").expect("write");
        writer.close();
        let mut out = [0_u8; 4];
        assert_eq!(reader.read(&mut out).expect("read"), 3);
        assert_eq!(reader.read(&mut out).expect("eof"), 0);

        buffer.clear();
        assert_eq!(buffer.available(), 0);
        assert_eq!(buffer.space_left(), 7);
        writer.write_all(b"xy").expect("write after clear");
        let mut out = [0_u8; 2];
        reader.read_exact(&mut out).expect("read after clear");
        assert_eq!(&out, b"xy");
    }

    #[test]
    fn drop__writer__closes_output_for_reader() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (mut reader, writer) = buffer.split();
        drop(writer);
        let mut out = [0_u8; 1];
        assert_eq!(reader.read(&mut out).expect("eof"), 0);
    }

    #[test]
    fn drop__reader__closes_input_for_writer() {
        let buffer = CircularByteBuffer::with_blocking(8, false);
        let (reader, mut writer) = buffer.split();
        drop(reader);
        assert_eq!(
            writer.write(b"x").expect_err("reader dropped").kind(),
            io::ErrorKind::BrokenPipe
        );
    }

    #[derive(Debug, Clone)]
    enum Op {
        Write(Vec<u8>),
        Read(usize),
        Skip(usize),
        Mark(usize),
        Reset,
    }

    fn op_strategy() -> impl Strategy<Value = Op> {
        prop_oneof![
            prop::collection::vec(any::<u8>(), 0..=20).prop_map(Op::Write),
            (0_usize..=24).prop_map(Op::Read),
            (0_usize..=24).prop_map(Op::Skip),
            (0_usize..=32).prop_map(Op::Mark),
            Just(Op::Reset),
        ]
    }

    struct NaiveModel {
        capacity: usize,
        data: VecDeque<u8>,
        mark_valid: bool,
        mark_limit: usize,
        saved: Vec<u8>,
    }

    impl NaiveModel {
        fn new(capacity: usize) -> Self {
            Self {
                capacity,
                data: VecDeque::new(),
                mark_valid: false,
                mark_limit: 0,
                saved: Vec::new(),
            }
        }

        const fn space_left(&self) -> usize {
            let saved = if self.mark_valid { self.saved.len() } else { 0 };
            self.capacity - 1 - saved - self.data.len()
        }

        fn mark(&mut self, limit: usize) {
            if self.capacity - 1 > limit {
                self.mark_valid = true;
                self.mark_limit = limit;
                self.saved.clear();
            }
        }

        fn record_read(&mut self) {
            if self.mark_valid && self.saved.len() > self.mark_limit {
                self.mark_valid = false;
                self.saved.clear();
            }
        }
    }

    fn run_op(
        buffer: &CircularByteBuffer,
        reader: &mut CircularByteBufferReader,
        writer: &mut CircularByteBufferWriter,
        model: &mut NaiveModel,
        op: Op,
    ) {
        match op {
            Op::Write(bytes) => {
                let result = writer.write(&bytes);
                if bytes.is_empty() {
                    assert_eq!(result.expect("empty write"), 0);
                } else if model.space_left() >= bytes.len() {
                    assert_eq!(result.expect("write fits"), bytes.len());
                    model.data.extend(bytes);
                } else {
                    let error = result.expect_err("write must overflow");
                    assert!(is_overflow(&error));
                }
            }
            Op::Read(len) => {
                if model.data.is_empty() {
                    return;
                }
                let mut out = vec![0_u8; len];
                let n = reader.read(&mut out).expect("read");
                let expected_len = len.min(model.data.len());
                assert_eq!(n, expected_len);
                let expected: Vec<u8> = model.data.iter().take(n).copied().collect();
                assert_eq!(&out[..n], expected.as_slice());
                for byte in expected {
                    model.data.pop_front();
                    if model.mark_valid {
                        model.saved.push(byte);
                    }
                }
                model.record_read();
            }
            Op::Skip(n) => {
                if n == 0 {
                    assert_eq!(reader.skip(0).expect("skip zero"), 0);
                    return;
                }
                if model.data.is_empty() {
                    return;
                }
                let skipped = reader.skip(n).expect("skip");
                let expected_len = n.min(model.data.len());
                assert_eq!(skipped, expected_len);
                for _ in 0..expected_len {
                    let byte = model.data.pop_front().expect("data non-empty");
                    if model.mark_valid {
                        model.saved.push(byte);
                    }
                }
                model.record_read();
            }
            Op::Mark(limit) => {
                reader.mark(limit);
                model.mark(limit);
            }
            Op::Reset => {
                reader.reset().expect("reset");
                if model.mark_valid {
                    // Возвращаем прочитанное с момента метки в начало очереди.
                    let mut restored: Vec<u8> = model.saved.clone();
                    restored.extend(model.data.iter().copied());
                    model.data = restored.into();
                    model.saved.clear();
                }
            }
        }
        assert_eq!(buffer.available(), model.data.len(), "available mismatch");
        assert_eq!(buffer.space_left(), model.space_left(), "space_left mismatch");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(96))]

        #[test]
        fn circular_buffer__random_ops__matches_naive_model(
            size in 2_usize..=24,
            ops in prop::collection::vec(op_strategy(), 0..80),
        ) {
            let capacity = size.max(2);
            let buffer = CircularByteBuffer::with_blocking(capacity, false);
            let (mut reader, mut writer) = buffer.split();
            let mut model = NaiveModel::new(capacity);
            for op in ops {
                run_op(&buffer, &mut reader, &mut writer, &mut model, op);
            }
        }
    }
}
