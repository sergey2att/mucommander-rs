//! 7z-архивы (этап 5.5): порт `SevenZipFormatProvider` и
//! `SevenZipJBindingROArchiveFile` (`sevenzipjbindings`) поверх крейта
//! `sevenz-rust2` (поддерживаемый форк `sevenz-rust`, чистый Rust).
//!
//! Провайдер повторяет оригинал: расширения `.7z`, `.cb7`, `.7z.001`;
//! сигнатура `37 7A BC AF 27 1C` проверяется при разборе (`BadSignature`);
//! путь записи — `PropID.PATH`, пустой путь заменяется именем файла архива
//! без расширения (`file.name_without_extension()`), обратные слэши
//! нормализуются в `/`; каталоги — `PropID.IS_FOLDER`; дата —
//! `LAST_MODIFICATION_TIME` (Windows FILETIME → миллисекунды эпохи, `-1` если
//! её нет); размер — `PropID.SIZE` (`-1` если нет).
//!
//! Многотомный архив `.7z.001` — обычное разбиение файла на тома, которые
//! читаются подряд как один поток ([`VolumeStream`]: `.7z.001`, `.7z.002`, …
//! до первого отсутствующего файла) — как `VolumedArchiveInStream` +
//! `SevenZipMultiVolumeCallbackHandler` оригинала. Пароль (AES-256) передаётся
//! из [`OpenOptions`]; при зашифрованных заголовках без пароля разбор даёт
//! [`ArchiveError::PasswordRequired`], неверный пароль —
//! [`ArchiveError::WrongPassword`].
//!
//! Содержимое записи читается потоково: `sevenz-rust2` отдаёт его только
//! через замыкание `for_each_entries`, поэтому [`SevenZipArchive::open_entry`]
//! запускает поток-насос ([`crate::pump`], канал 8×64 `КиБ`) — файл не
//! читается в память целиком; солидные архивы декодируют записи до целевой и
//! останавливаются на ней (`EntryDecision::Stop`).
//!
//! Отличия от Java-оригинала (бэклог #70):
//!
//! - многотомный `.7z.001` реализован в порте; в оригинале — только через
//!   `VolumedArchiveInStream` sevenzipjbinding;
//! - кодеки `deflate`/`zstd`/`brotli`/`lz4` отключены (фичи `sevenz-rust2`
//!   не включены — новые зависимости не тянем); `COPY`, `LZMA`, `LZMA2`,
//!   `BZIP2`, `PPMd` и фильтры BCJ/Delta поддержаны;
//! - размер записи больше `i64::MAX` насыщается (в Java `Long` → `long`);
//! - дата без `LAST_MODIFICATION_TIME` — `-1` (как в оригинале).

use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex, PoisonError};

use mc_io::RandomAccessRead;
use mc_vfs::{FileError, FileHandle};
use sevenz_rust2::{ArchiveReader, EntryDecision, NtTime, Password};

use crate::archive::{
    Archive, ArchiveFormatProvider, OpenOptions, SeekableRandomAccess, open_random_access,
    seek_target,
};
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::iterator::{ArchiveEntryIterator, WrapperArchiveEntryIterator};
use crate::pump::{ChannelReader, pump_reader};

/// Расширения 7z-архивов (`SevenZipFormatProvider.EXTENSIONS` Java-оригинала).
pub const SEVENZ_EXTENSIONS: &[&str] = &[".7z", ".cb7", ".7z.001"];

/// Суффикс имени первого тома многотомного архива
/// (`SevenZipJBindingROArchiveFile.MULTI_PART_7Z_EXT`).
const MULTI_PART_SUFFIX: &str = ".7z.001";

/// Предел числа томов `.7z.NNN` (защита от бесконечного перебора).
const MAX_VOLUMES: u32 = 9_999;

/// Провайдер 7z-формата (`SevenZipFormatProvider` Java-оригинала).
#[derive(Debug, Default, Clone, Copy)]
pub struct SevenZipFormatProvider;

impl ArchiveFormatProvider for SevenZipFormatProvider {
    fn name(&self) -> &'static str {
        "sevenzip"
    }

    fn extensions(&self) -> &[&str] {
        SEVENZ_EXTENSIONS
    }

    fn open(
        &self,
        file: FileHandle,
        options: &OpenOptions,
    ) -> Result<Box<dyn Archive>, ArchiveError> {
        Ok(Box::new(SevenZipArchive::new(file, options.password())))
    }
}

/// Метаданные записи 7z: запись VFS-модели и имя в структуре архива
/// `sevenz-rust2` (для сопоставления в `for_each_entries`).
#[derive(Debug, Clone)]
struct SevenZipEntryMeta {
    entry: ArchiveEntry,
    archive_name: String,
}

