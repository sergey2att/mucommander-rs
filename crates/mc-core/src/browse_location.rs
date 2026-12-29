//! Поток смены каталога (`BrowseLocationThread`).
//!
//! Повторяет алгоритм Java-оригинала: предварительная аутентификация →
//! разрешение файла по URL → проверки существования/читаемости → вопрос
//! «browse or download» для browsable-файлов → переход к родителю для
//! обычного файла → следование каноническому пути при
//! `CdFollowsSymlinks`/HTTP → листинг и установка текущего каталога →
//! резервный переход к «workable» каталогу при ошибке (если запрошен
//! `findWorkableFolder`) → очистка с событием `locationCancelled`/
//! `locationFailed`/`locationChanged`.
//!
//! Отличия от Java-оригинала (см. `docs/BACKLOG.md` #77):
//!
//! - Swing-диалоги заменены трейтами [`LocationDialogs`](crate::LocationDialogs)/
//!   [`LocationAuth`](crate::LocationAuth), курсор «занято» и
//!   `MainFrame.setNoEventsMode` отображены на [`LocationHost`];
//! - `AuthException` в Java ловится как `Exception`; в Rust ошибка
//!   [`FileError::Auth`](mc_vfs::FileError::Auth) приходит из
//!   [`LocationManager::set_current_folder`](crate::LocationManager::set_current_folder);
//!   ошибка `FileFactory.getFile` трактуется как `null` (как `IOException`,
//!   который Java-фабрика глотает);
//! - `getWorkableFolder`, вернувший `null` (нет ни родителя, ни тома),
//!   трактуется как «рабочего каталога нет»: показывается диалог «каталог не
//!   существует» (в Java был бы `NullPointerException`);
//! - поля `folder`/`folder_url` защищены `Mutex`: второй `tryKill` может
//!   вызвать `cleanup` из чужого потока.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use mc_prefs::{MuPreference, defaults};
use mc_vfs::{AuthenticationType, CachedFile, FileError, FileHandle, FileUrl, protocol};

use crate::change_folder::{ChangeFolderTask, ChangeFolderThread};
use crate::dialog::{BrowseLocationAction, CredentialsMapping};
use crate::location_changer::CoreContext;

struct BrowseState {
    folder: Option<FileHandle>,
    folder_url: FileUrl,
    file_to_select: Option<FileHandle>,
    find_workable_folder: bool,
    change_locked_tab: bool,
    credentials_mapping: Option<CredentialsMapping>,
}

/// Результат одного прохода проверки/разрешения каталога.
enum ResolveOutcome {
    /// Каталог готов к установке.
    Ready(FileHandle),
    /// Повторить итерацию цикла (`continue` в Java).
    Retry,
    /// Выйти из цикла без смены каталога (`break` в Java).
    Aborted,
}

/// Поток смены каталога (`BrowseLocationThread`).
pub struct BrowseLocationThread {
    context: Arc<CoreContext>,
    slot: Weak<Mutex<Option<ChangeFolderThread>>>,
    state: Mutex<BrowseState>,
}

impl BrowseLocationThread {
    /// Создаёт поток для уже разрешённого файла
    /// (`BrowseLocationThread(AbstractFile, ...)`): `CachedFile`
    /// разворачивается до проксируемого файла, как в Java.
    // Разветвление без замыкания: ветка `None` защитная (CachedFile без
    // проксируемого файла невозможен), отдельная функция-замыкание не нужна.
    #[allow(clippy::option_if_let_else)]
    pub(crate) fn from_file(
        context: Arc<CoreContext>,
        slot: Weak<Mutex<Option<ChangeFolderThread>>>,
        folder: &FileHandle,
        find_workable_folder: bool,
        change_locked_tab: bool,
        file_to_select: Option<FileHandle>,
    ) -> Self {
        let folder = if folder.as_any().is::<CachedFile>() {
            match folder.proxied_file() {
                Some(proxied) => proxied,
                None => folder.clone(),
            }
        } else {
            folder.clone()
        };
        Self::with_state(
            context,
            slot,
            BrowseState {
                folder_url: folder.url().clone(),
                folder: Some(folder),
                file_to_select,
                find_workable_folder,
                change_locked_tab,
                credentials_mapping: None,
            },
        )
    }

    /// Создаёт поток для URL
    /// (`BrowseLocationThread(FileURL, CredentialsMapping, ...)`).
    pub(crate) const fn from_url(
        context: Arc<CoreContext>,
        slot: Weak<Mutex<Option<ChangeFolderThread>>>,
        folder_url: FileUrl,
        credentials_mapping: Option<CredentialsMapping>,
        change_locked_tab: bool,
        file_to_select: Option<FileHandle>,
    ) -> Self {
        Self::with_state(
            context,
            slot,
            BrowseState {
                folder: None,
                folder_url,
                file_to_select,
                find_workable_folder: false,
                change_locked_tab,
                credentials_mapping,
            },
        )
    }

    const fn with_state(
        context: Arc<CoreContext>,
        slot: Weak<Mutex<Option<ChangeFolderThread>>>,
        state: BrowseState,
    ) -> Self {
        Self { context, slot, state: Mutex::new(state) }
    }

