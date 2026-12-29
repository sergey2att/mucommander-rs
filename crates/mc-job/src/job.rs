//! `FileJob`: базовый жизненный цикл задания, пауза, отмена и прогресс.
//!
//! В Java `com.mucommander.job.impl.FileJob` — абстрактный класс, от которого
//! наследуются конкретные задания. В Rust наследование заменено композицией:
//! [`FileJob`] — клонируемый хендл состояния задания, а конкретная логика
//! реализует [`JobBehaviour`]. Методы состояния/времени/слушателей/прогресса
//! живут в [`FileJob`] и повторяют поведение Java-класса; Swing-части
//! (`MainFrame`, `ProgressDialog`, `FileTable`, уведомления ОС) не портированы.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};

use mc_translator::Translator;
use mc_vfs::{CachedFile, FileHandle, FileSet};

use crate::action::FileJobAction;
use crate::clock::{Clock, SystemClock};
use crate::collision_dialog::{CollisionChoice, CollisionDialog, CollisionDialogHandler};
use crate::listener::FileJobListener;
use crate::progress::{JobProgress, TransferProgress};
use crate::state::FileJobState;
use crate::transfer::TransferState;
use crate::ui::DialogResult;

/// Обработчик диалога ошибки задания (headless-замена `showErrorDialog`).
///
/// Возвращает выбор пользователя; `None` соответствует закрытому диалогу
/// (`QuestionDialog.DIALOG_DISPOSED_ACTION`).
pub trait ErrorDialogHandler: Send + Sync {
    /// Показывает диалог с `title`, `message` и вариантами `action_choices`.
    fn show_error_dialog(
        &self,
        title: &str,
        message: &str,
        action_choices: &[FileJobAction],
    ) -> Option<FileJobAction>;
}

impl<F> ErrorDialogHandler for F
where
    F: Fn(&str, &str, &[FileJobAction]) -> Option<FileJobAction> + Send + Sync,
{
    fn show_error_dialog(
        &self,
        title: &str,
        message: &str,
        action_choices: &[FileJobAction],
    ) -> Option<FileJobAction> {
        self(title, message, action_choices)
    }
}

/// Параметры создания [`FileJob`].
pub struct JobOptions {
    /// Переводчик строк статуса, прогресса и действий.
    pub translator: Arc<Translator>,
    /// Источник времени (по умолчанию системные часы).
    pub clock: Arc<dyn Clock>,
    /// Автоматически снимать отметку с обработанного файла (`autoUnmark`).
    pub auto_unmark: bool,
    /// Автоматически пропускать ошибки (`autoSkipErrors`).
    pub auto_skip_errors: bool,
    /// Выполнять задание в фоновом режиме (`runInBackground`).
    pub run_in_background: bool,
    /// Обработчик диалога ошибки; `None` трактуется как закрытый диалог.
    pub error_handler: Option<Arc<dyn ErrorDialogHandler>>,
    /// Обработчик диалога коллизии имён; `None` трактуется как закрытый
    /// диалог (задание прерывается).
    pub collision_handler: Option<Arc<dyn CollisionDialogHandler>>,
}

impl JobOptions {
    /// Создаёт параметры с умолчаниями Java-оригинала
    /// (`auto_unmark = true`, остальные флаги `false`) и системными часами.
    #[must_use]
    pub fn new(translator: Arc<Translator>) -> Self {
        Self {
            translator,
            clock: Arc::new(SystemClock),
            auto_unmark: true,
            auto_skip_errors: false,
            run_in_background: false,
            error_handler: None,
            collision_handler: None,
        }
    }

    /// Заменяет источник времени.
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    /// Задаёт обработчик диалога ошибки.
    #[must_use]
    pub fn with_error_handler(mut self, handler: Arc<dyn ErrorDialogHandler>) -> Self {
        self.error_handler = Some(handler);
        self
    }

    /// Задаёт обработчик диалога коллизии имён.
    #[must_use]
    pub fn with_collision_handler(mut self, handler: Arc<dyn CollisionDialogHandler>) -> Self {
        self.collision_handler = Some(handler);
        self
    }
}

/// Логика конкретного задания (замена абстрактных методов Java-класса).
///
/// Методы получают [`FileJob`]-хендл, через который доступны состояние,
/// текущий файл, файлы набора, диалоги и прогресс — аналог защищённых методов
/// базового класса.
pub trait JobBehaviour: Send + Sync {
    /// Может ли задание изменить каталог `folder` (`hasFolderChangedImpl`).
    fn has_folder_changed_impl(&self, job: &FileJob, folder: &FileHandle) -> bool;

    /// Обрабатывает один файл (`processFile`); `true` — успех.
    ///
    /// `recurse_params` — необязательный параметр рекурсии (в Java `Object`;
    /// все конкретные задания используют только каталог назначения).
    fn process_file(
        &self,
        job: &FileJob,
        file: &FileHandle,
        recurse_params: Option<&FileHandle>,
    ) -> bool;

    /// Задание запущено (`jobStarted`).
    fn job_started(&self, _job: &FileJob) {}

    /// Задание завершилось без прерывания (`jobCompleted`).
    fn job_completed(&self, _job: &FileJob) {}

    /// Задание поставлено на паузу (`jobPaused`).
    fn job_paused(&self, _job: &FileJob) {}

    /// Задание возобновлено (`jobResumed`).
    fn job_resumed(&self, _job: &FileJob) {}

    /// Задание остановлено (`jobStopped`).
    fn job_stopped(&self, _job: &FileJob) {}

    /// Строка статуса (`getStatusString`).
    fn status_string(&self, job: &FileJob) -> String {
        job.default_status_string()
    }

    /// Общий процент готовности (`getTotalPercentDone`).
    fn total_percent_done(&self, job: &FileJob) -> f32 {
        job.default_total_percent_done()
    }

    /// Состояние `TransferFileJob`, если задание побайтовое.
    fn transfer_state(&self) -> Option<&TransferState> {
        None
    }

    /// Побайтовый прогресс для `TransferFileJob`.
    fn transfer_progress(&self) -> Option<&dyn TransferProgress> {
        self.transfer_state().map(|state| state as &dyn TransferProgress)
    }
}

#[allow(clippy::struct_excessive_bools)]
struct RuntimeState {
    state: FileJobState,
    run_in_background: bool,
    auto_unmark: bool,
    auto_skip_errors: bool,
    thread_running: bool,
    start_date: i64,
    end_date: i64,
    paused_time: i64,
    pause_start_date: i64,
    current_file_index: i32,
    current_file: Option<FileHandle>,
    current_filename: String,
    file_to_select: Option<FileHandle>,
}

pub(crate) struct JobInner {
    behaviour: Arc<dyn JobBehaviour>,
    translator: Arc<Translator>,
    clock: Arc<dyn Clock>,
    error_handler: Option<Arc<dyn ErrorDialogHandler>>,
    collision_handler: Option<Arc<dyn CollisionDialogHandler>>,
    files: Mutex<FileSet>,
    base_source_folder: Option<FileHandle>,
    nb_files: AtomicUsize,
    runtime: Mutex<RuntimeState>,
    pause_condvar: Condvar,
    transition: Mutex<()>,
    listeners: Mutex<Vec<Weak<dyn FileJobListener>>>,
    progress: Mutex<JobProgress>,
    end_callback: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

/// Хендл задания (`FileJob`): общее состояние, слушатели, пауза и отмена.
#[derive(Clone)]
pub struct FileJob {
    pub(crate) inner: Arc<JobInner>,
}

struct ErrorDialog<'a> {
    handler: &'a Arc<dyn ErrorDialogHandler>,
    title: &'a str,
    message: &'a str,
    action_choices: &'a [FileJobAction],
}

