//! Каркас главного окна: две панели, сплиттер, вкладки и статус-бар.
//!
//! Отрисовка отделена от поведения: модель вкладок (`tabs.rs`), файловая
//! таблица (`file_table.rs`, `table_view.rs`), геометрия сплиттера (`splitter.rs`)
//! и тема (`theme.rs`) не зависят от GPU, а `App::show` рисует кадр в
//! переданный `egui::Ui` и проверяется headless-тестами через
//! `egui::Context::run_ui`.

use std::time::Instant;

use egui::{
    Align2, Color32, CursorIcon, FontId, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    ViewportCommand, vec2,
};
use mc_translator::{Locale, Translator};

use crate::file_table::{FileTable, TableSettings};
use crate::icons::IconCache;
use crate::location_bar::{LOCATION_BAR_HEIGHT, LocationAction, LocationBar};
use crate::quick_search::{DEFAULT_QUICK_SEARCH_TIMEOUT, QuickSearch, QuickSearchAction};
use crate::splitter::{SplitLayout, Splitter};
use crate::tabs::Tabs;
use crate::theme::{self, Palette, ThemeKind};
use crate::vfs::{self, Vfs};

/// Высота статус-бара в логических пикселях.
pub const STATUS_BAR_HEIGHT: f32 = 24.0;
/// Высота полосы вкладок в панели в логических пикселях.
pub const TAB_STRIP_HEIGHT: f32 = 26.0;
/// Горизонтальный отступ внутри полосы вкладок и статус-бара.
const PADDING: f32 = 8.0;
/// Минимальная ширина заголовка вкладки.
const TAB_MIN_WIDTH: f32 = 56.0;
/// Ширина кнопки закрытия вкладки.
const TAB_CLOSE_WIDTH: f32 = 16.0;
/// Ширина кнопки «+» (новая вкладка).
const TAB_ADD_WIDTH: f32 = 22.0;
/// Ширина кнопки переключения темы в статус-баре.
pub const THEME_BUTTON_WIDTH: f32 = 150.0;

/// Левая или правая панель.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PanelSide {
    Left,
    Right,
}

impl PanelSide {
    /// Обе панели в порядке индексов.
    const ALL: [Self; 2] = [Self::Left, Self::Right];

    /// Индекс панели в массиве вкладок.
    const fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }
}

/// Действие, выбранное пользователем в полосе вкладок за кадр.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TabAction {
    /// Выбрать вкладку.
    Select(usize),
    /// Закрыть вкладку.
    Close(usize),
    /// Добавить вкладку в текущей локации.
    Add,
}

/// Прямоугольники заголовка вкладки и её кнопки закрытия.
#[derive(Debug, Clone, Copy, PartialEq)]
struct TabHit {
    header: Rect,
    close: Option<Rect>,
}

/// Каркас приложения: две панели с вкладками и файловыми таблицами,
/// сплиттер, статус-бар и тема.
pub struct App {
    tabs: [Tabs; 2],
    bars: [LocationBar; 2],
    tables: [FileTable; 2],
    icons: IconCache,
    quick_search: [QuickSearch; 2],
    quick_search_found: [Option<bool>; 2],
    vfs: Vfs,
    translator: Translator,
    active_panel: PanelSide,
    splitter: Splitter,
    theme: ThemeKind,
    applied_theme: Option<ThemeKind>,
    last_title: Option<String>,
    started_at: Instant,
    first_frame_logged: bool,
    measurers_set: bool,
}

impl App {
    /// Создать каркас с указанными начальными локациями панелей.
    pub fn new(
        started_at: Instant,
        left_location: impl Into<String>,
        right_location: impl Into<String>,
    ) -> Self {
        let vfs = Vfs::new();
        let left = vfs.location_url(&left_location.into());
        let right = vfs.location_url(&right_location.into());
        let settings = TableSettings::default();
        Self {
            tabs: [
                Tabs::new(left.clone(), vfs.registry()),
                Tabs::new(right.clone(), vfs.registry()),
            ],
            bars: [LocationBar::new(&left), LocationBar::new(&right)],
            tables: [FileTable::new(settings.clone()), FileTable::new(settings)],
            icons: IconCache::new(),
            quick_search: [
                QuickSearch::new(DEFAULT_QUICK_SEARCH_TIMEOUT),
                QuickSearch::new(DEFAULT_QUICK_SEARCH_TIMEOUT),
            ],
            quick_search_found: [None, None],
            vfs,
            translator: bundled_translator(),
            active_panel: PanelSide::Left,
            splitter: Splitter::default(),
            theme: ThemeKind::MaterialLight,
            applied_theme: None,
            last_title: None,
            started_at,
            first_frame_logged: false,
            measurers_set: false,
        }
    }

    /// Подключить измерение ширины текста таблицы шрифтом таблицы (этап 11.3:
    /// реальные метрики вместо оценки `CHAR_WIDTH`); один раз на сессию.
    fn ensure_text_measurers(&mut self, ctx: &egui::Context) {
        if self.measurers_set {
            return;
        }
        self.measurers_set = true;
        let ctx = ctx.clone();
        for table in &mut self.tables {
            let ctx = ctx.clone();
            table.set_text_measurer(move |text| {
                let font = crate::table_view::table_font();
                ctx.fonts_mut(|fonts| {
                    fonts.layout_no_wrap(text.to_owned(), font, Color32::WHITE).size().x
                })
            });
        }
    }

    /// Текущая тема оформления.
    pub const fn theme(&self) -> ThemeKind {
        self.theme
    }

    /// Задать тему оформления (применяется в ближайшем кадре).
    pub const fn set_theme(&mut self, kind: ThemeKind) {
        self.theme = kind;
    }

    /// Переключить тему на следующую по кругу.
    pub const fn cycle_theme(&mut self) -> ThemeKind {
        self.theme = self.theme.next();
        self.theme
    }

    /// Заголовок окна: путь активной панели (на macOS — без имени приложения,
    /// как `MainFrame.updateWindowTitle`).
    pub fn window_title(&self) -> String {
        let location = vfs::display_location(self.active_tabs().active().location());
        format_window_title(&location, cfg!(target_os = "macos"))
    }

    const fn active_tabs(&self) -> &Tabs {
        &self.tabs[self.active_panel.index()]
    }

    /// Текст левой части статус-бара — строка быстрого поиска, если он
    /// активен (`FileTableQuickSearch`), иначе сведения о выделенных файлах
    /// активной панели (`StatusBar.updateSelectedFilesInfo`).
    fn status_text(&self) -> String {
        let index = self.active_panel.index();
        let quick = &self.quick_search[index];
        if quick.is_active() {
            return quick.search_string().to_owned();
        }
        self.tables[index].selected_files_text(&self.translator)
    }

