//! `CopyJob`: рекурсивное копирование набора файлов с коллизиями имён,
//! прогрессом, лимитом скорости и проверкой целостности.

use std::ops::Deref;
use std::sync::{Arc, Mutex, PoisonError};

use mc_vfs::{FileHandle, FileOperation, FileSet};

use crate::abstract_copy::CopyState;
use crate::collision_action::FileCollisionAction;
use crate::job::{FileJob, JobBehaviour, JobOptions};
use crate::state::FileJobState;
use crate::transfer::TransferState;

/// Режим `CopyJob` (`TransferMode`): обычное копирование или загрузка.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CopyMode {
    /// Копирование (`COPY_MODE`).
    Copy,
    /// Загрузка (`DOWNLOAD_MODE`).
    Download,
}

impl CopyMode {
    const fn error_title_key(self) -> &'static str {
        match self {
            Self::Copy => "copy_dialog.error_title",
            Self::Download => "download_dialog.error_title",
        }
    }

    const fn status_key(self) -> &'static str {
        match self {
            Self::Copy => "copy_dialog.copying_file",
            Self::Download => "download_dialog.downloading_file",
        }
    }
}

struct CopyShared {
    copy: CopyState,
    mode: CopyMode,
    current_dest_file: Mutex<Option<FileHandle>>,
}

struct CopyBehaviour {
    transfer: TransferState,
    shared: Arc<CopyShared>,
}

impl CopyBehaviour {
    fn process_file_impl(
        &self,
        job: &FileJob,
        file: &FileHandle,
        recurse_params: Option<&FileHandle>,
    ) -> bool {
        if job.state() == FileJobState::Interrupted {
            return false;
        }
        let dest_folder =
            recurse_params.cloned().unwrap_or_else(|| self.shared.copy.base_dest_folder().clone());
        let is_file_in_base_folder = job.contains_file(file);
        let dest_file_name = if is_file_in_base_folder {
            self.shared.copy.new_name().unwrap_or_else(|| file.name())
        } else {
            file.name()
        }
        .to_owned();
        let Some(dest_file) =
            self.shared.copy.create_destination_file(job, &dest_folder, &dest_file_name)
        else {
            return false;
        };
        *self.shared.current_dest_file.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(dest_file.clone());

        if file.is_symlink() && (!file.supports_symlinks() || !dest_file.supports_symlinks()) {
            return true;
        }
        let Some(dest_file) =
            self.shared.copy.check_for_collision(job, file, &dest_folder, dest_file, false)
        else {
            return false;
        };
        if file.is_symlink() {
            return self.transfer.try_copy_symlink_file(file, &dest_file);
        }
        if file.is_directory() {
            if !dest_file.exists() || !dest_file.is_directory() {
                loop {
                    if dest_file.mkdir().is_ok() {
                        break;
                    }
                    let message = job
                        .translator()
                        .get_with_params("cannot_create_folder", &[&dest_file_name]);
                    let choice =
                        job.show_error_dialog(self.shared.copy.error_dialog_title(), &message);
                    if choice != Some(crate::FileJobAction::Retry) {
                        return false;
                    }
                }
            }
            let children = loop {
                if let Ok(children) = file.children() {
                    break children;
                }
                let message =
                    job.translator().get_with_params("cannot_read_folder", &[file.name()]);
                let choice = job.show_error_dialog(self.shared.copy.error_dialog_title(), &message);
                if choice != Some(crate::FileJobAction::Retry) {
                    return false;
                }
            };
            for sub_file in children {
                if job.state() == FileJobState::Interrupted {
                    break;
                }
                job.next_file(&sub_file);
                let _ = self.process_file_impl(job, &sub_file, Some(&dest_file));
            }
            *self.shared.current_dest_file.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(dest_file.clone());
            if dest_file.is_file_operation_supported(FileOperation::ChangeDate) {
                let _ = dest_file.change_date(file.date());
            }
            return true;
        }
        self.transfer.try_copy_file(
            job,
            file,
            &dest_file,
            self.shared.copy.append(),
            self.shared.copy.error_dialog_title(),
        )
    }

