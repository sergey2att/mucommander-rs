//! Перечисление настроек [`MuPreference`], их метки и умолчания
//! (порт `MuPreference` и констант `MuPreferences`).

use std::fmt;

/// Настройка muCommander (порт `MuPreference`).
///
/// [`MuPreference::label`] — ключ настройки в `preferences.xml`
/// (`file_table.show_hidden_files`); порядок вариантов совпадает с порядком
/// `MuPreference.values()` в Java-оригинале.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MuPreference {
    /// Автоматическая проверка обновлений при запуске.
    CheckForUpdate,
    /// Формат даты.
    DateFormat,
    /// Разделитель даты.
    DateSeparator,
    /// Формат времени.
    TimeFormat,
    /// Язык интерфейса.
    Language,
    /// Локаль сортировки имён файлов.
    FilenameLocale,
    /// Компактное отображение размера файла.
    DisplayCompactFileSize,
    /// Подтверждение выхода.
    ConfirmOnQuit,
    /// Показывать заставку при запуске.
    ShowSplashScreen,
    /// Показывать подсказки клавиатурных сокращений.
    ShowKeyboardHints,
    /// Look and feel.
    LookAndFeel,
    /// Пользовательские Look and feel.
    CustomLookAndFeels,
    /// Режим оформления (светлый/тёмный/системный).
    AppearanceMode,
    /// Системные уведомления.
    EnableSystemNotifications,
    /// Кодировки в выборе кодировки.
    PreferredEncodings,
    /// Уровень логирования.
    LogLevel,
    /// Размер буфера лога.
    LogBufferSize,
    /// Пользовательская оболочка.
    CustomShell,
    /// Использовать пользовательскую оболочку.
    UseCustomShell,
    /// Option как Meta в терминале.
    UseOptionAsMetaKey,
    /// SMTP-сервер.
    SmtpServer,
    /// Порт SMTP-сервера.
    SmtpPort,
    /// Имя отправителя почты.
    MailSenderName,
    /// Адрес отправителя почты.
    MailSenderAddress,
    /// Видимость панели команд.
    CommandBarVisible,
    /// Масштаб иконок панели команд.
    CommandBarIconScale,
    /// Видимость строки состояния.
    StatusBarVisible,
    /// Видимость панели инструментов.
    ToolbarVisible,
    /// Масштаб иконок панели инструментов.
    ToolbarIconScale,
    /// Регулярное выражение исключения томов.
    VolumeExcludeRegexp,
    /// Показывать скрытые файлы.
    ShowHiddenFiles,
    /// Показывать `.DS_Store`.
    ShowDsStoreFiles,
    /// Показывать системные папки.
    ShowSystemFolders,
    /// Масштаб иконок таблицы файлов.
    TableIconScale,
    /// Автоматический размер колонок.
    AutoSizeColumns,
    /// Политика системных иконок файлов.
    UseSystemFileIcons,
    /// Папки сначала.
    ShowFoldersFirst,
    /// Переходить по симлинкам при смене каталога.
    CdFollowsSymlinks,
    /// Использовать меню в верхней панели macOS.
    UseScreenMenuBar,
    /// Папки при старте (последние/пользовательские).
    StartupFolders,
    /// Пользовательская стартовая папка левой панели.
    LeftCustomFolder,
    /// Пользовательская стартовая папка правой панели.
    RightCustomFolder,
    /// Период проверки изменений каталога.
    RefreshCheckPeriod,
    /// Ожидание после обновления каталога.
    WaitAfterRefresh,
    /// Развёрнут ли диалог прогресса.
    ProgressDialogExpanded,
    /// Закрывать диалог прогресса по завершении.
    ProgressDialogCloseWhenFinished,
    /// Тип темы (predefined/custom/user).
    ThemeType,
    /// Имя/путь текущей темы.
    ThemeName,
    /// Обнаружение сервисов Bonjour.
    EnableBonjourDiscovery,
    /// Открывать просмотрщик при ошибке открытия файла.
    ViewOnError,
    /// Показывать скрытые файлы по FTP.
    ListHiddenFiles,
    /// Совместимость SMB LM.
    SmbLmCompatibility,
    /// Расширенная безопасность SMB.
    SmbUseExtendedSecurity,
    /// Показывать заголовок единственной вкладки.
    ShowTabHeader,
    /// Менять действие drag-and-drop на копирование.
    SetDropActionToCopy,
    /// Таймаут быстрого поиска (секунды).
    QuickSearchTimeout,
    /// Показывать ссылку на родительский каталог.
    ShowParentFolder,
    /// Лексикографическая сортировка файлов.
    FileComparatorUseLexicographicSort,
}

