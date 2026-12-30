//! Автодополнение путей и локаций для адресной строки.
//!
//! Порт `ui/autocomplete/*` (Java-оригинал, коммит `cb3d4df`):
//!
//! - [`PrefixFilter`] — фильтр по префиксу без учёта регистра;
//! - сервисы дополнений: тома (`VolumesService`), файлы каталога
//!   (`FilesService` — все файлы или только просматриваемые
//!   `FilteredFilesService`), переменные окружения (`SystemVariablesService`);
//! - [`Completer`] — `LocationCompleter` (тома, каталоги, переменные
//!   окружения; закладки — 11.17) и `PathCompleter` (тома, все файлы);
//! - [`Autocomplete`] — состояние всплывающего списка с задержками показа
//!   (`POPUP_DELAY_AT_TEXT_INSERTION` 1500 мс, `..._DELETION` 500 мс,
//!   после принятия пункта 1500 мс), без фоновых потоков — срок проверяется
//!   по `Instant` на кадре (`tick`), как требует R2.
//!
//! Отличия от Java: глобального `FileFactory` нет — сервисы получают
//! [`Vfs`]; закладки (`BookmarksService`) и `ComboboxOptionsCompleter`
//! подключены в 11.17 и 11.25 соответственно.

use std::time::{Duration, Instant};

use mc_vfs_local::LocalFile;

use crate::vfs::Vfs;

/// Максимум видимых строк списка подсказок (`VISIBLE_ROW_COUNT`).
pub const VISIBLE_ROW_COUNT: usize = 10;
/// Задержка показа списка при вводе текста.
pub const POPUP_DELAY_AT_TEXT_INSERTION: Duration = Duration::from_millis(1500);
/// Задержка показа списка при удалении текста.
pub const POPUP_DELAY_AT_TEXT_DELETION: Duration = Duration::from_millis(500);
/// Задержка показа списка после выбора пункта.
pub const POPUP_DELAY_AFTER_ACCEPTING_LIST_ITEM: Duration = Duration::from_millis(1500);

fn eq_ignore_case(first: &str, second: &str) -> bool {
    first.to_lowercase() == second.to_lowercase()
}

fn sort_ignore_case(names: &mut [String]) {
    names.sort_by_cached_key(|name| name.to_lowercase());
}

/// Фильтр строк по префиксу без учёта регистра (`PrefixFilter`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefixFilter {
    prefix: Option<String>,
}

impl PrefixFilter {
    /// Создать фильтр; `None` пропускает все строки.
    #[must_use]
    pub fn create(prefix: Option<&str>) -> Self {
        Self { prefix: prefix.map(str::to_lowercase) }
    }

    /// Принимает ли фильтр строку `input`.
    #[must_use]
    pub fn accept(&self, input: &str) -> bool {
        self.prefix.as_ref().is_none_or(|prefix| input.to_lowercase().starts_with(prefix))
    }

    /// Отфильтровать строки, начинающиеся с префикса.
    #[must_use]
    pub fn filter<'a>(&self, strings: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        strings.into_iter().filter(|string| self.accept(string)).map(str::to_owned).collect()
    }
}

/// Сервис дополнения файлов каталога (`FilesService`/`FilteredFilesService`).
#[derive(Debug, Clone)]
pub struct FilesService {
    browsable_only: bool,
    cached_directory_name: Option<String>,
    cached_directory_date: i64,
    cached_file_names: Vec<String>,
}

impl FilesService {
    /// Все файлы каталога (`AllFilesService`).
    #[must_use]
    pub const fn all() -> Self {
        Self {
            browsable_only: false,
            cached_directory_name: None,
            cached_directory_date: -1,
            cached_file_names: Vec::new(),
        }
    }

    /// Только просматриваемые файлы (`FilteredFilesService(BROWSABLE)`).
    #[must_use]
    pub const fn browsable() -> Self {
        Self {
            browsable_only: true,
            cached_directory_name: None,
            cached_directory_date: -1,
            cached_file_names: Vec::new(),
        }
    }

