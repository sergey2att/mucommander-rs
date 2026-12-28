//! Конфигурация: дерево переменных, типизированный доступ и события
//! (порт `Configuration`).

use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::error::ConfError;
use crate::event::ConfigurationEvent;
use crate::section::ConfigurationSection;
use crate::value::{
    ValueList, format_double, format_float, parse_boolean, parse_double, parse_float,
    parse_integer, parse_list, parse_long,
};

/// Ёмкость ограниченного канала событий, который создаёт
/// [`Configuration::subscribe`].
pub const EVENT_CHANNEL_CAPACITY: usize = 64;

/// Конфигурация muCommander: дерево переменных с типизированным доступом.
///
/// Имена переменных разделяются точками: `a.b.c` — переменная `c` в секции
/// `a`, вложенной в секцию `b`. Пустые сегменты имени игнорируются, как в
/// Java `StringTokenizer(name, ".")`: `a..b..c` и `a.b.c` — одна и та же
/// переменная; имя без сегментов (`""`, `"."`) становится именем переменной
/// в корне. Значение — только непустая строка, пустая/пробельная строка
/// удаляет переменную.
///
/// При изменении или удалении переменной подписчики [`Configuration::subscribe`]
/// получают [`ConfigurationEvent`] через ограниченный канал. Доставка
/// неблокирующая (`try_send`): если подписчик не успевает читать и канал
/// заполнен, событие для него теряется, но запись в конфигурацию не
/// блокируется. Отключившийся подписчик (получатель удалён) убирается при
/// следующей отправке.
///
/// Методы синхронизированы внутри `Mutex`, поэтому `Configuration` можно
/// разделять между потоками (`Send + Sync`).
pub struct Configuration {
    root: Mutex<ConfigurationSection>,
    subscribers: Mutex<Vec<SyncSender<ConfigurationEvent>>>,
}

impl Configuration {
    /// Создаёт пустую конфигурацию.
    #[must_use]
    pub fn new() -> Self {
        Self { root: Mutex::new(ConfigurationSection::new()), subscribers: Mutex::new(Vec::new()) }
    }

    // - Низкоуровневый доступ ---------------------------------------------------

    /// Возвращает значение переменной `name` или `None`.
    #[must_use]
    pub fn get_variable(&self, name: &str) -> Option<String> {
        let (sections, variable) = split_variable_name(name);
        let root = lock(&self.root);
        root.find_section(&sections)?.get_variable(variable).map(str::to_owned)
    }

    /// Устанавливает переменную `name` в `value`.
    ///
    /// Возвращает `true`, если значение изменилось; установка того же
    /// значения возвращает `false`. Пустое/пробельное значение удаляет
    /// переменную (и тогда возвращает `true`, если она была). Событие
    /// [`ConfigurationEvent`] отправляется только при изменении.
    ///
    /// Как и Java `setVariable`, метод создаёт отсутствующие родительские
    /// секции, но не подчищает опустевшие (в отличие от
    /// [`Configuration::remove_variable`]); значение события — переданный
    /// `value`, даже если он пустой и переменная удалена.
    pub fn set_variable(&self, name: &str, value: &str) -> bool {
        let (sections, variable) = split_variable_name(name);
        let changed = {
            let mut root = lock(&self.root);
            root.create_section(&sections).set_variable(variable, value)
        };
        if changed {
            self.emit(&ConfigurationEvent::new(name.to_owned(), Some(value.to_owned())));
        }
        changed
    }

    /// Удаляет переменную `name` и возвращает её прежнее значение.
    ///
    /// Опустевшие после удаления секции пути подчищаются; при удалении
    /// отправляется событие с `value = None`.
    pub fn remove_variable(&self, name: &str) -> Option<String> {
        let (sections, variable) = split_variable_name(name);
        let removed = {
            let mut root = lock(&self.root);
            root.remove_variable_at(&sections, variable)?
        };
        self.emit(&ConfigurationEvent::new(name.to_owned(), None));
        Some(removed)
    }

    /// Переносит значение `from` в `to` (порт `renameVariable`).
    ///
    /// Удаление и установка шлют два события в этом порядке. Если `from`
    /// не задана, ничего не происходит (и `to` остаётся как было).
    pub fn rename_variable(&self, from: &str, to: &str) {
        if let Some(value) = self.remove_variable(from) {
            self.set_variable(to, &value);
        }
    }

