//! Тестовые хелперы `mc-core`: управляемые часы, хост, диалоги,
//! аутентификация и сборка окружения смены каталога.

use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use mc_job::JobsManager;
use mc_job::clock::Clock;
use mc_prefs::Preferences;
use mc_translator::{Locale, Translator};
use mc_vfs::{
    EMPTY_FILE_PERMISSIONS, EMPTY_PERMISSION_BITS, File, FileError, FileHandle, FileOperation,
    FilePermissions, FileUrl, PermissionBits, ProtocolProvider, SchemeRegistry,
};
use mc_vfs_local::LocalProtocolProvider;

use crate::dialog::{
    AuthAnswer, BrowseLocationAction, CredentialsMapping, LocationAuth, LocationDialogs,
};
use crate::global_history::GlobalLocationHistory;
use crate::location::{LocationEvent, LocationHost, LocationListener, LocationManager};
use crate::location_changer::{LocationChanger, LocationOptions};

/// Английский переводчик по умолчанию.
pub fn english() -> Arc<Translator> {
    Arc::new(Translator::bundled(&Locale::english()).expect("translator"))
}

/// Часы с ручным управлением временем.
pub struct FakeClock {
    now: AtomicI64,
}

impl FakeClock {
    /// Часы, показывающие `now` мс.
    #[must_use]
    pub const fn new(now: i64) -> Self {
        Self { now: AtomicI64::new(now) }
    }

    /// Устанавливает время.
    pub fn set(&self, now: i64) {
        self.now.store(now, Ordering::SeqCst);
    }