    fn lock_state(&self) -> MutexGuard<'_, BrowseState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn folder_url(&self) -> FileUrl {
        self.lock_state().folder_url.clone()
    }

    /// Следует ли за каноническим путём файла (`followCanonicalPath`):
    /// настройка `CdFollowsSymlinks` (или схема HTTP) и различие абсолютного
    /// и канонического путей.
    fn follow_canonical_path(&self, file: &FileHandle) -> bool {
        let follow_symlinks = self
            .context
            .preferences
            .get_boolean_or(MuPreference::CdFollowsSymlinks, defaults::CD_FOLLOWS_SYMLINKS);
        (follow_symlinks || file.url().scheme() == protocol::HTTP)
            && file.absolute_path_with(false) != file.canonical_path_with(false)
    }

    fn show_download_or_browse(&self, file: &FileHandle) -> Option<BrowseLocationAction> {
        let message = self.context.translator.get("table.download_or_browse");
        self.context.dialogs.ask_download_or_browse(file, &message, &BrowseLocationAction::ALL)
    }

    /// Переход к «workable» каталогу (`getWorkableFolder`): `Retry` с
    /// подменой `folder`/`folderURL` и сбросом `fileToSelect` либо диалог
    /// «каталог не существует» и `Aborted`.
    fn retry_with_workable_folder(&self, folder: &FileHandle) -> ResolveOutcome {
        match crate::location_changer::CoreContext::get_workable_folder(folder) {
            Some(new_folder) if new_folder != *folder => {
                let mut state = self.lock_state();
                state.folder_url = new_folder.url().clone();
                state.folder = Some(new_folder);
                state.file_to_select = None;
                ResolveOutcome::Retry
            }
            _ => {
                self.context.show_folder_does_not_exist();
                ResolveOutcome::Aborted
            }
        }
    }

    /// Разрешение и проверка каталога (первая часть тела цикла `run`).
    fn resolve_folder(
        &self,
        thread: &ChangeFolderThread,
        canonical_path_followed: &mut bool,
    ) -> ResolveOutcome {
        let context = &self.context;
        let existing = self.lock_state().folder.clone();
        let folder = match existing {
            None => {
                let folder_url = self.folder_url();
                let Ok(file) = context.registry.get_file(&folder_url) else {
                    context.show_folder_does_not_exist();
                    return ResolveOutcome::Aborted;
                };
                if thread.is_killed() {
                    return ResolveOutcome::Aborted;
                }
                context.host.set_progress_value(25);
                if !file.exists() {
                    context.show_folder_does_not_exist();
                    return ResolveOutcome::Aborted;
                }
                if !file.can_read() {
                    context.show_failed_to_read_folder();
                    return ResolveOutcome::Aborted;
                }
                let file = if file.is_directory() {
                    file
                } else if file.is_browsable() {
                    if !context.global_history.contains(&folder_url)
                        && context.host.selected_file().as_ref() != Some(&file)
                    {
                        match self.show_download_or_browse(&file) {
                            Some(BrowseLocationAction::Browse) => {}
                            Some(BrowseLocationAction::Download) => {
                                context.dialogs.show_download_dialog(&file);
                                return ResolveOutcome::Aborted;
                            }
                            Some(BrowseLocationAction::Cancel) | None => {
                                return ResolveOutcome::Aborted;
                            }
                        }
                    }
                    file
                } else {
                    let Some(parent) = file.parent() else {
                        context.dialogs.show_download_dialog(&file);
                        return ResolveOutcome::Aborted;
                    };
                    self.lock_state().file_to_select = Some(file);
                    parent
                };
                self.lock_state().folder = Some(file.clone());
                file
            }
            Some(folder) => {
                if !folder.exists() {
                    if !self.lock_state().find_workable_folder {
                        context.show_folder_does_not_exist();
                        return ResolveOutcome::Aborted;
                    }
                    return self.retry_with_workable_folder(&folder);
                }
                if !folder.can_read() {
                    context.show_failed_to_read_folder();
                    return ResolveOutcome::Aborted;
                }
                folder
            }
        };

        if !*canonical_path_followed && self.follow_canonical_path(&folder) {
            let folder_url = self.folder_url();
            if let Ok(mut new_url) = FileUrl::parse(&folder.canonical_path(), &context.registry) {
                new_url.set_credentials(folder_url.credentials().cloned());
                new_url.import_properties(&folder_url);
                let mut state = self.lock_state();
                state.folder_url = new_url;
                state.folder = None;
                *canonical_path_followed = true;
                drop(state);
                return ResolveOutcome::Retry;
            }
        }
        ResolveOutcome::Ready(folder)
    }

    /// Предварительная аутентификация до цикла смены каталога.
    fn authenticate_before_change(&self) -> (Option<CredentialsMapping>, bool, bool) {
        let context = &self.context;
        let folder_url = self.folder_url();
        let authentication_type = folder_url.authentication_type();
        let mut new_credentials_mapping = self.lock_state().credentials_mapping.clone();
        let mut guest_credentials_selected = false;
        let mut user_cancelled = false;
        if let Some(mapping) = new_credentials_mapping.as_ref() {
            let mut state = self.lock_state();
            context.auth.authenticate(&mut state.folder_url, mapping);
        } else if !folder_url.contains_credentials()
            && !context.auth.is_sftp_with_private_key(&folder_url)
            && (authentication_type == AuthenticationType::AuthenticationRequired
                || (authentication_type == AuthenticationType::AuthenticationOptional
                    && context.auth.has_matching_credentials(&folder_url)))
        {
            let answer = context.auth.ask_credentials(&folder_url, false, None);
            new_credentials_mapping = answer.mapping;
            guest_credentials_selected = answer.guest_credentials_selected;
            if let Some(mapping) = new_credentials_mapping.as_ref() {
                let mut state = self.lock_state();
                context.auth.authenticate(&mut state.folder_url, mapping);
                state.folder = None;
            } else {
                user_cancelled = true;
            }
        }
        (new_credentials_mapping, guest_credentials_selected, user_cancelled)
    }
}