    /// Возвращает `true`, если переменная `name` задана.
    #[must_use]
    pub fn is_variable_set(&self, name: &str) -> bool {
        self.get_variable(name).is_some()
    }

    /// Удаляет все переменные и секции. События не отправляются (как в Java).
    pub fn clear(&self) {
        lock(&self.root).clear();
    }

    // - Внутренний доступ для I/O ------------------------------------------------

    /// Захватывает корневую секцию для обхода при записи.
    pub(crate) fn lock_root(&self) -> MutexGuard<'_, ConfigurationSection> {
        lock(&self.root)
    }

    /// Возвращает `true`, если у конфигурации есть подписчики на события.
    pub(crate) fn has_subscribers(&self) -> bool {
        !lock(&self.subscribers).is_empty()
    }

    // - Типизированные значения без значения по умолчанию ----------------------

    /// Возвращает `i32`-значение переменной; отсутствующая переменная даёт `0`.
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidInteger`], если значение не число.
    pub fn get_integer_variable(&self, name: &str) -> Result<i32, ConfError> {
        let (sections, variable) = split_variable_name(name);
        let root = lock(&self.root);
        parse_integer(root.find_section(&sections).and_then(|s| s.get_variable(variable)))
    }

    /// Возвращает `i64`-значение переменной; отсутствующая переменная даёт `0`.
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidInteger`], если значение не число.
    pub fn get_long_variable(&self, name: &str) -> Result<i64, ConfError> {
        let (sections, variable) = split_variable_name(name);
        let root = lock(&self.root);
        parse_long(root.find_section(&sections).and_then(|s| s.get_variable(variable)))
    }

    /// Возвращает `f32`-значение переменной; отсутствующая переменная даёт `0.0`.
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidFloat`], если значение не число.
    pub fn get_float_variable(&self, name: &str) -> Result<f32, ConfError> {
        let (sections, variable) = split_variable_name(name);
        let root = lock(&self.root);
        parse_float(root.find_section(&sections).and_then(|s| s.get_variable(variable)))
    }

    /// Возвращает `f64`-значение переменной; отсутствующая переменная даёт `0.0`.
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidFloat`], если значение не число.
    pub fn get_double_variable(&self, name: &str) -> Result<f64, ConfError> {
        let (sections, variable) = split_variable_name(name);
        let root = lock(&self.root);
        parse_double(root.find_section(&sections).and_then(|s| s.get_variable(variable)))
    }

    /// Возвращает `bool`-значение переменной (`true` только для `"true"`).
    #[must_use]
    pub fn get_boolean_variable(&self, name: &str) -> bool {
        let (sections, variable) = split_variable_name(name);
        let root = lock(&self.root);
        parse_boolean(root.find_section(&sections).and_then(|s| s.get_variable(variable)))
    }

    /// Возвращает значение переменной как [`ValueList`] или `None`.
    #[must_use]
    pub fn get_list_variable(&self, name: &str, separator: &str) -> Option<ValueList> {
        let (sections, variable) = split_variable_name(name);
        let root = lock(&self.root);
        parse_list(root.find_section(&sections).and_then(|s| s.get_variable(variable)), separator)
    }

    // - Типизированная запись ---------------------------------------------------

    /// Устанавливает переменную в строковое представление `i32`.
    pub fn set_integer_variable(&self, name: &str, value: i32) -> bool {
        self.set_variable(name, &value.to_string())
    }

    /// Устанавливает переменную в строковое представление `i64`.
    pub fn set_long_variable(&self, name: &str, value: i64) -> bool {
        self.set_variable(name, &value.to_string())
    }

    /// Устанавливает переменную в строковое представление `f32`
    /// (`Float.toString`).
    pub fn set_float_variable(&self, name: &str, value: f32) -> bool {
        self.set_variable(name, &format_float(value))
    }

    /// Устанавливает переменную в строковое представление `f64`
    /// (`Double.toString`).
    pub fn set_double_variable(&self, name: &str, value: f64) -> bool {
        self.set_variable(name, &format_double(value))
    }

    /// Устанавливает переменную в `"true"` или `"false"`.
    pub fn set_boolean_variable(&self, name: &str, value: bool) -> bool {
        self.set_variable(name, if value { "true" } else { "false" })
    }

    /// Устанавливает переменную в значения, склеенные через `separator`.
    ///
    /// Пустой список даёт пустую строку, то есть удаляет переменную.
    pub fn set_list_variable(&self, name: &str, values: &[String], separator: &str) -> bool {
        self.set_variable(name, &ValueList::join(values, separator))
    }

    // - Значения по умолчанию с записью в конфигурацию --------------------------

    /// Возвращает значение переменной или `default`, записывая `default`
    /// в конфигурацию, если переменной нет.
    ///
    /// Порт `Configuration.getVariable(name, defaultValue)`: при отсутствии
    /// переменной создаются родительские секции, вызывается установка
    /// (пустой `default` ничего не записывает) и отправляется событие со
    /// значением `default` — даже если оно пустое.
    pub fn get_or_set_variable(&self, name: &str, default: &str) -> String {
        let (sections, variable) = split_variable_name(name);
        let mut root = lock(&self.root);
        let section = root.create_section(&sections);
        if let Some(value) = section.get_variable(variable) {
            return value.to_owned();
        }
        let _ = section.set_variable(variable, default);
        drop(root);
        self.emit(&ConfigurationEvent::new(name.to_owned(), Some(default.to_owned())));
        default.to_owned()
    }

    /// Возвращает `i32`-значение или записывает и возвращает `default`.
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidInteger`], если существующее значение не число.
    pub fn get_or_set_integer_variable(&self, name: &str, default: i32) -> Result<i32, ConfError> {
        let value = self.get_or_set_variable(name, &default.to_string());
        parse_integer(Some(&value))
    }

    /// Возвращает `i64`-значение или записывает и возвращает `default`.
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidInteger`], если существующее значение не число.
    pub fn get_or_set_long_variable(&self, name: &str, default: i64) -> Result<i64, ConfError> {
        let value = self.get_or_set_variable(name, &default.to_string());
        parse_long(Some(&value))
    }

    /// Возвращает `f32`-значение или записывает и возвращает `default`.
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidFloat`], если существующее значение не число.
    pub fn get_or_set_float_variable(&self, name: &str, default: f32) -> Result<f32, ConfError> {
        let value = self.get_or_set_variable(name, &format_float(default));
        parse_float(Some(&value))
    }

    /// Возвращает `f64`-значение или записывает и возвращает `default`.
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidFloat`], если существующее значение не число.
    pub fn get_or_set_double_variable(&self, name: &str, default: f64) -> Result<f64, ConfError> {
        let value = self.get_or_set_variable(name, &format_double(default));
        parse_double(Some(&value))
    }

    /// Возвращает `bool`-значение или записывает и возвращает `default`.
    #[must_use]
    pub fn get_or_set_boolean_variable(&self, name: &str, default: bool) -> bool {
        let value = self.get_or_set_variable(name, if default { "true" } else { "false" });
        parse_boolean(Some(&value))
    }

    /// Возвращает [`ValueList`] или записывает `default`, склеенный через
    /// `separator`, и возвращает его разобранным.
    #[must_use]
    pub fn get_or_set_list_variable(
        &self,
        name: &str,
        default: &[String],
        separator: &str,
    ) -> ValueList {
        let value = self.get_or_set_variable(name, &ValueList::join(default, separator));
        ValueList::parse(&value, separator)
    }

    // - События -----------------------------------------------------------------

    /// Подписывается на события изменений.
    ///
    /// Возвращает получателя ограниченного канала ёмкостью
    /// [`EVENT_CHANNEL_CAPACITY`]; при переполнении новые события для этого
    /// подписчика отбрасываются. Отписка — удаление получателя.
    #[must_use]
    pub fn subscribe(&self) -> Receiver<ConfigurationEvent> {
        let (sender, receiver) = sync_channel(EVENT_CHANNEL_CAPACITY);
        lock(&self.subscribers).push(sender);
        receiver
    }

    /// Отправляет событие всем подписчикам, не блокируясь на медленных.
    pub(crate) fn emit(&self, event: &ConfigurationEvent) {
        lock(&self.subscribers).retain(|sender| match sender.try_send(event.clone()) {
            Ok(()) | Err(TrySendError::Full(_)) => true,
            Err(TrySendError::Disconnected(_)) => false,
        });
    }
}

