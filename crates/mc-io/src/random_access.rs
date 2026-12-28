//! Потоки с произвольным доступом (`RandomAccess`, `BlockRandomInputStream`,
//! `BufferedRandomOutputStream`).
//!
//! В Java `RandomAccessInputStream`/`RandomAccessOutputStream` — абстрактные
//! классы, а `FilterRandomAccessInputStream`/`FilteredRandomOutputStream` —
//! их делегирующие базы для переопределения отдельных методов. В Rust это
//! трейты [`RandomAccess`], [`RandomAccessRead`], [`RandomAccessWrite`]:
//! делегирующие базы не нужны (тип реализует трейты напрямую), а `close`
//! заменён на `Drop`. `mark`/`reset` не портированы — для потока с
//! произвольным доступом это `get_offset` + `seek`.
//!
//! `skip` в [`RandomAccessRead`] исправляет переполнение `long`/обрезку до
//! `int`, которая была в Java при пропуске более 2 `ГиБ`.

use std::io::{self, Read, Write};

/// Общий интерфейс потоков с произвольным доступом (`RandomAccess`).
pub trait RandomAccess {
    /// Текущее смещение от начала потока.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода.
    fn get_offset(&mut self) -> io::Result<u64>;

    /// Длина потока в байтах.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода.
    fn get_length(&mut self) -> io::Result<u64>;

    /// Устанавливает смещение (может быть за концом потока).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода.
    fn seek(&mut self, offset: u64) -> io::Result<()>;
}

/// Поток чтения с произвольным доступом (`RandomAccessInputStream`).
pub trait RandomAccessRead: Read + RandomAccess {
    /// Пропускает до `n` байт, не выходя за длину потока; возвращает число
    /// фактически пропущенных байт.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода.
    fn skip(&mut self, n: u64) -> io::Result<u64> {
        if n == 0 {
            return Ok(0);
        }
        let offset = self.get_offset()?;
        let length = self.get_length()?;
        if offset >= length {
            return Ok(0);
        }
        let new_offset = offset.saturating_add(n).min(length);
        self.seek(new_offset)?;
        Ok(new_offset - offset)
    }
}

impl<T: Read + RandomAccess + ?Sized> RandomAccessRead for T {}

/// Поток записи с произвольным доступом (`RandomAccessOutputStream`).
pub trait RandomAccessWrite: Write + RandomAccess {
    /// Устанавливает длину потока (усечение или расширение).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода.
    fn set_length(&mut self, new_length: u64) -> io::Result<()>;
}

/// Источник блоков для [`BlockRandomInputStream`]
/// (`BlockRandomInputStream.readBlock` + `getLength`).
pub trait BlockSource {
    /// Возвращает длину ресурса в байтах.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода.
    fn get_length(&mut self) -> io::Result<u64>;

    /// Читает до `buf.len()` байт начиная со смещения `file_offset`; возвращает
    /// число фактически прочитанных байт.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода.
    fn read_block(&mut self, file_offset: u64, buf: &mut [u8]) -> io::Result<usize>;
}

/// Поток чтения блоками с прозрачным `seek` (`BlockRandomInputStream`).
///
/// При чтении запрашивается блок размером `block_size` (или меньше у конца
/// файла); `seek` внутрь уже загруженного блока не вызывает [`BlockSource`].
#[derive(Debug)]
pub struct BlockRandomInputStream<S> {
    source: S,
    block: Vec<u8>,
    block_off: usize,
    block_len: usize,
    offset: u64,
}

impl<S: BlockSource> BlockRandomInputStream<S> {
    /// Создаёт поток с размером блока `block_size` (минимум 1 байт).
    #[must_use]
    pub fn new(source: S, block_size: usize) -> Self {
        let block_size = block_size.max(1);
        Self { source, block: vec![0_u8; block_size], block_off: 0, block_len: 0, offset: 0 }
    }

    /// Ссылка на источник блоков.
    pub const fn source(&self) -> &S {
        &self.source
    }