/// Разобранные записи 7z-архива.
#[derive(Debug)]
struct SevenZipIndex {
    entries: Vec<SevenZipEntryMeta>,
    by_path: HashMap<String, usize>,
}

#[derive(Debug)]
struct SevenZipCache {
    date: i64,
    size: i64,
    index: Arc<SevenZipIndex>,
}

/// Открытый 7z-архив (реализация [`Archive`] для чтения).
///
/// Заголовок разбирается лениво при первом обращении и кэшируется, пока не
/// изменились дата и размер файла архива.
pub struct SevenZipArchive {
    file: FileHandle,
    password: Option<String>,
    cache: Mutex<Option<SevenZipCache>>,
}

impl std::fmt::Debug for SevenZipArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SevenZipArchive")
            .field("file", &self.file.url())
            .field("password", &self.password.as_ref().map(|_| "***"))
            .finish_non_exhaustive()
    }
}

impl SevenZipArchive {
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

    fn password(&self) -> Password {
        self.password.as_deref().map_or_else(Password::empty, Password::new)
    }

    fn index(&self) -> Result<Arc<SevenZipIndex>, ArchiveError> {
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
        *guard = Some(SevenZipCache { date, size, index: Arc::clone(&index) });
        drop(guard);
        Ok(index)
    }

    fn parse_index(&self) -> Result<SevenZipIndex, ArchiveError> {
        let mut source = open_source(&self.file)?;
        let archive =
            sevenz_rust2::Archive::read(&mut source, &self.password()).map_err(map_error)?;
        let mut entries = Vec::with_capacity(archive.files.len());
        let mut by_path = HashMap::with_capacity(archive.files.len());
        for file_entry in &archive.files {
            let path = entry_path(&file_entry.name, &self.file);
            let date = if file_entry.has_last_modified_date {
                nt_time_to_millis(file_entry.last_modified_date)
            } else {
                -1
            };
            let size = i64::try_from(file_entry.size).unwrap_or(i64::MAX);
            let entry = ArchiveEntry::new(path.clone(), file_entry.is_directory, date, size, true);
            by_path.entry(path).or_insert(entries.len());
            entries.push(SevenZipEntryMeta { entry, archive_name: file_entry.name.clone() });
        }
        Ok(SevenZipIndex { entries, by_path })
    }
}

