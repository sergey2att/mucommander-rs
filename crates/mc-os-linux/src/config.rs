//! Чтение настроек GNOME/KDE через внешние команды (`GSettings`,
//! `GConfTool`, `KdeConfig`, `OSCommand` Java-оригинала).
//!
//! Все функции принимают [`SystemProbe`] — тесты подставляют вывод команд без
//! запуска `gsettings`/`gconftool`/`kreadconfig`.

use crate::probe::SystemProbe;

/// Схема `GSettings` для настроек мыши GNOME.
pub const GSETTINGS_MOUSE_PATH: &str = "org.gnome.desktop.peripherals.mouse";
/// Ключ интервала двойного клика в `GSettings`.
pub const GSETTINGS_DOUBLE_CLICK_KEY: &str = "double-click";
/// Ключ интервала двойного клика в `GConf` (`gconftool`).
pub const GCONFTOOL_DOUBLE_CLICK_KEY: &str = "/desktop/gnome/peripherals/mouse/double_click";
/// Ключ интервала двойного клика в KDE (`kreadconfig`).
pub const KDE_DOUBLE_CLICK_KEY: &str = "DoubleClickInterval";

/// Выполняет команду и возвращает stdout; `None`, если запуск не удался.
fn run_command(probe: &dyn SystemProbe, command: &str, args: &[&str]) -> Option<String> {
    let output = probe.command_output(command, args);
    if output.is_none() {
        tracing::debug!(command, ?args, "failed to execute command");
    }
    output
}

/// `OSCommand.runCommand(parser, command, ...)`: убирает из вывода `\n`/`\r`
/// (как Java `replace("\n", "").replace("\r", "")`) и разбирает `i32`.
fn parse_command_int(probe: &dyn SystemProbe, command: &str, args: &[&str]) -> Option<i32> {
    let output = run_command(probe, command, args)?;
    let cleaned = output.replace(['\n', '\r'], "");
    match cleaned.parse::<i32>() {
        Ok(value) => Some(value),
        Err(error) => {
            tracing::debug!(command, %cleaned, %error, "cannot parse command output as integer");
            None
        }
    }
}

/// `GSettings.getIntValue(path, key)`: `gsettings get <path> <key>`.
#[must_use]
pub fn gsettings_get_int(probe: &dyn SystemProbe, path: &str, key: &str) -> Option<i32> {
    parse_command_int(probe, "gsettings", &["get", path, key])
}

/// `GSettings.getMultiClickInterval`: значение
/// `org.gnome.desktop.peripherals.mouse double-click`.
#[must_use]
pub fn gsettings_multi_click_interval(probe: &dyn SystemProbe) -> Option<i32> {
    gsettings_get_int(probe, GSETTINGS_MOUSE_PATH, GSETTINGS_DOUBLE_CLICK_KEY)
}

/// `GConfTool.getIntValue(key)`: `gconftool -g <key>`.
#[must_use]
pub fn gconftool_get_int(probe: &dyn SystemProbe, key: &str) -> Option<i32> {
    parse_command_int(probe, "gconftool", &["-g", key])
}

/// `GConfTool.getMultiClickInterval`: значение ключа
/// `/desktop/gnome/peripherals/mouse/double_click`.
#[must_use]
pub fn gconftool_multi_click_interval(probe: &dyn SystemProbe) -> Option<i32> {
    gconftool_get_int(probe, GCONFTOOL_DOUBLE_CLICK_KEY)
}

/// `KdeConfig.getValue(key)`: `kreadconfig --key <key>`, первая строка
/// обрезается; пустой вывод/ошибка — `None`.
#[must_use]
pub fn kde_config_value(probe: &dyn SystemProbe, key: &str) -> Option<String> {
    let output = run_command(probe, "kreadconfig", &["--key", key])?;
    let line = output.lines().next().unwrap_or("").trim();
    if line.is_empty() { None } else { Some(line.to_owned()) }
}

