//! Подготовка выполнения команды (`CommandExecutor`, `CommandInvocation`).
//!
//! Java-оригинал запускает команды через `ProcessRunner.execute(command,
//! getTokens(files), baseFolder)`. Фактический запуск внешних процессов —
//! этап 8.2 (`mc-process`), поэтому здесь «исполнитель» готовит вызов:
//! выбирает команду по файлу или alias, проверяет условие
//! `hasSelectedFileKeyword() && нет выбранных файлов` и строит
//! [`CommandInvocation`] (argv и рабочий каталог).
//!
//! Отличия от Java-оригинала:
//!
//! - нет асинхронного `CompletionStage` и мониторинга потоков процесса —
//!   это `mc-process`;
//! - пустой выбор файлов не приводит к исключению: команда без файловых
//!   ключевых слов выполняется, с файловыми — [`CommandError::NoSelectedFiles`]
//!   (в `CommandAction` Java такая команда молча пропускалась).

use mc_vfs::FileHandle;

use crate::command::Command;
use crate::context::CommandContext;
use crate::error::CommandError;
use crate::registry::CommandRegistry;

/// Подготовленный вызов внешней команды: argv и рабочий каталог.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandInvocation {
    argv: Vec<String>,
    working_directory: Option<FileHandle>,
}

impl CommandInvocation {
    /// Аргументы команды (argv[0] — исполняемый файл/команда).
    #[must_use]
    pub fn argv(&self) -> &[String] {
        &self.argv
    }

    /// Рабочий каталог процесса, если задан.
    #[must_use]
    pub const fn working_directory(&self) -> Option<&FileHandle> {
        self.working_directory.as_ref()
    }

    /// Разбирает вызов на части (argv и рабочий каталог).
    #[must_use]
    pub fn into_parts(self) -> (Vec<String>, Option<FileHandle>) {
        (self.argv, self.working_directory)
    }
}

/// Исполнитель команд: связывает реестр и контекст.
#[derive(Debug)]
pub struct CommandExecutor<'a> {
    registry: &'a CommandRegistry,
    context: &'a CommandContext,
}

impl<'a> CommandExecutor<'a> {
    /// Создаёт исполнитель над реестром и контекстом.
    #[must_use]
    pub const fn new(registry: &'a CommandRegistry, context: &'a CommandContext) -> Self {
        Self { registry, context }
    }

    /// Готовит вызов команды для текущего выделения (`CommandAction`):
    /// проверяет, что команде с файловыми ключевыми словами есть что
    /// подставлять, и подставляет выбранные файлы/`cwd`/базовый каталог.
    ///
    /// # Errors
    ///
    /// [`CommandError::NoSelectedFiles`], если команда использует ключевые
    /// слова файла, а выделение пусто.
    pub fn invocation_for_command(
        &self,
        command: &Command,
    ) -> Result<CommandInvocation, CommandError> {
        if command.has_selected_file_keyword() && !self.context.has_selected_files() {
            return Err(CommandError::NoSelectedFiles(command.alias().to_owned()));
        }
        let argv = command.tokens_for_files(self.context.selected_files(), self.context.cwd());
        Ok(CommandInvocation { argv, working_directory: self.context.base_folder().cloned() })
    }

    /// Готовит вызов команды по alias (`getCommandForAlias`, например
    /// `openURL`/`view`/`edit`); `Ok(None)`, если команда не
    /// зарегистрирована.
    ///
    /// # Errors
    ///
    /// [`CommandError::NoSelectedFiles`] для команды с файловыми ключевыми
    /// словами при пустом выделении.
    pub fn invocation_for_alias(
        &self,
        alias: &str,
    ) -> Result<Option<CommandInvocation>, CommandError> {
        let Some(command) = self.registry.get_command_for_alias(alias) else {
            return Ok(None);
        };
        self.invocation_for_command(command).map(Some)
    }

