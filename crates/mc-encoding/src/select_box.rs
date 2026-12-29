//! Headless-модель `EncodingSelectBox`.

use std::sync::Arc;

use mc_prefs::Preferences;

use crate::listener::EncodingListener;
use crate::preferences::preferred_encodings;

/// Модель выпадающего списка кодировок (`EncodingSelectBox`).
///
/// При создании выбирает переданную кодировку, если она есть среди
/// предпочтительных, иначе первую из списка (как `populateComboBox`). В
/// Java-оригинале поле `currentEncoding` при этом оставалось `null` из-за
/// ошибки присваивания — здесь модель хранит фактически выбранный пункт.
pub struct EncodingSelectBox {
    items: Vec<String>,
    selected: Option<String>,
    enabled: bool,
    listeners: Vec<Arc<dyn EncodingListener>>,
}

impl EncodingSelectBox {
    /// Создаёт модель списка из предпочтительных кодировок.
    #[must_use]
    pub fn new(preferences: &Preferences, selected: Option<&str>) -> Self {
        let items = preferred_encodings(preferences);
        let selected = selected
            .filter(|encoding| items.iter().any(|item| item == encoding))
            .map(str::to_owned)
            .or_else(|| items.first().cloned());
        Self { items, selected, enabled: true, listeners: Vec::new() }
    }

    /// Пункты списка.
    #[must_use]
    pub fn items(&self) -> &[String] {
        &self.items
    }

