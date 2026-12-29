//! LST-архивы Total Commander (этап 5.4).
//!
//! Порт `LstFormatProvider`/`LstArchiveFile`/`LstArchiveEntryIterator`/
//! `LstArchiveEntry` (`mucommander-format-lst`). LST-файл — текстовый список:
//! первая строка задаёт базовый каталог (к нему приклеиваются пути записей),
//! далее строки `имя<TAB>размер<TAB>дата<TAB>время`. Дата разбирается по
//! шаблону `yyyy.MM.dd HH:mm.ss` с лояльностью `SimpleDateFormat`; строка,
//! имя которой оканчивается на `/` (после замены `\` на `/`), задаёт каталог
//! и текущий каталог для следующих за ним файлов.
//!
//! Содержимое записи [`Archive::open_entry`] открывается из локального файла
//! `base_folder + entry_path` (как `FileFactory.getFile(...).getInputStream()`
//! в Java).
//!
//! Отличия от Java-оригинала:
//!
//! - дата разбирается как UTC (в Java — локальная зона JVM; golden снят с
//!   `-Duser.timezone=UTC`), для дат до 1582 используется пролептический
//!   григорианский календарь (Java `GregorianCalendar` до 1582 — юлианский);
//! - строки читаются в UTF-8 с заменой ошибок (в Java — charset платформы);
//! - `\r`, `\n` и `\r\n` считаются концами строк, как `BufferedReader.readLine`;
//! - базовый каталог разрешается через провайдер файла LST (`resolve_canonical`
//!   сохраняет схему/host архива), поэтому поддерживается локальный абсолютный
//!   путь; пути Windows-вида на Unix не преобразуются.

// Ночной lint option_if_let_else предлагает map_or_else-замыкания, которые llvm-cov считает отдельными функциями.
#![allow(clippy::option_if_let_else)]
use std::io::{self, BufRead, BufReader, Read};

use mc_vfs::{FileError, FileHandle};

use crate::archive::{Archive, ArchiveFormatProvider, OpenOptions};
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::iterator::ArchiveEntryIterator;

/// Расширения LST-архивов (`LstFormatProvider.EXTENSIONS`).
pub const LST_EXTENSIONS: &[&str] = &[".lst"];

/// Провайдер LST-формата (`LstFormatProvider` Java-оригинала).
#[derive(Debug, Default, Clone, Copy)]
pub struct LstFormatProvider;

impl ArchiveFormatProvider for LstFormatProvider {
    fn name(&self) -> &'static str {
        "lst"
    }

    fn extensions(&self) -> &[&str] {
        LST_EXTENSIONS
    }

    fn open(
        &self,
        file: FileHandle,
        _options: &OpenOptions,
    ) -> Result<Box<dyn Archive>, ArchiveError> {
        Ok(Box::new(LstArchive::new(file)))
    }
}

/// Открытый LST-архив (реализация [`Archive`] для чтения).
pub struct LstArchive {
    file: FileHandle,
}

impl std::fmt::Debug for LstArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LstArchive").field("file", &self.file.url()).finish_non_exhaustive()
    }
}

impl LstArchive {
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

    fn open_lines(&self) -> Result<LineReader, ArchiveError> {
        let stream = match self.file.input_stream() {
            Ok(stream) => stream,
            Err(FileError::Io(error)) => return Err(ArchiveError::Io(error)),
            Err(other) => return Err(ArchiveError::Io(io::Error::other(other))),
        };
        Ok(LineReader::new(stream))
    }

    fn base_folder(&self) -> Result<String, ArchiveError> {
        let mut lines = self.open_lines()?;
        match lines.next_line()? {
            Some(line) => Ok(line),
            None => Err(io_error(io::ErrorKind::InvalidData, "empty lst archive")),
        }
    }
}

impl Archive for LstArchive {
    fn entries(&self) -> Result<Box<dyn ArchiveEntryIterator>, ArchiveError> {
        let lines = self.open_lines()?;
        Ok(Box::new(LstEntryIterator::new(lines)?))
    }

    fn open_entry(&self, entry: &ArchiveEntry) -> Result<Box<dyn Read + Send>, ArchiveError> {
        if entry.is_directory() {
            return Err(io_error(io::ErrorKind::InvalidInput, "lst entry is a directory"));
        }
        let base = self.base_folder()?;
        let full_path = format!("{base}{}", entry.path());
        let target = match self.file.resolve_canonical(&full_path) {
            Ok(file) => file,
            Err(FileError::Io(error)) => return Err(ArchiveError::Io(error)),
            Err(other) => return Err(ArchiveError::Io(io::Error::other(other))),
        };
        match target.input_stream() {
            Ok(stream) => Ok(stream),
            Err(FileError::Io(error)) => Err(ArchiveError::Io(error)),
            Err(other) => Err(ArchiveError::Io(io::Error::other(other))),
        }
    }
}

