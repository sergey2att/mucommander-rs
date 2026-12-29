//! Базовый поток смены каталога (`ChangeFolderThread`): машина состояний
//! `tryKill` и единая точка очистки.
//!
//! В Java `ChangeFolderThread` — абстрактный наследник `Thread` с полями
//! `killed`/`killedByInterrupt`/`killedByStop`/`doNotKill` и абстрактными
//! `selectThisFileAfter`/`cleanup`. В Rust наследование заменено композицией:
//! [`ChangeFolderThread`] — клонируемый хендл, а логику смены каталога
//! реализует трейт [`ChangeFolderTask`] (его реализует
//! [`BrowseLocationThread`](crate::BrowseLocationThread), в этапе 8.8 —
//! `SearchUpdaterThread`).
//!
//! Отличия от Java-оригинала (см. `docs/BACKLOG.md` #77):
//!
//! - `Thread.stop()` в Rust отсутствует, поэтому второй вызов
//!   [`ChangeFolderThread::try_kill`] не обрывает поток, а только помечает
//!   `killed_by_stop` и выполняет `cleanup(false)` (в Java на JDK 20+
//!   `super.stop()` вообще бросает `UnsupportedOperationException`); рабочий
//!   поток завершается сам на ближайшей проверке `is_killed()`;
//! - `Thread.interrupt()` заменён кооперативным флагом `killed`: блокирующий
//!   ввод-вывод не прерывается, а проверяется после возврата;
//! - `selectThisFileAfter` не является отдельным методом: выбранный файл
//!   передаётся в конструктор задачи до запуска (как это и делает
//!   `LocationChanger`);
//! - признак `disposed` (в Java — поле `BrowseLocationThread`) перенесён в
//!   базу, поэтому `cleanup` выполняется ровно один раз для всех задач;
//! - `start` возвращает `io::Result` (ошибка `thread::Builder::spawn` не
//!   приводит к панике).

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use mc_vfs::FileUrl;

use crate::location::LocationManager;

/// Логика потока смены каталога (замена абстрактных методов
/// `ChangeFolderThread`).
pub trait ChangeFolderTask: Send + Sync {
    /// Основная логика (`run()`); `true` — каталог сменён успешно.
    fn run(&self, thread: &ChangeFolderThread) -> bool;

    /// Очистка (`cleanup(boolean)` подкласса); `killed` — была предпринята
    /// попытка остановить поток.
    fn cleanup(&self, killed: bool, folder_changed_successfully: bool);
}

/// Четыре флага состояния как в Java (`killed`, `killedByInterrupt`,
/// `killedByStop`, `doNotKill`).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Default)]
struct KillState {
    killed: bool,
    killed_by_interrupt: bool,
    killed_by_stop: bool,
    do_not_kill: bool,
}

struct ChangeFolderInner {
    task: Arc<dyn ChangeFolderTask>,
    kill: Mutex<KillState>,
    disposed: AtomicBool,
    join: Mutex<Option<JoinHandle<()>>>,
}

/// Поток смены каталога (`ChangeFolderThread`).
///
/// Клонируемый хендл: клоны разделяют состояние потока. Возвращается
/// [`LocationChanger`](crate::LocationChanger) из методов смены каталога.
#[derive(Clone)]
pub struct ChangeFolderThread {
    inner: Arc<ChangeFolderInner>,
}

impl ChangeFolderThread {
    /// Создаёт хендл для задачи `task`.
    #[must_use]
    pub(crate) fn new(task: Arc<dyn ChangeFolderTask>) -> Self {
        Self {
            inner: Arc::new(ChangeFolderInner {
                task,
                kill: Mutex::new(KillState::default()),
                disposed: AtomicBool::new(false),
                join: Mutex::new(None),
            }),
        }
    }

    fn lock_state<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
        lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Запускает поток (`ChangeFolderThread.start`): сначала рассылает
    /// `locationChanging` в вызывающем потоке, затем запускает рабочий поток,
    /// который выполняет задачу и `cleanup`.
    ///
    /// # Errors
    ///
    /// Ошибка [`std::thread::Builder::spawn`] (задача остаётся невыполненной;
    /// вызывающий код выполняет очистку).
    pub(crate) fn start(
        &self,
        location_manager: &LocationManager,
        folder_url: &FileUrl,
    ) -> io::Result<()> {
        location_manager.fire_location_changing(folder_url.clone());
        let handle = self.clone();
        let join =
            std::thread::Builder::new().name("mc-change-folder".to_owned()).spawn(move || {
                let changed = handle.inner.task.run(&handle);
                handle.cleanup(changed);
            })?;
        *Self::lock_state(&self.inner.join) = Some(join);
        Ok(())
    }