    /// Сдвигает время.
    pub fn advance(&self, delta: i64) {
        self.now.fetch_add(delta, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now_millis(&self) -> i64 {
        self.now.load(Ordering::SeqCst)
    }
}

/// Часы с заданной последовательностью значений (для проверки среднего
/// времени проверки); после исчерпания возвращают последнее значение.
pub struct ScriptClock {
    values: Mutex<VecDeque<i64>>,
    last: AtomicI64,
}

impl ScriptClock {
    /// Часы, отдающие значения `values` по одному на каждый вызов.
    #[must_use]
    pub fn new(values: impl IntoIterator<Item = i64>) -> Self {
        Self { values: Mutex::new(values.into_iter().collect()), last: AtomicI64::new(0) }
    }
}

impl Clock for ScriptClock {
    fn now_millis(&self) -> i64 {
        let mut values = self.values.lock().unwrap_or_else(PoisonError::into_inner);
        values.pop_front().map_or_else(
            || self.last.load(Ordering::SeqCst),
            |value| {
                self.last.store(value, Ordering::SeqCst);
                value
            },
        )
    }
}

/// Показанный панели каталог (`FolderPanel.setCurrentFolder`).
#[derive(Debug, Clone)]
pub struct PresentedFolder {
    /// Каталог.
    pub folder: FileHandle,
    /// Дети каталога.
    pub children: Vec<FileHandle>,
    /// Файл для выбора после смены каталога.
    pub file_to_select: Option<FileHandle>,
    /// Флаг `changeLockedTab`.
    pub change_locked_tab: bool,
}

/// Записывающий хост панели (`FolderPanel`/`MainFrame`/`FileTable`).
pub struct RecordingHost {
    progress_values: Mutex<Vec<i32>>,
    no_events: Mutex<Vec<bool>>,
    presented: Mutex<Vec<PresentedFolder>>,
    selected: Mutex<Option<FileHandle>>,
    foreground_active: AtomicBool,
    auto_refreshable: AtomicBool,
}

impl Default for RecordingHost {
    fn default() -> Self {
        Self {
            progress_values: Mutex::new(Vec::new()),
            no_events: Mutex::new(Vec::new()),
            presented: Mutex::new(Vec::new()),
            selected: Mutex::new(None),
            foreground_active: AtomicBool::new(true),
            auto_refreshable: AtomicBool::new(true),
        }
    }
}

impl RecordingHost {
    /// Новый хост: окно активно, таблица обновляема, выбор пуст.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Все значения прогресса.
    #[must_use]
    pub fn progress_values(&self) -> Vec<i32> {
        self.progress_values.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Все значения `set_no_events_mode`.
    #[must_use]
    pub fn no_events(&self) -> Vec<bool> {
        self.no_events.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Все показанные каталоги.
    #[must_use]
    pub fn presented(&self) -> Vec<PresentedFolder> {
        self.presented.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Задаёт выбранный в таблице файл.
    pub fn set_selected(&self, file: Option<FileHandle>) {
        *self.selected.lock().unwrap_or_else(PoisonError::into_inner) = file;
    }

    /// Задаёт активность окна.
    pub fn set_foreground_active(&self, active: bool) {
        self.foreground_active.store(active, Ordering::SeqCst);
    }

    /// Задаёт обновляемость таблицы.
    pub fn set_auto_refreshable(&self, refreshable: bool) {
        self.auto_refreshable.store(refreshable, Ordering::SeqCst);
    }
}

impl LocationHost for RecordingHost {
    fn set_progress_value(&self, value: i32) {
        self.progress_values.lock().unwrap_or_else(PoisonError::into_inner).push(value);
    }

    fn set_no_events_mode(&self, no_events: bool) {
        self.no_events.lock().unwrap_or_else(PoisonError::into_inner).push(no_events);
    }

    fn set_current_folder(
        &self,
        folder: &FileHandle,
        children: &[FileHandle],
        file_to_select: Option<&FileHandle>,
        change_locked_tab: bool,
    ) {
        self.presented.lock().unwrap_or_else(PoisonError::into_inner).push(PresentedFolder {
            folder: folder.clone(),
            children: children.to_vec(),
            file_to_select: file_to_select.cloned(),
            change_locked_tab,
        });
    }

    fn selected_file(&self) -> Option<FileHandle> {
        self.selected.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn is_foreground_active(&self) -> bool {
        self.foreground_active.load(Ordering::SeqCst)
    }

    fn is_file_table_auto_refreshable(&self) -> bool {
        self.auto_refreshable.load(Ordering::SeqCst)
    }
}

/// Записывающие диалоги с очередью ответов на вопрос «browse or download».
#[derive(Default)]
pub struct RecordingDialogs {
    /// Вызовы `show_folder_does_not_exist` (`title`, `message`).
    pub folder_does_not_exist: Mutex<Vec<(String, String)>>,
    /// Вызовы `show_failed_to_read_folder` (`title`, `message`).
    pub failed_to_read_folder: Mutex<Vec<(String, String)>>,
    /// Вызовы `show_access_error` (`title`, `message`, `detail`).
    pub access_errors: Mutex<Vec<(String, String, Option<String>)>>,
    /// Запросы «browse or download» (`file name`, `message`, `actions`).
    pub ask_requests: Mutex<Vec<(String, String, Vec<BrowseLocationAction>)>>,
    /// Очередь ответов «browse or download».
    pub answers: Mutex<VecDeque<Option<BrowseLocationAction>>>,
    /// Запросы `show_download_dialog` (имена файлов).
    pub download_requests: Mutex<Vec<String>>,
}

impl RecordingDialogs {
    /// Пустые диалоги.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Добавляет ответ на вопрос «browse or download».
    pub fn push_answer(&self, answer: Option<BrowseLocationAction>) {
        self.answers.lock().unwrap_or_else(PoisonError::into_inner).push_back(answer);
    }

    /// Число показанных диалогов «каталог не существует».
    #[must_use]
    pub fn missing_count(&self) -> usize {
        self.folder_does_not_exist.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    /// Число диалогов «не удалось прочитать каталог».
    #[must_use]
    pub fn failed_to_read_count(&self) -> usize {
        self.failed_to_read_folder.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    /// Число диалогов ошибки доступа.
    #[must_use]
    pub fn access_error_count(&self) -> usize {
        self.access_errors.lock().unwrap_or_else(PoisonError::into_inner).len()
    }
}

impl LocationDialogs for RecordingDialogs {
    fn show_folder_does_not_exist(&self, title: &str, message: &str) {
        self.folder_does_not_exist
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((title.to_owned(), message.to_owned()));
    }

    fn show_failed_to_read_folder(&self, title: &str, message: &str) {
        self.failed_to_read_folder
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((title.to_owned(), message.to_owned()));
    }

    fn show_access_error(&self, title: &str, message: &str, detail: Option<&str>) {
        self.access_errors.lock().unwrap_or_else(PoisonError::into_inner).push((
            title.to_owned(),
            message.to_owned(),
            detail.map(str::to_owned),
        ));
    }

    fn ask_download_or_browse(
        &self,
        file: &FileHandle,
        message: &str,
        actions: &[BrowseLocationAction],
    ) -> Option<BrowseLocationAction> {
        self.ask_requests.lock().unwrap_or_else(PoisonError::into_inner).push((
            file.name().to_owned(),
            message.to_owned(),
            actions.to_vec(),
        ));
        self.answers.lock().unwrap_or_else(PoisonError::into_inner).pop_front().unwrap_or(None)
    }

    fn show_download_dialog(&self, file: &FileHandle) {
        self.download_requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(file.name().to_owned());
    }
}

/// Фейковая аутентификация: флаги сохранённых данных, очередь ответов
/// диалога и журналы вызовов. `authenticate` берётся из реализации по
/// умолчанию трейта (как `CredentialsManager.authenticate`).
#[derive(Default)]
pub struct FakeAuth {
    /// Есть ли сохранённые учётные данные.
    pub matching: AtomicBool,
    /// Есть ли SFTP-данные с приватным ключом.
    pub sftp_private_key: AtomicBool,
    /// Очередь ответов диалога аутентификации.
    pub answers: Mutex<VecDeque<AuthAnswer>>,
    /// Запросы диалога: `(url, auth_failed, error_message)`.
    pub asked: Mutex<Vec<(String, bool, Option<String>)>>,
    /// Сохранённые через `add_credentials` отображения.
    pub added: Mutex<Vec<CredentialsMapping>>,
}

impl FakeAuth {
    /// Пустая фейковая аутентификация.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Добавляет ответ диалога.
    pub fn push_answer(&self, answer: AuthAnswer) {
        self.answers.lock().unwrap_or_else(PoisonError::into_inner).push_back(answer);
    }
}

impl LocationAuth for FakeAuth {
    fn has_matching_credentials(&self, _url: &FileUrl) -> bool {
        self.matching.load(Ordering::SeqCst)
    }

    fn is_sftp_with_private_key(&self, _url: &FileUrl) -> bool {
        self.sftp_private_key.load(Ordering::SeqCst)
    }

    fn add_credentials(&self, mapping: &CredentialsMapping) {
        self.added.lock().unwrap_or_else(PoisonError::into_inner).push(mapping.clone());
    }

    fn ask_credentials(
        &self,
        url: &FileUrl,
        auth_failed: bool,
        error_message: Option<&str>,
    ) -> AuthAnswer {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner).push((
            url.to_string(),
            auth_failed,
            error_message.map(str::to_owned),
        ));
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or_else(AuthAnswer::cancelled)
    }
}

/// Слушатель событий локации, записывающий их в журнал.
#[derive(Default)]
pub struct RecordingListener {
    log: Mutex<Vec<String>>,
}

impl RecordingListener {
    /// Пустой журнал.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Забирает накопленные события (`changing:<url>`, `changed:<url>`,
    /// `cancelled:<url>`, `failed:<url>`).
    #[must_use]
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn push(&self, event: String) {
        self.log.lock().unwrap_or_else(PoisonError::into_inner).push(event);
    }
}

impl LocationListener for RecordingListener {
    fn location_changing(&self, event: &LocationEvent) {
        self.push(format!("changing:{}", event.folder_url()));
    }

    fn location_changed(&self, event: &LocationEvent) {
        self.push(format!("changed:{}", event.folder_url()));
    }

    fn location_cancelled(&self, event: &LocationEvent) {
        self.push(format!("cancelled:{}", event.folder_url()));
    }

    fn location_failed(&self, event: &LocationEvent) {
        self.push(format!("failed:{}", event.folder_url()));
    }
}

/// Собранное окружение панели для тестов смены каталога.
pub struct TestEnv {
    /// Хост панели.
    pub host: Arc<RecordingHost>,
    /// Диалоги.
    pub dialogs: Arc<RecordingDialogs>,
    /// Аутентификация.
    pub auth: Arc<FakeAuth>,
    /// Глобальная история.
    pub history: GlobalLocationHistory,
    /// Менеджер локации.
    pub location_manager: LocationManager,
    /// Смена каталога.
    pub changer: LocationChanger,
    /// Менеджер заданий.
    pub jobs: JobsManager,
    /// Часы.
    pub clock: Arc<dyn Clock>,
    /// Реестр схем с локальным провайдером.
    pub registry: Arc<SchemeRegistry>,
    /// Настройки.
    pub preferences: Arc<Preferences>,
    /// Журнал событий локации.
    pub events: Arc<RecordingListener>,
}

impl TestEnv {
    /// Собирает окружение с указанными часами и реестром по умолчанию (с
    /// локальным провайдером); `history` уже подписана на события локации.
    #[must_use]
    pub fn new(clock: Arc<FakeClock>) -> Self {
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        LocalProtocolProvider::register(&mut registry);
        Self::with_registry(clock, registry)
    }

    /// Собирает окружение с указанными часами и реестром схем.
    #[must_use]
    pub fn with_registry(clock: Arc<FakeClock>, registry: SchemeRegistry) -> Self {
        Self::with_any_clock(clock, registry)
    }

    /// Собирает окружение с произвольным источником времени и реестром схем.
    #[must_use]
    pub fn with_any_clock(clock: Arc<dyn Clock>, registry: SchemeRegistry) -> Self {
        let registry = Arc::new(registry);
        let host = Arc::new(RecordingHost::new());
        let dialogs = Arc::new(RecordingDialogs::new());
        let auth = Arc::new(FakeAuth::new());
        let history = GlobalLocationHistory::new();
        let translator = english();
        let preferences = Arc::new(
            Preferences::new(std::env::temp_dir().join("mc-core-test-prefs.xml"))
                .expect("preferences"),
        );
        let location_manager = LocationManager::new(Arc::clone(&host) as Arc<dyn LocationHost>);
        let history_listener: Arc<dyn LocationListener> = Arc::new(history.clone());
        location_manager.add_location_listener(&history_listener);
        let events = Arc::new(RecordingListener::new());
        location_manager.add_location_listener(&(Arc::clone(&events) as Arc<dyn LocationListener>));
        let changer = LocationChanger::new(LocationOptions {
            registry: Arc::clone(&registry),
            preferences: Arc::clone(&preferences),
            translator: Arc::clone(&translator),
            host: Arc::clone(&host) as Arc<dyn LocationHost>,
            dialogs: Arc::clone(&dialogs) as Arc<dyn LocationDialogs>,
            auth: Arc::clone(&auth) as Arc<dyn LocationAuth>,
            location_manager: location_manager.clone(),
            global_history: history.clone(),
            clock: Arc::clone(&clock) as Arc<dyn Clock>,
        });
        let jobs = JobsManager::new();
        Self {
            host,
            dialogs,
            auth,
            history,
            location_manager,
            changer,
            jobs,
            clock,
            registry,
            preferences,
            events,
        }
    }

    /// Локальный хендл для пути.
    #[must_use]
    pub fn handle(&self, path: &Path) -> FileHandle {
        let url = self.url(&path.to_string_lossy());
        self.registry.get_file(&url).expect("file")
    }

    /// URL по локации.
    #[must_use]
    pub fn url(&self, location: &str) -> FileUrl {
        FileUrl::parse(location, &self.registry).expect("url")
    }

    /// Ждёт окончания смены каталога (до 5 секунд).
    pub fn wait_folder_change(&self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while self.changer.is_folder_changing() {
            assert!(std::time::Instant::now() < deadline, "folder change did not finish");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

/// Поведение листинга заглушки [`StubFile`].
pub type StubChildren = Box<dyn Fn() -> Result<Vec<FileHandle>, FileError> + Send + Sync>;

/// Файл-заглушка с настраиваемым поведением для тестов смены каталога.
///
/// Флаги `exists`/`is_directory`/`is_archive`/`can_read` соответствуют
/// атрибутам `File`-модели.
#[allow(clippy::struct_excessive_bools)]
pub struct StubFile {
    url: FileUrl,
    exists: bool,
    is_directory: bool,
    is_archive: bool,
    can_read: bool,
    parent: Option<FileHandle>,
    canonical_path: Option<String>,
    date: Arc<AtomicI64>,
    children: Option<StubChildren>,
}

impl StubFile {
    /// Заглушка существующего пустого каталога с данным URL.
    #[must_use]
    pub fn directory(url: FileUrl) -> Self {
        Self {
            url,
            exists: true,
            is_directory: true,
            is_archive: false,
            can_read: true,
            parent: None,
            canonical_path: None,
            date: Arc::new(AtomicI64::new(0)),
            children: None,
        }
    }

    /// Оборачивает заглушку в [`FileHandle`].
    #[must_use]
    pub fn handle(self) -> FileHandle {
        FileHandle::new(Arc::new(self))
    }

    /// Задаёт признак существования.
    #[must_use]
    pub const fn with_exists(mut self, exists: bool) -> Self {
        self.exists = exists;
        self
    }

    /// Задаёт признак каталога.
    #[must_use]
    pub const fn with_directory(mut self, is_directory: bool) -> Self {
        self.is_directory = is_directory;
        self
    }

    /// Задаёт признак архива (`isArchive`).
    #[must_use]
    pub const fn with_archive(mut self, is_archive: bool) -> Self {
        self.is_archive = is_archive;
        self
    }

    /// Задаёт читаемость.
    #[must_use]
    pub const fn with_readable(mut self, can_read: bool) -> Self {
        self.can_read = can_read;
        self
    }

    /// Задаёт родителя.
    #[must_use]
    pub fn with_parent(mut self, parent: Option<FileHandle>) -> Self {
        self.parent = parent;
        self
    }

    /// Задаёт канонический путь.
    #[must_use]
    pub fn with_canonical_path(mut self, canonical_path: &str) -> Self {
        self.canonical_path = Some(canonical_path.to_owned());
        self
    }

    /// Задаёт разделяемый счётчик даты модификации (для монитора изменений).
    #[must_use]
    pub fn with_date_handle(mut self, date: Arc<AtomicI64>) -> Self {
        self.date = date;
        self
    }

    /// Задаёт поведение листинга.
    #[must_use]
    pub fn with_children(
        mut self,
        children: impl Fn() -> Result<Vec<FileHandle>, FileError> + Send + Sync + 'static,
    ) -> Self {
        self.children = Some(Box::new(children));
        self
    }
}

impl fmt::Debug for StubFile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("StubFile").field("url", &self.url).finish_non_exhaustive()
    }
}

impl File for StubFile {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn url(&self) -> &FileUrl {
        &self.url
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        Ok(Self::directory(url).with_exists(false).handle())
    }

    fn resolve_canonical(&self, _canonical_location: &str) -> Result<FileHandle, FileError> {
        Ok(Self::directory(self.url.clone()).with_exists(false).handle())
    }

    fn canonical_path(&self) -> String {
        self.canonical_path.clone().unwrap_or_else(|| self.absolute_path())
    }

    fn date(&self) -> i64 {
        self.date.load(Ordering::SeqCst)
    }

    fn size(&self) -> i64 {
        0
    }

    fn parent(&self) -> Option<FileHandle> {
        self.parent.clone()
    }

    fn set_parent(&self, _parent: Option<FileHandle>) {}

    fn exists(&self) -> bool {
        self.exists
    }

    fn owner(&self) -> Option<&str> {
        None
    }

    fn can_get_owner(&self) -> bool {
        false
    }

    fn group(&self) -> Option<&str> {
        None
    }

    fn can_get_group(&self) -> bool {
        false
    }

    fn permissions(&self) -> &dyn FilePermissions {
        &EMPTY_FILE_PERMISSIONS
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        &EMPTY_PERMISSION_BITS
    }

    fn is_directory(&self) -> bool {
        self.is_directory
    }

    fn is_archive(&self) -> bool {
        self.is_archive
    }

    fn is_symlink(&self) -> bool {
        false
    }

    fn is_system(&self) -> bool {
        false
    }

    fn can_read(&self) -> bool {
        self.can_read
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        self.children.as_ref().map_or_else(|| Ok(Vec::new()), |children| children())
    }

    fn mkdir(&self) -> Result<(), FileError> {
        Ok(())
    }

    fn input_stream(&self) -> Result<Box<dyn io::Read + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ReadFile))
    }

    fn output_stream(&self) -> Result<Box<dyn io::Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::WriteFile))
    }

    fn delete(&self) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::Delete))
    }

    fn rename_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::Rename))
    }

    fn copy_remotely_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::CopyRemotely))
    }

    fn free_space(&self) -> Result<i64, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::GetFreeSpace))
    }

    fn total_space(&self) -> Result<i64, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::GetTotalSpace))
    }

    fn change_date(&self, _last_modified_ms: i64) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ChangeDate))
    }

    fn change_permission(
        &self,
        _access: mc_vfs::PermissionAccess,
        _permission: mc_vfs::PermissionType,
        _enabled: bool,
    ) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ChangePermission))
    }

    fn append_output_stream(&self) -> Result<Box<dyn io::Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::AppendFile))
    }

    fn random_access_input_stream(
        &self,
    ) -> Result<Box<dyn mc_io::RandomAccessRead + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomReadFile))
    }

    fn random_access_output_stream(
        &self,
    ) -> Result<Box<dyn mc_io::RandomAccessWrite + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomWriteFile))
    }

    fn is_file_operation_supported(&self, _operation: FileOperation) -> bool {
        false
    }
}

