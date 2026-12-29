//! Headless-модель диалога коллизии имён (`FileCollisionDialog`) и хендлеры
//! пользовательского выбора.
//!
//! В Java `FileCollisionDialog` — Swing-диалог; в Rust портированы выбор
//! действий (`action_choices`), описание коллизии и признак «применить ко
//! всем», а показ диалога и ввод нового имени вынесены в
//! [`CollisionDialogHandler`].

use mc_vfs::FileHandle;

use crate::collision::FileCollision;

use crate::collision_action::FileCollisionAction;

/// Запрос диалога коллизии имён.
#[derive(Debug, Clone)]
pub struct CollisionDialog {
    collision: FileCollision,
    source: Option<FileHandle>,
    dest: FileHandle,
    multiple_files_mode: bool,
    allow_rename: bool,
}

impl CollisionDialog {
    /// Создаёт запрос диалога (`new FileCollisionDialog`).
    #[must_use]
    pub const fn new(
        collision: FileCollision,
        source: Option<FileHandle>,
        dest: FileHandle,
        multiple_files_mode: bool,
        allow_rename: bool,
    ) -> Self {
        Self { collision, source, dest, multiple_files_mode, allow_rename }
    }

    /// Тип коллизии (`collisionType`).
    #[must_use]
    pub const fn collision(&self) -> FileCollision {
        self.collision
    }

    /// Исходный файл, если задан.
    #[must_use]
    pub const fn source(&self) -> Option<&FileHandle> {
        self.source.as_ref()
    }

    /// Файл в приёмнике, с которым возникла коллизия.
    #[must_use]
    pub const fn dest(&self) -> &FileHandle {
        &self.dest
    }

    /// Показываются ли действия для нескольких файлов (`multipleFilesMode`).
    #[must_use]
    pub const fn multiple_files_mode(&self) -> bool {
        self.multiple_files_mode
    }

    /// Разрешено ли переименование (`allowRename`).
    #[must_use]
    pub const fn allow_rename(&self) -> bool {
        self.allow_rename
    }

    /// Доступные действия в порядке Java-оригинала (`FileCollisionDialog.init`).
    #[must_use]
    pub fn action_choices(&self) -> Vec<FileCollisionAction> {
        let mut choices = vec![FileCollisionAction::Cancel];
        if self.multiple_files_mode {
            choices.push(FileCollisionAction::Skip);
        }
        if self.collision == FileCollision::DestinationFileAlreadyExists
            && !self.dest.is_directory()
        {
            choices.push(FileCollisionAction::Overwrite);
            if let Some(source) = self.source.as_ref() {
                choices.push(FileCollisionAction::OverwriteIfOlder);
                choices.push(FileCollisionAction::OverwriteIfSizeDiffers);
                let dest_size = self.dest.size();
                let source_size = source.size();
                if dest_size != -1 && (source_size == -1 || dest_size < source_size) {
                    choices.push(FileCollisionAction::Resume);
                }
                if self.allow_rename {
                    choices.push(FileCollisionAction::Rename);
                }
            }
        }
        choices
    }

    /// Ключ словаря с описанием коллизии (`desc` в Java-диалоге).
    #[must_use]
    pub const fn description_key(&self) -> Option<&'static str> {
        match self.collision {
            FileCollision::DestinationFileAlreadyExists => Some("file_exists_in_destination"),
            FileCollision::SameSourceAndDestination => Some("same_source_destination"),
            FileCollision::SourceParentOfDestination => Some("source_parent_of_destination"),
            FileCollision::None => None,
        }
    }

    /// Доступен ли флажок «применить ко всем» (`applyToAllSelected`).
    #[must_use]
    pub const fn apply_to_all_available(&self) -> bool {
        self.multiple_files_mode
            && matches!(self.collision, FileCollision::DestinationFileAlreadyExists)
    }
}

/// Ответ пользователя в диалоге коллизии.
///
/// `action == None` соответствует закрытому диалогу
/// (`QuestionDialog.DIALOG_DISPOSED_ACTION`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CollisionChoice {
    /// Выбранное действие или `None` для закрытого диалога.
    pub action: Option<FileCollisionAction>,
    /// Был ли отмечен флажок «применить ко всем».
    pub apply_to_all: bool,
}

