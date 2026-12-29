//! Модель вкладок панели.
//!
//! Порт поведения `ui/tabs/TabsCollection.java`, `ui/main/tabs/FileTableTabs.java`,
//! `FileTableTab.java` и `FileTableTabHeader.java` (Java-оригинал, коммит `cb3d4df`):
//! коллекция вкладок не бывает пустой (последнюю вкладку закрыть нельзя),
//! заблокированную вкладку закрыть нельзя, заголовок вкладки — фиксированный
//! `title` либо имя каталога локации, длинный заголовок обрезается.
//!
//! Локация вкладки — [`FileUrl`] (11.2); `LocalLocationHistory` подключается
//! в этапе 11.4.

use mc_vfs::FileUrl;

use crate::vfs::is_local;

/// Максимальная длина заголовка вкладки до обрезки (как в `FileTableTabHeader`).
const MAX_HEADER_LEN: usize = 31;
/// Сколько символов оставляет обрезка (в Java `substring(0, 32)` + `…`).
const HEADER_PREFIX_LEN: usize = 32;

/// Вкладка панели (аналог `FileTableTab`/`DefaultFileTableTab`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    location: FileUrl,
    title: Option<String>,
    locked: bool,
}

impl Tab {
    /// Создать незаблокированную вкладку без фиксированного заголовка.
    pub const fn at(location: FileUrl) -> Self {
        Self { location, title: None, locked: false }
    }

    /// Локация вкладки (`FileTableTab.getLocation`).
    pub const fn location(&self) -> &FileUrl {
        &self.location
    }

    /// Задать локацию вкладки (как `FileTableTab.setLocation`).
    pub fn set_location(&mut self, location: FileUrl) {
        self.location = location;
    }

    /// Фиксированный заголовок, если он назначен.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Назначить фиксированный заголовок (`None` — снова выводить из локации).
    pub fn set_title(&mut self, title: Option<impl Into<String>>) {
        self.title = title.map(Into::into);
    }

    /// Заблокирована ли вкладка (заблокированную нельзя закрыть).
    pub const fn is_locked(&self) -> bool {
        self.locked
    }

    /// Заблокировать или разблокировать вкладку (`FileTableTab.setLocked`).
    pub const fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    /// Отображаемый заголовок без обрезки (`FileTableTab.getDisplayableTitle`):
    /// фиксированный `title` либо имя каталога локации; для удалённого хоста —
    /// `host:filename` (для корня — `/`).
    pub fn display_title(&self) -> String {
        self.title.as_ref().map_or_else(|| location_title(&self.location), Clone::clone)
    }

    /// Заголовок для полосы вкладок — как `FileTableTabHeader.setText`:
    /// при длине > 31 берутся первые 32 символа и добавляется `…`
    /// (особенность оригинала: 32-символьный заголовок тоже получает `…`).
    pub fn header_title(&self) -> String {
        truncate_header(&self.display_title())
    }

    /// Идентичность вкладки как в `DefaultFileTableTab.equals`: локация + блокировка.
    pub fn same_as(&self, other: &Self) -> bool {
        self.location == other.location && self.locked == other.locked
    }
}

/// Заголовок из локации (`FileTableTab.createDisplayableTitleFromLocation`):
/// локально — имя файла, для удалённого хоста — `host:filename`, для корня — `/`.
fn location_title(location: &FileUrl) -> String {
    let filename = location.filename().unwrap_or("/");
    if is_local(location) || location.host().is_none() {
        filename.to_owned()
    } else {
        format!("{}:{filename}", location.host().unwrap_or_default())
    }
}

/// Обрезка заголовка вкладки по правилу `FileTableTabHeader.setText`.
fn truncate_header(title: &str) -> String {
    if title.chars().count() > MAX_HEADER_LEN {
        let prefix: String = title.chars().take(HEADER_PREFIX_LEN).collect();
        format!("{prefix}…")
    } else {
        title.to_owned()
    }
}

/// Коллекция вкладок одной панели (аналог `TabsCollection` + `HideableTabbedPane`).
///
/// Инвариант: в коллекции всегда есть хотя бы одна вкладка, `active_index`
/// указывает на существующую вкладку.
#[derive(Debug, Clone)]
pub struct Tabs {
    tabs: Vec<Tab>,
    active_index: usize,
}

impl Tabs {
    /// Коллекция из одной незаблокированной вкладки в указанной локации.
    pub fn new(location: FileUrl) -> Self {
        Self { tabs: vec![Tab::at(location)], active_index: 0 }
    }

