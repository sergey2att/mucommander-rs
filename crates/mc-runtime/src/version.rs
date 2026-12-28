//! Версии ОС и их сравнение (порт `OsVersion` и `ComparableRuntimeProperty`).
//!
//! В Java `OsVersion` — enum известных версий Windows и macOS, а сравнение
//! шло по порядку объявления констант. Здесь версия — числовая
//! [`Version`] (major/minor/patch) в паре с семейством [`Os`]: разбор
//! сохраняет patch-компонент и поддерживает версии Linux/BSD, которых в
//! исходном enum не было. Для совместимости с портируемыми проверками
//! оставлены именованные константы вроде [`OsVersion::MAC_OS_10_14`] и
//! методы `is_current_*` с той же семантикой, что у
//! `ComparableRuntimeProperty`.
//!
//! Время жизни текущей версии кэшируется в `OnceLock`: опрос ОС выполняется
//! один раз за процесс.

use std::cmp::Ordering;
use std::fmt;
use std::sync::OnceLock;

use crate::os::Os;
use crate::platform;

/// Числовая версия из трёх компонентов (`major.minor.patch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Version {
    major: u32,
    minor: u32,
    patch: u32,
}

impl Version {
    /// Создаёт версию из компонентов.
    #[must_use]
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self { major, minor, patch }
    }

    /// Возвращает старший компонент версии.
    #[must_use]
    pub const fn major(self) -> u32 {
        self.major
    }

    /// Возвращает средний компонент версии.
    #[must_use]
    pub const fn minor(self) -> u32 {
        self.minor
    }

    /// Возвращает patch-компонент версии.
    #[must_use]
    pub const fn patch(self) -> u32 {
        self.patch
    }

    /// Разбирает версию из начала строки.
    ///
    /// Пропускает ведущий текст до первой цифры (например,
    /// `Microsoft Windows [Version 10.0.22631]` или `Darwin 27.3.0`),
    /// читает до трёх разделённых точкой числовых компонентов и отбрасывает
    /// хвост после цифр (`6.8.0-1018-azure` → `6.8.0`). Отсутствующие minor и
    /// patch равны нулю. Возвращает `None`, если цифр нет или компонент не
    /// помещается в `u32`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        let start = raw.find(|ch: char| ch.is_ascii_digit())?;
        let mut parts = raw[start..].split('.');
        let major = parse_leading_u32(parts.next()?)?;
        let minor = match parts.next() {
            Some(part) => parse_leading_u32(part)?,
            None => 0,
        };
        let patch = match parts.next() {
            Some(part) => parse_leading_u32(part)?,
            None => 0,
        };
        Some(Self { major, minor, patch })
    }
}

fn parse_leading_u32(part: &str) -> Option<u32> {
    let end = part.find(|ch: char| !ch.is_ascii_digit()).unwrap_or(part.len());
    if end == 0 {
        return None;
    }
    part[..end].parse().ok()
}

impl fmt::Display for Version {
    /// Печатает версию, опуская нулевые хвостовые компоненты:
    /// `10.14.0` → `10.14`, `11.0.0` → `11`, `10.14.6` → `10.14.6`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.major)?;
        if self.minor != 0 || self.patch != 0 {
            write!(f, ".{}", self.minor)?;
        }
        if self.patch != 0 {
            write!(f, ".{}", self.patch)?;
        }
        Ok(())
    }
}

/// Версия операционной системы: семейство и числовая версия.
///
/// [`OsVersion::UNKNOWN`] используется, когда версию получить не удалось или
/// семейство не поддерживается. Порядок внутри одного семейства —
/// числовой; между разными семействами он задаётся порядком [`Os`]
/// (`Linux < MacOs < Windows < Bsd < Other`), поэтому сравнивать версии
/// разных ОС осмысленно только на равенство.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OsVersion {
    os: Os,
    version: Option<Version>,
}

impl OsVersion {
    /// Неизвестная версия ОС.
    pub const UNKNOWN: Self = Self { os: Os::Other, version: None };

