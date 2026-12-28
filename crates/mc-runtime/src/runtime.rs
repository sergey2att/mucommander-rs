//! Архитектура и сведения о среде выполнения (замена `JavaVersion`).
//!
//! `JavaVersion` в оригинале отвечал за ОС-независимые проверки архитектуры
//! JVM (`isAmd64Architecture`/`isArm64Architecture`) и версию Java. В Rust
//! JVM нет, поэтому его место занимает [`RuntimeInfo`]: семейство и версия
//! ОС, архитектура и число доступных ядер.

use std::fmt;
use std::num::NonZeroUsize;

use crate::os::Os;
use crate::version::OsVersion;

/// Архитектура процессора.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Arch {
    /// x86-64 (AMD64/AArch64-независимо: `x86_64`, `amd64`, `x64`).
    X86_64,
    /// ARM64/AArch64 (`aarch64`, `arm64`).
    Arm64,
    /// 32-битный x86 (`x86`, `i386`, `i686`).
    X86,
    /// 32-битный ARM (`arm`, `armv7l`).
    Arm,
    /// Неизвестная архитектура.
    Other,
}

impl Arch {
    /// Возвращает архитектуру, на которой собран и запущен процесс.
    ///
    /// Определяется по `std::env::consts::ARCH`.
    #[must_use]
    pub fn current() -> Self {
        Self::parse(std::env::consts::ARCH)
    }

    /// Разбирает имя архитектуры (`std::env::consts::ARCH`, JVM `os.arch`).
    ///
    /// Неизвестные имена дают [`Arch::Other`].
    #[must_use]
    pub fn parse(name: &str) -> Self {
        match name.trim() {
            "x86_64" | "amd64" | "x64" => Self::X86_64,
            "aarch64" | "arm64" => Self::Arm64,
            "x86" | "i386" | "i686" => Self::X86,
            "arm" | "armv7l" => Self::Arm,
            _ => Self::Other,
        }
    }

    /// Возвращает `true` для x86-64 (порт `JavaVersion.isAmd64Architecture`).
    #[must_use]
    pub const fn is_amd64(self) -> bool {
        matches!(self, Self::X86_64)
    }

    /// Возвращает `true` для ARM64 (порт `JavaVersion.isArm64Architecture`).
    #[must_use]
    pub const fn is_arm64(self) -> bool {
        matches!(self, Self::Arm64)
    }
}

impl fmt::Display for Arch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::X86_64 => "x86_64",
            Self::Arm64 => "aarch64",
            Self::X86 => "x86",
            Self::Arm => "arm",
            Self::Other => "other",
        })
    }
}

/// Сведения о среде выполнения текущего процесса.
///
/// Заменяет `JavaVersion`: версия ОС, архитектура и число ядер. `os_version`
/// может быть [`OsVersion::UNKNOWN`], если ОС не поддерживается или опрос не
/// удался.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeInfo {
    /// Семейство ОС.
    pub os: Os,
    /// Версия ОС.
    pub os_version: OsVersion,
    /// Архитектура процессора.
    pub arch: Arch,
    /// Число доступных процессоров (не меньше 1).
    pub cores: usize,
}

impl RuntimeInfo {
    /// Создаёт описание среды из готовых компонентов.
    #[must_use]
    pub const fn new(os: Os, os_version: OsVersion, arch: Arch, cores: usize) -> Self {
        Self { os, os_version, arch, cores }
    }

    /// Собирает сведения о текущей среде выполнения.
    ///
    /// Версия ОС опрашивается один раз (кэш в [`OsVersion::current`]),
    /// число ядер — `std::thread::available_parallelism()` с запасным
    /// значением 1, если система не сообщила его.
    #[must_use]
    pub fn current() -> Self {
        let cores = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
        Self::new(Os::current(), OsVersion::current(), Arch::current(), cores)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arch_parse__known_aliases__expected_variants() {
        for name in ["x86_64", "amd64", "x64"] {
            assert_eq!(Arch::parse(name), Arch::X86_64, "{name}");
        }
        for name in ["aarch64", "arm64"] {
            assert_eq!(Arch::parse(name), Arch::Arm64, "{name}");
        }
        for name in ["x86", "i386", "i686"] {
            assert_eq!(Arch::parse(name), Arch::X86, "{name}");
        }
        for name in ["arm", "armv7l"] {
            assert_eq!(Arch::parse(name), Arch::Arm, "{name}");
        }
    }

    #[test]
    fn arch_parse__unknown_names__other() {
        assert_eq!(Arch::parse("riscv64"), Arch::Other);
        assert_eq!(Arch::parse(""), Arch::Other);
        assert_eq!(Arch::parse("  wasm32 "), Arch::Other);
    }

    #[test]
    fn arch_current__compile_time_arch__matches_parse() {
        assert_eq!(Arch::current(), Arch::parse(std::env::consts::ARCH));
    }

    #[test]
    fn arch_is_amd64__x86_64_only__true() {
        assert!(Arch::X86_64.is_amd64());
        for arch in [Arch::Arm64, Arch::X86, Arch::Arm, Arch::Other] {
            assert!(!arch.is_amd64(), "{arch}");
        }
    }

    #[test]
    fn arch_is_arm64__arm64_only__true() {
        assert!(Arch::Arm64.is_arm64());
        for arch in [Arch::X86_64, Arch::X86, Arch::Arm, Arch::Other] {
            assert!(!arch.is_arm64(), "{arch}");
        }
    }

    #[test]
    fn arch_display__each_variant__expected_name() {
        assert_eq!(Arch::X86_64.to_string(), "x86_64");
        assert_eq!(Arch::Arm64.to_string(), "aarch64");
        assert_eq!(Arch::X86.to_string(), "x86");
        assert_eq!(Arch::Arm.to_string(), "arm");
        assert_eq!(Arch::Other.to_string(), "other");
    }

    #[test]
    fn runtime_info_new__components__stored() {
        let info = RuntimeInfo::new(Os::Linux, OsVersion::new(Os::Linux, 6, 8, 0), Arch::X86_64, 8);
        assert_eq!(info.os, Os::Linux);
        assert_eq!(info.os_version, OsVersion::new(Os::Linux, 6, 8, 0));
        assert_eq!(info.arch, Arch::X86_64);
        assert_eq!(info.cores, 8);
    }

    #[test]
    fn runtime_info_current__current_process__consistent_and_cached() {
        let first = RuntimeInfo::current();
        let second = RuntimeInfo::current();
        assert_eq!(first, second);
        assert_eq!(first.os, Os::current());
        assert_eq!(first.os_version, OsVersion::current());
        assert_eq!(first.arch, Arch::current());
        assert!(first.cores >= 1);
    }
}
