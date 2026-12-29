//! Опрос окружения macOS (`System.getProperty`, `Runtime.exec`, `AppleScript`,
//! корзина и расширенные атрибуты).
//!
//! Абстракция [`SystemProbe`] позволяет тестировать адаптер, корзину и
//! интеграцию с меню без реальных `dscl`/`duti`/`mdfind`/`osascript` и без
//! изменения файловой системы. Реализация [`OsProbe`] обращается к реальной
//! ОС: внешние команды через [`std::process::Command`], корзина — через
//! `mc-sys-macos`, xattr — через `mc-sys-fs`.

use std::env;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use mc_runtime::Os;

/// Потоки и код возврата внешней команды (`Runtime.exec` + `waitFor`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandOutput {
    /// Стандартный вывод (UTF-8 с заменой ошибок).
    pub stdout: String,
    /// Стандартный поток ошибок (UTF-8 с заменой ошибок).
    pub stderr: String,
    /// Код возврата; `None`, если процесс убит сигналом.
    pub exit_code: Option<i32>,
}

/// Результат выполнения `AppleScript` через `osascript`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScriptResult {
    /// Скрипт завершился с кодом 0.
    pub success: bool,
    /// Вывод скрипта с одним снятым завершающим `\n`; пустая строка, если
    /// вывод не запрашивался.
    pub output: String,
}

impl ScriptResult {
    /// Успешный результат с заданным выводом.
    #[must_use]
    pub fn ok(output: impl Into<String>) -> Self {
        Self { success: true, output: output.into() }
    }

    /// Неуспешный результат (`osascript` вернул ненулевой код) с заданным
    /// выводом/текстом ошибки.
    #[must_use]
    pub fn failure(output: impl Into<String>) -> Self {
        Self { success: false, output: output.into() }
    }
}

/// Системные операции macOS, используемые портом `os-macos`.
pub trait SystemProbe: Send + Sync {
    /// Текущая ОС — macOS (`OsFamily.MAC_OS.isCurrent()`).
    fn is_macos(&self) -> bool;

    /// Архитектура процессора — arm64 (`JavaVersion.isArm64Architecture`);
    /// влияет на путь к Homebrew `duti`.
    fn is_arm64(&self) -> bool;

    /// Значение переменной окружения (`System.getenv`).
    fn env(&self, name: &str) -> Option<String>;

    /// Запускает внешнюю команду и возвращает её потоки и код возврата;
    /// `None`, если запуск не удался.
    fn command_output(&self, program: &str, args: &[&str]) -> Option<CommandOutput>;

    /// Выполняет `AppleScript` через `osascript -s o`
    /// (`AppleScript.execute`).
    ///
    /// `None` — скрипт не удалось запустить (не macOS или нет `osascript`);
    /// `Some(result)` — процесс отработал, `success` — код возврата 0.
    /// При `capture_output` в `output` попадает stdout без одного
    /// завершающего `\n` (как в `ScriptOutputListener.processDied`).
    fn apple_script(&self, script: &str, capture_output: bool) -> Option<ScriptResult>;

    /// Перемещает локальный файл в корзину нативно
    /// (`MacFileUtils.moveToTrash` в Java-оригинале).
    fn trash_file(&self, path: &Path) -> bool;

    /// Читает расширенный атрибут файла (`XAttrUtils.read`).
    fn xattr_read(&self, path: &Path, name: &str) -> Option<Vec<u8>>;

    /// Записывает расширенный атрибут файла (`XAttrUtils.write`).
    fn xattr_write(&self, path: &Path, name: &str, value: &[u8]) -> bool;
}

/// Реальный опрос окружения macOS.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsProbe;

impl SystemProbe for OsProbe {
    fn is_macos(&self) -> bool {
        Os::current() == Os::MacOs
    }

    fn is_arm64(&self) -> bool {
        env::consts::ARCH == "aarch64"
    }

    fn env(&self, name: &str) -> Option<String> {
        env::var(name).ok()
    }

    fn command_output(&self, program: &str, args: &[&str]) -> Option<CommandOutput> {
        let output = Command::new(program).args(args).output().ok()?;
        Some(CommandOutput {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            exit_code: output.status.code(),
        })
    }