    /// Windows 7 (NT 6.1).
    pub const WINDOWS_7: Self = Self::new(Os::Windows, 6, 1, 0);
    /// Windows 8 (NT 6.2).
    pub const WINDOWS_8: Self = Self::new(Os::Windows, 6, 2, 0);
    /// Windows 8.1 (NT 6.3).
    pub const WINDOWS_8_1: Self = Self::new(Os::Windows, 6, 3, 0);
    /// Windows 10 (NT 10.0).
    pub const WINDOWS_10: Self = Self::new(Os::Windows, 10, 0, 0);
    /// Windows 11 (NT 10.0, сборка 22000 и выше).
    pub const WINDOWS_11: Self = Self::new(Os::Windows, 10, 0, 22_000);

    /// OS X 10.7 Lion.
    pub const MAC_OS_10_7: Self = Self::new(Os::MacOs, 10, 7, 0);
    /// OS X 10.8 Mountain Lion.
    pub const MAC_OS_10_8: Self = Self::new(Os::MacOs, 10, 8, 0);
    /// OS X 10.9 Mavericks.
    pub const MAC_OS_10_9: Self = Self::new(Os::MacOs, 10, 9, 0);
    /// OS X 10.10 Yosemite.
    pub const MAC_OS_10_10: Self = Self::new(Os::MacOs, 10, 10, 0);
    /// OS X 10.11 El Capitan.
    pub const MAC_OS_10_11: Self = Self::new(Os::MacOs, 10, 11, 0);
    /// macOS 10.12 Sierra.
    pub const MAC_OS_10_12: Self = Self::new(Os::MacOs, 10, 12, 0);
    /// macOS 10.13 High Sierra.
    pub const MAC_OS_10_13: Self = Self::new(Os::MacOs, 10, 13, 0);
    /// macOS 10.14 Mojave.
    pub const MAC_OS_10_14: Self = Self::new(Os::MacOs, 10, 14, 0);
    /// macOS 10.15 Catalina.
    pub const MAC_OS_10_15: Self = Self::new(Os::MacOs, 10, 15, 0);
    /// macOS 11 Big Sur.
    pub const MAC_OS_11: Self = Self::new(Os::MacOs, 11, 0, 0);
    /// macOS 12 Monterey.
    pub const MAC_OS_12: Self = Self::new(Os::MacOs, 12, 0, 0);
    /// macOS 13 Ventura.
    pub const MAC_OS_13: Self = Self::new(Os::MacOs, 13, 0, 0);
    /// macOS 14 Sonoma.
    pub const MAC_OS_14: Self = Self::new(Os::MacOs, 14, 0, 0);
    /// macOS 15 Sequoia.
    pub const MAC_OS_15: Self = Self::new(Os::MacOs, 15, 0, 0);
    /// macOS 26 Tahoe.
    pub const MAC_OS_26: Self = Self::new(Os::MacOs, 26, 0, 0);

    /// Создаёт версию указанного семейства.
    #[must_use]
    pub const fn new(os: Os, major: u32, minor: u32, patch: u32) -> Self {
        Self { os, version: Some(Version::new(major, minor, patch)) }
    }

    /// Возвращает семейство, к которому относится версия.
    #[must_use]
    pub const fn os(self) -> Os {
        self.os
    }

    /// Возвращает числовую версию или `None` для [`OsVersion::UNKNOWN`].
    #[must_use]
    pub const fn version(self) -> Option<Version> {
        self.version
    }

    /// Разбирает строку версии для заданного семейства ОС.
    ///
    /// Для Windows понимает как имена (`Windows 7`, `Windows 11` — как в
    /// `os.name`), так и числовые версии из `ver` (`10.0.22631`). Для
    /// остальных семейств разбирает ведущие числа строки через
    /// [`Version::parse`]. Пустая или нераспознанная строка, а также
    /// [`Os::Other`] дают [`OsVersion::UNKNOWN`].
    #[must_use]
    pub fn parse(os: Os, raw: &str) -> Self {
        let version = match os {
            Os::Other => None,
            Os::Windows => parse_windows(raw),
            Os::Linux | Os::MacOs | Os::Bsd => Version::parse(raw),
        };
        version.map_or(Self::UNKNOWN, |version| Self { os, version: Some(version) })
    }

