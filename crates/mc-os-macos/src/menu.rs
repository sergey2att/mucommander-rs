//! Интеграция macOS с меню приложения (`OSXIntegration`, `EAWTHandler`,
//! `CoreService` Java-оригинала).
//!
//! В Java `OSXIntegration` на macOS выставляет JVM-свойство
//! `apple.laf.useScreenMenuBar` по настройке `macosx.screen_menu_bar` и
//! регистрирует обработчики Apple Events `About`/`Preferences`/`Quit`/
//! `OpenFiles` (`EAWTHandler`), которые вызывают методы `CoreService`.
//! В headless-порте JVM-свойство и AWT-регистрация не нужны: доступны
//! чтение настройки строки меню ([`screen_menu_bar_enabled`]), трейт
//! [`CoreService`] и headless-обработчик [`MacApplicationHandler`], который
//! вызывает сервис ядра; GUI-слой фазы 11 подключает к нему нативные события
//! macOS (`docs/BACKLOG.md` #80).

use std::sync::Arc;

use mc_prefs::{MuPreference, Preferences, defaults};

use crate::probe::SystemProbe;

/// Имя JVM-свойства, включающего меню в верхней панели macOS
/// (`OSXIntegration`: `apple.laf.useScreenMenuBar`). В порте не используется,
/// сохранено для совместимости настройки/документации.
pub const SCREEN_MENU_BAR_PROPERTY: &str = "apple.laf.useScreenMenuBar";

/// Включена ли строка меню в верхней панели macOS
/// (`MuPreference.USE_SCREEN_MENU_BAR`, умолчание
/// `MuPreferences.DEFAULT_USE_SCREEN_MENU_BAR` = `true`).
#[must_use]
pub fn screen_menu_bar_enabled(preferences: &Preferences) -> bool {
    preferences.get_boolean_or(MuPreference::UseScreenMenuBar, defaults::USE_SCREEN_MENU_BAR)
}

/// Сервис ядра для обработчиков меню macOS (`CoreService`; в Java находился
/// через `CoreServiceTracker`/`ServiceLoader`).
pub trait CoreService: Send + Sync {
    /// Показать диалог «О программе» (`showAbout`).
    fn show_about(&self);

    /// Показать диалог настроек (`showPreferences`).
    fn show_preferences(&self);

    /// Запрос на завершение (`doQuit`): `true` — завершение разрешено
    /// (`EAWTHandler` вызывает `performQuit`), `false` — отменено.
    fn do_quit(&self) -> bool;

    /// Открыть файл, переданный системе (`openFile`), путь — аргумент
    /// события `OpenFiles`.
    fn open_file(&self, path: &str);
}

/// Headless-замена `EAWTHandler`: обработчики событий меню macOS, вызывающие
/// [`CoreService`].
pub struct MacApplicationHandler {
    core: Arc<dyn CoreService>,
}

impl MacApplicationHandler {
    /// Создаёт обработчик поверх сервиса ядра.
    #[must_use]
    pub fn new(core: Arc<dyn CoreService>) -> Self {
        Self { core }
    }

    /// Событие `About`.
    pub fn show_about(&self) {
        self.core.show_about();
    }

    /// Событие `Preferences`.
    pub fn show_preferences(&self) {
        self.core.show_preferences();
    }

    /// Событие `Quit`: возвращает `true`, если завершение разрешено
    /// (`performQuit`), и `false` при отмене (`cancelQuit`).
    #[must_use]
    pub fn quit_requested(&self) -> bool {
        self.core.do_quit()
    }

    /// Событие `OpenFiles`: как `EAWTHandler.openFiles`, открывает только
    /// первый файл (`getFiles().get(0)`); пустой список игнорируется
    /// (в Java был бы `IndexOutOfBoundsException`).
    pub fn open_files(&self, files: &[String]) {
        if let Some(first) = files.first() {
            self.core.open_file(first);
        }
    }
}

/// Headless-модель `OSXIntegration`: настройка строки меню и обработчик
/// событий меню.
pub struct MacIntegration {
    screen_menu_bar: bool,
    handler: MacApplicationHandler,
}

impl MacIntegration {
    /// Создаёт интеграцию на macOS (`Some`); на других ОС возвращает `None`
    /// (как `OsFamily.MAC_OS.isCurrent()` в `OSXIntegration`).
    #[must_use]
    pub fn new(
        preferences: &Preferences,
        core: Arc<dyn CoreService>,
        probe: &dyn SystemProbe,
    ) -> Option<Self> {
        if !probe.is_macos() {
            return None;
        }
        Some(Self {
            screen_menu_bar: screen_menu_bar_enabled(preferences),
            handler: MacApplicationHandler::new(core),
        })
    }

