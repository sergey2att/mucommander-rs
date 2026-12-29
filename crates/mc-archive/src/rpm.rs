//! RPM-архивы (этап 5.4).
//!
//! Порт `RpmFormatProvider` Java-оригинала. В оригинале RPM открывается через
//! 7-Zip (`ArchiveFormat.RPM`), и `IsoArchive`-подобной обёртке доступна одна
//! запись — сжатый payload пакета (`<name>-<version>-<release>.<arch>.<format>.<compressor>`),
//! содержимое которой отдаётся как есть (без распаковки вложенного cpio).
//! Порт повторяет это поведение: разбираются 96-байтовый lead, заголовок
//! подписи, основной заголовок (индекс тегов и хранилище данных), после чего
//! возвращается единственная запись payload с датой `-1` и размером от конца
//! заголовка до конца файла.
//!
//! Имя записи строится как в 7-Zip:
//!
//! - `name-version-release` из тегов `RPMTAG_NAME` (1000), `RPMTAG_VERSION`
//!   (1001), `RPMTAG_RELEASE` (1002); если имени в заголовке нет, берётся имя
//!   из lead;
//! - архитектура из `RPMTAG_ARCH` (1022) или по коду архитектуры lead;
//! - формат payload из `RPMTAG_PAYLOADFORMAT` (1124, по умолчанию `cpio`);
//! - компрессор из `RPMTAG_PAYLOADCOMPRESSOR` (1125, по умолчанию `lzma`),
//!   с расширениями `gzip` → `gz`, `bzip2` → `bz2`, остальные — как есть.
//!
//! Отличия от Java-оригинала:
//!
//! - заголовок подписи выравнивается до 8 байт, основной заголовок — нет (как
//!   в 7-Zip); проверяются сигнатура и границы всех полей;
//! - заголовок разбирается полностью в память только для индексных записей и
//!   строковых тегов (с ограничением размера), payload читается потоково по
//!   смещению.

// Ночной lint option_if_let_else предлагает map_or_else-замыкания, которые llvm-cov считает отдельными функциями.
#![allow(clippy::option_if_let_else)]
use std::io::{self, Read};

use mc_io::RandomAccessRead;
use mc_vfs::{FileError, FileHandle};

use crate::archive::{Archive, ArchiveFormatProvider, OpenOptions};
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::iterator::{ArchiveEntryIterator, SingleArchiveEntryIterator};

/// Расширения RPM-пакетов (`RpmFormatProvider.EXTENSIONS`).
pub const RPM_EXTENSIONS: &[&str] = &[".rpm"];
/// Размер lead-структуры RPM.
const RPM_LEAD_SIZE: u64 = 96;
/// Сигнатура RPM lead (`RpmFormatProvider.SIGNATURE` — magic + major 3).
const RPM_SIGNATURE: [u8; 5] = [0xED, 0xAB, 0xEE, 0xDB, 0x03];
/// Магия заголовка RPM (8 байт).
const RPM_HEADER_MAGIC: [u8; 8] = [0x8E, 0xAD, 0xE8, 0x01, 0x00, 0x00, 0x00, 0x00];
/// Максимальное число индексных записей заголовка.
const MAX_HEADER_INDEX: u64 = 1_000_000;
/// Максимальный размер хранилища данных заголовка.
const MAX_HEADER_STORE: u64 = 64 * 1024 * 1024;
/// `RPMTAG_NAME`.
const TAG_NAME: u32 = 1000;
/// `RPMTAG_VERSION`.
const TAG_VERSION: u32 = 1001;
/// `RPMTAG_RELEASE`.
const TAG_RELEASE: u32 = 1002;
/// `RPMTAG_ARCH`.
const TAG_ARCH: u32 = 1022;
/// `RPMTAG_PAYLOADFORMAT`.
const TAG_PAYLOAD_FORMAT: u32 = 1124;
/// `RPMTAG_PAYLOADCOMPRESSOR`.
const TAG_PAYLOAD_COMPRESSOR: u32 = 1125;
/// Тип `STRING` в индексной записи заголовка.
const TYPE_STRING: u32 = 6;