impl DialogResult for ErrorDialog<'_> {
    type Output = FileJobAction;

    fn get_user_input(&self) -> Option<Self::Output> {
        self.handler.as_ref().show_error_dialog(self.title, self.message, self.action_choices)
    }
}

struct CollisionPrompt<'a> {
    handler: &'a Arc<dyn CollisionDialogHandler>,
    dialog: &'a CollisionDialog,
}

impl DialogResult for CollisionPrompt<'_> {
    type Output = CollisionChoice;

    fn get_user_input(&self) -> Option<Self::Output> {
        Some(self.handler.as_ref().show_collision_dialog(self.dialog))
    }
}

struct RenamePrompt<'a> {
    handler: &'a Arc<dyn CollisionDialogHandler>,
    dest: &'a FileHandle,
}

impl DialogResult for RenamePrompt<'_> {
    type Output = String;

    fn get_user_input(&self) -> Option<Self::Output> {
        self.handler.as_ref().ask_rename(self.dest)
    }
}

fn cached_file(file: FileHandle) -> FileHandle {
    if file.has_ancestor_of::<CachedFile>() {
        file
    } else {
        FileHandle::new(Arc::new(CachedFile::new(file, true)))
    }
}

impl FileJob {
    /// Создаёт задание вокруг `behaviour` и набора файлов (`new FileJob`).
    ///
    /// Файлы набора и базовый каталог оборачиваются в [`CachedFile`] с
    /// рекурсией (если ещё не обёрнуты), как в Java-конструкторе.
    #[must_use]
    #[allow(clippy::needless_pass_by_value)]
    pub fn new(behaviour: Arc<dyn JobBehaviour>, files: FileSet, options: JobOptions) -> Self {
        let original_base = files.base_folder().cloned();
        let mut wrapped_files = FileSet::new(original_base);
        for file in files.files() {
            wrapped_files.push(cached_file(file.clone()));
        }
        let nb_files = wrapped_files.len();
        let base_source_folder = files.base_folder().cloned().map(cached_file);
        let now = options.clock.now_millis();
        let is_transfer = behaviour.transfer_progress().is_some();
        let progress = JobProgress::new(is_transfer, now);
        let inner = Arc::new(JobInner {
            behaviour,
            translator: options.translator,
            clock: options.clock,
            error_handler: options.error_handler,
            collision_handler: options.collision_handler,
            files: Mutex::new(wrapped_files),
            base_source_folder,
            nb_files: AtomicUsize::new(nb_files),
            runtime: Mutex::new(RuntimeState {
                state: FileJobState::NotStarted,
                run_in_background: options.run_in_background,
                auto_unmark: options.auto_unmark,
                auto_skip_errors: options.auto_skip_errors,
                thread_running: false,
                start_date: 0,
                end_date: 0,
                paused_time: 0,
                pause_start_date: 0,
                current_file_index: -1,
                current_file: None,
                current_filename: String::new(),
                file_to_select: None,
            }),
            pause_condvar: Condvar::new(),
            transition: Mutex::new(()),
            listeners: Mutex::new(Vec::new()),
            progress: Mutex::new(progress),
            end_callback: Mutex::new(None),
        });
        Self { inner }
    }

    fn lock_runtime(&self) -> MutexGuard<'_, RuntimeState> {
        self.inner.runtime.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn now_millis(&self) -> i64 {
        self.inner.clock.now_millis()
    }

    /// Переводчик задания.
    #[must_use]
    pub fn translator(&self) -> &Translator {
        self.inner.translator.as_ref()
    }

    fn transfer_state(&self) -> Option<&TransferState> {
        self.inner.behaviour.transfer_state()
    }

    /// Прерывает текущий файл и переходит к следующему (`skipCurrentFile`).
    pub fn skip_current_file(&self) {
        if let Some(state) = self.transfer_state() {
            state.skip_current_file(self);
        }
    }

    /// Пропущен ли текущий файл (`wasCurrentFileSkipped`); для заданий без
    /// побайтового прогресса всегда `false`.
    #[must_use]
    pub fn was_current_file_skipped(&self) -> bool {
        self.transfer_state().is_some_and(TransferState::was_current_file_skipped)
    }

    /// Меняет лимит пропускной способности в байтах/с (`setThroughputLimit`);
    /// значения `<= 0` отключают ограничение.
    pub fn set_throughput_limit(&self, bytes_per_second: i64) {
        if let Some(state) = self.transfer_state() {
            state.set_throughput_limit(bytes_per_second, self.state());
        }
    }

    /// Текущий лимит в байтах/с (`getThroughputLimit`), `-1` — без
    /// ограничения (в том числе для заданий без трансфера).
    #[must_use]
    pub fn throughput_limit(&self) -> i64 {
        self.transfer_state().map_or(-1, TransferState::throughput_limit)
    }

    /// Включает/выключает проверку целостности (`setIntegrityCheckEnabled`).
    pub fn set_integrity_check_enabled(&self, enabled: bool) {
        if let Some(state) = self.transfer_state() {
            state.set_integrity_check_enabled(enabled);
        }
    }

    /// Включена ли проверка целостности (`isIntegrityCheckEnabled`).
    #[must_use]
    pub fn integrity_check_enabled(&self) -> bool {
        self.transfer_state().is_some_and(TransferState::integrity_check_enabled)
    }

    /// Выполняется ли сейчас проверка целостности (`isCheckingIntegrity`).
    #[must_use]
    pub fn is_checking_integrity(&self) -> bool {
        self.transfer_state().is_some_and(TransferState::is_checking_integrity)
    }

    /// Процент готовности текущего файла (`getFilePercentDone`).
    #[must_use]
    pub fn file_percent_done(&self) -> f32 {
        self.transfer_state().map_or(0.0, TransferState::file_percent_done)
    }

    /// Обработано байт текущего файла (`getCurrentFileByteCount`).
    #[must_use]
    pub fn current_file_byte_count(&self) -> u64 {
        self.transfer_state().map_or(0, TransferState::current_file_byte_count)
    }

    /// Сбрасывает счётчик байт текущего файла (`resetCurrentFileByteCounter`).
    pub fn reset_current_file_byte_counter(&self) {
        if let Some(state) = self.transfer_state() {
            state.reset_current_file_byte_counter();
        }
    }

    /// Пропущено байт текущего файла при дозаписи
    /// (`getCurrentFileSkippedByteCount`).
    #[must_use]
    pub fn current_file_skipped_byte_count(&self) -> u64 {
        self.transfer_state().map_or(0, TransferState::current_file_skipped_byte_count)
    }

    /// Размер текущего файла (`getCurrentFileSize`), `-1` если неизвестен или
    /// задание не побайтовое.
    #[must_use]
    pub fn current_file_size(&self) -> i64 {
        self.transfer_state().map_or(-1, TransferState::current_file_size)
    }

    /// Всего обработано байт (`getTotalByteCount`).
    #[must_use]
    pub fn total_byte_count(&self) -> u64 {
        self.transfer_state().map_or(0, TransferState::total_byte_count)
    }

    /// Всего пропущено байт при дозаписи (`getTotalSkippedByteCount`).
    #[must_use]
    pub fn total_skipped_byte_count(&self) -> u64 {
        self.transfer_state().map_or(0, TransferState::total_skipped_byte_count)
    }

    /// Выполняется ли задание в фоне (`isRunInBackground`).
    #[must_use]
    pub fn is_run_in_background(&self) -> bool {
        self.lock_runtime().run_in_background
    }

