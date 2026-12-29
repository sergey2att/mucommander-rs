//! Тестовый [`crate::probe::SystemProbe`] с подставленными переменными
//! окружения, доступными командами и выводом команд.

use std::collections::{BTreeMap, BTreeSet};

use crate::probe::SystemProbe;

/// Настраиваемый опрос окружения для unit/fixture-тестов.
#[derive(Debug, Default, Clone)]
pub struct MockProbe {
    env: BTreeMap<String, String>,
    commands: BTreeSet<String>,
    outputs: BTreeMap<(String, Vec<String>), Option<String>>,
}

impl MockProbe {
    /// Устанавливает переменную окружения (строитель).
    #[must_use]
    pub(crate) fn env(mut self, name: &str, value: impl Into<String>) -> Self {
        self.env.insert(name.to_owned(), value.into());
        self
    }

    /// Помечает команду доступной в `PATH` (строитель).
    #[must_use]
    pub(crate) fn command(mut self, command: &str) -> Self {
        self.commands.insert(command.to_owned());
        self
    }

    /// Задаёт вывод команды с аргументами (строитель).
    #[must_use]
    pub(crate) fn command_output(
        mut self,
        command: &str,
        args: &[&str],
        output: Option<&str>,
    ) -> Self {
        self.outputs.insert(
            (command.to_owned(), args.iter().map(|arg| (*arg).to_owned()).collect()),
            output.map(str::to_owned),
        );
        self
    }
}

impl SystemProbe for MockProbe {
    fn env(&self, name: &str) -> Option<String> {
        self.env.get(name).cloned()
    }

    fn command_exists(&self, command: &str) -> bool {
        self.commands.contains(command)
    }

    fn command_output(&self, command: &str, args: &[&str]) -> Option<String> {
        let key = (command.to_owned(), args.iter().map(|arg| (*arg).to_owned()).collect());
        self.outputs.get(&key).cloned().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_probe__builders__expose_configured_values() {
        let probe = MockProbe::default()
            .env("A", "1")
            .command("tool")
            .command_output("tool", &["x"], Some("out"))
            .command_output("tool", &["y"], None);
        assert_eq!(SystemProbe::env(&probe, "A").as_deref(), Some("1"));
        assert_eq!(SystemProbe::env(&probe, "B"), None);
        assert!(SystemProbe::command_exists(&probe, "tool"));
        assert!(!SystemProbe::command_exists(&probe, "missing"));
        assert_eq!(SystemProbe::command_output(&probe, "tool", &["x"]).as_deref(), Some("out"));
        assert_eq!(SystemProbe::command_output(&probe, "tool", &["y"]), None);
        assert_eq!(SystemProbe::command_output(&probe, "tool", &["z"]), None);
    }
}
