//! Быстрый список папок (quick list).
//!
//! Порт `ui/quicklist/*` и конкретных списков `ui/main/quicklist/*`
//! Java-оригинала (коммит `cb3d4df`): `QuickList`, `QuickListContainer`,
//! `QuickListWithDataList`, `QuickListWithEmptyMsg`, `QuickListWithIcons`,
//! `QuickListWithoutIcons`, `QuickListItem`, `QuickListHeaderItem`,
//! `QuickListEmptyMessageItem`, `QuickListDataList` (рендер, быстрый поиск по
//! списку, навигация с закольцовыванием), а также `QuickLists` и источники
//! данных: родительские каталоги, недавние локации (`GlobalLocationHistory`),
//! недавно запущенные файлы, закладки (до 11.17 пусто), корни томов и вкладки.
//!
//! Отличия от Swing: нет `JPopupMenu`/потоков — попап рисуется поверх панели
//! через `egui::Area`, потоков загрузки иконок нет (иконки берутся из
//! `IconCache` синхронно), а поиск по списку использует общий [`QuickSearch`].

use std::time::Instant;

use egui::{
    Align2, Area, Color32, Event, FontId, Frame, Id, Key, Modifiers, Order, Pos2, Rect, ScrollArea,
    Sense, Stroke, Ui, vec2,
};
use mc_vfs::FileUrl;

use crate::icons::{FileIcon, IconCache};
use crate::quick_search::{DEFAULT_QUICK_SEARCH_TIMEOUT, QuickSearch};
use crate::theme::Palette;
use crate::theme::data::{self, SystemColors, ThemeCache, ThemeData};

/// Отступ внутренней рамки списка (`QuickList.PADDING`).
pub const PADDING: f32 = 2.0;
/// Число видимых строк списка до прокрутки (`QuickListDataList.VISIBLE_ROWS_COUNT`).
pub const VISIBLE_ROW_COUNT: usize = 10;
/// Горизонтальный отступ текста пункта (`QuickListItem.X_AXIS_OFFSET`).
pub const X_AXIS_OFFSET: f32 = 5.0;
/// Максимум элементов в списке недавно запущенных файлов
/// (`RecentExecutedFilesQL.MAX_NUM_OF_ELEMENTS`).
pub const MAX_RECENT_EXECUTED_FILES: usize = 10;

/// Вид быстрого списка (`QuickLists` Java-оригинала).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuickListKind {
    /// Родительские каталоги текущей локации.
    ParentFolders,
    /// Недавно посещённые локации.
    RecentLocations,
    /// Недавно запущенные файлы.
    RecentExecutedFiles,
    /// Закладки.
    Bookmarks,
    /// Корни томов.
    Roots,
    /// Вкладки панели.
    Tabs,
}

impl QuickListKind {
    /// Все виды в порядке ординалов Java-перечисления `QuickLists`.
    pub const ALL: [Self; 6] = [
        Self::ParentFolders,
        Self::RecentLocations,
        Self::RecentExecutedFiles,
        Self::Bookmarks,
        Self::Roots,
        Self::Tabs,
    ];

    /// Идентификатор действия `Show*QL`, открывающего список.
    #[must_use]
    pub const fn action_id(self) -> &'static str {
        match self {
            Self::ParentFolders => "ShowParentFoldersQL",
            Self::RecentLocations => "ShowRecentLocationsQL",
            Self::RecentExecutedFiles => "ShowRecentExecutedFilesQL",
            Self::Bookmarks => "ShowBookmarksQL",
            Self::Roots => "ShowRootFoldersQL",
            Self::Tabs => "ShowTabsQL",
        }
    }

    /// Вид списка по идентификатору действия.
    #[must_use]
    pub fn from_action_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.action_id() == id)
    }

    /// Ключ сообщения пустого списка в словаре.
    #[must_use]
    pub const fn empty_message_key(self) -> &'static str {
        match self {
            Self::ParentFolders => "parent_folders_quick_list.empty_message",
            Self::RecentLocations => "recent_locations_quick_list.empty_message",
            Self::RecentExecutedFiles => "recent_executed_files_quick_list.empty_message",
            Self::Bookmarks => "bookmarks_menu.no_bookmark",
            Self::Roots => "roots_quick_list.empty_message",
            Self::Tabs => "tabs_quick_list.empty_message",
        }
    }
}

/// Действие после выбора пункта быстрого списка.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickListTarget {
    /// Перейти к локации в текущей панели.
    Location(FileUrl),
    /// Выбрать вкладку панели по индексу.
    Tab(usize),
    /// Открыть недавно запущенный файл (ОС-открытие — этап 11.27).
    ExecutedFile(FileUrl),
}

/// Иконка пункта списка (`QuickListWithIcons.itemToIcon`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickListIcon {
    /// Иконка файла из набора `images/file`.
    File(FileIcon),
    /// Замок заблокированной вкладки.
    Lock,
    /// Пустая иконка (`EmptyIcon(8, 9)` для незаблокированной вкладки).
    Empty,
}

/// Пункт быстрого списка.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickListEntry {
    /// Отображаемый текст (`toString` пункта).
    pub label: String,
    /// Иконка пункта.
    pub icon: QuickListIcon,
    /// Действие при выборе.
    pub target: QuickListTarget,
}

impl QuickListEntry {
    /// Пункт с текстом, иконкой и действием.
    #[must_use]
    pub fn new(label: impl Into<String>, icon: QuickListIcon, target: QuickListTarget) -> Self {
        Self { label: label.into(), icon, target }
    }
}

