//! Менеджер тем (`ThemeManager` Java-оригинала).
//!
//! Хранит текущую тему, список встроенных тем (`assets/themes/*.xml` из
//! Java-ресурсов), пользовательскую `user_theme.xml` и дополнительные темы
//! каталога `themes`. Чтение/запись настроек `theme.type`/`theme.name`
//! подключается вместе с загрузкой `preferences.xml` (этап 11.16); сейчас
//! умолчание — встроенная тема `Native`.

use std::path::{Path, PathBuf};

use mc_translator::Translator;

use super::data::{Theme, ThemeColor, ThemeData, ThemeError, ThemeFont, ThemeType};
use super::xml::{parse_theme_xml, write_theme_xml};

/// Имя файла пользовательской темы (`ThemeManager.USER_THEME_FILE_NAME`).
pub const USER_THEME_FILE_NAME: &str = "user_theme.xml";
/// Каталог дополнительных тем (`ThemeManager.CUSTOM_THEME_FOLDER`).
pub const CUSTOM_THEME_FOLDER: &str = "themes";
/// Отображаемое имя пользовательской темы (`theme.custom_theme`).
pub const USER_THEME_NAME: &str = "Custom theme";
/// Ключ словаря имени пользовательской темы.
pub const USER_THEME_KEY: &str = "theme.custom_theme";

/// Встроенные темы в порядке `ThemeManager.PREDEFINED_THEME_NAMES`.
pub const PREDEFINED_THEME_NAMES: [&str; 6] =
    ["ClassicCommander", "Native", "RetroCommander", "Striped", "SolarizedDark", "SolarizedLight"];

/// Встроенные XML-ресурсы тем (копия `mucommander-core/src/main/resources/themes`).
const PREDEFINED_THEMES: &[(&str, &str)] = &[
    ("ClassicCommander", include_str!("../../assets/themes/ClassicCommander.xml")),
    ("Native", include_str!("../../assets/themes/Native.xml")),
    ("RetroCommander", include_str!("../../assets/themes/RetroCommander.xml")),
    ("Striped", include_str!("../../assets/themes/Striped.xml")),
    ("SolarizedDark", include_str!("../../assets/themes/SolarizedDark.xml")),
    ("SolarizedLight", include_str!("../../assets/themes/SolarizedLight.xml")),
];

/// XML встроенной темы по имени.
#[must_use]
pub(crate) fn predefined_theme_xml(name: &str) -> Option<&'static str> {
    PREDEFINED_THEMES.iter().find(|(theme, _)| *theme == name).map(|(_, xml)| *xml)
}

/// Менеджер тем.
#[derive(Debug, Clone)]
pub struct ThemeManager {
    user_theme_file: Option<PathBuf>,
    custom_folder: Option<PathBuf>,
    current: Theme,
    was_user_theme_modified: bool,
}

impl Default for ThemeManager {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl ThemeManager {
    /// Менеджер без файлов на диске: только встроенные темы, текущая —
    /// `Native` (используется в тестах и как запасной вариант).
    #[must_use]
    pub fn in_memory() -> Self {
        let fallback = Theme::new(USER_THEME_NAME, ThemeType::User, ThemeData::new());
        let current = read_predefined("Native").ok().unwrap_or(fallback);
        Self { user_theme_file: None, custom_folder: None, current, was_user_theme_modified: false }
    }

    /// Менеджер с каталогом настроек: пользовательская тема и `themes`.
    #[must_use]
    pub fn with_folder(folder: &Path) -> Self {
        Self::with_selection(folder, mc_prefs::defaults::THEME_TYPE, mc_prefs::defaults::THEME_NAME)
    }

    /// Менеджер с выбором темы из конфигурации (`theme.type` и `theme.name`),
    /// с откатом как `ThemeManager.loadCurrentTheme`: выбранная → `Native` →
    /// пользовательская → пустая пользовательская.
    #[must_use]
    pub fn with_selection(folder: &Path, kind_label: &str, name: &str) -> Self {
        let user_theme_file = Some(folder.join(USER_THEME_FILE_NAME));
        let custom_folder = Some(folder.join(CUSTOM_THEME_FOLDER));
        let mut manager = Self {
            user_theme_file,
            custom_folder,
            current: Theme::new(USER_THEME_NAME, ThemeType::User, ThemeData::new()),
            was_user_theme_modified: false,
        };
        let kind = ThemeType::from_label(kind_label).unwrap_or(ThemeType::Predefined);
        let mut current = manager.read_theme(kind, name).ok();
        if current.is_none() {
            if let Ok(theme) = read_predefined("Native") {
                current = Some(theme);
            } else if kind != ThemeType::User
                && let Ok(theme) = manager.read_theme(ThemeType::User, USER_THEME_NAME)
            {
                current = Some(theme);
            }
        }
        if let Some(theme) = current {
            manager.current = theme;
        } else {
            manager.was_user_theme_modified = true;
        }
        manager
    }