    /// Меняет режим выполнения (`setRunInBackground`).
    ///
    /// Если задание уже запущено (состояние не `NOT_STARTED`), слушатели
    /// получают `job_execution_mode_changed`.
    pub fn set_run_in_background(&self, run_in_background: bool) {
        let notify = {
            let mut runtime = self.lock_runtime();
            runtime.run_in_background = run_in_background;
            runtime.state != FileJobState::NotStarted
        };
        if notify {
            for listener in self.listener_snapshot() {
                listener.job_execution_mode_changed(self, run_in_background);
            }
        }
    }

    fn listener_snapshot(&self) -> Vec<Arc<dyn FileJobListener>> {
        let mut listeners = self.inner.listeners.lock().unwrap_or_else(PoisonError::into_inner);
        let mut alive = Vec::new();
        listeners.retain(|weak| {
            weak.upgrade().is_some_and(|listener| {
                alive.push(listener);
                true
            })
        });
        alive
    }

    /// Регистрирует слушателя состояния (`addFileJobListener`).
    ///
    /// Как и Java `WeakHashMap`, задание хранит слабую ссылку: слушатель
    /// удаляется автоматически, когда последняя сильная ссылка исчезает.
    pub fn add_file_job_listener(&self, listener: &Arc<dyn FileJobListener>) {
        let mut listeners = self.inner.listeners.lock().unwrap_or_else(PoisonError::into_inner);
        let mut found = false;
        listeners.retain(|weak| {
            weak.upgrade().is_some_and(|existing| {
                if Arc::ptr_eq(&existing, listener) {
                    found = true;
                }
                true
            })
        });
        if !found {
            listeners.push(Arc::downgrade(listener));
        }
    }

    /// Удаляет слушателя состояния (`removeFileJobListener`).
    pub fn remove_file_job_listener(&self, listener: &Arc<dyn FileJobListener>) {
        let mut listeners = self.inner.listeners.lock().unwrap_or_else(PoisonError::into_inner);
        listeners.retain(|weak| {
            weak.upgrade().is_some_and(|existing| !Arc::ptr_eq(&existing, listener))
        });
    }

    /// Текущее состояние задания (`getState`).
    #[must_use]
    pub fn state(&self) -> FileJobState {
        self.lock_runtime().state
    }

    /// Устанавливает состояние и уведомляет слушателей (`setState`).
    pub fn set_state(&self, state: FileJobState) {
        let old_state = {
            let mut runtime = self.lock_runtime();
            let old_state = runtime.state;
            runtime.state = state;
            old_state
        };
        for listener in self.listener_snapshot() {
            listener.job_state_changed(self, old_state, state);
        }
    }

    /// Может ли задание изменить каталог `folder` (`hasFolderChanged`).
    #[must_use]
    pub fn has_folder_changed(&self, folder: &FileHandle) -> bool {
        self.inner.behaviour.has_folder_changed_impl(self, folder)
    }

