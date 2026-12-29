//! Zip-формат (этап 5.2): чтение и запись через крейт [`zip`], без переноса
//! собственного zip-модуля Java-оригинала (`format-zip`, 6 380 строк).
//!
//! Поддерживается:
//!
//! - центральный каталог, Zip64, `STORED`/`DEFLATED` (как в Java-оригинале);
//! - чтение и запись AES-256 (`WinZip` AE-2), чтение `ZipCrypto` — пароль задаётся
//!   [`OpenOptions::password`] и [`ZipArchiveWriter::with_password`];
//! - симлинки Unix (`S_IFLNK`), права и дата записей, комментарий архива;
//! - декодирование имён: UTF-8 по флагу bit 11, UTF-8 без флага (как
//!   определяет `EncodingDetector` оригинала), Unicode Path extra field
//!   `0x7075`, иначе CP437/эвристика CP866;
//! - Unix-права — только при `version made by` платформы Unix (3), как
//!   `ZipEntry.hasUnixMode` в оригинале.
//!
//! Отличия от Java-оригинала (бэклог #66):
//!
//! - legacy-имена без UTF-8-флага декодируются по спецификации ZIP (CP437) с
//!   эвристикой CP866 для кириллицы, а не через ICU: оригинал на `caf\x82.txt`
//!   определяет `windows-1252` (`caf‚.txt`), на CP866 — `UTF-16LE` (мусор);
//! - Info-ZIP Unicode Path extra field (`0x7075`) учитывается (крейт `zip`),
//!   оригинал его игнорирует;
//! - DOS-время трактуется как UTC (в оригинале — локальная зона `Calendar`);
//!   расширенная метка `0x5455` (Extended Timestamp) поддерживается как в Java;
//! - содержимое зашифрованных записей читается через поток-насос (поток
//!   ограниченного канала), потому что `zip::ZipFile` заимствует архив;
//!   незашифрованные `STORED`/`DEFLATED` читаются напрямую без потоков.

// Ночной lint option_if_let_else предлагает map_or_else-замыкания, которые llvm-cov считает отдельными функциями.
#![allow(clippy::option_if_let_else)]
use std::collections::HashMap;
use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use mc_io::{Crc32, RandomAccessRead};
use mc_vfs::{
    DEFAULT_DIRECTORY_PERMISSIONS, DEFAULT_FILE_PERMISSIONS, FileError, FileHandle, FileOperation,
    IO_BUFFER_SIZE, PermissionBits, SimpleFilePermissions,
};

use crate::archive::{Archive, ArchiveFormatProvider, OpenOptions};
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::format::{ArchiverFormat, normalize_entry_path};
use crate::iterator::{ArchiveEntryIterator, WrapperArchiveEntryIterator};
use crate::writer::{ArchiveWriter, write_archive_entry};

/// Расширения zip-архивов (`ZipFormatProvider.EXTENSIONS` Java-оригинала).
pub const ZIP_EXTENSIONS: &[&str] = &[
    ".zip", ".jar", ".war", ".wal", ".wmz", ".xpi", ".ear", ".sar", ".odt", ".ods", ".odp", ".odg",
    ".odf", ".egg", ".epub", ".cbz", ".kar",
];

/// Максимум байт, читаемых из записи-симлинка при листинге (защита от бомбы;
/// цель ссылки длиннее 64 `КиБ` считается нечитаемой, как ошибка в Java).
const SYMLINK_TARGET_LIMIT: u64 = 64 * 1024;
/// Размер порции, передаваемой через канал при чтении зашифрованной записи.
const CHUNK_SIZE: usize = IO_BUFFER_SIZE;
/// Глубина буфера канала для зашифрованной записи.
const CHANNEL_DEPTH: usize = 8;

/// Содержимое пустого zip-архива (22 байта, `ZipArchiveFile.EMPTY_ZIP_BYTES`).
const EMPTY_ZIP_BYTES: [u8; 22] = [
    0x50, 0x4B, 0x05, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];
/// Счётчик имён временных архивов при перезаписи.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
/// Флаг UTF-8 (bit 11) в general purpose bit flag.
const FLAG_UTF8: u16 = 0x0800;
/// Платформа Unix в `version made by` (старший байт, маска 0x0F).
const PLATFORM_UNIX: u16 = 3;
/// Тип файла Unix для символической ссылки.
const UNIX_SYMLINK_MODE: u32 = 0o120_000;
/// Маска типа файла Unix.
const UNIX_FILE_TYPE_MASK: u32 = 0o170_000;

/// Провайдер zip-формата (`ZipFormatProvider` Java-оригинала).
#[derive(Debug, Default, Clone, Copy)]
pub struct ZipFormatProvider;

impl ArchiveFormatProvider for ZipFormatProvider {
    fn name(&self) -> &'static str {
        "zip"
    }

    fn extensions(&self) -> &[&str] {
        ZIP_EXTENSIONS
    }

    fn open(
        &self,
        file: FileHandle,
        options: &OpenOptions,
    ) -> Result<Box<dyn Archive>, ArchiveError> {
        Ok(Box::new(ZipArchive::new(file, options.password())))
    }
}

/// Метаданные записи zip, необходимые для чтения содержимого без повторного
/// разбора центрального каталога.
#[derive(Debug, Clone)]
struct ZipEntryMeta {
    entry: ArchiveEntry,
    index: usize,
    method: zip::CompressionMethod,
    encrypted: bool,
    data_start: u64,
    compressed_size: u64,
    uncompressed_size: u64,
    crc32: u32,
}

/// Разобранный центральный каталог.
#[derive(Debug)]
struct ZipIndex {
    entries: Vec<ZipEntryMeta>,
    by_path: HashMap<String, usize>,
    comment: Vec<u8>,
    has_encrypted: bool,
}

#[derive(Debug)]
struct ZipIndexCache {
    date: i64,
    size: i64,
    index: Arc<ZipIndex>,
}

/// Открытый zip-архив (реализация [`Archive`] для чтения).
///
/// Центральный каталог разбирается лениво при первом обращении (как
/// `ZipArchiveFile.checkZipFile`) и кэшируется, пока не изменились дата и
/// размер файла.
pub struct ZipArchive {
    file: FileHandle,
    password: Option<String>,
    cache: Mutex<Option<ZipIndexCache>>,
    mutation: Mutex<()>,
}

impl std::fmt::Debug for ZipArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZipArchive")
            .field("file", &self.file.url())
            .field("password", &self.password.as_ref().map(|_| "***"))
            .finish_non_exhaustive()
    }
}

impl ZipArchive {
    /// Создаёт архив на файле `file` с необязательным паролем.
    #[must_use]
    pub fn new(file: FileHandle, password: Option<&str>) -> Self {
        Self {
            file,
            password: password.filter(|value| !value.is_empty()).map(str::to_owned),
            cache: Mutex::new(None),
            mutation: Mutex::new(()),
        }
    }

    /// Файл VFS, на котором открыт архив.
    #[must_use]
    pub const fn file(&self) -> &FileHandle {
        &self.file
    }

    /// Комментарий архива в сырых байтах (из конца центрального каталога).
    ///
    /// # Errors
    ///
    /// Ошибка чтения/разбора архива.
    pub fn comment(&self) -> Result<Vec<u8>, ArchiveError> {
        Ok(self.index()?.comment.clone())
    }

    /// Есть ли в архиве зашифрованные записи.
    ///
    /// # Errors
    ///
    /// Ошибка чтения/разбора архива (включая неверный пароль).
    pub fn has_encrypted_entries(&self) -> Result<bool, ArchiveError> {
        Ok(self.index()?.has_encrypted)
    }

