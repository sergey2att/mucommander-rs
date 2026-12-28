//! Секция дерева конфигурации (порт `ConfigurationSection`).

use std::collections::BTreeMap;

/// Секция дерева конфигурации: переменные и вложенные секции.
///
/// В Java-оригинале класс был package-private; в порте он публичный, чтобы
/// [`crate::Configuration`] можно было использовать как обычное дерево без
/// рефлексии. Значение переменной — непустая строка; установка пустого или
/// пробельного значения удаляет переменную (как `ConfigurationSection.setVariable`).
#[derive(Debug, Default)]
pub struct ConfigurationSection {
    variables: BTreeMap<String, String>,
    sections: BTreeMap<String, Self>,
}

impl ConfigurationSection {
    /// Создаёт пустую секцию.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Возвращает значение переменной `name`.
    #[must_use]
    pub fn get_variable(&self, name: &str) -> Option<&str> {
        self.variables.get(name).map(String::as_str)
    }

    /// Устанавливает переменную `name` в `value`.
    ///
    /// Пустое или пробельное значение (в Java `value.trim().isEmpty()`:
    /// символы `<= U+0020`) удаляет переменную. Возвращает `true`, только
    /// если значение действительно изменилось.
    pub fn set_variable(&mut self, name: &str, value: &str) -> bool {
        if value.chars().all(|ch| ch <= ' ') {
            return self.variables.remove(name).is_some();
        }
        self.variables
            .insert(name.to_owned(), value.to_owned())
            .is_none_or(|previous| previous != value)
    }

    /// Удаляет переменную `name` и возвращает её прежнее значение.
    pub fn remove_variable(&mut self, name: &str) -> Option<String> {
        self.variables.remove(name)
    }

    /// Возвращает имена переменных в лексикографическом порядке.
    pub fn variable_names(&self) -> impl Iterator<Item = &str> {
        self.variables.keys().map(String::as_str)
    }

    /// Возвращает `true`, если в секции есть переменные.
    #[must_use]
    pub fn has_variables(&self) -> bool {
        !self.variables.is_empty()
    }

    /// Возвращает вложенную секцию `name`, создавая её при отсутствии.
    pub fn add_section(&mut self, name: &str) -> &mut Self {
        self.sections.entry(name.to_owned()).or_default()
    }

    /// Возвращает вложенную секцию `name`.
    #[must_use]
    pub fn get_section(&self, name: &str) -> Option<&Self> {
        self.sections.get(name)
    }

    /// Удаляет вложенную секцию `name` и возвращает её.
    pub fn remove_section(&mut self, name: &str) -> Option<Self> {
        self.sections.remove(name)
    }

    /// Возвращает имена вложенных секций в лексикографическом порядке.
    pub fn section_names(&self) -> impl Iterator<Item = &str> {
        self.sections.keys().map(String::as_str)
    }

    /// Возвращает `true`, если в секции есть вложенные секции.
    #[must_use]
    pub fn has_sections(&self) -> bool {
        !self.sections.is_empty()
    }

