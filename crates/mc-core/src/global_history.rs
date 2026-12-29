//! Глобальная история посещённых локаций (`GlobalLocationHistory`).
//!
//! В Java это статический синглтон-слушатель `LocationListener`, который сам
//! восстанавливает историю из `MuSnapshot` в конструкторе. В Rust нет
//! глобального состояния: [`GlobalLocationHistory`] — клонируемый хендл,
//! восстановление из снимка выполняет явный [`GlobalLocationHistory::restore`]
//! (запись истории в снимок — `mc-snapshot`, этап 8.8), а подписку на
//! [`LocationManager`](crate::LocationManager) делает вызывающий код.
//!
//! Поведение как в Java: `LinkedHashSet` (порядок вставки без дубликатов),
//! повторно посещённая локация переставляется в конец, ёмкость
//! [`MAX_CAPACITY`] = 100 (вытесняется самая старая), `history()` возвращает
//! копию списка. Восстановление из снимка ёмкость не ограничивает (как и
//! конструктор Java).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mc_vfs::{FileUrl, SchemeRegistry};

use crate::location::{LocationEvent, LocationListener};

/// Максимальное число локаций в истории (`MAX_CAPACITY`).
pub const MAX_CAPACITY: usize = 100;

#[derive(Debug, Default)]
struct HistoryState {
    locations: Vec<FileUrl>,
}

#[derive(Debug, Default)]
struct GlobalHistoryInner {
    state: Mutex<HistoryState>,
}

/// Глобальная история локаций (`GlobalLocationHistory`).
///
/// Клонируемые хендлы разделяют состояние.
#[derive(Debug, Clone, Default)]
pub struct GlobalLocationHistory {
    inner: Arc<GlobalHistoryInner>,
}

impl GlobalLocationHistory {
    /// Создаёт пустую историю.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock_state(&self) -> MutexGuard<'_, HistoryState> {
        self.inner.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Восстанавливает историю из снимка (`recent_locations.count` и
    /// `recent_locations.location-<i>` в `MuSnapshot`).
    ///
    /// `None` соответствует отсутствующей переменной снимка, неразбираемая
    /// локация пропускается; дубликаты сохраняют первую позицию (семантика
    /// `Set.add`). Ёмкость не ограничивается — как в конструкторе Java.
    pub fn restore(&self, snapshot_locations: &[Option<String>], registry: &SchemeRegistry) {
        let mut state = self.lock_state();
        for location in snapshot_locations.iter().flatten() {
            if let Ok(url) = FileUrl::parse(location, registry)
                && !state.locations.contains(&url)
            {
                state.locations.push(url);
            }
        }
    }

    /// Все отслеживаемые локации в порядке вставки (`getHistory` возвращает
    /// копию; последняя посещённая локация — в конце списка).
    #[must_use]
    pub fn history(&self) -> Vec<FileUrl> {
        self.lock_state().locations.clone()
    }

    /// Есть ли локация в истории (`contains`).
    #[must_use]
    pub fn contains(&self, folder_url: &FileUrl) -> bool {
        self.lock_state().locations.contains(folder_url)
    }

    /// Обрабатывает смену локации (`locationChanged`).
    pub fn location_changed(&self, event: &LocationEvent) {
        let url = event.folder_url().clone();
        let mut state = self.lock_state();
        let already_exists =
            state.locations.iter().position(|existing| *existing == url).is_some_and(|position| {
                state.locations.remove(position);
                true
            });
        if !already_exists && state.locations.len() == MAX_CAPACITY {
            state.locations.remove(0);
        }
        state.locations.push(url);
    }
}

impl LocationListener for GlobalLocationHistory {
    fn location_changed(&self, event: &LocationEvent) {
        Self::location_changed(self, event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_vfs_local::LocalProtocolProvider;

    fn registry() -> SchemeRegistry {
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        LocalProtocolProvider::register(&mut registry);
        registry
    }

    fn url(location: &str) -> FileUrl {
        FileUrl::parse(location, &registry()).expect("url")
    }

    fn changed(history: &GlobalLocationHistory, location: &str) {
        history.location_changed(&LocationEvent::new(url(location)));
    }

    fn urls(history: &GlobalLocationHistory) -> Vec<String> {
        history.history().iter().map(ToString::to_string).collect()
    }

    #[test]
    fn new__empty__no_locations() {
        let history = GlobalLocationHistory::new();
        assert_eq!(history.history().len(), 0);
        assert!(!history.contains(&url("file:///a")));
    }

    #[test]
    fn location_changed__sequence__keeps_insertion_order_and_moves_revisited_to_end() {
        let history = GlobalLocationHistory::new();
        changed(&history, "file:///a/");
        changed(&history, "file:///b/");
        changed(&history, "file:///a/");
        changed(&history, "file:///c/");
        assert_eq!(urls(&history), vec!["file:///b/", "file:///a/", "file:///c/"]);
        assert!(history.contains(&url("file:///b/")));
        assert!(!history.contains(&url("file:///z/")));
    }

    #[test]
    fn location_changed__capacity_reached__evicts_oldest() {
        let history = GlobalLocationHistory::new();
        for index in 0..105 {
            changed(&history, &format!("file:///loc-{index}/"));
        }
        let stored = history.history();
        assert_eq!(stored.len(), MAX_CAPACITY);
        assert_eq!(stored[0].to_string(), "file:///loc-5/");
        assert_eq!(stored[MAX_CAPACITY - 1].to_string(), "file:///loc-104/");
        assert!(!history.contains(&url("file:///loc-4/")));
        assert!(history.contains(&url("file:///loc-5/")));
        // Повтор уже после вытеснения снова вытесняет самую старую запись.
        changed(&history, "file:///loc-5/");
        let stored = history.history();
        assert_eq!(stored.len(), MAX_CAPACITY);
        assert_eq!(stored[0].to_string(), "file:///loc-6/");
        assert_eq!(stored[MAX_CAPACITY - 1].to_string(), "file:///loc-5/");
    }

    #[test]
    fn history__returned_copy__mutation_does_not_affect_history() {
        let history = GlobalLocationHistory::new();
        changed(&history, "file:///a/");
        let mut copy = history.history();
        copy.clear();
        assert_eq!(copy.len(), 0);
        assert_eq!(urls(&history), vec!["file:///a/"]);
    }

    #[test]
    fn restore__snapshot_entries__skips_missing_invalid_and_duplicates() {
        let history = GlobalLocationHistory::new();
        let entries = vec![
            Some("file:///a/".to_owned()),
            None,
            Some("not a url".to_owned()),
            Some("file:///b/".to_owned()),
            Some("file:///a/".to_owned()),
        ];
        history.restore(&entries, &registry());
        assert_eq!(urls(&history), vec!["file:///a/", "file:///b/"]);
    }

    #[test]
    fn restore__more_than_capacity__no_eviction_like_java_constructor() {
        let history = GlobalLocationHistory::new();
        let entries: Vec<Option<String>> =
            (0..102).map(|index| Some(format!("file:///r-{index}/"))).collect();
        history.restore(&entries, &registry());
        assert_eq!(history.history().len(), 102);
    }

    #[test]
    fn listener__location_changed_event__records_location() {
        let history = GlobalLocationHistory::new();
        let listener: Arc<dyn LocationListener> = Arc::new(history.clone());
        listener.location_changed(&LocationEvent::new(url("file:///via-listener/")));
        assert!(history.contains(&url("file:///via-listener/")));
    }
}
