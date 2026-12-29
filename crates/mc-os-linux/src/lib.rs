//! Интеграция Linux/Unix с ОС порта muCommander — порт
//! `mucommander-os-linux` (этап 10.1, упрощённый путь MVP).
//!
//! Крейт переносит:
//!
//! - [`adapter`] — определение рабочего стола GNOME/KDE/Xfce
//!   (`Configured*`/`Guessed*` адаптеры `os-linux`) в порядке приоритета
//!   `DesktopManager`, регистрацию команд открытия/файлового менеджера/терминала
//!   и ассоциации `openEXE` в [`mc_command::CommandRegistry`], интервал
//!   multi-click (`gsettings` → `gconftool` → `kreadconfig` → 500 мс);
//! - [`trash`] — freedesktop-корзину (`GnomeTrash`/`XfceTrash` объединены в
//!   [`trash::FreedesktopTrash`]): `$XDG_DATA_HOME/Trash` (или legacy
//!   `~/Trash`) с `info`/`files`, `.trashinfo`, уникальные имена `_N`,
//!   очистку, подсчёт, открытие, проверку тома; реализует
//!   [`mc_os_api::Trash`] и [`mc_job::Trash`];
//! - [`desktop_entry`] — разбор `.desktop`-файлов (Desktop Entry
//!   Specification), поиск приложений в `$XDG_DATA_DIRS/*/applications`,
//!   выбор по MIME и подстановку полей `Exec` (`%f`/`%U`/`%i`/`%c`/`%%`);
//! - [`xdg`] — XDG base directories (`XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
//!   `XDG_DATA_DIRS`, `XDG_CONFIG_DIRS`) и `user-dirs.dirs` (рабочий стол и
//!   другие каталоги пользователя);
//! - [`config`] — `GSettings`/`GConfTool`/`KdeConfig`/`OSCommand` через
//!   внешние команды;
//! - [`probe`] — [`probe::SystemProbe`]/[`probe::OsProbe`] для тестируемого
//!   доступа к окружению и командам.
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md` #79):
//!
//! - нет глобального статического состояния `TRASH_FOLDER`/`CommandManager`:
//!   корзина и реестр команд создаются явно, окружение читается через
//!   [`probe::SystemProbe`];
//! - проверка «угаданных» команд идёт поиском в `PATH` (без запуска процесса,
//!   в Java `ProcessRunner.execute(command)` запускал команду без аргументов);
//! - `AquaDarkMode`/Swing-интеграция и KDE-корзина (`ktrash`) не портированы;
//! - `.desktop` и XDG `user-dirs.dirs` — добавлены в порт (в Java-оригинале
//!   их нет), в упрощённом объёме: один файл/URL для `%F`/`%U`, без
//!   локализованных ключей и `TryExec`;
//! - `DesktopManager`/операции `core/desktop/*` остаются на фазу 11 (GUI):
//!   адаптер регистрирует команды в реестре и предоставляет корзину.

#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod adapter;
pub mod config;
pub mod desktop_entry;
pub mod probe;
pub mod trash;
pub mod xdg;

#[cfg(test)]
mod fixture_tests;
#[cfg(test)]
mod test_support;

pub use adapter::{LinuxDesktopAdapter, LinuxDesktopKind, PRIORITY_ORDER, adapter_is_available};
pub use config::{
    GCONFTOOL_DOUBLE_CLICK_KEY, GSETTINGS_DOUBLE_CLICK_KEY, GSETTINGS_MOUSE_PATH,
    KDE_DOUBLE_CLICK_KEY, gconftool_get_int, gconftool_multi_click_interval, gsettings_get_int,
    gsettings_multi_click_interval, kde_config_value, kde_multi_click_interval,
};
pub use desktop_entry::{
    DesktopApplication, DesktopEntry, applications_for_mime, discover_applications,
    parse_desktop_entry, read_desktop_entry,
};
pub use probe::{OsProbe, SystemProbe};
pub use trash::{
    FreedesktopTrash, FreedesktopTrashProvider, is_trash_folder, open_command_for_kind,
    resolve_trash_folder, trash_info_content,
};
pub use xdg::{UserDirs, config_dirs, config_home, data_dirs, data_home, data_home_or, home_dir};