    /// Возвращает `true`, если в секции нет ни переменных, ни вложенных секций.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.variables.is_empty() && self.sections.is_empty()
    }

    /// Удаляет все переменные и вложенные секции.
    pub fn clear(&mut self) {
        self.variables.clear();
        self.sections.clear();
    }

    /// Возвращает вложенную секцию по пути `path` (без создания).
    pub fn find_section(&self, path: &[&str]) -> Option<&Self> {
        path.iter().try_fold(self, |section, name| section.get_section(name))
    }

    /// Возвращает изменяемую вложенную секцию `name`.
    pub fn get_section_mut(&mut self, name: &str) -> Option<&mut Self> {
        self.sections.get_mut(name)
    }

    /// Спускается по пути `path`, создавая отсутствующие секции.
    pub fn create_section(&mut self, path: &[&str]) -> &mut Self {
        let mut current = self;
        for name in path {
            current = current.add_section(name);
        }
        current
    }

    /// Создаёт секции по пути `path`, переиспользуя существующие.
    pub fn ensure_path(&mut self, path: &[String]) {
        let Some((head, rest)) = path.split_first() else {
            return;
        };
        if let Some(section) = self.sections.get_mut(head.as_str()) {
            section.ensure_path(rest);
        } else {
            let mut section = Self::default();
            section.ensure_path(rest);
            self.sections.insert(head.clone(), section);
        }
    }

    /// Устанавливает переменную `name` в секции по пути `path`, создавая
    /// отсутствующие секции.
    pub fn set_variable_at_path(&mut self, path: &[String], name: &str, value: &str) -> bool {
        let Some((head, rest)) = path.split_first() else {
            return self.set_variable(name, value);
        };
        if let Some(section) = self.sections.get_mut(head.as_str()) {
            return section.set_variable_at_path(rest, name, value);
        }
        let mut section = Self::default();
        let changed = section.set_variable_at_path(rest, name, value);
        self.sections.insert(head.clone(), section);
        changed
    }

    /// Удаляет переменную `name` в секции по пути `path` и подчищает
    /// опустевшие секции пути (как `Configuration.prune`).
    pub fn remove_variable_at(&mut self, path: &[&str], name: &str) -> Option<String> {
        let Some((&head, rest)) = path.split_first() else {
            return self.remove_variable(name);
        };
        let removed = self
            .get_section_mut(head)
            .and_then(|section| section.remove_variable_at(rest, name))?;
        if self.get_section(head).is_some_and(Self::is_empty) {
            self.remove_section(head);
        }
        Some(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_and_default__empty__no_vars_or_sections() {
        let section = ConfigurationSection::new();
        assert!(section.is_empty());
        assert!(!section.has_variables());
        assert!(!section.has_sections());
        assert_eq!(section.variable_names().next(), None);
        assert_eq!(section.section_names().next(), None);
        let default = ConfigurationSection::default();
        assert!(format!("{default:?}").contains("ConfigurationSection"));
    }

    #[test]
    fn set_variable__new_and_same_and_changed__returns_whether_changed() {
        let mut section = ConfigurationSection::new();
        assert!(section.set_variable("var", "value"));
        assert_eq!(section.get_variable("var"), Some("value"));
        assert!(!section.set_variable("var", "value"));
        assert!(section.set_variable("var", "other"));
        assert_eq!(section.get_variable("var"), Some("other"));
    }

    #[test]
    fn set_variable__blank_or_whitespace__removes_existing_or_false() {
        let mut section = ConfigurationSection::new();
        assert!(!section.set_variable("var", ""));
        assert!(!section.set_variable("var", " \t\n"));
        assert!(section.set_variable("var", "value"));
        assert!(section.set_variable("var", "   "));
        assert_eq!(section.get_variable("var"), None);
        assert!(!section.set_variable("missing", ""));
    }

    #[test]
    fn set_variable__non_breaking_space__is_not_blank() {
        // Java String.trim() срезает только символы <= U+0020, NBSP остаётся.
        let mut section = ConfigurationSection::new();
        assert!(section.set_variable("var", "\u{00A0}"));
        assert_eq!(section.get_variable("var"), Some("\u{00A0}"));
    }

    #[test]
    fn remove_variable__existing_and_missing__returns_old_value() {
        let mut section = ConfigurationSection::new();
        section.set_variable("var", "value");
        assert_eq!(section.remove_variable("var"), Some("value".to_owned()));
        assert_eq!(section.remove_variable("var"), None);
    }

    #[test]
    fn variable_names__vars__sorted_and_complete() {
        let mut section = ConfigurationSection::new();
        section.set_variable("b", "2");
        section.set_variable("a", "1");
        assert!(section.has_variables());
        assert!(!section.is_empty());
        assert_eq!(section.variable_names().collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn add_and_get_section__same_name__returns_same_section() {
        let mut section = ConfigurationSection::new();
        section.add_section("sect").set_variable("v", "1");
        assert!(section.has_sections());
        assert_eq!(section.get_section("sect").and_then(|s| s.get_variable("v")), Some("1"));
        assert!(section.get_section("missing").is_none());
        assert!(section.add_section("sect").get_variable("v").is_some());
    }

    #[test]
    fn remove_section__existing_and_missing__returns_removed() {
        let mut section = ConfigurationSection::new();
        section.add_section("sect");
        let removed = section.remove_section("sect");
        assert!(removed.is_some());
        assert!(section.get_section("sect").is_none());
        assert!(section.remove_section("sect").is_none());
    }

    #[test]
    fn section_names__sections__sorted_and_complete() {
        let mut section = ConfigurationSection::new();
        section.add_section("z");
        section.add_section("a");
        assert_eq!(section.section_names().collect::<Vec<_>>(), ["a", "z"]);
    }

    #[test]
    fn clear__filled_section__becomes_empty() {
        let mut section = ConfigurationSection::new();
        section.set_variable("v", "1");
        section.add_section("s");
        section.clear();
        assert!(section.is_empty());
    }

    #[test]
    fn find_section__paths__found_and_missing() {
        let mut section = ConfigurationSection::new();
        section.add_section("a").add_section("b").set_variable("v", "1");
        assert_eq!(section.find_section(&["a", "b"]).and_then(|s| s.get_variable("v")), Some("1"));
        assert!(section.find_section(&[]).is_some());
        assert!(section.find_section(&["a", "missing"]).is_none());
        assert!(section.find_section(&["missing"]).is_none());
    }

    #[test]
    fn get_section_mut__existing_and_missing__returns_mutable_ref() {
        let mut section = ConfigurationSection::new();
        section.add_section("a");
        assert!(section.get_section_mut("a").is_some());
        assert!(section.get_section_mut("missing").is_none());
    }

    #[test]
    fn create_section__path__creates_missing_levels() {
        let mut section = ConfigurationSection::new();
        section.create_section(&["a", "b"]).set_variable("v", "1");
        assert_eq!(section.find_section(&["a", "b"]).and_then(|s| s.get_variable("v")), Some("1"));
        assert!(ConfigurationSection::new().create_section(&[]).is_empty());
    }

    #[test]
    fn remove_variable_at__root__removes_only_variable() {
        let mut section = ConfigurationSection::new();
        section.set_variable("v", "1");
        assert_eq!(section.remove_variable_at(&[], "v"), Some("1".to_owned()));
        assert_eq!(section.remove_variable_at(&[], "v"), None);
    }

    #[test]
    fn remove_variable_at__nested_empty_path__prunes_empty_sections() {
        let mut section = ConfigurationSection::new();
        section.create_section(&["a", "b"]).set_variable("v", "1");
        assert_eq!(section.remove_variable_at(&["a", "b"], "v"), Some("1".to_owned()));
        assert!(section.is_empty());
        assert_eq!(section.remove_variable_at(&["a", "b"], "v"), None);
    }

    #[test]
    fn remove_variable_at__nested_non_empty_parent__keeps_parent() {
        let mut section = ConfigurationSection::new();
        let leaf = section.create_section(&["a", "b"]);
        leaf.set_variable("v", "1");
        leaf.set_variable("keep", "2");
        assert_eq!(section.remove_variable_at(&["a", "b"], "v"), Some("1".to_owned()));
        assert_eq!(
            section.find_section(&["a", "b"]).and_then(|s| s.get_variable("keep")),
            Some("2")
        );
    }

    #[test]
    fn ensure_path__existing_and_nested__creates_only_missing() {
        let mut section = ConfigurationSection::new();
        assert!(section.get_section("a").is_none());
        let path = vec!["a".to_owned(), "b".to_owned()];
        section.ensure_path(&path);
        assert!(section.get_section("a").and_then(|s| s.get_section("b")).is_some());
        section.ensure_path(&path);
        assert!(section.get_section("a").and_then(|a| a.get_section("b")).is_some());
        section.ensure_path(&[]);
    }

    #[test]
    fn set_variable_at_path__root_and_nested__sets_or_removes() {
        let mut section = ConfigurationSection::new();
        assert!(section.set_variable_at_path(&[], "root", "1"));
        assert_eq!(section.get_variable("root"), Some("1"));
        let path = vec!["a".to_owned(), "b".to_owned()];
        assert!(section.set_variable_at_path(&path, "var", "2"));
        let nested = section.get_section("a").and_then(|a| a.get_section("b")).expect("nested");
        assert_eq!(nested.get_variable("var"), Some("2"));
        assert!(section.set_variable_at_path(&path, "var", ""));
        assert_eq!(
            section
                .get_section("a")
                .and_then(|a| a.get_section("b"))
                .and_then(|b| b.get_variable("var")),
            None
        );
    }
}
