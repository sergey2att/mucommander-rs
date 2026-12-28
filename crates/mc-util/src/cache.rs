//! LRU-кэш с опциональным временем жизни записей.
//!
//! Порт пары `LRUCache`/`FastLRUCache` из `commons-util/cache`: один тип
//! [`LruCache`] с ограниченной ёмкостью, вытеснением least-recently-used и
//! опциональным TTL. Счётчики hit/miss из Java-версии не портированы — в
//! оригинале они отключены (`UPDATE_CACHE_COUNTERS = false`) и всегда нулевые.
//!
//! Время передаётся внутрь явно ([`Instant`]): публичные методы берут
//! `Instant::now()`, тесты — детерминированные отметки.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::time::{Duration, Instant};

struct Entry<V> {
    value: V,
    expires_at: Option<Instant>,
}

/// LRU-кэш фиксированной ёмкости с опциональным TTL на запись.
///
/// При достижении ёмкости сначала удаляются истёкшие записи, затем —
/// least-recently-used. Истёкшая запись никогда не возвращается из [`get`].
///
/// [`get`]: LruCache::get
pub struct LruCache<K, V> {
    capacity: usize,
    entries: HashMap<K, Entry<V>>,
    /// Ключи от least-recently-used (фронт) к most-recently-used (хвост).
    order: VecDeque<K>,
    eldest_expiration: Option<Instant>,
}

