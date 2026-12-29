//! `MoveJob`: рекурсивное перемещение набора файлов (переименование, копия с
//! удалением источника, коллизии имён, режим переименования).

use std::ops::Deref;
use std::sync::Arc;

use mc_vfs::{FileHandle, FileOperation, FileSet};

use crate::abstract_copy::CopyState;
use crate::action::FileJobAction;
use crate::collision_action::FileCollisionAction;
use crate::job::{FileJob, JobBehaviour, JobOptions};
use crate::state::FileJobState;
use crate::transfer::TransferState;

struct MoveBehaviour {
    transfer: TransferState,
    copy: Arc<CopyState>,
    rename_mode: bool,
}

impl MoveBehaviour {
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
            recurse_params.cloned().unwrap_or_else(|| self.copy.base_dest_folder().clone());
        let is_file_in_base_folder = job.contains_file(file);
        let dest_file_name = if is_file_in_base_folder {
            self.copy.new_name().unwrap_or_else(|| file.name())
        } else {
            file.name()
        }
        .to_owned();
        let Some(dest_file) = self.copy.create_destination_file(job, &dest_folder, &dest_file_name)
        else {
            return false;
        };
        let Some(dest_file) =
            self.copy.check_for_collision(job, file, &dest_folder, dest_file, self.rename_mode)
        else {
            return false;
        };

        if !self.copy.append()
            && file.url().scheme_equals(dest_file.url())
            && file.is_file_operation_supported(FileOperation::Rename)
            && file.rename_to(&dest_file).is_ok()
        {
            return true;
        }

        if file.is_directory() {
            if !(dest_file.exists() && dest_file.is_directory()) {
                loop {
                    if dest_file.mkdir().is_ok() {
                        break;
                    }
                    let message = job
                        .translator()
                        .get_with_params("cannot_create_folder", &[&dest_file.absolute_path()]);
                    let choice = job.show_error_dialog(self.copy.error_dialog_title(), &message);
                    if choice != Some(FileJobAction::Retry) {
                        return false;
                    }
                }
            }
            let original_date = file.date();
            loop {
                if let Ok(children) = file.children() {
                    let mut is_folder_empty = true;
                    for child in children {
                        if job.state() == FileJobState::Interrupted {
                            return false;
                        }
                        job.next_file(&child);
                        if !self.process_file_impl(job, &child, Some(&dest_file)) {
                            is_folder_empty = false;
                        }
                    }
                    if dest_file.is_file_operation_supported(FileOperation::ChangeDate) {
                        let _ = dest_file.change_date(original_date);
                    }
                    if !is_folder_empty {
                        return false;
                    }
                    break;
                }
                let message =
                    job.translator().get_with_params("cannot_read_folder", &[file.name()]);
                let choice = job.show_error_dialog(self.copy.error_dialog_title(), &message);
                if choice != Some(FileJobAction::Retry) {
                    return false;
                }
            }
            if job.state() == FileJobState::Interrupted {
                return false;
            }
            loop {
                if file.delete().is_ok() {
                    return true;
                }
                let message = job
                    .translator()
                    .get_with_params("cannot_delete_folder", &[&file.absolute_path()]);
                let choice = job.show_error_dialog(self.copy.error_dialog_title(), &message);
                if choice != Some(FileJobAction::Retry) {
                    return false;
                }
            }
        }

        if self.transfer.try_copy_file(
            job,
            file,
            &dest_file,
            self.copy.append(),
            self.copy.error_dialog_title(),
        ) && job.state() != FileJobState::Interrupted
        {
            loop {
                if file.delete().is_ok() {
                    return true;
                }
                let message = job
                    .translator()
                    .get_with_params("cannot_delete_file", &[&file.absolute_path()]);
                let choice = job.show_error_dialog(self.copy.error_dialog_title(), &message);
                if choice != Some(FileJobAction::Retry) {
                    return false;
                }
            }
        }
        false
    }

    fn select_moved_file(&self, job: &FileJob) {
        let files = job.files_snapshot();
        if files.len() == 1
            && let Some(new_name) = self.copy.new_name()
            && let Some(parent) = files[0].parent()
            && self.copy.base_dest_folder().equals_canonical(&parent)
            && let Ok(selected) = self.copy.base_dest_folder().get_child(new_name)
        {
            job.select_file_when_finished(selected);
        }
    }
}

