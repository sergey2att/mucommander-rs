//! `DeleteJob`: рекурсивное удаление файлов и каталогов (с символическими
//! ссылками без перехода по ним) либо перемещение в корзину.

use std::ops::Deref;
use std::sync::Arc;

use mc_vfs::{FileHandle, FileSet};

use crate::action::FileJobAction;
use crate::job::{FileJob, JobBehaviour, JobOptions};
use crate::state::FileJobState;

/// Корзина для `DeleteJob` (`AbstractTrash` Java-оригинала).
///
/// Реализации для платформ появятся в фазе 10 (`mc-os-*`); в headless-ядре
/// корзина передаётся явно. Сообщение об ошибке перемещения в корзину — забота
/// реализации, как `showErrorToMoveToTrash` в Java.
pub trait Trash: Send + Sync {
    /// Перемещает файл в корзину.
    fn move_to_trash(&self, file: &FileHandle);

    /// Ждёт завершения асинхронных операций корзины
    /// (`waitForPendingOperations`).
    fn wait_for_pending_operations(&self) {}
}

struct DeleteBehaviour {
    trash: Option<Arc<dyn Trash>>,
    error_dialog_title: String,
}

impl DeleteBehaviour {
    fn process_file_impl(&self, job: &FileJob, file: &FileHandle) -> bool {
        if job.state() == FileJobState::Interrupted {
            return false;
        }
        if self.trash.is_none() && file.is_directory() {
            // Ссылки не разыменовываются: удаляется сама ссылка.
            if !file.is_symlink() {
                loop {
                    if let Ok(children) = file.children() {
                        for sub_file in children {
                            if job.state() == FileJobState::Interrupted {
                                break;
                            }
                            job.next_file(&sub_file);
                            let _ = self.process_file_impl(job, &sub_file);
                        }
                        break;
                    }
                    let message = job
                        .translator()
                        .get_with_params("cannot_read_file", &[&file.absolute_path()]);
                    let choice = job.show_error_dialog(&self.error_dialog_title, &message);
                    if choice != Some(FileJobAction::Retry) {
                        return false;
                    }
                }
            }
        }
        if job.state() == FileJobState::Interrupted {
            return false;
        }
        loop {
            let result = self.trash.as_ref().map_or_else(
                || file.delete(),
                |trash| {
                    trash.move_to_trash(file);
                    Ok(())
                },
            );
            if result.is_ok() {
                return true;
            }
            let key =
                if file.is_directory() { "cannot_delete_folder" } else { "cannot_delete_file" };
            let message = job.translator().get_with_params(key, &[file.name()]);
            let choice = job.show_error_dialog(&self.error_dialog_title, &message);
            if choice != Some(FileJobAction::Retry) {
                return false;
            }
        }
    }
}

impl JobBehaviour for DeleteBehaviour {
    fn has_folder_changed_impl(&self, job: &FileJob, folder: &FileHandle) -> bool {
        job.base_source_folder().is_some_and(|base| base.is_parent_of(folder))
    }

    fn process_file(
        &self,
        job: &FileJob,
        file: &FileHandle,
        _recurse_params: Option<&FileHandle>,
    ) -> bool {
        self.process_file_impl(job, file)
    }

    fn job_stopped(&self, _job: &FileJob) {
        if let Some(trash) = self.trash.as_ref() {
            trash.wait_for_pending_operations();
        }
    }

    fn status_string(&self, job: &FileJob) -> String {
        job.translator().get_with_params("delete.deleting_file", &[&job.current_filename()])
    }
}

/// Задание удаления (`DeleteJob`).
#[derive(Clone)]
pub struct DeleteJob {
    job: FileJob,
    move_to_trash: bool,
}

impl DeleteJob {
    /// Создаёт задание безвозвратного удаления (`new DeleteJob(..., false)`).
    #[must_use]
    pub fn new(files: FileSet, options: JobOptions) -> Self {
        Self::with_optional_trash(files, None, options)
    }

    /// Создаёт задание с перемещением в корзину (`new DeleteJob(..., true)`).
    #[must_use]
    pub fn with_trash(files: FileSet, trash: Arc<dyn Trash>, options: JobOptions) -> Self {
        Self::with_optional_trash(files, Some(trash), options)
    }

