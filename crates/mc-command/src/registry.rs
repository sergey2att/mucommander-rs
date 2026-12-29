//! Реестр команд и ассоциаций (`CommandManager` Java-оригинала).
//!
//! В Java `CommandManager` — статический класс с глобальным состоянием и
//! путями к файлам настроек. В порте это [`CommandRegistry`]: каталог
//! настроек и переопределения путей передаются явно, глобального состояния
//! нет (по аналогии с `SchemeRegistry`/`ArchiveRegistry`).
//!
//! Состав:
//!
//! - команды по alias, default-команда `open` и её замена при регистрации
//!   другой команды с тем же alias;
//! - пользовательские и системные ассоциации, разрешение команды для файла;
//! - чтение/запись `commands.yaml` и `associations.xml`, fallback на
//!   устаревший `commands.xml` с последующим переводом в YAML;
//! - `CommandBuilder`/`AssociationBuilder` — реестр сам принимает события
//!   читателей (в Java `CommandManager` и `AssociationFactory`).
//!
//! Отличия от Java-оригинала:
//!
//! - `getCommandsFile`/`setCommandFile`/`setAssociationFile` не проверяют
//!   `isBrowsable()` (в Java — `FileNotFoundException` для каталога/архива);
//!   ошибка чтения/записи всё равно вернётся как [`CommandError::Io`];
//! - `set_association_file` реально устанавливает флаг изменённости
//!   ассоциаций (в Java `wereAssociationsModified` никогда не становится
//!   `true`, и `writeAssociations()` всегда пустой) — исправление бага;
//! - `AssociationFactory` слит с реестром: `AssociationBuilder` собирает
//!   фильтры в `AssociationFilter::And` и регистрирует только непустые;
//! - `RUN_AS_EXECUTABLE_COMMAND` — функция [`run_as_executable_command`]
//!   (в Java — статическое поле с изменяемым объектом);
//! - неизменяемые команды/ассоциации не клонируются лишний раз: команды
//!   возвращаются по значению (`Command` дёшев в клонировании).

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use mc_prefs::backup::{BackupWriter, open_reader};
use mc_vfs::{FileHandle, PermissionType};

use crate::association::{AssociationFilter, AssociationWriter, CommandAssociation};
use crate::builder::{AssociationBuilder, CommandBuilder};
use crate::command::{Command, CommandType};
use crate::error::CommandError;
use crate::xml::{AssociationReader, CommandReader};
use crate::yaml::{parse_commands_yaml, write_commands_yaml};

/// Alias системной команды открытия файла (`CommandManager.FILE_OPENER_ALIAS`).
pub const FILE_OPENER_ALIAS: &str = "open";
/// Alias команды открытия URL (`CommandManager.URL_OPENER_ALIAS`).
pub const URL_OPENER_ALIAS: &str = "openURL";
/// Alias команды открытия файлового менеджера (`CommandManager.FILE_MANAGER_ALIAS`).
pub const FILE_MANAGER_ALIAS: &str = "openFM";
/// Alias команды открытия исполняемых файлов (`CommandManager.EXE_OPENER_ALIAS`).
pub const EXE_OPENER_ALIAS: &str = "openEXE";
/// Alias просмотрщика по умолчанию (`CommandManager.VIEWER_ALIAS`).
pub const VIEWER_ALIAS: &str = "view";
/// Alias редактора по умолчанию (`CommandManager.EDITOR_ALIAS`).
pub const EDITOR_ALIAS: &str = "edit";
/// Alias командной оболочки по умолчанию (`CommandManager.CMD_OPENER_ALIAS`).
pub const CMD_OPENER_ALIAS: &str = "openCmd";
/// Alias команды «запустить как исполняемый» (`CommandManager.RUN_AS_EXECUTABLE_ALIAS`).
pub const RUN_AS_EXECUTABLE_ALIAS: &str = "execute";

/// Имя файла ассоциаций по умолчанию (`DEFAULT_ASSOCIATION_FILE_NAME`).
pub const DEFAULT_ASSOCIATION_FILE_NAME: &str = "associations.xml";
/// Имя устаревшего XML-файла команд (`DEFAULT_COMMANDS_FILE_NAME_XML`).
pub const DEFAULT_COMMANDS_FILE_NAME_XML: &str = "commands.xml";
/// Имя YAML-файла команд (`DEFAULT_COMMANDS_FILE_NAME_YAML`).
pub const DEFAULT_COMMANDS_FILE_NAME_YAML: &str = "commands.yaml";

/// Команда запуска файла как исполняемого (`RUN_AS_EXECUTABLE_COMMAND`).
#[must_use]
pub fn run_as_executable_command() -> Command {
    Command::with_type(RUN_AS_EXECUTABLE_ALIAS, "$f", CommandType::System)
}

/// Формат файла команд (`CommandManager.FORMAT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandFileFormat {
    /// Устаревший XML (`commands.xml`), только чтение.
    Xml,
    /// Текущий YAML (`commands.yaml`), чтение и запись.
    Yaml,
}

impl CommandFileFormat {
    /// Имя файла по умолчанию в каталоге настроек.
    #[must_use]
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Xml => DEFAULT_COMMANDS_FILE_NAME_XML,
            Self::Yaml => DEFAULT_COMMANDS_FILE_NAME_YAML,
        }
    }
}