    /// Снимок прогресса задания (`getJobProgress`).
    #[must_use]
    pub fn job_progress(&self) -> JobProgress {
        self.inner.progress.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Пересчитывает прогресс задания (`JobProgress.calcJobProgress`).
    pub fn refresh_progress(&self, full_update: bool) -> bool {
        let mut progress = self.inner.progress.lock().unwrap_or_else(PoisonError::into_inner);
        progress.calc_job_progress(self, full_update)
    }

    /// Время последней постановки на паузу (`getPauseStartDate`).
    #[must_use]
    pub fn pause_start_date(&self) -> i64 {
        self.lock_runtime().pause_start_date
    }

    /// Строка статуса задания (`getStatusString`).
    #[must_use]
    pub fn status_string(&self) -> String {
        self.inner.behaviour.status_string(self)
    }

    /// Строка статуса по умолчанию:
    /// `Translator.get("progress_dialog.processing_file", "'name'")`.
    #[must_use]
    pub fn default_status_string(&self) -> String {
        let filename = self.current_filename();
        self.translator().get_with_params("progress_dialog.processing_file", &[&filename])
    }

    /// Время окончания задания (`getEndDate`); `0`, пока задание не остановлено.
    #[must_use]
    pub fn end_date(&self) -> i64 {
        self.lock_runtime().end_date
    }

    /// Время запуска задания (`getStartDate`); `0`, пока не запущено.
    #[must_use]
    pub fn start_date(&self) -> i64 {
        self.lock_runtime().start_date
    }

    /// Суммарное время на паузах (`getPausedTime`).
    #[must_use]
    pub fn paused_time(&self) -> i64 {
        self.lock_runtime().paused_time
    }

    /// Эффективное время работы без пауз (`getEffectiveJobTime`).
    #[must_use]
    pub fn effective_job_time(&self) -> i64 {
        let (start_date, end_date, paused_time) = {
            let runtime = self.lock_runtime();
            (runtime.start_date, runtime.end_date, runtime.paused_time)
        };
        if start_date == 0 {
            return 0;
        }
        let now = if end_date == 0 { self.now_millis() } else { end_date };
        now - start_date - paused_time
    }

    /// Процент готовности по умолчанию:
    /// `getCurrentFileIndex() / (float)getNbFiles()` (`getTotalPercentDone`).
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn default_total_percent_done(&self) -> f32 {
        self.current_file_index() as f32 / self.nb_files() as f32
    }

    /// Процент готовности задания (`getTotalPercentDone`).
    #[must_use]
    pub fn total_percent_done(&self) -> f32 {
        self.inner.behaviour.total_percent_done(self)
    }

    /// Побайтовый прогресс задания, если это `TransferFileJob`.
    #[must_use]
    pub fn transfer_progress(&self) -> Option<&dyn TransferProgress> {
        self.inner.behaviour.transfer_progress()
    }

    /// Запускает задание в отдельном потоке (`start`).
    ///
    /// Повторный вызов, а также вызов для не-`NOT_STARTED` состояния,
    /// игнорируется.
    pub fn start(&self) {
        let started = {
            let mut runtime = self.lock_runtime();
            if runtime.state == FileJobState::NotStarted {
                // Как и Java: state меняется до запуска потока; start_date и
                // признак живого потока выставляются в том же переходе.
                runtime.state = FileJobState::Running;
                runtime.start_date = self.now_millis();
                runtime.thread_running = true;
                true
            } else {
                false
            }
        };
        if !started {
            return;
        }
        for listener in self.listener_snapshot() {
            listener.job_state_changed(self, FileJobState::NotStarted, FileJobState::Running);
        }
        let job = self.clone();
        std::thread::spawn(move || job.run());
    }

    /// Прерывает задание (`interrupt`), переводя его в `INTERRUPTED` и
    /// останавливая поток.
    pub fn interrupt(&self) {
        let state = self.state();
        if state.is_terminal() {
            return;
        }
        if state == FileJobState::Paused {
            self.set_paused(false);
        }
        // Состояние выставляется до stop(), как в Java: jobStopped() видит
        // уже INTERRUPTED.
        self.set_state(FileJobState::Interrupted);
        self.stop();
    }

    /// Останавливает задание: запоминает дату окончания и вызывает
    /// `jobStopped`, только если поток задания был запущен.
    fn stop(&self) {
        let stopped = {
            let mut runtime = self.lock_runtime();
            if runtime.thread_running {
                runtime.thread_running = false;
                runtime.end_date = self.now_millis();
                true
            } else {
                false
            }
        };
        if stopped {
            let _transition = self.inner.transition.lock().unwrap_or_else(PoisonError::into_inner);
            self.inner.behaviour.job_stopped(self);
        }
    }

    /// Ставит или снимает паузу (`setPaused`).
    ///
    /// Снятие паузы накапливает время паузы, вызывает `jobResumed`, будит
    /// поток задания и переводит состояние в `RUNNING`. Постановка на паузу
    /// возможна из любого непостоянного состояния (включая `NOT_STARTED`).
    pub fn set_paused(&self, paused: bool) {
        if paused {
            let old_state = {
                let _transition =
                    self.inner.transition.lock().unwrap_or_else(PoisonError::into_inner);
                let old_state = {
                    let mut runtime = self.lock_runtime();
                    if runtime.state == FileJobState::Paused || runtime.state.is_terminal() {
                        return;
                    }
                    let old_state = runtime.state;
                    runtime.pause_start_date = self.now_millis();
                    old_state
                };
                self.inner.behaviour.job_paused(self);
                self.lock_runtime().state = FileJobState::Paused;
                old_state
            };
            for listener in self.listener_snapshot() {
                listener.job_state_changed(self, old_state, FileJobState::Paused);
            }
        } else {
            {
                let _transition =
                    self.inner.transition.lock().unwrap_or_else(PoisonError::into_inner);
                let is_paused = {
                    let mut runtime = self.lock_runtime();
                    if runtime.state == FileJobState::Paused {
                        let now = self.now_millis();
                        runtime.paused_time += now - runtime.pause_start_date;
                        true
                    } else {
                        false
                    }
                };
                if !is_paused {
                    return;
                }
                self.inner.behaviour.job_resumed(self);
                self.lock_runtime().state = FileJobState::Running;
                self.inner.pause_condvar.notify_all();
            }
            for listener in self.listener_snapshot() {
                listener.job_state_changed(self, FileJobState::Paused, FileJobState::Running);
            }
        }
    }

    /// Переключает текущий файл и ждёт снятия паузы (`nextFile`).
    pub fn next_file(&self, file: &FileHandle) {
        if let Some(state) = self.transfer_state() {
            state.before_next_file(file);
        }
        self.set_current_file(file);
        self.wait_while_paused();
    }

    fn set_current_file(&self, file: &FileHandle) {
        let mut runtime = self.lock_runtime();
        runtime.current_file = Some(file.clone());
        runtime.current_filename = format!("'{}'", file.name());
    }

    /// Имя текущего файла в одинарных кавычках (`getCurrentFilename`).
    #[must_use]
    pub fn current_filename(&self) -> String {
        self.lock_runtime().current_filename.clone()
    }

    /// Текущий обрабатываемый файл (`getCurrentFile`).
    #[must_use]
    pub fn current_file(&self) -> Option<FileHandle> {
        self.lock_runtime().current_file.clone()
    }

    /// Индекс текущего файла; `0`, если задание не начиналось
    /// (`getCurrentFileIndex`).
    #[must_use]
    pub fn current_file_index(&self) -> i32 {
        let index = self.lock_runtime().current_file_index;
        if index == -1 { 0 } else { index }
    }

    /// Число файлов задания (`getNbFiles`).
    #[must_use]
    pub fn nb_files(&self) -> usize {
        self.inner.nb_files.load(Ordering::SeqCst)
    }

    /// Устанавливает число файлов задания (`setNbFiles`).
    pub fn set_nb_files(&self, nb_files: usize) {
        self.inner.nb_files.store(nb_files, Ordering::SeqCst);
    }

    /// Базовый исходный каталог (`getBaseSourceFolder`).
    #[must_use]
    pub fn base_source_folder(&self) -> Option<FileHandle> {
        self.inner.base_source_folder.clone()
    }

    /// Число файлов в наборе.
    #[must_use]
    pub fn files_len(&self) -> usize {
        self.inner.files.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    /// Файл набора по индексу.
    #[must_use]
    pub fn file_at(&self, index: usize) -> Option<FileHandle> {
        self.inner.files.lock().unwrap_or_else(PoisonError::into_inner).files().get(index).cloned()
    }

    /// Снимок файлов набора.
    #[must_use]
    pub fn files_snapshot(&self) -> Vec<FileHandle> {
        self.inner.files.lock().unwrap_or_else(PoisonError::into_inner).files().to_vec()
    }

    /// Содержит ли набор файл (сравнение `equals` Java — по URL).
    #[must_use]
    pub fn contains_file(&self, file: &FileHandle) -> bool {
        self.inner
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|candidate| candidate == file)
    }

    /// Добавляет файл в набор (как `files.add` в Java-подклассах).
    pub fn add_file(&self, file: FileHandle) {
        self.inner.files.lock().unwrap_or_else(PoisonError::into_inner).push(file);
    }

    /// Включает/выключает автоматическое снятие отметки (`setAutoUnmark`).
    pub fn set_auto_unmark(&self, auto_unmark: bool) {
        self.lock_runtime().auto_unmark = auto_unmark;
    }

    /// Текущее значение `autoUnmark`.
    #[must_use]
    pub fn auto_unmark(&self) -> bool {
        self.lock_runtime().auto_unmark
    }

    /// Включает/выключает автоматический пропуск ошибок (`setAutoSkipErrors`).
    pub fn set_auto_skip_errors(&self, auto_skip_errors: bool) {
        self.lock_runtime().auto_skip_errors = auto_skip_errors;
    }

    /// Текущее значение `autoSkipErrors`.
    #[must_use]
    pub fn auto_skip_errors(&self) -> bool {
        self.lock_runtime().auto_skip_errors
    }

    /// Запоминает файл для выбора после завершения (`selectFileWhenFinished`).
    pub fn select_file_when_finished(&self, file: FileHandle) {
        self.lock_runtime().file_to_select = Some(file);
    }

    /// Файл, выбранный после завершения (`fileToSelect`), если задан.
    #[must_use]
    pub fn file_to_select(&self) -> Option<FileHandle> {
        self.lock_runtime().file_to_select.clone()
    }

    /// Ждёт ответа пользователя, поставив задание на паузу
    /// (`waitForUserResponseObject`).
    pub fn wait_for_user_response_object<D: DialogResult>(&self, dialog: &D) -> Option<D::Output> {
        self.set_paused(true);
        let input = dialog.get_user_input();
        self.set_paused(false);
        input
    }

    /// Показывает диалог ошибки со стандартными вариантами
    /// Skip/SkipAll/Retry/Cancel (`showErrorDialog`).
    pub fn show_error_dialog(&self, title: &str, message: &str) -> Option<FileJobAction> {
        self.show_error_dialog_with_actions(
            title,
            message,
            &[
                FileJobAction::Skip,
                FileJobAction::SkipAll,
                FileJobAction::Retry,
                FileJobAction::Cancel,
            ],
        )
    }

    /// Показывает диалог ошибки с заданными вариантами (`showErrorDialog`).
    ///
    /// Как в Java: при `autoSkipErrors` и наличии `SKIP` возвращает `SKIP` без
    /// диалога; выбор `SKIP_ALL` запоминает `autoSkipErrors` и возвращает
    /// `SKIP`; `CANCEL`/закрытый диалог прерывают задание.
    pub fn show_error_dialog_with_actions(
        &self,
        title: &str,
        message: &str,
        action_choices: &[FileJobAction],
    ) -> Option<FileJobAction> {
        if self.auto_skip_errors() && action_choices.contains(&FileJobAction::Skip) {
            return Some(FileJobAction::Skip);
        }
        let Some(handler) = self.inner.error_handler.as_ref() else {
            self.interrupt();
            return None;
        };
        let dialog = ErrorDialog { handler, title, message, action_choices };
        let user_choice = self.wait_for_user_response_object(&dialog);
        match user_choice {
            None => {
                self.interrupt();
                None
            }
            Some(FileJobAction::Cancel) => {
                self.interrupt();
                Some(FileJobAction::Cancel)
            }
            Some(FileJobAction::SkipAll) => {
                self.set_auto_skip_errors(true);
                Some(FileJobAction::Skip)
            }
            Some(other) => Some(other),
        }
    }

    /// Показывает диалог коллизии через обработчик, поставив задание на паузу
    /// (`waitForUserResponse`). Без обработчика диалог считается закрытым, и
    /// задание прерывается.
    pub(crate) fn show_collision_dialog(&self, dialog: &CollisionDialog) -> CollisionChoice {
        let Some(handler) = self.inner.collision_handler.as_ref() else {
            self.interrupt();
            return CollisionChoice::disposed();
        };
        let prompt = CollisionPrompt { handler, dialog };
        self.wait_for_user_response_object(&prompt).unwrap_or_else(CollisionChoice::disposed)
    }

    /// Спрашивает новое имя в диалоге переименования через обработчик
    /// (с паузой на время диалога). Без обработчика возвращает `None`.
    pub(crate) fn ask_rename_dialog(&self, dest: &FileHandle) -> Option<String> {
        let handler = self.inner.collision_handler.as_ref()?;
        let prompt = RenamePrompt { handler, dest };
        self.wait_for_user_response_object(&prompt)
    }

    /// Ждёт снятия паузы, пока задание на паузе (например, между чанками
    /// копирования).
    pub fn wait_while_paused(&self) {
        let mut runtime = self.lock_runtime();
        while runtime.state == FileJobState::Paused {
            runtime =
                self.inner.pause_condvar.wait(runtime).unwrap_or_else(PoisonError::into_inner);
        }
        drop(runtime);
    }

    /// Запускает цикл обработки файлов (`Runnable.run`).
    fn run(&self) {
        self.inner.behaviour.job_started(self);
        let mut index: i32 = 0;
        loop {
            self.lock_runtime().current_file_index = index;
            if index.unsigned_abs() as usize >= self.nb_files() {
                break;
            }
            let Some(file) = self.file_at(index.unsigned_abs() as usize) else {
                // Защитный выход: Java бросил бы IndexOutOfBoundsException.
                break;
            };
            self.next_file(&file);
            let _success = self.inner.behaviour.process_file(self, &file, None);
            if self.state() == FileJobState::Interrupted {
                break;
            }
            // auto_unmark в Java снимает отметку со строки таблицы файлов;
            // headless-эквивалента таблицы нет (см. docs/BACKLOG.md #75).
            index += 1;
        }
        self.lock_runtime().current_file_index = index;
        if index.unsigned_abs() as usize == self.nb_files()
            && self.state() != FileJobState::Interrupted
        {
            self.stop();
            self.inner.behaviour.job_completed(self);
            self.set_state(FileJobState::Finished);
        }
        self.notify_ended();
    }

    fn notify_ended(&self) {
        let callback =
            self.inner.end_callback.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(callback) = callback {
            callback();
        }
    }

    pub(crate) fn downgrade(&self) -> Weak<JobInner> {
        Arc::downgrade(&self.inner)
    }

    pub(crate) const fn from_inner(inner: Arc<JobInner>) -> Self {
        Self { inner }
    }

    pub(crate) fn set_end_callback(&self, callback: Arc<dyn Fn() + Send + Sync>) {
        *self.inner.end_callback.lock().unwrap_or_else(PoisonError::into_inner) = Some(callback);
    }

    pub(crate) fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }

