//! CPIO-архивы (этап 5.4).
//!
//! Порт `CpioFormatProvider` Java-оригинала, который открывал cpio через
//! 7-Zip: читаются новые ASCII-форматы `newc` (`070701`) и `crc` (`070702`),
//! переносимый ASCII `odc` (`070707`) и старый двоичный формат (little/big
//! endian). Для каждой записи возвращаются путь, признак каталога, дата
//! (`mtime` в миллисекундах) и размер; содержимое читается потоково по
//! смещению данных.
//!
//! Отличия от Java-оригинала:
//!
//! - Java-провайдер проверял сигнатуру из 9 байт `070701000` и открывал только
//!   `newc` с inode, начинающимся с `000`; порт распознаёт `newc`, `crc`,
//!   `odc` и двоичный cpio;
//! - как и в Java-обёртке над 7-Zip, права записи не устанавливаются (остаются
//!   умолчания `0644`/`0755`), символические ссылки показываются как обычные
//!   файлы с содержимым-целью (7-Zip отдаёт для них `IS_FOLDER = false`);
//! - имена декодируются как UTF-8 с заменой ошибок;
//! - заголовки индексируются через произвольный доступ (`RandomAccessRead`),
//!   данные при листинге не читаются.

// Ночной lint option_if_let_else предлагает map_or_else-замыкания, которые llvm-cov считает отдельными функциями.
#![allow(clippy::option_if_let_else)]
use std::io::{self, Read};

use mc_io::RandomAccessRead;
use mc_vfs::{FileError, FileHandle};

use crate::archive::{Archive, ArchiveFormatProvider, OpenOptions};
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::iterator::{ArchiveEntryIterator, WrapperArchiveEntryIterator};

/// Расширения cpio-архивов (`CpioFormatProvider.EXTENSIONS`).
pub const CPIO_EXTENSIONS: &[&str] = &[".cpio"];
/// Максимальный размер имени записи cpio (защита от переполнения памяти).
const MAX_CPIO_NAME: u64 = 1024 * 1024;
/// Длина заголовка `newc`/`crc` (ASCII hex).
const NEWC_HEADER_SIZE: u64 = 110;
/// Длина заголовка `odc` (portable ASCII octal).
const ODC_HEADER_SIZE: u64 = 76;
/// Длина двоичного заголовка.
const BIN_HEADER_SIZE: u64 = 26;
/// Магическое число двоичного cpio в восьмеричной записи `070707`.
const BIN_MAGIC: u16 = 0o70_707;
/// Имя завершающей записи cpio (не возвращается как запись).
const TRAILER_NAME: &str = "TRAILER!!!";
/// Биты типа файла в `mode` (POSIX `S_IFMT`).
const MODE_TYPE_MASK: u64 = 0o170_000;
/// Тип каталога в `mode` (POSIX `S_IFDIR`).
const MODE_DIRECTORY: u64 = 0o40_000;

/// Провайдер cpio-формата (`CpioFormatProvider` Java-оригинала).
#[derive(Debug, Default, Clone, Copy)]
pub struct CpioFormatProvider;

impl ArchiveFormatProvider for CpioFormatProvider {
    fn name(&self) -> &'static str {
        "cpio"
    }

    fn extensions(&self) -> &[&str] {
        CPIO_EXTENSIONS
    }

    fn open(
        &self,
        file: FileHandle,
        _options: &OpenOptions,
    ) -> Result<Box<dyn Archive>, ArchiveError> {
        Ok(Box::new(CpioArchive::new(file)))
    }
}

/// Метаданные записи cpio: атрибуты и расположение данных.
#[derive(Debug, Clone)]
struct CpioEntryMeta {
    entry: ArchiveEntry,
    data_offset: u64,
    data_size: u64,
}

/// Открытый cpio-архив (реализация [`Archive`] для чтения).
pub struct CpioArchive {
    file: FileHandle,
}

impl std::fmt::Debug for CpioArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CpioArchive").field("file", &self.file.url()).finish_non_exhaustive()
    }
}

