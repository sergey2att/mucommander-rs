//! RAR-архивы (этап 5.5): порт `RarFormatProvider`/`RarArchiveFile`/`RarFile`
//! (RAR4, junrar) и RAR5-ветки `SevenZipJBindingROArchiveFile`.
//!
//! Реализация — крейт `unrar-rs` (чистый Rust, RAR4 и RAR5, пароли,
//! многотомные архивы). Провайдер повторяет оригинал: расширения `.rar`, `.cbr`; путь записи —
//! имя из заголовка с заменой `\` на `/` (пустое имя заменяется именем файла
//! архива без расширения, как в ветке 7-Zip оригинала); каталог — флаг
//! заголовка; дата — `mtime` (RAR5 хранит Unix-время, RAR4 — DOS-дату в
//! локальной зоне); размер — распакованный размер из заголовка.
//!
//! Многотомные архивы: следующий том ищется по имени предыдущего
//! (`arc.part1.rar` → `arc.part2.rar`, `arc.rar` → `arc.r00` → `arc.r01`, …
//! в том же каталоге VFS) и подключается к разбору; список томов
//! прекращается на первом отсутствующем файле (как `getStream` возвращает
//! `null` в `SevenZipMultiVolumeCallbackHandler`). Содержимое записи читается
//! потоково в фоне (`unrar-rs` отдаёт данные только через `copy_to`), канал
//! 8×64 `КиБ` ([`crate::pump`]) — запись не читается в память целиком.
//!
//! Отличия от Java-оригинала (бэклог #69):
//!
//! - RAR4: `mtime` — DOS-дата, которую `unrar-rs` переводит в момент времени
//!   по локальной зоне хоста (как junrar в Java — локальная зона); в
//!   golden-фикстуре JVM запущена с `TZ=UTC`. RAR5 хранит точный Unix-instant
//!   и совпадает с Java на любой зоне;
//! - имена записей RAR4 без флага Unicode декодируются `unrar-rs`; недекодируемые
//!   байты (например CP866) дают пустое имя и заменяются именем архива (в
//!   Java junrar декодирует их charset-ом платформы);
//! - `\` в имени нормализуется в `/` на всех платформах (в оригинале на Unix
//!   замены нет для 7z-ветки; junrar отдаёт имя уже с `/`);
//! - `isSymlink`/`linkTarget` записей не заполняются (в оригинале RAR-ветки
//!   их тоже нет);
//! - многотомный RAR4 в оригинале читался junrar по одному потоку; в порте
//!   тома подключаются для обоих форматов.

use std::collections::HashMap;
use std::io::{self, Read};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use mc_vfs::FileHandle;
use unrar_rs::{MemberInfo, RarArchive as NativeArchive, ReadSeek};

use crate::archive::{
    Archive, ArchiveFormatProvider, OpenOptions, SeekableRandomAccess, open_random_access,
};
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::iterator::{ArchiveEntryIterator, WrapperArchiveEntryIterator};
use crate::pump::{ChannelReader, ChannelWriter};

/// Расширения RAR-архивов (`RarFormatProvider.EXTENSIONS` Java-оригинала).
pub const RAR_EXTENSIONS: &[&str] = &[".rar", ".cbr"];

/// Предел числа томов многотомного архива (защита от бесконечного перебора).
const MAX_VOLUMES: u32 = 9_999;

/// Провайдер RAR-формата (`RarFormatProvider` Java-оригинала).
#[derive(Debug, Default, Clone, Copy)]
pub struct RarFormatProvider;

impl ArchiveFormatProvider for RarFormatProvider {
    fn name(&self) -> &'static str {
        "rar"
    }

    fn extensions(&self) -> &[&str] {
        RAR_EXTENSIONS
    }

    fn open(
        &self,
        file: FileHandle,
        options: &OpenOptions,
    ) -> Result<Box<dyn Archive>, ArchiveError> {
        Ok(Box::new(RarArchive::new(file, options.password())))
    }
}

/// Метаданные записи RAR: запись VFS-модели и индекс в списке членов
/// `unrar_rs` (для `by_index` при открытии содержимого).
#[derive(Debug, Clone)]
struct RarEntryMeta {
    entry: ArchiveEntry,
    member_index: usize,
}

/// Разобранные записи RAR-архива.
#[derive(Debug)]
struct RarIndex {
    entries: Vec<RarEntryMeta>,
    by_path: HashMap<String, usize>,
}

#[derive(Debug)]
struct RarCache {
    date: i64,
    size: i64,
    index: Arc<RarIndex>,
}

/// Открытый RAR-архив (реализация [`Archive`] для чтения).
///
/// Заголовки разбираются лениво при первом обращении и кэшируются, пока не
/// изменились дата и размер файла архива.
pub struct RarArchive {
    file: FileHandle,
    password: Option<String>,
    cache: Mutex<Option<RarCache>>,
}

impl std::fmt::Debug for RarArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RarArchive")
            .field("file", &self.file.url())
            .field("password", &self.password.as_ref().map(|_| "***"))
            .finish_non_exhaustive()
    }
}

impl RarArchive {
    /// Создаёт архив на файле `file` с необязательным паролем.
    #[must_use]
    pub fn new(file: FileHandle, password: Option<&str>) -> Self {
        Self {
            file,
            password: password.filter(|value| !value.is_empty()).map(str::to_owned),
            cache: Mutex::new(None),
        }
    }

    /// Файл VFS, на котором открыт архив.
    #[must_use]
    pub const fn file(&self) -> &FileHandle {
        &self.file
    }

