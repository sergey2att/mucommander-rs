//! Платформенно-независимый API интеграции с ОС порта muCommander — порт
//! `mucommander-os-api` (этап 10.1).
//!
//! Крейт переносит headless-часть `os-api`:
//!
//! - [`adapter`] — [`DesktopAdapter`] (`DesktopAdapter`), [`DefaultDesktopAdapter`]
//!   (`DefaultDesktopAdapter`), [`Trash`] (`AbstractTrash`/`QueuedTrash`) и
//!   [`TrashProvider`] (`TrashProvider`);
//! - [`operation`] — [`LocalFileOperation`] и [`UrlOperation`]
//!   (`LocalFileOperation`/`UrlOperation`): контракт операций открытия файлов и
//!   URL для менеджера рабочего стола (фаза 11);
//! - [`error`] — [`DesktopError`] (`DesktopInitialisationException` +
//!   `IOException`/`UnsupportedOperationException` операций).
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md` #79):
//!
//! - Swing/AWT-типы (`MouseEvent`, `Component`, `Window`, `JTabbedPane`,
//!   `Icon`, `Taskbar`, `AbstractNotifier`) не портированы: кнопки мыши
//!   передаются номером (`u8`), а UI-интеграция отложена до фазы 11;
//! - `DesktopAdapter` — трейт, а не интерфейс с `init(boolean)`; параметр
//!   `install` сохранён для совместимости контракта, но в Linux-адаптерах не
//!   используется (как и в Java);
//! - `AbstractTrash`/`QueuedTrash` сведены к трейту [`Trash`]: методы
//!   возвращают `bool`/`i32` синхронно, ошибка перемещения в корзину
//!   обрабатывается реализацией (в Java `moveToTrash(file, showErrorDialog)`
//!   вызывал переданный `Runnable`);
//! - `DesktopOperation.execute` возвращает `Result<Option<String>, DesktopError>`
//!   вместо `CompletionStage<Optional<String>>` (ядро синхронное, R1).

#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

pub mod adapter;
mod error;
pub mod operation;

pub use adapter::{
    DEFAULT_MULTI_CLICK_INTERVAL, DEFAULT_UNIX_SHELL, DefaultDesktopAdapter, DesktopAdapter, Trash,
    TrashProvider,
};
pub use error::DesktopError;
pub use operation::{LocalFileOperation, UrlOperation};

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mc_command::CommandRegistry;
    use mc_testkit::TempDir;
    use mc_vfs::{FileHandle, FileUrl, SchemeRegistry};
    use mc_vfs_local::{LocalFile, LocalProtocolProvider};

    use super::*;

    fn registry() -> SchemeRegistry {
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        LocalProtocolProvider::register(&mut registry);
        registry
    }

    fn local(path: &std::path::Path) -> FileHandle {
        let file = LocalFile::from_path(path.to_str().expect("utf-8")).expect("local file");
        FileHandle::new(Arc::new(file))
    }

    fn dummy(location: &str) -> FileHandle {
        let registry = registry();
        let url = FileUrl::parse(location, &registry).expect("url");
        FileHandle::new(Arc::new(mc_vfs::DummyFile::new(url)))
    }

    #[test]
    fn default_adapter__contract__matches_java_defaults() {
        let adapter = DefaultDesktopAdapter::new();
        assert_eq!(adapter.name(), "Default Desktop");
        assert!(adapter.is_available());
        assert_eq!(adapter.multi_click_interval(), DEFAULT_MULTI_CLICK_INTERVAL);
        assert_eq!(adapter.default_shell(), DEFAULT_UNIX_SHELL);
        assert!(!adapter.is_application(&dummy("unknown://host/app")));
        assert!(adapter.trash_provider().is_none());
        assert!(adapter.is_left_mouse_button(1));
        assert!(!adapter.is_left_mouse_button(3));
        assert!(adapter.is_middle_mouse_button(2));
        assert!(adapter.is_right_mouse_button(3));
        assert!(adapter.is_forward_mouse_button(5));
        assert!(adapter.is_back_mouse_button(4));
        assert!(!adapter.is_forward_mouse_button(7));
        assert!(!adapter.is_back_mouse_button(6));

        let mut adapter = DefaultDesktopAdapter::with_multi_click_interval(700);
        assert_eq!(adapter.multi_click_interval(), 700);
        let mut registry =
            CommandRegistry::new(TempDir::new("os-api-default").expect("tmp").path());
        adapter.init(&mut registry, true).expect("init");
        assert_eq!(registry.commands().len(), 0);
        assert_eq!(DefaultDesktopAdapter::default().multi_click_interval(), 500);
    }

    #[test]
    fn desktop_error__variants__display_and_source() {
        let source = mc_command::CommandError::UnknownCommand("x".to_owned());
        let error = DesktopError::from(source);
        assert_eq!(error.to_string(), "command error: x not found");
        assert!(std::error::Error::source(&error).is_some());
        let execution = DesktopError::Execution("boom".to_owned());
        assert_eq!(execution.to_string(), "desktop operation failed: boom");
        assert!(std::error::Error::source(&execution).is_none());
        let unsupported = DesktopError::Unsupported;
        assert_eq!(unsupported.to_string(), "desktop operation is not supported");
        assert!(std::error::Error::source(&unsupported).is_none());
    }

    #[test]
    fn operation_traits__default_can_execute__delegates_to_is_available() {
        struct LocalOp {
            available: bool,
        }
        impl LocalFileOperation for LocalOp {
            fn name(&self) -> String {
                "local".to_owned()
            }
            fn is_available(&self) -> bool {
                self.available
            }
            fn execute(&self, _file: &FileHandle) -> Result<Option<String>, DesktopError> {
                Ok(None)
            }
        }
        struct UrlOp {
            available: bool,
        }
        impl UrlOperation for UrlOp {
            fn name(&self) -> String {
                "url".to_owned()
            }
            fn is_available(&self) -> bool {
                self.available
            }
            fn execute(&self, _url: &str) -> Result<Option<String>, DesktopError> {
                Ok(Some("err".to_owned()))
            }
        }
        let file = dummy("unknown://host/file.txt");
        let local_op = LocalOp { available: true };
        assert_eq!(local_op.name(), "local");
        assert!(local_op.can_execute(&file));
        assert_eq!(local_op.execute(&file).expect("execute"), None);
        assert!(!LocalOp { available: false }.can_execute(&file));
        let url_op = UrlOp { available: true };
        assert_eq!(url_op.name(), "url");
        assert!(url_op.can_execute("http://example.com/"));
        assert_eq!(url_op.execute("http://example.com/").expect("execute"), Some("err".to_owned()));
        assert!(!UrlOp { available: false }.can_execute("http://example.com/"));
    }

    #[test]
    fn trash_provider_trait__returns_trash__works() {
        struct EmptyTrash;
        impl Trash for EmptyTrash {
            fn can_move_to_trash(&self, _file: &FileHandle) -> bool {
                false
            }
            fn move_to_trash(&self, _file: &FileHandle) -> bool {
                false
            }
            fn can_empty(&self) -> bool {
                false
            }
            fn empty(&self) -> bool {
                false
            }
            fn is_trash_file(&self, _file: &FileHandle) -> bool {
                false
            }
            fn item_count(&self) -> i32 {
                -1
            }
            fn open(&self) {}
            fn can_open(&self) -> bool {
                false
            }
            fn wait_for_pending_operations(&self) {}
        }
        struct Provider;
        impl TrashProvider for Provider {
            fn get_trash(&self) -> Arc<dyn Trash> {
                Arc::new(EmptyTrash)
            }
        }
        let provider: Arc<dyn TrashProvider> = Arc::new(Provider);
        let trash = provider.get_trash();
        let dir = TempDir::new("os-api-trash").expect("tmp");
        let file = local(dir.path());
        assert!(!trash.can_move_to_trash(&file));
        assert!(!trash.move_to_trash(&file));
        assert!(!trash.can_empty());
        assert!(!trash.empty());
        assert!(!trash.is_trash_file(&file));
        assert_eq!(trash.item_count(), -1);
        trash.open();
        assert!(!trash.can_open());
        trash.wait_for_pending_operations();
    }
}