    fn select_copied_file(&self, job: &FileJob) {
        let files = job.files_snapshot();
        if files.len() == 1
            && let Some(new_name) = self.shared.copy.new_name()
            && let Some(parent) = files[0].parent()
            && self.shared.copy.base_dest_folder().equals_canonical(&parent)
            && let Ok(selected) = self.shared.copy.base_dest_folder().get_child(new_name)
        {
            job.select_file_when_finished(selected);
        }
    }
}

impl JobBehaviour for CopyBehaviour {
    fn has_folder_changed_impl(&self, _job: &FileJob, folder: &FileHandle) -> bool {
        self.shared.copy.base_dest_folder().is_parent_of(folder)
    }

    fn process_file(
        &self,
        job: &FileJob,
        file: &FileHandle,
        recurse_params: Option<&FileHandle>,
    ) -> bool {
        self.process_file_impl(job, file, recurse_params)
    }

    fn job_completed(&self, job: &FileJob) {
        self.shared.copy.base_dest_folder().post_copy_hook();
        self.select_copied_file(job);
    }

    fn job_paused(&self, _job: &FileJob) {
        self.transfer.job_paused();
    }

    fn job_resumed(&self, _job: &FileJob) {
        self.transfer.job_resumed();
    }

    fn job_stopped(&self, _job: &FileJob) {
        self.transfer.job_stopped();
    }

    fn status_string(&self, job: &FileJob) -> String {
        if self.transfer.is_checking_integrity() {
            return self.transfer.status_string(job);
        }
        job.translator().get_with_params(self.shared.mode.status_key(), &[&job.current_filename()])
    }

    fn total_percent_done(&self, job: &FileJob) -> f32 {
        self.transfer.total_percent_done(job)
    }

    fn transfer_state(&self) -> Option<&TransferState> {
        Some(&self.transfer)
    }
}

/// Задание рекурсивного копирования (`CopyJob`).
#[derive(Clone)]
pub struct CopyJob {
    job: FileJob,
    shared: Arc<CopyShared>,
}

impl CopyJob {
    /// Создаёт задание копирования (`new CopyJob`).
    ///
    /// `new_name` заменяет имя единственного файла верхнего уровня (если
    /// задано), `mode` выбирает заголовки и строки статуса.
    #[must_use]
    pub fn new(
        files: FileSet,
        dest_folder: FileHandle,
        new_name: Option<&str>,
        mode: CopyMode,
        default_file_exists_action: FileCollisionAction,
        options: JobOptions,
    ) -> Self {
        let error_title = options.translator.get(mode.error_title_key());
        let shared = Arc::new(CopyShared {
            copy: CopyState::new(
                dest_folder,
                new_name.map(str::to_owned),
                default_file_exists_action,
                error_title,
            ),
            mode,
            current_dest_file: Mutex::new(None),
        });
        let behaviour =
            CopyBehaviour { transfer: TransferState::new(), shared: Arc::clone(&shared) };
        let job = FileJob::new(Arc::new(behaviour), files, options);
        Self { job, shared }
    }

    /// Хендл задания.
    #[must_use]
    pub const fn job(&self) -> &FileJob {
        &self.job
    }

    /// Потребляет обёртку и возвращает [`FileJob`].
    #[must_use]
    pub fn into_job(self) -> FileJob {
        self.job
    }

    /// Последний файл назначения (`currentDestFile`).
    #[must_use]
    pub fn current_dest_file(&self) -> Option<FileHandle> {
        self.shared.current_dest_file.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Действие по умолчанию при коллизии
    /// (`defaultFileExistsAction`).
    #[must_use]
    pub fn default_file_exists_action(&self) -> FileCollisionAction {
        self.shared.copy.default_file_exists_action()
    }

    /// Режим копирования (`mode`).
    #[must_use]
    pub fn mode(&self) -> CopyMode {
        self.shared.mode
    }
}

impl Deref for CopyJob {
    type Target = FileJob;

