//! `MkdirJob`: создание каталога или файла (в том числе с выделением места)
//! с разрешением коллизии существующего файла.

use std::io::Write;
use std::ops::Deref;
use std::sync::Arc;

use mc_vfs::{FileHandle, FileOperation, FileSet};

use crate::action::FileJobAction;
use crate::collision::check_for_collision;
use crate::collision_action::FileCollisionAction;
use crate::collision_dialog::CollisionDialog;
use crate::job::{FileJob, JobBehaviour, JobOptions};
use crate::state::FileJobState;

enum StepOutcome {
    Created,
    Cancelled,
    Failed,
}

struct MkdirBehaviour {
    dest_folder: Option<FileHandle>,
    mkfile_mode: bool,
    allocate_space: Option<u64>,
}

impl MkdirBehaviour {
    fn fresh_file(file: &FileHandle) -> FileHandle {
        let Some(parent) = file.parent() else {
            return file.clone();
        };
        let fallback = file.clone();
        parent.get_direct_child(file.name()).ok().unwrap_or(fallback)
    }

    fn allocate_space(job: &FileJob, file: &FileHandle, allocate_space: u64) -> StepOutcome {
        if file.is_file_operation_supported(FileOperation::RandomWriteFile) {
            let Ok(mut output) = file.random_access_output_stream() else {
                return StepOutcome::Failed;
            };
            if output.set_length(allocate_space).is_err() || output.flush().is_err() {
                return StepOutcome::Failed;
            }
            return StepOutcome::Created;
        }
        let Ok(mut output) = file.output_stream() else {
            return StepOutcome::Failed;
        };
        let buffer = vec![0_u8; mc_vfs::IO_BUFFER_SIZE];
        let mut remaining = allocate_space;
        while remaining > 0 && job.state() != FileJobState::Interrupted {
            let count = usize::try_from(remaining.min(buffer.len() as u64)).unwrap_or(buffer.len());
            if output.write_all(&buffer[..count]).is_err() {
                return StepOutcome::Failed;
            }
            remaining -= u64::try_from(count).unwrap_or(0);
        }
        if output.flush().is_err() {
            return StepOutcome::Failed;
        }
        StepOutcome::Created
    }

    fn attempt(&self, job: &FileJob, file: &FileHandle) -> StepOutcome {
        if job.state() == FileJobState::Interrupted {
            return StepOutcome::Cancelled;
        }
        let collision = check_for_collision(None, file);
        if collision != crate::FileCollision::None {
            let dialog = CollisionDialog::new(collision, None, file.clone(), false, false);
            let choice = job.show_collision_dialog(&dialog);
            if choice.action != Some(FileCollisionAction::Overwrite) {
                job.interrupt();
                return StepOutcome::Cancelled;
            }
            if file.delete().is_err() {
                return StepOutcome::Failed;
            }
        }
        if self.mkfile_mode {
            match self.allocate_space {
                None => {
                    if file.mkfile().is_err() {
                        return StepOutcome::Failed;
                    }
                }
                Some(space) => match Self::allocate_space(job, file, space) {
                    StepOutcome::Created => {}
                    other => return other,
                },
            }
        } else if file.mkdir().is_err() {
            return StepOutcome::Failed;
        }
        let created = Self::fresh_file(file);
        job.select_file_when_finished(created);
        StepOutcome::Created
    }
}

impl JobBehaviour for MkdirBehaviour {
    fn has_folder_changed_impl(&self, _job: &FileJob, folder: &FileHandle) -> bool {
        self.dest_folder.as_ref().is_some_and(|dest| dest.equals_canonical(folder))
    }

    fn process_file(
        &self,
        job: &FileJob,
        file: &FileHandle,
        _recurse_params: Option<&FileHandle>,
    ) -> bool {
        loop {
            match self.attempt(job, file) {
                StepOutcome::Created => return true,
                StepOutcome::Cancelled => return false,
                StepOutcome::Failed => {
                    if self.mkfile_mode && job.state() == FileJobState::Interrupted {
                        return false;
                    }
                    let translator = job.translator();
                    let key =
                        if self.mkfile_mode { "cannot_write_file" } else { "cannot_create_folder" };
                    let message = translator.get_with_params(key, &[&file.absolute_path()]);
                    let action = job.show_error_dialog_with_actions(
                        &translator.get("error"),
                        &message,
                        &[FileJobAction::Retry, FileJobAction::Cancel],
                    );
                    if action != Some(FileJobAction::Retry) {
                        return false;
                    }
                }
            }
        }
    }

    fn status_string(&self, job: &FileJob) -> String {
        job.translator().get_with_params("creating_file", &[&job.current_filename()])
    }
}