    /// Готовит вызов команды, ассоциированной с файлом (`CommandOpen`):
    /// подстановка по одному файлу, рабочий каталог — сам файл (как
    /// `ProcessRunner.executeAsync(tokens, file)`).
    ///
    /// # Errors
    ///
    /// Ошибка подготовки вызова (в текущей реализации не возникает).
    pub fn invocation_for_file(
        &self,
        file: &FileHandle,
        allow_default: bool,
    ) -> Result<Option<CommandInvocation>, CommandError> {
        let Some(command) = self.registry.get_command_for_file(file, allow_default) else {
            return Ok(None);
        };
        let argv = command.tokens_for_file(file, self.context.cwd());
        Ok(Some(CommandInvocation { argv, working_directory: Some(file.clone()) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::association::AssociationFilter;
    use crate::command::CommandType;
    use crate::context::CommandContext;
    use mc_vfs::{DummyFile, FileSet, FileUrl, SchemeRegistry};
    use std::sync::Arc;

    fn dummy(location: &str) -> FileHandle {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(location, &registry).expect("url");
        FileHandle::new(Arc::new(DummyFile::new(url)))
    }

    #[test]
    fn invocation_for_command__selected_files__substitutes_and_sets_base_folder() {
        let base = dummy("unknown://host/dir");
        let first = dummy("unknown://host/dir/a.txt");
        let second = dummy("unknown://host/dir/b.txt");
        first.set_parent(Some(base.clone()));
        second.set_parent(Some(base.clone()));
        let mut set = FileSet::new(Some(base.clone()));
        set.add_all(&[first, second]);
        let context = CommandContext::with_file_set("/cwd", set);
        let registry = CommandRegistry::new("/prefs");
        let executor = CommandExecutor::new(&registry, &context);
        let command = Command::new("cmd", "echo $n $e $b $p $j");
        let invocation = executor.invocation_for_command(&command).expect("invocation");
        assert_eq!(
            invocation.argv(),
            [
                "echo",
                "a.txt",
                "b.txt",
                "txt",
                "txt",
                "a",
                "b",
                "unknown://host/dir",
                "unknown://host/dir",
                "/cwd"
            ]
        );
        assert_eq!(invocation.working_directory(), Some(&base));
    }

    #[test]
    fn invocation_for_command__missing_selection__errors_only_for_file_keywords() {
        let context = CommandContext::new("/cwd");
        let registry = CommandRegistry::new("/prefs");
        let executor = CommandExecutor::new(&registry, &context);
        let with_files = Command::new("edit", "edit $f");
        assert!(matches!(
            executor.invocation_for_command(&with_files),
            Err(CommandError::NoSelectedFiles(alias)) if alias == "edit"
        ));
        let without_files = Command::new("cwd", "echo $j");
        let invocation = executor.invocation_for_command(&without_files).expect("ok");
        assert_eq!(invocation.argv(), ["echo", "/cwd"]);
        assert_eq!(invocation.working_directory(), None);
    }

    #[test]
    fn invocation_for_alias__known_and_missing__returns_invocation_or_none() {
        let mut registry = CommandRegistry::new("/prefs");
        registry.register_command(Command::new("view", "view $j"));
        let context = CommandContext::new("/cwd");
        let executor = CommandExecutor::new(&registry, &context);
        let invocation = executor.invocation_for_alias("view").expect("ok").expect("some");
        assert_eq!(invocation.argv(), ["view", "/cwd"]);
        assert!(executor.invocation_for_alias("missing").expect("ok").is_none());
    }

    #[test]
    fn invocation_for_alias__alias_with_file_keyword__needs_selection() {
        let mut registry = CommandRegistry::new("/prefs");
        registry.register_command(Command::new("edit", "edit $f"));
        let context = CommandContext::new("/cwd");
        let executor = CommandExecutor::new(&registry, &context);
        assert!(matches!(
            executor.invocation_for_alias("edit"),
            Err(CommandError::NoSelectedFiles(_))
        ));
    }

    #[test]
    fn invocation_for_file__association_and_default__builds_single_file_call() {
        let mut registry = CommandRegistry::new("/prefs");
        registry.register_default_command(Command::with_type(
            "open",
            "open $f",
            CommandType::System,
        ));
        registry.register_default_command(Command::with_type(
            "view",
            "view $f",
            CommandType::System,
        ));
        registry
            .register_association("view", AssociationFilter::mask(".*\\.txt", true).expect("mask"))
            .expect("assoc");
        let file = dummy("unknown://host/dir/a.txt");
        let context = CommandContext::new("/cwd");
        let executor = CommandExecutor::new(&registry, &context);
        let invocation = executor.invocation_for_file(&file, false).expect("ok").expect("some");
        assert_eq!(invocation.argv(), ["view", "unknown://host/dir/a.txt"]);
        assert_eq!(invocation.working_directory(), Some(&file));

        let bin = dummy("unknown://host/dir/a.bin");
        let invocation =
            executor.invocation_for_file(&bin, false).expect("ok").expect("default open");
        assert_eq!(invocation.argv(), ["open", "unknown://host/dir/a.bin"]);
    }

    #[test]
    fn invocation_for_file__fallback_and_none__match_allow_default() {
        let file = dummy("unknown://host/dir/a.bin");
        let registry = CommandRegistry::new("/prefs");
        let context = CommandContext::new("/cwd");
        let executor = CommandExecutor::new(&registry, &context);
        assert!(executor.invocation_for_file(&file, false).expect("ok").is_none());
        let invocation =
            executor.invocation_for_file(&file, true).expect("ok").expect("execute fallback");
        assert_eq!(invocation.argv(), ["unknown://host/dir/a.bin"]);
    }

    #[test]
    fn invocation__parts__getters_and_into_parts() {
        let file = dummy("unknown://host/dir/a.txt");
        let registry = CommandRegistry::new("/prefs");
        let context = CommandContext::with_file("/cwd", &file);
        let executor = CommandExecutor::new(&registry, &context);
        let command = Command::new("cmd", "$f");
        let invocation = executor.invocation_for_command(&command).expect("ok");
        assert_eq!(invocation.argv(), ["unknown://host/dir/a.txt"]);
        assert_eq!(invocation.working_directory().map(|dir| dir.name()), Some("a.txt"));
        let (argv, working_directory) = invocation.into_parts();
        assert_eq!(argv, ["unknown://host/dir/a.txt"]);
        assert_eq!(working_directory.map(|dir| dir.name().to_owned()), Some("a.txt".to_owned()));
    }
}