    /// Пытается остановить поток (`tryKill`): `true`, если попытка была
    /// предпринята.
    ///
    /// Первый вызов помечает поток `killed` и `killed_by_interrupt`; второй —
    /// `killed_by_stop` и сразу выполняет `cleanup(false)` (если задача уже не
    /// успела запретить остановку через `mark_do_not_kill`); последующие
    /// вызовы и вызовы после `mark_do_not_kill` возвращают `false`.
    pub fn try_kill(&self) -> bool {
        {
            let mut kill = Self::lock_state(&self.inner.kill);
            if kill.killed_by_stop || kill.do_not_kill {
                return false;
            }
            kill.killed = true;
            if !kill.killed_by_interrupt {
                kill.killed_by_interrupt = true;
                return true;
            }
            kill.killed_by_stop = true;
        }
        self.cleanup(false);
        true
    }

    /// Дожидается завершения потока (`Thread.join`): ждёт, пока задача
    /// выполнится и `cleanup` завершится (если `cleanup` уже был вызван вторым
    /// `try_kill`, ждёт только выхода потока).
    pub fn wait(&self) {
        let join = Self::lock_state(&self.inner.join).take();
        if let Some(join) = join {
            let _ = join.join();
        }
    }

    /// Помечен ли поток как убитый (`killed`).
    #[must_use]
    pub fn is_killed(&self) -> bool {
        Self::lock_state(&self.inner.kill).killed
    }

    /// Запрещает остановку потока (`doNotKill = true`): после смены каталога
    /// таблица уже изменена, и обрывать поток нельзя.
    pub(crate) fn mark_do_not_kill(&self) {
        Self::lock_state(&self.inner.kill).do_not_kill = true;
    }

