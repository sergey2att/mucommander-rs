//! Утилиты VFS (пакет `com.mucommander.commons.file.util` Java-оригинала).
//!
//! - [`path_utils`] — [`path_utils::remove_leading_separator`] и другие
//!   операции над путями, [`DestinationType`] и [`ResolvedDestination`]
//!   (`PathUtils.ResolvedDestination`);
//! - [`path_tokenizer`] — [`PathTokenizer`] (разбиение пути на имена файлов и
//!   разделители в прямом и обратном порядке);
//! - [`file_comparator`] — [`FileComparator`] и критерии сортировки файлов;
//! - [`file_set`] — [`FileSet`] (набор файлов с базовым каталогом);
//! - [`windows_filename`] — [`windows_filename::sanitize_windows_filename`]
//!   (`WindowsFilenameSanitizer`).
//!
//! Не портированы (см. `docs/STAGES.md`, этап 4.8):
//!
//! - `FileMonitor`/`FileChangeListener`/`FileMonitorConstants` — опрос
//!   атрибутов с рассылкой слушателям; в оригинале нет потребителей вне
//!   самого класса, а слежение за изменениями в порте делает
//!   [`crate::monitor`] (платформенный `mc-sys-watch`/сравнение даты);
//! - `Chmod` — внешний процесс `chmod`; заменён
//!   [`File::change_permissions`](crate::file::File::change_permissions);
//! - `C`/`CLibrary` — JNA-обёртка `statvfs`; заменена `mc-sys-fs::disk_space`;
//! - `Kernel32`/`Shell32`/`W32API` — Windows JNA-привязки, отложены вместе с
//!   Windows-поддержкой (бэклог AGENTS.md);
//! - `FilePool` — уже отмечен в бэклоге этапа 4.4 (WeakReference-пул не нужен,
//!   `FileHandle` дёшево клонируется);
//! - `ResourceLoader` — загрузка ресурсов из classpath JVM; в Rust ресурсы
//!   встраиваются (`include_str!`/`include_bytes!`, см.
//!   [`crate::mime_types`]) или читаются из файлов;
//! - `compat` (`CompatURLConnection`/`CompatURLStreamHandler`) — адаптер
//!   `java.net.URL`/`URLConnection`; в Rust аналог не нужен (`FileUrl` +
//!   `std::io`);
//! - `icon` (`FileIconProvider`/`IconCache`/…) — зависит от Swing `Icon` и
//!   `Dimension`; GUI на `egui` (фаза 11) получит собственный загрузчик и кэш
//!   иконок.

pub mod file_comparator;
pub mod file_set;
pub mod path_tokenizer;
pub mod path_utils;
pub mod windows_filename;

pub use file_comparator::{Criterion, FileComparator, Mode};
pub use file_set::FileSet;
pub use path_tokenizer::PathTokenizer;
pub use path_utils::{
    DestinationType, ResolvedDestination, resolve_destination, resolve_destination_with_parent,
};
pub use windows_filename::sanitize_windows_filename;

#[cfg(test)]
mod fixture_tests;