impl Archive for SevenZipArchive {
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
        let target = meta.archive_name.clone();
        let reader = ChannelReader::spawn("sevenz-entry", move |sender| {
            pump_entry(&file, password.as_deref(), &target, &sender);
        })?;
        Ok(Box::new(reader))
    }

    fn invalidate(&self) {
        *self.cache.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Переливает содержимое записи `target` в канал.
///
/// Открывает архив заново в фоновом потоке: `sevenz-rust2` отдаёт данные
/// записи только в замыкании `for_each_entries`. Записи до целевой в солидном
/// блоке декодируются и проверяются библиотекой; на целевой итерация
/// останавливается (`EntryDecision::Stop`) после чтения до конца.
fn pump_entry(
    file: &FileHandle,
    password: Option<&str>,
    target: &str,
    sender: &std::sync::mpsc::SyncSender<io::Result<Vec<u8>>>,
) {
    let source = match open_source(file) {
        Ok(source) => source,
        Err(error) => {
            ChannelReader::send_error(sender, archive_error_to_io(error));
            return;
        }
    };
    let password = password.map_or_else(Password::empty, Password::new);
    let mut reader = match ArchiveReader::new(source, password) {
        Ok(reader) => reader,
        Err(error) => {
            ChannelReader::send_error(sender, archive_error_to_io(map_error(error)));
            return;
        }
    };
    let mut found = false;
    let mut reported = false;
    let result = reader.for_each_entries_with_decision(|entry, entry_reader| {
        if entry.name != target {
            return Ok(EntryDecision::Continue);
        }
        found = true;
        if !pump_reader(entry_reader, sender) {
            reported = true;
        }
        Ok(EntryDecision::Stop)
    });
    if let Err(error) = result
        && !reported
    {
        let error =
            if found { ArchiveError::Io(io::Error::other(error)) } else { map_error(error) };
        ChannelReader::send_error(sender, archive_error_to_io(error));
    }
}

fn archive_error_to_io(error: ArchiveError) -> io::Error {
    error.into()
}

/// Ошибка `sevenz-rust2` → [`ArchiveError`].
fn map_error(error: sevenz_rust2::Error) -> ArchiveError {
    match error {
        sevenz_rust2::Error::PasswordRequired => ArchiveError::PasswordRequired,
        sevenz_rust2::Error::MaybeBadPassword(_) => ArchiveError::WrongPassword,
        sevenz_rust2::Error::Io(error, _) => ArchiveError::Io(error),
        other => ArchiveError::Io(io::Error::new(io::ErrorKind::InvalidData, other.to_string())),
    }
}

/// Путь записи: `PropID.PATH`; пустой путь заменяется именем файла архива без
/// расширения (`SevenZipJBindingROArchiveFile.createArchiveEntry`); обратные
/// слэши нормализуются в `/`.
fn entry_path(archive_name: &str, file: &FileHandle) -> String {
    if archive_name.is_empty() {
        return file.name_without_extension().to_owned();
    }
    archive_name.replace('\\', "/")
}

/// `NtTime` (100-нс интервалы от 1601-01-01) → миллисекунды Unix-эпохи.
///
/// Отрицательный результат для дат до 1970 года сохраняется (Java `Date`
/// умеет отрицательные значения).
fn nt_time_to_millis(time: NtTime) -> i64 {
    let ticks = i128::from(u64::from(time));
    let epoch = i128::from(u64::from(NtTime::UNIX_EPOCH));
    let millis = (ticks - epoch) / 10_000;
    i64::try_from(millis).unwrap_or(i64::MAX)
}

/// Поток чтения архива: один файл или тома `.7z.001`, `.7z.002`, …
fn open_source(file: &FileHandle) -> Result<Box<dyn SeekableSource>, ArchiveError> {
    let volumes = discover_volumes(file);
    if volumes.len() == 1 {
        return Ok(Box::new(SeekableRandomAccess::new(open_random_access(file)?)));
    }
    Ok(Box::new(VolumeStream::new(volumes)?))
}

/// Трейт-алиас для источника [`ArchiveReader`] (`Read + Seek + Send`).
trait SeekableSource: Read + Seek + Send {}
impl<T: Read + Seek + Send> SeekableSource for T {}

/// Список томов архива: для `.7z.001` — `.7z.001`, `.7z.002`, … до первого
/// отсутствующего файла; для остальных имён — сам файл.
fn discover_volumes(file: &FileHandle) -> Vec<FileHandle> {
    let name = file.name();
    let lower = name.to_ascii_lowercase();
    if !lower.ends_with(MULTI_PART_SUFFIX) {
        return vec![file.clone()];
    }
    let prefix = &name[..name.len() - 3];
    let parent = file.parent();
    let mut volumes = vec![file.clone()];
    for number in 2..=MAX_VOLUMES {
        let Some(parent) = parent.as_ref() else {
            break;
        };
        let volume_name = format!("{prefix}{number:03}");
        let Ok(volume) = parent.get_direct_child(&volume_name) else {
            break;
        };
        if !volume.exists() {
            break;
        }
        volumes.push(volume);
    }
    volumes
}

/// Потоковое чтение нескольких томов как одного файла (`Read + Seek`).
///
/// Тома открываются лениво и кэшируются по мере обращения; позиция
/// сквозная (`0..total`).
struct VolumeStream {
    volumes: Vec<FileHandle>,
    lengths: Vec<u64>,
    streams: Vec<Option<Box<dyn RandomAccessRead + Send>>>,
    position: u64,
    total: u64,
}

impl VolumeStream {
    fn new(volumes: Vec<FileHandle>) -> Result<Self, ArchiveError> {
        let mut lengths = Vec::with_capacity(volumes.len());
        for volume in &volumes {
            let size = volume.size();
            let Ok(length) = u64::try_from(size) else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("7z volume {} has invalid size {size}", volume.name()),
                )
                .into());
            };
            lengths.push(length);
        }
        let total = lengths.iter().copied().fold(0_u64, u64::saturating_add);
        let streams = (0..volumes.len()).map(|_| None).collect();
        Ok(Self { volumes, lengths, streams, position: 0, total })
    }

    /// Том и смещение в нём для сквозной позиции `position`.
    fn locate(&self, position: u64) -> Option<(usize, u64)> {
        let mut offset = 0_u64;
        for (index, &length) in self.lengths.iter().enumerate() {
            let end = offset.saturating_add(length);
            if position < end {
                return Some((index, position - offset));
            }
            offset = end;
        }
        None
    }

    fn stream(&mut self, index: usize) -> io::Result<&mut Box<dyn RandomAccessRead + Send>> {
        if self.streams[index].is_none() {
            let stream = match self.volumes[index].random_access_input_stream() {
                Ok(stream) => stream,
                Err(FileError::Io(error)) => return Err(error),
                Err(other) => return Err(io::Error::other(other)),
            };
            self.streams[index] = Some(stream);
        }
        if let Some(stream) = self.streams[index].as_mut() {
            return Ok(stream);
        }
        Err(io::Error::other("7z volume stream is not open"))
    }
}