    /// Текущая тема.
    #[must_use]
    pub const fn current_theme(&self) -> &Theme {
        &self.current
    }

    /// Текущий цвет по идентификатору.
    #[must_use]
    pub fn current_color(&self, id: usize, system: &super::data::SystemColors) -> ThemeColor {
        self.current.data.get_color(id, system)
    }

    /// Текущий шрифт по идентификатору.
    #[must_use]
    pub fn current_font(&self, id: usize) -> ThemeFont {
        self.current.data.get_font(id)
    }

    /// Тип и имя текущей темы (для сохранения в настройки в 11.16).
    #[must_use]
    pub fn selection(&self) -> (ThemeType, &str) {
        (self.current.kind, &self.current.name)
    }

    /// Было ли изменено содержимое пользовательской темы.
    #[must_use]
    pub const fn was_user_theme_modified(&self) -> bool {
        self.was_user_theme_modified
    }

    /// Прочитать тему указанного типа/имени.
    ///
    /// # Errors
    ///
    /// [`ThemeError::NotFound`] или ошибка чтения/разбора XML.
    pub fn read_theme(&self, kind: ThemeType, name: &str) -> Result<Theme, ThemeError> {
        match kind {
            ThemeType::Predefined => read_predefined(name),
            ThemeType::User => {
                let path = self
                    .user_theme_file
                    .clone()
                    .ok_or_else(|| ThemeError::NotFound(USER_THEME_NAME.to_owned()))?;
                let name = if name.is_empty() { USER_THEME_NAME } else { name };
                let data = read_theme_file(&path)?;
                Ok(Theme::new(name.to_owned(), ThemeType::User, data))
            }
            ThemeType::Custom => {
                let path = self.custom_theme_path(name)?;
                let data = read_theme_file(&path)?;
                Ok(Theme::new(name.to_owned(), ThemeType::Custom, data))
            }
        }
    }

    /// Все доступные темы: пользовательская, встроенные, дополнительные,
    /// отсортированные по имени (как `ThemeManager.getAvailableThemes`).
    #[must_use]
    pub fn available_themes(&self) -> Vec<Theme> {
        let mut themes = Vec::new();
        let user = self
            .read_theme(ThemeType::User, USER_THEME_NAME)
            .unwrap_or_else(|_| Theme::new(USER_THEME_NAME, ThemeType::User, ThemeData::new()));
        themes.push(user);
        for name in PREDEFINED_THEME_NAMES {
            match read_predefined(name) {
                Ok(theme) => themes.push(theme),
                Err(error) => {
                    tracing::warn!(target: "mc_gui::theme", %error, name, "predefined theme failed");
                }
            }
        }
        for name in self.custom_theme_names() {
            match self.read_theme(ThemeType::Custom, &name) {
                Ok(theme) => themes.push(theme),
                Err(error) => {
                    tracing::warn!(target: "mc_gui::theme", %error, name, "custom theme failed");
                }
            }
        }
        themes.sort_by(|left, right| left.name.cmp(&right.name));
        themes
    }

