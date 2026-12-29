//! Упаковка архива (`Archiver` Java-оригинала): трейт [`ArchiveWriter`],
//! однозаписный писатель [`SingleFileArchiveWriter`], фабрика
//! [`create_archive_writer`] и помощник [`write_archive_entry`].
//!
//! [`create_archive_writer`] повторяет `Archiver.getArchiver(AbstractFile,
//! int, String)`: создаёт писатель нужного формата поверх `FileHandle`
//! (`zip`, `tar`, `gzip`, `bzip2`, `xz`, `tar.gz`, `tar.bz2`, `tar.xz`) и
//! проверяет допустимость пароля.
//!
//! Отличия от Java-оригинала:
//!
//! - `Archiver.createEntry(String, AbstractFile)` принимает
//!   [`ArchiveEntry`] вместо файла VFS — атрибуты записи задаёт вызывающий
//!   код;
//! - `close()` возвращает ошибку `Result`, а не бросает `IOException`;
//!   закрытие нижележащего потока `W` выполняет его владелец (в Rust нет
//!   отдельного `close()` у `Write`);
//! - писатели конкретных форматов живут в модулях `zip`, `tar`,
//!   `compressed`; [`SingleFileArchiveWriter`] соответствует
//!   `SingleFileArchiver` для уже готового потока сжатия.

use std::io::{self, Read, Write};

use mc_vfs::{FileError, FileHandle, IO_BUFFER_SIZE};

use crate::compressed::{CompressedArchiveWriter, StreamEncoder};
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::format::{ArchiverFormat, check_password};
use crate::tar::TarArchiveWriter;
use crate::zip::ZipArchiveWriter;

/// Писатель архива (абстракция `Archiver`).
pub trait ArchiveWriter {
    /// Формат архива (`getFormat`).
    fn format(&self) -> ArchiverFormat;

    /// Имя формата (`getFormatName`).
    fn format_name(&self) -> &'static str {
        self.format().name()
    }

    /// Может ли формат хранить несколько записей (`supportsManyFiles`).
    fn supports_many_entries(&self) -> bool {
        self.format().supports_many_entries()
    }

    /// Поддерживает ли формат комментарий (`supportsComment`).
    fn supports_comment(&self) -> bool {
        self.format().supports_comment()
    }

    /// Поддерживает ли формат пароль (`supportsPassword`).
    fn supports_password(&self) -> bool {
        self.format().supports_password()
    }

    /// Устанавливает комментарий архива (`setComment`); по умолчанию no-op.
    fn set_comment(&mut self, _comment: &str) {}

    /// Создаёт запись и возвращает поток для её содержимого
    /// (`createEntry`).
    ///
    /// Для каталога возвращает `None`. Поток не нужно закрывать — следующий
    /// вызов `create_entry`/`close` завершает запись.
    ///
    /// # Errors
    ///
    /// Ошибка записи/формата, в том числе [`ArchiveError::MultipleEntries`]
    /// для однозаписного формата.
    fn create_entry(
        &mut self,
        entry: &ArchiveEntry,
    ) -> Result<Option<&mut dyn Write>, ArchiveError>;

    /// Завершает архив, дописывая служебные структуры (`close`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода.
    fn close(&mut self) -> Result<(), ArchiveError>;
}

/// Однозаписный архиватор (`SingleFileArchiver` Java-оригинала).
///
/// Обёртка над уже созданным потоком сжатия Gzip/Bzip2/XZ: содержимое
/// единственной записи пишется прямо в него, путь и атрибуты записи
/// игнорируются (как в Java). Повторный `create_entry` даёт
/// [`ArchiveError::MultipleEntries`].
#[derive(Debug)]
pub struct SingleFileArchiveWriter<W: Write> {
    out: W,
    format: ArchiverFormat,
    first_entry: bool,
}

impl<W: Write> SingleFileArchiveWriter<W> {
    /// Создаёт писатель для однозаписного формата.
    ///
    /// # Errors
    ///
    /// [`ArchiveError::UnsupportedWriterFormat`], если формат допускает
    /// несколько записей.
    pub fn new(out: W, format: ArchiverFormat) -> Result<Self, ArchiveError> {
        if format.supports_many_entries() {
            return Err(ArchiveError::UnsupportedWriterFormat(format));
        }
        Ok(Self { out, format, first_entry: false })
    }

    /// Ссылка на нижележащий поток.
    #[must_use]
    pub const fn output(&self) -> &W {
        &self.out
    }

    /// Возвращает нижележащий поток.
    pub fn into_inner(self) -> W {
        self.out
    }
}