    /// Возвращает источник блоков.
    pub fn into_inner(self) -> S {
        self.source
    }

    fn check_buffer(&mut self) -> io::Result<()> {
        if self.block_off >= self.block_len {
            self.read_block()?;
        }
        Ok(())
    }

    fn read_block(&mut self) -> io::Result<()> {
        let length = self.source.get_length()?;
        let remaining = length.saturating_sub(self.offset);
        let block_size = u64::try_from(self.block.len()).unwrap_or(u64::MAX);
        let len = usize::try_from(remaining.min(block_size)).unwrap_or(self.block.len());
        if len == 0 {
            self.block_off = 0;
            self.block_len = 0;
            return Ok(());
        }
        let read = self.source.read_block(self.offset, &mut self.block[..len])?;
        self.block_off = 0;
        self.block_len = read.min(len);
        Ok(())
    }
}

impl<S: BlockSource> Read for BlockRandomInputStream<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.offset >= self.source.get_length()? {
            return Ok(0);
        }
        self.check_buffer()?;
        let available = self.block_len.saturating_sub(self.block_off);
        if available == 0 {
            return Ok(0);
        }
        let count = available.min(buf.len());
        buf[..count].copy_from_slice(&self.block[self.block_off..self.block_off + count]);
        self.block_off += count;
        self.offset = self.offset.saturating_add(u64::try_from(count).unwrap_or(u64::MAX));
        Ok(count)
    }
}

impl<S: BlockSource> RandomAccess for BlockRandomInputStream<S> {
    fn get_offset(&mut self) -> io::Result<u64> {
        Ok(self.offset)
    }

    fn get_length(&mut self) -> io::Result<u64> {
        self.source.get_length()
    }

    fn seek(&mut self, new_offset: u64) -> io::Result<()> {
        let block_start = self.offset.saturating_sub(u64::try_from(self.block_off).unwrap_or(0));
        let block_end =
            block_start.saturating_add(u64::try_from(self.block_len).unwrap_or(u64::MAX));
        if new_offset >= block_start && new_offset < block_end {
            self.block_off = usize::try_from(new_offset - block_start).unwrap_or(self.block_len);
            self.offset = new_offset;
            return Ok(());
        }
        self.offset = new_offset;
        self.read_block()
    }
}

/// Размер буфера [`BufferedRandomOutputStream`] по умолчанию — 64 `КиБ`.
pub const DEFAULT_BUFFER_SIZE: usize = 65_536;

/// Буферизованный поток записи с произвольным доступом
/// (`BufferedRandomOutputStream`).
///
/// В отличие от `std::io::BufWriter`, `seek`, `get_offset` и `set_length`
/// безопасны: перед сменой позиции/длины буфер сбрасывается. При `Drop`
/// буфер дописывается в нижележащий поток (ошибка игнорируется, как в
/// `close()` Java-оригинала).
#[derive(Debug)]
pub struct BufferedRandomOutputStream<W: RandomAccessWrite> {
    inner: W,
    buffer: Vec<u8>,
    count: usize,
}

impl<W: RandomAccessWrite> BufferedRandomOutputStream<W> {
    /// Создаёт буферизованный поток с буфером [`DEFAULT_BUFFER_SIZE`].
    #[must_use]
    pub fn new(inner: W) -> Self {
        Self::with_buffer_size(inner, DEFAULT_BUFFER_SIZE)
    }

    /// Создаёт буферизованный поток с буфером `size` байт (минимум 1).
    #[must_use]
    pub fn with_buffer_size(inner: W, size: usize) -> Self {
        let size = size.max(1);
        Self { inner, buffer: vec![0_u8; size], count: 0 }
    }

    /// Ссылка на нижележащий поток.
    pub const fn get_ref(&self) -> &W {
        &self.inner
    }

    fn flush_buffer(&mut self) -> io::Result<()> {
        if self.count > 0 {
            self.inner.write_all(&self.buffer[..self.count])?;
            self.count = 0;
        }
        Ok(())
    }
}