    /// Число вкладок.
    pub const fn len(&self) -> usize {
        self.tabs.len()
    }

    /// Пуста ли коллекция (всегда `false`: инвариант — минимум одна вкладка).
    pub const fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// Все вкладки в порядке отображения.
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// Индекс активной вкладки.
    pub const fn active_index(&self) -> usize {
        self.active_index
    }

    /// Активная вкладка.
    pub fn active(&self) -> &Tab {
        // invariant: active_index всегда в пределах tabs (поддерживается методами Tabs)
        &self.tabs[self.active_index]
    }

    /// Активная вкладка для изменения.
    pub fn active_mut(&mut self) -> &mut Tab {
        // invariant: active_index всегда в пределах tabs (поддерживается методами Tabs)
        &mut self.tabs[self.active_index]
    }

    /// Выбрать вкладку по индексу; `false`, если индекс вне диапазона.
    pub const fn select(&mut self, index: usize) -> bool {
        if index < self.tabs.len() {
            self.active_index = index;
            true
        } else {
            false
        }
    }

    /// Добавить вкладку в конец и сделать её активной (`addAndSelectTab`).
    pub fn add_and_select(&mut self, location: FileUrl) {
        self.add_tab_and_select(Tab::at(location));
    }

    /// Добавить готовую вкладку в конец и сделать её активной.
    pub fn add_tab_and_select(&mut self, tab: Tab) {
        self.tabs.push(tab);
        self.active_index = self.tabs.len() - 1;
    }

    /// Можно ли закрыть вкладку по индексу: не последняя и не заблокированная.
    pub fn can_close(&self, index: usize) -> bool {
        self.tabs.get(index).is_some_and(|tab| !tab.locked) && self.tabs.len() > 1
    }

    /// Закрыть вкладку по индексу (`TabsCollection.remove` + `FileTableTabs.removeTab`).
    ///
    /// Отказ (`false`): индекс вне диапазона, вкладка заблокирована или она
    /// последняя. После удаления активный индекс указывает на ближайшую
    /// существующую вкладку (вправо, иначе влево).
    pub fn close(&mut self, index: usize) -> bool {
        if !self.can_close(index) {
            return false;
        }
        self.tabs.remove(index);
        if index < self.active_index {
            self.active_index -= 1;
        } else if index == self.active_index {
            self.active_index = index.min(self.tabs.len() - 1);
        }
        true
    }

    /// Закрыть активную вкладку; `false`, если её закрыть нельзя.
    pub fn close_active(&mut self) -> bool {
        self.close(self.active_index)
    }

    /// Оставить только активную вкладку (`removeOtherTabs`).
    pub fn close_others(&mut self) {
        let active = self.tabs.remove(self.active_index);
        self.tabs = vec![active];
        self.active_index = 0;
    }

    /// Удалить дубликаты вкладок (`removeDuplicateTabs`).
    ///
    /// Активная вкладка сохраняется всегда; из одинаковых (локация + блокировка)
    /// остаётся первая встреченная, кроме случая, когда дубликат — активная вкладка.
    pub fn close_duplicates(&mut self) {
        let active_tab = self.active().clone();
        let mut kept: Vec<Tab> = Vec::with_capacity(self.tabs.len());
        let mut active_new = 0;
        for (index, tab) in self.tabs.iter().enumerate() {
            if index == self.active_index {
                active_new = kept.len();
                kept.push(tab.clone());
            } else if !tab.same_as(&active_tab) && !kept.iter().any(|k| k.same_as(tab)) {
                kept.push(tab.clone());
            }
        }
        self.tabs = kept;
        self.active_index = active_new;
    }

    /// Дублировать активную вкладку (`duplicate`: копия локации, заголовка и блокировки).
    pub fn duplicate_active(&mut self) {
        // Копия наследует локацию, заголовок и блокировку и становится активной.
        let copy = self.active().clone();
        self.add_tab_and_select(copy);
    }

    /// Назначить заголовок активной вкладке (`FileTableTabs.setTitle`).
    pub fn set_active_title(&mut self, title: Option<impl Into<String>>) {
        self.active_mut().set_title(title);
    }

    /// Заблокировать/разблокировать активную вкладку (`lock`/`unlock`).
    pub fn set_active_locked(&mut self, locked: bool) {
        self.active_mut().set_locked(locked);
    }

