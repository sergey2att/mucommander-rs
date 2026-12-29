//! Смена текущего каталога панели (`LocationChanger`).
//!
//! В Java `LocationChanger` держит `MainFrame`/`FolderPanel`/`LocationManager`,
//! запускает `BrowseLocationThread`/`SearchUpdaterThread` в отдельном потоке и
//! не даёт двум сменам каталога идти одновременно (`FOLDER_CHANGE_LOCK`).
//! Головная версия порта сохраняет этот контракт: зависимости собраны в
//! [`LocationOptions`], диалоги/аутентификация — в трейтах
//! [`LocationDialogs`]/[`LocationAuth`], Swing-курсор и вкладки не портированы.
//!
//! Отличия от Java-оригинала (см. `docs/BACKLOG.md` #77):
//!
//! - `changeFolderThread` записывается до запуска потока (в Java — после
//!   `thread.start()`), иначе быстрый поток успевал очистить поле и оно
//!   навсегда оставалось непустым; из-за этого слушатель `locationChanging`
//!   видит `is_folder_changing() == true`;
//! - `tryChangeCurrentFolderInternal(tab, runnable)` принимает URL и
//!   выбранный файл вместо `FileTableTab`, выполняется синхронно (EDT нет);
//!   `tab.setSelectedFile(null)` и `foldersTreePanel.refreshFolder` не
//!   портированы;
//! - `SearchUpdaterThread` для схемы `find` появится в `mc-search` (этап 8.8):
//!   пока `find://` открывается обычным [`BrowseLocationThread`](crate::BrowseLocationThread);
//! - ошибка `thread::Builder::spawn` очищает состояние и шлёт `locationFailed`
//!   (в Java исключение `Thread.start` улетало вызывающему коду);
//! - `getWorkableLocation`, не нашедший рабочего каталога, возвращает
//!   `NullableFile` (в Java возвращался `null` и дальше был бы NPE);
//! - при ошибке `getWorkableFolder`, вернувшего `null`, показывается диалог
//!   «каталог не существует» (в Java — NPE).

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mc_job::Clock;
use mc_prefs::Preferences;
use mc_translator::Translator;
use mc_vfs::{FileError, FileHandle, FileUrl, SchemeRegistry};
use mc_vfs_local::LocalFile;

use crate::browse_location::BrowseLocationThread;
use crate::change_folder::ChangeFolderThread;
use crate::dialog::{CredentialsMapping, LocationAuth, LocationDialogs};
use crate::global_history::GlobalLocationHistory;
use crate::location::{LocationHost, LocationManager};
use crate::nullable_file::NullableFile;

/// Параметры создания [`LocationChanger`]: зависимости панели.
pub struct LocationOptions {
    /// Реестр схем/провайдеров (роль `FileFactory`).
    pub registry: Arc<SchemeRegistry>,
    /// Настройки (`CdFollowsSymlinks`).
    pub preferences: Arc<Preferences>,
    /// Переводчик текстов диалогов.
    pub translator: Arc<Translator>,
    /// Хост панели (замена `FolderPanel`/`MainFrame`/`FileTable`).
    pub host: Arc<dyn LocationHost>,
    /// Обработчики диалогов.
    pub dialogs: Arc<dyn LocationDialogs>,
    /// Аутентификация (замена `CredentialsManager`/`AuthDialog`).
    pub auth: Arc<dyn LocationAuth>,
    /// Менеджер текущей локации этой панели.
    pub location_manager: LocationManager,
    /// Глобальная история локаций (для вопроса «browse or download»).
    pub global_history: GlobalLocationHistory,
    /// Источник времени (`lastFolderChangeTime`).
    pub clock: Arc<dyn Clock>,
}

pub(crate) struct CoreContext {
    pub(crate) registry: Arc<SchemeRegistry>,
    pub(crate) preferences: Arc<Preferences>,
    pub(crate) translator: Arc<Translator>,
    pub(crate) host: Arc<dyn LocationHost>,
    pub(crate) dialogs: Arc<dyn LocationDialogs>,
    pub(crate) auth: Arc<dyn LocationAuth>,
    pub(crate) location_manager: LocationManager,
    pub(crate) global_history: GlobalLocationHistory,
    pub(crate) clock: Arc<dyn Clock>,
    last_folder_change_time: AtomicI64,
}