impl<W: RandomAccessWrite> Write for BufferedRandomOutputStream<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if buf.len() >= self.buffer.len() {
            self.flush_buffer()?;
            self.inner.write_all(buf)?;
            return Ok(buf.len());
        }
        if buf.len() > self.buffer.len() - self.count {
            self.flush_buffer()?;
        }
        self.buffer[self.count..self.count + buf.len()].copy_from_slice(buf);
        self.count += buf.len();
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_buffer()?;
        self.inner.flush()
    }
}

impl<W: RandomAccessWrite> RandomAccess for BufferedRandomOutputStream<W> {
    fn get_offset(&mut self) -> io::Result<u64> {
        let buffered = u64::try_from(self.count).unwrap_or(u64::MAX);
        Ok(self.inner.get_offset()?.saturating_add(buffered))
    }

    fn get_length(&mut self) -> io::Result<u64> {
        let offset = self.get_offset()?;
        Ok(self.inner.get_length()?.max(offset))
    }

    fn seek(&mut self, offset: u64) -> io::Result<()> {
        self.flush()?;
        self.inner.seek(offset)
    }
}

impl<W: RandomAccessWrite> RandomAccessWrite for BufferedRandomOutputStream<W> {
    fn set_length(&mut self, new_length: u64) -> io::Result<()> {
        self.flush()?;
        self.inner.set_length(new_length)
    }
}

impl<W: RandomAccessWrite> Drop for BufferedRandomOutputStream<W> {
    fn drop(&mut self) {
        let _ = self.flush_buffer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct MemorySource {
        data: Vec<u8>,
        fail_length: bool,
        fail_read: bool,
        empty_read: bool,
        requests: Rc<RefCell<Vec<(u64, usize)>>>,
    }

    impl MemorySource {
        fn new(data: &[u8]) -> Self {
            Self {
                data: data.to_vec(),
                fail_length: false,
                fail_read: false,
                empty_read: false,
                requests: Rc::new(RefCell::new(Vec::new())),
            }
        }
    }

    impl BlockSource for MemorySource {
        fn get_length(&mut self) -> io::Result<u64> {
            if self.fail_length {
                return Err(io::Error::other("length failed"));
            }
            Ok(u64::try_from(self.data.len()).unwrap())
        }

        fn read_block(&mut self, file_offset: u64, buf: &mut [u8]) -> io::Result<usize> {
            self.requests.borrow_mut().push((file_offset, buf.len()));
            if self.fail_read {
                return Err(io::Error::other("read failed"));
            }
            if self.empty_read {
                return Ok(0);
            }
            let start = usize::try_from(file_offset).unwrap().min(self.data.len());
            let available = self.data.len() - start;
            let count = available.min(buf.len());
            buf[..count].copy_from_slice(&self.data[start..start + count]);
            Ok(count)
        }
    }

    #[derive(Clone, Default)]
    struct SharedMemory {
        data: Rc<RefCell<Vec<u8>>>,
        offset: Rc<RefCell<u64>>,
        fail_write: Rc<RefCell<bool>>,
        fail_seek: Rc<RefCell<bool>>,
        fail_length: Rc<RefCell<bool>>,
        fail_set_length: Rc<RefCell<bool>>,
        fail_flush: Rc<RefCell<bool>>,
    }

    impl SharedMemory {
        fn new() -> Self {
            Self::default()
        }

        fn contents(&self) -> Vec<u8> {
            self.data.borrow().clone()
        }

        fn offset(&self) -> u64 {
            *self.offset.borrow()
        }
    }

    struct MemoryRandomOutput(SharedMemory);

    impl Write for MemoryRandomOutput {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if *self.0.fail_write.borrow() {
                return Err(io::Error::other("write failed"));
            }
            let offset = usize::try_from(*self.0.offset.borrow()).unwrap();
            let end = offset + buf.len();
            let mut data = self.0.data.borrow_mut();
            if data.len() < end {
                data.resize(end, 0);
            }
            data[offset..end].copy_from_slice(buf);
            *self.0.offset.borrow_mut() = u64::try_from(end).unwrap();
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            if *self.0.fail_flush.borrow() {
                return Err(io::Error::other("flush failed"));
            }
            Ok(())
        }
    }