    fn with_optional_trash(
        files: FileSet,
        trash: Option<Arc<dyn Trash>>,
        options: JobOptions,
    ) -> Self {
        let error_dialog_title = options.translator.get("delete_dialog.error_title");
        let move_to_trash = trash.is_some();
        let behaviour = DeleteBehaviour { trash, error_dialog_title };
        let job = FileJob::new(Arc::new(behaviour), files, options);
        Self { job, move_to_trash }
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

    /// Используется ли корзина (`moveToTrash`).
    #[must_use]
    pub const fn move_to_trash(&self) -> bool {
        self.move_to_trash
    }
}

impl Deref for DeleteJob {
    type Target = FileJob;

    fn deref(&self) -> &Self::Target {
        &self.job
    }
}

impl AsRef<FileJob> for DeleteJob {
    fn as_ref(&self) -> &FileJob {
        &self.job
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};

    use mc_testkit::TempDir;
    use mc_vfs::{FileHandle, FileSet};

    use super::*;
    use crate::job::JobOptions;
    use crate::test_support::{answers_handler, english, local_handle, wait_terminal};

    fn set(files: &[&FileHandle], base: &FileHandle) -> FileSet {
        let mut set = FileSet::new(Some(base.clone()));
        for file in files {
            set.push((*file).clone());
        }
        set
    }

    struct RecordingTrash {
        moved: Mutex<Vec<String>>,
        waited: AtomicBool,
    }

    impl Trash for RecordingTrash {
        fn move_to_trash(&self, file: &FileHandle) {
            self.moved.lock().unwrap_or_else(PoisonError::into_inner).push(file.name().to_owned());
        }

        fn wait_for_pending_operations(&self) {
            self.waited.store(true, Ordering::SeqCst);
        }
    }

    struct DefaultWaitTrash {
        moved: Mutex<Vec<String>>,
    }

    impl Trash for DefaultWaitTrash {
        fn move_to_trash(&self, file: &FileHandle) {
            self.moved.lock().unwrap_or_else(PoisonError::into_inner).push(file.name().to_owned());
        }
    }

    #[test]
    fn delete_job__recursive_directory_and_file__deletes_without_following_symlinks() {
        let dir = TempDir::new("delete-tree").expect("tempdir");
        fs::create_dir_all(dir.path().join("src/sub")).expect("mkdir");
        fs::write(dir.path().join("src/a.txt"), b"x").expect("write");
        fs::write(dir.path().join("src/sub/b.txt"), b"y").expect("write");
        fs::write(dir.path().join("single.txt"), b"z").expect("write");
        let base = local_handle(dir.path());
        #[cfg(unix)]
        let outside_target = {
            fs::create_dir(dir.path().join("target")).expect("mkdir target");
            fs::write(dir.path().join("target/keep.txt"), b"keep").expect("write");
            std::os::unix::fs::symlink(
                dir.path().join("target"),
                dir.path().join("src/link_to_target"),
            )
            .expect("symlink");
            dir.path().join("target/keep.txt")
        };
        let source = local_handle(&dir.path().join("src"));
        let single = local_handle(&dir.path().join("single.txt"));
        let job = DeleteJob::new(set(&[&source, &single], &base), JobOptions::new(english()));
        assert!(!job.move_to_trash());
        assert_eq!(job.status_string(), "Deleting ");
        assert!(job.has_folder_changed(&base));
        assert!(!job.has_folder_changed(&local_handle(std::path::Path::new("/mc-delete-outside"))));
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        assert!(!dir.path().join("src").exists());
        assert!(!dir.path().join("single.txt").exists());
        #[cfg(unix)]
        assert_eq!(fs::read(&outside_target).expect("keep"), b"keep");
        assert_eq!(job.job().state(), FileJobState::Finished);
        assert_eq!(job.as_ref().state(), FileJobState::Finished);
        assert_eq!(job.into_job().state(), FileJobState::Finished);
    }