impl CoreContext {
    pub(crate) fn show_folder_does_not_exist(&self) {
        let title = self.translator.get("table.folder_access_error_title");
        let message = self.translator.get("folder_does_not_exist");
        self.dialogs.show_folder_does_not_exist(&title, &message);
    }

    pub(crate) fn show_failed_to_read_folder(&self) {
        let title = self.translator.get("table.folder_access_error_title");
        let message = self.translator.get("failed_to_read_folder");
        self.dialogs.show_failed_to_read_folder(&title, &message);
    }

    pub(crate) fn show_access_error(&self, error: &FileError) {
        let title = self.translator.get("table.folder_access_error_title");
        let message = self.translator.get("table.folder_access_error");
        let detail = error.to_string();
        self.dialogs.show_access_error(&title, &message, Some(&detail));
    }

    /// `getWorkableFolder`: первый существующий родитель, иначе первый
    /// существующий локальный том (`LocalFile.getVolumes`), иначе `None`.
    pub(crate) fn get_workable_folder(folder: &FileHandle) -> Option<FileHandle> {
        let mut current = folder.clone();
        while let Some(parent) = current.parent() {
            if parent.exists() {
                return Some(parent);
            }
            current = parent;
        }
        LocalFile::get_volumes().into_iter().find(|volume| volume.exists())
    }

    /// `LocationChanger.setCurrentFolder`: запоминает время смены каталога и
    /// вызывает [`LocationManager::set_current_folder`].
    pub(crate) fn set_current_folder(
        &self,
        folder: &FileHandle,
        file_to_select: Option<&FileHandle>,
        change_locked_tab: bool,
        fire_location_changed: bool,
    ) -> Result<(), FileError> {
        self.last_folder_change_time.store(self.clock.now_millis(), Ordering::SeqCst);
        self.location_manager.set_current_folder(
            folder,
            file_to_select,
            change_locked_tab,
            fire_location_changed,
        )
    }

    pub(crate) fn last_folder_change_time(&self) -> i64 {
        self.last_folder_change_time.load(Ordering::SeqCst)
    }
}

/// Смена текущего каталога панели (`LocationChanger`).
///
/// Клонируемый хендл: клоны разделяют состояние панели.
#[derive(Clone)]
pub struct LocationChanger {
    context: Arc<CoreContext>,
    change_folder_thread: Arc<Mutex<Option<ChangeFolderThread>>>,
}

impl LocationChanger {
    /// Создаёт хендл с заданными зависимостями.
    #[must_use]
    pub fn new(options: LocationOptions) -> Self {
        Self {
            context: Arc::new(CoreContext {
                registry: options.registry,
                preferences: options.preferences,
                translator: options.translator,
                host: options.host,
                dialogs: options.dialogs,
                auth: options.auth,
                location_manager: options.location_manager,
                global_history: options.global_history,
                clock: options.clock,
                last_folder_change_time: AtomicI64::new(0),
            }),
            change_folder_thread: Arc::new(Mutex::new(None)),
        }
    }

    fn lock_slot(&self) -> MutexGuard<'_, Option<ChangeFolderThread>> {
        self.change_folder_thread.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Внутренняя смена каталога по URL с колбэком после установки
    /// (`tryChangeCurrentFolderInternal(tab, runnable)`): берёт «рабочую»
    /// локацию (`getWorkableLocation`), устанавливает каталог с выбранным
    /// файлом и вызывает `after` (в Java — в `finally`).
    ///
    /// Выполняется синхронно: EDT в headless-ядре нет (Java-ветка
    /// `EventQueue.isDispatchThread()` запускала отдельный поток).
    ///
    /// # Errors
    ///
    /// Ошибка [`LocationManager::set_current_folder`].
    pub fn try_change_current_folder_internal(
        &self,
        folder_url: &FileUrl,
        selected_file: Option<&FileHandle>,
        after: &dyn Fn(),
    ) -> Result<(), FileError> {
        let context = &self.context;
        context.host.set_no_events_mode(true);
        let folder = Self::get_workable_location(context, folder_url);
        let result = context.set_current_folder(&folder, selected_file, true, true);
        context.host.set_no_events_mode(false);
        after();
        result
    }

