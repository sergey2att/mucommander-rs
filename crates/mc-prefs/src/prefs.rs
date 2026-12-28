//! Пользовательские настройки [`Preferences`] (порт `MuPreferences`).
//!
//! [`Preferences`] хранит дерево [`Configuration`] и путь к `preferences.xml`.
//! [`Preferences::read`] читает файл (через [`crate::backup::open_reader`]) и
//! переносит старые плоские ключи в секции, как `MuPreferences.read`.
//! [`Preferences::write`] оставляет только настройки из [`MuPreference`],
//! удаляет `macosx.screen_menu_bar` не на macOS и пишет XML с корнем
//! [`ROOT_ELEMENT`] через [`crate::backup::BackupWriter`].

use std::fs;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, MutexGuard, PoisonError};

use mc_conf::{ConfError, Configuration, ConfigurationEvent, ValueList};
use mc_runtime::Os;

use crate::backup::{self, BackupWriter};
use crate::error::{PrefsError, validate_file};
use crate::preference::MuPreference;

/// Корневой элемент XML-файла настроек (`MuPreferences.ROOT_ELEMENT`).
pub const ROOT_ELEMENT: &str = "preferences";

/// Старые плоские ключи `preferences.xml` и их новые настройки
/// (порядок вызовов `renameVariable` из `MuPreferences.read`).
const LEGACY_RENAMES: [(&str, MuPreference); 5] = [
    ("show_hidden_files", MuPreference::ShowHiddenFiles),
    ("auto_size_columns", MuPreference::AutoSizeColumns),
    ("show_toolbar", MuPreference::ToolbarVisible),
    ("show_status_bar", MuPreference::StatusBarVisible),
    ("show_command_bar", MuPreference::CommandBarVisible),
];

struct State {
    config: Configuration,
    file: PathBuf,
}

/// Пользовательские настройки muCommander (порт `MuPreferences`).
///
/// Все методы потокобезопасны (`Send + Sync`): дерево и путь защищены
/// `Mutex`. События изменений доступны через [`Preferences::subscribe`];
/// как и в Java-оригинале, [`Preferences::write`] заменяет дерево
/// конфигурации на отфильтрованное, поэтому подписки, оформленные до записи,
/// отключаются.
pub struct Preferences {
    state: Mutex<State>,
    os: Os,
}

impl Preferences {
    /// Создаёт настройки для файла `file` на текущей ОС.
    ///
    /// # Errors
    ///
    /// [`PrefsError::NotAFile`], если `file` — существующий каталог.
    pub fn new(file: impl Into<PathBuf>) -> Result<Self, PrefsError> {
        Self::with_os(file, Os::current())
    }

    /// Создаёт настройки для файла `file` с явно заданной ОС.
    ///
    /// ОС влияет только на [`Preferences::write`] (удаление
    /// `macosx.screen_menu_bar` не на macOS) и нужна для тестов/встраивания.
    ///
    /// # Errors
    ///
    /// [`PrefsError::NotAFile`], если `file` — существующий каталог.
    pub fn with_os(file: impl Into<PathBuf>, os: Os) -> Result<Self, PrefsError> {
        let file = file.into();
        validate_file(&file)?;
        Ok(Self { state: Mutex::new(State { config: Configuration::new(), file }), os })
    }

