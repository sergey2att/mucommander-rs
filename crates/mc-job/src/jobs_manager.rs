//! Менеджер заданий (`JobsManager`).
//!
//! В Java `JobsManager` — статический синглтон с `javax.swing.Timer` на EDT.
//! В Rust менеджер создаётся явно (можно клонировать — клоны разделяют одно
//! состояние), событийный цикл Swing заменён детерминированным [`JobsManager::tick`].
//! Слушатель [`JobListener`] получает те же события `jobAdded`/`jobRemoved`/
//! `jobProgress`, а слушатель самого задания (`FileJobListener`) — события
//! смены режима выполнения.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use mc_vfs::FileHandle;

use crate::clock::{Clock, SystemClock};
use crate::job::FileJob;
use crate::listener::{FileJobListener, JobListener};
use crate::state::FileJobState;

/// Частота обновления строки текущего файла в мс (`CURRENT_FILE_LABEL_REFRESH_RATE`).
pub const CURRENT_FILE_LABEL_REFRESH_RATE: u64 = 100;

/// Сколько тиков приходится на полное обновление прогресса (`MAIN_REFRESH_RATE`).
pub const MAIN_REFRESH_RATE: u32 = 10;

/// Задержка удаления завершённого задания из монитора в мс
/// (`FINISHED_JOB_REMOVE_TIME`).
pub const FINISHED_JOB_REMOVE_TIME: i64 = 1500;

struct PendingRemoval {
    job: FileJob,
    deadline: i64,
}

struct ManagerState {
    jobs: Vec<FileJob>,
    listeners: Vec<Arc<dyn JobListener>>,
    loop_count: u32,
    pending_removals: Vec<PendingRemoval>,
}

impl ManagerState {
    const fn new() -> Self {
        Self {
            jobs: Vec::new(),
            listeners: Vec::new(),
            loop_count: 0,
            pending_removals: Vec::new(),
        }
    }
}

struct ManagerInner {
    clock: Arc<dyn Clock>,
    state: Mutex<ManagerState>,
    self_listener: Arc<dyn FileJobListener>,
}

struct ManagerListener {
    manager: Weak<ManagerInner>,
}

impl FileJobListener for ManagerListener {
    fn job_state_changed(
        &self,
        _source: &FileJob,
        _old_state: FileJobState,
        _new_state: FileJobState,
    ) {
    }

    fn job_execution_mode_changed(&self, source: &FileJob, background: bool) {
        if let Some(inner) = self.manager.upgrade() {
            let manager = JobsManager { inner };
            if background {
                manager.fire_job_added(source);
            } else {
                manager.fire_job_removed(source);
            }
        }
    }
}

/// Монитор выполнения заданий (`JobsManager`).
#[derive(Clone)]
pub struct JobsManager {
    inner: Arc<ManagerInner>,
}

impl JobsManager {
    /// Создаёт менеджер с системными часами.
    #[must_use]
    pub fn new() -> Self {
        Self::with_clock(Arc::new(SystemClock))
    }

    /// Создаёт менеджер с заданным источником времени (для детерминированных
    /// тестов и встраивания).
    #[must_use]
    pub fn with_clock(clock: Arc<dyn Clock>) -> Self {
        let inner = Arc::new_cyclic(|weak: &Weak<ManagerInner>| {
            let self_listener: Arc<dyn FileJobListener> =
                Arc::new(ManagerListener { manager: weak.clone() });
            ManagerInner { clock, state: Mutex::new(ManagerState::new()), self_listener }
        });
        Self { inner }
    }

    fn lock_state(&self) -> MutexGuard<'_, ManagerState> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Регистрирует слушателя событий менеджера (`addJobListener`).
    pub fn add_job_listener(&self, listener: Arc<dyn JobListener>) {
        self.lock_state().listeners.push(listener);
    }

    /// Удаляет первого зарегистрированного слушателя с той же ссылкой
    /// (`removeJobListener`).
    pub fn remove_job_listener(&self, listener: &Arc<dyn JobListener>) {
        let mut state = self.lock_state();
        if let Some(position) =
            state.listeners.iter().position(|candidate| Arc::ptr_eq(candidate, listener))
        {
            state.listeners.remove(position);
        }
    }

    fn job_listener_snapshot(&self) -> Vec<Arc<dyn JobListener>> {
        self.lock_state().listeners.clone()
    }