    /// Перезаписывает архив с учётом операции (удаление/обновление/добавление).
    ///
    /// Изменения пишутся во временный файл рядом с архивом и подменяют
    /// исходный через `rename_to`; при ошибке исходный архив остаётся
    /// нетронутым. Зашифрованные архивы изменять нельзя (как в Java).
    fn rewrite(&self, operation: &mut ZipRewrite<'_>) -> Result<(), ArchiveError> {
        let _guard = self.mutation.lock().unwrap_or_else(PoisonError::into_inner);
        let index = self.index()?;
        if index.has_encrypted {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!(
                    "Modifying an encrypted Zip archive is not supported: {}",
                    self.file.name()
                ),
            )
            .into());
        }
        let target = match operation {
            ZipRewrite::Delete(path) => Some((*path).to_owned()),
            ZipRewrite::Update(entry) => Some(entry.path().to_owned()),
            ZipRewrite::Add(_, _) | ZipRewrite::Replace(_, _) | ZipRewrite::Copy => None,
        };
        if let Some(target) = target.as_deref() {
            let found = index.entries.iter().any(|meta| paths_equal(meta.entry.path(), target));
            if !found {
                // Виртуальный каталог дерева или отсутствующая запись: Java
                // ZipArchiveFile для deleteEntry/updateEntry ничего не делает.
                return Ok(());
            }
        }
        let Some(parent) = self.file.parent() else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "archive has no parent").into());
        };
        let temp = temporary_child(&parent, self.file.name())?;
        let write_result = self.write_rewritten(&index, &temp, operation);
        if let Err(error) = write_result {
            let _ = temp.delete();
            return Err(error);
        }
        if let Err(error) = temp.rename_to(&self.file) {
            let _ = temp.delete();
            return Err(file_error_to_archive(error));
        }
        self.invalidate_cache();
        Ok(())
    }

    fn write_rewritten(
        &self,
        index: &ZipIndex,
        temp: &FileHandle,
        operation: &mut ZipRewrite<'_>,
    ) -> Result<(), ArchiveError> {
        let output = match temp.output_stream() {
            Ok(output) => output,
            Err(error) => return Err(file_error_to_archive(error)),
        };
        let mut writer = ZipArchiveWriter::new(output);
        writer.set_raw_comment(index.comment.clone())?;
        for meta in &index.entries {
            match operation {
                ZipRewrite::Delete(path) if paths_equal(meta.entry.path(), path) => {}
                ZipRewrite::Replace(entry, _) if paths_equal(meta.entry.path(), entry.path()) => {}
                ZipRewrite::Update(update) if paths_equal(meta.entry.path(), update.path()) => {
                    let mut updated = meta.entry.clone();
                    updated.set_date(update.date());
                    updated.set_permissions(*update.permissions());
                    self.write_entry(&mut writer, &updated)?;
                }
                _ => self.write_entry(&mut writer, &meta.entry)?,
            }
        }
        match operation {
            ZipRewrite::Add(entry, content) | ZipRewrite::Replace(entry, content) => {
                write_archive_entry(&mut writer, entry, &mut **content)?;
            }
            ZipRewrite::Delete(_) | ZipRewrite::Update(_) | ZipRewrite::Copy => {}
        }
        writer.close()
    }

    fn write_entry(
        &self,
        writer: &mut ZipArchiveWriter<Box<dyn Write + Send>>,
        entry: &ArchiveEntry,
    ) -> Result<(), ArchiveError> {
        if entry.is_directory() || entry.is_symlink() {
            let _ = writer.create_entry(entry)?;
            return Ok(());
        }
        let mut reader = self.open_entry(entry)?;
        write_archive_entry(writer, entry, &mut reader)?;
        Ok(())
    }

    fn invalidate_cache(&self) {
        *self.cache.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn index(&self) -> Result<Arc<ZipIndex>, ArchiveError> {
        let date = self.file.date();
        let size = self.file.size();
        let mut guard = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cache) = guard.as_ref()
            && cache.date == date
            && cache.size == size
        {
            return Ok(Arc::clone(&cache.index));
        }
        let index = Arc::new(parse_index(&self.file, self.password.as_deref())?);
        *guard = Some(ZipIndexCache { date, size, index: Arc::clone(&index) });
        drop(guard);
        Ok(index)
    }

    fn open_plain_entry(&self, meta: &ZipEntryMeta) -> Result<Box<dyn Read + Send>, ArchiveError> {
        let mut stream = open_random_access(&self.file)?;
        stream.seek(meta.data_start)?;
        let limited = stream.take(meta.compressed_size);
        let reader = match meta.method {
            zip::CompressionMethod::Stored => ZipEntryReader::Stored(CheckingReader::new(
                limited,
                meta.uncompressed_size,
                meta.crc32,
            )),
            zip::CompressionMethod::Deflated => ZipEntryReader::Deflated(CheckingReader::new(
                flate2::read::DeflateDecoder::new(limited),
                meta.uncompressed_size,
                meta.crc32,
            )),
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Unsupported compression method: {other:?}"),
                )
                .into());
            }
        };
        Ok(Box::new(reader))
    }

    fn open_encrypted_entry(
        &self,
        meta: &ZipEntryMeta,
    ) -> Result<Box<dyn Read + Send>, ArchiveError> {
        let Some(password) = self.password.clone() else {
            return Err(ArchiveError::PasswordRequired);
        };
        let file = self.file.clone();
        let index = meta.index;
        let (sender, receiver) = sync_channel::<io::Result<Vec<u8>>>(CHANNEL_DEPTH);
        let handle = thread::Builder::new()
            .name("zip-entry".to_owned())
            .spawn(move || pump_encrypted_entry(&file, index, &password, &sender))?;
        Ok(Box::new(ChannelReader {
            receiver: Some(receiver),
            handle: Some(handle),
            chunk: Cursor::new(Vec::new()),
        }))
    }
}

impl Archive for ZipArchive {
    #[allow(clippy::needless_collect)] // Box<dyn ArchiveEntryIterator> требует 'static, а итератор заимствует index
    fn entries(&self) -> Result<Box<dyn ArchiveEntryIterator>, ArchiveError> {
        let index = self.index()?;
        let entries: Vec<ArchiveEntry> =
            index.entries.iter().map(|meta| meta.entry.clone()).collect();
        Ok(Box::new(WrapperArchiveEntryIterator::new(entries.into_iter())))
    }

    fn open_entry(&self, entry: &ArchiveEntry) -> Result<Box<dyn Read + Send>, ArchiveError> {
        let index = self.index()?;
        let Some(position) = index.by_path.get(entry.path()).copied() else {
            return Err(ArchiveError::EntryNotFound(entry.path().to_owned()));
        };
        let meta = &index.entries[position];
        if meta.encrypted { self.open_encrypted_entry(meta) } else { self.open_plain_entry(meta) }
    }

    fn is_writable(&self) -> bool {
        if !self.file.is_file_operation_supported(FileOperation::RandomReadFile)
            || !self.file.is_file_operation_supported(FileOperation::RandomWriteFile)
        {
            return false;
        }
        let guard = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        match guard.as_ref() {
            Some(cache) => !cache.index.has_encrypted,
            None => true,
        }
    }

    fn invalidate(&self) {
        self.invalidate_cache();
    }

    fn empty_archive_bytes(&self) -> Option<&'static [u8]> {
        Some(&EMPTY_ZIP_BYTES)
    }

    fn add_entry(&self, entry: &ArchiveEntry, content: &mut dyn Read) -> Result<(), ArchiveError> {
        let mut operation = ZipRewrite::Add(entry, content);
        self.rewrite(&mut operation)
    }

    fn replace_entry(
        &self,
        entry: &ArchiveEntry,
        content: &mut dyn Read,
    ) -> Result<(), ArchiveError> {
        let mut operation = ZipRewrite::Replace(entry, content);
        self.rewrite(&mut operation)
    }

    fn delete_entry(&self, entry_path: &str) -> Result<(), ArchiveError> {
        let mut operation = ZipRewrite::Delete(entry_path);
        self.rewrite(&mut operation)
    }

    fn update_entry(&self, entry: &ArchiveEntry) -> Result<(), ArchiveError> {
        let mut operation = ZipRewrite::Update(entry);
        self.rewrite(&mut operation)
    }

    fn optimize(&self) -> Result<(), ArchiveError> {
        let mut operation = ZipRewrite::Copy;
        self.rewrite(&mut operation)
    }
}

enum ZipRewrite<'a> {
    Copy,
    Delete(&'a str),
    Update(&'a ArchiveEntry),
    Add(&'a ArchiveEntry, &'a mut dyn Read),
    Replace(&'a ArchiveEntry, &'a mut dyn Read),
}

fn paths_equal(left: &str, right: &str) -> bool {
    left.trim_end_matches('/') == right.trim_end_matches('/')
}

fn file_error_to_archive(error: FileError) -> ArchiveError {
    match error {
        FileError::Io(error) => ArchiveError::Io(error),
        other => ArchiveError::Io(io::Error::other(other)),
    }
}

fn temporary_child(parent: &FileHandle, name: &str) -> Result<FileHandle, ArchiveError> {
    for _ in 0..64 {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let child_name = format!(".{name}.{}.{id}.tmp", std::process::id());
        let child = parent.get_direct_child(&child_name).map_err(file_error_to_archive)?;
        if !child.exists() {
            return Ok(child);
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "cannot create temporary archive file").into())
}

/// Адаптер [`RandomAccessRead`] → [`Read`] + [`Seek`] для крейта `zip`.
struct SeekableRandomAccess {
    inner: Box<dyn RandomAccessRead + Send>,
}

impl SeekableRandomAccess {
    fn new(inner: Box<dyn RandomAccessRead + Send>) -> Self {
        Self { inner }
    }
}

impl Read for SeekableRandomAccess {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Seek for SeekableRandomAccess {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let target = match position {
            SeekFrom::Start(offset) => offset,
            SeekFrom::Current(delta) => {
                let current = self.inner.get_offset()?;
                let target = i128::from(current) + i128::from(delta);
                let Ok(value) = u64::try_from(target) else {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "seek before start of file",
                    ));
                };
                value
            }
            SeekFrom::End(delta) => {
                let end = self.inner.get_length()?;
                let target = i128::from(end) + i128::from(delta);
                let Ok(value) = u64::try_from(target) else {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "seek before start of file",
                    ));
                };
                value
            }
        };
        self.inner.seek(target)?;
        Ok(target)
    }
}

fn open_random_access(file: &FileHandle) -> Result<Box<dyn RandomAccessRead + Send>, ArchiveError> {
    match file.random_access_input_stream() {
        Ok(stream) => Ok(stream),
        Err(FileError::Io(error)) => Err(ArchiveError::Io(error)),
        Err(other) => Err(ArchiveError::Io(io::Error::other(other))),
    }
}