    /// Возможные дополнения для `path` (имена файлов каталога, начинающиеся с
    /// введённой части имени).
    #[must_use]
    pub fn get_possible_completions(&mut self, vfs: &Vfs, path: &str) -> Vec<String> {
        let Some(index) = path.rfind(['/', '\\']) else {
            return Vec::new();
        };
        let directory_name = &path[..=index];
        let Ok(url) = vfs.parse(directory_name) else {
            return Vec::new();
        };
        let Ok(directory) = vfs.file(&url) else {
            return Vec::new();
        };
        if !directory.exists() {
            return Vec::new();
        }
        let date = directory.date();
        let cached_name = directory.absolute_path_with(directory.is_directory());
        if self.cached_directory_name.as_deref() != Some(cached_name.as_str())
            || self.cached_directory_date != date
        {
            let Ok(children) = directory.children() else {
                return Vec::new();
            };
            let mut names = Vec::with_capacity(children.len());
            for child in children {
                if self.browsable_only && !child.is_browsable() {
                    continue;
                }
                let mut name = child.name().to_owned();
                if child.is_directory() {
                    name.push_str(child.separator());
                }
                names.push(name);
            }
            sort_ignore_case(&mut names);
            self.cached_file_names = names;
            self.cached_directory_name = Some(cached_name);
            self.cached_directory_date = date;
        }
        let prefix = (index + 1 < path.len()).then_some(&path[index + 1..]);
        PrefixFilter::create(prefix).filter(self.cached_file_names.iter().map(String::as_str))
    }

    /// Полный путь для выбранного дополнения.
    #[must_use]
    pub fn complete(&self, selected: &str) -> Option<String> {
        let directory = self.cached_directory_name.as_ref()?;
        self.cached_file_names
            .iter()
            .find(|name| eq_ignore_case(name, selected))
            .map(|name| format!("{directory}{name}"))
    }
}

/// Сервис дополнения томов (`VolumesService`).
#[derive(Debug, Clone)]
pub struct VolumesService {
    roots: Option<Vec<String>>,
    last_suggested: Vec<String>,
}

impl VolumesService {
    /// Тома текущей системы (`LocalFile.get_volumes`); читаются при каждом
    /// запросе, как в Java.
    #[must_use]
    pub const fn new() -> Self {
        Self { roots: None, last_suggested: Vec::new() }
    }

    /// Сервис с явным списком корней (для тестов).
    #[must_use]
    pub fn with_roots(mut roots: Vec<String>) -> Self {
        sort_ignore_case(&mut roots);
        Self { roots: Some(roots), last_suggested: Vec::new() }
    }

    /// Тома, начинающиеся с введённого текста (только пока нет разделителя
    /// пути, как в Java).
    pub fn get_possible_completions(&mut self, path: &str) -> Vec<String> {
        self.last_suggested.clear();
        if !path.contains(['/', '\\']) {
            let roots = self.roots.clone().unwrap_or_else(|| {
                let mut roots: Vec<String> = LocalFile::get_volumes()
                    .into_iter()
                    .map(|volume| volume.absolute_path_with(false))
                    .collect();
                sort_ignore_case(&mut roots);
                roots
            });
            self.last_suggested =
                PrefixFilter::create(Some(path)).filter(roots.iter().map(String::as_str));
        }
        self.last_suggested.clone()
    }

    /// Полный путь тома по выбранному дополнению.
    #[must_use]
    pub fn complete(&self, selected: &str) -> Option<String> {
        self.last_suggested.iter().find(|root| eq_ignore_case(root, selected)).cloned()
    }
}

impl Default for VolumesService {
    fn default() -> Self {
        Self::new()
    }
}

/// Сервис дополнения переменных окружения (`SystemVariablesService`).
#[derive(Debug, Clone)]
pub struct SystemVariablesService {
    cached_key_names: Vec<String>,
}

impl SystemVariablesService {
    /// Прочитать переменные окружения процесса.
    #[must_use]
    pub fn new() -> Self {
        Self::from_names(std::env::vars_os().filter_map(|(name, _)| name.into_string().ok()))
    }

    /// Сервис с явным списком имён переменных (для тестов).
    #[must_use]
    pub fn from_names(names: impl IntoIterator<Item = String>) -> Self {
        let mut keys: Vec<String> = names.into_iter().map(|name| format!("${name}")).collect();
        sort_ignore_case(&mut keys);
        Self { cached_key_names: keys }
    }