    /// Рабочая локация для URL (`getWorkableLocation`): существующий файл;
    /// иначе `NullableFile`, для схемы `file` — ближайший существующий
    /// родитель или первый локальный том (`getWorkableFolder`).
    // Ветка `None` защитная (локальный том обычно есть), поэтому замыкание
    // `map_or_else` не используется — оно осталось бы непокрытой функцией.
    #[allow(clippy::option_if_let_else)]
    fn get_workable_location(context: &CoreContext, folder_url: &FileUrl) -> FileHandle {
        let local = folder_url.scheme() == mc_vfs::protocol::FILE;
        match context.registry.get_file(folder_url) {
            Ok(folder) if folder.exists() => folder,
            Ok(folder) if local => match CoreContext::get_workable_folder(&folder) {
                Some(workable) => workable,
                None => NullableFile::handle(folder_url.clone()),
            },
            Ok(folder) => folder,
            Err(_) => {
                let nullable = NullableFile::handle(folder_url.clone());
                if local {
                    CoreContext::get_workable_folder(&nullable).unwrap_or(nullable)
                } else {
                    nullable
                }
            }
        }
    }

    /// Смена каталога на файл (`tryChangeCurrentFolder(folder, changeLockedTab)`).
    pub fn try_change_current_folder(
        &self,
        folder: &FileHandle,
        change_locked_tab: bool,
    ) -> Option<ChangeFolderThread> {
        self.try_change_current_folder_with(true, folder, None, false, change_locked_tab)
    }

    /// Полная форма `tryChangeCurrentFolder(boolean internal, folder,
    /// selectThisFileAfter, findWorkableFolder, changeLockedTab)`.
    ///
    /// `None` — смена каталога уже идёт (`changeFolderThread != null`) или
    /// рабочий поток не удалось запустить.
    pub fn try_change_current_folder_with(
        &self,
        internal: bool,
        folder: &FileHandle,
        select_this_file_after: Option<&FileHandle>,
        find_workable_folder: bool,
        change_locked_tab: bool,
    ) -> Option<ChangeFolderThread> {
        // ponytail: find:// всегда идёт через BrowseLocationThread; SearchUpdaterThread
        // появится вместе с mc-search (этап 8.8).
        let _ = internal;
        let task: Arc<dyn crate::change_folder::ChangeFolderTask> =
            Arc::new(BrowseLocationThread::from_file(
                Arc::clone(&self.context),
                Arc::downgrade(&self.change_folder_thread),
                folder,
                find_workable_folder,
                change_locked_tab,
                select_this_file_after.cloned(),
            ));
        self.start_task(task, folder.url())
    }

    /// Смена каталога по строке пути (`tryChangeCurrentFolder(String)`):
    /// неразбираемый путь показывает диалог «каталог не существует».
    pub fn try_change_current_folder_path(&self, folder_path: &str) -> Option<ChangeFolderThread> {
        FileUrl::parse(folder_path, &self.context.registry).map_or_else(
            |_| {
                self.context.show_folder_does_not_exist();
                None
            },
            |url| self.try_change_current_folder_url_with_credentials(&url, None, false),
        )
    }

    /// Смена каталога по URL (`tryChangeCurrentFolder(FileURL, changeLockedTab)`).
    pub fn try_change_current_folder_url(
        &self,
        folder_url: &FileUrl,
        change_locked_tab: bool,
    ) -> Option<ChangeFolderThread> {
        self.try_change_current_folder_url_with_credentials(folder_url, None, change_locked_tab)
    }

    /// Смена каталога по URL с явными учётными данными
    /// (`tryChangeCurrentFolder(FileURL, CredentialsMapping, changeLockedTab)`).
    pub fn try_change_current_folder_url_with_credentials(
        &self,
        folder_url: &FileUrl,
        credentials_mapping: Option<CredentialsMapping>,
        change_locked_tab: bool,
    ) -> Option<ChangeFolderThread> {
        let task = Arc::new(BrowseLocationThread::from_url(
            Arc::clone(&self.context),
            Arc::downgrade(&self.change_folder_thread),
            folder_url.clone(),
            credentials_mapping,
            change_locked_tab,
            None,
        ));
        self.start_task(task, folder_url)
    }

    /// Смена каталога по URL с разрешением файла через реестр — то, что делает
    /// `FolderPanel.tryChangeCurrentFolder(FileURL)` (используется историей
    /// [`LocalLocationHistory`](crate::LocalLocationHistory)).
    pub fn try_change_current_folder_url_resolved(
        &self,
        folder_url: &FileUrl,
    ) -> Option<ChangeFolderThread> {
        let folder = self.context.registry.get_file(folder_url).ok()?;
        self.try_change_current_folder_with(true, &folder, None, false, false)
    }