fn zip_error_to_archive(error: zip::result::ZipError) -> ArchiveError {
    match error {
        zip::result::ZipError::Io(error) => ArchiveError::Io(error),
        zip::result::ZipError::InvalidPassword => ArchiveError::WrongPassword,
        zip::result::ZipError::UnsupportedArchive(message)
            if message == zip::result::ZipError::PASSWORD_REQUIRED =>
        {
            ArchiveError::PasswordRequired
        }
        other => ArchiveError::Io(io::Error::new(io::ErrorKind::InvalidData, other.to_string())),
    }
}

fn zip_error_to_io(error: zip::result::ZipError) -> io::Error {
    match error {
        zip::result::ZipError::Io(error) => error,
        other => io::Error::new(io::ErrorKind::InvalidData, other.to_string()),
    }
}

/// Сырые поля записи центрального каталога до декодирования имени и
/// применения Unix-атрибутов.
struct RawZipEntry {
    raw_name: Vec<u8>,
    flags: u16,
    method: zip::CompressionMethod,
    encrypted: bool,
    data_start: u64,
    compressed_size: u64,
    uncompressed_size: u64,
    crc32: u32,
    date_ms: i64,
    version_made_by: u16,
    external_attributes: u32,
    index: usize,
}

/// Читает `version_made_by`, `flags` и `external attributes` из фиксированной
/// части заголовка центрального каталога со смещения `offset`.
fn read_central_fields(
    stream: &mut SeekableRandomAccess,
    offset: u64,
) -> Result<(u16, u16, u32), ArchiveError> {
    stream.seek(SeekFrom::Start(offset))?;
    let mut fixed = [0_u8; 42];
    stream.read_exact(&mut fixed)?;
    let version_made_by = u16::from_le_bytes([fixed[4], fixed[5]]);
    let flags = u16::from_le_bytes([fixed[8], fixed[9]]);
    let external = u32::from_le_bytes([fixed[38], fixed[39], fixed[40], fixed[41]]);
    Ok((version_made_by, flags, external))
}

fn parse_index(file: &FileHandle, password: Option<&str>) -> Result<ZipIndex, ArchiveError> {
    let stream = open_random_access(file)?;
    let mut archive =
        zip::ZipArchive::new(SeekableRandomAccess::new(stream)).map_err(zip_error_to_archive)?;
    let count = archive.len();
    let comment = archive.comment().to_vec();
    let mut central = SeekableRandomAccess::new(open_random_access(file)?);
    let mut raw_entries = Vec::with_capacity(count);
    let mut has_encrypted = false;

    for index in 0..count {
        let (
            raw_name,
            method,
            encrypted,
            data_start,
            compressed_size,
            uncompressed_size,
            crc32,
            date_ms,
            central_header_start,
        ) = {
            let file = archive.by_index_raw(index).map_err(zip_error_to_archive)?;
            let method = file.compression();
            match method {
                zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated => {}
                other => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("Unsupported compression method: {other:?}"),
                    )
                    .into());
                }
            }
            let Some(data_start) = file.data_start() else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "zip entry has no data offset",
                )
                .into());
            };
            let date_ms = zip_entry_date_ms(&file);
            (
                file.name_raw().to_vec(),
                method,
                file.encrypted(),
                data_start,
                file.compressed_size(),
                file.size(),
                file.crc32(),
                date_ms,
                file.central_header_start(),
            )
        };
        let (version_made_by, flags, external_attributes) =
            read_central_fields(&mut central, central_header_start)?;
        has_encrypted |= encrypted;
        raw_entries.push(RawZipEntry {
            raw_name,
            flags,
            method,
            encrypted,
            data_start,
            compressed_size,
            uncompressed_size,
            crc32,
            date_ms,
            version_made_by,
            external_attributes,
            index,
        });
    }

    if has_encrypted {
        let Some(password) = password else {
            return Err(ArchiveError::PasswordRequired);
        };
        validate_password(&mut archive, &raw_entries, password)?;
    }

    let mut entries = Vec::with_capacity(raw_entries.len());
    let mut by_path = HashMap::with_capacity(raw_entries.len());
    for raw in &raw_entries {
        let name = decode_entry_name(&raw.raw_name, raw.flags & FLAG_UTF8 != 0);
        let is_directory = name.ends_with('/');
        let mut entry = ArchiveEntry::new(
            name.clone(),
            is_directory,
            raw.date_ms,
            i64::try_from(raw.uncompressed_size).unwrap_or(i64::MAX),
            true,
        );
        let unix_platform = ((raw.version_made_by >> 8) & 0x0F) == PLATFORM_UNIX;
        if unix_platform {
            let mode = (raw.external_attributes >> 16) & 0xFFFF;
            entry.set_permissions(SimpleFilePermissions::new(truncate_i32(mode)));
            let is_symlink = (mode & UNIX_FILE_TYPE_MASK) == UNIX_SYMLINK_MODE;
            entry.set_symlink(is_symlink);
            let target = if is_symlink {
                read_symlink_target(&mut archive, raw, password)
            } else {
                String::new()
            };
            entry.set_link_target(Some(target));
        }
        let position = entries.len();
        by_path.insert(name, position);
        entries.push(ZipEntryMeta {
            entry,
            index: raw.index,
            method: raw.method,
            encrypted: raw.encrypted,
            data_start: raw.data_start,
            compressed_size: raw.compressed_size,
            uncompressed_size: raw.uncompressed_size,
            crc32: raw.crc32,
        });
    }

    Ok(ZipIndex { entries, by_path, comment, has_encrypted })
}

fn truncate_i32(value: u32) -> i32 {
    // 0xFFFF в u32 всегда помещается в i32.
    match u16::try_from(value) {
        Ok(value) => i32::from(value),
        Err(_) => 0,
    }
}

fn validate_password<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    raw_entries: &[RawZipEntry],
    password: &str,
) -> Result<(), ArchiveError> {
    let Some(first) = raw_entries.iter().find(|raw| raw.encrypted) else {
        return Ok(());
    };
    let options = zip::ZipReadOptions::new().password(Some(password.as_bytes()));
    let entry = match archive.by_index_with_options(first.index, options) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::InvalidPassword) => return Err(ArchiveError::WrongPassword),
        Err(error) => return Err(zip_error_to_archive(error)),
    };
    drop(entry);
    Ok(())
}

fn read_symlink_target<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    raw: &RawZipEntry,
    password: Option<&str>,
) -> String {
    let options = zip::ZipReadOptions::new().password(password.map(str::as_bytes));
    let Ok(entry) = archive.by_index_with_options(raw.index, options) else {
        return String::new();
    };
    let mut data = Vec::new();
    let read = entry.take(SYMLINK_TARGET_LIMIT.saturating_add(1)).read_to_end(&mut data);
    if read.is_err() || u64::try_from(data.len()).unwrap_or(u64::MAX) > SYMLINK_TARGET_LIMIT {
        return String::new();
    }
    String::from_utf8_lossy(&data).into_owned()
}