impl ChangeFolderTask for BrowseLocationThread {
    fn run(&self, thread: &ChangeFolderThread) -> bool {
        let context = &self.context;
        context.host.set_progress_value(10);
        let (mut new_credentials_mapping, mut guest_credentials_selected, user_cancelled) =
            self.authenticate_before_change();

        let mut folder_changed_successfully = false;
        if !user_cancelled {
            let mut canonical_path_followed = false;
            loop {
                context.host.set_no_events_mode(true);
                let folder = match self.resolve_folder(thread, &mut canonical_path_followed) {
                    ResolveOutcome::Ready(folder) => folder,
                    ResolveOutcome::Retry => continue,
                    ResolveOutcome::Aborted => break,
                };
                if thread.is_killed() {
                    break;
                }
                context.host.set_progress_value(50);
                if thread.is_killed() {
                    break;
                }
                thread.mark_do_not_kill();
                context.host.set_progress_value(75);
                let file_to_select = self.lock_state().file_to_select.clone();
                let change_locked_tab = self.lock_state().change_locked_tab;
                match context.set_current_folder(
                    &folder,
                    file_to_select.as_ref(),
                    change_locked_tab,
                    true,
                ) {
                    Ok(()) => {
                        context.host.set_progress_value(95);
                        if let Some(mapping) = new_credentials_mapping.as_ref()
                            && !guest_credentials_selected
                        {
                            context.auth.add_credentials(mapping);
                        }
                        folder_changed_successfully = true;
                        break;
                    }
                    Err(error) => {
                        // Ветка `if (killed)` из Java-`catch` недостижима: после
                        // mark_do_not_kill tryKill не выставляет killed (см. #77).
                        if let FileError::Auth(auth_exception) = &error {
                            let answer = context.auth.ask_credentials(
                                auth_exception.url(),
                                true,
                                auth_exception.message(),
                            );
                            new_credentials_mapping = answer.mapping;
                            guest_credentials_selected = answer.guest_credentials_selected;
                            if let Some(mapping) = new_credentials_mapping.as_ref() {
                                let mut state = self.lock_state();
                                state.folder = None;
                                context.auth.authenticate(&mut state.folder_url, mapping);
                                drop(state);
                                continue;
                            }
                            break;
                        }
                        if self.lock_state().find_workable_folder {
                            match self.retry_with_workable_folder(&folder) {
                                ResolveOutcome::Retry => continue,
                                ResolveOutcome::Ready(_) | ResolveOutcome::Aborted => break,
                            }
                        }
                        context.show_access_error(&error);
                        break;
                    }
                }
            }
        }
        folder_changed_successfully
    }

