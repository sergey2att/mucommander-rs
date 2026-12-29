//! Однозаписные сжатые форматы (этап 5.2): gzip, bzip2 и xz.
//!
//! Порт `GzipArchiveFile`/`Bzip2ArchiveFile`/`XzArchiveFile` и их провайдеров
//! Java-оригинала поверх крейтов `flate2`, `bzip2` и `lzma-rust2` (чистый
//! Rust, порт `tukaani xz for Java`). Архив содержит одну запись; её путь
//! вычисляется из имени файла: отбрасывается последнее расширение, а для
//! `.tgz`/`.tbz2`/`.txz` (и `.tar.gz`/`.tar.bz2`/`.tar.xz`) дописывается
//! `.tar`, как в оригинале. Путь записи начинается с `/` (`/archive`), дата
//! берётся у файла архива, размер `-1` (неизвестен).
//!
//! Отличия от Java-оригинала:
//!
//! - декодеры читают конкатенированные потоки (несколько gzip/bzip2/xz
//!   members), как `GZIPInputStream`/`XZInputStream` оригинала;
//! - ошибки заголовка/потока возвращаются при чтении (потоковые декодеры
//!   Rust ленивы), а не при создании потока записи.

// Ночной lint option_if_let_else предлагает map_or_else-замыкания, которые llvm-cov считает отдельными функциями.
#![allow(clippy::option_if_let_else)]
use std::io::{self, Read, Write};

use mc_vfs::{FileError, FileHandle};

use crate::archive::{Archive, ArchiveFormatProvider, OpenOptions};
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::format::ArchiverFormat;
use crate::iterator::{ArchiveEntryIterator, SingleArchiveEntryIterator};
use crate::writer::ArchiveWriter;

/// Расширения gzip-архивов (`GzipFormatProvider.EXTENSIONS`).
pub const GZIP_EXTENSIONS: &[&str] = &[".gz", ".tgz", ".tar.gz"];
/// Расширения bzip2-архивов (`Bzip2FormatProvider.EXTENSIONS`).
pub const BZIP2_EXTENSIONS: &[&str] = &[".bz2", ".tbz2", ".tar.bz2"];
/// Расширения xz-архивов (`XzFormatProvider.EXTENSIONS`).
pub const XZ_EXTENSIONS: &[&str] = &[".xz", ".txz", ".tar.xz"];

/// Вид однозаписного сжатого формата.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompressedFormat {
    /// Gzip (`.gz`/`.tgz`).
    Gzip,
    /// Bzip2 (`.bz2`/`.tbz2`).
    Bzip2,
    /// XZ (`.xz`/`.txz`).
    Xz,
}

impl CompressedFormat {
    /// Имя формата для [`ArchiveFormatProvider::name`].
    #[must_use]
    pub const fn provider_name(self) -> &'static str {
        match self {
            Self::Gzip => "gzip",
            Self::Bzip2 => "bzip2",
            Self::Xz => "xz",
        }
    }

    /// Расширения файлов формата.
    #[must_use]
    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Gzip => GZIP_EXTENSIONS,
            Self::Bzip2 => BZIP2_EXTENSIONS,
            Self::Xz => XZ_EXTENSIONS,
        }
    }

    /// Формат архиватора (`ArchiverFormat`).
    #[must_use]
    pub const fn archiver_format(self) -> ArchiverFormat {
        match self {
            Self::Gzip => ArchiverFormat::Gzip,
            Self::Bzip2 => ArchiverFormat::Bzip2,
            Self::Xz => ArchiverFormat::Xz,
        }
    }
}

/// Провайдер gzip-формата (`GzipFormatProvider`).
#[derive(Debug, Default, Clone, Copy)]
pub struct GzipFormatProvider;

/// Провайдер bzip2-формата (`Bzip2FormatProvider`).
#[derive(Debug, Default, Clone, Copy)]
pub struct Bzip2FormatProvider;

/// Провайдер xz-формата (`XzFormatProvider`).
#[derive(Debug, Default, Clone, Copy)]
pub struct XzFormatProvider;

macro_rules! compressed_provider {
    ($provider:ident, $format:ident) => {
        impl ArchiveFormatProvider for $provider {
            fn name(&self) -> &'static str {
                CompressedFormat::$format.provider_name()
            }

            fn extensions(&self) -> &[&str] {
                CompressedFormat::$format.extensions()
            }

            fn open(
                &self,
                file: FileHandle,
                _options: &OpenOptions,
            ) -> Result<Box<dyn Archive>, ArchiveError> {
                Ok(Box::new(SingleCompressedArchive::new(file, CompressedFormat::$format)))
            }
        }
    };
}