    fn apple_script(&self, script: &str, capture_output: bool) -> Option<ScriptResult> {
        if !self.is_macos() {
            return None;
        }
        let mut child = Command::new("osascript")
            .args(["-s", "o"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .ok()?;
        {
            let mut stdin = child.stdin.take()?;
            if stdin.write_all(script.as_bytes()).is_err() {
                return None;
            }
        }
        let output = child.wait_with_output().ok()?;
        let mut text = String::new();
        if capture_output {
            text = String::from_utf8_lossy(&output.stdout).into_owned();
            trim_one_trailing_newline(&mut text);
        }
        Some(ScriptResult { success: output.status.success(), output: text })
    }

    fn trash_file(&self, path: &Path) -> bool {
        mc_sys_macos::trash_file(path).is_ok()
    }

    fn xattr_read(&self, path: &Path, name: &str) -> Option<Vec<u8>> {
        mc_sys_fs::get_xattr(path, name).ok()
    }

    fn xattr_write(&self, path: &Path, name: &str, value: &[u8]) -> bool {
        mc_sys_fs::set_xattr(path, name, value).is_ok()
    }
}

/// Снимает один завершающий `\n` (`ScriptOutputListener.processDied`).
fn trim_one_trailing_newline(text: &mut String) {
    if text.ends_with('\n') {
        text.pop();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use mc_testkit::TempDir;

    use super::*;

    #[test]
    fn script_result__constructors__set_success_and_output() {
        assert_eq!(ScriptResult::ok("2"), ScriptResult { success: true, output: "2".to_owned() });
        assert_eq!(
            ScriptResult::failure("boom"),
            ScriptResult { success: false, output: "boom".to_owned() }
        );
        let command = CommandOutput {
            stdout: "out".to_owned(),
            stderr: "err".to_owned(),
            exit_code: Some(3),
        };
        assert_eq!(command.exit_code, Some(3));
        assert_eq!(CommandOutput::default(), CommandOutput::default());
    }

    #[test]
    fn trim_one_trailing_newline__newline__removes_only_one() {
        let mut text = "value\n".to_owned();
        trim_one_trailing_newline(&mut text);
        assert_eq!(text, "value");

        let mut text = "value\n\n".to_owned();
        trim_one_trailing_newline(&mut text);
        assert_eq!(text, "value\n");

        let mut text = "value".to_owned();
        trim_one_trailing_newline(&mut text);
        assert_eq!(text, "value");
    }

    #[test]
    fn os_probe__platform_flags__match_compile_target() {
        let probe = OsProbe;
        assert_eq!(probe.is_macos(), cfg!(target_os = "macos"));
        assert_eq!(probe.is_arm64(), cfg!(target_arch = "aarch64"));
        assert_eq!(probe.env("PATH"), env::var("PATH").ok());
    }

    #[test]
    fn os_probe__command_output__captures_streams_and_exit_code() {
        let probe = OsProbe;
        #[cfg(unix)]
        {
            let output = probe
                .command_output("sh", &["-c", "printf out; printf err >&2; exit 3"])
                .expect("sh output");
            assert_eq!(output.stdout, "out");
            assert_eq!(output.stderr, "err");
            assert_eq!(output.exit_code, Some(3));
        }
        assert!(probe.command_output("/definitely/missing/binary", &[]).is_none());
    }

    #[test]
    fn os_probe__apple_script__runs_on_macos_and_reports_errors() {
        let probe = OsProbe;
        #[cfg(target_os = "macos")]
        {
            let result =
                probe.apple_script("count {\"How\", \"many\"}", true).expect("osascript spawn");
            assert!(result.success);
            assert_eq!(result.output, "2");

            let error = probe.apple_script("blah", true).expect("osascript runs");
            assert!(!error.success);

            let no_output =
                probe.apple_script("count {\"How\", \"many\"}", false).expect("osascript runs");
            assert!(no_output.success);
            assert_eq!(no_output.output, "");
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert!(probe.apple_script("count {\"How\"}", true).is_none());
        }
    }

    #[test]
    fn os_probe__trash_and_xattr__work_on_temp_file() {
        let probe = OsProbe;
        let dir = TempDir::new("os-macos-probe").expect("temp dir");
        let path = dir.path().join("file.txt");
        fs::write(&path, b"data").expect("write");

        let written = probe.xattr_write(&path, "com.mucommander.test.probe", b"bytes");
        assert_eq!(written, cfg!(target_os = "macos"));
        let read = probe.xattr_read(&path, "com.mucommander.test.probe");
        if cfg!(target_os = "macos") {
            assert_eq!(read.as_deref(), Some(&b"bytes"[..]));
        } else {
            assert_eq!(read, None);
        }
        assert_eq!(probe.xattr_read(&path, "com.mucommander.test.missing"), None);
        // Отсутствующий путь: на macOS NSFileManager вернёт ошибку, на
        // остальных платформах сработает заглушка Unsupported.
        assert!(!probe.trash_file(&dir.path().join("missing")));
    }
}