impl MuPreference {
    /// Все настройки в порядке `MuPreference.values()` Java-оригинала.
    pub const ALL: [Self; 58] = [
        Self::CheckForUpdate,
        Self::DateFormat,
        Self::DateSeparator,
        Self::TimeFormat,
        Self::Language,
        Self::FilenameLocale,
        Self::DisplayCompactFileSize,
        Self::ConfirmOnQuit,
        Self::ShowSplashScreen,
        Self::ShowKeyboardHints,
        Self::LookAndFeel,
        Self::CustomLookAndFeels,
        Self::AppearanceMode,
        Self::EnableSystemNotifications,
        Self::PreferredEncodings,
        Self::LogLevel,
        Self::LogBufferSize,
        Self::CustomShell,
        Self::UseCustomShell,
        Self::UseOptionAsMetaKey,
        Self::SmtpServer,
        Self::SmtpPort,
        Self::MailSenderName,
        Self::MailSenderAddress,
        Self::CommandBarVisible,
        Self::CommandBarIconScale,
        Self::StatusBarVisible,
        Self::ToolbarVisible,
        Self::ToolbarIconScale,
        Self::VolumeExcludeRegexp,
        Self::ShowHiddenFiles,
        Self::ShowDsStoreFiles,
        Self::ShowSystemFolders,
        Self::TableIconScale,
        Self::AutoSizeColumns,
        Self::UseSystemFileIcons,
        Self::ShowFoldersFirst,
        Self::CdFollowsSymlinks,
        Self::UseScreenMenuBar,
        Self::StartupFolders,
        Self::LeftCustomFolder,
        Self::RightCustomFolder,
        Self::RefreshCheckPeriod,
        Self::WaitAfterRefresh,
        Self::ProgressDialogExpanded,
        Self::ProgressDialogCloseWhenFinished,
        Self::ThemeType,
        Self::ThemeName,
        Self::EnableBonjourDiscovery,
        Self::ViewOnError,
        Self::ListHiddenFiles,
        Self::SmbLmCompatibility,
        Self::SmbUseExtendedSecurity,
        Self::ShowTabHeader,
        Self::SetDropActionToCopy,
        Self::QuickSearchTimeout,
        Self::ShowParentFolder,
        Self::FileComparatorUseLexicographicSort,
    ];

