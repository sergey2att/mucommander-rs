//! Адаптер рабочего стола, корзина и её провайдер (`DesktopAdapter`,
//! `DefaultDesktopAdapter`, `AbstractTrash`/`QueuedTrash`, `TrashProvider`).

use std::sync::Arc;

use mc_command::CommandRegistry;
use mc_vfs::FileHandle;

use crate::error::DesktopError;

/// Интервал multi-click по умолчанию (`DEFAULT_MULTICLICK_INTERVAL` = 500 мс).
pub const DEFAULT_MULTI_CLICK_INTERVAL: i32 = 500;

/// Команда запуска интерактивной оболочки по умолчанию
/// (`DefaultDesktopAdapter.DEFAULT_UNIX_SHELL`).
pub const DEFAULT_UNIX_SHELL: &str = "/bin/bash -l";

/// Корзина (`AbstractTrash`/`QueuedTrash` Java-оригинала) в headless-виде.
///
/// Реализации платформ (`mc-os-linux` и будущие `mc-os-*`) предоставляют
/// операции перемещения в корзину, очистки, подсчёта и открытия. Асинхронная
/// очередь `QueuedTrash` не является частью контракта: `wait_for_pending_operations`
/// сообщает о завершении отложенных операций, если они есть.
pub trait Trash: Send + Sync {
    /// Можно ли переместить файл в эту корзину (`canMoveToTrash`).
    fn can_move_to_trash(&self, file: &FileHandle) -> bool;

    /// Перемещает файл в корзину (`moveToTrash`). Возвращает `true` при
    /// успехе; ошибка логируется реализацией.
    fn move_to_trash(&self, file: &FileHandle) -> bool;

    /// Можно ли очистить корзину (`canEmpty`).
    fn can_empty(&self) -> bool;

    /// Очищает корзину (`empty`), `true` при успехе.
    fn empty(&self) -> bool;

    /// Является ли файл частью корзины (`isTrashFile`).
    fn is_trash_file(&self, file: &FileHandle) -> bool;

    /// Количество элементов в корзине или `-1`, если неизвестно
    /// (`getItemCount`).
    fn item_count(&self) -> i32;

    /// Открывает корзину в файловом менеджере (`open`).
    fn open(&self);

    /// Можно ли открыть корзину (`canOpen`).
    fn can_open(&self) -> bool;

    /// Ждёт завершения отложенных операций (`waitForPendingOperations`).
    fn wait_for_pending_operations(&self);
}

/// Провайдер корзины (`TrashProvider`): создаёт экземпляр [`Trash`].
pub trait TrashProvider: Send + Sync {
    /// Возвращает корзину для текущего окружения.
    fn get_trash(&self) -> Arc<dyn Trash>;
}

/// Адаптер рабочего стола (`DesktopAdapter` Java-оригинала).
///
/// Содержит headless-часть контракта: имя, доступность, инициализацию
/// команд, интервал multi-click, оболочку, определение application-файлов,
/// корзину и распознавание кнопок мыши по номеру.
pub trait DesktopAdapter: Send + Sync {
    /// Отображаемое имя адаптера (`toString` Java).
    fn name(&self) -> &str;

    /// Доступен ли адаптер на текущей системе (`isAvailable`).
    fn is_available(&self) -> bool;

    /// Инициализирует адаптер: регистрирует команды/ассоциации в `registry`
    /// (`init`). `install` — первый запуск приложения.
    ///
    /// # Errors
    ///
    /// [`DesktopError`] при ошибке регистрации команд/ассоциаций.
    fn init(&mut self, registry: &mut CommandRegistry, install: bool) -> Result<(), DesktopError>;

    /// Интервал между кликами для multi-click в миллисекундах
    /// (`getMultiClickInterval`).
    fn multi_click_interval(&self) -> i32;

    /// Команда запуска интерактивной оболочки (`getDefaultShell`).
    fn default_shell(&self) -> &str;

    /// Является ли файл application-файлом (`isApplication`).
    fn is_application(&self, file: &FileHandle) -> bool;

    /// Провайдер корзины (`getTrash`), `None` если корзины нет.
    fn trash_provider(&self) -> Option<Arc<dyn TrashProvider>>;

    /// Левая кнопка мыши (`isLeftMouseButton`): по умолчанию кнопка 1.
    fn is_left_mouse_button(&self, button: u8) -> bool {
        button == 1
    }

    /// Правая кнопка мыши (`isRightMouseButton`): по умолчанию кнопка 3.
    fn is_right_mouse_button(&self, button: u8) -> bool {
        button == 3
    }

    /// Средняя кнопка мыши (`isMiddleMouseButton`): по умолчанию кнопка 2.
    fn is_middle_mouse_button(&self, button: u8) -> bool {
        button == 2
    }

    /// Кнопка «вперёд» (`isForwardMouseButton`): по умолчанию кнопка 5.
    fn is_forward_mouse_button(&self, button: u8) -> bool {
        button == 5
    }

    /// Кнопка «назад» (`isBackMouseButton`): по умолчанию кнопка 4.
    fn is_back_mouse_button(&self, button: u8) -> bool {
        button == 4
    }
}

/// Адаптер рабочего стола по умолчанию (`DefaultDesktopAdapter`).
///
/// Используется, если ни один платформенный адаптер не доступен.
#[derive(Debug, Clone)]
pub struct DefaultDesktopAdapter {
    multi_click_interval: i32,
}

impl DefaultDesktopAdapter {
    /// Создаёт адаптер с интервалом по умолчанию
    /// [`DEFAULT_MULTI_CLICK_INTERVAL`].
    #[must_use]
    pub const fn new() -> Self {
        Self { multi_click_interval: DEFAULT_MULTI_CLICK_INTERVAL }
    }

    /// Создаёт адаптер с заданным интервалом multi-click.
    #[must_use]
    pub const fn with_multi_click_interval(multi_click_interval: i32) -> Self {
        Self { multi_click_interval }
    }
}

impl Default for DefaultDesktopAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopAdapter for DefaultDesktopAdapter {
    fn name(&self) -> &'static str {
        "Default Desktop"
    }

    fn is_available(&self) -> bool {
        true
    }

    fn init(
        &mut self,
        _registry: &mut CommandRegistry,
        _install: bool,
    ) -> Result<(), DesktopError> {
        Ok(())
    }

    fn multi_click_interval(&self) -> i32 {
        self.multi_click_interval
    }

    fn default_shell(&self) -> &'static str {
        DEFAULT_UNIX_SHELL
    }

    fn is_application(&self, _file: &FileHandle) -> bool {
        false
    }

    fn trash_provider(&self) -> Option<Arc<dyn TrashProvider>> {
        None
    }
}
