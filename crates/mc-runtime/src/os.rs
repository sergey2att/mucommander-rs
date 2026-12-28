//! Семейство операционной системы (порт `OsFamily`).
//!
//! Исходный `OsFamily` различал одиннадцать семейств; в порте они сведены к
//! пяти вариантам [`Os`]: `Linux`, `MacOs`, `Windows`, `Bsd`, `Other`.
//! Имена разбираются как значения JVM-свойства `os.name`, `uname -s` и
//! `std::env::consts::OS` (`Windows 11`, `Mac OS X`, `macos`, `FreeBSD`, …).

use std::fmt;

/// Семейство операционной системы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Os {
    /// Linux (включая производные вроде Android).
    Linux,
    /// macOS (в исходнике — `MAC_OS`, в JVM `os.name` — `Mac OS X`).
    MacOs,
    /// Windows.
    Windows,
    /// BSD-семейство (FreeBSD, OpenBSD, NetBSD, `DragonFly`).
    Bsd,
    /// Неизвестное или неподдерживаемое семейство.
    Other,
}

impl Os {
    /// Возвращает семейство ОС, на которой собран и запущен процесс.
    ///
    /// Определяется по `std::env::consts::OS`, без запуска внешних команд.
    #[must_use]
    pub fn current() -> Self {
        Self::parse(std::env::consts::OS)
    }

    /// Разбирает имя семейства ОС без учёта регистра.
    ///
    /// Понимает значения `std::env::consts::OS` (`macos`, `linux`, `windows`,
    /// `freebsd`, …), JVM-свойство `os.name` (`Mac OS X`, `Windows 10`) и
    /// вывод `uname -s` (`Darwin`, `SunOS`). Всё неопознанное — [`Os::Other`].
    #[must_use]
    pub fn parse(name: &str) -> Self {
        let lower = name.trim().to_ascii_lowercase();
        if lower.starts_with("windows") {
            Self::Windows
        } else if lower == "macos" || lower.starts_with("mac os") || lower.starts_with("darwin") {
            Self::MacOs
        } else if lower.starts_with("linux") {
            Self::Linux
        } else if ["freebsd", "openbsd", "netbsd", "dragonfly"]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
        {
            Self::Bsd
        } else {
            Self::Other
        }
    }

    /// Возвращает `true`, если семейство UNIX-подобное.
    ///
    /// Как и в Java-оригинале, `Other` считается UNIX-подобным: большинство
    /// неизвестных ОС — Unix-производные, а Windows и OS/2 — нет.
    #[must_use]
    pub const fn is_unix_based(self) -> bool {
        !matches!(self, Self::Windows)
    }
}

impl fmt::Display for Os {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Linux => "Linux",
            Self::MacOs => "macOS",
            Self::Windows => "Windows",
            Self::Bsd => "BSD",
            Self::Other => "Other",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse__windows_names__windows() {
        assert_eq!(Os::parse("Windows 10"), Os::Windows);
        assert_eq!(Os::parse("Windows 11"), Os::Windows);
        assert_eq!(Os::parse("windows"), Os::Windows);
    }

    #[test]
    fn parse__mac_names__macos() {
        assert_eq!(Os::parse("Mac OS X"), Os::MacOs);
        assert_eq!(Os::parse("macos"), Os::MacOs);
        assert_eq!(Os::parse("Darwin"), Os::MacOs);
        assert_eq!(Os::parse("  MACOS  "), Os::MacOs);
    }

    #[test]
    fn parse__linux_names__linux() {
        assert_eq!(Os::parse("Linux"), Os::Linux);
        assert_eq!(Os::parse("linux"), Os::Linux);
    }

    #[test]
    fn parse__bsd_names__bsd() {
        for name in ["FreeBSD", "OpenBSD", "NetBSD", "DragonFly"] {
            assert_eq!(Os::parse(name), Os::Bsd, "{name}");
        }
    }

    #[test]
    fn parse__unknown_names__other() {
        for name in ["", "Solaris", "SunOS", "Haiku", "OS/2", "OpenVMS", "AIX"] {
            assert_eq!(Os::parse(name), Os::Other, "{name}");
        }
    }

    #[test]
    fn current__compile_time_os__matches_parse() {
        let expected = Os::parse(std::env::consts::OS);
        assert_eq!(Os::current(), expected);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn current__on_macos__macos() {
        assert_eq!(Os::current(), Os::MacOs);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn current__on_linux__linux() {
        assert_eq!(Os::current(), Os::Linux);
    }

    #[test]
    fn is_unix_based__windows_false__others_true() {
        assert!(!Os::Windows.is_unix_based());
        assert!(Os::Linux.is_unix_based());
        assert!(Os::MacOs.is_unix_based());
        assert!(Os::Bsd.is_unix_based());
        assert!(Os::Other.is_unix_based());
    }

    #[test]
    fn display__each_variant__expected_name() {
        assert_eq!(Os::Linux.to_string(), "Linux");
        assert_eq!(Os::MacOs.to_string(), "macOS");
        assert_eq!(Os::Windows.to_string(), "Windows");
        assert_eq!(Os::Bsd.to_string(), "BSD");
        assert_eq!(Os::Other.to_string(), "Other");
    }
}