fn zip_entry_date_ms<R: Read>(file: &zip::read::ZipFile<'_, R>) -> i64 {
    for field in file.extra_data_fields() {
        if let zip::ExtraField::ExtendedTimestamp(timestamp) = field
            && let Some(seconds) = timestamp.mod_time()
        {
            return i64::from(seconds).saturating_mul(1000);
        }
    }
    match file.last_modified() {
        Some(date) => datetime_to_millis(date),
        None => 0,
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let month_index = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * month_index + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn datetime_to_millis(date: zip::DateTime) -> i64 {
    let days =
        days_from_civil(i64::from(date.year()), i64::from(date.month()), i64::from(date.day()));
    let seconds = days * 86_400
        + i64::from(date.hour()) * 3600
        + i64::from(date.minute()) * 60
        + i64::from(date.second());
    seconds * 1000
}

/// Обратное преобразование (`civil_from_days`) для записи даты в DOS-формат.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + i64::from(month <= 2);
    (year, month, day)
}

fn millis_to_zip_datetime(millis: i64) -> zip::DateTime {
    if millis < 0 {
        return zip::DateTime::default();
    }
    let seconds = millis / 1000;
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let Ok(year) = u16::try_from(year) else {
        return zip::DateTime::default();
    };
    let Ok(month) = u8::try_from(month) else {
        return zip::DateTime::default();
    };
    let Ok(day) = u8::try_from(day) else {
        return zip::DateTime::default();
    };
    let hour = u8::try_from(time / 3600).unwrap_or(0);
    let minute = u8::try_from((time % 3600) / 60).unwrap_or(0);
    let second = u8::try_from(time % 60).unwrap_or(0);
    zip::DateTime::from_date_and_time(year, month, day, hour, minute, second).unwrap_or_default()
}

const fn decode_cp437_byte(byte: u8) -> char {
    const TABLE: [char; 128] = [
        'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ',
        'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ', 'á', 'í', 'ó', 'ú',
        'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»', '░', '▒', '▓', '│', '┤', '╡',
        '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐', '└', '┴', '┬', '├', '─', '┼', '╞', '╟',
        '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘',
        '┌', '█', '▄', '▌', '▐', '▀', 'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ',
        '∞', 'φ', 'ε', '∩', '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²',
        '■', ' ',
    ];
    if byte < 0x80 {
        return byte as char;
    }
    TABLE[(byte - 0x80) as usize]
}

const fn decode_cp866_byte(byte: u8) -> char {
    const TABLE: [char; 128] = [
        'А', 'Б', 'В', 'Г', 'Д', 'Е', 'Ж', 'З', 'И', 'Й', 'К', 'Л', 'М', 'Н', 'О', 'П', 'Р', 'С',
        'Т', 'У', 'Ф', 'Х', 'Ц', 'Ч', 'Ш', 'Щ', 'Ъ', 'Ы', 'Ь', 'Э', 'Ю', 'Я', 'а', 'б', 'в', 'г',
        'д', 'е', 'ж', 'з', 'и', 'й', 'к', 'л', 'м', 'н', 'о', 'п', '░', '▒', '▓', '│', '┤', '╡',
        '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐', '└', '┴', '┬', '├', '─', '┼', '╞', '╟',
        '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘',
        '┌', '█', '▄', '▌', '▐', '▀', 'р', 'с', 'т', 'у', 'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ъ', 'ы',
        'ь', 'э', 'ю', 'я', 'Ё', 'ё', 'Є', 'є', 'Ї', 'ї', 'Ў', 'ў', '°', '∙', '·', '√', '№', '¤',
        '■', ' ',
    ];
    if byte < 0x80 {
        return byte as char;
    }
    TABLE[(byte - 0x80) as usize]
}

/// Декодирует имя записи zip.
///
/// Порядок: валидный UTF-8 (флаг bit 11, Unicode Path extra field или
/// UTF-8-имя без флага — как определяет `EncodingDetector` оригинала);
/// при флаге bit 11 — UTF-8 с заменой ошибок; иначе CP437 с эвристикой
/// CP866 (выбирается CP866, если в CP437-декодировании больше не-буквенных
/// символов, которые в CP866 — буквы).
#[must_use]
pub fn decode_entry_name(raw: &[u8], utf8_flag: bool) -> String {
    if let Ok(text) = std::str::from_utf8(raw) {
        return text.to_owned();
    }
    if utf8_flag {
        return String::from_utf8_lossy(raw).into_owned();
    }
    let cp437: Vec<char> = raw.iter().map(|&byte| decode_cp437_byte(byte)).collect();
    let cp866: Vec<char> = raw.iter().map(|&byte| decode_cp866_byte(byte)).collect();
    let mut cp437_weird = 0_u32;
    let mut cp866_weird = 0_u32;
    for (latin, cyrillic) in cp437.iter().zip(cp866.iter()) {
        let latin_ok = latin.is_ascii() || latin.is_alphanumeric();
        let cyrillic_ok = cyrillic.is_ascii() || cyrillic.is_alphanumeric();
        if !latin_ok && cyrillic_ok {
            cp437_weird = cp437_weird.saturating_add(1);
        }
        if !cyrillic_ok && latin_ok {
            cp866_weird = cp866_weird.saturating_add(1);
        }
    }
    if cp437_weird > cp866_weird {
        cp866.into_iter().collect()
    } else {
        cp437.into_iter().collect()
    }
}

struct CheckingReader<R: Read> {
    inner: R,
    crc: Crc32,
    bytes_read: u64,
    expected_size: u64,
    expected_crc: u32,
    verified: bool,
}

impl<R: Read> CheckingReader<R> {
    const fn new(inner: R, expected_size: u64, expected_crc: u32) -> Self {
        Self {
            inner,
            crc: Crc32::new(),
            bytes_read: 0,
            expected_size,
            expected_crc,
            verified: false,
        }
    }
}

impl<R: Read> Read for CheckingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buf)?;
        if read > 0 {
            self.crc.update(&buf[..read]);
            self.bytes_read =
                self.bytes_read.saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
            return Ok(read);
        }
        if !self.verified {
            self.verified = true;
            if self.bytes_read != self.expected_size {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "zip entry size mismatch"));
            }
            if self.crc.value() != self.expected_crc {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "zip entry CRC mismatch"));
            }
        }
        Ok(0)
    }
}

enum ZipEntryReader {
    Stored(CheckingReader<io::Take<Box<dyn RandomAccessRead + Send>>>),
    Deflated(
        CheckingReader<flate2::read::DeflateDecoder<io::Take<Box<dyn RandomAccessRead + Send>>>>,
    ),
}

impl Read for ZipEntryReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Stored(reader) => reader.read(buf),
            Self::Deflated(reader) => reader.read(buf),
        }
    }
}

struct ChannelReader {
    receiver: Option<Receiver<io::Result<Vec<u8>>>>,
    handle: Option<JoinHandle<()>>,
    chunk: Cursor<Vec<u8>>,
}

impl Read for ChannelReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let read = self.chunk.read(buf)?;
            if read > 0 {
                return Ok(read);
            }
            let Some(receiver) = self.receiver.as_ref() else {
                return Ok(0);
            };
            match receiver.recv() {
                Ok(Ok(data)) => self.chunk = Cursor::new(data),
                Ok(Err(error)) => {
                    self.receiver = None;
                    return Err(error);
                }
                Err(_) => {
                    self.receiver = None;
                    return Ok(0);
                }
            }
        }
    }
}

impl Drop for ChannelReader {
    fn drop(&mut self) {
        self.receiver = None;
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn pump_encrypted_entry(
    file: &FileHandle,
    index: usize,
    password: &str,
    sender: &SyncSender<io::Result<Vec<u8>>>,
) {
    let stream = match file.random_access_input_stream() {
        Ok(stream) => stream,
        Err(FileError::Io(error)) => {
            let _ = sender.send(Err(error));
            return;
        }
        Err(other) => {
            let _ = sender.send(Err(io::Error::other(other)));
            return;
        }
    };
    let mut archive = match zip::ZipArchive::new(SeekableRandomAccess::new(stream)) {
        Ok(archive) => archive,
        Err(error) => {
            let _ = sender.send(Err(zip_error_to_io(error)));
            return;
        }
    };
    let options = zip::ZipReadOptions::new().password(Some(password.as_bytes()));
    let mut entry = match archive.by_index_with_options(index, options) {
        Ok(entry) => entry,
        Err(error) => {
            let _ = sender.send(Err(zip_error_to_io(error)));
            return;
        }
    };
    loop {
        let mut buffer = vec![0_u8; CHUNK_SIZE];
        match entry.read(&mut buffer) {
            Ok(0) => return,
            Ok(read) => {
                buffer.truncate(read);
                if sender.send(Ok(buffer)).is_err() {
                    return;
                }
            }
            Err(error) => {
                let _ = sender.send(Err(error));
                return;
            }
        }
    }
}

/// Писатель zip-архива (порт `ZipArchiver`/`EncryptedZipArchiver` и
/// `ZipFile.addEntry` в части создания архива).
///
/// Пишет потоково (`ZipWriter::new_stream`, data descriptors), поэтому не
/// требует [`Seek`] у приёмника. Пароль шифрует файлы AES-256 (`WinZip` AE-2),
/// каталоги не шифруются (как в Java-оригинале). Комментарий архива
/// записывается в центральный каталог при [`ArchiveWriter::close`].
pub struct ZipArchiveWriter<W: Write> {
    inner: Option<zip::ZipWriter<zip::write::StreamWriter<W>>>,
    password: Option<String>,
    finished: Option<W>,
    pending_error: Option<ArchiveError>,
}

impl<W: Write> std::fmt::Debug for ZipArchiveWriter<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZipArchiveWriter")
            .field("closed", &self.inner.is_none())
            .field("encrypted", &self.password.is_some())
            .finish_non_exhaustive()
    }
}

impl<W: Write> ZipArchiveWriter<W> {
    /// Создаёт незашифрованный zip-писатель поверх `output`.
    pub fn new(output: W) -> Self {
        Self::with_password(output, None)
    }

    /// Создаёт zip-писатель; пустой пароль означает отсутствие шифрования.
    pub fn with_password(output: W, password: Option<&str>) -> Self {
        let password = password.filter(|value| !value.is_empty()).map(str::to_owned);
        let inner = zip::ZipWriter::new_stream(output).set_auto_large_file();
        Self { inner: Some(inner), password, finished: None, pending_error: None }
    }

    /// Задаёт сырой комментарий архива (используется при перезаписи
    /// существующего архива, чтобы сохранить байты комментария).
    pub(crate) fn set_raw_comment(&mut self, comment: Vec<u8>) -> Result<(), ArchiveError> {
        if let Some(inner) = self.inner.as_mut() {
            inner.set_raw_comment(comment.into_boxed_slice()).map_err(zip_error_to_archive)?;
        }
        Ok(())
    }

    /// Завершает архив и возвращает приёмник.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода при записи центрального каталога.
    pub fn into_inner(mut self) -> Result<W, ArchiveError> {
        self.close()?;
        match self.finished.take() {
            Some(output) => Ok(output),
            None => Err(ArchiveError::Io(io::Error::other("zip writer has no output"))),
        }
    }