/// Реестр команд и файловых ассоциаций (`CommandManager`).
#[derive(Debug)]
pub struct CommandRegistry {
    preferences_folder: PathBuf,
    commands_file: Option<PathBuf>,
    association_file: Option<PathBuf>,
    commands: HashMap<String, Command>,
    associations: Vec<CommandAssociation>,
    system_associations: Vec<CommandAssociation>,
    default_command: Option<Command>,
    were_commands_modified: bool,
    were_associations_modified: bool,
    pending_association: Option<String>,
    pending_filters: Vec<AssociationFilter>,
}

impl CommandRegistry {
    /// Создаёт пустой реестр с каталогом настроек `preferences_folder`.
    #[must_use]
    pub fn new(preferences_folder: impl Into<PathBuf>) -> Self {
        Self {
            preferences_folder: preferences_folder.into(),
            commands_file: None,
            association_file: None,
            commands: HashMap::new(),
            associations: Vec::new(),
            system_associations: Vec::new(),
            default_command: None,
            were_commands_modified: false,
            were_associations_modified: false,
            pending_association: None,
            pending_filters: Vec::new(),
        }
    }

    /// Путь к файлу ассоциаций (`getAssociationFile`): переопределение или
    /// `associations.xml` в каталоге настроек.
    #[must_use]
    pub fn association_file(&self) -> PathBuf {
        self.association_file
            .clone()
            .unwrap_or_else(|| self.preferences_folder.join(DEFAULT_ASSOCIATION_FILE_NAME))
    }

    /// Задаёт путь к файлу ассоциаций (`setAssociationFile`).
    pub fn set_association_file(&mut self, path: impl Into<PathBuf>) {
        self.association_file = Some(path.into());
    }

    /// Путь к файлу команд формата `format` (`getCommandsFile`).
    ///
    /// Если путь переопределён [`Self::set_commands_file`], возвращается он
    /// независимо от формата — как в Java-оригинале.
    #[must_use]
    pub fn commands_file(&self, format: CommandFileFormat) -> PathBuf {
        self.commands_file
            .clone()
            .unwrap_or_else(|| self.preferences_folder.join(format.file_name()))
    }

    /// Задаёт путь к файлу команд (`setCommandFile`).
    pub fn set_commands_file(&mut self, path: impl Into<PathBuf>) {
        self.commands_file = Some(path.into());
    }

    /// Изменялись ли пользовательские команды с последней записи.
    #[must_use]
    pub const fn commands_modified(&self) -> bool {
        self.were_commands_modified
    }

    /// Изменялись ли пользовательские ассоциации с последней записи.
    #[must_use]
    pub const fn associations_modified(&self) -> bool {
        self.were_associations_modified
    }

    /// Все зарегистрированные команды в порядке Java `Command.compareTo`
    /// (`commands()`).
    #[must_use]
    pub fn commands(&self) -> Vec<Command> {
        let mut commands: Vec<Command> = self.commands.values().cloned().collect();
        commands.sort_by(Command::compare_java);
        commands
    }

    /// Команда по alias (`getCommandForAlias`).
    #[must_use]
    pub fn get_command_for_alias(&self, alias: &str) -> Option<&Command> {
        self.commands.get(alias)
    }

    /// Регистрирует команду с пометкой изменения (`registerCommand`).
    pub fn register_command(&mut self, command: Command) {
        self.register_command_inner(command, true);
    }

    /// Регистрирует команду без пометки изменения
    /// (`registerDefaultCommand`).
    pub fn register_default_command(&mut self, command: Command) {
        self.register_command_inner(command, false);
    }

    fn register_command_inner(&mut self, command: Command, mark: bool) {
        let changed = self.commands.get(command.alias()) != Some(&command);
        if command.alias() == FILE_OPENER_ALIAS && self.default_command.as_ref() != Some(&command) {
            self.default_command = Some(command.clone());
        }
        let alias = command.alias().to_owned();
        self.commands.insert(alias, command);
        if mark && changed {
            self.were_commands_modified = true;
        }
    }

    /// Команда для открытия файла (`getCommandForFile`): пользовательские
    /// ассоциации → системные ассоциации → default-команда `open` → команда
    /// `execute` (если `allow_default`).
    #[must_use]
    pub fn get_command_for_file(&self, file: &FileHandle, allow_default: bool) -> Option<Command> {
        if let Some(command) = matching_command(&self.associations, file) {
            return Some(command.clone());
        }
        if let Some(command) = matching_command(&self.system_associations, file) {
            return Some(command.clone());
        }
        if let Some(command) = &self.default_command {
            return Some(command.clone());
        }
        if allow_default {
            return Some(run_as_executable_command());
        }
        None
    }

    /// Регистрирует пользовательскую ассоциацию (`registerAssociation`).
    ///
    /// # Errors
    ///
    /// [`CommandError::UnknownCommand`], если команда `alias` не
    /// зарегистрирована.
    pub fn register_association(
        &mut self,
        alias: &str,
        filter: AssociationFilter,
    ) -> Result<(), CommandError> {
        let association = self.create_association(alias, filter)?;
        self.associations.push(association);
        self.were_associations_modified = true;
        Ok(())
    }