    /// Выбранная кодировка (`getSelectedEncoding`); `None`, если список пуст.
    #[must_use]
    pub fn selected_encoding(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Выбирает пункт по значению; возвращает `true`, если выбор изменился.
    ///
    /// Неизвестное значение игнорируется. В Java событие отправлялось и при
    /// `currentEncoding == null`; здесь слушатели получают `None` в старом
    /// значении.
    pub fn select(&mut self, encoding: &str) -> bool {
        if !self.items.iter().any(|item| item == encoding) {
            return false;
        }
        if self.selected.as_deref() == Some(encoding) {
            return false;
        }
        let old = self.selected.replace(encoding.to_owned());
        self.fire_encoding_listener(old.as_deref(), Some(encoding));
        true
    }

    /// Выбирает пункт по индексу (`comboBox.setSelectedIndex`);
    /// `false` для индекса вне списка.
    pub fn select_index(&mut self, index: usize) -> bool {
        let Some(encoding) = self.items.get(index).cloned() else {
            return false;
        };
        self.select(&encoding)
    }

    /// Перестраивает список из настроек после диалога настройки
    /// (`removeAllItems(); populateComboBox(selectedEncoding);`).
    ///
    /// Событие слушателям не отправляется (в Swing `removeAllItems`/`addItem`
    /// не порождают пользовательский выбор).
    pub fn reload(&mut self, preferences: &Preferences, selected: Option<&str>) {
        self.items = preferred_encodings(preferences);
        self.selected = selected
            .filter(|encoding| self.items.iter().any(|item| item == encoding))
            .map(str::to_owned)
            .or_else(|| self.items.first().cloned());
    }

    /// Устанавливает доступность компонента (`setEnabled`).
    pub const fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// `true`, если компонент доступен.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Добавляет слушателя.
    pub fn add_encoding_listener(&mut self, listener: Arc<dyn EncodingListener>) {
        self.listeners.push(listener);
    }

    /// Удаляет слушателя по идентичности `Arc`; возвращает `true`, если он был.
    pub fn remove_encoding_listener(&mut self, listener: &Arc<dyn EncodingListener>) -> bool {
        let before = self.listeners.len();
        self.listeners.retain(|current| !Arc::ptr_eq(current, listener));
        before != self.listeners.len()
    }

    fn fire_encoding_listener(&self, old_encoding: Option<&str>, new_encoding: Option<&str>) {
        for listener in &self.listeners {
            listener.encoding_changed(old_encoding, new_encoding);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::set_preferred_encodings;
    use mc_testkit::TempDir;
    use std::sync::Mutex;

    fn preferences() -> (TempDir, Preferences) {
        let dir = TempDir::new("encoding-select").expect("tempdir");
        let preferences = Preferences::new(dir.path().join("preferences.xml")).expect("prefs");
        (dir, preferences)
    }

    #[test]
    fn new__selected_present_missing_none_and_empty_list__chooses_first() {
        let (_dir, prefs) = preferences();
        let select = EncodingSelectBox::new(&prefs, Some("KOI8-R"));
        assert_eq!(select.selected_encoding(), Some("KOI8-R"));
        let select = EncodingSelectBox::new(&prefs, Some("NO-SUCH"));
        assert_eq!(select.selected_encoding(), Some("UTF-8"));
        let select = EncodingSelectBox::new(&prefs, None);
        assert_eq!(select.selected_encoding(), Some("UTF-8"));
        assert!(select.is_enabled());
        assert!(prefs.set_string(mc_prefs::MuPreference::PreferredEncodings, ","));
        let select = EncodingSelectBox::new(&prefs, Some("UTF-8"));
        assert_eq!(select.selected_encoding(), None);
        assert_eq!(select.items(), Vec::<String>::new());
    }

    #[test]
    fn select_and_select_index__fire_only_on_change_and_ignore_unknown() {
        let (_dir, prefs) = preferences();
        let mut select = EncodingSelectBox::new(&prefs, Some("UTF-8"));
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let listener: Arc<dyn EncodingListener> =
            Arc::new(move |old: Option<&str>, new: Option<&str>| {
                sink.lock().expect("lock").push((old.map(str::to_owned), new.map(str::to_owned)));
            });
        select.add_encoding_listener(Arc::clone(&listener));
        assert!(!select.select("NO-SUCH"));
        assert!(!select.select("UTF-8"));
        assert!(select.select("KOI8-R"));
        assert!(!select.select_index(999));
        assert!(select.select_index(0));
        assert_eq!(
            *events.lock().expect("lock"),
            vec![
                (Some("UTF-8".to_owned()), Some("KOI8-R".to_owned())),
                (Some("KOI8-R".to_owned()), Some("UTF-8".to_owned())),
            ]
        );
        assert!(select.remove_encoding_listener(&listener));
        assert!(!select.remove_encoding_listener(&listener));
        assert!(select.select("Big5"));
        assert_eq!(events.lock().expect("lock").len(), 2);
    }

    #[test]
    fn reload_and_toggle_enabled__no_event_on_reload() {
        let (_dir, prefs) = preferences();
        let mut select = EncodingSelectBox::new(&prefs, Some("KOI8-R"));
        let events = Arc::new(Mutex::new(0_usize));
        let sink = Arc::clone(&events);
        select.add_encoding_listener(Arc::new(move |_: Option<&str>, _: Option<&str>| {
            *sink.lock().expect("lock") += 1;
        }));
        set_preferred_encodings(&prefs, &["UTF-8".to_owned(), "KOI8-R".to_owned()]);
        select.reload(&prefs, Some("KOI8-R"));
        assert_eq!(select.items(), ["UTF-8", "KOI8-R"]);
        assert_eq!(select.selected_encoding(), Some("KOI8-R"));
        assert_eq!(*events.lock().expect("lock"), 0);
        select.reload(&prefs, Some("NO-SUCH"));
        assert_eq!(select.selected_encoding(), Some("UTF-8"));
        assert!(select.select("KOI8-R"));
        assert_eq!(*events.lock().expect("lock"), 1);
        assert!(prefs.set_string(mc_prefs::MuPreference::PreferredEncodings, ","));
        select.reload(&prefs, Some("UTF-8"));
        assert_eq!(select.selected_encoding(), None);
        select.set_enabled(false);
        assert!(!select.is_enabled());
        select.set_enabled(true);
        assert!(select.is_enabled());
    }
}