    /// Возможные дополнения переменной (`$ИМЯ`).
    #[must_use]
    pub fn get_possible_completions(&self, path: &str) -> Vec<String> {
        PrefixFilter::create(Some(path)).filter(self.cached_key_names.iter().map(String::as_str))
    }

    /// Имя переменной по выбранному дополнению.
    #[must_use]
    pub fn complete(&self, selected: &str) -> Option<String> {
        self.cached_key_names.iter().find(|name| eq_ignore_case(name, selected)).cloned()
    }
}

impl Default for SystemVariablesService {
    fn default() -> Self {
        Self::new()
    }
}

/// Сервис дополнения (вариант вместо трейт-объекта — все реализации свои).
#[derive(Debug, Clone)]
pub enum CompletionService {
    /// Локальные тома.
    Volumes(VolumesService),
    /// Файлы каталога.
    Files(FilesService),
    /// Переменные окружения.
    SystemVariables(SystemVariablesService),
}

impl CompletionService {
    fn get_possible_completions(&mut self, vfs: &Vfs, path: &str) -> Vec<String> {
        match self {
            Self::Volumes(service) => service.get_possible_completions(path),
            Self::Files(service) => service.get_possible_completions(vfs, path),
            Self::SystemVariables(service) => service.get_possible_completions(path),
        }
    }

    fn complete(&self, selected: &str) -> Option<String> {
        match self {
            Self::Volumes(service) => service.complete(selected),
            Self::Files(service) => service.complete(selected),
            Self::SystemVariables(service) => service.complete(selected),
        }
    }
}

/// Дополнение локаций (`LocationCompleter`) или путей (`PathCompleter`).
#[derive(Debug, Clone)]
pub struct Completer {
    services: Vec<CompletionService>,
}

impl Completer {
    /// Дополнение локаций: тома, просматриваемые файлы, переменные окружения
    /// (закладки — 11.17).
    #[must_use]
    pub fn location() -> Self {
        Self {
            services: vec![
                CompletionService::Volumes(VolumesService::new()),
                CompletionService::Files(FilesService::browsable()),
                CompletionService::SystemVariables(SystemVariablesService::new()),
            ],
        }
    }

    /// Дополнение путей: тома и все файлы каталога.
    #[must_use]
    pub fn path() -> Self {
        Self {
            services: vec![
                CompletionService::Volumes(VolumesService::new()),
                CompletionService::Files(FilesService::all()),
            ],
        }
    }

    /// Собрать возможные дополнения из всех сервисов в порядке регистрации
    /// (`getPossibleCompletionsFromServices`).
    #[must_use]
    pub fn get_possible_completions(&mut self, vfs: &Vfs, path: &str) -> Vec<String> {
        let mut result = Vec::new();
        for service in &mut self.services {
            result.extend(service.get_possible_completions(vfs, path));
        }
        result
    }

    /// Превратить выбранное дополнение в полный путь (`tryToCompleteFromServices`).
    #[must_use]
    pub fn try_complete(&self, selected: &str) -> Option<String> {
        self.services.iter().find_map(|service| service.complete(selected))
    }

    /// Обновить список для текста `text`; `None`, если список показывать не
    /// нужно (`Completer.updateListData`): пусто или единственное
    /// дополнение совпадает с введённым именем файла.
    #[must_use]
    pub fn update_list_data(&mut self, vfs: &Vfs, text: &str) -> Option<Vec<String>> {
        let suggestions = self.get_possible_completions(vfs, text);
        if suggestions.is_empty() {
            return None;
        }
        if suggestions.len() == 1 {
            let typed_filename =
                vfs.parse(text).ok().and_then(|url| url.filename().map(str::to_owned));
            if typed_filename.as_deref().is_none_or(|name| eq_ignore_case(name, &suggestions[0])) {
                return None;
            }
        }
        Some(suggestions)
    }

    /// Текст адресной строки после выбора пункта (`updateTextComponent`).
    #[must_use]
    pub fn update_text_component(&self, selected: &str) -> Option<String> {
        self.try_complete(selected)
    }
}

/// Состояние всплывающего списка автодополнения адресной строки.
#[derive(Debug, Clone)]
pub struct Autocomplete {
    completer: Completer,
    visible: bool,
    suggestions: Vec<String>,
    selected: Option<usize>,
    pending_at: Option<Instant>,
}

