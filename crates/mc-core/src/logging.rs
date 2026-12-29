//! Уровни логирования (`core/utils/MuLogging`).
//!
//! Java-оригинал управляет уровнями Logback и пишет сообщения в
//! `DebugConsoleAppender`. В порте сохранены перечисление уровней, его
//! отображение в `tracing` и чтение/запись настройки `log.level`; подписчик
//! `tracing` и буфер отладочной консоли настраиваются приложением/фазой 11.

use std::fmt;

use mc_prefs::{MuPreference, Preferences, defaults};
use tracing::Level;
use tracing::level_filters::LevelFilter;

/// Уровень логирования (`MuLogging.LogLevel`).
///
/// Порядок вариантов совпадает с Java: меньший индекс — более важное
/// сообщение (`OFF < SEVERE < WARNING < INFO < CONFIG < FINE < FINER < FINEST`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LogLevel {
    /// Логирование отключено.
    Off,
    /// Ошибка (`ERROR`).
    Severe,
    /// Предупреждение (`WARN`).
    Warning,
    /// Информация (`INFO`).
    Info,
    /// Конфигурация — в Logback тоже `INFO`.
    Config,
    /// Отладка (`DEBUG`).
    Fine,
    /// Подробная отладка — в Logback тоже `DEBUG`.
    Finer,
    /// Трассировка (`TRACE`).
    Finest,
}

impl LogLevel {
    /// Все уровни в порядке Java-перечисления.
    pub const ALL: [Self; 8] = [
        Self::Off,
        Self::Severe,
        Self::Warning,
        Self::Info,
        Self::Config,
        Self::Fine,
        Self::Finer,
        Self::Finest,
    ];

    /// Имя уровня как в `LogLevel.name()` / `toString()`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Severe => "SEVERE",
            Self::Warning => "WARNING",
            Self::Info => "INFO",
            Self::Config => "CONFIG",
            Self::Fine => "FINE",
            Self::Finer => "FINER",
            Self::Finest => "FINEST",
        }
    }

    /// Разбирает имя уровня (`LogLevel.valueOf`): регистр учитывается.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.as_str() == name)
    }

    /// Уровень `tracing` (`SEVERE` → `ERROR`, `WARNING` → `WARN`, …).
    ///
    /// `CONFIG` соответствует `INFO`, `FINE`/`FINER` — `DEBUG`; для `OFF`
    /// уровня `tracing` нет (`None`), используйте [`Self::to_level_filter`].
    #[must_use]
    pub const fn to_tracing_level(self) -> Option<Level> {
        match self {
            Self::Off => None,
            Self::Severe => Some(Level::ERROR),
            Self::Warning => Some(Level::WARN),
            Self::Info | Self::Config => Some(Level::INFO),
            Self::Fine | Self::Finer => Some(Level::DEBUG),
            Self::Finest => Some(Level::TRACE),
        }
    }

    /// Максимальный уровень для фильтра `tracing` (`logback` root level).
    #[must_use]
    pub const fn to_level_filter(self) -> LevelFilter {
        match self {
            Self::Off => LevelFilter::OFF,
            Self::Severe => LevelFilter::ERROR,
            Self::Warning => LevelFilter::WARN,
            Self::Info | Self::Config => LevelFilter::INFO,
            Self::Fine | Self::Finer => LevelFilter::DEBUG,
            Self::Finest => LevelFilter::TRACE,
        }
    }

    /// Обратное отображение уровня `tracing` (`LogLevel.valueOf(Level)`).
    ///
    /// Как в Java, `DEBUG` даёт `FINE`, `TRACE` — `FINEST`, а неизвестный
    /// уровень — `OFF`.
    #[must_use]
    pub fn from_tracing_level(level: Level) -> Self {
        if level == Level::ERROR {
            Self::Severe
        } else if level == Level::WARN {
            Self::Warning
        } else if level == Level::INFO {
            Self::Info
        } else if level == Level::DEBUG {
            Self::Fine
        } else if level == Level::TRACE {
            Self::Finest
        } else {
            Self::Off
        }
    }
}

impl fmt::Display for LogLevel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Ошибка разбора уровня логирования из настроек.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LogLevelError {
    /// Сохранённое значение не является именем `LogLevel`.
    UnknownLevel(String),
}

impl fmt::Display for LogLevelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownLevel(value) => write!(formatter, "unknown log level: {value}"),
        }
    }
}

impl std::error::Error for LogLevelError {}

/// Читает уровень логирования из настроек (`MuLogging.getLogLevel`).
///
/// Отсутствующая настройка записывается умолчанием `WARNING`, как
/// `getVariable(LOG_LEVEL, DEFAULT_LOG_LEVEL)` в Java.
///
/// # Errors
///
/// [`LogLevelError::UnknownLevel`], если значение не является именем уровня
/// (в Java `LogLevel.valueOf` бросает `IllegalArgumentException`).
pub fn get_log_level(preferences: &Preferences) -> Result<LogLevel, LogLevelError> {
    let value = preferences.get_string_or(MuPreference::LogLevel, defaults::LOG_LEVEL);
    LogLevel::parse(&value).ok_or(LogLevelError::UnknownLevel(value))
}