    /// Возвращает путь к файлу настроек.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        lock(&self.state).file.clone()
    }

    /// Меняет путь к файлу настроек (порт `setConfigurationFile`).
    ///
    /// # Errors
    ///
    /// [`PrefsError::NotAFile`], если `file` — существующий каталог.
    pub fn set_file(&self, file: impl Into<PathBuf>) -> Result<(), PrefsError> {
        let file = file.into();
        validate_file(&file)?;
        lock(&self.state).file = file;
        Ok(())
    }

    /// Возвращает `true`, если файл настроек существует (порт `isFileExists`).
    #[must_use]
    pub fn exists(&self) -> bool {
        lock(&self.state).file.exists()
    }

    /// Читает `preferences.xml` и переносит старые плоские ключи.
    ///
    /// Чтение идёт через [`backup::open_reader`]: при наличии более крупной
    /// резервной копии `<file>~` читается она. Значения накладываются на
    /// текущее дерево (как `Configuration.read`). После чтения выполняются
    /// переименования `show_hidden_files → file_table.show_hidden_files`,
    /// `auto_size_columns → file_table.auto_size_columns`,
    /// `show_toolbar → toolbar.visible`,
    /// `show_status_bar → status_bar.visible`,
    /// `show_command_bar → command_bar.visible` (старое значение
    /// перезаписывает новое, как в Java `renameVariable`).
    ///
    /// # Errors
    ///
    /// [`PrefsError::NotAFile`], [`PrefsError::Io`] при открытии файла или
    /// [`PrefsError::Config`] при разборе XML.
    pub fn read(&self) -> Result<(), PrefsError> {
        let state = lock(&self.state);
        validate_file(&state.file)?;
        let input = backup::open_reader(&state.file)?;
        state.config.read(&mut BufReader::new(input))?;
        migrate_legacy_keys(&state.config);
        drop(state);
        Ok(())
    }

    /// Отфильтровывает дерево до настроек из [`MuPreference`], удаляет
    /// `macosx.screen_menu_bar` не на macOS и записывает XML (порт `write`).
    ///
    /// В дереве остаются только известные настройки: неиспользуемые и
    /// неизвестные переменные отбрасываются (как в Java `MuPreferences.write`).
    /// Запись идёт в `<file>~`, затем переносится поверх `file`; при ошибке
    /// сериализации целевой файл не меняется, а частичный `~` удаляется.
    ///
    /// # Errors
    ///
    /// [`PrefsError::NotAFile`], [`PrefsError::Config`] при сериализации,
    /// [`PrefsError::Io`] при работе с файлами.
    pub fn write(&self) -> Result<(), PrefsError> {
        let mut state = lock(&self.state);
        validate_file(&state.file)?;
        let filtered = filter_for_write(&state.config, self.os);
        let previous = std::mem::replace(&mut state.config, filtered);
        drop(previous);
        let mut writer = BackupWriter::create(&state.file)?;
        if let Err(error) = state.config.write_xml(&mut writer, ROOT_ELEMENT) {
            // Закрываем резервный файл и убираем частичную запись, чтобы она не
            // была выбрана при следующем чтении; целевой файл не тронут.
            drop(writer);
            let _ = fs::remove_file(backup::backup_path(&state.file));
            drop(state);
            return Err(PrefsError::Config(error));
        }
        writer.finish()?;
        drop(state);
        Ok(())
    }

    /// Подписывается на события изменений текущего дерева настроек.
    #[must_use]
    pub fn subscribe(&self) -> Receiver<ConfigurationEvent> {
        lock(&self.state).config.subscribe()
    }

    // - Типизированный доступ по настройке -------------------------------------

    /// Устанавливает строковое значение настройки.
    pub fn set_string(&self, preference: MuPreference, value: &str) -> bool {
        lock(&self.state).config.set_variable(preference.label(), value)
    }

    /// Устанавливает целочисленное значение настройки.
    pub fn set_integer(&self, preference: MuPreference, value: i32) -> bool {
        lock(&self.state).config.set_integer_variable(preference.label(), value)
    }

    /// Устанавливает 64-битное целое значение настройки.
    pub fn set_long(&self, preference: MuPreference, value: i64) -> bool {
        lock(&self.state).config.set_long_variable(preference.label(), value)
    }

    /// Устанавливает значение настройки как `f32`.
    pub fn set_float(&self, preference: MuPreference, value: f32) -> bool {
        lock(&self.state).config.set_float_variable(preference.label(), value)
    }

    /// Устанавливает значение настройки как `f64`.
    pub fn set_double(&self, preference: MuPreference, value: f64) -> bool {
        lock(&self.state).config.set_double_variable(preference.label(), value)
    }

    /// Устанавливает булево значение настройки.
    pub fn set_boolean(&self, preference: MuPreference, value: bool) -> bool {
        lock(&self.state).config.set_boolean_variable(preference.label(), value)
    }

    /// Устанавливает список значений настройки через `separator`.
    pub fn set_list(&self, preference: MuPreference, values: &[String], separator: &str) -> bool {
        lock(&self.state).config.set_list_variable(preference.label(), values, separator)
    }

    /// Возвращает строковое значение настройки или `None`
    /// (порт `getVariable(preference)`).
    #[must_use]
    pub fn get_string(&self, preference: MuPreference) -> Option<String> {
        lock(&self.state).config.get_variable(preference.label())
    }

    /// Возвращает строковое значение или записывает и возвращает `default`
    /// (порт `getVariable(preference, String)`).
    #[must_use]
    pub fn get_string_or(&self, preference: MuPreference, default: &str) -> String {
        lock(&self.state).config.get_or_set_variable(preference.label(), default)
    }

    /// Возвращает `i32`-значение или записывает `default`
    /// (порт `getVariable(preference, int)`).
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidInteger`], если сохранённое значение не число.
    pub fn get_integer_or(&self, preference: MuPreference, default: i32) -> Result<i32, ConfError> {
        lock(&self.state).config.get_or_set_integer_variable(preference.label(), default)
    }

    /// Возвращает `i64`-значение или записывает `default`
    /// (порт `getVariable(preference, long)`).
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidInteger`], если сохранённое значение не число.
    pub fn get_long_or(&self, preference: MuPreference, default: i64) -> Result<i64, ConfError> {
        lock(&self.state).config.get_or_set_long_variable(preference.label(), default)
    }

    /// Возвращает `f32`-значение или записывает `default`
    /// (порт `getVariable(preference, float)`).
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidFloat`], если сохранённое значение не число.
    pub fn get_float_or(&self, preference: MuPreference, default: f32) -> Result<f32, ConfError> {
        lock(&self.state).config.get_or_set_float_variable(preference.label(), default)
    }

    /// Возвращает `f64`-значение или записывает `default`
    /// (порт `getVariable(preference, double)`).
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidFloat`], если сохранённое значение не число.
    pub fn get_double_or(&self, preference: MuPreference, default: f64) -> Result<f64, ConfError> {
        lock(&self.state).config.get_or_set_double_variable(preference.label(), default)
    }

    /// Возвращает булево значение или записывает `default`
    /// (порт `getVariable(preference, boolean)`).
    #[must_use]
    pub fn get_boolean_or(&self, preference: MuPreference, default: bool) -> bool {
        lock(&self.state).config.get_or_set_boolean_variable(preference.label(), default)
    }

    /// Возвращает список значений или `None`
    /// (порт `getListVariable(preference, separator)`).
    #[must_use]
    pub fn get_list(&self, preference: MuPreference, separator: &str) -> Option<ValueList> {
        lock(&self.state).config.get_list_variable(preference.label(), separator)
    }

    /// Возвращает список значений или записывает `default`, склеенный через
    /// `separator` (порт `getVariable(preference, List, separator)`).
    #[must_use]
    pub fn get_list_or(
        &self,
        preference: MuPreference,
        default: &[String],
        separator: &str,
    ) -> ValueList {
        lock(&self.state).config.get_or_set_list_variable(preference.label(), default, separator)
    }

    // - Доступ по сырому имени --------------------------------------------------

    /// Возвращает значение переменной по полному имени (порт
    /// `getVariable(String)`).
    #[must_use]
    pub fn get_variable(&self, name: &str) -> Option<String> {
        lock(&self.state).config.get_variable(name)
    }

    /// Возвращает булево значение переменной по имени; `true` только для
    /// `"true"` (порт `getBooleanVariable(String)`).
    #[must_use]
    pub fn get_boolean_variable(&self, name: &str) -> bool {
        lock(&self.state).config.get_boolean_variable(name)
    }

    /// Возвращает `true`, если настройка задана (порт `isVariableSet`).
    #[must_use]
    pub fn is_set(&self, preference: MuPreference) -> bool {
        lock(&self.state).config.is_variable_set(preference.label())
    }

    /// Удаляет переменную по полному имени и возвращает её прежнее значение
    /// (порт `removeVariable(String)`).
    pub fn remove_variable(&self, name: &str) -> Option<String> {
        lock(&self.state).config.remove_variable(name)
    }
}