impl CpioArchive {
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

impl Archive for CpioArchive {
    #[allow(clippy::needless_collect)] // Box<dyn ArchiveEntryIterator> требует 'static
    fn entries(&self) -> Result<Box<dyn ArchiveEntryIterator>, ArchiveError> {
        let metas = parse_cpio(&self.file)?;
        let entries: Vec<ArchiveEntry> = metas.into_iter().map(|meta| meta.entry).collect();
        Ok(Box::new(WrapperArchiveEntryIterator::new(entries.into_iter())))
    }

    fn open_entry(&self, entry: &ArchiveEntry) -> Result<Box<dyn Read + Send>, ArchiveError> {
        let metas = parse_cpio(&self.file)?;
        for meta in metas {
            if meta.entry.path() == entry.path() {
                if meta.entry.is_directory() {
                    return Err(io_error(io::ErrorKind::InvalidInput, "cpio entry is a directory"));
                }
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

fn checked_add(left: u64, right: u64, message: &'static str) -> Result<u64, ArchiveError> {
    match left.checked_add(right) {
        Some(value) => Ok(value),
        None => Err(io_error(io::ErrorKind::InvalidData, message)),
    }
}

const fn align_up(value: u64, alignment: u64) -> Option<u64> {
    let remainder = value % alignment;
    if remainder == 0 { Some(value) } else { value.checked_add(alignment - remainder) }
}

fn parse_number(bytes: &[u8], radix: u32, what: &'static str) -> Result<u64, ArchiveError> {
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.trim(),
        Err(_) => return Err(io_error(io::ErrorKind::InvalidData, what)),
    };
    match u64::from_str_radix(text, radix) {
        Ok(value) => Ok(value),
        Err(_) => Err(io_error(io::ErrorKind::InvalidData, what)),
    }
}

fn parse_newc_field(header: &[u8; 110], index: usize) -> Result<u64, ArchiveError> {
    let start = 6 + index * 8;
    parse_number(&header[start..start + 8], 16, "invalid cpio hex field")
}

fn parse_odc_field(header: &[u8; 76], start: usize, len: usize) -> Result<u64, ArchiveError> {
    parse_number(&header[start..start + len], 8, "invalid cpio octal field")
}

fn read_name(
    stream: &mut dyn RandomAccessRead,
    offset: u64,
    namesize: u64,
    length: u64,
) -> Result<(String, u64), ArchiveError> {
    if namesize == 0 || namesize > MAX_CPIO_NAME {
        return Err(io_error(io::ErrorKind::InvalidData, "invalid cpio name size"));
    }
    let end = checked_add(offset, namesize, "cpio name offset overflow")?;
    if end > length {
        return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated cpio name"));
    }
    let Ok(name_len) = usize::try_from(namesize) else {
        return Err(io_error(io::ErrorKind::InvalidData, "cpio name too large"));
    };
    let mut bytes = vec![0_u8; name_len];
    read_at(stream, offset, &mut bytes)?;
    let mut nul = 0_usize;
    while nul < bytes.len() && bytes[nul] != 0 {
        nul += 1;
    }
    let name = String::from_utf8_lossy(&bytes[..nul]).into_owned();
    Ok((name, end))
}

fn make_entry(
    name: String,
    mode: u64,
    mtime: u64,
    filesize: u64,
    data_offset: u64,
) -> Result<CpioEntryMeta, ArchiveError> {
    let date = match i64::try_from(mtime) {
        Ok(value) => match value.checked_mul(1000) {
            Some(ms) => ms,
            None => return Err(io_error(io::ErrorKind::InvalidData, "cpio date out of range")),
        },
        Err(_) => return Err(io_error(io::ErrorKind::InvalidData, "cpio date out of range")),
    };
    let Ok(size) = i64::try_from(filesize) else {
        return Err(io_error(io::ErrorKind::InvalidData, "cpio entry too large"));
    };
    let directory = mode & MODE_TYPE_MASK == MODE_DIRECTORY;
    Ok(CpioEntryMeta {
        entry: ArchiveEntry::new(name, directory, date, size, true),
        data_offset,
        data_size: filesize,
    })
}

fn parse_newc(
    stream: &mut dyn RandomAccessRead,
    offset: u64,
    length: u64,
    magic: [u8; 6],
) -> Result<(Option<CpioEntryMeta>, u64), ArchiveError> {
    let mut header = [0_u8; 110];
    header[..6].copy_from_slice(&magic);
    read_at(stream, offset, &mut header)?;
    let mode = parse_newc_field(&header, 1)?;
    let mtime = parse_newc_field(&header, 5)?;
    let filesize = parse_newc_field(&header, 6)?;
    let namesize = parse_newc_field(&header, 11)?;
    let name_offset = checked_add(offset, NEWC_HEADER_SIZE, "cpio header overflow")?;
    let (name, _name_end) = read_name(stream, name_offset, namesize, length)?;
    if name == TRAILER_NAME {
        return Ok((None, offset));
    }
    let name_block = checked_add(NEWC_HEADER_SIZE, namesize, "cpio name overflow")?;
    let Some(aligned_name_block) = align_up(name_block, 4) else {
        return Err(io_error(io::ErrorKind::InvalidData, "cpio entry overflow"));
    };
    let data_offset = checked_add(offset, aligned_name_block, "cpio data offset overflow")?;
    let Some(padded_size) = align_up(filesize, 4) else {
        return Err(io_error(io::ErrorKind::InvalidData, "cpio entry overflow"));
    };
    let next_offset = checked_add(data_offset, padded_size, "cpio entry overflow")?;
    if data_offset > length || next_offset > length {
        return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated cpio entry"));
    }
    let meta = make_entry(name, mode, mtime, filesize, data_offset)?;
    Ok((Some(meta), next_offset))
}

fn parse_odc(
    stream: &mut dyn RandomAccessRead,
    offset: u64,
    length: u64,
    magic: [u8; 6],
) -> Result<(Option<CpioEntryMeta>, u64), ArchiveError> {
    let mut header = [0_u8; 76];
    header[..6].copy_from_slice(&magic);
    read_at(stream, offset, &mut header)?;
    let mode = parse_odc_field(&header, 18, 6)?;
    let mtime = parse_odc_field(&header, 48, 11)?;
    let namesize = parse_odc_field(&header, 59, 6)?;
    let filesize = parse_odc_field(&header, 65, 11)?;
    let name_offset = checked_add(offset, ODC_HEADER_SIZE, "cpio header overflow")?;
    let (name, data_offset) = read_name(stream, name_offset, namesize, length)?;
    if name == TRAILER_NAME {
        return Ok((None, offset));
    }
    let next_offset = checked_add(data_offset, filesize, "cpio entry overflow")?;
    if next_offset > length {
        return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated cpio entry"));
    }
    let meta = make_entry(name, mode, mtime, filesize, data_offset)?;
    Ok((Some(meta), next_offset))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BinaryOrder {
    Little,
    Big,
}

const fn binary_word(bytes: &[u8; 26], index: usize, order: BinaryOrder) -> u16 {
    let start = index * 2;
    let pair = [bytes[start], bytes[start + 1]];
    match order {
        BinaryOrder::Little => u16::from_le_bytes(pair),
        BinaryOrder::Big => u16::from_be_bytes(pair),
    }
}

fn parse_binary(
    stream: &mut dyn RandomAccessRead,
    offset: u64,
    length: u64,
    order: BinaryOrder,
) -> Result<(Option<CpioEntryMeta>, u64), ArchiveError> {
    let mut header = [0_u8; 26];
    read_at(stream, offset, &mut header)?;
    let mode = u64::from(binary_word(&header, 3, order));
    let mtime = (u64::from(binary_word(&header, 8, order)) << 16)
        | u64::from(binary_word(&header, 9, order));
    let namesize = u64::from(binary_word(&header, 10, order));
    let filesize = (u64::from(binary_word(&header, 11, order)) << 16)
        | u64::from(binary_word(&header, 12, order));
    let name_offset = checked_add(offset, BIN_HEADER_SIZE, "cpio header overflow")?;
    let (name, name_end) = read_name(stream, name_offset, namesize, length)?;
    if name == TRAILER_NAME {
        return Ok((None, offset));
    }
    let data_offset = checked_add(name_end, namesize & 1, "cpio data alignment overflow")?;
    let padded_size = checked_add(filesize, filesize & 1, "cpio entry overflow")?;
    let next_offset = checked_add(data_offset, padded_size, "cpio entry overflow")?;
    if data_offset > length || next_offset > length {
        return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated cpio entry"));
    }
    let meta = make_entry(name, mode, mtime, filesize, data_offset)?;
    Ok((Some(meta), next_offset))
}

/// Разбирает заголовки cpio-архива в список метаданных записей.
fn parse_cpio(file: &FileHandle) -> Result<Vec<CpioEntryMeta>, ArchiveError> {
    let mut stream = open_random_access(file)?;
    let length = stream.get_length()?;
    if length < 6 {
        return Err(io_error(io::ErrorKind::InvalidData, "truncated cpio header"));
    }

    let mut metas = Vec::new();
    let mut offset = 0_u64;
    loop {
        if offset >= length {
            break;
        }
        if length - offset < 6 {
            return Err(io_error(io::ErrorKind::InvalidData, "truncated cpio magic"));
        }
        let mut magic = [0_u8; 6];
        read_at(&mut *stream, offset, &mut magic)?;
        let (meta, next_offset) = match &magic {
            b"070701" | b"070702" => parse_newc(&mut *stream, offset, length, magic)?,
            b"070707" => parse_odc(&mut *stream, offset, length, magic)?,
            _ => {
                let first = u16::from_le_bytes([magic[0], magic[1]]);
                let second = u16::from_be_bytes([magic[0], magic[1]]);
                if first == BIN_MAGIC {
                    parse_binary(&mut *stream, offset, length, BinaryOrder::Little)?
                } else if second == BIN_MAGIC {
                    parse_binary(&mut *stream, offset, length, BinaryOrder::Big)?
                } else {
                    return Err(io_error(io::ErrorKind::InvalidData, "invalid cpio magic"));
                }
            }
        };
        if let Some(meta) = meta {
            metas.push(meta);
        } else {
            break;
        }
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
    use std::fmt::Write;
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    fn local_handle(path: &Path) -> FileHandle {
        let location = path.to_str().expect("utf-8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
    }

    fn write_archive(bytes: &[u8]) -> (TempDir, FileHandle) {
        let temp = TempDir::new("cpio-test").expect("temp");
        let path = temp.path().join("test.cpio");
        fs::write(&path, bytes).expect("write archive");
        let file = local_handle(&path);
        (temp, file)
    }

    fn push_newc(
        out: &mut Vec<u8>,
        magic: [u8; 6],
        name: &str,
        data: &[u8],
        mode: u64,
        mtime: u64,
        ino: u64,
    ) {
        let name_bytes = {
            let mut bytes = name.as_bytes().to_vec();
            bytes.push(0);
            bytes
        };
        let header = newc_header(
            std::str::from_utf8(&magic).expect("magic"),
            ino,
            mode,
            mtime,
            data.len(),
            name_bytes.len(),
        );
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(&name_bytes);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out.extend_from_slice(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }

    fn newc_header(
        magic: &str,
        ino: u64,
        mode: u64,
        mtime: u64,
        filesize: usize,
        namesize: usize,
    ) -> String {
        let header = format!(
            "{magic}{ino:08x}{mode:08x}{uid:08x}{gid:08x}{nlink:08x}{mtime:08x}{filesize:08x}{dev:08x}{devm:08x}{rdev:08x}{rdevm:08x}{namesize:08x}{check:08x}",
            uid = 0,
            gid = 0,
            nlink = 1,
            dev = 0,
            devm = 0,
            rdev = 0,
            rdevm = 0,
            check = 0,
        );
        assert_eq!(header.len(), 110);
        header
    }

    fn newc_archive() -> Vec<u8> {
        let mut out = Vec::new();
        push_newc(
            &mut out,
            *b"070701",
            "./hello.txt",
            b"hello cpio\n",
            0o100_644,
            1_700_000_000,
            1,
        );
        push_newc(&mut out, *b"070701", "./dir/", b"", 0o040_755, 1_700_000_000, 2);
        push_newc(
            &mut out,
            *b"070701",
            "./dir/nested.txt",
            b"nested\n",
            0o100_644,
            1_700_000_100,
            3,
        );
        push_newc(&mut out, *b"070701", "./empty", b"", 0o100_644, 1_700_000_000, 4);
        push_newc(&mut out, *b"070701", "./link", b"hello.txt", 0o120_777, 1_700_000_000, 5);
        push_newc(&mut out, *b"070701", TRAILER_NAME, b"", 0, 0, 0);
        out
    }

    fn push_odc(out: &mut Vec<u8>, name: &str, data: &[u8], mode: u64, mtime: u64) {
        let name_bytes = {
            let mut bytes = name.as_bytes().to_vec();
            bytes.push(0);
            bytes
        };
        let mut header = String::from("070707");
        write!(header, "{:06o}", 0).expect("format");
        write!(header, "{:06o}", 1).expect("format");
        write!(header, "{mode:06o}").expect("format");
        write!(header, "{:06o}", 0).expect("format");
        write!(header, "{:06o}", 0).expect("format");
        write!(header, "{:06o}", 1).expect("format");
        write!(header, "{:06o}", 0).expect("format");
        write!(header, "{mtime:011o}").expect("format");
        write!(header, "{:06o}", name_bytes.len()).expect("format");
        write!(header, "{:011o}", data.len()).expect("format");
        assert_eq!(header.len(), 76);
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(&name_bytes);
        out.extend_from_slice(data);
    }

    fn odc_archive() -> Vec<u8> {
        let mut out = Vec::new();
        push_odc(&mut out, "./a.txt", b"abc", 0o100_644, 1_700_000_000);
        push_odc(&mut out, "./d", b"", 0o040_700, 1_700_000_001);
        push_odc(&mut out, TRAILER_NAME, b"", 0, 0);
        out
    }

    fn push_binary(
        out: &mut Vec<u8>,
        order: BinaryOrder,
        name: &str,
        data: &[u8],
        mode: u64,
        mtime: u64,
    ) {
        let name_bytes = {
            let mut bytes = name.as_bytes().to_vec();
            bytes.push(0);
            bytes
        };
        let words: [u16; 13] = [
            BIN_MAGIC,
            0,
            1,
            u16::try_from(mode).expect("mode"),
            0,
            0,
            1,
            0,
            u16::try_from(mtime >> 16).expect("mtime hi"),
            u16::try_from(mtime & 0xffff).expect("mtime lo"),
            u16::try_from(name_bytes.len()).expect("name len"),
            u16::try_from(data.len() >> 16).expect("size hi"),
            u16::try_from(data.len() & 0xffff).expect("size lo"),
        ];
        for word in words {
            let bytes = match order {
                BinaryOrder::Little => word.to_le_bytes(),
                BinaryOrder::Big => word.to_be_bytes(),
            };
            out.extend_from_slice(&bytes);
        }
        out.extend_from_slice(&name_bytes);
        if name_bytes.len() % 2 == 1 {
            out.push(0);
        }
        out.extend_from_slice(data);
        if data.len() % 2 == 1 {
            out.push(0);
        }
    }

    fn binary_archive(order: BinaryOrder) -> Vec<u8> {
        let mut out = Vec::new();
        push_binary(&mut out, order, "./bin.txt", b"binary", 0o100_644, 1_700_000_000);
        push_binary(&mut out, order, TRAILER_NAME, b"", 0, 0);
        out
    }

    fn collect_entries(archive: &CpioArchive) -> Vec<ArchiveEntry> {
        let mut iterator = archive.entries().expect("entries");
        let mut entries = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            entries.push(entry);
        }
        iterator.close().expect("close");
        entries
    }

    fn read_entry(archive: &CpioArchive, entry: &ArchiveEntry) -> Vec<u8> {
        let mut content = Vec::new();
        archive.open_entry(entry).expect("stream").read_to_end(&mut content).expect("read");
        content
    }

    #[test]
    fn cpio_archive__newc_members__lists_and_reads() {
        let (temp, file) = write_archive(&newc_archive());
        let archive = CpioArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 5);
        let paths: Vec<&str> = entries.iter().map(ArchiveEntry::path).collect();
        assert_eq!(paths, vec!["./hello.txt", "./dir/", "./dir/nested.txt", "./empty", "./link"]);
        assert_eq!(entries[0].date(), 1_700_000_000_000);
        assert_eq!(entries[0].size(), 11);
        assert_eq!(entries[0].permissions().int_value(), 0o644);
        assert!(entries[1].is_directory());
        assert_eq!(entries[1].permissions().int_value(), 0o755);
        assert_eq!(entries[2].date(), 1_700_000_100_000);
        assert_eq!(entries[3].size(), 0);
        assert!(!entries[4].is_symlink());
        assert_eq!(read_entry(&archive, &entries[0]), b"hello cpio\n");
        assert_eq!(read_entry(&archive, &entries[2]), b"nested\n");
        assert_eq!(read_entry(&archive, &entries[3]), b"");
        assert_eq!(read_entry(&archive, &entries[4]), b"hello.txt");
        assert_eq!(archive.file().name(), "test.cpio");
        drop(temp);
    }

    #[test]
    fn cpio_archive__crc_variant__read_like_newc() {
        let mut bytes = newc_archive();
        bytes[..6].copy_from_slice(b"070702");
        let (temp, file) = write_archive(&bytes);
        let archive = CpioArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 5);
        assert_eq!(read_entry(&archive, &entries[0]), b"hello cpio\n");
        drop(temp);
    }

    #[test]
    fn cpio_archive__odc_variant__lists_and_reads() {
        let (temp, file) = write_archive(&odc_archive());
        let archive = CpioArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path(), "./a.txt");
        assert_eq!(entries[0].date(), 1_700_000_000_000);
        assert_eq!(entries[0].size(), 3);
        assert!(entries[1].is_directory());
        assert_eq!(read_entry(&archive, &entries[0]), b"abc");
        drop(temp);
    }

    #[test]
    fn cpio_archive__binary_variants__lists_and_reads() {
        for order in [BinaryOrder::Little, BinaryOrder::Big] {
            let (temp, file) = write_archive(&binary_archive(order));
            let archive = CpioArchive::new(file);
            let entries = collect_entries(&archive);
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].path(), "./bin.txt");
            assert_eq!(entries[0].date(), 1_700_000_000_000);
            assert_eq!(entries[0].size(), 6);
            assert_eq!(read_entry(&archive, &entries[0]), b"binary");
            drop(temp);
        }
    }

    #[test]
    fn cpio_archive__open_entry__directory_missing_and_debug() {
        let (temp, file) = write_archive(&newc_archive());
        let archive = CpioArchive::new(file);
        let entries = collect_entries(&archive);
        assert!(archive.open_entry(&entries[1]).is_err());
        let error = archive
            .open_entry(&ArchiveEntry::new("missing", false, 0, 0, true))
            .err()
            .expect("missing");
        assert!(matches!(error, ArchiveError::EntryNotFound(path) if path == "missing"));
        assert!(format!("{archive:?}").contains("CpioArchive"));
        assert!(!archive.is_writable());
        assert_eq!(archive.empty_archive_bytes(), None);
        drop(temp);
    }

    #[test]
    fn cpio_archive__trailer_stops_before_garbage() {
        let mut bytes = newc_archive();
        bytes.extend_from_slice(b"garbage");
        let (temp, file) = write_archive(&bytes);
        let entries = collect_entries(&CpioArchive::new(file));
        assert_eq!(entries.len(), 5);
        drop(temp);
    }

    #[test]
    fn cpio_archive__empty_and_bad_magic__errors() {
        let (temp, file) = write_archive(b"");
        assert!(CpioArchive::new(file).entries().is_err());
        drop(temp);
        let (temp, file) = write_archive(b"070701");
        assert!(CpioArchive::new(file).entries().is_err());
        drop(temp);
        let (temp, file) = write_archive(b"nonexistent-cpio");
        assert!(CpioArchive::new(file).entries().is_err());
        drop(temp);
        // Хвост короче 6 байт после валидной записи.
        let mut bytes = newc_archive();
        let trailer = bytes.len() - 124;
        bytes.truncate(trailer);
        bytes.extend_from_slice(b"0707");
        let (temp, file) = write_archive(&bytes);
        assert!(CpioArchive::new(file).entries().is_err());
        drop(temp);
    }

    #[test]
    fn cpio_archive__truncated_headers_names_and_data__errors() {
        let base = newc_archive();
        for cut in [1_usize, 7, 60, 111, 118, 123] {
            if cut >= base.len() {
                continue;
            }
            let (temp, file) = write_archive(&base[..cut]);
            assert!(CpioArchive::new(file).entries().is_err(), "cut {cut}");
            drop(temp);
        }
        // Неверные hex-поля.
        let mut bad = base.clone();
        bad[14..22].copy_from_slice(b"zzzzzzzz");
        let (temp, file) = write_archive(&bad);
        assert!(CpioArchive::new(file).entries().is_err());
        drop(temp);
        // Слишком большой namesize.
        let mut bad = base.clone();
        bad[94..102].copy_from_slice(b"ffffffff");
        let (temp, file) = write_archive(&bad);
        assert!(CpioArchive::new(file).entries().is_err());
        drop(temp);
        // Нулевой namesize.
        let mut bad = base;
        bad[94..102].copy_from_slice(b"00000000");
        let (temp, file) = write_archive(&bad);
        assert!(CpioArchive::new(file).entries().is_err());
        drop(temp);

        // Odc: обрезанное имя и неверное octal-поле.
        let odc = odc_archive();
        let (temp, file) = write_archive(&odc[..40]);
        assert!(CpioArchive::new(file).entries().is_err());
        drop(temp);
        let mut bad = odc;
        bad[18..24].copy_from_slice(b"999999");
        let (temp, file) = write_archive(&bad);
        assert!(CpioArchive::new(file).entries().is_err());
        drop(temp);

        // Binary: обрезанные данные и неверные слова.
        let bin = binary_archive(BinaryOrder::Little);
        let (temp, file) = write_archive(&bin[..10]);
        assert!(CpioArchive::new(file).entries().is_err());
        drop(temp);
        let truncated_len = bin.len() - 2;
        let mut bad = bin;
        bad.truncate(truncated_len);
        let (temp, file) = write_archive(&bad);
        assert!(CpioArchive::new(file).entries().is_err());
        drop(temp);
    }

    #[test]
    fn cpio_archive__newc_padding_and_odd_sizes__roundtrip() {
        let mut out = Vec::new();
        push_newc(&mut out, *b"070701", "one", b"x", 0o100_644, 1, 1);
        push_newc(&mut out, *b"070701", "two", b"12345", 0o100_644, 2, 2);
        push_newc(&mut out, *b"070701", TRAILER_NAME, b"", 0, 0, 0);
        let (temp, file) = write_archive(&out);
        let archive = CpioArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 2);
        assert_eq!(read_entry(&archive, &entries[0]), b"x");
        assert_eq!(read_entry(&archive, &entries[1]), b"12345");
        drop(temp);
    }