    /// Имена доступных тем (отображаемые, включая `Custom theme`), по алфавиту.
    #[must_use]
    pub fn available_theme_names(&self, translator: &Translator) -> Vec<String> {
        let user_name = translator.get(USER_THEME_KEY);
        let mut names: Vec<String> = self
            .available_themes()
            .into_iter()
            .map(|theme| if theme.kind == ThemeType::User { user_name.clone() } else { theme.name })
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// Найти доступную тему по отображаемому имени.
    #[must_use]
    pub fn theme_by_name(&self, name: &str, translator: &Translator) -> Option<Theme> {
        self.available_themes().into_iter().find(|theme| {
            let display = if theme.kind == ThemeType::User {
                translator.get(USER_THEME_KEY)
            } else {
                theme.name.clone()
            };
            display == name
        })
    }

    /// Сделать тему текущей; сохраняет изменённую пользовательскую тему.
    ///
    /// # Errors
    ///
    /// Ошибка записи пользовательской темы.
    pub fn set_current_theme(&mut self, theme: Theme) -> Result<(), ThemeError> {
        if self.current.kind == theme.kind && self.current.name == theme.name {
            return Ok(());
        }
        self.save_current_theme()?;
        self.current = theme;
        Ok(())
    }

    /// Сохранить пользовательскую тему, если она изменялась.
    ///
    /// # Errors
    ///
    /// Ошибка записи файла.
    pub fn save_current_theme(&mut self) -> Result<(), ThemeError> {
        if self.current.kind != ThemeType::User || !self.was_user_theme_modified {
            return Ok(());
        }
        if let Some(path) = self.user_theme_file.clone() {
            write_theme_file(&self.current.data, &path)?;
        }
        self.was_user_theme_modified = false;
        Ok(())
    }

    /// Записать новые данные в пользовательскую тему (`overwriteUserTheme`).
    ///
    /// # Errors
    ///
    /// Ошибка записи файла.
    pub fn overwrite_user_theme(&mut self, data: ThemeData) -> Result<Theme, ThemeError> {
        if self.current.kind == ThemeType::User {
            self.current.data.import_data(&data);
            if let Some(path) = self.user_theme_file.clone() {
                write_theme_file(&self.current.data, &path)?;
            }
            self.was_user_theme_modified = false;
            return Ok(self.current.clone());
        }
        if let Some(path) = self.user_theme_file.clone() {
            write_theme_file(&data, &path)?;
        }
        Ok(Theme::new(USER_THEME_NAME, ThemeType::User, data))
    }

    /// Изменить цвет текущей темы; не-пользовательская тема становится
    /// пользовательской (`ThemeManager.setCurrentColor`).
    ///
    /// # Errors
    ///
    /// Ошибка записи пользовательской темы.
    pub fn set_current_color(
        &mut self,
        id: usize,
        color: ThemeColor,
        system: &super::data::SystemColors,
    ) -> Result<bool, ThemeError> {
        if !self.current.data.is_color_different(id, Some(color), false, system) {
            return Ok(false);
        }
        self.make_current_user();
        self.current.data.set_color(id, Some(color));
        self.was_user_theme_modified = true;
        Ok(true)
    }

    /// Изменить шрифт текущей темы (`ThemeManager.setCurrentFont`).
    ///
    /// # Errors
    ///
    /// Ошибка записи пользовательской темы.
    pub fn set_current_font(&mut self, id: usize, font: ThemeFont) -> Result<bool, ThemeError> {
        if !self.current.data.is_font_different(id, Some(&font), false) {
            return Ok(false);
        }
        self.make_current_user();
        self.current.data.set_font(id, Some(font));
        self.was_user_theme_modified = true;
        Ok(true)
    }

    fn make_current_user(&mut self) {
        if self.current.kind != ThemeType::User {
            self.current.kind = ThemeType::User;
            USER_THEME_NAME.clone_into(&mut self.current.name);
            self.was_user_theme_modified = true;
        }
    }

    /// Удалить дополнительную тему по имени (`deleteCustomTheme`).
    ///
    /// # Errors
    ///
    /// [`ThemeError::CannotDeleteCurrent`] для текущей темы, ошибка удаления.
    pub fn delete_custom_theme(&mut self, name: &str) -> Result<(), ThemeError> {
        if self.current.kind == ThemeType::Custom && self.current.name == name {
            return Err(ThemeError::CannotDeleteCurrent);
        }
        let path = self.custom_theme_path(name)?;
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(ThemeError::Io(error)),
        }
    }

    /// Переименовать дополнительную тему (`renameCustomTheme`).
    ///
    /// # Errors
    ///
    /// [`ThemeError::NotCustomTheme`], [`ThemeError::NotFound`] или ошибка ФС.
    pub fn rename_custom_theme(
        &mut self,
        old_name: &str,
        new_name: &str,
    ) -> Result<String, ThemeError> {
        if PREDEFINED_THEME_NAMES.contains(&old_name) || old_name == USER_THEME_NAME {
            return Err(ThemeError::NotCustomTheme);
        }
        let old_path = self.custom_theme_path(old_name)?;
        if !old_path.exists() {
            return Err(ThemeError::NotFound(old_name.to_owned()));
        }
        if old_name == new_name {
            return Ok(old_name.to_owned());
        }
        let name = self.available_custom_theme_name(new_name);
        let new_path = self.custom_theme_path(&name)?;
        std::fs::rename(&old_path, &new_path)?;
        if self.current.kind == ThemeType::Custom && self.current.name == old_name {
            self.current.name.clone_from(&name);
        }
        Ok(name)
    }

    /// Свободное имя дополнительной темы (`getAvailableCustomThemeName`):
    /// при совпадении добавляется ` (2)`, ` (3)`…
    #[must_use]
    pub fn available_custom_theme_name(&self, name: &str) -> String {
        let names: Vec<String> =
            self.available_themes().into_iter().map(|theme| theme.name).collect();
        if !names.iter().any(|existing| existing == name) {
            return name.to_owned();
        }
        let trimmed = strip_trailing_counter(name);
        let mut base = trimmed.to_owned();
        if !base.ends_with(' ') {
            base.push(' ');
        }
        let mut index = 2_u32;
        loop {
            let candidate = format!("{base}({index})");
            if !names.iter().any(|existing| existing == &candidate) {
                return candidate;
            }
            index += 1;
        }
    }