impl Read for VolumeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut written = 0_usize;
        while written < buf.len() {
            let Some((index, offset)) = self.locate(self.position) else {
                break;
            };
            let available = self.lengths[index] - offset;
            let want = (buf.len() - written).min(usize::try_from(available).unwrap_or(usize::MAX));
            let stream = self.stream(index)?;
            stream.seek(offset)?;
            let read = stream.read(&mut buf[written..written + want])?;
            if read == 0 {
                // Том короче заявленного размера: дальше читать нечего.
                self.position = self.position.saturating_add(available);
                break;
            }
            self.position = self.position.saturating_add(u64::try_from(read).unwrap_or(0));
            written += read;
        }
        Ok(written)
    }
}

impl Seek for VolumeStream {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let target = match position {
            SeekFrom::Start(offset) => offset,
            SeekFrom::Current(delta) => seek_target(self.position, delta)?,
            SeekFrom::End(delta) => seek_target(self.total, delta)?,
        };
        self.position = target;
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::ArchiveRegistry;
    use mc_testkit::TempDir;
    use mc_vfs_local::LocalFile;
    use sevenz_rust2::encoder_options::AesEncoderOptions;
    use sevenz_rust2::{ArchiveWriter, EncoderConfiguration, EncoderMethod};
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    // ------------------------------------------------ сборка тестовых 7z

    /// Запись тестового 7z-архива.
    struct TestEntry {
        name: &'static str,
        data: &'static [u8],
        directory: bool,
        mtime: Option<u64>,
    }

    fn file(name: &'static str, data: &'static [u8]) -> TestEntry {
        TestEntry { name, data, directory: false, mtime: Some(1_700_000_000_000) }
    }

    fn dir(name: &'static str) -> TestEntry {
        TestEntry { name, data: b"", directory: true, mtime: None }
    }

    /// Собирает 7z-архив `ArchiveWriter`-ом: метод `method`, пароль и
    /// шифрование заголовка, одна солидная группа (`solid`).
    fn build_7z(
        entries: &[TestEntry],
        method: EncoderMethod,
        password: Option<&str>,
        encrypt_header: bool,
        solid: bool,
    ) -> Vec<u8> {
        let mut writer = ArchiveWriter::new(std::io::Cursor::new(Vec::new())).expect("writer");
        let mut methods = Vec::new();
        if let Some(password) = password {
            methods
                .push(EncoderConfiguration::from(AesEncoderOptions::new(Password::new(password))));
        }
        methods.push(EncoderConfiguration::from(method));
        writer.set_content_methods(methods);
        writer.set_encrypt_header(encrypt_header);
        let archive_entries: Vec<sevenz_rust2::ArchiveEntry> = entries
            .iter()
            .map(|item| {
                let mut entry = if item.directory {
                    sevenz_rust2::ArchiveEntry::new_directory(item.name)
                } else {
                    sevenz_rust2::ArchiveEntry::new_file(item.name)
                };
                if let Some(mtime) = item.mtime {
                    entry.last_modified_date = nt_from_millis(i64::try_from(mtime).expect("mtime"));
                    entry.has_last_modified_date = true;
                }
                entry
            })
            .collect();
        if solid {
            let readers: Vec<sevenz_rust2::SourceReader<&[u8]>> =
                entries.iter().map(|item| sevenz_rust2::SourceReader::new(item.data)).collect();
            writer.push_archive_entries(archive_entries, readers).expect("solid push");
        } else {
            for (entry, item) in archive_entries.into_iter().zip(entries) {
                let reader = (!item.directory).then_some(item.data);
                writer.push_archive_entry(entry, reader).expect("push");
            }
        }
        writer.finish().expect("finish").into_inner()
    }

    /// `NtTime` принимает только 100-нс интервалы; для тестов переводим
    /// миллисекунды Unix-эпохи через `NtTime::UNIX_EPOCH`.
    fn nt_from_millis(millis: i64) -> NtTime {
        let ticks = i128::from(millis) * 10_000 + i128::from(u64::from(NtTime::UNIX_EPOCH));
        NtTime::new(u64::try_from(ticks).expect("non-negative ticks"))
    }

    fn data_error(error: &io::Error) -> Option<&ArchiveError> {
        error.get_ref().and_then(|inner| inner.downcast_ref::<ArchiveError>())
    }

