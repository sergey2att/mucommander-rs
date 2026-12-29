//! Монитор изменений текущего каталога (`FolderChangeMonitor`).
//!
//! В Java один общий поток раз в [`TICK`] мс опрашивает все
//! зарегистрированные мониторы (по одному на панель): если окно активно и
//! каталог не меняется, проверяется дата/события наблюдаемого каталога, и при
//! изменении запускается обновление панели. Период проверки берётся из
//! настроек (`auto_refresh.check_period`, `auto_refresh.wait_after_refresh`), а
//! пауза после проверки растёт, если проверка занимала время
//! (`WAIT_MULTIPLIER` × среднее время проверки).
//!
//! В порте нет статического потока и Swing-таймера: реестр
//! [`FolderChangeMonitors`] заменяет статические поля `instances`/
//! `monitorThread`/`forceRefresh`/`disableAutoRefreshFilter`, а один шаг цикла
//! выполняет [`FolderChangeMonitors::tick`] (его вызывает GUI-таймер или
//! вызывающий код).
//!
//! Отличия от Java-оригинала (см. `docs/BACKLOG.md` #77):
//!
//! - `checkPeriod`/`waitAfterRefresh` передаются явно в конструктор монитора
//!   (в Java читались один раз в статическом блоке из `MuConfigurations`);
//! - регистрация в реестре и подписка на `LocationManager` выполняются
//!   [`FolderChangeMonitors::add`] (в Java — конструктором монитора);
//! - проверка «один `WindowFocusListener` на `MainFrame`» не портирована:
//!   события фокуса/закрытия окна доставляет вызывающий код
//!   ([`FolderChangeMonitor::window_gained_focus`],
//!   [`FolderChangeMonitor::window_closed`]);
//! - `folderPanel.getFileTable().isActiveTable() || isFocusOwner()` заменено
//!   методом [`LocationHost::is_file_table_auto_refreshable`];
//! - `FolderPanel.tryRefreshCurrentFolder()` заменён
//!   [`LocationChanger::try_refresh_current_folder`].
//!
//! [`LocationChanger::try_refresh_current_folder`]: crate::LocationChanger::try_refresh_current_folder

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use mc_filter::FileFilter;
use mc_job::{Clock, JobsManager};
use mc_vfs::{FileHandle, protocol};

use crate::location::{LocationEvent, LocationHost, LocationListener, LocationManager};
use crate::location_changer::LocationChanger;

/// Шаг цикла монитора в миллисекундах (`TICK`).
pub const TICK: i64 = 300;

/// Во сколько раз среднее время проверки увеличивает паузу до следующей
/// (`WAIT_MULTIPLIER`).
pub const WAIT_MULTIPLIER: i32 = 50;

/// Фильтр схемы S3, для которой автообновление отключено по умолчанию
/// (`FileProtocols.S3` в анонимном `AbstractFileFilter` Java).
#[derive(Debug)]
struct S3AutoRefreshFilter;

impl FileFilter for S3AutoRefreshFilter {
    fn accept(&self, file: &FileHandle) -> bool {
        file.url().scheme() == protocol::S3
    }

    fn is_inverted(&self) -> bool {
        false
    }
}

struct MonitorsState {
    running: bool,
    force_refresh: bool,
    monitors: Vec<Arc<FolderChangeMonitor>>,
    auto_refresh_filters: Vec<Box<dyn FileFilter>>,
}

struct MonitorsInner {
    state: Mutex<MonitorsState>,
}

/// Реестр мониторов (`instances`, `monitorThread`, `forceRefresh`,
/// `disableAutoRefreshFilter` Java-оригинала).
///
/// Клонируемые хендлы разделяют состояние.
#[derive(Clone)]
pub struct FolderChangeMonitors {
    inner: Arc<MonitorsInner>,
}