/// Действие, выбранное в быстром списке за кадр/нажатие клавиши.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickListAction {
    /// Список остаётся открытым.
    None,
    /// Выбран пункт — его нужно выполнить.
    Accept(Box<QuickListTarget>),
    /// Список закрыт без выбора (Esc/Tab/клик снаружи).
    Close,
}

/// Модель открытого быстрого списка.
#[derive(Debug, Clone)]
pub struct QuickList {
    kind: QuickListKind,
    header: String,
    empty_message: String,
    entries: Vec<QuickListEntry>,
    selected: Option<usize>,
    search: QuickSearch,
    fresh: bool,
}

impl QuickList {
    /// Создать список; при непустых пунктах выбран первый (`setSelectedIndex(0)`).
    #[must_use]
    pub fn new(
        kind: QuickListKind,
        header: impl Into<String>,
        empty_message: impl Into<String>,
        entries: Vec<QuickListEntry>,
    ) -> Self {
        let selected = if entries.is_empty() { None } else { Some(0) };
        Self {
            kind,
            header: header.into(),
            empty_message: empty_message.into(),
            entries,
            selected,
            search: QuickSearch::new(DEFAULT_QUICK_SEARCH_TIMEOUT),
            fresh: true,
        }
    }

    /// Вид списка.
    #[must_use]
    pub const fn kind(&self) -> QuickListKind {
        self.kind
    }

    /// Заголовок списка (`QuickListHeaderItem`).
    #[must_use]
    pub fn header(&self) -> &str {
        &self.header
    }

    /// Сообщение пустого списка (`QuickListEmptyMessageItem`).
    #[must_use]
    pub fn empty_message(&self) -> &str {
        &self.empty_message
    }

    /// Пункты списка.
    #[must_use]
    pub fn entries(&self) -> &[QuickListEntry] {
        &self.entries
    }

    /// Список пуст (показывается сообщение).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Индекс выбранного пункта.
    #[must_use]
    pub const fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    /// Выбранный пункт.
    #[must_use]
    pub fn selected_entry(&self) -> Option<&QuickListEntry> {
        self.selected.and_then(|index| self.entries.get(index))
    }

    /// Активен ли быстрый поиск по списку (`QuickListQuickSearch`).
    #[must_use]
    pub const fn is_search_active(&self) -> bool {
        self.search.is_active()
    }

    /// Строка быстрого поиска по списку.
    #[must_use]
    pub fn search_string(&self) -> &str {
        self.search.search_string()
    }

    /// Совпадает ли пункт с активным поиском (иначе затемняется).
    #[must_use]
    pub fn matches(&self, index: usize) -> bool {
        if !self.search.is_active() {
            return true;
        }
        self.entries.get(index).is_some_and(|entry| self.search.matches(&entry.label))
    }

    /// Выбрать пункт по индексу; `false`, если индекс вне диапазона.
    pub const fn select(&mut self, index: usize) -> bool {
        if index < self.entries.len() {
            self.selected = Some(index);
            true
        } else {
            false
        }
    }

    /// Перейти к следующему пункту по кругу (стрелка вниз без поиска).
    pub fn select_next(&mut self) -> bool {
        let count = self.entries.len();
        if count == 0 {
            return false;
        }
        let next = self.selected.map_or(0, |index| (index + 1) % count);
        self.selected = Some(next);
        true
    }

    /// Перейти к предыдущему пункту по кругу (стрелка вверх без поиска).
    pub fn select_previous(&mut self) -> bool {
        let count = self.entries.len();
        if count == 0 {
            return false;
        }
        let previous =
            self.selected.map_or(count - 1, |index| if index == 0 { count - 1 } else { index - 1 });
        self.selected = Some(previous);
        true
    }

    /// Удалить последний символ поиска и найти лучшее совпадение
    /// (`QuickListQuickSearch.keyPressed`: Backspace).
    pub fn search_backspace(&mut self, now: Instant) {
        if !self.search.is_active() {
            return;
        }
        self.search.backspace(now);
        if self.search.is_active() {
            self.find_best_match();
        }
    }

    /// Добавить символ в строку поиска и выбрать лучшее совпадение.
    pub fn append_search_char(&mut self, ch: char, now: Instant) {
        self.search.append_char(ch, now);
        self.find_best_match();
    }

    /// Остановить поиск по Esc; возвращает `true`, если поиск был активен
    /// (иначе Esc закрывает список).
    pub const fn escape_search(&mut self) -> bool {
        if self.search.is_active() {
            self.search.stop();
            true
        } else {
            false
        }
    }

    /// Остановить поиск по таймауту бездействия (`QuickSearch.tick`).
    pub fn tick(&mut self, now: Instant) -> bool {
        self.search.tick(now)
    }

    /// Найти лучшее совпадение поиска с начала списка.
    fn find_best_match(&mut self) {
        let count = self.entries.len();
        if let Some(index) =
            self.search.find_match(0, true, true, count, |row| self.entries[row].label.as_str())
        {
            self.selected = Some(index);
        }
    }

    /// Найти следующее/предыдущее совпадение от выбранного пункта.
    fn find_match_from_selected(&mut self, descending: bool) {
        let Some(selected) = self.selected else {
            return;
        };
        let start = selected.cast_signed() + if descending { 1 } else { -1 };
        let count = self.entries.len();
        if let Some(index) = self
            .search
            .find_match(start, descending, false, count, |row| self.entries[row].label.as_str())
        {
            self.selected = Some(index);
        }
    }