impl JobBehaviour for MoveBehaviour {
    fn has_folder_changed_impl(&self, job: &FileJob, folder: &FileHandle) -> bool {
        (job.base_source_folder().is_some_and(|base| base.is_parent_of(folder)))
            || self.copy.base_dest_folder().is_parent_of(folder)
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
        self.select_moved_file(job);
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
        job.translator().get_with_params("move_dialog.moving_file", &[&job.current_filename()])
    }

    fn total_percent_done(&self, job: &FileJob) -> f32 {
        self.transfer.total_percent_done(job)
    }

    fn transfer_state(&self) -> Option<&TransferState> {
        Some(&self.transfer)
    }
}

/// Задание рекурсивного перемещения (`MoveJob`).
#[derive(Clone)]
pub struct MoveJob {
    job: FileJob,
    copy: Arc<CopyState>,
    rename_mode: bool,
}

impl MoveJob {
    /// Создаёт задание перемещения (`new MoveJob`).
    ///
    /// `rename_mode` разрешает конфликт «тот же файл с другим регистром» и
    /// помнит, что это переименование.
    #[must_use]
    pub fn new(
        files: FileSet,
        dest_folder: FileHandle,
        new_name: Option<&str>,
        rename_mode: bool,
        default_file_exists_action: FileCollisionAction,
        options: JobOptions,
    ) -> Self {
        let error_title = options.translator.get("move_dialog.error_title");
        let copy = Arc::new(CopyState::new(
            dest_folder,
            new_name.map(str::to_owned),
            default_file_exists_action,
            error_title,
        ));
        let behaviour =
            MoveBehaviour { transfer: TransferState::new(), copy: Arc::clone(&copy), rename_mode };
        let job = FileJob::new(Arc::new(behaviour), files, options);
        Self { job, copy, rename_mode }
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

    /// Режим переименования (`renameMode`).
    #[must_use]
    pub const fn rename_mode(&self) -> bool {
        self.rename_mode
    }

    /// Действие по умолчанию при коллизии
    /// (`defaultFileExistsAction`).
    #[must_use]
    pub fn default_file_exists_action(&self) -> FileCollisionAction {
        self.copy.default_file_exists_action()
    }
}

impl Deref for MoveJob {
    type Target = FileJob;

