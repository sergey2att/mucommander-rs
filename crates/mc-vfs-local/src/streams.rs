//! Потоки локального файла (`LocalRandomAccessInputStream` и
//! `LocalRandomAccessOutputStream` Java-оригинала).
//!
//! Java-версии используют `FileChannel`; в Rust потоки реализуют
//! [`RandomAccessRead`]/[`RandomAccessWrite`] поверх `std::fs::File` (позиция
//! хранится в самом файле через `Seek`). Буферного пула нет: `File::read` /
//! `File::write` работают с буфером вызывающего кода напрямую.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use mc_io::{RandomAccess, RandomAccessWrite};

/// Поток произвольного чтения локального файла.
#[derive(Debug)]
pub struct LocalRandomAccessInput {
    file: File,
}

impl LocalRandomAccessInput {
    /// Открывает файл только на чтение (`RandomAccessFile(file, "r")`).
    pub fn open(path: &Path) -> io::Result<Self> {
        Ok(Self { file: File::open(path)? })
    }
}

impl Read for LocalRandomAccessInput {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.file.read(buf)
    }
}

impl RandomAccess for LocalRandomAccessInput {
    fn get_offset(&mut self) -> io::Result<u64> {
        self.file.stream_position()
    }

    fn get_length(&mut self) -> io::Result<u64> {
        Ok(self.file.metadata()?.len())
    }

    fn seek(&mut self, offset: u64) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(offset)).map(|_| ())
    }
}

/// Поток произвольной записи локального файла.
#[derive(Debug)]
pub struct LocalRandomAccessOutput {
    file: File,
}

impl LocalRandomAccessOutput {
    /// Открывает файл на чтение и запись, создавая его при отсутствии
    /// (`RandomAccessFile(file, "rw")`).
    pub fn open(path: &Path) -> io::Result<Self> {
        let file =
            OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
        Ok(Self { file })
    }
}

impl Write for LocalRandomAccessOutput {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl RandomAccess for LocalRandomAccessOutput {
    fn get_offset(&mut self) -> io::Result<u64> {
        self.file.stream_position()
    }

    fn get_length(&mut self) -> io::Result<u64> {
        Ok(self.file.metadata()?.len())
    }

    fn seek(&mut self, offset: u64) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(offset)).map(|_| ())
    }
}

impl RandomAccessWrite for LocalRandomAccessOutput {
    /// Устанавливает длину потока (`LocalRandomAccessOutputStream.setLength`):
    /// усечение с переносом позиции на новый конец или расширение нулевым
    /// байтом с восстановлением позиции.
    fn set_length(&mut self, new_length: u64) -> io::Result<()> {
        let current_length = self.get_length()?;
        if new_length == current_length {
            return Ok(());
        }
        let position = self.get_offset()?;
        if new_length < current_length {
            self.file.set_len(new_length)?;
            if position > new_length {
                self.seek(new_length)?;
            }
        } else {
            self.seek(new_length - 1)?;
            self.file.write_all(&[0])?;
            self.seek(position)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_io::RandomAccessRead;
    use mc_testkit::TempDir;

    #[test]
    fn random_access_input__read_seek_offset_and_length__match_file() {
        let dir = TempDir::new("local-stream-in").expect("temp dir");
        let path = dir.path().join("data.bin");
        std::fs::write(&path, b"0123456789").expect("write");
        let mut input: Box<dyn RandomAccessRead + Send> =
            Box::new(LocalRandomAccessInput::open(&path).expect("open"));
        let mut buffer = [0_u8; 4];
        input.read_exact(&mut buffer).expect("read");
        assert_eq!(&buffer, b"0123");
        assert_eq!(input.get_offset().expect("offset"), 4);
        assert_eq!(input.get_length().expect("length"), 10);
        input.seek(2).expect("seek");
        let mut rest = Vec::new();
        input.read_to_end(&mut rest).expect("read rest");
        assert_eq!(rest, b"23456789");
        assert_eq!(input.skip(100).expect("skip past eof"), 0);
    }

    #[test]
    fn random_access_output__write_seek_and_set_length__truncate_and_extend() {
        let dir = TempDir::new("local-stream-out").expect("temp dir");
        let path = dir.path().join("out.bin");
        let mut output: Box<dyn RandomAccessWrite + Send> =
            Box::new(LocalRandomAccessOutput::open(&path).expect("open"));
        output.write_all(b"abcdef").expect("write");
        output.flush().expect("flush");
        assert_eq!(output.get_length().expect("length"), 6);
        assert_eq!(output.get_offset().expect("offset"), 6);

        output.seek(2).expect("seek");
        output.write_all(b"XY").expect("overwrite");
        assert_eq!(std::fs::read(&path).expect("read"), b"abXYef");

        // Усечение: позиция (4) остаётся, длина 3.
        output.set_length(3).expect("truncate");
        assert_eq!(std::fs::read(&path).expect("read"), b"abX");
        assert_eq!(output.get_length().expect("length"), 3);

        // Усечение ниже позиции: позиция переносится на новый конец.
        output.seek(3).expect("seek end");
        output.set_length(1).expect("truncate below position");
        assert_eq!(output.get_offset().expect("offset"), 1);
        assert_eq!(std::fs::read(&path).expect("read"), b"a");

        // Расширение: нулевой байт на конце, позиция восстанавливается.
        output.seek(0).expect("seek start");
        output.set_length(4).expect("extend");
        assert_eq!(std::fs::read(&path).expect("read"), b"a\0\0\0");
        assert_eq!(output.get_offset().expect("offset"), 0);

        // Та же длина — no-op.
        output.set_length(4).expect("same length");
        assert_eq!(std::fs::read(&path).expect("read"), b"a\0\0\0");
    }

    #[test]
    fn random_access_output__open_creates_missing_file() {
        let dir = TempDir::new("local-stream-create").expect("temp dir");
        let path = dir.path().join("new.bin");
        let mut output = LocalRandomAccessOutput::open(&path).expect("open");
        output.write_all(b"x").expect("write");
        output.flush().expect("flush");
        assert_eq!(std::fs::read(&path).expect("read"), b"x");
    }

    #[test]
    fn random_access_input__missing_file__returns_error() {
        let dir = TempDir::new("local-stream-missing").expect("temp dir");
        assert!(LocalRandomAccessInput::open(&dir.path().join("missing")).is_err());
    }
}