    /// Регистрирует системную ассоциацию (`registerDefaultAssociation`);
    /// системные ассоциации не сохраняются в файл.
    ///
    /// # Errors
    ///
    /// [`CommandError::UnknownCommand`], если команда `alias` не
    /// зарегистрирована.
    pub fn register_default_association(
        &mut self,
        alias: &str,
        filter: AssociationFilter,
    ) -> Result<(), CommandError> {
        let association = self.create_association(alias, filter)?;
        self.system_associations.push(association);
        Ok(())
    }

    fn create_association(
        &self,
        alias: &str,
        filter: AssociationFilter,
    ) -> Result<CommandAssociation, CommandError> {
        let Some(command) = self.commands.get(alias) else {
            return Err(CommandError::UnknownCommand(alias.to_owned()));
        };
        Ok(CommandAssociation::new(command.clone(), filter))
    }

    /// Передаёт все команды в `builder` (`buildCommands`); `end_building`
    /// вызывается всегда (и его ошибка имеет приоритет, как `finally` в Java).
    ///
    /// # Errors
    ///
    /// Ошибка приёмника.
    pub fn build_commands(&self, builder: &mut dyn CommandBuilder) -> Result<(), CommandError> {
        builder.start_building()?;
        let result = self.build_command_entries(builder);
        let end = builder.end_building();
        match end {
            Err(error) => Err(error),
            Ok(()) => result,
        }
    }

    fn build_command_entries(&self, builder: &mut dyn CommandBuilder) -> Result<(), CommandError> {
        for command in self.commands() {
            builder.add_command(command)?;
        }
        Ok(())
    }

    /// Передаёт пользовательские ассоциации в `builder`
    /// (`buildAssociations`); `end_building` вызывается всегда.
    ///
    /// # Errors
    ///
    /// Ошибка приёмника.
    pub fn build_associations(
        &self,
        builder: &mut dyn AssociationBuilder,
    ) -> Result<(), CommandError> {
        builder.start_building()?;
        let result = self.build_association_entries(builder);
        let end = builder.end_building();
        match end {
            Err(error) => Err(error),
            Ok(()) => result,
        }
    }

    fn build_association_entries(
        &self,
        builder: &mut dyn AssociationBuilder,
    ) -> Result<(), CommandError> {
        for association in &self.associations {
            builder.start_association(association.command().alias())?;
            match association.filter() {
                AssociationFilter::And(filters) => {
                    for filter in filters {
                        build_filter(filter, builder)?;
                    }
                }
                filter => build_filter(filter, builder)?,
            }
            builder.end_association()?;
        }
        Ok(())
    }

    /// Загружает пользовательские команды (`loadCommands`): если
    /// `commands.yaml` существует — читает его; иначе читает устаревший
    /// `commands.xml` через резервную копию и помечает команды изменёнными,
    /// чтобы следующая запись перевела их в YAML.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода, XML/YAML или приёмника.
    pub fn load_commands(&mut self) -> Result<(), CommandError> {
        let yaml_file = self.commands_file(CommandFileFormat::Yaml);
        if yaml_file.exists() {
            let text = fs::read_to_string(&yaml_file)?;
            for command in parse_commands_yaml(&text)? {
                if self.get_command_for_alias(command.alias()) == Some(&command) {
                    continue;
                }
                self.register_default_command(command);
            }
            return Ok(());
        }
        let xml_file = self.commands_file(CommandFileFormat::Xml);
        let mut reader = open_reader(&xml_file)?;
        CommandReader::read_xml(&mut reader, self)?;
        self.were_commands_modified = true;
        Ok(())
    }

    /// Записывает пользовательские команды в YAML (`writeCommands`), только
    /// если они изменялись с последней записи.
    ///
    /// # Errors
    ///
    /// Ошибка сериализации или записи файла.
    pub fn write_commands(&mut self) -> Result<(), CommandError> {
        if !self.were_commands_modified {
            return Ok(());
        }
        let file = self.commands_file(CommandFileFormat::Yaml);
        let yaml = write_commands_yaml(&self.commands());
        fs::write(&file, yaml)?;
        self.were_commands_modified = false;
        Ok(())
    }

    /// Загружает пользовательские ассоциации из `associations.xml`
    /// (`loadAssociations`) через резервную копию.
    ///
    /// # Errors
    ///
    /// Ошибка ввода-вывода, XML, неизвестная команда ассоциации.
    pub fn load_associations(&mut self) -> Result<(), CommandError> {
        let path = self.association_file();
        let result = self.read_associations_file(&path);
        self.were_associations_modified = false;
        result
    }

    fn read_associations_file(&mut self, path: &Path) -> Result<(), CommandError> {
        let mut reader = open_reader(path)?;
        AssociationReader::read_xml(&mut reader, self)
    }

    /// Записывает пользовательские ассоциации в `associations.xml`
    /// (`writeAssociations`) через резервную копию, только если они
    /// изменялись с последней загрузки/записи.
    ///
    /// # Errors
    ///
    /// Ошибка приёмника или записи файла.
    pub fn write_associations(&mut self) -> Result<(), CommandError> {
        if !self.were_associations_modified {
            return Ok(());
        }
        let path = self.association_file();
        let mut backup = BackupWriter::create(&path)?;
        let result = self.write_associations_to(&mut backup);
        let finished = backup.finish();
        result?;
        finished?;
        self.were_associations_modified = false;
        Ok(())
    }