    #[test]
    fn cpio_archive__invalid_utf8_name__decoded_lossy() {
        let mut out = Vec::new();
        let name = vec![0xff, b'a', b'b', 0];
        let header = newc_header("070701", 1, 0o100_644, 1, 0, name.len());
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(&name);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        let trailer_header = newc_header("070701", 0, 0, 0, 0, TRAILER_NAME.len() + 1);
        out.extend_from_slice(trailer_header.as_bytes());
        out.extend_from_slice(TRAILER_NAME.as_bytes());
        out.push(0);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        let (temp, file) = write_archive(&out);
        let entries = collect_entries(&CpioArchive::new(file));
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path(), "\u{fffd}ab");
        drop(temp);
    }

    #[test]
    fn align_up__values__rounds_to_alignment() {
        assert_eq!(align_up(0, 4), Some(0));
        assert_eq!(align_up(1, 4), Some(4));
        assert_eq!(align_up(4, 4), Some(4));
        assert_eq!(align_up(5, 2), Some(6));
        assert_eq!(align_up(u64::MAX, 4), None);
    }

    #[test]
    fn parse_number__radices_and_errors__match() {
        assert_eq!(parse_number(b"00ff", 16, "bad").expect("hex"), 255);
        assert_eq!(parse_number(b" 777 ", 8, "bad").expect("octal"), 511);
        assert!(parse_number(b"", 8, "bad").is_err());
        assert!(parse_number(b"\xff", 8, "bad").is_err());
        assert!(parse_number(b"9", 8, "bad").is_err());
    }