impl<K, V> LruCache<K, V>
where
    K: Eq + Hash + Clone,
{
    /// Создаёт пустой кэш с максимальным числом записей `capacity`.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self { capacity, entries: HashMap::new(), order: VecDeque::new(), eldest_expiration: None }
    }

    /// Возвращает максимальное число записей в кэше.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Возвращает текущее число записей (включая ещё не вычищенные истёкшие).
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Возвращает `true`, если кэш пуст.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Возвращает значение по ключу и делает запись самой свежей.
    ///
    /// Для отсутствующей или истёкшей записи возвращает `None`; истёкшая
    /// запись при этом удаляется.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        self.get_at(key, Instant::now())
    }

    /// Вставляет запись без ограничения времени жизни.
    pub fn insert(&mut self, key: K, value: V) {
        self.insert_at(key, value, None, Instant::now());
    }

    /// Вставляет запись с временем жизни `ttl`.
    ///
    /// Если `Instant::now() + ttl` переполняет [`Instant`], запись хранится
    /// без срока истечения.
    pub fn insert_with_ttl(&mut self, key: K, value: V, ttl: Duration) {
        self.insert_at(key, value, Some(ttl), Instant::now());
    }

    /// Удаляет все записи, возвращая кэш в исходное состояние.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.eldest_expiration = None;
    }

    fn get_at(&mut self, key: &K, now: Instant) -> Option<&V> {
        self.purge_expired(now);
        if !self.entries.contains_key(key) {
            return None;
        }
        self.touch(key);
        self.entries.get(key).map(|entry| &entry.value)
    }

    fn insert_at(&mut self, key: K, value: V, ttl: Option<Duration>, now: Instant) {
        self.purge_expired(now);
        let expires_at = ttl.and_then(|ttl| now.checked_add(ttl));
        if let Some(expires_at) = expires_at {
            self.eldest_expiration =
                Some(self.eldest_expiration.map_or(expires_at, |current| current.min(expires_at)));
        }
        let existed = self.entries.insert(key.clone(), Entry { value, expires_at }).is_some();
        if existed {
            self.touch(&key);
        } else {
            self.order.push_back(key);
        }
        let excess = self.entries.len().saturating_sub(self.capacity);
        for eldest_key in self.order.drain(..excess) {
            self.entries.remove(&eldest_key);
        }
    }

    /// Удаляет все истёкшие записи, если это нужно: истёк самый старый срок
    /// или кэш заполнен (тогда освобождается место до LRU-вытеснения).
    fn purge_expired(&mut self, now: Instant) {
        let full = self.entries.len() >= self.capacity;
        let has_expired = self.eldest_expiration.is_some_and(|eldest| eldest < now);
        if !has_expired && !full {
            return;
        }
        let mut new_order = VecDeque::with_capacity(self.order.len());
        let mut eldest: Option<Instant> = None;
        while let Some(key) = self.order.pop_front() {
            let expired = self
                .entries
                .get(&key)
                .is_some_and(|entry| entry.expires_at.is_some_and(|expires_at| expires_at < now));
            if expired {
                self.entries.remove(&key);
            } else {
                if let Some(expires_at) = self.entries.get(&key).and_then(|entry| entry.expires_at)
                {
                    eldest = Some(eldest.map_or(expires_at, |current| current.min(expires_at)));
                }
                new_order.push_back(key);
            }
        }
        self.order = new_order;
        self.eldest_expiration = eldest;
    }

    fn touch(&mut self, key: &K) {
        self.order.retain(|existing| existing != key);
        self.order.push_back(key.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, millis: u64) -> Instant {
        base + Duration::from_millis(millis)
    }

    #[test]
    fn new__capacity__reported_and_empty() {
        let cache: LruCache<i32, &str> = LruCache::new(4);
        assert_eq!(cache.capacity(), 4);
        assert_eq!(cache.len(), 0);
        assert!(cache.is_empty());
    }

    #[test]
    fn insert_and_get__value__returns_reference() {
        let mut cache = LruCache::new(2);
        cache.insert(1, "one");
        assert_eq!(cache.len(), 1);
        assert!(!cache.is_empty());
        assert_eq!(cache.get(&1), Some(&"one"));
    }

    #[test]
    fn get__missing_key__none() {
        let mut cache: LruCache<i32, &str> = LruCache::new(2);
        assert_eq!(cache.get(&7), None);
    }

    #[test]
    fn get__existing_key__refreshes_recency() {
        let mut cache = LruCache::new(2);
        cache.insert(1, "one");
        cache.insert(2, "two");
        assert_eq!(cache.get(&1), Some(&"one"));
        cache.insert(3, "three");
        assert_eq!(cache.get(&2), None);
        assert_eq!(cache.get(&1), Some(&"one"));
        assert_eq!(cache.get(&3), Some(&"three"));
    }

    #[test]
    fn insert__duplicate_key__updates_value_and_recency() {
        let mut cache = LruCache::new(2);
        cache.insert(1, "one");
        cache.insert(2, "two");
        cache.insert(1, "ONE");
        cache.insert(3, "three");
        assert_eq!(cache.get(&2), None);
        assert_eq!(cache.get(&1), Some(&"ONE"));
        assert_eq!(cache.len(), 2);
    }

    #[test]
    fn insert_with_ttl__expired__not_returned() {
        let mut cache = LruCache::new(4);
        let base = Instant::now();
        cache.insert_at(1, "one", Some(Duration::from_millis(10)), base);
        assert_eq!(cache.get_at(&1, at(base, 5)), Some(&"one"));
        // На границе срока запись ещё жива (строгое `<`, как в Java-оригинале).
        assert_eq!(cache.get_at(&1, at(base, 10)), Some(&"one"));
        assert_eq!(cache.get_at(&1, at(base, 11)), None);
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn get_at__expired_entry_removed_when_not_full() {
        let mut cache = LruCache::new(10);
        let base = Instant::now();
        cache.insert_at(1, "one", Some(Duration::from_millis(10)), base);
        cache.insert_at(2, "two", None, base);
        assert_eq!(cache.get_at(&2, at(base, 20)), Some(&"two"));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.get_at(&1, at(base, 20)), None);
    }

    #[test]
    fn insert_at__full_with_expired_entry__purges_before_eviction() {
        let mut cache = LruCache::new(2);
        let base = Instant::now();
        cache.insert_at(1, "one", Some(Duration::from_millis(10)), base);
        cache.insert_at(2, "two", None, base);
        cache.insert_at(3, "three", None, at(base, 20));
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.get_at(&1, at(base, 20)), None);
        assert_eq!(cache.get_at(&2, at(base, 20)), Some(&"two"));
        assert_eq!(cache.get_at(&3, at(base, 20)), Some(&"three"));
    }

    #[test]
    fn insert_at__full_without_expired__evicts_lru() {
        let mut cache = LruCache::new(2);
        let base = Instant::now();
        cache.insert_at(1, "one", None, base);
        cache.insert_at(2, "two", None, base);
        cache.insert_at(3, "three", None, base);
        assert_eq!(cache.get_at(&1, base), None);
        assert_eq!(cache.get_at(&2, base), Some(&"two"));
        assert_eq!(cache.get_at(&3, base), Some(&"three"));
    }

    #[test]
    fn insert_at__overwritten_expiring_entry__recomputes_expiration() {
        let mut cache = LruCache::new(1);
        let base = Instant::now();
        cache.insert_at(1, "one", Some(Duration::from_millis(10)), base);
        cache.insert_at(1, "ONE", None, at(base, 20));
        assert_eq!(cache.get_at(&1, at(base, 20)), Some(&"ONE"));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn insert_at__second_expiring_entry__tracks_earliest_expiration() {
        let mut cache = LruCache::new(5);
        let base = Instant::now();
        cache.insert_at(1, "late", Some(Duration::from_millis(100)), base);
        cache.insert_at(2, "early", Some(Duration::from_millis(50)), base);
        assert_eq!(cache.get_at(&2, at(base, 60)), None);
        assert_eq!(cache.get_at(&1, at(base, 60)), Some(&"late"));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn purge_expired__several_unexpired_entries__recomputes_eldest() {
        let mut cache = LruCache::new(3);
        let base = Instant::now();
        cache.insert_at(1, "expired", Some(Duration::from_millis(10)), base);
        cache.insert_at(2, "mid", Some(Duration::from_millis(100)), base);
        cache.insert_at(3, "late", Some(Duration::from_millis(200)), base);
        // Полный кэш запускает purge: key1 удаляется, key2/key3 остаются,
        // eldest пересчитывается по двум срокам.
        cache.insert_at(4, "new", None, at(base, 20));
        assert_eq!(cache.get_at(&1, at(base, 20)), None);
        assert_eq!(cache.get_at(&2, at(base, 20)), Some(&"mid"));
        assert_eq!(cache.get_at(&3, at(base, 20)), Some(&"late"));
        assert_eq!(cache.len(), 3);
    }

    #[test]
    fn insert_at__huge_ttl__stored_without_expiration() {
        let mut cache = LruCache::new(1);
        let base = Instant::now();
        cache.insert_at(1, "one", Some(Duration::MAX), base);
        assert_eq!(cache.get_at(&1, at(base, 1)), Some(&"one"));
    }

    #[test]
    fn clear__non_empty_cache__resets_entries() {
        let mut cache = LruCache::new(2);
        let base = Instant::now();
        cache.insert_at(1, "one", Some(Duration::from_millis(10)), base);
        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.get_at(&1, base), None);
        cache.insert_at(2, "two", None, at(base, 20));
        assert_eq!(cache.get_at(&2, at(base, 20)), Some(&"two"));
    }

    #[test]
    fn insert__zero_capacity__never_stores() {
        let mut cache = LruCache::new(0);
        cache.insert(1, "one");
        assert!(cache.is_empty());
        assert_eq!(cache.get(&1), None);
    }

    #[test]
    fn insert_with_ttl__current_time__stores_entry() {
        let mut cache = LruCache::new(1);
        cache.insert_with_ttl(1, "one", Duration::from_secs(60));
        assert_eq!(cache.get(&1), Some(&"one"));
    }
}
