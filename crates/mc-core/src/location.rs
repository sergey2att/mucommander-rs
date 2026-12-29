//! События смены локации и менеджер текущего каталога (`LocationManager`,
//! `LocationEvent`, `LocationListener` из `com.mucommander.ui.event`).
//!
//! В Java `LocationManager` живёт в UI-пакете и связан с `FolderPanel`,
//! `FileTable` и `FolderChangeMonitor`: он делает листинг каталога с
//! `ConfigurableFolderFilter`, показывает `ArchivePasswordDialog`, передаёт
//! детей в таблицу и лениво создаёт монитор изменений. Головная (headless)
//! версия порта сохраняет события и наблюдение за текущим каталогом, а работу
//! Swing заменяет трейт [`LocationHost`].
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md` #77):
//!
//! - [`LocationHost`] — замена `FolderPanel`/`MainFrame`/`FileTable`:
//!   `set_progress_value`, `set_no_events_mode`, `set_current_folder`,
//!   `selected_file`, `is_foreground_active`, `is_file_table_auto_refreshable`;
//! - листинг идёт без `ConfigurableFolderFilter` (фильтр отображения — забота
//!   хоста/GUI) и без повтора с `ArchivePasswordDialog` (интерактивный пароль
//!   архива в headless-ядре не запрашивается);
//! - `FolderChangeMonitor` не создаётся лениво внутри `LocationManager`:
//!   монитор регистрируется вызывающим кодом (`FolderChangeMonitors::add`);
//! - `GlobalLocationHistory` не подписывается автоматически (нет глобального
//!   синглтона);
//! - слушатели хранятся слабо (`Weak`), как `WeakHashMap` в Java, но
//!   вызываются в порядке регистрации (в Java порядок `WeakHashMap` не
//!   определён) и без удержания блокировки во время вызова (Java `synchronized`
//!   допускает реентрантный вызов).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use mc_vfs::{FileError, FileHandle, FileUrl, MonitoredFile};

/// Событие смены локации (`LocationEvent`): URL каталога, который меняется или
/// изменился.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocationEvent {
    folder_url: FileUrl,
}

impl LocationEvent {
    /// Создаёт событие для URL каталога.
    #[must_use]
    pub const fn new(folder_url: FileUrl) -> Self {
        Self { folder_url }
    }

    /// URL каталога, который меняется или изменился (`getFolderURL`).
    #[must_use]
    pub const fn folder_url(&self) -> &FileUrl {
        &self.folder_url
    }
}

/// Слушатель смены локации (`LocationListener`).
///
/// Все методы имеют пустые реализации по умолчанию, как `default`-методы
/// Java-интерфейса.
pub trait LocationListener: Send + Sync {
    /// Текущий каталог меняется (`locationChanging`); всегда сопровождается
    /// одним из [`Self::location_changed`], [`Self::location_cancelled`],
    /// [`Self::location_failed`].
    fn location_changing(&self, _event: &LocationEvent) {}

    /// Текущий каталог изменён (`locationChanged`).
    fn location_changed(&self, _event: &LocationEvent) {}

    /// Смена каталога отменена пользователем (`locationCancelled`).
    fn location_cancelled(&self, _event: &LocationEvent) {}

    /// Смену каталога выполнить не удалось (`locationFailed`).
    fn location_failed(&self, _event: &LocationEvent) {}
}

/// Головной хост панели (замена Swing `FolderPanel`/`MainFrame`/`FileTable`).
///
/// Реализация (GUI фазы 11 или тестовый двойник) принимает от ядра
/// отображаемые данные и отвечает на вопросы о состоянии окна, которые в Java
/// задавались напрямую.
pub trait LocationHost: Send + Sync {
    /// Значение прогресс-бара адресной строки (`LocationTextField.setProgressValue`).
    fn set_progress_value(&self, value: i32);

    /// Блокировка действий на время смены каталога (`MainFrame.setNoEventsMode`).
    fn set_no_events_mode(&self, no_events: bool);

    /// Показывает новый текущий каталог и его детей
    /// (`FolderPanel.setCurrentFolder(folder, children, fileToSelect, changeLockedTab)`).
    fn set_current_folder(
        &self,
        folder: &FileHandle,
        children: &[FileHandle],
        file_to_select: Option<&FileHandle>,
        change_locked_tab: bool,
    );

    /// Выбранный в таблице файл (`FileTable.getSelectedFile`).
    fn selected_file(&self) -> Option<FileHandle>;

    /// Активно ли окно панели (`MainFrame.isForegroundActive`).
    fn is_foreground_active(&self) -> bool;

    /// Можно ли автоматически обновлять таблицу файлов
    /// (`!fileTable.isActiveTable() || fileTable.isFocusOwner()`).
    fn is_file_table_auto_refreshable(&self) -> bool;
}

struct LocationManagerInner {
    host: Arc<dyn LocationHost>,
    listeners: Mutex<Vec<Weak<dyn LocationListener>>>,
    current_folder: Mutex<Option<MonitoredFile>>,
    first_run: AtomicBool,
}

/// Менеджер текущей локации панели (`LocationManager`).
///
/// Клонируемый хендл: клоны разделяют состояние.
#[derive(Clone)]
pub struct LocationManager {
    inner: Arc<LocationManagerInner>,
}

impl LocationManager {
    /// Создаёт менеджер для хоста `host` (слушателей и текущий каталог не
    /// задаёт — в Java конструктор подписывал `GlobalLocationHistory`).
    #[must_use]
    pub fn new(host: Arc<dyn LocationHost>) -> Self {
        Self {
            inner: Arc::new(LocationManagerInner {
                host,
                listeners: Mutex::new(Vec::new()),
                current_folder: Mutex::new(None),
                first_run: AtomicBool::new(true),
            }),
        }
    }

    fn lock_state<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
        lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Устанавливает текущий каталог (`setCurrentFolder(folder, fileToSelect,
    /// changeLockedTab, fire)`): начинает слежение за изменениями, листит
    /// детей, отдаёт их хосту, останавливает слежение за прежним каталогом и
    /// (при `fire`) шлёт `locationChanged`.
    ///
    /// Как и в Java, ошибка листинга при первой установке каталога
    /// проглатывается (хост получает пустой список детей), а при последующих —
    /// возвращается.
    ///
    /// # Errors
    ///
    /// Ошибка [`FileHandle::children`] каталога, если первая установка
    /// каталога уже завершилась успешно.
    pub fn set_current_folder(
        &self,
        folder: &FileHandle,
        file_to_select: Option<&FileHandle>,
        change_locked_tab: bool,
        fire: bool,
    ) -> Result<(), FileError> {
        let mut new_current = folder.to_monitored_file();
        new_current.start_watch();

        let children = match folder.children() {
            Ok(children) => {
                self.inner.first_run.store(false, Ordering::SeqCst);
                children
            }
            Err(error) => {
                if self.inner.first_run.load(Ordering::SeqCst) {
                    Vec::new()
                } else {
                    return Err(error);
                }
            }
        };

        self.inner.host.set_current_folder(folder, &children, file_to_select, change_locked_tab);

        {
            let mut current = Self::lock_state(&self.inner.current_folder);
            if let Some(previous) = current.as_mut() {
                previous.stop_watch();
            }
            *current = Some(new_current);
        }

        if fire {
            self.fire_location_changed(folder.url().clone());
        }
        Ok(())
    }

    /// Текущий каталог (`getCurrentFolder`): проксируемый файл наблюдаемого
    /// каталога, `None` до первой установки.
    #[must_use]
    pub fn current_folder(&self) -> Option<FileHandle> {
        Self::lock_state(&self.inner.current_folder)
            .as_ref()
            .map(|monitored| monitored.proxied().clone())
    }

    /// Изменился ли текущий каталог с прошлой проверки
    /// (`getCurrentFolder().isChanged(periodicCheck)`); без текущего каталога —
    /// `false`.
    #[must_use]
    pub fn current_folder_changed(&self, periodic_check: bool) -> bool {
        Self::lock_state(&self.inner.current_folder)
            .as_mut()
            .is_some_and(|monitored| monitored.is_changed(periodic_check))
    }

    /// Регистрирует слушателя (`addLocationListener`); хранится слабая
    /// ссылка, `Arc` держит вызывающий код.
    pub fn add_location_listener(&self, listener: &Arc<dyn LocationListener>) {
        let mut listeners = Self::lock_state(&self.inner.listeners);
        if !listeners
            .iter()
            .filter_map(Weak::upgrade)
            .any(|existing| Arc::ptr_eq(&existing, listener))
        {
            listeners.push(Arc::downgrade(listener));
        }
    }

    /// Удаляет слушателя (`removeLocationListener`) по равенству ссылок.
    pub fn remove_location_listener(&self, listener: &Arc<dyn LocationListener>) {
        let target = Arc::downgrade(listener);
        let mut listeners = Self::lock_state(&self.inner.listeners);
        listeners.retain(|weak| !Weak::ptr_eq(weak, &target));
    }

    fn notify(&self, folder_url: FileUrl, notify: fn(&dyn LocationListener, &LocationEvent)) {
        let listeners: Vec<Arc<dyn LocationListener>> = {
            let mut stored = Self::lock_state(&self.inner.listeners);
            stored.retain(|weak| weak.strong_count() > 0);
            stored.iter().filter_map(Weak::upgrade).collect()
        };
        let event = LocationEvent::new(folder_url);
        for listener in listeners {
            notify(listener.as_ref(), &event);
        }
    }

    /// Текущий каталог изменён (`fireLocationChanged`).
    pub fn fire_location_changed(&self, folder_url: FileUrl) {
        self.notify(folder_url, |listener, event| listener.location_changed(event));
    }

    /// Текущий каталог меняется (`fireLocationChanging`).
    pub fn fire_location_changing(&self, folder_url: FileUrl) {
        self.notify(folder_url, |listener, event| listener.location_changing(event));
    }

    /// Смена каталога отменена (`fireLocationCancelled`).
    pub fn fire_location_cancelled(&self, folder_url: FileUrl) {
        self.notify(folder_url, |listener, event| listener.location_cancelled(event));
    }

    /// Смена каталога не удалась (`fireLocationFailed`).
    pub fn fire_location_failed(&self, folder_url: FileUrl) {
        self.notify(folder_url, |listener, event| listener.location_failed(event));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::RecordingHost;
    use mc_testkit::TempDir;
    use mc_vfs_local::LocalProtocolProvider;
    use std::path::Path;
    use std::sync::Mutex as StdMutex;

    fn registry() -> mc_vfs::SchemeRegistry {
        let mut registry = mc_vfs::SchemeRegistry::with_builtin_handlers("");
        LocalProtocolProvider::register(&mut registry);
        registry
    }

    fn local_handle(path: &Path) -> FileHandle {
        let registry = registry();
        let url = mc_vfs::FileUrl::parse(&path.to_string_lossy(), &registry).expect("url");
        registry.get_file(&url).expect("file")
    }

    #[derive(Default)]
    struct Events {
        log: StdMutex<Vec<String>>,
    }

    impl LocationListener for Events {
        fn location_changing(&self, event: &LocationEvent) {
            self.log.lock().expect("lock").push(format!("changing:{}", event.folder_url()));
        }

        fn location_changed(&self, event: &LocationEvent) {
            self.log.lock().expect("lock").push(format!("changed:{}", event.folder_url()));
        }

        fn location_cancelled(&self, event: &LocationEvent) {
            self.log.lock().expect("lock").push(format!("cancelled:{}", event.folder_url()));
        }

        fn location_failed(&self, event: &LocationEvent) {
            self.log.lock().expect("lock").push(format!("failed:{}", event.folder_url()));
        }
    }

    impl Events {
        fn take(&self) -> Vec<String> {
            std::mem::take(&mut *self.log.lock().expect("lock"))
        }
    }

    #[test]
    fn location_event__new__exposes_url() {
        let url = FileUrl::parse("file:///a", &registry()).expect("url");
        let event = LocationEvent::new(url.clone());
        assert_eq!(event.folder_url(), &url);
        assert_eq!(event.clone(), event);
    }

    #[test]
    fn listener__default_methods__do_nothing() {
        struct OnlyChanged;
        impl LocationListener for OnlyChanged {
            fn location_changed(&self, _event: &LocationEvent) {}
        }
        let listener = OnlyChanged;
        let event = LocationEvent::new(FileUrl::parse("file:///a", &registry()).expect("url"));
        listener.location_changing(&event);
        listener.location_changed(&event);
        listener.location_cancelled(&event);
        listener.location_failed(&event);
    }

    #[test]
    fn set_current_folder__first_folder__lists_children_presents_and_fires() {
        let dir = TempDir::new("core-location-first").expect("temp dir");
        std::fs::create_dir(dir.path().join("sub")).expect("subdir");
        std::fs::write(dir.path().join("file.txt"), "x").expect("file");
        let host = Arc::new(RecordingHost::new());
        let manager = LocationManager::new(Arc::clone(&host) as Arc<dyn LocationHost>);
        let events = Arc::new(Events::default());
        manager.add_location_listener(&(Arc::clone(&events) as Arc<dyn LocationListener>));
        let folder = local_handle(dir.path());
        let select = local_handle(&dir.path().join("file.txt"));
        manager.set_current_folder(&folder, Some(&select), true, true).expect("set");
        assert_eq!(manager.current_folder().expect("current"), folder);
        let presented = host.presented();
        assert_eq!(presented.len(), 1);
        assert_eq!(presented[0].folder, folder);
        assert_eq!(presented[0].file_to_select, Some(select));
        assert!(presented[0].change_locked_tab);
        let mut names: Vec<String> =
            presented[0].children.iter().map(|child| child.name().to_owned()).collect();
        names.sort();
        assert_eq!(names, vec!["file.txt".to_owned(), "sub".to_owned()]);
        assert_eq!(events.take(), vec![format!("changed:{}", folder.url())]);
    }

    #[test]
    fn set_current_folder__fire_false__no_event_and_stops_previous_watch() {
        let first = TempDir::new("core-location-a").expect("temp dir");
        let second = TempDir::new("core-location-b").expect("temp dir");
        let host = Arc::new(RecordingHost::new());
        let manager = LocationManager::new(Arc::clone(&host) as Arc<dyn LocationHost>);
        let events = Arc::new(Events::default());
        manager.add_location_listener(&(Arc::clone(&events) as Arc<dyn LocationListener>));
        let first_folder = local_handle(first.path());
        let second_folder = local_handle(second.path());
        manager.set_current_folder(&first_folder, None, false, true).expect("first");
        let _ = events.take();
        manager.set_current_folder(&second_folder, None, false, false).expect("second");
        assert_eq!(events.take(), Vec::<String>::new());
        assert_eq!(manager.current_folder().expect("current"), second_folder);
        assert_eq!(host.presented().len(), 2);
    }

    #[test]
    fn set_current_folder__first_listing_error__empty_children_and_no_fire_failure() {
        let dir = TempDir::new("core-location-error").expect("temp dir");
        let missing = local_handle(&dir.path().join("missing"));
        let host = Arc::new(RecordingHost::new());
        let manager = LocationManager::new(Arc::clone(&host) as Arc<dyn LocationHost>);
        // Первая установка: ошибка листинга проглатывается (children пуст).
        manager.set_current_folder(&missing, None, false, true).expect("swallowed");
        assert_eq!(host.presented()[0].children.len(), 0);
        assert_eq!(manager.current_folder().expect("current"), missing);
        // Первая установка не завершилась успешно => ошибка снова проглатывается.
        let other_missing = local_handle(&dir.path().join("missing2"));
        manager.set_current_folder(&other_missing, None, false, false).expect("still first run");
        // После успешного листинга ошибка возвращается.
        let real = local_handle(dir.path());
        manager.set_current_folder(&real, None, false, true).expect("ok");
        let error = manager.set_current_folder(&missing, None, false, true).expect_err("error");
        assert!(matches!(error, FileError::Io(_)));
    }

    #[test]
    fn current_folder_changed__date_changes__detects_change() {
        let dir = TempDir::new("core-location-changed").expect("temp dir");
        let host = Arc::new(RecordingHost::new());
        let manager = LocationManager::new(Arc::clone(&host) as Arc<dyn LocationHost>);
        assert!(!manager.current_folder_changed(true));
        let folder = local_handle(dir.path());
        manager.set_current_folder(&folder, None, false, false).expect("set");
        assert!(!manager.current_folder_changed(true));
        std::fs::write(dir.path().join("new.txt"), "x").expect("write");
        let changed = folder.children().expect("children");
        assert_eq!(changed.len(), 1);
        std::fs::write(dir.path().join("new2.txt"), "y").expect("write");
        assert!(manager.current_folder_changed(false) || manager.current_folder_changed(true));
        assert_eq!(manager.current_folder().expect("current"), folder);
    }

    #[test]
    fn listeners__weak_and_removed__not_called() {
        let host = Arc::new(RecordingHost::new());
        let manager = LocationManager::new(Arc::clone(&host) as Arc<dyn LocationHost>);
        let events = Arc::new(Events::default());
        let as_listener: Arc<dyn LocationListener> =
            Arc::clone(&events) as Arc<dyn LocationListener>;
        manager.add_location_listener(&Arc::clone(&as_listener));
        // Повторная регистрация того же слушателя не дублирует вызовы.
        manager.add_location_listener(&Arc::clone(&as_listener));
        let url = FileUrl::parse("file:///x", &registry()).expect("url");
        manager.fire_location_changing(url.clone());
        manager.fire_location_cancelled(url.clone());
        manager.fire_location_failed(url.clone());
        assert_eq!(
            events.take(),
            vec![
                "changing:file:///x".to_owned(),
                "cancelled:file:///x".to_owned(),
                "failed:file:///x".to_owned(),
            ]
        );
        manager.remove_location_listener(&as_listener);
        manager.fire_location_failed(url);
        assert_eq!(events.take().len(), 0);

        // Слабые ссылки: упавший слушатель удаляется при следующей рассылке.
        {
            let ephemeral = Arc::new(Events::default());
            manager.add_location_listener(&(Arc::clone(&ephemeral) as Arc<dyn LocationListener>));
        }
        manager.fire_location_changing(FileUrl::parse("file:///y", &registry()).expect("url"));
        assert_eq!(events.take().len(), 0);
    }
}