    /// Возвращает ключ настройки в `preferences.xml` (порт `toString`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::CheckForUpdate => "check_for_updates_on_startup",
            Self::DateFormat => "date_format",
            Self::DateSeparator => "date_separator",
            Self::TimeFormat => "time_format",
            Self::Language => "language",
            Self::FilenameLocale => "filename_locale",
            Self::DisplayCompactFileSize => "display_compact_file_size",
            Self::ConfirmOnQuit => "quit_confirmation",
            Self::ShowSplashScreen => "show_splash_screen",
            Self::ShowKeyboardHints => "show_keyboard_hints",
            Self::LookAndFeel => "lookAndFeel",
            Self::CustomLookAndFeels => "custom_look_and_feels",
            Self::AppearanceMode => "appearance_mode",
            Self::EnableSystemNotifications => "enable_system_notifications",
            Self::PreferredEncodings => "preferred_encodings",
            Self::LogLevel => "log.level",
            Self::LogBufferSize => "log.buffer_size",
            Self::CustomShell => "shell.custom_shell",
            Self::UseCustomShell => "shell.use_custom_shell",
            Self::UseOptionAsMetaKey => "shell.use_option_as_meta_key",
            Self::SmtpServer => "mail.smtp_server",
            Self::SmtpPort => "mail.smtp_port",
            Self::MailSenderName => "mail.sender_name",
            Self::MailSenderAddress => "mail.sender_address",
            Self::CommandBarVisible => "command_bar.visible",
            Self::CommandBarIconScale => "command_bar.icon_scale",
            Self::StatusBarVisible => "status_bar.visible",
            Self::ToolbarVisible => "toolbar.visible",
            Self::ToolbarIconScale => "toolbar.icon_scale",
            Self::VolumeExcludeRegexp => "volume_list.exclude_regexp",
            Self::ShowHiddenFiles => "file_table.show_hidden_files",
            Self::ShowDsStoreFiles => "file_table.show_ds_store_files",
            Self::ShowSystemFolders => "file_table.show_system_folders",
            Self::TableIconScale => "file_table.icon_scale",
            Self::AutoSizeColumns => "file_table.auto_size_columns",
            Self::UseSystemFileIcons => "file_table.use_system_file_icons",
            Self::ShowFoldersFirst => "file_table.show_folders_first",
            Self::CdFollowsSymlinks => "file_table.cd_follows_symlinks",
            Self::UseScreenMenuBar => "macosx.screen_menu_bar",
            Self::StartupFolders => "startup_folder.on_startup",
            Self::LeftCustomFolder => "startup_folder.custom_folders.left",
            Self::RightCustomFolder => "startup_folder.custom_folders.right",
            Self::RefreshCheckPeriod => "auto_refresh.check_period",
            Self::WaitAfterRefresh => "auto_refresh.wait_after_refresh",
            Self::ProgressDialogExpanded => "progress_dialog.expanded",
            Self::ProgressDialogCloseWhenFinished => "progress_dialog.close_when_finished",
            Self::ThemeType => "theme.type",
            Self::ThemeName => "theme.path",
            Self::EnableBonjourDiscovery => "bonjour.discovery_enabled",
            Self::ViewOnError => "view_on_error.enabled",
            Self::ListHiddenFiles => "ftp.list_hidden_files",
            Self::SmbLmCompatibility => "smb.lm_compatibility",
            Self::SmbUseExtendedSecurity => "smb.use_extended_security",
            Self::ShowTabHeader => "file_table.show_single_tab_header",
            Self::SetDropActionToCopy => "change_drop_action_to_copy",
            Self::QuickSearchTimeout => "file_table.quick_search_timeout",
            Self::ShowParentFolder => "file_table.show_parent_folder",
            Self::FileComparatorUseLexicographicSort => "lexicographic_order_of_files",
        }
    }

    /// Возвращает настройку по ключу `label` (порт `MuPreference.getByLabel`).
    ///
    /// Неизвестный ключ даёт `None` (в Java — `null`).
    #[must_use]
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|preference| preference.label() == label)
    }
}