/// Задание создания каталога или файла (`MkdirJob`).
#[derive(Clone)]
pub struct MkdirJob {
    job: FileJob,
}

impl MkdirJob {
    /// Создаёт задание `mkdir` (`new MkdirJob(progressDialog, mainFrame, fileSet)`).
    #[must_use]
    pub fn mkdir(files: FileSet, mut options: JobOptions) -> Self {
        options.auto_unmark = false;
        let dest_folder = files.base_folder().cloned();
        let behaviour = MkdirBehaviour { dest_folder, mkfile_mode: false, allocate_space: None };
        Self { job: FileJob::new(Arc::new(behaviour), files, options) }
    }

    /// Создаёт задание `mkfile` (`new MkdirJob(..., allocateSpace)`);
    /// `None` соответствует `allocateSpace == -1` (пустой файл без выделения).
    #[must_use]
    pub fn mkfile(files: FileSet, allocate_space: Option<u64>, mut options: JobOptions) -> Self {
        options.auto_unmark = false;
        let dest_folder = files.base_folder().cloned();
        let behaviour = MkdirBehaviour { dest_folder, mkfile_mode: true, allocate_space };
        Self { job: FileJob::new(Arc::new(behaviour), files, options) }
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
}

impl Deref for MkdirJob {
    type Target = FileJob;

    fn deref(&self) -> &Self::Target {
        &self.job
    }
}

impl AsRef<FileJob> for MkdirJob {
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

    fn set(file: &FileHandle, base: &FileHandle) -> FileSet {
        FileSet::from_file(Some(base.clone()), file.clone())
    }

    fn collision_handler(handler: &Arc<FakeCollisionHandler>) -> Arc<dyn CollisionDialogHandler> {
        Arc::clone(handler) as Arc<dyn CollisionDialogHandler>
    }

    #[test]
    fn mkdir_job__mkdir__creates_directory_selects_and_reports_status() {
        let dir = TempDir::new("mkdir-ok").expect("tempdir");
        let base = local_handle(dir.path());
        let target_path = dir.path().join("newdir");
        let target = local_handle(&target_path);
        let job = MkdirJob::mkdir(set(&target, &base), JobOptions::new(english()));
        assert!(!job.auto_unmark());
        assert_eq!(job.status_string(), "Creating ");
        assert!(job.has_folder_changed(&base));
        assert!(!job.has_folder_changed(&local_handle(
            &dir.path().parent().expect("parent").join("elsewhere"),
        )));
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert!(target_path.is_dir());
        assert_eq!(
            job.file_to_select().map(|file| file.name().to_owned()),
            Some("newdir".to_owned())
        );
        assert_eq!(job.job().state(), FileJobState::Finished);
        assert_eq!(job.as_ref().state(), FileJobState::Finished);
        assert_eq!(job.into_job().state(), FileJobState::Finished);
    }

    #[test]
    fn mkdir_job__collision__overwrite_deletes_file_and_cancel_interrupts() {
        let dir = TempDir::new("mkdir-collision").expect("tempdir");
        let base = local_handle(dir.path());
        let target_path = dir.path().join("target");
        fs::write(&target_path, b"old").expect("write");
        let target = local_handle(&target_path);
        let fake = Arc::new(FakeCollisionHandler::new());
        fake.push_choice(CollisionChoice::action(FileCollisionAction::Overwrite));
        let job = MkdirJob::mkdir(
            set(&target, &base),
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake)),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert!(target_path.is_dir());
        assert_eq!(fake.dialog_count(), 1);
        let dialog =
            fake.dialogs.lock().unwrap_or_else(std::sync::PoisonError::into_inner)[0].clone();
        assert_eq!(
            dialog.action_choices(),
            [FileCollisionAction::Cancel, FileCollisionAction::Overwrite]
        );

        // Cancel прерывает задание, файл остаётся.
        let dir2 = TempDir::new("mkdir-collision-cancel").expect("tempdir");
        let base2 = local_handle(dir2.path());
        let target2_path = dir2.path().join("target");
        fs::write(&target2_path, b"old").expect("write");
        let target2 = local_handle(&target2_path);
        let fake2 = Arc::new(FakeCollisionHandler::new());
        fake2.push_choice(CollisionChoice::action(FileCollisionAction::Cancel));
        let job2 = MkdirJob::mkdir(
            set(&target2, &base2),
            JobOptions::new(english()).with_collision_handler(collision_handler(&fake2)),
        );
        job2.start();
        wait_terminal(&job2);
        assert_eq!(job2.state(), FileJobState::Interrupted);
        assert!(target2_path.is_file());
    }