fn io_error(kind: io::ErrorKind, message: &'static str) -> ArchiveError {
    ArchiveError::Io(io::Error::new(kind, message))
}

/// Читает строки как `java.io.BufferedReader.readLine`: конец строки — `\n`,
/// `\r` или `\r\n`; байты декодируются как UTF-8 с заменой ошибок.
struct LineReader {
    reader: BufReader<Box<dyn Read + Send>>,
}

impl LineReader {
    fn new(reader: Box<dyn Read + Send>) -> Self {
        Self { reader: BufReader::new(reader) }
    }

    fn next_line(&mut self) -> Result<Option<String>, ArchiveError> {
        let mut line = Vec::new();
        loop {
            let (newline_position, buffer_len) = {
                let buffer = self.reader.fill_buf()?;
                if buffer.is_empty() {
                    if line.is_empty() {
                        return Ok(None);
                    }
                    return Ok(Some(String::from_utf8_lossy(&line).into_owned()));
                }
                let mut position = None;
                let mut index = 0_usize;
                while index < buffer.len() {
                    if buffer[index] == b'\n' || buffer[index] == b'\r' {
                        position = Some(index);
                        break;
                    }
                    index += 1;
                }
                (position, buffer.len())
            };
            if let Some(position) = newline_position {
                let (terminator, chunk) = {
                    let buffer = self.reader.fill_buf()?;
                    (buffer[position], buffer[..position].to_vec())
                };
                line.extend_from_slice(&chunk);
                self.reader.consume(position + 1);
                if terminator == b'\r' {
                    let next = self.reader.fill_buf()?;
                    if next.first() == Some(&b'\n') {
                        self.reader.consume(1);
                    }
                }
                return Ok(Some(String::from_utf8_lossy(&line).into_owned()));
            }
            let buffer = self.reader.fill_buf()?;
            line.extend_from_slice(buffer);
            let consume = buffer_len;
            self.reader.consume(consume);
        }
    }
}

const fn skip_spaces(bytes: &[u8], position: &mut usize) {
    while *position < bytes.len() && (bytes[*position] == b' ' || bytes[*position] == b'\t') {
        *position += 1;
    }
}

fn expect_byte(bytes: &[u8], position: &mut usize, expected: u8) -> Result<(), ArchiveError> {
    if bytes.get(*position) == Some(&expected) {
        *position += 1;
        Ok(())
    } else {
        Err(io_error(io::ErrorKind::InvalidData, "malformed lst date"))
    }
}

fn parse_signed_number(bytes: &[u8], position: &mut usize) -> Result<i128, ArchiveError> {
    skip_spaces(bytes, position);
    let negative = bytes.get(*position) == Some(&b'-');
    if negative {
        *position += 1;
    }
    let mut digits = 0_usize;
    let mut value = 0_i128;
    while *position < bytes.len() && bytes[*position].is_ascii_digit() {
        if digits >= 18 {
            return Err(io_error(io::ErrorKind::InvalidData, "lst date number too long"));
        }
        value = value * 10 + i128::from(bytes[*position] - b'0');
        digits += 1;
        *position += 1;
    }
    if digits == 0 {
        return Err(io_error(io::ErrorKind::InvalidData, "malformed lst date"));
    }
    Ok(if negative { -value } else { value })
}

fn parse_unsigned_number(bytes: &[u8], position: &mut usize) -> Result<i128, ArchiveError> {
    let value = parse_signed_number(bytes, position)?;
    if value < 0 {
        return Err(io_error(io::ErrorKind::InvalidData, "negative lst date field"));
    }
    Ok(value)
}