    /// Возвращает версию ОС текущего процесса.
    ///
    /// Результат опроса ОС кэшируется на время жизни процесса.
    #[must_use]
    pub fn current() -> Self {
        static CURRENT: OnceLock<OsVersion> = OnceLock::new();
        *CURRENT.get_or_init(|| {
            let raw = platform::query_raw_version().unwrap_or_default();
            Self::parse(Os::current(), &raw)
        })
    }

    /// Возвращает `true`, если эта версия совпадает с текущей.
    #[must_use]
    pub fn is_current(self) -> bool {
        self == Self::current()
    }

    /// Возвращает `true`, если текущая версия ниже или равна этой.
    ///
    /// Семантика как у `ComparableRuntimeProperty.isCurrentOrLower()`:
    /// вызывается на пороге, проверяется текущая версия.
    #[must_use]
    pub fn is_current_or_lower(self) -> bool {
        Self::current() <= self
    }

    /// Возвращает `true`, если текущая версия строго ниже этой.
    #[must_use]
    pub fn is_current_lower(self) -> bool {
        Self::current() < self
    }

    /// Возвращает `true`, если текущая версия выше или равна этой.
    #[must_use]
    pub fn is_current_or_higher(self) -> bool {
        Self::current() >= self
    }

    /// Возвращает `true`, если текущая версия строго выше этой.
    #[must_use]
    pub fn is_current_higher(self) -> bool {
        Self::current() > self
    }
}

fn parse_windows(raw: &str) -> Option<Version> {
    let trimmed = raw.trim();
    let Some(rest) = trimmed.strip_prefix("Windows ") else {
        return Version::parse(trimmed);
    };
    match rest.trim() {
        "7" => Some(Version::new(6, 1, 0)),
        "8" => Some(Version::new(6, 2, 0)),
        "8.1" => Some(Version::new(6, 3, 0)),
        "10" => Some(Version::new(10, 0, 0)),
        "11" => Some(Version::new(10, 0, 22_000)),
        other => Version::parse(other),
    }
}

impl Ord for OsVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.version, other.version) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (Some(left), Some(right)) => self.os.cmp(&other.os).then(left.cmp(&right)),
        }
    }
}

