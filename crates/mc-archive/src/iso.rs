//! ISO 9660 / Joliet / Rock Ridge (этап 5.3).
//!
//! Порт `mucommander-format-iso` (`IsoParser`, `IsoUtil`, `IsoEntryInputStream`,
//! `IsoArchiveFile`, `IsoFormatProvider`): чтение образов CD/DVD целиком через
//! поток с произвольным доступом. Образ никогда не читается в память целиком —
//! разбираются только дескрипторы тома и каталоги, содержимое записи читается
//! потоково по секторам.
//!
//! Что перенесено из Java-оригинала:
//!
//! - поиск Primary Volume Descriptor в секторе 16 и Joliet SVD (`type = 2`,
//!   `CD001`, escape-последовательности `0x40`/`0x43`/`0x45`) в секторах
//!   17–32 (`IsoParser.getEntries`), имена Joliet — UTF-16BE;
//! - обход дерева каталогов очередью (BFS), пропуск записей `.` и `..`,
//!   снятие версии `;1` и пустого расширения (точка в конце), каталогам
//!   дописывается `/`;
//! - дата записи из 7 байт (год + 1900, месяц 1–12, день, время, смещение
//!   часового пояса в 15-минутных интервалах) с лояльным переносом значений
//!   как в `java.util.Calendar`;
//! - размер сектора по размеру файла (`IsoUtil.guessSectorSize`: 2352, 2336
//!   или 2048) и чтение данных из «сырых» образов с пропуском заголовка и ECC;
//! - расширения формата `.iso` и признак `is_archive` ([`IsoFormatProvider`]).
//!
//! Что добавлено сверх Java-оригинала (в оригинале помечено как TODO):
//!
//! - **Rock Ridge** (SUSP): имена `NM` (включая `CONTINUE`/`CURRENT`/`PARENT`),
//!   права `PX` (режим POSIX), символические ссылки `SL`; признак Rock Ridge
//!   определяется по записи `SP` (сигнатура `0xBE 0xEF`) в записи `.` корня.
//!   Области продолжения `CE`, метки времени `TF` и продолжение цели ссылки
//!   (`SL` с флагом `CONTINUE` в следующей записи `SL`) не разбираются;
//! - **multi-extent**: файл, разбитый на несколько записей каталога с флагом
//!   `0x80`, склеивается в одну запись, содержимое читается из всех экстентов
//!   последовательно;
//! - размер сектора дополнительно проверяется по сигнатуре `CD001` в секторе
//!   16: если Java-эвристика по размеру файла указала «сырой» режим, а
//!   дескриптор тома читается только в режиме 2048, берётся следующий
//!   кандидат (в Java такой образ разобрался бы мусором или упал).
//!
//! Отличия от Java-оригинала:
//!
//! - NRG-образы (`.nrg`) не портированы: в оригинале `NrgParser` читает
//!   смещение v1 из буфера, который не был прочитан из файла, а v2 — по
//!   смещению 8 в big-endian (`IsoUtil.toDword`), и не имеет тестовых образцов
//!   (бэклог #67). `.nrg` не считается архивом;
//! - поиск Joliet SVD останавливается на конце файла, а не падает с
//!   `IOException` на образах меньше 33 секторов;
//! - дата записи имеет нулевую миллисекундную часть (в Java
//!   `Calendar.getInstance()` оставляет миллисекунды момента разбора);
//! - имена ISO 9660 (не Joliet) декодируются как UTF-8 с заменой ошибок (в Java —
//!   кодировка платформы по умолчанию); усечённый образ при чтении записи даёт
//!   ошибку ввода-вывода, а не молчаливый обрыв потока.

// Ночной lint option_if_let_else предлагает map_or_else-замыкания, которые llvm-cov считает отдельными функциями.
#![allow(clippy::option_if_let_else)]
use std::collections::{HashMap, VecDeque};
use std::io::{self, Read};
use std::sync::{Arc, Mutex, PoisonError};

use mc_io::RandomAccessRead;
use mc_vfs::{FileError, FileHandle, SimpleFilePermissions};

use crate::archive::{Archive, ArchiveFormatProvider, OpenOptions};
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::iterator::{ArchiveEntryIterator, WrapperArchiveEntryIterator};

/// Расширения ISO-образов (`IsoFormatProvider.EXTENSIONS` Java-оригинала без
/// `.nrg`, бэклог #67).
pub const ISO_EXTENSIONS: &[&str] = &[".iso"];

/// Логический размер блока ISO 9660 (`IsoUtil.MODE1_2048`).
pub const MODE1_2048: u32 = 2048;
/// Размер сектора Mode 2 Form 1 с синхрозаголовком и ECC
/// (`IsoUtil.MODE2_2352`).
const MODE2_2352: u32 = 2352;
/// Размер сектора Mode 2 Form 1 без синхрозаголовка (`IsoUtil.MODE2_2336`).
const MODE2_2336: u32 = 2336;
/// Смещение данных в секторе 2352 (`IsoUtil.MODE2_2352_skip`).
const MODE2_2352_SKIP: u64 = 24;
/// Смещение данных в секторе 2336 (`IsoUtil.MODE2_2336_skip`).
const MODE2_2336_SKIP: u64 = 8;
/// Первый сектор дескриптора тома (системная область занимает 0–15).
const FIRST_DESCRIPTOR_SECTOR: u64 = 16;
/// Последний сектор поиска Joliet SVD (`IsoParser`: `start + 1 … start + 16`).
const LAST_DESCRIPTOR_SECTOR: u64 = 32;
/// Размер буфера сектора (логический блок).
const SECTOR_BUFFER: usize = MODE1_2048 as usize;
/// Длина фиксированной части записи каталога до имени.
const RECORD_FIXED_SIZE: usize = 33;
/// Последнее допустимое начало записи в секторе (`IsoParser`: `2048 - 34`).
const RECORD_START_LIMIT: usize = SECTOR_BUFFER - 34;
/// Максимальная длина имени в записи каталога (буфер `isoDr.name` Java).
const MAX_NAME_LEN: usize = 128;
/// Флаг каталога в записи каталога.
const FLAG_DIRECTORY: u8 = 0x02;
/// Флаг «продолжение файла» (multi-extent).
const FLAG_MULTI_EXTENT: u8 = 0x80;
/// Признак записи `.` в поле имени.
const NAME_CURRENT: u8 = 0;
/// Признак записи `..` в поле имени.
const NAME_PARENT: u8 = 1;

/// Провайдер ISO-формата (`IsoFormatProvider` Java-оригинала).
#[derive(Debug, Default, Clone, Copy)]
pub struct IsoFormatProvider;

impl ArchiveFormatProvider for IsoFormatProvider {
    fn name(&self) -> &'static str {
        "iso"
    }

    fn extensions(&self) -> &[&str] {
        ISO_EXTENSIONS
    }

    fn open(
        &self,
        file: FileHandle,
        _options: &OpenOptions,
    ) -> Result<Box<dyn Archive>, ArchiveError> {
        Ok(Box::new(IsoArchive::new(file)))
    }
}

/// Экстент (непрерывная область секторов) с содержимым записи.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Extent {
    /// Номер первого сектора (логические блоки по 2048 байт).
    sector: u64,
    /// Размер данных экстента в байтах.
    size: u64,
}

/// Разобранная запись: атрибуты и экстенты содержимого.
#[derive(Debug, Clone)]
struct IsoEntryMeta {
    entry: ArchiveEntry,
    extents: Vec<Extent>,
    sector_size: u32,
}

/// Результат разбора образа: записи и индекс по пути.
#[derive(Debug)]
struct IsoIndex {
    entries: Vec<IsoEntryMeta>,
    by_path: HashMap<String, usize>,
}

#[derive(Debug)]
struct IsoCache {
    date: i64,
    size: i64,
    index: Arc<IsoIndex>,
}

/// Открытый ISO-архив (реализация [`Archive`] для чтения).
///
/// Список записей разбирается лениво при первом обращении и кэшируется, пока
/// не изменились дата и размер файла образа (как `ZipArchive`).
pub struct IsoArchive {
    file: FileHandle,
    cache: Mutex<Option<IsoCache>>,
}

impl std::fmt::Debug for IsoArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IsoArchive").field("file", &self.file.url()).finish_non_exhaustive()
    }
}

