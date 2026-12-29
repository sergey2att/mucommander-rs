//! Тема ОС macOS (`MacAppearance`, `SystemThemeDetector`/`AquaDarkMode`).
//!
//! Java-оригинал меняет `NSApplication.appearance` через Objective-C runtime
//! (`MacAppearance.apply`) и определяет системную тему через
//! `AppleInterfaceStyle` (`jSystemThemeDetector`). В headless-порте
//! реализованы выбор имени оформления `AppKit` и определение эффективной
//! тёмной темы по настройке [`AppearanceMode`] и системному состоянию
//! (`defaults read -g AppleInterfaceStyle`). Нативное применение
//! `NSApplication.appearance` и Swing/Aqua-обходы `AquaDarkMode` не
//! портированы — egui-интерфейс фазы 11 сам применяет тему по
//! [`effective_dark`]/[`resolve_dark`] (`docs/BACKLOG.md` #80).

use mc_prefs::AppearanceMode;
use mc_runtime::OsVersion;

use crate::probe::SystemProbe;

/// Имя светлого оформления `AppKit` (`MacAppearance.AQUA`).
pub const AQUA: &str = "NSAppearanceNameAqua";

/// Имя тёмного оформления `AppKit` (`MacAppearance.DARK_AQUA`).
pub const DARK_AQUA: &str = "NSAppearanceNameDarkAqua";

/// Минимальная версия macOS для смены оформления приложения (10.14,
/// `OsVersion.MAC_OS_10_14`).
pub const MIN_APPEARANCE_VERSION: OsVersion = OsVersion::MAC_OS_10_14;

/// Имя оформления `AppKit` для режима (`MacAppearance.applyOnMainThread`):
/// `None` для [`AppearanceMode::System`] — следовать системной теме.
#[must_use]
pub const fn appearance_name(mode: AppearanceMode) -> Option<&'static str> {
    match mode {
        AppearanceMode::Light => Some(AQUA),
        AppearanceMode::Dark => Some(DARK_AQUA),
        AppearanceMode::System => None,
    }
}

/// Поддерживает ли система смену оформления приложения (macOS 10.14+;
/// проверка `OsVersion.MAC_OS_10_14.isCurrentLower()` в Java).
#[must_use]
pub fn is_appearance_supported(version: OsVersion) -> bool {
    version >= MIN_APPEARANCE_VERSION
}

/// Определяет, включена ли тёмная тема ОС.
///
/// Читает `defaults read -g AppleInterfaceStyle`: ключ со значением `Dark`
/// (без учёта регистра) означает тёмную тему; отсутствие ключа/ошибка —
/// светлую (как `SystemThemeDetector.isDark` для macOS).
#[must_use]
pub fn system_is_dark(probe: &dyn SystemProbe) -> bool {
    probe
        .command_output("defaults", &["read", "-g", "AppleInterfaceStyle"])
        .filter(|output| output.exit_code == Some(0))
        .is_some_and(|output| output.stdout.trim().to_ascii_lowercase().contains("dark"))
}

/// Итоговая тёмная тема приложения по выбранному режиму и состоянию ОС
/// (`AquaDarkMode.isDark` без JVM-свойства).
#[must_use]
pub const fn effective_dark(mode: AppearanceMode, system_dark: bool) -> bool {
    match mode {
        AppearanceMode::Light => false,
        AppearanceMode::Dark => true,
        AppearanceMode::System => system_dark,
    }
}

/// Итоговая тёмная тема приложения с опросом системной темы (для
/// [`AppearanceMode::Light`]/[`AppearanceMode::Dark`] команда не запускается).
#[must_use]
pub fn resolve_dark(mode: AppearanceMode, probe: &dyn SystemProbe) -> bool {
    match mode {
        AppearanceMode::Light => false,
        AppearanceMode::Dark => true,
        AppearanceMode::System => system_is_dark(probe),
    }
}

#[cfg(test)]
mod tests {
    use mc_runtime::Os;

    use super::*;
    use crate::probe::CommandOutput;
    use crate::test_support::MockProbe;

    fn defaults_output(stdout: &str, exit_code: i32) -> MockProbe {
        MockProbe::default().command_output(
            "defaults",
            &["read", "-g", "AppleInterfaceStyle"],
            Some(CommandOutput {
                stdout: stdout.to_owned(),
                stderr: String::new(),
                exit_code: Some(exit_code),
            }),
        )
    }

    #[test]
    fn appearance_name__modes__match_java_constants() {
        assert_eq!(appearance_name(AppearanceMode::Light), Some("NSAppearanceNameAqua"));
        assert_eq!(appearance_name(AppearanceMode::Dark), Some("NSAppearanceNameDarkAqua"));
        assert_eq!(appearance_name(AppearanceMode::System), None);
        assert_eq!(AQUA, "NSAppearanceNameAqua");
        assert_eq!(DARK_AQUA, "NSAppearanceNameDarkAqua");
    }

    #[test]
    fn is_appearance_supported__macos_versions__threshold_is_10_14() {
        assert!(!is_appearance_supported(OsVersion::MAC_OS_10_13));
        assert!(is_appearance_supported(OsVersion::MAC_OS_10_14));
        assert!(is_appearance_supported(OsVersion::MAC_OS_14));
        assert_eq!(MIN_APPEARANCE_VERSION, OsVersion::MAC_OS_10_14);
        assert_eq!(MIN_APPEARANCE_VERSION.os(), Os::MacOs);
    }

    #[test]
    fn system_is_dark__defaults_outputs__parse_dark_key() {
        assert!(system_is_dark(&defaults_output("Dark\n", 0)));
        assert!(system_is_dark(&defaults_output(" dark \n", 0)));
        assert!(!system_is_dark(&defaults_output("Light\n", 0)));
        assert!(!system_is_dark(&defaults_output("", 0)));
        assert!(!system_is_dark(&defaults_output("Dark\n", 1)));
        assert!(!system_is_dark(&MockProbe::default()));
    }

    #[test]
    fn effective_dark__mode_and_system__resolve_expected() {
        assert!(!effective_dark(AppearanceMode::Light, true));
        assert!(effective_dark(AppearanceMode::Dark, false));
        assert!(effective_dark(AppearanceMode::System, true));
        assert!(!effective_dark(AppearanceMode::System, false));
    }

    #[test]
    fn resolve_dark__probe_calls__only_for_system_mode() {
        let dark = defaults_output("Dark\n", 0);
        assert!(resolve_dark(AppearanceMode::System, &dark));
        assert_eq!(dark.command_calls().len(), 1);
        let light = defaults_output("", 1);
        assert!(!resolve_dark(AppearanceMode::Light, &light));
        assert!(resolve_dark(AppearanceMode::Dark, &light));
        // Light/Dark не опрашивают defaults.
        assert!(light.command_calls().is_empty(), "light/dark must not query defaults");
    }
}
