//! Пользовательские настройки muCommander (порт `mucommander-preferences`).
//!
//! Крейт переносит:
//!
//! - [`preference`] — перечисление [`MuPreference`] с метками (ключами
//!   `preferences.xml`) и умолчаниями [`defaults`], а также
//!   [`AppearanceMode`] и [`SystemIconsPolicy`];
//! - [`prefs`] — [`Preferences`], обёртку над [`mc_conf::Configuration`]:
//!   чтение `preferences.xml` с миграцией старых плоских ключей, запись
//!   только известных настроек (остальные отбрасываются, как в
//!   `MuPreferences.write`) через отказоустойчивый бэкап;
//! - [`backup`] — запись через `<файл>~` и выбор резервной копии при чтении
//!   (`BackupOutputStream` / `BackupInputStream`);
//! - [`paths`] — каталог настроек по ОС, миграция `~/.mucommander` в
//!   `XDG_CONFIG_HOME/mucommander`, `preferences.xml`, `snapshot.xml`,
//!   `.credentials`.
//!
//! Отличия от Java-оригинала:
//!
//! - нет статического синглтона `MuConfigurations` и `PlatformManager`:
//!   [`Preferences`] создаётся с явным путём к файлу, а каталог настроек
//!   вычисляется чистыми функциями [`paths`]; окружение читает вызывающий код;
//! - перегрузки `MuPreferencesAPI` разведены по именам: `get_string`
//!   (nullable, как `getVariable(pref)`) и `get_string_or` / `get_integer_or` /
//!   … (как `getVariable(pref, default)` — при отсутствии значения оно
//!   записывается в конфигурацию и шлёт событие);
//! - `AppearanceMode.fromString` называется [`AppearanceMode::from_config_value`]
//!   (в Rust `from_str` обычно возвращает `Result`);
//! - [`Preferences::write`] при ошибке сериализации удаляет частичный файл
//!   `~`, чтобы он не был выбран при следующем чтении; цель при этом не
//!   изменяется.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod backup;
pub mod error;
pub mod paths;
pub mod preference;
pub mod prefs;

pub use error::PrefsError;
pub use paths::{
    CREDENTIALS_FOLDER_NAME, PREFERENCES_FILE_NAME, SNAPSHOT_FILE_NAME, credentials_folder,
    default_preferences_folder, ensure_credentials_folder, ensure_folder, preferences_file,
    prepare_preferences_folder, snapshot_file,
};
pub use preference::{AppearanceMode, MuPreference, SystemIconsPolicy, defaults};
pub use prefs::{Preferences, ROOT_ELEMENT};