compressed_provider!(GzipFormatProvider, Gzip);
compressed_provider!(Bzip2FormatProvider, Bzip2);
compressed_provider!(XzFormatProvider, Xz);

/// Вычисляет путь единственной записи сжатого архива по имени файла
/// (`getEntryIterator` в `GzipArchiveFile`/`Bzip2ArchiveFile`/`XzArchiveFile`).
///
/// `extension` — расширение файла без точки (или `customExtension`); регистр
/// не учитывается. Возвращает путь с ведущим `/`.
#[must_use]
pub fn single_entry_path(name: &str, extension: Option<&str>) -> String {
    let mut name = name.to_owned();
    if let Some(extension) = extension {
        let extension = extension.to_lowercase();
        let suffix = format!(".{extension}");
        if let Some(index) = rfind_suffix_ignore_ascii_case(&name, &suffix) {
            name.truncate(index);
        }
        if matches!(extension.as_str(), "tgz" | "tar.gz" | "tbz2" | "tar.bz2" | "txz" | "tar.xz") {
            name.push_str(".tar");
        }
    }
    format!("/{name}")
}

fn rfind_suffix_ignore_ascii_case(name: &str, suffix: &str) -> Option<usize> {
    let haystack = name.as_bytes();
    let needle = suffix.as_bytes();
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    let mut start = haystack.len() - needle.len();
    loop {
        if haystack[start..start + needle.len()].eq_ignore_ascii_case(needle) {
            return Some(start);
        }
        if start == 0 {
            return None;
        }
        start -= 1;
    }
}

fn compressed_archive_entry(file: &FileHandle) -> ArchiveEntry {
    let custom = file.custom_extension();
    let extension = match custom.as_deref() {
        Some(extension) => Some(extension),
        None => file.extension(),
    };
    let path = single_entry_path(file.name(), extension);
    ArchiveEntry::new(path, false, file.date(), -1, true)
}

/// Архив с одной сжатой записью (gzip/bzip2/xz).
pub struct SingleCompressedArchive {
    file: FileHandle,
    format: CompressedFormat,
}

impl std::fmt::Debug for SingleCompressedArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SingleCompressedArchive")
            .field("file", &self.file.url())
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

impl SingleCompressedArchive {
    /// Создаёт архив поверх файла `file`.
    #[must_use]
    pub const fn new(file: FileHandle, format: CompressedFormat) -> Self {
        Self { file, format }
    }

    /// Формат архива.
    #[must_use]
    pub const fn format(&self) -> CompressedFormat {
        self.format
    }

    /// Файл VFS, на котором открыт архив.
    #[must_use]
    pub const fn file(&self) -> &FileHandle {
        &self.file
    }

    fn open_decoder(&self) -> Result<Box<dyn Read + Send>, ArchiveError> {
        let input = match self.file.input_stream() {
            Ok(input) => input,
            Err(FileError::Io(error)) => return Err(ArchiveError::Io(error)),
            Err(other) => return Err(ArchiveError::Io(io::Error::other(other))),
        };
        let decoder: Box<dyn Read + Send> = match self.format {
            CompressedFormat::Gzip => Box::new(flate2::read::MultiGzDecoder::new(input)),
            CompressedFormat::Bzip2 => Box::new(bzip2::read::MultiBzDecoder::new(input)),
            CompressedFormat::Xz => Box::new(lzma_rust2::XzReader::new(input, true)),
        };
        Ok(decoder)
    }
}

impl Archive for SingleCompressedArchive {
    fn entries(&self) -> Result<Box<dyn ArchiveEntryIterator>, ArchiveError> {
        let entry = compressed_archive_entry(&self.file);
        Ok(Box::new(SingleArchiveEntryIterator::new(Some(entry))))
    }

    fn open_entry(&self, _entry: &ArchiveEntry) -> Result<Box<dyn Read + Send>, ArchiveError> {
        self.open_decoder()
    }
}