/// Провайдер RPM-формата (`RpmFormatProvider` Java-оригинала).
#[derive(Debug, Default, Clone, Copy)]
pub struct RpmFormatProvider;

impl ArchiveFormatProvider for RpmFormatProvider {
    fn name(&self) -> &'static str {
        "rpm"
    }

    fn extensions(&self) -> &[&str] {
        RPM_EXTENSIONS
    }

    fn open(
        &self,
        file: FileHandle,
        _options: &OpenOptions,
    ) -> Result<Box<dyn Archive>, ArchiveError> {
        Ok(Box::new(RpmArchive::new(file)))
    }
}

/// Индексная запись заголовка RPM.
#[derive(Debug, Clone, Copy)]
struct RpmIndexEntry {
    tag: u32,
    typ: u32,
    offset: u32,
}

/// Разобранный заголовок RPM (индекс + хранилище данных).
#[derive(Debug)]
struct RpmHeader {
    entries: Vec<RpmIndexEntry>,
    store: Vec<u8>,
    end: u64,
}

/// Метаданные RPM: единственная запись payload и её смещение.
#[derive(Debug, Clone)]
struct RpmMetadata {
    entry: ArchiveEntry,
    payload_offset: u64,
    payload_size: u64,
}

/// Открытый RPM-архив (реализация [`Archive`] для чтения).
pub struct RpmArchive {
    file: FileHandle,
}

impl std::fmt::Debug for RpmArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RpmArchive").field("file", &self.file.url()).finish_non_exhaustive()
    }
}

impl RpmArchive {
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

impl Archive for RpmArchive {
    fn entries(&self) -> Result<Box<dyn ArchiveEntryIterator>, ArchiveError> {
        let meta = parse_rpm(&self.file)?;
        Ok(Box::new(SingleArchiveEntryIterator::new(Some(meta.entry))))
    }

    fn open_entry(&self, entry: &ArchiveEntry) -> Result<Box<dyn Read + Send>, ArchiveError> {
        let meta = parse_rpm(&self.file)?;
        if meta.entry.path() != entry.path() {
            return Err(ArchiveError::EntryNotFound(entry.path().to_owned()));
        }
        let stream = open_input_at(&self.file, meta.payload_offset)?;
        Ok(Box::new(stream.take(meta.payload_size)))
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

const fn align_up(value: u64, alignment: u64) -> Option<u64> {
    let remainder = value % alignment;
    if remainder == 0 { Some(value) } else { value.checked_add(alignment - remainder) }
}

fn read_header(
    stream: &mut dyn RandomAccessRead,
    offset: u64,
    length: u64,
) -> Result<RpmHeader, ArchiveError> {
    if offset > length || length - offset < 16 {
        return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated rpm header"));
    }
    let mut fixed = [0_u8; 16];
    read_at(stream, offset, &mut fixed)?;
    if fixed[..8] != RPM_HEADER_MAGIC {
        return Err(io_error(io::ErrorKind::InvalidData, "invalid rpm header magic"));
    }
    let nindex = u64::from(u32::from_be_bytes([fixed[8], fixed[9], fixed[10], fixed[11]]));
    let hsize = u64::from(u32::from_be_bytes([fixed[12], fixed[13], fixed[14], fixed[15]]));
    if nindex > MAX_HEADER_INDEX || hsize > MAX_HEADER_STORE {
        return Err(io_error(io::ErrorKind::InvalidData, "rpm header too large"));
    }
    let index_offset = offset + 16;
    let index_bytes = nindex * 16;
    let store_offset = match index_offset.checked_add(index_bytes) {
        Some(value) if value <= length => value,
        _ => return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated rpm header index")),
    };
    let end = match store_offset.checked_add(hsize) {
        Some(value) if value <= length => value,
        _ => return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated rpm header data")),
    };
    let Ok(index_len) = usize::try_from(index_bytes) else {
        return Err(io_error(io::ErrorKind::InvalidData, "rpm header index too large"));
    };
    let Ok(store_len) = usize::try_from(hsize) else {
        return Err(io_error(io::ErrorKind::InvalidData, "rpm header data too large"));
    };
    let mut raw_index = vec![0_u8; index_len];
    if index_len != 0 {
        read_at(stream, index_offset, &mut raw_index)?;
    }
    let mut entries = Vec::with_capacity(usize::try_from(nindex).unwrap_or(0));
    for chunk in raw_index.as_chunks::<16>().0 {
        entries.push(RpmIndexEntry {
            tag: u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]),
            typ: u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]),
            offset: u32::from_be_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]),
        });
    }
    let mut store = vec![0_u8; store_len];
    if store_len != 0 {
        read_at(stream, store_offset, &mut store)?;
    }
    Ok(RpmHeader { entries, store, end })
}