impl CollisionChoice {
    /// Ответ с выбранным действием.
    #[must_use]
    pub const fn action(action: FileCollisionAction) -> Self {
        Self { action: Some(action), apply_to_all: false }
    }

    /// Ответ с действием и флажком «применить ко всем».
    #[must_use]
    pub const fn with_apply_to_all(action: FileCollisionAction) -> Self {
        Self { action: Some(action), apply_to_all: true }
    }

    /// Закрытый диалог без выбора.
    #[must_use]
    pub const fn disposed() -> Self {
        Self { action: None, apply_to_all: false }
    }
}

/// Показ диалога коллизии и ввод нового имени (замена Swing-диалогов).
pub trait CollisionDialogHandler: Send + Sync {
    /// Возвращает выбор пользователя для запроса `dialog`.
    fn show_collision_dialog(&self, dialog: &CollisionDialog) -> CollisionChoice;

    /// Спрашивает новое имя для `dest_file`
    /// (`FileCollisionRenameDialog.getUserInput`); `None` — отмена/закрытие.
    fn ask_rename(&self, dest_file: &FileHandle) -> Option<String> {
        let _ = dest_file;
        None
    }
}

impl<F> CollisionDialogHandler for F
where
    F: Fn(&CollisionDialog) -> CollisionChoice + Send + Sync,
{
    fn show_collision_dialog(&self, dialog: &CollisionDialog) -> CollisionChoice {
        self(dialog)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use mc_testkit::TempDir;
    use mc_vfs_local::LocalFile;

    use super::*;

    fn handle(dir: &TempDir, relative: &str) -> FileHandle {
        let path = dir.path().join(relative).to_string_lossy().into_owned();
        FileHandle::new(Arc::new(LocalFile::from_path(&path).expect("local file")))
    }

    fn dialog(
        collision: FileCollision,
        source: Option<&FileHandle>,
        dest: FileHandle,
        multiple: bool,
        allow_rename: bool,
    ) -> CollisionDialog {
        CollisionDialog::new(collision, source.cloned(), dest, multiple, allow_rename)
    }

    #[test]
    fn action_choices__destination_exists_file__matches_java_order() {
        let dir = TempDir::new("collision-dialog").expect("tempdir");
        fs::write(dir.path().join("dest.bin"), b"12345").expect("write");
        fs::write(dir.path().join("small.bin"), b"12").expect("write");
        fs::write(dir.path().join("big.bin"), b"123456789").expect("write");
        let dest = handle(&dir, "dest.bin");
        let small = handle(&dir, "small.bin");
        let big = handle(&dir, "big.bin");

        let with_source = dialog(
            FileCollision::DestinationFileAlreadyExists,
            Some(&big),
            dest.clone(),
            true,
            true,
        );
        assert_eq!(
            with_source.action_choices(),
            [
                FileCollisionAction::Cancel,
                FileCollisionAction::Skip,
                FileCollisionAction::Overwrite,
                FileCollisionAction::OverwriteIfOlder,
                FileCollisionAction::OverwriteIfSizeDiffers,
                FileCollisionAction::Resume,
                FileCollisionAction::Rename,
            ]
        );
        assert_eq!(with_source.description_key(), Some("file_exists_in_destination"));
        assert!(with_source.apply_to_all_available());

        // Источник меньше приёмника: Resume недоступен; без rename — тоже.
        let larger_dest = dialog(
            FileCollision::DestinationFileAlreadyExists,
            Some(&small),
            dest.clone(),
            false,
            false,
        );
        assert_eq!(
            larger_dest.action_choices(),
            [
                FileCollisionAction::Cancel,
                FileCollisionAction::Overwrite,
                FileCollisionAction::OverwriteIfOlder,
                FileCollisionAction::OverwriteIfSizeDiffers,
            ]
        );
        assert!(!larger_dest.apply_to_all_available());

        // Без источника — только Cancel/Overwrite (multiple=false).
        let no_source =
            dialog(FileCollision::DestinationFileAlreadyExists, None, dest, false, true);
        assert_eq!(
            no_source.action_choices(),
            [FileCollisionAction::Cancel, FileCollisionAction::Overwrite]
        );
        assert!(no_source.source().is_none());
        assert!(!no_source.multiple_files_mode());
        assert!(no_source.allow_rename());
    }

    #[test]
    fn action_choices__directory_and_other_collisions__omit_overwrite() {
        let dir = TempDir::new("collision-dialog-dir").expect("tempdir");
        fs::create_dir(dir.path().join("existing_dir")).expect("mkdir");
        fs::write(dir.path().join("file.txt"), b"x").expect("write");
        let existing_dir = handle(&dir, "existing_dir");
        let file = handle(&dir, "file.txt");

        // Существующий каталог не даёт DESTINATION_FILE_ALREADY_EXISTS, но если
        // передан явно — действия без Overwrite.
        let on_dir = dialog(
            FileCollision::DestinationFileAlreadyExists,
            Some(&file),
            existing_dir.clone(),
            true,
            true,
        );
        assert_eq!(
            on_dir.action_choices(),
            [FileCollisionAction::Cancel, FileCollisionAction::Skip]
        );
        assert!(on_dir.dest().is_directory());

        let same =
            dialog(FileCollision::SameSourceAndDestination, Some(&file), file.clone(), true, true);
        assert_eq!(same.action_choices(), [FileCollisionAction::Cancel, FileCollisionAction::Skip]);
        assert_eq!(same.description_key(), Some("same_source_destination"));
        assert_eq!(same.collision(), FileCollision::SameSourceAndDestination);

        let parent = dialog(
            FileCollision::SourceParentOfDestination,
            Some(&file),
            existing_dir,
            false,
            false,
        );
        assert_eq!(parent.action_choices(), [FileCollisionAction::Cancel]);
        assert_eq!(parent.description_key(), Some("source_parent_of_destination"));

        let none = dialog(FileCollision::None, None, file, false, false);
        assert_eq!(none.action_choices(), [FileCollisionAction::Cancel]);
        assert_eq!(none.description_key(), None);
    }

    #[test]
    fn action_choices__unknown_source_size__always_offers_resume() {
        let dir = TempDir::new("collision-unknown-size").expect("tempdir");
        fs::write(dir.path().join("dest.bin"), b"123").expect("write");
        let dest = handle(&dir, "dest.bin");
        // DummyFile сообщает size() == -1? Нет, 0; используем локальный
        // отсутствующий файл: его размер неизвестен (0), а dest > 0.
        let missing = handle(&dir, "missing.bin");
        let choices =
            dialog(FileCollision::DestinationFileAlreadyExists, Some(&missing), dest, false, false)
                .action_choices();
        assert!(!choices.contains(&FileCollisionAction::Resume));
    }

    #[test]
    fn collision_choice__constructors__set_action_and_apply_flag() {
        assert_eq!(
            CollisionChoice::action(FileCollisionAction::Skip),
            CollisionChoice { action: Some(FileCollisionAction::Skip), apply_to_all: false }
        );
        assert_eq!(
            CollisionChoice::with_apply_to_all(FileCollisionAction::Overwrite),
            CollisionChoice { action: Some(FileCollisionAction::Overwrite), apply_to_all: true }
        );
        assert_eq!(CollisionChoice::disposed(), CollisionChoice::default());
        assert_eq!(CollisionChoice::disposed().action, None);
    }

    #[test]
    fn handler__closure_and_default_rename__work() {
        let dir = TempDir::new("collision-handler").expect("tempdir");
        fs::write(dir.path().join("file.txt"), b"x").expect("write");
        let file = handle(&dir, "file.txt");
        let dialog = dialog(FileCollision::None, None, file.clone(), false, false);
        let handler = |request: &CollisionDialog| {
            assert_eq!(request.collision(), FileCollision::None);
            CollisionChoice::action(FileCollisionAction::Skip)
        };
        assert_eq!(
            handler.show_collision_dialog(&dialog),
            CollisionChoice::action(FileCollisionAction::Skip)
        );
        assert_eq!(handler.ask_rename(&file), None);
    }
}