impl<W: Write> ArchiveWriter for SingleFileArchiveWriter<W> {
    fn format(&self) -> ArchiverFormat {
        self.format
    }

    fn create_entry(
        &mut self,
        _entry: &ArchiveEntry,
    ) -> Result<Option<&mut dyn Write>, ArchiveError> {
        if self.first_entry {
            return Err(ArchiveError::MultipleEntries(self.format));
        }
        self.first_entry = true;
        Ok(Some(&mut self.out))
    }

    fn close(&mut self) -> Result<(), ArchiveError> {
        self.out.flush()?;
        Ok(())
    }
}

/// Записывает содержимое `content` в новую запись архива через `writer`.
///
/// Путь записи нормализуется (`normalize_entry_path`: `\` → `/`, `/` у
/// каталога); для каталога содержимое не читается и возвращается `0`. Буфер
/// копирования — [`IO_BUFFER_SIZE`] (64 `КиБ`).
///
/// # Errors
///
/// Ошибки [`ArchiveWriter::create_entry`] или ввода-вывода при чтении/записи.
pub fn write_archive_entry<R: Read + ?Sized>(
    writer: &mut dyn ArchiveWriter,
    entry: &ArchiveEntry,
    content: &mut R,
) -> Result<u64, ArchiveError> {
    let mut normalized = entry.clone();
    let path = crate::format::normalize_entry_path(entry.path(), entry.is_directory());
    normalized.set_path(path);
    let Some(output) = writer.create_entry(&normalized)? else {
        return Ok(0);
    };
    let mut buffer = vec![0_u8; IO_BUFFER_SIZE];
    let mut copied = 0_u64;
    loop {
        let read = content.read(&mut buffer)?;
        if read == 0 {
            return Ok(copied);
        }
        output.write_all(&buffer[..read])?;
        copied = copied.saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
    }
}

/// Создаёт писатель архива формата `format` поверх файла `file`
/// (`Archiver.getArchiver(AbstractFile, int, String)`).
///
/// Файл открывается на запись (`File::output_stream`, существующее
/// содержимое перезаписывается). Пароль поддерживается только для
/// [`ArchiverFormat::Zip`] (AES-256, `WinZip` AE-2) и проверяется до открытия
/// файла — как `Archiver.checkPasswordSupported` в Java-оригинале.
///
/// # Errors
///
/// [`ArchiveError::UnsupportedPassword`] для пароля в не-zip формате,
/// [`ArchiveError::Io`] при открытии файла/инициализации потока сжатия.
pub fn create_archive_writer(
    file: &FileHandle,
    format: ArchiverFormat,
    password: Option<&str>,
) -> Result<Box<dyn ArchiveWriter>, ArchiveError> {
    let encrypt = check_password(format, password)?;
    let output = match file.output_stream() {
        Ok(output) => output,
        Err(FileError::Io(error)) => return Err(ArchiveError::Io(error)),
        Err(other) => {
            return Err(ArchiveError::Io(io::Error::new(
                io::ErrorKind::Unsupported,
                other.to_string(),
            )));
        }
    };
    let password = if encrypt { password } else { None };
    match format {
        ArchiverFormat::Zip => {
            Ok(Box::new(ZipArchiveWriter::with_password(output, password))
                as Box<dyn ArchiveWriter>)
        }
        ArchiverFormat::Gzip => Ok(Box::new(CompressedArchiveWriter::gzip(output))),
        ArchiverFormat::Bzip2 => Ok(Box::new(CompressedArchiveWriter::bzip2(output))),
        ArchiverFormat::Xz => Ok(Box::new(CompressedArchiveWriter::xz(output)?)),
        ArchiverFormat::Tar => Ok(Box::new(TarArchiveWriter::new(output))),
        ArchiverFormat::TarGzip => compressed_tar_writer(output, ArchiverFormat::TarGzip),
        ArchiverFormat::TarBzip2 => compressed_tar_writer(output, ArchiverFormat::TarBzip2),
        ArchiverFormat::TarXz => compressed_tar_writer(output, ArchiverFormat::TarXz),
    }
}

fn finish_encoded_tar(encoder: &mut StreamEncoder<Box<dyn Write + Send>>) -> io::Result<()> {
    let mut inner = encoder.finish()?;
    inner.flush()
}