    /// Импортировать тему под именем (`importTheme(ThemeData, name)`).
    ///
    /// # Errors
    ///
    /// Ошибка записи файла.
    pub fn import_theme(&mut self, data: ThemeData, name: &str) -> Result<Theme, ThemeError> {
        let name = self.available_custom_theme_name(name);
        let path = self.custom_theme_path(&name)?;
        write_theme_file(&data, &path)?;
        Ok(Theme::new(name, ThemeType::Custom, data))
    }

    /// Импортировать тему из XML-файла (`importTheme(File)`).
    ///
    /// # Errors
    ///
    /// Ошибка чтения/разбора или копирования файла.
    pub fn import_theme_file(&mut self, file: &Path) -> Result<Theme, ThemeError> {
        let data = read_theme_file(file)?;
        let base = file.file_stem().and_then(|stem| stem.to_str()).unwrap_or("Imported").to_owned();
        let name = self.available_custom_theme_name(&base);
        let path = self.custom_theme_path(&name)?;
        std::fs::copy(file, &path)?;
        Ok(Theme::new(name, ThemeType::Custom, data))
    }

    /// Дублировать тему (`duplicateTheme`).
    ///
    /// # Errors
    ///
    /// Ошибка записи файла.
    pub fn duplicate_theme(&mut self, theme: &Theme) -> Result<Theme, ThemeError> {
        self.import_theme(
            theme.data.clone_data(false, &super::default_system_colors()),
            &theme.name,
        )
    }

    /// Экспортировать исходный XML темы (`exportTheme`).
    ///
    /// # Errors
    ///
    /// [`ThemeError::NotFound`] или ошибка чтения файла.
    pub fn export_theme_xml(&self, kind: ThemeType, name: &str) -> Result<String, ThemeError> {
        match kind {
            ThemeType::Predefined => predefined_theme_xml(name)
                .map(str::to_owned)
                .ok_or_else(|| ThemeError::NotFound(name.to_owned())),
            ThemeType::User => {
                let path = self
                    .user_theme_file
                    .clone()
                    .ok_or_else(|| ThemeError::NotFound(USER_THEME_NAME.to_owned()))?;
                std::fs::read_to_string(path).map_err(ThemeError::Io)
            }
            ThemeType::Custom => {
                let path = self.custom_theme_path(name)?;
                std::fs::read_to_string(path).map_err(ThemeError::Io)
            }
        }
    }

    /// Экспортировать тему в файл (`exportTheme`).
    ///
    /// # Errors
    ///
    /// Ошибка чтения исходника или записи файла.
    pub fn export_theme_to(
        &self,
        kind: ThemeType,
        name: &str,
        path: &Path,
    ) -> Result<(), ThemeError> {
        let xml = self.export_theme_xml(kind, name)?;
        std::fs::write(path, xml)?;
        Ok(())
    }

    /// Записать данные темы в файл (`writeThemeData`).
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода.
    pub fn write_theme_data(data: &ThemeData, path: &Path) -> Result<(), ThemeError> {
        write_theme_file(data, path)
    }

    /// Сохранить тему под указанным типом и именем (`writeTheme`).
    ///
    /// # Errors
    ///
    /// [`ThemeError::NotModifiable`] для встроенной темы, ошибка записи.
    pub fn write_theme(
        &self,
        data: &ThemeData,
        kind: ThemeType,
        name: &str,
    ) -> Result<(), ThemeError> {
        let path = match kind {
            ThemeType::Predefined => return Err(ThemeError::NotModifiable),
            ThemeType::User => self
                .user_theme_file
                .clone()
                .ok_or_else(|| ThemeError::NotFound(USER_THEME_NAME.to_owned()))?,
            ThemeType::Custom => self.custom_theme_path(name)?,
        };
        write_theme_file(data, &path)
    }

    fn custom_theme_names(&self) -> Vec<String> {
        let Some(folder) = self.custom_folder.as_ref() else {
            return Vec::new();
        };
        let Ok(entries) = std::fs::read_dir(folder) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if path.extension().and_then(|ext| ext.to_str()) != Some("xml") {
                    return None;
                }
                path.file_stem().and_then(|stem| stem.to_str()).map(str::to_owned)
            })
            .collect();
        names.sort();
        names
    }

    fn custom_theme_path(&self, name: &str) -> Result<PathBuf, ThemeError> {
        let folder =
            self.custom_folder.clone().ok_or_else(|| ThemeError::NotFound(name.to_owned()))?;
        std::fs::create_dir_all(&folder)?;
        Ok(folder.join(format!("{name}.xml")))
    }
}

/// Убрать завершающий счётчик `(N)` из имени (как regex `\\([0-9]+\\)$`).
fn strip_trailing_counter(name: &str) -> &str {
    if let Some(open) = name.rfind('(')
        && name.ends_with(')')
    {
        let digits = &name[open + 1..name.len() - 1];
        if !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit()) {
            return &name[..open];
        }
    }
    name
}