impl Autocomplete {
    /// Создать автодополнение с указанным дополнением.
    #[must_use]
    pub const fn new(completer: Completer) -> Self {
        Self {
            completer,
            visible: false,
            suggestions: Vec::new(),
            selected: None,
            pending_at: None,
        }
    }

    /// Показан ли список подсказок.
    #[must_use]
    pub const fn visible(&self) -> bool {
        self.visible
    }

    /// Текущие подсказки.
    #[must_use]
    pub fn suggestions(&self) -> &[String] {
        &self.suggestions
    }

    /// Индекс выбранной подсказки.
    #[must_use]
    pub const fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Момент запланированного показа списка.
    #[must_use]
    pub const fn pending_at(&self) -> Option<Instant> {
        self.pending_at
    }

    /// Скрыть список (`hideAutocompletionPopup`) и отменить запланированный
    /// показ (поток в Java перед показом проверяет фокус поля).
    pub fn hide(&mut self) {
        self.visible = false;
        self.suggestions.clear();
        self.selected = None;
        self.pending_at = None;
    }

    /// Запланировать показ списка через `delay` (предыдущий список
    /// скрывается сразу, как в Java `createNewShowingThread`).
    pub fn schedule_show(&mut self, delay: Duration, now: Instant) {
        self.visible = false;
        self.suggestions.clear();
        self.selected = None;
        self.pending_at = Some(now + delay);
    }

    /// Текст изменился в поле: показать сразу, если список уже был открыт,
    /// иначе запланировать задержку ввода/удаления.
    pub fn on_text_edited(&mut self, deletion: bool, now: Instant) {
        let delay = if self.visible {
            Duration::ZERO
        } else if deletion {
            POPUP_DELAY_AT_TEXT_DELETION
        } else {
            POPUP_DELAY_AT_TEXT_INSERTION
        };
        self.schedule_show(delay, now);
    }

    /// Открыть список без задержки (Ctrl+Space или Down при скрытом списке).
    pub fn open_now(&mut self, now: Instant) {
        self.schedule_show(Duration::ZERO, now);
    }

    /// Проверить срок показа списка и обновить данные (`ShowingThread.run`).
    pub fn tick(&mut self, text: &str, vfs: &Vfs, now: Instant) {
        let Some(at) = self.pending_at else {
            return;
        };
        if now < at {
            return;
        }
        self.pending_at = None;
        if let Some(suggestions) = self.completer.update_list_data(vfs, text) {
            self.suggestions = suggestions;
            self.visible = true;
        } else {
            self.visible = false;
            self.suggestions.clear();
        }
        self.selected = None;
    }

    /// Принять подсказку по индексу (`acceptListItem`): вернуть новый текст
    /// поля и запланировать повторный показ через 1500 мс.
    pub fn accept(&mut self, index: usize, now: Instant) -> Option<String> {
        let selected = self.suggestions.get(index).cloned()?;
        let updated = self.completer.update_text_component(&selected);
        self.hide();
        self.pending_at = Some(now + POPUP_DELAY_AFTER_ACCEPTING_LIST_ITEM);
        updated
    }

    /// Выбрать следующую подсказку (`selectNextPossibleValue`).
    pub fn select_next(&mut self) {
        if !self.visible || self.suggestions.is_empty() {
            return;
        }
        let last = self.suggestions.len() - 1;
        self.selected = Some(self.selected.map_or(0, |index| (index + 1).min(last)));
    }

    /// Выбрать предыдущую подсказку (`selectPreviousPossibleValue`).
    pub const fn select_previous(&mut self) {
        if !self.visible {
            return;
        }
        if let Some(index) = self.selected
            && index > 0
        {
            self.selected = Some(index - 1);
        }
    }

    /// Выбрать страницу вперёд (`selectNextPage`).
    pub fn select_next_page(&mut self) {
        if !self.visible || self.suggestions.is_empty() {
            return;
        }
        let last = self.suggestions.len() - 1;
        let next = self.selected.map_or(0, |index| (index + VISIBLE_ROW_COUNT - 1).min(last));
        self.selected = Some(next);
    }

    /// Выбрать страницу назад (`selectPreviousPage`).
    pub const fn select_previous_page(&mut self) {
        if !self.visible {
            return;
        }
        if let Some(index) = self.selected
            && index > 0
        {
            self.selected = Some(index.saturating_sub(VISIBLE_ROW_COUNT - 1));
        }
    }

