//! Загрузчики сервисов (`core/module`, без плагинов).
//!
//! В Java `TranslationLoader`, `FileViewersLoader` и `FileEditorsLoader`
//! находят реализации через `ServiceLoader`/`ModuleLayer.boot()`. В Rust
//! динамических плагинов нет: реализации передаются явно. Здесь портированы:
//!
//! - [`load_translation`] — явная замена `TranslationLoader.load()`:
//!   загружает переводчик через [`TranslationServiceProvider`] и записывает
//!   выбранный язык в настройки;
//! - [`OrderedServiceRegistry`] и его специализации [`FileViewersLoader`] /
//!   [`FileEditorsLoader`] — реестр сервисов, отсортированный по убыванию
//!   [`OrderedService::order_priority`] (устойчивая сортировка, как
//!   `List.sort` в Java).
//!
//! Не портированы в 8.9 (см. `docs/BACKLOG.md` #78): Swing-зависимые
//! `BrowsableMenuItemsLoader`/`BrowsableItemsMenuService` (фаза 11),
//! `OperatingSystemsLoader`/`OperatingSystemService` (`DesktopAdapter` —
//! фаза 10) и `ProtocolPanelProvidersLoader`/`ProtocolPanelProviderTracker`
//! (UI протоколов — пропущенные фазы 6–7/11).

use std::sync::Arc;

use mc_prefs::Preferences;
use mc_translator::{Locale, TranslationServiceProvider, TranslatorError};

/// Сервис с приоритетом порядка (`getOrderPriority`).
pub trait OrderedService {
    /// Приоритет: большие значения идут раньше (как `Comparator.reversed()`).
    fn order_priority(&self) -> i32;
}

/// Явный реестр сервисов, отсортированных по убыванию приоритета.
///
/// Как и `addViewerService`/`addEditorService` в Java, каждый добавленный
/// сервис вставляется в конец и список устойчиво сортируется: сервисы с
/// одинаковым приоритетом сохраняют порядок регистрации.
pub struct OrderedServiceRegistry<T: OrderedService + ?Sized> {
    services: Vec<Arc<T>>,
}

impl<T: OrderedService + ?Sized> Default for OrderedServiceRegistry<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: OrderedService + ?Sized> OrderedServiceRegistry<T> {
    /// Создаёт пустой реестр.
    #[must_use]
    pub const fn new() -> Self {
        Self { services: Vec::new() }
    }

    /// Загружает сервисы из явного источника вместо `ServiceLoader.load()`.
    pub fn load<I>(&mut self, services: I)
    where
        I: IntoIterator<Item = Arc<T>>,
    {
        for service in services {
            self.add(service);
        }
    }

    /// Добавляет сервис и пересортировывает реестр.
    pub fn add(&mut self, service: Arc<T>) {
        self.services.push(service);
        self.services.sort_by_key(|service| std::cmp::Reverse(service.order_priority()));
    }

    /// Зарегистрированные сервисы в порядке приоритета.
    #[must_use]
    pub fn services(&self) -> &[Arc<T>] {
        &self.services
    }

    /// Число зарегистрированных сервисов.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.services.len()
    }

    /// `true`, если реестр пуст.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.services.is_empty()
    }
}

/// Реестр сервисов просмотрщиков (`FileViewersLoader`).
pub type FileViewersLoader<T> = OrderedServiceRegistry<T>;

/// Реестр сервисов редакторов (`FileEditorsLoader`).
pub type FileEditorsLoader<T> = OrderedServiceRegistry<T>;

/// Загружает переводчик по настройкам и системной локали (`TranslationLoader`).
///
/// В Java загрузчик получает `TranslationService` через `ServiceLoader` и
/// вызывает `Translator.init`; в Rust встроенный
/// [`TranslationServiceProvider`] создаётся явно, а `Translator` доступен
/// через [`TranslationServiceProvider::translator`].
///
/// # Errors
///
/// [`TranslatorError::Properties`], если встроенный словарь не разбирается.
pub fn load_translation(
    preferences: &Preferences,
    system_locale: &Locale,
) -> Result<TranslationServiceProvider, TranslatorError> {
    TranslationServiceProvider::with_preferences(preferences, system_locale)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mc_prefs::{MuPreference, Preferences};
    use mc_testkit::TempDir;

    use super::*;

    struct Service {
        name: &'static str,
        priority: i32,
    }

    impl OrderedService for Service {
        fn order_priority(&self) -> i32 {
            self.priority
        }
    }

    fn service(name: &'static str, priority: i32) -> Arc<Service> {
        Arc::new(Service { name, priority })
    }

    fn names(registry: &OrderedServiceRegistry<Service>) -> Vec<&'static str> {
        registry.services().iter().map(|service| service.name).collect()
    }

    #[test]
    fn ordered_registry__add_and_load__sorts_descending_stably() {
        let mut registry = FileViewersLoader::new();
        assert!(registry.is_empty());
        assert_eq!(registry.len(), 0);
        registry.add(service("low", 1));
        registry.add(service("high", 20));
        registry.add(service("same_first", 10));
        registry.load([service("same_second", 10), service("top", 30)]);
        assert_eq!(registry.len(), 5);
        assert!(!registry.is_empty());
        assert_eq!(names(&registry), ["top", "high", "same_first", "same_second", "low"]);
    }

    #[test]
    fn ordered_registry__default_and_editors_alias__start_empty() {
        let viewers: FileViewersLoader<Service> = OrderedServiceRegistry::default();
        let editors: FileEditorsLoader<Service> = OrderedServiceRegistry::default();
        assert!(viewers.is_empty());
        assert!(editors.is_empty());
        assert_eq!(editors.services().len(), 0);
    }

    #[test]
    fn load_translation__missing_language_setting__uses_system_locale_and_persists() {
        let dir = TempDir::new("module-translation").expect("temp dir");
        let preferences = Preferences::new(dir.path().join("preferences.xml")).expect("prefs");
        let provider =
            load_translation(&preferences, &Locale::for_language_tag("ru")).expect("translation");
        assert_eq!(provider.locale().tag(), "ru");
        assert_eq!(preferences.get_string(MuPreference::Language).as_deref(), Some("ru"));
        assert_eq!(provider.translator().get("duration.infinite"), "∞");
    }

    #[test]
    fn load_translation__stored_language_setting__takes_precedence() {
        let dir = TempDir::new("module-translation-pref").expect("temp dir");
        let preferences = Preferences::new(dir.path().join("preferences.xml")).expect("prefs");
        preferences.set_string(MuPreference::Language, "de");
        let provider = load_translation(&preferences, &Locale::english()).expect("translation");
        assert_eq!(provider.locale().tag(), "de");
    }
}
