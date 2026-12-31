//! Архивы порта muCommander — порт `mucommander-archiver` и абстракции
//! `commons-file/archive` (этап 5.1).
//!
//! Крейт переносит:
//!
//! - [`format`] — [`ArchiverFormat`] (8 форматов `Archiver`), имена,
//!   расширения, признаки нескольких записей/комментария/пароля,
//!   [`normalize_entry_path`], [`check_password`];
//! - [`entry`] — [`ArchiveEntry`] и [`tree::ArchiveEntryTree`]: атрибуты
//!   записи, путь, имя, глубина, права по умолчанию, равенство/хеш без учёта
//!   завершающего `/`, дерево записей с автоматическими каталогами;
//! - [`iterator`] — [`ArchiveEntryIterator`] и готовые итераторы одной записи
//!   и обёртки над `Iterator`;
//! - [`archive`] — [`Archive`] (ленивый список записей + поток содержимого),
//!   [`ArchiveFormatProvider`], [`ArchiveRegistry`] (реестр форматов и
//!   [`mc_vfs::ArchiveResolver`] для `FileFactory`), [`OpenOptions`];
//! - [`writer`] — [`ArchiveWriter`] и [`SingleFileArchiveWriter`]
//!   (`Archiver`/`SingleFileArchiver`), [`write_archive_entry`];
//! - [`pack`] — [`pack_files`]: рекурсивная упаковка набора файлов
//!   (`ArchiveJob` Java-оригинала);
//! - [`limits`] — [`ArchiveLimits`] и [`ExtractionGuard`]: защита от zip-slip
//!   ([`sanitize_entry_path`]) и бомб по числу записей, размеру записи,
//!   суммарному размеру и глубине, с подсчётом фактически прочитанных байт;
//! - [`extract`] — потоковая распаковка [`extract_archive`] в каталог с
//!   защитой от выхода путей, ссылок наружу и записи через ссылки;
//! - [`vfs`] — [`ArchiveFile`] и [`ArchiveEntryFile`] (VFS-файл архива и его
//!   записи, только чтение): листинг, чтение записей, `is_archive`,
//!   [`FileHandle::parent_archive`];
//! - [`iso`] — ISO 9660/Joliet/Rock Ridge (этап 5.3): [`IsoArchive`] и
//!   [`IsoFormatProvider`], многоэкстентные файлы, потоковое чтение записей;
//! - [`ar`] — Unix ar (этап 5.4): [`ArArchive`] и [`ArFormatProvider`],
//!   BSD `#1/` и GNU `//` длинные имена;
//! - [`cpio`] — CPIO (этап 5.4): [`CpioArchive`] и [`CpioFormatProvider`],
//!   форматы `newc`/`crc`/`odc`/binary;
//! - [`rpm`] — RPM (этап 5.4): [`RpmArchive`] и [`RpmFormatProvider`], lead,
//!   заголовки и единственная запись payload (как 7-Zip/Java-оригинал);
//! - [`lst`] — LST Total Commander (этап 5.4): [`LstArchive`] и
//!   [`LstFormatProvider`], потоковый разбор списка и чтение файлов базы;
//! - [`sevenz`] — 7z (этап 5.5): [`SevenZipArchive`] и
//!   [`SevenZipFormatProvider`] поверх `sevenz-rust2` (LZMA/LZMA2/COPY/BZIP2/
//!   `PPMd`, AES-256 и зашифрованные заголовки, многотомные `.7z.001`);
//! - [`rar`] — RAR (этап 5.5): [`RarArchive`] и [`RarFormatProvider`] поверх
//!   `unrar-rs` (RAR4 и RAR5, пароли, многотомные `.partN.rar`/`.rNN`),
//!   потоковое чтение записей в фоне.
//!
//! Отличия от Java-оригинала:
//!
//! - нет глобального статического реестра форматов: [`ArchiveRegistry`]
//!   создаётся вызывающим кодом и передаётся в `mc_vfs::SchemeRegistry`
//!   через `set_archive_resolver` (бэклог #42 закрыт хуком; провайдеры
//!   форматов появятся на этапе 5.2);
//! - `Archive` — трейт с `&self`, без явного `close`: ресурсы освобождаются
//!   `Drop`, ошибки закрытия возвращает `ArchiveEntryIterator::close` и
//!   [`ArchiveWriter::close`];
//! - писатели многозаписных форматов (`Zip`/`Tar`) и шифрование появятся в
//!   5.2; в 5.1 реализован однозаписный [`SingleFileArchiveWriter`] и контракт
//!   [`ArchiveWriter`];
//! - запись/изменение содержимого архивов (`AbstractRWArchiveFile`) отложено
//!   до 5.2 (zip);
//! - `ArchiveFormatProvider::getFile(AbstractFile)` заменён на
//!   [`ArchiveFormatProvider::open`], возвращающий открытый [`Archive`], а
//!   обёртка в VFS-файл делается [`ArchiveRegistry::wrap_archive`];
//! - при распаковке не применяются права/дата записей (это добавится вместе
//!   с форматами в 5.2).
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod ar;
pub mod archive;
pub mod compressed;
pub mod cpio;
pub mod entry;
pub mod error;
pub mod extract;
pub mod format;
pub mod iso;
pub mod iterator;
pub mod limits;
pub mod lst;
pub mod pack;
mod pump;
pub mod rar;
pub mod rpm;
pub mod sevenz;
pub mod tar;
pub mod tree;
pub mod vfs;
pub mod writer;
pub mod zip;

