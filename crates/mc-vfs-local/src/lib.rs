//! Локальная файловая система порта muCommander — порт
//! `commons-file/protocol/local` (этап 4.5).
//!
//! Состав:
//!
//! - [`LocalFile`] — локальный файл (`LocalFile.java`): атрибуты, права
//!   (`0700` на Unix, `0200` read-only на Windows), потоки, листинг одним
//!   `readdir`, тома, домашний каталог;
//! - [`UncFile`] — Windows UNC-путь `\\host\share\...` (`UNCFile.java`);
//! - [`SpecialWindowsLocation`] — особые локации Windows с CLSID
//!   (`SpecialWindowsLocation.java`);
//! - [`LocalProtocolProvider`] — провайдер схемы `file`
//!   (`LocalProtocolProvider.java`);
//! - [`LocalMonitoredFile`] — мониторинг изменений каталога
//!   (`LocalMonitoredFile.java`): `inotify` на Linux, `kqueue` на macOS через
//!   `mc-sys-watch`, с откатом на сравнение даты модификации
//!   (`ModificationDateBasedMonitoredFile` уже в `mc-vfs`);
//! - [`copy`] — быстрые пути копирования локальных файлов (этап 4.6):
//!   `clonefile`/`FICLONE` (реф-линки), `fcopyfile`/`copy_file_range`/
//!   `CopyFileEx`, буферный fallback 64–256 `КиБ`.
//!
//! Общие отличия от Java-оригинала:
//!
//! - глобального `FileFactory` нет: [`LocalProtocolProvider`] регистрируется в
//!   явном [`mc_vfs::SchemeRegistry`] (`LocalProtocolProvider::register`);
//! - `instantiationParams` (`createdFile`) отсутствуют: дочерние файлы листинга
//!   создаются напрямую с готовым `PathBuf` (быстрый путь, один `readdir` без
//!   `stat`), а `parent()` у них вычисляется лениво из URL;
//! - пути хранятся как `PathBuf` (`OsString`) без потерь для не-UTF-8 имён; в
//!   URL-модель имя попадает через `to_string_lossy`;
//! - `isSystem()` локальных файлов на macOS использует `MacOsSystemFolder`
//!   (этап 4.8); на Windows `Kernel32` не портирован (после MVP) и метод
//!   возвращает `false`;
//! - фильтры `ls(FilenameFilter)`/`ls(FileFilter)` заменены `mc_filter::ls`
//!   (этап 4.7), который фильтрует после `children()` — ранняя фильтрация по
//!   имени не перенесена (бэклог #55);
//! - платформенные вызовы (`access(2)`, `statvfs`, `getpwuid_r`, `inotify`,
//!   `kqueue`) вынесены в `mc-sys-fs`/`mc-sys-watch`; сам крейт без `unsafe`.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod copy;
mod fs_ops;
mod local_file;
mod local_monitored_file;
mod permissions;
mod provider;
mod special_windows_location;
mod streams;
mod unc_file;

pub use local_file::{KNOWN_UNIX_FS, LocalFile, SCHEMA, SEPARATOR};
pub use local_monitored_file::LocalMonitoredFile;
pub use provider::LocalProtocolProvider;
pub use special_windows_location::SpecialWindowsLocation;
pub use unc_file::{SEPARATOR as UNC_SEPARATOR, UncFile};