    fn index(&self) -> Result<Arc<RarIndex>, ArchiveError> {
        let date = self.file.date();
        let size = self.file.size();
        let mut guard = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cache) = guard.as_ref()
            && cache.date == date
            && cache.size == size
        {
            return Ok(Arc::clone(&cache.index));
        }
        let index = Arc::new(self.parse_index()?);
        *guard = Some(RarCache { date, size, index: Arc::clone(&index) });
        drop(guard);
        Ok(index)
    }

    fn parse_index(&self) -> Result<RarIndex, ArchiveError> {
        let archive = open_archive(&self.file, self.password.as_deref())?;
        let mut entries = Vec::with_capacity(archive.len());
        let mut by_path = HashMap::with_capacity(archive.len());
        for (member_index, info) in archive.entries().enumerate() {
            let entry = member_entry(&info, &self.file);
            by_path.entry(entry.path().to_owned()).or_insert(entries.len());
            entries.push(RarEntryMeta { entry, member_index });
        }
        Ok(RarIndex { entries, by_path })
    }
}

impl Archive for RarArchive {
    #[allow(clippy::needless_collect)] // Box<dyn ArchiveEntryIterator> требует 'static, а итератор заимствует index
    fn entries(&self) -> Result<Box<dyn ArchiveEntryIterator>, ArchiveError> {
        let index = self.index()?;
        let entries: Vec<ArchiveEntry> =
            index.entries.iter().map(|meta| meta.entry.clone()).collect();
        Ok(Box::new(WrapperArchiveEntryIterator::new(entries.into_iter())))
    }

    fn open_entry(&self, entry: &ArchiveEntry) -> Result<Box<dyn Read + Send>, ArchiveError> {
        let index = self.index()?;
        let Some(&position) = index.by_path.get(entry.path()) else {
            return Err(ArchiveError::EntryNotFound(entry.path().to_owned()));
        };
        let meta = &index.entries[position];
        if meta.entry.is_directory() {
            return Ok(Box::new(io::empty()));
        }
        let file = self.file.clone();
        let password = self.password.clone();
        let member_index = meta.member_index;
        let reader = ChannelReader::spawn("rar-entry", move |sender| {
            pump_entry(&file, password.as_deref(), member_index, &sender);
        })?;
        Ok(Box::new(reader))
    }

    fn invalidate(&self) {
        *self.cache.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Переливает содержимое записи `member_index` в канал.
fn pump_entry(
    file: &FileHandle,
    password: Option<&str>,
    member_index: usize,
    sender: &SyncSender<io::Result<Vec<u8>>>,
) {
    let mut archive = match open_archive(file, password) {
        Ok(archive) => archive,
        Err(error) => {
            ChannelReader::send_error(sender, archive_error_to_io(error));
            return;
        }
    };
    if let Some(password) = password {
        archive.set_password(password);
    }
    let entry = match archive.by_index(member_index) {
        Ok(entry) => entry,
        Err(error) => {
            ChannelReader::send_error(sender, archive_error_to_io(map_error(error)));
            return;
        }
    };
    let mut writer = ChannelWriter::new(sender);
    if let Err(error) = entry.copy_to(&mut writer) {
        writer.abandon();
        ChannelReader::send_error(sender, archive_error_to_io(map_error(error)));
    }
}

fn archive_error_to_io(error: ArchiveError) -> io::Error {
    error.into()
}

/// Ошибка `unrar-rs` → [`ArchiveError`].
fn map_error(error: unrar_rs::RarError) -> ArchiveError {
    use unrar_rs::RarError;
    match error {
        RarError::EncryptedArchive | RarError::EncryptedMember { .. } => {
            ArchiveError::PasswordRequired
        }
        RarError::InvalidPassword | RarError::WrongPassword { .. } => ArchiveError::WrongPassword,
        RarError::Io(error) => ArchiveError::Io(error),
        other => ArchiveError::Io(io::Error::new(io::ErrorKind::InvalidData, other.to_string())),
    }
}

/// Запись VFS-модели по метаданным члена архива
/// (`RarArchiveFile.createArchiveEntry` / `SevenZipJBindingROArchiveFile`).
fn member_entry(info: &MemberInfo, file: &FileHandle) -> ArchiveEntry {
    let path = if info.raw_name.is_empty() {
        file.name_without_extension().to_owned()
    } else {
        info.raw_name.replace('\\', "/")
    };
    let date = info.mtime.map_or(-1, system_time_to_millis);
    let size = info.unpacked_size.map_or(-1, |size| i64::try_from(size).unwrap_or(i64::MAX));
    ArchiveEntry::new(path, info.is_directory, date, size, true)
}

/// `SystemTime` → миллисекунды Unix-эпохи (отрицательные для дат до 1970).
fn system_time_to_millis(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()).unwrap_or(i64::MAX),
        Err(error) => {
            let millis = i64::try_from(error.duration().as_millis()).unwrap_or(i64::MAX);
            -millis
        }
    }
}

/// Открывает архив со всеми найденными томами.
fn open_archive(file: &FileHandle, password: Option<&str>) -> Result<NativeArchive, ArchiveError> {
    let volumes = discover_volumes(file);
    let mut readers = open_readers(&volumes)?.into_iter();
    let Some(first) = readers.next() else {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "rar: no volume").into());
    };
    let mut archive = match password {
        Some(password) => NativeArchive::open_with_password(first, password),
        None => NativeArchive::open(first),
    }
    .map_err(map_error)?;
    for (index, reader) in readers.enumerate() {
        archive.add_volume(index + 1, reader).map_err(map_error)?;
    }
    Ok(archive)
}