    fn deref(&self) -> &Self::Target {
        &self.job
    }
}

impl AsRef<FileJob> for CopyJob {
    fn as_ref(&self) -> &FileJob {
        &self.job
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    use mc_testkit::TempDir;
    use mc_vfs::{DummyFile, FileHandle, FileSet, FileUrl, SchemeRegistry};

    use super::*;
    use crate::FileCollision;
    use crate::action::FileJobAction;
    use crate::collision_dialog::{CollisionChoice, CollisionDialogHandler};
    use crate::job::JobOptions;
    use crate::test_support::{
        FakeCollisionHandler, answers_handler, english, local_handle, wait_terminal,
    };

    fn set(files: &[&FileHandle], base: &FileHandle) -> FileSet {
        let mut set = FileSet::new(Some(base.clone()));
        for file in files {
            set.push((*file).clone());
        }
        set
    }

    fn collision_handler(handler: &Arc<FakeCollisionHandler>) -> Arc<dyn CollisionDialogHandler> {
        Arc::clone(handler) as Arc<dyn CollisionDialogHandler>
    }

    #[test]
    fn copy_job__recursive_directory__copies_tree_and_reports_status() {
        let dir = TempDir::new("copy-tree").expect("tempdir");
        let src_path = dir.path().join("src");
        let dest_path = dir.path().join("dest");
        fs::create_dir_all(src_path.join("sub/empty")).expect("mkdirs");
        fs::write(src_path.join("a.txt"), b"abcde").expect("write");
        fs::write(src_path.join("sub/b.txt"), b"hi").expect("write");
        fs::create_dir(&dest_path).expect("mkdir dest");
        let base = local_handle(dir.path());
        let source = local_handle(&src_path);
        let dest = local_handle(&dest_path);

        let job = CopyJob::new(
            set(&[&source], &base),
            dest,
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()),
        );
        assert_eq!(job.mode(), CopyMode::Copy);
        assert_eq!(job.default_file_exists_action(), FileCollisionAction::Ask);
        assert_eq!(job.status_string(), "Copying ");
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(fs::read(dest_path.join("src/a.txt")).expect("read"), b"abcde");
        assert_eq!(fs::read(dest_path.join("src/sub/b.txt")).expect("read"), b"hi");
        assert!(dest_path.join("src/sub/empty").is_dir());
        assert_eq!(job.total_byte_count(), 7);
        assert_eq!(
            job.current_dest_file().map(|file| file.name().to_owned()),
            Some("src".to_owned())
        );
        assert!(job.has_folder_changed(&local_handle(&dest_path.join("src/a.txt"))));
        assert!(!job.has_folder_changed(&base));
        assert_eq!(job.as_ref().state(), FileJobState::Finished);
        assert_eq!(job.job().state(), FileJobState::Finished);
        assert_eq!(job.into_job().state(), FileJobState::Finished);
    }

    #[test]
    fn copy_job__single_file_new_name__copies_and_selects_file() {
        let dir = TempDir::new("copy-rename").expect("tempdir");
        let src_path = dir.path().join("a.txt");
        fs::write(&src_path, b"data").expect("write");
        let base = local_handle(dir.path());
        let source = local_handle(&src_path);
        let job = CopyJob::new(
            set(&[&source], &base),
            base.clone(),
            Some("renamed.txt"),
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(fs::read(dir.path().join("renamed.txt")).expect("read"), b"data");
        assert_eq!(
            job.file_to_select().map(|file| file.name().to_owned()),
            Some("renamed.txt".to_owned())
        );
    }

    #[test]
    fn copy_job__download_mode__uses_download_status_and_error_title() {
        let dir = TempDir::new("copy-download").expect("tempdir");
        fs::create_dir(dir.path().join("dest")).expect("mkdir");
        let missing = local_handle(&dir.path().join("missing.txt"));
        let base = local_handle(dir.path());
        let dest = local_handle(&dir.path().join("dest"));
        let (handler, calls) = answers_handler(vec![Some(FileJobAction::Skip)]);
        let job = CopyJob::new(
            set(&[&missing], &base),
            dest,
            None,
            CopyMode::Download,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_error_handler(handler),
        );
        assert_eq!(job.mode(), CopyMode::Download);
        assert_eq!(job.status_string(), "Downloading ");
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        let calls = calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "Download error");
        assert_eq!(calls[0].1, "Cannot read file missing.txt");
        assert_eq!(
            calls[0].2,
            [
                FileJobAction::Skip,
                FileJobAction::SkipAll,
                FileJobAction::Retry,
                FileJobAction::Cancel,
            ]
        );
    }