    fn start_task(
        &self,
        task: Arc<dyn crate::change_folder::ChangeFolderTask>,
        folder_url: &FileUrl,
    ) -> Option<ChangeFolderThread> {
        let thread = {
            let mut slot = self.lock_slot();
            if slot.is_some() {
                return None;
            }
            let thread = ChangeFolderThread::new(task);
            *slot = Some(thread.clone());
            thread
        };
        if thread.start(&self.context.location_manager, folder_url).is_err() {
            thread.cleanup(false);
            return None;
        }
        Some(thread)
    }

    /// Обновление текущего каталога (`tryRefreshCurrentFolder(internal)`).
    pub fn try_refresh_current_folder(&self, internal: bool) {
        self.try_refresh_current_folder_selecting(None, internal);
    }

    /// Обновление текущего каталога с выбором файла после
    /// (`tryRefreshCurrentFolder(selectThisFileAfter, internal)`).
    ///
    /// Дерево каталогов (`foldersTreePanel.refreshFolder`) не портировано.
    pub fn try_refresh_current_folder_selecting(
        &self,
        select_this_file_after: Option<&FileHandle>,
        internal: bool,
    ) {
        let Some(current) = self.context.location_manager.current_folder() else {
            return;
        };
        self.try_change_current_folder_with(internal, &current, select_this_file_after, true, true);
    }

    /// Устанавливает текущий каталог (`setCurrentFolder(folder, fileToSelect,
    /// changeLockedTab, fireLocationChanged)`): запоминает
    /// `lastFolderChangeTime` и делегирует в [`LocationManager`].
    ///
    /// # Errors
    ///
    /// Ошибка листинга [`LocationManager::set_current_folder`].
    pub fn set_current_folder(
        &self,
        folder: &FileHandle,
        file_to_select: Option<&FileHandle>,
        change_locked_tab: bool,
        fire_location_changed: bool,
    ) -> Result<(), FileError> {
        self.context.set_current_folder(
            folder,
            file_to_select,
            change_locked_tab,
            fire_location_changed,
        )
    }

    /// Время завершения последней успешной смены каталога
    /// (`getLastFolderChangeTime`).
    #[must_use]
    pub fn last_folder_change_time(&self) -> i64 {
        self.context.last_folder_change_time()
    }

    /// Пытается остановить текущий поток смены каталога
    /// (`tryKillChangeFolderThread`).
    pub fn try_kill_change_folder_thread(&self) -> bool {
        let thread = self.lock_slot().clone();
        thread.is_some_and(|thread| thread.try_kill())
    }

    /// Идёт ли сейчас смена каталога (`isFolderChanging`).
    #[must_use]
    pub fn is_folder_changing(&self) -> bool {
        self.lock_slot().is_some()
    }

    /// «Рабочий» каталог для несуществующего (`getWorkableFolder`).
    #[must_use]
    pub fn get_workable_folder(&self, folder: &FileHandle) -> Option<FileHandle> {
        CoreContext::get_workable_folder(folder)
    }