    #[test]
    fn mkdir_job__mkfile__creates_empty_and_allocated_files() {
        let dir = TempDir::new("mkfile-empty").expect("tempdir");
        let base = local_handle(dir.path());
        let target_path = dir.path().join("empty.bin");
        let target = local_handle(&target_path);
        let job = MkdirJob::mkfile(set(&target, &base), None, JobOptions::new(english()));
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert_eq!(fs::metadata(&target_path).expect("meta").len(), 0);

        let dir2 = TempDir::new("mkfile-alloc").expect("tempdir");
        let base2 = local_handle(dir2.path());
        let target2_path = dir2.path().join("alloc.bin");
        let target2 = local_handle(&target2_path);
        let job2 = MkdirJob::mkfile(set(&target2, &base2), Some(128), JobOptions::new(english()));
        job2.start();
        wait_terminal(&job2);
        assert_eq!(job2.state(), FileJobState::Finished);
        let content = fs::read(&target2_path).expect("read");
        assert_eq!(content.len(), 128);
        assert!(content.iter().all(|byte| *byte == 0));
    }

    #[cfg(unix)]
    #[test]
    fn mkdir_job__errors__mkdir_mkfile_and_collision_delete_failures() {
        use std::os::unix::fs::PermissionsExt;

        // Ошибка mkdir: Retry, затем Cancel.
        let dir = TempDir::new("mkdir-error").expect("tempdir");
        let base = local_handle(dir.path());
        let target_path = dir.path().join("newdir");
        let target = local_handle(&target_path);
        let (handler, calls) =
            answers_handler(vec![Some(FileJobAction::Retry), Some(FileJobAction::Cancel)]);
        let job = MkdirJob::mkdir(
            set(&target, &base),
            JobOptions::new(english()).with_error_handler(handler),
        );
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).expect("chmod");
        job.start();
        wait_terminal(&job);
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).expect("chmod");
        let recorded = calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        assert_eq!(recorded.len(), 2);
        assert_eq!(recorded[0].0, "Error");
        assert!(recorded[0].1.starts_with("Unable to create directory "));
        assert_eq!(recorded[0].2, [FileJobAction::Retry, FileJobAction::Cancel]);
        assert_eq!(job.state(), FileJobState::Interrupted);

        // Ошибка mkfile: Cancel прерывает задание.
        let dir = TempDir::new("mkfile-error").expect("tempdir");
        let base = local_handle(dir.path());
        let target_path = dir.path().join("new.bin");
        let target = local_handle(&target_path);
        let (handler, calls) = answers_handler(vec![Some(FileJobAction::Cancel)]);
        let job = MkdirJob::mkfile(
            set(&target, &base),
            None,
            JobOptions::new(english()).with_error_handler(handler),
        );
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).expect("chmod");
        job.start();
        wait_terminal(&job);
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).expect("chmod");
        let recorded = calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        assert_eq!(recorded.len(), 1);
        assert!(recorded[0].1.starts_with("Cannot write file "), "{recorded:?}");
        assert_eq!(job.state(), FileJobState::Interrupted);

        // Ошибка выделения места (RandomWriteFile): Cancel.
        let dir = TempDir::new("mkfile-alloc-error").expect("tempdir");
        let base = local_handle(dir.path());
        let target_path = dir.path().join("new.bin");
        let target = local_handle(&target_path);
        let (handler, calls) = answers_handler(vec![Some(FileJobAction::Cancel)]);
        let job = MkdirJob::mkfile(
            set(&target, &base),
            Some(10),
            JobOptions::new(english()).with_error_handler(handler),
        );
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).expect("chmod");
        job.start();
        wait_terminal(&job);
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).expect("chmod");
        let recorded = calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        assert_eq!(recorded.len(), 1);
        assert_eq!(job.state(), FileJobState::Interrupted);

        // Ошибка удаления существующего файла при коллизии: Retry, затем Skip.
        let dir = TempDir::new("mkdir-collision-delete-error").expect("tempdir");
        let base = local_handle(dir.path());
        let target_path = dir.path().join("target");
        fs::write(&target_path, b"old").expect("write");
        let target = local_handle(&target_path);
        let fake = Arc::new(FakeCollisionHandler::new());
        fake.push_choice(CollisionChoice::action(FileCollisionAction::Overwrite));
        fake.push_choice(CollisionChoice::action(FileCollisionAction::Overwrite));
        let (handler, calls) =
            answers_handler(vec![Some(FileJobAction::Retry), Some(FileJobAction::Skip)]);
        let job = MkdirJob::mkdir(
            set(&target, &base),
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
        assert!(recorded[0].1.starts_with("Unable to create directory "));
        assert_eq!(fake.dialog_count(), 2);
        assert_eq!(job.state(), FileJobState::Finished);
        assert!(target_path.is_file());
    }
}