    /// Задать локацию активной вкладки (смена каталога в панели).
    pub fn set_active_location(&mut self, location: FileUrl) {
        self.active_mut().set_location(location);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vfs::Vfs;

    fn url(location: &str) -> FileUrl {
        Vfs::new().parse(location).expect("url")
    }

    fn path_of(tab: &Tab) -> String {
        tab.location().path().to_owned()
    }

    #[test]
    fn location_title__root__slash() {
        assert_eq!(location_title(&url("/")), "/");
        assert_eq!(location_title(&url("file://localhost/")), "/");
    }

    #[test]
    fn location_title__nested_path_with_trailing_slash__last_segment() {
        assert_eq!(location_title(&url("/home/user/docs")), "docs");
        assert_eq!(location_title(&url("/home/user/docs/")), "docs");
        assert_eq!(location_title(&url("ftp://host/dir/docs")), "host:docs");
        assert_eq!(location_title(&url("ftp://host/")), "host:/");
    }

    #[test]
    fn truncate_header__short_title__unchanged() {
        let title = "a".repeat(31);
        assert_eq!(truncate_header(&title), title);
    }

    #[test]
    fn truncate_header__java_quirk_32_chars__keeps_32_plus_ellipsis() {
        let title = "a".repeat(32);
        assert_eq!(truncate_header(&title), format!("{}…", "a".repeat(32)));
    }

    #[test]
    fn truncate_header__long_title__prefix_32_and_ellipsis() {
        let title = format!("{}TAIL", "b".repeat(40));
        assert_eq!(truncate_header(&title), format!("{}…", "b".repeat(32)));
    }

    #[test]
    fn tab_display_title__no_fixed_title__from_location() {
        let tab = Tab::at(url("/tmp/work"));
        assert_eq!(tab.display_title(), "work");
    }

    #[test]
    fn tab_display_title__fixed_title__overrides_location() {
        let mut tab = Tab::at(url("/tmp/work"));
        tab.set_title(Some("Custom"));
        assert_eq!(tab.display_title(), "Custom");
        assert_eq!(tab.header_title(), "Custom");
    }

    #[test]
    fn tab_set_title__none__falls_back_to_location() {
        let mut tab = Tab::at(url("/tmp/work"));
        tab.set_title(Some("x"));
        tab.set_title(None::<String>);
        assert_eq!(tab.title(), None);
        assert_eq!(tab.display_title(), "work");
    }

    #[test]
    fn tab_header_title__long_location__truncated() {
        let tab = Tab::at(url(&format!("/tmp/{}", "z".repeat(40))));
        assert_eq!(tab.header_title().chars().count(), 33);
        assert!(tab.header_title().ends_with('…'));
    }

    #[test]
    fn tab_same_as__same_location_and_lock__equal() {
        let a = Tab::at(url("/tmp"));
        let mut b = Tab::at(url("/tmp"));
        assert!(a.same_as(&b));
        b.set_locked(true);
        assert!(!a.same_as(&b));
    }

    #[test]
    fn tab_set_location__updates_location() {
        let mut tab = Tab::at(url("/a"));
        tab.set_location(url("/b"));
        assert_eq!(path_of(&tab), "/b");
        assert_eq!(tab.display_title(), "b");
    }

    #[test]
    fn tabs_new__single_active_tab() {
        let tabs = Tabs::new(url("/home"));
        assert_eq!(tabs.len(), 1);
        assert!(!tabs.is_empty());
        assert_eq!(tabs.active_index(), 0);
        assert_eq!(path_of(tabs.active()), "/home");
        assert_eq!(tabs.tabs().len(), 1);
    }

    #[test]
    fn tabs_select__valid_index__activates() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.add_and_select(url("/b"));
        assert!(tabs.select(0));
        assert_eq!(tabs.active_index(), 0);
        assert_eq!(path_of(tabs.active()), "/a");
    }

    #[test]
    fn tabs_select__out_of_range__ignored() {
        let mut tabs = Tabs::new(url("/a"));
        assert!(!tabs.select(5));
        assert_eq!(tabs.active_index(), 0);
    }