    #[cfg(test)]
    pub(crate) fn set_test_timing(
        &self,
        start_date: i64,
        end_date: i64,
        paused_time: i64,
        pause_start_date: i64,
    ) {
        let mut runtime = self.lock_runtime();
        runtime.start_date = start_date;
        runtime.end_date = end_date;
        runtime.paused_time = paused_time;
        runtime.pause_start_date = pause_start_date;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    use mc_translator::{Locale, Translator};
    use mc_vfs::{FileSet, FileUrl, SchemeRegistry};

    use super::*;
    use crate::test_support::FakeClock;

    fn translator() -> Arc<Translator> {
        Arc::new(Translator::bundled(&Locale::english()).expect("translator"))
    }

    fn file_handle(path: &str) -> FileHandle {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(&format!("file://{path}"), &registry).expect("url");
        FileHandle::new(Arc::new(mc_vfs::DummyFile::new(url)))
    }

    fn file_set(paths: &[&str], base: Option<&str>) -> FileSet {
        let mut set = FileSet::new(base.map(file_handle));
        for path in paths {
            set.push(file_handle(path));
        }
        set
    }

    fn events() -> Arc<Mutex<Vec<String>>> {
        Arc::new(Mutex::new(Vec::new()))
    }

    fn push_event(events: &Arc<Mutex<Vec<String>>>, event: impl Into<String>) {
        events.lock().expect("events").push(event.into());
    }

    fn snapshot(events: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
        events.lock().expect("events").clone()
    }

    type ProcessFn = Box<dyn Fn(&FileJob, &FileHandle, Option<&FileHandle>) -> bool + Send + Sync>;

    struct TestBehaviour {
        events: Arc<Mutex<Vec<String>>>,
        folder_changed: bool,
        process: ProcessFn,
    }

    impl TestBehaviour {
        fn new(events: Arc<Mutex<Vec<String>>>) -> Self {
            let recorded = Arc::clone(&events);
            Self {
                events,
                folder_changed: false,
                process: Box::new(move |_job, file, _params| {
                    push_event(&recorded, format!("process:{}", file.name()));
                    true
                }),
            }
        }

        fn with_process(mut self, process: ProcessFn) -> Self {
            self.process = process;
            self
        }

        fn with_folder_changed(mut self, changed: bool) -> Self {
            self.folder_changed = changed;
            self
        }
    }

    impl JobBehaviour for TestBehaviour {
        fn has_folder_changed_impl(&self, _job: &FileJob, _folder: &FileHandle) -> bool {
            self.folder_changed
        }

        fn process_file(
            &self,
            job: &FileJob,
            file: &FileHandle,
            recurse_params: Option<&FileHandle>,
        ) -> bool {
            (self.process)(job, file, recurse_params)
        }

        fn job_started(&self, _job: &FileJob) {
            push_event(&self.events, "started");
        }

        fn job_completed(&self, _job: &FileJob) {
            push_event(&self.events, "completed");
        }

        fn job_paused(&self, _job: &FileJob) {
            push_event(&self.events, "paused");
        }

        fn job_resumed(&self, _job: &FileJob) {
            push_event(&self.events, "resumed");
        }

        fn job_stopped(&self, _job: &FileJob) {
            push_event(&self.events, "stopped");
        }
    }

    struct MinimalBehaviour;

    impl JobBehaviour for MinimalBehaviour {
        fn has_folder_changed_impl(&self, _job: &FileJob, _folder: &FileHandle) -> bool {
            false
        }

        fn process_file(
            &self,
            _job: &FileJob,
            _file: &FileHandle,
            _recurse_params: Option<&FileHandle>,
        ) -> bool {
            true
        }
    }

    struct RecordingListener {
        events: Arc<Mutex<Vec<String>>>,
    }

    impl FileJobListener for RecordingListener {
        fn job_state_changed(
            &self,
            _source: &FileJob,
            old_state: FileJobState,
            new_state: FileJobState,
        ) {
            push_event(&self.events, format!("state:{old_state:?}->{new_state:?}"));
        }

        fn job_execution_mode_changed(&self, _source: &FileJob, background: bool) {
            push_event(&self.events, format!("mode:{background}"));
        }
    }

    struct StateOnlyListener {
        events: Arc<Mutex<Vec<String>>>,
    }

    impl FileJobListener for StateOnlyListener {
        fn job_state_changed(
            &self,
            _source: &FileJob,
            old_state: FileJobState,
            new_state: FileJobState,
        ) {
            push_event(&self.events, format!("state:{old_state:?}->{new_state:?}"));
        }
    }

    struct ProbeDialog {
        job: FileJob,
        seen: Arc<Mutex<Option<FileJobState>>>,
        answer: Option<i32>,
    }

    impl DialogResult for ProbeDialog {
        type Output = i32;
        fn get_user_input(&self) -> Option<Self::Output> {
            *self.seen.lock().expect("seen") = Some(self.job.state());
            self.answer
        }
    }

    fn wait_for(channel: &Receiver<String>, expected: &str) {
        let deadline = Duration::from_secs(2);
        loop {
            let message = channel.recv_timeout(deadline).expect("timed out waiting for job");
            if message == expected {
                return;
            }
        }
    }

    #[test]
    fn new__wraps_files_and_base_and_exposes_defaults() {
        let base = file_handle("/base");
        let first = file_handle("/base/a.txt");
        let second = file_handle("/base/b.txt");
        let already_cached =
            FileHandle::new(Arc::new(CachedFile::new(file_handle("/base/c.txt"), true)));
        let mut files = FileSet::new(Some(base));
        files.push(first);
        files.push(second);
        files.push(already_cached);
        let options = JobOptions::new(translator());
        assert!(options.auto_unmark);
        assert!(!options.auto_skip_errors);
        assert!(!options.run_in_background);
        assert!(options.error_handler.is_none());

        let job = FileJob::new(Arc::new(TestBehaviour::new(events())), files, options);
        assert_eq!(job.state(), FileJobState::NotStarted);
        assert_eq!(job.nb_files(), 3);
        assert_eq!(job.files_len(), 3);
        assert_eq!(job.files_snapshot().len(), 3);
        assert_eq!(job.file_at(0).expect("file").name(), "a.txt");
        assert_eq!(job.file_at(3), None);
        assert!(job.contains_file(&file_handle("/base/a.txt")));
        assert!(!job.contains_file(&file_handle("/base/missing.txt")));
        let wrapped = job.file_at(0).expect("wrapped");
        assert!(wrapped.has_ancestor_of::<CachedFile>());
        let base = job.base_source_folder().expect("base");
        assert!(base.has_ancestor_of::<CachedFile>());

        assert_eq!(job.current_file_index(), 0);
        assert_eq!(job.current_filename(), "");
        assert!(job.current_file().is_none());
        assert!(!job.is_run_in_background());
        assert!(job.auto_unmark());
        assert!(!job.auto_skip_errors());
        assert_eq!(job.pause_start_date(), 0);
        assert_eq!(job.start_date(), 0);
        assert_eq!(job.end_date(), 0);
        assert_eq!(job.paused_time(), 0);
        assert_eq!(job.effective_job_time(), 0);
        assert_eq!(job.total_percent_done(), 0.0);
        assert!(job.transfer_progress().is_none());
        assert!(job.file_to_select().is_none());
        assert_eq!(job.translator().locale().tag(), "en");

        job.set_auto_unmark(false);
        assert!(!job.auto_unmark());
        job.set_auto_skip_errors(true);
        assert!(job.auto_skip_errors());
        job.set_run_in_background(false);
        assert!(!job.is_run_in_background());
        job.add_file(file_handle("/base/d.txt"));
        assert_eq!(job.files_len(), 4);
        job.set_nb_files(4);
        assert_eq!(job.nb_files(), 4);
        job.select_file_when_finished(file_handle("/base/a.txt"));
        assert_eq!(job.file_to_select().expect("selected").name(), "a.txt");
        job.set_state(FileJobState::Running);
        assert_eq!(job.state(), FileJobState::Running);

        let empty = FileJob::new(
            Arc::new(MinimalBehaviour),
            FileSet::new(None),
            JobOptions::new(translator()),
        );
        assert!(empty.default_total_percent_done().is_nan());
        assert!(empty.base_source_folder().is_none());
        assert!(empty.default_status_string().starts_with("Processing "));
        assert!(empty.total_percent_done().is_nan());
        assert!(!empty.has_folder_changed(&file_handle("/base")));
    }

    #[test]
    fn listeners__add_remove_weak_and_default_mode_hook__match_java() {
        let job = FileJob::new(
            Arc::new(MinimalBehaviour),
            FileSet::new(None),
            JobOptions::new(translator()),
        );
        let recorded = events();
        let listener: Arc<dyn FileJobListener> =
            Arc::new(RecordingListener { events: Arc::clone(&recorded) });
        job.add_file_job_listener(&listener);
        job.add_file_job_listener(&listener);
        job.set_state(FileJobState::Running);
        assert_eq!(snapshot(&recorded), ["state:NotStarted->Running"]);

        let other_events = events();
        let other: Arc<dyn FileJobListener> =
            Arc::new(RecordingListener { events: Arc::clone(&other_events) });
        job.add_file_job_listener(&other);
        job.remove_file_job_listener(&listener);
        job.set_state(FileJobState::Paused);
        assert_eq!(snapshot(&recorded), ["state:NotStarted->Running"]);
        assert_eq!(snapshot(&other_events), ["state:Running->Paused"]);
        job.remove_file_job_listener(&listener);

        let dead_events = events();
        let dead: Arc<dyn FileJobListener> =
            Arc::new(RecordingListener { events: Arc::clone(&dead_events) });
        job.add_file_job_listener(&dead);
        drop(dead);
        job.set_state(FileJobState::Finished);
        assert_eq!(snapshot(&dead_events), Vec::<String>::new());
        assert_eq!(snapshot(&other_events).len(), 2);

        // Слушатель только с обязательным методом проверяет default-реализацию
        // job_execution_mode_changed.
        let state_only_events = events();
        let state_only: Arc<dyn FileJobListener> =
            Arc::new(StateOnlyListener { events: Arc::clone(&state_only_events) });
        job.add_file_job_listener(&state_only);
        job.remove_file_job_listener(&other);
        job.set_state(FileJobState::Running);
        job.set_run_in_background(true);
        job.set_state(FileJobState::NotStarted);
        assert_eq!(
            snapshot(&state_only_events),
            ["state:Finished->Running", "state:Running->NotStarted"]
        );
    }

    #[test]
    fn set_run_in_background__before_and_after_start__matches_java() {
        let results = events();
        let job = FileJob::new(
            Arc::new(MinimalBehaviour),
            FileSet::new(None),
            JobOptions::new(translator()),
        );
        let listener: Arc<dyn FileJobListener> =
            Arc::new(RecordingListener { events: Arc::clone(&results) });
        job.add_file_job_listener(&listener);
        job.set_run_in_background(true);
        assert!(job.is_run_in_background());
        assert_eq!(snapshot(&results), Vec::<String>::new());
        job.set_state(FileJobState::Running);
        job.set_run_in_background(false);
        assert!(!job.is_run_in_background());
        assert_eq!(snapshot(&results), ["state:NotStarted->Running", "mode:false"]);
    }

    #[test]
    fn start__runs_files_advances_clock_and_finishes() {
        let recorded = events();
        let clock = Arc::new(FakeClock::new(1_000));
        let options = JobOptions::new(translator()).with_clock(clock.clone());
        let process_events = Arc::clone(&recorded);
        let behaviour = TestBehaviour::new(Arc::clone(&recorded)).with_process(Box::new(
            move |_job, file, params| {
                assert!(params.is_none());
                clock.advance(100);
                push_event(&process_events, format!("process:{}", file.name()));
                true
            },
        ));
        let job = FileJob::new(
            Arc::new(behaviour),
            file_set(&["/a.txt", "/b.txt"], Some("/base")),
            options,
        );
        let (sender, receiver) = mpsc::channel();
        let listener: Arc<dyn FileJobListener> = Arc::new(ChannelListener { sender });
        job.add_file_job_listener(&listener);
        job.start();
        wait_for(&receiver, "Finished");
        job.start();
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(
            snapshot(&recorded),
            ["started", "process:a.txt", "process:b.txt", "stopped", "completed"]
        );
        assert_eq!(job.start_date(), 1_000);
        assert_eq!(job.end_date(), 1_200);
        assert_eq!(job.effective_job_time(), 200);
        assert_eq!(job.current_file_index(), 2);
        assert_eq!(job.current_filename(), "'b.txt'");
        assert_eq!(job.current_file().expect("current").name(), "b.txt");
        assert_eq!(job.total_percent_done(), 1.0);
        assert_eq!(job.status_string(), "Processing 'b.txt'");
        assert_eq!(job.nb_files(), 2);
    }

    struct ChannelListener {
        sender: Sender<String>,
    }

    impl FileJobListener for ChannelListener {
        fn job_state_changed(
            &self,
            _source: &FileJob,
            _old_state: FileJobState,
            new_state: FileJobState,
        ) {
            let _ = self.sender.send(format!("{new_state:?}"));
        }
    }

    #[test]
    fn start__empty_file_set_and_minimal_defaults__finishes() {
        let job = FileJob::new(
            Arc::new(MinimalBehaviour),
            FileSet::new(None),
            JobOptions::new(translator()).with_clock(Arc::new(FakeClock::new(500))),
        );
        let (sender, receiver) = mpsc::channel();
        job.set_end_callback(Arc::new(move || {
            let _ = sender.send("ended".to_owned());
        }));
        job.start();
        assert_eq!(receiver.recv_timeout(Duration::from_secs(2)).expect("ended"), "ended");
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(job.current_file_index(), 0);
        assert_eq!(job.start_date(), 500);
        assert_eq!(job.end_date(), 500);
        assert!(job.status_string().starts_with("Processing "));
        assert!(job.total_percent_done().is_nan());
        assert!(job.default_total_percent_done().is_nan());
    }

    #[test]
    fn start__default_test_behaviour_process__records_file() {
        let recorded = events();
        let job = FileJob::new(
            Arc::new(TestBehaviour::new(Arc::clone(&recorded))),
            file_set(&["/a.txt"], None),
            JobOptions::new(translator()),
        );
        let (sender, receiver) = mpsc::channel();
        let listener: Arc<dyn FileJobListener> = Arc::new(ChannelListener { sender });
        job.add_file_job_listener(&listener);
        job.start();
        wait_for(&receiver, "Finished");
        assert_eq!(snapshot(&recorded), ["started", "process:a.txt", "stopped", "completed"]);
    }

    #[test]
    fn start__missing_file_for_nb_files__stops_without_finishing() {
        let job = FileJob::new(
            Arc::new(MinimalBehaviour),
            file_set(&["/only.txt"], None),
            JobOptions::new(translator()),
        );
        job.set_nb_files(2);
        let (sender, receiver) = mpsc::channel();
        job.set_end_callback(Arc::new(move || {
            let _ = sender.send("ended".to_owned());
        }));
        job.start();
        assert_eq!(receiver.recv_timeout(Duration::from_secs(2)).expect("ended"), "ended");
        assert_eq!(job.state(), FileJobState::Running);
        assert_eq!(job.current_file_index(), 1);
        assert_eq!(job.end_date(), 0);
    }

    #[test]
    fn interrupt__not_started_and_terminal__matches_java() {
        let recorded = events();
        let job = FileJob::new(
            Arc::new(TestBehaviour::new(Arc::clone(&recorded))),
            file_set(&["/a.txt"], None),
            JobOptions::new(translator()),
        );
        let listener: Arc<dyn FileJobListener> =
            Arc::new(RecordingListener { events: Arc::clone(&recorded) });
        job.add_file_job_listener(&listener);
        job.interrupt();
        assert_eq!(job.state(), FileJobState::Interrupted);
        assert_eq!(job.end_date(), 0);
        assert_eq!(snapshot(&recorded), ["state:NotStarted->Interrupted"]);
        job.start();
        job.interrupt();
        assert_eq!(job.state(), FileJobState::Interrupted);
        assert_eq!(snapshot(&recorded), ["state:NotStarted->Interrupted"]);

        let finished = FileJob::new(
            Arc::new(MinimalBehaviour),
            FileSet::new(None),
            JobOptions::new(translator()),
        );
        finished.set_state(FileJobState::Finished);
        finished.interrupt();
        assert_eq!(finished.state(), FileJobState::Finished);
    }

    #[test]
    fn interrupt__running_job__stops_thread_and_skips_completion() {
        let recorded = events();
        let clock = Arc::new(FakeClock::new(1_000));
        let (started_sender, started_receiver) = mpsc::channel();
        let (release_sender, release_receiver) = mpsc::channel::<()>();
        let release_receiver = Arc::new(Mutex::new(release_receiver));
        let started_sender = Arc::new(Mutex::new(started_sender));
        let behaviour = TestBehaviour::new(Arc::clone(&recorded)).with_process(Box::new(
            move |_job, _file, _params| {
                started_sender.lock().expect("sender").send("started").expect("send");
                let _ = release_receiver.lock().expect("receiver").recv();
                true
            },
        ));
        let job = FileJob::new(
            Arc::new(behaviour),
            file_set(&["/a.txt"], None),
            JobOptions::new(translator()).with_clock(clock.clone()),
        );
        let (ended_sender, ended_receiver) = mpsc::channel();
        job.set_end_callback(Arc::new(move || {
            let _ = ended_sender.send("ended".to_owned());
        }));
        job.start();
        assert_eq!(
            started_receiver.recv_timeout(Duration::from_secs(2)).expect("process started"),
            "started"
        );
        clock.set(2_000);
        job.interrupt();
        job.interrupt();
        assert_eq!(job.state(), FileJobState::Interrupted);
        assert_eq!(job.end_date(), 2_000);
        assert_eq!(job.effective_job_time(), 1_000);
        let _ = release_sender.send(());
        assert_eq!(ended_receiver.recv_timeout(Duration::from_secs(2)).expect("ended"), "ended");
        assert_eq!(job.state(), FileJobState::Interrupted);
        assert_eq!(snapshot(&recorded), ["started", "stopped"]);
    }

    #[test]
    fn interrupt__paused_job__resumes_then_interrupts() {
        let recorded = events();
        let clock = Arc::new(FakeClock::new(1_000));
        let job = FileJob::new(
            Arc::new(TestBehaviour::new(Arc::clone(&recorded))),
            file_set(&["/a.txt"], None),
            JobOptions::new(translator()).with_clock(clock.clone()),
        );
        job.set_state(FileJobState::Running);
        job.set_paused(true);
        clock.set(1_500);
        job.interrupt();
        assert_eq!(job.state(), FileJobState::Interrupted);
        assert_eq!(job.paused_time(), 500);
        assert_eq!(job.end_date(), 0);
        assert_eq!(snapshot(&recorded), ["paused", "resumed"]);
    }

    #[test]
    fn set_paused__states_hooks_and_paused_time__match_java() {
        let recorded = events();
        let clock = Arc::new(FakeClock::new(1_000));
        let job = FileJob::new(
            Arc::new(TestBehaviour::new(Arc::clone(&recorded))),
            file_set(&["/a.txt"], None),
            JobOptions::new(translator()).with_clock(clock.clone()),
        );
        let listener: Arc<dyn FileJobListener> =
            Arc::new(RecordingListener { events: Arc::clone(&recorded) });
        job.add_file_job_listener(&listener);
        job.set_paused(false);
        job.set_paused(true);
        assert_eq!(job.state(), FileJobState::Paused);
        assert_eq!(job.pause_start_date(), 1_000);
        job.set_paused(true);
        clock.set(1_250);
        job.set_paused(false);
        assert_eq!(job.state(), FileJobState::Running);
        assert_eq!(job.paused_time(), 250);
        assert_eq!(job.pause_start_date(), 1_000);
        job.set_paused(false);
        assert_eq!(
            snapshot(&recorded),
            ["paused", "state:NotStarted->Paused", "resumed", "state:Paused->Running"]
        );

        job.set_state(FileJobState::Interrupted);
        job.set_paused(true);
        assert_eq!(job.state(), FileJobState::Interrupted);
        job.set_state(FileJobState::Finished);
        job.set_paused(true);
        assert_eq!(job.state(), FileJobState::Finished);
    }

    #[test]
    fn next_file__paused__waits_until_resumed() {
        let job = FileJob::new(
            Arc::new(MinimalBehaviour),
            FileSet::new(None),
            JobOptions::new(translator()),
        );
        job.set_state(FileJobState::Running);
        job.set_paused(true);
        let (sender, receiver) = mpsc::channel();
        let worker = job.clone();
        let file = file_handle("/dir/name.txt");
        thread::spawn(move || {
            worker.next_file(&file);
            let _ = sender.send("done");
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            assert!(std::time::Instant::now() < deadline, "next_file did not set current file");
            thread::yield_now();
            if job.current_file().is_some() {
                break;
            }
        }
        assert_eq!(job.current_filename(), "'name.txt'");
        assert_eq!(receiver.try_recv(), Err(mpsc::TryRecvError::Empty));
        job.set_paused(false);
        assert_eq!(receiver.recv_timeout(Duration::from_secs(2)).expect("resumed"), "done");
    }

    #[test]
    fn effective_job_time__timing_and_pauses__matches_java() {
        let clock = Arc::new(FakeClock::new(2_500));
        let job = FileJob::new(
            Arc::new(MinimalBehaviour),
            FileSet::new(None),
            JobOptions::new(translator()).with_clock(clock),
        );
        job.set_test_timing(1_000, 2_000, 300, 500);
        assert_eq!(job.start_date(), 1_000);
        assert_eq!(job.end_date(), 2_000);
        assert_eq!(job.paused_time(), 300);
        assert_eq!(job.pause_start_date(), 500);
        assert_eq!(job.effective_job_time(), 700);
        job.set_test_timing(1_000, 0, 300, 500);
        assert_eq!(job.effective_job_time(), 1_200);
    }

    #[test]
    fn wait_for_user_response_object__pauses_during_dialog_and_resumes() {
        let recorded = events();
        let job = FileJob::new(
            Arc::new(TestBehaviour::new(Arc::clone(&recorded))),
            FileSet::new(None),
            JobOptions::new(translator()),
        );
        job.set_state(FileJobState::Running);
        let seen = Arc::new(Mutex::new(None));
        let dialog = ProbeDialog { job: job.clone(), seen: Arc::clone(&seen), answer: Some(42) };
        assert_eq!(job.wait_for_user_response_object(&dialog), Some(42));
        assert_eq!(*seen.lock().expect("seen"), Some(FileJobState::Paused));
        assert_eq!(job.state(), FileJobState::Running);
        let dialog = ProbeDialog { job: job.clone(), seen: Arc::clone(&seen), answer: None };
        assert_eq!(job.wait_for_user_response_object(&dialog), None);
        assert_eq!(snapshot(&recorded), ["paused", "resumed", "paused", "resumed"]);
    }

    #[test]
    fn show_error_dialog__auto_skip_handler_choices_and_interrupts__match_java() {
        let calls = Arc::new(Mutex::new(Vec::<(String, String, Vec<FileJobAction>)>::new()));
        let recorded_calls = Arc::clone(&calls);
        let answers = Arc::new(Mutex::new(Vec::<Option<FileJobAction>>::new()));
        let recorded_answers = Arc::clone(&answers);
        let handler: Arc<dyn ErrorDialogHandler> =
            Arc::new(move |title: &str, message: &str, actions: &[FileJobAction]| {
                recorded_calls.lock().expect("calls").push((
                    title.to_owned(),
                    message.to_owned(),
                    actions.to_vec(),
                ));
                recorded_answers.lock().expect("answers").remove(0)
            });
        let job = FileJob::new(
            Arc::new(TestBehaviour::new(events())),
            FileSet::new(None),
            JobOptions::new(translator()).with_error_handler(handler),
        );
        job.set_state(FileJobState::Running);
        *answers.lock().expect("answers") = vec![
            Some(FileJobAction::Retry),
            Some(FileJobAction::SkipAll),
            Some(FileJobAction::Ok),
            Some(FileJobAction::Cancel),
            None,
        ];
        assert_eq!(job.show_error_dialog("title", "message"), Some(FileJobAction::Retry));
        assert_eq!(job.state(), FileJobState::Running);
        let first = calls.lock().expect("calls")[0].clone();
        assert_eq!(first.0, "title");
        assert_eq!(first.1, "message");
        assert_eq!(
            first.2,
            [
                FileJobAction::Skip,
                FileJobAction::SkipAll,
                FileJobAction::Retry,
                FileJobAction::Cancel
            ]
        );

        assert_eq!(job.show_error_dialog("t2", "m2"), Some(FileJobAction::Skip));
        assert!(job.auto_skip_errors());
        // autoSkipErrors обходит диалог при наличии SKIP.
        assert_eq!(job.show_error_dialog("t3", "m3"), Some(FileJobAction::Skip));
        assert_eq!(calls.lock().expect("calls").len(), 2);

        assert_eq!(
            job.show_error_dialog_with_actions("t4", "m4", &[FileJobAction::Ok]),
            Some(FileJobAction::Ok)
        );
        assert_eq!(
            job.show_error_dialog_with_actions("t5", "m5", &[FileJobAction::Cancel]),
            Some(FileJobAction::Cancel)
        );
        assert_eq!(job.state(), FileJobState::Interrupted);

        let disposed = FileJob::new(
            Arc::new(MinimalBehaviour),
            FileSet::new(None),
            JobOptions::new(translator()).with_error_handler(Arc::new(
                |_title: &str, _message: &str, _actions: &[FileJobAction]| None,
            )),
        );
        disposed.set_state(FileJobState::Running);
        assert_eq!(disposed.show_error_dialog("x", "y"), None);
        assert_eq!(disposed.state(), FileJobState::Interrupted);

        let no_handler = FileJob::new(
            Arc::new(MinimalBehaviour),
            FileSet::new(None),
            JobOptions::new(translator()),
        );
        no_handler.set_state(FileJobState::Running);
        assert_eq!(no_handler.show_error_dialog("x", "y"), None);
        assert_eq!(no_handler.state(), FileJobState::Interrupted);
    }

    #[test]
    fn folder_and_progress_helpers__delegate_and_refresh() {
        let job = FileJob::new(
            Arc::new(TestBehaviour::new(events()).with_folder_changed(true)),
            file_set(&["/a.txt", "/b.txt"], None),
            JobOptions::new(translator()),
        );
        let folder = file_handle("/base");
        assert!(job.has_folder_changed(&folder));
        job.set_test_timing(1_000, 2_000, 0, 0);
        job.set_state(FileJobState::Running);
        assert!(!job.refresh_progress(false));
        assert_eq!(job.job_progress().job_status_string(), Some("Processing "));
        assert!(job.refresh_progress(true));
        let progress = job.job_progress();
        assert_eq!(progress.total_percent_int(), 0);
        assert_eq!(progress.total_progress_text(), Some("0% - ?"));
        assert!(!progress.is_transfer_file_job());
    }
}