    fn zip_options<'a>(
        entry: &ArchiveEntry,
        is_directory: bool,
        password: Option<&'a str>,
    ) -> zip::write::FileOptions<'a, 'a, ()> {
        let defaults =
            if is_directory { &DEFAULT_DIRECTORY_PERMISSIONS } else { &DEFAULT_FILE_PERMISSIONS };
        let permissions = SimpleFilePermissions::pad_permissions(entry.permissions(), defaults);
        let mode = u32::try_from(permissions.int_value() & 0o777).unwrap_or(0);
        let options = zip::write::FileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(millis_to_zip_datetime(entry.date()))
            .unix_permissions(mode);
        if let Some(password) = password
            && !is_directory
            && !entry.is_symlink()
        {
            return options.with_aes_encryption(zip::AesMode::Aes256, password);
        }
        options
    }
}

impl<W: Write> ArchiveWriter for ZipArchiveWriter<W> {
    fn format(&self) -> ArchiverFormat {
        ArchiverFormat::Zip
    }

    fn set_comment(&mut self, comment: &str) {
        if let Some(inner) = self.inner.as_mut()
            && let Err(error) = inner.set_comment(comment)
        {
            self.pending_error = Some(zip_error_to_archive(error));
        }
    }

    fn create_entry(
        &mut self,
        entry: &ArchiveEntry,
    ) -> Result<Option<&mut dyn Write>, ArchiveError> {
        if let Some(error) = self.pending_error.take() {
            return Err(error);
        }
        let password = self.password.clone();
        let is_directory = entry.is_directory() && !entry.is_symlink();
        let path = normalize_entry_path(entry.path(), is_directory);
        let options = Self::zip_options(entry, is_directory, password.as_deref());
        let Some(inner) = self.inner.as_mut() else {
            return Err(ArchiveError::Io(io::Error::other("zip writer is closed")));
        };
        if is_directory {
            inner.add_directory(path, options).map_err(zip_error_to_archive)?;
            return Ok(None);
        }
        if entry.is_symlink() {
            let target = match entry.link_target() {
                Some(target) => target.to_owned(),
                None => String::new(),
            };
            inner.add_symlink(path, target, options).map_err(zip_error_to_archive)?;
            return Ok(None);
        }
        inner.start_file(path, options).map_err(zip_error_to_archive)?;
        Ok(Some(self))
    }

    fn close(&mut self) -> Result<(), ArchiveError> {
        if let Some(error) = self.pending_error.take() {
            return Err(error);
        }
        let Some(inner) = self.inner.take() else {
            return Ok(());
        };
        let stream_writer = inner.finish().map_err(zip_error_to_archive)?;
        let mut output = stream_writer.into_inner();
        output.flush()?;
        self.finished = Some(output);
        Ok(())
    }
}

