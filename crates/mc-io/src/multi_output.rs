//! Множественный вывод (`MultiOutputStream`).
//!
//! В Java потоки хранятся в `Vector<OutputStream>` с методами
//! `removeOutputStream`/`containsOutputStream`/`enumOutputStream`. В Rust
//! потоки — обобщённый `Vec<W>` (гетерогенные — через `W = Box<dyn Write>`);
//! удаление/поиск по идентичности не нужны (управление списком через
//! `streams`/`into_streams`). `close` заменён на `Drop`.

use std::io::{self, Write};

/// Поток, дублирующий запись в несколько приёмников (`MultiOutputStream`).
///
/// Пока список пуст, поток работает как приёмник-«дырка»: запись и `flush`
/// успешны. При ошибке любого приёмника операция прерывается сразу, как в
/// Java-оригинале.
#[derive(Debug)]
pub struct MultiOutputStream<W: Write> {
    streams: Vec<W>,
}

impl<W: Write> Default for MultiOutputStream<W> {
    fn default() -> Self {
        Self::new()
    }
}

impl<W: Write> MultiOutputStream<W> {
    /// Создаёт пустой множественный поток.
    #[must_use]
    pub const fn new() -> Self {
        Self { streams: Vec::new() }
    }

    /// Добавляет приёмник в конец списка.
    pub fn add_output_stream(&mut self, output: W) {
        self.streams.push(output);
    }

    /// Список приёмников.
    #[must_use]
    pub fn streams(&self) -> &[W] {
        &self.streams
    }

    /// Возвращает список приёмников.
    #[must_use]
    pub fn into_streams(self) -> Vec<W> {
        self.streams
    }
}

impl<W: Write> Write for MultiOutputStream<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        for stream in &mut self.streams {
            stream.write_all(buf)?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        for stream in &mut self.streams {
            stream.flush()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FailingWriter {
        data: Vec<u8>,
        fail: bool,
    }

    impl Write for FailingWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.fail {
                return Err(io::Error::other("write failed"));
            }
            self.data.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            if self.fail {
                return Err(io::Error::other("flush failed"));
            }
            Ok(())
        }
    }

    #[test]
    fn new__empty__acts_as_sink() {
        let mut stream: MultiOutputStream<Vec<u8>> = MultiOutputStream::new();
        assert_eq!(stream.streams().len(), 0);
        assert_eq!(stream.write(b"abc").unwrap(), 3);
        stream.flush().unwrap();
        assert_eq!(stream.into_streams().len(), 0);
        let default: MultiOutputStream<Vec<u8>> = MultiOutputStream::default();
        assert_eq!(default.streams().len(), 0);
    }

    #[test]
    fn write__multiple__duplicates_data() {
        let mut stream = MultiOutputStream::new();
        stream.add_output_stream(Vec::new());
        stream.add_output_stream(Vec::new());
        stream.write_all(b"hello").unwrap();
        stream.flush().unwrap();
        let streams = stream.into_streams();
        assert_eq!(streams.len(), 2);
        assert_eq!(streams[0], b"hello");
        assert_eq!(streams[1], b"hello");
    }

    #[test]
    fn write__error__aborts_after_failing_stream() {
        let mut stream = MultiOutputStream::new();
        stream.add_output_stream(FailingWriter { data: Vec::new(), fail: true });
        stream.add_output_stream(FailingWriter { data: Vec::new(), fail: false });
        let error = stream.write(b"abc").unwrap_err();
        assert_eq!(error.to_string(), "write failed");
        let streams = stream.into_streams();
        assert_eq!(streams[1].data.len(), 0);
    }

    #[test]
    fn flush__error__propagates() {
        let mut stream = MultiOutputStream::new();
        stream.add_output_stream(FailingWriter { data: Vec::new(), fail: true });
        let error = stream.flush().unwrap_err();
        assert_eq!(error.to_string(), "flush failed");
    }

    #[test]
    fn write_and_flush__non_failing__forward() {
        let mut stream = MultiOutputStream::new();
        stream.add_output_stream(FailingWriter { data: Vec::new(), fail: false });
        stream.write_all(b"ok").unwrap();
        stream.flush().unwrap();
        let streams = stream.into_streams();
        assert_eq!(streams[0].data, b"ok");
    }

    #[test]
    fn write__empty_buffer__succeeds() {
        let mut stream = MultiOutputStream::new();
        stream.add_output_stream(Vec::new());
        assert_eq!(stream.write(&[]).unwrap(), 0);
    }
}