impl IsoArchive {
    /// Создаёт архив поверх файла `file`.
    #[must_use]
    pub const fn new(file: FileHandle) -> Self {
        Self { file, cache: Mutex::new(None) }
    }

    /// Файл VFS, на котором открыт архив.
    #[must_use]
    pub const fn file(&self) -> &FileHandle {
        &self.file
    }

    fn invalidate_cache(&self) {
        *self.cache.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn index(&self) -> Result<Arc<IsoIndex>, ArchiveError> {
        let date = self.file.date();
        let size = self.file.size();
        let mut guard = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cache) = guard.as_ref()
            && cache.date == date
            && cache.size == size
        {
            return Ok(Arc::clone(&cache.index));
        }
        let index = Arc::new(parse_iso(&self.file)?);
        *guard = Some(IsoCache { date, size, index: Arc::clone(&index) });
        drop(guard);
        Ok(index)
    }
}

impl Archive for IsoArchive {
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
        let stream = open_random_access(&self.file)?;
        Ok(Box::new(IsoEntryReader {
            stream,
            extents: meta.extents.clone(),
            sector_size: meta.sector_size,
            buffer: [0_u8; SECTOR_BUFFER],
            buffer_pos: 0,
            buffer_len: 0,
            extent_index: 0,
            extent_pos: 0,
        }))
    }

    fn invalidate(&self) {
        self.invalidate_cache();
    }
}

fn open_random_access(file: &FileHandle) -> Result<Box<dyn RandomAccessRead + Send>, ArchiveError> {
    match file.random_access_input_stream() {
        Ok(stream) => Ok(stream),
        Err(FileError::Io(error)) => Err(ArchiveError::Io(error)),
        Err(other) => Err(ArchiveError::Io(io::Error::other(other))),
    }
}

// ------------------------------------------------------------ IsoUtil

/// Размер сектора по размеру файла (`IsoUtil.guessSectorSize`).
///
/// «Сырые» образы (2352/2336 байт на сектор) определяются по делимости
/// размера, порядок проверки как в Java-оригинале: 2352, затем 2336, иначе
/// 2048.
const fn guess_sector_size(file_size: u64) -> u32 {
    if file_size.is_multiple_of(MODE2_2352 as u64) {
        MODE2_2352
    } else if file_size.is_multiple_of(MODE2_2336 as u64) {
        MODE2_2336
    } else {
        MODE1_2048
    }
}

/// Кандидаты размера сектора в порядке проверки: эвристика Java первой, затем
/// остальные размеры, делящие файл, и в конце 2048.
fn candidate_sector_sizes(file_size: u64) -> Vec<u32> {
    let guess = guess_sector_size(file_size);
    let mut candidates = vec![guess];
    for size in [MODE2_2352, MODE2_2336, MODE1_2048] {
        if file_size.is_multiple_of(u64::from(size)) && !candidates.contains(&size) {
            candidates.push(size);
        }
    }
    if !candidates.contains(&MODE1_2048) {
        candidates.push(MODE1_2048);
    }
    candidates
}

/// Смещение начала данных сектора `index` (`IsoUtil.offsetInSector`).
///
/// Для режима 2048 — `index * 2048`; для 2352 — `index * 2352 + 24`
/// (пропуск синхрозаголовка и подзаголовка); для 2336 — `index * 2336 + 8`.
const fn offset_in_sector(index: u64, sector_size: u32) -> u64 {
    match sector_size {
        MODE2_2352 => index * (MODE2_2352 as u64) + MODE2_2352_SKIP,
        MODE2_2336 => index * (MODE2_2336 as u64) + MODE2_2336_SKIP,
        _ => index << 11,
    }
}

// ------------------------------------------------------------ разбор записей

/// Поля записи каталога, нужные парсеру (`IsoParser.isoDr`).
struct RecordView {
    /// Смещение начала записи в секторе.
    start: usize,
    /// Длина записи (`length[0]`).
    length: usize,
    /// Конец записи в пределах сектора (для области System Use).
    end: usize,
    /// Начальный сектор содержимого (ISONUM 733, младшие 4 байта).
    extent: u64,
    /// Размер содержимого (ISONUM 733, младшие 4 байта).
    size: u64,
    /// 7-байтовая дата записи.
    date: [u8; 7],
    /// Флаги записи.
    flags: u8,
    /// Длина имени.
    name_len: usize,
    /// Имя (буфер фиксированной длины, как `isoDr.name` Java).
    name: [u8; MAX_NAME_LEN],
}

/// Разбирает запись каталога, начинающуюся со смещения `start` сектора.
///
/// `Ok(None)` — нулевая длина записи, конец списка записей в секторе (как
/// `if (idr.length[0] == 0) break` в Java).
fn parse_record(
    sector: &[u8; SECTOR_BUFFER],
    start: usize,
) -> Result<Option<RecordView>, ArchiveError> {
    if start + RECORD_FIXED_SIZE > SECTOR_BUFFER {
        return Err(io_error(io::ErrorKind::InvalidData, "iso directory record out of sector"));
    }
    let length = usize::from(sector[start]);
    if length == 0 {
        return Ok(None);
    }
    let name_len = usize::from(sector[start + 32]);
    if name_len > MAX_NAME_LEN {
        return Err(io_error(io::ErrorKind::InvalidData, "iso directory record name too long"));
    }
    let mut date = [0_u8; 7];
    date.copy_from_slice(&sector[start + 18..start + 25]);
    let mut name = [0_u8; MAX_NAME_LEN];
    let name_start = start + RECORD_FIXED_SIZE;
    // Java копирует в буфер 128 байт столько, сколько осталось в секторе:
    // хвост буфера остаётся нулевым.
    let copy_len = MAX_NAME_LEN.min(SECTOR_BUFFER - name_start);
    name[..copy_len].copy_from_slice(&sector[name_start..name_start + copy_len]);
    Ok(Some(RecordView {
        start,
        length,
        end: start.saturating_add(length).min(SECTOR_BUFFER),
        extent: u64::from(le_u32(sector, start + 2)),
        size: u64::from(le_u32(sector, start + 10)),
        date,
        flags: sector[start + 25],
        name_len,
        name,
    }))
}

/// Читает little-endian `u32` из `buffer` со смещения `offset`.
fn le_u32(buffer: &[u8], offset: usize) -> u32 {
    let mut bytes = [0_u8; 4];
    bytes.copy_from_slice(&buffer[offset..offset + 4]);
    u32::from_le_bytes(bytes)
}

fn io_error(kind: io::ErrorKind, message: &'static str) -> ArchiveError {
    ArchiveError::Io(io::Error::new(kind, message))
}

// ------------------------------------------------------------ имена

/// Вид имени записи каталога.
enum NameKind {
    /// Запись `.` (`name_len == 1`, имя `0`).
    Current,
    /// Запись `..` (`name_len == 1`, имя `1`).
    Parent,
    /// Обычное имя после снятия `;VERSION` и пустого расширения.
    Normal(String),
}

impl NameKind {
    const fn is_special(&self) -> bool {
        matches!(self, Self::Current | Self::Parent)
    }

    fn into_normal(self) -> Option<String> {
        match self {
            Self::Normal(name) => Some(name),
            Self::Current | Self::Parent => None,
        }
    }
}

/// Декодирует имя записи как `IsoParser.parse_dir` + `IsoParser.newString`.
fn decode_record_name(record: &RecordView, level: u8) -> NameKind {
    let raw = &record.name[..record.name_len];
    if record.name_len == 1 && raw[0] == NAME_CURRENT {
        return NameKind::Current;
    }
    if record.name_len == 1 && raw[0] == NAME_PARENT {
        return NameKind::Parent;
    }
    let mut decoded =
        if level == 0 { String::from_utf8_lossy(raw).into_owned() } else { decode_utf16be(raw) };
    if let Some(position) = decoded.rfind(';') {
        decoded.truncate(position);
    }
    if decoded.ends_with('.') {
        decoded.pop();
    }
    NameKind::Normal(decoded)
}

/// Декодирует UTF-16BE (Joliet) с заменой ошибок, как
/// `new String(bytes, "UnicodeBigUnmarked")`: непарные суррогаты и непарный
/// хвостовой байт дают `U+FFFD`.
fn decode_utf16be(raw: &[u8]) -> String {
    let units: Vec<u16> =
        raw.as_chunks::<2>().0.iter().map(|chunk| u16::from_be_bytes(*chunk)).collect();
    let mut decoded = String::from_utf16_lossy(&units);
    if raw.len() % 2 == 1 {
        decoded.push('\u{FFFD}');
    }
    decoded
}