    fn local_handle(path: &Path) -> FileHandle {
        let location = path.to_str().expect("utf-8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
    }

    fn archive_with(
        bytes: &[u8],
        name: &str,
        password: Option<&str>,
    ) -> (TempDir, FileHandle, SevenZipArchive) {
        let temp = TempDir::new("mc-sevenz").expect("temp");
        let path = temp.path().join(name);
        fs::write(&path, bytes).expect("write archive");
        let handle = local_handle(&path);
        let archive = SevenZipArchive::new(handle.clone(), password);
        (temp, handle, archive)
    }

    fn entry_paths(archive: &SevenZipArchive) -> Vec<String> {
        let mut iterator = archive.entries().expect("entries");
        let mut paths = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            paths.push(entry.path().to_owned());
        }
        iterator.close().expect("close");
        paths
    }

    fn read_entry(archive: &SevenZipArchive, path: &str) -> Vec<u8> {
        let mut iterator = archive.entries().expect("entries");
        let mut found = None;
        while let Some(entry) = iterator.next_entry().expect("next") {
            if entry.path() == path {
                found = Some(entry);
            }
        }
        let entry = found.expect("entry in archive");
        let mut data = Vec::new();
        archive.open_entry(&entry).expect("open entry").read_to_end(&mut data).expect("read");
        data
    }

    #[test]
    fn provider__name_and_extensions__match_java() {
        let provider = SevenZipFormatProvider;
        assert_eq!(provider.name(), "sevenzip");
        assert_eq!(provider.extensions(), &[".7z", ".cb7", ".7z.001"]);
        let temp = TempDir::new("mc-sevenz-provider").expect("temp");
        let path = temp.path().join("archive.7z");
        fs::write(
            &path,
            build_7z(&[file("a.txt", b"a")], EncoderMethod::LZMA2, None, false, false),
        )
        .expect("write");
        let archive = provider.open(local_handle(&path), &OpenOptions::new()).expect("open");
        let mut iterator = archive.entries().expect("entries");
        assert_eq!(iterator.next_entry().expect("next").expect("entry").path(), "a.txt");
        assert!(iterator.next_entry().expect("next").is_none());
        iterator.close().expect("close");
    }