impl fmt::Display for MuPreference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Режим оформления приложения (порт `AppearanceMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppearanceMode {
    /// Всегда светлое оформление (по умолчанию).
    #[default]
    Light,
    /// Всегда тёмное оформление.
    Dark,
    /// Следовать оформлению системы.
    System,
}

impl AppearanceMode {
    /// Значение, сохраняемое в конфигурации (нижний регистр).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }

    /// Разбирает значение настройки (порт `AppearanceMode.fromString`).
    ///
    /// Регистр и пробельные символы `<= U+0020` по краям игнорируются
    /// (как Java `String.trim()` + `equalsIgnoreCase`); неизвестное значение
    /// и пустая строка дают [`AppearanceMode::Light`] (в Java `null` тоже
    /// даёт `Light`, здесь это пустая строка).
    #[must_use]
    pub fn from_config_value(value: &str) -> Self {
        let trimmed = value.trim_matches(|ch: char| ch <= ' ');
        if trimmed.eq_ignore_ascii_case("dark") {
            Self::Dark
        } else if trimmed.eq_ignore_ascii_case("system") {
            Self::System
        } else {
            Self::Light
        }
    }
}

impl fmt::Display for AppearanceMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Политика использования системных иконок файлов (порт `SystemIconsPolicy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemIconsPolicy {
    /// Никогда не использовать системные иконки.
    Never,
    /// Только для приложений (по умолчанию).
    ApplicationsOnly,
    /// Только для папок.
    FoldersOnly,
    /// Всегда использовать системные иконки.
    Always,
}

impl SystemIconsPolicy {
    /// Все значения в порядке `SystemIconsPolicy.values()`.
    pub const ALL: [Self; 4] =
        [Self::Never, Self::ApplicationsOnly, Self::FoldersOnly, Self::Always];

    /// Значение, сохраняемое в конфигурации.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::ApplicationsOnly => "applications",
            Self::FoldersOnly => "folders",
            Self::Always => "always",
        }
    }
}

impl fmt::Display for SystemIconsPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Умолчания настроек (порт констант `DEFAULT_*` из `MuPreferences`).
///
/// Умолчания, зависящие от ОС, вынесены в функции:
/// [`enable_system_notifications`] и выбор пути в [`crate::paths`].
pub mod defaults {
    use mc_runtime::Os;