    /// Показывает диалог «каталог не существует» (`showFolderDoesNotExistDialog`).
    pub fn show_folder_does_not_exist_dialog(&self) {
        self.context.show_folder_does_not_exist();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialog::NoopDialogs;
    use crate::test_support::{FakeClock, FnProvider, StubFile, TestEnv};
    use mc_testkit::TempDir;
    use std::sync::Condvar;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    fn env() -> TestEnv {
        TestEnv::new(Arc::new(FakeClock::new(10_000)))
    }

    #[test]
    fn new__initial_state__not_changing_and_zero_time() {
        let env = env();
        assert!(!env.changer.is_folder_changing());
        assert_eq!(env.changer.last_folder_change_time(), 0);
        assert!(!env.changer.try_kill_change_folder_thread());
    }

    #[test]
    fn set_current_folder__existing_directory__updates_time_and_presents() {
        let clock = Arc::new(FakeClock::new(0));
        let env = TestEnv::new(Arc::clone(&clock));
        let dir = TempDir::new("core-changer-set").expect("temp dir");
        let folder = env.handle(dir.path());
        clock.set(12_345);
        env.changer.set_current_folder(&folder, None, true, true).expect("set");
        assert_eq!(env.changer.last_folder_change_time(), 12_345);
        assert_eq!(env.location_manager.current_folder().expect("current"), folder);
        assert_eq!(env.events.take(), vec![format!("changed:{}", folder.url())]);
        assert_eq!(env.host.presented()[0].folder, folder);
        assert!(env.host.presented()[0].change_locked_tab);
    }

    #[test]
    fn set_current_folder__fire_false__silent() {
        let env = env();
        let dir = TempDir::new("core-changer-silent").expect("temp dir");
        let folder = env.handle(dir.path());
        env.changer.set_current_folder(&folder, None, false, false).expect("set");
        assert_eq!(env.events.take().len(), 0);
        assert_eq!(env.location_manager.current_folder().expect("current"), folder);
    }

    #[test]
    fn set_current_folder__error_after_first_success__err() {
        let env = env();
        let dir = TempDir::new("core-changer-error").expect("temp dir");
        env.changer.set_current_folder(&env.handle(dir.path()), None, false, true).expect("first");
        let missing = env.handle(&dir.path().join("missing"));
        let error = env.changer.set_current_folder(&missing, None, false, true).expect_err("error");
        assert!(matches!(error, FileError::Io(_)));
    }

    #[test]
    fn try_change_current_folder__directory__changes_and_reports_progress() {
        let env = env();
        let dir = TempDir::new("core-changer-change").expect("temp dir");
        std::fs::write(dir.path().join("file.txt"), "x").expect("write");
        let folder = env.handle(dir.path());
        let thread = env.changer.try_change_current_folder(&folder, true).expect("thread");
        env.wait_folder_change();
        assert!(!thread.is_killed());
        assert_eq!(env.location_manager.current_folder().expect("current"), folder);
        assert_eq!(env.host.progress_values(), vec![10, 50, 75, 95, 0]);
        assert_eq!(env.host.no_events(), vec![true, false]);
        assert_eq!(
            env.events.take(),
            vec![format!("changing:{}", folder.url()), format!("changed:{}", folder.url())]
        );
        let presented = env.host.presented();
        assert_eq!(presented.len(), 1);
        assert_eq!(presented[0].children.len(), 1);
        assert!(presented[0].change_locked_tab);
        assert!(!env.changer.is_folder_changing());
        assert_eq!(env.changer.last_folder_change_time(), 10_000);
    }

    #[test]
    fn try_change_current_folder_with__select_file__forwarded_to_host() {
        let env = env();
        let dir = TempDir::new("core-changer-select").expect("temp dir");
        std::fs::write(dir.path().join("file.txt"), "x").expect("write");
        let folder = env.handle(dir.path());
        let file = env.handle(&dir.path().join("file.txt"));
        env.changer
            .try_change_current_folder_with(true, &folder, Some(&file), false, false)
            .expect("thread");
        env.wait_folder_change();
        let presented = env.host.presented();
        assert_eq!(presented[0].file_to_select.as_ref(), Some(&file));
        assert!(!presented[0].change_locked_tab);
    }

    #[test]
    fn try_change_current_folder__while_in_flight__returns_none() {
        let (entered, entered_rx) = channel::<()>();
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let release_task = Arc::clone(&release);
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        mc_vfs_local::LocalProtocolProvider::register(&mut registry);
        registry.register_protocol(
            "slow",
            Arc::new(FnProvider(move |url: &FileUrl| {
                let _ = entered.send(());
                let (lock, condvar) = &*release_task;
                let mut released = lock.lock().expect("lock");
                while !*released {
                    released = condvar.wait(released).expect("wait");
                }
                drop(released);
                Ok(StubFile::directory(url.clone()).with_exists(false).handle())
            })),
        );
        let env = TestEnv::with_registry(Arc::new(FakeClock::new(0)), registry);
        let slow_url = env.url("slow://host/dir");
        let thread = env.changer.try_change_current_folder_url(&slow_url, false).expect("thread");
        entered_rx.recv_timeout(Duration::from_secs(5)).expect("entered");
        assert!(env.changer.is_folder_changing());
        let dir = TempDir::new("core-changer-busy").expect("temp dir");
        assert!(env.changer.try_change_current_folder(&env.handle(dir.path()), false).is_none());
        {
            let (lock, condvar) = &*release;
            *lock.lock().expect("lock") = true;
            condvar.notify_all();
        }
        env.wait_folder_change();
        assert!(!env.changer.is_folder_changing());
        assert!(!thread.is_killed());
        assert_eq!(env.dialogs.missing_count(), 1);
    }

    #[test]
    fn try_kill_change_folder_thread__in_flight__fires_location_cancelled() {
        let (entered, entered_rx) = channel::<()>();
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let release_task = Arc::clone(&release);
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        mc_vfs_local::LocalProtocolProvider::register(&mut registry);
        registry.register_protocol(
            "slow",
            Arc::new(FnProvider(move |url: &FileUrl| {
                let _ = entered.send(());
                let (lock, condvar) = &*release_task;
                let mut released = lock.lock().expect("lock");
                while !*released {
                    released = condvar.wait(released).expect("wait");
                }
                drop(released);
                Ok(StubFile::directory(url.clone()).with_exists(false).handle())
            })),
        );
        let env = TestEnv::with_registry(Arc::new(FakeClock::new(0)), registry);
        let slow_url = env.url("slow://host/dir");
        env.changer.try_change_current_folder_url(&slow_url, false).expect("thread");
        entered_rx.recv_timeout(Duration::from_secs(5)).expect("entered");
        assert!(env.changer.try_kill_change_folder_thread());
        {
            let (lock, condvar) = &*release;
            *lock.lock().expect("lock") = true;
            condvar.notify_all();
        }
        env.wait_folder_change();
        assert_eq!(
            env.events.take(),
            vec![format!("changing:{slow_url}"), format!("cancelled:{slow_url}")]
        );
        assert_eq!(env.dialogs.missing_count(), 0);
        assert_eq!(env.host.no_events(), vec![true, false]);
        assert_eq!(env.host.progress_values(), vec![10, 0]);
        assert!(!env.changer.try_kill_change_folder_thread());
    }

    #[test]
    fn try_kill_change_folder_thread__second_kill__cleanup_once() {
        let (entered, entered_rx) = channel::<()>();
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let release_task = Arc::clone(&release);
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        mc_vfs_local::LocalProtocolProvider::register(&mut registry);
        registry.register_protocol(
            "slow",
            Arc::new(FnProvider(move |url: &FileUrl| {
                let _ = entered.send(());
                let (lock, condvar) = &*release_task;
                let mut released = lock.lock().expect("lock");
                while !*released {
                    released = condvar.wait(released).expect("wait");
                }
                drop(released);
                Ok(StubFile::directory(url.clone()).with_exists(false).handle())
            })),
        );
        let env = TestEnv::with_registry(Arc::new(FakeClock::new(0)), registry);
        let slow_url = env.url("slow://host/dir");
        env.changer.try_change_current_folder_url(&slow_url, false).expect("thread");
        entered_rx.recv_timeout(Duration::from_secs(5)).expect("entered");
        assert!(env.changer.try_kill_change_folder_thread());
        assert!(env.changer.try_kill_change_folder_thread());
        // Второй tryKill уже выполнил cleanup(false) и снял поток со слота.
        assert!(!env.changer.is_folder_changing());
        assert_eq!(
            env.events.take(),
            vec![format!("changing:{slow_url}"), format!("cancelled:{slow_url}")]
        );
        {
            let (lock, condvar) = &*release;
            *lock.lock().expect("lock") = true;
            condvar.notify_all();
        }
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(env.events.take().len(), 0);
        assert_eq!(env.host.no_events(), vec![true, false]);
    }

    #[test]
    fn try_change_current_folder_path__invalid__dialog_and_none() {
        let env = env();
        assert!(env.changer.try_change_current_folder_path("not a valid url").is_none());
        let dialogs = env.dialogs.folder_does_not_exist.lock().expect("lock").clone();
        assert_eq!(dialogs.len(), 1);
        assert_eq!(dialogs[0].0, "Folder access error");
        assert_eq!(dialogs[0].1, "This folder doesn't exist or is not available.");
    }

    #[test]
    fn try_change_current_folder_path__directory__changes() {
        let env = env();
        let dir = TempDir::new("core-changer-path").expect("temp dir");
        let path = dir.path().to_string_lossy().into_owned();
        env.changer.try_change_current_folder_path(&path).expect("thread");
        env.wait_folder_change();
        assert_eq!(
            env.location_manager.current_folder().expect("current").absolute_path(),
            format!("{}/", env.url(&path).path())
        );
    }

    #[test]
    fn try_change_current_folder_url__missing__dialog_and_failed_event() {
        let env = env();
        let url = env.url("file:///definitely/nonexistent/folder");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.dialogs.missing_count(), 1);
        assert_eq!(env.events.take(), vec![format!("changing:{url}"), format!("failed:{url}")]);
        assert_eq!(env.host.progress_values(), vec![10, 25, 0]);
        assert_eq!(env.host.no_events(), vec![true, false]);
        assert!(env.location_manager.current_folder().is_none());
    }

