//! Контекст выполнения команды: выбранные файлы, базовый каталог и `cwd`.
//!
//! В Java `Command.getTokens` берёт файлы из `FileSet` (выделение в активной
//! панели), а `$j` читает `System.getProperty("user.dir")`; `ProcessRunner`
//! получает базовый каталог отдельным аргументом. В порте всё это собрано в
//! [`CommandContext`], который передаётся явно (без глобального состояния и
//! чтения окружения).

use mc_vfs::{FileHandle, FileSet};

/// Контекст выполнения команды.
#[derive(Debug, Clone)]
pub struct CommandContext {
    files: FileSet,
    cwd: String,
}

impl CommandContext {
    /// Создаёт пустой контекст (нет выбранных файлов) с каталогом `cwd` для
    /// подстановки `$j`.
    #[must_use]
    pub fn new(cwd: impl Into<String>) -> Self {
        Self { files: FileSet::new(None), cwd: cwd.into() }
    }

    /// Создаёт контекст с готовым набором файлов (`FileSet`: файлы и базовый
    /// каталог).
    #[must_use]
    pub fn with_file_set(cwd: impl Into<String>, files: FileSet) -> Self {
        Self { files, cwd: cwd.into() }
    }

    /// Создаёт контекст с одним файлом: он же выбранный файл и базовый
    /// каталог (как `CommandOpen`: `ProcessRunner` получает файл как
    /// `currentDirectory`).
    #[must_use]
    pub fn with_file(cwd: impl Into<String>, file: &FileHandle) -> Self {
        Self { files: FileSet::from_file(Some(file.clone()), file.clone()), cwd: cwd.into() }
    }

    /// Каталог для подстановки `$j` (`user.dir` в Java).
    #[must_use]
    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    /// Набор выбранных файлов с базовым каталогом.
    #[must_use]
    pub const fn files(&self) -> &FileSet {
        &self.files
    }

    /// Выбранные файлы без базового каталога.
    #[must_use]
    pub fn selected_files(&self) -> &[FileHandle] {
        self.files.files()
    }

    /// Базовый каталог выбранных файлов (`FileSet.getBaseFolder`).
    #[must_use]
    pub const fn base_folder(&self) -> Option<&FileHandle> {
        self.files.base_folder()
    }

    /// Есть ли выбранные файлы.
    #[must_use]
    pub const fn has_selected_files(&self) -> bool {
        !self.files.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_vfs::{DummyFile, FileUrl, SchemeRegistry};
    use std::sync::Arc;

    fn dummy(location: &str) -> FileHandle {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(location, &registry).expect("url");
        FileHandle::new(Arc::new(DummyFile::new(url)))
    }

    #[test]
    fn new__empty_context__has_no_files_and_keeps_cwd() {
        let context = CommandContext::new("/cwd");
        assert_eq!(context.cwd(), "/cwd");
        assert_eq!(context.selected_files().len(), 0);
        assert!(context.base_folder().is_none());
        assert!(!context.has_selected_files());
        assert!(context.files().is_empty());
    }

    #[test]
    fn with_file__single_file__is_selection_and_base_folder() {
        let file = dummy("unknown://host/dir/a.txt");
        let context = CommandContext::with_file("/cwd", &file);
        assert_eq!(context.cwd(), "/cwd");
        assert!(context.has_selected_files());
        assert_eq!(context.selected_files().len(), 1);
        assert_eq!(context.selected_files()[0].name(), "a.txt");
        assert_eq!(context.base_folder().map(|folder| folder.name()), Some("a.txt"));
    }

    #[test]
    fn with_file_set__files_and_base__stored() {
        let base = dummy("unknown://host/dir");
        let first = dummy("unknown://host/dir/a.txt");
        let second = dummy("unknown://host/dir/b.txt");
        let mut set = FileSet::new(Some(base));
        set.add_all(&[first, second]);
        let context = CommandContext::with_file_set("/cwd", set);
        assert_eq!(context.selected_files().len(), 2);
        assert_eq!(context.base_folder().map(|folder| folder.name()), Some("dir"));
        assert_eq!(context.cwd(), "/cwd");
    }
}