    /// Умолчание `check_for_updates_on_startup`.
    pub const CHECK_FOR_UPDATE: bool = true;
    /// Умолчание `date_format`.
    pub const DATE_FORMAT: &str = "MM/dd/yy";
    /// Умолчание `date_separator`.
    pub const DATE_SEPARATOR: &str = "/";
    /// Умолчание `time_format`.
    pub const TIME_FORMAT: &str = "hh:mm a";
    /// Умолчание `display_compact_file_size`.
    pub const DISPLAY_COMPACT_FILE_SIZE: bool = true;
    /// Умолчание `quit_confirmation`.
    pub const CONFIRM_ON_QUIT: bool = true;
    /// Умолчание `show_splash_screen`.
    pub const SHOW_SPLASH_SCREEN: bool = true;
    /// Умолчание `show_keyboard_hints`.
    pub const SHOW_KEYBOARD_HINTS: bool = true;
    /// Разделитель списка `custom_look_and_feels`.
    pub const CUSTOM_LOOK_AND_FEELS_SEPARATOR: &str = ";";
    /// Умолчание `appearance_mode`.
    pub const APPEARANCE_MODE: &str = "light";
    /// Умолчание `change_drop_action_to_copy`.
    pub const SET_DROP_ACTION_TO_COPY: bool = true;
    /// Умолчание `lexicographic_order_of_files`.
    pub const FILES_LEXICOGRAPHIC_ORDER: bool = false;
    /// Умолчание `log.level`.
    pub const LOG_LEVEL: &str = "WARNING";
    /// Умолчание `log.buffer_size`.
    pub const LOG_BUFFER_SIZE: i32 = 200;
    /// Умолчание `shell.use_custom_shell`.
    pub const USE_CUSTOM_SHELL: bool = false;
    /// Умолчание `shell.use_option_as_meta_key`.
    pub const USE_OPTION_AS_META_KEY: bool = false;
    /// Умолчание `mail.smtp_port`.
    pub const SMTP_PORT: i32 = 25;
    /// Умолчание `command_bar.visible`.
    pub const COMMAND_BAR_VISIBLE: bool = true;
    /// Умолчание `command_bar.icon_scale`.
    pub const COMMAND_BAR_ICON_SCALE: f32 = 1.0;
    /// Умолчание `status_bar.visible`.
    pub const STATUS_BAR_VISIBLE: bool = true;
    /// Умолчание `toolbar.visible`.
    pub const TOOLBAR_VISIBLE: bool = true;
    /// Умолчание `toolbar.icon_scale`.
    pub const TOOLBAR_ICON_SCALE: f32 = 1.0;
    /// Умолчание `file_table.show_hidden_files`.
    pub const SHOW_HIDDEN_FILES: bool = false;
    /// Умолчание `file_table.show_ds_store_files`.
    pub const SHOW_DS_STORE_FILES: bool = true;
    /// Умолчание `file_table.show_system_folders`.
    pub const SHOW_SYSTEM_FOLDERS: bool = true;
    /// Умолчание `file_table.icon_scale`.
    pub const TABLE_ICON_SCALE: f32 = 1.0;
    /// Умолчание `file_table.auto_size_columns`.
    pub const AUTO_SIZE_COLUMNS: bool = true;
    /// Умолчание `file_table.use_system_file_icons`.
    pub const USE_SYSTEM_FILE_ICONS: &str = "applications";
    /// Умолчание `file_table.show_folders_first`.
    pub const SHOW_FOLDERS_FIRST: bool = true;
    /// Умолчание `file_table.cd_follows_symlinks`.
    pub const CD_FOLLOWS_SYMLINKS: bool = false;
    /// Умолчание `macosx.screen_menu_bar`.
    pub const USE_SCREEN_MENU_BAR: bool = true;
    /// Умолчание `startup_folder.on_startup`.
    pub const STARTUP_FOLDERS: &str = STARTUP_FOLDERS_LAST;
    /// Значение `startup_folder.on_startup` «пользовательские папки».
    pub const STARTUP_FOLDERS_CUSTOM: &str = "customFolders";
    /// Значение `startup_folder.on_startup` «последние папки».
    pub const STARTUP_FOLDERS_LAST: &str = "lastFolders";
    /// Умолчание `auto_refresh.check_period`.
    pub const REFRESH_CHECK_PERIOD: i64 = 3000;
    /// Умолчание `auto_refresh.wait_after_refresh`.
    pub const WAIT_AFTER_REFRESH: i64 = 10_000;
    /// Умолчание `progress_dialog.expanded`.
    pub const PROGRESS_DIALOG_EXPANDED: bool = true;
    /// Умолчание `progress_dialog.close_when_finished`.
    pub const PROGRESS_DIALOG_CLOSE_WHEN_FINISHED: bool = true;
    /// Умолчание `theme.type`.
    pub const THEME_TYPE: &str = THEME_PREDEFINED;
    /// Тип темы «предопределённая».
    pub const THEME_PREDEFINED: &str = "predefined";
    /// Тип темы «пользовательская».
    pub const THEME_CUSTOM: &str = "custom";
    /// Тип темы «из файла пользователя».
    pub const THEME_USER: &str = "user";
    /// Умолчание `theme.path`.
    pub const THEME_NAME: &str = "Native";
    /// Умолчание `bonjour.discovery_enabled`.
    pub const ENABLE_BONJOUR_DISCOVERY: bool = false;
    /// Умолчание `view_on_error.enabled`.
    pub const VIEW_ON_ERROR: bool = false;
    /// Умолчание `ftp.list_hidden_files`.
    pub const LIST_HIDDEN_FILES: bool = false;
    /// Умолчание `smb.lm_compatibility`.
    pub const SMB_LM_COMPATIBILITY: i32 = 0;
    /// Умолчание `smb.use_extended_security`.
    pub const SMB_USE_EXTENDED_SECURITY: bool = false;
    /// Умолчание `file_table.show_single_tab_header`.
    pub const SHOW_TAB_HEADER: bool = false;
    /// Умолчание `file_table.quick_search_timeout`.
    pub const QUICK_SEARCH_TIMEOUT: i32 = 2;
    /// Умолчание `file_table.show_parent_folder`.
    pub const SHOW_PARENT_FOLDER: bool = true;