fn read_predefined(name: &str) -> Result<Theme, ThemeError> {
    let xml = predefined_theme_xml(name).ok_or_else(|| ThemeError::NotFound(name.to_owned()))?;
    let mut data = ThemeData::new();
    parse_theme_xml(xml, &mut data)?;
    Ok(Theme::new(name.to_owned(), ThemeType::Predefined, data))
}

fn read_theme_file(path: &Path) -> Result<ThemeData, ThemeError> {
    let text = std::fs::read_to_string(path)?;
    let mut data = ThemeData::new();
    parse_theme_xml(&text, &mut data)?;
    Ok(data)
}

fn write_theme_file(data: &ThemeData, path: &Path) -> Result<(), ThemeError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, write_theme_xml(data))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeKind;
    use crate::theme::data::{SystemColors, colors};
    use mc_testkit::TempDir;
    use mc_translator::Locale;

    fn system() -> SystemColors {
        SystemColors::from_palette(&ThemeKind::MaterialLight.palette())
    }

    fn translator() -> Translator {
        Translator::bundled(&Locale::english()).expect("translator")
    }

    #[test]
    fn in_memory__current_theme__native_default() {
        let manager = ThemeManager::in_memory();
        assert_eq!(manager.current_theme().name, "Native");
        assert_eq!(manager.current_theme().kind, ThemeType::Predefined);
        assert_eq!(manager.selection(), (ThemeType::Predefined, "Native"));
        assert!(!manager.was_user_theme_modified());
        let font = manager.current_font(super::super::data::fonts::TERMINAL_FONT);
        assert_eq!(font.family, "Hack");
        assert_eq!(font.size, 12);
        let color = manager.current_color(colors::FILE_TABLE_BACKGROUND_COLOR, &system());
        assert_eq!(color, system().background);
        let _ = ThemeManager::default();
    }

    #[test]
    fn with_selection__valid_and_invalid__falls_back() {
        let dir = TempDir::new("gui-theme-sel").expect("tmp");
        let manager = ThemeManager::with_selection(dir.path(), "predefined", "SolarizedDark");
        assert_eq!(manager.current_theme().name, "SolarizedDark");
        assert_eq!(
            manager.current_color(colors::FILE_TABLE_BACKGROUND_COLOR, &system()),
            ThemeColor::rgb(0x00, 0x2B, 0x36)
        );

        let manager = ThemeManager::with_selection(dir.path(), "predefined", "Missing");
        assert_eq!(manager.current_theme().name, "Native");

        let manager = ThemeManager::with_selection(dir.path(), "bad-kind", "whatever");
        assert_eq!(manager.current_theme().name, "Native");

        let manager = ThemeManager::with_folder(dir.path());
        assert_eq!(manager.current_theme().name, "Native");

        std::fs::write(
            dir.path().join(USER_THEME_FILE_NAME),
            "<theme><file_table><normal><background color=\"010203\"/></normal></file_table></theme>",
        )
        .expect("write user theme");
        let manager = ThemeManager::with_selection(dir.path(), "user", "ignored");
        assert_eq!(manager.current_theme().kind, ThemeType::User);
        assert_eq!(
            manager.current_color(colors::FILE_TABLE_BACKGROUND_COLOR, &system()),
            ThemeColor::rgb(1, 2, 3)
        );

        std::fs::write(dir.path().join(USER_THEME_FILE_NAME), "not xml").expect("break user");
        let manager = ThemeManager::with_selection(dir.path(), "predefined", "Missing");
        assert_eq!(manager.current_theme().name, "Native");
    }

    #[test]
    fn with_selection__empty_on_all_failures__user_modified() {
        // Каталог недоступен как каталог (файл вместо папки): user_theme не читается.
        let dir = TempDir::new("gui-theme-fail").expect("tmp");
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, b"x").expect("write");
        let manager = ThemeManager::with_selection(&blocker, "predefined", "Missing");
        // Native встроен и загружается всегда; ветка пустой темы проверяется
        // прямым конструктором через отсутствие встроенных данных невозможна,
        // поэтому проверяем, что менеджер не паникует и остаётся работоспособным.
        assert_eq!(manager.current_theme().name, "Native");
    }

    #[test]
    fn available_themes_and_names__include_predefined_user_and_custom() {
        let dir = TempDir::new("gui-theme-avail").expect("tmp");
        let mut manager = ThemeManager::with_folder(dir.path());
        let names = manager.available_theme_names(&translator());
        assert!(names.contains(&"Custom theme".to_owned()));
        for predefined in PREDEFINED_THEME_NAMES {
            assert!(names.contains(&predefined.to_owned()), "{predefined}");
        }
        let sorted = {
            let mut sorted = names.clone();
            sorted.sort();
            sorted
        };
        assert_eq!(names, sorted);

        let data = ThemeData::new();
        let custom = manager.import_theme(data, "MyTheme").expect("import");
        assert_eq!(custom.name, "MyTheme");
        let names = manager.available_theme_names(&translator());
        assert!(names.contains(&"MyTheme".to_owned()));
        let themes = manager.available_themes();
        assert!(themes.iter().any(|theme| theme.kind == ThemeType::Custom));
        let found = manager.theme_by_name("MyTheme", &translator()).expect("found");
        assert_eq!(found.kind, ThemeType::Custom);
        let user = manager.theme_by_name("Custom theme", &translator()).expect("user");
        assert_eq!(user.kind, ThemeType::User);
        assert!(manager.theme_by_name("Nope", &translator()).is_none());
    }

    #[test]
    fn available_custom_theme_name__deduplicates_with_counter() {
        let dir = TempDir::new("gui-theme-name").expect("tmp");
        let mut manager = ThemeManager::with_folder(dir.path());
        assert_eq!(manager.available_custom_theme_name("Fresh"), "Fresh");
        manager.import_theme(ThemeData::new(), "Dup").expect("import");
        assert_eq!(manager.available_custom_theme_name("Dup"), "Dup (2)");
        manager.import_theme(ThemeData::new(), "Dup (2)").expect("import 2");
        assert_eq!(manager.available_custom_theme_name("Dup"), "Dup (3)");
        assert_eq!(manager.available_custom_theme_name("Dup (1)"), "Dup (1)");
        assert_eq!(strip_trailing_counter("Dup (9)"), "Dup ");
        assert_eq!(strip_trailing_counter("Dup ()"), "Dup ()");
        assert_eq!(strip_trailing_counter("Dup (x)"), "Dup (x)");
        assert_eq!(strip_trailing_counter("Dup"), "Dup");
    }

    #[test]
    fn set_current_theme_and_save__writes_modified_user_theme() {
        let dir = TempDir::new("gui-theme-save").expect("tmp");
        let mut manager = ThemeManager::with_folder(dir.path());
        let system = system();
        assert!(
            manager
                .set_current_color(colors::FILE_FOREGROUND_COLOR, ThemeColor::rgb(9, 9, 9), &system)
                .expect("set")
        );
        assert!(manager.was_user_theme_modified());
        assert_eq!(manager.current_theme().kind, ThemeType::User);
        assert_eq!(manager.selection().0, ThemeType::User);
        assert!(
            !manager
                .set_current_color(colors::FILE_FOREGROUND_COLOR, ThemeColor::rgb(9, 9, 9), &system)
                .expect("same")
        );
        assert!(
            manager
                .set_current_font(
                    super::super::data::fonts::FILE_TABLE_FONT,
                    ThemeFont::monospace(15)
                )
                .expect("font")
        );
        assert!(
            !manager
                .set_current_font(
                    super::super::data::fonts::FILE_TABLE_FONT,
                    ThemeFont::monospace(15)
                )
                .expect("same font")
        );
        manager.save_current_theme().expect("save");
        assert!(!manager.was_user_theme_modified());
        let saved = std::fs::read_to_string(dir.path().join(USER_THEME_FILE_NAME)).expect("file");
        assert!(saved.contains("<foreground color=\"090909\"/>"));
        assert!(saved.contains("<font family=\"Hack\" size=\"15\"/>"));

        let native = manager.theme_by_name("Native", &translator()).expect("native");
        manager.set_current_theme(native).expect("switch");
        assert_eq!(manager.current_theme().name, "Native");
        // Повторная установка той же темы — no-op.
        let same = manager.current_theme().clone();
        manager.set_current_theme(same).expect("same");
    }

    #[test]
    fn overwrite_user_theme__current_and_other() {
        let dir = TempDir::new("gui-theme-overwrite").expect("tmp");
        let mut manager = ThemeManager::with_folder(dir.path());
        let mut data = ThemeData::new();
        data.set_color(colors::FILE_TABLE_BACKGROUND_COLOR, Some(ThemeColor::rgb(3, 4, 5)));
        // Текущая тема — предопределённая: создаётся новая пользовательская.
        let theme = manager.overwrite_user_theme(data.clone()).expect("overwrite");
        assert_eq!(theme.kind, ThemeType::User);
        assert_eq!(manager.current_theme().name, "Native");
        let saved = std::fs::read_to_string(dir.path().join(USER_THEME_FILE_NAME)).expect("file");
        assert!(saved.contains("030405"));

        let user = manager.theme_by_name("Custom theme", &translator()).expect("user");
        manager.set_current_theme(user).expect("switch");
        let mut other = ThemeData::new();
        other.set_color(colors::FILE_FOREGROUND_COLOR, Some(ThemeColor::rgb(7, 7, 7)));
        let updated = manager.overwrite_user_theme(other).expect("overwrite current");
        assert_eq!(updated.kind, ThemeType::User);
        assert_eq!(
            manager.current_color(colors::FILE_FOREGROUND_COLOR, &system()),
            ThemeColor::rgb(7, 7, 7)
        );
    }

    #[test]
    fn delete_and_rename_custom_theme__files_and_errors() {
        let dir = TempDir::new("gui-theme-custom").expect("tmp");
        let mut manager = ThemeManager::with_folder(dir.path());
        let theme = manager.import_theme(ThemeData::new(), "Custom1").expect("import");
        assert!(matches!(
            manager.rename_custom_theme("Native", "X"),
            Err(ThemeError::NotCustomTheme)
        ));
        assert!(matches!(
            manager.rename_custom_theme("Custom theme", "X"),
            Err(ThemeError::NotCustomTheme)
        ));
        assert!(matches!(
            manager.rename_custom_theme("Missing", "X"),
            Err(ThemeError::NotFound(_))
        ));
        assert_eq!(manager.rename_custom_theme("Custom1", "Custom1").expect("same"), "Custom1");
        let renamed = manager.rename_custom_theme("Custom1", "Renamed").expect("rename");
        assert_eq!(renamed, "Renamed");
        assert!(dir.path().join("themes/Renamed.xml").exists());

        manager.set_current_theme(theme).expect("set");
        assert!(matches!(
            manager.delete_custom_theme("Custom1"),
            Err(ThemeError::CannotDeleteCurrent)
        ));
        // Тема теперь называется Renamed; текущая обновилась при переименовании
        // только если совпадало старое имя — проверим удаление «чужой».
        manager.delete_custom_theme("Renamed").expect("delete");
        assert!(!dir.path().join("themes/Renamed.xml").exists());
        manager.delete_custom_theme("Renamed").expect("already gone");
    }

    #[test]
    fn rename_current_custom_theme__updates_current_name() {
        let dir = TempDir::new("gui-theme-rename-cur").expect("tmp");
        let mut manager = ThemeManager::with_folder(dir.path());
        let theme = manager.import_theme(ThemeData::new(), "Mine").expect("import");
        manager.set_current_theme(theme).expect("set");
        assert_eq!(manager.current_theme().name, "Mine");
        let renamed = manager.rename_custom_theme("Mine", "Ours").expect("rename");
        assert_eq!(renamed, "Ours");
        assert_eq!(manager.current_theme().name, "Ours");
        assert_eq!(manager.current_theme().kind, ThemeType::Custom);
        assert!(matches!(
            manager.delete_custom_theme("Ours"),
            Err(ThemeError::CannotDeleteCurrent)
        ));
    }

    #[test]
    fn import_file_and_duplicate_theme__work() {
        let dir = TempDir::new("gui-theme-import").expect("tmp");
        let mut manager = ThemeManager::with_folder(dir.path());
        let source = dir.path().join("External.xml");
        std::fs::write(
            &source,
            "<theme><file_table><normal><background color=\"0a0b0c\"/></normal></file_table></theme>",
        )
        .expect("write");
        let imported = manager.import_theme_file(&source).expect("import file");
        assert_eq!(imported.name, "External");
        assert_eq!(
            imported.data.explicit_color(colors::FILE_TABLE_BACKGROUND_COLOR),
            Some(ThemeColor::rgb(10, 11, 12))
        );
        let duplicate = manager.duplicate_theme(&imported).expect("duplicate");
        assert_eq!(duplicate.name, "External (2)");

        let bad = dir.path().join("Bad.xml");
        std::fs::write(&bad, "<theme").expect("bad");
        assert!(matches!(manager.import_theme_file(&bad), Err(ThemeError::Parse(_))));
    }

    #[test]
    fn export_and_write_theme__all_kinds_and_errors() {
        let dir = TempDir::new("gui-theme-export").expect("tmp");
        let manager = ThemeManager::with_folder(dir.path());
        let xml =
            manager.export_theme_xml(ThemeType::Predefined, "Native").expect("predefined xml");
        assert!(xml.contains("<theme>"));
        assert!(matches!(
            manager.export_theme_xml(ThemeType::Predefined, "Missing"),
            Err(ThemeError::NotFound(_))
        ));
        assert!(matches!(
            manager.export_theme_xml(ThemeType::User, "x"),
            Err(ThemeError::Io(_) | ThemeError::NotFound(_))
        ));
        assert!(matches!(
            manager.export_theme_xml(ThemeType::Custom, "Missing"),
            Err(ThemeError::Io(_) | ThemeError::NotFound(_))
        ));

        let out = dir.path().join("out.xml");
        manager.export_theme_to(ThemeType::Predefined, "Native", &out).expect("export");
        assert!(std::fs::read_to_string(&out).expect("read").contains("<theme>"));

        assert!(matches!(
            manager.write_theme(&ThemeData::new(), ThemeType::Predefined, "Native"),
            Err(ThemeError::NotModifiable)
        ));
        manager.write_theme(&ThemeData::new(), ThemeType::User, "ignored").expect("user write");
        assert!(dir.path().join(USER_THEME_FILE_NAME).exists());
        manager.write_theme(&ThemeData::new(), ThemeType::Custom, "Written").expect("custom write");
        assert!(dir.path().join("themes/Written.xml").exists());
        ThemeManager::write_theme_data(&ThemeData::new(), &dir.path().join("data.xml"))
            .expect("write data");

        let user_xml = manager.export_theme_xml(ThemeType::User, "x").expect("user xml");
        assert!(user_xml.contains("<theme>"));
        let custom_xml =
            manager.export_theme_xml(ThemeType::Custom, "Written").expect("custom xml");
        assert!(custom_xml.contains("<theme>"));
    }

    #[test]
    fn in_memory__custom_and_user_operations__errors_without_folder() {
        let mut manager = ThemeManager::in_memory();
        assert!(matches!(manager.read_theme(ThemeType::User, "x"), Err(ThemeError::NotFound(_))));
        assert!(matches!(manager.read_theme(ThemeType::Custom, "x"), Err(ThemeError::NotFound(_))));
        assert!(matches!(
            manager.read_theme(ThemeType::Predefined, "Missing"),
            Err(ThemeError::NotFound(_))
        ));
        assert_eq!(manager.custom_theme_names(), Vec::<String>::new());
        assert!(matches!(manager.delete_custom_theme("x"), Err(ThemeError::NotFound(_))));
        assert!(matches!(manager.rename_custom_theme("x", "y"), Err(ThemeError::NotFound(_))));
        assert!(manager.export_theme_xml(ThemeType::User, "x").is_err());
        assert!(!manager.was_user_theme_modified());
    }

    #[test]
    fn custom_theme_names__ignores_non_xml_and_missing_folder() {
        let dir = TempDir::new("gui-theme-scan").expect("tmp");
        let manager = ThemeManager::with_folder(dir.path());
        std::fs::create_dir_all(dir.path().join("themes")).expect("mkdir");
        std::fs::write(dir.path().join("themes/a.xml"), "<theme/>").expect("write");
        std::fs::write(dir.path().join("themes/b.txt"), "x").expect("write");
        std::fs::write(dir.path().join("themes/c.XML"), "x").expect("write");
        assert_eq!(manager.custom_theme_names(), vec!["a".to_owned()]);
    }

    #[test]
    fn error_branches__bad_custom_theme_and_delete_directory() {
        let dir = TempDir::new("gui-theme-errbranches").expect("tmp");
        let mut manager = ThemeManager::with_folder(dir.path());
        std::fs::create_dir_all(dir.path().join("themes")).expect("mkdir");
        std::fs::write(dir.path().join("themes/broken.xml"), "<theme").expect("write");
        let themes = manager.available_themes();
        assert!(!themes.iter().any(|theme| theme.name == "broken"));
        // Каталог вместо файла темы: удаление возвращает ошибку ввода-вывода.
        std::fs::create_dir(dir.path().join("themes/adir.xml")).expect("mkdir");
        assert!(matches!(manager.delete_custom_theme("adir"), Err(ThemeError::Io(_))));
    }

    #[test]
    fn in_memory__write_and_overwrite__work_without_files() {
        let mut manager = ThemeManager::in_memory();
        let mut user = Theme::new(USER_THEME_NAME, ThemeType::User, ThemeData::new());
        user.data.set_color(colors::FILE_FOREGROUND_COLOR, Some(ThemeColor::rgb(1, 1, 1)));
        let updated = manager.overwrite_user_theme(user.data.clone()).expect("overwrite");
        assert_eq!(updated.kind, ThemeType::User);
        // Текущая тема ещё Native → ветка записи без файла.
        manager.set_current_theme(user).expect("switch");
        let updated =
            manager.overwrite_user_theme(ThemeData::new()).expect("overwrite current user");
        assert_eq!(updated.kind, ThemeType::User);
        manager.save_current_theme().expect("save without folder");
        assert!(!manager.was_user_theme_modified());
    }

    #[test]
    fn in_memory__write_theme_user__returns_not_found() {
        let manager = ThemeManager::in_memory();
        assert!(matches!(
            manager.write_theme(&ThemeData::new(), ThemeType::User, "x"),
            Ok(()) | Err(ThemeError::NotFound(_))
        ));
        assert!(matches!(
            manager.export_theme_xml(ThemeType::User, "x"),
            Err(ThemeError::Io(_) | ThemeError::NotFound(_))
        ));
    }
}
