//! Headless-модель `EncodingMenu` и `PreferredEncodingsDialog`.
//!
//! Swing-отрисовка остаётся фазе 11; здесь портируется состояние и логика:
//! список пунктов меню из предпочтительных кодировок (с добавлением текущей
//! первой, если её нет в списке), выбор, список слушателей и диалог
//! настройки набора кодировок.

use std::sync::Arc;

use mc_prefs::Preferences;

use crate::charset::available_charsets;
use crate::listener::EncodingListener;
use crate::preferences::{
    default_preferred_encodings, preferred_encodings, set_preferred_encodings,
};

/// Модель меню выбора кодировки (`EncodingMenu`).
pub struct EncodingMenu {
    items: Vec<String>,
    selected: Option<String>,
    listeners: Vec<Arc<dyn EncodingListener>>,
}

impl EncodingMenu {
    /// Создаёт меню из предпочтительных кодировок с указанной выбранной.
    ///
    /// Если `selected` не входит в предпочтительные кодировки, он добавляется
    /// первым пунктом (как в Java `populateMenu`).
    #[must_use]
    pub fn new(preferences: &Preferences, selected: Option<&str>) -> Self {
        let mut menu = Self {
            items: Vec::new(),
            selected: selected.map(str::to_owned),
            listeners: Vec::new(),
        };
        menu.populate(preferences);
        menu
    }

    fn populate(&mut self, preferences: &Preferences) {
        let mut encodings = preferred_encodings(preferences);
        if let Some(selected) = &self.selected
            && !encodings.iter().any(|encoding| encoding == selected)
        {
            encodings.insert(0, selected.clone());
        }
        self.items = encodings;
    }

    /// Перестраивает пункты меню из настроек (пункт «Customize...» в Java
    /// вызывает `removeAll(); populateMenu();`).
    pub fn reload(&mut self, preferences: &Preferences) {
        self.populate(preferences);
    }

    /// Пункты меню в порядке отображения.
    #[must_use]
    pub fn items(&self) -> &[String] {
        &self.items
    }

    /// Текущая выбранная кодировка (`EncodingMenu.getSelectedEncoding`).
    #[must_use]
    pub fn selected_encoding(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Выбирает пункт меню; возвращает `true`, если выбор изменился.
    ///
    /// Неизвестный пункт игнорируется (`false`). В Java при смене пункта
    /// слушатели получают прежнее и новое значения; при `old == null` Java
    /// бросала `NullPointerException`, здесь передаётся `None`.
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

    /// Добавляет слушателя (в Java — `WeakHashMap`, порядок здесь —
    /// порядок добавления).
    pub fn add_encoding_listener(&mut self, listener: Arc<dyn EncodingListener>) {
        self.listeners.push(listener);
    }

    /// Удаляет слушателя по идентичности `Arc` (`Arc::ptr_eq`); возвращает
    /// `true`, если слушатель был найден.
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

/// Модель диалога настройки предпочтительных кодировок
/// (`PreferredEncodingsDialog`).
///
/// Содержит флажки для всех поддерживаемых кодировок
/// ([`available_charsets`]) в отсортированном порядке; на закрытии
/// (`apply`) выбранные кодировки записываются в настройки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreferredEncodingsDialog {
    checkboxes: Vec<(String, bool)>,
}

impl PreferredEncodingsDialog {
    /// Открывает модель диалога с текущими предпочтительными кодировками из
    /// настроек.
    #[must_use]
    pub fn new(preferences: &Preferences) -> Self {
        let selected = preferred_encodings(preferences);
        let checkboxes = available_charsets()
            .into_iter()
            .map(|name| (name.to_owned(), selected.iter().any(|value| value == name)))
            .collect();
        Self { checkboxes }
    }

    /// Флажки: каноническое имя кодировки и признак выбора.
    #[must_use]
    pub fn encodings(&self) -> &[(String, bool)] {
        &self.checkboxes
    }

    /// Отмечает указанные кодировки и снимает отметки с остальных
    /// (`selectCheckboxes`).
    pub fn select_checkboxes(&mut self, selected: &[String]) {
        for (name, checked) in &mut self.checkboxes {
            *checked = selected.iter().any(|value| value == name);
        }
    }

    /// Сбрасывает отметки на умолчания (кнопка «Reset»).
    pub fn reset_to_defaults(&mut self) {
        let defaults = default_preferred_encodings();
        self.select_checkboxes(&defaults);
    }

    /// Ставит/снимает отметку одной кодировки (клик по флажку); возвращает
    /// `false`, если кодировки нет в списке.
    pub fn set_checked(&mut self, encoding: &str, checked: bool) -> bool {
        if let Some(entry) = self.checkboxes.iter_mut().find(|(name, _)| name == encoding) {
            entry.1 = checked;
            true
        } else {
            false
        }
    }

