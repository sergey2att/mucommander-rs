//! Тестовый [`crate::probe::SystemProbe`] с подставленными ответами команд,
//! `AppleScript`, корзиной и расширенными атрибутами.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::probe::{CommandOutput, ScriptResult, SystemProbe};

/// Настраиваемый опрос окружения для unit/fixture-тестов.
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct MockProbe {
    macos: bool,
    arm64: bool,
    env: BTreeMap<String, String>,
    outputs: BTreeMap<(String, Vec<String>), Option<CommandOutput>>,
    scripts: BTreeMap<String, Option<ScriptResult>>,
    default_script: Option<ScriptResult>,
    trash_result: bool,
    xattrs: Mutex<BTreeMap<(PathBuf, String), Vec<u8>>>,
    xattr_write_result: bool,
    apple_calls: Mutex<Vec<(String, bool)>>,
    command_calls: Mutex<Vec<(String, Vec<String>)>>,
    trash_calls: Mutex<Vec<PathBuf>>,
    xattr_writes: Mutex<Vec<(PathBuf, String, Vec<u8>)>>,
}

impl Default for MockProbe {
    fn default() -> Self {
        Self {
            macos: true,
            arm64: true,
            env: BTreeMap::new(),
            outputs: BTreeMap::new(),
            scripts: BTreeMap::new(),
            default_script: None,
            trash_result: false,
            xattrs: Mutex::new(BTreeMap::new()),
            xattr_write_result: true,
            apple_calls: Mutex::new(Vec::new()),
            command_calls: Mutex::new(Vec::new()),
            trash_calls: Mutex::new(Vec::new()),
            xattr_writes: Mutex::new(Vec::new()),
        }
    }
}

impl MockProbe {
    /// Задаёт, считается ли окружение macOS (по умолчанию `true`).
    #[must_use]
    pub fn macos(mut self, macos: bool) -> Self {
        self.macos = macos;
        self
    }

    /// Задаёт архитектуру arm64 (по умолчанию `true`).
    #[must_use]
    pub fn arm64(mut self, arm64: bool) -> Self {
        self.arm64 = arm64;
        self
    }

    /// Устанавливает переменную окружения (строитель).
    #[must_use]
    pub fn env(mut self, name: &str, value: impl Into<String>) -> Self {
        self.env.insert(name.to_owned(), value.into());
        self
    }

    /// Задаёт ответ команды с аргументами; `None` — команду не запустить
    /// (`IOException` в Java). Незаданная команда тоже даёт `None`.
    #[must_use]
    pub fn command_output(
        mut self,
        program: &str,
        args: &[&str],
        output: Option<CommandOutput>,
    ) -> Self {
        self.outputs.insert(
            (program.to_owned(), args.iter().map(|arg| (*arg).to_owned()).collect()),
            output,
        );
        self
    }

    /// Задаёт ответ `AppleScript` для точного текста скрипта.
    #[must_use]
    pub fn apple_script(mut self, script: &str, result: Option<ScriptResult>) -> Self {
        self.scripts.insert(script.to_owned(), result);
        self
    }

    /// Задаёт ответ `AppleScript` для незарегистрированных скриптов.
    #[must_use]
    pub fn apple_default(mut self, result: Option<ScriptResult>) -> Self {
        self.default_script = result;
        self
    }

    /// Задаёт результат нативного перемещения в корзину (по умолчанию
    /// `false`).
    #[must_use]
    pub const fn trash_result(mut self, result: bool) -> Self {
        self.trash_result = result;
        self
    }

    /// Задаёт начальное значение расширенного атрибута (строитель).
    #[must_use]
    pub fn xattr(self, path: &Path, name: &str, value: &[u8]) -> Self {
        lock(&self.xattrs).insert((path.to_path_buf(), name.to_owned()), value.to_vec());
        self
    }

    /// Задаёт результат записи xattr (по умолчанию `true`).
    #[must_use]
    pub const fn xattr_write_result(mut self, result: bool) -> Self {
        self.xattr_write_result = result;
        self
    }

    /// Записанные xattr-вызовы `(путь, имя, значение)` в порядке вызова.
    #[must_use]
    pub fn xattr_writes(&self) -> Vec<(PathBuf, String, Vec<u8>)> {
        lock(&self.xattr_writes).clone()
    }

    /// Вызовы `AppleScript` `(скрипт, запрашивался ли вывод)` в порядке вызова.
    #[must_use]
    pub fn apple_calls(&self) -> Vec<(String, bool)> {
        lock(&self.apple_calls).clone()
    }

    /// Запуски команд `(программа, аргументы)` в порядке вызова.
    #[must_use]
    pub fn command_calls(&self) -> Vec<(String, Vec<String>)> {
        lock(&self.command_calls).clone()
    }

