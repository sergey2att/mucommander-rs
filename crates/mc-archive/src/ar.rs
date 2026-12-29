//! Unix ar-архивы (этап 5.4).
//!
//! Порт `ArFormatProvider`/`ArArchiveFile`/`ArArchiveEntryIterator`
//! (`mucommander-format-ar`): глобальный заголовок `!<arch>\n`, 60-байтовые
//! заголовки записей, дата в секундах, размер в десятичном виде, выравнивание
//! данных до чётного байта. Поддерживаются:
//!
//! - обычные короткие имена (поле 16 байт, обрезанное пробелами/NUL);
//! - BSD-имена `#1/<длина>`: имя лежит в начале данных записи и вычитается
//!   из её размера;
//! - GNU-таблица длинных имён `//` (запись не возвращается) и ссылки
//!   `/<смещение>` на неё (байты имени переводятся в символы 1:1, как
//!   `(char)b` в Java);
//! - запись `/` (таблица символов) до `//` возвращается как обычная запись,
//!   как в Java-оригинале.
//!
//! Отличия от Java-оригинала:
//!
//! - проверяется сигнатура `!<arch>\n` (Java просто пропускает 8 байт);
//! - номер записи в заголовке проверяется на корректность, отрицательные
//!   размеры и переполнения отклоняются;
//! - выравнивание данных BSD-записей с нечётной длиной расширенного имени
//!   считается по исходному размеру поля данных (в Java — по уменьшенному,
//!   что для нечётного имени сдвигает разбор следующего заголовка);
//! - разбор индексирует заголовки через произвольный доступ (`RandomAccessRead`),
//!   не читая содержимое записей при листинге.

// Ночной lint option_if_let_else предлагает map_or_else-замыкания, которые llvm-cov считает отдельными функциями.
#![allow(clippy::option_if_let_else)]
use std::io::{self, Read};

use mc_io::RandomAccessRead;
use mc_vfs::{FileError, FileHandle};

use crate::archive::{Archive, ArchiveFormatProvider, OpenOptions};
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::iterator::{ArchiveEntryIterator, WrapperArchiveEntryIterator};

/// Расширения ar-архивов (`ArFormatProvider.EXTENSIONS`).
pub const AR_EXTENSIONS: &[&str] = &[".ar", ".a", ".deb", ".udeb"];
/// Сигнатура начала ar-архива.
const AR_MAGIC: &[u8; 8] = b"!<arch>\n";
/// Размер заголовка записи ar.
const AR_HEADER_SIZE: usize = 60;
/// Максимальный размер GNU-таблицы длинных имён (защита от переполнения
/// памяти на битом архиве).
const MAX_GNU_NAMES: u64 = 64 * 1024 * 1024;

/// Провайдер ar-формата (`ArFormatProvider` Java-оригинала).
#[derive(Debug, Default, Clone, Copy)]
pub struct ArFormatProvider;

impl ArchiveFormatProvider for ArFormatProvider {
    fn name(&self) -> &'static str {
        "ar"
    }

    fn extensions(&self) -> &[&str] {
        AR_EXTENSIONS
    }

    fn open(
        &self,
        file: FileHandle,
        _options: &OpenOptions,
    ) -> Result<Box<dyn Archive>, ArchiveError> {
        Ok(Box::new(ArArchive::new(file)))
    }
}

/// Метаданные записи ar: атрибуты и расположение данных в файле.
#[derive(Debug, Clone)]
struct ArEntryMeta {
    entry: ArchiveEntry,
    data_offset: u64,
    data_size: u64,
}

/// Открытый ar-архив (реализация [`Archive`] для чтения).
pub struct ArArchive {
    file: FileHandle,
}

impl std::fmt::Debug for ArArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArArchive").field("file", &self.file.url()).finish_non_exhaustive()
    }
}

impl ArArchive {
    /// Создаёт архив поверх файла `file`.
    #[must_use]
    pub const fn new(file: FileHandle) -> Self {
        Self { file }
    }

    /// Файл VFS, на котором открыт архив.
    #[must_use]
    pub const fn file(&self) -> &FileHandle {
        &self.file
    }
}

impl Archive for ArArchive {
    #[allow(clippy::needless_collect)] // Box<dyn ArchiveEntryIterator> требует 'static
    fn entries(&self) -> Result<Box<dyn ArchiveEntryIterator>, ArchiveError> {
        let metas = parse_ar(&self.file)?;
        let entries: Vec<ArchiveEntry> = metas.into_iter().map(|meta| meta.entry).collect();
        Ok(Box::new(WrapperArchiveEntryIterator::new(entries.into_iter())))
    }

