//! История посещённых локаций вкладки/панели (`LocalLocationHistory`).
//!
//! В Java класс держит ссылку на `FolderPanel` и вызывает
//! `folderPanel.tryChangeCurrentFolder(url)` из `goBack`/`goForward`; в Rust
//! переход выполняет явный [`LocationChanger`], а фабрика файлов берётся из
//! `Arc<SchemeRegistry>`, переданного в конструктор.
//!
//! Поведение как в Java: ёмкость [`HISTORY_CAPACITY`] = 100 (вытесняется самый
//! старый элемент, индекс сдвигается), повтор текущей локации не добавляется
//! (сравнение `FileURL.equals(other, false, false)` — без credentials,
//! properties и завершающего разделителя), `go_back`/`go_forward` двигают
//! индекс до запуска смены каталога (при отмене смены индекс остаётся
//! сдвинутым, как в Java), `last_recallable_folder` обновляется только для
//! существующего локального каталога, не являющегося съёмным диском
//! (`LocalFile.guessRemovableDrive`).
//!
//! Отличие от Java: `go_back` на пустой истории возвращает `None` вместо
//! `ArrayIndexOutOfBoundsException` (`history.get(--historyIndex)` при
//! `historyIndex == -1`).

use std::sync::Arc;

use mc_vfs::{FileUrl, SchemeRegistry};
use mc_vfs_local::LocalFile;

use crate::change_folder::ChangeFolderThread;
use crate::location_changer::LocationChanger;

/// Максимальное число элементов истории (`HISTORY_CAPACITY`).
pub const HISTORY_CAPACITY: usize = 100;

/// История посещённых локаций панели (`LocalLocationHistory`).
#[derive(Clone)]
pub struct LocalLocationHistory {
    registry: Arc<SchemeRegistry>,
    history: Vec<FileUrl>,
    history_index: i32,
    last_recallable_folder: Option<String>,
}

impl LocalLocationHistory {
    /// Создаёт пустую историю; `registry` разрешает локальные пути при
    /// проверке `last_recallable_folder`.
    #[must_use]
    pub const fn new(registry: Arc<SchemeRegistry>) -> Self {
        Self { registry, history: Vec::new(), history_index: -1, last_recallable_folder: None }
    }

    fn len_i32(&self) -> i32 {
        i32::try_from(self.history.len()).unwrap_or(i32::MAX)
    }

    /// Добавляет локацию в историю (`tryToAddToHistory`): повтор текущей
    /// локации не добавляется, но `last_recallable_folder` пересчитывается
    /// всегда.
    pub fn try_to_add_to_history(&mut self, folder_url: &FileUrl) {
        let same_as_current = usize::try_from(self.history_index)
            .ok()
            .and_then(|index| self.history.get(index))
            .is_some_and(|previous| folder_url.equals_with(previous, false, false));
        if !same_as_current {
            self.add_to_history(folder_url.clone());
        }
        self.update_last_recallable_folder(folder_url);
    }

    fn add_to_history(&mut self, folder_url: FileUrl) {
        self.history_index += 1;
        // Java-цикл `for (i = historyIndex; i < historySize; i++) remove(historyIndex)`
        // удаляет «будущие» элементы — то же, что truncate.
        if let Ok(index) = usize::try_from(self.history_index) {
            self.history.truncate(index);
        }
        if self.history.len() >= HISTORY_CAPACITY {
            self.history.remove(0);
            self.history_index -= 1;
        }
        self.history.push(folder_url);
    }

    fn update_last_recallable_folder(&mut self, folder_url: &FileUrl) {
        if folder_url.scheme() != mc_vfs::protocol::FILE {
            return;
        }
        let Ok(folder) = self.registry.get_file(folder_url) else {
            return;
        };
        if !folder.is_directory() || !folder.as_any().is::<LocalFile>() {
            return;
        }
        let removable = folder.root().is_ok_and(|root| {
            root.ancestor_of::<LocalFile>().is_some_and(|local| {
                local
                    .as_any()
                    .downcast_ref::<LocalFile>()
                    .is_some_and(LocalFile::guess_removable_drive)
            })
        });
        if !removable {
            self.last_recallable_folder = Some(folder.absolute_path());
        }
    }

    /// Сдвигает индекс на предыдущую локацию и возвращает её URL (`goBack`
    /// без смены каталога — для хостов без [`LocationChanger`]).
    pub fn step_back(&mut self) -> Option<FileUrl> {
        if self.history_index == 0 {
            return None;
        }
        let next_index = self.history_index - 1;
        let index = usize::try_from(next_index).ok()?;
        let url = self.history.get(index)?.clone();
        self.history_index = next_index;
        Some(url)
    }

