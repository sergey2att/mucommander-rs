//! Трейты строителей (`CommandBuilder`, `AssociationBuilder` Java-оригинала).
//!
//! Позволяют читать и записывать список команд/ассоциаций в независимом от
//! источника виде: читатель XML/YAML и реестр команд реализуют
//! [`CommandBuilder`], читатель и писатель `associations.xml` — [`AssociationBuilder`].

use crate::command::Command;
use crate::error::CommandError;

/// Приёмник событий построения списка команд (`CommandBuilder`).
///
/// Контракт вызова: [`CommandBuilder::start_building`], затем ноль или более
/// [`CommandBuilder::add_command`], затем [`CommandBuilder::end_building`] —
/// даже если при разборе произошла ошибка (как `finally` в Java).
pub trait CommandBuilder {
    /// Начало построения списка команд (`startBuilding`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn start_building(&mut self) -> Result<(), CommandError>;

    /// Окончание построения списка команд (`endBuilding`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn end_building(&mut self) -> Result<(), CommandError>;

    /// Очередная команда (`addCommand`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn add_command(&mut self, command: Command) -> Result<(), CommandError>;
}

/// Приёмник событий построения списка ассоциаций (`AssociationBuilder`).
///
/// Контракт тот же, что у [`CommandBuilder`]: `start_building` и
/// `end_building` вызываются всегда, даже при ошибке.
pub trait AssociationBuilder {
    /// Начало построения списка ассоциаций (`startBuilding`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn start_building(&mut self) -> Result<(), CommandError>;

    /// Окончание построения списка ассоциаций (`endBuilding`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn end_building(&mut self) -> Result<(), CommandError>;

    /// Начало ассоциации для команды `command` (`startAssociation`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn start_association(&mut self, command: &str) -> Result<(), CommandError>;

    /// Окончание текущей ассоциации (`endAssociation`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn end_association(&mut self) -> Result<(), CommandError>;

    /// Маска имени файла (`setMask`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn set_mask(&mut self, mask: &str, case_sensitive: bool) -> Result<(), CommandError>;

    /// Фильтр символических ссылок (`setIsSymlink`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn set_is_symlink(&mut self, is_symlink: bool) -> Result<(), CommandError>;

    /// Фильтр скрытых файлов (`setIsHidden`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn set_is_hidden(&mut self, is_hidden: bool) -> Result<(), CommandError>;

    /// Фильтр читаемости (`setIsReadable`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn set_is_readable(&mut self, is_readable: bool) -> Result<(), CommandError>;

    /// Фильтр записываемости (`setIsWritable`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn set_is_writable(&mut self, is_writable: bool) -> Result<(), CommandError>;

    /// Фильтр исполняемости (`setIsExecutable`).
    ///
    /// # Errors
    ///
    /// Любая ошибка приёмника.
    fn set_is_executable(&mut self, is_executable: bool) -> Result<(), CommandError>;
}