    fn open_entry(&self, entry: &ArchiveEntry) -> Result<Box<dyn Read + Send>, ArchiveError> {
        let metas = parse_ar(&self.file)?;
        for meta in metas {
            if meta.entry.path() == entry.path() {
                let stream = open_input_at(&self.file, meta.data_offset)?;
                return Ok(Box::new(stream.take(meta.data_size)));
            }
        }
        Err(ArchiveError::EntryNotFound(entry.path().to_owned()))
    }
}

fn open_random_access(file: &FileHandle) -> Result<Box<dyn RandomAccessRead + Send>, ArchiveError> {
    match file.random_access_input_stream() {
        Ok(stream) => Ok(stream),
        Err(FileError::Io(error)) => Err(ArchiveError::Io(error)),
        Err(other) => Err(ArchiveError::Io(io::Error::other(other))),
    }
}

fn open_input_at(file: &FileHandle, offset: u64) -> Result<Box<dyn Read + Send>, ArchiveError> {
    match file.input_stream_at(offset) {
        Ok(stream) => Ok(stream),
        Err(FileError::Io(error)) => Err(ArchiveError::Io(error)),
        Err(other) => Err(ArchiveError::Io(io::Error::other(other))),
    }
}

fn io_error(kind: io::ErrorKind, message: &'static str) -> ArchiveError {
    ArchiveError::Io(io::Error::new(kind, message))
}

fn read_at(
    stream: &mut dyn RandomAccessRead,
    offset: u64,
    buffer: &mut [u8],
) -> Result<(), ArchiveError> {
    stream.seek(offset)?;
    stream.read_exact(buffer)?;
    Ok(())
}

fn parse_u64(text: &str) -> Result<u64, ArchiveError> {
    match text.parse::<u64>() {
        Ok(value) => Ok(value),
        Err(_) => Err(io_error(io::ErrorKind::InvalidData, "invalid ar number")),
    }
}

fn parse_i64(text: &str) -> Result<i64, ArchiveError> {
    match text.parse::<i64>() {
        Ok(value) => Ok(value),
        Err(_) => Err(io_error(io::ErrorKind::InvalidData, "invalid ar date")),
    }
}

const fn is_ar_space(character: char) -> bool {
    character <= ' '
}

fn field_str(bytes: &[u8]) -> String {
    let decoded = String::from_utf8_lossy(bytes);
    decoded.trim_matches(is_ar_space).to_owned()
}

fn resolve_gnu_name(table: &[u8], field: &str) -> Result<String, ArchiveError> {
    let offset_text = field.strip_prefix('/').unwrap_or(field);
    let offset = parse_u64(offset_text)?;
    let Ok(start) = usize::try_from(offset) else {
        return Err(io_error(io::ErrorKind::InvalidData, "ar gnu name offset out of range"));
    };
    let mut end = start;
    loop {
        match table.get(end) {
            Some(b'/') => break,
            Some(_) => end += 1,
            None => {
                return Err(io_error(io::ErrorKind::InvalidData, "unterminated ar gnu long name"));
            }
        }
    }
    let mut name = String::with_capacity(end - start);
    for &byte in &table[start..end] {
        name.push(char::from(byte));
    }
    Ok(name)
}

fn entry_end(header_offset: u64, raw_size: u64) -> Option<u64> {
    header_offset
        .checked_add(AR_HEADER_SIZE as u64)?
        .checked_add(raw_size)?
        .checked_add(raw_size & 1)
}

