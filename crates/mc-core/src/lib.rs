//! Ядро смены каталога порта muCommander — порт `com.mucommander.core/*`
//! (этап 8.6, без `core/desktop/*` и `SearchUpdaterThread`).
//!
//! Крейт переносит:
//!
//! - [`location`] — [`LocationManager`], [`LocationEvent`],
//!   [`LocationListener`] и головной трейт [`LocationHost`] (замена Swing
//!   `FolderPanel`/`MainFrame`/`FileTable`; в Java `LocationManager` живёт в
//!   `com.mucommander.ui.event`);
//! - [`global_history`] — [`GlobalLocationHistory`]: глобальная история
//!   локаций (порядок вставки, ёмкость 100);
//! - [`local_history`] — [`LocalLocationHistory`]: история вкладки/панели с
//!   `go_back`/`go_forward` и `last_recallable_folder`;
//! - [`nullable_file`] — [`NullableFile`]: `AbstractFile` для
//!   несуществующих локаций (вместе с квирками оригинала);
//! - [`change_folder`] — [`ChangeFolderThread`] и [`ChangeFolderTask`]:
//!   машина состояний `tryKill` и единая очистка;
//! - [`browse_location`] — [`BrowseLocationThread`]: алгоритм смены каталога
//!   (аутентификация, browsable-файлы, канонические пути, workable-каталог);
//! - [`location_changer`] — [`LocationChanger`] и [`LocationOptions`]:
//!   запуск/остановка смены каталога, обновление, `last_folder_change_time`,
//!   `get_workable_folder`;
//! - [`folder_change_monitor`] — [`FolderChangeMonitor`] и
//!   [`FolderChangeMonitors`]: периодическая проверка изменений каталога с
//!   детерминированным [`FolderChangeMonitors::tick`] вместо Swing-таймера;
//! - [`dialog`] — [`LocationDialogs`], [`LocationAuth`],
//!   [`BrowseLocationAction`], [`CredentialsMapping`]: головные замены
//!   диалогов и `CredentialsManager`/`AuthDialog` (полный `mc-auth` — этап
//!   8.7);
//! - [`logging`] — [`LogLevel`], [`get_log_level`], [`set_log_level`]:
//!   `core/utils/MuLogging` без Logback и Swing-консоли;
//! - [`module`] — [`load_translation`] и [`OrderedServiceRegistry`] для
//!   [`FileViewersLoader`]/[`FileEditorsLoader`]: `core/module` без
//!   динамических плагинов.
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md` #77–#78):
//!
//! - нет Swing/EDT, статических синглтонов (`GlobalLocationHistory.Instance`,
//!   `FolderChangeMonitor`-поток, `JobsManager.getInstance`) и глобального
//!   состояния: зависимости передаются явно ([`LocationOptions`]), слушатели
//!   хранятся слабо, реестр мониторов и часы инъецируются;
//! - `core/desktop/*` (`DesktopManager` и команды рабочего стола) и
//!   `SearchUpdaterThread` (`find://`, `mc-search`) не портированы: первый —
//!   интеграция с ОС/Swing (фаза 10/11), второй — этап 8.8;
//! - интерактивный пароль архива (`ArchivePasswordDialog`),
//!   `ConfigurableFolderFilter`, дерево каталогов и курсор «занято» не
//!   портированы (headless-ядро).
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod browse_location;
pub mod change_folder;
pub mod dialog;
pub mod folder_change_monitor;
pub mod global_history;
pub mod local_history;
pub mod location;
pub mod location_changer;
pub mod logging;
pub mod module;
pub mod nullable_file;

#[cfg(test)]
mod fixture_tests;
#[cfg(test)]
pub(crate) mod test_support;

pub use browse_location::BrowseLocationThread;
pub use change_folder::{ChangeFolderTask, ChangeFolderThread};
pub use dialog::{
    AuthAnswer, BrowseLocationAction, CredentialsMapping, LocationAuth, LocationDialogs, NoopAuth,
    NoopDialogs,
};
pub use folder_change_monitor::{FolderChangeMonitor, FolderChangeMonitors, TICK, WAIT_MULTIPLIER};
pub use global_history::{GlobalLocationHistory, MAX_CAPACITY};
pub use local_history::{HISTORY_CAPACITY, LocalLocationHistory};
pub use location::{LocationEvent, LocationHost, LocationListener, LocationManager};
pub use location_changer::{LocationChanger, LocationOptions};
pub use logging::{LogLevel, LogLevelError, get_log_level, set_log_level};
pub use module::{
    FileEditorsLoader, FileViewersLoader, OrderedService, OrderedServiceRegistry, load_translation,
};
pub use nullable_file::NullableFile;