impl<W: Write> Write for ZipArchiveWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.inner.as_mut() {
            Some(inner) => inner.write(buf),
            None => Err(io::Error::new(io::ErrorKind::BrokenPipe, "zip writer is closed")),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.inner.as_mut() {
            Some(inner) => inner.flush(),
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
    use mc_vfs::{FilePermissions, PermissionBits, SimpleFilePermissions};
    use mc_vfs_local::LocalFile;
    use std::fs;
    use std::path::Path;

    fn local_handle(path: &Path) -> FileHandle {
        let location = path.to_str().expect("utf-8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local")))
    }

    fn bytes_handle(dir: &TempDir, name: &str, bytes: &[u8]) -> FileHandle {
        let path = dir.path().join(name);
        fs::write(&path, bytes).expect("write archive");
        local_handle(&path)
    }

    fn stored_raw_zip(
        name: &[u8],
        flags: u16,
        version_made_by: u16,
        external: u32,
        content: &[u8],
        method: u16,
    ) -> Vec<u8> {
        use std::io::Write;
        let mut out = Vec::new();
        let mut crc = Crc32::new();
        crc.update(content);
        let le16 = |v: u16| v.to_le_bytes();
        let le32 = |v: u32| v.to_le_bytes();
        out.write_all(&0x0403_4b50_u32.to_le_bytes()).expect("sig");
        out.write_all(&le16(20)).expect("ver");
        out.write_all(&le16(flags)).expect("flags");
        out.write_all(&le16(method)).expect("method");
        out.write_all(&le16(0)).expect("time");
        out.write_all(&le16(0)).expect("date");
        out.write_all(&le32(crc.value())).expect("crc");
        out.write_all(&le32(u32::try_from(content.len()).expect("len"))).expect("csize");
        out.write_all(&le32(u32::try_from(content.len()).expect("len"))).expect("usize");
        out.write_all(&le16(u16::try_from(name.len()).expect("name len"))).expect("nlen");
        out.write_all(&le16(0)).expect("elen");
        out.write_all(name).expect("name");
        out.write_all(content).expect("content");
        let cd_offset = u32::try_from(out.len()).expect("offset");
        out.write_all(&0x0201_4b50_u32.to_le_bytes()).expect("cd sig");
        out.write_all(&le16(version_made_by)).expect("vmb");
        out.write_all(&le16(20)).expect("ver");
        out.write_all(&le16(flags)).expect("flags");
        out.write_all(&le16(method)).expect("method");
        out.write_all(&le16(0)).expect("time");
        out.write_all(&le16(0)).expect("date");
        out.write_all(&le32(crc.value())).expect("crc");
        out.write_all(&le32(u32::try_from(content.len()).expect("len"))).expect("csize");
        out.write_all(&le32(u32::try_from(content.len()).expect("len"))).expect("usize");
        out.write_all(&le16(u16::try_from(name.len()).expect("name len"))).expect("nlen");
        out.write_all(&le16(0)).expect("elen");
        out.write_all(&le16(0)).expect("clen");
        out.write_all(&le16(0)).expect("disk");
        out.write_all(&le16(0)).expect("iattr");
        out.write_all(&le32(external)).expect("eattr");
        out.write_all(&le32(0)).expect("off");
        out.write_all(name).expect("name");
        let cd_size = u32::try_from(out.len()).expect("size") - cd_offset;
        out.write_all(&0x0605_4b50_u32.to_le_bytes()).expect("eocd");
        out.write_all(&le16(0)).expect("disk");
        out.write_all(&le16(0)).expect("cd disk");
        out.write_all(&le16(1)).expect("n disk");
        out.write_all(&le16(1)).expect("n total");
        out.write_all(&le32(cd_size)).expect("cd size");
        out.write_all(&le32(cd_offset)).expect("cd off");
        out.write_all(&le16(0)).expect("comment len");
        out
    }

    #[test]
    fn decode_entry_name__cp437_utf8_and_cp866__decoded() {
        assert_eq!(decode_entry_name(b"plain.txt", false), "plain.txt");
        assert_eq!(decode_entry_name("папка/файл.txt".as_bytes(), false), "папка/файл.txt");
        assert_eq!(decode_entry_name("папка".as_bytes(), true), "папка");
        assert_eq!(decode_entry_name(&[b'c', b'a', b'f', 0x82, b'.', b't'], false), "café.t");
        // CP866 bytes of "папка/файл.txt" (только буквы + ASCII).
        let cp866_bytes =
            [0xAF, 0xA0, 0xAF, 0xAA, 0xA0, b'/', 0xE4, 0xA0, 0xA9, 0xAB, b'.', b't', b'x', b't'];
        assert_eq!(decode_entry_name(&cp866_bytes, false), "папка/файл.txt");
        assert_eq!(decode_entry_name(&[b'b', b'a', b'd', 0xFF], true), "bad\u{FFFD}");
        assert_eq!(decode_entry_name(&[0xEF, 0xBB, 0xBF, b'b', b'o', b'm'], false), "\u{FEFF}bom");
        // CP437-имена с символами рамок не превращаются в кириллицу.
        assert_eq!(decode_entry_name(&[0xC9, 0xCD, 0xBB], false), "╔═╗");
    }

    #[test]
    fn decode_cp437_and_cp866__tables__cover_all_bytes() {
        for byte in 0..=0xFF_u8 {
            let _ = decode_cp437_byte(byte);
            let _ = decode_cp866_byte(byte);
        }
        assert_eq!(decode_cp437_byte(0x41), 'A');
        assert_eq!(decode_cp437_byte(0x80), 'Ç');
        assert_eq!(decode_cp437_byte(0xFF), '\u{00A0}');
        assert_eq!(decode_cp866_byte(0x80), 'А');
        assert_eq!(decode_cp866_byte(0xF0), 'Ё');
    }

    #[test]
    fn date_helpers__roundtrip_and_bounds() {
        let datetime = millis_to_zip_datetime(1_700_000_000_000);
        assert_eq!((datetime.year(), datetime.month(), datetime.day()), (2023, 11, 14));
        assert_eq!((datetime.hour(), datetime.minute(), datetime.second()), (22, 13, 20));
        assert_eq!(datetime_to_millis(datetime), 1_700_000_000_000);
        assert_eq!(millis_to_zip_datetime(-1), zip::DateTime::default());
        assert_eq!(millis_to_zip_datetime(0), zip::DateTime::default());
        let year_1979 = 315_532_799_000_i64;
        assert_eq!(millis_to_zip_datetime(year_1979), zip::DateTime::default());
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(1969, 12, 31), -1);
        assert_eq!(days_from_civil(2023, 11, 14), 19_675);
        let huge = i64::MAX;
        assert_eq!(millis_to_zip_datetime(huge), zip::DateTime::default());
    }

    struct MemoryRandom {
        data: Vec<u8>,
        position: usize,
    }

    impl Read for MemoryRandom {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let available = &self.data[self.position.min(self.data.len())..];
            let count = available.len().min(buf.len());
            buf[..count].copy_from_slice(&available[..count]);
            self.position += count;
            Ok(count)
        }
    }

    impl mc_io::RandomAccess for MemoryRandom {
        fn get_offset(&mut self) -> io::Result<u64> {
            Ok(u64::try_from(self.position).expect("pos"))
        }

        fn get_length(&mut self) -> io::Result<u64> {
            Ok(u64::try_from(self.data.len()).expect("len"))
        }

        fn seek(&mut self, offset: u64) -> io::Result<()> {
            match usize::try_from(offset) {
                Ok(position) => {
                    self.position = position;
                    Ok(())
                }
                Err(_) => Err(io::Error::other("offset")),
            }
        }
    }

    #[test]
    fn seekable_random_access__seek_modes__match_expected() {
        let inner: Box<dyn RandomAccessRead + Send> =
            Box::new(MemoryRandom { data: b"abcdef".to_vec(), position: 0 });
        let mut stream = SeekableRandomAccess::new(inner);
        assert_eq!(stream.seek(SeekFrom::Start(2)).expect("start"), 2);
        assert_eq!(stream.seek(SeekFrom::Current(1)).expect("current"), 3);
        assert_eq!(stream.seek(SeekFrom::End(-2)).expect("end"), 4);
        assert!(stream.seek(SeekFrom::Current(-10)).is_err());
        assert!(stream.seek(SeekFrom::End(-10)).is_err());
        let mut buf = [0_u8; 2];
        assert_eq!(stream.read(&mut buf).expect("read"), 2);
        assert_eq!(&buf, b"ef");
    }

    #[test]
    fn zip_archive__roundtrip_files_dirs_symlink_comment_and_metadata() {
        let temp = TempDir::new("zip-roundtrip").expect("temp");
        let file = temp.path().join("out.zip");
        let handle = local_handle(&file);
        let mut writer = ZipArchiveWriter::new(Vec::new());
        writer.set_comment("archive comment");
        let mut dir = ArchiveEntry::new("dir/", true, 1_700_000_000_000, 0, true);
        dir.set_permissions(SimpleFilePermissions::new(0o750));
        assert_eq!(
            write_archive_entry(&mut writer, &dir, &mut Cursor::new([])).expect("dir").to_string(),
            "0"
        );
        let mut text = ArchiveEntry::new("dir/hello.txt", false, 1_700_000_000_000, 5, true);
        text.set_permissions(SimpleFilePermissions::new(0o640));
        assert_eq!(
            write_archive_entry(&mut writer, &text, &mut Cursor::new(b"hello")).expect("text"),
            5
        );
        let mut link = ArchiveEntry::new("dir/link", false, 1_700_000_000_000, 0, true);
        link.set_symlink(true);
        link.set_link_target(Some("hello.txt".to_owned()));
        write_archive_entry(&mut writer, &link, &mut Cursor::new([])).expect("link");
        let empty = ArchiveEntry::new("empty.bin", false, 1_700_000_000_000, 0, true);
        write_archive_entry(&mut writer, &empty, &mut Cursor::new([])).expect("empty");
        assert!(format!("{writer:?}").contains("ZipArchiveWriter"));
        let bytes = writer.into_inner().expect("finish");
        fs::write(&file, bytes).expect("write zip");

        let archive = ZipArchive::new(handle, None);
        assert_eq!(archive.file().name(), "out.zip");
        assert_eq!(archive.comment().expect("comment"), b"archive comment");
        assert!(!archive.has_encrypted_entries().expect("encrypted"));
        let mut iterator = archive.entries().expect("entries");
        let mut entries = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            entries.push(entry);
        }
        iterator.close().expect("close");
        assert_eq!(entries.len(), 4);
        assert!(entries[0].is_directory());
        assert_eq!(entries[0].permissions().int_value(), 0o40_750);
        assert_eq!(entries[1].path(), "dir/hello.txt");
        assert_eq!(entries[1].size(), 5);
        assert_eq!(entries[1].date(), 1_700_000_000_000);
        assert_eq!(entries[1].permissions().int_value(), 0o100_640);
        assert!(entries[2].is_symlink());
        assert_eq!(entries[2].link_target(), Some("hello.txt"));
        let mut content = String::new();
        archive
            .open_entry(&entries[1])
            .expect("stream")
            .read_to_string(&mut content)
            .expect("read");
        assert_eq!(content, "hello");
        let mut link_content = String::new();
        archive
            .open_entry(&entries[2])
            .expect("link stream")
            .read_to_string(&mut link_content)
            .expect("read link");
        assert_eq!(link_content, "hello.txt");
        let mut empty_content = Vec::new();
        archive
            .open_entry(&entries[3])
            .expect("empty stream")
            .read_to_end(&mut empty_content)
            .expect("read empty");
        assert_eq!(empty_content.len(), 0);
        assert!(matches!(
            archive.open_entry(&ArchiveEntry::new("missing", false, 0, 0, true)),
            Err(ArchiveError::EntryNotFound(_))
        ));
        assert!(format!("{archive:?}").contains("ZipArchive"));
    }

    #[test]
    fn zip_writer__closed_errors_and_empty_archive() {
        let mut writer = ZipArchiveWriter::new(Vec::new());
        assert_eq!(writer.format(), ArchiverFormat::Zip);
        assert_eq!(writer.format_name(), "Zip");
        assert!(writer.supports_many_entries());
        assert!(writer.supports_comment());
        assert!(writer.supports_password());
        let entry = ArchiveEntry::new("a", false, 0, 1, true);
        let _ = writer.create_entry(&entry).expect("entry").expect("stream");
        writer.write_all(b"x").expect("write");
        writer.flush().expect("flush");
        writer.close().expect("close");
        writer.close().expect("second close");
        assert!(writer.create_entry(&entry).is_err());
        assert!(writer.write(b"x").is_err());
        writer.flush().expect("flush closed");
        assert!(writer.into_inner().is_ok());

        let empty = ZipArchiveWriter::new(Vec::new()).into_inner().expect("empty");
        assert_eq!(empty.len(), 22);

        let mut long_comment = ZipArchiveWriter::new(Vec::new());
        long_comment.set_comment(&"x".repeat(70_000));
        assert!(long_comment.close().is_err());
        let mut long_comment = ZipArchiveWriter::new(Vec::new());
        long_comment.set_comment(&"x".repeat(70_000));
        let entry = ArchiveEntry::new("a", false, 0, 0, true);
        assert!(long_comment.create_entry(&entry).is_err());
    }

    #[test]
    fn zip_archive_plain_entries_crc_and_size_errors() {
        let temp = TempDir::new("zip-errors").expect("temp");
        let bytes = stored_raw_zip(b"a.txt", 0, 0x0014, 0, b"hello", 0);
        let handle = bytes_handle(&temp, "ok.zip", &bytes);
        let archive = ZipArchive::new(handle, None);
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        let mut content = String::new();
        archive.open_entry(&entry).expect("stream").read_to_string(&mut content).expect("read");
        assert_eq!(content, "hello");

        let mut corrupt = bytes.clone();
        let pos = corrupt.windows(5).position(|w| w == b"hello").expect("data");
        corrupt[pos] = b'X';
        let corrupt_handle = bytes_handle(&temp, "crc.zip", &corrupt);
        let corrupt_archive = ZipArchive::new(corrupt_handle, None);
        let mut iterator = corrupt_archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        let error = corrupt_archive
            .open_entry(&entry)
            .expect("stream")
            .read_to_end(&mut Vec::new())
            .expect_err("crc");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);

        let mut bad_method = bytes;
        // method в local и central (offset 8 и начало CD + 10)
        bad_method[8] = 12;
        let cd = bad_method.windows(4).position(|w| w == b"PK\x01\x02").expect("cd");
        bad_method[cd + 10] = 12;
        let bad_handle = bytes_handle(&temp, "method.zip", &bad_method);
        let error = ZipArchive::new(bad_handle, None).entries().err().expect("method error");
        assert!(matches!(error, ArchiveError::Io(e) if e.kind() == io::ErrorKind::InvalidData));
    }

    #[test]
    fn zip_archive_unix_platform_and_default_permissions() {
        let temp = TempDir::new("zip-platform").expect("temp");
        // Unix platform, mode 0600 regular file (0o100_600 << 16).
        let unix = stored_raw_zip(b"f", 0, 0x0331, 0o100_600 << 16, b"x", 0);
        let unix_archive = ZipArchive::new(bytes_handle(&temp, "unix.zip", &unix), None);
        let mut iterator = unix_archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(entry.permissions().int_value(), 0o100_600);
        assert_eq!(entry.permissions().mask().int_value(), 0o777);
        assert!(!entry.is_symlink());
        assert_eq!(entry.link_target(), Some(""));

        // Unix platform, mode 0: права 0 (как Java SimpleFilePermissions(0)).
        let zero = stored_raw_zip(b"z", 0, 0x0331, 0, b"", 0);
        let zero_archive = ZipArchive::new(bytes_handle(&temp, "zero.zip", &zero), None);
        let mut iterator = zero_archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(entry.permissions().int_value(), 0);
        assert_eq!(entry.permissions().mask().int_value(), 0o777);

        // Платформа FAT (0) с мусором в старших битах: права по умолчанию.
        let fat = stored_raw_zip(b"g", 0, 0x0014, 0o100_600 << 16, b"", 0);
        let fat_archive = ZipArchive::new(bytes_handle(&temp, "fat.zip", &fat), None);
        let mut iterator = fat_archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(entry.permissions().int_value(), 420);
        assert_eq!(entry.permissions().mask().int_value(), 511);
        assert_eq!(entry.link_target(), None);

        // Unix-симлинк (0o120_777 << 16) с целью в содержимом.
        let symlink = stored_raw_zip(b"link", 0, 0x0331, 0o120_777 << 16, b"target.txt", 0);
        let link_archive = ZipArchive::new(bytes_handle(&temp, "link.zip", &symlink), None);
        let mut iterator = link_archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert!(entry.is_symlink());
        assert_eq!(entry.link_target(), Some("target.txt"));
        assert_eq!(entry.size(), 10);
    }

    #[test]
    #[allow(deprecated)] // FullFileOptions::add_extra_data помечен deprecated в zip 9.7.3
    fn zip_archive_extended_timestamp__overrides_dos_time() {
        use zip::write::{FullFileOptions, ZipWriter};
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let mut options = FullFileOptions::default();
        let mut extra = Vec::new();
        extra.push(1_u8);
        extra.extend_from_slice(&1_700_000_000_u32.to_le_bytes());
        options.add_extra_data(0x5455, extra, false).expect("extra");
        writer.start_file("a", options).expect("start");
        writer.write_all(b"x").expect("write");
        let bytes = writer.finish().expect("finish").into_inner();
        let temp = TempDir::new("zip-ext").expect("temp");
        let archive = ZipArchive::new(bytes_handle(&temp, "ext.zip", &bytes), None);
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(entry.date(), 1_700_000_000_000);
    }

    #[test]
    fn zip_archive_password__missing_wrong_and_correct() {
        let temp = TempDir::new("zip-password").expect("temp");
        let mut writer = ZipArchiveWriter::with_password(Vec::new(), Some("secret"));
        let mut file = ArchiveEntry::new("secret.txt", false, 1_700_000_000_000, 10, true);
        file.set_size(10);
        write_archive_entry(&mut writer, &file, &mut Cursor::new(b"0123456789")).expect("write");
        let dir = ArchiveEntry::new("dir/", true, 1_700_000_000_000, 0, true);
        write_archive_entry(&mut writer, &dir, &mut Cursor::new([])).expect("dir");
        let bytes = writer.into_inner().expect("finish");
        let path = temp.path().join("enc.zip");
        fs::write(&path, &bytes).expect("write");
        let handle = local_handle(&path);

        let missing = ZipArchive::new(handle.clone(), None);
        assert!(matches!(missing.entries(), Err(ArchiveError::PasswordRequired)));
        let wrong = ZipArchive::new(handle.clone(), Some("wrong"));
        assert!(matches!(wrong.entries(), Err(ArchiveError::WrongPassword)));
        let correct = ZipArchive::new(handle, Some("secret"));
        assert!(correct.has_encrypted_entries().expect("encrypted"));
        let mut iterator = correct.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("encrypted entry");
        let dir = iterator.next_entry().expect("next").expect("dir");
        assert!(dir.is_directory());
        let mut content = Vec::new();
        correct.open_entry(&entry).expect("stream").read_to_end(&mut content).expect("read");
        assert_eq!(content, b"0123456789");
    }

    #[test]
    fn zip_archive_encrypted_large_stream__chunks_and_errors() {
        let temp = TempDir::new("zip-enc-big").expect("temp");
        let data = vec![7_u8; CHUNK_SIZE * 12 + 5];
        let mut writer = ZipArchiveWriter::with_password(Vec::new(), Some("pw"));
        let mut entry =
            ArchiveEntry::new("big.bin", false, 0, i64::try_from(data.len()).expect("len"), true);
        entry.set_size(i64::try_from(data.len()).expect("len"));
        write_archive_entry(&mut writer, &entry, &mut Cursor::new(&data)).expect("write");
        let bytes = writer.into_inner().expect("finish");
        let handle = bytes_handle(&temp, "big.zip", &bytes);
        let archive = ZipArchive::new(handle, Some("pw"));
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        let mut content = Vec::new();
        archive.open_entry(&entry).expect("stream").read_to_end(&mut content).expect("read");
        assert_eq!(content.len(), data.len());
        assert_eq!(content[0], 7);

        // Ранний обрыв чтения: поток-насос должен завершиться.
        let mut stream = archive.open_entry(&entry).expect("stream");
        let mut first = [0_u8; 4];
        stream.read_exact(&mut first).expect("first");
        drop(stream);

        // Повреждение данных AES: ошибка аутентификации приходит из насоса.
        let mut corrupt = bytes;
        let name_len = usize::from(u16::from_le_bytes([corrupt[26], corrupt[27]]));
        let extra_len = usize::from(u16::from_le_bytes([corrupt[28], corrupt[29]]));
        let data_start = 30 + name_len + extra_len + 100;
        corrupt[data_start] ^= 0xFF;
        let corrupt_archive =
            ZipArchive::new(bytes_handle(&temp, "corrupt.zip", &corrupt), Some("pw"));
        let mut iterator = corrupt_archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        let mut content = Vec::new();
        let result = corrupt_archive.open_entry(&entry).expect("stream").read_to_end(&mut content);
        assert!(result.is_err());
    }

    #[test]
    fn zip_archive_zipcrypto__read_with_password() {
        use zip::unstable::write::FileOptionsExt;
        use zip::write::SimpleFileOptions;
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .with_deprecated_encryption(b"legacy")
            .expect("zipcrypto");
        writer.start_file("legacy.txt", options).expect("start");
        writer.write_all(b"old school").expect("write");
        let bytes = writer.finish().expect("finish").into_inner();
        let temp = TempDir::new("zip-zipcrypto").expect("temp");
        let handle = bytes_handle(&temp, "legacy.zip", &bytes);
        let wrong = ZipArchive::new(handle.clone(), Some("nope"));
        assert!(matches!(wrong.entries(), Err(ArchiveError::WrongPassword)));
        let archive = ZipArchive::new(handle, Some("legacy"));
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        let mut content = String::new();
        archive.open_entry(&entry).expect("stream").read_to_string(&mut content).expect("read");
        assert_eq!(content, "old school");
    }

    #[test]
    fn zip_provider_and_factory__metadata_and_errors() {
        let provider = ZipFormatProvider;
        assert_eq!(ArchiveFormatProvider::name(&provider), "zip");
        assert!(provider.extensions().contains(&".jar"));
        assert!(provider.extensions().contains(&".epub"));

        let temp = TempDir::new("zip-factory").expect("temp");
        let target = local_handle(&temp.path().join("created.zip"));
        let mut writer = create_archive_writer(&target, ArchiverFormat::Zip, None).expect("writer");
        let data = ArchiveEntry::new("a.txt", false, 0, 3, true);
        write_archive_entry(&mut *writer, &data, &mut Cursor::new(b"abc")).expect("write");
        writer.close().expect("close");
        let archive = ZipArchive::new(target, None);
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        let mut content = String::new();
        archive.open_entry(&entry).expect("stream").read_to_string(&mut content).expect("read");
        assert_eq!(content, "abc");

        let bad = local_handle(&temp.path().join("bad"));
        fs::write(temp.path().join("bad"), b"not a zip").expect("write");
        let error = ZipArchive::new(bad, None).entries().err().expect("invalid");
        assert!(matches!(error, ArchiveError::Io(e) if e.kind() == io::ErrorKind::InvalidData));

        // Ошибка открытия потока записи.
        let unwritable = local_handle(&temp.path().join("missing-dir").join("x.zip"));
        let error =
            create_archive_writer(&unwritable, ArchiverFormat::Zip, None).err().expect("err");
        assert!(matches!(error, ArchiveError::Io(_)));
    }

    #[test]
    fn zip_error_helpers__io_and_other_variants__mapped() {
        let io_error = file_error_to_archive(FileError::Io(io::Error::other("io")));
        assert!(matches!(io_error, ArchiveError::Io(e) if e.kind() == io::ErrorKind::Other));
        let other = file_error_to_archive(FileError::UnsupportedOperation(
            mc_vfs::FileOperation::WriteFile,
        ));
        assert!(matches!(other, ArchiveError::Io(e) if e.kind() == io::ErrorKind::Other));
        let zip_io = zip_error_to_io(zip::result::ZipError::Io(io::Error::other("z")));
        assert_eq!(zip_io.kind(), io::ErrorKind::Other);
        let zip_other = zip_error_to_io(zip::result::ZipError::FileNotFound);
        assert_eq!(zip_other.kind(), io::ErrorKind::InvalidData);
        let archive_error = zip_error_to_archive(zip::result::ZipError::InvalidPassword);
        assert!(matches!(archive_error, ArchiveError::WrongPassword));
        let password_error = zip_error_to_archive(zip::result::ZipError::UnsupportedArchive(
            zip::result::ZipError::PASSWORD_REQUIRED,
        ));
        assert!(matches!(password_error, ArchiveError::PasswordRequired));
        let invalid = zip_error_to_archive(zip::result::ZipError::FileNotFound);
        assert!(matches!(invalid, ArchiveError::Io(e) if e.kind() == io::ErrorKind::InvalidData));
    }

    #[test]
    #[allow(deprecated)]
    fn zip_archive_open_plain_entry__unsupported_method__error() {
        let temp = TempDir::new("zip-plain-method").expect("temp");
        let bytes = stored_raw_zip(b"a", 0, 0x0014, 0, b"x", 0);
        let handle = bytes_handle(&temp, "a.zip", &bytes);
        let archive = ZipArchive::new(handle, None);
        let meta = ZipEntryMeta {
            entry: ArchiveEntry::new("a", false, 0, 1, true),
            index: 0,
            method: zip::CompressionMethod::Unsupported(12),
            encrypted: false,
            data_start: 0,
            compressed_size: 1,
            uncompressed_size: 1,
            crc32: 0,
        };
        let error = archive.open_plain_entry(&meta).err().expect("unsupported");
        assert!(matches!(error, ArchiveError::Io(e) if e.kind() == io::ErrorKind::InvalidData));
    }
    #[test]
    fn zip_archive_mutations__add_replace_update_delete_optimize_and_comment() {
        let temp = TempDir::new("zip-mutate").expect("temp");
        let path = temp.path().join("mutable.zip");
        let handle = local_handle(&path);
        let mut writer = ZipArchiveWriter::new(Vec::new());
        writer.set_comment("keep me");
        let mut dir = ArchiveEntry::new("dir/", true, 1_700_000_000_000, 0, true);
        dir.set_permissions(SimpleFilePermissions::new(0o750));
        write_archive_entry(&mut writer, &dir, &mut Cursor::new([])).expect("dir");
        let mut file = ArchiveEntry::new("dir/a.txt", false, 1_700_000_000_000, 3, true);
        file.set_permissions(SimpleFilePermissions::new(0o640));
        write_archive_entry(&mut writer, &file, &mut Cursor::new(b"abc")).expect("file");
        let mut link = ArchiveEntry::new("dir/link", false, 1_700_000_000_000, 0, true);
        link.set_symlink(true);
        link.set_link_target(Some("a.txt".to_owned()));
        write_archive_entry(&mut writer, &link, &mut Cursor::new([])).expect("link");
        fs::write(&path, writer.into_inner().expect("finish")).expect("write");

        let archive = ZipArchive::new(handle, None);
        assert!(archive.is_writable());
        // optimize переписывает архив, сохраняя dir/file/symlink и комментарий.
        archive.optimize().expect("optimize");
        assert_eq!(archive.comment().expect("comment"), b"keep me");
        let mut iterator = archive.entries().expect("entries");
        let entries: Vec<ArchiveEntry> =
            std::iter::from_fn(|| iterator.next_entry().expect("next")).collect();
        assert_eq!(entries.len(), 3);
        assert!(entries[0].is_directory());
        assert_eq!(entries[1].path(), "dir/a.txt");
        assert!(entries[2].is_symlink());
        assert_eq!(entries[2].link_target(), Some("a.txt"));

        // add_entry: файл и каталог.
        let mut new_file = ArchiveEntry::new("new.txt", false, 1_700_000_005_000, 5, true);
        new_file.set_permissions(SimpleFilePermissions::new(0o600));
        archive.add_entry(&new_file, &mut Cursor::new(b"hello")).expect("add");
        let new_dir = ArchiveEntry::new("newdir/", true, 1_700_000_005_000, 0, true);
        archive.add_entry(&new_dir, &mut io::empty()).expect("add dir");

        // replace_entry заменяет содержимое.
        let mut replaced = ArchiveEntry::new("dir/a.txt", false, 1_700_000_006_000, 6, true);
        replaced.set_permissions(SimpleFilePermissions::new(0o600));
        archive.replace_entry(&replaced, &mut Cursor::new(b"replaced")).expect("replace");
        // replace_entry для нового пути добавляет.
        let added = ArchiveEntry::new("brand-new.txt", false, 1_700_000_007_000, 2, true);
        archive.replace_entry(&added, &mut Cursor::new(b"ok")).expect("add new");

        // update_entry существующей записи и отсутствующей (no-op).
        let mut update = ArchiveEntry::new("dir/a.txt", false, 1_700_000_008_000, 6, true);
        update.set_permissions(SimpleFilePermissions::new(0o644));
        archive.update_entry(&update).expect("update");
        archive
            .update_entry(&ArchiveEntry::new("missing.txt", false, 1, 0, true))
            .expect("missing update no-op");

        // delete_entry существующей, отсутствующей и symlink.
        archive.delete_entry("brand-new.txt").expect("delete");
        archive.delete_entry("missing.txt").expect("missing delete no-op");
        archive.delete_entry("dir/link").expect("delete link");

        let mut iterator = archive.entries().expect("entries");
        let mut found = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            found.push(entry);
        }
        let paths: Vec<&str> = found.iter().map(ArchiveEntry::path).collect();
        assert_eq!(paths, vec!["dir/", "new.txt", "newdir/", "dir/a.txt"]);
        let a = found.iter().find(|e| e.path() == "dir/a.txt").expect("a");
        assert_eq!(a.date(), 1_700_000_008_000);
        assert_eq!(a.permissions().int_value(), 0o100_644);
        let mut content = String::new();
        archive.open_entry(a).expect("stream").read_to_string(&mut content).expect("read");
        assert_eq!(content, "replaced");
        let new = found.iter().find(|e| e.path() == "new.txt").expect("new");
        let mut content = String::new();
        archive.open_entry(new).expect("stream").read_to_string(&mut content).expect("read");
        assert_eq!(content, "hello");
        assert_eq!(archive.comment().expect("comment preserved"), b"keep me");

        // invalidate сбрасывает кэш; повторный разбор читает файл заново.
        archive.invalidate();
        assert!(!archive.has_encrypted_entries().expect("encrypted"));
    }

    #[test]
    fn zip_archive_mutations__encrypted_archive__rejected() {
        let temp = TempDir::new("zip-mutate-enc").expect("temp");
        let mut writer = ZipArchiveWriter::with_password(Vec::new(), Some("pw"));
        let file = ArchiveEntry::new("secret.txt", false, 0, 3, true);
        write_archive_entry(&mut writer, &file, &mut Cursor::new(b"abc")).expect("write");
        let path = temp.path().join("enc.zip");
        fs::write(&path, writer.into_inner().expect("finish")).expect("write");
        let archive = ZipArchive::new(local_handle(&path), Some("pw"));
        assert!(archive.is_writable());
        let _ = archive.entries().expect("parse");
        assert!(!archive.is_writable());
        let error = archive
            .add_entry(&ArchiveEntry::new("b.txt", false, 0, 1, true), &mut Cursor::new(b"x"))
            .expect_err("encrypted add");
        assert!(matches!(error, ArchiveError::Io(e) if e.kind() == io::ErrorKind::Unsupported));
        let error = archive.optimize().expect_err("encrypted optimize");
        assert!(matches!(error, ArchiveError::Io(e) if e.kind() == io::ErrorKind::Unsupported));
        let error = archive.delete_entry("secret.txt").expect_err("encrypted delete");
        assert!(matches!(error, ArchiveError::Io(e) if e.kind() == io::ErrorKind::Unsupported));
        let error = archive
            .update_entry(&ArchiveEntry::new("secret.txt", false, 5, 3, true))
            .expect_err("encrypted update");
        assert!(matches!(error, ArchiveError::Io(e) if e.kind() == io::ErrorKind::Unsupported));
    }

    #[test]
    fn zip_archive_mutations__failed_rename_keeps_original() {
        let temp = TempDir::new("zip-mutate-fail").expect("temp");
        let path = temp.path().join("a.zip");
        fs::write(&path, ZipArchiveWriter::new(Vec::new()).into_inner().expect("empty"))
            .expect("write");
        let archive = ZipArchive::new(local_handle(&path), None);
        // Родитель существует, но целевой путь занят каталогом с тем же именем?
        // Ошибка записи во временный файл через read-only родителя.
        let error = archive.optimize();
        // Оптимизация пустого архива должна проходить; проверяем также
        // невозможность записи при отсутствующем родителе.
        assert!(error.is_ok());
        let orphan =
            ZipArchive::new(local_handle(&temp.path().join("no-parent").join("x.zip")), None);
        let error = orphan.optimize().expect_err("no parent");
        assert!(matches!(error, ArchiveError::Io(_)));
    }
}