    fn cleanup(&self, killed: bool, folder_changed_successfully: bool) {
        let fail_url = {
            let state = self.lock_state();
            state.folder.as_ref().map_or_else(|| state.folder_url.clone(), |f| f.url().clone())
        };
        let context = &self.context;
        context.host.set_progress_value(0);
        if let Some(slot) = self.slot.upgrade() {
            *slot.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
        context.host.set_no_events_mode(false);
        if !folder_changed_successfully {
            if killed {
                context.location_manager.fire_location_cancelled(fail_url);
            } else {
                context.location_manager.fire_location_failed(fail_url);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialog::AuthAnswer;
    use crate::location::{LocationHost, LocationListener, LocationManager};
    use crate::location_changer::LocationChanger;
    use crate::test_support::{FakeAuth, FakeClock, FnProvider, StubFile, TestEnv};
    use mc_testkit::TempDir;
    use mc_vfs::{AuthException, Credentials, FileError};
    use std::sync::atomic::Ordering;

    fn stub_env(build: impl Fn(&FileUrl) -> FileHandle + Send + Sync + 'static) -> TestEnv {
        let mut registry = mc_vfs::SchemeRegistry::with_builtin_handlers("");
        mc_vfs_local::LocalProtocolProvider::register(&mut registry);
        let build = Arc::new(build);
        for scheme in ["stub", "http", "slow"] {
            let build = Arc::clone(&build);
            registry.register_protocol(
                scheme,
                Arc::new(FnProvider(move |url: &FileUrl| Ok(build(url)))),
            );
        }
        TestEnv::with_registry(Arc::new(FakeClock::new(0)), registry)
    }

    /// Делает первую установку каталога успешной, чтобы ошибки листинга в
    /// `LocationManager.set_current_folder` не проглатывались (`first_run`).
    fn prime(env: &TestEnv) -> FileHandle {
        let dir = TempDir::new("core-browse-prime").expect("temp dir");
        let folder = env.handle(dir.path());
        env.changer.set_current_folder(&folder, None, false, false).expect("prime");
        folder
    }

    #[test]
    fn from_file__cached_file__unwraps_proxy() {
        let env = TestEnv::new(Arc::new(FakeClock::new(0)));
        let dir = TempDir::new("core-browse-cached").expect("temp dir");
        let local = env.handle(dir.path());
        let cached = FileHandle::new(Arc::new(CachedFile::new(local.clone(), false)));
        env.changer.try_change_current_folder(&cached, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.location_manager.current_folder().expect("current"), local);
    }

    fn browsable_case(answer: Option<BrowseLocationAction>, history_hit: bool) -> TestEnv {
        let env = stub_env(|url: &FileUrl| {
            StubFile::directory(url.clone()).with_directory(false).with_archive(true).handle()
        });
        let url = env.url("stub://host/archive.zip");
        if history_hit {
            env.history.location_changed(&crate::location::LocationEvent::new(url.clone()));
        }
        env.dialogs.push_answer(answer);
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        env
    }

    #[test]
    fn run__browsable_file_browse_answer__sets_current_folder() {
        let env = browsable_case(Some(BrowseLocationAction::Browse), false);
        let asks = env.dialogs.ask_requests.lock().expect("lock").clone();
        assert_eq!(asks.len(), 1);
        assert_eq!(asks[0].0, "archive.zip");
        assert_eq!(asks[0].1, "Would you like to browse or download this file ?");
        assert_eq!(asks[0].2, BrowseLocationAction::ALL.to_vec());
        assert_eq!(
            env.location_manager.current_folder().expect("current").url().path(),
            "/archive.zip"
        );
        assert_eq!(env.host.progress_values(), vec![10, 25, 50, 75, 95, 0]);
        assert_eq!(env.dialogs.download_requests.lock().expect("lock").len(), 0);
    }

    #[test]
    fn run__browsable_file_download_answer__shows_download_dialog() {
        let env = browsable_case(Some(BrowseLocationAction::Download), false);
        assert_eq!(
            env.dialogs.download_requests.lock().expect("lock").clone(),
            vec!["archive.zip".to_owned()]
        );
        assert!(env.location_manager.current_folder().is_none());
        assert_eq!(
            env.events.take(),
            vec![
                "changing:stub://host/archive.zip".to_owned(),
                "failed:stub://host/archive.zip".to_owned(),
            ]
        );
        assert_eq!(env.host.progress_values(), vec![10, 25, 0]);
    }

    #[test]
    fn run__browsable_file_cancel_or_disposed__aborts_without_download() {
        for answer in [Some(BrowseLocationAction::Cancel), None] {
            let env = browsable_case(answer, false);
            assert_eq!(env.dialogs.download_requests.lock().expect("lock").len(), 0);
            assert!(env.location_manager.current_folder().is_none());
            assert_eq!(env.dialogs.missing_count(), 0);
            let events = env.events.take();
            assert!(events.contains(&"failed:stub://host/archive.zip".to_owned()), "{events:?}");
        }
    }

    #[test]
    fn run__browsable_file_in_history__no_question() {
        let env = browsable_case(None, true);
        assert_eq!(env.dialogs.ask_requests.lock().expect("lock").len(), 0);
        assert_eq!(
            env.location_manager.current_folder().expect("current").url().path(),
            "/archive.zip"
        );
    }

    #[test]
    fn run__browsable_file_selected__no_question() {
        let env = stub_env(|url: &FileUrl| {
            StubFile::directory(url.clone()).with_directory(false).with_archive(true).handle()
        });
        let url = env.url("stub://host/selected.zip");
        let selected = env.registry.get_file(&url).expect("file");
        env.host.set_selected(Some(selected));
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.dialogs.ask_requests.lock().expect("lock").len(), 0);
        assert_eq!(
            env.location_manager.current_folder().expect("current").url().path(),
            "/selected.zip"
        );
    }

    #[test]
    fn run__regular_file_with_parent__navigates_to_parent_and_selects_file() {
        let env = TestEnv::new(Arc::new(FakeClock::new(0)));
        let dir = TempDir::new("core-browse-parent").expect("temp dir");
        std::fs::write(dir.path().join("file.txt"), "x").expect("write");
        let file = env.handle(&dir.path().join("file.txt"));
        let parent = env.handle(dir.path());
        env.changer.try_change_current_folder_url(file.url(), false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.location_manager.current_folder().expect("current"), parent);
        let presented = env.host.presented();
        assert_eq!(presented.len(), 1);
        assert_eq!(presented[0].folder, parent);
        assert_eq!(presented[0].file_to_select.as_ref(), Some(&file));
    }

    #[test]
    fn run__regular_file_without_parent__shows_download_dialog() {
        let env = stub_env(|url: &FileUrl| {
            StubFile::directory(url.clone()).with_directory(false).handle()
        });
        let url = env.url("stub://host/orphan.bin");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(
            env.dialogs.download_requests.lock().expect("lock").clone(),
            vec!["orphan.bin".to_owned()]
        );
        assert!(env.location_manager.current_folder().is_none());
    }

    #[test]
    fn run__url_directory_unreadable__failed_to_read_dialog() {
        let env = stub_env(|url: &FileUrl| {
            StubFile::directory(url.clone()).with_readable(false).handle()
        });
        let url = env.url("stub://host/secret");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.dialogs.failed_to_read_count(), 1);
        assert_eq!(
            env.dialogs.failed_to_read_folder.lock().expect("lock")[0],
            ("Folder access error".to_owned(), "Failed to read this folder.".to_owned())
        );
        assert_eq!(
            env.events.take(),
            vec!["changing:stub://host/secret".to_owned(), "failed:stub://host/secret".to_owned(),]
        );
    }

    #[test]
    fn run__existing_folder_unreadable__failed_to_read_dialog() {
        let env = stub_env(|url: &FileUrl| {
            StubFile::directory(url.clone()).with_readable(false).handle()
        });
        let folder = env.registry.get_file(&env.url("stub://host/secret")).expect("file");
        env.changer.try_change_current_folder(&folder, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.dialogs.failed_to_read_count(), 1);
        assert_eq!(env.host.progress_values(), vec![10, 0]);
    }

    #[test]
    fn run__existing_folder_missing_find_workable__retries_with_parent() {
        fn url_from_parent(url: &FileUrl) -> FileUrl {
            let mut parent = url.clone();
            parent.set_path("/");
            parent
        }

        let env = stub_env(|url: &FileUrl| {
            if url.path() == "/child" {
                StubFile::directory(url.clone())
                    .with_exists(false)
                    .with_parent(Some(StubFile::directory(url_from_parent(url)).handle()))
                    .handle()
            } else {
                StubFile::directory(url.clone()).handle()
            }
        });
        let folder = env.registry.get_file(&env.url("stub://host/child")).expect("child");
        env.changer
            .try_change_current_folder_with(true, &folder, None, true, false)
            .expect("thread");
        env.wait_folder_change();
        assert_eq!(env.dialogs.missing_count(), 0);
        assert_eq!(env.location_manager.current_folder().expect("current").url().path(), "/");
    }

    #[test]
    fn run__existing_folder_missing_without_workable__shows_dialog() {
        let env =
            stub_env(|url: &FileUrl| StubFile::directory(url.clone()).with_exists(false).handle());
        let folder = env.registry.get_file(&env.url("stub://host/gone")).expect("file");
        env.changer.try_change_current_folder(&folder, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.dialogs.missing_count(), 1);
        assert_eq!(
            env.events.take(),
            vec!["changing:stub://host/gone".to_owned(), "failed:stub://host/gone".to_owned(),]
        );
    }

    #[test]
    fn run__existing_folder_missing_workable_equal__shows_dialog() {
        let env = stub_env(|url: &FileUrl| {
            if url.path() == "/self" {
                StubFile::directory(url.clone())
                    .with_exists(false)
                    .with_parent(Some(StubFile::directory(url.clone()).handle()))
                    .handle()
            } else {
                StubFile::directory(url.clone()).handle()
            }
        });
        let folder = env.registry.get_file(&env.url("stub://host/self")).expect("file");
        env.changer
            .try_change_current_folder_with(true, &folder, None, true, false)
            .expect("thread");
        env.wait_folder_change();
        assert_eq!(env.dialogs.missing_count(), 1);
        assert_eq!(env.host.progress_values(), vec![10, 0]);
    }

    fn error_stub_env(
        children: impl Fn() -> Result<Vec<FileHandle>, FileError> + Send + Sync + 'static,
    ) -> TestEnv {
        let children = Arc::new(children);
        stub_env(move |url: &FileUrl| {
            let children = Arc::clone(&children);
            StubFile::directory(url.clone()).with_children(move || children()).handle()
        })
    }

    #[test]
    fn run__listing_error_without_workable__shows_access_error() {
        let env = error_stub_env(|| Err(FileError::Io(std::io::Error::other("denied"))));
        prime(&env);
        let _ = env.events.take();
        let url = env.url("stub://host/broken");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        let errors = env.dialogs.access_errors.lock().expect("lock").clone();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].0, "Folder access error");
        assert_eq!(errors[0].1, "Unable to read folder content");
        assert!(errors[0].2.as_deref().expect("detail").contains("denied"));
        assert_eq!(env.dialogs.missing_count(), 0);
        assert_eq!(
            env.events.take(),
            vec!["changing:stub://host/broken".to_owned(), "failed:stub://host/broken".to_owned(),]
        );
    }