    impl RandomAccess for MemoryRandomOutput {
        fn get_offset(&mut self) -> io::Result<u64> {
            Ok(*self.0.offset.borrow())
        }

        fn get_length(&mut self) -> io::Result<u64> {
            if *self.0.fail_length.borrow() {
                return Err(io::Error::other("length failed"));
            }
            Ok(u64::try_from(self.0.data.borrow().len()).unwrap())
        }

        fn seek(&mut self, offset: u64) -> io::Result<()> {
            if *self.0.fail_seek.borrow() {
                return Err(io::Error::other("seek failed"));
            }
            *self.0.offset.borrow_mut() = offset;
            Ok(())
        }
    }

    impl RandomAccessWrite for MemoryRandomOutput {
        fn set_length(&mut self, new_length: u64) -> io::Result<()> {
            if *self.0.fail_set_length.borrow() {
                return Err(io::Error::other("set_length failed"));
            }
            let new_length = usize::try_from(new_length).unwrap();
            self.0.data.borrow_mut().resize(new_length, 0);
            let offset = *self.0.offset.borrow();
            if offset > u64::try_from(new_length).unwrap() {
                *self.0.offset.borrow_mut() = u64::try_from(new_length).unwrap();
            }
            Ok(())
        }
    }

    #[test]
    fn block_random__read__loads_blocks_and_tracks_offset() {
        let mut stream = BlockRandomInputStream::new(MemorySource::new(b"0123456789"), 4);
        assert_eq!(stream.get_length().unwrap(), 10);
        assert_eq!(stream.get_offset().unwrap(), 0);
        let mut buffer = [0_u8; 3];
        assert_eq!(stream.read(&mut buffer).unwrap(), 3);
        assert_eq!(&buffer, b"012");
        assert_eq!(stream.get_offset().unwrap(), 3);

        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"3456789");
        assert_eq!(stream.get_offset().unwrap(), 10);
        assert_eq!(stream.read(&mut [0_u8; 1]).unwrap(), 0);
    }

    #[test]
    fn block_random__seek_within_block__does_not_reload() {
        let source = MemorySource::new(b"0123456789");
        let requests = Rc::clone(&source.requests);
        let mut stream = BlockRandomInputStream::new(source, 4);
        let mut buffer = [0_u8; 2];
        assert_eq!(stream.read(&mut buffer).unwrap(), 2);
        assert_eq!(requests.borrow().as_slice(), &[(0, 4)]);

        stream.seek(1).unwrap();
        let mut byte = [0_u8; 1];
        assert_eq!(stream.read(&mut byte).unwrap(), 1);
        assert_eq!(byte, [b'1']);
        assert_eq!(stream.get_offset().unwrap(), 2);
        assert_eq!(requests.borrow().as_slice(), &[(0, 4)]);

        stream.seek(5).unwrap();
        assert_eq!(stream.read(&mut byte).unwrap(), 1);
        assert_eq!(byte, [b'5']);
        assert_eq!(stream.get_offset().unwrap(), 6);
        assert_eq!(requests.borrow().as_slice(), &[(0, 4), (5, 4)]);
    }

    #[test]
    fn block_random__seek_beyond_end__reads_eof() {
        let mut stream = BlockRandomInputStream::new(MemorySource::new(b"abc"), 2);
        stream.seek(100).unwrap();
        assert_eq!(stream.read(&mut [0_u8; 1]).unwrap(), 0);
        assert_eq!(stream.get_offset().unwrap(), 100);
        assert_eq!(stream.get_length().unwrap(), 3);
    }

    #[test]
    fn block_random__partially_consumed_block__seek_back_within_block() {
        let mut stream = BlockRandomInputStream::new(MemorySource::new(b"abcdef"), 4);
        let mut buffer = [0_u8; 3];
        assert_eq!(stream.read(&mut buffer).unwrap(), 3);
        stream.seek(1).unwrap();
        let mut byte = [0_u8; 1];
        assert_eq!(stream.read(&mut byte).unwrap(), 1);
        assert_eq!(byte, [b'b']);
    }

    #[test]
    fn block_random__empty_read__returns_zero() {
        let mut stream = BlockRandomInputStream::new(MemorySource::new(b"abc"), 1);
        assert_eq!(stream.read(&mut []).unwrap(), 0);
    }

    #[test]
    fn block_random__source_errors__propagate() {
        let mut source = MemorySource::new(b"abc");
        source.fail_length = true;
        let mut stream = BlockRandomInputStream::new(source, 2);
        assert!(stream.read(&mut [0_u8; 1]).is_err());

        let mut source = MemorySource::new(b"abc");
        source.fail_read = true;
        let mut stream = BlockRandomInputStream::new(source, 2);
        assert!(stream.read(&mut [0_u8; 1]).is_err());

        let mut source = MemorySource::new(b"abc");
        source.empty_read = true;
        let mut stream = BlockRandomInputStream::new(source, 2);
        assert_eq!(stream.read(&mut [0_u8; 2]).unwrap(), 0);
    }

    #[test]
    fn block_random__block_size_zero__clamped_to_one() {
        let mut stream = BlockRandomInputStream::new(MemorySource::new(b"ab"), 0);
        let mut buffer = [0_u8; 2];
        assert_eq!(stream.read(&mut buffer).unwrap(), 1);
        assert_eq!(stream.read(&mut buffer).unwrap(), 1);
    }

    #[test]
    fn block_random__accessors__expose_source() {
        let stream = BlockRandomInputStream::new(MemorySource::new(b"abc"), 2);
        assert_eq!(stream.source().data, b"abc");
        assert_eq!(stream.into_inner().data, b"abc");
    }

    #[test]
    fn random_access_read__skip__clamps_to_length_and_handles_edge_cases() {
        let mut stream = BlockRandomInputStream::new(MemorySource::new(b"0123456789"), 4);
        assert_eq!(stream.skip(0).unwrap(), 0);
        assert_eq!(stream.skip(3).unwrap(), 3);
        assert_eq!(stream.get_offset().unwrap(), 3);
        assert_eq!(stream.skip(u64::MAX).unwrap(), 7);
        assert_eq!(stream.get_offset().unwrap(), 10);
        assert_eq!(stream.skip(1).unwrap(), 0);
    }

    #[test]
    fn buffered_random_output__write_and_flush__buffers_until_full() {
        let shared = SharedMemory::new();
        let mut stream =
            BufferedRandomOutputStream::with_buffer_size(MemoryRandomOutput(shared.clone()), 4);
        assert_eq!(stream.write(b"ab").unwrap(), 2);
        assert_eq!(stream.write(b"").unwrap(), 0);
        assert_eq!(stream.get_offset().unwrap(), 2);
        assert_eq!(stream.get_length().unwrap(), 2);
        assert_eq!(shared.contents(), b"");
        assert_eq!(stream.get_ref().0.offset(), 0);

        assert_eq!(stream.write(b"cd").unwrap(), 2);
        assert_eq!(stream.write(b"ef").unwrap(), 2);
        assert_eq!(shared.contents(), b"abcd");
        assert_eq!(stream.get_offset().unwrap(), 6);
        stream.flush().unwrap();
        assert_eq!(shared.contents(), b"abcdef");
    }

    #[test]
    fn buffered_random_output__large_write_and_drop__flush_directly() {
        let shared = SharedMemory::new();
        {
            let mut stream =
                BufferedRandomOutputStream::with_buffer_size(MemoryRandomOutput(shared.clone()), 4);
            stream.write_all(b"0123456789").unwrap();
            assert_eq!(stream.write(b"ab").unwrap(), 2);
            assert_eq!(shared.contents(), b"0123456789");
        }
        assert_eq!(shared.contents(), b"0123456789ab");
    }

    #[test]
    fn buffered_random_output__seek__flushes_buffer_first() {
        let shared = SharedMemory::new();
        let mut stream =
            BufferedRandomOutputStream::with_buffer_size(MemoryRandomOutput(shared.clone()), 8);
        stream.write_all(b"abc").unwrap();
        stream.seek(0).unwrap();
        assert_eq!(shared.contents(), b"abc");
        assert_eq!(stream.get_offset().unwrap(), 0);
        stream.write_all(b"XY").unwrap();
        stream.flush().unwrap();
        assert_eq!(shared.contents(), b"XYc");
    }

    #[test]
    fn buffered_random_output__set_length__flushes_and_truncates() {
        let shared = SharedMemory::new();
        let mut stream =
            BufferedRandomOutputStream::with_buffer_size(MemoryRandomOutput(shared.clone()), 8);
        stream.write_all(b"abcdef").unwrap();
        stream.set_length(3).unwrap();
        assert_eq!(shared.contents(), b"abc");
        assert_eq!(stream.get_length().unwrap(), 3);
        stream.seek(5).unwrap();
        stream.write_all(b"z").unwrap();
        stream.set_length(6).unwrap();
        assert_eq!(shared.contents(), b"abc\0\0z");
    }

    #[test]
    fn buffered_random_output__default_constructor__uses_default_size() {
        let shared = SharedMemory::new();
        let mut stream = BufferedRandomOutputStream::new(MemoryRandomOutput(shared.clone()));
        stream.write_all(b"x").unwrap();
        stream.flush().unwrap();
        assert_eq!(shared.contents(), b"x");
    }

    #[test]
    fn buffered_random_output__errors__propagate() {
        let shared = SharedMemory::new();
        *shared.fail_write.borrow_mut() = true;
        let mut stream =
            BufferedRandomOutputStream::with_buffer_size(MemoryRandomOutput(shared), 4);
        stream.write_all(b"ab").unwrap();
        assert!(stream.flush().is_err());
        assert!(stream.write_all(b"01234").is_err());

        let shared = SharedMemory::new();
        *shared.fail_seek.borrow_mut() = true;
        let mut stream =
            BufferedRandomOutputStream::with_buffer_size(MemoryRandomOutput(shared), 4);
        assert!(stream.seek(1).is_err());

        let shared = SharedMemory::new();
        *shared.fail_set_length.borrow_mut() = true;
        let mut stream =
            BufferedRandomOutputStream::with_buffer_size(MemoryRandomOutput(shared), 4);
        assert!(stream.set_length(1).is_err());

        let shared = SharedMemory::new();
        *shared.fail_length.borrow_mut() = true;
        let mut stream =
            BufferedRandomOutputStream::with_buffer_size(MemoryRandomOutput(shared), 4);
        assert!(stream.get_length().is_err());

        let shared = SharedMemory::new();
        *shared.fail_flush.borrow_mut() = true;
        let mut stream =
            BufferedRandomOutputStream::with_buffer_size(MemoryRandomOutput(shared), 4);
        assert!(stream.flush().is_err());
    }

    #[test]
    fn buffered_random_output__write_fits_exact_remaining__no_extra_flush() {
        let shared = SharedMemory::new();
        let mut stream =
            BufferedRandomOutputStream::with_buffer_size(MemoryRandomOutput(shared.clone()), 4);
        stream.write_all(b"ab").unwrap();
        stream.write_all(b"cd").unwrap();
        assert_eq!(shared.contents(), b"");
        stream.write_all(b"e").unwrap();
        assert_eq!(shared.contents(), b"abcd");
        assert_eq!(stream.get_offset().unwrap(), 5);
    }
}