    /// Обработать нажатие клавиши списка (`QuickListQuickSearch.keyPressed`).
    pub fn handle_key(&mut self, key: Key, modifiers: &Modifiers, now: Instant) -> QuickListAction {
        let plain = !modifiers.any();
        if key == Key::Escape {
            return if self.escape_search() {
                QuickListAction::None
            } else {
                QuickListAction::Close
            };
        }
        if key == Key::Enter {
            return self.selected_entry().map_or(QuickListAction::Close, |entry| {
                QuickListAction::Accept(Box::new(entry.target.clone()))
            });
        }
        if key == Key::Tab {
            return QuickListAction::Close;
        }
        if key == Key::Backspace && plain {
            self.search_backspace(now);
            return QuickListAction::None;
        }
        if matches!(key, Key::ArrowUp | Key::ArrowDown) && plain {
            let down = key == Key::ArrowDown;
            if self.search.is_active() {
                self.find_match_from_selected(down);
            } else if down {
                self.select_next();
            } else {
                self.select_previous();
            }
        }
        QuickListAction::None
    }

    /// Обработать ввод текста для быстрого поиска по списку.
    pub fn handle_text(&mut self, text: &str, modifiers: &Modifiers, now: Instant) {
        for ch in text.chars() {
            if QuickSearch::is_valid_character(ch, modifiers) {
                self.append_search_char(ch, now);
            }
        }
    }
}

/// Список недавно запущенных файлов (`RecentExecutedFilesQL.list`).
#[derive(Debug, Clone, Default)]
pub struct RecentExecutedFiles {
    files: Vec<FileUrl>,
}

impl RecentExecutedFiles {
    /// Пустой список.
    #[must_use]
    pub const fn new() -> Self {
        Self { files: Vec::new() }
    }

    /// Файлы в порядке от самого свежего.
    #[must_use]
    pub fn files(&self) -> &[FileUrl] {
        &self.files
    }

    /// Добавить файл в начало, убрать дубликат и ограничить длину.
    ///
    /// Повторяет особенность Java (`if (!list.remove(file) && list.size() >
    /// MAX_NUM_OF_ELEMENTS) list.removeLast()`): первая переполненная вставка
    /// даёт 11 элементов, дальше список держится на 11.
    pub fn add_file(&mut self, file: FileUrl) {
        if let Some(position) = self.files.iter().position(|existing| *existing == file) {
            self.files.remove(position);
        } else if self.files.len() > MAX_RECENT_EXECUTED_FILES {
            let _ = self.files.pop();
        }
        self.files.insert(0, file);
    }
}

/// Родительские каталоги локации от ближайшего к корню
/// (`ParentFoldersQL.populateParentFolders`).
#[must_use]
pub fn parent_folders(current: &FileUrl) -> Vec<FileUrl> {
    let mut parents = Vec::new();
    let mut folder = current.clone();
    while let Some(parent) = folder.parent() {
        parents.push(parent.clone());
        folder = parent;
    }
    parents
}

/// Недавние локации без текущей, от свежей к старой
/// (`RecentLocationsQL.getData`).
#[must_use]
pub fn recent_locations(history: &[FileUrl], current: &FileUrl) -> Vec<FileUrl> {
    history.iter().rev().filter(|url| *url != current).cloned().collect()
}

/// Корни томов (`RootFoldersQL.getData` / `LocalFile.getVolumes`); в порте
/// локальная ФС без Windows-дисков — единственный корень `/`.
#[must_use]
pub fn root_folders(root: &FileUrl) -> Vec<FileUrl> {
    vec![root.clone()]
}

/// Цвета быстрого списка из данных темы (`QuickListHeaderItem`,
/// `QuickListDataListItemRenderer`, `QuickListEmptyMessageItem`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickListColors {
    /// Фон заголовка (`QUICK_LIST_HEADER_BACKGROUND_COLOR`).
    pub header_bg: Color32,
    /// Второй цвет градиента заголовка
    /// (`QUICK_LIST_HEADER_SECONDARY_BACKGROUND_COLOR`).
    pub header_secondary_bg: Color32,
    /// Текст заголовка (`QUICK_LIST_HEADER_FOREGROUND_COLOR`).
    pub header_fg: Color32,
    /// Фон пункта (`QUICK_LIST_ITEM_BACKGROUND_COLOR`).
    pub item_bg: Color32,
    /// Текст пункта (`QUICK_LIST_ITEM_FOREGROUND_COLOR`).
    pub item_fg: Color32,
    /// Фон выбранного пункта (`QUICK_LIST_SELECTED_ITEM_BACKGROUND_COLOR`).
    pub selected_bg: Color32,
    /// Текст выбранного пункта (`QUICK_LIST_SELECTED_ITEM_FOREGROUND_COLOR`).
    pub selected_fg: Color32,
    /// Фон пункта, не совпавшего с поиском (`ThemeCache.unmatchedBackground`).
    pub unmatched_bg: Color32,
    /// Текст пункта, не совпавшего с поиском (`ThemeCache.unmatchedForeground`).
    pub unmatched_fg: Color32,
}