    #[test]
    fn run__listing_error_with_workable__retries_with_parent() {
        let mut registry = mc_vfs::SchemeRegistry::with_builtin_handlers("");
        mc_vfs_local::LocalProtocolProvider::register(&mut registry);
        let dir = TempDir::new("core-browse-workable-error").expect("temp dir");
        let parent_url = FileUrl::parse(&dir.path().to_string_lossy(), &registry).expect("url");
        let parent_handle = registry.get_file(&parent_url).expect("parent");
        let parent_clone = parent_handle.clone();
        registry.register_protocol(
            "stub",
            Arc::new(FnProvider(move |url: &FileUrl| {
                Ok(StubFile::directory(url.clone())
                    .with_parent(Some(parent_clone.clone()))
                    .with_children(|| Err(FileError::Io(std::io::Error::other("denied"))))
                    .handle())
            })),
        );
        let env = TestEnv::with_registry(Arc::new(FakeClock::new(0)), registry);
        prime(&env);
        let folder = env.registry.get_file(&env.url("stub://host/broken")).expect("file");
        env.changer
            .try_change_current_folder_with(true, &folder, None, true, false)
            .expect("thread");
        env.wait_folder_change();
        assert_eq!(env.dialogs.access_error_count(), 0);
        assert_eq!(env.dialogs.missing_count(), 0);
        assert_eq!(env.location_manager.current_folder().expect("current"), parent_handle);
    }