    #[test]
    fn try_change_current_folder_url_with_credentials__mapping__adds_credentials_after_success() {
        let env = env();
        let dir = TempDir::new("core-changer-credentials").expect("temp dir");
        let url = env.url(&dir.path().to_string_lossy());
        let mapping = CredentialsMapping::new(
            mc_vfs::Credentials::new("user", "secret"),
            &env.url("file:///"),
            true,
        );
        env.changer
            .try_change_current_folder_url_with_credentials(&url, Some(mapping.clone()), false)
            .expect("thread");
        env.wait_folder_change();
        let added = env.auth.added.lock().expect("lock").clone();
        assert_eq!(added, vec![mapping]);
        let current = env.location_manager.current_folder().expect("current");
        assert_eq!(current.url().login(), Some("user"));
        assert_eq!(env.dialogs.missing_count(), 0);
    }

    #[test]
    fn try_refresh_current_folder__no_current_folder__noop() {
        let env = env();
        env.changer.try_refresh_current_folder(true);
        assert!(!env.changer.is_folder_changing());
        assert_eq!(env.host.presented().len(), 0);
    }

    #[test]
    fn try_refresh_current_folder_selecting__current_folder__reloads_with_selection() {
        let env = env();
        let dir = TempDir::new("core-changer-refresh").expect("temp dir");
        let folder = env.handle(dir.path());
        env.changer.set_current_folder(&folder, None, false, true).expect("set");
        let _ = env.events.take();
        std::fs::write(dir.path().join("new.txt"), "x").expect("write");
        let new_file = env.handle(&dir.path().join("new.txt"));
        env.changer.try_refresh_current_folder_selecting(Some(&new_file), true);
        env.wait_folder_change();
        let presented = env.host.presented();
        assert_eq!(presented.len(), 2);
        assert_eq!(presented[1].file_to_select.as_ref(), Some(&new_file));
        assert_eq!(presented[1].children.len(), 1);
        assert!(presented[1].change_locked_tab);
        // Обновление без выбора файла.
        env.changer.try_refresh_current_folder(true);
        env.wait_folder_change();
        let presented = env.host.presented();
        assert_eq!(presented.len(), 3);
        assert!(presented[2].file_to_select.is_none());
    }