/// Разбирает заголовки ar-архива в список метаданных записей.
fn parse_ar(file: &FileHandle) -> Result<Vec<ArEntryMeta>, ArchiveError> {
    let mut stream = open_random_access(file)?;
    let length = stream.get_length()?;
    if length < AR_MAGIC.len() as u64 {
        return Err(io_error(io::ErrorKind::InvalidData, "truncated ar header"));
    }
    let mut magic = [0_u8; 8];
    read_at(&mut *stream, 0, &mut magic)?;
    if &magic != AR_MAGIC {
        return Err(io_error(io::ErrorKind::InvalidData, "invalid ar signature"));
    }

    let mut metas = Vec::new();
    let mut gnu_names: Option<Vec<u8>> = None;
    let mut offset = AR_MAGIC.len() as u64;
    loop {
        if offset >= length {
            break;
        }
        // Java `ArArchiveEntryIterator.getNextEntry` глотает IOException на
        // неполном заголовке и считает его концом архива.
        if length - offset < AR_HEADER_SIZE as u64 {
            break;
        }
        let mut header = [0_u8; AR_HEADER_SIZE];
        read_at(&mut *stream, offset, &mut header)?;
        let header_offset = offset;
        let name_field = field_str(&header[..16]);
        let date = if name_field == "//" {
            0
        } else {
            let seconds = parse_i64(&field_str(&header[16..28]))?;
            match seconds.checked_mul(1000) {
                Some(value) => value,
                None => {
                    return Err(io_error(io::ErrorKind::InvalidData, "ar date out of range"));
                }
            }
        };
        let raw_size = parse_u64(&field_str(&header[48..58]))?;
        let data_begin = header_offset + AR_HEADER_SIZE as u64;

        if name_field == "//" {
            if raw_size > MAX_GNU_NAMES {
                return Err(io_error(io::ErrorKind::InvalidData, "ar gnu name table too large"));
            }
            let table_end = match data_begin.checked_add(raw_size) {
                Some(end) if end <= length => end,
                _ => return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated ar gnu table")),
            };
            let Ok(table_len) = usize::try_from(raw_size) else {
                return Err(io_error(io::ErrorKind::InvalidData, "ar gnu table too large"));
            };
            let mut table = vec![0_u8; table_len];
            if table_len != 0 {
                read_at(&mut *stream, data_begin, &mut table)?;
            }
            let next_offset = match table_end.checked_add(raw_size & 1) {
                Some(next) if next <= length => next,
                _ => return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated ar padding")),
            };
            gnu_names = Some(table);
            offset = next_offset;
            continue;
        }

        let (name, data_offset, data_size, next_offset) =
            if let Some(length_text) = name_field.strip_prefix("#1/") {
                let extended_len = parse_u64(length_text)?;
                if extended_len > raw_size {
                    return Err(io_error(
                        io::ErrorKind::InvalidData,
                        "ar extended name longer than entry",
                    ));
                }
                let extended_end = match data_begin.checked_add(extended_len) {
                    Some(end) if end <= length => end,
                    _ => {
                        return Err(io_error(
                            io::ErrorKind::UnexpectedEof,
                            "truncated ar extended name",
                        ));
                    }
                };
                let Ok(name_len) = usize::try_from(extended_len) else {
                    return Err(io_error(io::ErrorKind::InvalidData, "ar extended name too long"));
                };
                let mut name_bytes = vec![0_u8; name_len];
                if name_len != 0 {
                    read_at(&mut *stream, data_begin, &mut name_bytes)?;
                }
                let name = field_str(&name_bytes);
                let data_size = raw_size - extended_len;
                let next_offset = match entry_end(header_offset, raw_size) {
                    Some(end) if end <= length => end,
                    _ => return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated ar entry")),
                };
                (name, extended_end, data_size, next_offset)
            } else if name_field.starts_with('/')
                && let Some(table) = gnu_names.as_deref()
            {
                let name = resolve_gnu_name(table, &name_field)?;
                let next_offset = match entry_end(header_offset, raw_size) {
                    Some(end) if end <= length => end,
                    _ => return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated ar entry")),
                };
                (name, data_begin, raw_size, next_offset)
            } else {
                let next_offset = match entry_end(header_offset, raw_size) {
                    Some(end) if end <= length => end,
                    _ => return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated ar entry")),
                };
                (name_field, data_begin, raw_size, next_offset)
            };

        let Ok(size) = i64::try_from(data_size) else {
            return Err(io_error(io::ErrorKind::InvalidData, "ar entry too large"));
        };
        metas.push(ArEntryMeta {
            entry: ArchiveEntry::new(name, false, date, size, true),
            data_offset,
            data_size,
        });
        offset = next_offset;
    }
    Ok(metas)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::ArchiveRegistry;
    use mc_testkit::TempDir;
    use mc_vfs::PermissionBits;
    use mc_vfs_local::LocalFile;
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    fn local_handle(path: &Path) -> FileHandle {
        let location = path.to_str().expect("utf-8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
    }

    fn write_archive(bytes: &[u8]) -> (TempDir, FileHandle) {
        let temp = TempDir::new("ar-test").expect("temp");
        let path = temp.path().join("test.a");
        fs::write(&path, bytes).expect("write archive");
        let file = local_handle(&path);
        (temp, file)
    }

    fn header(name: &str, date: i64, size: u64) -> [u8; AR_HEADER_SIZE] {
        let mut header = [b' '; AR_HEADER_SIZE];
        let text = format!("{name:<16}{date:<12}{:<6}{:<6}{:<8}{size:<10}`\n", 0, 0, 0o100_644);
        let bytes = text.as_bytes();
        header[..bytes.len().min(AR_HEADER_SIZE)]
            .copy_from_slice(&bytes[..bytes.len().min(AR_HEADER_SIZE)]);
        header
    }

    fn raw_header(name: &str, date: &str, size: &str) -> [u8; AR_HEADER_SIZE] {
        let mut header = [b' '; AR_HEADER_SIZE];
        header[..16].copy_from_slice(&format!("{name:<16}").as_bytes()[..16]);
        header[16..28].copy_from_slice(&format!("{date:<12}").as_bytes()[..12]);
        header[40..48].copy_from_slice(b"100644  ");
        header[48..58].copy_from_slice(&format!("{size:<10}").as_bytes()[..10]);
        header[58..60].copy_from_slice(b"`\n");
        header
    }

    fn push_member(out: &mut Vec<u8>, name: &str, mtime: i64, data: &[u8]) {
        let header = header(name, mtime, data.len() as u64);
        out.extend_from_slice(&header);
        out.extend_from_slice(data);
        if data.len() % 2 == 1 {
            out.push(0);
        }
    }

    fn build_plain_ar() -> Vec<u8> {
        let mut out = AR_MAGIC.to_vec();
        push_member(&mut out, "hello.txt", 1_700_000_000, b"hello ar\n");
        push_member(&mut out, "nested.txt", 1_700_000_001, b"nested\n");
        push_member(&mut out, "empty.txt", 1_700_000_002, b"");
        out
    }

    fn build_bsd_ar() -> Vec<u8> {
        let mut out = AR_MAGIC.to_vec();
        let name = b"a-very-long-bsd-name.txt\0\0"; // 26 байт, чётная длина
        let data = b"bsd data\n";
        let raw_size = (name.len() + data.len()) as u64;
        let mut header = header("#1/26", 1_700_000_010, raw_size);
        header[AR_HEADER_SIZE - 2..].copy_from_slice(b"`\n");
        out.extend_from_slice(&header);
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        if raw_size % 2 == 1 {
            out.push(0);
        }
        push_member(&mut out, "short.txt", 1_700_000_011, b"short");
        out
    }

    fn build_gnu_ar() -> Vec<u8> {
        let mut out = AR_MAGIC.to_vec();
        // Таблица символов `/` до `//` — Java возвращает её как запись.
        push_member(&mut out, "/", 1_700_000_020, &[0, 0, 0, 0]);
        let table = b"very-long-gnu-name-one.txt/\nsecond-long-gnu-name/\n";
        let mut table_header = header("//", 0, table.len() as u64);
        table_header[AR_HEADER_SIZE - 2..].copy_from_slice(b"`\n");
        out.extend_from_slice(&table_header);
        out.extend_from_slice(table);
        if table.len() % 2 == 1 {
            out.push(0);
        }
        push_member(&mut out, "/0", 1_700_000_021, b"one\n");
        let second_offset = b"very-long-gnu-name-one.txt/\n".len();
        push_member(&mut out, &format!("/{second_offset}"), 1_700_000_022, b"two\n");
        push_member(&mut out, "plain", 1_700_000_023, b"plain");
        out
    }

    fn collect_entries(archive: &ArArchive) -> Vec<ArchiveEntry> {
        let mut iterator = archive.entries().expect("entries");
        let mut entries = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            entries.push(entry);
        }
        iterator.close().expect("close");
        entries
    }

    fn read_entry(archive: &ArArchive, entry: &ArchiveEntry) -> Vec<u8> {
        let mut content = Vec::new();
        archive.open_entry(entry).expect("stream").read_to_end(&mut content).expect("read");
        content
    }

    #[test]
    fn ar_archive__plain_members__lists_and_reads() {
        let (temp, file) = write_archive(&build_plain_ar());
        let archive = ArArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].path(), "hello.txt");
        assert_eq!(entries[0].date(), 1_700_000_000_000);
        assert_eq!(entries[0].size(), 9);
        assert!(!entries[0].is_directory());
        assert_eq!(entries[0].permissions().int_value(), 0o644);
        assert_eq!(entries[1].path(), "nested.txt");
        assert_eq!(entries[2].path(), "empty.txt");
        assert_eq!(entries[2].size(), 0);
        assert_eq!(read_entry(&archive, &entries[0]), b"hello ar\n");
        assert_eq!(read_entry(&archive, &entries[1]), b"nested\n");
        assert_eq!(read_entry(&archive, &entries[2]), b"");
        assert_eq!(archive.file().name(), "test.a");
        drop(temp);
    }

    #[test]
    fn ar_archive__bsd_extended_name__trims_and_reads() {
        let (temp, file) = write_archive(&build_bsd_ar());
        let archive = ArArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path(), "a-very-long-bsd-name.txt");
        assert_eq!(entries[0].size(), 9);
        assert_eq!(read_entry(&archive, &entries[0]), b"bsd data\n");
        assert_eq!(entries[1].path(), "short.txt");
        assert_eq!(read_entry(&archive, &entries[1]), b"short");
        drop(temp);
    }

    #[test]
    fn ar_archive__gnu_extended_names__resolves_table_and_symbol_entry() {
        let (temp, file) = write_archive(&build_gnu_ar());
        let archive = ArArchive::new(file);
        let entries = collect_entries(&archive);
        let paths: Vec<&str> = entries.iter().map(ArchiveEntry::path).collect();
        assert_eq!(paths, vec!["/", "very-long-gnu-name-one.txt", "second-long-gnu-name", "plain"]);
        assert_eq!(entries[0].date(), 1_700_000_020_000);
        assert_eq!(entries[3].date(), 1_700_000_023_000);
        assert_eq!(entries[3].name(), "plain");
        assert_eq!(entries[3].depth(), 1);
        assert_eq!(read_entry(&archive, &entries[1]), b"one\n");
        assert_eq!(read_entry(&archive, &entries[2]), b"two\n");
        assert_eq!(read_entry(&archive, &entries[3]), b"plain");
        // Открытие по копии записи ищет по пути.
        let copy = ArchiveEntry::new("plain", false, 0, 0, true);
        assert_eq!(read_entry(&archive, &copy), b"plain");
        drop(temp);
    }

    #[test]
    fn ar_archive__open_entry__unknown_path_returns_not_found() {
        let (temp, file) = write_archive(&build_plain_ar());
        let archive = ArArchive::new(file);
        let error = archive
            .open_entry(&ArchiveEntry::new("missing", false, 0, 0, true))
            .err()
            .expect("missing");
        assert!(matches!(error, ArchiveError::EntryNotFound(path) if path == "missing"));
        assert!(format!("{archive:?}").contains("ArArchive"));
        assert!(!archive.is_writable());
        assert_eq!(archive.empty_archive_bytes(), None);
        drop(temp);
    }

    #[test]
    fn ar_archive__short_header_and_padding__stops_like_java() {
        let mut bytes = AR_MAGIC.to_vec();
        let partial = build_plain_ar();
        let first_entry_end = 8 + 60 + 10 + 1;
        bytes.extend_from_slice(&partial[8..first_entry_end]);
        bytes.extend_from_slice(&[0_u8; 10]); // неполный второй заголовок
        let (temp, file) = write_archive(&bytes);
        let archive = ArArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 1);
        assert_eq!(read_entry(&archive, &entries[0]), b"hello ar\n");
        drop(temp);
    }

    #[test]
    fn ar_archive__malformed_files__return_errors() {
        let (temp, file) = write_archive(b"short");
        assert!(ArArchive::new(file).entries().is_err());
        drop(temp);

        let mut wrong_magic = AR_MAGIC.to_vec();
        wrong_magic.extend_from_slice(&[0_u8; 60]);
        let (temp, file) = write_archive(&wrong_magic);
        assert!(ArArchive::new(file).entries().is_err());
        drop(temp);

        for (date, size) in [
            ("notadate", "1"),
            ("1700000000", "-1"),
            ("1700000000", "notsize"),
            ("-9223372036854775808", "1"),
        ] {
            let mut bytes = AR_MAGIC.to_vec();
            bytes.extend_from_slice(&raw_header("name", date, size));
            let (temp, file) = write_archive(&bytes);
            assert!(ArArchive::new(file).entries().is_err(), "date {date} size {size}");
            drop(temp);
        }
    }

    #[test]
    fn ar_archive__truncated_and_oversized_entries__return_errors() {
        let mut bytes = AR_MAGIC.to_vec();
        bytes.extend_from_slice(&header("trunc", 1, 10));
        bytes.extend_from_slice(b"123");
        let (temp, file) = write_archive(&bytes);
        assert!(ArArchive::new(file).entries().is_err());
        drop(temp);

        let mut bytes = AR_MAGIC.to_vec();
        bytes.extend_from_slice(&header("#1/20", 1, 5));
        let (temp, file) = write_archive(&bytes);
        assert!(ArArchive::new(file).entries().is_err());
        drop(temp);

        let mut bytes = AR_MAGIC.to_vec();
        bytes.extend_from_slice(&header("//", 0, MAX_GNU_NAMES + 1));
        let (temp, file) = write_archive(&bytes);
        assert!(ArArchive::new(file).entries().is_err());
        drop(temp);

        let mut bytes = AR_MAGIC.to_vec();
        bytes.extend_from_slice(&header("//", 0, 5));
        bytes.extend_from_slice(b"abc");
        let (temp, file) = write_archive(&bytes);
        assert!(ArArchive::new(file).entries().is_err());
        drop(temp);

        let mut bytes = AR_MAGIC.to_vec();
        bytes.extend_from_slice(&header("#1/2", 1, 2));
        bytes.extend_from_slice(b"");
        let (temp, file) = write_archive(&bytes);
        assert!(ArArchive::new(file).entries().is_err());
        drop(temp);
    }

    #[test]
    fn ar_archive__bad_gnu_references__return_errors() {
        let table = b"name/\n";
        let mut base = AR_MAGIC.to_vec();
        let mut table_header = header("//", 0, table.len() as u64);
        table_header[AR_HEADER_SIZE - 2..].copy_from_slice(b"`\n");
        base.extend_from_slice(&table_header);
        base.extend_from_slice(table);
        if table.len() % 2 == 1 {
            base.push(0);
        }

        for reference in ["/nope", "/12", "/0"] {
            let mut bytes = base.clone();
            push_member(&mut bytes, reference, 1, b"x");
            let (temp, file) = write_archive(&bytes);
            let result = ArArchive::new(file).entries();
            if reference == "/0" {
                assert!(result.is_ok());
            } else {
                assert!(result.is_err(), "reference {reference}");
            }
            drop(temp);
        }

        // Ссылка на таблицу без завершающего `/`.
        let mut bytes = AR_MAGIC.to_vec();
        let table = b"unterminated";
        let mut table_header = header("//", 0, table.len() as u64);
        table_header[AR_HEADER_SIZE - 2..].copy_from_slice(b"`\n");
        bytes.extend_from_slice(&table_header);
        bytes.extend_from_slice(table);
        bytes.push(0);
        push_member(&mut bytes, "/0", 1, b"x");
        let (temp, file) = write_archive(&bytes);
        assert!(ArArchive::new(file).entries().is_err());
        drop(temp);
    }

    #[test]
    fn ar_archive__gnu_name_bytes__map_latin1_and_bounds() {
        let table = b"\xff/\n";
        assert_eq!(resolve_gnu_name(table, "/0").expect("name"), "\u{ff}");
        assert!(resolve_gnu_name(table, "/notnum").is_err());
        assert!(resolve_gnu_name(b"x", "/0").is_err());
        let mut long_name = b"a".to_vec();
        long_name.push(b'/');
        assert_eq!(resolve_gnu_name(&long_name, "/0").expect("name"), "a");
    }

    #[test]
    fn ar_archive__invalid_utf8_name__decoded_lossy() {
        let mut bytes = AR_MAGIC.to_vec();
        let mut header = header("x", 1, 0);
        header[..4].copy_from_slice(&[0xff, b'a', b'b', b' ']);
        header[AR_HEADER_SIZE - 2..].copy_from_slice(b"`\n");
        bytes.extend_from_slice(&header);
        let (temp, file) = write_archive(&bytes);
        let entries = collect_entries(&ArArchive::new(file));
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path(), "\u{fffd}ab");
        drop(temp);
    }

    #[test]
    fn ar_archive__odd_bsd_name_length__pads_from_raw_size() {
        let mut out = AR_MAGIC.to_vec();
        let name = b"odd\0";
        let data = b"data";
        let raw_size = (name.len() + data.len()) as u64;
        let mut header = header("#1/4", 1_700_000_030, raw_size);
        header[AR_HEADER_SIZE - 2..].copy_from_slice(b"`\n");
        out.extend_from_slice(&header);
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        if raw_size % 2 == 1 {
            out.push(0);
        }
        push_member(&mut out, "next", 1_700_000_031, b"ok");
        let (temp, file) = write_archive(&out);
        let archive = ArArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path(), "odd");
        assert_eq!(entries[1].path(), "next");
        assert_eq!(read_entry(&archive, &entries[0]), b"data");
        assert_eq!(read_entry(&archive, &entries[1]), b"ok");
        drop(temp);
    }

    #[test]
    fn ar_archive__consecutive_gnu_tables__use_last_and_skip_entry() {
        let mut bytes = AR_MAGIC.to_vec();
        for (table, marker) in [(b"first/\n".as_slice(), true), (b"second/\n".as_slice(), false)] {
            let mut table_header = header("//", 0, table.len() as u64);
            table_header[AR_HEADER_SIZE - 2..].copy_from_slice(b"`\n");
            bytes.extend_from_slice(&table_header);
            bytes.extend_from_slice(table);
            if marker || table.len() % 2 == 1 {
                bytes.push(0);
            }
        }
        push_member(&mut bytes, "/0", 5, b"payload");
        let (temp, file) = write_archive(&bytes);
        let archive = ArArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path(), "second");
        assert_eq!(read_entry(&archive, &entries[0]), b"payload");
        drop(temp);
    }

    #[test]
    fn provider__metadata_and_open__matches_java() {
        let provider = ArFormatProvider;
        assert_eq!(provider.name(), "ar");
        assert_eq!(provider.extensions(), AR_EXTENSIONS);
        let (temp, file) = write_archive(&build_plain_ar());
        let archive = provider.open(file, &OpenOptions::new()).expect("open");
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(entry.path(), "hello.txt");
        drop(temp);
    }

    #[test]
    fn registry__builtin_providers__opens_ar_and_wraps_vfs() {
        let registry = ArchiveRegistry::with_builtin_providers();
        assert!(registry.is_archive_filename("lib.a"));
        assert!(registry.is_archive_filename("pkg.deb"));
        assert!(registry.is_archive_filename("pkg.udeb"));
        let (temp, file) = write_archive(&build_plain_ar());
        let wrapped = registry.wrap_archive(file, &OpenOptions::new()).expect("wrap");
        assert!(wrapped.is_archive());
        let children = wrapped.children().expect("children");
        assert_eq!(children.len(), 3);
        let mut content = Vec::new();
        children[0].input_stream().expect("stream").read_to_end(&mut content).expect("read");
        assert_eq!(content, b"hello ar\n");
        drop(temp);
    }

    #[test]
    fn field_str__trims_spaces_and_nul__matches_java_trim() {
        assert_eq!(field_str(b" name\0 \t"), "name");
        assert_eq!(field_str(&[0x80, b'x']), "\u{fffd}x");
        assert!(is_ar_space('\0'));
        assert!(!is_ar_space('a'));
    }

    #[test]
    fn parse_numbers__invalid__return_errors() {
        assert!(parse_u64("").is_err());
        assert!(parse_u64("12x").is_err());
        assert!(parse_i64("").is_err());
        assert_eq!(parse_u64("42").expect("u64"), 42);
        assert_eq!(parse_i64("-7").expect("i64"), -7);
    }

    #[test]
    fn open_input_at__offset__reads_tail() {
        let (temp, file) = write_archive(b"0123456789");
        let mut stream = open_input_at(&file, 4).expect("open");
        let mut content = Vec::new();
        stream.read_to_end(&mut content).expect("read");
        assert_eq!(content, b"456789");
        let missing = temp.path().join("missing");
        let error = open_input_at(&local_handle(&missing), 0).err().expect("missing");
        assert!(matches!(error, ArchiveError::Io(_)));
        drop(temp);
    }

    #[test]
    fn open_random_access__missing_file__returns_error() {
        let temp = TempDir::new("ar-missing").expect("temp");
        let file = local_handle(&temp.path().join("missing.a"));
        assert!(open_random_access(&file).is_err());
        drop(temp);
    }
}