#[cfg(test)]
mod fixture_tests;
#[cfg(test)]
pub(crate) mod test_support;

pub use ar::{AR_EXTENSIONS, ArArchive, ArFormatProvider};
pub use archive::{Archive, ArchiveFormatProvider, ArchiveRegistry, OpenOptions};
pub use compressed::{
    Bzip2FormatProvider, CompressedArchiveWriter, CompressedFormat, GzipFormatProvider,
    SingleCompressedArchive, XzFormatProvider, single_entry_path,
};
pub use cpio::{CPIO_EXTENSIONS, CpioArchive, CpioFormatProvider};
pub use entry::ArchiveEntry;
pub use error::{ArchiveError, LimitKind, PathErrorKind};
pub use extract::{
    ExistingFileAction, ExtractionStats, extract_archive, extract_archive_with,
    validate_symlink_target,
};
pub use format::{ArchiverFormat, check_password, normalize_entry_path};
pub use iso::{ISO_EXTENSIONS, IsoArchive, IsoFormatProvider};
pub use iterator::{ArchiveEntryIterator, SingleArchiveEntryIterator, WrapperArchiveEntryIterator};
pub use limits::{
    ArchiveLimits, DEFAULT_MAX_DEPTH, DEFAULT_MAX_ENTRIES, DEFAULT_MAX_ENTRY_SIZE,
    DEFAULT_MAX_TOTAL_SIZE, ExtractionGuard, copy_entry_limited, sanitize_entry_path,
};
pub use lst::{LST_EXTENSIONS, LstArchive, LstFormatProvider};
pub use pack::{PackStats, pack_files};
pub use rar::{RAR_EXTENSIONS, RarArchive, RarFormatProvider};
pub use rpm::{RPM_EXTENSIONS, RpmArchive, RpmFormatProvider};
pub use sevenz::{SEVENZ_EXTENSIONS, SevenZipArchive, SevenZipFormatProvider};
pub use tar::{TarArchive, TarArchiveWriter, TarFormatProvider};
pub use tree::ArchiveEntryTree;
pub use vfs::{ArchiveEntryFile, ArchiveFile};
pub use writer::{
    ArchiveWriter, SingleFileArchiveWriter, create_archive_writer, write_archive_entry,
};
pub use zip::{ZipArchive, ZipArchiveWriter, ZipFormatProvider, decode_entry_name};