    #[test]
    fn try_change_current_folder_internal__missing_child__navigates_to_existing_parent() {
        let env = env();
        let dir = TempDir::new("core-changer-internal").expect("temp dir");
        let existing = dir.path().join("existing");
        std::fs::create_dir(&existing).expect("mkdir");
        let url = env.url(&existing.join("missing").to_string_lossy());
        let called = AtomicBool::new(false);
        let after = || {
            called.store(true, Ordering::SeqCst);
        };
        env.changer
            .try_change_current_folder_internal(&url, None, &after)
            .expect("internal change");
        assert!(called.load(Ordering::SeqCst));
        assert_eq!(
            env.location_manager.current_folder().expect("current").absolute_path(),
            format!("{}/", existing.to_string_lossy())
        );
        assert_eq!(env.host.no_events(), vec![true, false]);
    }

    #[test]
    fn try_change_current_folder_internal__unresolvable_local__falls_back_to_volume() {
        // Реестр без локального провайдера: get_file даёт ошибку, локация
        // заменяется NullableFile и «рабочим» томом (первый существующий том).
        let registry = SchemeRegistry::with_builtin_handlers("");
        let env = TestEnv::with_registry(Arc::new(FakeClock::new(0)), registry);
        let url = env.url("file:///no/provider/here");
        let after = || {};
        env.changer.try_change_current_folder_internal(&url, None, &after).expect("volume");
        let current = env.location_manager.current_folder().expect("current");
        assert!(current.is_directory());
        assert!(current.exists());
    }