    /// Собирает выбранные кодировки в порядке флажков (`windowClosing`).
    #[must_use]
    pub fn preferred_encodings(&self) -> Vec<String> {
        self.checkboxes
            .iter()
            .filter(|(_, checked)| *checked)
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Сохраняет выбранные кодировки в настройки (закрытие диалога).
    pub fn apply(&self, preferences: &Preferences) -> bool {
        set_preferred_encodings(preferences, &self.preferred_encodings())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::DEFAULT_PREFERRED_ENCODINGS;
    use mc_prefs::MuPreference;
    use mc_testkit::TempDir;
    use std::sync::Mutex;

    fn preferences() -> (TempDir, Preferences) {
        let dir = TempDir::new("encoding-menu").expect("tempdir");
        let preferences = Preferences::new(dir.path().join("preferences.xml")).expect("prefs");
        (dir, preferences)
    }

    #[test]
    fn menu__selected_missing_from_preferred__inserted_first() {
        let (_dir, prefs) = preferences();
        let menu = EncodingMenu::new(&prefs, Some("UTF-32"));
        assert_eq!(menu.items()[0], "UTF-32");
        assert_eq!(menu.items().len(), DEFAULT_PREFERRED_ENCODINGS.len() + 1);
        assert_eq!(menu.selected_encoding(), Some("UTF-32"));
        let menu = EncodingMenu::new(&prefs, Some("KOI8-R"));
        assert!(!menu.items().starts_with(&["KOI8-R".to_owned()]));
        assert_eq!(menu.items().len(), DEFAULT_PREFERRED_ENCODINGS.len());
        let no_selection = EncodingMenu::new(&prefs, None);
        assert_eq!(no_selection.selected_encoding(), None);
        assert_eq!(no_selection.items(), DEFAULT_PREFERRED_ENCODINGS);
    }

    #[test]
    fn menu__select_unknown_same_and_changing__fires_listeners() {
        let (_dir, prefs) = preferences();
        let mut menu = EncodingMenu::new(&prefs, Some("UTF-8"));
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let listener: Arc<dyn EncodingListener> =
            Arc::new(move |old: Option<&str>, new: Option<&str>| {
                sink.lock().expect("lock").push((old.map(str::to_owned), new.map(str::to_owned)));
            });
        menu.add_encoding_listener(Arc::clone(&listener));
        assert!(!menu.select("NO-SUCH"));
        assert!(!menu.select("UTF-8"));
        assert!(menu.select("KOI8-R"));
        assert_eq!(menu.selected_encoding(), Some("KOI8-R"));
        assert_eq!(
            *events.lock().expect("lock"),
            vec![(Some("UTF-8".to_owned()), Some("KOI8-R".to_owned()))]
        );
        assert!(menu.remove_encoding_listener(&listener));
        assert!(!menu.remove_encoding_listener(&listener));
        assert!(menu.select("UTF-8"));
        assert_eq!(events.lock().expect("lock").len(), 1);
    }

    #[test]
    fn menu__null_old_selection_and_reload_with_custom_prefs__keeps_selected() {
        let (_dir, prefs) = preferences();
        let mut menu = EncodingMenu::new(&prefs, None);
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        menu.add_encoding_listener(Arc::new(move |old: Option<&str>, new: Option<&str>| {
            sink.lock().expect("lock").push((old.map(str::to_owned), new.map(str::to_owned)));
        }));
        assert!(menu.select("KOI8-R"));
        assert_eq!(*events.lock().expect("lock"), vec![(None, Some("KOI8-R".to_owned()))]);
        set_preferred_encodings(&prefs, &["UTF-8".to_owned(), "KOI8-R".to_owned()]);
        menu.reload(&prefs);
        assert_eq!(menu.items(), ["UTF-8", "KOI8-R"]);
        assert_eq!(menu.selected_encoding(), Some("KOI8-R"));
    }

    #[test]
    fn dialog__new_reset_toggle_and_apply__updates_preferences() {
        let (_dir, prefs) = preferences();
        set_preferred_encodings(&prefs, &["KOI8-R".to_owned(), "NO-SUCH".to_owned()]);
        let mut dialog = PreferredEncodingsDialog::new(&prefs);
        assert!(dialog.encodings().iter().all(|(name, _)| name != "NO-SUCH"));
        assert!(dialog.encodings().iter().any(|(name, checked)| name == "KOI8-R" && *checked));
        assert_eq!(dialog.preferred_encodings(), ["KOI8-R"]);
        assert!(!dialog.set_checked("NO-SUCH", true));
        assert!(dialog.set_checked("UTF-8", true));
        assert_eq!(dialog.preferred_encodings(), ["KOI8-R".to_owned(), "UTF-8".to_owned()]);
        assert!(dialog.apply(&prefs));
        let saved = preferred_encodings(&prefs);
        assert_eq!(saved, ["KOI8-R".to_owned(), "UTF-8".to_owned()]);
        echo_saved_prefs(&prefs, &saved);
        dialog.reset_to_defaults();
        let mut sorted_defaults: Vec<String> =
            available_charsets().into_iter().map(str::to_owned).collect();
        sorted_defaults.retain(|name| DEFAULT_PREFERRED_ENCODINGS.contains(&name.as_str()));
        assert_eq!(dialog.preferred_encodings(), sorted_defaults);
        dialog.select_checkboxes(&[]);
        assert_eq!(dialog.preferred_encodings(), Vec::<String>::new());
        assert!(dialog.apply(&prefs));
        assert_eq!(prefs.get_string(MuPreference::PreferredEncodings), None);
        assert_eq!(preferred_encodings(&prefs), DEFAULT_PREFERRED_ENCODINGS);
    }

    fn echo_saved_prefs(prefs: &Preferences, saved: &[String]) {
        let stored = prefs.get_string(MuPreference::PreferredEncodings).expect("stored");
        assert_eq!(stored, saved.join(","));
    }
}