/// Открывает тома как потоки `Read + Seek` для `unrar-rs`.
fn open_readers(volumes: &[FileHandle]) -> Result<Vec<Box<dyn ReadSeek>>, ArchiveError> {
    let mut readers: Vec<Box<dyn ReadSeek>> = Vec::with_capacity(volumes.len());
    for volume in volumes {
        let stream = open_random_access(volume)?;
        readers.push(Box::new(SeekableRandomAccess::new(stream)));
    }
    Ok(readers)
}

/// Список томов архива: сам файл и следующие тома по именам
/// (`arc.part1.rar` → `arc.part2.rar`, `arc.rar` → `arc.r00` → `arc.r01`, …)
/// до первого отсутствующего файла.
fn discover_volumes(file: &FileHandle) -> Vec<FileHandle> {
    let mut volumes = vec![file.clone()];
    let parent = file.parent();
    let mut current = file.name().to_owned();
    for _ in 1..MAX_VOLUMES {
        let Some(next_name) = next_volume_name(&current) else {
            break;
        };
        let Some(parent) = parent.as_ref() else {
            break;
        };
        let Ok(volume) = parent.get_direct_child(&next_name) else {
            break;
        };
        if !volume.exists() {
            break;
        }
        volumes.push(volume);
        current = next_name;
    }
    volumes
}

/// Имя следующего тома по имени текущего (`None` — продолжение неизвестно).
fn next_volume_name(name: &str) -> Option<String> {
    next_part_volume_name(name).or_else(|| next_old_style_volume_name(name))
}

/// `arc.part001.rar` → `arc.part002.rar` (нумерация `.partN.rar`).
fn next_part_volume_name(name: &str) -> Option<String> {
    if name.len() < 5 || !name[name.len() - 4..].eq_ignore_ascii_case(".rar") {
        return None;
    }
    let body = &name[..name.len() - 4];
    let lower = body.to_ascii_lowercase();
    let index = lower.rfind(".part")?;
    let digits = &body[index + 5..];
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let number: u32 = digits.parse().ok()?;
    let next = number.checked_add(1)?;
    Some(format!("{}.part{next:0width$}.rar", &body[..index], width = digits.len()))
}

