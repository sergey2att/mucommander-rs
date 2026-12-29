//! Реестр команд порта muCommander — порт `mucommander-command` (этап 8.1).
//!
//! Крейт переносит:
//!
//! - [`command`] — [`Command`] и [`CommandType`]: разбор строки команды на
//!   токены (кавычки, экранирование, пробелы) и подстановка ключевых слов
//!   `$f`, `$n`, `$e`, `$b`, `$p`, `$j`, признак
//!   [`Command::has_selected_file_keyword`], отображаемое имя, сравнение в
//!   порядке Java;
//! - [`builder`] — трейты [`CommandBuilder`] и [`AssociationBuilder`] для
//!   чтения/записи списков команд и ассоциаций;
//! - [`association`] — [`AssociationFilter`] (маска имени, скрытость/симлинк,
//!   права пользователя — бывший `PermissionsFileFilter`, конъюнкция),
//!   [`CommandAssociation`] и [`AssociationWriter`] (`associations.xml`);
//! - [`xml`] — [`CommandReader`] (устаревший `commands.xml`) и
//!   [`AssociationReader`] (`associations.xml`) с минимальным XML-парсером;
//! - [`registry`] — [`CommandRegistry`] (бывший статический `CommandManager`):
//!   команды по alias, default-команда `open`, пользовательские/системные
//!   ассоциации, загрузка/запись `commands.yaml` (с fallback на
//!   `commands.xml`) и `associations.xml` через бэкап-файлы;
//! - [`context`] — [`CommandContext`]: выбранные файлы, базовый каталог,
//!   `cwd` для `$j`;
//! - [`executor`] — [`CommandExecutor`] и [`CommandInvocation`]: выбор
//!   команды и подготовка argv/рабочего каталога (запуск процесса —
//!   `mc-process`, этап 8.2);
//! - [`error`] — [`CommandError`].
//!
//! [`xml`] и [`yaml`] — внутренние парсеры конфигов; YAML-подмножество
//! описано в документации модуля `yaml`.
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md`):
//!
//! - нет глобального статического состояния: [`CommandRegistry`] создаётся с
//!   каталогом настроек, переопределения путей и `cwd` передаются явно;
//! - Swing-иконка команды не портирована (GUI-фаза 11);
//! - `CommandException` заменён [`CommandError`]; ошибки разбора YAML/XML
//!   возвращаются как ошибки, а не `NullPointerException`;
//! - `AssociationFilter` — перечисление вместо `FileFilter` с
//!   `instanceof`-сериализацией; квирк инверсии `hidden`/`symlink` Java
//!   сохранён и зафиксирован в бэклоге;
//! - `write_associations` действительно записывает изменённые ассоциации
//!   (в Java флаг изменённости никогда не выставлялся);
//! - YAML-подмножество уже snakeyaml: без fold-скаляров и flow-коллекций с
//!   элементами; запись длинных строк не переносится по 80 колонкам.
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod association;
pub mod builder;
pub mod command;
pub mod context;
pub mod error;
pub mod executor;
pub mod registry;
pub(crate) mod xml;
pub(crate) mod yaml;

#[cfg(test)]
mod fixture_tests;

pub use association::{AssociationFilter, AssociationWriter, CommandAssociation};
pub use builder::{AssociationBuilder, CommandBuilder};
pub use command::{Command, CommandType};
pub use context::CommandContext;
pub use error::CommandError;
pub use executor::{CommandExecutor, CommandInvocation};
pub use registry::{
    CMD_OPENER_ALIAS, CommandFileFormat, CommandRegistry, DEFAULT_ASSOCIATION_FILE_NAME,
    DEFAULT_COMMANDS_FILE_NAME_XML, DEFAULT_COMMANDS_FILE_NAME_YAML, EDITOR_ALIAS,
    EXE_OPENER_ALIAS, FILE_MANAGER_ALIAS, FILE_OPENER_ALIAS, RUN_AS_EXECUTABLE_ALIAS,
    URL_OPENER_ALIAS, VIEWER_ALIAS, run_as_executable_command,
};
pub use xml::{AssociationReader, CommandReader};
