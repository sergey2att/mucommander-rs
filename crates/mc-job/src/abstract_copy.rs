//! Общая часть `CopyJob` и `MoveJob` (`AbstractCopyJob`): каталог назначения,
//! новое имя, действие по умолчанию при коллизии и её разрешение.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use mc_vfs::FileHandle;

use crate::collision::FileCollision;

use crate::action::FileJobAction;
use crate::collision::check_for_collision;
use crate::collision_action::FileCollisionAction;
use crate::collision_dialog::{CollisionChoice, CollisionDialog};
use crate::job::FileJob;

pub struct CopyState {
    base_dest_folder: FileHandle,
    new_name: Option<String>,
    default_file_exists_action: Mutex<FileCollisionAction>,
    append: AtomicBool,
    error_dialog_title: String,
}

impl CopyState {
    pub const fn new(
        base_dest_folder: FileHandle,
        new_name: Option<String>,
        default_file_exists_action: FileCollisionAction,
        error_dialog_title: String,
    ) -> Self {
        Self {
            base_dest_folder,
            new_name,
            default_file_exists_action: Mutex::new(default_file_exists_action),
            append: AtomicBool::new(false),
            error_dialog_title,
        }
    }

    pub const fn base_dest_folder(&self) -> &FileHandle {
        &self.base_dest_folder
    }

    pub fn new_name(&self) -> Option<&str> {
        self.new_name.as_deref()
    }

    pub fn default_file_exists_action(&self) -> FileCollisionAction {
        *self.default_file_exists_action.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_default_file_exists_action(&self, action: FileCollisionAction) {
        *self.default_file_exists_action.lock().unwrap_or_else(PoisonError::into_inner) = action;
    }

    pub fn append(&self) -> bool {
        self.append.load(Ordering::SeqCst)
    }

    pub fn error_dialog_title(&self) -> &str {
        &self.error_dialog_title
    }

    /// Создаёт файл назначения в `dest_folder` (`createDestinationFile`) с
    /// повтором по выбору пользователя.
    pub fn create_destination_file(
        &self,
        job: &FileJob,
        dest_folder: &FileHandle,
        dest_file_name: &str,
    ) -> Option<FileHandle> {
        loop {
            if let Ok(handle) = dest_folder.get_direct_child(dest_file_name) {
                return Some(handle);
            }
            let message = job.translator().get_with_params("cannot_write_file", &[dest_file_name]);
            let choice = job.show_error_dialog(&self.error_dialog_title, &message);
            if choice != Some(FileJobAction::Retry) {
                return None;
            }
        }
    }

    /// Проверяет и разрешает коллизию (`AbstractCopyJob.checkForCollision`).
    ///
    /// Возвращает новый файл назначения или `None` при пропуске/отмене.
    pub fn check_for_collision(
        &self,
        job: &FileJob,
        file: &FileHandle,
        dest_folder: &FileHandle,
        mut dest_file: FileHandle,
        allow_case_variation: bool,
    ) -> Option<FileHandle> {
        self.append.store(false, Ordering::SeqCst);
        loop {
            let collision = check_for_collision(Some(file), &dest_file);
            if allow_case_variation
                && collision == FileCollision::SameSourceAndDestination
                && java_equals_ignore_case(file.name(), dest_file.name())
                && file.name() != dest_file.name()
            {
                return Some(dest_file);
            }
            if collision != FileCollision::None {
                let choice = self.choose_collision_action(job, collision, file, &dest_file);
                match choice.action {
                    None | Some(FileCollisionAction::Cancel) => {
                        job.interrupt();
                        return None;
                    }
                    Some(FileCollisionAction::Skip) => return None,
                    Some(FileCollisionAction::Resume) => {
                        self.append.store(true, Ordering::SeqCst);
                        return Some(dest_file);
                    }
                    Some(FileCollisionAction::Overwrite) => return Some(dest_file),
                    Some(FileCollisionAction::OverwriteIfOlder) => {
                        if file.date() <= dest_file.date() {
                            return None;
                        }
                        return Some(dest_file);
                    }
                    Some(FileCollisionAction::OverwriteIfSizeDiffers) => {
                        if file.size() == dest_file.size() {
                            return None;
                        }
                        return Some(dest_file);
                    }
                    Some(FileCollisionAction::Rename) => {
                        let new_name = job.ask_rename_dialog(&dest_file);
                        if let Some(new_name) = new_name {
                            dest_file =
                                self.create_destination_file(job, dest_folder, &new_name)?;
                            continue;
                        }
                        self.set_default_file_exists_action(FileCollisionAction::Ask);
                        continue;
                    }
                    Some(FileCollisionAction::Ask) => continue,
                }
            }
            return Some(dest_file);
        }
    }

    fn choose_collision_action(
        &self,
        job: &FileJob,
        collision: FileCollision,
        file: &FileHandle,
        dest_file: &FileHandle,
    ) -> CollisionChoice {
        let default_action = self.default_file_exists_action();
        if default_action == FileCollisionAction::Ask {
            let dialog =
                CollisionDialog::new(collision, Some(file.clone()), dest_file.clone(), true, true);
            let choice = job.show_collision_dialog(&dialog);
            if choice.apply_to_all
                && let Some(action) = choice.action
            {
                self.set_default_file_exists_action(action);
            }
            choice
        } else {
            CollisionChoice::action(default_action)
        }
    }
}

fn java_equals_ignore_case(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}
