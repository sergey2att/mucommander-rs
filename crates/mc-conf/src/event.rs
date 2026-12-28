//! Событие изменения конфигурации (порт `ConfigurationEvent`).

use crate::error::ConfError;
use crate::value::{
    ValueList, parse_boolean, parse_double, parse_float, parse_integer, parse_list, parse_long,
};

/// Событие изменения переменной конфигурации.
///
/// Выдаётся подписчикам [`crate::Configuration::subscribe`] при изменении
/// значения (`value` — новое значение) и при удалении переменной
/// (`value` — `None`). Типизированные геттеры повторяют семантику Java:
/// для удалённой переменной числа равны `0`, `bool` — `false`, список —
/// `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigurationEvent {
    variable: String,
    value: Option<String>,
}

impl ConfigurationEvent {
    /// Создаёт событие для переменной `variable` с новым значением `value`.
    pub const fn new(variable: String, value: Option<String>) -> Self {
        Self { variable, value }
    }

    /// Возвращает полное имя изменённой переменной.
    #[must_use]
    pub fn variable(&self) -> &str {
        &self.variable
    }

    /// Возвращает новое значение; `None` означает удаление переменной.
    #[must_use]
    pub fn value(&self) -> Option<&str> {
        self.value.as_deref()
    }

    /// Возвращает значение как `i32` (удалённая переменная — `Ok(0)`).
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidInteger`], если значение не число.
    pub fn integer_value(&self) -> Result<i32, ConfError> {
        parse_integer(self.value())
    }

    /// Возвращает значение как `i64` (удалённая переменная — `Ok(0)`).
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidInteger`], если значение не число.
    pub fn long_value(&self) -> Result<i64, ConfError> {
        parse_long(self.value())
    }

    /// Возвращает значение как `f32` (удалённая переменная — `Ok(0.0)`).
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidFloat`], если значение не число.
    pub fn float_value(&self) -> Result<f32, ConfError> {
        parse_float(self.value())
    }

    /// Возвращает значение как `f64` (удалённая переменная — `Ok(0.0)`).
    ///
    /// # Errors
    ///
    /// [`ConfError::InvalidFloat`], если значение не число.
    pub fn double_value(&self) -> Result<f64, ConfError> {
        parse_double(self.value())
    }

    /// Возвращает значение как `bool` (удалённая переменная — `false`).
    #[must_use]
    pub fn boolean_value(&self) -> bool {
        parse_boolean(self.value())
    }

    /// Возвращает значение как [`ValueList`] (удалённая переменная — `None`).
    #[must_use]
    pub fn list_value(&self, separator: &str) -> Option<ValueList> {
        parse_list(self.value(), separator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(value: Option<&str>) -> ConfigurationEvent {
        ConfigurationEvent::new("var".to_owned(), value.map(str::to_owned))
    }

    #[test]
    fn accessors__set_value__variable_and_value() {
        let event = event(Some("value"));
        assert_eq!(event.variable(), "var");
        assert_eq!(event.value(), Some("value"));
    }

    #[test]
    fn accessors__removed_value__none() {
        let event = event(None);
        assert_eq!(event.value(), None);
    }

    #[test]
    fn integer_value__value_or_removed_or_invalid__parsed_zero_or_error() {
        assert_eq!(event(Some("10")).integer_value(), Ok(10));
        assert_eq!(event(None).integer_value(), Ok(0));
        assert_eq!(
            event(Some("x")).integer_value(),
            Err(ConfError::InvalidInteger("x".to_owned()))
        );
    }

    #[test]
    fn long_value__value_or_removed__parsed_or_zero() {
        assert_eq!(event(Some("15")).long_value(), Ok(15));
        assert_eq!(event(None).long_value(), Ok(0));
        assert!(event(Some("x")).long_value().is_err());
    }

    #[test]
    fn float_value__value_or_removed__parsed_or_zero() {
        assert_eq!(event(Some("10.5")).float_value(), Ok(10.5));
        assert_eq!(event(None).float_value(), Ok(0.0));
        assert!(event(Some("x")).float_value().is_err());
    }

    #[test]
    fn double_value__value_or_removed__parsed_or_zero() {
        assert_eq!(event(Some("15.5")).double_value(), Ok(15.5));
        assert_eq!(event(None).double_value(), Ok(0.0));
        assert!(event(Some("x")).double_value().is_err());
    }

    #[test]
    fn boolean_value__value_or_removed__true_only_for_true() {
        assert!(event(Some("true")).boolean_value());
        assert!(!event(Some("false")).boolean_value());
        assert!(!event(None).boolean_value());
    }

    #[test]
    fn list_value__value_or_removed__list_or_none() {
        let list = event(Some("1;2")).list_value(";").unwrap();
        assert_eq!(list.value_at(1), Some("2"));
        assert_eq!(event(None).list_value(";"), None);
    }

    #[test]
    fn clone_and_eq__events__preserve_fields() {
        let original = event(Some("1"));
        let copy = original.clone();
        assert_eq!(copy, original);
        assert_ne!(copy, event(Some("2")));
        assert!(format!("{original:?}").contains("var"));
    }
}