    fn fire_job_added(&self, source: &FileJob) {
        for listener in self.job_listener_snapshot() {
            listener.job_added(source);
        }
    }

    fn fire_job_removed(&self, source: &FileJob) {
        for listener in self.job_listener_snapshot() {
            listener.job_removed(source);
        }
    }

    fn fire_job_progress(&self, source: &FileJob, full_update: bool) {
        for listener in self.job_listener_snapshot() {
            listener.job_progress(source, full_update);
        }
    }

    /// Добавляет задание в список наблюдаемых (`addJob`).
    ///
    /// Для фонового задания сразу отправляется `job_added`; менеджер
    /// подписывается на смену режима выполнения, а по окончании задания
    /// [`JobsManager::job_ended`] планирует удаление через
    /// [`FINISHED_JOB_REMOVE_TIME`].
    pub fn add_job(&self, job: &FileJob) {
        self.lock_state().jobs.push(job.clone());
        if job.is_run_in_background() {
            self.fire_job_added(job);
        }
        job.add_file_job_listener(&self.inner.self_listener);

        let weak_job = job.downgrade();
        let weak_manager = Arc::downgrade(&self.inner);
        let callback: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if let (Some(job_inner), Some(manager_inner)) =
                (weak_job.upgrade(), weak_manager.upgrade())
            {
                let manager = Self { inner: manager_inner };
                manager.job_ended(&FileJob::from_inner(job_inner));
            }
        });
        job.set_end_callback(callback);
    }

    fn remove_job(&self, job: &FileJob) {
        {
            let mut state = self.lock_state();
            if let Some(position) = state.jobs.iter().position(|candidate| candidate.ptr_eq(job)) {
                state.jobs.remove(position);
            }
        }
        self.fire_job_removed(job);
        job.remove_file_job_listener(&self.inner.self_listener);
    }

    /// Число наблюдаемых заданий (`getJobCount`).
    #[must_use]
    pub fn job_count(&self) -> usize {
        self.lock_state().jobs.len()
    }

    /// Может ли какое-либо незапаркованное задание изменить `folder`
    /// (`mayFolderChangeByExistingJob`).
    #[must_use]
    pub fn may_folder_change_by_existing_job(&self, folder: &FileHandle) -> bool {
        let jobs = self.lock_state().jobs.clone();
        jobs.iter()
            .filter(|job| job.state() != FileJobState::Paused)
            .any(|job| job.has_folder_changed(folder))
    }

    /// Планирует удаление завершённого задания (`jobEnded`).
    ///
    /// Удаление выполнится при первом [`JobsManager::tick`], у которого часы
    /// менеджера показывают время больше или равное моменту вызова + 1500 мс.
    pub fn job_ended(&self, job: &FileJob) {
        let deadline = self.inner.clock.now_millis() + FINISHED_JOB_REMOVE_TIME;
        self.lock_state().pending_removals.push(PendingRemoval { job: job.clone(), deadline });
    }

    /// Фоновые задания (`getBackgroundJobs`).
    #[must_use]
    pub fn background_jobs(&self) -> Vec<FileJob> {
        self.lock_state().jobs.iter().filter(|job| job.is_run_in_background()).cloned().collect()
    }

    /// Все незавершённые задания (`getAllJobs`): фильтр как в Java —
    /// исключается только состояние `FINISHED`.
    #[must_use]
    pub fn all_jobs(&self) -> Vec<FileJob> {
        self.lock_state()
            .jobs
            .iter()
            .filter(|job| job.state() != FileJobState::Finished)
            .cloned()
            .collect()
    }

    /// Детерминированный тик таймера прогресса и удаления заданий
    /// (`JobProgressTimer.actionPerformed` + отложенный `removeJob`).
    ///
    /// Каждый десятый тик выполняет полный пересчёт прогресса
    /// ([`MAIN_REFRESH_RATE`]), остальные — только обновление строки статуса.
    /// Слушателям отправляется фактический результат пересчёта
    /// `calcJobProgress` (как в Java), а не входной флаг.
    pub fn tick(&self) {
        let now = self.inner.clock.now_millis();
        let due = {
            let mut state = self.lock_state();
            let mut due = Vec::new();
            let mut remaining = Vec::new();
            for pending in state.pending_removals.drain(..) {
                if now >= pending.deadline {
                    due.push(pending.job);
                } else {
                    remaining.push(pending);
                }
            }
            state.pending_removals = remaining;
            due
        };
        for job in due {
            self.remove_job(&job);
        }

        let jobs = {
            let mut state = self.lock_state();
            if state.jobs.is_empty() {
                return;
            }
            state.loop_count += 1;
            let full_update = if state.loop_count >= MAIN_REFRESH_RATE {
                state.loop_count = 0;
                true
            } else {
                false
            };
            (state.jobs.clone(), full_update)
        };
        let (jobs, full_update) = jobs;
        for job in jobs {
            let update_full = job.refresh_progress(full_update);
            self.fire_job_progress(&job, update_full);
        }
    }
}