    fn write_associations_to<W: Write>(&self, out: W) -> Result<(), CommandError> {
        let mut writer = AssociationWriter::new(out)?;
        self.build_associations(&mut writer)
    }
}

fn matching_command<'a>(
    associations: &'a [CommandAssociation],
    file: &FileHandle,
) -> Option<&'a Command> {
    associations
        .iter()
        .find(|association| association.accept(file))
        .map(CommandAssociation::command)
}

fn build_filter(
    filter: &AssociationFilter,
    builder: &mut dyn AssociationBuilder,
) -> Result<(), CommandError> {
    match filter {
        AssociationFilter::Mask { pattern, case_sensitive, .. } => {
            builder.set_mask(pattern, *case_sensitive)
        }
        AssociationFilter::Hidden { inverted } => builder.set_is_hidden(!*inverted),
        AssociationFilter::Symlink { inverted } => builder.set_is_symlink(!*inverted),
        AssociationFilter::Permission { permission, required } => match permission {
            PermissionType::Read => builder.set_is_readable(*required),
            PermissionType::Write => builder.set_is_writable(*required),
            PermissionType::Execute => builder.set_is_executable(*required),
        },
        // Вложенная цепочка `And` в Java `buildFilter` не обрабатывается
        // (сериализуются только непосредственные фильтры `ChainedFileFilter`).
        AssociationFilter::And(_) => Ok(()),
    }
}

impl CommandBuilder for CommandRegistry {
    fn start_building(&mut self) -> Result<(), CommandError> {
        Ok(())
    }

    fn end_building(&mut self) -> Result<(), CommandError> {
        Ok(())
    }

    fn add_command(&mut self, command: Command) -> Result<(), CommandError> {
        self.register_default_command(command);
        Ok(())
    }
}

impl AssociationBuilder for CommandRegistry {
    fn start_building(&mut self) -> Result<(), CommandError> {
        self.pending_association = None;
        self.pending_filters.clear();
        Ok(())
    }

    fn end_building(&mut self) -> Result<(), CommandError> {
        self.pending_association = None;
        self.pending_filters.clear();
        Ok(())
    }

    fn start_association(&mut self, command: &str) -> Result<(), CommandError> {
        self.pending_association = Some(command.to_owned());
        self.pending_filters.clear();
        Ok(())
    }

    fn end_association(&mut self) -> Result<(), CommandError> {
        let Some(alias) = self.pending_association.take() else {
            self.pending_filters.clear();
            return Ok(());
        };
        let filters = std::mem::take(&mut self.pending_filters);
        if filters.is_empty() {
            return Ok(());
        }
        self.register_association(&alias, AssociationFilter::And(filters))
    }

    fn set_mask(&mut self, mask: &str, case_sensitive: bool) -> Result<(), CommandError> {
        self.pending_filters.push(AssociationFilter::mask(mask, case_sensitive)?);
        Ok(())
    }

    fn set_is_symlink(&mut self, is_symlink: bool) -> Result<(), CommandError> {
        self.pending_filters.push(AssociationFilter::symlink(is_symlink));
        Ok(())
    }

    fn set_is_hidden(&mut self, is_hidden: bool) -> Result<(), CommandError> {
        self.pending_filters.push(AssociationFilter::hidden(is_hidden));
        Ok(())
    }

    fn set_is_readable(&mut self, is_readable: bool) -> Result<(), CommandError> {
        self.pending_filters.push(AssociationFilter::permission(PermissionType::Read, is_readable));
        Ok(())
    }

    fn set_is_writable(&mut self, is_writable: bool) -> Result<(), CommandError> {
        self.pending_filters
            .push(AssociationFilter::permission(PermissionType::Write, is_writable));
        Ok(())
    }