fn compressed_tar_writer(
    output: Box<dyn Write + Send>,
    format: ArchiverFormat,
) -> Result<Box<dyn ArchiveWriter>, ArchiveError> {
    let encoder = match format {
        ArchiverFormat::TarGzip => StreamEncoder::gzip(output),
        ArchiverFormat::TarBzip2 => StreamEncoder::bzip2(output),
        _ => StreamEncoder::xz(output)?,
    };
    let writer = TarArchiveWriter::with_finalizer(encoder, format, Box::new(finish_encoded_tar));
    Ok(Box::new(writer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct Capture {
        paths: Vec<String>,
    }

    impl ArchiveWriter for Capture {
        fn format(&self) -> ArchiverFormat {
            ArchiverFormat::Tar
        }

        fn create_entry(
            &mut self,
            entry: &ArchiveEntry,
        ) -> Result<Option<&mut dyn Write>, ArchiveError> {
            self.paths.push(entry.path().to_owned());
            Ok(None)
        }

        fn close(&mut self) -> Result<(), ArchiveError> {
            Ok(())
        }
    }

    #[test]
    fn single_file_writer__new__rejects_multi_entry_format() {
        let error = SingleFileArchiveWriter::new(Vec::new(), ArchiverFormat::Tar)
            .expect_err("multi-entry format");
        assert!(matches!(error, ArchiveError::UnsupportedWriterFormat(ArchiverFormat::Tar)));
    }

    #[test]
    fn single_file_writer__one_entry__writes_into_underlying_stream() {
        let mut writer =
            SingleFileArchiveWriter::new(Vec::new(), ArchiverFormat::Gzip).expect("writer");
        assert_eq!(writer.format(), ArchiverFormat::Gzip);
        assert_eq!(writer.format_name(), "Gzip");
        assert!(!writer.supports_many_entries());
        assert!(!writer.supports_comment());
        assert!(!writer.supports_password());
        writer.set_comment("ignored");
        let entry = ArchiveEntry::new("ignored/path.txt", false, 0, 4, true);
        let wrote =
            write_archive_entry(&mut writer, &entry, &mut Cursor::new(b"data")).expect("write");
        assert_eq!(wrote, 4);
        writer.close().expect("close");
        assert_eq!(writer.output(), b"data");
        assert_eq!(writer.into_inner(), b"data");
    }

    #[test]
    fn single_file_writer__second_entry__multiple_entries_error() {
        let mut writer =
            SingleFileArchiveWriter::new(Vec::new(), ArchiverFormat::Bzip2).expect("writer");
        let entry = ArchiveEntry::new("a", false, 0, 0, true);
        let _ = writer.create_entry(&entry).expect("first");
        let Err(error) = writer.create_entry(&entry) else {
            panic!("expected multiple entries error");
        };
        assert!(matches!(error, ArchiveError::MultipleEntries(ArchiverFormat::Bzip2)));
    }

    #[test]
    fn write_archive_entry__directory__normalizes_path_and_skips_content() {
        let mut writer =
            SingleFileArchiveWriter::new(Vec::new(), ArchiverFormat::Xz).expect("writer");
        let mut directory = ArchiveEntry::new("dir\\sub", true, 0, 0, true);
        directory.set_path("dir\\sub");
        // Single-file writer игнорирует атрибуты, поэтому проверяем
        // нормализацию через отдельный тестовый писатель.
        let mut capture = Capture { paths: Vec::new() };
        assert_eq!(capture.format(), ArchiverFormat::Tar);
        let copied = write_archive_entry(&mut capture, &directory, &mut Cursor::new(b"ignored"))
            .expect("ok");
        assert_eq!(copied, 0);
        assert_eq!(capture.paths, vec!["dir/sub/"]);
        assert_eq!(directory.path(), "dir\\sub");
        capture.close().expect("capture close");
        let _ = writer.close();
    }

    #[test]
    fn write_archive_entry__read_and_write_errors__propagated() {
        struct FailRead;
        impl Read for FailRead {
            fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("read failed"))
            }
        }
        struct FailWrite;
        impl Write for FailWrite {
            fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("write failed"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut writer =
            SingleFileArchiveWriter::new(Vec::new(), ArchiverFormat::Gzip).expect("writer");
        let entry = ArchiveEntry::new("f", false, 0, 1, true);
        let error = write_archive_entry(&mut writer, &entry, &mut FailRead).expect_err("read");
        assert!(matches!(error, ArchiveError::Io(_)));
        let mut writer2 =
            SingleFileArchiveWriter::new(FailWrite, ArchiverFormat::Gzip).expect("writer2");
        let error =
            write_archive_entry(&mut writer2, &entry, &mut Cursor::new(b"x")).expect_err("write");
        assert!(matches!(error, ArchiveError::Io(_)));
        assert!(writer2.close().is_ok());
    }
}