    #[test]
    fn entries__plain_archive__lists_metadata() {
        let bytes = build_7z(
            &[
                dir("dir"),
                file("dir/nested.txt", b"nested\n"),
                file("hello.txt", b"hello 7z\n"),
                file("empty.txt", b""),
            ],
            EncoderMethod::LZMA2,
            None,
            false,
            false,
        );
        let (_temp, _handle, archive) = archive_with(&bytes, "plain.7z", None);
        let mut iterator = archive.entries().expect("entries");
        let mut rows = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            rows.push((
                entry.path().to_owned(),
                entry.is_directory(),
                entry.date(),
                entry.size(),
                entry.exists(),
            ));
        }
        iterator.close().expect("close");
        rows.sort();
        assert_eq!(
            rows,
            vec![
                ("dir".to_owned(), true, -1, 0, true),
                ("dir/nested.txt".to_owned(), false, 1_700_000_000_000, 7, true),
                ("empty.txt".to_owned(), false, 1_700_000_000_000, 0, true),
                ("hello.txt".to_owned(), false, 1_700_000_000_000, 9, true),
            ]
        );
        assert_eq!(archive.file().name(), "plain.7z");
        let _ = format!("{archive:?}");
    }

    #[test]
    fn open_entry__files_directory_and_empty__return_content() {
        let bytes = build_7z(
            &[dir("dir"), file("dir/nested.txt", b"nested\n"), file("empty.txt", b"")],
            EncoderMethod::LZMA2,
            None,
            false,
            false,
        );
        let (_temp, _handle, archive) = archive_with(&bytes, "content.7z", None);
        assert_eq!(read_entry(&archive, "dir/nested.txt"), b"nested\n");
        assert_eq!(read_entry(&archive, "empty.txt"), b"");
        assert_eq!(read_entry(&archive, "dir"), b"");
    }

    #[test]
    fn open_entry__solid_block__decodes_all_members() {
        let bytes = build_7z(
            &[
                file("one.txt", b"first member data"),
                file("two.txt", b"second member data"),
                file("three.txt", b"third member data"),
            ],
            EncoderMethod::LZMA2,
            None,
            false,
            true,
        );
        let (_temp, _handle, archive) = archive_with(&bytes, "solid.7z", None);
        assert_eq!(read_entry(&archive, "three.txt"), b"third member data");
        assert_eq!(read_entry(&archive, "one.txt"), b"first member data");
        assert_eq!(entry_paths(&archive), vec!["one.txt", "two.txt", "three.txt"]);
    }

    #[test]
    fn entries__bzip2_archive__decoded() {
        let bytes = build_7z(
            &[file("hello.txt", b"hello 7z\n"), file("dir/nested.txt", b"nested\n")],
            EncoderMethod::BZIP2,
            None,
            false,
            false,
        );
        let (_temp, _handle, archive) = archive_with(&bytes, "bzip2.7z", None);
        assert_eq!(read_entry(&archive, "hello.txt"), b"hello 7z\n");
        assert_eq!(read_entry(&archive, "dir/nested.txt"), b"nested\n");
    }

    #[test]
    fn entries__ppmd_archive__decoded() {
        let payload = b"ppmd payload repeated repeated repeated\n";
        let bytes =
            build_7z(&[file("hello.txt", payload)], EncoderMethod::PPMD, None, false, false);
        let (_temp, _handle, archive) = archive_with(&bytes, "ppmd.7z", None);
        assert_eq!(read_entry(&archive, "hello.txt"), payload);
    }

    #[test]
    fn open_entry__missing_entry__returns_not_found() {
        let bytes = build_7z(&[file("a.txt", b"a")], EncoderMethod::LZMA2, None, false, false);
        let (_temp, _handle, archive) = archive_with(&bytes, "missing.7z", None);
        let error = archive
            .open_entry(&ArchiveEntry::new("nope.txt", false, 0, 0, true))
            .err()
            .expect("missing entry");
        assert!(matches!(error, ArchiveError::EntryNotFound(path) if path == "nope.txt"));
    }

    #[test]
    fn data_encrypted__password_cases__match_contract() {
        let bytes = build_7z(
            &[file("hello.txt", b"secret data")],
            EncoderMethod::LZMA2,
            Some("secret"),
            false,
            false,
        );
        let (_temp, _handle, archive) = archive_with(&bytes, "data_encrypted.7z", None);
        // Заголовок не зашифрован: список записей доступен без пароля.
        assert_eq!(entry_paths(&archive), vec!["hello.txt"]);
        let entry = ArchiveEntry::new("hello.txt", false, 0, 11, true);
        let mut data = Vec::new();
        let mut stream = archive.open_entry(&entry).expect("stream");
        let error = stream.read_to_end(&mut data).expect_err("no password");
        assert!(matches!(data_error(&error), Some(ArchiveError::PasswordRequired)), "{error}");

        let (_temp, _handle, wrong) = archive_with(&bytes, "data_encrypted_wrong.7z", Some("bad"));
        let mut data = Vec::new();
        let mut stream = wrong.open_entry(&entry).expect("stream");
        let error = stream.read_to_end(&mut data).expect_err("wrong");
        // 7z AES не хранит проверочного значения пароля: неверный пароль
        // ловится декодером/CRC как ошибка данных (`ArchiveError::Io` или
        // io-ошибка потока).
        match data_error(&error) {
            None | Some(ArchiveError::Io(_)) => {}
            Some(other) => panic!("unexpected archive error: {other}"),
        }

        let (_temp, _handle, right) =
            archive_with(&bytes, "data_encrypted_right.7z", Some("secret"));
        assert_eq!(read_entry(&right, "hello.txt"), b"secret data");
    }

    #[test]
    fn headers_encrypted__password_cases__match_contract() {
        let bytes = build_7z(
            &[file("hello.txt", b"hidden header")],
            EncoderMethod::LZMA2,
            Some("secret"),
            true,
            false,
        );
        let (_temp, _handle, archive) = archive_with(&bytes, "headers_encrypted.7z", None);
        let error = archive.entries().err().expect("no password");
        assert!(matches!(error, ArchiveError::PasswordRequired), "{error}");

        let (_temp, _handle, wrong) = archive_with(&bytes, "headers_wrong.7z", Some("bad"));
        let error = wrong.entries().err().expect("wrong password");
        assert!(matches!(error, ArchiveError::WrongPassword), "{error}");

        let (_temp, _handle, right) = archive_with(&bytes, "headers_right.7z", Some("secret"));
        assert_eq!(entry_paths(&right), vec!["hello.txt"]);
        assert_eq!(read_entry(&right, "hello.txt"), b"hidden header");
    }

    #[test]
    fn multipart__split_volumes__read_across_parts() {
        let bytes = build_7z(
            &[file("hello.txt", b"hello 7z\n"), file("dir/nested.txt", b"nested\n")],
            EncoderMethod::LZMA2,
            None,
            false,
            false,
        );
        let temp = TempDir::new("mc-sevenz-split").expect("temp");
        let first = bytes.len() / 2 + 7;
        fs::write(temp.path().join("split.7z.001"), &bytes[..first]).expect("write 1");
        fs::write(temp.path().join("split.7z.002"), &bytes[first..]).expect("write 2");
        let handle = local_handle(&temp.path().join("split.7z.001"));
        let volumes = discover_volumes(&handle);
        assert_eq!(
            volumes.iter().map(|volume| volume.name().to_owned()).collect::<Vec<_>>(),
            vec!["split.7z.001", "split.7z.002"]
        );
        let archive = SevenZipArchive::new(handle, None);
        assert_eq!(read_entry(&archive, "dir/nested.txt"), b"nested\n");
        assert_eq!(read_entry(&archive, "hello.txt"), b"hello 7z\n");
    }

    #[test]
    fn multipart__only_first_volume__parse_fails_cleanly() {
        let bytes =
            build_7z(&[file("hello.txt", b"hello 7z\n")], EncoderMethod::LZMA2, None, false, false);
        let temp = TempDir::new("mc-sevenz-truncated").expect("temp");
        let first = bytes.len() / 2;
        fs::write(temp.path().join("split.7z.001"), &bytes[..first]).expect("write");
        let archive = SevenZipArchive::new(local_handle(&temp.path().join("split.7z.001")), None);
        assert!(archive.entries().is_err());
    }

    #[test]
    fn volume_stream__read_and_seek__cross_volume_boundaries() {
        let temp = TempDir::new("mc-sevenz-volumes").expect("temp");
        fs::write(temp.path().join("v.7z.001"), b"01234").expect("write 1");
        fs::write(temp.path().join("v.7z.002"), b"56789").expect("write 2");
        fs::write(temp.path().join("v.7z.003"), b"abc").expect("write 3");
        let volumes: Vec<FileHandle> = ["v.7z.001", "v.7z.002", "v.7z.003"]
            .iter()
            .map(|name| local_handle(&temp.path().join(name)))
            .collect();
        let mut stream = VolumeStream::new(volumes).expect("stream");
        let mut all = Vec::new();
        stream.read_to_end(&mut all).expect("read all");
        assert_eq!(all, b"0123456789abc");
        assert_eq!(stream.seek(SeekFrom::Start(3)).expect("start"), 3);
        let mut buf = [0_u8; 5];
        stream.read_exact(&mut buf).expect("cross read");
        assert_eq!(&buf, b"34567");
        assert_eq!(stream.seek(SeekFrom::Current(-2)).expect("current"), 6);
        assert_eq!(stream.seek(SeekFrom::End(-3)).expect("end"), 10);
        stream.read_exact(&mut buf[..1]).expect("last bytes");
        assert_eq!(buf[0], b'a');
        assert_eq!(stream.seek(SeekFrom::Start(100)).expect("beyond"), 100);
        assert_eq!(stream.read(&mut buf).expect("eof"), 0);
        assert!(stream.seek(SeekFrom::Current(-200)).is_err());
    }

    #[test]
    fn discover_volumes__non_multipart__returns_single_file() {
        let temp = TempDir::new("mc-sevenz-single").expect("temp");
        fs::write(temp.path().join("plain.7z"), b"x").expect("write");
        let handle = local_handle(&temp.path().join("plain.7z"));
        let volumes = discover_volumes(&handle);
        assert_eq!(volumes.len(), 1);
        assert_eq!(volumes[0].name(), "plain.7z");
    }

    #[test]
    fn entry_path__empty_and_backslash__normalized() {
        let temp = TempDir::new("mc-sevenz-path").expect("temp");
        let path = temp.path().join("my.archive.7z");
        fs::write(&path, b"x").expect("write");
        let handle = local_handle(&path);
        assert_eq!(entry_path("", &handle), "my.archive");
        assert_eq!(entry_path("dir\\file.txt", &handle), "dir/file.txt");
        assert_eq!(entry_path("dir/file.txt", &handle), "dir/file.txt");
    }

    #[test]
    fn nt_time_to_millis__epoch_pre_epoch_and_extremes__converted() {
        assert_eq!(nt_time_to_millis(NtTime::UNIX_EPOCH), 0);
        assert_eq!(nt_time_to_millis(NtTime::new(u64::from(NtTime::UNIX_EPOCH) + 10_000)), 1);
        assert_eq!(nt_time_to_millis(NtTime::new(u64::from(NtTime::UNIX_EPOCH) - 10_000)), -1);
        assert_eq!(nt_time_to_millis(NtTime::new(0)), -11_644_473_600_000);
        assert_eq!(nt_time_to_millis(NtTime::new(u64::MAX)), 1_833_029_933_770_955);
    }

    #[test]
    fn map_error__variants__mapped_to_archive_errors() {
        assert!(matches!(
            map_error(sevenz_rust2::Error::PasswordRequired),
            ArchiveError::PasswordRequired
        ));
        assert!(matches!(
            map_error(sevenz_rust2::Error::MaybeBadPassword(io::Error::other("bad"))),
            ArchiveError::WrongPassword
        ));
        let io_error = map_error(sevenz_rust2::Error::FileNotFound);
        assert!(
            matches!(io_error, ArchiveError::Io(error) if error.kind() == io::ErrorKind::InvalidData)
        );
    }

    #[test]
    fn open__bad_signature_and_missing_file__return_errors() {
        let (_temp, _handle, archive) = archive_with(b"not a 7z archive", "broken.7z", None);
        let error = archive.entries().err().expect("bad signature");
        assert!(matches!(error, ArchiveError::Io(_)), "{error}");

        let temp = TempDir::new("mc-sevenz-nofile").expect("temp");
        let missing = SevenZipArchive::new(local_handle(&temp.path().join("gone.7z")), None);
        assert!(missing.entries().is_err());
    }

    #[test]
    fn invalidate__after_change__reparses_archive() {
        let first = build_7z(&[file("one.txt", b"one")], EncoderMethod::LZMA2, None, false, false);
        let temp = TempDir::new("mc-sevenz-invalidate").expect("temp");
        let path = temp.path().join("changing.7z");
        fs::write(&path, &first).expect("write");
        let handle = local_handle(&path);
        let archive = SevenZipArchive::new(handle, None);
        assert_eq!(entry_paths(&archive), vec!["one.txt"]);
        archive.invalidate();
        let second = build_7z(&[file("two.txt", b"two")], EncoderMethod::LZMA2, None, false, false);
        fs::write(&path, &second).expect("rewrite");
        assert_eq!(entry_paths(&archive), vec!["two.txt"]);
    }

    #[test]
    fn archive_defaults__read_only() {
        let bytes = build_7z(&[file("a.txt", b"a")], EncoderMethod::LZMA2, None, false, false);
        let (_temp, _handle, archive) = archive_with(&bytes, "ro.7z", None);
        assert!(!archive.is_writable());
        assert_eq!(archive.empty_archive_bytes(), None);
    }

    #[test]
    fn registry__builtin_provider__opens_sevenzip() {
        let registry = ArchiveRegistry::with_builtin_providers();
        assert!(registry.is_archive_filename("archive.7z"));
        assert!(registry.is_archive_filename("archive.CB7"));
        assert!(registry.is_archive_filename("part.7z.001"));
        let provider = registry.provider_for_filename("x.7z").expect("provider");
        assert_eq!(provider.name(), "sevenzip");
    }

    #[test]
    fn volume_stream__truncated_or_missing_volume__read_errors() {
        let temp = TempDir::new("mc-sevenz-volume-errors").expect("temp");
        let first = temp.path().join("v.7z.001");
        fs::write(&first, b"0123456789").expect("write");
        let second = temp.path().join("v.7z.002");
        fs::write(&second, b"abcdef").expect("write");
        let mut stream =
            VolumeStream::new(vec![local_handle(&first), local_handle(&second)]).expect("stream");
        // Второй том исчез после разбора: чтение его области даёт ошибку ввода-вывода.
        fs::remove_file(&second).expect("remove second volume");
        assert_eq!(stream.seek(SeekFrom::Start(10)).expect("seek"), 10);
        let mut buf = [0_u8; 3];
        assert!(stream.read(&mut buf).is_err());

        // Том оказался короче заявленного размера: чтение упирается в EOF.
        let third = temp.path().join("v.7z.004");
        fs::write(&third, b"abcdefgh").expect("write third");
        let mut stream = VolumeStream::new(vec![local_handle(&first), local_handle(&third)])
            .expect("stream truncated");
        fs::write(&third, b"ab").expect("truncate third volume");
        let mut all = Vec::new();
        stream.read_to_end(&mut all).expect("read truncated");
        assert_eq!(all, b"0123456789ab");
    }

    #[test]
    fn pump_entry__missing_and_corrupt_archive__send_errors() {
        let temp = TempDir::new("mc-sevenz-pump-errors").expect("temp");
        let missing = local_handle(&temp.path().join("gone.7z"));
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        pump_entry(&missing, None, "a.txt", &sender);
        let error = receiver.recv().expect("error").expect_err("pump error");
        assert!(matches!(data_error(&error), Some(ArchiveError::Io(_))), "{error}");

        let broken = temp.path().join("broken.7z");
        fs::write(&broken, b"not a seven zip archive at all").expect("write");
        let handle = local_handle(&broken);
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        pump_entry(&handle, None, "a.txt", &sender);
        let error = receiver.recv().expect("error").expect_err("pump error");
        assert!(matches!(data_error(&error), Some(ArchiveError::Io(_))), "{error}");
    }
}