    #[test]
    fn delete_job__trash_mode__moves_top_level_only_and_waits() {
        let dir = TempDir::new("delete-trash").expect("tempdir");
        fs::create_dir(dir.path().join("folder")).expect("mkdir");
        fs::write(dir.path().join("folder/child.txt"), b"x").expect("write");
        fs::write(dir.path().join("file.txt"), b"y").expect("write");
        let base = local_handle(dir.path());
        let folder = local_handle(&dir.path().join("folder"));
        let file = local_handle(&dir.path().join("file.txt"));
        let trash = Arc::new(RecordingTrash {
            moved: Mutex::new(Vec::new()),
            waited: AtomicBool::new(false),
        });
        let job = DeleteJob::with_trash(
            set(&[&folder, &file], &base),
            trash.clone(),
            JobOptions::new(english()),
        );
        assert!(job.move_to_trash());
        job.start();
        wait_terminal(&job);
        assert_eq!(job.state(), FileJobState::Finished);
        let moved = trash.moved.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert_eq!(moved, ["folder", "file.txt"]);
        assert!(trash.waited.load(Ordering::SeqCst));
        // Файлы на диске не удаляются самой корзиной-заглушкой.
        assert!(dir.path().join("folder/child.txt").exists());

        // Trash без переопределения wait_for_pending_operations использует default.
        let dir2 = TempDir::new("delete-trash-default-wait").expect("tempdir");
        fs::write(dir2.path().join("a.txt"), b"a").expect("write");
        let base2 = local_handle(dir2.path());
        let file2 = local_handle(&dir2.path().join("a.txt"));
        let trash2 = Arc::new(DefaultWaitTrash { moved: Mutex::new(Vec::new()) });
        let job = DeleteJob::with_trash(
            set(&[&file2], &base2),
            trash2.clone(),
            JobOptions::new(english()),
        );
        job.start();
        wait_terminal(&job);
        assert_eq!(
            trash2.moved.lock().unwrap_or_else(PoisonError::into_inner).clone(),
            ["a.txt".to_owned()]
        );
    }

    #[cfg(unix)]
    #[test]
    fn delete_job__errors__read_folder_and_delete_file_folder_dialogs() {
        use std::os::unix::fs::PermissionsExt;

        // Ошибка чтения каталога.
        let dir = TempDir::new("delete-read-error").expect("tempdir");
        let src_path = dir.path().join("src");
        fs::create_dir(&src_path).expect("mkdir");
        let base = local_handle(dir.path());
        let source = local_handle(&src_path);
        let (handler, calls) = answers_handler(vec![Some(FileJobAction::Skip)]);
        let job = DeleteJob::new(
            set(&[&source], &base),
            JobOptions::new(english()).with_error_handler(handler),
        );
        fs::set_permissions(&src_path, fs::Permissions::from_mode(0o000)).expect("chmod");
        job.start();
        wait_terminal(&job);
        fs::set_permissions(&src_path, fs::Permissions::from_mode(0o755)).expect("chmod");
        let recorded = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, "Delete error");
        assert!(recorded[0].1.starts_with("Cannot read file "));
        assert_eq!(job.state(), FileJobState::Finished);
        assert!(src_path.exists());

        // Ошибка удаления файла: Retry, затем Skip.
        let dir = TempDir::new("delete-file-error").expect("tempdir");
        let file_path = dir.path().join("a.txt");
        fs::write(&file_path, b"x").expect("write");
        let base = local_handle(dir.path());
        let file = local_handle(&file_path);
        let (handler, calls) =
            answers_handler(vec![Some(FileJobAction::Retry), Some(FileJobAction::Skip)]);
        let job = DeleteJob::new(
            set(&[&file], &base),
            JobOptions::new(english()).with_error_handler(handler),
        );
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).expect("chmod");
        job.start();
        wait_terminal(&job);
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).expect("chmod");
        let recorded = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert_eq!(recorded.len(), 2);
        assert_eq!(recorded[0].1, "Unable to delete file a.txt");
        assert!(file_path.exists());

        // Ошибка удаления каталога: закрытый диалог прерывает задание.
        let dir = TempDir::new("delete-folder-error").expect("tempdir");
        let folder_path = dir.path().join("sub");
        fs::create_dir(&folder_path).expect("mkdir");
        let base = local_handle(dir.path());
        let folder = local_handle(&folder_path);
        let (handler, calls) = answers_handler(vec![None]);
        let job = DeleteJob::new(
            set(&[&folder], &base),
            JobOptions::new(english()).with_error_handler(handler),
        );
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).expect("chmod");
        job.start();
        wait_terminal(&job);
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).expect("chmod");
        let recorded = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].1, "Unable to delete folder sub");
        assert_eq!(job.state(), FileJobState::Interrupted);
        assert!(folder_path.exists());
        assert_eq!(job.job().state(), FileJobState::Interrupted);
    }
}
