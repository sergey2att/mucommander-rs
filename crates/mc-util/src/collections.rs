//! Простые структуры коллекций (порт `commons-collections`).
//!
//! `Enumerator` не портировался: в Rust его роль выполняют итераторы.
//! `AlteredVector`/`VectorChangeListener` не портировались: их потребители —
//! Swing-списки (`DynamicList`) и менеджеры закладок/креденшелов, которым в
//! immediate-mode GUI и Rust-архитектуре нужен явный вызов/событие, а не
//! Java-подобная наблюдаемость (см. `docs/STAGES.md`, бэклог).

/// Пара из двух элементов (порт `Pair`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Pair<A, B> {
    /// Первый элемент.
    pub first: A,
    /// Второй элемент.
    pub second: B,
}

impl<A, B> Pair<A, B> {
    /// Создаёт пару из двух элементов.
    #[must_use]
    pub const fn new(first: A, second: B) -> Self {
        Self { first, second }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new__two_values__stores_fields() {
        let pair = Pair::new(1_u32, "two");
        assert_eq!(pair.first, 1);
        assert_eq!(pair.second, "two");
    }

    #[test]
    fn derived_traits__pair__compare_copy_hash_and_default() {
        let pair = Pair::new(1_u32, 2_u8);
        let copied = pair;
        assert_eq!(pair, copied);
        assert_eq!(pair.clone(), Pair::new(1, 2));
        assert_ne!(pair, Pair::new(1, 3));
        let mut set = std::collections::HashSet::new();
        set.insert(pair);
        assert!(set.contains(&Pair::new(1, 2)));
        assert_eq!(format!("{pair:?}"), "Pair { first: 1, second: 2 }");
        let default: Pair<u8, u8> = Pair::default();
        assert_eq!(default, Pair::new(0, 0));
    }
}