    /// Результат быстрого поиска активной панели: `Some(true)` — найдено,
    /// `Some(false)` — не найдено, `None` — поиск неактивен/строка пуста.
    fn quick_search_found(&self) -> Option<bool> {
        let index = self.active_panel.index();
        if !self.quick_search[index].is_active()
            || self.quick_search[index].search_string().is_empty()
        {
            return None;
        }
        self.quick_search_found[index]
    }

    /// Текст правой части статус-бара — свободное/полное место тома.
    fn volume_text(&self) -> String {
        self.tables[self.active_panel.index()].volume_text(&self.translator)
    }

    /// Нарисовать кадр приложения в корневом `egui::Ui`.
    pub fn show(&mut self, ui: &mut Ui) {
        if !self.first_frame_logged {
            self.first_frame_logged = true;
            let elapsed_ms = self.started_at.elapsed().as_secs_f64() * 1000.0;
            tracing::info!(target: "mc_gui::startup", elapsed_ms, "first frame");
        }
        if self.applied_theme != Some(self.theme) {
            theme::apply(ui.ctx(), self.theme);
            self.applied_theme = Some(self.theme);
        }
        let title = self.window_title();
        if self.last_title.as_deref() != Some(title.as_str()) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_title = Some(title);
        }

        self.ensure_text_measurers(ui.ctx());
        let palette = self.theme.palette();
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, palette.window_bg);
        let (body, status_rect) = split_status_bar(area);
        let layout = self.splitter.layout(body);

        // Нажатие в области панели делает её активной (в Java — active panel).
        if ui.input(|i| i.pointer.primary_pressed())
            && let Some(pos) = ui.ctx().pointer_interact_pos()
            && let Some(side) =
                PanelSide::ALL.into_iter().find(|side| panel_rect(&layout, *side).contains(pos))
        {
            self.active_panel = side;
        }

        self.show_panel(ui, layout.left, PanelSide::Left, palette);
        self.show_splitter(ui, &layout, body, palette);
        self.show_panel(ui, layout.right, PanelSide::Right, palette);
        self.show_status_bar(ui, status_rect, palette);
    }

    fn show_panel(&mut self, ui: &mut Ui, rect: Rect, side: PanelSide, palette: Palette) {
        let index = side.index();
        ui.painter().rect_filled(rect, 0.0, palette.panel_bg);
        ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);
        let (strip, location_rect, content) = panel_parts(rect);
        ui.painter().rect_filled(strip, 0.0, palette.tab_bar_bg);

        let mut action = None;
        {
            let tabs = &self.tabs[index];
            let (hits, add_rect) = tab_hits(ui, strip, tabs);
            let font = FontId::proportional(12.0);
            for (i, hit) in hits.iter().enumerate() {
                let tab = &tabs.tabs()[i];
                let active = i == tabs.active_index();
                // Заголовок и крестик не перекрываются: у вкладки с кнопкой
                // закрытия интерактивная область заголовка заканчивается до неё.
                let header_rect = hit.close.map_or(hit.header, |close| {
                    Rect::from_min_max(hit.header.min, Pos2::new(close.min.x, hit.header.max.y))
                });
                let response =
                    ui.interact(header_rect, Id::unique(("mc-tab", index, i)), Sense::click());
                let bg = if active || response.hovered() {
                    palette.tab_active_bg
                } else {
                    palette.tab_inactive_bg
                };
                ui.painter().rect_filled(hit.header, 0.0, bg);
                if active {
                    let line = Rect::from_min_max(
                        Pos2::new(hit.header.min.x, hit.header.max.y - 2.0),
                        hit.header.max,
                    );
                    ui.painter().rect_filled(line, 0.0, palette.accent);
                }
                let text_color = if active { palette.text } else { palette.text_weak };
                ui.painter().text(
                    Pos2::new(hit.header.min.x + PADDING, hit.header.center().y),
                    Align2::LEFT_CENTER,
                    tab.header_title(),
                    font.clone(),
                    text_color,
                );
                if response.clicked() {
                    action = Some(TabAction::Select(i));
                }
                if let Some(close_rect) = hit.close {
                    let close = ui.interact(
                        close_rect,
                        Id::unique(("mc-tab-close", index, i)),
                        Sense::click(),
                    );
                    let color = if close.hovered() { palette.accent } else { palette.text_weak };
                    ui.painter().text(
                        close_rect.center(),
                        Align2::CENTER_CENTER,
                        "×",
                        FontId::proportional(14.0),
                        color,
                    );
                    if close.clicked() {
                        action = Some(TabAction::Close(i));
                    }
                }
            }
            let add = ui.interact(add_rect, Id::unique(("mc-tab-add", index)), Sense::click());
            let add_color = if add.hovered() { palette.accent } else { palette.text_weak };
            ui.painter().text(
                add_rect.center(),
                Align2::CENTER_CENTER,
                "+",
                FontId::proportional(14.0),
                add_color,
            );
            if add.clicked() {
                action = Some(TabAction::Add);
            }
        }

        match action {
            Some(TabAction::Select(i)) => {
                let _ = self.tabs[index].select(i);
            }
            Some(TabAction::Close(i)) => {
                let _ = self.tabs[index].close(i);
            }
            Some(TabAction::Add) => {
                let location = self.tabs[index].active().location().clone();
                self.tabs[index].add_and_select(location);
            }
            None => {}
        }
        let (location, has_back, has_forward, locked) = {
            let tab = self.tabs[index].active();
            (
                tab.location().clone(),
                tab.history().has_back_folder(),
                tab.history().has_forward_folder(),
                tab.is_locked(),
            )
        };
        let now = Instant::now();
        if let Some(action) = self.bars[index].show(
            ui,
            location_rect,
            &location,
            &self.vfs,
            palette,
            index,
            has_back,
            has_forward,
            locked,
            now,
        ) {
            self.apply_location_action(index, action);
        }
        let location = self.tabs[index].active().location().clone();
        if self.tables[index].folder_url() != Some(&location) {
            // Смена каталога завершает быстрый поиск (FileTable.setCurrentFolder).
            self.quick_search[index].stop();
            self.quick_search_found[index] = None;
        }
        self.tables[index].sync_location(&self.vfs, &location, &self.translator);
        let now = Instant::now();
        if self.quick_search[index].tick(now) {
            self.quick_search_found[index] = None;
        }
        if self.active_panel == side && !ui.ctx().egui_wants_keyboard_input() {
            self.handle_quick_search_keys(index, ui, now);
        }
        let active = self.active_panel == side;
        crate::table_view::show_table(
            ui,
            content,
            &mut self.tables[index],
            palette,
            active,
            &self.translator,
            &mut self.icons,
            index,
            Some(&self.quick_search[index]),
        );
    }

    /// Обработать клавиши быстрого поиска для панели `index` (клавиатура
    /// таблицы активной панели, пока фокус не в текстовом поле).
    fn handle_quick_search_keys(&mut self, index: usize, ui: &Ui, now: Instant) {
        let events = ui.input(|input| input.events.clone());
        let modifiers = ui.input(|input| input.modifiers);
        for event in events {
            match event {
                egui::Event::Key { key, pressed: true, modifiers: key_modifiers, .. } => {
                    let action = match key {
                        Key::Escape if key_modifiers.is_none() => self.quick_search[index].escape(),
                        Key::Backspace if key_modifiers.is_none() => {
                            self.quick_search[index].backspace(now)
                        }
                        Key::ArrowUp if key_modifiers.is_none() => {
                            self.quick_search[index].move_match(false, now)
                        }
                        Key::ArrowDown if key_modifiers.is_none() => {
                            self.quick_search[index].move_match(true, now)
                        }
                        _ => QuickSearchAction::None,
                    };
                    self.apply_quick_search(index, action);
                }
                egui::Event::Text(text) => {
                    for ch in text.chars() {
                        if QuickSearch::is_valid_character(ch, &modifiers) {
                            self.quick_search[index].append_char(ch, now);
                            self.apply_quick_search(index, QuickSearchAction::BestMatch);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Применить действие быстрого поиска к таблице панели `index`.
    fn apply_quick_search(&mut self, index: usize, action: QuickSearchAction) {
        match action {
            QuickSearchAction::BestMatch
            | QuickSearchAction::NextMatch
            | QuickSearchAction::PreviousMatch => {
                if self.quick_search[index].search_string().is_empty() {
                    if action == QuickSearchAction::BestMatch {
                        self.quick_search_found[index] = None;
                    }
                    return;
                }
                let down = action != QuickSearchAction::PreviousMatch;
                let start = if action == QuickSearchAction::BestMatch {
                    0
                } else {
                    let selected = self.tables[index].selected_row().cast_signed();
                    selected + if down { 1 } else { -1 }
                };
                let count = self.tables[index].row_count();
                let found = self.quick_search[index].find_match(
                    start,
                    down,
                    action == QuickSearchAction::BestMatch,
                    count,
                    |row| self.tables[index].row(row).map_or("", |entry| entry.name()),
                );
                if let Some(row) = found {
                    self.tables[index].select_row(row);
                    self.quick_search_found[index] = Some(true);
                } else {
                    self.quick_search_found[index] = Some(false);
                }
            }
            QuickSearchAction::Stopped | QuickSearchAction::None => {
                self.quick_search_found[index] = None;
            }
        }
    }

    /// Выполнить действие адресной строки над активной вкладкой панели:
    /// переход по введённому пути, по истории или в родительский каталог.
    fn apply_location_action(&mut self, index: usize, action: LocationAction) {
        let target = match action {
            LocationAction::Navigate(url) => Some(*url),
            LocationAction::Back => self.tabs[index].active_mut().history_mut().step_back(),
            LocationAction::Forward => self.tabs[index].active_mut().history_mut().step_forward(),
            LocationAction::Parent => self.tabs[index].active().location().parent(),
        };
        if let Some(url) = target {
            self.quick_search[index].stop();
            self.quick_search_found[index] = None;
            self.tabs[index].set_active_location(url);
        }
    }

    fn show_splitter(&mut self, ui: &Ui, layout: &SplitLayout, body: Rect, palette: Palette) {
        let response = ui
            .interact(layout.handle, Id::unique("mc-splitter"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::ResizeHorizontal);
        if response.dragged()
            && let Some(pos) = response.interact_pointer_pos()
        {
            self.splitter.drag_to(pos.x, body);
        }
        let color = if response.hovered() || response.dragged() {
            palette.splitter_hover
        } else {
            palette.splitter
        };
        ui.painter().rect_filled(layout.handle, 0.0, color);
    }

    fn show_status_bar(&mut self, ui: &Ui, rect: Rect, palette: Palette) {
        ui.painter().rect_filled(rect, 0.0, palette.status_bar_bg);
        ui.painter()
            .line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, palette.border));
        let status_color = if self.quick_search_found() == Some(false) {
            crate::table_view::TableColors::from_palette(palette).marked
        } else {
            palette.text
        };
        ui.painter().text(
            Pos2::new(rect.min.x + PADDING, rect.center().y),
            Align2::LEFT_CENTER,
            self.status_text(),
            FontId::proportional(12.0),
            status_color,
        );
        let button = theme_button_rect(rect);
        let volume = self.volume_text();
        if !volume.is_empty() {
            ui.painter().text(
                Pos2::new(button.min.x - PADDING, rect.center().y),
                Align2::RIGHT_CENTER,
                volume,
                FontId::proportional(12.0),
                palette.text_weak,
            );
        }
        let response = ui.interact(button, Id::unique("mc-theme-switch"), Sense::click());
        let bg = if response.hovered() { palette.tab_active_bg } else { palette.tab_inactive_bg };
        ui.painter().rect_filled(button, 4.0, bg);
        ui.painter().rect_stroke(button, 4.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);
        let label = self.theme.label();
        ui.painter().text(
            button.center(),
            Align2::CENTER_CENTER,
            format!("Theme: {label}"),
            FontId::proportional(12.0),
            palette.text,
        );
        if response.clicked() {
            self.cycle_theme();
            theme::apply(ui.ctx(), self.theme);
            self.applied_theme = Some(self.theme);
        }
    }
}

/// Встроенный английский переводчик; словари вкомпилированы `include_str!` и
/// проверяются тестами `mc-translator`.
#[allow(clippy::expect_used)]
fn bundled_translator() -> Translator {
    // invariant: встроенные словари валидны (см. тесты mc-translator).
    Translator::bundled(&Locale::english()).expect("bundled translator dictionary is valid")
}

/// Разделить область окна на область панелей и статус-бар.
fn split_status_bar(area: Rect) -> (Rect, Rect) {
    let status_height = STATUS_BAR_HEIGHT.min(area.height());
    let status = Rect::from_min_max(Pos2::new(area.min.x, area.max.y - status_height), area.max);
    let body = Rect::from_min_max(area.min, Pos2::new(area.max.x, status.min.y));
    (body, status)
}

/// Разделить прямоугольник панели на полосу вкладок, адресную строку и
/// содержимое.
fn panel_parts(rect: Rect) -> (Rect, Rect, Rect) {
    let strip_height = TAB_STRIP_HEIGHT.min(rect.height());
    let strip = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + strip_height));
    let location_height = LOCATION_BAR_HEIGHT.min(rect.max.y - strip.max.y);
    let location = Rect::from_min_max(
        Pos2::new(rect.min.x, strip.max.y),
        Pos2::new(rect.max.x, strip.max.y + location_height),
    );
    let content = Rect::from_min_max(Pos2::new(rect.min.x, location.max.y), rect.max);
    (strip, location, content)
}

/// Прямоугольник кнопки переключения темы в статус-баре.
fn theme_button_rect(status_rect: Rect) -> Rect {
    let width = THEME_BUTTON_WIDTH.min(status_rect.width());
    let height = (status_rect.height() - 6.0).max(0.0);
    Rect::from_min_size(
        Pos2::new(status_rect.max.x - width - PADDING, status_rect.min.y + 3.0),
        vec2(width, height),
    )
}

/// Заголовок окна: на macOS — путь активной панели, на остальных ОС — с именем приложения.
fn format_window_title(location: &str, macos: bool) -> String {
    if macos { location.to_owned() } else { format!("{location} - muCommander") }
}

/// Прямоугольник панели из раскладки сплиттера.
const fn panel_rect(layout: &SplitLayout, side: PanelSide) -> Rect {
    match side {
        PanelSide::Left => layout.left,
        PanelSide::Right => layout.right,
    }
}

/// Разложить вкладки в полосе: заголовки с кнопками закрытия и кнопка «+».
///
/// Вкладки, не помещающиеся в полосу, в 11.1 не рисуются (прокрутка полосы —
/// в 11.9/11.2).
fn tab_hits(ui: &Ui, strip: Rect, tabs: &Tabs) -> (Vec<TabHit>, Rect) {
    let font = FontId::proportional(12.0);
    let mut x = strip.min.x + 2.0;
    let max_x = (strip.max.x - TAB_ADD_WIDTH - PADDING).max(x);
    let mut hits = Vec::new();
    for (index, tab) in tabs.tabs().iter().enumerate() {
        if x >= max_x {
            break;
        }
        let title = tab.header_title();
        let text_width = ui.painter().layout_no_wrap(title, font.clone(), Color32::WHITE).size().x;
        let has_close = tabs.can_close(index);
        let close_width = if has_close { TAB_CLOSE_WIDTH } else { 0.0 };
        let width =
            (TAB_MIN_WIDTH.max(PADDING.mul_add(2.0, text_width) + close_width)).min(max_x - x);
        let header = Rect::from_min_size(Pos2::new(x, strip.min.y), vec2(width, strip.height()));
        let close = has_close.then(|| {
            Rect::from_center_size(
                Pos2::new(header.max.x - PADDING / 2.0 - TAB_CLOSE_WIDTH / 2.0, header.center().y),
                vec2(TAB_CLOSE_WIDTH, header.height()),
            )
        });
        hits.push(TabHit { header, close });
        x += width;
    }
    let add_rect =
        Rect::from_min_size(Pos2::new(x, strip.min.y), vec2(TAB_ADD_WIDTH, strip.height()));
    (hits, add_rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput};

    const WIDTH: f32 = 800.0;
    const HEIGHT: f32 = 600.0;

    fn test_area() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, HEIGHT))
    }

    fn test_app() -> App {
        App::new(Instant::now(), "/left", "/right")
    }

    fn file_url(app: &App, location: &str) -> mc_vfs::FileUrl {
        app.vfs.parse(location).expect("url")
    }

    fn tab_path(app: &App, panel: usize) -> String {
        app.tabs[panel].active().location().path().to_owned()
    }

    fn frame(ctx: &Context, app: &mut App, events: Vec<Event>) {
        let input = RawInput { screen_rect: Some(test_area()), events, ..Default::default() };
        ctx.run_ui(input, |ui| app.show(ui)).drop_without_applying_deltas();
    }

    fn click_at(ctx: &Context, app: &mut App, pos: Pos2) {
        frame(ctx, app, vec![Event::PointerMoved(pos)]);
        frame(
            ctx,
            app,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        frame(
            ctx,
            app,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
    }

    /// Прогон раскладки без изменения состояния: возвращает прямоугольники вкладок полосы.
    fn tab_hits_probe(ctx: &Context, app: &App, side: PanelSide) -> (Vec<TabHit>, Rect) {
        let area = test_area();
        let (body, _) = split_status_bar(area);
        let layout = app.splitter.layout(body);
        let (strip, _, _) = panel_parts(panel_rect(&layout, side));
        let mut out = None;
        let input = RawInput { screen_rect: Some(area), ..Default::default() };
        ctx.run_ui(input, |ui| {
            out = Some(tab_hits(ui, strip, &app.tabs[side.index()]));
        })
        .drop_without_applying_deltas();
        out.expect("tab_hits должен вернуть раскладку")
    }

    #[test]
    fn app_new__initial_state__left_active_material_light() {
        let app = test_app();
        assert_eq!(app.theme(), ThemeKind::MaterialLight);
        assert_eq!(app.active_panel, PanelSide::Left);
        assert_eq!(app.tabs[0].len(), 1);
        assert_eq!(app.tabs[1].len(), 1);
        assert_eq!(app.window_title(), format_window_title("/left", cfg!(target_os = "macos")));
        assert!(!app.splitter.ratio().is_nan());
    }

    #[test]
    fn app_set_and_cycle_theme__updates_kind() {
        let mut app = test_app();
        app.set_theme(ThemeKind::MacOsDark);
        assert_eq!(app.theme(), ThemeKind::MacOsDark);
        assert_eq!(app.cycle_theme(), ThemeKind::MaterialLight);
        assert_eq!(app.theme(), ThemeKind::MaterialLight);
    }

    #[test]
    fn format_window_title__macos__location_only() {
        assert_eq!(format_window_title("/x/y", true), "/x/y");
    }

    #[test]
    fn format_window_title__non_macos__appends_app_name() {
        assert_eq!(format_window_title("/x/y", false), "/x/y - muCommander");
    }

    #[test]
    fn split_status_bar__normal_area__status_at_bottom() {
        let (body, status) = split_status_bar(test_area());
        assert!((status.height() - STATUS_BAR_HEIGHT).abs() < 0.01);
        assert_eq!(status.max, test_area().max);
        assert_eq!(body.min, test_area().min);
        assert_eq!(body.max.y, status.min.y);
    }

    #[test]
    fn split_status_bar__short_area__status_height_clamped() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, 10.0));
        let (body, status) = split_status_bar(area);
        assert!((status.height() - 10.0).abs() < 0.01);
        assert_eq!(body.height(), 0.0);
    }

    #[test]
    fn panel_parts__normal_rect__strip_and_location_on_top() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0));
        let (strip, location, content) = panel_parts(rect);
        assert!((strip.height() - TAB_STRIP_HEIGHT).abs() < 0.01);
        assert_eq!(strip.min, rect.min);
        assert_eq!(location.min.y, strip.max.y);
        assert!((location.height() - LOCATION_BAR_HEIGHT).abs() < 0.01);
        assert_eq!(content.min.y, location.max.y);
        assert_eq!(content.max, rect.max);
    }

    #[test]
    fn panel_parts__short_rect__strip_clamped() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 10.0));
        let (strip, location, content) = panel_parts(rect);
        assert!((strip.height() - 10.0).abs() < 0.01);
        assert_eq!(location.height(), 0.0);
        assert_eq!(content.height(), 0.0);
    }

    #[test]
    fn theme_button_rect__normal_status_bar__inside_right_edge() {
        let (_, status) = split_status_bar(test_area());
        let button = theme_button_rect(status);
        assert!(status.contains_rect(button));
        assert!((button.width() - THEME_BUTTON_WIDTH).abs() < 0.01);
    }

    #[test]
    fn theme_button_rect__narrow_status_bar__width_clamped() {
        let status = Rect::from_min_size(Pos2::ZERO, vec2(40.0, STATUS_BAR_HEIGHT));
        let button = theme_button_rect(status);
        assert!((button.width() - 40.0).abs() < 0.01);
        assert!(button.height() > 0.0);
    }

    #[test]
    fn panel_rect__left_and_right__from_layout() {
        let layout =
            Splitter::default().layout(Rect::from_min_size(Pos2::ZERO, vec2(806.0, 100.0)));
        assert_eq!(panel_rect(&layout, PanelSide::Left), layout.left);
        assert_eq!(panel_rect(&layout, PanelSide::Right), layout.right);
    }

    #[test]
    fn app_show__first_frame__renders_and_marks_logged() {
        let ctx = Context::default();
        let mut app = test_app();
        frame(&ctx, &mut app, vec![]);
        assert!(app.first_frame_logged);
        assert_eq!(app.last_title.as_deref(), Some("/left"));
        assert_eq!(ctx.theme(), egui::Theme::Light);
        // Повторный кадр не применяет тему и заголовок заново.
        frame(&ctx, &mut app, vec![]);
        assert!(app.first_frame_logged);
        assert_eq!(app.applied_theme, Some(ThemeKind::MaterialLight));
    }

    #[test]
    fn app_status_text__active_panel__label_and_location() {
        let mut app = test_app();
        assert_eq!(app.status_text(), " ");
        app.active_panel = PanelSide::Right;
        assert_eq!(app.status_text(), " ");
        assert_eq!(app.window_title(), format_window_title("/right", cfg!(target_os = "macos")));
    }

    #[test]
    fn app_panel_click__right_panel__becomes_active() {
        let ctx = Context::default();
        let mut app = test_app();
        let (body, _) = split_status_bar(test_area());
        let layout = app.splitter.layout(body);
        let pos = layout.right.center();
        frame(&ctx, &mut app, vec![Event::PointerMoved(pos)]);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(app.active_panel, PanelSide::Right);
        assert_eq!(app.window_title(), format_window_title("/right", cfg!(target_os = "macos")));
    }

    #[test]
    fn app_theme_button_click__cycles_theme_and_applies() {
        let ctx = Context::default();
        let mut app = test_app();
        frame(&ctx, &mut app, vec![]);
        let (_, status) = split_status_bar(test_area());
        let pos = theme_button_rect(status).center();
        click_at(&ctx, &mut app, pos);
        assert_eq!(app.theme(), ThemeKind::MaterialDark);
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        assert_eq!(app.applied_theme, Some(ThemeKind::MaterialDark));
    }

    #[test]
    fn app_tab_add_click__adds_tab_at_current_location() {
        let ctx = Context::default();
        let mut app = test_app();
        frame(&ctx, &mut app, vec![]);
        let (_, add_rect) = tab_hits_probe(&ctx, &app, PanelSide::Left);
        click_at(&ctx, &mut app, add_rect.center());
        assert_eq!(app.tabs[0].len(), 2);
        assert_eq!(app.tabs[0].active_index(), 1);
        assert_eq!(tab_path(&app, 0), "/left");
    }

    #[test]
    fn app_tab_header_click__selects_tab() {
        let ctx = Context::default();
        let mut app = test_app();
        app.tabs[0].add_and_select(file_url(&app, "/other"));
        frame(&ctx, &mut app, vec![]);
        let (hits, _) = tab_hits_probe(&ctx, &app, PanelSide::Left);
        assert_eq!(hits.len(), 2);
        let pos = Pos2::new(hits[0].header.min.x + 10.0, hits[0].header.center().y);
        click_at(&ctx, &mut app, pos);
        assert_eq!(app.tabs[0].active_index(), 0);
        assert_eq!(tab_path(&app, 0), "/left");
    }

    #[test]
    fn app_tab_close_click__closes_tab() {
        let ctx = Context::default();
        let mut app = test_app();
        app.tabs[0].add_and_select(file_url(&app, "/other"));
        frame(&ctx, &mut app, vec![]);
        let (hits, _) = tab_hits_probe(&ctx, &app, PanelSide::Left);
        let close = hits[0].close.expect("у незаблокированной вкладки есть крестик");
        click_at(&ctx, &mut app, close.center());
        assert_eq!(app.tabs[0].len(), 1);
        // Закрыта неактивная вкладка 0 — активной осталась /other.
        assert_eq!(tab_path(&app, 0), "/other");
    }

    #[test]
    fn app_tab_strip__locked_tab__no_close_button_and_rendered() {
        let ctx = Context::default();
        let mut app = test_app();
        app.tabs[0].set_active_locked(true);
        frame(&ctx, &mut app, vec![]);
        let (hits, _) = tab_hits_probe(&ctx, &app, PanelSide::Left);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].close.is_none());
    }

    #[test]
    fn app_tab_strip__many_tabs__overflow_hidden() {
        let ctx = Context::default();
        let mut app = test_app();
        for i in 0..40 {
            app.tabs[0].add_and_select(file_url(&app, &format!("/dir-{i}")));
        }
        frame(&ctx, &mut app, vec![]);
        let (hits, _) = tab_hits_probe(&ctx, &app, PanelSide::Left);
        assert!(hits.len() < app.tabs[0].len());
        assert_ne!(hits.len(), 0);
    }

    #[test]
    fn app_splitter_drag__updates_ratio() {
        let ctx = Context::default();
        let mut app = test_app();
        frame(&ctx, &mut app, vec![]);
        let (body, _) = split_status_bar(test_area());
        let handle = app.splitter.layout(body).handle.center();
        frame(&ctx, &mut app, vec![Event::PointerMoved(handle)]);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos: handle,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        let target = Pos2::new(200.0, handle.y);
        frame(&ctx, &mut app, vec![Event::PointerMoved(target)]);
        // Наведение на ручку меняет её цвет (ветка hovered/dragged).
        frame(&ctx, &mut app, vec![Event::PointerMoved(target)]);
        let expected = 200.0 / (body.width() - crate::splitter::HANDLE_WIDTH);
        assert!((app.splitter.ratio() - expected).abs() < 0.01);
        assert!((app.splitter.layout(body).left.width() - 200.0).abs() < 0.01);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos: target,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
    }

    #[test]
    fn app_theme_hover__theme_button__renders_hovered() {
        let ctx = Context::default();
        let mut app = test_app();
        frame(&ctx, &mut app, vec![]);
        let (_, status) = split_status_bar(test_area());
        let pos = theme_button_rect(status).center();
        frame(&ctx, &mut app, vec![Event::PointerMoved(pos)]);
        frame(&ctx, &mut app, vec![Event::PointerMoved(pos)]);
        assert_eq!(app.theme(), ThemeKind::MaterialLight);
    }

    #[test]
    fn app_show__narrow_window__renders_without_panic() {
        let ctx = Context::default();
        let mut app = test_app();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(30.0, 20.0))),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.show(ui)).drop_without_applying_deltas();
        assert!(app.first_frame_logged);
    }
    #[test]
    fn app_show__with_tracing_subscriber__logs_first_frame_once() {
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_writer(std::io::sink)
            .without_time()
            .try_init();
        let ctx = Context::default();
        let mut app = test_app();
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![]);
        assert!(app.first_frame_logged);
    }

    fn temp_app() -> (mc_testkit::TempDir, mc_testkit::TempDir, App) {
        let left = mc_testkit::TempDir::new("gui-app-left").expect("temp dir");
        let right = mc_testkit::TempDir::new("gui-app-right").expect("temp dir");
        std::fs::create_dir(left.path().join("dir")).expect("mkdir");
        std::fs::write(left.path().join("a.txt"), b"a").expect("write");
        std::fs::write(left.path().join("b.txt"), b"bbbb").expect("write");
        std::fs::write(left.path().join(".hidden"), b"x").expect("write");
        #[cfg(unix)]
        std::os::unix::fs::symlink("a.txt", left.path().join("link")).expect("symlink");
        std::fs::write(right.path().join("right.txt"), b"r").expect("write");
        let app = App::new(
            Instant::now(),
            left.path().to_str().expect("utf8"),
            right.path().to_str().expect("utf8"),
        );
        (left, right, app)
    }

    fn left_content_rect(app: &App) -> Rect {
        let area = test_area();
        let (body, _) = split_status_bar(area);
        let layout = app.splitter.layout(body);
        let (_, _, content) = panel_parts(panel_rect(&layout, PanelSide::Left));
        content
    }

    /// Шаг строки таблицы: высота строки (шрифт/иконка) + `item_spacing`.
    fn row_stride(ctx: &Context, app: &App) -> f32 {
        crate::table_view::table_row_height(ctx, app.tables[0].settings().icon_size()) + 4.0
    }

    fn row_height(ctx: &Context, app: &App) -> f32 {
        crate::table_view::table_row_height(ctx, app.tables[0].settings().icon_size())
    }

    fn rendered_column(app: &App, column: crate::file_table::Column) -> (f32, f32) {
        let mut x = 0.0;
        for visible in app.tables[0].visible_columns() {
            let width = app.tables[0].column_width(visible);
            if visible == column {
                return (x, width);
            }
            x += width;
        }
        panic!("column not visible: {column:?}");
    }

    fn click_with_modifiers(
        ctx: &Context,
        app: &mut App,
        pos: Pos2,
        button: PointerButton,
        modifiers: Modifiers,
    ) {
        frame(ctx, app, vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(pos)]);
        frame(
            ctx,
            app,
            vec![
                Event::ModifiersChanged(modifiers),
                Event::PointerButton { pos, button, pressed: true, modifiers },
            ],
        );
        frame(
            ctx,
            app,
            vec![
                Event::ModifiersChanged(modifiers),
                Event::PointerButton { pos, button, pressed: false, modifiers },
            ],
        );
    }

    #[test]
    fn app_table__loads_real_folder_and_renders_rows() {
        let (left, _right, mut app) = temp_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        assert!(app.tables[0].error().is_none());
        assert_eq!(app.tables[0].file_count(), 4 + usize::from(cfg!(unix)));
        assert_eq!(app.tables[1].file_count(), 1);
        assert!(app.status_text().contains("of"));
        // Вторая панель загружается своим каталогом.
        app.active_panel = PanelSide::Right;
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.tables[1].rows()[0].name(), "right.txt");
        assert_eq!(
            app.tables[0].folder_url().map(mc_vfs::FileUrl::path),
            Some(left.path().to_str().expect("utf8"))
        );
    }

    #[test]
    fn app_table__virtualizes_large_directory() {
        let left = mc_testkit::TempDir::new("gui-app-many").expect("temp dir");
        for index in 0..300 {
            std::fs::write(left.path().join(format!("file-{index:03}.txt")), b"").expect("write");
        }
        let right = mc_testkit::TempDir::new("gui-app-many-r").expect("temp dir");
        let mut app = App::new(
            Instant::now(),
            left.path().to_str().expect("utf8"),
            right.path().to_str().expect("utf8"),
        );
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.tables[0].file_count(), 300);
        let range = app.tables[0].last_visible_rows().expect("visible range");
        assert!(!range.is_empty());
        assert!(range.len() < 100, "rendered too many rows: {}", range.len());
        assert!(range.end <= 300);
    }

    #[test]
    fn app_table__header_click__sorts_and_reverses() {
        let (_left, _right, mut app) = temp_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        let content = left_content_rect(&app);
        let (size_x, size_width) = rendered_column(&app, crate::file_table::Column::Size);
        let pos = Pos2::new(
            content.min.x + size_x + size_width / 2.0,
            content.min.y + crate::table_view::TABLE_HEADER_HEIGHT / 2.0,
        );
        click_at(&ctx, &mut app, pos);
        assert_eq!(app.tables[0].sort_info().criterion(), crate::file_table::Column::Size);
        assert!(app.tables[0].sort_info().ascending());
        // Повторный клик меняет направление.
        frame(&ctx, &mut app, vec![]);
        click_at(&ctx, &mut app, pos);
        assert!(!app.tables[0].sort_info().ascending());
        frame(&ctx, &mut app, vec![]);
        // Наведение на заголовок рисует hover-состояние.
        frame(&ctx, &mut app, vec![Event::PointerMoved(pos)]);
        frame(&ctx, &mut app, vec![Event::PointerMoved(pos)]);
    }

    #[test]
    fn app_table__row_click_and_mark_actions__select_and_mark() {
        let (_left, _right, mut app) = temp_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        let content = left_content_rect(&app);
        let stride = row_stride(&ctx, &app);
        let row_y = content.min.y
            + crate::table_view::TABLE_HEADER_HEIGHT
            + stride
            + row_height(&ctx, &app) / 2.0;
        let pos = Pos2::new(content.min.x + 40.0, row_y);
        click_at(&ctx, &mut app, pos);
        assert_eq!(app.tables[0].selected_row(), 1, "row 1 selected");
        // Ctrl+клик отмечает строку.
        click_with_modifiers(
            &ctx,
            &mut app,
            pos,
            PointerButton::Primary,
            Modifiers { ctrl: true, ..Modifiers::NONE },
        );
        assert_eq!(app.tables[0].marked_count(), 1);
        // Ctrl+клик снимает отметку.
        click_with_modifiers(
            &ctx,
            &mut app,
            pos,
            PointerButton::Primary,
            Modifiers { ctrl: true, ..Modifiers::NONE },
        );
        assert_eq!(app.tables[0].marked_count(), 0);
        // Средняя кнопка также переключает отметку.
        click_with_modifiers(&ctx, &mut app, pos, PointerButton::Middle, Modifiers::NONE);
        assert_eq!(app.tables[0].marked_count(), 1);
        // Shift+клик отмечает диапазон.
        let other_y = 2.0_f32.mul_add(
            stride,
            content.min.y + crate::table_view::TABLE_HEADER_HEIGHT + row_height(&ctx, &app) / 2.0,
        );
        let other_pos = Pos2::new(content.min.x + 40.0, other_y);
        click_with_modifiers(
            &ctx,
            &mut app,
            other_pos,
            PointerButton::Primary,
            Modifiers { shift: true, ..Modifiers::NONE },
        );
        assert!(app.tables[0].marked_count() >= 1);
        // Правый клик выбирает строку (меню — 11.6).
        click_with_modifiers(&ctx, &mut app, pos, PointerButton::Secondary, Modifiers::NONE);
        assert_eq!(app.tables[0].selected_row(), 1);
    }

    #[test]
    fn app_table__header_resize_drag__disables_auto_and_changes_width() {
        let (_left, _right, mut app) = temp_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        let content = left_content_rect(&app);
        let (size_x, old_width) = rendered_column(&app, crate::file_table::Column::Size);
        let handle = Pos2::new(
            content.min.x + size_x + old_width,
            content.min.y + crate::table_view::TABLE_HEADER_HEIGHT / 2.0,
        );
        frame(&ctx, &mut app, vec![Event::PointerMoved(handle)]);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos: handle,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        let target = Pos2::new(handle.x + 25.0, handle.y);
        frame(&ctx, &mut app, vec![Event::PointerMoved(target)]);
        frame(&ctx, &mut app, vec![Event::PointerMoved(target)]);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos: target,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(!app.tables[0].auto_size_columns());
        assert!(app.tables[0].column_width(crate::file_table::Column::Size) > old_width);
    }

    #[test]
    fn app_table__selected_and_inactive_states_and_status_texts__render() {
        let (_left, _right, mut app) = temp_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        let content = left_content_rect(&app);
        let stride = row_stride(&ctx, &app);
        let row_y = content.min.y
            + crate::table_view::TABLE_HEADER_HEIGHT
            + stride
            + row_height(&ctx, &app) / 2.0;
        let pos = Pos2::new(content.min.x + 40.0, row_y);
        click_at(&ctx, &mut app, pos);
        assert!(app.status_text().contains("selected"));
        assert!(app.volume_text().starts_with("Free: "));
        // Неактивная панель (активна правая) рисует выбранную строку иначе.
        let right_pos = Pos2::new(700.0, 300.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(right_pos)]);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos: right_pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(app.active_panel, PanelSide::Right);
        frame(&ctx, &mut app, vec![]);
        assert!(app.status_text().contains("selected"));
    }

    #[test]
    fn app_table__long_names_narrow_window__truncates_and_renders() {
        let left = mc_testkit::TempDir::new("gui-app-long").expect("temp dir");
        std::fs::write(
            left.path().join("very-long-file-name-that-does-not-fit-in-narrow-panel.txt"),
            b"x",
        )
        .expect("write");
        let right = mc_testkit::TempDir::new("gui-app-long-r").expect("temp dir");
        let mut app = App::new(
            Instant::now(),
            left.path().to_str().expect("utf8"),
            right.path().to_str().expect("utf8"),
        );
        let ctx = Context::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(160.0, 200.0))),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.show(ui)).drop_without_applying_deltas();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(160.0, 200.0))),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.show(ui)).drop_without_applying_deltas();
        assert_eq!(app.tables[0].file_count(), 1);
    }

    #[test]
    fn app_table__tab_switch__loads_new_location_into_table() {
        let (_left, _right, mut app) = temp_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        let other = app.vfs.parse("/tmp").expect("tmp url");
        app.tabs[0].add_and_select(other.clone());
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.tables[0].folder_url(), Some(&other));
        assert_eq!(app.window_title(), format_window_title("/tmp", cfg!(target_os = "macos")));
    }
    fn location_bar_rect(app: &App, side: PanelSide) -> Rect {
        let area = test_area();
        let (body, _) = split_status_bar(area);
        let layout = app.splitter.layout(body);
        let (_, bar, _) = panel_parts(panel_rect(&layout, side));
        bar
    }

    #[test]
    fn app_navigation__navigate_back_forward_up__updates_location_and_history() {
        let (left, _right, mut app) = temp_app();
        let ctx = Context::default();
        let base = left.path().to_path_buf();
        let nested = base.join("dir");
        let sub = nested.join("inner");
        std::fs::create_dir(&sub).expect("mkdir");
        let base_url = app.vfs.location_url(base.to_str().expect("utf8"));
        let nested_url = app.vfs.location_url(nested.to_str().expect("utf8"));
        let sub_url = app.vfs.location_url(sub.to_str().expect("utf8"));
        frame(&ctx, &mut app, vec![]);
        assert_eq!(tab_path(&app, 0).trim_end_matches('/'), base_url.path().trim_end_matches('/'));
        app.apply_location_action(0, LocationAction::Navigate(Box::new(nested_url.clone())));
        frame(&ctx, &mut app, vec![]);
        app.apply_location_action(0, LocationAction::Navigate(Box::new(sub_url.clone())));
        frame(&ctx, &mut app, vec![]);
        assert_eq!(tab_path(&app, 0).trim_end_matches('/'), sub_url.path().trim_end_matches('/'));
        assert!(app.tables[0].error().is_none());
        // Кнопка «назад» в адресной строке панели.
        let bar = location_bar_rect(&app, PanelSide::Left);
        let back = Pos2::new(
            bar.min.x + 4.0 + crate::location_bar::NAV_BUTTON_WIDTH / 2.0,
            bar.center().y,
        );
        frame(&ctx, &mut app, vec![Event::PointerMoved(back)]);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos: back,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos: back,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(
            tab_path(&app, 0).trim_end_matches('/'),
            nested_url.path().trim_end_matches('/')
        );
        assert_eq!(app.tables[0].folder_url(), Some(&nested_url));
        // «Вперёд» возвращает в /inner.
        let forward =
            Pos2::new(back.x + crate::location_bar::NAV_BUTTON_WIDTH + 2.0, bar.center().y);
        click_at(&ctx, &mut app, forward);
        assert_eq!(tab_path(&app, 0).trim_end_matches('/'), sub_url.path().trim_end_matches('/'));
        // «Вверх» переходит в родительский каталог.
        let up = Pos2::new(forward.x + crate::location_bar::NAV_BUTTON_WIDTH + 2.0, bar.center().y);
        click_at(&ctx, &mut app, up);
        assert_eq!(
            tab_path(&app, 0).trim_end_matches('/'),
            nested_url.path().trim_end_matches('/')
        );
    }

    #[test]
    fn app_navigation__locked_tab__buttons_disabled() {
        let (_left, _right, mut app) = temp_app();
        let ctx = Context::default();
        let base = app.tabs[0].active().location().clone();
        let parent = base.parent().expect("parent");
        app.tabs[0].set_active_locked(true);
        frame(&ctx, &mut app, vec![]);
        let bar = location_bar_rect(&app, PanelSide::Left);
        let up = Pos2::new(
            2.0_f32.mul_add(
                crate::location_bar::NAV_BUTTON_WIDTH + 2.0,
                bar.min.x + 4.0 + crate::location_bar::NAV_BUTTON_WIDTH / 2.0,
            ),
            bar.center().y,
        );
        click_at(&ctx, &mut app, up);
        assert_eq!(tab_path(&app, 0), base.path());
        app.apply_location_action(0, LocationAction::Parent);
        assert_eq!(tab_path(&app, 0), parent.path());
    }

    #[test]
    fn app_navigation__per_tab_history__independent() {
        let (_left, _right, mut app) = temp_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        app.apply_location_action(0, LocationAction::Navigate(Box::new(file_url(&app, "/tmp"))));
        app.tabs[0].add_and_select(app.tabs[0].active().location().clone());
        app.apply_location_action(0, LocationAction::Navigate(Box::new(file_url(&app, "/"))));
        assert!(app.tabs[0].active().history().has_back_folder());
        // Переключение на первую вкладку: её история осталась на /tmp с одной записью.
        let _ = app.tabs[0].select(0);
        assert_eq!(tab_path(&app, 0), "/tmp");
        assert!(app.tabs[0].active().history().has_back_folder());
        assert!(!app.tabs[0].active().history().has_forward_folder());
    }

    #[test]
    fn app_quick_search__typing_arrows_backspace_escape__selects_matches() {
        let (_left, _right, mut app) = temp_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        // Ввод "t": совпадают a.txt и b.txt.
        frame(&ctx, &mut app, vec![Event::Text("t".to_owned())]);
        assert_eq!(app.status_text(), "t");
        assert_eq!(app.quick_search_found(), Some(true));
        let first = app.tables[0].selected_row();
        assert!(app.tables[0].row(first).expect("row").name().contains('t'));
        // Вниз — следующее совпадение.
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        let second = app.tables[0].selected_row();
        assert_ne!(first, second);
        assert!(app.tables[0].row(second).expect("row").name().contains('t'));
        // Ещё вниз — совпадений больше нет, выбор не меняется.
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(app.tables[0].selected_row(), second);
        assert_eq!(app.quick_search_found(), Some(false));
        // Вверх — возврат к первому совпадению.
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(app.tables[0].selected_row(), first);
        assert_eq!(app.quick_search_found(), Some(true));
        // Backspace убирает символ; Esc завершает поиск.
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::Backspace,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(app.quick_search[0].is_active());
        assert_eq!(app.quick_search[0].search_string().len(), 0);
        assert_eq!(app.status_text(), "");
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(!app.quick_search[0].is_active());
        assert_ne!(app.status_text(), "t");
        // Ввод без совпадений — найденное = false.
        frame(&ctx, &mut app, vec![Event::Text("zzzz".to_owned())]);
        assert_eq!(app.status_text(), "zzzz");
        assert_eq!(app.quick_search_found(), Some(false));
        // Переход по локации сбрасывает быстрый поиск.
        app.apply_location_action(0, LocationAction::Parent);
        assert!(!app.quick_search[0].is_active());
        assert_eq!(app.quick_search_found(), None);
    }

    #[test]
    fn app_quick_search__modifier_or_focused_field__ignored() {
        let (_left, _right, mut app) = temp_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        // Ctrl+символ не запускает быстрый поиск.
        let input = RawInput {
            screen_rect: Some(test_area()),
            events: vec![
                Event::ModifiersChanged(Modifiers { ctrl: true, ..Modifiers::NONE }),
                Event::Text("a".to_owned()),
            ],
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.show(ui)).drop_without_applying_deltas();
        assert!(!app.quick_search[0].is_active());
        // Фокус в поле адреса — текст не перехватывается быстрым поиском.
        let field_id = Id::unique(("mc-location-field", 0));
        let input = RawInput {
            screen_rect: Some(test_area()),
            events: vec![Event::Text("a".to_owned())],
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            ui.ctx().memory_mut(|memory| memory.request_focus(field_id));
            app.show(ui);
        })
        .drop_without_applying_deltas();
        assert!(!app.quick_search[0].is_active());
    }
}