impl FolderChangeMonitors {
    /// Создаёт реестр; мониторинг считается запущенным, если
    /// `check_period >= 0` (`initMonitoringThread` в Java не стартует поток
    /// при отрицательном периоде). Фильтр S3 добавляется сразу.
    #[must_use]
    pub fn new(check_period: i64) -> Self {
        Self {
            inner: Arc::new(MonitorsInner {
                state: Mutex::new(MonitorsState {
                    running: check_period >= 0,
                    force_refresh: false,
                    monitors: Vec::new(),
                    auto_refresh_filters: vec![Box::new(S3AutoRefreshFilter)],
                }),
            }),
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, MonitorsState> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Добавляет фильтр каталогов с отключённым автообновлением
    /// (`addDisableAutoRefreshFilter`); фильтры объединяются по «или».
    pub fn add_disable_auto_refresh_filter(&self, filter: Box<dyn FileFilter>) {
        self.lock_state().auto_refresh_filters.push(filter);
    }

    /// Регистрирует монитор (`instances.add(this)` и
    /// `locationManager.addLocationListener(this)` из конструктора Java).
    pub fn add(&self, monitor: Arc<FolderChangeMonitor>) {
        let listener: Arc<dyn LocationListener> = Arc::clone(&monitor) as Arc<dyn LocationListener>;
        monitor.location_manager.add_location_listener(&listener);
        self.lock_state().monitors.push(monitor);
    }

    /// Убирает монитор из реестра (`windowClosed`: `instances.remove(this)`).
    pub fn remove(&self, monitor: &Arc<FolderChangeMonitor>) {
        self.lock_state().monitors.retain(|existing| !Arc::ptr_eq(existing, monitor));
    }

    /// Останавливает мониторинг (`stop()`: `monitorThread = null`).
    pub fn stop(&self) {
        self.lock_state().running = false;
    }

    /// Идёт ли мониторинг (`monitorThread != null`).
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.lock_state().running
    }

    /// Требует немедленной проверки при следующем тике
    /// (`windowGainedFocus`: `forceRefresh = true`).
    pub fn force_refresh(&self) {
        self.lock_state().force_refresh = true;
    }

    /// Один шаг цикла монитора (`run()` Java без `sleep`): если мониторинг
    /// запущен, сбрасывает `forceRefresh` и опрашивает снимок списка мониторов.
    pub fn tick(&self) {
        let (running, force_refresh, monitors) = {
            let mut state = self.lock_state();
            (state.running, std::mem::take(&mut state.force_refresh), state.monitors.clone())
        };
        if !running {
            return;
        }
        for monitor in monitors {
            monitor.poll(force_refresh);
        }
    }

    fn matches_disable_auto_refresh(&self, folder: &FileHandle) -> bool {
        self.lock_state().auto_refresh_filters.iter().any(|filter| filter.matches(folder))
    }
}

#[derive(Debug)]
struct MonitorState {
    folder_changing: bool,
    wait_before_check_time: i64,
    last_check_timestamp: i64,
    total_check_time: i64,
    nb_samples: i32,
}

/// Монитор изменений текущего каталога панели (`FolderChangeMonitor`).
pub struct FolderChangeMonitor {
    host: Arc<dyn LocationHost>,
    location_manager: LocationManager,
    changer: LocationChanger,
    jobs: JobsManager,
    clock: Arc<dyn Clock>,
    monitors: Weak<MonitorsInner>,
    check_period: i64,
    wait_after_refresh: i64,
    state: Mutex<MonitorState>,
}

/// Параметры создания [`FolderChangeMonitor`].
///
/// В Java `checkPeriod`/`waitAfterRefresh` читались из `MuConfigurations` в
/// статическом блоке, а реестр мониторов был статическим полем класса.
pub struct FolderChangeMonitorOptions {
    /// Источник времени (`System.currentTimeMillis()` в Java).
    pub clock: Arc<dyn Clock>,
    /// Период проверки (`auto_refresh.check_period`), мс.
    pub check_period: i64,
    /// Пауза после обновления (`auto_refresh.wait_after_refresh`), мс.
    pub wait_after_refresh: i64,
    /// Реестр мониторов (`instances` и общий поток Java-оригинала).
    pub monitors: FolderChangeMonitors,
}

impl FolderChangeMonitor {
    /// Создаёт монитор (в реестр добавляет [`FolderChangeMonitors::add`]):
    /// `wait_before_check_time = wait_after_refresh`,
    /// `last_check_timestamp = clock.now_millis()`.
    #[must_use]
    pub fn new(
        host: Arc<dyn LocationHost>,
        location_manager: &LocationManager,
        changer: &LocationChanger,
        jobs: &JobsManager,
        options: FolderChangeMonitorOptions,
    ) -> Self {
        let last_check_timestamp = options.clock.now_millis();
        Self {
            host,
            location_manager: location_manager.clone(),
            changer: changer.clone(),
            jobs: jobs.clone(),
            clock: options.clock,
            monitors: Arc::downgrade(&options.monitors.inner),
            check_period: options.check_period,
            wait_after_refresh: options.wait_after_refresh,
            state: Mutex::new(MonitorState {
                folder_changing: false,
                wait_before_check_time: options.wait_after_refresh,
                last_check_timestamp,
                total_check_time: 0,
                nb_samples: 0,
            }),
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, MonitorState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Окно закрыто (`windowClosed`): монитор убирается из реестра.
    pub fn window_closed(self: &Arc<Self>) {
        if let Some(inner) = self.monitors.upgrade() {
            FolderChangeMonitors { inner }.remove(self);
        }
    }

    /// Окно получило фокус (`windowGainedFocus`): следующий тик проверит все
    /// мониторы немедленно (`forceRefresh = true`).
    pub fn window_gained_focus(&self) {
        if let Some(inner) = self.monitors.upgrade() {
            FolderChangeMonitors { inner }.force_refresh();
        }
    }

    /// Шаг опроса монитора (тело цикла `run()` для одного экземпляра).
    pub(crate) fn poll(&self, force_refresh: bool) {
        if !self.host.is_foreground_active() || self.lock_state().folder_changing {
            return;
        }
        let current = self.location_manager.current_folder();
        if let (Some(inner), Some(folder)) = (self.monitors.upgrade(), current.as_ref())
            && (FolderChangeMonitors { inner }).matches_disable_auto_refresh(folder)
        {
            let now = self.clock.now_millis();
            let mut state = self.lock_state();
            state.last_check_timestamp = now;
            state.wait_before_check_time = self.check_period;
            drop(state);
            return;
        }
        let (last_check_timestamp, wait_before_check_time) = {
            let state = self.lock_state();
            (state.last_check_timestamp, state.wait_before_check_time)
        };
        let now = self.clock.now_millis();
        let last_folder_change = self.changer.last_folder_change_time();
        if force_refresh
            || now - last_check_timestamp.max(last_folder_change) > wait_before_check_time
        {
            let wait_before_check_time = self.check_and_refresh(force_refresh);
            let now = self.clock.now_millis();
            let mut state = self.lock_state();
            state.wait_before_check_time = wait_before_check_time;
            state.last_check_timestamp = now;
        }
    }

    /// Проверяет каталог и при изменении запускает обновление
    /// (`checkAndRefresh`); возвращает паузу до следующей проверки.
    fn check_and_refresh(&self, force_refresh: bool) -> i64 {
        let may_change = self
            .location_manager
            .current_folder()
            .is_some_and(|folder| self.jobs.may_folder_change_by_existing_job(&folder));
        let changed = !may_change
            && self.host.is_file_table_auto_refreshable()
            && self.is_folder_changed(force_refresh);
        // Среднее время проверки снимается до запуска обновления: поток
        // обновления шлёт locationChanged, который сбрасывает счётчики
        // (`updateFolderInfo`), — в Java-оригинале это гонка.
        let (total, samples) = self.samples();
        let base = if changed {
            self.changer.try_refresh_current_folder(true);
            self.wait_after_refresh
        } else {
            self.check_period
        };
        if samples == 0 { base } else { base.max(estimated_wait(total, samples)) }
    }

    fn samples(&self) -> (i64, i32) {
        let state = self.lock_state();
        (state.total_check_time, state.nb_samples)
    }

    /// Проверка изменений каталога (`isFolderChanged`): обновляет среднее
    /// время проверки (`totalCheckTime`/`nbSamples`).
    fn is_folder_changed(&self, force_refresh: bool) -> bool {
        let time_stamp = self.clock.now_millis();
        let changed = self.location_manager.current_folder_changed(!force_refresh);
        let elapsed = self.clock.now_millis() - time_stamp;
        let mut state = self.lock_state();
        state.total_check_time += elapsed;
        state.nb_samples += 1;
        changed
    }

    fn update_folder_info(&self) {
        let mut state = self.lock_state();
        state.total_check_time = 0;
        state.nb_samples = 0;
    }

    /// Снимок состояния монитора для unit-тестов.
    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> MonitorSnapshot {
        let state = self.lock_state();
        MonitorSnapshot {
            folder_changing: state.folder_changing,
            wait_before_check_time: state.wait_before_check_time,
            last_check_timestamp: state.last_check_timestamp,
            total_check_time: state.total_check_time,
            nb_samples: state.nb_samples,
        }
    }
}

/// Снимок состояния [`FolderChangeMonitor`] для unit-тестов.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MonitorSnapshot {
    pub(crate) folder_changing: bool,
    pub(crate) wait_before_check_time: i64,
    pub(crate) last_check_timestamp: i64,
    pub(crate) total_check_time: i64,
    pub(crate) nb_samples: i32,
}

/// `(int)(WAIT_MULTIPLIER * (totalCheckTime / (float)nbSamples))` из Java.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
// ponytail: среднее время проверки — i64 мс, доля секунды в f32 как в Java;
// апгрейд — точная арифметика, если понадобится.
fn estimated_wait(total_check_time: i64, nb_samples: i32) -> i64 {
    let average = total_check_time as f32 / nb_samples as f32;
    i64::from((WAIT_MULTIPLIER as f32 * average) as i32)
}

impl LocationListener for FolderChangeMonitor {
    fn location_changing(&self, _event: &LocationEvent) {
        self.lock_state().folder_changing = true;
    }

