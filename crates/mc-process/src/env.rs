//! Окружение дочернего процесса (`ProcessBuilder.environment()`).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::process::Command;

/// Окружение дочернего процесса.
///
/// По умолчанию наследуется окружение родителя (как `ProcessBuilder` в Java).
/// [`ProcessEnv::empty`] очищает окружение целиком (`environment().clear()`),
/// [`ProcessEnv::with`] добавляет или переопределяет переменную,
/// [`ProcessEnv::without`] удаляет (в том числе унаследованную).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessEnv {
    inherit: bool,
    set: BTreeMap<OsString, OsString>,
    removed: BTreeSet<OsString>,
}

impl ProcessEnv {
    /// Окружение родителя без изменений (умолчание).
    #[must_use]
    pub const fn inherit() -> Self {
        Self { inherit: true, set: BTreeMap::new(), removed: BTreeSet::new() }
    }

    /// Пустое окружение: ни одной унаследованной переменной.
    #[must_use]
    pub const fn empty() -> Self {
        Self { inherit: false, set: BTreeMap::new(), removed: BTreeSet::new() }
    }

    /// Устанавливает переменную `key=value` (переопределяет унаследованную и
    /// ранее удалённую).
    #[must_use]
    pub fn with(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        let key = key.into();
        self.removed.remove(&key);
        self.set.insert(key, value.into());
        self
    }

    /// Удаляет переменную из окружения (в том числе унаследованную и ранее
    /// установленную).
    #[must_use]
    pub fn without(mut self, key: impl Into<OsString>) -> Self {
        let key = key.into();
        self.set.remove(&key);
        self.removed.insert(key);
        self
    }

    /// Применяет политику к команде [`Command`].
    pub(crate) fn apply(&self, command: &mut Command) {
        if self.inherit {
            for key in &self.removed {
                command.env_remove(key);
            }
        } else {
            command.env_clear();
        }
        for (key, value) in &self.set {
            command.env(key, value);
        }
    }
}

impl Default for ProcessEnv {
    fn default() -> Self {
        Self::inherit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    fn shell_output(env: &ProcessEnv, script: &str) -> String {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]).stdout(Stdio::piped()).stderr(Stdio::null());
        env.apply(&mut command);
        let output = command.output().expect("run /bin/sh");
        String::from_utf8(output.stdout).expect("utf-8 output")
    }

    fn env_output(env: &ProcessEnv) -> BTreeMap<String, String> {
        let mut command = Command::new("/usr/bin/env");
        command.stdout(Stdio::piped()).stderr(Stdio::null());
        env.apply(&mut command);
        let output = command.output().expect("run /usr/bin/env");
        String::from_utf8(output.stdout)
            .expect("utf-8 output")
            .lines()
            .filter_map(|line| {
                line.split_once('=').map(|(key, value)| (key.to_owned(), value.to_owned()))
            })
            .collect()
    }

    #[test]
    fn default__env__inherits() {
        assert_eq!(ProcessEnv::default(), ProcessEnv::inherit());
        let mut command = Command::new("/bin/true");
        ProcessEnv::default().apply(&mut command);
        assert_eq!(command.get_envs().count(), 0, "inherit must not change env");
    }

    #[test]
    fn with__variable__sets_it_for_child() {
        let env = ProcessEnv::inherit().with("MC_PROCESS_TEST", "value");
        assert_eq!(shell_output(&env, "printf '%s' \"$MC_PROCESS_TEST\""), "value");
    }

    #[test]
    fn with__same_key_twice__last_wins() {
        let env = ProcessEnv::inherit().with("MC_KEY", "one").with("MC_KEY", "two");
        assert_eq!(env_output(&env).get("MC_KEY").map(String::as_str), Some("two"));
    }

    #[test]
    fn without__inherited_variable__removes_it_from_child() {
        assert!(std::env::var_os("PATH").is_some(), "test environment must have PATH");
        let env = ProcessEnv::inherit().without("PATH");
        assert!(!env_output(&env).contains_key("PATH"));
    }

    #[test]
    fn without__after_with__removes_it() {
        let env = ProcessEnv::inherit().with("MC_KEY", "value").without("MC_KEY");
        assert!(!env_output(&env).contains_key("MC_KEY"));
        let mut command = Command::new("/bin/true");
        env.apply(&mut command);
        assert_eq!(
            command.get_envs().collect::<Vec<_>>(),
            vec![(std::ffi::OsStr::new("MC_KEY"), None)]
        );
    }

    #[test]
    fn with__after_without__re_adds_it() {
        let env = ProcessEnv::inherit().without("MC_KEY").with("MC_KEY", "back");
        let mut command = Command::new("/bin/true");
        env.apply(&mut command);
        assert_eq!(
            command.get_envs().collect::<Vec<_>>(),
            vec![(std::ffi::OsStr::new("MC_KEY"), Some(std::ffi::OsStr::new("back")))]
        );
    }

    #[test]
    fn empty__environment__clears_inherited_variables() {
        let env = ProcessEnv::empty();
        assert!(env_output(&env).is_empty(), "empty env must not pass any variable");
    }

    #[test]
    fn empty__with_variable__passes_only_it() {
        let env = ProcessEnv::empty().with("MC_ONLY", "1");
        let vars = env_output(&env);
        assert_eq!(vars.len(), 1);
        assert_eq!(vars.get("MC_ONLY").map(String::as_str), Some("1"));
    }
}