/// Провайдер протокола, создающий файл замыканием.
pub struct FnProvider<F>(pub F);

impl<F> ProtocolProvider for FnProvider<F>
where
    F: Fn(&FileUrl) -> Result<FileHandle, FileError> + Send + Sync,
{
    fn get_file(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        (self.0)(&url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_file__all_methods__delegate_to_fields_and_unsupported_errors() {
        let url = FileUrl::parse("stub://host/dir", &SchemeRegistry::with_builtin_handlers(""))
            .expect("url");
        let parent = StubFile::directory(url.clone()).handle();
        let stub = StubFile::directory(url.clone())
            .with_exists(true)
            .with_directory(true)
            .with_archive(false)
            .with_readable(true)
            .with_parent(Some(parent.clone()))
            .with_canonical_path("stub://host/canonical")
            .with_children(|| Ok(Vec::new()));
        assert!(format!("{stub:?}").contains("StubFile"));
        assert!(stub.as_any().is::<StubFile>());
        assert_eq!(stub.url(), &url);
        assert!(!stub.resolve_url(url.clone()).expect("resolve").exists());
        assert!(!stub.resolve_canonical("x").expect("canonical").exists());
        assert_eq!(stub.canonical_path(), "stub://host/canonical");
        let plain = StubFile::directory(url);
        assert_eq!(plain.canonical_path(), "stub://host/dir");
        assert_eq!(stub.date(), 0);
        assert_eq!(stub.size(), 0);
        assert_eq!(stub.parent().as_ref(), Some(&parent));
        stub.set_parent(None);
        assert!(stub.exists());
        assert_eq!(stub.owner(), None);
        assert!(!stub.can_get_owner());
        assert_eq!(stub.group(), None);
        assert!(!stub.can_get_group());
        assert_eq!(stub.permissions().int_value(), 0);
        assert_eq!(stub.changeable_permissions().int_value(), 0);
        assert!(stub.is_directory());
        assert!(!stub.is_archive());
        assert!(!stub.is_symlink());
        assert!(!stub.is_system());
        assert!(stub.can_read());
        assert_eq!(stub.children().expect("children").len(), 0);
        assert_eq!(plain.children().expect("children").len(), 0);
        assert!(stub.mkdir().is_ok());
        let unsupported = |error: FileError, operation: FileOperation| match error {
            FileError::UnsupportedOperation(found) => assert_eq!(found, operation),
            other => panic!("unexpected error {other:?}"),
        };
        unsupported(stub.input_stream().err().expect("input"), FileOperation::ReadFile);
        unsupported(stub.output_stream().err().expect("output"), FileOperation::WriteFile);
        unsupported(stub.append_output_stream().err().expect("append"), FileOperation::AppendFile);
        unsupported(
            stub.random_access_input_stream().err().expect("random in"),
            FileOperation::RandomReadFile,
        );
        unsupported(
            stub.random_access_output_stream().err().expect("random out"),
            FileOperation::RandomWriteFile,
        );
        unsupported(stub.delete().expect_err("delete"), FileOperation::Delete);
        unsupported(stub.rename_to(&parent).expect_err("rename"), FileOperation::Rename);
        unsupported(stub.copy_remotely_to(&parent).expect_err("copy"), FileOperation::CopyRemotely);
        unsupported(stub.free_space().expect_err("free"), FileOperation::GetFreeSpace);
        unsupported(stub.total_space().expect_err("total"), FileOperation::GetTotalSpace);
        unsupported(stub.change_date(0).expect_err("date"), FileOperation::ChangeDate);
        unsupported(
            stub.change_permission(
                mc_vfs::PermissionAccess::User,
                mc_vfs::PermissionType::Read,
                true,
            )
            .expect_err("permission"),
            FileOperation::ChangePermission,
        );
        assert!(!stub.is_file_operation_supported(FileOperation::ReadFile));
    }

    #[test]
    fn test_support__helpers__expose_recorded_state() {
        let host = RecordingHost::new();
        host.set_foreground_active(true);
        host.set_auto_refreshable(false);
        assert!(host.is_foreground_active());
        assert!(!host.is_file_table_auto_refreshable());
        let file = StubFile::directory(
            FileUrl::parse("stub://host/dir", &SchemeRegistry::with_builtin_handlers(""))
                .expect("url"),
        )
        .handle();
        host.set_selected(Some(file.clone()));
        assert_eq!(host.selected_file(), Some(file));
        let dialogs = RecordingDialogs::new();
        dialogs.push_answer(Some(BrowseLocationAction::Browse));
        assert_eq!(
            dialogs.ask_download_or_browse(
                &StubFile::directory(
                    FileUrl::parse("stub://host/f", &SchemeRegistry::with_builtin_handlers(""))
                        .expect("url")
                )
                .handle(),
                "msg",
                &BrowseLocationAction::ALL,
            ),
            Some(BrowseLocationAction::Browse)
        );
        assert_eq!(dialogs.missing_count(), 0);
        assert_eq!(dialogs.failed_to_read_count(), 0);
        assert_eq!(dialogs.access_error_count(), 0);
        let clock = FakeClock::new(10);
        assert_eq!(clock.now_millis(), 10);
    }
}