    fn set_is_executable(&mut self, is_executable: bool) -> Result<(), CommandError> {
        self.pending_filters
            .push(AssociationFilter::permission(PermissionType::Execute, is_executable));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;
    use mc_vfs::{DummyFile, FileUrl, SchemeRegistry};
    use std::sync::Arc;

    fn dummy(location: &str) -> FileHandle {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(location, &registry).expect("url");
        FileHandle::new(Arc::new(DummyFile::new(url)))
    }

    fn yaml_with_open(value: &str) -> String {
        format!("commands:\n- value: {value}\n  alias: open\n  type: SYSTEM_COMMAND\n")
    }

    struct CommandRecorder {
        events: Vec<String>,
        fail_add: bool,
        fail_end: bool,
    }

    impl CommandRecorder {
        fn new() -> Self {
            Self { events: Vec::new(), fail_add: false, fail_end: false }
        }
    }

    impl CommandBuilder for CommandRecorder {
        fn start_building(&mut self) -> Result<(), CommandError> {
            self.events.push("start".to_owned());
            Ok(())
        }

        fn end_building(&mut self) -> Result<(), CommandError> {
            self.events.push("end".to_owned());
            if self.fail_end {
                return Err(CommandError::Yaml("end".to_owned()));
            }
            Ok(())
        }

        fn add_command(&mut self, command: Command) -> Result<(), CommandError> {
            self.events.push(format!("add:{}", command.alias()));
            if self.fail_add {
                return Err(CommandError::Yaml("add".to_owned()));
            }
            Ok(())
        }
    }

    struct AssociationRecorder {
        events: Vec<String>,
        fail_on: Option<&'static str>,
    }

    impl AssociationRecorder {
        fn new() -> Self {
            Self { events: Vec::new(), fail_on: None }
        }

        fn record(&mut self, name: &str, text: &str) -> Result<(), CommandError> {
            self.events.push(text.to_owned());
            if self.fail_on == Some(name) {
                return Err(CommandError::Yaml(name.to_owned()));
            }
            Ok(())
        }
    }

    impl AssociationBuilder for AssociationRecorder {
        fn start_building(&mut self) -> Result<(), CommandError> {
            self.record("start_building", "start")
        }

        fn end_building(&mut self) -> Result<(), CommandError> {
            self.record("end_building", "end")
        }

        fn start_association(&mut self, command: &str) -> Result<(), CommandError> {
            self.record("start_association", &format!("start:{command}"))
        }

        fn end_association(&mut self) -> Result<(), CommandError> {
            self.record("end_association", "end_assoc")
        }

        fn set_mask(&mut self, mask: &str, case_sensitive: bool) -> Result<(), CommandError> {
            self.record("set_mask", &format!("mask:{mask}:{case_sensitive}"))
        }

        fn set_is_symlink(&mut self, value: bool) -> Result<(), CommandError> {
            self.record("set_is_symlink", &format!("symlink:{value}"))
        }

        fn set_is_hidden(&mut self, value: bool) -> Result<(), CommandError> {
            self.record("set_is_hidden", &format!("hidden:{value}"))
        }

        fn set_is_readable(&mut self, value: bool) -> Result<(), CommandError> {
            self.record("set_is_readable", &format!("readable:{value}"))
        }

        fn set_is_writable(&mut self, value: bool) -> Result<(), CommandError> {
            self.record("set_is_writable", &format!("writable:{value}"))
        }

        fn set_is_executable(&mut self, value: bool) -> Result<(), CommandError> {
            self.record("set_is_executable", &format!("executable:{value}"))
        }
    }

    #[test]
    fn new__paths__use_preferences_folder() {
        let registry = CommandRegistry::new("/prefs");
        assert_eq!(registry.association_file(), PathBuf::from("/prefs/associations.xml"));
        assert_eq!(
            registry.commands_file(CommandFileFormat::Xml),
            PathBuf::from("/prefs/commands.xml")
        );
        assert_eq!(
            registry.commands_file(CommandFileFormat::Yaml),
            PathBuf::from("/prefs/commands.yaml")
        );
        assert_eq!(CommandFileFormat::Xml.file_name(), "commands.xml");
        assert_eq!(CommandFileFormat::Yaml.file_name(), "commands.yaml");
        assert!(!registry.commands_modified());
        assert!(!registry.associations_modified());
    }

    #[test]
    fn overrides__both_formats__return_override_path() {
        let mut registry = CommandRegistry::new("/prefs");
        registry.set_commands_file("/custom/commands.yaml");
        registry.set_association_file("/custom/associations.xml");
        assert_eq!(
            registry.commands_file(CommandFileFormat::Xml),
            PathBuf::from("/custom/commands.yaml")
        );
        assert_eq!(
            registry.commands_file(CommandFileFormat::Yaml),
            PathBuf::from("/custom/commands.yaml")
        );
        assert_eq!(registry.association_file(), PathBuf::from("/custom/associations.xml"));
    }

    #[test]
    fn register_command__alias_lookup_sorting_and_modified_flag() {
        let mut registry = CommandRegistry::new("/prefs");
        registry.register_command(Command::new("b", "cmd b"));
        assert!(registry.get_command_for_alias("b").is_some());
        assert_eq!(registry.get_command_for_alias("missing"), None);
        assert!(registry.commands_modified());

        registry.register_command(Command::new("a", "cmd a").with_display_name("A"));
        let commands = registry.commands();
        let aliases: Vec<&str> = commands.iter().map(Command::alias).collect();
        assert_eq!(aliases, ["a", "b"]);

        registry.were_commands_modified = false;
        registry.register_command(Command::new("a", "cmd a").with_display_name("A"));
        assert!(!registry.commands_modified());
        registry.register_command(Command::new("a", "other"));
        assert!(registry.commands_modified());
        registry.were_commands_modified = false;
        registry.register_default_command(Command::new("c", "cmd c"));
        assert!(!registry.commands_modified());
    }

    #[test]
    fn default_command__open_registration_and_fallback_order() {
        let mut registry = CommandRegistry::new("/prefs");
        let file = dummy("unknown://host/dir/file.txt");
        assert_eq!(registry.get_command_for_file(&file, false), None);
        assert_eq!(registry.get_command_for_file(&file, true), Some(run_as_executable_command()));

        let platform_open = Command::with_type("open", "platform-open $f", CommandType::System);
        registry.register_default_command(platform_open.clone());
        assert_eq!(registry.get_command_for_file(&file, false), Some(platform_open.clone()));
        assert_eq!(registry.get_command_for_file(&file, true), Some(platform_open.clone()));

        // Равная команда не заменяет default-команду.
        registry.register_command(Command::with_type(
            "open",
            "platform-open $f",
            CommandType::System,
        ));
        assert_eq!(registry.get_command_for_file(&file, false), Some(platform_open));

        // Другая команда с alias open заменяет default-команду.
        let custom_open = Command::with_type("open", "custom-open $f", CommandType::System);
        registry.register_command(custom_open.clone());
        assert_eq!(registry.get_command_for_file(&file, false), Some(custom_open));

        // Команда с другим alias не трогает default-команду.
        registry.register_command(Command::with_type("other", "x $f", CommandType::System));
        assert_eq!(
            registry.get_command_for_file(&file, false).map(|command| command.alias().to_owned()),
            Some("open".to_owned())
        );
    }

    #[test]
    fn associations__resolution_order_and_errors() {
        let mut registry = CommandRegistry::new("/prefs");
        let txt = dummy("unknown://host/dir/file.txt");
        let other = dummy("unknown://host/dir/file.bin");
        let command = Command::with_type("view", "view $f", CommandType::System);
        registry.register_default_command(command);
        assert!(matches!(
            registry.register_association("missing", AssociationFilter::all(Vec::new())),
            Err(CommandError::UnknownCommand(alias)) if alias == "missing"
        ));
        assert!(matches!(
            registry.register_default_association("missing", AssociationFilter::all(Vec::new())),
            Err(CommandError::UnknownCommand(alias)) if alias == "missing"
        ));
        assert!(!registry.associations_modified());

        let mask = AssociationFilter::mask(".*\\.txt", true).expect("mask");
        registry.register_association("view", mask).expect("register");
        assert!(registry.associations_modified());
        registry.register_default_command(Command::with_type(
            "open",
            "open $f",
            CommandType::System,
        ));
        registry
            .register_default_association(
                "view",
                AssociationFilter::mask(".*\\.bin", true).expect("mask"),
            )
            .expect("default assoc");
        assert_eq!(
            registry.get_command_for_file(&txt, false).map(|cmd| cmd.alias().to_owned()),
            Some("view".to_owned())
        );
        assert_eq!(
            registry.get_command_for_file(&other, false).map(|cmd| cmd.alias().to_owned()),
            Some("view".to_owned())
        );
        assert_eq!(
            registry
                .get_command_for_file(&dummy("unknown://host/file.md"), false)
                .map(|cmd| cmd.alias().to_owned()),
            Some("open".to_owned())
        );

        // Пользовательская ассоциация идёт раньше системной.
        let mut registry = CommandRegistry::new("/prefs");
        registry.register_default_command(Command::with_type("sys", "sys $f", CommandType::System));
        registry.register_default_command(Command::with_type("usr", "usr $f", CommandType::System));
        registry
            .register_default_association("sys", AssociationFilter::mask(".*", true).expect("mask"))
            .expect("default");
        registry
            .register_association("usr", AssociationFilter::mask(".*", true).expect("mask"))
            .expect("custom");
        assert_eq!(
            registry.get_command_for_file(&txt, false).map(|cmd| cmd.alias().to_owned()),
            Some("usr".to_owned())
        );
    }

    #[test]
    fn build_commands__entries_and_errors__call_end_always() {
        let mut registry = CommandRegistry::new("/prefs");
        registry.register_command(Command::new("a", "cmd a"));
        let mut recorder = CommandRecorder::new();
        registry.build_commands(&mut recorder).expect("build");
        assert_eq!(recorder.events, ["start", "add:a", "end"]);

        let mut recorder = CommandRecorder::new();
        recorder.fail_add = true;
        assert!(registry.build_commands(&mut recorder).is_err());
        assert_eq!(recorder.events, ["start", "add:a", "end"]);

        let mut recorder = CommandRecorder::new();
        recorder.fail_end = true;
        assert!(registry.build_commands(&mut recorder).is_err());
    }

    #[test]
    fn build_associations__filters_and_errors__call_end_always() {
        let mut registry = CommandRegistry::new("/prefs");
        registry.register_default_command(Command::with_type("v", "v $f", CommandType::System));
        registry
            .register_association(
                "v",
                AssociationFilter::all(vec![
                    AssociationFilter::mask(".*", false).expect("mask"),
                    AssociationFilter::hidden(true),
                    AssociationFilter::symlink(false),
                    AssociationFilter::permission(PermissionType::Read, true),
                    AssociationFilter::permission(PermissionType::Write, false),
                    AssociationFilter::permission(PermissionType::Execute, true),
                    AssociationFilter::all(vec![AssociationFilter::hidden(false)]),
                ]),
            )
            .expect("assoc");
        registry
            .register_association("v", AssociationFilter::permission(PermissionType::Read, false))
            .expect("single");
        let mut recorder = AssociationRecorder::new();
        registry.build_associations(&mut recorder).expect("build");
        assert_eq!(
            recorder.events,
            [
                "start",
                "start:v",
                "mask:.*:false",
                "hidden:false",
                "symlink:true",
                "readable:true",
                "writable:false",
                "executable:true",
                "end_assoc",
                "start:v",
                "readable:false",
                "end_assoc",
                "end"
            ]
        );

        for fail_on in ["start_association", "set_mask", "end_association", "end_building"] {
            let mut recorder = AssociationRecorder::new();
            recorder.fail_on = Some(fail_on);
            assert!(registry.build_associations(&mut recorder).is_err(), "{fail_on}");
            assert_eq!(recorder.events.last().map(String::as_str), Some("end"), "{fail_on}");
        }
    }

    #[test]
    fn yaml_roundtrip__register_write_load__preserves_commands() {
        let dir = TempDir::new("mc-command-registry").expect("temp dir");
        let file = dir.path().join("commands.yaml");
        let mut registry = CommandRegistry::new(dir.path());
        registry.set_commands_file(&file);
        registry.register_default_command(Command::with_type(
            "written",
            "run $f",
            CommandType::System,
        ));
        registry.register_command(Command::new("writtenCustom", "custom $f"));
        registry.write_commands().expect("write");
        let text = fs::read_to_string(&file).expect("read");
        assert!(!text.contains("!!"));
        assert!(!registry.commands_modified());

        let mut loaded = CommandRegistry::new(dir.path());
        loaded.set_commands_file(&file);
        loaded.load_commands().expect("load");
        assert_eq!(
            loaded.get_command_for_alias("written"),
            Some(&Command::with_type("written", "run $f", CommandType::System))
        );
        assert_eq!(
            loaded.get_command_for_alias("writtenCustom"),
            Some(&Command::new("writtenCustom", "custom $f"))
        );
        assert!(!loaded.commands_modified());
    }

    #[test]
    fn write_commands__not_modified__does_not_write_file() {
        let dir = TempDir::new("mc-command-nowrite").expect("temp dir");
        let file = dir.path().join("commands.yaml");
        let mut registry = CommandRegistry::new(dir.path());
        registry.set_commands_file(&file);
        registry.register_command(Command::new("a", "b"));
        registry.write_commands().expect("write");
        fs::remove_file(&file).expect("remove");
        registry.write_commands().expect("no-op");
        assert!(!file.exists());
    }

    #[test]
    fn load_commands__equality_and_default_opener__matches_java_tests() {
        let dir = TempDir::new("mc-command-open").expect("temp dir");
        let file = dir.path().join("commands.yaml");
        fs::write(&file, yaml_with_open("platform-open $f")).expect("write fixture");
        let mut registry = CommandRegistry::new(dir.path());
        registry.set_commands_file(&file);
        let platform = Command::with_type("open", "platform-open $f", CommandType::System);
        registry.register_default_command(platform.clone());
        registry.load_commands().expect("load");
        let file_handle = dummy("unknown://host/file");
        assert_eq!(registry.get_command_for_file(&file_handle, false), Some(platform));

        fs::write(&file, yaml_with_open("custom-open $f")).expect("write fixture");
        registry.load_commands().expect("reload");
        assert_eq!(
            registry.get_command_for_file(&file_handle, false),
            Some(Command::with_type("open", "custom-open $f", CommandType::System))
        );
    }

    #[test]
    fn load_commands__yaml_errors__propagate() {
        let dir = TempDir::new("mc-command-badyaml").expect("temp dir");
        let file = dir.path().join("commands.yaml");
        fs::write(&file, "commands: [broken\n").expect("write");
        let mut registry = CommandRegistry::new(dir.path());
        registry.set_commands_file(&file);
        assert!(matches!(registry.load_commands(), Err(CommandError::Yaml(_))));
    }

    #[test]
    fn load_commands__legacy_xml__loads_and_marks_for_yaml_migration() {
        let dir = TempDir::new("mc-command-legacy").expect("temp dir");
        let xml = dir.path().join("commands.xml");
        fs::write(
            &xml,
            r#"<?xml version="1.0"?>
<commands>
  <command alias="legacy" value="legacy $f" display="Legacy" type="system"/>
  <command alias="mac" value="open -a Finder $f"/>
</commands>
"#,
        )
        .expect("write xml");
        let mut registry = CommandRegistry::new(dir.path());
        registry.load_commands().expect("load legacy");
        assert!(registry.get_command_for_alias("legacy").is_some());
        assert!(registry.get_command_for_alias("mac").is_none());
        assert!(registry.commands_modified());

        registry.write_commands().expect("migrate");
        let yaml = dir.path().join("commands.yaml");
        assert!(yaml.exists());
        assert!(!registry.commands_modified());
        let text = fs::read_to_string(&yaml).expect("read yaml");
        assert!(text.contains("legacy $f"));
        assert!(!text.contains("Finder"));
    }

    #[test]
    fn load_commands__legacy_xml_broken__error_and_missing__io_error() {
        let dir = TempDir::new("mc-command-badxml").expect("temp dir");
        fs::write(dir.path().join("commands.xml"), "<commands><command>").expect("write");
        let mut registry = CommandRegistry::new(dir.path());
        assert!(matches!(registry.load_commands(), Err(CommandError::Xml(_))));
        assert!(!registry.commands_modified());

        let empty = TempDir::new("mc-command-missing").expect("temp dir");
        let mut registry = CommandRegistry::new(empty.path());
        assert!(matches!(registry.load_commands(), Err(CommandError::Io(_))));
    }

    #[test]
    fn associations__writer_and_reader_roundtrip() {
        let dir = TempDir::new("mc-command-assoc").expect("temp dir");
        let mut registry = CommandRegistry::new(dir.path());
        registry.register_default_command(Command::with_type(
            "view",
            "view $f",
            CommandType::System,
        ));
        registry
            .register_association(
                "view",
                AssociationFilter::all(vec![
                    AssociationFilter::mask(".*\\.txt", false).expect("mask"),
                    AssociationFilter::hidden(false),
                ]),
            )
            .expect("assoc");
        registry.write_associations().expect("write");
        let path = registry.association_file();
        let xml = fs::read_to_string(&path).expect("read xml");
        assert!(xml.contains("<association command=\"view\">"));
        assert!(xml.contains("<filename value=\".*\\.txt\" case_sensitive=\"false\"/>"));
        assert!(!registry.associations_modified());
        let files_on_disk: Vec<_> = fs::read_dir(dir.path())
            .expect("read dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(files_on_disk, ["associations.xml"]);

        let mut loaded = CommandRegistry::new(dir.path());
        loaded.register_default_command(Command::with_type("view", "view $f", CommandType::System));
        loaded.load_associations().expect("load");
        assert!(!loaded.associations_modified());
        let txt = dummy("unknown://host/file.txt");
        assert_eq!(
            loaded.get_command_for_file(&txt, false).map(|cmd| cmd.alias().to_owned()),
            Some("view".to_owned())
        );
        assert_eq!(loaded.get_command_for_file(&dummy("unknown://host/file.bin"), false), None);
        // Квирк Java: hidden(false) записывается как value="true" и при
        // чтении превращается в inverted=true (отклоняет скрытые файлы).
        assert_eq!(loaded.get_command_for_file(&dummy("unknown://host/.hidden.txt"), false), None);
    }

    #[test]
    fn write_associations__not_modified__does_not_write_file() {
        let dir = TempDir::new("mc-command-assoc-noop").expect("temp dir");
        let mut registry = CommandRegistry::new(dir.path());
        registry.write_associations().expect("no-op");
        assert!(!registry.association_file().exists());

        registry.register_default_command(Command::with_type("v", "v $f", CommandType::System));
        registry
            .register_default_association("v", AssociationFilter::mask(".*", true).expect("mask"))
            .expect("default only");
        assert!(!registry.associations_modified());
        registry.write_associations().expect("no-op default");
        assert!(!registry.association_file().exists());
    }

    #[test]
    fn load_associations__errors__propagate_and_reset_flag() {
        let dir = TempDir::new("mc-command-assoc-errors").expect("temp dir");
        let mut registry = CommandRegistry::new(dir.path());
        registry.set_association_file(dir.path().join("associations.xml"));
        registry.register_default_command(Command::with_type("v", "v $f", CommandType::System));
        fs::write(registry.association_file(), "<associations><association command='v'><filename value='./></association></associations>")
            .expect("write");
        assert!(matches!(registry.load_associations(), Err(CommandError::Xml(_))));
        assert!(!registry.associations_modified());

        fs::write(
            registry.association_file(),
            "<associations><association command='missing'><filename value='.*'/></association></associations>",
        )
        .expect("write");
        assert!(matches!(registry.load_associations(), Err(CommandError::UnknownCommand(_))));
        assert!(!registry.associations_modified());

        registry.set_association_file(dir.path().join("absent.xml"));
        assert!(matches!(registry.load_associations(), Err(CommandError::Io(_))));
    }

    #[test]
    fn association_builder__empty_and_unpaired_events__are_ignored() {
        let mut registry = CommandRegistry::new("/prefs");
        registry.register_default_command(Command::with_type("v", "v $f", CommandType::System));
        registry.end_association().expect("no pending");
        registry.start_association("v").expect("start");
        registry.end_association().expect("empty filters skipped");
        assert!(registry.associations.is_empty());

        registry.start_association("missing").expect("start");
        registry.set_is_hidden(true).expect("hidden");
        assert!(matches!(registry.end_association(), Err(CommandError::UnknownCommand(_))));

        registry.start_association("v").expect("start");
        assert!(matches!(registry.set_mask("(", true), Err(CommandError::InvalidFilter(_))));
        registry.end_association().expect("no filters after error");
        assert!(registry.associations.is_empty());

        AssociationBuilder::start_building(&mut registry).expect("start building");
        registry.set_is_writable(true).expect("stray setter");
        AssociationBuilder::end_building(&mut registry).expect("end building");
        assert!(registry.pending_filters.is_empty());
    }

    #[test]
    fn command_builder__registry__registers_without_marking() {
        let mut registry = CommandRegistry::new("/prefs");
        CommandBuilder::start_building(&mut registry).expect("start");
        registry.add_command(Command::new("a", "b")).expect("add");
        CommandBuilder::end_building(&mut registry).expect("end");
        assert!(registry.get_command_for_alias("a").is_some());
        assert!(!registry.commands_modified());
    }
}