impl QuickListColors {
    /// Построить цвета по данным темы и системным цветам.
    #[must_use]
    pub fn from_theme(data: &ThemeData, system: &SystemColors) -> Self {
        use data::colors::{
            QUICK_LIST_HEADER_BACKGROUND_COLOR, QUICK_LIST_HEADER_FOREGROUND_COLOR,
            QUICK_LIST_HEADER_SECONDARY_BACKGROUND_COLOR, QUICK_LIST_ITEM_BACKGROUND_COLOR,
            QUICK_LIST_ITEM_FOREGROUND_COLOR, QUICK_LIST_SELECTED_ITEM_BACKGROUND_COLOR,
            QUICK_LIST_SELECTED_ITEM_FOREGROUND_COLOR,
        };
        let cache = ThemeCache::from_theme(data, system);
        Self {
            header_bg: data.get_color(QUICK_LIST_HEADER_BACKGROUND_COLOR, system).to_color32(),
            header_secondary_bg: data
                .get_color(QUICK_LIST_HEADER_SECONDARY_BACKGROUND_COLOR, system)
                .to_color32(),
            header_fg: data.get_color(QUICK_LIST_HEADER_FOREGROUND_COLOR, system).to_color32(),
            item_bg: data.get_color(QUICK_LIST_ITEM_BACKGROUND_COLOR, system).to_color32(),
            item_fg: data.get_color(QUICK_LIST_ITEM_FOREGROUND_COLOR, system).to_color32(),
            selected_bg: data
                .get_color(QUICK_LIST_SELECTED_ITEM_BACKGROUND_COLOR, system)
                .to_color32(),
            selected_fg: data
                .get_color(QUICK_LIST_SELECTED_ITEM_FOREGROUND_COLOR, system)
                .to_color32(),
            unmatched_bg: cache.unmatched_background.to_color32(),
            unmatched_fg: cache.unmatched_foreground.to_color32(),
        }
    }
}

/// Предпочтительный размер попапа (`QuickList.getPreferredSize`).
///
/// `max_item_width` — максимальная ширина заголовка/пункта/сообщения;
/// `rows` — число видимых строк (не больше [`VISIBLE_ROW_COUNT`] для данных,
/// 1 для пустого сообщения); `row_height` — высота строки данных.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn preferred_size(
    container_width: f32,
    max_item_width: f32,
    header_height: f32,
    rows: usize,
    row_height: f32,
) -> egui::Vec2 {
    let width = (max_item_width.max(PADDING) * 1.05).max(container_width / 2.0).ceil();
    let height = (rows as f32).mul_add(row_height, PADDING + header_height).ceil();
    vec2(width, height)
}

/// Позиция попапа относительно панели (`FolderPanel.calcQuickListPosition`):
/// по центру панели, ниже адресной строки на треть свободного места.
#[must_use]
pub fn popup_rect(panel_rect: Rect, location_bottom: f32, size: egui::Vec2) -> Rect {
    let x = (panel_rect.width() - size.x).max(0.0) / 2.0;
    let y = location_bottom + (panel_rect.height() - size.y).max(0.0) / 3.0;
    Rect::from_min_size(Pos2::new(panel_rect.min.x + x, panel_rect.min.y + y), size)
}