    /// Сдвигает индекс на следующую локацию и возвращает её URL (`goForward`
    /// без смены каталога).
    pub fn step_forward(&mut self) -> Option<FileUrl> {
        if !self.has_forward_folder() {
            return None;
        }
        let next_index = self.history_index + 1;
        let index = usize::try_from(next_index).ok()?;
        let url = self.history.get(index)?.clone();
        self.history_index = next_index;
        Some(url)
    }

    /// Переходит к предыдущей локации истории (`goBack`): сдвигает индекс и
    /// запускает смену каталога; без предыдущей локации ничего не делает.
    pub fn go_back(&mut self, changer: &LocationChanger) -> Option<ChangeFolderThread> {
        let url = self.step_back()?;
        changer.try_change_current_folder_url_resolved(&url)
    }

    /// Переходит к следующей локации истории (`goForward`); без следующей
    /// локации ничего не делает.
    pub fn go_forward(&mut self, changer: &LocationChanger) -> Option<ChangeFolderThread> {
        let url = self.step_forward()?;
        changer.try_change_current_folder_url_resolved(&url)
    }

    /// Есть ли локация «назад» (`hasBackFolder`).
    #[must_use]
    pub const fn has_back_folder(&self) -> bool {
        self.history_index > 0
    }

    /// Есть ли локация «вперёд» (`hasForwardFolder`).
    #[must_use]
    pub fn has_forward_folder(&self) -> bool {
        self.history_index != self.len_i32() - 1
    }

    /// Локации «назад», недавние первыми (`getBackFolders`).
    #[must_use]
    pub fn back_folders(&self) -> Vec<FileUrl> {
        if !self.has_back_folder() {
            return Vec::new();
        }
        let index = usize::try_from(self.history_index).unwrap_or(0);
        self.history[..index].iter().rev().cloned().collect()
    }

    /// Локации «вперёд», недавние первыми (`getForwardFolders`).
    #[must_use]
    pub fn forward_folders(&self) -> Vec<FileUrl> {
        if !self.has_forward_folder() {
            return Vec::new();
        }
        let start = usize::try_from(self.history_index + 1).unwrap_or(0);
        self.history.get(start..).map(<[FileUrl]>::to_vec).unwrap_or_default()
    }

    /// Содержит ли история локацию (`historyContains`).
    #[must_use]
    pub fn history_contains(&self, folder_url: &FileUrl) -> bool {
        self.history.contains(folder_url)
    }