    /// Пути, переданные в нативную корзину, в порядке вызова.
    #[must_use]
    pub fn trash_calls(&self) -> Vec<PathBuf> {
        lock(&self.trash_calls).clone()
    }

    /// Текущее значение xattr в хранилище мока.
    #[must_use]
    pub fn xattr_value(&self, path: &Path, name: &str) -> Option<Vec<u8>> {
        lock(&self.xattrs).get(&(path.to_path_buf(), name.to_owned())).cloned()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SystemProbe for MockProbe {
    fn is_macos(&self) -> bool {
        self.macos
    }

    fn is_arm64(&self) -> bool {
        self.arm64
    }

    fn env(&self, name: &str) -> Option<String> {
        self.env.get(name).cloned()
    }

    fn command_output(&self, program: &str, args: &[&str]) -> Option<CommandOutput> {
        let key = (program.to_owned(), args.iter().map(|arg| (*arg).to_owned()).collect());
        lock(&self.command_calls).push(key.clone());
        self.outputs.get(&key).cloned().flatten()
    }

    fn apple_script(&self, script: &str, capture_output: bool) -> Option<ScriptResult> {
        lock(&self.apple_calls).push((script.to_owned(), capture_output));
        self.scripts.get(script).map_or_else(|| self.default_script.clone(), Clone::clone)
    }

    fn trash_file(&self, path: &Path) -> bool {
        lock(&self.trash_calls).push(path.to_path_buf());
        self.trash_result
    }

    fn xattr_read(&self, path: &Path, name: &str) -> Option<Vec<u8>> {
        lock(&self.xattrs).get(&(path.to_path_buf(), name.to_owned())).cloned()
    }

    fn xattr_write(&self, path: &Path, name: &str, value: &[u8]) -> bool {
        lock(&self.xattr_writes).push((path.to_path_buf(), name.to_owned(), value.to_vec()));
        if self.xattr_write_result {
            lock(&self.xattrs).insert((path.to_path_buf(), name.to_owned()), value.to_vec());
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_probe__builders__expose_and_record_values() {
        let path = Path::new("/tmp/mock-file");
        let output =
            CommandOutput { stdout: "out".to_owned(), stderr: String::new(), exit_code: Some(0) };
        let probe = MockProbe::default()
            .macos(false)
            .arm64(false)
            .env("HOME", "/Users/mock")
            .command_output("tool", &["arg"], Some(output.clone()))
            .apple_script("exact", Some(ScriptResult::ok("exact-output")))
            .apple_script("broken", None)
            .apple_default(Some(ScriptResult::ok("default")))
            .trash_result(true)
            .xattr(path, "attr", b"initial")
            .xattr_write_result(false);

        assert!(!probe.is_macos());
        assert!(!probe.is_arm64());
        assert_eq!(SystemProbe::env(&probe, "HOME").as_deref(), Some("/Users/mock"));
        assert_eq!(SystemProbe::env(&probe, "MISSING"), None);
        assert_eq!(SystemProbe::command_output(&probe, "tool", &["arg"]), Some(output));
        assert_eq!(SystemProbe::command_output(&probe, "tool", &["other"]), None);
        assert_eq!(probe.command_calls().len(), 2);

        assert_eq!(
            SystemProbe::apple_script(&probe, "exact", true),
            Some(ScriptResult::ok("exact-output"))
        );
        assert_eq!(SystemProbe::apple_script(&probe, "broken", false), None);
        assert_eq!(
            SystemProbe::apple_script(&probe, "other", true),
            Some(ScriptResult::ok("default"))
        );
        assert_eq!(probe.apple_calls().len(), 3);

        assert!(SystemProbe::trash_file(&probe, path));
        assert_eq!(probe.trash_calls(), vec![path.to_path_buf()]);

        assert_eq!(SystemProbe::xattr_read(&probe, path, "attr"), Some(b"initial".to_vec()));
        assert_eq!(SystemProbe::xattr_read(&probe, path, "missing"), None);
        assert!(!SystemProbe::xattr_write(&probe, path, "attr", b"next"));
        assert_eq!(probe.xattr_value(path, "attr"), Some(b"initial".to_vec()));
        assert_eq!(
            probe.xattr_writes(),
            vec![(path.to_path_buf(), "attr".to_owned(), b"next".to_vec())]
        );

        // Без заданного apple_default незарегистрированный скрипт — None.
        let empty = MockProbe::default();
        assert!(empty.is_macos());
        assert!(empty.is_arm64());
        assert_eq!(SystemProbe::apple_script(&empty, "unknown", true), None);
        assert!(SystemProbe::xattr_write(&empty, path, "attr", b"v"));
        assert_eq!(empty.xattr_value(path, "attr"), Some(b"v".to_vec()));
    }
}