/// Нарисовать горизонтальный градиент (заголовок списка).
fn paint_gradient(ui: &Ui, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Высота строки по размеру шрифта (`QuickListItem`: `font.getSize() * 1.5`).
fn row_height(font: &FontId) -> f32 {
    (font.size * 1.5).max(18.0)
}

/// Нарисовать иконку пункта; вернуть ширину занятой области.
fn paint_icon(
    ui: &Ui,
    icons: &mut IconCache,
    rect: Rect,
    icon: QuickListIcon,
    tint: Color32,
) -> f32 {
    const ICON_SIZE: f32 = 16.0;
    match icon {
        QuickListIcon::Empty => 0.0,
        QuickListIcon::File(file_icon) => {
            let icon_rect = Rect::from_min_size(
                Pos2::new(rect.min.x + X_AXIS_OFFSET, rect.center().y - ICON_SIZE / 2.0),
                vec2(ICON_SIZE, ICON_SIZE),
            );
            if let Some(texture) =
                icons.texture(ui.ctx(), file_icon.name, crate::icons::BASE_ICON_DIMENSION)
            {
                ui.painter().image(
                    texture.id(),
                    icon_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            ICON_SIZE + 4.0
        }
        QuickListIcon::Lock => {
            let icon_rect = Rect::from_min_size(
                Pos2::new(rect.min.x + X_AXIS_OFFSET, rect.center().y - ICON_SIZE / 2.0),
                vec2(ICON_SIZE, ICON_SIZE),
            );
            if let Some(texture) =
                icons.texture(ui.ctx(), crate::icons::LOCK_ICON, crate::icons::BASE_ICON_DIMENSION)
            {
                ui.painter().image(
                    texture.id(),
                    icon_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    tint,
                );
            }
            ICON_SIZE + 4.0
        }
    }
}

/// Нарисовать пункт списка (фон, иконка, текст); вернуть `Response`.
#[allow(clippy::too_many_arguments)]
fn show_entry_row(
    ui: &Ui,
    icons: &mut IconCache,
    entry: &QuickListEntry,
    rect: Rect,
    selected: bool,
    matches: bool,
    colors: &QuickListColors,
    font: &FontId,
) {
    let (bg, fg) = if selected {
        (colors.selected_bg, colors.selected_fg)
    } else if matches {
        (colors.item_bg, colors.item_fg)
    } else {
        (colors.unmatched_bg, colors.unmatched_fg)
    };
    ui.painter().rect_filled(rect, 0.0, bg);
    let icon_width = paint_icon(ui, icons, rect, entry.icon, fg);
    let text_x = rect.min.x
        + X_AXIS_OFFSET
        + if matches!(entry.icon, QuickListIcon::Empty) { 0.0 } else { icon_width };
    let painter = ui.painter().with_clip_rect(rect);
    painter.text(
        Pos2::new(text_x, rect.center().y),
        Align2::LEFT_CENTER,
        &entry.label,
        font.clone(),
        fg,
    );
}

/// Нарисовать открытый список поверх панели и обработать ввод.
///
/// Первый кадр после открытия только рисуется: событие, которым список был
/// вызван (клик по меню или горячая клавиша), не должно его сразу закрыть.
#[allow(clippy::too_many_arguments, clippy::cast_precision_loss)]
pub fn show_quick_list(
    ui: &mut Ui,
    panel_rect: Rect,
    location_bottom: f32,
    list: &mut QuickList,
    colors: &QuickListColors,
    palette: Palette,
    cache: &ThemeCache,
    icons: &mut IconCache,
    now: Instant,
) -> QuickListAction {
    let header_font = cache.font(data::fonts::QUICK_LIST_HEADER_FONT).font_id();
    let item_font = cache.font(data::fonts::QUICK_LIST_ITEM_FONT).font_id();
    let header_height = row_height(&header_font);
    let item_height = row_height(&item_font).max(18.0);

    let measure = |text: &str, font: &FontId| {
        ui.ctx()
            .fonts_mut(|fonts| fonts.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE))
            .size()
            .x
    };
    let mut max_width = measure(list.header(), &header_font);
    if list.is_empty() {
        max_width = max_width.max(measure(list.empty_message(), &item_font));
    } else {
        for entry in list.entries() {
            max_width = max_width.max(measure(&entry.label, &item_font));
        }
    }
    let rows = if list.is_empty() { 1 } else { list.entries().len().min(VISIBLE_ROW_COUNT) };
    let content_height = item_height * rows as f32;
    let size = preferred_size(panel_rect.width(), max_width, header_height, rows, item_height);
    let popup = popup_rect(panel_rect, location_bottom, size);

    let fresh = list.fresh;
    list.fresh = false;
    let mut action = QuickListAction::None;
    if !fresh {
        let events = ui.input(|input| input.events.clone());
        let modifiers = ui.input(|input| input.modifiers);
        for event in events {
            match event {
                Event::Key { key, pressed: true, modifiers: key_modifiers, .. } => {
                    match list.handle_key(key, &key_modifiers, now) {
                        QuickListAction::None => {}
                        other => {
                            if action == QuickListAction::None {
                                action = other;
                            }
                        }
                    }
                }
                Event::Text(text) => list.handle_text(&text, &modifiers, now),
                _ => {}
            }
        }
    }

    let width = popup.width();
    let mut clicked = None;
    let area = Area::new(Id::unique("mc-quick-list"))
        .order(Order::Foreground)
        .fixed_pos(popup.min)
        .show(ui.ctx(), |ui| {
            Frame::NONE
                .fill(colors.item_bg)
                .stroke(Stroke::new(1.0, palette.border))
                .inner_margin(1.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    ui.set_width((width - 2.0).max(1.0));
                    let (header_rect, _) =
                        ui.allocate_exact_size(vec2(width - 2.0, header_height), Sense::hover());
                    paint_gradient(ui, header_rect, colors.header_bg, colors.header_secondary_bg);
                    ui.painter().text(
                        Pos2::new(header_rect.min.x + X_AXIS_OFFSET, header_rect.center().y),
                        Align2::LEFT_CENTER,
                        list.header(),
                        header_font.clone(),
                        colors.header_fg,
                    );
                    if list.is_empty() {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(width - 2.0, item_height), Sense::hover());
                        ui.painter().rect_filled(rect, 0.0, colors.item_bg);
                        ui.painter().text(
                            Pos2::new(rect.min.x + X_AXIS_OFFSET, rect.center().y),
                            Align2::LEFT_CENTER,
                            list.empty_message(),
                            item_font.clone(),
                            colors.item_fg,
                        );
                        return;
                    }
                    let count = list.entries().len();
                    let selected = list.selected_index();
                    let search_active = list.is_search_active();
                    ScrollArea::vertical()
                        .id_salt("mc-quick-list-scroll")
                        .max_height(content_height)
                        .auto_shrink([false, true])
                        .show_rows(ui, item_height, count, |ui, range| {
                            for index in range {
                                let entry = &list.entries()[index];
                                let (rect, response) = ui.allocate_exact_size(
                                    vec2(width - 2.0, item_height),
                                    Sense::click(),
                                );
                                let matches = !search_active || list.search.matches(&entry.label);
                                show_entry_row(
                                    ui,
                                    icons,
                                    entry,
                                    rect,
                                    selected == Some(index),
                                    matches,
                                    colors,
                                    &item_font,
                                );
                                if selected == Some(index) {
                                    ui.scroll_to_rect(rect, None);
                                }
                                if response.double_clicked() {
                                    clicked = Some((index, true));
                                } else if response.clicked() {
                                    clicked = Some((index, false));
                                }
                            }
                        });
                });
        });

    if !fresh
        && action == QuickListAction::None
        && ui.input(|input| input.pointer.any_click())
        && let Some(pos) = ui.input(|input| input.pointer.interact_pos())
        && !area.response.rect.contains(pos)
    {
        return QuickListAction::Close;
    }
    if let Some((index, double)) = clicked {
        list.select(index);
        if double {
            return list.selected_entry().map_or(QuickListAction::None, |entry| {
                QuickListAction::Accept(Box::new(entry.target.clone()))
            });
        }
    }
    action
}

/// Заголовок списка по подписи действия из реестра.
#[must_use]
pub fn quick_list_header(
    kind: QuickListKind,
    actions: &crate::actions::ActionRegistry,
    translator: &mc_translator::Translator,
) -> String {
    let id = crate::actions::ActionId::generic(kind.action_id());
    let Some(label) = actions.action_label(&id, translator) else {
        return translator.get(kind.action_id());
    };
    label
}