/// `KdeDesktopAdapter`: `DoubleClickInterval` из KDE-конфигурации, если он
/// разбирается как `i32`.
#[must_use]
pub fn kde_multi_click_interval(probe: &dyn SystemProbe) -> Option<i32> {
    let value = kde_config_value(probe, KDE_DOUBLE_CLICK_KEY)?;
    match value.parse::<i32>() {
        Ok(interval) => Some(interval),
        Err(error) => {
            tracing::debug!(%value, %error, "cannot parse KDE DoubleClickInterval");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::MockProbe;

    #[test]
    fn gsettings__valid_invalid_and_failed__parses_or_none() {
        let probe = MockProbe::default().command_output(
            "gsettings",
            &["get", GSETTINGS_MOUSE_PATH, GSETTINGS_DOUBLE_CLICK_KEY],
            Some("350\n"),
        );
        assert_eq!(
            gsettings_get_int(&probe, GSETTINGS_MOUSE_PATH, GSETTINGS_DOUBLE_CLICK_KEY),
            Some(350)
        );
        assert_eq!(gsettings_multi_click_interval(&probe), Some(350));

        let bad = MockProbe::default().command_output(
            "gsettings",
            &["get", GSETTINGS_MOUSE_PATH, GSETTINGS_DOUBLE_CLICK_KEY],
            Some("uint32 350\n"),
        );
        assert_eq!(gsettings_multi_click_interval(&bad), None);
        let missing = MockProbe::default();
        assert_eq!(gsettings_multi_click_interval(&missing), None);
    }

    #[test]
    fn gconf__valid_invalid_and_failed__parses_or_none() {
        let probe = MockProbe::default().command_output(
            "gconftool",
            &["-g", GCONFTOOL_DOUBLE_CLICK_KEY],
            Some("420\r\n"),
        );
        assert_eq!(gconftool_get_int(&probe, GCONFTOOL_DOUBLE_CLICK_KEY), Some(420));
        assert_eq!(gconftool_multi_click_interval(&probe), Some(420));
        let bad = MockProbe::default().command_output(
            "gconftool",
            &["-g", GCONFTOOL_DOUBLE_CLICK_KEY],
            Some("abc"),
        );
        assert_eq!(gconftool_multi_click_interval(&bad), None);
        assert_eq!(gconftool_multi_click_interval(&MockProbe::default()), None);
    }

    #[test]
    fn kde_config_value__first_line_trimmed_and_empty_or_missing_none() {
        let probe = MockProbe::default().command_output(
            "kreadconfig",
            &["--key", KDE_DOUBLE_CLICK_KEY],
            Some("  600 \nignored\n"),
        );
        assert_eq!(kde_config_value(&probe, KDE_DOUBLE_CLICK_KEY).as_deref(), Some("600"));
        assert_eq!(kde_multi_click_interval(&probe), Some(600));

        let empty = MockProbe::default().command_output(
            "kreadconfig",
            &["--key", KDE_DOUBLE_CLICK_KEY],
            Some(" \n"),
        );
        assert_eq!(kde_config_value(&empty, KDE_DOUBLE_CLICK_KEY), None);
        assert_eq!(kde_multi_click_interval(&empty), None);

        let invalid = MockProbe::default().command_output(
            "kreadconfig",
            &["--key", KDE_DOUBLE_CLICK_KEY],
            Some("fast\n"),
        );
        assert_eq!(kde_multi_click_interval(&invalid), None);
        assert_eq!(kde_config_value(&MockProbe::default(), KDE_DOUBLE_CLICK_KEY), None);

        let empty_output = MockProbe::default().command_output(
            "kreadconfig",
            &["--key", KDE_DOUBLE_CLICK_KEY],
            Some(""),
        );
        assert_eq!(kde_config_value(&empty_output, KDE_DOUBLE_CLICK_KEY), None);
    }
}