fn tag_string(header: &RpmHeader, tag: u32) -> Option<String> {
    for entry in &header.entries {
        if entry.tag == tag {
            if entry.typ != TYPE_STRING {
                return None;
            }
            let Ok(start) = usize::try_from(entry.offset) else {
                return None;
            };
            if start >= header.store.len() {
                return None;
            }
            let rest = &header.store[start..];
            let mut end = 0_usize;
            while end < rest.len() && rest[end] != 0 {
                end += 1;
            }
            return Some(String::from_utf8_lossy(&rest[..end]).into_owned());
        }
    }
    None
}

fn lead_name(bytes: &[u8]) -> String {
    let mut end = 0_usize;
    while end < bytes.len() && bytes[end] != 0 {
        end += 1;
    }
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn arch_from_lead(code: u16) -> String {
    let name = match code {
        0 => "noarch",
        1 => "i386",
        2 => "alpha",
        3 => "sparc",
        4 => "mips",
        5 => "ppc",
        6 => "m68k",
        7 => "sgi",
        8 => "rs6000",
        9 => "ia64",
        10 => "sparc64",
        11 => "mipsel",
        12 => "arm",
        13 => "m68kmint",
        14 => "s390",
        15 => "s390x",
        16 => "ppc64",
        17 => "sh",
        18 => "xtensa",
        19 => "aarch64",
        other => return other.to_string(),
    };
    name.to_owned()
}

fn compressor_extension(raw: &str) -> &str {
    match raw {
        "gzip" => "gz",
        "bzip2" => "bz2",
        other => other,
    }
}

fn rpm_entry_path(header: &RpmHeader, lead: &[u8; 96]) -> String {
    let base = match tag_string(header, TAG_NAME) {
        Some(name) if !name.is_empty() => {
            let mut base = name;
            if let Some(version) = tag_string(header, TAG_VERSION) {
                base.push('-');
                base.push_str(&version);
            }
            if let Some(release) = tag_string(header, TAG_RELEASE) {
                base.push('-');
                base.push_str(&release);
            }
            base
        }
        _ => lead_name(&lead[10..76]),
    };
    let arch = match tag_string(header, TAG_ARCH) {
        Some(value) if !value.is_empty() => value,
        _ => arch_from_lead(u16::from_be_bytes([lead[8], lead[9]])),
    };
    let format = match tag_string(header, TAG_PAYLOAD_FORMAT) {
        Some(value) if !value.is_empty() => value,
        _ => "cpio".to_owned(),
    };
    let compressor_raw = match tag_string(header, TAG_PAYLOAD_COMPRESSOR) {
        Some(value) if !value.is_empty() => value,
        _ => "lzma".to_owned(),
    };
    let compressor = compressor_extension(&compressor_raw);
    format!("{base}.{arch}.{format}.{compressor}")
}

fn parse_rpm(file: &FileHandle) -> Result<RpmMetadata, ArchiveError> {
    let mut stream = open_random_access(file)?;
    let length = stream.get_length()?;
    if length < RPM_LEAD_SIZE {
        return Err(io_error(io::ErrorKind::InvalidData, "truncated rpm lead"));
    }
    let mut lead_bytes = [0_u8; 96];
    read_at(&mut *stream, 0, &mut lead_bytes)?;
    if lead_bytes[..5] != RPM_SIGNATURE {
        return Err(io_error(io::ErrorKind::InvalidData, "invalid rpm signature"));
    }
    let signature = read_header(&mut *stream, RPM_LEAD_SIZE, length)?;
    let aligned_signature_end = match align_up(signature.end, 8) {
        Some(value) if value <= length => value,
        _ => return Err(io_error(io::ErrorKind::UnexpectedEof, "truncated rpm signature header")),
    };
    let main = read_header(&mut *stream, aligned_signature_end, length)?;
    let payload_offset = main.end;
    let payload_size = length - payload_offset;
    let Ok(size) = i64::try_from(payload_size) else {
        return Err(io_error(io::ErrorKind::InvalidData, "rpm payload too large"));
    };
    let path = rpm_entry_path(&main, &lead_bytes);
    Ok(RpmMetadata {
        entry: ArchiveEntry::new(path, false, -1, size, true),
        payload_offset,
        payload_size,
    })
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

    fn write_file(name: &str, bytes: &[u8]) -> (TempDir, FileHandle) {
        let temp = TempDir::new("rpm-test").expect("temp");
        let path = temp.path().join(name);
        fs::write(&path, bytes).expect("write archive");
        let file = local_handle(&path);
        (temp, file)
    }

    fn lead_bytes(name: &str, arch: u16) -> [u8; 96] {
        let mut lead = [0_u8; 96];
        lead[..4].copy_from_slice(&[0xED, 0xAB, 0xEE, 0xDB]);
        lead[4] = 3;
        lead[8..10].copy_from_slice(&arch.to_be_bytes());
        let name_bytes = name.as_bytes();
        let len = name_bytes.len().min(65);
        lead[10..10 + len].copy_from_slice(&name_bytes[..len]);
        lead
    }

    fn header_from_entries(entries: &[(u32, u32, Vec<u8>)], pad_store: bool) -> Vec<u8> {
        let mut sorted: Vec<(u32, u32, Vec<u8>)> = entries.to_vec();
        sorted.sort_by_key(|entry| entry.0);
        let mut store = Vec::new();
        let mut index = Vec::with_capacity(sorted.len());
        for (tag, typ, data) in &sorted {
            index.push((*tag, *typ, u32::try_from(store.len()).expect("offset"), 1_u32));
            store.extend_from_slice(data);
        }
        if pad_store {
            while store.len() % 8 != 0 {
                store.push(0);
            }
        }
        let mut out = Vec::new();
        out.extend_from_slice(&RPM_HEADER_MAGIC);
        out.extend_from_slice(&u32::try_from(index.len()).expect("index length").to_be_bytes());
        out.extend_from_slice(&u32::try_from(store.len()).expect("store length").to_be_bytes());
        for (tag, typ, offset, count) in index {
            out.extend_from_slice(&tag.to_be_bytes());
            out.extend_from_slice(&typ.to_be_bytes());
            out.extend_from_slice(&offset.to_be_bytes());
            out.extend_from_slice(&count.to_be_bytes());
        }
        out.extend_from_slice(&store);
        out
    }

    fn string_tag(tag: u32, value: &str) -> (u32, u32, Vec<u8>) {
        let mut data = value.as_bytes().to_vec();
        data.push(0);
        (tag, TYPE_STRING, data)
    }

    fn build_rpm(
        lead_name: &str,
        lead_arch: u16,
        tags: &[(u32, u32, Vec<u8>)],
        payload: &[u8],
    ) -> Vec<u8> {
        let mut out = lead_bytes(lead_name, lead_arch).to_vec();
        out.extend_from_slice(&header_from_entries(&[], true));
        out.extend_from_slice(&header_from_entries(tags, true));
        out.extend_from_slice(payload);
        out
    }

    fn default_tags() -> Vec<(u32, u32, Vec<u8>)> {
        vec![
            string_tag(TAG_NAME, "fixture-pkg"),
            string_tag(TAG_VERSION, "1.0"),
            string_tag(TAG_RELEASE, "1"),
            string_tag(TAG_ARCH, "x86_64"),
            string_tag(TAG_PAYLOAD_FORMAT, "cpio"),
            string_tag(TAG_PAYLOAD_COMPRESSOR, "gzip"),
        ]
    }

    fn collect_entries(archive: &RpmArchive) -> Vec<ArchiveEntry> {
        let mut iterator = archive.entries().expect("entries");
        let mut entries = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            entries.push(entry);
        }
        iterator.close().expect("close");
        entries
    }

    #[test]
    fn rpm_archive__basic_package__single_payload_entry() {
        let payload = b"payload-bytes";
        let bytes = build_rpm("lead-1.0-1", 1, &default_tags(), payload);
        let (temp, file) = write_file("sample.rpm", &bytes);
        let archive = RpmArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path(), "fixture-pkg-1.0-1.x86_64.cpio.gz");
        assert_eq!(entries[0].name(), "fixture-pkg-1.0-1.x86_64.cpio.gz");
        assert!(!entries[0].is_directory());
        assert_eq!(entries[0].date(), -1);
        assert_eq!(entries[0].size(), 13);
        assert_eq!(entries[0].permissions().int_value(), 0o644);
        let mut content = Vec::new();
        archive.open_entry(&entries[0]).expect("stream").read_to_end(&mut content).expect("read");
        assert_eq!(content, payload);
        assert_eq!(archive.file().name(), "sample.rpm");
        drop(temp);
    }

    #[test]
    fn rpm_archive__header_tags_override_lead_and_fallbacks() {
        type TagSet = Vec<(u32, u32, Vec<u8>)>;
        let cases: Vec<(TagSet, u16, &str)> = vec![
            (vec![], 1, "lead-name.i386.cpio.lzma"),
            (vec![string_tag(TAG_NAME, "onlyname")], 1, "onlyname.i386.cpio.lzma"),
            (
                vec![string_tag(TAG_NAME, "nm"), string_tag(TAG_VERSION, "v")],
                1,
                "nm-v.i386.cpio.lzma",
            ),
            (vec![string_tag(TAG_VERSION, "ver")], 12, "lead-name.arm.cpio.lzma"),
            (vec![string_tag(TAG_ARCH, "aarch")], 0, "lead-name.aarch.cpio.lzma"),
            (
                vec![
                    string_tag(TAG_PAYLOAD_FORMAT, "drpm"),
                    string_tag(TAG_PAYLOAD_COMPRESSOR, "zstd"),
                ],
                19,
                "lead-name.aarch64.drpm.zstd",
            ),
            (
                vec![
                    string_tag(TAG_PAYLOAD_FORMAT, ""),
                    string_tag(TAG_PAYLOAD_COMPRESSOR, "bzip2"),
                ],
                2,
                "lead-name.alpha.cpio.bz2",
            ),
            (vec![string_tag(TAG_PAYLOAD_COMPRESSOR, "")], 3, "lead-name.sparc.cpio.lzma"),
            (vec![string_tag(TAG_PAYLOAD_COMPRESSOR, "custom")], 4, "lead-name.mips.cpio.custom"),
        ];
        for (tags, arch, expected) in cases {
            let bytes = build_rpm("lead-name", arch, &tags, b"x");
            let (temp, file) = write_file("case.rpm", &bytes);
            let entries = collect_entries(&RpmArchive::new(file));
            assert_eq!(entries[0].path(), expected, "arch {arch} tags {tags:?}");
            drop(temp);
        }
    }

    #[test]
    fn rpm_archive__roundtrip_payload_unicode_and_lead_name_edges() {
        let payload = b"abc\0def";
        let bytes = build_rpm("имя-пакета-1", 5, &[], payload);
        let (temp, file) = write_file("unicode.rpm", &bytes);
        let archive = RpmArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries[0].path(), "имя-пакета-1.ppc.cpio.lzma");
        assert_eq!(entries[0].size(), 7);
        let mut content = Vec::new();
        archive.open_entry(&entries[0]).expect("stream").read_to_end(&mut content).expect("read");
        assert_eq!(content, payload);
        drop(temp);

        let mut lead = lead_bytes("", 1);
        lead[10..12].copy_from_slice(&[0xff, b'x']);
        let mut bytes = lead.to_vec();
        bytes.extend_from_slice(&header_from_entries(&[], true));
        bytes.extend_from_slice(&header_from_entries(&[], true));
        let (temp, file) = write_file("lead.rpm", &bytes);
        let entries = collect_entries(&RpmArchive::new(file));
        assert_eq!(entries[0].path(), "\u{fffd}x.i386.cpio.lzma");
        drop(temp);
    }

    #[test]
    fn rpm_archive__signature_header_alignment__accepts_padded_and_rejects_unpadded() {
        let payload = b"PAYLOAD";
        let mut sig_header = header_from_entries(&[(100, 4, vec![1])], false);
        assert_eq!(sig_header.len() % 8, 1);
        // Без выравнивания подписи: 7-Zip/Java не открывает.
        let mut unpadded = lead_bytes("x", 1).to_vec();
        unpadded.extend_from_slice(&sig_header);
        unpadded.extend_from_slice(&header_from_entries(&[], true));
        unpadded.extend_from_slice(payload);
        let (temp, file) = write_file("unpadded.rpm", &unpadded);
        assert!(RpmArchive::new(file).entries().is_err());
        drop(temp);

        while sig_header.len() % 8 != 0 {
            sig_header.push(0);
        }
        let mut padded = lead_bytes("x", 1).to_vec();
        padded.extend_from_slice(&sig_header);
        padded.extend_from_slice(&header_from_entries(&[], true));
        padded.extend_from_slice(payload);
        let (temp, file) = write_file("padded.rpm", &padded);
        let archive = RpmArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries[0].size(), i64::try_from(payload.len()).expect("len"));
        drop(temp);
    }

    #[test]
    fn rpm_archive__open_entry__missing_and_debug() {
        let bytes = build_rpm("x", 1, &default_tags(), b"x");
        let (temp, file) = write_file("sample.rpm", &bytes);
        let archive = RpmArchive::new(file);
        let error = archive
            .open_entry(&ArchiveEntry::new("other", false, 0, 0, true))
            .err()
            .expect("missing");
        assert!(matches!(error, ArchiveError::EntryNotFound(path) if path == "other"));
        assert!(format!("{archive:?}").contains("RpmArchive"));
        assert!(!archive.is_writable());
        assert_eq!(archive.empty_archive_bytes(), None);
        drop(temp);
    }

    #[test]
    fn rpm_archive__empty_payload__allowed() {
        let bytes = build_rpm("x", 1, &default_tags(), b"");
        let (temp, file) = write_file("empty.rpm", &bytes);
        let archive = RpmArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries[0].size(), 0);
        let mut content = Vec::new();
        archive.open_entry(&entries[0]).expect("stream").read_to_end(&mut content).expect("read");
        assert_eq!(content, [] as [u8; 0]);
        drop(temp);
    }

    #[test]
    fn rpm_archive__malformed_inputs__return_errors() {
        let (temp, file) = write_file("short.rpm", b"short");
        assert!(RpmArchive::new(file).entries().is_err());
        drop(temp);

        let mut bytes = lead_bytes("x", 1).to_vec();
        bytes[0] = 0;
        let (temp, file) = write_file("magic.rpm", &bytes);
        assert!(RpmArchive::new(file).entries().is_err());
        drop(temp);

        let mut bytes = lead_bytes("x", 1).to_vec();
        bytes[4] = 4;
        let (temp, file) = write_file("major.rpm", &bytes);
        assert!(RpmArchive::new(file).entries().is_err());
        drop(temp);

        // Мало места под заголовок подписи.
        let mut bytes = lead_bytes("x", 1).to_vec();
        bytes.extend_from_slice(&[0_u8; 8]);
        let (temp, file) = write_file("nosig.rpm", &bytes);
        assert!(RpmArchive::new(file).entries().is_err());
        drop(temp);

        // Неверная магия заголовка подписи.
        let mut bytes = lead_bytes("x", 1).to_vec();
        bytes.extend_from_slice(&[0_u8; 16]);
        let (temp, file) = write_file("badheader.rpm", &bytes);
        assert!(RpmArchive::new(file).entries().is_err());
        drop(temp);

        // Слишком большой индекс/хранилище.
        for (nindex, hsize) in [(u32::MAX, 0_u32), (0, u32::MAX)] {
            let mut bytes = lead_bytes("x", 1).to_vec();
            let mut header = RPM_HEADER_MAGIC.to_vec();
            header.extend_from_slice(&nindex.to_be_bytes());
            header.extend_from_slice(&hsize.to_be_bytes());
            bytes.extend_from_slice(&header);
            let (temp, file) = write_file("huge.rpm", &bytes);
            assert!(RpmArchive::new(file).entries().is_err());
            drop(temp);
        }

        // Усечённый индекс заголовка.
        let mut bytes = lead_bytes("x", 1).to_vec();
        let mut header = RPM_HEADER_MAGIC.to_vec();
        header.extend_from_slice(&1_u32.to_be_bytes());
        header.extend_from_slice(&0_u32.to_be_bytes());
        header.extend_from_slice(&[0_u8; 4]);
        bytes.extend_from_slice(&header);
        let (temp, file) = write_file("truncindex.rpm", &bytes);
        assert!(RpmArchive::new(file).entries().is_err());
        drop(temp);

        // Усечённое хранилище заголовка.
        let mut bytes = lead_bytes("x", 1).to_vec();
        let mut header = RPM_HEADER_MAGIC.to_vec();
        header.extend_from_slice(&0_u32.to_be_bytes());
        header.extend_from_slice(&100_u32.to_be_bytes());
        bytes.extend_from_slice(&header);
        let (temp, file) = write_file("truncstore.rpm", &bytes);
        assert!(RpmArchive::new(file).entries().is_err());
        drop(temp);

        // Подпись не выровнена по границе файла.
        let mut sig = header_from_entries(&[(100, 4, vec![1])], false);
        while sig.len() % 8 != 0 {
            sig.push(0);
        }
        let mut bytes = lead_bytes("x", 1).to_vec();
        bytes.extend_from_slice(&sig);
        let (temp, file) = write_file("truncmain.rpm", &bytes);
        assert!(RpmArchive::new(file).entries().is_err());
        drop(temp);
    }

    #[test]
    fn tag_string__missing_nonstring_bounds_and_utf8__handled() {
        let header = RpmHeader {
            entries: vec![
                RpmIndexEntry { tag: 1, typ: 4, offset: 0 },
                RpmIndexEntry { tag: 2, typ: TYPE_STRING, offset: 99 },
                RpmIndexEntry { tag: 3, typ: TYPE_STRING, offset: 0 },
                RpmIndexEntry { tag: 4, typ: TYPE_STRING, offset: 4 },
            ],
            store: b"abc\0\xffdef".to_vec(),
            end: 0,
        };
        assert!(tag_string(&header, 99).is_none());
        assert!(tag_string(&header, 1).is_none());
        assert!(tag_string(&header, 2).is_none());
        assert_eq!(tag_string(&header, 3).as_deref(), Some("abc"));
        assert_eq!(tag_string(&header, 4).as_deref(), Some("\u{fffd}def"));
        let empty_store = RpmHeader { entries: vec![], store: vec![], end: 0 };
        assert!(tag_string(&empty_store, 3).is_none());
        let unterminated = RpmHeader {
            entries: vec![RpmIndexEntry { tag: 5, typ: TYPE_STRING, offset: 0 }],
            store: b"xyz".to_vec(),
            end: 0,
        };
        assert_eq!(tag_string(&unterminated, 5).as_deref(), Some("xyz"));
    }

    #[test]
    fn arch_from_lead__known_and_unknown_codes__match_7zip() {
        let expected = [
            "noarch", "i386", "alpha", "sparc", "mips", "ppc", "m68k", "sgi", "rs6000", "ia64",
            "sparc64", "mipsel", "arm", "m68kmint", "s390", "s390x", "ppc64", "sh", "xtensa",
            "aarch64",
        ];
        for (code, name) in expected.iter().enumerate() {
            assert_eq!(arch_from_lead(u16::try_from(code).expect("code")), *name);
        }
        assert_eq!(arch_from_lead(20), "20");
        assert_eq!(arch_from_lead(999), "999");
    }

    #[test]
    fn compressor_extension__known_and_unknown__mapped() {
        assert_eq!(compressor_extension("gzip"), "gz");
        assert_eq!(compressor_extension("bzip2"), "bz2");
        assert_eq!(compressor_extension("xz"), "xz");
        assert_eq!(compressor_extension("zstd"), "zstd");
        assert_eq!(compressor_extension("none"), "none");
    }

    #[test]
    fn align_up__values__rounds_to_alignment() {
        assert_eq!(align_up(0, 8), Some(0));
        assert_eq!(align_up(1, 8), Some(8));
        assert_eq!(align_up(8, 8), Some(8));
        assert_eq!(align_up(u64::MAX, 8), None);
    }

    #[test]
    fn lead_name__nul_and_invalid_utf8__decoded() {
        assert_eq!(lead_name(b"abc\0junk"), "abc");
        assert_eq!(lead_name(&[0xff, b'a']), "\u{fffd}a");
        assert_eq!(lead_name(b""), "");
    }

    #[test]
    fn provider__metadata_and_open__matches_java() {
        let provider = RpmFormatProvider;
        assert_eq!(provider.name(), "rpm");
        assert_eq!(provider.extensions(), RPM_EXTENSIONS);
        let bytes = build_rpm("x", 1, &default_tags(), b"x");
        let (temp, file) = write_file("sample.rpm", &bytes);
        let archive = provider.open(file, &OpenOptions::new()).expect("open");
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(entry.path(), "fixture-pkg-1.0-1.x86_64.cpio.gz");
        drop(temp);
    }

    #[test]
    fn registry__builtin_providers__opens_rpm_and_wraps_vfs() {
        let registry = ArchiveRegistry::with_builtin_providers();
        assert!(registry.is_archive_filename("package.rpm"));
        let bytes = build_rpm("x", 1, &default_tags(), b"payload");
        let (temp, file) = write_file("sample.rpm", &bytes);
        let wrapped = registry.wrap_archive(file, &OpenOptions::new()).expect("wrap");
        assert!(wrapped.is_archive());
        let children = wrapped.children().expect("children");
        assert_eq!(children.len(), 1);
        let mut content = Vec::new();
        children[0].input_stream().expect("stream").read_to_end(&mut content).expect("read");
        assert_eq!(content, b"payload");
        drop(temp);
    }

    #[test]
    fn open_input_at__offset_and_missing__handled() {
        let (temp, file) = write_file("data.rpm", b"0123456789");
        let mut stream = open_input_at(&file, 2).expect("open");
        let mut content = Vec::new();
        stream.read_to_end(&mut content).expect("read");
        assert_eq!(content, b"23456789");
        let missing = temp.path().join("missing.rpm");
        let missing_handle = local_handle(&missing);
        let error = open_input_at(&missing_handle, 0).err().expect("missing");
        assert!(matches!(error, ArchiveError::Io(_)));
        let random_error = open_random_access(&local_handle(&missing)).err().expect("missing");
        assert!(matches!(random_error, ArchiveError::Io(_)));
        drop(temp);
    }
}