    #[test]
    fn run__listing_error_with_workable_equal__shows_missing_dialog() {
        let mut registry = mc_vfs::SchemeRegistry::with_builtin_handlers("");
        mc_vfs_local::LocalProtocolProvider::register(&mut registry);
        registry.register_protocol(
            "stub",
            Arc::new(FnProvider(|url: &FileUrl| {
                Ok(StubFile::directory(url.clone())
                    .with_parent(Some(StubFile::directory(url.clone()).handle()))
                    .with_children(|| Err(FileError::Io(std::io::Error::other("denied"))))
                    .handle())
            })),
        );
        let env = TestEnv::with_registry(Arc::new(FakeClock::new(0)), registry);
        prime(&env);
        let folder = env.registry.get_file(&env.url("stub://host/broken")).expect("file");
        env.changer
            .try_change_current_folder_with(true, &folder, None, true, false)
            .expect("thread");
        env.wait_folder_change();
        assert_eq!(env.dialogs.access_error_count(), 0);
        assert_eq!(env.dialogs.missing_count(), 1);
    }

    fn ftp_env(
        build: impl Fn(&FileUrl) -> Result<FileHandle, FileError> + Send + Sync + 'static,
    ) -> TestEnv {
        let mut registry = mc_vfs::SchemeRegistry::with_builtin_handlers("");
        mc_vfs_local::LocalProtocolProvider::register(&mut registry);
        registry.register_protocol("ftp", Arc::new(FnProvider(move |url: &FileUrl| build(url))));
        TestEnv::with_registry(Arc::new(FakeClock::new(0)), registry)
    }