    fn collision_case(
        name: &str,
        source_content: &[u8],
        dest_content: &[u8],
        choice: CollisionChoice,
    ) -> (TempDir, FileHandle, FileHandle, Arc<FakeCollisionHandler>, CopyJob) {
        let dir = TempDir::new(name).expect("tempdir");
        let src_path = dir.path().join("a.txt");
        let dest_path = dir.path().join("dest");
        fs::create_dir(&dest_path).expect("mkdir");
        fs::write(&src_path, source_content).expect("write");
        fs::write(dest_path.join("a.txt"), dest_content).expect("write");
        let base = local_handle(dir.path());
        let source = local_handle(&src_path);
        let dest = local_handle(&dest_path);
        let fake = Arc::new(FakeCollisionHandler::new());
        fake.push_choice(choice);
        let job = CopyJob::new(
            set(&[&source], &base),
            dest.clone(),
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake)),
        );
        (dir, source, dest, fake, job)
    }

    #[test]
    fn copy_job__collision_overwrite_skip_cancel_disposed__match_java() {
        let (dir, _source, dest, fake, job) = collision_case(
            "copy-collision-overwrite",
            b"new",
            b"old",
            CollisionChoice::action(FileCollisionAction::Overwrite),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"new");
        assert_eq!(fake.dialog_count(), 1);
        let dialog = fake.dialogs.lock().unwrap_or_else(PoisonError::into_inner)[0].clone();
        assert_eq!(dialog.collision(), FileCollision::DestinationFileAlreadyExists);
        assert_eq!(dialog.source().map(|file| file.name()), Some("a.txt"));
        assert_eq!(dialog.dest().name(), "a.txt");
        assert!(dialog.action_choices().contains(&FileCollisionAction::Overwrite));
        assert_eq!(job.current_dest_file().map(|f| f.name().to_owned()), Some("a.txt".to_owned()));
        assert_eq!(dest.name(), "dest");

        let (dir, _source, _dest, _fake, job) = collision_case(
            "copy-collision-skip",
            b"new",
            b"old",
            CollisionChoice::action(FileCollisionAction::Skip),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"old");

        let (dir, _source, _dest, _fake, job) = collision_case(
            "copy-collision-cancel",
            b"new",
            b"old",
            CollisionChoice::action(FileCollisionAction::Cancel),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Interrupted);
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"old");

        let (dir, _source, _dest, _fake, job) =
            collision_case("copy-collision-disposed", b"new", b"old", CollisionChoice::disposed());
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Interrupted);
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"old");
    }

    #[test]
    fn copy_job__collision_conditional_actions__compare_dates_and_sizes() {
        // OverwriteIfOlder: источник новее — перезапись.
        let dir = TempDir::new("copy-collision-older").expect("tempdir");
        fs::create_dir(dir.path().join("dest")).expect("mkdir");
        fs::write(dir.path().join("a.txt"), b"new").expect("write");
        fs::write(dir.path().join("dest/a.txt"), b"old").expect("write");
        let base = local_handle(dir.path());
        let source = local_handle(&dir.path().join("a.txt"));
        let dest_folder = local_handle(&dir.path().join("dest"));
        source.change_date(2_000_000_000_000).expect("src date");
        local_handle(&dir.path().join("dest/a.txt"))
            .change_date(1_000_000_000_000)
            .expect("dest date");
        let fake = Arc::new(FakeCollisionHandler::new());
        fake.push_choice(CollisionChoice::action(FileCollisionAction::OverwriteIfOlder));
        let job = CopyJob::new(
            set(&[&source], &base),
            dest_folder.clone(),
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake)),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"new");

        // OverwriteIfOlder: источник старше — пропуск.
        fake.push_choice(CollisionChoice::action(FileCollisionAction::OverwriteIfOlder));
        fs::write(dir.path().join("dest/a.txt"), b"old").expect("write old");
        local_handle(&dir.path().join("dest/a.txt"))
            .change_date(2_000_000_000_000)
            .expect("dest date");
        source.change_date(1_000_000_000_000).expect("src date");
        let job = CopyJob::new(
            set(&[&source], &base),
            dest_folder.clone(),
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake)),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"old");

        // OverwriteIfSizeDiffers: размеры совпадают — пропуск.
        let fake = Arc::new(FakeCollisionHandler::new());
        fake.push_choice(CollisionChoice::action(FileCollisionAction::OverwriteIfSizeDiffers));
        let job = CopyJob::new(
            set(&[&source], &base),
            dest_folder.clone(),
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake)),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"old");

        // OverwriteIfSizeDiffers: размеры различаются — перезапись.
        fake.push_choice(CollisionChoice::action(FileCollisionAction::OverwriteIfSizeDiffers));
        fs::write(dir.path().join("a.txt"), b"longer").expect("write longer");
        let job = CopyJob::new(
            set(&[&source], &base),
            dest_folder,
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake)),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"longer");
    }

    #[test]
    fn copy_job__collision_resume__appends_and_counts_skipped() {
        let (dir, _source, _dest, _fake, job) = collision_case(
            "copy-collision-resume",
            b"abcdef",
            b"abc",
            CollisionChoice::action(FileCollisionAction::Resume),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"abcdef");
        assert_eq!(job.total_skipped_byte_count(), 3);
        assert_eq!(job.total_byte_count(), 6);
    }

    #[test]
    fn copy_job__collision_rename_and_apply_to_all__match_java() {
        // Rename: новый файл создаётся под новым именем.
        let dir = TempDir::new("copy-collision-rename").expect("tempdir");
        fs::create_dir(dir.path().join("dest")).expect("mkdir");
        fs::write(dir.path().join("a.txt"), b"new").expect("write");
        fs::write(dir.path().join("dest/a.txt"), b"old").expect("write old");
        let base = local_handle(dir.path());
        let source = local_handle(&dir.path().join("a.txt"));
        let dest = local_handle(&dir.path().join("dest"));
        let fake = Arc::new(FakeCollisionHandler::new());
        fake.push_choice(CollisionChoice::action(FileCollisionAction::Rename));
        fake.push_rename(Some("renamed.txt"));
        let job = CopyJob::new(
            set(&[&source], &base),
            dest.clone(),
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake)),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"old");
        assert_eq!(fs::read(dir.path().join("dest/renamed.txt")).expect("read"), b"new");
        assert_eq!(
            fake.rename_requests.lock().unwrap_or_else(PoisonError::into_inner).clone(),
            vec!["a.txt".to_owned()]
        );
        // currentDestFile остаётся исходным файлом назначения, как в Java.
        assert_eq!(job.current_dest_file().map(|f| f.name().to_owned()), Some("a.txt".to_owned()));

        // Rename отменён (None) -> диалог коллизии показывается снова; затем Skip.
        fs::remove_file(dir.path().join("dest/renamed.txt")).expect("remove renamed");
        let fake = Arc::new(FakeCollisionHandler::new());
        fake.push_choice(CollisionChoice::action(FileCollisionAction::Rename));
        fake.push_rename(None);
        fake.push_choice(CollisionChoice::action(FileCollisionAction::Skip));
        let job = CopyJob::new(
            set(&[&source], &base),
            dest,
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake)),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(fake.dialog_count(), 2);
        assert!(!dir.path().join("dest/renamed.txt").exists());

        // Apply to all: два файла, диалог один раз.
        let dir2 = TempDir::new("copy-collision-all").expect("tempdir");
        fs::create_dir(dir2.path().join("dest")).expect("mkdir");
        fs::write(dir2.path().join("a.txt"), b"newA").expect("write");
        fs::write(dir2.path().join("b.txt"), b"newB").expect("write");
        fs::write(dir2.path().join("dest/a.txt"), b"oldA").expect("write");
        fs::write(dir2.path().join("dest/b.txt"), b"oldB").expect("write");
        let base2 = local_handle(dir2.path());
        let a = local_handle(&dir2.path().join("a.txt"));
        let b = local_handle(&dir2.path().join("b.txt"));
        let dest2 = local_handle(&dir2.path().join("dest"));
        let fake = Arc::new(FakeCollisionHandler::new());
        fake.push_choice(CollisionChoice::with_apply_to_all(FileCollisionAction::Overwrite));
        let job = CopyJob::new(
            set(&[&a, &b], &base2),
            dest2,
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake)),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(fake.dialog_count(), 1);
        assert_eq!(job.default_file_exists_action(), FileCollisionAction::Overwrite);
        assert_eq!(fs::read(dir2.path().join("dest/a.txt")).expect("read"), b"newA");
        assert_eq!(fs::read(dir2.path().join("dest/b.txt")).expect("read"), b"newB");

        // Действие по умолчанию без обработчика диалогов.
        let job = CopyJob::new(
            set(&[&a], &base2),
            local_handle(&dir2.path().join("dest")),
            None,
            CopyMode::Copy,
            FileCollisionAction::Overwrite,
            JobOptions::new(english()),
        );
        fs::write(dir2.path().join("dest/a.txt"), b"oldA").expect("write");
        job.start();
        wait_terminal(&job);
        assert_eq!(fs::read(dir2.path().join("dest/a.txt")).expect("read"), b"newA");
    }

    #[cfg(unix)]
    #[test]
    fn copy_job__symlink__copies_local_skips_nonlocal_and_reports_failure() {
        let dir = TempDir::new("copy-symlink").expect("tempdir");
        fs::write(dir.path().join("target.txt"), b"hello").expect("write");
        fs::create_dir(dir.path().join("dest")).expect("mkdir");
        std::os::unix::fs::symlink("target.txt", dir.path().join("link.txt")).expect("symlink");
        let base = local_handle(dir.path());
        let link = local_handle(&dir.path().join("link.txt"));
        let dest = local_handle(&dir.path().join("dest"));
        let job = CopyJob::new(
            set(&[&link], &base),
            dest.clone(),
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        let copied = dest.get_direct_child("link.txt").expect("child");
        assert!(copied.is_symlink());
        assert_eq!(copied.read_link().expect("target"), Path::new("target.txt"));

        // Не-локальный приёмник: ссылка пропускается (return true).
        let registry = SchemeRegistry::with_builtin_handlers("");
        let dummy_url = FileUrl::parse("http://host/dest", &registry).expect("url");
        let dummy_dest = FileHandle::new(Arc::new(DummyFile::new(dummy_url)));
        let job = CopyJob::new(
            set(&[&link], &base),
            dummy_dest,
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);

        // Создание ссылки поверх существующего файла не удаётся -> false.
        fs::write(dir.path().join("dest/link.txt"), b"regular").expect("write");
        let fake = Arc::new(FakeCollisionHandler::new());
        fake.push_choice(CollisionChoice::action(FileCollisionAction::Overwrite));
        let job = CopyJob::new(
            set(&[&link], &base),
            dest,
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake)),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(fs::read(dir.path().join("dest/link.txt")).expect("read"), b"regular");
    }

    #[test]
    fn copy_job__errors__mkdir_read_folder_and_create_destination_retries() {
        // Ошибка mkdir (приёмник — существующий файл, Overwrite его не удаляет).
        let dir = TempDir::new("copy-mkdir-error").expect("tempdir");
        fs::create_dir(dir.path().join("src")).expect("mkdir");
        fs::write(dir.path().join("src/child.txt"), b"x").expect("write");
        fs::create_dir(dir.path().join("dest")).expect("mkdir");
        fs::write(dir.path().join("dest/src"), b"file").expect("write");
        let base = local_handle(dir.path());
        let source = local_handle(&dir.path().join("src"));
        let dest = local_handle(&dir.path().join("dest"));
        let fake = Arc::new(FakeCollisionHandler::new());
        fake.push_choice(CollisionChoice::action(FileCollisionAction::Overwrite));
        let (handler, calls) =
            answers_handler(vec![Some(FileJobAction::Retry), Some(FileJobAction::Skip)]);
        let job = CopyJob::new(
            set(&[&source], &base),
            dest,
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english())
                .with_collision_handler(collision_handler(&fake))
                .with_error_handler(handler),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        let calls = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "Copy error");
        assert_eq!(calls[0].1, "Unable to create directory src");
        assert!(!dir.path().join("dest/src/child.txt").exists());

        // Ошибка создания файла назначения (имя с разделителем) — Retry, затем Skip.
        let dir = TempDir::new("copy-create-error").expect("tempdir");
        fs::write(dir.path().join("a.txt"), b"x").expect("write");
        let base = local_handle(dir.path());
        let source = local_handle(&dir.path().join("a.txt"));
        let (handler, calls) =
            answers_handler(vec![Some(FileJobAction::Retry), Some(FileJobAction::Skip)]);
        let job = CopyJob::new(
            set(&[&source], &base),
            base.clone(),
            Some("bad/name"),
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_error_handler(handler),
        );
        job.start();
        wait_terminal(&job);
        let calls = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].1, "Cannot write file bad/name");
        assert_eq!(job.state(), FileJobState::Finished);

        // Ошибка листинга каталога (нет прав на чтение).
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let dir = TempDir::new("copy-read-error").expect("tempdir");
            fs::create_dir(dir.path().join("src")).expect("mkdir");
            fs::create_dir(dir.path().join("dest")).expect("mkdir");
            let src_path = dir.path().join("src");
            let base = local_handle(dir.path());
            let source = local_handle(&src_path);
            let dest = local_handle(&dir.path().join("dest"));
            let (handler, calls) = answers_handler(vec![Some(FileJobAction::Skip)]);
            let job = CopyJob::new(
                set(&[&source], &base),
                dest,
                None,
                CopyMode::Copy,
                FileCollisionAction::Ask,
                JobOptions::new(english()).with_error_handler(handler),
            );
            fs::set_permissions(&src_path, fs::Permissions::from_mode(0o000)).expect("chmod");
            job.start();
            wait_terminal(&job);
            fs::set_permissions(&src_path, fs::Permissions::from_mode(0o755)).expect("chmod");
            let calls = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].1, "Unable to read contents of folder src");
            assert_eq!(job.state(), FileJobState::Finished);
        }
    }

    #[test]
    fn copy_job__integrity_and_throughput_limit__copy_succeeds_and_progress_reports_bytes() {
        let dir = TempDir::new("copy-limit").expect("tempdir");
        fs::write(dir.path().join("a.txt"), b"0123456789").expect("write");
        fs::create_dir(dir.path().join("dest")).expect("mkdir");
        let base = local_handle(dir.path());
        let source = local_handle(&dir.path().join("a.txt"));
        let dest = local_handle(&dir.path().join("dest"));
        let job = CopyJob::new(
            set(&[&source], &base),
            dest,
            None,
            CopyMode::Copy,
            FileCollisionAction::Ask,
            JobOptions::new(english()),
        );
        job.set_throughput_limit(1_000_000);
        job.set_integrity_check_enabled(true);
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"0123456789");
        assert_eq!(job.throughput_limit(), 1_000_000);
        assert!(job.is_checking_integrity());
        assert_eq!(job.total_byte_count(), 10);
        assert_eq!(job.current_file_size(), 10);
        assert_eq!(job.file_percent_done(), 1.0);
        assert_eq!(job.status_string(), "Verifying 'a.txt'");
        for _ in 0..4 {
            job.refresh_progress(true);
        }
        let progress = job.job_progress();
        assert!(progress.is_transfer_file_job());
        assert_eq!(progress.bytes_total(), 10);
        assert!(progress.job_status_string().is_some());
        job.set_paused(true);
        job.set_paused(false);
    }
}