    #[test]
    fn make_entry__overflow_and_directories__handled() {
        assert!(make_entry("x".to_owned(), 0, u64::MAX, 0, 0).is_err());
        assert!(make_entry("x".to_owned(), 0, 0, u64::MAX, 0).is_err());
        let meta = make_entry("d".to_owned(), 0o040_000, 1, 2, 3).expect("entry");
        assert!(meta.entry.is_directory());
        assert_eq!(meta.data_offset, 3);
        assert_eq!(meta.data_size, 2);
        let meta = make_entry("f".to_owned(), 0o100_000, 1, 2, 3).expect("entry");
        assert!(!meta.entry.is_directory());
    }

    #[test]
    fn binary_word__both_orders__read_word() {
        let mut header = [0_u8; 26];
        header[0] = 0x12;
        header[1] = 0x34;
        assert_eq!(binary_word(&header, 0, BinaryOrder::Little), 0x3412);
        assert_eq!(binary_word(&header, 0, BinaryOrder::Big), 0x1234);
    }

    #[test]
    fn provider__metadata_and_open__matches_java() {
        let provider = CpioFormatProvider;
        assert_eq!(provider.name(), "cpio");
        assert_eq!(provider.extensions(), CPIO_EXTENSIONS);
        let (temp, file) = write_archive(&newc_archive());
        let archive = provider.open(file, &OpenOptions::new()).expect("open");
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(entry.path(), "./hello.txt");
        drop(temp);
    }