    fn deref(&self) -> &Self::Target {
        &self.job
    }
}

impl AsRef<FileJob> for MoveJob {
    fn as_ref(&self) -> &FileJob {
        &self.job
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use mc_testkit::TempDir;
    use mc_vfs::{FileHandle, FileSet};

    use super::*;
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
    fn move_job__rename_file__renames_selects_and_reports_status() {
        let dir = TempDir::new("move-rename-file").expect("tempdir");
        fs::write(dir.path().join("a.txt"), b"data").expect("write");
        let base = local_handle(dir.path());
        let source = local_handle(&dir.path().join("a.txt"));
        let job = MoveJob::new(
            set(&[&source], &base),
            base.clone(),
            Some("b.txt"),
            true,
            FileCollisionAction::Ask,
            JobOptions::new(english()),
        );
        assert!(job.rename_mode());
        assert_eq!(job.status_string(), "Moving ");
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(job.total_percent_done(), 1.0);
        assert!(!dir.path().join("a.txt").exists());
        assert_eq!(fs::read(dir.path().join("b.txt")).expect("read"), b"data");
        assert_eq!(
            job.file_to_select().map(|file| file.name().to_owned()),
            Some("b.txt".to_owned())
        );
        assert!(job.has_folder_changed(&local_handle(&dir.path().join("b.txt"))));
        assert!(!job.has_folder_changed(&local_handle(std::path::Path::new("/mc-move-outside"))));
        assert_eq!(job.as_ref().state(), FileJobState::Finished);
        assert_eq!(job.job().state(), FileJobState::Finished);
        assert_eq!(job.into_job().state(), FileJobState::Finished);
    }

    #[test]
    fn move_job__rename_directory_and_case_only__renames_in_place() {
        let dir = TempDir::new("move-rename-dir").expect("tempdir");
        fs::create_dir(dir.path().join("src")).expect("mkdir");
        fs::write(dir.path().join("src/a.txt"), b"x").expect("write");
        let base = local_handle(dir.path());
        let source_dir = local_handle(&dir.path().join("src"));
        let job = MoveJob::new(
            set(&[&source_dir], &base),
            base.clone(),
            Some("dst"),
            false,
            FileCollisionAction::Ask,
            JobOptions::new(english()),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert!(!dir.path().join("src").exists());
        assert_eq!(fs::read(dir.path().join("dst/a.txt")).expect("read"), b"x");

        // Смена регистра в rename_mode: коллизия SAME_SOURCE допускает вариант.
        fs::write(dir.path().join("File.txt"), b"case").expect("write");
        let base = local_handle(dir.path());
        let source = local_handle(&dir.path().join("File.txt"));
        let job = MoveJob::new(
            set(&[&source], &base),
            base.clone(),
            Some("file.txt"),
            true,
            FileCollisionAction::Ask,
            JobOptions::new(english()),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        let names: Vec<String> = fs::read_dir(dir.path())
            .expect("read dir")
            .map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().any(|name| name == "file.txt"), "{names:?}");
        assert_eq!(fs::read(dir.path().join("file.txt")).expect("read"), b"case");
    }

    #[test]
    fn move_job__collision_resume__appends_copies_deletes_and_checks_integrity() {
        let dir = TempDir::new("move-resume").expect("tempdir");
        fs::create_dir(dir.path().join("dest")).expect("mkdir");
        fs::write(dir.path().join("a.txt"), b"abcdef").expect("write");
        fs::write(dir.path().join("dest/a.txt"), b"abc").expect("write old");
        let base = local_handle(dir.path());
        let source = local_handle(&dir.path().join("a.txt"));
        let dest = local_handle(&dir.path().join("dest"));
        let fake = Arc::new(FakeCollisionHandler::new());
        fake.push_choice(CollisionChoice::action(FileCollisionAction::Resume));
        let job = MoveJob::new(
            set(&[&source], &base),
            dest,
            None,
            false,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake)),
        );
        job.set_integrity_check_enabled(true);
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"abcdef");
        assert!(!dir.path().join("a.txt").exists());
        assert_eq!(job.total_skipped_byte_count(), 3);
        assert!(job.is_checking_integrity());
        assert_eq!(job.status_string(), "Verifying 'a.txt'");
    }

    #[test]
    fn move_job__directory_manual_path__copies_then_deletes_source() {
        let dir = TempDir::new("move-dir-manual").expect("tempdir");
        fs::create_dir(dir.path().join("src")).expect("mkdir");
        fs::write(dir.path().join("src/child.txt"), b"child").expect("write");
        fs::create_dir_all(dir.path().join("dest/src")).expect("mkdir dest");
        // Непустой приёмник заставляет renameTo упасть и идти ручным путём.
        fs::write(dir.path().join("dest/src/other.txt"), b"other").expect("write other");
        let base = local_handle(dir.path());
        let source = local_handle(&dir.path().join("src"));
        let dest = local_handle(&dir.path().join("dest"));
        let job = MoveJob::new(
            set(&[&source], &base),
            dest,
            None,
            false,
            FileCollisionAction::Ask,
            JobOptions::new(english()),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert!(!dir.path().join("src").exists());
        assert_eq!(fs::read(dir.path().join("dest/src/child.txt")).expect("read"), b"child");
        assert_eq!(fs::read(dir.path().join("dest/src/other.txt")).expect("read"), b"other");
    }

    #[test]
    fn move_job__directory_partial_failure__keeps_source_folder() {
        let dir = TempDir::new("move-dir-partial").expect("tempdir");
        fs::create_dir(dir.path().join("src")).expect("mkdir");
        fs::write(dir.path().join("src/child.txt"), b"new").expect("write");
        fs::create_dir_all(dir.path().join("dest/src")).expect("mkdir dest");
        fs::write(dir.path().join("dest/src/child.txt"), b"old").expect("write old");
        fs::write(dir.path().join("dest/src/other.txt"), b"other").expect("write other");
        let base = local_handle(dir.path());
        let source = local_handle(&dir.path().join("src"));
        let dest = local_handle(&dir.path().join("dest"));
        let fake = Arc::new(FakeCollisionHandler::new());
        fake.push_choice(CollisionChoice::action(FileCollisionAction::Skip));
        let job = MoveJob::new(
            set(&[&source], &base),
            dest,
            None,
            false,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake)),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(job.job().state(), FileJobState::Finished);
        // Ребёнок пропущен -> папка непустая, исходный каталог не удалён.
        assert!(dir.path().join("src/child.txt").exists());
        assert_eq!(fs::read(dir.path().join("dest/src/child.txt")).expect("read"), b"old");
    }

