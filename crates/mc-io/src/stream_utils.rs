//! Утилиты потокового копирования (`StreamUtils`).
//!
//! В Rust часть Java-методов покрывается стандартной библиотекой и не
//! дублируется:
//!
//! - `readFully` → [`std::io::Read::read_exact`];
//! - `readUntilEOF` → `std::io::copy(&mut input, &mut std::io::sink())`;
//! - `readAsString` → [`std::io::Read::read_to_string`] (UTF-8);
//! - `fillWithConstant` → `std::io::copy(&mut std::io::repeat(value).take(len), out)`;
//! - `transcode` не портирован: вне `commons-io` не используется, а смена
//!   произвольных кодировок требует charset-слоя (отложено в бэклог до
//!   этапа 3.2/6).
//!
//! Сохранены методы, у которых есть собственная семантика:
//! [`copy_stream`] (различает ошибки чтения/записи и считает записанные
//! байты), [`copy_chunk`] (копирование блока по произвольным смещениям),
//! [`skip_fully`] и [`read_up_to`].

use std::io::{self, Read, Write};

use crate::buffer_pool::INITIAL_DEFAULT_BUFFER_SIZE;
use crate::error::{FileTransferError, FileTransferException};
use crate::random_access::{RandomAccessRead, RandomAccessWrite};

const SKIP_BUFFER_SIZE: usize = 8192;

fn to_u64(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Копирует весь поток `input` в `output` буфером по умолчанию (64 `КиБ`).
///
/// Аналог `StreamUtils.copyStream(in, out)`. Потоки не закрываются.
///
/// # Errors
///
/// [`FileTransferException`] с причиной `READING_SOURCE`/`WRITING_DESTINATION`
/// и числом уже записанных байт.
pub fn copy_stream<R: Read + ?Sized, W: Write + ?Sized>(
    input: &mut R,
    output: &mut W,
) -> Result<u64, FileTransferException> {
    copy_stream_with_buffer_size(input, output, INITIAL_DEFAULT_BUFFER_SIZE)
}

/// Копирует весь поток `input` в `output` буфером `buffer_size` байт
/// (минимум 1).
///
/// # Errors
///
/// [`FileTransferException`] с причиной `READING_SOURCE`/`WRITING_DESTINATION`.
pub fn copy_stream_with_buffer_size<R: Read + ?Sized, W: Write + ?Sized>(
    input: &mut R,
    output: &mut W,
    buffer_size: usize,
) -> Result<u64, FileTransferException> {
    copy_stream_limited(input, output, buffer_size, u64::MAX)
}

/// Копирует не более `length` байт из `input` в `output` буфером
/// `buffer_size` байт (минимум 1).
///
/// # Errors
///
/// [`FileTransferException`] с причиной `READING_SOURCE`/`WRITING_DESTINATION`.
pub fn copy_stream_limited<R: Read + ?Sized, W: Write + ?Sized>(
    input: &mut R,
    output: &mut W,
    buffer_size: usize,
    length: u64,
) -> Result<u64, FileTransferException> {
    let mut buffer = vec![0_u8; buffer_size.max(1)];
    copy_stream_with_buffer(input, output, &mut buffer, length)
}

/// Копирует не более `length` байт из `input` в `output`, используя
/// переданный буфер.
///
/// Пустой буфер копирует 0 байт. `Ok(0)` от [`Read::read`] трактуется как
/// конец потока (в Java `read` возвращал `-1`).
///
/// # Errors
///
/// [`FileTransferException`] с причиной `READING_SOURCE`/`WRITING_DESTINATION`
/// и числом уже записанных байт.
pub fn copy_stream_with_buffer<R: Read + ?Sized, W: Write + ?Sized>(
    input: &mut R,
    output: &mut W,
    buffer: &mut [u8],
    length: u64,
) -> Result<u64, FileTransferException> {
    let mut remaining = length;
    let mut total = 0u64;
    let buffer_len = to_u64(buffer.len());
    while remaining > 0 {
        let want_u64 = remaining.min(buffer_len);
        let want = usize::try_from(want_u64).unwrap_or(buffer.len());
        if want == 0 {
            break;
        }
        let read = match input.read(&mut buffer[..want]) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) => {
                return Err(FileTransferException::with_source(
                    FileTransferError::ReadingSource,
                    total,
                    error,
                ));
            }
        };
        if let Err(error) = output.write_all(&buffer[..read]) {
            return Err(FileTransferException::with_source(
                FileTransferError::WritingDestination,
                total,
                error,
            ));
        }
        let read_u64 = to_u64(read);
        remaining -= read_u64;
        total += read_u64;
    }
    Ok(total)
}