impl Default for JobsManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use mc_translator::{Locale, Translator};
    use mc_vfs::{FileHandle, FileSet};

    use super::*;
    use crate::job::{JobBehaviour, JobOptions};
    use crate::test_support::FakeClock;

    fn translator() -> Arc<Translator> {
        Arc::new(Translator::bundled(&Locale::english()).expect("translator"))
    }

    fn push_event(events: &Arc<Mutex<Vec<String>>>, event: impl Into<String>) {
        events.lock().expect("events").push(event.into());
    }

    fn snapshot(events: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
        events.lock().expect("events").clone()
    }

    struct ManagerBehaviour {
        folder_changed: bool,
        status: String,
        total_percent: f32,
    }

    impl JobBehaviour for ManagerBehaviour {
        fn has_folder_changed_impl(&self, _job: &FileJob, _folder: &FileHandle) -> bool {
            self.folder_changed
        }

        fn process_file(
            &self,
            _job: &FileJob,
            _file: &FileHandle,
            _recurse_params: Option<&FileHandle>,
        ) -> bool {
            true
        }

        fn status_string(&self, _job: &FileJob) -> String {
            self.status.clone()
        }

        fn total_percent_done(&self, _job: &FileJob) -> f32 {
            self.total_percent
        }
    }

    fn job_with(
        status: &str,
        folder_changed: bool,
        total_percent: f32,
        clock: Arc<FakeClock>,
    ) -> FileJob {
        let behaviour =
            ManagerBehaviour { folder_changed, status: status.to_owned(), total_percent };
        FileJob::new(
            Arc::new(behaviour),
            FileSet::new(None),
            JobOptions::new(translator()).with_clock(clock),
        )
    }

    struct RecordingManagerListener {
        events: Arc<Mutex<Vec<String>>>,
    }

    impl JobListener for RecordingManagerListener {
        fn job_added(&self, source: &FileJob) {
            push_event(&self.events, format!("added:{}", source.status_string()));
        }

        fn job_removed(&self, source: &FileJob) {
            push_event(&self.events, format!("removed:{}", source.status_string()));
        }

        fn job_progress(&self, source: &FileJob, full_update: bool) {
            push_event(&self.events, format!("progress:{}:{full_update}", source.status_string()));
        }
    }

    struct NoopListener;

    impl JobListener for NoopListener {}

    #[test]
    fn new_and_default__empty_manager__starts_without_jobs() {
        let manager = JobsManager::new();
        assert_eq!(manager.job_count(), 0);
        assert!(manager.background_jobs().is_empty());
        assert!(manager.all_jobs().is_empty());
        manager.tick();
        let default = JobsManager::default();
        assert_eq!(default.job_count(), 0);
        assert_eq!(CURRENT_FILE_LABEL_REFRESH_RATE, 100);
        assert_eq!(MAIN_REFRESH_RATE, 10);
        assert_eq!(FINISHED_JOB_REMOVE_TIME, 1500);
    }

    #[test]
    fn add_job__background__fires_added_and_tracks_lists() {
        let clock = Arc::new(FakeClock::new(0));
        let manager = JobsManager::with_clock(Arc::clone(&clock) as Arc<dyn Clock>);
        let events = Arc::new(Mutex::new(Vec::new()));
        let listener: Arc<dyn JobListener> =
            Arc::new(RecordingManagerListener { events: Arc::clone(&events) });
        manager.add_job_listener(Arc::clone(&listener));
        let noop: Arc<dyn JobListener> = Arc::new(NoopListener);
        manager.add_job_listener(Arc::clone(&noop));

        let background = job_with("bg", false, 0.0, Arc::clone(&clock));
        background.set_run_in_background(true);
        manager.add_job(&background);
        assert_eq!(snapshot(&events), ["added:bg"]);
        assert_eq!(manager.job_count(), 1);
        assert_eq!(manager.background_jobs().len(), 1);
        assert_eq!(manager.all_jobs().len(), 1);

        let foreground = job_with("fg", false, 0.0, Arc::clone(&clock));
        manager.add_job(&foreground);
        assert_eq!(manager.job_count(), 2);
        assert_eq!(manager.background_jobs().len(), 1);
        assert_eq!(manager.all_jobs().len(), 2);

        background.set_state(FileJobState::Running);
        background.set_run_in_background(false);
        assert_eq!(snapshot(&events), ["added:bg", "removed:bg"]);
        assert!(manager.background_jobs().is_empty());
        background.set_run_in_background(true);
        assert_eq!(snapshot(&events), ["added:bg", "removed:bg", "added:bg"]);

        foreground.set_state(FileJobState::Finished);
        assert_eq!(manager.all_jobs().len(), 1);
        assert_eq!(manager.job_count(), 2);

        manager.remove_job_listener(&noop);
        manager.remove_job_listener(&noop);
        manager.remove_job_listener(&listener);
        let before = snapshot(&events);
        manager.tick();
        assert_eq!(snapshot(&events), before);
    }

    #[test]
    fn tick__every_tenth_is_full_and_skips_paused_full_update() {
        let clock = Arc::new(FakeClock::new(0));
        let manager = JobsManager::with_clock(Arc::clone(&clock) as Arc<dyn Clock>);
        let events = Arc::new(Mutex::new(Vec::new()));
        let listener: Arc<dyn JobListener> =
            Arc::new(RecordingManagerListener { events: Arc::clone(&events) });
        manager.add_job_listener(listener);
        let noop: Arc<dyn JobListener> = Arc::new(NoopListener);
        manager.add_job_listener(noop);

        let running = job_with("run", false, 0.5, Arc::clone(&clock));
        running.set_test_timing(1_000, 2_000, 0, 0);
        running.set_state(FileJobState::Running);
        manager.add_job(&running);

        let paused = job_with("pause", false, 0.5, Arc::clone(&clock));
        paused.set_state(FileJobState::Running);
        paused.set_paused(true);
        manager.add_job(&paused);

        for _ in 0..9 {
            manager.tick();
        }
        let events_before = snapshot(&events);
        assert_eq!(events_before.len(), 18);
        assert!(events_before.iter().all(|event| event.ends_with(":false")));
        assert_eq!(running.job_progress().total_progress_text(), None);
        assert_eq!(running.job_progress().job_status_string(), Some("run"));

        manager.tick();
        let events_after = snapshot(&events);
        assert!(events_after.contains(&"progress:run:true".to_owned()));
        assert!(events_after.contains(&"progress:pause:false".to_owned()));
        let progress = running.job_progress();
        assert_eq!(progress.total_percent_int(), 50);
        assert_eq!(progress.total_progress_text(), Some("50% - 1s"));
        assert_eq!(progress.effective_job_time(), 1_000);
        assert_eq!(paused.job_progress().total_progress_text(), None);

        // После полного обновления счётчик тиков снова идёт с нуля.
        manager.tick();
        let last = snapshot(&events).pop().expect("event");
        assert!(last.ends_with(":false"));
    }

    #[test]
    fn may_folder_change_by_existing_job__ignores_paused_only() {
        let clock = Arc::new(FakeClock::new(0));
        let manager = JobsManager::with_clock(Arc::clone(&clock) as Arc<dyn Clock>);
        let changed = job_with("changed", true, 0.0, Arc::clone(&clock));
        let unchanged = job_with("unchanged", false, 0.0, Arc::clone(&clock));
        manager.add_job(&changed);
        manager.add_job(&unchanged);
        let folder = FileHandle::new(Arc::new(mc_vfs::DummyFile::new(
            mc_vfs::FileUrl::parse(
                "file:///tmp",
                &mc_vfs::SchemeRegistry::with_builtin_handlers(""),
            )
            .expect("url"),
        )));
        changed.set_state(FileJobState::Running);
        assert!(manager.may_folder_change_by_existing_job(&folder));
        changed.set_state(FileJobState::Paused);
        assert!(!manager.may_folder_change_by_existing_job(&folder));
        changed.set_state(FileJobState::Finished);
        assert!(manager.may_folder_change_by_existing_job(&folder));
        unchanged.set_state(FileJobState::Paused);
        assert!(manager.may_folder_change_by_existing_job(&folder));
    }

    #[test]
    fn job_ended__removes_after_delay_on_tick() {
        let clock = Arc::new(FakeClock::new(10_000));
        let manager = JobsManager::with_clock(Arc::clone(&clock) as Arc<dyn Clock>);
        let events = Arc::new(Mutex::new(Vec::new()));
        let listener: Arc<dyn JobListener> =
            Arc::new(RecordingManagerListener { events: Arc::clone(&events) });
        manager.add_job_listener(listener);
        let job = job_with("done", false, 1.0, Arc::clone(&clock));
        job.set_state(FileJobState::Running);
        manager.add_job(&job);
        manager.job_ended(&job);
        clock.set(11_499);
        manager.tick();
        assert_eq!(manager.job_count(), 1);
        assert!(!snapshot(&events).contains(&"removed:done".to_owned()));
        clock.set(11_500);
        manager.tick();
        assert_eq!(manager.job_count(), 0);
        assert_eq!(snapshot(&events).last().map(String::as_str), Some("removed:done"));
    }

    #[test]
    fn run_finish__end_callback_schedules_removal_and_remove_silences_job() {
        let clock = Arc::new(FakeClock::new(0));
        let manager = JobsManager::with_clock(Arc::clone(&clock) as Arc<dyn Clock>);
        let events = Arc::new(Mutex::new(Vec::new()));
        let listener: Arc<dyn JobListener> =
            Arc::new(RecordingManagerListener { events: Arc::clone(&events) });
        manager.add_job_listener(listener);
        let file = FileHandle::new(Arc::new(mc_vfs::DummyFile::new(
            mc_vfs::FileUrl::parse(
                "file:///tmp/empty.txt",
                &mc_vfs::SchemeRegistry::with_builtin_handlers(""),
            )
            .expect("url"),
        )));
        let mut files = FileSet::new(None);
        files.push(file);
        let job = FileJob::new(
            Arc::new(ManagerBehaviour {
                folder_changed: false,
                status: "empty".to_owned(),
                total_percent: 1.0,
            }),
            files,
            JobOptions::new(translator()).with_clock(Arc::clone(&clock) as Arc<dyn Clock>),
        );
        manager.add_job(&job);
        job.start();
        let deadline = Instant::now() + Duration::from_secs(2);
        while job.state() != FileJobState::Finished {
            assert!(Instant::now() < deadline, "job did not finish");
            thread::yield_now();
        }
        // Даём фоновому потоку дойти до notify_ended() и планирования удаления.
        let deadline = Instant::now() + Duration::from_secs(2);
        while manager.job_count() != 0 {
            assert!(Instant::now() < deadline, "ended job was not removed");
            clock.advance(FINISHED_JOB_REMOVE_TIME);
            manager.tick();
            thread::yield_now();
        }
        assert!(snapshot(&events).iter().any(|event| event == "removed:empty"));
        job.set_run_in_background(true);
        job.set_state(FileJobState::Running);
        assert_eq!(snapshot(&events).iter().filter(|e| *e == "removed:empty").count(), 1);
    }

    #[test]
    fn manager_listener__dead_manager_and_remove_unknown__are_safe() {
        let clock = Arc::new(FakeClock::new(0));
        let manager = JobsManager::with_clock(Arc::clone(&clock) as Arc<dyn Clock>);
        let listener = manager.inner.self_listener.clone();
        let job = job_with("x", false, 0.0, Arc::clone(&clock));
        job.set_state(FileJobState::Running);
        manager.add_job(&job);
        let unknown = job_with("unknown", false, 0.0, Arc::clone(&clock));
        manager.remove_job(&unknown);
        drop(manager);
        // Weak-ссылка на менеджер мертва, слушатель ещё жив — ветка None.
        job.set_run_in_background(true);
        drop(listener);
    }

    #[test]
    fn end_callback__dead_manager__does_nothing() {
        let clock = Arc::new(FakeClock::new(0));
        let manager = JobsManager::with_clock(Arc::clone(&clock) as Arc<dyn Clock>);
        let job = job_with("orphan", false, 0.0, Arc::clone(&clock));
        manager.add_job(&job);
        drop(manager);
        job.start();
        let deadline = Instant::now() + Duration::from_secs(2);
        while job.state() != FileJobState::Finished {
            assert!(Instant::now() < deadline, "job did not finish");
            thread::yield_now();
        }
        thread::sleep(Duration::from_millis(10));
        assert_eq!(job.state(), FileJobState::Finished);
    }
}