/// Потоковый кодировщик gzip/bzip2/xz (используется также для `tar.gz`).
pub(crate) enum StreamEncoder<W: Write> {
    Gzip(Option<flate2::write::GzEncoder<W>>),
    Bzip2(Option<bzip2::write::BzEncoder<W>>),
    Xz(Option<Box<lzma_rust2::XzWriter<W>>>),
}

impl<W: Write> StreamEncoder<W> {
    pub(crate) fn gzip(output: W) -> Self {
        Self::Gzip(Some(flate2::write::GzEncoder::new(output, flate2::Compression::default())))
    }

    pub(crate) fn bzip2(output: W) -> Self {
        Self::Bzip2(Some(bzip2::write::BzEncoder::new(output, bzip2::Compression::default())))
    }

    pub(crate) fn xz(output: W) -> Result<Self, io::Error> {
        let options = lzma_rust2::XzOptions::with_preset(6);
        let writer = lzma_rust2::XzWriter::new(output, options)?;
        Ok(Self::Xz(Some(Box::new(writer))))
    }

    /// Завершает поток сжатия и возвращает нижележащий поток.
    pub(crate) fn finish(&mut self) -> io::Result<W> {
        match self {
            Self::Gzip(encoder) => match encoder.take() {
                Some(encoder) => encoder.finish(),
                None => Err(io::Error::new(io::ErrorKind::BrokenPipe, "encoder already finished")),
            },
            Self::Bzip2(encoder) => match encoder.take() {
                Some(encoder) => encoder.finish(),
                None => Err(io::Error::new(io::ErrorKind::BrokenPipe, "encoder already finished")),
            },
            Self::Xz(encoder) => match encoder.take() {
                Some(writer) => writer.finish(),
                None => Err(io::Error::new(io::ErrorKind::BrokenPipe, "encoder already finished")),
            },
        }
    }
}

impl<W: Write> Write for StreamEncoder<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Gzip(Some(encoder)) => encoder.write(buf),
            Self::Bzip2(Some(encoder)) => encoder.write(buf),
            Self::Xz(Some(encoder)) => encoder.write(buf),
            _ => Err(io::Error::new(io::ErrorKind::BrokenPipe, "encoder already finished")),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Gzip(Some(encoder)) => encoder.flush(),
            Self::Bzip2(Some(encoder)) => encoder.flush(),
            Self::Xz(Some(encoder)) => encoder.flush(),
            _ => Ok(()),
        }
    }
}

/// Писатель однозаписного сжатого архива (порт `SingleFileArchiver` с
/// готовым потоком сжатия gzip/bzip2/xz).
///
/// Содержимое единственной записи пишется в поток сжатия; путь и атрибуты
/// записи игнорируются, как в Java-оригинале. Повторный `create_entry` даёт
/// [`ArchiveError::MultipleEntries`].
pub struct CompressedArchiveWriter<W: Write> {
    format: ArchiverFormat,
    encoder: Option<StreamEncoder<W>>,
    first_entry: bool,
    finished: Option<W>,
}

impl<W: Write> std::fmt::Debug for CompressedArchiveWriter<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompressedArchiveWriter")
            .field("format", &self.format)
            .field("closed", &self.encoder.is_none())
            .finish_non_exhaustive()
    }
}

impl<W: Write> CompressedArchiveWriter<W> {
    /// Создаёт писатель gzip.
    pub fn gzip(output: W) -> Self {
        Self::new(StreamEncoder::gzip(output), ArchiverFormat::Gzip)
    }

    /// Создаёт писатель bzip2.
    pub fn bzip2(output: W) -> Self {
        Self::new(StreamEncoder::bzip2(output), ArchiverFormat::Bzip2)
    }

    /// Создаёт писатель xz.
    ///
    /// # Errors
    ///
    /// Ошибка инициализации LZMA2.
    pub fn xz(output: W) -> Result<Self, ArchiveError> {
        let encoder = StreamEncoder::xz(output)?;
        Ok(Self::new(encoder, ArchiverFormat::Xz))
    }

    const fn new(encoder: StreamEncoder<W>, format: ArchiverFormat) -> Self {
        Self { format, encoder: Some(encoder), first_entry: false, finished: None }
    }

    /// Завершает сжатый поток и возвращает приёмник.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода при записи трейлера.
    pub fn into_inner(mut self) -> Result<W, ArchiveError> {
        self.close()?;
        match self.finished.take() {
            Some(output) => Ok(output),
            None => Err(ArchiveError::Io(io::Error::other("compressed writer has no output"))),
        }
    }
}