    #[test]
    fn run__auth_error__retries_with_new_credentials_and_adds_them() {
        let unauthenticated = Arc::new(Mutex::new(None::<FileUrl>));
        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let unauthenticated_task = Arc::clone(&unauthenticated);
        let attempts_task = Arc::clone(&attempts);
        let env = ftp_env(move |url: &FileUrl| {
            if unauthenticated_task.lock().expect("lock").is_none() {
                *unauthenticated_task.lock().expect("lock") = Some(url.clone());
            }
            let unauthenticated_child = Arc::clone(&unauthenticated_task);
            let attempts_child = Arc::clone(&attempts_task);
            Ok(StubFile::directory(url.clone())
                .with_children(move || {
                    if attempts_child.fetch_add(1, Ordering::SeqCst) == 0 {
                        let url = unauthenticated_child.lock().expect("lock").clone().expect("url");
                        Err(FileError::Auth(Box::new(AuthException::with_message(url, "denied"))))
                    } else {
                        Ok(Vec::new())
                    }
                })
                .handle())
        });
        prime(&env);
        let _ = env.events.take();
        let mapping =
            CredentialsMapping::new(Credentials::new("user", "pw"), &env.url("ftp://host/"), false);
        env.auth.push_answer(AuthAnswer::with_credentials(mapping.clone(), false));
        env.auth.push_answer(AuthAnswer::with_credentials(mapping.clone(), false));
        let url = env.url("ftp://host/dir");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        let asked = env.auth.asked.lock().expect("lock").clone();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0], ("ftp://host/dir".to_owned(), false, None));
        assert_eq!(asked[1], ("ftp://host/dir".to_owned(), true, Some("denied".to_owned())));
        assert_eq!(env.auth.added.lock().expect("lock").clone(), vec![mapping]);
        let current = env.location_manager.current_folder().expect("current");
        assert_eq!(current.url().login(), Some("user"));
        assert_eq!(
            env.events.take(),
            vec![
                "changing:ftp://host/dir".to_owned(),
                // Display URL не показывает credentials (как в Java toString()).
                "changed:ftp://host/dir".to_owned(),
            ]
        );
    }

    #[test]
    fn run__auth_error_cancelled__fails_without_access_dialog() {
        let env = ftp_env(|url: &FileUrl| {
            let unauthenticated = url.clone();
            Ok(StubFile::directory(url.clone())
                .with_children(move || {
                    Err(FileError::Auth(Box::new(AuthException::new(unauthenticated.clone()))))
                })
                .handle())
        });
        let mapping =
            CredentialsMapping::new(Credentials::new("user", "pw"), &env.url("ftp://host/"), false);
        let primed = prime(&env);
        let _ = env.events.take();
        env.auth.push_answer(AuthAnswer::with_credentials(mapping, false));
        env.auth.push_answer(AuthAnswer::cancelled());
        let url = env.url("ftp://host/dir");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.auth.added.lock().expect("lock").len(), 0);
        assert_eq!(env.dialogs.access_error_count(), 0);
        assert_eq!(env.dialogs.missing_count(), 0);
        assert!(env.events.take().contains(&"failed:ftp://host/dir".to_owned()));
        assert_eq!(env.location_manager.current_folder().expect("current"), primed);
    }

    #[test]
    fn run__auth_precheck_cancelled__fails_without_dialogs() {
        let env = TestEnv::new(Arc::new(FakeClock::new(0)));
        let url = env.url("ftp://host/dir");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        let asked = env.auth.asked.lock().expect("lock").clone();
        assert_eq!(asked, vec![("ftp://host/dir".to_owned(), false, None)]);
        assert_eq!(env.dialogs.missing_count(), 0);
        assert_eq!(env.host.progress_values(), vec![10, 0]);
        // cleanup() снимает no-events даже если цикл не начался.
        assert_eq!(env.host.no_events(), vec![false]);
        assert_eq!(
            env.events.take(),
            vec!["changing:ftp://host/dir".to_owned(), "failed:ftp://host/dir".to_owned(),]
        );
    }

    #[test]
    fn run__auth_precheck_url_has_credentials__skips_dialog() {
        let env = ftp_env(|url: &FileUrl| Ok(StubFile::directory(url.clone()).handle()));
        let url = env.url("ftp://user:pw@host/dir");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.auth.asked.lock().expect("lock").len(), 0);
        assert!(env.location_manager.current_folder().is_some());
    }

    #[test]
    fn run__auth_precheck_sftp_private_key__skips_dialog() {
        let env = ftp_env(|url: &FileUrl| Ok(StubFile::directory(url.clone()).handle()));
        env.auth.sftp_private_key.store(true, Ordering::SeqCst);
        let url = env.url("ftp://host/dir");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.auth.asked.lock().expect("lock").len(), 0);
        assert!(env.location_manager.current_folder().is_some());
    }

    #[test]
    fn run__auth_precheck_optional_with_matching__asks() {
        let env = TestEnv::new(Arc::new(FakeClock::new(0)));
        env.auth.matching.store(true, Ordering::SeqCst);
        env.auth.push_answer(AuthAnswer::cancelled());
        let url = env.url("hdfs://host/dir");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.auth.asked.lock().expect("lock").len(), 1);
        assert!(env.location_manager.current_folder().is_none());
    }

    #[test]
    fn run__auth_precheck_optional_without_matching__skips_dialog() {
        let env = TestEnv::new(Arc::new(FakeClock::new(0)));
        let url = env.url("hdfs://host/dir");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.auth.asked.lock().expect("lock").len(), 0);
        assert_eq!(env.dialogs.missing_count(), 1);
    }

    #[test]
    fn run__guest_credentials_selected__not_added() {
        let env = ftp_env(|url: &FileUrl| Ok(StubFile::directory(url.clone()).handle()));
        let mapping =
            CredentialsMapping::new(Credentials::new("guest", ""), &env.url("ftp://host/"), false);
        env.auth.push_answer(AuthAnswer::with_credentials(mapping, true));
        let url = env.url("ftp://host/dir");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.auth.added.lock().expect("lock").len(), 0);
        assert!(env.location_manager.current_folder().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn run__canonical_path_followed__symlink_resolves_to_target() {
        let env = TestEnv::new(Arc::new(FakeClock::new(0)));
        let target_dir = TempDir::new("core-browse-target").expect("temp dir");
        let link_dir = TempDir::new("core-browse-link").expect("temp dir");
        let link = link_dir.path().join("link");
        std::os::unix::fs::symlink(target_dir.path(), &link).expect("symlink");
        env.preferences.set_boolean(MuPreference::CdFollowsSymlinks, true);
        let link_url = env.url(&link.to_string_lossy());
        env.changer.try_change_current_folder_url(&link_url, false).expect("thread");
        env.wait_folder_change();
        let current = env.location_manager.current_folder().expect("current");
        assert_eq!(current.canonical_path(), current.absolute_path());
        assert_eq!(
            current.url().path().trim_end_matches('/'),
            target_dir.path().canonicalize().expect("canonical").to_string_lossy()
        );
        assert_eq!(env.host.presented().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn run__canonical_path_not_followed__symlink_kept() {
        let env = TestEnv::new(Arc::new(FakeClock::new(0)));
        let target_dir = TempDir::new("core-browse-target2").expect("temp dir");
        let link_dir = TempDir::new("core-browse-link2").expect("temp dir");
        let link = link_dir.path().join("link");
        std::os::unix::fs::symlink(target_dir.path(), &link).expect("symlink");
        let link_url = env.url(&link.to_string_lossy());
        env.changer.try_change_current_folder_url(&link_url, false).expect("thread");
        env.wait_folder_change();
        let current = env.location_manager.current_folder().expect("current");
        assert!(current.url().path().ends_with("/link"));
    }

    #[test]
    fn run__http_scheme__follows_canonical_path() {
        let env = stub_env(|url: &FileUrl| {
            if url.path() == "/link" {
                StubFile::directory(url.clone()).with_canonical_path("http://host/real").handle()
            } else {
                StubFile::directory(url.clone()).handle()
            }
        });
        let url = env.url("http://host/link");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        let current = env.location_manager.current_folder().expect("current");
        assert_eq!(current.url().to_string(), "http://host/real");
    }

    #[test]
    fn run__malformed_canonical_path__keeps_original() {
        let env = stub_env(|url: &FileUrl| {
            StubFile::directory(url.clone()).with_canonical_path("not a valid url").handle()
        });
        let url = env.url("http://host/link");
        env.changer.try_change_current_folder_url(&url, false).expect("thread");
        env.wait_folder_change();
        assert_eq!(env.location_manager.current_folder().expect("current").url().path(), "/link");
    }

    /// Хост, вызывающий `try_kill_change_folder_thread` при заданном значении
    /// прогресса (проверка `killed` между resolve и `mark_do_not_kill`).
    struct KillOnProgressHost {
        inner: Arc<crate::test_support::RecordingHost>,
        changer: Mutex<Option<LocationChanger>>,
        target: i32,
    }

    impl LocationHost for KillOnProgressHost {
        fn set_progress_value(&self, value: i32) {
            self.inner.set_progress_value(value);
            if value == self.target
                && let Some(changer) =
                    self.changer.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
            {
                changer.try_kill_change_folder_thread();
            }
        }

        fn set_no_events_mode(&self, no_events: bool) {
            self.inner.set_no_events_mode(no_events);
        }

        fn set_current_folder(
            &self,
            folder: &FileHandle,
            children: &[FileHandle],
            file_to_select: Option<&FileHandle>,
            change_locked_tab: bool,
        ) {
            self.inner.set_current_folder(folder, children, file_to_select, change_locked_tab);
        }

        fn selected_file(&self) -> Option<FileHandle> {
            self.inner.selected_file()
        }

        fn is_foreground_active(&self) -> bool {
            self.inner.is_foreground_active()
        }

        fn is_file_table_auto_refreshable(&self) -> bool {
            self.inner.is_file_table_auto_refreshable()
        }
    }

    #[test]
    fn run__killed_after_resolve__cancelled_before_folder_is_set() {
        let mut registry = mc_vfs::SchemeRegistry::with_builtin_handlers("");
        mc_vfs_local::LocalProtocolProvider::register(&mut registry);
        registry.register_protocol(
            "stub",
            Arc::new(FnProvider(|url: &FileUrl| Ok(StubFile::directory(url.clone()).handle()))),
        );
        let host = Arc::new(KillOnProgressHost {
            inner: Arc::new(crate::test_support::RecordingHost::new()),
            changer: Mutex::new(None),
            target: 50,
        });
        let location_manager = LocationManager::new(Arc::clone(&host) as Arc<dyn LocationHost>);
        let events = Arc::new(crate::test_support::RecordingListener::new());
        location_manager.add_location_listener(&(Arc::clone(&events) as Arc<dyn LocationListener>));
        let changer = LocationChanger::new(crate::LocationOptions {
            registry: Arc::new(registry),
            preferences: Arc::new(
                mc_prefs::Preferences::new(std::env::temp_dir().join("mc-core-browse-kill.xml"))
                    .expect("prefs"),
            ),
            translator: crate::test_support::english(),
            host: Arc::clone(&host) as Arc<dyn LocationHost>,
            dialogs: Arc::new(crate::test_support::RecordingDialogs::new()),
            auth: Arc::new(FakeAuth::new()),
            location_manager,
            global_history: crate::GlobalLocationHistory::new(),
            clock: Arc::new(FakeClock::new(0)),
        });
        *host.changer.lock().expect("lock") = Some(changer.clone());
        let url =
            FileUrl::parse("stub://host/dir", &mc_vfs::SchemeRegistry::with_builtin_handlers(""))
                .expect("url");
        changer.try_change_current_folder_url(&url, false).expect("thread");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while changer.is_folder_changing() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(
            events.take(),
            vec!["changing:stub://host/dir".to_owned(), "cancelled:stub://host/dir".to_owned()]
        );
        assert_eq!(host.inner.presented().len(), 0);
        assert_eq!(host.inner.progress_values(), vec![10, 25, 50, 0]);
        // Делегирование остальных методов хоста.
        assert!(host.is_foreground_active());
        assert!(host.is_file_table_auto_refreshable());
        assert!(host.selected_file().is_none());
        host.set_current_folder(
            &FileHandle::new(Arc::new(mc_vfs::DummyFile::new(url))),
            &[],
            None,
            false,
        );
        assert_eq!(host.inner.presented().len(), 1);
    }
}