// ------------------------------------------------------------ дата

/// Переводит 7-байтовую дату записи в миллисекунды эпохи Unix.
///
/// Поля: год − 1900, месяц (1–12), день, час, минута, секунда и смещение
/// часового пояса от Гринвича в 15-минутных интервалах (знаковый байт,
/// положительный — восточнее). Значения вне диапазонов переносятся, как в
/// лояльном `java.util.Calendar` Java-оригинала.
fn record_date_to_millis(date: [u8; 7]) -> i64 {
    let year = 1900 + i64::from(date[0]);
    let month = i64::from(date[1]);
    let day = i64::from(date[2]);
    let hour = i64::from(date[3]);
    let minute = i64::from(date[4]);
    let second = i64::from(date[5]);
    let offset_minutes = 15 * i64::from(date[6].cast_signed());
    let total_months = year * 12 + (month - 1);
    let normalized_year = total_months.div_euclid(12);
    let normalized_month = total_months.rem_euclid(12) + 1;
    let days = days_from_civil(normalized_year, normalized_month, 1) + (day - 1);
    let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second - offset_minutes * 60;
    seconds * 1000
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

// ------------------------------------------------------------ Rock Ridge

/// Разобранные атрибуты Rock Ridge записи каталога.
#[derive(Debug, Default)]
struct RockRidge {
    /// Имя из записей `NM`.
    name: Option<String>,
    /// Цель символической ссылки из записей `SL`.
    symlink: Option<String>,
    /// Режим POSIX из записи `PX`.
    mode: Option<u32>,
}

/// Результат разбора области System Use.
#[derive(Debug, Default)]
struct SystemUse {
    /// Есть ли запись `SP` с сигнатурой `0xBE 0xEF` (признак Rock Ridge).
    susp: bool,
    /// Атрибуты Rock Ridge.
    rock_ridge: RockRidge,
}

/// Разбирает область System Use записи каталога (SUSP/Rock Ridge).
///
/// Неизвестные и необязательные записи (`SP`, `CE`, `ER`, `TF`, `ST`, …)
/// пропускаются по полю длины.
fn parse_system_use(sector: &[u8; SECTOR_BUFFER], record: &RecordView) -> SystemUse {
    let mut result = SystemUse::default();
    let padding = usize::from(record.name_len % 2 == 0);
    let start = record.start + RECORD_FIXED_SIZE + record.name_len + padding;
    if start > record.end {
        return result;
    }
    let mut position = start;
    while position + 4 <= record.end {
        let signature = &sector[position..position + 2];
        let length = usize::from(sector[position + 2]);
        if length < 4 || position + length > record.end {
            break;
        }
        let body = &sector[position + 4..position + length];
        match signature {
            b"SP" => {
                if length >= 7 && sector[position + 4] == 0xBE && sector[position + 5] == 0xEF {
                    result.susp = true;
                }
            }
            b"ST" => break,
            b"NM" => apply_nm(&mut result.rock_ridge, body),
            b"PX" => apply_px(&mut result.rock_ridge, body),
            b"SL" => apply_sl(&mut result.rock_ridge, body),
            _ => {}
        }
        position += length;
    }
    result
}

fn apply_nm(rock_ridge: &mut RockRidge, body: &[u8]) {
    let Some(&flags) = body.first() else {
        return;
    };
    let name = rock_ridge.name.get_or_insert_with(String::new);
    name.push_str(&String::from_utf8_lossy(&body[1..]));
    if flags & 0x02 != 0 {
        ".".clone_into(name);
    } else if flags & 0x04 != 0 {
        "..".clone_into(name);
    }
}

fn apply_px(rock_ridge: &mut RockRidge, body: &[u8]) {
    if body.len() >= 4 {
        rock_ridge.mode = Some(le_u32(body, 0));
    }
}

fn apply_sl(rock_ridge: &mut RockRidge, body: &[u8]) {
    let Some((_flags, components)) = body.split_first() else {
        return;
    };
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut absolute = false;
    let mut position = 0_usize;
    while position + 2 <= components.len() {
        let component_flags = components[position];
        let length = usize::from(components[position + 1]);
        let data_start = position + 2;
        let Some(data) = components.get(data_start..data_start + length) else {
            break;
        };
        position = data_start + length;
        if component_flags & 0x30 != 0 {
            // VOLROOT/HOST не дают сегмента пути.
            continue;
        }
        if component_flags & 0x08 != 0 {
            absolute = true;
            if component_flags & 0x01 == 0 {
                continue;
            }
        } else if component_flags & 0x02 != 0 {
            current.push('.');
        } else if component_flags & 0x04 != 0 {
            current.push_str("..");
        } else {
            current.push_str(&String::from_utf8_lossy(data));
        }
        if component_flags & 0x01 == 0 {
            parts.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    let mut target = parts.join("/");
    if absolute {
        target.insert(0, '/');
    }
    if !target.is_empty() {
        rock_ridge.symlink = Some(target);
    }
}

// ------------------------------------------------------------ разбор образа

/// Каталог, ожидающий разбора (`IsoParser.todo`).
struct DirToVisit {
    /// Префикс пути с завершающим `/` (`todo.name`).
    name: String,
    /// Начальный сектор данных каталога.
    extent: u64,
    /// Размер данных каталога в байтах.
    length: u64,
}

/// Контекст разбора записей одного образа.
struct ParseContext {
    /// Уровень Joliet: 0 — обычный ISO 9660, 1–3 — Joliet.
    level: u8,
    /// Использовать ли Rock Ridge (найдена запись `SP` в корне).
    rock_ridge: bool,
    /// Размер сектора образа.
    sector_size: u32,
}

/// Разбирает образ целиком: находит дескриптор тома, выбирает размер сектора
/// и обходит дерево каталогов очередью (`IsoParser.getEntries`).
fn parse_iso(file: &FileHandle) -> Result<IsoIndex, ArchiveError> {
    let mut stream = open_random_access(file)?;
    let file_size = stream.get_length()?;
    let (sector_size, pvd) = locate_volume_descriptor(&mut *stream, file_size)?;

    let mut level = 0_u8;
    let mut joliet: Option<[u8; SECTOR_BUFFER]> = None;
    for sector_index in (FIRST_DESCRIPTOR_SECTOR + 1)..=LAST_DESCRIPTOR_SECTOR {
        let Some(sector) = try_read_sector(&mut *stream, sector_index, sector_size)? else {
            break;
        };
        if sector[0] == 2 && &sector[1..6] == b"CD001" {
            level = match sector[90] {
                0x40 => 1,
                0x43 => 2,
                0x45 => 3,
                _ => 0,
            };
            joliet = Some(sector);
            break;
        }
    }

    let descriptor = match joliet {
        Some(sector) if level != 0 => sector,
        _ => pvd,
    };
    let root = descriptor_root(&descriptor)?;

    let rock_ridge = detect_rock_ridge(&mut *stream, &root, sector_size)?;
    let context = ParseContext { level, rock_ridge, sector_size };
    let mut entries = Vec::new();
    let mut queue = VecDeque::new();
    let mut current = DirToVisit { name: String::new(), extent: root.sector, length: root.size };
    loop {
        parse_directory(&mut *stream, &current, &context, &mut entries, &mut queue)?;
        let Some(next) = queue.pop_front() else {
            break;
        };
        current = next;
    }

    let mut by_path = HashMap::with_capacity(entries.len());
    for (position, meta) in entries.iter().enumerate() {
        by_path.insert(meta.entry.path().to_owned(), position);
    }
    Ok(IsoIndex { entries, by_path })
}

/// Находит размер сектора образа и читает Primary Volume Descriptor.
///
/// Кандидаты перебираются в порядке [`candidate_sector_sizes`]; берётся первый,
/// в котором сектор 16 начинается с сигнатуры `CD001`.
fn locate_volume_descriptor(
    stream: &mut dyn RandomAccessRead,
    file_size: u64,
) -> Result<(u32, [u8; SECTOR_BUFFER]), ArchiveError> {
    for sector_size in candidate_sector_sizes(file_size) {
        let Ok(sector) = read_sector(stream, FIRST_DESCRIPTOR_SECTOR, sector_size) else {
            continue;
        };
        if &sector[1..6] == b"CD001" {
            return Ok((sector_size, sector));
        }
    }
    Err(io_error(io::ErrorKind::InvalidData, "iso volume descriptor not found"))
}

/// Корневой каталог из поля `root_directory_record` дескриптора тома
/// (байты 156–190).
fn descriptor_root(descriptor: &[u8; SECTOR_BUFFER]) -> Result<Extent, ArchiveError> {
    let record = &descriptor[156..190];
    if record[0] == 0 {
        return Err(io_error(io::ErrorKind::InvalidData, "iso root directory record is empty"));
    }
    Ok(Extent { sector: u64::from(le_u32(record, 2)), size: u64::from(le_u32(record, 10)) })
}

/// Определяет, используется ли в образе Rock Ridge: запись `SP` с сигнатурой
/// `0xBE 0xEF` в области System Use записи `.` корневого каталога.
fn detect_rock_ridge(
    stream: &mut dyn RandomAccessRead,
    root: &Extent,
    sector_size: u32,
) -> Result<bool, ArchiveError> {
    if root.size == 0 {
        return Ok(false);
    }
    let sector = read_sector(stream, root.sector, sector_size)?;
    let Some(record) = parse_record(&sector, 0)? else {
        return Ok(false);
    };
    if record.name_len != 1 || record.name[0] != NAME_CURRENT {
        return Ok(false);
    }
    Ok(parse_system_use(&sector, &record).susp)
}

/// Читает 2048-байтовый сектор `index`; ошибка ввода-вывода, если сектор
/// недоступен (как `StreamUtils.readFully` в Java).
fn read_sector(
    stream: &mut dyn RandomAccessRead,
    index: u64,
    sector_size: u32,
) -> Result<[u8; SECTOR_BUFFER], ArchiveError> {
    stream.seek(offset_in_sector(index, sector_size))?;
    let mut buffer = [0_u8; SECTOR_BUFFER];
    stream.read_exact(&mut buffer)?;
    Ok(buffer)
}

/// Читает сектор, возвращая `None` на конце файла (`isoPvd`: `read == -1`).
fn try_read_sector(
    stream: &mut dyn RandomAccessRead,
    index: u64,
    sector_size: u32,
) -> Result<Option<[u8; SECTOR_BUFFER]>, ArchiveError> {
    stream.seek(offset_in_sector(index, sector_size))?;
    let mut buffer = [0_u8; SECTOR_BUFFER];
    match stream.read_exact(&mut buffer) {
        Ok(()) => Ok(Some(buffer)),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Разбирает каталог: читает сектора с записями и добавляет записи и
/// подкаталоги (`IsoParser.parse_dir`).
fn parse_directory(
    stream: &mut dyn RandomAccessRead,
    directory: &DirToVisit,
    context: &ParseContext,
    entries: &mut Vec<IsoEntryMeta>,
    queue: &mut VecDeque<DirToVisit>,
) -> Result<(), ArchiveError> {
    let mut remaining = directory.length;
    let mut sector_index = directory.extent;
    while remaining > 0 {
        let sector = read_sector(stream, sector_index, context.sector_size)?;
        remaining = remaining.saturating_sub(u64::from(MODE1_2048));
        sector_index += 1;
        let mut position = 0_usize;
        let mut multi_extent = None;
        while let Some(record) = parse_record(&sector, position)? {
            multi_extent =
                handle_record(&sector, &record, directory, context, entries, queue, multi_extent);
            position += record.length;
            if position > RECORD_START_LIMIT {
                break;
            }
        }
    }
    Ok(())
}

/// Обрабатывает одну запись каталога: имя, атрибуты Rock Ridge, multi-extent,
/// добавление записи и постановку подкаталога в очередь.
///
/// Возвращает индекс записи, ожидающей продолжения multi-extent.
fn handle_record(
    sector: &[u8; SECTOR_BUFFER],
    record: &RecordView,
    directory: &DirToVisit,
    context: &ParseContext,
    entries: &mut Vec<IsoEntryMeta>,
    queue: &mut VecDeque<DirToVisit>,
    multi_extent: Option<usize>,
) -> Option<usize> {
    let mut name = decode_record_name(record, context.level);
    let system_use =
        if context.rock_ridge { parse_system_use(sector, record) } else { SystemUse::default() };
    if !name.is_special()
        && let Some(rock_ridge_name) = system_use.rock_ridge.name
    {
        name = match rock_ridge_name.as_str() {
            "." => NameKind::Current,
            ".." => NameKind::Parent,
            _ => NameKind::Normal(rock_ridge_name),
        };
    }
    let name = name.into_normal()?;

    let is_directory =
        record.flags & FLAG_DIRECTORY != 0 && system_use.rock_ridge.symlink.is_none();
    let mut path = String::with_capacity(directory.name.len() + name.len() + 1);
    path.push_str(&directory.name);
    path.push_str(&name);
    if is_directory && !name.ends_with('/') {
        path.push('/');
    }

    if is_directory {
        let mut dir_name = directory.name.clone();
        dir_name.push_str(&name);
        if !name.ends_with('/') {
            dir_name.push('/');
        }
        queue.push_back(DirToVisit { name: dir_name, extent: record.extent, length: record.size });
    }

    let extent = Extent { sector: record.extent, size: record.size };
    let size = i64::try_from(record.size).unwrap_or(i64::MAX);
    if let Some(index) = multi_extent
        && !is_directory
        && entries.get(index).is_some_and(|meta| meta.entry.path() == path)
    {
        let meta = &mut entries[index];
        meta.extents.push(extent);
        meta.entry.set_size(meta.entry.size().saturating_add(size));
        return if record.flags & FLAG_MULTI_EXTENT != 0 { Some(index) } else { None };
    }

    let mut entry = ArchiveEntry::new(
        path.clone(),
        is_directory,
        record_date_to_millis(record.date),
        size,
        true,
    );
    if let Some(mode) = system_use.rock_ridge.mode {
        entry.set_permissions(SimpleFilePermissions::new(i32::try_from(mode).unwrap_or(0)));
    }
    if let Some(target) = system_use.rock_ridge.symlink {
        entry.set_symlink(true);
        entry.set_link_target(Some(target));
    }
    let pending = if !is_directory && record.flags & FLAG_MULTI_EXTENT != 0 {
        Some(entries.len())
    } else {
        None
    };
    entries.push(IsoEntryMeta { entry, extents: vec![extent], sector_size: context.sector_size });
    pending
}

// ------------------------------------------------------------ чтение записи

/// Потоковое чтение содержимого записи по секторам с пропуском заголовков и
/// ECC «сырых» образов (порт `IsoEntryInputStream`).
struct IsoEntryReader {
    stream: Box<dyn RandomAccessRead + Send>,
    extents: Vec<Extent>,
    sector_size: u32,
    buffer: [u8; SECTOR_BUFFER],
    buffer_pos: usize,
    buffer_len: usize,
    extent_index: usize,
    extent_pos: u64,
}

impl IsoEntryReader {
    /// Наполняет внутренний буфер следующим куском текущего экстента.
    ///
    /// Возвращает `false`, когда экстенты закончились.
    fn fill_buffer(&mut self) -> io::Result<bool> {
        loop {
            let Some(extent) = self.extents.get(self.extent_index) else {
                return Ok(false);
            };
            if self.extent_pos >= extent.size {
                self.extent_index += 1;
                self.extent_pos = 0;
                continue;
            }
            let block = self.extent_pos / u64::from(MODE1_2048);
            let offset_in_block =
                usize::try_from(self.extent_pos % u64::from(MODE1_2048)).unwrap_or(0);
            let length = (SECTOR_BUFFER - offset_in_block)
                .min(usize::try_from(extent.size - self.extent_pos).unwrap_or(usize::MAX));
            self.stream.seek(offset_in_sector(extent.sector + block, self.sector_size))?;
            self.stream.read_exact(&mut self.buffer[..length])?;
            self.buffer_pos = 0;
            self.buffer_len = length;
            self.extent_pos += length as u64;
            return Ok(true);
        }
    }
}

impl Read for IsoEntryReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut written = 0_usize;
        while written < out.len() {
            if self.buffer_pos == self.buffer_len && !self.fill_buffer()? {
                break;
            }
            let available = self.buffer_len - self.buffer_pos;
            let take = available.min(out.len() - written);
            out[written..written + take]
                .copy_from_slice(&self.buffer[self.buffer_pos..self.buffer_pos + take]);
            self.buffer_pos += take;
            written += take;
        }
        Ok(written)
    }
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

    const SECTOR: usize = 2048;

    // ---------------------------------------------- сборка тестовых образов
    // ---------------------------------------------- сборка тестовых образов

    /// Описание записи тестового образа.
    struct TestNode {
        name: &'static str,
        content: Vec<u8>,
        directory: bool,
        children: Vec<Self>,
        flags: u8,
        system_use: Vec<u8>,
    }

    fn iso_dir_node(name: &'static str, children: Vec<TestNode>) -> TestNode {
        TestNode {
            name,
            content: Vec::new(),
            directory: true,
            children,
            flags: FLAG_DIRECTORY,
            system_use: Vec::new(),
        }
    }

    fn iso_file_node(name: &'static str, content: &[u8]) -> TestNode {
        TestNode {
            name,
            content: content.to_vec(),
            directory: false,
            children: Vec::new(),
            flags: 0,
            system_use: Vec::new(),
        }
    }

    /// Собирает минимальный ISO-образ: дескриптор тома, каталоги и данные
    /// (таблицы путей не пишутся — парсер их не читает).
    struct ImageBuilder {
        image: Vec<u8>,
        next_sector: u64,
    }

    impl ImageBuilder {
        fn new() -> Self {
            let mut image = vec![0_u8; 16 * SECTOR];
            image.extend(std::iter::repeat_n(0_u8, 2 * SECTOR)); // PVD и терминатор
            Self { image, next_sector: 18 }
        }

        fn write_sector(&mut self, sector: u64, data: &[u8]) {
            let base = usize::try_from(sector).expect("sector") * SECTOR;
            if base + data.len() > self.image.len() {
                self.image.resize(base + data.len(), 0);
            }
            self.image[base..base + data.len()].copy_from_slice(data);
        }

        fn build(mut self, root: &TestNode) -> Vec<u8> {
            let root_sector = self.next_sector;
            self.next_sector += 1;
            let root_size = self.emit_directory_tree(root, root_sector);
            let pvd = Self::pvd(root_sector, root_size);
            self.write_sector(FIRST_DESCRIPTOR_SECTOR, &pvd);
            self.image
        }

        /// Пишет каталог и рекурсивно его подкаталоги; возвращает размер
        /// данных каталога в байтах (один сектор).
        fn emit_directory_tree(&mut self, node: &TestNode, sector: u64) -> usize {
            let mut records = vec![
                with_use(
                    make_record(&[NAME_CURRENT], sector, SECTOR as u64, FLAG_DIRECTORY),
                    &node.system_use,
                ),
                make_record(&[NAME_PARENT], sector, SECTOR as u64, FLAG_DIRECTORY),
            ];
            for child in &node.children {
                let child_sector = self.next_sector;
                self.next_sector += 1;
                if child.directory {
                    records.push(with_use(
                        make_record(
                            child.name.as_bytes(),
                            child_sector,
                            SECTOR as u64,
                            FLAG_DIRECTORY,
                        ),
                        &child.system_use,
                    ));
                    self.emit_directory_tree(child, child_sector);
                } else {
                    let blocks = child.content.len().div_ceil(SECTOR).max(1);
                    self.next_sector += (blocks - 1) as u64;
                    for (block_index, block) in child.content.chunks(SECTOR).enumerate() {
                        let mut data = vec![0_u8; SECTOR];
                        data[..block.len()].copy_from_slice(block);
                        let block_sector = child_sector + block_index as u64;
                        self.write_sector(block_sector, &data);
                    }
                    records.push(with_use(
                        make_record(
                            child.name.as_bytes(),
                            child_sector,
                            child.content.len() as u64,
                            child.flags,
                        ),
                        &child.system_use,
                    ));
                }
            }
            let mut data = vec![0_u8; SECTOR];
            let mut position = 0_usize;
            for record in records {
                data[position..position + record.len()].copy_from_slice(&record);
                position += record.len();
            }
            self.write_sector(sector, &data);
            SECTOR
        }

        fn pvd(root_sector: u64, root_size: usize) -> Vec<u8> {
            let mut pvd = vec![0_u8; SECTOR];
            pvd[0] = 1;
            pvd[1..6].copy_from_slice(b"CD001");
            pvd[6] = 1;
            let root = make_record(&[NAME_CURRENT], root_sector, root_size as u64, FLAG_DIRECTORY);
            pvd[156..156 + root.len()].copy_from_slice(&root);
            pvd
        }
    }

    fn make_record(name: &[u8], extent: u64, size: u64, flags: u8) -> Vec<u8> {
        let length = RECORD_FIXED_SIZE + name.len() + usize::from(name.len() % 2 == 0);
        let mut record = vec![0_u8; length];
        record[0] = u8::try_from(length).expect("record length");
        record[2..6].copy_from_slice(&(u32::try_from(extent).expect("extent")).to_le_bytes());
        record[10..14].copy_from_slice(&(u32::try_from(size).expect("size")).to_le_bytes());
        record[18] = 123;
        record[19] = 11;
        record[20] = 14;
        record[21] = 22;
        record[22] = 13;
        record[23] = 20;
        record[24] = 8;
        record[25] = flags;
        record[28] = 1;
        record[30] = 1;
        record[32] = u8::try_from(name.len()).expect("name length");
        record[33..33 + name.len()].copy_from_slice(name);
        record
    }

    fn with_use(mut record: Vec<u8>, system_use: &[u8]) -> Vec<u8> {
        if system_use.is_empty() {
            return record;
        }
        record.extend_from_slice(system_use);
        let length = record.len();
        record[0] = u8::try_from(length).expect("record length");
        record
    }

    // ---------------------------------------------- системные тесты

    #[test]
    fn guess_sector_size__sizes__matches_java() {
        assert_eq!(guess_sector_size(2048 * 10), MODE1_2048);
        assert_eq!(guess_sector_size(2352 * 10), MODE2_2352);
        assert_eq!(guess_sector_size(2336 * 10), MODE2_2336);
        assert_eq!(guess_sector_size(12345), MODE1_2048);
    }

    #[test]
    fn candidate_sector_sizes__order_and_all_divisors__matches_java_first() {
        assert_eq!(candidate_sector_sizes(2048 * 10), vec![MODE1_2048]);
        assert_eq!(candidate_sector_sizes(2352 * 10), vec![MODE2_2352, MODE1_2048]);
        assert_eq!(candidate_sector_sizes(12345), vec![MODE1_2048]);
        assert_eq!(candidate_sector_sizes(2352 * 10)[0], MODE2_2352);
    }

    #[test]
    fn offset_in_sector__modes__match_java() {
        assert_eq!(offset_in_sector(16, MODE1_2048), 16 * 2048);
        assert_eq!(offset_in_sector(2, MODE2_2352), 2 * 2352 + 24);
        assert_eq!(offset_in_sector(2, MODE2_2336), 2 * 2336 + 8);
    }

    #[test]
    fn record_date_to_millis__fields_and_timezone__match_java_calendar() {
        let date = [123, 11, 14, 22, 13, 20, 8];
        assert_eq!(record_date_to_millis(date), 1_699_992_800_000);
        let zero = [0, 1, 1, 0, 0, 0, 0];
        assert_eq!(record_date_to_millis(zero), -2_208_988_800_000);
    }

    #[test]
    fn record_date_to_millis__lenient_out_of_range__rolls_over_like_calendar() {
        let rollover = [123, 13, 32, 0, 0, 0, 0];
        let normalized = [124, 2, 1, 0, 0, 0, 0];
        assert_eq!(record_date_to_millis(rollover), record_date_to_millis(normalized));
        let negative = [123, 11, 14, 22, 13, 20, (-8_i8).cast_unsigned()];
        assert_eq!(record_date_to_millis(negative), 1_700_007_200_000);
    }

    #[test]
    fn decode_utf16be__odd_and_surrogate__replaces_errors() {
        assert_eq!(decode_utf16be(&[0x04, 0x44, 0x04, 0x30]), "фа");
        assert_eq!(decode_utf16be(b"A"), "\u{FFFD}");
        assert_eq!(decode_utf16be(&[0xD8, 0x00]), "\u{FFFD}");
        assert_eq!(decode_utf16be(&[0x00, b'A', 0x42]), "A\u{FFFD}");
        assert_eq!(decode_utf16be(b""), "");
    }

    #[test]
    fn decode_record_name__iso_and_joliet__strip_version_and_empty_extension() {
        let record = record_with_name(b"README.TXT;1");
        match decode_record_name(&record, 0) {
            NameKind::Normal(name) => assert_eq!(name, "README.TXT"),
            _ => panic!("expected normal name"),
        }
        let record = record_with_name(b"EMPTY.;1");
        match decode_record_name(&record, 0) {
            NameKind::Normal(name) => assert_eq!(name, "EMPTY"),
            _ => panic!("expected normal name"),
        }
        let record = record_with_name(&[NAME_CURRENT]);
        assert!(matches!(decode_record_name(&record, 0), NameKind::Current));
        let record = record_with_name(&[NAME_PARENT]);
        assert!(matches!(decode_record_name(&record, 0), NameKind::Parent));
        let utf16 = [0x04, 0x44, 0x04, 0x30, 0x04, 0x39, 0x04, 0x3B];
        let record = record_with_name(&utf16);
        match decode_record_name(&record, 2) {
            NameKind::Normal(name) => assert_eq!(name, "файл"),
            _ => panic!("expected normal name"),
        }
    }

    fn record_with_name(name: &[u8]) -> RecordView {
        let mut record = RecordView {
            start: 0,
            length: 0,
            end: 0,
            extent: 0,
            size: 0,
            date: [0; 7],
            flags: 0,
            name_len: name.len(),
            name: [0; MAX_NAME_LEN],
        };
        record.name[..name.len()].copy_from_slice(name);
        record
    }

    #[test]
    fn parse_record__empty_and_malformed__handled() {
        let sector = [0_u8; SECTOR_BUFFER];
        assert!(parse_record(&sector, 0).expect("empty").is_none());
        let mut sector = [0_u8; SECTOR_BUFFER];
        sector[0] = 40;
        sector[32] = 200;
        let error = parse_record(&sector, 0).err().expect("name too long");
        assert!(matches!(error, ArchiveError::Io(_)));
        let error = parse_record(&sector, SECTOR_BUFFER - 1).err().expect("out of sector");
        assert!(matches!(error, ArchiveError::Io(_)));
    }

    #[test]
    fn parse_record__fields__match_layout() {
        let mut sector = [0_u8; SECTOR_BUFFER];
        let record = make_record(b"FILE.TXT;1", 42, 7, FLAG_DIRECTORY);
        sector[..record.len()].copy_from_slice(&record);
        let view = parse_record(&sector, 0).expect("parse").expect("record");
        assert_eq!(view.length, record.len());
        assert_eq!(view.extent, 42);
        assert_eq!(view.size, 7);
        assert_eq!(view.flags, FLAG_DIRECTORY);
        assert_eq!(view.date, [123, 11, 14, 22, 13, 20, 8]);
        assert_eq!(view.name_len, 10);
        assert_eq!(&view.name[..10], b"FILE.TXT;1");
        assert_eq!(view.end, record.len());
    }

    #[test]
    fn system_use__sp_nm_px_sl__parsed() {
        let sector = system_use_sector(b"NAME.TXT", &susp_with_rr());
        let record = parse_record(&sector, 0).expect("parse").expect("record");
        let parsed = parse_system_use(&sector, &record);
        assert!(parsed.susp);
        assert_eq!(parsed.rock_ridge.name.as_deref(), Some("имя.txt"));
        assert_eq!(parsed.rock_ridge.mode, Some(0o100_644 + 0o10_000));
        assert_eq!(parsed.rock_ridge.symlink.as_deref(), Some("dir/файл"));
    }

    #[test]
    fn system_use__continuation_and_special_names__parsed() {
        let mut entries = Vec::new();
        entries.extend_from_slice(&susp_entry("SP", &[0xBE, 0xEF, 0]));
        entries.extend_from_slice(&susp_entry("NM", &[0x01, b'l', b'o', b'n']));
        entries.extend_from_slice(&susp_entry("NM", &[0x00, b'g']));
        entries.extend_from_slice(&susp_entry("NM", &[0x02]));
        let sector = system_use_sector(b"X", &entries);
        let record = parse_record(&sector, 0).expect("parse").expect("record");
        let parsed = parse_system_use(&sector, &record);
        assert_eq!(parsed.rock_ridge.name.as_deref(), Some("."));
        assert!(parsed.susp);
    }

    #[test]
    fn system_use__unknown_and_truncated_entries__ignored() {
        let mut entries = Vec::new();
        entries.extend_from_slice(&susp_entry("ZZ", &[1, 2, 3]));
        entries.extend_from_slice(&susp_entry("ST", &[]));
        entries.extend_from_slice(&susp_entry("NM", &[0, b'x']));
        let sector = system_use_sector(b"Y", &entries);
        let record = parse_record(&sector, 0).expect("parse").expect("record");
        let parsed = parse_system_use(&sector, &record);
        assert!(!parsed.susp);
        assert_eq!(parsed.rock_ridge.name, None);
        // Обрезанная запись SUSP (длина больше сектора) останавливает разбор.
        let mut broken = Vec::new();
        broken.extend_from_slice(&susp_entry("NM", &[0, b'x']));
        broken.extend_from_slice(&[b'N', b'M', 200, 1]);
        let sector = system_use_sector(b"Y", &broken);
        let record = parse_record(&sector, 0).expect("parse").expect("record");
        let parsed = parse_system_use(&sector, &record);
        assert_eq!(parsed.rock_ridge.name.as_deref(), Some("x"));
    }

    fn susp_entry(signature: &str, body: &[u8]) -> Vec<u8> {
        let signature = signature.as_bytes();
        let mut entry =
            vec![signature[0], signature[1], u8::try_from(body.len() + 4).expect("len"), 1];
        entry.extend_from_slice(body);
        entry
    }

    fn susp_with_rr() -> Vec<u8> {
        let mut entries = susp_entry("SP", &[0xBE, 0xEF, 0]);
        let mut nm = vec![0_u8];
        nm.extend_from_slice("имя.txt".as_bytes());
        entries.extend_from_slice(&susp_entry("NM", &nm));
        let mut px = Vec::new();
        px.extend_from_slice(&(0o100_644_u32 + 0o10_000).to_le_bytes());
        px.extend_from_slice(&0_u32.to_be_bytes());
        entries.extend_from_slice(&susp_entry("PX", &px));
        let mut sl = vec![0_u8];
        for component in ["dir", "файл"] {
            sl.push(0);
            sl.push(u8::try_from(component.len()).expect("len"));
            sl.extend_from_slice(component.as_bytes());
        }
        entries.extend_from_slice(&susp_entry("SL", &sl));
        entries
    }

    fn system_use_sector(name: &[u8], system_use: &[u8]) -> [u8; SECTOR_BUFFER] {
        let record = with_use(make_record(name, 5, 6, 0), system_use);
        let mut sector = [0_u8; SECTOR_BUFFER];
        sector[..record.len()].copy_from_slice(&record);
        sector
    }

    #[test]
    fn apply_sl__absolute_parent_root_and_continue__builds_path() {
        let mut rock_ridge = RockRidge::default();
        // SL: корень (ROOT), затем "etc" и "passwd".
        let mut body = vec![0_u8, 0x08, 0];
        body.extend_from_slice(&[0x00, 3, b'e', b't', b'c']);
        body.extend_from_slice(&[0x00, 6, b'p', b'a', b's', b's', b'w', b'd']);
        apply_sl(&mut rock_ridge, &body);
        assert_eq!(rock_ridge.symlink.as_deref(), Some("/etc/passwd"));

        let mut relative = RockRidge::default();
        // ".." + "current" (0x02) + продолжение "ab"+"cd".
        let mut body = vec![0_u8];
        body.extend_from_slice(&[0x04, 0]);
        body.extend_from_slice(&[0x02, 0]);
        body.extend_from_slice(&[0x01, 2, b'a', b'b']);
        body.extend_from_slice(&[0x00, 2, b'c', b'd']);
        apply_sl(&mut relative, &body);
        assert_eq!(relative.symlink.as_deref(), Some(".././abcd"));

        let mut empty = RockRidge::default();
        apply_sl(&mut empty, &[]);
        assert_eq!(empty.symlink, None);
        let mut truncated = RockRidge::default();
        apply_sl(&mut truncated, &[0, 0, 9, b'x']);
        assert_eq!(truncated.symlink, None);

        let mut ignored = RockRidge::default();
        // ROOT + VOLROOT/HOST (0x10/0x20) не дают сегментов.
        let body = [0_u8, 0x08, 0, 0x30, 2, b'h', b'i'];
        apply_sl(&mut ignored, &body);
        assert_eq!(ignored.symlink.as_deref(), Some("/"));
    }

    #[test]
    fn apply_nm_and_px__short_bodies__ignored() {
        let mut rock_ridge = RockRidge::default();
        apply_nm(&mut rock_ridge, &[]);
        assert_eq!(rock_ridge.name, None);
        apply_nm(&mut rock_ridge, &[0]);
        assert_eq!(rock_ridge.name.as_deref(), Some(""));
        apply_px(&mut rock_ridge, &[1, 2]);
        assert_eq!(rock_ridge.mode, None);
        apply_px(&mut rock_ridge, &0o644_u32.to_le_bytes());
        assert_eq!(rock_ridge.mode, Some(0o644));
    }

    #[test]
    fn iso_archive__builder_image__lists_and_reads_entries() {
        let root = iso_dir_node(
            "",
            vec![
                iso_dir_node("DOCS", vec![iso_file_node("README.TXT;1", b"hello")]),
                iso_file_node("DATA.BIN;1", b"0123456789"),
            ],
        );
        let image = ImageBuilder::new().build(&root);
        let (temp, file) = write_image(&image);
        let archive = IsoArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].path(), "DOCS/");
        assert!(entries[0].is_directory());
        assert_eq!(entries[1].path(), "DATA.BIN");
        assert_eq!(entries[2].path(), "DOCS/README.TXT");
        assert_eq!(read_entry(&archive, &entries[2]), b"hello");
        assert_eq!(read_entry(&archive, &entries[1]), b"0123456789");
        assert_eq!(entries[1].date(), 1_699_992_800_000);
        assert_eq!(entries[1].size(), 10);
        drop(temp);
    }

    #[test]
    fn iso_archive__rock_ridge__uses_names_permissions_and_symlinks() {
        let mut root_system_use = susp_entry("SP", &[0xBE, 0xEF, 0]);
        root_system_use.extend_from_slice(&susp_entry("PX", &0o040_755_u32.to_le_bytes()));
        let mut child_system_use = susp_entry("NM", &{
            let mut body = vec![0_u8];
            body.extend_from_slice(b"readme.txt");
            body
        });
        child_system_use.extend_from_slice(&susp_entry("PX", &0o100_640_u32.to_le_bytes()));
        let mut link_use = susp_entry("NM", &[0, b'l', b'i', b'n', b'k']);
        let sl = vec![0_u8, 0x01, 3, b'r', b'e', b'a', 0x00, 3, b'd', b'm', b'e'];
        link_use.extend_from_slice(&susp_entry("SL", &sl));

        let mut dir_node = iso_dir_node("DOCS", vec![]);
        dir_node.system_use = susp_entry("NM", &[0, b'd', b'o', b'c', b's']);
        dir_node.system_use.extend_from_slice(&susp_entry("PX", &0o040_755_u32.to_le_bytes()));
        dir_node.children.push(TestNode {
            name: "README.TXT;1",
            content: b"body".to_vec(),
            directory: false,
            children: Vec::new(),
            flags: 0,
            system_use: child_system_use,
        });
        dir_node.children.push(TestNode {
            name: "LINK;1",
            content: Vec::new(),
            directory: false,
            children: Vec::new(),
            flags: 0,
            system_use: link_use,
        });
        let mut root = iso_dir_node("", vec![dir_node]);
        root.system_use = root_system_use;
        let image = ImageBuilder::new().build(&root);
        let (temp, file) = write_image(&image);
        let archive = IsoArchive::new(file);
        let entries = collect_entries(&archive);
        let paths: Vec<&str> = entries.iter().map(ArchiveEntry::path).collect();
        assert_eq!(paths, vec!["docs/", "docs/readme.txt", "docs/link"]);
        assert_eq!(entries[0].permissions().int_value(), 0o040_755);
        assert_eq!(entries[1].permissions().int_value(), 0o100_640);
        assert!(entries[2].is_symlink());
        assert_eq!(entries[2].link_target(), Some("readme"));
        drop(temp);
    }

    #[test]
    fn iso_archive__multi_extent__merges_records_and_reads_all_extents() {
        let first = vec![b'a'; SECTOR];
        let second = vec![b'b'; 100];
        let mut sector = [0_u8; SECTOR_BUFFER];
        let mut position = 0_usize;
        let records = [
            make_record(&[NAME_CURRENT], 20, SECTOR as u64, FLAG_DIRECTORY),
            make_record(&[NAME_PARENT], 20, SECTOR as u64, FLAG_DIRECTORY),
            make_record(b"BIG.BIN;1", 21, SECTOR as u64, FLAG_MULTI_EXTENT),
            make_record(b"BIG.BIN;1", 22, 100, 0),
        ];
        for record in &records {
            sector[position..position + record.len()].copy_from_slice(record);
            position += record.len();
        }
        let mut image = vec![0_u8; 23 * SECTOR];
        let pvd = make_record(&[NAME_CURRENT], 20, SECTOR as u64, FLAG_DIRECTORY);
        image[16 * SECTOR] = 1;
        image[16 * SECTOR + 1..16 * SECTOR + 6].copy_from_slice(b"CD001");
        image[16 * SECTOR + 156..16 * SECTOR + 156 + pvd.len()].copy_from_slice(&pvd);
        image[20 * SECTOR..20 * SECTOR + SECTOR].copy_from_slice(&sector);
        image[21 * SECTOR..22 * SECTOR].copy_from_slice(&first);
        image[22 * SECTOR..22 * SECTOR + second.len()].copy_from_slice(&second);
        let (temp, file) = write_image(&image);
        let archive = IsoArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path(), "BIG.BIN");
        assert_eq!(entries[0].size(), 2148);
        let content = read_entry(&archive, &entries[0]);
        assert_eq!(content.len(), 2148);
        assert!(content[..SECTOR].iter().all(|byte| *byte == b'a'));
        assert!(content[SECTOR..].iter().all(|byte| *byte == b'b'));
        drop(temp);
    }

    #[test]
    fn iso_archive__open_entry__unknown_path_returns_error() {
        let root = iso_dir_node("", vec![iso_file_node("A.TXT;1", b"x")]);
        let image = ImageBuilder::new().build(&root);
        let (temp, file) = write_image(&image);
        let archive = IsoArchive::new(file);
        let error = archive
            .open_entry(&ArchiveEntry::new("missing", false, 0, 0, true))
            .err()
            .expect("missing entry");
        assert!(matches!(error, ArchiveError::EntryNotFound(path) if path == "missing"));
        assert!(format!("{archive:?}").contains("IsoArchive"));
        assert!(!archive.is_writable());
        assert_eq!(archive.empty_archive_bytes(), None);
        drop(temp);
    }

    #[test]
    fn iso_archive__cache_and_invalidate__reparse_after_change() {
        let root = iso_dir_node("", vec![iso_file_node("A.TXT;1", b"x")]);
        let image = ImageBuilder::new().build(&root);
        let (temp, file) = write_image(&image);
        let archive = IsoArchive::new(file);
        assert_eq!(collect_entries(&archive).len(), 1);
        assert_eq!(collect_entries(&archive).len(), 1);
        let other_root =
            iso_dir_node("", vec![iso_file_node("A.TXT;1", b"x"), iso_file_node("B.TXT;1", b"y")]);
        let other = ImageBuilder::new().build(&other_root);
        fs::write(temp.path().join("image.iso"), &other).expect("rewrite");
        archive.invalidate();
        assert_eq!(collect_entries(&archive).len(), 2);
        assert_eq!(archive.file().name(), "image.iso");
        drop(temp);
    }

    #[test]
    fn iso_archive__non_iso_and_truncated__returns_errors() {
        let (temp, file) = write_image(b"not an iso image");
        let archive = IsoArchive::new(file);
        assert!(archive.entries().is_err());
        let mut truncated = vec![0_u8; 17 * SECTOR];
        truncated[16 * SECTOR] = 1;
        truncated[16 * SECTOR + 1..16 * SECTOR + 6].copy_from_slice(b"CD001");
        let (temp2, file2) = write_image(&truncated);
        let archive2 = IsoArchive::new(file2);
        assert!(archive2.entries().is_err());
        drop(temp);
        drop(temp2);
    }

    #[test]
    fn iso_archive__truncated_content__read_returns_error() {
        let root = iso_dir_node("", vec![iso_file_node("A.TXT;1", b"0123456789")]);
        let mut image = ImageBuilder::new().build(&root);
        image.truncate(image.len() - SECTOR);
        let (temp, file) = write_image(&image);
        let archive = IsoArchive::new(file);
        let entries = collect_entries(&archive);
        let mut reader = archive.open_entry(&entries[0]).expect("stream");
        let mut buffer = Vec::new();
        let error = reader.read_to_end(&mut buffer).expect_err("truncated");
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        drop(temp);
    }

    #[test]
    fn iso_archive__root_record_empty_and_missing_signature__errors() {
        let mut image = vec![0_u8; 33 * SECTOR];
        image[16 * SECTOR] = 1;
        image[16 * SECTOR + 1..16 * SECTOR + 6].copy_from_slice(b"CD001");
        let (temp, file) = write_image(&image);
        assert!(IsoArchive::new(file).entries().is_err());
        drop(temp);
    }

    #[test]
    fn iso_archive__joliet_descriptor__uses_utf16_names() {
        let mut image = vec![0_u8; 33 * SECTOR];
        // PVD: корень без записей (пустой каталог).
        let root = make_record(&[NAME_CURRENT], 20, SECTOR as u64, FLAG_DIRECTORY);
        image[16 * SECTOR + 1..16 * SECTOR + 6].copy_from_slice(b"CD001");
        image[16 * SECTOR + 156..16 * SECTOR + 156 + root.len()].copy_from_slice(&root);
        // SVD в секторе 17 с Joliet level 3.
        image[17 * SECTOR] = 2;
        image[17 * SECTOR + 1..17 * SECTOR + 6].copy_from_slice(b"CD001");
        image[17 * SECTOR + 90] = 0x45;
        let joliet_root = make_record(&[NAME_CURRENT], 21, SECTOR as u64, FLAG_DIRECTORY);
        image[17 * SECTOR + 156..17 * SECTOR + 156 + joliet_root.len()]
            .copy_from_slice(&joliet_root);
        // Каталоги: ISO — 20, Joliet — 21.
        for sector in [20_u64, 21] {
            let base = usize::try_from(sector).expect("sector") * SECTOR;
            let dot = make_record(&[NAME_CURRENT], sector, SECTOR as u64, FLAG_DIRECTORY);
            let dotdot = make_record(&[NAME_PARENT], sector, SECTOR as u64, FLAG_DIRECTORY);
            image[base..base + dot.len()].copy_from_slice(&dot);
            image[base + dot.len()..base + dot.len() + dotdot.len()].copy_from_slice(&dotdot);
        }
        let utf16: Vec<u8> = "файл.txt".encode_utf16().flat_map(u16::to_be_bytes).collect();
        let entry = make_record(&utf16, 22, 1, 0);
        let base = 21 * SECTOR + 68;
        image[base..base + entry.len()].copy_from_slice(&entry);
        image[22 * SECTOR] = b'x';
        let (temp, file) = write_image(&image);
        let archive = IsoArchive::new(file);
        let entries = collect_entries(&archive);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path(), "файл.txt");
        assert_eq!(read_entry(&archive, &entries[0]), b"x");
        drop(temp);
    }

    #[test]
    fn iso_archive__raw_sector_sizes__read_fixture_images() {
        for (name, expected) in
            [("raw2352", b"hello iso\n".as_slice()), ("raw2336", b"hello iso\n".as_slice())]
        {
            let path = mc_testkit::fixture_path(&format!("archives/iso-cases/{name}.iso"));
            let file = local_handle(&path);
            let archive = IsoArchive::new(file);
            let entries = collect_entries(&archive);
            let entry =
                entries.iter().find(|entry| entry.path() == "DOCS/README.TXT").expect("entry");
            assert_eq!(read_entry(&archive, entry), expected, "case {name}");
        }
    }

    #[test]
    fn iso_entry_reader__small_buffers__same_content() {
        let root = iso_dir_node("", vec![iso_file_node("A.BIN;1", &vec![7_u8; 5000])]);
        let image = ImageBuilder::new().build(&root);
        let (temp, file) = write_image(&image);
        let archive = IsoArchive::new(file);
        let entries = collect_entries(&archive);
        let mut reader = archive.open_entry(&entries[0]).expect("stream");
        let mut content = Vec::new();
        let mut chunk = [0_u8; 7];
        loop {
            let read = reader.read(&mut chunk).expect("read");
            if read == 0 {
                break;
            }
            content.extend_from_slice(&chunk[..read]);
        }
        assert_eq!(content, vec![7_u8; 5000]);
        let mut reader = archive.open_entry(&entries[0]).expect("stream");
        assert_eq!(reader.read(&mut []).expect("empty read"), 0);
        drop(temp);
    }

    #[test]
    fn provider__metadata_and_open__matches_java() {
        let provider = IsoFormatProvider;
        assert_eq!(provider.name(), "iso");
        assert_eq!(provider.extensions(), ISO_EXTENSIONS);
        let root = iso_dir_node("", vec![iso_file_node("A.TXT;1", b"x")]);
        let image = ImageBuilder::new().build(&root);
        let (temp, file) = write_image(&image);
        let archive = provider.open(file, &OpenOptions::new()).expect("open");
        assert_eq!(
            archive.entries().expect("entries").next_entry().expect("next").expect("entry").path(),
            "A.TXT"
        );
        drop(temp);
    }

    #[test]
    fn registry__builtin_providers__opens_iso_and_wraps_vfs() {
        let registry = ArchiveRegistry::with_builtin_providers();
        assert!(registry.is_archive_filename("image.ISO"));
        assert!(!registry.is_archive_filename("image.nrg"));
        let root = iso_dir_node("", vec![iso_file_node("A.TXT;1", b"payload")]);
        let image = ImageBuilder::new().build(&root);
        let (temp, file) = write_image(&image);
        let wrapped = registry.wrap_archive(file, &OpenOptions::new()).expect("wrap");
        assert!(wrapped.is_archive());
        let children = wrapped.children().expect("children");
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].name(), "A.TXT");
        let mut content = Vec::new();
        children[0].input_stream().expect("stream").read_to_end(&mut content).expect("read");
        assert_eq!(content, b"payload");
        drop(temp);
    }

    #[test]
    fn detect_rock_ridge__without_sp_and_empty_root__false() {
        let (temp, file) = write_image(&vec![0_u8; 33 * SECTOR]);
        let mut stream = open_random_access(&file).expect("stream");
        let empty = Extent { sector: 20, size: 0 };
        assert!(!detect_rock_ridge(&mut *stream, &empty, MODE1_2048).expect("empty"));
        let root = Extent { sector: 20, size: SECTOR as u64 };
        assert!(!detect_rock_ridge(&mut *stream, &root, MODE1_2048).expect("no record"));
        drop(temp);
    }

    #[test]
    fn try_read_sector__eof__returns_none() {
        let (temp, file) = write_image(&vec![0_u8; 16 * SECTOR]);
        let mut stream = open_random_access(&file).expect("stream");
        assert!(try_read_sector(&mut *stream, 16, MODE1_2048).expect("read").is_none());
        drop(temp);
        let (temp, file) = write_image(&vec![0_u8; 17 * SECTOR]);
        let mut stream = open_random_access(&file).expect("stream");
        assert!(try_read_sector(&mut *stream, 16, MODE1_2048).expect("read").is_some());
        drop(temp);
    }

    fn local_handle(path: &Path) -> FileHandle {
        let location = path.to_str().expect("utf-8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
    }

    fn write_image(image: &[u8]) -> (TempDir, FileHandle) {
        let temp = TempDir::new("iso-image").expect("temp");
        let path = temp.path().join("image.iso");
        fs::write(&path, image).expect("write image");
        let file = local_handle(&path);
        (temp, file)
    }

    fn collect_entries(archive: &IsoArchive) -> Vec<ArchiveEntry> {
        let mut iterator = archive.entries().expect("entries");
        let mut entries = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            entries.push(entry);
        }
        iterator.close().expect("close");
        entries
    }

    fn read_entry(archive: &IsoArchive, entry: &ArchiveEntry) -> Vec<u8> {
        let mut content = Vec::new();
        archive.open_entry(entry).expect("stream").read_to_end(&mut content).expect("read");
        content
    }
}
