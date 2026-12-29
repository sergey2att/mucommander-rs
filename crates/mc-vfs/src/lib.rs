//! VFS-ядро порта muCommander: URL-модель, канонизация путей и схемы.
//!
//! Модули повторяют назначение классов `commons-file` Java-оригинала:
//!
//! - [`file_url`] — [`FileUrl`] (`FileURL`) и разбор локаций;
//! - [`file`] — трейт [`File`] (`AbstractFile`), [`FileHandle`] и базовые
//!   операции над файлом;
//! - [`permissions`] — [`PermissionBits`]/[`FilePermissions`] и модель
//!   POSIX-прав с маской;
//! - [`attributes`] — [`FileAttributes`]/[`MutableFileAttributes`],
//!   [`SimpleFileAttributes`] и [`SyncedFileAttributes`];
//! - [`scheme`] — [`SchemeParser`], [`SchemeHandler`], их реализации по
//!   умолчанию и явный [`SchemeRegistry`];
//! - [`factory`] — [`ProtocolProvider`], роль `FileFactory` в
//!   [`SchemeRegistry`] (`FileFactory` — псевдоним), аутентификация файлов и
//!   [`ArchiveResolver`] для оборачивания архивных путей;
//! - [`proxy`] — [`ProxyFile`] и [`CachedFile`];
//! - [`monitor`] — [`MonitoredFile`] и [`ModificationDateMonitor`]
//!   (слежение за изменениями файла);
//! - [`path_canonizer`] — [`PathCanonizer`] и [`DefaultPathCanonizer`];
//! - [`credentials`] — [`Credentials`], [`AuthenticationType`] и
//!   [`CredentialStore`];
//! - [`error`] — [`FileError`], [`AuthException`] и [`UrlError`];
//! - [`url_codec`] — UTF-8 `URLEncoder`/`URLDecoder` для login/password;
//! - [`protocol`] — имена известных схем;
//! - [`util`] — утилиты пакета `commons-file/util`: `PathUtils`
//!   ([`util::path_utils`]), [`PathTokenizer`], [`FileComparator`],
//!   [`FileSet`], `WindowsFilenameSanitizer` ([`sanitize_windows_filename`]);
//! - [`mime_types`] — [`mime_type`] (`MimeTypes` по встроенной таблице
//!   `mime.types`);
//! - [`mac_os_system_folder`] — [`MacOsSystemFolder`] и
//!   [`mac_os_system_folder::is_system_path`] для `LocalFile::isSystem`;
//! - [`ops`] — копирование/перемещение файлов с прогрессом, лимитом
//!   скорости, проверкой целостности и сохранением метаданных.
//!
//! Отличия от Java-оригинала:
//!
//! - нет глобального статического реестра обработчиков схем и провайдеров
//!   протоколов: встроенные обработчики создаёт
//!   [`SchemeRegistry::with_builtin_handlers`], провайдеры регистрируются
//!   вызывающим кодом (в приложении — `mc-app`), а реестр передаётся явно в
//!   [`FileUrl::parse`] и методы [`SchemeRegistry::get_file`];
//! - структура изменяемая и владеет своими строками (как Java-модель), но не
//!   хранит кэш `hashCode` — хеш вычисляется по требованию;
//! - `DefaultPathCanonizer` не зацикливается на самоссылочной `~`-замене.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod attributes;
pub mod credentials;
pub mod error;
pub mod factory;
pub mod file;
pub mod file_url;
pub mod mac_os_system_folder;
pub mod mime_types;
pub mod monitor;
pub mod ops;
pub mod path_canonizer;
pub mod permissions;
pub mod protocol;
pub mod proxy;
pub mod scheme;
pub mod stat;
pub mod url_codec;
pub mod util;

#[cfg(test)]
pub(crate) mod test_support;

pub use attributes::{
    FileAttributes, MutableFileAttributes, SimpleFileAttributes, SyncedFileAttributes,
};
pub use credentials::{AuthenticationType, CredentialStore, Credentials};
pub use error::{AuthException, FileError, UrlError};
pub use factory::{ArchiveResolver, FileFactory, ProtocolProvider};
pub use file::{
    DEFAULT_SEPARATOR, DummyFile, File, FileHandle, FileOperation, IO_BUFFER_SIZE,
    calculate_checksum, extension_of, java_string_compare,
};
pub use file_url::{FileUrl, LOCALHOST};
pub use mac_os_system_folder::MacOsSystemFolder;
pub use mime_types::mime_type;
pub use monitor::{FileMonitor, ModificationDateMonitor, MonitoredFile};
pub use ops::{
    CopyMethod, CopyMonitor, CopyOptions, CopyStats, CopyStrategy, NoopMonitor, copy_file,
    move_file,
};
pub use path_canonizer::{DefaultPathCanonizer, PathCanonizer};
pub use permissions::{
    DEFAULT_DIRECTORY_PERMISSIONS, DEFAULT_FILE_PERMISSIONS, EMPTY_FILE_PERMISSIONS,
    EMPTY_PERMISSION_BITS, EMPTY_PERMISSION_INT, FULL_PERMISSION_BITS, FULL_PERMISSION_INT,
    FilePermissions, GroupedPermissionBits, PermissionAccess, PermissionBits, PermissionType,
    SimpleFilePermissions, format_permissions,
};
pub use proxy::{CachedFile, ProxyFile};
pub use scheme::{
    DefaultSchemeHandler, DefaultSchemeParser, SchemeHandler, SchemeParser, SchemeRegistry,
};
pub use stat::FileStat;
pub use util::file_comparator::{Criterion, FileComparator, FileSortKey, Mode};
pub use util::file_set::FileSet;
pub use util::path_tokenizer::PathTokenizer;
pub use util::path_utils::{
    DestinationType, ResolvedDestination, resolve_destination, resolve_destination_with_parent,
};
pub use util::windows_filename::sanitize_windows_filename;