impl<W: Write> ArchiveWriter for CompressedArchiveWriter<W> {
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
        if self.encoder.is_none() {
            return Err(ArchiveError::Io(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "compressed writer is closed",
            )));
        }
        self.first_entry = true;
        Ok(Some(self))
    }

    fn close(&mut self) -> Result<(), ArchiveError> {
        let Some(mut encoder) = self.encoder.take() else {
            return Ok(());
        };
        let mut output = encoder.finish()?;
        output.flush()?;
        self.finished = Some(output);
        Ok(())
    }
}

impl<W: Write> Write for CompressedArchiveWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.encoder.as_mut() {
            Some(encoder) => encoder.write(buf),
            None => Err(io::Error::new(io::ErrorKind::BrokenPipe, "compressed writer is closed")),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.encoder.as_mut() {
            Some(encoder) => encoder.flush(),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::ArchiverFormat;
    use crate::writer::{create_archive_writer, write_archive_entry};
    use mc_testkit::TempDir;
    use mc_vfs_local::LocalFile;
    use std::fs;
    use std::io::Cursor;
    use std::path::Path;
    use std::sync::Arc;

    fn local_handle(path: &Path) -> FileHandle {
        let location = path.to_str().expect("utf-8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local")))
    }

    fn write_file(dir: &TempDir, name: &str, bytes: &[u8]) -> FileHandle {
        let path = dir.path().join(name);
        fs::write(&path, bytes).expect("write archive");
        local_handle(&path)
    }

    fn encode(format: CompressedFormat, data: &[u8]) -> Vec<u8> {
        let writer = match format {
            CompressedFormat::Gzip => CompressedArchiveWriter::gzip(Vec::new()),
            CompressedFormat::Bzip2 => CompressedArchiveWriter::bzip2(Vec::new()),
            CompressedFormat::Xz => CompressedArchiveWriter::xz(Vec::new()).expect("xz"),
        };
        let mut writer = writer;
        let mut entry =
            ArchiveEntry::new("ignored", false, 0, i64::try_from(data.len()).expect("len"), true);
        entry.set_size(i64::try_from(data.len()).expect("len"));
        write_archive_entry(&mut writer, &entry, &mut Cursor::new(data)).expect("write");
        writer.into_inner().expect("finish")
    }

    #[test]
    fn single_entry_path__names_and_extensions__match_java() {
        let cases = [
            ("foo.txt.gz", Some("gz"), "/foo.txt"),
            ("foo.tgz", Some("tgz"), "/foo.tar"),
            ("foo.tar.gz", Some("gz"), "/foo.tar"),
            ("foo.tar.gz", Some("tar.gz"), "/foo.tar"),
            ("foo.tbz2", Some("tbz2"), "/foo.tar"),
            ("foo.tar.bz2", Some("bz2"), "/foo.tar"),
            ("foo.txz", Some("txz"), "/foo.tar"),
            ("foo.tar.xz", Some("xz"), "/foo.tar"),
            ("Archive.TGZ", Some("TGZ"), "/Archive.tar"),
            ("plain", None, "/plain"),
            (".gz", None, "/.gz"),
            ("a.b.gz.tar", Some("gz"), "/a.b"),
            ("no-match.bin", Some("tgz"), "/no-match.bin.tar"),
            ("файл.gz", Some("gz"), "/файл"),
        ];
        for (name, extension, expected) in cases {
            assert_eq!(single_entry_path(name, extension), expected, "{name} {extension:?}");
        }
    }

    #[test]
    fn compressed_provider__metadata__matches_java_extensions() {
        assert_eq!(CompressedFormat::Gzip.provider_name(), "gzip");
        assert_eq!(CompressedFormat::Bzip2.provider_name(), "bzip2");
        assert_eq!(CompressedFormat::Xz.provider_name(), "xz");
        assert_eq!(CompressedFormat::Gzip.extensions(), &[".gz", ".tgz", ".tar.gz"]);
        assert_eq!(CompressedFormat::Bzip2.extensions(), &[".bz2", ".tbz2", ".tar.bz2"]);
        assert_eq!(CompressedFormat::Xz.extensions(), &[".xz", ".txz", ".tar.xz"]);
        assert_eq!(CompressedFormat::Gzip.archiver_format(), ArchiverFormat::Gzip);
        assert_eq!(CompressedFormat::Bzip2.archiver_format(), ArchiverFormat::Bzip2);
        assert_eq!(CompressedFormat::Xz.archiver_format(), ArchiverFormat::Xz);
        assert_eq!(ArchiveFormatProvider::name(&GzipFormatProvider), "gzip");
        assert_eq!(ArchiveFormatProvider::name(&Bzip2FormatProvider), "bzip2");
        assert_eq!(ArchiveFormatProvider::name(&XzFormatProvider), "xz");
    }

    #[test]
    fn compressed_archive__read_each_format__entry_and_content() {
        let temp = TempDir::new("compressed-read").expect("temp");
        let data = b"compressed payload ".repeat(100);
        for (format, filename, path) in [
            (CompressedFormat::Gzip, "archive.gz", "/archive"),
            (CompressedFormat::Bzip2, "archive.tar.bz2", "/archive.tar"),
            (CompressedFormat::Xz, "archive.txz", "/archive.tar"),
        ] {
            let bytes = encode(format, &data);
            let handle = write_file(&temp, filename, &bytes);
            let archive = SingleCompressedArchive::new(handle.clone(), format);
            assert_eq!(archive.format(), format);
            assert_eq!(archive.file().name(), filename);
            assert!(format!("{archive:?}").contains("SingleCompressedArchive"));
            let mut iterator = archive.entries().expect("entries");
            let entry = iterator.next_entry().expect("next").expect("entry");
            assert_eq!(entry.path(), path);
            assert_eq!(entry.name(), path.trim_start_matches('/'));
            assert_eq!(entry.size(), -1);
            assert_eq!(entry.date(), handle.date());
            assert!(iterator.next_entry().expect("end").is_none());
            let mut content = Vec::new();
            archive.open_entry(&entry).expect("stream").read_to_end(&mut content).expect("read");
            assert_eq!(content, data);
        }
    }

    #[test]
    fn compressed_provider_open__uses_file_name_and_custom_extension() {
        let temp = TempDir::new("compressed-provider").expect("temp");
        let bytes = encode(CompressedFormat::Gzip, b"hello");
        let handle = write_file(&temp, "data.tgz", &bytes);
        let archive = GzipFormatProvider.open(handle, &OpenOptions::new()).expect("open");
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(entry.path(), "/data.tar");
        let mut content = String::new();
        archive.open_entry(&entry).expect("stream").read_to_string(&mut content).expect("read");
        assert_eq!(content, "hello");

        let custom = write_file(&temp, "data.bin", &bytes);
        custom.set_custom_extension(Some("bin"));
        let archive = GzipFormatProvider.open(custom, &OpenOptions::new()).expect("open");
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(entry.path(), "/data");

        let bzip = write_file(&temp, "b.bz2", &encode(CompressedFormat::Bzip2, b"bz"));
        let archive = Bzip2FormatProvider.open(bzip, &OpenOptions::new()).expect("open");
        let mut iterator = archive.entries().expect("entries");
        assert_eq!(iterator.next_entry().expect("next").expect("entry").path(), "/b");
        let xz = write_file(&temp, "x.xz", &encode(CompressedFormat::Xz, b"xz"));
        let archive = XzFormatProvider.open(xz, &OpenOptions::new()).expect("open");
        let mut iterator = archive.entries().expect("entries");
        assert_eq!(iterator.next_entry().expect("next").expect("entry").path(), "/x");
    }

    #[test]
    fn compressed_archive__invalid_and_missing_data__io_errors() {
        let temp = TempDir::new("compressed-errors").expect("temp");
        for (format, filename) in [
            (CompressedFormat::Gzip, "bad.gz"),
            (CompressedFormat::Bzip2, "bad.bz2"),
            (CompressedFormat::Xz, "bad.xz"),
        ] {
            let handle = write_file(&temp, filename, b"not compressed data at all, really");
            let archive = SingleCompressedArchive::new(handle, format);
            let mut iterator = archive.entries().expect("entries");
            let entry = iterator.next_entry().expect("next").expect("entry");
            let result = archive.open_entry(&entry).expect("stream").read_to_end(&mut Vec::new());
            assert!(result.is_err(), "{format:?} должен вернуть ошибку");

            let missing = local_handle(&temp.path().join("missing.bin"));
            let archive = SingleCompressedArchive::new(missing, format);
            assert!(archive.open_entry(&entry).is_err());
        }
    }

    #[test]
    fn compressed_writer__each_format__write_once_and_errors() {
        let data = vec![3_u8; 100_000];
        for format in [CompressedFormat::Gzip, CompressedFormat::Bzip2, CompressedFormat::Xz] {
            let bytes = encode(format, &data);
            assert_ne!(bytes.len(), 0);
            let temp = TempDir::new("compressed-writer").expect("temp");
            let handle = write_file(&temp, "round.bin", &bytes);
            let archive = SingleCompressedArchive::new(handle, format);
            let mut iterator = archive.entries().expect("entries");
            let entry = iterator.next_entry().expect("next").expect("entry");
            let mut content = Vec::new();
            archive.open_entry(&entry).expect("stream").read_to_end(&mut content).expect("read");
            assert_eq!(content, data);
        }

        let mut writer = CompressedArchiveWriter::gzip(Vec::new());
        assert_eq!(writer.format(), ArchiverFormat::Gzip);
        assert_eq!(writer.format_name(), "Gzip");
        assert!(format!("{writer:?}").contains("CompressedArchiveWriter"));
        writer.set_comment("ignored");
        let entry = ArchiveEntry::new("x", false, 0, 1, true);
        let _ = writer.create_entry(&entry).expect("first").expect("stream");
        let error = writer.create_entry(&entry).err().expect("second");
        assert!(matches!(error, ArchiveError::MultipleEntries(ArchiverFormat::Gzip)));
        writer.write_all(b"payload").expect("write");
        writer.flush().expect("flush");
        writer.close().expect("close");
        writer.close().expect("second close");
        assert!(writer.write(b"x").is_err());
        writer.flush().expect("flush closed");
        let bytes = writer.into_inner().expect("inner");
        assert_ne!(bytes.len(), 0);

        let mut closed = CompressedArchiveWriter::bzip2(Vec::new());
        closed.close().expect("empty close");
        let error = closed.create_entry(&entry).err().expect("closed");
        assert!(matches!(error, ArchiveError::Io(e) if e.kind() == io::ErrorKind::BrokenPipe));
        let _ = closed.into_inner();

        let mut encoder = StreamEncoder::gzip(Vec::new());
        encoder.write_all(b"abc").expect("write");
        encoder.flush().expect("flush");
        let _ = encoder.finish().expect("finish");
        assert!(encoder.finish().is_err());
        assert!(encoder.write(b"x").is_err());
        encoder.flush().expect("flush done");
    }

    #[test]
    fn compressed_factory__formats_and_password_validation() {
        let temp = TempDir::new("compressed-factory").expect("temp");
        for format in [ArchiverFormat::Gzip, ArchiverFormat::Bzip2, ArchiverFormat::Xz] {
            let path = temp.path().join(format!("factory.{}", format.extension()));
            let handle = local_handle(&path);
            let mut writer = create_archive_writer(&handle, format, None).expect("writer");
            let entry = ArchiveEntry::new("x", false, 0, 3, true);
            write_archive_entry(&mut *writer, &entry, &mut Cursor::new(b"abc")).expect("write");
            writer.close().expect("close");
            let archive = SingleCompressedArchive::new(
                handle.clone(),
                match format {
                    ArchiverFormat::Gzip => CompressedFormat::Gzip,
                    ArchiverFormat::Bzip2 => CompressedFormat::Bzip2,
                    _ => CompressedFormat::Xz,
                },
            );
            let mut iterator = archive.entries().expect("entries");
            let entry = iterator.next_entry().expect("next").expect("entry");
            let mut content = String::new();
            archive.open_entry(&entry).expect("stream").read_to_string(&mut content).expect("read");
            assert_eq!(content, "abc");

            let bad = create_archive_writer(&handle, format, Some("pw")).err().expect("password");
            assert!(matches!(bad, ArchiveError::UnsupportedPassword(_)));
        }
    }

    #[test]
    fn stream_encoder_xz_and_finish_errors__covered() {
        let mut encoder = StreamEncoder::xz(Vec::new()).expect("xz");
        encoder.write_all(b"data").expect("write");
        encoder.flush().expect("flush");
        let _ = encoder.finish().expect("finish");
        assert!(encoder.finish().is_err());
        let mut encoder = StreamEncoder::bzip2(Vec::new());
        encoder.write_all(b"data").expect("write");
        let _ = encoder.finish().expect("finish");
    }
}