/// Записывает уровень логирования в настройки (`MuLogging.setLogLevel`).
///
/// Возвращает `true`, если значение настройки изменилось. Корневой логгер
/// `tracing` настраивает вызывающий код через [`LogLevel::to_level_filter`].
pub fn set_log_level(preferences: &Preferences, level: LogLevel) -> bool {
    preferences.set_string(MuPreference::LogLevel, level.as_str())
}

#[cfg(test)]
mod tests {
    use mc_testkit::TempDir;

    use super::*;

    fn prefs(prefix: &str) -> (TempDir, Preferences) {
        let dir = TempDir::new(prefix).expect("temp dir");
        let preferences = Preferences::new(dir.path().join("preferences.xml")).expect("prefs");
        (dir, preferences)
    }

    #[test]
    fn log_level__names_and_display__match_java_enum() {
        let names: Vec<&str> = LogLevel::ALL.iter().map(|level| level.as_str()).collect();
        assert_eq!(
            names,
            ["OFF", "SEVERE", "WARNING", "INFO", "CONFIG", "FINE", "FINER", "FINEST"]
        );
        for level in LogLevel::ALL {
            assert_eq!(LogLevel::parse(level.as_str()), Some(level));
            assert_eq!(level.to_string(), level.as_str());
        }
        assert_eq!(LogLevel::parse("warning"), None);
        assert_eq!(LogLevel::parse("DEBUG"), None);
        assert_eq!(LogLevel::parse(""), None);
        assert!(LogLevel::Off < LogLevel::Severe);
        assert!(LogLevel::Warning < LogLevel::Finest);
    }

    #[test]
    fn log_level__tracing_mappings__match_java_logback_table() {
        assert_eq!(LogLevel::Off.to_tracing_level(), None);
        assert_eq!(LogLevel::Severe.to_tracing_level(), Some(Level::ERROR));
        assert_eq!(LogLevel::Warning.to_tracing_level(), Some(Level::WARN));
        assert_eq!(LogLevel::Info.to_tracing_level(), Some(Level::INFO));
        assert_eq!(LogLevel::Config.to_tracing_level(), Some(Level::INFO));
        assert_eq!(LogLevel::Fine.to_tracing_level(), Some(Level::DEBUG));
        assert_eq!(LogLevel::Finer.to_tracing_level(), Some(Level::DEBUG));
        assert_eq!(LogLevel::Finest.to_tracing_level(), Some(Level::TRACE));

        assert_eq!(LogLevel::Off.to_level_filter(), LevelFilter::OFF);
        assert_eq!(LogLevel::Severe.to_level_filter(), LevelFilter::ERROR);
        assert_eq!(LogLevel::Warning.to_level_filter(), LevelFilter::WARN);
        assert_eq!(LogLevel::Info.to_level_filter(), LevelFilter::INFO);
        assert_eq!(LogLevel::Config.to_level_filter(), LevelFilter::INFO);
        assert_eq!(LogLevel::Fine.to_level_filter(), LevelFilter::DEBUG);
        assert_eq!(LogLevel::Finer.to_level_filter(), LevelFilter::DEBUG);
        assert_eq!(LogLevel::Finest.to_level_filter(), LevelFilter::TRACE);

        assert_eq!(LogLevel::from_tracing_level(Level::ERROR), LogLevel::Severe);
        assert_eq!(LogLevel::from_tracing_level(Level::WARN), LogLevel::Warning);
        assert_eq!(LogLevel::from_tracing_level(Level::INFO), LogLevel::Info);
        assert_eq!(LogLevel::from_tracing_level(Level::DEBUG), LogLevel::Fine);
        assert_eq!(LogLevel::from_tracing_level(Level::TRACE), LogLevel::Finest);
    }

    #[test]
    fn get_log_level__missing_setting__writes_default_warning() {
        let (_dir, preferences) = prefs("logging-default");
        assert_eq!(get_log_level(&preferences), Ok(LogLevel::Warning));
        assert_eq!(
            preferences.get_string(MuPreference::LogLevel).as_deref(),
            Some(defaults::LOG_LEVEL)
        );
    }

    #[test]
    fn get_log_level__stored_and_invalid_values__parsed_or_error() {
        let (_dir, preferences) = prefs("logging-values");
        preferences.set_string(MuPreference::LogLevel, "DEBUG");
        assert_eq!(
            get_log_level(&preferences),
            Err(LogLevelError::UnknownLevel("DEBUG".to_owned()))
        );
        let error = get_log_level(&preferences).expect_err("invalid");
        assert_eq!(error.to_string(), "unknown log level: DEBUG");
        assert!(std::error::Error::source(&error).is_none());
        preferences.set_string(MuPreference::LogLevel, "FINEST");
        assert_eq!(get_log_level(&preferences), Ok(LogLevel::Finest));
    }

    #[test]
    fn set_log_level__persists_value_and_reports_change() {
        let (_dir, preferences) = prefs("logging-set");
        assert!(set_log_level(&preferences, LogLevel::Fine));
        assert_eq!(preferences.get_string(MuPreference::LogLevel).as_deref(), Some("FINE"));
        assert!(!set_log_level(&preferences, LogLevel::Fine));
        assert_eq!(get_log_level(&preferences), Ok(LogLevel::Fine));
    }
}