    #[test]
    fn tabs_add_and_select__appends_and_activates_last() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.add_and_select(url("/b"));
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active_index(), 1);
        assert_eq!(path_of(tabs.active()), "/b");
    }

    #[test]
    fn tabs_add_tab_and_select__locked_tab__activates() {
        let mut tabs = Tabs::new(url("/a"));
        let mut tab = Tab::at(url("/b"));
        tab.set_locked(true);
        tabs.add_tab_and_select(tab);
        assert_eq!(tabs.len(), 2);
        assert!(tabs.active().is_locked());
    }

    #[test]
    fn tabs_can_close__single_tab__false() {
        let tabs = Tabs::new(url("/a"));
        assert!(!tabs.can_close(0));
    }

    #[test]
    fn tabs_can_close__locked_tab__false() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.add_and_select(url("/b"));
        tabs.set_active_locked(true);
        assert!(!tabs.can_close(1));
        assert!(tabs.can_close(0));
    }

    #[test]
    fn tabs_can_close__out_of_range__false() {
        let tabs = Tabs::new(url("/a"));
        assert!(!tabs.can_close(3));
    }

    #[test]
    fn tabs_close__last_tab__refused() {
        let mut tabs = Tabs::new(url("/a"));
        assert!(!tabs.close(0));
        assert_eq!(tabs.len(), 1);
    }

    #[test]
    fn tabs_close__locked_tab__refused() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.add_and_select(url("/b"));
        tabs.set_active_locked(true);
        assert!(!tabs.close(1));
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active_index(), 1);
    }

    #[test]
    fn tabs_close__sibling_tab__shifts_active_index() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.add_and_select(url("/b"));
        tabs.add_and_select(url("/c"));
        assert!(tabs.close(0));
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active_index(), 1);
        assert_eq!(path_of(tabs.active()), "/c");
    }

    #[test]
    fn tabs_close__active_tab__selects_next_or_previous() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.add_and_select(url("/b"));
        tabs.add_and_select(url("/c"));
        assert!(tabs.close(1));
        assert_eq!(tabs.active_index(), 1);
        assert_eq!(path_of(tabs.active()), "/c");
        assert!(tabs.close(1));
        assert_eq!(tabs.active_index(), 0);
        assert_eq!(path_of(tabs.active()), "/a");
    }

    #[test]
    fn tabs_close_active__no_tabs_left_allowed__false() {
        let mut tabs = Tabs::new(url("/a"));
        assert!(!tabs.close_active());
    }

    #[test]
    fn tabs_close_others__keeps_only_active() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.add_and_select(url("/b"));
        tabs.add_and_select(url("/c"));
        tabs.select(1);
        tabs.close_others();
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs.active_index(), 0);
        assert_eq!(path_of(tabs.active()), "/b");
    }

    #[test]
    fn tabs_close_duplicates__removes_repeats_keeps_active() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.add_and_select(url("/b"));
        tabs.add_and_select(url("/a"));
        tabs.add_and_select(url("/b"));
        tabs.select(2);
        tabs.close_duplicates();
        let locations: Vec<String> = tabs.tabs().iter().map(path_of).collect();
        // Как removeDuplicateTabs в Java: дубликаты активной вкладки удаляются раньше,
        // поэтому порядок оставшихся — [/b, активная /a].
        assert_eq!(locations, ["/b", "/a"]);
        assert_eq!(tabs.active_index(), 1);
        assert_eq!(path_of(tabs.active()), "/a");
    }

    #[test]
    fn tabs_close_duplicates__active_duplicate__active_instance_survives() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.add_and_select(url("/b"));
        tabs.add_and_select(url("/a"));
        tabs.select(2);
        tabs.close_duplicates();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active_index(), 1);
        assert_eq!(path_of(tabs.active()), "/a");
    }

    #[test]
    fn tabs_close_duplicates__locked_differs__kept() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.add_and_select(url("/a"));
        tabs.set_active_locked(true);
        tabs.close_duplicates();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active_index(), 1);
    }

    #[test]
    fn tabs_duplicate_active__appends_copy_and_activates() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.set_active_title(Some("T"));
        tabs.set_active_locked(true);
        tabs.duplicate_active();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active_index(), 1);
        assert_eq!(path_of(tabs.active()), "/a");
        assert_eq!(tabs.active().title(), Some("T"));
        assert!(tabs.active().is_locked());
    }

    #[test]
    fn tabs_set_active_title_and_location__applies_to_active_only() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.add_and_select(url("/b"));
        tabs.set_active_title(Some("B"));
        tabs.set_active_location(url("/b2"));
        assert_eq!(tabs.active().display_title(), "B");
        assert_eq!(path_of(tabs.active()), "/b2");
        assert_eq!(path_of(&tabs.tabs()[0]), "/a");
    }

    #[test]
    fn tabs_set_active_locked__updates_active() {
        let mut tabs = Tabs::new(url("/a"));
        tabs.set_active_locked(true);
        assert!(tabs.active().is_locked());
        assert_eq!(path_of(tabs.active_mut()), "/a");
    }
}