    /// Значение настройки `macosx.screen_menu_bar` (в Java уходило в
    /// JVM-свойство [`SCREEN_MENU_BAR_PROPERTY`]).
    #[must_use]
    pub const fn screen_menu_bar_enabled(&self) -> bool {
        self.screen_menu_bar
    }

    /// Обработчик событий меню.
    #[must_use]
    pub const fn handler(&self) -> &MacApplicationHandler {
        &self.handler
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use mc_prefs::{MuPreference, Preferences};
    use mc_runtime::Os;
    use mc_testkit::TempDir;

    use super::*;
    use crate::test_support::MockProbe;

    struct RecordingCore {
        log: Mutex<Vec<String>>,
        allow_quit: bool,
    }

    impl RecordingCore {
        fn new(allow_quit: bool) -> Self {
            Self { log: Mutex::new(Vec::new()), allow_quit }
        }

        fn take_log(&self) -> Vec<String> {
            std::mem::take(&mut *self.log.lock().expect("lock"))
        }
    }

    impl CoreService for RecordingCore {
        fn show_about(&self) {
            self.log.lock().expect("lock").push("about".to_owned());
        }

        fn show_preferences(&self) {
            self.log.lock().expect("lock").push("preferences".to_owned());
        }

        fn do_quit(&self) -> bool {
            self.log.lock().expect("lock").push("quit".to_owned());
            self.allow_quit
        }

        fn open_file(&self, path: &str) {
            self.log.lock().expect("lock").push(format!("open:{path}"));
        }
    }

    fn preferences(dir: &TempDir) -> Preferences {
        Preferences::with_os(dir.path().join("preferences.xml"), Os::MacOs).expect("prefs")
    }

    #[test]
    fn screen_menu_bar_enabled__preference_default_and_false__match_java() {
        let dir = TempDir::new("os-macos-menu").expect("temp dir");
        let prefs = preferences(&dir);
        assert!(screen_menu_bar_enabled(&prefs));
        prefs.set_boolean(MuPreference::UseScreenMenuBar, false);
        assert!(!screen_menu_bar_enabled(&prefs));
        prefs.set_boolean(MuPreference::UseScreenMenuBar, true);
        assert!(screen_menu_bar_enabled(&prefs));
        assert_eq!(SCREEN_MENU_BAR_PROPERTY, "apple.laf.useScreenMenuBar");
    }

    #[test]
    fn application_handler__about_preferences_quit__delegate_to_core() {
        let core = Arc::new(RecordingCore::new(true));
        let handler = MacApplicationHandler::new(core.clone());
        handler.show_about();
        handler.show_preferences();
        assert!(handler.quit_requested());
        assert_eq!(core.take_log(), vec!["about", "preferences", "quit"]);

        let deny = Arc::new(RecordingCore::new(false));
        let handler = MacApplicationHandler::new(deny.clone());
        assert!(!handler.quit_requested());
        assert_eq!(deny.take_log(), vec!["quit"]);
    }

    #[test]
    fn application_handler__open_files__opens_only_first_and_ignores_empty() {
        let core = Arc::new(RecordingCore::new(true));
        let handler = MacApplicationHandler::new(core.clone());
        handler.open_files(&["/tmp/first".to_owned(), "/tmp/second".to_owned()]);
        assert_eq!(core.take_log(), vec!["open:/tmp/first"]);
        handler.open_files(&[]);
        assert!(core.take_log().is_empty(), "empty file list must be ignored");
    }

    #[test]
    fn mac_integration__platform_and_preferences__init_like_osx_integration() {
        let dir = TempDir::new("os-macos-integration").expect("temp dir");
        let prefs = preferences(&dir);
        prefs.set_boolean(MuPreference::UseScreenMenuBar, false);
        let core = Arc::new(RecordingCore::new(true));

        let mac = MockProbe::default().macos(true);
        let integration = MacIntegration::new(&prefs, core.clone(), &mac).expect("mac integration");
        assert!(!integration.screen_menu_bar_enabled());
        integration.handler().open_files(&["/tmp/file".to_owned()]);
        assert_eq!(core.take_log(), vec!["open:/tmp/file"]);

        let other = MockProbe::default().macos(false);
        assert!(MacIntegration::new(&prefs, core, &other).is_none());
    }
}