/// Копирует `length` байт из `source`, начиная со смещения `src_offset`, в
/// `destination` со смещения `dest_offset` буфером по умолчанию.
///
/// Аналог `StreamUtils.copyChunk(rais, raos, srcOffset, destOffset, length)`.
///
/// # Errors
///
/// Ошибка ввода-вывода позиционирования, чтения или записи.
pub fn copy_chunk<R: RandomAccessRead + ?Sized, W: RandomAccessWrite + ?Sized>(
    source: &mut R,
    destination: &mut W,
    src_offset: u64,
    dest_offset: u64,
    length: u64,
) -> io::Result<()> {
    copy_chunk_buffered(
        source,
        destination,
        src_offset,
        dest_offset,
        length,
        INITIAL_DEFAULT_BUFFER_SIZE,
    )
}

/// Копирует `length` байт между потоками произвольного доступа буфером
/// `buffer_size` байт (минимум 1).
///
/// # Errors
///
/// Ошибка ввода-вывода позиционирования, чтения или записи.
pub fn copy_chunk_buffered<R: RandomAccessRead + ?Sized, W: RandomAccessWrite + ?Sized>(
    source: &mut R,
    destination: &mut W,
    src_offset: u64,
    dest_offset: u64,
    length: u64,
    buffer_size: usize,
) -> io::Result<()> {
    source.seek(src_offset)?;
    destination.seek(dest_offset)?;
    let mut buffer = vec![0_u8; buffer_size.max(1)];
    let buffer_len = to_u64(buffer.len());
    let mut remaining = length;
    while remaining > 0 {
        let want = usize::try_from(remaining.min(buffer_len)).unwrap_or(buffer.len());
        source.read_exact(&mut buffer[..want])?;
        destination.write_all(&buffer[..want])?;
        remaining -= to_u64(want);
    }
    Ok(())
}

/// Пропускает ровно `n` байт из `input`.
///
/// В отличие от Java-оригинала, байты вычитываются в буфер и отбрасываются
/// (у [`Read`] нет `skip`); если поток кончился раньше — ошибка
/// [`io::ErrorKind::UnexpectedEof`] (в Java `EOFException`).
///
/// # Errors
///
/// Ошибка ввода-вывода или `UnexpectedEof`.
pub fn skip_fully<R: Read + ?Sized>(input: &mut R, n: u64) -> io::Result<()> {
    if n == 0 {
        return Ok(());
    }
    let mut remaining = n;
    let mut buffer = [0_u8; SKIP_BUFFER_SIZE];
    while remaining > 0 {
        let want =
            usize::try_from(remaining.min(to_u64(SKIP_BUFFER_SIZE))).unwrap_or(SKIP_BUFFER_SIZE);
        let read = input.read(&mut buffer[..want])?;
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "end of stream reached while skipping",
            ));
        }
        remaining -= to_u64(read);
    }
    Ok(())
}