    /// Последний посещённый локальный каталог, который можно запомнить при
    /// следующем запуске (`getLastRecallableFolder`).
    #[must_use]
    pub fn last_recallable_folder(&self) -> Option<&str> {
        self.last_recallable_folder.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{FakeClock, TestEnv};
    use mc_testkit::TempDir;
    use mc_vfs::{FileError, FileHandle, ProtocolProvider};

    fn env() -> TestEnv {
        TestEnv::new(Arc::new(FakeClock::new(1_000)))
    }

    /// Провайдер схемы `file`, возвращающий `CachedFile` над локальным
    /// каталогом: каталог есть, но это не `LocalFile`.
    struct CachedDirProvider;

    impl ProtocolProvider for CachedDirProvider {
        fn get_file(&self, url: FileUrl) -> Result<FileHandle, FileError> {
            let mut local_registry = SchemeRegistry::with_builtin_handlers("");
            mc_vfs_local::LocalProtocolProvider::register(&mut local_registry);
            let local = local_registry.get_file(&url)?;
            Ok(FileHandle::new(Arc::new(mc_vfs::CachedFile::new(local, false))))
        }
    }

    fn urls(items: &[FileUrl]) -> Vec<String> {
        items.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn new__empty__no_back_forward_or_recallable() {
        let env = env();
        let history = LocalLocationHistory::new(Arc::clone(&env.registry));
        assert!(!history.has_back_folder());
        assert!(!history.has_forward_folder());
        assert_eq!(history.back_folders().len(), 0);
        assert_eq!(history.forward_folders().len(), 0);
        assert!(history.last_recallable_folder().is_none());
        assert!(!history.history_contains(&env.url("file:///a/")));
    }

    #[test]
    fn try_to_add_to_history__duplicates_and_equivalents__not_added() {
        let env = env();
        let mut history = LocalLocationHistory::new(Arc::clone(&env.registry));
        let a = env.url("file:///a/");
        history.try_to_add_to_history(&a);
        // Тот же URL с завершающим разделителем и без — equals(other, false, false).
        history.try_to_add_to_history(&env.url("file:///a"));
        history.try_to_add_to_history(&env.url("file:///a/"));
        assert!(!history.has_back_folder());
        assert_eq!(history.back_folders().len(), 0);
        // Другой URL — добавляется.
        history.try_to_add_to_history(&env.url("file:///b/"));
        assert!(history.has_back_folder());
        assert_eq!(urls(&history.back_folders()), vec!["file:///a/".to_owned()]);
    }

    #[test]
    fn try_to_add_to_history__credentials_and_properties__ignored_in_comparison() {
        let env = env();
        let mut history = LocalLocationHistory::new(Arc::clone(&env.registry));
        let a = env.url("ftp://host/dir/");
        history.try_to_add_to_history(&a);
        let mut with_credentials = env.url("ftp://host/dir/");
        with_credentials.set_credentials(Some(mc_vfs::Credentials::new("u", "p")));
        history.try_to_add_to_history(&with_credentials);
        assert!(!history.has_back_folder());
    }

    #[test]
    fn back_folders__newest_first__order() {
        let env = env();
        let mut history = LocalLocationHistory::new(Arc::clone(&env.registry));
        for name in ["a", "b", "c"] {
            history.try_to_add_to_history(&env.url(&format!("file:///{name}/")));
        }
        assert_eq!(
            urls(&history.back_folders()),
            vec!["file:///b/".to_owned(), "file:///a/".to_owned()]
        );
        assert_eq!(history.forward_folders().len(), 0);
    }

    #[test]
    fn add_to_history__capacity_reached__evicts_oldest() {
        let env = env();
        let mut history = LocalLocationHistory::new(Arc::clone(&env.registry));
        for index in 0..105 {
            history.try_to_add_to_history(&env.url(&format!("file:///cap/{index}/")));
        }
        assert_eq!(history.back_folders().len(), HISTORY_CAPACITY - 1);
        assert_eq!(history.back_folders()[HISTORY_CAPACITY - 2].to_string(), "file:///cap/5/");
        assert!(!history.history_contains(&env.url("file:///cap/4/")));
        assert!(history.history_contains(&env.url("file:///cap/5/")));
    }

    #[test]
    fn go_back_and_forward__real_directories__change_current_folder() {
        let env = env();
        let dir_a = TempDir::new("core-history-a").expect("temp dir");
        let dir_b = TempDir::new("core-history-b").expect("temp dir");
        let url_a = env.url(&dir_a.path().to_string_lossy());
        let url_b = env.url(&dir_b.path().to_string_lossy());
        let mut history = LocalLocationHistory::new(Arc::clone(&env.registry));
        history.try_to_add_to_history(&url_a);
        history.try_to_add_to_history(&url_b);
        assert!(history.has_back_folder());
        assert!(!history.has_forward_folder());
        assert!(history.go_back(&env.changer).is_some());
        env.wait_folder_change();
        assert!(!history.has_back_folder());
        assert!(history.has_forward_folder());
        assert_eq!(urls(&history.forward_folders()), vec![url_b.to_string()]);
        assert_eq!(env.location_manager.current_folder().expect("current").url(), &url_a);
        assert!(history.go_forward(&env.changer).is_some());
        env.wait_folder_change();
        assert!(history.has_back_folder());
        assert!(!history.has_forward_folder());
        assert_eq!(env.location_manager.current_folder().expect("current").url(), &url_b);
    }

    #[test]
    fn go_back__first_entry_or_empty__none() {
        let env = env();
        let mut history = LocalLocationHistory::new(Arc::clone(&env.registry));
        // Пустая история: в Java был бы ArrayIndexOutOfBoundsException.
        assert!(history.go_back(&env.changer).is_none());
        history.try_to_add_to_history(&env.url("file:///only/"));
        assert!(history.go_back(&env.changer).is_none());
        assert!(!env.changer.is_folder_changing());
    }

    #[test]
    fn go_forward__last_entry__none() {
        let env = env();
        let mut history = LocalLocationHistory::new(Arc::clone(&env.registry));
        assert!(history.go_forward(&env.changer).is_none());
        history.try_to_add_to_history(&env.url("file:///only/"));
        assert!(history.go_forward(&env.changer).is_none());
    }

    #[test]
    fn step_back_and_forward__moves_index_without_changer() {
        let env = env();
        let mut history = LocalLocationHistory::new(Arc::clone(&env.registry));
        history.try_to_add_to_history(&env.url("file:///a/"));
        history.try_to_add_to_history(&env.url("file:///b/"));
        history.try_to_add_to_history(&env.url("file:///c/"));
        assert_eq!(history.step_back().map(|url| url.to_string()), Some("file:///b/".to_owned()));
        assert_eq!(history.step_back().map(|url| url.to_string()), Some("file:///a/".to_owned()));
        assert!(history.step_back().is_none());
        assert!(history.has_forward_folder());
        assert_eq!(
            history.step_forward().map(|url| url.to_string()),
            Some("file:///b/".to_owned())
        );
        assert_eq!(
            history.step_forward().map(|url| url.to_string()),
            Some("file:///c/".to_owned())
        );
        assert!(history.step_forward().is_none());
        assert!(!history.has_forward_folder());
    }

    #[test]
    fn clone__history__independent_copy() {
        let env = env();
        let mut history = LocalLocationHistory::new(Arc::clone(&env.registry));
        history.try_to_add_to_history(&env.url("file:///a/"));
        let copy = history.clone();
        assert_eq!(copy.back_folders().len(), 0);
        history.try_to_add_to_history(&env.url("file:///b/"));
        assert_eq!(copy.back_folders().len(), 0);
        assert_eq!(history.back_folders().len(), 1);
    }

    #[test]
    fn add_after_go_back__forward_history_truncated() {
        let env = env();
        let mut history = LocalLocationHistory::new(Arc::clone(&env.registry));
        let dir_a = TempDir::new("core-history-trunc-a").expect("temp dir");
        let dir_b = TempDir::new("core-history-trunc-b").expect("temp dir");
        let url_a = env.url(&dir_a.path().to_string_lossy());
        let url_b = env.url(&dir_b.path().to_string_lossy());
        history.try_to_add_to_history(&url_a);
        history.try_to_add_to_history(&url_b);
        history.go_back(&env.changer).expect("thread");
        env.wait_folder_change();
        assert!(history.has_forward_folder());
        let dir_c = TempDir::new("core-history-trunc-c").expect("temp dir");
        let url_c = env.url(&dir_c.path().to_string_lossy());
        history.try_to_add_to_history(&url_c);
        assert!(!history.has_forward_folder());
        assert_eq!(history.forward_folders().len(), 0);
        assert!(!history.history_contains(&url_b));
        assert!(history.history_contains(&url_c));
        assert!(history.has_back_folder());
    }

    #[test]
    fn last_recallable_folder__local_directory__updated() {
        let env = env();
        let dir = TempDir::new("core-history-recall").expect("temp dir");
        let work = dir.path().join("work");
        std::fs::create_dir(&work).expect("work dir");
        std::fs::write(work.join("file.txt"), "x").expect("file");
        let mut history = LocalLocationHistory::new(Arc::clone(&env.registry));
        history.try_to_add_to_history(&env.url("ftp://host/dir/"));
        assert!(history.last_recallable_folder().is_none());
        history.try_to_add_to_history(&env.url("file:///nonexistent/dir/"));
        assert!(history.last_recallable_folder().is_none());
        history.try_to_add_to_history(&env.url(&work.to_string_lossy()));
        let expected = format!("{}/", work.to_string_lossy());
        assert_eq!(history.last_recallable_folder(), Some(expected.as_str()));
        // Обычный файл и удалённая схема не меняют запомненный каталог.
        history.try_to_add_to_history(&env.url(&work.join("file.txt").to_string_lossy()));
        history.try_to_add_to_history(&env.url("ftp://host/dir/"));
        history.try_to_add_to_history(&env.url("file:///nonexistent/dir/"));
        assert_eq!(history.last_recallable_folder(), Some(expected.as_str()));
    }

    #[test]
    fn last_recallable_folder__unresolvable_and_foreign_file__ignored() {
        // Реестр без провайдера схемы file: ошибка фабрики игнорируется.
        let bare = Arc::new(SchemeRegistry::with_builtin_handlers(""));
        let url = FileUrl::parse("file:///dir/", &bare).expect("url");
        let mut history = LocalLocationHistory::new(Arc::clone(&bare));
        history.try_to_add_to_history(&url);
        assert!(history.last_recallable_folder().is_none());

        // Провайдер схемы file, возвращающий CachedFile над локальным
        // каталогом: каталог есть, но это не LocalFile.
        let mut wrapped = SchemeRegistry::with_builtin_handlers("");
        mc_vfs_local::LocalProtocolProvider::register(&mut wrapped);
        wrapped.register_protocol("file", Arc::new(CachedDirProvider));
        let registry = Arc::new(wrapped);
        let url = FileUrl::parse("file:///cue/", &registry).expect("url");
        let mut history = LocalLocationHistory::new(Arc::clone(&registry));
        history.try_to_add_to_history(&url);
        assert!(history.last_recallable_folder().is_none());
    }
}
