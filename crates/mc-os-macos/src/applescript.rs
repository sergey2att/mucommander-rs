//! Запуск `AppleScript` через `osascript` (`AppleScript` Java-оригинала).
//!
//! Скрипт передаётся `osascript -s o` на стандартный ввод в UTF-8 (флаг
//! `-s o` печатает ошибки в stdout, как в Java-оригинале); на не-macOS и при
//! ошибке запуска возвращается `false`. В отличие от Java-оригинала
//! (`os-macos` возвращает `UTF-8`, `os-macos-java8` — `MacRoman` на macOS
//! 10.4 и ниже) кодировка всегда UTF-8: поддержка macOS 10.4 не портирована
//! (`docs/BACKLOG.md` #80).

use crate::probe::SystemProbe;

/// Кодировка скриптов `AppleScript` 2.0+ (macOS 10.5+).
pub const UTF8: &str = "UTF-8";

/// Кодировка, в которой скрипт передаётся `osascript`
/// (`AppleScript.getScriptEncoding`).
#[must_use]
pub const fn script_encoding() -> &'static str {
    UTF8
}

/// Выполняет `AppleScript` (`AppleScript.execute`).
///
/// Возвращает `true`, если процесс `osascript` завершился с кодом 0. Если
/// передан `output`, в него добавляется вывод скрипта (в том числе текст
/// ошибки при неуспехе — как в Java-оригинале).
pub fn execute(probe: &dyn SystemProbe, script: &str, output: Option<&mut String>) -> bool {
    let capture = output.is_some();
    let Some(result) = probe.apple_script(script, capture) else {
        return false;
    };
    if let Some(buffer) = output {
        buffer.push_str(&result.output);
    }
    result.success
}

/// Экранирует строку для строкового литерала `AppleScript` (`\` → `\\`,
/// `"` → `\"`).
///
/// Java-оригинал подставляет пути и комментарии в скрипт без экранирования;
/// в порте экранирование добавлено, чтобы кавычки и обратные слэши в именах
/// файлов/комментариях не ломали и не инъецировали скрипт.
#[must_use]
pub fn escape_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::ScriptResult;
    use crate::test_support::MockProbe;

    #[test]
    fn script_encoding__always_utf8__matches_os_macos() {
        assert_eq!(script_encoding(), UTF8);
        assert_eq!(UTF8, "UTF-8");
    }

    #[test]
    fn execute__success_output__appends_and_reports_true() {
        let probe = MockProbe::default().apple_script("count", Some(ScriptResult::ok("6")));
        let mut output = String::from("prefix:");
        assert!(execute(&probe, "count", Some(&mut output)));
        assert_eq!(output, "prefix:6");
        assert_eq!(probe.apple_calls(), vec![("count".to_owned(), true)]);

        assert!(execute(&probe, "count", None));
        assert_eq!(probe.apple_calls()[1], ("count".to_owned(), false));
    }

    #[test]
    fn execute__failure_or_spawn_error__returns_false() {
        let probe = MockProbe::default()
            .apple_script("bad", Some(ScriptResult::failure("syntax error")))
            .apple_script("missing", None);
        let mut output = String::new();
        assert!(!execute(&probe, "bad", Some(&mut output)));
        assert_eq!(output, "syntax error");
        assert!(!execute(&probe, "missing", Some(&mut output)));
        assert_eq!(output, "syntax error");
    }

    #[test]
    fn escape_string__quotes_and_backslashes__are_escaped() {
        assert_eq!(escape_string("plain /tmp/a b.txt"), "plain /tmp/a b.txt");
        assert_eq!(escape_string("a\"b"), "a\\\"b");
        assert_eq!(escape_string("a\\b"), "a\\\\b");
        assert_eq!(escape_string("\"\\"), "\\\"\\\\");
    }
}