/// Читает до `buffer.len()` байт (повторяя [`Read::read`] до заполнения
/// буфера или конца потока) и возвращает число прочитанных байт.
///
/// # Errors
///
/// Ошибка ввода-вывода.
pub fn read_up_to<R: Read + ?Sized>(input: &mut R, buffer: &mut [u8]) -> io::Result<usize> {
    let mut total = 0usize;
    while total < buffer.len() {
        let read = input.read(&mut buffer[total..])?;
        if read == 0 {
            break;
        }
        total += read;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random_access::RandomAccess;
    use std::error::Error;
    use std::io::Cursor;

    struct FailingReader {
        remaining_ok: usize,
    }

    impl Read for FailingReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.remaining_ok == 0 {
                return Err(io::Error::other("read failed"));
            }
            let n = self.remaining_ok.min(buf.len());
            for byte in &mut buf[..n] {
                *byte = b'x';
            }
            self.remaining_ok -= n;
            Ok(n)
        }
    }

    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("write failed"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct ChunkedReader {
        data: Vec<u8>,
        position: usize,
        chunk: usize,
    }

    impl Read for ChunkedReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let available = self.data.len() - self.position;
            let n = available.min(buf.len()).min(self.chunk);
            buf[..n].copy_from_slice(&self.data[self.position..self.position + n]);
            self.position += n;
            Ok(n)
        }
    }

    struct MemoryFile {
        data: Vec<u8>,
        offset: u64,
    }

    impl MemoryFile {
        fn new(data: &[u8]) -> Self {
            Self { data: data.to_vec(), offset: 0 }
        }
    }

    impl Read for MemoryFile {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let start = usize::try_from(self.offset).unwrap().min(self.data.len());
            let n = (self.data.len() - start).min(buf.len());
            buf[..n].copy_from_slice(&self.data[start..start + n]);
            self.offset = u64::try_from(start + n).unwrap();
            Ok(n)
        }
    }

    impl Write for MemoryFile {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let start = usize::try_from(self.offset).unwrap();
            let end = start + buf.len();
            if self.data.len() < end {
                self.data.resize(end, 0);
            }
            self.data[start..end].copy_from_slice(buf);
            self.offset = u64::try_from(end).unwrap();
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl RandomAccess for MemoryFile {
        fn get_offset(&mut self) -> io::Result<u64> {
            Ok(self.offset)
        }

        fn get_length(&mut self) -> io::Result<u64> {
            Ok(u64::try_from(self.data.len()).unwrap())
        }

        fn seek(&mut self, offset: u64) -> io::Result<()> {
            self.offset = offset;
            Ok(())
        }
    }

    impl RandomAccessWrite for MemoryFile {
        fn set_length(&mut self, new_length: u64) -> io::Result<()> {
            self.data.resize(usize::try_from(new_length).unwrap(), 0);
            Ok(())
        }
    }

    #[test]
    fn copy_stream__default_buffer__copies_all() {
        let data = vec![7_u8; 70_000];
        let mut input = Cursor::new(data.clone());
        let mut output = Vec::new();
        let copied = copy_stream(&mut input, &mut output).unwrap();
        assert_eq!(copied, 70_000);
        assert_eq!(output, data);
    }

    #[test]
    fn copy_stream_with_buffer_size__custom_buffer__copies_all() {
        let mut input = Cursor::new(b"abcdef".to_vec());
        let mut output = Vec::new();
        assert_eq!(copy_stream_with_buffer_size(&mut input, &mut output, 2).unwrap(), 6);
        assert_eq!(output, b"abcdef");
    }

    #[test]
    fn copy_stream_with_buffer_size__zero_buffer__uses_one_byte() {
        let mut input = Cursor::new(b"abc".to_vec());
        let mut output = Vec::new();
        assert_eq!(copy_stream_with_buffer_size(&mut input, &mut output, 0).unwrap(), 3);
        assert_eq!(output, b"abc");
    }

    #[test]
    fn copy_stream_limited__length__stops_at_limit() {
        let mut input = Cursor::new(b"0123456789".to_vec());
        let mut output = Vec::new();
        assert_eq!(copy_stream_limited(&mut input, &mut output, 4, 3).unwrap(), 3);
        assert_eq!(output, b"012");
        assert_eq!(input.position(), 3);

        let mut output = Vec::new();
        assert_eq!(copy_stream_limited(&mut input, &mut output, 4, 0).unwrap(), 0);
        assert_eq!(output, b"");
    }

    #[test]
    fn copy_stream_with_buffer__empty_buffer__copies_nothing() {
        let mut input = Cursor::new(b"abc".to_vec());
        let mut output = Vec::new();
        assert_eq!(copy_stream_with_buffer(&mut input, &mut output, &mut [], 10).unwrap(), 0);
        assert_eq!(output, b"");
    }

    #[test]
    fn copy_stream_with_buffer__length_beyond_eof__stops_at_eof() {
        let mut input = Cursor::new(b"abc".to_vec());
        let mut output = Vec::new();
        let mut buffer = [0_u8; 2];
        assert_eq!(copy_stream_with_buffer(&mut input, &mut output, &mut buffer, 100).unwrap(), 3);
        assert_eq!(output, b"abc");
    }

    #[test]
    fn copy_stream__read_error__reports_reading_source() {
        let mut reader = FailingReader { remaining_ok: 2 };
        let mut output = Vec::new();
        let error = copy_stream(&mut reader, &mut output).unwrap_err();
        assert_eq!(error.reason(), FileTransferError::ReadingSource);
        assert_eq!(error.bytes_written(), 2);
        assert_eq!(output, b"xx");
        assert!(error.source().is_some());
    }

    #[test]
    fn copy_stream__write_error__reports_writing_destination() {
        let mut input = Cursor::new(b"abcdef".to_vec());
        let mut failing = FailingWriter;
        let error = copy_stream(&mut input, &mut failing).unwrap_err();
        assert_eq!(error.reason(), FileTransferError::WritingDestination);
        assert_eq!(error.bytes_written(), 0);
        assert!(error.source().is_some());
        failing.flush().unwrap();
    }

    #[test]
    fn copy_chunk__default_buffer__copies_at_offsets() {
        let mut source = MemoryFile::new(b"0123456789");
        let mut destination = MemoryFile::new(b"__________");
        copy_chunk(&mut source, &mut destination, 2, 3, 4).unwrap();
        assert_eq!(destination.data, b"___2345___");
        assert_eq!(source.offset, 6);
        assert_eq!(destination.offset, 7);
        assert_eq!(source.get_offset().unwrap(), 6);
        assert_eq!(destination.get_length().unwrap(), 10);
        destination.flush().unwrap();
        destination.set_length(4).unwrap();
        assert_eq!(destination.get_length().unwrap(), 4);

        let mut empty = MemoryFile::new(b"");
        copy_chunk_buffered(&mut source, &mut empty, 0, 0, 3, 2).unwrap();
        assert_eq!(empty.data, b"012");
    }

    #[test]
    fn copy_chunk_buffered__custom_buffer__copies_and_clamps() {
        let mut source = MemoryFile::new(b"abcdefghij");
        let mut destination = MemoryFile::new(b"......");
        copy_chunk_buffered(&mut source, &mut destination, 1, 0, 6, 2).unwrap();
        assert_eq!(destination.data, b"bcdefg");
    }

    #[test]
    fn copy_chunk__read_past_end__returns_unexpected_eof() {
        let mut source = MemoryFile::new(b"abc");
        let mut destination = MemoryFile::new(b"");
        let error = copy_chunk(&mut source, &mut destination, 0, 0, 5).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn skip_fully__bytes__skips_exact_count() {
        let mut input = Cursor::new(b"0123456789".to_vec());
        skip_fully(&mut input, 0).unwrap();
        assert_eq!(input.position(), 0);
        skip_fully(&mut input, 4).unwrap();
        let mut rest = Vec::new();
        input.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"456789");
    }

    #[test]
    fn skip_fully__more_than_buffer__loops() {
        let mut input = Cursor::new(vec![0_u8; 10_000]);
        skip_fully(&mut input, 9_000).unwrap();
        assert_eq!(input.position(), 9_000);
    }

    #[test]
    fn skip_fully__eof_early__returns_unexpected_eof() {
        let mut input = Cursor::new(b"abc".to_vec());
        let error = skip_fully(&mut input, 5).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn read_up_to__short_and_full_reads__return_count() {
        let mut input = Cursor::new(b"abc".to_vec());
        let mut buffer = [0_u8; 8];
        assert_eq!(read_up_to(&mut input, &mut buffer).unwrap(), 3);
        assert_eq!(&buffer[..3], b"abc");

        let mut input = ChunkedReader { data: b"abcdefgh".to_vec(), position: 0, chunk: 3 };
        let mut buffer = [0_u8; 5];
        assert_eq!(read_up_to(&mut input, &mut buffer).unwrap(), 5);
        assert_eq!(&buffer, b"abcde");

        let mut empty = [0_u8; 0];
        assert_eq!(read_up_to(&mut input, &mut empty).unwrap(), 0);
    }

    #[test]
    fn read_up_to__error__propagates() {
        let mut reader = FailingReader { remaining_ok: 1 };
        let mut buffer = [0_u8; 4];
        let error = read_up_to(&mut reader, &mut buffer).unwrap_err();
        assert_eq!(error.to_string(), "read failed");
    }
}