    #[test]
    fn try_change_current_folder_internal__listing_error__returns_err_after_callback() {
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        mc_vfs_local::LocalProtocolProvider::register(&mut registry);
        registry.register_protocol(
            "stub",
            Arc::new(FnProvider(|url: &FileUrl| {
                Ok(StubFile::directory(url.clone())
                    .with_exists(false)
                    .with_children(|| Err(FileError::Io(std::io::Error::other("denied"))))
                    .handle())
            })),
        );
        let env = TestEnv::with_registry(Arc::new(FakeClock::new(0)), registry);
        let dir = TempDir::new("core-changer-internal-err").expect("temp dir");
        // Первая установка каталога успешна => first_run = false.
        let local = env.url(&dir.path().to_string_lossy());
        env.changer.try_change_current_folder_internal(&local, None, &|| {}).expect("local");
        let stub_url = env.url("stub://host/dir");
        let called = AtomicBool::new(false);
        let result = env.changer.try_change_current_folder_internal(&stub_url, None, &|| {
            called.store(true, Ordering::SeqCst);
        });
        assert!(matches!(result, Err(FileError::Io(_))));
        assert!(called.load(Ordering::SeqCst));
        assert_eq!(env.host.no_events(), vec![true, false, true, false]);
    }

    #[test]
    fn try_change_current_folder_internal__first_listing_error__empty_children_ok() {
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        mc_vfs_local::LocalProtocolProvider::register(&mut registry);
        registry.register_protocol(
            "stub",
            Arc::new(FnProvider(|url: &FileUrl| {
                Ok(StubFile::directory(url.clone())
                    .with_exists(false)
                    .with_children(|| Err(FileError::Io(std::io::Error::other("denied"))))
                    .handle())
            })),
        );
        let env = TestEnv::with_registry(Arc::new(FakeClock::new(0)), registry);
        let stub_url = env.url("stub://host/dir");
        env.changer
            .try_change_current_folder_internal(&stub_url, None, &|| {})
            .expect("first run swallows error");
        assert_eq!(env.location_manager.current_folder().expect("current").url(), &stub_url);
        assert_eq!(env.host.presented()[0].children.len(), 0);
    }

    #[test]
    fn get_workable_folder__existing_parent__returns_parent() {
        let env = env();
        let dir = TempDir::new("core-changer-workable").expect("temp dir");
        let missing = env.handle(&dir.path().join("missing/deep"));
        let workable = env.changer.get_workable_folder(&missing).expect("workable");
        assert_eq!(workable.absolute_path(), format!("{}/", dir.path().to_string_lossy()));
    }

    #[test]
    fn get_workable_folder__nullable_file__returns_existing_volume() {
        let env = env();
        let nullable = NullableFile::handle(env.url("file:///no/such/dir"));
        let workable = env.changer.get_workable_folder(&nullable).expect("volume");
        assert!(workable.exists());
        assert!(workable.is_directory());
    }

    #[test]
    fn show_folder_does_not_exist_dialog__shows_translated_texts() {
        let env = env();
        env.changer.show_folder_does_not_exist_dialog();
        let dialogs = env.dialogs.folder_does_not_exist.lock().expect("lock").clone();
        assert_eq!(
            dialogs,
            vec![(
                "Folder access error".to_owned(),
                "This folder doesn't exist or is not available.".to_owned(),
            )]
        );
    }

    #[test]
    fn options__noop_dialogs__build_changer() {
        let dir = TempDir::new("core-changer-options").expect("temp dir");
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        mc_vfs_local::LocalProtocolProvider::register(&mut registry);
        let registry = Arc::new(registry);
        let host = Arc::new(crate::test_support::RecordingHost::new());
        let location_manager = LocationManager::new(Arc::clone(&host) as Arc<dyn LocationHost>);
        let changer = LocationChanger::new(LocationOptions {
            registry: Arc::clone(&registry),
            preferences: Arc::new(
                Preferences::new(std::env::temp_dir().join("mc-core-options-prefs.xml"))
                    .expect("prefs"),
            ),
            translator: crate::test_support::english(),
            host: Arc::clone(&host) as Arc<dyn LocationHost>,
            dialogs: Arc::new(NoopDialogs),
            auth: Arc::new(crate::dialog::NoopAuth),
            location_manager,
            global_history: GlobalLocationHistory::new(),
            clock: Arc::new(FakeClock::new(0)),
        });
        let folder = registry
            .get_file(&FileUrl::parse(&dir.path().to_string_lossy(), &registry).expect("url"))
            .expect("file");
        changer.try_change_current_folder(&folder, false).expect("thread");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while changer.is_folder_changing() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(host.presented().len(), 1);
    }
}
