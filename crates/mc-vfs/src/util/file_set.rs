//! Набор файлов с базовым каталогом (`FileSet` Java-оригинала).
//!
//! В Java `FileSet` — `Vector<AbstractFile>` с необязательным базовым
//! каталогом [`FileSet::base_folder`]. В Rust это простая обёртка над
//! `Vec<FileHandle>`; доступ по индексу и итерация — через `Deref` на срез.
//!
//! Отличия от Java-оригинала:
//!
//! - конструктор с начальной ёмкостью не портирован (в Java это оптимизация
//!   `Vector`, в Rust ёмкость задаётся `Vec::with_capacity` при необходимости);
//! - `addAll(AbstractFile[])` принимает срез: `null`-массив в Rust
//!   отсутствует, пустой срез — no-op.

use std::ops::Deref;

use crate::file::FileHandle;

/// Набор файлов с необязательным базовым каталогом (`FileSet`).
#[derive(Debug, Clone, Default)]
pub struct FileSet {
    base_folder: Option<FileHandle>,
    files: Vec<FileHandle>,
}

impl FileSet {
    /// Создаёт пустой набор с базовым каталогом (`FileSet(AbstractFile)`).
    #[must_use]
    pub const fn new(base_folder: Option<FileHandle>) -> Self {
        Self { base_folder, files: Vec::new() }
    }

    /// Создаёт набор с базовым каталогом и одним файлом
    /// (`FileSet(AbstractFile, AbstractFile)`).
    #[must_use]
    pub fn from_file(base_folder: Option<FileHandle>, file: FileHandle) -> Self {
        Self { base_folder, files: vec![file] }
    }

    /// Базовый каталог набора (`getBaseFolder`), если задан.
    #[must_use]
    pub const fn base_folder(&self) -> Option<&FileHandle> {
        self.base_folder.as_ref()
    }

    /// Файлы набора в порядке добавления.
    #[must_use]
    pub fn files(&self) -> &[FileHandle] {
        &self.files
    }

    /// Добавляет файл в набор.
    pub fn push(&mut self, file: FileHandle) {
        self.files.push(file);
    }

    /// Добавляет все файлы из среза (`addAll(AbstractFile[])`).
    pub fn add_all(&mut self, files: &[FileHandle]) {
        self.files.extend_from_slice(files);
    }

    /// Число файлов в наборе.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.files.len()
    }

    /// Пуст ли набор.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

impl Deref for FileSet {
    type Target = [FileHandle];

    fn deref(&self) -> &Self::Target {
        &self.files
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::DummyFile;
    use crate::file_url::FileUrl;
    use crate::scheme::SchemeRegistry;
    use std::sync::Arc;

    fn handle(path: &str) -> FileHandle {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(&format!("ftp://host{path}"), &registry).expect("url");
        FileHandle::new(Arc::new(DummyFile::new(url)))
    }

    #[test]
    fn new__base_folder__creates_empty_set() {
        let base = handle("/base");
        let set = FileSet::new(Some(base));
        assert_eq!(set.base_folder().map(|file| file.name()), Some("base"));
        assert!(set.is_empty());
        assert_eq!(set.len(), 0);
        let no_base = FileSet::new(None);
        assert!(no_base.base_folder().is_none());
        assert!(FileSet::default().is_empty());
    }

    #[test]
    fn from_file__file__creates_single_element_set() {
        let base = handle("/base");
        let file = handle("/base/a.txt");
        let set = FileSet::from_file(Some(base), file);
        assert_eq!(set.len(), 1);
        assert_eq!(set.files()[0].name(), "a.txt");
        assert_eq!(set[0].name(), "a.txt");
    }

    #[test]
    fn push_and_add_all__files__appends_in_order() {
        let mut set = FileSet::new(None);
        let first = handle("/a");
        let second = handle("/b");
        let third = handle("/c");
        set.push(first);
        set.add_all(&[second, third]);
        set.add_all(&[]);
        let names: Vec<&str> = set.iter().map(|file| file.name()).collect();
        assert_eq!(names, ["a", "b", "c"]);
        assert_eq!(set.len(), 3);
        assert!(!set.is_empty());
        assert_eq!(set.files().len(), 3);
    }
}