    #[test]
    fn move_job__default_actions_skip_and_overwrite__match_java() {
        let dir = TempDir::new("move-default-action").expect("tempdir");
        fs::create_dir(dir.path().join("dest")).expect("mkdir");
        fs::write(dir.path().join("a.txt"), b"new").expect("write");
        fs::write(dir.path().join("dest/a.txt"), b"old").expect("write old");
        let base = local_handle(dir.path());
        let source = local_handle(&dir.path().join("a.txt"));
        let dest = local_handle(&dir.path().join("dest"));

        let job = MoveJob::new(
            set(&[&source], &base),
            dest.clone(),
            None,
            false,
            FileCollisionAction::Skip,
            JobOptions::new(english()),
        );
        assert_eq!(job.default_file_exists_action(), FileCollisionAction::Skip);
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(fs::read(dir.path().join("a.txt")).expect("read"), b"new");
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"old");

        let job = MoveJob::new(
            set(&[&source], &base),
            dest,
            None,
            false,
            FileCollisionAction::Overwrite,
            JobOptions::new(english()),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert!(!dir.path().join("a.txt").exists());
        assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"new");
    }

    #[test]
    fn move_job__errors__missing_source_mkdir_read_and_delete_failures() {
        // Ошибка источника: Retry, затем Skip.
        let dir = TempDir::new("move-errors").expect("tempdir");
        fs::create_dir(dir.path().join("dest")).expect("mkdir");
        let base = local_handle(dir.path());
        let missing = local_handle(&dir.path().join("missing.txt"));
        let dest = local_handle(&dir.path().join("dest"));
        let (handler, calls) =
            answers_handler(vec![Some(FileJobAction::Retry), Some(FileJobAction::Skip)]);
        let job = MoveJob::new(
            set(&[&missing], &base),
            dest,
            None,
            false,
            FileCollisionAction::Ask,
            JobOptions::new(english()).with_error_handler(handler),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        let recorded = calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        assert_eq!(recorded.len(), 2);
        assert_eq!(recorded[0].0, "Move error");
        assert_eq!(recorded[0].1, "Cannot read file missing.txt");

        // Ошибка mkdir: приёмник — существующий файл, Overwrite его не удаляет.
        let dir = TempDir::new("move-mkdir-error").expect("tempdir");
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
        let job = MoveJob::new(
            set(&[&source], &base),
            dest,
            None,
            false,
            FileCollisionAction::Ask,
            JobOptions::new(english())
                .with_collision_handler(collision_handler(&fake))
                .with_error_handler(handler),
        );
        job.start();
        wait_terminal(&job);
        let recorded = calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        assert_eq!(recorded.len(), 2);
        assert!(recorded[0].1.starts_with("Unable to create directory "));
        assert!(dir.path().join("src/child.txt").exists());

        // Ошибка чтения каталога: renameTo не проходит из-за непустого приёмника.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let dir = TempDir::new("move-read-error").expect("tempdir");
            fs::create_dir(dir.path().join("src")).expect("mkdir");
            fs::create_dir_all(dir.path().join("dest/src")).expect("mkdir dest");
            fs::write(dir.path().join("dest/src/other.txt"), b"other").expect("write");
            let base = local_handle(dir.path());
            let src_path = dir.path().join("src");
            let source = local_handle(&src_path);
            let dest = local_handle(&dir.path().join("dest"));
            let (handler, calls) = answers_handler(vec![Some(FileJobAction::Skip)]);
            let job = MoveJob::new(
                set(&[&source], &base),
                dest,
                None,
                false,
                FileCollisionAction::Ask,
                JobOptions::new(english()).with_error_handler(handler),
            );
            fs::set_permissions(&src_path, fs::Permissions::from_mode(0o000)).expect("chmod");
            job.start();
            wait_terminal(&job);
            fs::set_permissions(&src_path, fs::Permissions::from_mode(0o755)).expect("chmod");
            let recorded = calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
            assert_eq!(recorded.len(), 1);
            assert_eq!(recorded[0].1, "Unable to read contents of folder src");
            assert!(src_path.exists());
        }

        // Ошибка удаления каталога-источника (родитель только для чтения).
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let dir = TempDir::new("move-delete-dir-error").expect("tempdir");
            fs::create_dir(dir.path().join("src")).expect("mkdir");
            fs::write(dir.path().join("src/child.txt"), b"x").expect("write");
            fs::create_dir_all(dir.path().join("dest/src")).expect("mkdir dest");
            fs::write(dir.path().join("dest/src/other.txt"), b"other").expect("write");
            let base = local_handle(dir.path());
            let source = local_handle(&dir.path().join("src"));
            let dest = local_handle(&dir.path().join("dest"));
            let (handler, calls) = answers_handler(vec![Some(FileJobAction::Skip)]);
            let job = MoveJob::new(
                set(&[&source], &base),
                dest,
                None,
                false,
                FileCollisionAction::Ask,
                JobOptions::new(english()).with_error_handler(handler),
            );
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).expect("chmod");
            job.start();
            wait_terminal(&job);
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).expect("chmod");
            let recorded = calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
            assert_eq!(recorded.len(), 1);
            assert!(recorded[0].1.starts_with("Unable to delete folder "));
            assert!(dir.path().join("src").exists());
            assert_eq!(fs::read(dir.path().join("dest/src/child.txt")).expect("read"), b"x");
        }

        // Ошибка удаления файла-источника (родитель только для чтения), Retry и Skip.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let dir = TempDir::new("move-delete-file-error").expect("tempdir");
            fs::create_dir(dir.path().join("dest")).expect("mkdir");
            fs::write(dir.path().join("a.txt"), b"abcdef").expect("write");
            fs::write(dir.path().join("dest/a.txt"), b"abc").expect("write old");
            let base = local_handle(dir.path());
            let source = local_handle(&dir.path().join("a.txt"));
            let dest = local_handle(&dir.path().join("dest"));
            let fake = Arc::new(FakeCollisionHandler::new());
            fake.push_choice(CollisionChoice::action(FileCollisionAction::Resume));
            let (handler, calls) =
                answers_handler(vec![Some(FileJobAction::Retry), Some(FileJobAction::Skip)]);
            let job = MoveJob::new(
                set(&[&source], &base),
                dest,
                None,
                false,
                FileCollisionAction::Ask,
                JobOptions::new(english())
                    .with_collision_handler(collision_handler(&fake))
                    .with_error_handler(handler),
            );
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).expect("chmod");
            job.start();
            wait_terminal(&job);
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).expect("chmod");
            let recorded = calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
            assert_eq!(recorded.len(), 2);
            assert!(recorded[0].1.starts_with("Unable to delete file "));
            assert_eq!(fs::read(dir.path().join("dest/a.txt")).expect("read"), b"abcdef");
            assert!(dir.path().join("a.txt").exists());
        }
    }
}