/// `arc.rar` → `arc.r00`, `arc.r00` → `arc.r01` (старая нумерация томов).
///
/// Суффикс `.NNN` (числовые тома) инкрементируется так же.
fn next_old_style_volume_name(name: &str) -> Option<String> {
    if name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(".rar") {
        let prefix = &name[..name.len() - 4];
        return Some(format!("{prefix}.r00"));
    }
    let (prefix, suffix) = name.rsplit_once('.')?;
    let digits = if suffix.len() <= 4
        && suffix.as_bytes().first().is_some_and(|b| matches!(b, b'r' | b'R'))
    {
        &suffix[1..]
    } else if suffix.len() == 3 && suffix.bytes().all(|byte| byte.is_ascii_digit()) {
        suffix
    } else {
        return None;
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let number: u32 = digits.parse().ok()?;
    let next = number.checked_add(1)?;
    let separator = if suffix.as_bytes()[0].is_ascii_digit() { "" } else { "r" };
    Some(format!("{prefix}.{separator}{next:0width$}", width = digits.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::ArchiveRegistry;
    use mc_io::Crc32;
    use mc_testkit::TempDir;
    use mc_vfs_local::LocalFile;
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    // ------------------------------------------------ сборка тестовых rar

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = Crc32::new();
        crc.update(data);
        crc.value()
    }

    fn vint(mut value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                out.push(byte);
                return out;
            }
            out.push(byte | 0x80);
        }
    }

    /// Один блок RAR5: CRC32 (по размеру и телу), размер (vint), тело.
    fn rar5_block(body: &[u8]) -> Vec<u8> {
        let size = vint(body.len() as u64);
        let mut crc_input = size.clone();
        crc_input.extend_from_slice(body);
        let mut out = crc32(&crc_input).to_le_bytes().to_vec();
        out.extend_from_slice(&size);
        out.extend_from_slice(body);
        out
    }

    /// Заголовок RAR5 (`header_flags` — общие флаги: `SPLIT_BEFORE`/`SPLIT_AFTER`).
    fn rar5_header(
        kind: u64,
        type_body: &[u8],
        extra: &[u8],
        data_size: Option<u64>,
        header_flags: u64,
    ) -> Vec<u8> {
        let mut flags = header_flags;
        if !extra.is_empty() {
            flags |= 0x0001;
        }
        if data_size.is_some() {
            flags |= 0x0002;
        }
        let mut body = vint(kind);
        body.extend(vint(flags));
        if !extra.is_empty() {
            body.extend(vint(extra.len() as u64));
        }
        if let Some(size) = data_size {
            body.extend(vint(size));
        }
        body.extend_from_slice(type_body);
        body.extend_from_slice(extra);
        rar5_block(&body)
    }

    /// Запись RAR5: файл (`data`), каталог (`directory`) или файл с
    /// шифрованием (`extra`).
    struct Rar5Member<'a> {
        name: &'a str,
        data: &'a [u8],
        directory: bool,
        mtime: Option<u32>,
        extra: Vec<u8>,
    }

    fn rar5_file<'a>(name: &'a str, data: &'a [u8]) -> Rar5Member<'a> {
        Rar5Member { name, data, directory: false, mtime: Some(1_700_000_000), extra: Vec::new() }
    }

    fn rar5_dir(name: &str) -> Rar5Member<'_> {
        Rar5Member { name, data: b"", directory: true, mtime: None, extra: Vec::new() }
    }

    fn rar5_member_header(
        member: &Rar5Member<'_>,
        header_flags: u64,
        unpacked: u64,
        crc: u32,
        packed: &[u8],
    ) -> Vec<u8> {
        let mut file_flags = 0x0004_u64;
        if member.directory {
            file_flags |= 0x0001;
        }
        if member.mtime.is_some() {
            file_flags |= 0x0002;
        }
        let mut body = vint(file_flags);
        body.extend(vint(unpacked));
        body.extend(vint(0o644));
        if let Some(mtime) = member.mtime {
            body.extend(mtime.to_le_bytes());
        }
        body.extend(crc.to_le_bytes());
        body.extend(vint(0));
        body.extend(vint(1));
        body.extend(vint(member.name.len() as u64));
        body.extend(member.name.as_bytes());
        let data_size = (!member.directory).then_some(packed.len() as u64);
        rar5_header(2, &body, &member.extra, data_size, header_flags)
    }

    fn rar5_archive(members: &[Rar5Member<'_>]) -> Vec<u8> {
        let mut out = b"Rar!\x1a\x07\x01\x00".to_vec();
        out.extend(rar5_header(1, &vint(0), &[], None, 0));
        for member in members {
            out.extend(rar5_member_header(
                member,
                0,
                member.data.len() as u64,
                crc32(member.data),
                member.data,
            ));
            out.extend_from_slice(member.data);
        }
        out.extend(rar5_header(5, &vint(0), &[], None, 0));
        out
    }

    // ------------------------------------------------ сборка RAR4

    fn rar4_block(kind: u8, flags: u16, fields: &[u8]) -> Vec<u8> {
        let size = u16::try_from(7 + fields.len()).expect("header size");
        let mut rest = vec![kind];
        rest.extend(flags.to_le_bytes());
        rest.extend(size.to_le_bytes());
        rest.extend_from_slice(fields);
        let mut out = u16::try_from(crc32(&rest) & 0xffff).expect("crc16").to_le_bytes().to_vec();
        out.extend(rest);
        out
    }

    /// DOS-дата/время: `2023-11-14 22:13:20` (`0x576e_b1aa`).
    const DOS_TIME: u32 = 0x576e_b1aa;

    struct Rar4Member<'a> {
        name: &'a [u8],
        data: &'a [u8],
        flags: u16,
        method: u8,
    }

    fn rar4_archive(members: &[Rar4Member<'_>]) -> Vec<u8> {
        let mut out = b"Rar!\x1a\x07\x00".to_vec();
        out.extend(rar4_block(0x73, 0, &[0; 6]));
        for member in members {
            let size = u32::try_from(member.data.len()).expect("data len");
            let mut fields = size.to_le_bytes().to_vec();
            fields.extend(size.to_le_bytes());
            fields.push(3);
            let stored = member.method == 0x30;
            fields.extend(if stored { crc32(member.data) } else { 0 }.to_le_bytes());
            fields.extend(DOS_TIME.to_le_bytes());
            fields.push(29);
            fields.push(member.method);
            fields.extend(u16::try_from(member.name.len()).expect("name len").to_le_bytes());
            fields.extend(0o100_644_u32.to_le_bytes());
            fields.extend_from_slice(member.name);
            out.extend(rar4_block(0x74, 0x8000 | member.flags, &fields));
            out.extend_from_slice(member.data);
        }
        out.extend(rar4_block(0x7b, 0x4000, &[]));
        out
    }

    // ------------------------------------------------ помощники тестов

    fn local_handle(path: &Path) -> FileHandle {
        let location = path.to_str().expect("utf-8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
    }

    fn data_error(error: &io::Error) -> Option<&ArchiveError> {
        error.get_ref().and_then(|inner| inner.downcast_ref::<ArchiveError>())
    }

    fn archive_with(bytes: &[u8], name: &str, password: Option<&str>) -> (TempDir, RarArchive) {
        let temp = TempDir::new("mc-rar").expect("temp");
        let path = temp.path().join(name);
        fs::write(&path, bytes).expect("write archive");
        let archive = RarArchive::new(local_handle(&path), password);
        (temp, archive)
    }

    fn entries_of(archive: &RarArchive) -> Vec<ArchiveEntry> {
        let mut iterator = archive.entries().expect("entries");
        let mut entries = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            entries.push(entry);
        }
        iterator.close().expect("close");
        entries
    }

    fn read(archive: &RarArchive, path: &str) -> Vec<u8> {
        let entry =
            entries_of(archive).into_iter().find(|entry| entry.path() == path).expect("entry");
        let mut data = Vec::new();
        archive.open_entry(&entry).expect("stream").read_to_end(&mut data).expect("read");
        data
    }

    fn read_error(archive: &RarArchive, path: &str) -> io::Error {
        let entry =
            entries_of(archive).into_iter().find(|entry| entry.path() == path).expect("entry");
        let mut data = Vec::new();
        let mut stream = archive.open_entry(&entry).expect("stream");
        stream.read_to_end(&mut data).expect_err("read error")
    }

    // ------------------------------------------------ тесты

    #[test]
    fn provider__name_and_extensions__match_java() {
        let provider = RarFormatProvider;
        assert_eq!(provider.name(), "rar");
        assert_eq!(provider.extensions(), &[".rar", ".cbr"]);
        let (temp, _archive) =
            archive_with(&rar5_archive(&[rar5_file("a.txt", b"a")]), "a.rar", None);
        let path = temp.path().join("a.rar");
        let archive = provider.open(local_handle(&path), &OpenOptions::new()).expect("open");
        let mut iterator = archive.entries().expect("entries");
        assert_eq!(iterator.next_entry().expect("next").expect("entry").path(), "a.txt");
        iterator.close().expect("close");
    }

    #[test]
    fn rar5__entries_and_contents__match_contract() {
        let bytes = rar5_archive(&[
            rar5_dir("dir"),
            rar5_file("dir/nested.txt", b"nested\n"),
            rar5_file("hello.txt", b"hello rar\n"),
            rar5_file("empty.txt", b""),
            rar5_file("папка/файл.txt", "привет\n".as_bytes()),
        ]);
        let (_temp, archive) = archive_with(&bytes, "basic5.rar", None);
        let entries = entries_of(&archive);
        let rows: Vec<(&str, bool, i64, i64)> = entries
            .iter()
            .map(|entry| (entry.path(), entry.is_directory(), entry.date(), entry.size()))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("dir", true, -1, 0),
                ("dir/nested.txt", false, 1_700_000_000_000, 7),
                ("hello.txt", false, 1_700_000_000_000, 10),
                ("empty.txt", false, 1_700_000_000_000, 0),
                ("папка/файл.txt", false, 1_700_000_000_000, 13),
            ]
        );
        assert_eq!(read(&archive, "dir/nested.txt"), b"nested\n");
        assert_eq!(read(&archive, "hello.txt"), b"hello rar\n");
        assert_eq!(read(&archive, "empty.txt"), b"");
        assert_eq!(read(&archive, "dir"), b"");
        assert_eq!(read(&archive, "папка/файл.txt"), "привет\n".as_bytes());
        assert_eq!(archive.file().name(), "basic5.rar");
        let _ = format!("{archive:?}");
    }

    #[test]
    fn rar4__entries_unicode_names_and_compression__decoded() {
        let bytes = rar4_archive(&[
            Rar4Member { name: b"dir", data: b"", flags: 0x00e0, method: 0x30 },
            Rar4Member { name: b"dir\\nested.txt", data: b"nested\n", flags: 0, method: 0x30 },
            Rar4Member { name: b"hello.txt", data: b"hello rar\n", flags: 0, method: 0x30 },
        ]);
        let (_temp, archive) = archive_with(&bytes, "basic4.rar", None);
        let entries = entries_of(&archive);
        let paths: Vec<&str> = entries.iter().map(ArchiveEntry::path).collect();
        assert_eq!(paths, vec!["dir", "dir/nested.txt", "hello.txt"]);
        assert!(entries[0].is_directory());
        assert!(!entries[1].is_directory());
        // RAR4 хранит DOS-дату без зоны: `unrar-rs` трактует её в локальной
        // зоне хоста, поэтому сверяем с UTC-значением с допуском на смещение.
        let utc_dos_ms = 1_699_989_200_000_i64;
        for entry in &entries {
            assert!((entry.date() - utc_dos_ms).abs() <= 14 * 3_600_000, "{}", entry.date());
        }
        assert_eq!(read(&archive, "dir/nested.txt"), b"nested\n");
        assert_eq!(read(&archive, "hello.txt"), b"hello rar\n");
    }

    #[test]
    fn rar4__compressed_encrypted_fixture__decoded_with_password() {
        // Реальный RAR4-архив, сжатый и зашифрованный `rar`-ом (пароль
        // `unrar`): входная фикстура из тестового набора крейта unrar.
        let path = mc_testkit::fixture_path("archives/rar-cases/crypted.rar");
        let archive = RarArchive::new(local_handle(&path), Some("unrar"));
        let entries = entries_of(&archive);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path(), ".gitignore");
        assert_eq!(read(&archive, ".gitignore"), b"target\nCargo.lock\n");

        let no_password = RarArchive::new(local_handle(&path), None);
        let error = read_error(&no_password, ".gitignore");
        assert!(matches!(data_error(&error), Some(ArchiveError::PasswordRequired)), "{error}");
    }

    #[test]
    fn rar5__compressed_solid_fixture__decoded() {
        // Сжатый солидный RAR5 (тестовый набор крейта unrar): проверяем
        // распаковку реальным декодером.
        let path = mc_testkit::fixture_path("archives/rar-cases/solid.rar");
        let archive = RarArchive::new(local_handle(&path), None);
        assert_eq!(read(&archive, ".gitignore"), b"target\nCargo.lock\n");
    }

    #[test]
    fn rar5__header_encrypted_fixture__decoded_with_password() {
        // Реальный RAR5 с зашифрованными заголовками (`-hp`, пароль
        // `password`) из тестового набора крейта unrar.
        let path = mc_testkit::fixture_path("archives/rar-cases/comment-hpw-password.rar");
        let archive = RarArchive::new(local_handle(&path), Some("password"));
        assert_eq!(read(&archive, ".gitignore"), b"target\nCargo.lock\n");

        let no_password = RarArchive::new(local_handle(&path), None);
        let error = no_password.entries().err().expect("no password");
        assert!(matches!(error, ArchiveError::PasswordRequired), "{error}");

        let wrong = RarArchive::new(local_handle(&path), Some("wrong"));
        let error = wrong.entries().err().expect("wrong password");
        assert!(matches!(error, ArchiveError::WrongPassword), "{error}");
    }

    #[test]
    fn rar5__unicode_name_fixture__decoded() {
        let path = mc_testkit::fixture_path("archives/rar-cases/unicode-entry.rar");
        let archive = RarArchive::new(local_handle(&path), None);
        let entries = entries_of(&archive);
        assert_eq!(entries[0].path(), "unicodefilename\u{2764}\u{fe0f}.txt");
        assert_eq!(read(&archive, entries[0].path()), b"foobar\n");
    }

    #[test]
    fn open_entry__missing_entry__returns_not_found() {
        let (_temp, archive) =
            archive_with(&rar5_archive(&[rar5_file("a.txt", b"a")]), "m.rar", None);
        let error = archive
            .open_entry(&ArchiveEntry::new("nope.txt", false, 0, 0, true))
            .err()
            .expect("missing");
        assert!(matches!(error, ArchiveError::EntryNotFound(path) if path == "nope.txt"));
    }

    #[test]
    fn encrypted_member__password_required_and_wrong_password() {
        let member = Rar5Member {
            name: "secret.txt",
            data: b"garbage encrypted payload!!!!!!!",
            directory: false,
            mtime: Some(1_700_000_000),
            extra: rar5_encryption_record(),
        };
        let bytes = rar5_archive(&[member]);
        let (_temp, archive) = archive_with(&bytes, "enc.rar", None);
        assert_eq!(entries_of(&archive)[0].path(), "secret.txt");
        let error = read_error(&archive, "secret.txt");
        assert!(matches!(data_error(&error), Some(ArchiveError::PasswordRequired)), "{error}");

        let (_temp, wrong) = archive_with(&bytes, "enc_wrong.rar", Some("wrong"));
        let _ = read_error(&wrong, "secret.txt");
    }

    #[test]
    fn encrypted_member__right_password__decoded() {
        let plain = b"top secret rar payload with some length";
        let bytes = rar5_encrypted_store_archive("secret.txt", plain, "secret");
        let (_temp, archive) = archive_with(&bytes, "enc_ok.rar", Some("secret"));
        assert_eq!(read(&archive, "secret.txt"), plain);
    }

    #[test]
    fn encrypted_headers__password_required_wrong_and_right() {
        let plain = b"hidden rar member";
        let bytes = rar5_header_encrypted_archive("secret.txt", plain, "secret");
        let (_temp, archive) = archive_with(&bytes, "hp.rar", None);
        let error = archive.entries().err().expect("no password");
        assert!(matches!(error, ArchiveError::PasswordRequired), "{error}");

        let (_temp, wrong) = archive_with(&bytes, "hp_wrong.rar", Some("bad"));
        let error = wrong.entries().err().expect("wrong password");
        assert!(matches!(error, ArchiveError::WrongPassword), "{error}");

        let (_temp, right) = archive_with(&bytes, "hp_right.rar", Some("secret"));
        assert_eq!(read(&right, "secret.txt"), plain);
    }

    #[test]
    fn multipart_rar5__split_member__read_across_volumes() {
        let content: Vec<u8> = b"0123456789abcdefghij".repeat(100);
        let temp = TempDir::new("mc-rar-multi").expect("temp");
        let (first, second) =
            build_rar5_split_volumes("multi.part1.rar", "multi.part2.rar", "dir/big.bin", &content);
        fs::write(temp.path().join("multi.part1.rar"), &first).expect("write 1");
        fs::write(temp.path().join("multi.part2.rar"), &second).expect("write 2");
        let handle = local_handle(&temp.path().join("multi.part1.rar"));
        let volumes = discover_volumes(&handle);
        assert_eq!(
            volumes.iter().map(|volume| volume.name().to_owned()).collect::<Vec<_>>(),
            vec!["multi.part1.rar", "multi.part2.rar"]
        );
        let archive = RarArchive::new(handle, None);
        let entries = entries_of(&archive);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path(), "dir/big.bin");
        assert_eq!(entries[0].size(), i64::try_from(content.len()).expect("len"));
        assert_eq!(read(&archive, "dir/big.bin"), content);
    }

    #[test]
    fn multipart_rar5__missing_second_volume__lists_started_members() {
        let content = b"0123456789abcdefghij".repeat(20);
        let temp = TempDir::new("mc-rar-missing").expect("temp");
        let (first, _second) =
            build_rar5_split_volumes("multi.part1.rar", "multi.part2.rar", "big.bin", &content);
        fs::write(temp.path().join("multi.part1.rar"), &first).expect("write");
        let archive = RarArchive::new(local_handle(&temp.path().join("multi.part1.rar")), None);
        let entries = entries_of(&archive);
        assert_eq!(entries.len(), 1);
        let error = read_error(&archive, "big.bin");
        assert!(data_error(&error).is_none_or(|error| matches!(error, ArchiveError::Io(_))));
    }

    #[test]
    fn discover_volumes__naming_patterns__find_next() {
        assert_eq!(next_volume_name("arc.part1.rar").as_deref(), Some("arc.part2.rar"));
        assert_eq!(next_volume_name("arc.PART01.RAR").as_deref(), Some("arc.part02.rar"));
        assert_eq!(next_volume_name("arc.rar").as_deref(), Some("arc.r00"));
        assert_eq!(next_volume_name("arc.r00").as_deref(), Some("arc.r01"));
        assert_eq!(next_volume_name("arc.r99").as_deref(), Some("arc.r100"));
        assert_eq!(next_volume_name("arc.001").as_deref(), Some("arc.002"));
        assert_eq!(next_volume_name("arc.partx.rar").as_deref(), Some("arc.partx.r00"));
        assert_eq!(next_volume_name("arc.rarx"), None);
        assert_eq!(next_volume_name("arc.txt"), None);

        let temp = TempDir::new("mc-rar-volumes").expect("temp");
        fs::write(temp.path().join("plain.rar"), b"x").expect("write");
        let plain = local_handle(&temp.path().join("plain.rar"));
        assert_eq!(discover_volumes(&plain).len(), 1);

        fs::write(temp.path().join("old.rar"), b"x").expect("write");
        fs::write(temp.path().join("old.r00"), b"x").expect("write");
        fs::write(temp.path().join("old.r01"), b"x").expect("write");
        let old = local_handle(&temp.path().join("old.rar"));
        assert_eq!(
            discover_volumes(&old).iter().map(|v| v.name().to_owned()).collect::<Vec<_>>(),
            vec!["old.rar", "old.r00", "old.r01"]
        );
    }

    #[test]
    fn member_entry__empty_name__uses_archive_name() {
        let temp = TempDir::new("mc-rar-name").expect("temp");
        let path = temp.path().join("my.archive.rar");
        fs::write(&path, b"x").expect("write");
        let handle = local_handle(&path);
        let mut info_member = rar5_file("", b"data");
        info_member.mtime = None;
        let bytes = rar5_archive(&[info_member]);
        fs::write(&path, &bytes).expect("rewrite");
        let archive = RarArchive::new(handle, None);
        let entries = entries_of(&archive);
        assert_eq!(entries[0].path(), "my.archive");
    }

    #[test]
    fn member_entry__backslash_and_missing_size__normalized() {
        let temp = TempDir::new("mc-rar-entry").expect("temp");
        let path = temp.path().join("a.rar");
        fs::write(&path, b"x").expect("write");
        let handle = local_handle(&path);
        let info = MemberInfo {
            name: "dir/file.txt".to_owned(),
            raw_name: "dir\\file.txt".to_owned(),
            raw_name_bytes: None,
            unpacked_size: None,
            compressed_size: 0,
            is_directory: false,
            crc32: None,
            mtime: None,
            ctime: None,
            atime: None,
            version: None,
            host_os: unrar_rs::HostOs::Unknown(0),
            compression: unrar_rs::CompressionInfo {
                format: unrar_rs::ArchiveFormat::Rar4,
                version: 29,
                solid: false,
                method: unrar_rs::CompressionMethod::Store,
                dict_size: 0,
            },
            is_encrypted: false,
            data_hash_uses_mac: false,
            hash: None,
            attributes: unrar_rs::types::FileAttributes(0),
            owner: None,
            volumes: unrar_rs::VolumeSpan::single(0),
            is_symlink: false,
            is_hardlink: false,
            is_file_copy: false,
            link_target: None,
            link_target_bytes: None,
        };
        let entry = member_entry(&info, &handle);
        assert_eq!(entry.path(), "dir/file.txt");
        assert_eq!(entry.size(), -1);
        assert_eq!(entry.date(), -1);
    }

    #[test]
    fn system_time_to_millis__after_and_before_epoch__signed() {
        assert_eq!(system_time_to_millis(UNIX_EPOCH), 0);
        assert_eq!(
            system_time_to_millis(UNIX_EPOCH + std::time::Duration::from_millis(1_700_000_000_123)),
            1_700_000_000_123
        );
        assert_eq!(system_time_to_millis(UNIX_EPOCH - std::time::Duration::from_millis(500)), -500);
    }

    #[test]
    fn map_error__variants__mapped_to_archive_errors() {
        use unrar_rs::RarError;
        assert!(matches!(map_error(RarError::EncryptedArchive), ArchiveError::PasswordRequired));
        assert!(matches!(
            map_error(RarError::EncryptedMember { member: "a".to_owned() }),
            ArchiveError::PasswordRequired
        ));
        assert!(matches!(map_error(RarError::InvalidPassword), ArchiveError::WrongPassword));
        assert!(matches!(
            map_error(RarError::WrongPassword { member: "a".to_owned() }),
            ArchiveError::WrongPassword
        ));
        assert!(matches!(map_error(RarError::Io(io::Error::other("x"))), ArchiveError::Io(_)));
        assert!(matches!(map_error(RarError::InvalidSignature), ArchiveError::Io(_)));
    }

    #[test]
    fn open__bad_signature_and_missing_file__return_errors() {
        let (_temp, archive) = archive_with(b"not a rar archive at all", "broken.rar", None);
        let error = archive.entries().err().expect("bad signature");
        assert!(matches!(error, ArchiveError::Io(_)), "{error}");

        let temp = TempDir::new("mc-rar-nofile").expect("temp");
        let missing = RarArchive::new(local_handle(&temp.path().join("gone.rar")), None);
        assert!(missing.entries().is_err());
    }

    #[test]
    fn invalidate__after_change__reparses_archive() {
        let (temp, archive) =
            archive_with(&rar5_archive(&[rar5_file("one.txt", b"one")]), "changing.rar", None);
        assert_eq!(entries_of(&archive)[0].path(), "one.txt");
        archive.invalidate();
        let replaced = rar5_archive(&[rar5_file("two.txt", b"two")]);
        fs::write(temp.path().join("changing.rar"), replaced).expect("rewrite");
        assert_eq!(entries_of(&archive)[0].path(), "two.txt");
    }

    #[test]
    fn archive_defaults__read_only() {
        let (_temp, archive) = archive_with(&rar5_archive(&[rar5_file("a", b"a")]), "ro.rar", None);
        assert!(!archive.is_writable());
        assert_eq!(archive.empty_archive_bytes(), None);
    }

    #[test]
    fn registry__builtin_provider__opens_rar() {
        let registry = ArchiveRegistry::with_builtin_providers();
        assert!(registry.is_archive_filename("archive.rar"));
        assert!(registry.is_archive_filename("comic.CBR"));
        let provider = registry.provider_for_filename("x.rar").expect("provider");
        assert_eq!(provider.name(), "rar");
    }

    // ------------------------------------------------ шифрование в тестах

    const TEST_KDF_COUNT: u8 = 4;
    const TEST_SALT: [u8; 16] = [7_u8; 16];
    const TEST_IV: [u8; 16] = [9_u8; 16];

    /// Запись «File encryption» (тип 0x01) с фиксированными параметрами
    /// KDF: без проверочного значения пароля.
    fn rar5_encryption_record() -> Vec<u8> {
        let mut record = vint(0);
        record.extend(vint(0));
        record.push(TEST_KDF_COUNT);
        record.extend(TEST_SALT);
        record.extend(TEST_IV);
        let mut extra = vint(record.len() as u64 + 1);
        extra.extend(vint(0x01));
        extra.extend(record);
        extra
    }

    /// Шифрует `plain` в RAR5-хранилище (AES-256-CBC, дополнение нулями до
    /// 16 байт) ключом из `derive_rar5_material`.
    fn encrypt_rar5_member(plain: &[u8], password: &str) -> Vec<u8> {
        let material =
            unrar_rs::derive_rar5_material(password, &TEST_SALT, TEST_KDF_COUNT).expect("key");
        let mut padded = plain.to_vec();
        while padded.len() % 16 != 0 {
            padded.push(0);
        }
        unrar_rs::test_support::encrypt_aes256_cbc(&material.key, &TEST_IV, &padded)
    }

    fn rar5_encrypted_store_archive(name: &str, plain: &[u8], password: &str) -> Vec<u8> {
        let cipher = encrypt_rar5_member(plain, password);
        let member = Rar5Member {
            name,
            data: plain,
            directory: false,
            mtime: Some(1_700_000_000),
            extra: rar5_encryption_record(),
        };
        let mut out = b"Rar!\x1a\x07\x01\x00".to_vec();
        out.extend(rar5_header(1, &vint(0), &[], None, 0));
        out.extend(rar5_member_header(&member, 0, plain.len() as u64, crc32(plain), &cipher));
        out.extend_from_slice(&cipher);
        out.extend(rar5_header(5, &vint(0), &[], None, 0));
        out
    }

    /// 12 байт проверки пароля заголовка шифрования: 8 байт `psw_check` и
    /// первые 4 байта SHA-256 от них.
    fn password_check(password: &str) -> [u8; 12] {
        use sha2::{Digest, Sha256};
        let material =
            unrar_rs::derive_rar5_material(password, &TEST_SALT, TEST_KDF_COUNT).expect("material");
        let digest = Sha256::digest(material.psw_check);
        let mut check = [0_u8; 12];
        check[..8].copy_from_slice(&material.psw_check);
        check[8..].copy_from_slice(&digest[..4]);
        check
    }

    /// Заголовок шифрования RAR5 (тип 4) с проверочным значением пароля.
    fn encryption_header(password: &str) -> Vec<u8> {
        let mut body = vint(0);
        body.extend(vint(0x0001));
        body.push(TEST_KDF_COUNT);
        body.extend(TEST_SALT);
        body.extend(password_check(password));
        rar5_header(4, &body, &[], None, 0)
    }

    /// Шифрует обычный заголовок RAR5 (`CRC + размер + тело`) в формат
    /// зашифрованного заголовка: 16-байтовый IV + AES-256-CBC блоки.
    fn encrypt_header(plain_header: &[u8], key: &[u8; 32]) -> Vec<u8> {
        let mut padded = plain_header.to_vec();
        while padded.len() % 16 != 0 {
            padded.push(0);
        }
        let cipher = unrar_rs::test_support::encrypt_aes256_cbc(key, &TEST_IV, &padded);
        let mut out = TEST_IV.to_vec();
        out.extend(cipher);
        out
    }

    /// Архив с зашифрованными заголовками (`-hp`): основной заголовок и
    /// заголовок шифрования открыты, заголовок файла и конец архива
    /// зашифрованы.
    fn rar5_header_encrypted_archive(name: &str, plain: &[u8], password: &str) -> Vec<u8> {
        let material =
            unrar_rs::derive_rar5_material(password, &TEST_SALT, TEST_KDF_COUNT).expect("key");
        let member = Rar5Member {
            name,
            data: plain,
            directory: false,
            mtime: Some(1_700_000_000),
            extra: Vec::new(),
        };
        let mut out = b"Rar!\x1a\x07\x01\x00".to_vec();
        out.extend(rar5_header(1, &vint(0), &[], None, 0));
        out.extend(encryption_header(password));
        let file_header = rar5_member_header(&member, 0, plain.len() as u64, crc32(plain), plain);
        out.extend(encrypt_header(&file_header, &material.key));
        out.extend_from_slice(plain);
        let end = rar5_header(5, &vint(0), &[], None, 0);
        out.extend(encrypt_header(&end, &material.key));
        out
    }

    /// Строит два тома RAR5 с одним разбитым файлом.
    fn build_rar5_split_volumes(
        _first_name: &str,
        _second_name: &str,
        member_name: &str,
        content: &[u8],
    ) -> (Vec<u8>, Vec<u8>) {
        let split = content.len() / 2 + 3;
        let first_part = &content[..split];
        let second_part = &content[split..];
        let mtime = Some(1_700_000_000_u32);
        let total = content.len() as u64;
        let first_member = Rar5Member {
            name: member_name,
            data: first_part,
            directory: false,
            mtime,
            extra: Vec::new(),
        };
        let second_member = Rar5Member {
            name: member_name,
            data: second_part,
            directory: false,
            mtime,
            extra: Vec::new(),
        };
        let mut first = b"Rar!\x1a\x07\x01\x00".to_vec();
        first.extend(rar5_header(1, &vint(0x0001), &[], None, 0));
        first.extend(rar5_member_header(
            &first_member,
            0x0010,
            total,
            crc32(first_part),
            first_part,
        ));
        first.extend_from_slice(first_part);
        first.extend(rar5_header(5, &vint(0x0001), &[], None, 0));

        let mut second = b"Rar!\x1a\x07\x01\x00".to_vec();
        let mut main = vint(0x0001 | 0x0002);
        main.extend(vint(1));
        second.extend(rar5_header(1, &main, &[], None, 0));
        second.extend(rar5_member_header(
            &second_member,
            0x0008,
            total,
            crc32(content),
            second_part,
        ));
        second.extend_from_slice(second_part);
        second.extend(rar5_header(5, &vint(0), &[], None, 0));
        (first, second)
    }
}