impl PartialOrd for OsVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for OsVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(version) = self.version else {
            return f.write_str("Unknown");
        };
        if self.os != Os::Windows {
            return write!(f, "{version}");
        }
        match (version.major, version.minor) {
            (6, 1) => f.write_str("Windows 7"),
            (6, 2) => f.write_str("Windows 8"),
            (6, 3) => f.write_str("Windows 8.1"),
            (10, 0) if version.patch >= 22_000 => f.write_str("Windows 11"),
            (10, 0) => f.write_str("Windows 10"),
            _ => write!(f, "Windows {version}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn version_new__components__stored_and_exposed() {
        let version = Version::new(10, 14, 6);
        assert_eq!(version.major(), 10);
        assert_eq!(version.minor(), 14);
        assert_eq!(version.patch(), 6);
    }

    #[test]
    fn version_parse__numeric_strings__components() {
        assert_eq!(Version::parse("10.14.6"), Some(Version::new(10, 14, 6)));
        assert_eq!(Version::parse("27.3"), Some(Version::new(27, 3, 0)));
        assert_eq!(Version::parse("11"), Some(Version::new(11, 0, 0)));
        assert_eq!(Version::parse("  6.8.0-1018-azure "), Some(Version::new(6, 8, 0)));
        assert_eq!(
            Version::parse("Microsoft Windows [Version 10.0.22631.4317]"),
            Some(Version::new(10, 0, 22631))
        );
        assert_eq!(Version::parse("1.2.3.4"), Some(Version::new(1, 2, 3)));
    }

    #[test]
    fn version_parse__invalid_input__none() {
        assert_eq!(Version::parse(""), None);
        assert_eq!(Version::parse("unknown"), None);
        assert_eq!(Version::parse("1.999999999999999999999"), None);
        assert_eq!(Version::parse("1."), None);
        assert_eq!(Version::parse(".1"), Some(Version::new(1, 0, 0)));
    }

    #[test]
    fn version_display__trailing_zeros__omitted() {
        assert_eq!(Version::new(11, 0, 0).to_string(), "11");
        assert_eq!(Version::new(10, 14, 0).to_string(), "10.14");
        assert_eq!(Version::new(10, 14, 6).to_string(), "10.14.6");
        assert_eq!(Version::new(11, 0, 3).to_string(), "11.0.3");
        assert_eq!(Version::new(0, 0, 0).to_string(), "0");
    }

    #[test]
    fn version_ord__components__numeric_order() {
        assert!(Version::new(10, 14, 6) > Version::new(10, 14, 0));
        assert!(Version::new(10, 14, 0) > Version::new(10, 13, 9));
        assert!(Version::new(11, 0, 0) > Version::new(10, 15, 7));
    }

    #[test]
    fn os_version_new__components__os_and_version() {
        let version = OsVersion::new(Os::Linux, 6, 8, 0);
        assert_eq!(version.os(), Os::Linux);
        assert_eq!(version.version(), Some(Version::new(6, 8, 0)));
        assert_eq!(OsVersion::UNKNOWN.os(), Os::Other);
        assert_eq!(OsVersion::UNKNOWN.version(), None);
    }

    #[test]
    fn os_version_parse__macos_strings__full_version() {
        assert_eq!(OsVersion::parse(Os::MacOs, "10.14.6"), OsVersion::new(Os::MacOs, 10, 14, 6));
        assert_eq!(OsVersion::parse(Os::MacOs, "27.3"), OsVersion::new(Os::MacOs, 27, 3, 0));
    }

    #[test]
    fn os_version_parse__windows_names_and_numbers__nt_versions() {
        assert_eq!(OsVersion::parse(Os::Windows, "Windows 7"), OsVersion::WINDOWS_7);
        assert_eq!(OsVersion::parse(Os::Windows, "Windows 8"), OsVersion::WINDOWS_8);
        assert_eq!(OsVersion::parse(Os::Windows, "Windows 8.1"), OsVersion::WINDOWS_8_1);
        assert_eq!(OsVersion::parse(Os::Windows, "Windows 10"), OsVersion::WINDOWS_10);
        assert_eq!(OsVersion::parse(Os::Windows, "Windows 11"), OsVersion::WINDOWS_11);
        assert_eq!(
            OsVersion::parse(Os::Windows, "Microsoft Windows [Version 10.0.22631.4317]"),
            OsVersion::new(Os::Windows, 10, 0, 22631)
        );
        assert_eq!(
            OsVersion::parse(Os::Windows, "Windows 10.0.19045"),
            OsVersion::new(Os::Windows, 10, 0, 19045)
        );
    }

    #[test]
    fn os_version_parse__linux_and_bsd__components() {
        assert_eq!(
            OsVersion::parse(Os::Linux, "6.8.0-generic"),
            OsVersion::new(Os::Linux, 6, 8, 0)
        );
        assert_eq!(OsVersion::parse(Os::Bsd, "14.1-RELEASE"), OsVersion::new(Os::Bsd, 14, 1, 0));
    }

    #[test]
    fn os_version_parse__other_or_invalid__unknown() {
        assert_eq!(OsVersion::parse(Os::Other, "1.2.3"), OsVersion::UNKNOWN);
        assert_eq!(OsVersion::parse(Os::MacOs, "garbage"), OsVersion::UNKNOWN);
        assert_eq!(OsVersion::parse(Os::Windows, "Windows XP"), OsVersion::UNKNOWN);
        assert_eq!(OsVersion::parse(Os::Linux, ""), OsVersion::UNKNOWN);
    }

    #[test]
    fn os_version_ord__same_family__numeric_order() {
        assert!(OsVersion::MAC_OS_15 > OsVersion::MAC_OS_14);
        assert!(OsVersion::WINDOWS_11 > OsVersion::WINDOWS_10);
        assert!(OsVersion::new(Os::Linux, 6, 8, 1) > OsVersion::new(Os::Linux, 6, 8, 0));
        assert!(OsVersion::MAC_OS_10_14 > OsVersion::UNKNOWN);
        assert_eq!(OsVersion::UNKNOWN.cmp(&OsVersion::UNKNOWN), Ordering::Equal);
    }

    #[test]
    fn os_version_ord__different_families__deterministic_by_os() {
        assert!(OsVersion::new(Os::Linux, 6, 8, 0) < OsVersion::new(Os::MacOs, 1, 0, 0));
        assert!(OsVersion::new(Os::MacOs, 26, 0, 0) < OsVersion::new(Os::Windows, 1, 0, 0));
        assert!(OsVersion::new(Os::Windows, 10, 0, 0) < OsVersion::new(Os::Bsd, 1, 0, 0));
        assert!(OsVersion::new(Os::Bsd, 1, 0, 0) < OsVersion::new(Os::Other, 1, 0, 0));
    }

    #[test]
    fn os_version_display__known_and_unknown__expected_strings() {
        assert_eq!(OsVersion::UNKNOWN.to_string(), "Unknown");
        assert_eq!(OsVersion::MAC_OS_10_14.to_string(), "10.14");
        assert_eq!(OsVersion::MAC_OS_11.to_string(), "11");
        assert_eq!(OsVersion::parse(Os::MacOs, "10.14.6").to_string(), "10.14.6");
        assert_eq!(OsVersion::WINDOWS_7.to_string(), "Windows 7");
        assert_eq!(OsVersion::WINDOWS_8.to_string(), "Windows 8");
        assert_eq!(OsVersion::WINDOWS_8_1.to_string(), "Windows 8.1");
        assert_eq!(OsVersion::WINDOWS_10.to_string(), "Windows 10");
        assert_eq!(OsVersion::WINDOWS_11.to_string(), "Windows 11");
        assert_eq!(OsVersion::new(Os::Windows, 10, 0, 19_045).to_string(), "Windows 10");
        assert_eq!(OsVersion::new(Os::Windows, 10, 0, 22_631).to_string(), "Windows 11");
        assert_eq!(OsVersion::new(Os::Windows, 11, 0, 1).to_string(), "Windows 11.0.1");
    }

    #[test]
    fn os_version_comparisons__current__consistent() {
        let current = OsVersion::current();
        assert!(current.is_current());
        assert!(current.is_current_or_lower());
        assert!(!current.is_current_lower());
        assert!(current.is_current_or_higher());
        assert!(!current.is_current_higher());
    }

    #[test]
    fn os_version_comparisons__injected_thresholds__compare_against_current() {
        let current = OsVersion::current();
        let Some(version) = current.version() else {
            return;
        };
        if current.os() == Os::Other
            || version == Version::new(0, 0, 0)
            || version.major() == u32::MAX
        {
            return;
        }
        let lower = OsVersion::new(current.os(), 0, 0, 0);
        let higher = OsVersion::new(current.os(), version.major() + 1, 0, 0);
        assert!(!lower.is_current());
        assert!(!lower.is_current_or_lower());
        assert!(!lower.is_current_lower());
        assert!(lower.is_current_or_higher());
        assert!(lower.is_current_higher());
        assert!(!higher.is_current());
        assert!(higher.is_current_or_lower());
        assert!(higher.is_current_lower());
        assert!(!higher.is_current_or_higher());
        assert!(!higher.is_current_higher());
    }

    proptest! {
        #[test]
        fn version_parse__generated_components__roundtrip(
            major in 0_u32..1000,
            minor in 0_u32..1000,
            patch in 0_u32..1000,
        ) {
            let version = Version::new(major, minor, patch);
            let raw = format!("{major}.{minor}.{patch}");
            prop_assert_eq!(Version::parse(&raw), Some(version));
            prop_assert_eq!(Version::parse(&version.to_string()), Some(version));
        }

        #[test]
        fn version_ord__generated_components__matches_tuple(
            a in prop::array::uniform3(0_u32..1000),
            b in prop::array::uniform3(0_u32..1000),
        ) {
            let left = Version::new(a[0], a[1], a[2]);
            let right = Version::new(b[0], b[1], b[2]);
            prop_assert_eq!(left.cmp(&right), a.cmp(&b));
        }

        #[test]
        fn version_parse__arbitrary_text__never_panics(raw in ".{0,64}") {
            let _ = Version::parse(&raw);
        }
    }
}
