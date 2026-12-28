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
//! - [`path_canonizer`] — [`PathCanonizer`] и [`DefaultPathCanonizer`];
//! - [`credentials`] — [`Credentials`] и [`AuthenticationType`];
//! - [`url_codec`] — UTF-8 `URLEncoder`/`URLDecoder` для login/password;
//! - [`protocol`] — имена известных схем.
//!
//! Отличия от Java-оригинала:
//!
//! - нет глобального статического реестра обработчиков схем: встроенные
//!   обработчики создаёт [`SchemeRegistry::with_builtin_handlers`], а
//!   вызывающий код передаёт реестр явно в [`FileUrl::parse`];
//! - структура изменяемая и владеет своими строками (как Java-модель), но не
//!   хранит кэш `hashCode` — хеш вычисляется по требованию;
//! - `DefaultPathCanonizer` не зацикливается на самоссылочной `~`-замене.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod attributes;
pub mod credentials;
pub mod error;
pub mod file;
pub mod file_url;
pub mod path_canonizer;
pub mod permissions;
pub mod protocol;
pub mod scheme;
pub mod url_codec;

pub use attributes::{
    FileAttributes, MutableFileAttributes, SimpleFileAttributes, SyncedFileAttributes,
};
pub use credentials::{AuthenticationType, Credentials};
pub use error::{FileError, UrlError};
pub use file::{
    DEFAULT_SEPARATOR, DummyFile, File, FileHandle, FileOperation, IO_BUFFER_SIZE,
    calculate_checksum, extension_of, java_string_compare,
};
pub use file_url::{FileUrl, LOCALHOST};
pub use path_canonizer::{DefaultPathCanonizer, PathCanonizer};
pub use permissions::{
    DEFAULT_DIRECTORY_PERMISSIONS, DEFAULT_FILE_PERMISSIONS, EMPTY_FILE_PERMISSIONS,
    EMPTY_PERMISSION_BITS, EMPTY_PERMISSION_INT, FULL_PERMISSION_BITS, FULL_PERMISSION_INT,
    FilePermissions, GroupedPermissionBits, PermissionAccess, PermissionBits, PermissionType,
    SimpleFilePermissions, format_permissions,
};
pub use scheme::{
    DefaultSchemeHandler, DefaultSchemeParser, SchemeHandler, SchemeParser, SchemeRegistry,
};