    #[test]
    fn registry__builtin_providers__opens_cpio_and_wraps_vfs() {
        let registry = ArchiveRegistry::with_builtin_providers();
        assert!(registry.is_archive_filename("test.cpio"));
        let (temp, file) = write_archive(&newc_archive());
        let wrapped = registry.wrap_archive(file, &OpenOptions::new()).expect("wrap");
        assert!(wrapped.is_archive());
        let children = wrapped.children().expect("children");
        assert_eq!(children.len(), 1);
        assert!(children[0].path().ends_with("/./"));
        let nested = children[0].children().expect("nested");
        assert_eq!(nested.len(), 4);
        drop(temp);
    }

    #[test]
    fn open_input_at__offset_and_missing__handled() {
        let (temp, file) = write_archive(b"0123456789");
        let mut stream = open_input_at(&file, 3).expect("open");
        let mut content = Vec::new();
        stream.read_to_end(&mut content).expect("read");
        assert_eq!(content, b"3456789");
        let missing = temp.path().join("missing.cpio");
        let missing_handle = local_handle(&missing);
        let error = open_input_at(&missing_handle, 0).err().expect("missing");
        assert!(matches!(error, ArchiveError::Io(_)));
        let random_error = open_random_access(&local_handle(&missing)).err().expect("missing");
        assert!(matches!(random_error, ArchiveError::Io(_)));
        drop(temp);
    }
}