    /// Выбрать первую подсказку (`selectFirstValue`).
    pub const fn select_first(&mut self) {
        if self.visible && !self.suggestions.is_empty() {
            self.selected = Some(0);
        }
    }

    /// Выбрать последнюю подсказку (`selectLastValue`).
    pub const fn select_last(&mut self) {
        if self.visible && !self.suggestions.is_empty() {
            self.selected = Some(self.suggestions.len() - 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;

    fn temp_tree() -> (TempDir, Vfs) {
        let dir = TempDir::new("gui-autocomplete").expect("temp dir");
        std::fs::create_dir(dir.path().join("alpha")).expect("mkdir");
        std::fs::create_dir(dir.path().join("Beta")).expect("mkdir");
        std::fs::write(dir.path().join("alpha.txt"), b"a").expect("write");
        std::fs::write(dir.path().join("beta.txt"), b"b").expect("write");
        let vfs = Vfs::new();
        (dir, vfs)
    }

    fn dir_prefix(dir: &TempDir) -> String {
        let mut path = dir.path().to_string_lossy().into_owned();
        if !path.ends_with('/') {
            path.push('/');
        }
        path
    }

    #[test]
    fn prefix_filter__none_and_prefix__case_insensitive() {
        let all = PrefixFilter::create(None);
        assert!(all.accept("anything"));
        assert_eq!(all.filter(["a", "b"]), vec!["a", "b"]);
        let filter = PrefixFilter::create(Some("Al"));
        assert!(filter.accept("alpha"));
        assert!(!filter.accept("beta"));
        assert_eq!(filter.filter(["Alpha", "beta", "ALP"]), vec!["Alpha", "ALP"]);
        assert_eq!(PrefixFilter::create(Some("")).filter(["x"]), vec!["x"]);
    }

    #[test]
    fn files_service__all_files__lists_dirs_with_separator_sorted() {
        let (dir, vfs) = temp_tree();
        let mut service = FilesService::all();
        let path = format!("{}al", dir_prefix(&dir));
        let suggestions = service.get_possible_completions(&vfs, &path);
        assert_eq!(suggestions, vec!["alpha.txt", "alpha/"]);
        assert_eq!(service.complete("ALPHA/"), Some(format!("{}alpha/", dir_prefix(&dir))));
        assert_eq!(service.complete("missing"), None);
        // Полное имя каталога с разделителем.
        let loaded = service.get_possible_completions(&vfs, &dir_prefix(&dir));
        assert!(loaded.contains(&"alpha/".to_owned()));
        assert!(loaded.contains(&"Beta/".to_owned()));
        assert!(loaded.contains(&"beta.txt".to_owned()));
        // Без разделителя в пути подсказок нет.
        assert_eq!(service.get_possible_completions(&vfs, "relative").len(), 0);
        // Несуществующий каталог.
        assert_eq!(
            service.get_possible_completions(&vfs, "/definitely/not/existing/dir/x").len(),
            0
        );
    }

    #[test]
    fn files_service__browsable_only__skips_plain_files() {
        let (dir, vfs) = temp_tree();
        let mut service = FilesService::browsable();
        let path = dir_prefix(&dir);
        let suggestions = service.get_possible_completions(&vfs, &path);
        assert!(suggestions.contains(&"alpha/".to_owned()));
        assert!(suggestions.contains(&"Beta/".to_owned()));
        assert!(!suggestions.contains(&"alpha.txt".to_owned()));
        assert!(!suggestions.contains(&"beta.txt".to_owned()));
    }

    #[test]
    fn files_service__cache__reused_for_same_directory_and_reset_for_other() {
        let (dir, vfs) = temp_tree();
        let mut service = FilesService::all();
        let first = service.get_possible_completions(&vfs, &dir_prefix(&dir));
        let second = service.get_possible_completions(&vfs, &dir_prefix(&dir));
        assert_eq!(first, second);
        let other = TempDir::new("gui-autocomplete-other").expect("temp dir 2");
        std::fs::write(other.path().join("only.txt"), b"x").expect("write");
        let third = service.get_possible_completions(&vfs, &dir_prefix(&other));
        assert_eq!(third, vec!["only.txt"]);
    }

    #[test]
    fn files_service__complete_without_cache__none() {
        let service = FilesService::all();
        assert_eq!(service.complete("a"), None);
    }

    #[test]
    fn volumes_service__roots_prefix_and_complete() {
        let mut service = VolumesService::with_roots(vec![
            "Volumes/Data".to_owned(),
            "Users/me".to_owned(),
            "Root".to_owned(),
        ]);
        let roots = service.get_possible_completions("v");
        assert_eq!(roots, vec!["Volumes/Data"]);
        assert_eq!(service.complete("volumes/data"), Some("Volumes/Data".to_owned()));
        assert_eq!(service.complete("/nope"), None);
        // Разделитель в пути — подсказок томов нет.
        assert_eq!(service.get_possible_completions("Volumes/").len(), 0);
        assert_eq!(service.complete("Volumes/Data"), None);
        assert_eq!(service.get_possible_completions("").len(), 3);
        let mut default = VolumesService::default();
        let read_at_call = default.get_possible_completions("");
        assert!(!read_at_call.is_empty() || cfg!(windows));
        assert_eq!(default.roots, None);
    }

    #[test]
    fn system_variables_service__names_and_prefix() {
        let service = SystemVariablesService::from_names(vec![
            "PATH".to_owned(),
            "HOME".to_owned(),
            "home2".to_owned(),
        ]);
        assert_eq!(service.get_possible_completions("$h"), vec!["$HOME", "$home2"]);
        assert_eq!(service.complete("$path"), Some("$PATH".to_owned()));
        assert_eq!(service.complete("$NOPE"), None);
        assert_eq!(service.get_possible_completions("H").len(), 0);
        let _ = SystemVariablesService::new();
        let _ = SystemVariablesService::default();
    }

    #[test]
    fn completer__location_and_path__suggestions_and_selection() {
        let (dir, vfs) = temp_tree();
        let prefix = dir_prefix(&dir);
        let mut location = Completer::location();
        let suggestions = location.get_possible_completions(&vfs, &prefix);
        assert!(suggestions.contains(&"alpha/".to_owned()));
        assert!(!suggestions.contains(&"alpha.txt".to_owned()));
        assert_eq!(location.update_text_component("alpha/"), Some(format!("{prefix}alpha/")));
        assert_eq!(location.update_text_component("missing"), None);

        let mut path = Completer::path();
        let all = path.get_possible_completions(&vfs, &prefix);
        assert!(all.contains(&"alpha.txt".to_owned()));
        assert_eq!(path.update_text_component("alpha.txt"), Some(format!("{prefix}alpha.txt")));
    }

    #[test]
    fn completer__update_list_data__hides_single_matching_or_empty() {
        let (dir, vfs) = temp_tree();
        let prefix = dir_prefix(&dir);
        let mut completer = Completer::path();
        // Пусто → None.
        assert_eq!(completer.update_list_data(&vfs, "/no/such/dir/x"), None);
        // Один пункт, введённое имя совпадает — скрыть.
        let only = TempDir::new("gui-autocomplete-one").expect("temp dir");
        std::fs::write(only.path().join("only.txt"), b"x").expect("write");
        let only_prefix = dir_prefix(&only);
        assert_eq!(completer.update_list_data(&vfs, &format!("{only_prefix}only.txt")), None);
        // Один пункт, введённое имя — другой префикс → показать.
        let shown = completer.update_list_data(&vfs, &format!("{only_prefix}on")).expect("show");
        assert_eq!(shown, vec!["only.txt"]);
        // Несколько пунктов показываются.
        let many = completer.update_list_data(&vfs, &format!("{prefix}alpha")).expect("show");
        assert_eq!(many, vec!["alpha.txt", "alpha/"]);
    }

    #[test]
    fn autocomplete__timing_and_visibility__follow_java_delays() {
        let (dir, vfs) = temp_tree();
        let now = Instant::now();
        let mut autocomplete = Autocomplete::new(Completer::path());
        autocomplete.on_text_edited(false, now);
        assert_eq!(autocomplete.pending_at(), Some(now + POPUP_DELAY_AT_TEXT_INSERTION));
        assert!(!autocomplete.visible());
        let text = format!("{}al", dir_prefix(&dir));
        let almost = now
            + POPUP_DELAY_AT_TEXT_INSERTION.checked_sub(Duration::from_millis(1)).expect("delay");
        autocomplete.tick(&text, &vfs, almost);
        assert!(!autocomplete.visible());
        autocomplete.tick(&text, &vfs, now + POPUP_DELAY_AT_TEXT_INSERTION);
        assert!(autocomplete.visible());
        assert_eq!(autocomplete.suggestions(), &["alpha.txt".to_owned(), "alpha/".to_owned()]);
        assert_eq!(autocomplete.selected(), None);
        // Повторное изменение при открытом списке — задержка 0.
        autocomplete.on_text_edited(true, now);
        assert_eq!(autocomplete.pending_at(), Some(now));
        assert!(!autocomplete.visible());

        // Удаление при скрытом списке — задержка 500 мс.
        autocomplete.hide();
        let t0 = Instant::now();
        autocomplete.on_text_edited(true, t0);
        assert_eq!(autocomplete.pending_at(), Some(t0 + POPUP_DELAY_AT_TEXT_DELETION));
        autocomplete.open_now(t0);
        assert_eq!(autocomplete.pending_at(), Some(t0));
        // open_now показывает список сразу, повторный tick без плана — no-op.
        autocomplete.tick(&text, &vfs, t0);
        assert!(autocomplete.visible());
        autocomplete.tick(&text, &vfs, t0 + Duration::from_millis(10));
        assert!(autocomplete.visible());
    }

    #[test]
    fn autocomplete__selection_navigation__clamps_like_java() {
        let (dir, vfs) = temp_tree();
        let now = Instant::now();
        let mut autocomplete = Autocomplete::new(Completer::path());
        autocomplete.on_text_edited(false, now);
        let text = dir_prefix(&dir);
        autocomplete.tick(&text, &vfs, now + POPUP_DELAY_AT_TEXT_INSERTION);
        assert!(autocomplete.visible());
        // 4 подсказки: alpha/, alpha.txt, Beta/, beta.txt.
        assert_eq!(autocomplete.suggestions().len(), 4);
        autocomplete.select_next();
        assert_eq!(autocomplete.selected(), Some(0));
        autocomplete.select_next();
        assert_eq!(autocomplete.selected(), Some(1));
        autocomplete.select_previous();
        assert_eq!(autocomplete.selected(), Some(0));
        autocomplete.select_previous();
        assert_eq!(autocomplete.selected(), Some(0));
        autocomplete.select_next_page();
        assert_eq!(autocomplete.selected(), Some(3));
        autocomplete.select_previous_page();
        assert_eq!(autocomplete.selected(), Some(0));
        autocomplete.select_last();
        assert_eq!(autocomplete.selected(), Some(3));
        autocomplete.select_next();
        assert_eq!(autocomplete.selected(), Some(3));
        autocomplete.select_first();
        assert_eq!(autocomplete.selected(), Some(0));
        // Скрытый список — операции не меняют состояние.
        autocomplete.hide();
        autocomplete.select_next();
        autocomplete.select_previous();
        autocomplete.select_next_page();
        autocomplete.select_previous_page();
        autocomplete.select_first();
        autocomplete.select_last();
        assert_eq!(autocomplete.selected(), None);
    }

    #[test]
    fn autocomplete__accept__updates_text_and_schedules_repeat() {
        let (dir, vfs) = temp_tree();
        let now = Instant::now();
        let mut autocomplete = Autocomplete::new(Completer::path());
        autocomplete.on_text_edited(false, now);
        let text = format!("{}al", dir_prefix(&dir));
        autocomplete.tick(&text, &vfs, now + POPUP_DELAY_AT_TEXT_INSERTION);
        assert!(autocomplete.visible());
        let later = now + Duration::from_secs(1);
        assert_eq!(autocomplete.accept(1, later), Some(format!("{}alpha/", dir_prefix(&dir))));
        assert!(!autocomplete.visible());
        assert_eq!(autocomplete.pending_at(), Some(later + POPUP_DELAY_AFTER_ACCEPTING_LIST_ITEM));
        // Неверный индекс — без изменений.
        autocomplete.hide();
        assert_eq!(autocomplete.accept(10, later), None);
    }
}