fn days_from_civil(year: i128, month: i128, day: i128) -> i128 {
    let year = year - i128::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_index = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Разбирает дату LST `yyyy.MM.dd HH:mm.ss` с лояльностью
/// `SimpleDateFormat` (поля можно переносить, лишний хвост игнорируется).
fn parse_lst_datetime(text: &str) -> Result<i64, ArchiveError> {
    let bytes = text.as_bytes();
    let mut position = 0_usize;
    let year = parse_signed_number(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b'.')?;
    let month = parse_unsigned_number(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b'.')?;
    let day = parse_unsigned_number(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b' ')?;
    skip_spaces(bytes, &mut position);
    let hour = parse_unsigned_number(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b':')?;
    let minute = parse_unsigned_number(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b'.')?;
    let second = parse_unsigned_number(bytes, &mut position)?;

    let total_months = year * 12 + (month - 1);
    let normalized_year = total_months.div_euclid(12);
    let normalized_month = total_months.rem_euclid(12) + 1;
    let days = days_from_civil(normalized_year, normalized_month, 1) + (day - 1);
    let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second;
    let millis = seconds * 1000;
    match i64::try_from(millis) {
        Ok(value) => Ok(value),
        Err(_) => Err(io_error(io::ErrorKind::InvalidData, "lst date out of range")),
    }
}

struct LstEntryIterator {
    lines: LineReader,
    current_dir: String,
}

impl LstEntryIterator {
    fn new(mut lines: LineReader) -> Result<Self, ArchiveError> {
        if lines.next_line()?.is_none() {
            return Err(io_error(io::ErrorKind::InvalidData, "empty lst archive"));
        }
        Ok(Self { lines, current_dir: String::new() })
    }

    fn parse_line(&mut self, line: &str) -> Result<ArchiveEntry, ArchiveError> {
        let mut tokens = line.split('\t').filter(|token| !token.is_empty());
        let Some(name) = tokens.next() else {
            return Err(io_error(io::ErrorKind::InvalidData, "malformed lst line"));
        };
        let name = name.replace('\\', "/");
        let Some(size_text) = tokens.next() else {
            return Err(io_error(io::ErrorKind::InvalidData, "malformed lst line"));
        };
        let Some(date_text) = tokens.next() else {
            return Err(io_error(io::ErrorKind::InvalidData, "malformed lst line"));
        };
        let Some(time_text) = tokens.next() else {
            return Err(io_error(io::ErrorKind::InvalidData, "malformed lst line"));
        };
        let Ok(size) = size_text.parse::<i64>() else {
            return Err(io_error(io::ErrorKind::InvalidData, "invalid lst size"));
        };
        let date = parse_lst_datetime(&format!("{date_text} {time_text}"))?;
        let (path, is_directory) = if name.ends_with('/') {
            let path = name.clone();
            self.current_dir = name;
            (path, true)
        } else {
            (format!("{}{}", self.current_dir, name), false)
        };
        Ok(ArchiveEntry::new(path, is_directory, date, size, true))
    }
}

impl ArchiveEntryIterator for LstEntryIterator {
    fn next_entry(&mut self) -> Result<Option<ArchiveEntry>, ArchiveError> {
        let Some(line) = self.lines.next_line()? else {
            return Ok(None);
        };
        Ok(Some(self.parse_line(&line)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::ArchiveRegistry;
    use mc_testkit::TempDir;
    use mc_vfs_local::LocalFile;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    fn local_handle(path: &Path) -> FileHandle {
        let location = path.to_str().expect("utf-8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
    }

    struct LstFixture {
        temp: TempDir,
        base: PathBuf,
        archive: LstArchive,
    }

    fn create_lst(lines: &str, files: &[(&str, &[u8])]) -> LstFixture {
        let temp = TempDir::new("lst-test").expect("temp");
        let base = temp.path().join("base");
        fs::create_dir_all(&base).expect("mkdir base");
        for (path, content) in files {
            let target = base.join(path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).expect("mkdir parent");
            }
            fs::write(&target, content).expect("write target");
        }
        let list_path = temp.path().join("test.lst");
        let content = format!("{}/\n{lines}", base.display());
        fs::write(&list_path, content).expect("write lst");
        let archive = LstArchive::new(local_handle(&list_path));
        LstFixture { temp, base, archive }
    }

    fn collect_entries(archive: &LstArchive) -> Vec<ArchiveEntry> {
        let mut iterator = archive.entries().expect("entries");
        let mut entries = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            entries.push(entry);
        }
        iterator.close().expect("close");
        entries
    }

    fn read_entry(archive: &LstArchive, entry: &ArchiveEntry) -> Vec<u8> {
        let mut content = Vec::new();
        archive.open_entry(entry).expect("stream").read_to_end(&mut content).expect("read");
        content
    }

    #[test]
    fn lst_archive__entries_and_contents__match_java_layout() {
        let fixture = create_lst(
            "hello.txt\t11\t2023.11.14\t22:13.20\n\
             dir\\\t0\t2023.11.14\t22:13.21\n\
             nested.txt\t7\t2023.11.15\t1:2.3 extra\n",
            &[("hello.txt", b"hello lst\n"), ("dir/nested.txt", b"nested\n")],
        );
        let entries = collect_entries(&fixture.archive);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].path(), "hello.txt");
        assert_eq!(entries[0].date(), 1_700_000_000_000);
        assert_eq!(entries[0].size(), 11);
        assert!(!entries[0].is_directory());
        assert_eq!(entries[1].path(), "dir/");
        assert!(entries[1].is_directory());
        assert_eq!(entries[1].date(), 1_700_000_001_000);
        assert_eq!(entries[2].path(), "dir/nested.txt");
        assert_eq!(entries[2].date(), 1_700_010_123_000);
        assert_eq!(entries[2].name(), "nested.txt");
        assert_eq!(read_entry(&fixture.archive, &entries[0]), b"hello lst\n");
        assert_eq!(read_entry(&fixture.archive, &entries[2]), b"nested\n");
        assert_eq!(fixture.archive.file().name(), "test.lst");
        drop(fixture);
    }

    #[test]
    fn lst_archive__nested_directories__update_current_dir() {
        let fixture = create_lst(
            "dir\\\t0\t2023.11.14\t22:13.20\n\
             dir\\sub\\\t0\t2023.11.14\t22:13.21\n\
             file.bin\t3\t2023.11.14\t22:13.22\n",
            &[("dir/sub/file.bin", b"abc")],
        );
        let entries = collect_entries(&fixture.archive);
        let paths: Vec<&str> = entries.iter().map(ArchiveEntry::path).collect();
        assert_eq!(paths, vec!["dir/", "dir/sub/", "dir/sub/file.bin"]);
        assert_eq!(read_entry(&fixture.archive, &entries[2]), b"abc");
        drop(fixture);
    }

    #[test]
    fn lst_archive__open_entry__directory_missing_target_and_no_base() {
        let fixture = create_lst("hello.txt\t1\t2023.11.14\t22:13.20\n", &[("hello.txt", b"x")]);
        let entries = collect_entries(&fixture.archive);
        let dir = ArchiveEntry::new("dir/", true, 0, 0, true);
        assert!(fixture.archive.open_entry(&dir).is_err());
        let missing = ArchiveEntry::new("missing.txt", false, 0, 0, true);
        let error = fixture.archive.open_entry(&missing).err().expect("missing");
        assert!(matches!(error, ArchiveError::Io(_)));
        assert_eq!(fixture.base.parent().expect("parent"), fixture.temp.path());
        let empty_path = fixture.temp.path().join("empty.lst");
        fs::write(&empty_path, "").expect("write empty");
        let empty = LstArchive::new(local_handle(&empty_path));
        assert!(empty.entries().is_err());
        assert!(empty.base_folder().is_err());
        drop(fixture);
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn lst_archive__malformed_lines__return_errors() {
        for line in [
            "",
            "only-name",
            "name\tnot-size\t2023.11.14\t22:13.20",
            "name\t1\tbad-date\t22:13.20",
            "name\t1\t2023.11.14",
            "\t\t\t",
        ] {
            let fixture = create_lst(&format!("{line}\n"), &[]);
            let mut iterator = fixture.archive.entries().expect("entries");
            assert!(iterator.next_entry().is_err(), "line {line:?}");
            drop(fixture);
        }
    }

    #[test]
    fn lst_archive__extra_tokens_and_leading_tabs__handled() {
        let fixture = create_lst(
            "\tfile.txt\t2\t2023.11.14\t22:13.20\textra\tmore\n",
            &[("file.txt", b"ok")],
        );
        let entries = collect_entries(&fixture.archive);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path(), "file.txt");
        drop(fixture);
    }

    #[test]
    fn lst_archive__errors_open_and_defaults__covered() {
        let fixture = create_lst("a\t1\t2023.11.14\t22:13.20\n", &[("a", b"a")]);
        assert!(format!("{:?}", fixture.archive).contains("LstArchive"));
        assert!(!fixture.archive.is_writable());
        assert_eq!(fixture.archive.empty_archive_bytes(), None);
        drop(fixture);
        let missing = LstArchive::new(local_handle(Path::new("/nonexistent/file.lst")));
        assert!(missing.entries().is_err());
    }

    #[test]
    fn line_reader__newlines__match_buffered_reader() {
        let content = b"a\nb\r\nc\rd\n\nlast".to_vec();
        let mut lines = LineReader::new(Box::new(io::Cursor::new(content)));
        let mut parsed = Vec::new();
        while let Some(line) = lines.next_line().expect("line") {
            parsed.push(line);
        }
        assert_eq!(parsed, vec!["a", "b", "c", "d", "", "last"]);
        assert!(lines.next_line().expect("eof").is_none());
    }

    #[test]
    fn line_reader__cr_at_end_and_invalid_utf8__decoded() {
        let mut lines = LineReader::new(Box::new(io::Cursor::new(b"one\r".to_vec())));
        assert_eq!(lines.next_line().expect("line").as_deref(), Some("one"));
        assert!(lines.next_line().expect("eof").is_none());

        let mut lines = LineReader::new(Box::new(io::Cursor::new(vec![0xff, b'x'])));
        assert_eq!(lines.next_line().expect("line").as_deref(), Some("\u{fffd}x"));
    }

    struct FailingReader;

    impl Read for FailingReader {
        fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("boom"))
        }
    }

    #[test]
    fn line_reader__io_error__propagates() {
        let mut lines = LineReader::new(Box::new(FailingReader));
        assert!(lines.next_line().is_err());
    }

    #[test]
    fn parse_lst_datetime__valid_and_lenient__matches_java() {
        let cases = [
            ("2006.10.2 19:35.2", 1_159_817_702_000_i64),
            ("2006.10.02 19:35:02", 0),
            ("2002.12.16 10:3.24", 1_040_033_004_000),
            ("2006.5.4 2:12.50", 1_146_708_770_000),
            ("2006.13.32 25:70.70", 1_170_382_270_000),
            (" 2006.10.2  19:35.2 trailing", 1_159_817_702_000),
            ("12345.1.1 0:0.0", 327_403_382_400_000),
        ];
        for (text, expected) in cases {
            if expected == 0 {
                assert!(parse_lst_datetime(text).is_err(), "text {text:?}");
            } else {
                assert_eq!(parse_lst_datetime(text).expect(text), expected, "text {text:?}");
            }
        }
    }

    #[test]
    fn parse_lst_datetime__malformed__return_errors() {
        for text in [
            "",
            "abc",
            "2006-10-02 19:35.02",
            "2006.10.02 19:35:02",
            "2006.10.2\t19:35.2",
            "2006.10.2 19:35.",
            "2006.10.2 19:.2",
            "2006.10.2 :19.2",
            "2006.-1.2 19:35.2",
            "9999999999999999999999999999999.1.1 0:0.0",
            "2006.10.2 19:35.2",
        ] {
            let result = parse_lst_datetime(text);
            if text == "2006.10.2 19:35.2" {
                assert!(result.is_ok());
            } else {
                assert!(result.is_err(), "text {text:?}");
            }
        }
        assert!(parse_lst_datetime("999999999999.1.1 0:0.0").is_err());
        assert!(parse_lst_datetime("-2006.10.2 19:35.2").is_ok());
    }

    #[test]
    fn days_from_civil__epoch_and_leap_years__known_dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2023, 11, 14), 19_675);
        assert_eq!(days_from_civil(2000, 2, 29), 11_016);
    }

    #[test]
    fn provider__metadata_and_open__matches_java() {
        let provider = LstFormatProvider;
        assert_eq!(provider.name(), "lst");
        assert_eq!(provider.extensions(), LST_EXTENSIONS);
        let fixture = create_lst("hello.txt\t1\t2023.11.14\t22:13.20\n", &[("hello.txt", b"x")]);
        let archive = provider
            .open(local_handle(&fixture.temp.path().join("test.lst")), &OpenOptions::new())
            .expect("open");
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(entry.path(), "hello.txt");
        drop(fixture);
    }

    #[test]
    fn registry__builtin_providers__opens_lst_and_wraps_vfs() {
        let registry = ArchiveRegistry::with_builtin_providers();
        assert!(registry.is_archive_filename("listing.LST"));
        let fixture = create_lst("hello.txt\t1\t2023.11.14\t22:13.20\n", &[("hello.txt", b"x")]);
        let list_path = fixture.temp.path().join("test.lst");
        let wrapped =
            registry.wrap_archive(local_handle(&list_path), &OpenOptions::new()).expect("wrap");
        assert!(wrapped.is_archive());
        let children = wrapped.children().expect("children");
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].name(), "hello.txt");
        let mut content = Vec::new();
        children[0].input_stream().expect("stream").read_to_end(&mut content).expect("read");
        assert_eq!(content, b"x");
        drop(fixture);
    }
}