/// Иконка файла для пункта списка (как `QuickListWithIcons.getIconOfFile`).
#[must_use]
pub fn file_icon_for(vfs: &crate::vfs::Vfs, url: &FileUrl) -> QuickListIcon {
    let Ok(file) = vfs.file(url) else {
        return QuickListIcon::File(FileIcon {
            name: crate::icons::DISCONNECTED_ICON,
            symlink: false,
        });
    };
    let stat = mc_vfs::FileStat::of(&*file);
    if stat.exists {
        QuickListIcon::File(crate::icons::file_icon(&file, &stat, false))
    } else {
        QuickListIcon::File(FileIcon { name: crate::icons::DISCONNECTED_ICON, symlink: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeKind;
    use crate::vfs::Vfs;
    use egui::{Context, RawInput};

    fn url(location: &str) -> FileUrl {
        Vfs::new().parse(location).expect("url")
    }

    fn entry(label: &str, target: &str) -> QuickListEntry {
        QuickListEntry::new(label, QuickListIcon::Empty, QuickListTarget::Location(url(target)))
    }

    fn list_with(labels: &[&str]) -> QuickList {
        let entries = labels
            .iter()
            .enumerate()
            .map(|(index, label)| entry(label, &format!("/target{index}")))
            .collect();
        QuickList::new(QuickListKind::RecentLocations, "Header", "Empty", entries)
    }

    fn context() -> Context {
        Context::default()
    }

    fn frame(ctx: &Context, list: &mut QuickList, events: Vec<Event>) -> QuickListAction {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            events,
            ..Default::default()
        };
        let kind = ThemeKind::MaterialLight;
        let system = SystemColors::from_palette(&kind.palette());
        let data = ThemeData::new();
        let colors = QuickListColors::from_theme(&data, &system);
        let cache = ThemeCache::from_theme(&data, &system);
        let palette = kind.palette();
        let mut icons = IconCache::new();
        let mut action = QuickListAction::None;
        ctx.run_ui(input, |ui| {
            action = show_quick_list(
                ui,
                Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0)),
                28.0,
                list,
                &colors,
                palette,
                &cache,
                &mut icons,
                std::time::Instant::now(),
            );
        })
        .drop_without_applying_deltas();
        action
    }

    #[test]
    fn kind__action_id_roundtrip_and_keys() {
        for kind in QuickListKind::ALL {
            assert_eq!(QuickListKind::from_action_id(kind.action_id()), Some(kind));
            assert_ne!(kind.empty_message_key(), "");
        }
        assert_eq!(QuickListKind::from_action_id("Nope"), None);
        assert_eq!(QuickListKind::ParentFolders.action_id(), "ShowParentFoldersQL");
        assert_eq!(QuickListKind::Tabs.empty_message_key(), "tabs_quick_list.empty_message");
    }

    #[test]
    fn new__empty_and_non_empty__selection_and_accessors() {
        let empty = QuickList::new(QuickListKind::Roots, "Header", "No roots", Vec::new());
        assert!(empty.is_empty());
        assert_eq!(empty.selected_index(), None);
        assert_eq!(empty.selected_entry(), None);
        assert_eq!(empty.kind(), QuickListKind::Roots);
        assert_eq!(empty.header(), "Header");
        assert_eq!(empty.empty_message(), "No roots");
        assert_eq!(empty.entries(), []);

        let mut list = list_with(&["a", "b"]);
        assert!(!list.is_empty());
        assert_eq!(list.selected_index(), Some(0));
        assert_eq!(list.selected_entry().expect("selected").label, "a");
        assert!(list.matches(0));
        assert!(list.matches(99));
        list.handle_text("a", &Modifiers::NONE, Instant::now());
        assert!(!list.matches(99));
    }

    #[test]
    fn select_and_arrows__bounds_and_wrap__match_java() {
        let mut list = list_with(&["a", "b", "c"]);
        assert!(list.select(2));
        assert_eq!(list.selected_index(), Some(2));
        assert!(!list.select(3));
        assert_eq!(list.selected_index(), Some(2));
        assert!(list.select_next());
        assert_eq!(list.selected_index(), Some(0));
        assert!(list.select_previous());
        assert_eq!(list.selected_index(), Some(2));
        let mut empty = list_with(&[]);
        assert!(!empty.select_next());
        assert!(!empty.select_previous());
        assert!(!empty.select(0));
    }

    #[test]
    fn search__append_backspace_escape_and_match_navigation() {
        let now = Instant::now();
        let mut list = list_with(&["alpha", "beta", "gamma", "alps"]);
        list.handle_text("al", &Modifiers::NONE, now);
        assert!(list.is_search_active());
        assert_eq!(list.search_string(), "al");
        assert_eq!(list.selected_index(), Some(0));
        assert!(list.matches(0));
        assert!(!list.matches(1));
        // Стрелка вниз ищет следующее совпадение (alps), вверх — возвращается.
        assert_eq!(list.handle_key(Key::ArrowDown, &Modifiers::NONE, now), QuickListAction::None);
        assert_eq!(list.selected_index(), Some(3));
        assert_eq!(list.handle_key(Key::ArrowUp, &Modifiers::NONE, now), QuickListAction::None);
        assert_eq!(list.selected_index(), Some(0));
        // Backspace удаляет символ и заново выбирает лучшее совпадение.
        list.handle_key(Key::Backspace, &Modifiers::NONE, now);
        assert_eq!(list.search_string(), "a");
        assert_eq!(list.selected_index(), Some(0));
        // Backspace по пустой строке завершает поиск (как в Java keyReleased).
        list.handle_key(Key::Backspace, &Modifiers::NONE, now);
        list.handle_key(Key::Backspace, &Modifiers::NONE, now);
        assert!(!list.is_search_active());
        // Esc останавливает поиск, не закрывая список.
        list.handle_text("al", &Modifiers::NONE, now);
        assert_eq!(list.handle_key(Key::Escape, &Modifiers::NONE, now), QuickListAction::None);
        assert!(!list.is_search_active());
        // Невалидные символы не попадают в поиск.
        list.handle_text("\u{1}", &Modifiers::NONE, now);
        assert!(!list.is_search_active());
    }

    #[test]
    fn search_backspace_without_active_search__noop() {
        let now = Instant::now();
        let mut list = list_with(&["a"]);
        list.search_backspace(now);
        assert!(!list.is_search_active());
    }

    #[test]
    fn handle_key__enter_tab_escape_and_modifiers() {
        let now = Instant::now();
        let mut list = list_with(&["a", "b"]);
        assert_eq!(
            list.handle_key(Key::Enter, &Modifiers::NONE, now),
            QuickListAction::Accept(Box::new(QuickListTarget::Location(url("/target0"))))
        );
        assert_eq!(list.handle_key(Key::Tab, &Modifiers::NONE, now), QuickListAction::Close);
        assert_eq!(list.handle_key(Key::Escape, &Modifiers::NONE, now), QuickListAction::Close);
        // Стрелки с модификатором не меняют выбор; пустой список закрывается по Enter.
        let selected = list.selected_index();
        let _ = list.handle_key(Key::ArrowDown, &Modifiers { ctrl: true, ..Modifiers::NONE }, now);
        assert_eq!(list.selected_index(), selected);
        let mut empty = list_with(&[]);
        assert_eq!(empty.handle_key(Key::Enter, &Modifiers::NONE, now), QuickListAction::Close);
        // Обычная стрелка без поиска закольцовывает выбор.
        let _ = list.handle_key(Key::ArrowUp, &Modifiers::NONE, now);
        assert_eq!(list.selected_index(), Some(1));
        let _ = list.handle_key(Key::ArrowDown, &Modifiers::NONE, now);
        assert_eq!(list.selected_index(), Some(0));
    }

    #[test]
    fn find_match_without_selection__arrows__noop() {
        let now = Instant::now();
        let mut empty = list_with(&[]);
        empty.handle_text("x", &Modifiers::NONE, now);
        assert_eq!(empty.handle_key(Key::ArrowDown, &Modifiers::NONE, now), QuickListAction::None);
        assert_eq!(empty.handle_key(Key::ArrowUp, &Modifiers::NONE, now), QuickListAction::None);
        assert_eq!(empty.selected_index(), None);
    }

    #[test]
    fn tick__search_timeout_stops_search() {
        let now = Instant::now();
        let mut list = list_with(&["a"]);
        list.handle_text("a", &Modifiers::NONE, now);
        assert!(list.is_search_active());
        assert!(!list.tick(now));
        assert!(list.tick(now + DEFAULT_QUICK_SEARCH_TIMEOUT));
        assert!(!list.is_search_active());
    }

    #[test]
    fn preferred_size_and_popup_rect__java_geometry() {
        let size = preferred_size(400.0, 100.0, 18.0, 3, 18.0);
        assert_eq!(size.x, 200.0_f32.max((100.0_f32 * 1.05).ceil()));
        assert_eq!(size.y, (2.0_f32 + 18.0 + 54.0).ceil());
        let narrow = preferred_size(100.0, 200.0, 18.0, 1, 18.0);
        assert_eq!(narrow.x, 210.0);
        let panel = Rect::from_min_size(Pos2::new(10.0, 20.0), vec2(400.0, 300.0));
        let popup = popup_rect(panel, 28.0, size);
        assert_eq!(popup.min.x, 10.0 + 100.0);
        assert_eq!(popup.min.y, 20.0 + 28.0 + (300.0 - 74.0) / 3.0);
        let tight = popup_rect(Rect::from_min_size(Pos2::ZERO, vec2(100.0, 50.0)), 10.0, size);
        assert_eq!(tight.min, Pos2::new(0.0, 10.0));
    }

    #[test]
    fn colors_from_theme__uses_theme_values() {
        let kind = ThemeKind::MaterialLight;
        let system = SystemColors::from_palette(&kind.palette());
        let mut data = ThemeData::new();
        data.set_color(
            data::colors::QUICK_LIST_HEADER_FOREGROUND_COLOR,
            Some(crate::theme::ThemeColor::rgb(1, 2, 3)),
        );
        let colors = QuickListColors::from_theme(&data, &system);
        assert_eq!(colors.header_fg, Color32::from_rgb(1, 2, 3));
        assert_eq!(colors.item_bg, colors.item_bg);
        assert_ne!(colors.selected_bg, Color32::BLACK);
    }

    #[test]
    fn recent_executed_files__dedupe_and_java_limit_quirk() {
        let mut recent = RecentExecutedFiles::new();
        assert_eq!(recent.files(), []);
        for index in 0..=MAX_RECENT_EXECUTED_FILES {
            recent.add_file(url(&format!("/f{index}")));
        }
        // Первая переполненная вставка даёт 11 элементов (Java `>`).
        assert_eq!(recent.files().len(), MAX_RECENT_EXECUTED_FILES + 1);
        assert_eq!(recent.files()[0], url("/f10"));
        recent.add_file(url(&format!("/f{}", MAX_RECENT_EXECUTED_FILES + 1)));
        assert_eq!(recent.files().len(), MAX_RECENT_EXECUTED_FILES + 1);
        // Повтор переставляет файл в начало без роста списка.
        let existing = recent.files().last().expect("last").clone();
        recent.add_file(existing.clone());
        assert_eq!(recent.files()[0], existing);
        assert_eq!(recent.files().len(), MAX_RECENT_EXECUTED_FILES + 1);
    }

    #[test]
    fn providers__parent_recent_roots() {
        let current = url("/a/b/c");
        assert_eq!(parent_folders(&current), vec![url("/a/b"), url("/a"), url("/")]);
        assert_eq!(parent_folders(&url("/")), []);
        let history = vec![url("/old"), current.clone(), url("/new")];
        assert_eq!(recent_locations(&history, &current), vec![url("/new"), url("/old")]);
        assert_eq!(root_folders(&url("/")), vec![url("/")]);
    }

    #[test]
    fn quick_list_header__uses_action_label() {
        let translator = mc_translator::Translator::bundled(&mc_translator::Locale::english())
            .expect("translator");
        let actions = crate::actions::ActionRegistry::new();
        let header = quick_list_header(QuickListKind::ParentFolders, &actions, &translator);
        assert_eq!(header, "Parent folders");
    }

    #[test]
    fn file_icon_for__existing_and_missing() {
        let vfs = Vfs::new();
        let icon = file_icon_for(&vfs, &vfs.root_url());
        assert!(matches!(icon, QuickListIcon::File(_)));
        let missing = vfs.parse("/definitely-missing-mc-quicklist").expect("url");
        let icon = file_icon_for(&vfs, &missing);
        assert!(matches!(icon, QuickListIcon::File(FileIcon { .. })));
        let remote = vfs.parse("ftp://host/file").expect("url");
        let icon = file_icon_for(&vfs, &remote);
        assert!(matches!(icon, QuickListIcon::File(FileIcon { .. })));
    }

    #[test]
    fn show_quick_list__first_frame_then_enter_accepts_and_escape_closes() {
        let ctx = context();
        let mut list = list_with(&["alpha", "beta"]);
        // Первый кадр не обрабатывает клавиши (событие открытия).
        let action = frame(
            &ctx,
            &mut list,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(action, QuickListAction::None);
        let enter = Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let action = frame(&ctx, &mut list, vec![enter]);
        assert_eq!(
            action,
            QuickListAction::Accept(Box::new(QuickListTarget::Location(url("/target0"))))
        );
    }

    #[test]
    fn show_quick_list__empty_and_icons_and_search_typing() {
        let ctx = context();
        let mut empty = QuickList::new(QuickListKind::Roots, "Roots", "No roots", Vec::new());
        frame(&ctx, &mut empty, vec![]);
        frame(&ctx, &mut empty, vec![]);

        let mut list = QuickList::new(
            QuickListKind::Tabs,
            "Tabs",
            "Only one",
            vec![
                QuickListEntry::new("locked", QuickListIcon::Lock, QuickListTarget::Tab(1)),
                QuickListEntry::new(
                    "file",
                    QuickListIcon::File(FileIcon { name: crate::icons::FILE_ICON, symlink: false }),
                    QuickListTarget::Tab(2),
                ),
            ],
        );
        frame(&ctx, &mut list, vec![]);
        let text = Event::Text("file".to_owned());
        let action = frame(&ctx, &mut list, vec![text]);
        assert_eq!(action, QuickListAction::None);
        assert!(list.is_search_active());
        assert_eq!(list.selected_index(), Some(1));
        // Стрелка в активном поиске — ветка None внутри отрисовки.
        let down = Event::Key {
            key: Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let action = frame(&ctx, &mut list, vec![down]);
        assert_eq!(action, QuickListAction::None);
    }

    #[test]
    fn show_quick_list__double_click_accepts_and_outside_click_closes() {
        let ctx = context();
        let mut list = list_with(&["alpha", "beta"]);
        frame(&ctx, &mut list, vec![]);
        // Двойной клик по первой строке (попап под адресной строкой).
        let pos = Pos2::new(150.0, 137.0);
        let click = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut list, vec![Event::PointerMoved(pos), click(true)]);
        frame(&ctx, &mut list, vec![click(false)]);
        frame(&ctx, &mut list, vec![click(true)]);
        let action = frame(&ctx, &mut list, vec![click(false)]);
        assert_eq!(
            action,
            QuickListAction::Accept(Box::new(QuickListTarget::Location(url("/target0"))))
        );

        let mut second = list_with(&["alpha"]);
        frame(&ctx, &mut second, vec![]);
        // Клик вне попапа закрывает список.
        let outside = Pos2::new(390.0, 290.0);
        frame(
            &ctx,
            &mut second,
            vec![
                Event::PointerMoved(outside),
                Event::PointerButton {
                    pos: outside,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        let action = frame(
            &ctx,
            &mut second,
            vec![Event::PointerButton {
                pos: outside,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(action, QuickListAction::Close);
    }

    #[test]
    fn show_quick_list__click_selects_row() {
        let ctx = context();
        let mut list = list_with(&["alpha", "beta"]);
        frame(&ctx, &mut list, vec![]);
        // Вторая строка: заголовок 18 + строка 18 + рамка.
        let pos = Pos2::new(150.0, 155.0);
        frame(&ctx, &mut list, vec![Event::PointerMoved(pos)]);
        frame(
            &ctx,
            &mut list,
            vec![Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        let action = frame(
            &ctx,
            &mut list,
            vec![Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(action, QuickListAction::None);
        assert_eq!(list.selected_index(), Some(1));
    }
}
