//! Тестовые заглушки `mc-archive` (только `cfg(test)`).

use std::collections::BTreeMap;
use std::io::{self, Cursor, Read};

use crate::archive::Archive;
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::iterator::ArchiveEntryIterator;

/// Тестовый архив в памяти.
#[derive(Debug, Default, Clone)]
pub struct TestArchive {
    entries: Vec<ArchiveEntry>,
    contents: BTreeMap<String, Vec<u8>>,
    fail_entries: bool,
    fail_close: bool,
    fail_next: bool,
    fail_open_path: Option<String>,
}

impl TestArchive {
    /// Пустой архив.
    pub fn new() -> Self {
        Self::default()
    }

    /// Добавляет запись.
    pub fn entry(mut self, entry: ArchiveEntry) -> Self {
        self.entries.push(entry);
        self
    }

    /// Задаёт содержимое записи (создаёт обычную запись, если её не было).
    pub fn content(mut self, path: &str, content: &[u8]) -> Self {
        if !self.entries.iter().any(|entry| entry.path() == path) {
            self.entries.push(ArchiveEntry::new(path, false, 0, -1, true));
        }
        self.contents.insert(path.to_owned(), content.to_vec());
        self
    }

    /// Добавляет запись-символическую ссылку с целью `target`.
    pub fn symlink(mut self, path: &str, target: &str) -> Self {
        let mut entry = ArchiveEntry::new(path, false, 0, 0, true);
        entry.set_symlink(true);
        entry.set_link_target(Some(target.to_owned()));
        self.entries.push(entry);
        self
    }

    /// Ломает `entries()`.
    pub fn fail_entries(mut self) -> Self {
        self.fail_entries = true;
        self
    }

    /// Ломает `close()` итератора.
    pub fn fail_close(mut self) -> Self {
        self.fail_close = true;
        self
    }

    /// Ломает `next_entry()` после выдачи всех записей.
    pub fn fail_next(mut self) -> Self {
        self.fail_next = true;
        self
    }

    /// Ломает `open_entry` для записи `path`.
    pub fn fail_open(mut self, path: &str) -> Self {
        self.fail_open_path = Some(path.to_owned());
        self
    }
}

struct TestEntryIterator {
    entries: std::vec::IntoIter<ArchiveEntry>,
    fail_close: bool,
    fail_next: bool,
}

impl ArchiveEntryIterator for TestEntryIterator {
    fn next_entry(&mut self) -> Result<Option<ArchiveEntry>, ArchiveError> {
        if self.fail_next {
            self.fail_next = false;
            return Err(io::Error::other("next entry failed").into());
        }
        Ok(self.entries.next())
    }

    fn close(&mut self) -> Result<(), ArchiveError> {
        if self.fail_close {
            return Err(io::Error::other("close failed").into());
        }
        Ok(())
    }
}

impl Archive for TestArchive {
    fn entries(&self) -> Result<Box<dyn ArchiveEntryIterator>, ArchiveError> {
        if self.fail_entries {
            return Err(io::Error::other("entries failed").into());
        }
        Ok(Box::new(TestEntryIterator {
            entries: self.entries.clone().into_iter(),
            fail_close: self.fail_close,
            fail_next: self.fail_next,
        }))
    }

    fn open_entry(&self, entry: &ArchiveEntry) -> Result<Box<dyn Read + Send>, ArchiveError> {
        if self.fail_open_path.as_deref() == Some(entry.path()) {
            return Err(io::Error::other("open entry failed").into());
        }
        Ok(Box::new(Cursor::new(self.contents.get(entry.path()).cloned().unwrap_or_default())))
    }
}