    fn location_changed(&self, _event: &LocationEvent) {
        self.update_folder_info();
        self.lock_state().folder_changing = false;
    }

    fn location_cancelled(&self, _event: &LocationEvent) {
        self.lock_state().folder_changing = false;
    }

    fn location_failed(&self, _event: &LocationEvent) {
        self.lock_state().folder_changing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{FakeClock, FnProvider, ScriptClock, StubFile, TestEnv, english};
    use mc_job::{FileJob, JobBehaviour};
    use mc_vfs::{FileSet, FileUrl, SchemeRegistry, protocol};
    use mc_vfs_local::LocalProtocolProvider;
    use std::sync::atomic::{AtomicI64, Ordering};

    #[derive(Debug)]
    struct SchemeFilter(&'static str);

    impl FileFilter for SchemeFilter {
        fn accept(&self, file: &FileHandle) -> bool {
            file.url().scheme() == self.0
        }

        fn is_inverted(&self) -> bool {
            false
        }
    }

    fn stub_registry(
        build: impl Fn(&FileUrl) -> FileHandle + Send + Sync + 'static,
    ) -> SchemeRegistry {
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        LocalProtocolProvider::register(&mut registry);
        let build = Arc::new(build);
        for scheme in ["stub", protocol::S3, protocol::HTTP] {
            let build = Arc::clone(&build);
            registry.register_protocol(
                scheme,
                Arc::new(FnProvider(move |url: &FileUrl| Ok(build(url)))),
            );
        }
        registry
    }

    struct Fixture {
        env: TestEnv,
        monitors: FolderChangeMonitors,
        monitor: Arc<FolderChangeMonitor>,
        date: Arc<AtomicI64>,
        folder: FileHandle,
        fake_clock: Option<Arc<FakeClock>>,
    }

    impl Fixture {
        fn fake_clock(&self) -> &FakeClock {
            self.fake_clock.as_deref().expect("fake clock fixture")
        }
    }

    fn fixture_with_clock(
        clock: Arc<FakeClock>,
        location: &str,
        check_period: i64,
        wait_after_refresh: i64,
    ) -> Fixture {
        let retained = Arc::clone(&clock);
        build_fixture(clock, Some(retained), location, check_period, wait_after_refresh)
    }

    fn fixture_with_script_clock(
        clock: Arc<ScriptClock>,
        location: &str,
        check_period: i64,
        wait_after_refresh: i64,
    ) -> Fixture {
        build_fixture(clock, None, location, check_period, wait_after_refresh)
    }

    fn build_fixture(
        clock: Arc<dyn Clock>,
        fake_clock: Option<Arc<FakeClock>>,
        location: &str,
        check_period: i64,
        wait_after_refresh: i64,
    ) -> Fixture {
        let date = Arc::new(AtomicI64::new(100));
        let date_task = Arc::clone(&date);
        let registry = stub_registry(move |url: &FileUrl| {
            StubFile::directory(url.clone()).with_date_handle(Arc::clone(&date_task)).handle()
        });
        let env = TestEnv::with_any_clock(clock, registry);
        let folder = env.registry.get_file(&env.url(location)).expect("folder");
        let monitors = FolderChangeMonitors::new(check_period);
        let monitor = Arc::new(FolderChangeMonitor::new(
            Arc::clone(&env.host) as Arc<dyn LocationHost>,
            &env.location_manager,
            &env.changer,
            &env.jobs,
            FolderChangeMonitorOptions {
                clock: Arc::clone(&env.clock),
                check_period,
                wait_after_refresh,
                monitors: monitors.clone(),
            },
        ));
        monitors.add(Arc::clone(&monitor));
        Fixture { env, monitors, monitor, date, folder, fake_clock }
    }

    fn fixture(check_period: i64, wait_after_refresh: i64) -> Fixture {
        fixture_with_clock(
            Arc::new(FakeClock::new(1_000)),
            "stub://host/dir",
            check_period,
            wait_after_refresh,
        )
    }

    fn set_folder(fixture: &Fixture, folder: &FileHandle) {
        fixture
            .env
            .changer
            .set_current_folder(folder, None, false, false)
            .expect("set current folder");
    }

    struct RecordingJob {
        changed: bool,
    }

    impl JobBehaviour for RecordingJob {
        fn has_folder_changed_impl(&self, _job: &FileJob, _folder: &FileHandle) -> bool {
            self.changed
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

    #[test]
    fn new__initial_state__matches_java_defaults() {
        let fixture = fixture(3_000, 10_000);
        let snapshot = fixture.monitor.snapshot();
        assert!(!snapshot.folder_changing);
        assert_eq!(snapshot.wait_before_check_time, 10_000);
        assert_eq!(snapshot.last_check_timestamp, 1_000);
        assert_eq!(snapshot.total_check_time, 0);
        assert_eq!(snapshot.nb_samples, 0);
        assert!(fixture.monitors.is_running());
    }

    #[test]
    fn new__negative_check_period__monitoring_disabled() {
        let fixture = fixture(-1, 10_000);
        assert!(!fixture.monitors.is_running());
        set_folder(&fixture, &fixture.folder);
        fixture.date.store(200, Ordering::SeqCst);
        fixture.fake_clock().advance(1_000_000);
        fixture.monitors.tick();
        assert_eq!(fixture.monitor.snapshot().last_check_timestamp, 1_000);
        assert_eq!(fixture.env.host.presented().len(), 1);
    }

    #[test]
    fn poll__before_wait__no_check() {
        let fixture = fixture(3_000, 10_000);
        set_folder(&fixture, &fixture.folder);
        fixture.date.store(200, Ordering::SeqCst);
        fixture.monitors.tick();
        assert_eq!(fixture.monitor.snapshot().last_check_timestamp, 1_000);
        assert_eq!(fixture.monitor.snapshot().nb_samples, 0);
        assert_eq!(fixture.env.host.presented().len(), 1);
    }

    #[test]
    fn poll__last_folder_change_time__max_used_in_wait() {
        let fixture = fixture(3_000, 10_000);
        set_folder(&fixture, &fixture.folder);
        fixture.fake_clock().set(5_000);
        set_folder(&fixture, &fixture.folder);
        fixture.date.store(200, Ordering::SeqCst);
        // now=5000: 5000 - max(last_check=1000, last_folder_change=5000) = 0.
        fixture.monitors.tick();
        assert_eq!(fixture.monitor.snapshot().last_check_timestamp, 1_000);
        fixture.fake_clock().set(15_001);
        fixture.monitors.tick();
        fixture.env.wait_folder_change();
        assert_eq!(fixture.monitor.snapshot().last_check_timestamp, 15_001);
        assert_eq!(fixture.env.host.presented().len(), 3);
    }

    #[test]
    fn poll__folder_unchanged__wait_uses_check_period_and_average() {
        let clock = Arc::new(ScriptClock::new([
            1_000, 1_000,  // ctor, set_current_folder
            20_000, // условие проверки
            20_000, 20_300, // time_stamp и конец is_folder_changed (300 мс)
            20_500, // last_check_timestamp
        ]));
        let fixture = fixture_with_script_clock(clock, "stub://host/dir", 3_000, 10_000);
        set_folder(&fixture, &fixture.folder);
        fixture.monitors.tick();
        let snapshot = fixture.monitor.snapshot();
        // max(check_period=3000, 50 * 300 = 15000) = 15000.
        assert_eq!(snapshot.wait_before_check_time, 15_000);
        assert_eq!(snapshot.last_check_timestamp, 20_500);
        assert_eq!(snapshot.total_check_time, 300);
        assert_eq!(snapshot.nb_samples, 1);
        assert_eq!(fixture.env.host.presented().len(), 1);

        // Время не продвинулось: проверка не выполняется.
        fixture.monitors.tick();
        assert_eq!(fixture.monitor.snapshot().wait_before_check_time, 15_000);

        // forceRefresh: проверка вне зависимости от паузы; среднее накапливается.
        fixture.monitors.force_refresh();
        fixture.monitors.tick();
        let snapshot = fixture.monitor.snapshot();
        // 50 * (300 / 2) = 7500 > check_period.
        assert_eq!(snapshot.wait_before_check_time, 7_500);
        assert_eq!(snapshot.total_check_time, 300);
        assert_eq!(snapshot.nb_samples, 2);
    }

    #[test]
    fn poll__folder_changed__refreshes_and_wait_uses_average() {
        let clock = Arc::new(ScriptClock::new([
            1_000,  // ctor
            1_000,  // set_current_folder
            20_000, // условие
            30_000, 30_300, // is_folder_changed: 300 мс
            30_200, // last_check_timestamp
        ]));
        let fixture = fixture_with_script_clock(clock, "stub://host/dir", 3_000, 10_000);
        set_folder(&fixture, &fixture.folder);
        fixture.date.store(200, Ordering::SeqCst);
        fixture.monitors.tick();
        fixture.env.wait_folder_change();
        let snapshot = fixture.monitor.snapshot();
        // max(wait_after_refresh=10000, 50 * 300 = 15000) = 15000: среднее
        // снимается до запуска обновления, поэтому детерминировано.
        assert_eq!(snapshot.wait_before_check_time, 15_000);
        assert_eq!(snapshot.last_check_timestamp, 30_200);
        // locationChanged сбросил среднее (updateFolderInfo).
        assert_eq!(snapshot.total_check_time, 0);
        assert_eq!(snapshot.nb_samples, 0);
        assert!(!snapshot.folder_changing);
        // Открытие + обновление.
        assert_eq!(fixture.env.host.presented().len(), 2);
        assert!(fixture.env.events.take().contains(&"changed:stub://host/dir".to_owned()));
    }

    #[test]
    fn poll__auto_refresh_disabled_or_job_changes_folder__check_period_without_samples() {
        let fixture = fixture(3_000, 100);
        set_folder(&fixture, &fixture.folder);
        fixture.env.host.set_auto_refreshable(false);
        fixture.fake_clock().set(1_200);
        fixture.monitors.tick();
        let snapshot = fixture.monitor.snapshot();
        assert_eq!(snapshot.wait_before_check_time, 3_000);
        assert_eq!(snapshot.nb_samples, 0);
        assert_eq!(snapshot.last_check_timestamp, 1_200);
        assert_eq!(fixture.env.host.presented().len(), 1);

        // Задание, меняющее каталог, отменяет проверку.
        fixture.env.host.set_auto_refreshable(true);
        let job = FileJob::new(
            Arc::new(RecordingJob { changed: true }),
            FileSet::new(None),
            mc_job::JobOptions::new(english()),
        );
        // process_file в этом сценарии не вызывается — покрываем ветку
        // контракта RecordingJob явным вызовом.
        assert!(RecordingJob { changed: true }.process_file(&job, &fixture.folder, None));
        fixture.env.jobs.add_job(&job);
        fixture.fake_clock().set(5_000);
        fixture.monitors.tick();
        let snapshot = fixture.monitor.snapshot();
        assert_eq!(snapshot.wait_before_check_time, 3_000);
        assert_eq!(snapshot.nb_samples, 0);
        assert_eq!(snapshot.last_check_timestamp, 5_000);
        assert_eq!(fixture.env.host.presented().len(), 1);
    }

    #[test]
    fn poll__not_foreground_or_folder_changing__skips() {
        let fixture = fixture(3_000, 100);
        set_folder(&fixture, &fixture.folder);
        fixture.fake_clock().set(2_000);
        fixture.env.host.set_foreground_active(false);
        fixture.monitors.tick();
        assert_eq!(fixture.monitor.snapshot().last_check_timestamp, 1_000);
        fixture.env.host.set_foreground_active(true);

        // locationChanging взводит folder_changing (монитор — слушатель).
        let url = fixture.env.url("stub://host/dir");
        fixture.env.location_manager.fire_location_changing(url.clone());
        assert!(fixture.monitor.snapshot().folder_changing);
        fixture.monitors.tick();
        assert_eq!(fixture.monitor.snapshot().last_check_timestamp, 1_000);

        fixture.env.location_manager.fire_location_cancelled(url.clone());
        assert!(!fixture.monitor.snapshot().folder_changing);
        fixture.monitors.tick();
        assert_eq!(fixture.monitor.snapshot().last_check_timestamp, 2_000);
        assert_eq!(fixture.monitor.snapshot().nb_samples, 1);

        fixture.env.location_manager.fire_location_changing(url.clone());
        fixture.env.location_manager.fire_location_failed(url.clone());
        assert!(!fixture.monitor.snapshot().folder_changing);

        fixture.env.location_manager.fire_location_changed(url);
        let snapshot = fixture.monitor.snapshot();
        assert_eq!(snapshot.total_check_time, 0);
        assert_eq!(snapshot.nb_samples, 0);
    }

    #[test]
    fn poll__auto_refresh_disabled_filter__resets_wait_and_timestamp() {
        let fixture = fixture(3_000, 10_000);
        let s3_folder =
            fixture.env.registry.get_file(&fixture.env.url("s3://bucket/dir")).expect("s3");
        set_folder(&fixture, &s3_folder);
        fixture.fake_clock().set(5_000);
        fixture.date.store(200, Ordering::SeqCst);
        fixture.monitors.tick();
        let snapshot = fixture.monitor.snapshot();
        assert_eq!(snapshot.last_check_timestamp, 5_000);
        assert_eq!(snapshot.wait_before_check_time, 3_000);
        assert_eq!(snapshot.nb_samples, 0);
        // Обновление не запускалось: показан только исходный каталог.
        assert_eq!(fixture.env.host.presented().len(), 1);

        // Добавленный фильтр (http) тоже отключает автообновление.
        fixture.monitors.add_disable_auto_refresh_filter(Box::new(SchemeFilter(protocol::HTTP)));
        let http_folder =
            fixture.env.registry.get_file(&fixture.env.url("http://host/dir")).expect("http");
        set_folder(&fixture, &http_folder);
        fixture.fake_clock().set(9_000);
        fixture.monitors.tick();
        let snapshot = fixture.monitor.snapshot();
        assert_eq!(snapshot.last_check_timestamp, 9_000);
        assert_eq!(snapshot.wait_before_check_time, 3_000);
        assert_eq!(snapshot.nb_samples, 0);
    }

    #[test]
    fn window_gained_focus_and_closed__registry_coordination() {
        let fixture = fixture(3_000, 10_000);
        set_folder(&fixture, &fixture.folder);
        fixture.date.store(200, Ordering::SeqCst);
        fixture.monitors.tick();
        assert_eq!(fixture.env.host.presented().len(), 1);

        fixture.monitor.window_gained_focus();
        fixture.monitors.tick();
        fixture.env.wait_folder_change();
        assert_eq!(fixture.env.host.presented().len(), 2);

        fixture.monitor.window_closed();
        fixture.date.store(300, Ordering::SeqCst);
        fixture.fake_clock().advance(1_000_000);
        fixture.monitors.tick();
        assert_eq!(fixture.monitor.snapshot().nb_samples, 0);
        assert_eq!(fixture.env.host.presented().len(), 2);
    }

    #[test]
    fn stop__stops_monitoring() {
        let fixture = fixture(3_000, 100);
        set_folder(&fixture, &fixture.folder);
        fixture.fake_clock().set(2_000);
        fixture.monitors.stop();
        assert!(!fixture.monitors.is_running());
        fixture.monitors.tick();
        assert_eq!(fixture.monitor.snapshot().last_check_timestamp, 1_000);
    }

    #[test]
    fn remove__not_registered_monitor__noop() {
        let fixture = fixture(3_000, 100);
        set_folder(&fixture, &fixture.folder);
        let monitors = FolderChangeMonitors::new(3_000);
        let extra = Arc::new(FolderChangeMonitor::new(
            Arc::clone(&fixture.env.host) as Arc<dyn LocationHost>,
            &fixture.env.location_manager,
            &fixture.env.changer,
            &fixture.env.jobs,
            FolderChangeMonitorOptions {
                clock: Arc::clone(&fixture.env.clock),
                check_period: 3_000,
                wait_after_refresh: 100,
                monitors: monitors.clone(),
            },
        ));
        monitors.remove(&extra);
        fixture.fake_clock().set(2_000);
        fixture.monitors.tick();
        assert_eq!(extra.snapshot().last_check_timestamp, 1_000);
        assert_eq!(fixture.monitor.snapshot().last_check_timestamp, 2_000);
    }

    #[test]
    fn poll__registry_dropped__monitor_still_works_without_filters() {
        let date = Arc::new(AtomicI64::new(100));
        let date_task = Arc::clone(&date);
        let registry = stub_registry(move |url: &FileUrl| {
            StubFile::directory(url.clone()).with_date_handle(Arc::clone(&date_task)).handle()
        });
        let clock = Arc::new(ScriptClock::new([1_000, 1_000, 20_000, 20_000, 20_000, 20_000]));
        let env = TestEnv::with_any_clock(clock, registry);
        let folder = env.registry.get_file(&env.url("stub://host/dir")).expect("folder");
        let monitors = FolderChangeMonitors::new(3_000);
        let monitor = Arc::new(FolderChangeMonitor::new(
            Arc::clone(&env.host) as Arc<dyn LocationHost>,
            &env.location_manager,
            &env.changer,
            &env.jobs,
            FolderChangeMonitorOptions {
                clock: Arc::clone(&env.clock),
                check_period: 3_000,
                wait_after_refresh: 100,
                monitors: monitors.clone(),
            },
        ));
        set_folder_with_changer(&env, &folder);
        drop(monitors);
        monitor.window_gained_focus();
        monitor.window_closed();
        date.store(200, Ordering::SeqCst);
        monitor.poll(true);
        env.wait_folder_change();
        assert_eq!(env.host.presented().len(), 2);
    }

    fn set_folder_with_changer(env: &TestEnv, folder: &FileHandle) {
        env.changer.set_current_folder(folder, None, false, false).expect("set");
    }

    #[test]
    fn estimated_wait__java_float_formula__matches() {
        assert_eq!(estimated_wait(100, 1), 5_000);
        assert_eq!(estimated_wait(301, 2), 7_525);
        assert_eq!(estimated_wait(0, 1), 0);
        assert_eq!(estimated_wait(10, 4), 125);
    }

    #[test]
    fn tick__no_monitors__noop() {
        let monitors = FolderChangeMonitors::new(3_000);
        monitors.tick();
        monitors.force_refresh();
        monitors.tick();
        assert!(monitors.is_running());
    }
}
