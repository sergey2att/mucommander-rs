//! GUI-приложение muCommander на `egui`/`eframe`.
//!
//! Этап 11.1: каркас приложения — главное окно, две панели, перетаскиваемый
//! сплиттер, статус-бар, вкладки у каждой панели и переключение темы
//! (Material 3 / macOS-подобная, светлая/тёмная). Этап 11.2: файловая таблица
//! (колонки, сортировка, рендер, виртуализация), реальный листинг через VFS и
//! `FileUrl` в модели вкладок. Этап 11.3: иконки файлов из набора `images/file`
//! (`icons.rs`), шрифт и размеры таблицы (реальные метрики текста, высота
//! строки, масштаб иконок `file_table.icon_scale`). Этап 11.4: адресная
//! строка панели с историей переходов вкладки и кнопками навигации
//! (`location_bar.rs`). Этап 11.5: быстрый поиск по таблице (`quick_search.rs`)
//! и автодополнение путей в адресной строке (`autocomplete.rs`). Этап 11.6:
//! реестр действий UI и команд (`actions.rs`) и контекстное меню файловой
//! таблицы (`context_menu.rs`). Этап 11.7: горячие клавиши действий
//! (`keymap.rs`: умолчания `ActionShortcuts`, переназначения с разрешением
//! конфликтов, `action_keymap.xml`) и главное меню окна (`menu_bar.rs`).
//! Этап 11.8: кнопки (`buttons.rs`), верхняя панель инструментов
//! (`toolbar.rs`) и нижняя панель команд (`command_bar.rs`).
//! Этап 11.9: темы (`theme/`: `ThemeData`, XML-чтение/запись, `ThemeManager`,
//! `ThemeCache`), встроенный шрифт Inter, иконки вкладок и меню тем.
//! Этап 11.10: drag-and-drop между панелями и извне (`dnd.rs`).
//! Этап 11.11: быстрый список папок (`quicklist.rs`): родительские каталоги,
//! недавние локации и файлы, корни, закладки (до 11.17 пусто) и вкладки с
//! быстрым поиском по списку.
//! Этап 11.12: диалоги файловых операций (`dialogs/`): копирование,
//! перемещение, локальное копирование, удаление, коллизии имён и
//! переименование.
//! Этап 11.13: диалог свойств файла (`dialogs/properties.rs`): содержимое,
//! расположение, размер, права, владелец, группа и дата.
#![forbid(unsafe_code)]
#![cfg_attr(test, allow(non_snake_case))]

pub mod actions;
pub mod app;
pub mod autocomplete;
pub mod buttons;
pub mod command_bar;
pub mod context_menu;
pub mod dialogs;
pub mod dnd;
pub mod file_table;
pub mod icons;
pub mod keymap;
pub mod location_bar;
pub mod menu_bar;
pub mod quick_search;
pub mod quicklist;
pub mod splitter;
pub mod table_view;
pub mod tabs;
pub mod theme;
pub mod toolbar;
pub mod vfs;

pub use app::App;

/// Имя приложения (заголовок окна и `eframe`).
pub const APP_NAME: &str = "muCommander";

/// Локация панелей по умолчанию, если рабочий каталог недоступен.
const ROOT_LOCATION: &str = "/";

/// Начальная локация панелей: текущий рабочий каталог (или `/` при ошибке).
pub fn initial_location() -> String {
    location_or_root(std::env::current_dir())
}

/// Преобразовать результат `current_dir` в локацию панели.
fn location_or_root(dir: std::io::Result<std::path::PathBuf>) -> String {
    dir.map_or_else(|_| ROOT_LOCATION.to_owned(), |path| path.display().to_string())
}

/// Менеджер тем с каталогом настроек пользователя (`theme.type`/`theme.name`
/// читаются из `preferences.xml` на этапе 11.16; сейчас — умолчания).
#[must_use]
pub fn theme_manager_for_user() -> theme::ThemeManager {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let appdata = std::env::var_os("APPDATA").map(std::path::PathBuf::from);
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from);
    let folder = mc_prefs::paths::default_preferences_folder(
        mc_runtime::Os::current(),
        &home,
        appdata.as_deref(),
        xdg.as_deref(),
    );
    theme::ThemeManager::with_folder(&folder)
}

/// Параметры нативного окна для `eframe`.
pub fn native_options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([1000.0, 650.0])
            .with_min_inner_size([480.0, 320.0]),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn initial_location__current_dir__non_empty() {
        assert_ne!(initial_location(), "");
    }

    #[test]
    fn location_or_root__ok_path__displayed() {
        assert_eq!(location_or_root(Ok(PathBuf::from("/tmp/work"))), "/tmp/work");
    }

    #[test]
    fn location_or_root__error__root_fallback() {
        let err = std::io::Error::other("cwd удалён");
        assert_eq!(location_or_root(Err(err)), "/");
    }

    #[test]
    fn theme_manager_for_user__loads_native_by_default() {
        let manager = theme_manager_for_user();
        assert_eq!(manager.current_theme().name, "Native");
    }

    #[test]
    fn native_options__window__title_sizes_and_defaults() {
        let options = native_options();
        assert_eq!(options.viewport.title.as_deref(), Some(APP_NAME));
        assert_eq!(options.viewport.inner_size, Some(egui::vec2(1000.0, 650.0)));
        assert_eq!(options.viewport.min_inner_size, Some(egui::vec2(480.0, 320.0)));
    }
}