impl Default for Configuration {
    fn default() -> Self {
        Self::new()
    }
}

/// Захватывает мьютекс, игнорируя отравление после паники (внутри блокировок
/// нет пользовательского кода, состояние остаётся согласованным).
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Разбивает полное имя переменной на путь секций и имя переменной.
///
/// Повторяет `Configuration.moveToParent` + `StringTokenizer(name, ".")`:
/// пустые сегменты пропускаются; если сегментов нет, имя переменной равно
/// исходной строке целиком.
pub fn split_variable_name(name: &str) -> (Vec<&str>, &str) {
    let tokens: Vec<&str> = name.split('.').filter(|part| !part.is_empty()).collect();
    match tokens.split_last() {
        Some((variable, sections)) => (sections.to_vec(), *variable),
        None => (Vec::new(), name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(receiver: &Receiver<ConfigurationEvent>) -> Vec<(String, Option<String>)> {
        let mut events = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            events.push((event.variable().to_owned(), event.value().map(str::to_owned)));
        }
        events
    }

    fn assert_no_events(receiver: &Receiver<ConfigurationEvent>) {
        assert_eq!(drain(receiver).len(), 0);
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn new_and_default__empty_configuration__no_variables() {
        let config = Configuration::new();
        assert_eq!(config.get_variable("a.b"), None);
        assert!(!config.is_variable_set("a.b"));
        let default = Configuration::default();
        assert_eq!(default.get_variable("a"), None);
    }

    #[test]
    fn set_variable__nested_name__creates_sections_and_sets_value() {
        let config = Configuration::new();
        assert!(config.set_variable("a.b.c", "1"));
        assert_eq!(config.get_variable("a.b.c"), Some("1".to_owned()));
        assert!(config.is_variable_set("a.b.c"));
        assert!(config.set_variable("a.b.c", "2"));
        assert_eq!(config.get_variable("a.b.c"), Some("2".to_owned()));
    }

    #[test]
    fn set_variable__same_value__false_without_event() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        assert!(config.set_variable("v", "x"));
        assert_eq!(drain(&receiver), [("v".to_owned(), Some("x".to_owned()))]);
        assert!(!config.set_variable("v", "x"));
        assert_no_events(&receiver);
    }

    #[test]
    fn set_variable__blank_on_missing__false_without_event() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        assert!(!config.set_variable("a.b.blank", "   "));
        assert_eq!(config.get_variable("a.b.blank"), None);
        assert_no_events(&receiver);
        // Java создаёт родительские секции даже для пустого значения.
        assert!(lock(&config.root).get_section("a").is_some());
    }

    #[test]
    fn set_variable__blank_on_existing__removes_and_emits_empty_value() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        assert!(config.set_variable("a.b.c", "x"));
        let _ = drain(&receiver);
        assert!(config.set_variable("a.b.c", ""));
        assert_eq!(config.get_variable("a.b.c"), None);
        assert_eq!(drain(&receiver), [("a.b.c".to_owned(), Some(String::new()))]);
        // setVariable не подчищает опустевшие секции (в отличие от removeVariable).
        assert!(lock(&config.root).find_section(&["a", "b"]).is_some());
    }

    #[test]
    fn set_variable__empty_segments__ignored_like_string_tokenizer() {
        let config = Configuration::new();
        assert!(config.set_variable("..a..b..c.", "edge"));
        assert_eq!(config.get_variable("a.b.c"), Some("edge".to_owned()));
        assert_eq!(config.get_variable("a...b...c"), Some("edge".to_owned()));
    }

    #[test]
    fn set_variable__name_without_segments__stored_in_root_as_is() {
        let config = Configuration::new();
        assert!(config.set_variable("", "root_value"));
        assert_eq!(config.get_variable(""), Some("root_value".to_owned()));
        assert!(config.set_variable(".", "dot_value"));
        assert_eq!(config.get_variable("."), Some("dot_value".to_owned()));
        assert_eq!(config.get_variable(".."), None);
    }

    #[test]
    fn get_variable__missing_section__none() {
        let config = Configuration::new();
        config.set_variable("a.b", "1");
        assert_eq!(config.get_variable("a.missing.v"), None);
        assert_eq!(config.get_variable("missing.v"), None);
    }

    #[test]
    fn remove_variable__existing__returns_value_emits_event_and_prunes() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        config.set_variable("a.b.c", "1");
        let _ = drain(&receiver);
        assert_eq!(config.remove_variable("a.b.c"), Some("1".to_owned()));
        assert_eq!(config.get_variable("a.b.c"), None);
        assert_eq!(drain(&receiver), [("a.b.c".to_owned(), None)]);
        assert!(lock(&config.root).is_empty());
    }

    #[test]
    fn remove_variable__missing__none_without_event() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        assert_eq!(config.remove_variable("a.b.c"), None);
        assert_no_events(&receiver);
    }

    #[test]
    fn remove_variable__non_empty_sibling_section__kept() {
        let config = Configuration::new();
        config.set_variable("a.b.keep", "1");
        config.set_variable("a.b.drop", "2");
        assert_eq!(config.remove_variable("a.b.drop"), Some("2".to_owned()));
        assert!(lock(&config.root).find_section(&["a", "b"]).is_some());
        assert_eq!(config.get_variable("a.b.keep"), Some("1".to_owned()));
    }

    #[test]
    fn rename_variable__existing__emits_remove_then_set() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        config.set_variable("a.b", "value");
        let _ = drain(&receiver);
        config.rename_variable("a.b", "x.y");
        assert_eq!(
            drain(&receiver),
            [("a.b".to_owned(), None), ("x.y".to_owned(), Some("value".to_owned()))]
        );
        assert_eq!(config.get_variable("a.b"), None);
        assert_eq!(config.get_variable("x.y"), Some("value".to_owned()));
    }

    #[test]
    fn rename_variable__missing_source__no_events_and_target_kept() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        config.set_variable("keep.dst", "old");
        let _ = drain(&receiver);
        config.rename_variable("missing", "keep.dst");
        assert_no_events(&receiver);
        assert_eq!(config.get_variable("keep.dst"), Some("old".to_owned()));
    }

    #[test]
    fn clear__filled__removes_everything_without_events() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        config.set_variable("a.b", "1");
        config.set_variable("top", "2");
        let _ = drain(&receiver);
        config.clear();
        assert_eq!(config.get_variable("a.b"), None);
        assert_eq!(config.get_variable("top"), None);
        assert_no_events(&receiver);
    }

    #[test]
    fn get_integer_variable__missing_valid_invalid__zero_value_or_error() {
        let config = Configuration::new();
        assert_eq!(config.get_integer_variable("missing"), Ok(0));
        config.set_variable("v", "-42");
        assert_eq!(config.get_integer_variable("v"), Ok(-42));
        config.set_variable("v", "abc");
        assert_eq!(
            config.get_integer_variable("v"),
            Err(ConfError::InvalidInteger("abc".to_owned()))
        );
    }

    #[test]
    fn get_long_variable__missing_valid_invalid__zero_value_or_error() {
        let config = Configuration::new();
        assert_eq!(config.get_long_variable("missing"), Ok(0));
        config.set_variable("v", "15");
        assert_eq!(config.get_long_variable("v"), Ok(15));
        config.set_variable("v", "abc");
        assert_eq!(config.get_long_variable("v"), Err(ConfError::InvalidInteger("abc".to_owned())));
    }

    #[test]
    fn get_float_variable__missing_valid_invalid__zero_value_or_error() {
        let config = Configuration::new();
        assert_eq!(config.get_float_variable("missing"), Ok(0.0));
        config.set_variable("v", "10.5");
        assert_eq!(config.get_float_variable("v"), Ok(10.5));
        config.set_variable("v", "abc");
        assert_eq!(config.get_float_variable("v"), Err(ConfError::InvalidFloat("abc".to_owned())));
    }

    #[test]
    fn get_double_variable__missing_valid_invalid__zero_value_or_error() {
        let config = Configuration::new();
        assert_eq!(config.get_double_variable("missing"), Ok(0.0));
        config.set_variable("v", "15.5");
        assert_eq!(config.get_double_variable("v"), Ok(15.5));
        config.set_variable("v", "abc");
        assert_eq!(config.get_double_variable("v"), Err(ConfError::InvalidFloat("abc".to_owned())));
    }

    #[test]
    fn get_boolean_variable__true_only_lowercase_or_missing() {
        let config = Configuration::new();
        assert!(!config.get_boolean_variable("missing"));
        config.set_variable("v", "true");
        assert!(config.get_boolean_variable("v"));
        config.set_variable("v", "TRUE");
        assert!(!config.get_boolean_variable("v"));
    }

    #[test]
    fn get_list_variable__missing_and_present__none_or_tokens() {
        let config = Configuration::new();
        assert_eq!(config.get_list_variable("missing", ";"), None);
        config.set_variable("v", "1;2;3");
        let list = config.get_list_variable("v", ";").unwrap();
        assert_eq!(list.value_at(2), Some("3"));
    }

    #[test]
    fn set_typed_variables__values__stored_as_java_strings() {
        let config = Configuration::new();
        assert!(config.set_integer_variable("int", -7));
        assert_eq!(config.get_variable("int"), Some("-7".to_owned()));
        assert!(config.set_long_variable("long", i64::MAX));
        assert_eq!(config.get_variable("long"), Some(i64::MAX.to_string()));
        assert!(config.set_float_variable("float", 10.5));
        assert_eq!(config.get_variable("float"), Some("10.5".to_owned()));
        assert!(config.set_double_variable("double", 1.0));
        assert_eq!(config.get_variable("double"), Some("1.0".to_owned()));
        assert!(config.set_boolean_variable("bool_true", true));
        assert_eq!(config.get_variable("bool_true"), Some("true".to_owned()));
        assert!(config.set_boolean_variable("bool_false", false));
        assert_eq!(config.get_variable("bool_false"), Some("false".to_owned()));
        assert!(config.set_list_variable("list", &strings(&["a", "b"]), ";"));
        assert_eq!(config.get_variable("list"), Some("a;b".to_owned()));
        assert!(config.set_float_variable("nan", f32::NAN));
        assert_eq!(config.get_variable("nan"), Some("NaN".to_owned()));
        assert!(config.set_double_variable("inf", f64::INFINITY));
        assert_eq!(config.get_variable("inf"), Some("Infinity".to_owned()));
    }

    #[test]
    fn set_list_variable__empty_list__removes_existing_variable() {
        let config = Configuration::new();
        config.set_variable("list", "old");
        assert!(config.set_list_variable("list", &[], ";"));
        assert_eq!(config.get_variable("list"), None);
        assert!(!config.set_list_variable("missing", &[], ";"));
    }

    #[test]
    fn get_or_set_variable__missing__stores_default_and_emits_once() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        assert_eq!(config.get_or_set_variable("p.q", "default"), "default");
        assert_eq!(config.get_variable("p.q"), Some("default".to_owned()));
        assert_eq!(drain(&receiver), [("p.q".to_owned(), Some("default".to_owned()))]);
        assert_eq!(config.get_or_set_variable("p.q", "other"), "default");
        assert_no_events(&receiver);
    }

    #[test]
    fn get_or_set_variable__blank_default__returns_empty_and_emits() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        assert_eq!(config.get_or_set_variable("p.blank", ""), "");
        assert_eq!(config.get_variable("p.blank"), None);
        assert_eq!(drain(&receiver), [("p.blank".to_owned(), Some(String::new()))]);
    }

    #[test]
    fn get_or_set_integer_variable__missing_existing_invalid() {
        let config = Configuration::new();
        assert_eq!(config.get_or_set_integer_variable("n", 5), Ok(5));
        assert_eq!(config.get_variable("n"), Some("5".to_owned()));
        assert_eq!(config.get_or_set_integer_variable("n", 7), Ok(5));
        config.set_variable("bad", "x");
        assert_eq!(
            config.get_or_set_integer_variable("bad", 7),
            Err(ConfError::InvalidInteger("x".to_owned()))
        );
    }

    #[test]
    fn get_or_set_long_variable__missing_existing_invalid() {
        let config = Configuration::new();
        assert_eq!(config.get_or_set_long_variable("n", 15), Ok(15));
        assert_eq!(config.get_variable("n"), Some("15".to_owned()));
        assert_eq!(config.get_or_set_long_variable("n", 99), Ok(15));
        config.set_variable("bad", "x");
        assert_eq!(
            config.get_or_set_long_variable("bad", 1),
            Err(ConfError::InvalidInteger("x".to_owned()))
        );
    }

    #[test]
    fn get_or_set_float_variable__missing_existing_invalid() {
        let config = Configuration::new();
        assert_eq!(config.get_or_set_float_variable("n", 10.5), Ok(10.5));
        assert_eq!(config.get_variable("n"), Some("10.5".to_owned()));
        assert_eq!(config.get_or_set_float_variable("n", 1.0), Ok(10.5));
        config.set_variable("bad", "x");
        assert_eq!(
            config.get_or_set_float_variable("bad", 1.0),
            Err(ConfError::InvalidFloat("x".to_owned()))
        );
    }

    #[test]
    fn get_or_set_double_variable__missing_existing_invalid() {
        let config = Configuration::new();
        assert_eq!(config.get_or_set_double_variable("n", 15.5), Ok(15.5));
        assert_eq!(config.get_variable("n"), Some("15.5".to_owned()));
        assert_eq!(config.get_or_set_double_variable("n", 1.0), Ok(15.5));
        config.set_variable("bad", "x");
        assert_eq!(
            config.get_or_set_double_variable("bad", 1.0),
            Err(ConfError::InvalidFloat("x".to_owned()))
        );
    }

    #[test]
    fn get_or_set_boolean_variable__missing_and_existing() {
        let config = Configuration::new();
        assert!(config.get_or_set_boolean_variable("n", true));
        assert_eq!(config.get_variable("n"), Some("true".to_owned()));
        assert!(config.get_or_set_boolean_variable("n", false));
        assert!(!config.get_or_set_boolean_variable("m", false));
        assert_eq!(config.get_variable("m"), Some("false".to_owned()));
    }

    #[test]
    fn get_or_set_list_variable__missing_and_existing() {
        let config = Configuration::new();
        let list = config.get_or_set_list_variable("l", &strings(&["a", "b"]), ",");
        assert_eq!(list.value_at(1), Some("b"));
        assert_eq!(config.get_variable("l"), Some("a,b".to_owned()));
        let existing = config.get_or_set_list_variable("l", &strings(&["c"]), ",");
        assert_eq!(existing.value_at(0), Some("a"));
    }

    #[test]
    fn subscribe__event__delivered_with_name_and_value() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        config.set_variable("a.b", "1");
        let event = receiver.try_recv().unwrap();
        assert_eq!(event.variable(), "a.b");
        assert_eq!(event.value(), Some("1"));
        assert_eq!(event.integer_value(), Ok(1));
    }

    #[test]
    fn subscribe__multiple_subscribers__all_receive_event() {
        let config = Configuration::new();
        let first = config.subscribe();
        let second = config.subscribe();
        config.set_variable("v", "x");
        assert_eq!(drain(&first), [("v".to_owned(), Some("x".to_owned()))]);
        assert_eq!(drain(&second), [("v".to_owned(), Some("x".to_owned()))]);
    }

    #[test]
    fn emit__full_channel__drops_event_without_blocking_and_keeps_subscriber() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        for index in 0..EVENT_CHANNEL_CAPACITY {
            assert!(config.set_variable(&format!("v{index}"), "x"));
        }
        assert_eq!(lock(&config.subscribers).len(), 1);
        assert!(config.set_variable("overflow", "x"));
        let events = drain(&receiver);
        assert_eq!(events.len(), EVENT_CHANNEL_CAPACITY);
        assert_eq!(events[0].0, "v0");
        assert_eq!(
            events[EVENT_CHANNEL_CAPACITY - 1].0,
            format!("v{}", EVENT_CHANNEL_CAPACITY - 1)
        );
        assert_eq!(config.get_variable("overflow"), Some("x".to_owned()));
        assert_eq!(lock(&config.subscribers).len(), 1);
    }

    #[test]
    fn emit__disconnected_subscriber__removed() {
        let config = Configuration::new();
        let receiver = config.subscribe();
        drop(receiver);
        config.set_variable("v", "x");
        assert_eq!(lock(&config.subscribers).len(), 0);
    }

    #[test]
    fn split_variable_name__dotted_names__sections_and_variable() {
        assert_eq!(split_variable_name("a.b.c"), (vec!["a", "b"], "c"));
        assert_eq!(split_variable_name("c"), (vec![], "c"));
        assert_eq!(split_variable_name(".."), (vec![], ".."));
        assert_eq!(split_variable_name(""), (vec![], ""));
    }

    #[test]
    fn emit__no_subscribers__does_not_fail() {
        let config = Configuration::new();
        config.set_variable("v", "x");
        assert_eq!(config.get_variable("v"), Some("x".to_owned()));
    }
}
