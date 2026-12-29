//! Операции рабочего стола (`DesktopOperation`, `LocalFileOperation`,
//! `UrlOperation` Java-оригинала).

use mc_vfs::FileHandle;

use crate::error::DesktopError;

/// Операция над локальным файлом (`LocalFileOperation`).
///
/// Вместо `Object[]` из Java операция получает готовый [`FileHandle`];
/// обёртки `canExecute(Object[])`/`extractTarget` не нужны.
pub trait LocalFileOperation: Send + Sync {
    /// Отображаемое имя операции (`getName`).
    fn name(&self) -> String;

    /// Доступна ли операция (`isAvailable`).
    fn is_available(&self) -> bool;

    /// Поддерживается ли операция для конкретного файла (`canExecute`):
    /// по умолчанию совпадает с [`LocalFileOperation::is_available`].
    fn can_execute(&self, file: &FileHandle) -> bool {
        let _ = file;
        self.is_available()
    }

    /// Выполняет операцию (`execute`); `Some(текст)` — сообщение об ошибке
    /// от процесса.
    ///
    /// # Errors
    ///
    /// [`DesktopError`] при ошибке запуска или неподдерживаемой операции.
    fn execute(&self, file: &FileHandle) -> Result<Option<String>, DesktopError>;
}

/// Операция над URL (`UrlOperation`).
pub trait UrlOperation: Send + Sync {
    /// Отображаемое имя операции (`getName`).
    fn name(&self) -> String;

    /// Доступна ли операция (`isAvailable`).
    fn is_available(&self) -> bool;

    /// Поддерживается ли операция для URL (`canExecute`): по умолчанию
    /// совпадает с [`UrlOperation::is_available`].
    fn can_execute(&self, url: &str) -> bool {
        let _ = url;
        self.is_available()
    }

    /// Выполняет операцию (`execute`); `Some(текст)` — сообщение об ошибке
    /// от процесса.
    ///
    /// # Errors
    ///
    /// [`DesktopError`] при ошибке запуска или неподдерживаемой операции.
    fn execute(&self, url: &str) -> Result<Option<String>, DesktopError>;
}
