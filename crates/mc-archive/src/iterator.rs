//! Итератор записей архива (`ArchiveEntryIterator` Java-оригинала).
//!
//! Как и в Java, у итератора нет `hasNext`: некоторые потоковые форматы
//! (tar) узнают о следующей записи только после чтения предыдущей. Ошибки
//! ввода-вывода возвращаются как [`ArchiveError`]; `close` позволяет
//! освободить ресурсы и сообщить об ошибке закрытия (в Rust ресурсы также
//! освобождаются при `Drop`).

use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;

/// Итератор записей архива (`ArchiveEntryIterator` Java-оригинала).
pub trait ArchiveEntryIterator: Send {
    /// Возвращает следующую запись или `None`, если записи кончились
    /// (`nextEntry`).
    ///
    /// # Errors
    ///
    /// Ошибка чтения/разбора архива.
    fn next_entry(&mut self) -> Result<Option<ArchiveEntry>, ArchiveError>;

    /// Закрывает итератор и освобождает ресурсы (`close`); по умолчанию
    /// ничего не делает.
    ///
    /// # Errors
    ///
    /// Ошибка закрытия нижележащего потока.
    fn close(&mut self) -> Result<(), ArchiveError> {
        Ok(())
    }
}

/// Итератор из одной записи (`SingleArchiveEntryIterator`).
///
/// `None` задаёт пустой итератор. После первой выдачи запись не
/// повторяется; `close` — no-op по умолчанию.
#[derive(Debug, Clone)]
pub struct SingleArchiveEntryIterator {
    entry: Option<ArchiveEntry>,
}

impl SingleArchiveEntryIterator {
    /// Создаёт итератор по одной записи (`new SingleArchiveEntryIterator(entry)`).
    #[must_use]
    pub const fn new(entry: Option<ArchiveEntry>) -> Self {
        Self { entry }
    }
}

impl ArchiveEntryIterator for SingleArchiveEntryIterator {
    fn next_entry(&mut self) -> Result<Option<ArchiveEntry>, ArchiveError> {
        Ok(self.entry.take())
    }
}

/// Обёртка над стандартным итератором записей
/// (`WrapperArchiveEntryIterator` Java-оригинала).
#[derive(Debug, Clone)]
pub struct WrapperArchiveEntryIterator<I> {
    iterator: I,
}

impl<I> WrapperArchiveEntryIterator<I> {
    /// Создаёт обёртку над `iterator`.
    pub const fn new(iterator: I) -> Self {
        Self { iterator }
    }
}

impl<I> ArchiveEntryIterator for WrapperArchiveEntryIterator<I>
where
    I: Iterator<Item = ArchiveEntry> + Send,
{
    fn next_entry(&mut self) -> Result<Option<ArchiveEntry>, ArchiveError> {
        Ok(self.iterator.next())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_iterator__entry_and_none__yields_once_then_ends() {
        let entry = ArchiveEntry::new("a", false, 0, 0, true);
        let mut iterator = SingleArchiveEntryIterator::new(Some(entry.clone()));
        assert_eq!(iterator.next_entry().expect("entry").as_ref(), Some(&entry));
        assert_eq!(iterator.next_entry().expect("end"), None);
        iterator.close().expect("close");

        let mut empty = SingleArchiveEntryIterator::new(None);
        assert!(empty.next_entry().expect("end").is_none());
    }

    #[test]
    fn wrapper_iterator__vec__delegates_to_inner() {
        let entries = vec![
            ArchiveEntry::new("a/", true, 0, 0, true),
            ArchiveEntry::new("a/b", false, 0, 0, true),
        ];
        let mut iterator = WrapperArchiveEntryIterator::new(entries.into_iter());
        assert_eq!(iterator.next_entry().expect("first").expect("some").path(), "a/");
        assert_eq!(iterator.next_entry().expect("second").expect("some").path(), "a/b");
        assert!(iterator.next_entry().expect("end").is_none());
    }
}
