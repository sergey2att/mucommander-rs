//! Интеграция macOS с ОС порта muCommander — порт `mucommander-os-macos` и
//! `mucommander-os-macos-java8` (этап 10.2, упрощённый путь MVP).
//!
//! Крейт переносит:
//!
//! - [`adapter`] — [`adapter::OSXDesktopAdapter`] (`OSXDesktopAdapter`):
//!   регистрацию команд `open`/`openURL`/`openFM`/`openCmd` (`open $f`,
//!   `AppleScript` `open location` для URL, `open -R $f` для Finder,
//!   `open -a Terminal $f`), оболочку пользователя через `dscl`, распознавание
//!   `.app`-каталогов, Open With через `duti`/`mdfind` (UTI → bundle id →
//!   приложение, кэши с вытеснением) и `post_copy` (теги/комментарий Finder);
//! - [`applescript`] — запуск `AppleScript` через `osascript -s o`
//!   (`AppleScript.execute`), кодировка UTF-8;
//! - [`file_utils`] — расширенные атрибуты (`XAttrUtils`) и комментарий
//!   Finder/Spotlight (`OSXFileUtils`) с минимальным парсером бинарного
//!   plist (`bplist00`);
//! - [`trash`] — корзину Finder (`OSXTrash`/`OSXTrashProvider`): нативное
//!   перемещение через `NSFileManager` (`mc-sys-macos`) с фолбэком на
//!   `AppleScript`, счётчик/очистка/открытие через `AppleScript`, `isTrashFile`;
//! - [`appearance`] — тему ОС: имена оформления `AppKit`
//!   (`NSAppearanceNameAqua`/`NSAppearanceNameDarkAqua`), определение
//!   системной темы (`defaults read -g AppleInterfaceStyle`) и эффективной
//!   тёмной темы по [`mc_prefs::AppearanceMode`];
//! - [`menu`] — интеграцию меню (`OSXIntegration`/`EAWTHandler`/`CoreService`):
//!   настройку `macosx.screen_menu_bar` и headless-обработчик событий
//!   About/Preferences/Quit/OpenFiles;
//! - [`probe`] — [`probe::SystemProbe`]/[`probe::OsProbe`] для тестируемого
//!   доступа к окружению, командам, `AppleScript`, корзине и xattr.
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md` #80):
//!
//! - нет Swing/AWT/JNA-частей (`ActionShortcuts`, `FullScreenUtilities`,
//!   `GrowlNotifier`, Dock badge/progress/attention, `FileManager`
//!   type/creator, `FileIcons`, `AquaDarkMode`-обходы и нативное применение
//!   `NSApplication.appearance`) — GUI-фаза 11;
//! - асинхронная очередь `QueuedTrash` заменена синхронным перемещением;
//! - ветка `AppleScript` 1.10 (`MacRoman`, macOS 10.4) не портирована —
//!   кодировка всегда UTF-8; строки в `AppleScript` экранируются;
//! - `runCommand` без таймаута 1000 мс; ctrl+click не учитывается
//!   headless-контрактом кнопок мыши;
//! - `getUtiForExtension`/`post_copy`/`spotlight_comment`/
//!   `get_apps_for_open_with` доступны как методы адаптера, а не в
//!   [`mc_os_api::DesktopAdapter`] (расширение контракта — фаза 11).

#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod adapter;
pub mod appearance;
pub mod applescript;
pub mod file_utils;
pub mod menu;
pub mod probe;
pub mod trash;

#[cfg(test)]
mod fixture_tests;
#[cfg(test)]
mod test_support;

pub use adapter::{
    CMD_OPENER_COMMAND, DEFAULT_MACOS_SHELL, DEFAULT_SHELL_INTERACTIVE, FINDER_COMMAND,
    FINDER_NAME, OPENER_COMMAND, OPENER_LOCATION_COMMAND, OSXDesktopAdapter,
};
pub use appearance::{
    AQUA, DARK_AQUA, MIN_APPEARANCE_VERSION, appearance_name, effective_dark,
    is_appearance_supported, resolve_dark, system_is_dark,
};
pub use applescript::{UTF8, escape_string, execute, script_encoding};
pub use file_utils::{
    COMMENT_PROPERTY_NAME, SET_COMMENT_APPLESCRIPT, TAGS_PROPERTY_NAME, parse_binary_plist_string,
    read_xattr, set_comment_script, set_file_comment, spotlight_comment, write_xattr,
};
pub use menu::{
    CoreService, MacApplicationHandler, MacIntegration, SCREEN_MENU_BAR_PROPERTY,
    screen_menu_bar_enabled,
};
pub use probe::{CommandOutput, OsProbe, ScriptResult, SystemProbe};
pub use trash::{
    COUNT_TRASH_ITEMS_APPLESCRIPT, EMPTY_TRASH_APPLESCRIPT, OSXTrash, OSXTrashProvider,
    REVEAL_TRASH_APPLESCRIPT, move_to_trash_applescript,
};