    /// Выполняет `cleanup` задачи ровно один раз.
    pub(crate) fn cleanup(&self, folder_changed_successfully: bool) {
        if self.inner.disposed.swap(true, Ordering::SeqCst) {
            return;
        }
        let killed = self.is_killed();
        self.inner.task.cleanup(killed, folder_changed_successfully);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::location::LocationHost;
    use crate::test_support::RecordingHost;
    use mc_vfs::FileHandle;
    use std::sync::Condvar;
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;

    struct Release {
        released: Mutex<bool>,
        condvar: Condvar,
        entered: Mutex<Option<Sender<()>>>,
    }

    impl Release {
        fn new() -> (Arc<Self>, std::sync::mpsc::Receiver<()>) {
            let (sender, receiver) = channel();
            (
                Arc::new(Self {
                    released: Mutex::new(false),
                    condvar: Condvar::new(),
                    entered: Mutex::new(Some(sender)),
                }),
                receiver,
            )
        }

        fn release(&self) {
            *self.released.lock().expect("lock") = true;
            self.condvar.notify_all();
        }
    }

    struct ProbeTask {
        release: Arc<Release>,
        changed: bool,
        killed_at_start: Mutex<Option<bool>>,
        cleanups: Mutex<Vec<(bool, bool)>>,
    }

    impl ProbeTask {
        fn new(release: Arc<Release>, changed: bool) -> Self {
            Self {
                release,
                changed,
                killed_at_start: Mutex::new(None),
                cleanups: Mutex::new(Vec::new()),
            }
        }

        fn cleanups(&self) -> Vec<(bool, bool)> {
            self.cleanups.lock().expect("lock").clone()
        }
    }

    impl ChangeFolderTask for ProbeTask {
        fn run(&self, thread: &ChangeFolderThread) -> bool {
            *self.killed_at_start.lock().expect("lock") = Some(thread.is_killed());
            let entered = self.release.entered.lock().expect("lock").take();
            if let Some(entered) = entered {
                let _ = entered.send(());
            }
            let mut released = self.release.released.lock().expect("lock");
            while !*released {
                released = self.release.condvar.wait(released).expect("wait");
            }
            drop(released);
            self.changed
        }

        fn cleanup(&self, killed: bool, folder_changed_successfully: bool) {
            self.cleanups.lock().expect("lock").push((killed, folder_changed_successfully));
        }
    }

    fn manager() -> (LocationManager, Arc<RecordingHost>) {
        let host = Arc::new(RecordingHost::new());
        (LocationManager::new(Arc::clone(&host) as Arc<dyn LocationHost>), host)
    }

    fn url() -> FileUrl {
        FileUrl::parse("file:///change", &mc_vfs::SchemeRegistry::with_builtin_handlers(""))
            .expect("url")
    }

    #[test]
    fn start__task_completes__cleanup_called_once_with_result() {
        let (release, entered) = Release::new();
        let task = Arc::new(ProbeTask::new(Arc::clone(&release), true));
        let thread = ChangeFolderThread::new(task.clone());
        let (manager, _) = manager();
        thread.start(&manager, &url()).expect("start");
        entered.recv_timeout(Duration::from_secs(5)).expect("entered");
        assert_eq!(*task.killed_at_start.lock().expect("lock"), Some(false));
        assert!(!thread.is_killed());
        release.release();
        thread.wait();
        assert_eq!(task.cleanups(), vec![(false, true)]);
        // Повторный wait безопасен (поток уже присоединён).
        thread.wait();
    }

    #[test]
    fn start__location_listeners__changing_fired_before_task_runs() {
        use crate::location::{LocationEvent, LocationListener};
        use std::sync::Mutex;

        struct Log(Mutex<Vec<String>>);
        impl LocationListener for Log {
            fn location_changing(&self, event: &LocationEvent) {
                self.0.lock().expect("lock").push(format!("changing:{}", event.folder_url()));
            }
        }

        struct Task(Arc<Log>, Arc<Release>);
        impl ChangeFolderTask for Task {
            fn run(&self, _thread: &ChangeFolderThread) -> bool {
                self.0.0.lock().expect("lock").push("run".to_owned());
                self.1.release();
                true
            }

            fn cleanup(&self, _killed: bool, _changed: bool) {}
        }

        let (release, _entered) = Release::new();
        let log = Arc::new(Log(Mutex::new(Vec::new())));
        let (manager, _) = manager();
        manager.add_location_listener(&(Arc::clone(&log) as Arc<dyn LocationListener>));
        let thread = ChangeFolderThread::new(Arc::new(Task(Arc::clone(&log), release)));
        thread.start(&manager, &url()).expect("start");
        thread.wait();
        assert_eq!(
            *log.0.lock().expect("lock"),
            vec!["changing:file:///change".to_owned(), "run".to_owned()]
        );
        // Пустые методы по умолчанию для слушателя, переопределившего только
        // location_changing.
        let event = LocationEvent::new(url());
        LocationListener::location_changed(&*log, &event);
        LocationListener::location_cancelled(&*log, &event);
        LocationListener::location_failed(&*log, &event);
    }

    #[test]
    fn try_kill__first_call__marks_killed_and_returns_true() {
        let (release, entered) = Release::new();
        let task = Arc::new(ProbeTask::new(Arc::clone(&release), true));
        let thread = ChangeFolderThread::new(task.clone());
        let (manager, _) = manager();
        thread.start(&manager, &url()).expect("start");
        entered.recv_timeout(Duration::from_secs(5)).expect("entered");
        assert!(thread.try_kill());
        assert!(thread.is_killed());
        assert_eq!(task.cleanups().len(), 0);
        // Первый tryKill ставит killed_by_interrupt повторно не вызывая cleanup.
        assert!(!task.cleanups().contains(&(true, false)));
        release.release();
        thread.wait();
        assert_eq!(task.cleanups(), vec![(true, true)]);
    }

    #[test]
    fn try_kill__second_call__runs_cleanup_once_and_third_is_false() {
        let (release, entered) = Release::new();
        let task = Arc::new(ProbeTask::new(Arc::clone(&release), true));
        let thread = ChangeFolderThread::new(task.clone());
        let (manager, _) = manager();
        thread.start(&manager, &url()).expect("start");
        entered.recv_timeout(Duration::from_secs(5)).expect("entered");
        assert!(thread.try_kill());
        assert!(thread.try_kill());
        assert_eq!(task.cleanups(), vec![(true, false)]);
        assert!(!thread.try_kill());
        release.release();
        thread.wait();
        // cleanup из завершившегося потока игнорируется (disposed).
        assert_eq!(task.cleanups(), vec![(true, false)]);
    }

    #[test]
    fn try_kill__after_mark_do_not_kill__returns_false_and_keeps_going() {
        let (release, entered) = Release::new();
        let task = Arc::new(ProbeTask::new(Arc::clone(&release), true));
        let thread = ChangeFolderThread::new(task.clone());
        let (manager, _) = manager();
        thread.start(&manager, &url()).expect("start");
        entered.recv_timeout(Duration::from_secs(5)).expect("entered");
        thread.mark_do_not_kill();
        assert!(!thread.try_kill());
        assert!(!thread.is_killed());
        release.release();
        thread.wait();
        assert_eq!(task.cleanups(), vec![(false, true)]);
    }

    #[test]
    fn cleanup__called_twice__second_ignored() {
        let (release, _entered) = Release::new();
        let task = Arc::new(ProbeTask::new(Arc::clone(&release), false));
        let thread = ChangeFolderThread::new(task.clone());
        thread.cleanup(false);
        thread.cleanup(true);
        assert_eq!(task.cleanups(), vec![(false, false)]);
        assert_eq!(task.cleanups().len(), 1);
    }

    #[test]
    fn new__task_handle__isolated_state_per_thread() {
        let (release, _entered) = Release::new();
        let first = ChangeFolderThread::new(Arc::new(ProbeTask::new(Arc::clone(&release), true)));
        let second = ChangeFolderThread::new(Arc::new(ProbeTask::new(release, true)));
        assert!(first.try_kill());
        assert!(first.is_killed());
        assert!(!second.is_killed());
        assert!(second.try_kill());
        drop(FileHandle::new(std::sync::Arc::new(mc_vfs::DummyFile::new(url()))));
    }
}