    /// Умолчание `enable_system_notifications`: включено только на macOS и
    /// Windows (в Java `OsFamily.MAC_OS.isCurrent() || OsFamily.WINDOWS.isCurrent()`).
    #[must_use]
    pub const fn enable_system_notifications(os: Os) -> bool {
        matches!(os, Os::MacOs | Os::Windows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_runtime::Os;

    #[test]
    fn all__len_and_labels__unique() {
        assert_eq!(MuPreference::ALL.len(), 58);
        for (index, preference) in MuPreference::ALL.into_iter().enumerate() {
            assert_eq!(MuPreference::ALL[index], preference);
            assert_eq!(MuPreference::from_label(preference.label()), Some(preference));
            assert_eq!(preference.to_string(), preference.label());
            assert_eq!(preference.label(), preference.to_string());
        }
        for (i, first) in MuPreference::ALL.iter().enumerate() {
            for second in &MuPreference::ALL[i + 1..] {
                assert_ne!(first.label(), second.label());
            }
        }
    }

    #[test]
    fn from_label__unknown__none() {
        assert_eq!(MuPreference::from_label(""), None);
        assert_eq!(MuPreference::from_label("SHOW_HIDDEN_FILES"), None);
        assert_eq!(MuPreference::from_label("file_table.nope"), None);
        assert_eq!(MuPreference::from_label("show_hidden_files"), None);
    }

    #[test]
    fn appearance_mode__from_config_value__parses_and_falls_back() {
        assert_eq!(AppearanceMode::from_config_value("light"), AppearanceMode::Light);
        assert_eq!(AppearanceMode::from_config_value("dark"), AppearanceMode::Dark);
        assert_eq!(AppearanceMode::from_config_value("system"), AppearanceMode::System);
        assert_eq!(AppearanceMode::from_config_value("  DARK\n"), AppearanceMode::Dark);
        assert_eq!(AppearanceMode::from_config_value("SyStEm"), AppearanceMode::System);
        assert_eq!(AppearanceMode::from_config_value(""), AppearanceMode::Light);
        assert_eq!(AppearanceMode::from_config_value("sepia"), AppearanceMode::Light);
        assert_eq!(AppearanceMode::from_config_value("\u{a0}dark"), AppearanceMode::Light);
        assert_eq!(AppearanceMode::default(), AppearanceMode::Light);
    }

    #[test]
    fn appearance_mode__display_and_roundtrip() {
        for mode in [AppearanceMode::Light, AppearanceMode::Dark, AppearanceMode::System] {
            assert_eq!(mode.to_string(), mode.label());
            assert_eq!(AppearanceMode::from_config_value(mode.label()), mode);
            assert_eq!(AppearanceMode::from_config_value(&mode.to_string()), mode);
        }
    }

    #[test]
    fn system_icons_policy__labels__match_java() {
        assert_eq!(
            SystemIconsPolicy::ALL.map(SystemIconsPolicy::label),
            ["never", "applications", "folders", "always"]
        );
        for policy in SystemIconsPolicy::ALL {
            assert_eq!(policy.to_string(), policy.label());
        }
    }

    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn defaults__values__match_java_constants() {
        assert!(defaults::CHECK_FOR_UPDATE);
        assert_eq!(defaults::DATE_FORMAT, "MM/dd/yy");
        assert_eq!(defaults::DATE_SEPARATOR, "/");
        assert_eq!(defaults::TIME_FORMAT, "hh:mm a");
        assert!(defaults::DISPLAY_COMPACT_FILE_SIZE);
        assert!(defaults::CONFIRM_ON_QUIT);
        assert!(defaults::SHOW_SPLASH_SCREEN);
        assert!(defaults::SHOW_KEYBOARD_HINTS);
        assert_eq!(defaults::CUSTOM_LOOK_AND_FEELS_SEPARATOR, ";");
        assert_eq!(defaults::APPEARANCE_MODE, AppearanceMode::Light.label());
        assert!(defaults::SET_DROP_ACTION_TO_COPY);
        assert!(!defaults::FILES_LEXICOGRAPHIC_ORDER);
        assert_eq!(defaults::LOG_LEVEL, "WARNING");
        assert_eq!(defaults::LOG_BUFFER_SIZE, 200);
        assert!(!defaults::USE_CUSTOM_SHELL);
        assert!(!defaults::USE_OPTION_AS_META_KEY);
        assert_eq!(defaults::SMTP_PORT, 25);
        assert!(defaults::COMMAND_BAR_VISIBLE);
        assert_eq!(defaults::COMMAND_BAR_ICON_SCALE, 1.0);
        assert!(defaults::STATUS_BAR_VISIBLE);
        assert!(defaults::TOOLBAR_VISIBLE);
        assert_eq!(defaults::TOOLBAR_ICON_SCALE, 1.0);
        assert!(!defaults::SHOW_HIDDEN_FILES);
        assert!(defaults::SHOW_DS_STORE_FILES);
        assert!(defaults::SHOW_SYSTEM_FOLDERS);
        assert_eq!(defaults::TABLE_ICON_SCALE, 1.0);
        assert!(defaults::AUTO_SIZE_COLUMNS);
        assert_eq!(defaults::USE_SYSTEM_FILE_ICONS, SystemIconsPolicy::ApplicationsOnly.label());
        assert!(defaults::SHOW_FOLDERS_FIRST);
        assert!(!defaults::CD_FOLLOWS_SYMLINKS);
        assert!(defaults::USE_SCREEN_MENU_BAR);
        assert_eq!(defaults::STARTUP_FOLDERS, "lastFolders");
        assert_eq!(defaults::STARTUP_FOLDERS_CUSTOM, "customFolders");
        assert_eq!(defaults::STARTUP_FOLDERS_LAST, "lastFolders");
        assert_eq!(defaults::REFRESH_CHECK_PERIOD, 3000);
        assert_eq!(defaults::WAIT_AFTER_REFRESH, 10_000);
        assert!(defaults::PROGRESS_DIALOG_EXPANDED);
        assert!(defaults::PROGRESS_DIALOG_CLOSE_WHEN_FINISHED);
        assert_eq!(defaults::THEME_TYPE, "predefined");
        assert_eq!(defaults::THEME_PREDEFINED, "predefined");
        assert_eq!(defaults::THEME_CUSTOM, "custom");
        assert_eq!(defaults::THEME_USER, "user");
        assert_eq!(defaults::THEME_NAME, "Native");
        assert!(!defaults::ENABLE_BONJOUR_DISCOVERY);
        assert!(!defaults::VIEW_ON_ERROR);
        assert!(!defaults::LIST_HIDDEN_FILES);
        assert_eq!(defaults::SMB_LM_COMPATIBILITY, 0);
        assert!(!defaults::SMB_USE_EXTENDED_SECURITY);
        assert!(!defaults::SHOW_TAB_HEADER);
        assert_eq!(defaults::QUICK_SEARCH_TIMEOUT, 2);
        assert!(defaults::SHOW_PARENT_FOLDER);
    }

    #[test]
    fn defaults__enable_system_notifications__mac_and_windows_only() {
        assert!(defaults::enable_system_notifications(Os::MacOs));
        assert!(defaults::enable_system_notifications(Os::Windows));
        assert!(!defaults::enable_system_notifications(Os::Linux));
        assert!(!defaults::enable_system_notifications(Os::Bsd));
        assert!(!defaults::enable_system_notifications(Os::Other));
    }
}