/// Переносит старые плоские ключи в новые имена (порт `MuPreferences.read`).
fn migrate_legacy_keys(config: &Configuration) {
    for (old_name, preference) in LEGACY_RENAMES {
        config.rename_variable(old_name, preference.label());
    }
}

/// Строит дерево для записи: только известные настройки, без
/// `macosx.screen_menu_bar` не на macOS (порт `MuPreferences.write`).
fn filter_for_write(source: &Configuration, os: Os) -> Configuration {
    let filtered = Configuration::new();
    for preference in MuPreference::ALL {
        if let Some(value) = source.get_variable(preference.label()) {
            filtered.set_variable(preference.label(), &value);
        }
    }
    if os != Os::MacOs {
        let _ = filtered.remove_variable(MuPreference::UseScreenMenuBar.label());
    }
    filtered
}

/// Захватывает мьютекс, игнорируя отравление после паники.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_conf::ConfIoError;
    use mc_testkit::TempDir;

    fn temp_prefs(prefix: &str, os: Os) -> (TempDir, Preferences) {
        let dir = TempDir::new(prefix).expect("temp dir");
        let path = dir.path().join("preferences.xml");
        let prefs = Preferences::with_os(path, os).expect("prefs");
        (dir, prefs)
    }

    fn drain(receiver: &Receiver<ConfigurationEvent>) -> Vec<(String, Option<String>)> {
        let mut events = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            events.push((event.variable().to_owned(), event.value().map(str::to_owned)));
        }
        events
    }

    #[test]
    fn new__missing_file__ok_and_path_and_exists_false() {
        let dir = TempDir::new("prefs-new").expect("temp");
        let path = dir.path().join("preferences.xml");
        let prefs = Preferences::new(&path).expect("prefs");
        assert_eq!(prefs.path(), path);
        assert!(!prefs.exists());
    }

    #[test]
    fn new__directory_path__not_a_file() {
        let dir = TempDir::new("prefs-dir").expect("temp");
        let Err(error) = Preferences::new(dir.path()) else {
            panic!("directory must be rejected");
        };
        assert!(matches!(error, PrefsError::NotAFile(_)));
    }

    #[test]
    fn set_file__valid_then_directory__updates_or_errors() {
        let (dir, prefs) = temp_prefs("prefs-set-file", Os::MacOs);
        let new_path = dir.path().join("other.xml");
        prefs.set_file(&new_path).expect("set file");
        assert_eq!(prefs.path(), new_path);
        let Err(error) = prefs.set_file(dir.path()) else {
            panic!("directory must be rejected");
        };
        assert!(matches!(error, PrefsError::NotAFile(_)));
        assert_eq!(prefs.path(), new_path);
    }

    #[test]
    fn write_then_exists_and_read__roundtrip_xml() {
        let (_dir, prefs) = temp_prefs("prefs-roundtrip", Os::MacOs);
        assert!(prefs.set_string(MuPreference::LookAndFeel, "custom.Laf"));
        assert!(prefs.set_boolean(MuPreference::ShowHiddenFiles, true));
        assert!(prefs.set_integer(MuPreference::LogBufferSize, 300));
        assert!(prefs.set_integer(MuPreference::SmtpPort, 2525));
        prefs.write().expect("write");
        assert!(prefs.exists());
        let xml = fs::read_to_string(prefs.path()).expect("read xml");
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n"));
        assert!(xml.contains("<preferences>"));
        assert!(xml.contains("<file_table>"));
        let backup = backup::backup_path(&prefs.path());
        assert!(!backup.exists());

        let (_dir2, loaded) = temp_prefs("prefs-load", Os::MacOs);
        fs::copy(prefs.path(), loaded.path()).expect("copy");
        loaded.read().expect("read");
        assert_eq!(loaded.get_string(MuPreference::LookAndFeel).as_deref(), Some("custom.Laf"));
        assert!(loaded.get_boolean_or(MuPreference::ShowHiddenFiles, false));
        assert_eq!(loaded.get_integer_or(MuPreference::LogBufferSize, 200).expect("int"), 300);
    }

    #[test]
    fn read__legacy_flat_keys__renamed_to_sections() {
        let (dir, prefs) = temp_prefs("prefs-legacy", Os::MacOs);
        let xml = "<preferences>\
            <show_hidden_files>true</show_hidden_files>\
            <auto_size_columns>false</auto_size_columns>\
            <show_toolbar>false</show_toolbar>\
            <show_status_bar>false</show_status_bar>\
            <show_command_bar>false</show_command_bar>\
            <file_table><show_hidden_files>false</show_hidden_files></file_table>\
            </preferences>";
        fs::write(prefs.path(), xml).expect("seed");
        prefs.read().expect("read");
        assert_eq!(prefs.get_variable("show_hidden_files"), None);
        assert_eq!(prefs.get_string(MuPreference::ShowHiddenFiles).as_deref(), Some("true"));
        assert_eq!(prefs.get_variable("auto_size_columns"), None);
        assert_eq!(prefs.get_variable("file_table.auto_size_columns").as_deref(), Some("false"));
        assert_eq!(prefs.get_variable("show_toolbar"), None);
        assert_eq!(prefs.get_variable("toolbar.visible").as_deref(), Some("false"));
        assert_eq!(prefs.get_variable("show_status_bar"), None);
        assert_eq!(prefs.get_variable("status_bar.visible").as_deref(), Some("false"));
        assert_eq!(prefs.get_variable("show_command_bar"), None);
        assert_eq!(prefs.get_variable("command_bar.visible").as_deref(), Some("false"));
        assert_eq!(dir.path().join("preferences.xml"), prefs.path());
    }

    #[test]
    fn read__backup_larger_than_target__reads_backup() {
        let (_dir, prefs) = temp_prefs("prefs-backup-read", Os::MacOs);
        fs::write(prefs.path(), b"<preferences/>").expect("seed target");
        fs::write(
            backup::backup_path(&prefs.path()),
            "<preferences><language>ru</language></preferences>",
        )
        .expect("seed backup");
        prefs.read().expect("read backup");
        assert_eq!(prefs.get_string(MuPreference::Language).as_deref(), Some("ru"));
    }

    #[test]
    fn read__missing_file__io_error() {
        let (_dir, prefs) = temp_prefs("prefs-missing", Os::MacOs);
        let error = prefs.read().expect_err("missing");
        assert!(matches!(error, PrefsError::Io(_)));
    }

    #[test]
    fn read__invalid_xml__config_error() {
        let (_dir, prefs) = temp_prefs("prefs-bad-xml", Os::MacOs);
        fs::write(prefs.path(), "<preferences><a></preferences>").expect("seed");
        let error = prefs.read().expect_err("bad xml");
        assert!(matches!(error, PrefsError::Config(ConfIoError::Format { .. })));
    }

    #[test]
    fn read__directory_path__not_a_file() {
        let (dir, prefs) = temp_prefs("prefs-read-dir", Os::MacOs);
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).expect("sub");
        fs::write(prefs.path(), "<preferences/>").expect("seed");
        // Меняем путь через обход проверки: создаём каталог на месте файла.
        fs::remove_file(prefs.path()).expect("remove");
        fs::create_dir(prefs.path()).expect("dir");
        let error = prefs.read().expect_err("dir");
        assert!(matches!(error, PrefsError::NotAFile(_)));
        assert!(sub.is_dir());
    }

    #[test]
    fn write__drops_unknown_and_obsolete_variables() {
        let (_dir, prefs) = temp_prefs("prefs-filter", Os::MacOs);
        fs::write(
            prefs.path(),
            "<preferences>\
                <legacy_removed>1</legacy_removed>\
                <show_hidden_files>true</show_hidden_files>\
                <file_table><unknown_key>x</unknown_key><show_folders_first>false</show_folders_first></file_table>\
            </preferences>",
        )
        .expect("seed");
        prefs.read().expect("read");
        assert_eq!(prefs.get_variable("legacy_removed").as_deref(), Some("1"));
        assert_eq!(prefs.get_variable("file_table.unknown_key").as_deref(), Some("x"));
        assert_eq!(prefs.get_variable("show_hidden_files"), None);
        prefs.write().expect("write");
        assert_eq!(prefs.get_variable("legacy_removed"), None);
        assert_eq!(prefs.get_variable("file_table.unknown_key"), None);
        assert_eq!(prefs.get_string(MuPreference::ShowHiddenFiles).as_deref(), Some("true"));
        assert_eq!(prefs.get_string(MuPreference::ShowFoldersFirst).as_deref(), Some("false"));
    }

    #[test]
    fn write__non_mac__drops_screen_menu_bar_and_keeps_on_mac() {
        for (os, expect_bar) in [
            (Os::MacOs, true),
            (Os::Linux, false),
            (Os::Windows, false),
            (Os::Bsd, false),
            (Os::Other, false),
        ] {
            let (_dir, prefs) = temp_prefs("prefs-menubar", os);
            prefs.set_boolean(MuPreference::UseScreenMenuBar, false);
            prefs.write().expect("write");
            assert_eq!(prefs.is_set(MuPreference::UseScreenMenuBar), expect_bar, "os {os}");
            let xml = fs::read_to_string(prefs.path()).expect("xml");
            assert_eq!(xml.contains("screen_menu_bar"), expect_bar, "os {os}");
        }
    }

    #[test]
    fn write__invalid_xml_value__error_keeps_target_and_removes_partial_backup() {
        let (_dir, prefs) = temp_prefs("prefs-write-error", Os::MacOs);
        prefs.set_string(MuPreference::Language, "fr");
        prefs.write().expect("initial write");
        let original = fs::read(prefs.path()).expect("read initial");
        // Символ 0x01 недопустим в XML; смешиваем с буквой, чтобы значение не считалось пустым.
        prefs.set_string(MuPreference::Language, "a\u{1}b");
        let error = prefs.write().expect_err("writer error");
        assert!(matches!(error, PrefsError::Config(ConfIoError::Writer(_))));
        assert_eq!(fs::read(prefs.path()).expect("target kept"), original);
        assert!(!backup::backup_path(&prefs.path()).exists());
        // Дерево уже заменено отфильтрованным (как в Java: configuration = conf до write).
        assert_eq!(prefs.get_string(MuPreference::ShowHiddenFiles), None);
    }

    #[test]
    fn write__directory_path__not_a_file() {
        let (dir, prefs) = temp_prefs("prefs-write-dir", Os::MacOs);
        fs::create_dir(prefs.path()).expect("dir at target");
        let error = prefs.write().expect_err("dir");
        assert!(matches!(error, PrefsError::NotAFile(_)));
        assert!(dir.path().join("preferences.xml").is_dir());
    }

    #[test]
    fn setters_and_getters__all_types__roundtrip() {
        let (_dir, prefs) = temp_prefs("prefs-types", Os::MacOs);
        assert!(prefs.set_string(MuPreference::Language, "ru"));
        assert!(!prefs.set_string(MuPreference::Language, "ru"));
        assert!(prefs.set_integer(MuPreference::LogBufferSize, 400));
        assert!(prefs.set_long(MuPreference::RefreshCheckPeriod, -1));
        assert!(prefs.set_float(MuPreference::TableIconScale, 1.5));
        assert!(prefs.set_double(MuPreference::CommandBarIconScale, 2.25));
        assert!(prefs.set_boolean(MuPreference::ShowHiddenFiles, true));
        let list = vec!["UTF-8".to_owned(), "KOI8-R".to_owned()];
        assert!(prefs.set_list(MuPreference::PreferredEncodings, &list, ","));

        assert_eq!(prefs.get_string(MuPreference::Language).as_deref(), Some("ru"));
        assert_eq!(prefs.get_integer_or(MuPreference::LogBufferSize, 0).expect("i32"), 400);
        assert_eq!(prefs.get_long_or(MuPreference::RefreshCheckPeriod, 0).expect("i64"), -1);
        assert_eq!(prefs.get_float_or(MuPreference::TableIconScale, 0.0).expect("f32"), 1.5);
        assert_eq!(prefs.get_double_or(MuPreference::CommandBarIconScale, 0.0).expect("f64"), 2.25);
        assert!(prefs.get_boolean_or(MuPreference::ShowHiddenFiles, false));
        assert_eq!(
            prefs.get_list(MuPreference::PreferredEncodings, ",").expect("list").to_vec(),
            list
        );
        assert_eq!(prefs.get_list(MuPreference::CustomLookAndFeels, ";"), None);
    }

    #[test]
    fn getters_with_defaults__missing__writes_default_and_emits_event() {
        let (_dir, prefs) = temp_prefs("prefs-defaults", Os::MacOs);
        let receiver = prefs.subscribe();
        assert_eq!(prefs.get_string_or(MuPreference::Language, "en"), "en");
        assert_eq!(prefs.get_integer_or(MuPreference::LogBufferSize, 200).expect("int"), 200);
        assert_eq!(prefs.get_long_or(MuPreference::RefreshCheckPeriod, 3000).expect("long"), 3000);
        assert_eq!(prefs.get_float_or(MuPreference::TableIconScale, 1.0).expect("float"), 1.0);
        assert_eq!(
            prefs.get_double_or(MuPreference::CommandBarIconScale, 1.0).expect("double"),
            1.0
        );
        assert!(prefs.get_boolean_or(MuPreference::ShowHiddenFiles, true));
        let list = prefs.get_list_or(MuPreference::PreferredEncodings, &["UTF-8".to_owned()], ",");
        assert_eq!(list.to_vec(), vec!["UTF-8".to_owned()]);
        let events = drain(&receiver);
        assert_eq!(events.len(), 7);
        assert_eq!(events[0], ("language".to_owned(), Some("en".to_owned())));
        assert_eq!(events[6], ("preferred_encodings".to_owned(), Some("UTF-8".to_owned())));
    }

    #[test]
    fn typed_getters__invalid_values__return_conf_error() {
        let (_dir, prefs) = temp_prefs("prefs-invalid", Os::MacOs);
        prefs.set_string(MuPreference::LogBufferSize, "abc");
        prefs.set_string(MuPreference::TableIconScale, "abc");
        assert!(matches!(
            prefs.get_integer_or(MuPreference::LogBufferSize, 0),
            Err(ConfError::InvalidInteger(_))
        ));
        assert!(matches!(
            prefs.get_long_or(MuPreference::LogBufferSize, 0),
            Err(ConfError::InvalidInteger(_))
        ));
        assert!(matches!(
            prefs.get_float_or(MuPreference::TableIconScale, 0.0),
            Err(ConfError::InvalidFloat(_))
        ));
        assert!(matches!(
            prefs.get_double_or(MuPreference::TableIconScale, 0.0),
            Err(ConfError::InvalidFloat(_))
        ));
    }

    #[test]
    fn raw_access__get_boolean_is_set_remove_variable() {
        let (_dir, prefs) = temp_prefs("prefs-raw", Os::MacOs);
        assert!(prefs.set_string(MuPreference::ConfirmOnQuit, "true"));
        assert!(prefs.get_boolean_variable(MuPreference::ConfirmOnQuit.label()));
        assert!(!prefs.get_boolean_variable("missing"));
        assert!(prefs.is_set(MuPreference::ConfirmOnQuit));
        assert!(!prefs.is_set(MuPreference::ShowHiddenFiles));
        assert_eq!(
            prefs.remove_variable(MuPreference::ConfirmOnQuit.label()).as_deref(),
            Some("true")
        );
        assert_eq!(prefs.remove_variable("missing"), None);
        assert!(!prefs.is_set(MuPreference::ConfirmOnQuit));
    }

    #[test]
    fn subscribe__set_and_remove__delivers_events() {
        let (_dir, prefs) = temp_prefs("prefs-events", Os::MacOs);
        let receiver = prefs.subscribe();
        prefs.set_string(MuPreference::Language, "de");
        prefs.remove_variable(MuPreference::Language.label());
        assert_eq!(
            drain(&receiver),
            vec![("language".to_owned(), Some("de".to_owned())), ("language".to_owned(), None),]
        );
    }

    #[test]
    fn read__file_handle_error_variant__covered_by_open_reader() {
        // open_reader возвращает io::Error → PrefsError::Io через From.
        let (_dir, prefs) = temp_prefs("prefs-read-err", Os::MacOs);
        let error = prefs.read().expect_err("missing");
        assert!(error.to_string().starts_with("I/O error"));
        // Проверяем, что ConfIoError::Io тоже доступен как PrefsError::Config.
        let converted = PrefsError::from(ConfIoError::Io(std::io::Error::other("x")));
        assert_eq!(converted.to_string(), "I/O error: x");
    }

    #[test]
    fn write_replaces_configuration__old_subscribers_disconnect() {
        let (_dir, prefs) = temp_prefs("prefs-resub", Os::MacOs);
        let receiver = prefs.subscribe();
        prefs.set_string(MuPreference::Language, "it");
        prefs.write().expect("write");
        prefs.set_string(MuPreference::Language, "es");
        let events = drain(&receiver);
        assert_eq!(events.len(), 1);
    }
}
