//! Каркас главного окна: две панели, сплиттер, вкладки и статус-бар.
//!
//! Отрисовка отделена от поведения: модель вкладок (`tabs.rs`), файловая
//! таблица (`file_table.rs`, `table_view.rs`), геометрия сплиттера (`splitter.rs`)
//! и тема (`theme.rs`) не зависят от GPU, а `App::show` рисует кадр в
//! переданный `egui::Ui` и проверяется headless-тестами через
//! `egui::Context::run_ui`.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use egui::{
    Align2, Color32, CursorIcon, FontId, Id, Key, Layout, Pos2, Rect, Sense, Stroke, StrokeKind,
    Ui, UiBuilder, ViewportCommand, vec2,
};
use mc_archive::ArchiverFormat;
use mc_command::Command;
use mc_core::{GlobalLocationHistory, LocationEvent};
use mc_job::{
    CollisionDialog, CopyJob, CopyMode, DeleteJob, FileCollisionAction, FileJob, JobOptions,
    MoveJob,
};
use mc_process::{ProcessOptions, ProcessRunner};
use mc_text::CustomDateFormat;
use mc_translator::{Locale, Translator};

use crate::actions::{ActionId, ActionParameters, ActionRegistry, command_action_id};
use crate::command_bar::{COMMAND_BAR_HEIGHT, CommandBar, CommandBarFrame};
use crate::dialogs::{
    self, DeleteDialog, DialogReply, DialogRequest, DialogRequests, DialogState, GuiDialogHandler,
    PackDialog, PropertiesDialog, RenameDialog, Responder, TransferDialog, TransferKind,
};
use crate::dnd::{self, DndContext, DragPayload, TransferableFileSet};
use crate::file_table::{Column, FileTable, FilenameRename, TableSettings};
use crate::icons::IconCache;
use crate::keymap::ActionKeymap;
use crate::location_bar::{LOCATION_BAR_HEIGHT, LocationAction, LocationBar};
use crate::menu_bar::{self, Menu};
use crate::quick_search::{DEFAULT_QUICK_SEARCH_TIMEOUT, QuickSearch, QuickSearchAction};
use crate::quicklist::{
    self, QuickList, QuickListAction, QuickListColors, QuickListEntry, QuickListIcon,
    QuickListKind, QuickListTarget, RecentExecutedFiles,
};
use crate::splitter::{SplitLayout, Splitter};
use crate::table_view::TableMenuContext;
use crate::tabs::Tabs;
use crate::theme::data::{cache_index, fonts as theme_fonts};
use crate::theme::{self, Palette, SystemColors, ThemeCache, ThemeKind, ThemeManager};
use crate::toolbar::{TOOLBAR_HEIGHT, ToolBar, ToolbarAction, ToolbarFrame};
use crate::vfs::{self, Vfs};

/// Высота статус-бара в логических пикселях.
pub const STATUS_BAR_HEIGHT: f32 = 24.0;
/// Высота полосы вкладок в панели в логических пикселях.
pub const TAB_STRIP_HEIGHT: f32 = 26.0;
/// Высота строки меню в логических пикселях.
pub const MENU_BAR_HEIGHT: f32 = 22.0;
/// Горизонтальный отступ внутри полосы вкладок и статус-бара.
const PADDING: f32 = 8.0;
/// Минимальная ширина заголовка вкладки.
const TAB_MIN_WIDTH: f32 = 56.0;
/// Ширина кнопки закрытия вкладки.
const TAB_CLOSE_WIDTH: f32 = 16.0;
/// Размер иконки замка/крестика вкладки (`FileTableTabHeader`: 12 px; замок 8×9).
const TAB_ICON_SIZE: f32 = 12.0;
/// Ширина кнопки «+» (новая вкладка).
const TAB_ADD_WIDTH: f32 = 22.0;
/// Ширина кнопки переключения темы в статус-баре.
pub const THEME_BUTTON_WIDTH: f32 = 150.0;
/// Число строк, перемещаемых действиями «блок» (`Select/MarkNextBlockAction`).
const BLOCK_ROWS: usize = 5;
/// Запасной размер страницы, если таблица ещё не рисовалась.
const DEFAULT_PAGE_ROWS: usize = 10;
/// Действия, которые могут появиться в контекстном меню таблицы (для
/// вычисления доступности).
const POPUP_ACTIONS: [&str; 20] = [
    "Open",
    "OpenNatively",
    "OpenAs",
    "OpenInNewTab",
    "ShowInEnclosingFolder",
    "CopyFilesToClipboard",
    "CopyFileNames",
    "CopyFileBaseNames",
    "CopyFilePaths",
    "PasteClipboardFiles",
    "MarkAll",
    "UnmarkAll",
    "MarkSelectedFile",
    "Refresh",
    "RevealInDesktop",
    "Rename",
    "Delete",
    "ShowFileProperties",
    "ChangePermissions",
    "ChangeDate",
];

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

    /// Противоположная панель.
    const fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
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
    index: usize,
    header: Rect,
    close: Option<Rect>,
    lock: Option<Rect>,
}

/// Режим приёма сброшенных файлов (`FileDropTransferHandler.changeFolderOnlyMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DropMode {
    /// Копирование/перемещение в текущий каталог панели.
    Normal,
    /// Переход к сброшенному файлу/каталогу (адресная строка панели).
    ChangeFolderOnly,
}

/// Фоновое задание переноса/удаления/переименования и обновление панелей.
struct PendingTransfer {
    job: FileJob,
    refresh: [bool; 2],
    /// Продолжение последовательного переименования по `Tab`
    /// (`consecutiveRename`): панель и файл следующей строки.
    continue_rename: Option<RenameContinuation>,
}

/// Продолжение правки имени после задания (`consecutiveRename`).
struct RenameContinuation {
    panel: usize,
    next_file: Option<mc_vfs::FileHandle>,
}

/// Фоновое задание упаковки/распаковки архива: флаг завершения потока
/// (`ArchiveJob`/`UnpackJob` без `FileJob`-инфраструктуры и прогресса — 11.22).
struct PendingArchiveJob {
    done: Arc<AtomicBool>,
}

/// Открытый модальный диалог приложения (одновременно показывается один).
enum ActiveDialog {
    /// Диалог назначения переноса (`CopyDialog`/`MoveDialog`/`LocalCopyDialog`).
    Transfer(Box<TransferDialog>),
    /// Диалог подтверждения удаления (`DeleteDialog`).
    Delete(Box<DeleteDialog>),
    /// Диалог коллизии имён от задания (`FileCollisionDialog`).
    Collision { dialog: Box<CollisionDialog>, apply_to_all: bool, responder: Responder },
    /// Диалог нового имени (`FileCollisionRenameDialog`) по запросу задания
    /// при коллизии.
    Rename { dialog: RenameDialog, responder: Responder },
    /// Диалог свойств файла/группы файлов (`PropertiesDialog`).
    Properties(Box<PropertiesDialog>),
    /// Диалог упаковки файлов в архив (`PackDialog`).
    Pack(Box<PackDialog>),
}

/// Каркас приложения: две панели с вкладками и файловыми таблицами,
/// сплиттер, статус-бар и тема.
#[allow(clippy::struct_excessive_bools)]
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
    applied_theme_key: Option<(ThemeKind, crate::theme::ThemeType, String)>,
    theme_manager: ThemeManager,
    theme_cache: ThemeCache,
    fonts_installed: bool,
    measurer_font: Option<FontId>,
    last_title: Option<String>,
    started_at: Instant,
    first_frame_logged: bool,
    actions: ActionRegistry,
    keymap: ActionKeymap,
    menus: Vec<Menu>,
    show_hidden_files: bool,
    show_toolbar: bool,
    show_command_bar: bool,
    show_status_bar: bool,
    toolbar: ToolBar,
    command_bar: CommandBar,
    clipboard_text: Option<String>,
    file_clipboard: Option<mc_vfs::FileSet>,
    pending_select: [Option<mc_vfs::FileHandle>; 2],
    pending_transfers: Vec<PendingTransfer>,
    pending_archives: Vec<PendingArchiveJob>,
    last_pack_format: ArchiverFormat,
    dialog_requests: Arc<DialogRequests>,
    dialog: Option<ActiveDialog>,
    tab_scroll: [f32; 2],
    global_history: GlobalLocationHistory,
    recent_executed_files: RecentExecutedFiles,
    quick_list: Option<QuickList>,
    quick_list_panel: PanelSide,
    close_requested: bool,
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
        let actions = ActionRegistry::new();
        let translator = bundled_translator();
        let menus = menu_bar::build_menu_bar(&translator);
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
            translator,
            active_panel: PanelSide::Left,
            splitter: Splitter::default(),
            theme: ThemeKind::MaterialLight,
            applied_theme: None,
            applied_theme_key: None,
            theme_manager: ThemeManager::in_memory(),
            theme_cache: ThemeCache::for_palette(&ThemeKind::MaterialLight.palette()),
            fonts_installed: false,
            measurer_font: None,
            last_title: None,
            started_at,
            first_frame_logged: false,
            actions,
            keymap: ActionKeymap::new(),
            menus,
            show_hidden_files: false,
            show_toolbar: mc_prefs::defaults::TOOLBAR_VISIBLE,
            show_command_bar: mc_prefs::defaults::COMMAND_BAR_VISIBLE,
            show_status_bar: mc_prefs::defaults::STATUS_BAR_VISIBLE,
            toolbar: ToolBar::new(),
            command_bar: CommandBar::new(),
            clipboard_text: None,
            file_clipboard: None,
            pending_select: [None, None],
            pending_transfers: Vec::new(),
            pending_archives: Vec::new(),
            last_pack_format: ArchiverFormat::Zip,
            dialog_requests: Arc::new(DialogRequests::new()),
            dialog: None,
            tab_scroll: [0.0; 2],
            global_history: GlobalLocationHistory::new(),
            recent_executed_files: RecentExecutedFiles::new(),
            quick_list: None,
            quick_list_panel: PanelSide::Left,
            close_requested: false,
        }
    }

    /// Менеджер тем (встроенные, пользовательская и дополнительные темы).
    #[must_use]
    pub const fn theme_manager(&self) -> &ThemeManager {
        &self.theme_manager
    }

    /// Задать менеджер тем (например, с каталогом настроек из `main`).
    #[must_use]
    pub fn with_theme_manager(mut self, manager: ThemeManager) -> Self {
        self.theme_manager = manager;
        self.applied_theme_key = None;
        self
    }

    /// Подключить измерение ширины текста таблицы текущим шрифтом темы
    /// (этап 11.3: реальные метрики вместо оценки `CHAR_WIDTH`; этап 11.9:
    /// шрифт меняется вместе с темой).
    fn ensure_text_measurers(&mut self, ctx: &egui::Context) {
        let font = self.theme_cache.table_font.font_id();
        if self.measurer_font.as_ref() == Some(&font) {
            return;
        }
        self.measurer_font = Some(font.clone());
        let ctx = ctx.clone();
        for table in &mut self.tables {
            let ctx = ctx.clone();
            let font = font.clone();
            table.set_text_measurer(move |text| {
                ctx.fonts_mut(|fonts| {
                    fonts.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE).size().x
                })
            });
        }
    }

    /// Применить базовую тему каркаса и данные текущей темы Java к `egui`.
    fn apply_theme(&mut self, ctx: &egui::Context) {
        let system = SystemColors::from_palette(&self.theme.palette());
        let data = self.theme_manager.current_theme().data.clone();
        theme::apply_with_theme(ctx, self.theme, &data, &system);
        self.theme_cache = ThemeCache::from_theme(&data, &system);
        self.applied_theme = Some(self.theme);
        self.applied_theme_key = Some((
            self.theme,
            self.theme_manager.current_theme().kind,
            self.theme_manager.current_theme().name.clone(),
        ));
        self.measurer_font = None;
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

    /// Подсказка объёма тома — процент свободного места (`VolumeSpaceLabel`).
    fn volume_tooltip(&self) -> Option<String> {
        let space = self.tables[self.active_panel.index()].volume_space()?;
        let free = space.free?;
        let total = space.total?;
        if total <= 0 {
            return None;
        }
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let percent = (100.0 * free as f32 / total as f32) as i32;
        Some(format!("{percent}%"))
    }

    /// Нарисовать кадр приложения в корневом `egui::Ui`.
    pub fn show(&mut self, ui: &mut Ui) {
        if !self.first_frame_logged {
            self.first_frame_logged = true;
            let elapsed_ms = self.started_at.elapsed().as_secs_f64() * 1000.0;
            tracing::info!(target: "mc_gui::startup", elapsed_ms, "first frame");
        }
        if !self.fonts_installed {
            theme::install_fonts(ui.ctx());
            self.fonts_installed = true;
        }
        let key = (
            self.theme,
            self.theme_manager.current_theme().kind,
            self.theme_manager.current_theme().name.clone(),
        );
        if self.applied_theme != Some(self.theme) || self.applied_theme_key != Some(key) {
            self.apply_theme(ui.ctx());
        }
        let title = self.window_title();
        if self.last_title.as_deref() != Some(title.as_str()) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_title = Some(title);
        }

        if let Some(text) = self.clipboard_text.take() {
            ui.ctx().copy_text(text);
        }
        if self.close_requested {
            self.close_requested = false;
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        self.poll_pending_transfers();
        self.poll_pending_archives();
        self.poll_dialog_requests();
        self.ensure_text_measurers(ui.ctx());
        let system = SystemColors::from_palette(&self.theme.palette());
        let palette =
            self.theme.palette().with_theme(&self.theme_manager.current_theme().data, &system);
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, palette.window_bg);
        let (rest, command_rect) = if self.show_command_bar {
            split_bottom_bar(area, COMMAND_BAR_HEIGHT)
        } else {
            (area, Rect::ZERO)
        };
        let (body_with_menu, status_rect) =
            if self.show_status_bar { split_status_bar(rest) } else { (rest, Rect::ZERO) };
        let (menu_rect, rest) = split_menu_bar(body_with_menu);
        let (toolbar_rect, body) =
            if self.show_toolbar { split_toolbar(rest) } else { (Rect::ZERO, rest) };
        let layout = self.splitter.layout(body);

        // Нажатие в области панели делает её активной (в Java — active panel).
        if ui.input(|i| i.pointer.primary_pressed())
            && let Some(pos) = ui.ctx().pointer_interact_pos()
            && let Some(side) =
                PanelSide::ALL.into_iter().find(|side| panel_rect(&layout, *side).contains(pos))
        {
            self.active_panel = side;
        }

        self.show_menu_bar(ui, menu_rect, palette);
        if self.show_toolbar {
            self.show_toolbar(ui, toolbar_rect, palette);
        }
        self.show_panel(ui, layout.left, PanelSide::Left, palette);
        self.show_splitter(ui, &layout, body, palette);
        self.show_panel(ui, layout.right, PanelSide::Right, palette);
        self.handle_dnd(ui, &layout, palette);
        let quick_list_open = self.quick_list.is_some();
        // Клавиши таблицы обрабатываются один раз за кадр для активной панели:
        // если обрабатывать их в `show_panel`, действие `SwitchActiveTable`
        // переключит панель внутри кадра, и то же событие обработается ещё раз
        // уже для новой активной панели (Tab «не работает»). Текстовые поля
        // (адресная строка, диалоги) забирают клавиатуру себе.
        if self.dialog.is_none() && !ui.ctx().text_edit_focused() && !quick_list_open {
            let index = self.active_panel.index();
            let now = Instant::now();
            self.handle_table_keys(index, ui);
            self.handle_quick_search_keys(index, ui, now);
        }
        if self.show_status_bar {
            self.show_status_bar(ui, status_rect, palette);
        }
        if self.show_command_bar {
            self.show_command_bar(ui, command_rect, palette);
        }
        self.show_open_quick_list(ui, &layout, palette);
        self.show_dialog(ui, palette);
    }

    /// Показать открытый быстрый список поверх панели и выполнить выбор.
    fn show_open_quick_list(&mut self, ui: &mut Ui, layout: &SplitLayout, palette: Palette) {
        let Some(mut list) = self.quick_list.take() else {
            return;
        };
        let panel = self.quick_list_panel;
        let panel_rect = panel_rect(layout, panel);
        let (_, location_rect, _) =
            panel_parts_for(panel_rect, tab_header_visible(&self.tabs[panel.index()]));
        let system = SystemColors::from_palette(&self.theme.palette());
        let data = self.theme_manager.current_theme().data.clone();
        let colors = QuickListColors::from_theme(&data, &system);
        let now = Instant::now();
        let _ = list.tick(now);
        let action = quicklist::show_quick_list(
            ui,
            panel_rect,
            location_rect.max.y - panel_rect.min.y,
            &mut list,
            &colors,
            palette,
            &self.theme_cache,
            &mut self.icons,
            now,
        );
        match action {
            QuickListAction::None => self.quick_list = Some(list),
            QuickListAction::Close => {}
            QuickListAction::Accept(target) => {
                let _ = self.accept_quick_list_target(panel, *target);
            }
        }
    }

    /// Построить пункты быстрого списка для панели `index`.
    fn quick_list_entries(&self, index: usize, kind: QuickListKind) -> Vec<QuickListEntry> {
        let current = self.tabs[index].active().location();
        match kind {
            QuickListKind::ParentFolders => quicklist::parent_folders(current)
                .into_iter()
                .map(|url| self.location_entry(url))
                .collect(),
            QuickListKind::RecentLocations => {
                quicklist::recent_locations(&self.global_history.history(), current)
                    .into_iter()
                    .map(|url| self.location_entry(url))
                    .collect()
            }
            QuickListKind::RecentExecutedFiles => self
                .recent_executed_files
                .files()
                .iter()
                .cloned()
                .map(|url| {
                    let label = vfs::display_location(&url);
                    let icon = quicklist::file_icon_for(&self.vfs, &url);
                    QuickListEntry::new(label, icon, QuickListTarget::ExecutedFile(url))
                })
                .collect(),
            QuickListKind::Bookmarks => Vec::new(),
            QuickListKind::Roots => quicklist::root_folders(&self.vfs.root_url())
                .into_iter()
                .map(|url| self.location_entry(url))
                .collect(),
            QuickListKind::Tabs => self.tabs[index]
                .tabs()
                .iter()
                .enumerate()
                .filter(|(tab_index, _)| *tab_index != self.tabs[index].active_index())
                .map(|(tab_index, tab)| {
                    let icon =
                        if tab.is_locked() { QuickListIcon::Lock } else { QuickListIcon::Empty };
                    QuickListEntry::new(tab.display_title(), icon, QuickListTarget::Tab(tab_index))
                })
                .collect(),
        }
    }

    /// Пункт перехода к локации с иконкой файла.
    fn location_entry(&self, url: mc_vfs::FileUrl) -> QuickListEntry {
        let label = vfs::display_location(&url);
        let icon = quicklist::file_icon_for(&self.vfs, &url);
        QuickListEntry::new(label, icon, QuickListTarget::Location(url))
    }

    /// Открыть быстрый список для активной панели.
    fn open_quick_list(&mut self, kind: QuickListKind) -> bool {
        let index = self.active_panel.index();
        let entries = self.quick_list_entries(index, kind);
        let header = quicklist::quick_list_header(kind, &self.actions, &self.translator);
        let empty_message = self.translator.get(kind.empty_message_key());
        self.quick_list = Some(QuickList::new(kind, header, empty_message, entries));
        self.quick_list_panel = self.active_panel;
        true
    }

    /// Выполнить выбор пункта быстрого списка.
    fn accept_quick_list_target(&mut self, panel: PanelSide, target: QuickListTarget) -> bool {
        let index = panel.index();
        match target {
            QuickListTarget::Location(url) => self.change_panel_location(index, url),
            QuickListTarget::Tab(tab_index) => self.tabs[index].select(tab_index),
            QuickListTarget::ExecutedFile(_) => false,
        }
    }

    /// Показать верхнюю панель инструментов и выполнить выбранное действие.
    fn show_toolbar(&mut self, ui: &mut Ui, rect: Rect, palette: Palette) {
        let enabled = self.toolbar_enabled_ids();
        let history = {
            let history = self.tabs[self.active_panel.index()].active().history();
            (history.back_folders(), history.forward_folders())
        };
        let now = Instant::now();
        let result = {
            let frame = ToolbarFrame {
                registry: &self.actions,
                translator: &self.translator,
                keymap: &self.keymap,
                palette,
                enabled: &enabled,
                icons: &mut self.icons,
                back_history: &history.0,
                forward_history: &history.1,
                now,
            };
            self.toolbar.show(ui, rect, frame)
        };
        match result {
            Some(ToolbarAction::Action(parameters)) => {
                let _ = self.perform_action(&parameters);
            }
            Some(ToolbarAction::Navigate(url)) => {
                let index = self.active_panel.index();
                let _ = self.change_panel_location(index, url);
            }
            None => {}
        }
    }

    /// Показать нижнюю панель команд и выполнить выбранное действие.
    fn show_command_bar(&mut self, ui: &mut Ui, rect: Rect, palette: Palette) {
        let enabled = self.command_bar_enabled_ids();
        let result = {
            let frame = CommandBarFrame {
                registry: &self.actions,
                translator: &self.translator,
                keymap: &self.keymap,
                palette,
                enabled: &enabled,
                icons: &mut self.icons,
            };
            self.command_bar.show(ui, rect, frame)
        };
        if let Some(parameters) = result {
            let _ = self.perform_action(&parameters);
        }
    }

    /// Доступность кнопок панели инструментов.
    fn toolbar_enabled_ids(&self) -> BTreeSet<String> {
        let index = self.active_panel.index();
        let mut ids = BTreeSet::new();
        for id in self.toolbar.attributes().actions().iter().flatten() {
            ids.insert(id.id().to_owned());
        }
        ids.retain(|id| {
            self.action_enabled_for(&ActionParameters::new(action_id_for_menu(id)), index)
        });
        ids
    }

    /// Доступность кнопок панели команд (с учётом альтернативных действий).
    fn command_bar_enabled_ids(&self) -> BTreeSet<String> {
        let index = self.active_panel.index();
        let attributes = self.command_bar.attributes();
        let mut ids = BTreeSet::new();
        for action in attributes.actions() {
            ids.insert(action.id().to_owned());
        }
        for action in attributes.alternate_actions().iter().flatten() {
            ids.insert(action.id().to_owned());
        }
        ids.retain(|id| {
            self.action_enabled_for(&ActionParameters::new(action_id_for_menu(id)), index)
        });
        ids
    }

    fn show_panel(&mut self, ui: &mut Ui, rect: Rect, side: PanelSide, palette: Palette) {
        let index = side.index();
        ui.painter().rect_filled(rect, 0.0, palette.panel_bg);
        ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);
        let show_tab_header = tab_header_visible(&self.tabs[index]);
        let (strip, location_rect, content) = panel_parts_for(rect, show_tab_header);
        ui.painter().rect_filled(strip, 0.0, palette.tab_bar_bg);

        // Горизонтальная прокрутка полосы вкладок (в Java —
        // `JTabbedPane.SCROLL_TAB_LAYOUT`): колесо над полосой сдвигает вкладки.
        let mut action = None;
        if show_tab_header {
            {
                let width = tab_total_width(ui, &self.tabs[index]);
                let viewport = (strip.width() - TAB_ADD_WIDTH - PADDING).max(1.0);
                let max_scroll = (width - viewport).max(0.0);
                if ui.rect_contains_pointer(strip) {
                    let delta = ui.input(|input| input.smooth_scroll_delta.y);
                    if delta != 0.0 {
                        self.tab_scroll[index] =
                            (self.tab_scroll[index] - delta).clamp(0.0, max_scroll);
                    }
                }
                self.tab_scroll[index] = self.tab_scroll[index].clamp(0.0, max_scroll);
            }
            let scroll = self.tab_scroll[index];
            let tabs = &self.tabs[index];
            let (hits, add_rect) = tab_hits(ui, strip, tabs, scroll);
            let font = FontId::proportional(12.0);
            for hit in &hits {
                let i = hit.index;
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
                if let Some(lock_rect) = hit.lock {
                    paint_common_icon(
                        ui,
                        lock_rect,
                        crate::icons::LOCK_ICON,
                        &mut self.icons,
                        Color32::WHITE,
                    );
                }
                let text_color = if active { palette.text } else { palette.text_weak };
                let text_x = hit.lock.map_or(hit.header.min.x + PADDING, |lock| lock.max.x + 2.0);
                let painter = ui.painter().with_clip_rect(hit.header);
                painter.text(
                    Pos2::new(text_x, hit.header.center().y),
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
                    let icon = if close.hovered() {
                        crate::icons::CLOSE_ROLLOVER_ICON
                    } else {
                        crate::icons::CLOSE_ICON
                    };
                    let icon_rect = Rect::from_center_size(
                        close_rect.center(),
                        vec2(TAB_ICON_SIZE, TAB_ICON_SIZE),
                    );
                    if !paint_common_icon(ui, icon_rect, icon, &mut self.icons, Color32::WHITE) {
                        let color =
                            if close.hovered() { palette.accent } else { palette.text_weak };
                        ui.painter().text(
                            close_rect.center(),
                            Align2::CENTER_CENTER,
                            "×",
                            FontId::proportional(14.0),
                            color,
                        );
                    }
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
                let _ = self.perform_action(&ActionParameters::new(ActionId::generic("NewTab")));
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
        let location_font = self.theme_cache.font(theme_fonts::LOCATION_BAR_FONT).font_id();
        self.bars[index].set_font(location_font);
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
        if let Some(file) = self.pending_select[index].take()
            && self.tables[index].select_file(&file)
        {
            self.tables[index].request_scroll_to_selected();
        }
        let now = Instant::now();
        if self.quick_search[index].tick(now) {
            self.quick_search_found[index] = None;
        }
        let active = self.active_panel == side;
        let enabled = self.popup_enabled_ids(index);
        let open_as_extensions: Vec<String> = Vec::new();
        let menu = TableMenuContext {
            registry: &self.actions,
            enabled: &enabled,
            open_as_extensions: &open_as_extensions,
            paste_enabled: self.paste_enabled(),
            reveal_supported: cfg!(any(target_os = "macos", target_os = "linux")),
        };
        let chosen = crate::table_view::show_table(
            ui,
            content,
            &mut self.tables[index],
            &self.theme_cache,
            palette,
            active,
            &self.translator,
            &mut self.icons,
            index,
            Some(&self.quick_search[index]),
            Some(&menu),
        );
        if let Some(parameters) = chosen {
            let _ = self.perform_action(&parameters);
        }
        if let Some(rename) = self.tables[index].take_filename_rename() {
            self.apply_filename_rename(index, &rename, ui.ctx());
        }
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
                    // Alt+Shift+буква — комбинации действий (например
                    // Alt+Shift+H): не должны попадать в строку быстрого поиска.
                    if modifiers.alt && modifiers.shift {
                        continue;
                    }
                    // Пробел по неактивному поиску — действие отметки строки.
                    if text == " " && !self.quick_search[index].is_active() {
                        continue;
                    }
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

    /// Клавиши таблицы активной панели по карте горячих клавиш
    /// (`ActionKeymap`: умолчания `ActionShortcuts` и переназначения):
    /// Enter/вправо — `Open`, Backspace/влево — `GoToParent`, Space —
    /// `MarkSelectedFile`, стрелки/Page/Home/End — навигация, Alt+Shift+H —
    /// `ToggleHiddenFiles` и т. д. Пока активен быстрый поиск, клавиши
    /// обрабатывает он, кроме открытия найденного (`Open`).
    fn handle_table_keys(&mut self, index: usize, ui: &Ui) {
        let quick_active = self.quick_search[index].is_active();
        let events = ui.input(|input| input.events.clone());
        for event in events {
            let egui::Event::Key { key, pressed: true, repeat, modifiers, .. } = event else {
                continue;
            };
            let Some(action_id) = self.keymap.action_for_event(key, &modifiers) else {
                // Insert — временная привязка 11.6 (в Java нет акселератора Insert).
                if key == Key::Insert && !repeat && !modifiers.any() {
                    let _ = self.perform_action(&ActionParameters::new(ActionId::generic(
                        "MarkSelectedFile",
                    )));
                    suppress_focus_navigation(ui);
                }
                continue;
            };
            if quick_active {
                // Пока активен быстрый поиск, обычные клавиши принадлежат ему;
                // открытие найденного (`Open`), переключение панели (`Tab` —
                // `SwitchActiveTable`) и отметка с переходом к совпадению
                // (`MarkNextRow`/`MarkPreviousRow` — Shift+стрелки) остаются
                // действиями реестра.
                let plain = !modifiers.any();
                let opens = !repeat && plain && matches!(key, Key::Enter | Key::ArrowRight);
                let switches = plain && key == Key::Tab;
                let marks = matches!(action_id.id(), "MarkNextRow" | "MarkPreviousRow");
                if !opens && !switches && !marks {
                    continue;
                }
            }
            let parameters = ActionParameters::new(action_id);
            if self.is_action_enabled(&parameters) {
                let had_dialog = self.dialog.is_some();
                let _ = self.perform_action(&parameters);
                if !had_dialog && self.dialog.is_some() {
                    // Клавиша, открывшая диалог (например Alt+Enter для свойств),
                    // не должна в том же кадре закрыть его как Enter в модалке.
                    ui.ctx().input_mut(|input| {
                        input.events.retain(|event| !matches!(event, egui::Event::Key { .. }));
                    });
                    break;
                }
            }
            suppress_focus_navigation(ui);
        }
    }

    /// Показать строку меню и выполнить выбранный пункт.
    fn show_menu_bar(&mut self, ui: &mut Ui, rect: Rect, palette: Palette) {
        ui.painter().rect_filled(rect, 0.0, palette.window_bg);
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0, palette.border),
        );
        let enabled = self.menu_enabled_ids();
        let checked = self.menu_checked_ids();
        let mut child = ui.new_child(
            UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(egui::Align::Center)),
        );
        let theme_names = self.theme_manager.available_theme_names(&self.translator);
        let current_theme =
            if self.theme_manager.current_theme().kind == crate::theme::ThemeType::User {
                self.translator.get(crate::theme::manager::USER_THEME_KEY)
            } else {
                self.theme_manager.current_theme().name.clone()
            };
        if let Some(parameters) = menu_bar::show_menu_bar(
            &mut child,
            &self.menus,
            &self.actions,
            &self.translator,
            &self.keymap,
            &enabled,
            &checked,
            &theme_names,
            &current_theme,
            &mut self.icons,
        ) {
            let _ = self.perform_action(&parameters);
        }
    }

    /// Карта горячих клавиш действий.
    #[must_use]
    pub const fn keymap(&self) -> &ActionKeymap {
        &self.keymap
    }

    /// Доступность пунктов меню (`MuAction.isEnabled`), включая команды
    /// динамического подменю `Open with...`.
    fn menu_enabled_ids(&self) -> BTreeSet<String> {
        let index = self.active_panel.index();
        let mut ids = menu_bar::action_ids(&self.menus);
        for command in self.actions.normal_commands() {
            ids.insert(command_action_id(command.alias()));
        }
        ids.retain(|id| {
            self.action_enabled_for(&ActionParameters::new(action_id_for_menu(id)), index)
        });
        ids
    }

    /// Отметки помечаемых пунктов меню (сортировка, переключатели вида).
    fn menu_checked_ids(&self) -> BTreeSet<String> {
        let index = self.active_panel.index();
        let table = &self.tables[index];
        let mut checked = BTreeSet::new();
        let mut mark = |id: &str, on: bool| {
            if on {
                checked.insert(id.to_owned());
            }
        };
        mark("ToggleShowFoldersFirst", table.sort_info().folders_first());
        mark("ToggleHiddenFiles", self.show_hidden_files);
        mark("ToggleLockTab", self.tabs[index].active().is_locked());
        mark("ToggleToolBar", self.show_toolbar);
        mark("ToggleCommandBar", self.show_command_bar);
        mark("ToggleStatusBar", self.show_status_bar);
        mark("ToggleShowParentFolder", table.settings().show_parent_folder);
        mark("ToggleAutoSize", table.auto_size_columns());
        mark(menu_bar::sort_by_action(table.sort_info().criterion()), true);
        for column in Column::ALL {
            mark(menu_bar::toggle_column_action(column), table.is_column_visible(column));
        }
        checked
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
                    self.select_row_scrolled(index, row);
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

    /// Реестр действий и команд.
    #[must_use]
    pub const fn actions(&self) -> &ActionRegistry {
        &self.actions
    }

    /// Зарегистрировать пользовательскую команду (`OpenWith_<alias>`).
    pub fn register_command(&mut self, command: Command) -> bool {
        self.actions.register_command(command)
    }

    /// Включён ли показ скрытых файлов (`ToggleHiddenFiles`).
    #[must_use]
    pub const fn show_hidden_files(&self) -> bool {
        self.show_hidden_files
    }

    /// Видна ли верхняя панель инструментов (`toolbar.visible`).
    #[must_use]
    pub const fn toolbar_visible(&self) -> bool {
        self.show_toolbar
    }

    /// Видна ли нижняя панель команд (`command_bar.visible`).
    #[must_use]
    pub const fn command_bar_visible(&self) -> bool {
        self.show_command_bar
    }

    /// Виден ли статус-бар (`status_bar.visible`).
    #[must_use]
    pub const fn status_bar_visible(&self) -> bool {
        self.show_status_bar
    }

    /// Текст, подготовленный действиями копирования в буфер обмена.
    #[must_use]
    pub fn clipboard_text(&self) -> Option<&str> {
        self.clipboard_text.as_deref()
    }

    /// Доступно ли действие для активной панели (`MuAction.isEnabled`).
    #[must_use]
    pub fn is_action_enabled(&self, parameters: &ActionParameters) -> bool {
        self.action_enabled_for(parameters, self.active_panel.index())
    }

    /// Доступность действий контекстного меню панели `index`.
    fn popup_enabled_ids(&self, index: usize) -> BTreeSet<String> {
        let mut ids: BTreeSet<String> = POPUP_ACTIONS.iter().map(|id| (*id).to_owned()).collect();
        for command in self.actions.normal_commands() {
            ids.insert(command_action_id(command.alias()));
        }
        ids.retain(|id| {
            self.action_enabled_for(&ActionParameters::new(action_id_for_menu(id)), index)
        });
        ids
    }

    /// Доступность действия для панели `index` (порт `FileAction`/
    /// `ActiveTabAction`/`SortByAction`/`ToggleColumnAction` и команд).
    fn action_enabled_for(&self, parameters: &ActionParameters, index: usize) -> bool {
        let id = parameters.action_id().id();
        let table = &self.tables[index];
        let tabs = &self.tabs[index];
        let tab = tabs.active();
        let locked = tab.is_locked();
        let selected = table.selected_file();
        let parent_selected = table.has_parent_folder() && table.selected_row() == 0;
        let marked = table.marked_count() > 0;
        let selected_or_marked = selected.is_some() || marked;
        let has_rows = table.row_count() > 0;
        let markable = table.row_count() > table.first_markable_row();
        let can_open = parent_selected || selected.is_some_and(mc_vfs::FileHandle::is_browsable);
        if let Some(alias) = id.strip_prefix("OpenWith_") {
            return self
                .actions
                .command(alias)
                .is_some_and(|command| !command.has_selected_file_keyword() || selected_or_marked);
        }
        match id {
            "GoBack" => tab.history().has_back_folder() && !locked,
            "GoForward" => tab.history().has_forward_folder() && !locked,
            "GoToParent" | "GoToParentInOtherPanel" | "GoToParentInBothPanels" | "GoToRoot" => {
                !locked && tab.location().parent().is_some()
            }
            "GoToHome" => !locked,
            "Open" | "OpenInNewTab" | "OpenInOtherPanel" | "OpenInBothPanels" => can_open,
            "OpenNatively" | "OpenCommandPrompt" | "RevealInDesktop" => {
                selected.is_some() || parent_selected
            }
            "OpenAs" => selected.is_some_and(|file| !file.is_directory()),
            "CopyFilesToClipboard"
            | "CopyFileNames"
            | "CopyFileBaseNames"
            | "CopyFilePaths"
            | "Copy"
            | "Move"
            | "LocalCopy"
            | "Rename"
            | "Delete"
            | "PermanentDelete"
            | "ShowFileProperties"
            | "ChangePermissions"
            | "ChangeDate"
            | "Pack" => selected_or_marked,
            "PasteClipboardFiles" => self.paste_enabled(),
            "Unpack" => {
                let files = table.selected_files();
                !files.is_empty()
                    && files.iter().all(|file| {
                        file.is_directory() || self.vfs.is_archive_filename(file.name())
                    })
            }
            "MarkAll" | "UnmarkAll" | "InvertSelection" => markable,
            "MarkSelectedFile" => has_rows,
            "MarkExtension" => selected.is_some() && !parent_selected,
            "MarkGroup" => selected.is_some(),
            "CloseTab" => tabs.can_close(tabs.active_index()),
            "CloseOtherTabs" | "CloseDuplicateTabs" | "NextTab" | "PreviousTab" => tabs.len() > 1,
            "SetSameFolder" => self.tabs[0].active().location() != self.tabs[1].active().location(),
            other => {
                sort_column_for_action(other).is_none_or(|column| table.is_column_visible(column))
            }
        }
    }

    /// Выполнить действие по идентификатору (порт `ActionManager.performAction`).
    /// Возвращает `false`, если действие неизвестно или ещё не реализовано в
    /// GUI (диалоги — этапы 11.12–11.25).
    pub fn perform_action(&mut self, parameters: &ActionParameters) -> bool {
        let id = parameters.action_id().id().to_owned();
        if let Some(alias) = id.strip_prefix("OpenWith_") {
            return self.perform_command(alias);
        }
        if let Some(name) = id.strip_prefix("ChangeTheme:") {
            let theme = self.theme_manager.theme_by_name(name, &self.translator);
            let Some(theme) = theme else {
                return false;
            };
            return match self.theme_manager.set_current_theme(theme) {
                Ok(()) => {
                    self.applied_theme_key = None;
                    true
                }
                Err(error) => {
                    tracing::warn!(target: "mc_gui::theme", %error, "cannot set theme");
                    false
                }
            };
        }
        let index = self.active_panel.index();
        let other = self.active_panel.other().index();
        match id.as_str() {
            "NewTab" => {
                let home = self.vfs.home_url();
                self.tabs[index].add_and_select(home);
                true
            }
            "CloseTab" => self.tabs[index].close_active(),
            "CloseOtherTabs" => {
                self.tabs[index].close_others();
                true
            }
            "CloseDuplicateTabs" => {
                self.tabs[index].close_duplicates();
                true
            }
            "DuplicateTab" => {
                self.tabs[index].duplicate_active();
                true
            }
            "NextTab" => {
                self.tabs[index].select_next();
                true
            }
            "PreviousTab" => {
                self.tabs[index].select_previous();
                true
            }
            "ToggleLockTab" => {
                let locked = self.tabs[index].active().is_locked();
                self.tabs[index].set_active_locked(!locked);
                true
            }
            "ShowParentFoldersQL" => self.open_quick_list(QuickListKind::ParentFolders),
            "ShowRecentLocationsQL" => self.open_quick_list(QuickListKind::RecentLocations),
            "ShowRecentExecutedFilesQL" => self.open_quick_list(QuickListKind::RecentExecutedFiles),
            "ShowBookmarksQL" => self.open_quick_list(QuickListKind::Bookmarks),
            "ShowRootFoldersQL" => self.open_quick_list(QuickListKind::Roots),
            "ShowTabsQL" => self.open_quick_list(QuickListKind::Tabs),
            "ChangeLocation" => {
                self.bars[index].request_focus();
                true
            }
            "GoBack" => self.step_history(index, false),
            "GoForward" => self.step_history(index, true),
            "GoToParent" => self.go_to_relative(index, mc_vfs::FileUrl::parent),
            "GoToRoot" => {
                let root = self.vfs.root_url();
                self.change_panel_location(index, root)
            }
            "GoToHome" => {
                let home = self.vfs.home_url();
                self.change_panel_location(index, home)
            }
            "GoToParentInOtherPanel" => self.go_to_relative(other, mc_vfs::FileUrl::parent),
            "GoToParentInBothPanels" => {
                let first = self.go_to_relative(0, mc_vfs::FileUrl::parent);
                let second = self.go_to_relative(1, mc_vfs::FileUrl::parent);
                first || second
            }
            "Refresh" => {
                self.quick_search[index].stop();
                self.quick_search_found[index] = None;
                self.tables[index].reload(&self.vfs, &self.translator);
                true
            }
            "SetSameFolder" => {
                let location = self.tabs[index].active().location().clone();
                if location == *self.tabs[other].active().location() {
                    return false;
                }
                self.tabs[other].set_active_location(location);
                true
            }
            "SwapFolders" => {
                let left = self.tabs[0].active().location().clone();
                let right = self.tabs[1].active().location().clone();
                self.tabs[0].set_active_location(right);
                self.tabs[1].set_active_location(left);
                true
            }
            "SwitchActiveTable" => {
                self.active_panel = self.active_panel.other();
                true
            }
            "CloneTabToOtherPanel" => {
                let location = self.tabs[index].active().location().clone();
                self.tabs[other].add_and_select(location);
                true
            }
            "MoveTabToOtherPanel" => {
                let location = self.tabs[index].active().location().clone();
                if self.tabs[index].can_close(self.tabs[index].active_index()) {
                    let _ = self.tabs[index].close_active();
                }
                self.tabs[other].add_and_select(location);
                true
            }
            "Open" => self.open_selected_in(index, false),
            "OpenInNewTab" => self.open_selected_in(index, true),
            "OpenInOtherPanel" => self.open_selected_in(other, false),
            "OpenInBothPanels" => {
                let first = self.open_selected_in(0, false);
                let second = self.open_selected_in(1, false);
                first || second
            }
            "MarkAll" => self.update_marks(index, MarkOp::All(true)),
            "UnmarkAll" => self.update_marks(index, MarkOp::All(false)),
            "InvertSelection" => self.update_marks(index, MarkOp::Invert),
            "MarkSelectedFile" => self.mark_selected_file(index),
            "MarkExtension" => self.mark_extension(index, parameters),
            "SelectNextRow" => self.select_relative(index, true, 1),
            "SelectPreviousRow" => self.select_relative(index, false, 1),
            "SelectNextBlock" => self.select_relative(index, true, BLOCK_ROWS),
            "SelectPreviousBlock" => self.select_relative(index, false, BLOCK_ROWS),
            "SelectNextPage" => {
                let rows = self.page_rows(index);
                self.select_relative(index, true, rows)
            }
            "SelectPreviousPage" => {
                let rows = self.page_rows(index);
                self.select_relative(index, false, rows)
            }
            "SelectFirstRow" => self.select_row_scrolled(index, 0),
            "SelectLastRow" => {
                let last = self.tables[index].row_count().saturating_sub(1);
                self.select_row_scrolled(index, last)
            }
            "MarkNextRow" => {
                if self.quick_search[index].is_active() {
                    self.mark_quick_search(index, true)
                } else {
                    self.mark_forward(index, 1)
                }
            }
            "MarkNextBlock" => self.mark_forward(index, BLOCK_ROWS),
            "MarkNextPage" => {
                let rows = self.page_rows(index);
                self.mark_forward(index, rows)
            }
            "MarkPreviousRow" => {
                if self.quick_search[index].is_active() {
                    self.mark_quick_search(index, false)
                } else {
                    self.mark_backward(index, 1)
                }
            }
            "MarkPreviousBlock" => self.mark_backward(index, BLOCK_ROWS),
            "MarkPreviousPage" => {
                let rows = self.page_rows(index);
                self.mark_backward(index, rows)
            }
            "MarkToFirstRow" => {
                let steps = self.tables[index].selected_row().saturating_add(1);
                self.mark_backward(index, steps)
            }
            "MarkToLastRow" => {
                let steps = self.tables[index]
                    .row_count()
                    .saturating_sub(self.tables[index].selected_row());
                self.mark_forward(index, steps)
            }
            "ReverseSortOrder" => {
                self.tables[index].reverse_sort_order();
                true
            }
            "ToggleAutoSize" => {
                let enabled = self.tables[index].auto_size_columns();
                self.tables[index].set_auto_size_columns(!enabled);
                true
            }
            "ToggleShowFoldersFirst" => {
                let enabled = self.tables[index].sort_info().folders_first();
                self.tables[index].set_folders_first(!enabled);
                true
            }
            "ToggleShowParentFolder" => {
                let show = !self.tables[index].settings().show_parent_folder;
                self.tables[index].set_show_parent_folder(show);
                self.tables[index].reload(&self.vfs, &self.translator);
                true
            }
            "ToggleHiddenFiles" => {
                self.show_hidden_files = !self.show_hidden_files;
                for side in PanelSide::ALL {
                    let side_index = side.index();
                    self.tables[side_index].set_show_hidden_files(self.show_hidden_files);
                    self.tables[side_index].reload(&self.vfs, &self.translator);
                }
                true
            }
            "ToggleToolBar" => {
                self.show_toolbar = !self.show_toolbar;
                true
            }
            "ToggleCommandBar" => {
                self.show_command_bar = !self.show_command_bar;
                true
            }
            "ToggleStatusBar" => {
                self.show_status_bar = !self.show_status_bar;
                true
            }
            "Copy" => self.open_transfer_dialog(TransferKind::Copy),
            "Move" => self.open_transfer_dialog(TransferKind::Move),
            "LocalCopy" => self.open_transfer_dialog(TransferKind::LocalCopy),
            "Delete" => self.open_delete_dialog(false),
            "PermanentDelete" => self.open_delete_dialog(true),
            "Rename" => self.tables[index].begin_filename_edit(),
            "ShowFileProperties" => self.open_properties_dialog(),
            "Pack" => self.open_pack_dialog(),
            "Unpack" => self.open_unpack_dialog(),
            "CopyFileNames" | "CopyFileBaseNames" | "CopyFilePaths" | "CopyFilesToClipboard" => {
                self.copy_files_text(index, id.as_str())
            }
            "PasteClipboardFiles" => self.paste_clipboard_files(index),
            "GoToDocumentation" | "GoToWebsite" | "GoToForums" | "Donate" => false,
            "CloseWindow" | "Quit" => {
                self.close_requested = true;
                true
            }
            other => self.perform_table_action(index, other),
        }
    }

    /// Выполнить сортировку/переключение колонки по идентификатору.
    fn perform_table_action(&mut self, index: usize, id: &str) -> bool {
        if let Some(column) = sort_column_for_action(id) {
            self.tables[index].sort_by_column(column);
            return true;
        }
        if let Some(column) = toggle_column_for_action(id) {
            let visible = self.tables[index].is_column_visible(column);
            self.tables[index].set_column_enabled(column, !visible);
            return true;
        }
        false
    }

    /// Шаг по истории панели (`GoBack`/`GoForward`).
    fn step_history(&mut self, index: usize, forward: bool) -> bool {
        if self.tabs[index].active().is_locked() {
            return false;
        }
        let url = if forward {
            self.tabs[index].active_mut().history_mut().step_forward()
        } else {
            self.tabs[index].active_mut().history_mut().step_back()
        };
        let Some(url) = url else {
            return false;
        };
        self.finish_navigation(index, url);
        true
    }

    /// Перейти к родителю/корню, если вкладка не заблокирована.
    fn go_to_relative(
        &mut self,
        index: usize,
        parent: impl FnOnce(&mc_vfs::FileUrl) -> Option<mc_vfs::FileUrl>,
    ) -> bool {
        if self.tabs[index].active().is_locked() {
            return false;
        }
        let Some(url) = parent(self.tabs[index].active().location()) else {
            return false;
        };
        self.change_panel_location(index, url)
    }

    /// Сменить локацию активной вкладки панели.
    fn change_panel_location(&mut self, index: usize, url: mc_vfs::FileUrl) -> bool {
        if self.tabs[index].active().location() == &url {
            return false;
        }
        if self.tabs[index].active().is_locked() {
            return false;
        }
        self.finish_navigation(index, url);
        true
    }

    /// Завершить навигацию: сбросить быстрый поиск и задать локацию.
    fn finish_navigation(&mut self, index: usize, url: mc_vfs::FileUrl) {
        self.quick_search[index].stop();
        self.quick_search_found[index] = None;
        self.global_history.location_changed(&LocationEvent::new(url.clone()));
        self.tabs[index].set_active_location(url);
    }

    /// Открыть выбранный объект в панели `destination` (новый каталог или
    /// новая вкладка). Файлы без диалогов/ОС не открываются.
    fn open_selected_in(&mut self, destination: usize, new_tab: bool) -> bool {
        let source = self.active_panel.index();
        let table = &self.tables[source];
        let target = if table.has_parent_folder() && table.selected_row() == 0 {
            table.folder_url().and_then(mc_vfs::FileUrl::parent)
        } else {
            table.selected_file().filter(|file| file.is_browsable()).map(|file| file.url().clone())
        };
        let Some(url) = target else {
            return false;
        };
        if new_tab {
            let is_same = self.tabs[destination].active().location() == &url;
            if self.tabs[destination].len() == 1 && is_same {
                return false;
            }
            self.tabs[destination].add_and_select(url);
        } else if !self.change_panel_location(destination, url) {
            return false;
        }
        true
    }

    /// Отметки всех/снятие/инверсия (`MarkAll`/`UnmarkAll`/`InvertSelection`).
    fn update_marks(&mut self, index: usize, op: MarkOp) -> bool {
        let table = &mut self.tables[index];
        let first = table.first_markable_row();
        let rows = table.row_count();
        if first >= rows {
            return false;
        }
        for row in first..rows {
            match op {
                MarkOp::All(mark) => {
                    table.set_row_marked(row, mark);
                }
                MarkOp::Invert => {
                    let marked = table.row_marked(row);
                    table.set_row_marked(row, !marked);
                }
            }
        }
        true
    }

    /// Выбрать строку и запросить прокрутку к ней на следующем кадре.
    fn select_row_scrolled(&mut self, index: usize, row: usize) -> bool {
        let selected = self.tables[index].select_row(row);
        if selected {
            self.tables[index].request_scroll_to_selected();
        }
        selected
    }

    /// `MarkNextRow`/`MarkPreviousRow` при активном быстром поиске
    /// (`FileTableQuickSearch`): переключить отметку текущей строки (кроме
    /// `..`) и перейти к следующему/предыдущему совпадению, не завершая поиск.
    fn mark_quick_search(&mut self, index: usize, down: bool) -> bool {
        let table = &mut self.tables[index];
        let current = table.selected_row();
        if current >= table.row_count() {
            return false;
        }
        let parent = table.row(current).is_some_and(crate::file_table::FileRow::is_parent);
        if !parent {
            let marked = table.row_marked(current);
            table.set_row_marked(current, !marked);
        }
        let now = Instant::now();
        let action = self.quick_search[index].move_match(down, now);
        self.apply_quick_search(index, action);
        true
    }

    /// `MarkSelectedFile`: переключить отметку текущей строки (кроме `..`) и
    /// перейти к следующей строке.
    fn mark_selected_file(&mut self, index: usize) -> bool {
        let table = &mut self.tables[index];
        let current = table.selected_row();
        if current >= table.row_count() {
            return false;
        }
        let parent = table.row(current).is_some_and(crate::file_table::FileRow::is_parent);
        if !parent {
            let marked = table.row_marked(current);
            table.set_row_marked(current, !marked);
        }
        if current + 1 < table.row_count() {
            let next = current + 1;
            table.select_row(next);
            table.request_scroll_to_selected();
        }
        true
    }

    /// `MarkExtension`: отметить/снять все файлы с расширением выбранного
    /// (или из свойства `extension`).
    fn mark_extension(&mut self, index: usize, parameters: &ActionParameters) -> bool {
        let table = &mut self.tables[index];
        let clicked = table.selected_file().cloned();
        let extension = parameters.property("extension").map(str::to_owned).or_else(|| {
            clicked.as_ref().and_then(|file| {
                file.name().rsplit_once('.').map(|(_, extension)| extension.to_owned())
            })
        });
        let Some(extension) = extension.filter(|extension| !extension.is_empty()) else {
            return false;
        };
        let case_sensitive = parameters.property("case_sensitive") == Some("true");
        let mark = !table.row_marked(table.selected_row());
        let rows = table.row_count();
        let first = table.first_markable_row();
        for row in first..rows {
            let Some(entry) = table.row(row) else {
                continue;
            };
            let name = entry.name().to_owned();
            let Some((_, candidate)) = name.rsplit_once('.') else {
                continue;
            };
            let matches = if case_sensitive {
                candidate == extension
            } else {
                candidate.eq_ignore_ascii_case(&extension)
            };
            if matches {
                table.set_row_marked(row, mark);
            }
        }
        true
    }

    /// Число строк на страницу (`getPageRowIncrement`).
    fn page_rows(&self, index: usize) -> usize {
        let Some(range) = self.tables[index].last_visible_rows() else {
            return DEFAULT_PAGE_ROWS;
        };
        range.len().saturating_sub(1).max(1)
    }

    /// Переместить выделение на `amount` строк вперёд/назад.
    fn select_relative(&mut self, index: usize, forward: bool, amount: usize) -> bool {
        let table = &mut self.tables[index];
        let count = table.row_count();
        if count == 0 {
            return false;
        }
        let current = table.selected_row();
        let target = if forward {
            current.saturating_add(amount).min(count - 1)
        } else {
            current.saturating_sub(amount)
        };
        let selected = table.select_row(target);
        if selected {
            table.request_scroll_to_selected();
        }
        selected
    }

    /// `MarkForwardAction`: отметить диапазон вперёд и сдвинуть выделение.
    fn mark_forward(&mut self, index: usize, increment: usize) -> bool {
        let table = &mut self.tables[index];
        let count = table.row_count();
        if count == 0 || increment == 0 {
            return false;
        }
        let current = table.selected_row();
        let last = count - 1;
        let end = (current.saturating_add(increment - 1)).min(last);
        let mark = !table.row_marked(current);
        table.set_range_marked(current, end, mark);
        table.select_row((end + 1).min(last));
        table.request_scroll_to_selected();
        true
    }

    /// `MarkBackwardAction`: отметить диапазон назад и сдвинуть выделение.
    fn mark_backward(&mut self, index: usize, decrement: usize) -> bool {
        let table = &mut self.tables[index];
        let count = table.row_count();
        if count == 0 || decrement == 0 {
            return false;
        }
        let current = table.selected_row();
        let end = current.saturating_sub(decrement.saturating_sub(1));
        let mark = !table.row_marked(current);
        table.set_range_marked(current, end, mark);
        table.select_row(end.saturating_sub(1));
        table.request_scroll_to_selected();
        true
    }

    /// Скопировать имена/пути выбранных файлов в буфер (`ClipboardSupport` /
    /// `TransferableFileSet`): для `CopyFilesToClipboard` дополнительно
    /// запоминается файловый набор, доступный действию `PasteClipboardFiles`
    /// (`ClipboardNotifier`).
    fn copy_files_text(&mut self, index: usize, id: &str) -> bool {
        let files = self.tables[index].selected_files();
        if files.is_empty() {
            return false;
        }
        let mut set = mc_vfs::FileSet::new(self.tables[index].folder().cloned());
        set.add_all(&files);
        if id == "CopyFilesToClipboard" {
            self.file_clipboard = Some(set.clone());
            let mut transfer = TransferableFileSet::new(set);
            // В egui системный буфер обмена только текстовый: кладём пути,
            // чтобы их можно было вставить в другое приложение.
            transfer.set_string_flavor_supported(true);
            self.clipboard_text = transfer.string_data();
            return self.clipboard_text.is_some();
        }
        let mut transfer = TransferableFileSet::new(set);
        transfer.set_file_set_flavor_supported(false);
        transfer.set_java_file_list_flavor_supported(false);
        transfer.set_text_uri_flavor_supported(false);
        transfer.set_string_flavor_supported(true);
        if matches!(id, "CopyFileNames" | "CopyFileBaseNames") {
            transfer.set_string_transfers_filename(true);
        }
        if id == "CopyFileBaseNames" {
            transfer.set_string_transfers_file_base_name(true);
        }
        self.clipboard_text = transfer.string_data();
        self.clipboard_text.is_some()
    }

    /// Доступен ли `PasteClipboardFiles` (`ClipboardNotifier`): во внутреннем
    /// файловом буфере есть файлы.
    fn paste_enabled(&self) -> bool {
        self.file_clipboard.as_ref().is_some_and(|files| !files.is_empty())
    }

    /// Вставить файлы из внутреннего файлового буфера в каталог панели
    /// (`PasteClipboardFilesAction`: `CopyJob` с `TransferMode.COPY`).
    fn paste_clipboard_files(&mut self, index: usize) -> bool {
        let Some(files) = self.file_clipboard.clone().filter(|files| !files.is_empty()) else {
            return false;
        };
        let Some(dest) = self.tables[index].folder().cloned() else {
            return false;
        };
        let options = JobOptions::new(Arc::new(self.translator.clone()));
        let job =
            CopyJob::new(files, dest, None, CopyMode::Copy, FileCollisionAction::Ask, options)
                .into_job();
        job.start();
        let mut refresh = [false; 2];
        refresh[index] = true;
        self.pending_transfers.push(PendingTransfer { job, refresh, continue_rename: None });
        true
    }

    /// Текущий каталог панели для проверки/приёма drop.
    fn panel_folder(&self, index: usize) -> Option<mc_vfs::FileHandle> {
        self.tables[index].folder().cloned().or_else(|| {
            let url = self.tabs[index].active().location();
            self.vfs.file(url).ok()
        })
    }

    /// Обработать drag-and-drop: внутренние перетаскивания (`egui::DragAndDrop`)
    /// и внешние сброшенные файлы (`RawInput::dropped_files`), подсветить
    /// цель (`FileDropTransferHandler` + адресная строка в режиме
    /// `changeFolderOnlyMode`).
    fn handle_dnd(&mut self, ui: &Ui, layout: &SplitLayout, palette: Palette) {
        let pointer = ui.input(|input| input.pointer.latest_pos());
        let modifiers = ui.input(|input| input.modifiers);
        let dropped_paths: Vec<std::path::PathBuf> = ui.input(|input| {
            input.raw.dropped_files.iter().map(|file| file.path().to_path_buf()).collect()
        });
        let hovered_external = ui.input(|input| !input.raw.hovered_files.is_empty());
        let released = ui.input(|input| input.pointer.any_released());
        let show_headers = [tab_header_visible(&self.tabs[0]), tab_header_visible(&self.tabs[1])];
        let target = pointer.and_then(|pos| {
            PanelSide::ALL.into_iter().find_map(|side| {
                let index = side.index();
                let rect = panel_rect(layout, side);
                if !rect.contains(pos) {
                    return None;
                }
                let (_, location, content) = panel_parts_for(rect, show_headers[index]);
                let change_folder = location.contains(pos);
                let highlight = if change_folder {
                    location
                } else if content.contains(pos) {
                    content
                } else {
                    rect
                };
                Some((index, change_folder, highlight))
            })
        });

        let internal = egui::DragAndDrop::payload::<DragPayload>(ui.ctx());
        if let Some(payload) = internal {
            let Some((target_panel, change_folder, highlight)) = target else {
                return;
            };
            let initiator = payload.context.drag_initiator().unwrap_or(0);
            let context = DndContext::internal(initiator, modifiers);
            let Some(target_folder) = self.panel_folder(target_panel) else {
                return;
            };
            if dnd::can_import_internal(&context, &payload.files, target_panel, &target_folder) {
                ui.painter().rect_stroke(
                    highlight,
                    0.0,
                    Stroke::new(2.0, palette.accent),
                    StrokeKind::Inside,
                );
                if released
                    && let Some(payload) = egui::DragAndDrop::take_payload::<DragPayload>(ui.ctx())
                {
                    let action = dnd::effective_drop_action(
                        &context,
                        mc_prefs::defaults::SET_DROP_ACTION_TO_COPY,
                        modifiers,
                        cfg!(target_os = "macos"),
                    );
                    let mode =
                        if change_folder { DropMode::ChangeFolderOnly } else { DropMode::Normal };
                    let _ = self.apply_drop(
                        payload.files.clone(),
                        target_panel,
                        mode,
                        action,
                        Some(initiator),
                    );
                }
            }
            return;
        }

        if !dropped_paths.is_empty() {
            let files = dnd::parse_paths(&dropped_paths, &self.vfs);
            if !files.is_empty() {
                let (target_panel, change_folder) = match target {
                    Some((index, change, _)) => (index, change),
                    None => (self.active_panel.index(), false),
                };
                let context = DndContext::new();
                let action = dnd::effective_drop_action(
                    &context,
                    mc_prefs::defaults::SET_DROP_ACTION_TO_COPY,
                    modifiers,
                    cfg!(target_os = "macos"),
                );
                let mode =
                    if change_folder { DropMode::ChangeFolderOnly } else { DropMode::Normal };
                let _ = self.apply_drop(files, target_panel, mode, action, None);
            }
        } else if hovered_external && let Some((_, _, highlight)) = target {
            ui.painter().rect_stroke(
                highlight,
                0.0,
                Stroke::new(2.0, palette.accent),
                StrokeKind::Inside,
            );
        }
    }

    /// Применить принятый drop: переход к файлу/каталогу или запуск
    /// `CopyJob`/`MoveJob` в каталог панели.
    fn apply_drop(
        &mut self,
        files: mc_vfs::FileSet,
        target: usize,
        mode: DropMode,
        action: u8,
        source: Option<usize>,
    ) -> bool {
        let Some(first) = files.first().cloned() else {
            return false;
        };
        if mode == DropMode::ChangeFolderOnly || action == dnd::ACTION_LINK {
            if first.is_directory() {
                self.finish_navigation(target, first.url().clone());
                return true;
            }
            let Some(parent) = first.parent() else {
                return false;
            };
            self.finish_navigation(target, parent.url().clone());
            self.pending_select[target] = Some(first);
            return true;
        }
        let Some(dest) = self.tables[target].folder().cloned() else {
            return false;
        };
        let options = JobOptions::new(Arc::new(self.translator.clone()));
        let job = if action == dnd::ACTION_MOVE {
            MoveJob::new(files, dest, None, false, FileCollisionAction::Ask, options).into_job()
        } else {
            CopyJob::new(files, dest, None, CopyMode::Copy, FileCollisionAction::Ask, options)
                .into_job()
        };
        job.start();
        let mut refresh = [false; 2];
        refresh[target] = true;
        if let Some(source) = source
            && source < refresh.len()
        {
            refresh[source] = true;
        }
        self.pending_transfers.push(PendingTransfer { job, refresh, continue_rename: None });
        true
    }

    /// Освежить панели после завершения фоновых заданий drop/paste.
    fn poll_pending_transfers(&mut self) {
        let mut index = 0;
        while index < self.pending_transfers.len() {
            if self.pending_transfers[index].job.state().is_terminal() {
                let pending = self.pending_transfers.remove(index);
                for (panel, refresh) in pending.refresh.into_iter().enumerate() {
                    if refresh {
                        self.quick_search[panel].stop();
                        self.quick_search_found[panel] = None;
                        self.tables[panel].reload(&self.vfs, &self.translator);
                    }
                }
                if let Some(continuation) = pending.continue_rename {
                    if let Some(next) = continuation.next_file {
                        let _ = self.tables[continuation.panel].select_file(&next);
                    }
                    self.tables[continuation.panel].begin_filename_edit();
                }
            } else {
                index += 1;
            }
        }
    }

    /// Освежить панели после завершения фоновых упаковки/распаковки архивов.
    fn poll_pending_archives(&mut self) {
        let mut index = 0;
        while index < self.pending_archives.len() {
            if self.pending_archives[index].done.load(Ordering::Acquire) {
                self.pending_archives.remove(index);
                for side in PanelSide::ALL {
                    let side_index = side.index();
                    self.quick_search[side_index].stop();
                    self.quick_search_found[side_index] = None;
                    self.tables[side_index].reload(&self.vfs, &self.translator);
                }
            } else {
                index += 1;
            }
        }
    }

    /// Забрать запрос диалога от фонового задания, если диалог не открыт.
    fn poll_dialog_requests(&mut self) {
        if self.dialog.is_some() {
            return;
        }
        let Some(pending) = self.dialog_requests.take() else {
            return;
        };
        let (request, responder) = pending.into_parts();
        self.dialog = Some(match request {
            DialogRequest::Collision(dialog) => {
                ActiveDialog::Collision { dialog, apply_to_all: false, responder }
            }
            DialogRequest::Rename(file) => {
                ActiveDialog::Rename { dialog: RenameDialog::new(file), responder }
            }
        });
    }

    /// Показать открытый модальный диалог и выполнить выбранное действие.
    fn show_dialog(&mut self, ui: &mut Ui, palette: Palette) {
        let Some(active) = self.dialog.take() else {
            return;
        };
        match active {
            ActiveDialog::Transfer(mut dialog) => {
                match dialog.show(ui, palette, &self.theme_cache, &self.translator) {
                    DialogState::Open => {
                        self.dialog = Some(ActiveDialog::Transfer(dialog));
                    }
                    DialogState::Cancelled => {}
                    DialogState::Accepted if dialog.kind() == TransferKind::Unpack => {
                        self.accept_unpack(dialog);
                    }
                    DialogState::Accepted => self.accept_transfer(dialog, ui.ctx()),
                }
            }
            ActiveDialog::Delete(mut dialog) => {
                match dialog.show(ui, palette, &self.theme_cache, &self.translator) {
                    DialogState::Open => {
                        self.dialog = Some(ActiveDialog::Delete(dialog));
                    }
                    DialogState::Cancelled => {}
                    DialogState::Accepted => self.accept_delete(&dialog, ui.ctx()),
                }
            }
            ActiveDialog::Rename { mut dialog, responder } => {
                match dialog.show(ui, palette, &self.theme_cache, &self.translator) {
                    DialogState::Open => {
                        self.dialog = Some(ActiveDialog::Rename { dialog, responder });
                    }
                    DialogState::Cancelled => responder.answer(DialogReply::Name(None)),
                    DialogState::Accepted => {
                        Self::accept_rename(&dialog, responder);
                    }
                }
            }
            ActiveDialog::Properties(dialog) => {
                match dialog.show(ui, palette, &self.theme_cache, &self.translator) {
                    DialogState::Open => self.dialog = Some(ActiveDialog::Properties(dialog)),
                    DialogState::Accepted | DialogState::Cancelled => {}
                }
            }
            ActiveDialog::Pack(mut dialog) => {
                match dialog.show(ui, palette, &self.theme_cache, &self.translator) {
                    DialogState::Open => self.dialog = Some(ActiveDialog::Pack(dialog)),
                    DialogState::Cancelled => {}
                    DialogState::Accepted => self.accept_pack(dialog),
                }
            }
            ActiveDialog::Collision { dialog, mut apply_to_all, responder } => {
                let date_format =
                    CustomDateFormat::from_pattern(self.tables[0].settings().date_pattern.clone());
                let choice = dialogs::show_collision_dialog(
                    ui,
                    &dialog,
                    &mut apply_to_all,
                    palette,
                    &self.theme_cache,
                    &self.translator,
                    &date_format,
                );
                match choice {
                    None => {
                        self.dialog =
                            Some(ActiveDialog::Collision { dialog, apply_to_all, responder });
                    }
                    Some(choice) => responder.answer(DialogReply::Choice(choice)),
                }
            }
        }
    }

    /// Подпись действия из реестра без `...` (заголовок диалога).
    fn action_label(&self, id: &str) -> String {
        let action_id = ActionId::generic(id);
        self.actions.descriptor(&action_id).map_or_else(
            || self.translator.get(id),
            |descriptor| descriptor.label(&self.translator),
        )
    }

    /// Открыть диалог переноса для выбранных/отмеченных файлов активной панели.
    fn open_transfer_dialog(&mut self, kind: TransferKind) -> bool {
        let index = self.active_panel.index();
        let files = self.tables[index].selected_files();
        if files.is_empty() {
            return false;
        }
        let Some(inactive) = self.panel_folder(self.active_panel.other().index()) else {
            return false;
        };
        let mut set = mc_vfs::FileSet::new(self.tables[index].folder().cloned());
        set.add_all(&files);
        let title = self.action_label(kind.title_action_id());
        let dialog = TransferDialog::new(kind, set, &inactive, &self.vfs, title);
        self.dialog = Some(ActiveDialog::Transfer(Box::new(dialog)));
        true
    }

    /// Открыть диалог подтверждения удаления (`DeleteDialog`).
    fn open_delete_dialog(&mut self, permanent: bool) -> bool {
        let index = self.active_panel.index();
        let files = self.tables[index].selected_files();
        if files.is_empty() {
            return false;
        }
        let mut set = mc_vfs::FileSet::new(self.tables[index].folder().cloned());
        set.add_all(&files);
        // Корзина ОС подключается в 11.27 (`TrashProvider`), до этого удаление
        // всегда безвозвратное (как `DeleteDialog` без корзины в Java).
        let dialog = DeleteDialog::new(
            set,
            permanent,
            false,
            self.action_label("Delete"),
            self.action_label("PermanentDelete"),
        );
        self.dialog = Some(ActiveDialog::Delete(Box::new(dialog)));
        true
    }

    /// Открыть диалог свойств выбранных/отмеченных файлов (`PropertiesDialog`).
    fn open_properties_dialog(&mut self) -> bool {
        let index = self.active_panel.index();
        let files = self.tables[index].selected_files();
        if files.is_empty() {
            return false;
        }
        let mut set = mc_vfs::FileSet::new(self.tables[index].folder().cloned());
        set.add_all(&files);
        let title = if set.len() > 1 {
            self.action_label("ShowFileProperties")
        } else {
            self.translator
                .get_with_params("properties_dialog.file_properties", &[set.files()[0].name()])
        };
        let date_format =
            CustomDateFormat::from_pattern(self.tables[index].settings().date_pattern.clone());
        let dialog = PropertiesDialog::new(set, self.show_hidden_files, title, &date_format);
        self.dialog = Some(ActiveDialog::Properties(Box::new(dialog)));
        true
    }

    /// Открыть диалог упаковки выбранных/отмеченных файлов (`PackDialog`).
    fn open_pack_dialog(&mut self) -> bool {
        let index = self.active_panel.index();
        let files = self.tables[index].selected_files();
        if files.is_empty() {
            return false;
        }
        let Some(inactive) = self.panel_folder(self.active_panel.other().index()) else {
            return false;
        };
        let mut set = mc_vfs::FileSet::new(self.tables[index].folder().cloned());
        set.add_all(&files);
        let dialog =
            PackDialog::new(set, &inactive, self.last_pack_format, self.action_label("Pack"));
        self.dialog = Some(ActiveDialog::Pack(Box::new(dialog)));
        true
    }

    /// Открыть диалог распаковки выбранных/отмеченных файлов (`UnpackDialog`).
    fn open_unpack_dialog(&mut self) -> bool {
        let index = self.active_panel.index();
        let files = self.tables[index].selected_files();
        if files.is_empty() {
            return false;
        }
        let Some(inactive) = self.panel_folder(self.active_panel.other().index()) else {
            return false;
        };
        let mut set = mc_vfs::FileSet::new(self.tables[index].folder().cloned());
        set.add_all(&files);
        let title = self.action_label("Unpack");
        let dialog = TransferDialog::new(TransferKind::Unpack, set, &inactive, &self.vfs, title);
        self.dialog = Some(ActiveDialog::Transfer(Box::new(dialog)));
        true
    }

    /// Разрешить путь назначения диалога: `Ok` — путь файла/каталога, `Err` —
    /// сообщение `invalid_path`.
    fn resolve_dialog_destination(
        &self,
        path: &str,
        accept_file: bool,
        accept_folder: bool,
    ) -> Result<mc_vfs::ResolvedDestination, String> {
        let index = self.active_panel.index();
        let other = self.active_panel.other().index();
        let active_folder = self.panel_folder(index);
        let inactive_folder = self.panel_folder(other);
        let resolved = mc_vfs::resolve_destination_with_parent(
            self.vfs.registry().as_ref(),
            path,
            active_folder.as_ref(),
            inactive_folder.as_ref(),
        );
        let valid =
            resolved.as_ref().is_some_and(|destination| match destination.destination_type() {
                mc_vfs::DestinationType::NewFile | mc_vfs::DestinationType::ExistingFile => {
                    accept_file
                }
                mc_vfs::DestinationType::ExistingFolder => accept_folder,
            });
        if valid && let Some(resolved) = resolved {
            return Ok(resolved);
        }
        Err(self.translator.get_with_params("invalid_path", &[path]))
    }

    /// Запустить фоновую упаковку/распаковку: поток завершается вместе с
    /// заданием, результат замечается по флагу в [`Self::poll_pending_archives`]
    /// (прогресс и отмена — 11.22).
    fn spawn_archive_job(&mut self, job: impl FnOnce() + Send + 'static) {
        let done = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&done);
        std::thread::spawn(move || {
            job();
            flag.store(true, Ordering::Release);
        });
        self.pending_archives.push(PendingArchiveJob { done });
    }

    /// Подтверждение диалога упаковки: проверить пароли (`validateInput`),
    /// разрешить путь (только новый/существующий файл) и запустить
    /// `pack_files` (`ArchiveJob`).
    fn accept_pack(&mut self, mut dialog: Box<PackDialog>) {
        if let Err(message) = dialog.validate(&self.translator) {
            dialog.set_error(message);
            self.dialog = Some(ActiveDialog::Pack(dialog));
            return;
        }
        let path = dialog.text().to_owned();
        let Ok(resolved) = self.resolve_dialog_destination(&path, true, false) else {
            dialog.set_error(self.translator.get_with_params("invalid_path", &[&path]));
            self.dialog = Some(ActiveDialog::Pack(dialog));
            return;
        };
        self.last_pack_format = dialog.format();
        let dest = resolved.destination_file().clone();
        let files = dialog.files().clone();
        let format = dialog.format();
        let comment = dialog.validated_comment().map(str::to_owned);
        let password = dialog.validated_password().map(str::to_owned);
        self.spawn_archive_job(move || {
            if let Err(error) = mc_archive::pack_files(
                &files,
                &dest,
                format,
                comment.as_deref(),
                password.as_deref(),
            ) {
                tracing::warn!(target: "mc_gui::archive", %error, "pack failed");
            }
        });
    }

    /// Подтверждение диалога распаковки: существующий файл недопустим
    /// (`UnpackDialog.createTransferFileJob` → `invalid_path`), иначе запуск
    /// распаковки архивов набора (`UnpackJob`).
    fn accept_unpack(&mut self, mut dialog: Box<TransferDialog>) {
        let path = dialog.text().to_owned();
        let Ok(resolved) = self.resolve_dialog_destination(&path, false, true) else {
            dialog.set_error(self.translator.get_with_params("invalid_path", &[&path]));
            self.dialog = Some(ActiveDialog::Transfer(dialog));
            return;
        };
        let dest = if resolved.destination_type() == mc_vfs::DestinationType::NewFile {
            resolved.destination_file().clone()
        } else {
            resolved.destination_folder().clone()
        };
        let skip_existing = dialog.file_exists_action() == FileCollisionAction::Skip;
        let files = dialog.files().clone();
        let archives = self.vfs.archives();
        self.spawn_archive_job(move || {
            for file in files.files() {
                if let Err(error) = unpack_one(file, &dest, &archives, skip_existing) {
                    tracing::warn!(target: "mc_gui::archive", %error, "unpack failed");
                }
            }
        });
    }

    /// Параметры задания с обработчиком диалогов коллизий UI.
    fn job_options(&self, skip_errors: bool, ctx: &egui::Context) -> JobOptions {
        let handler =
            Arc::new(GuiDialogHandler::new(Arc::clone(&self.dialog_requests), ctx.clone()));
        let mut options =
            JobOptions::new(Arc::new(self.translator.clone())).with_collision_handler(handler);
        options.auto_skip_errors = skip_errors;
        options
    }

    /// Запустить задание и обновить панели после его завершения.
    fn start_job(
        &mut self,
        job: FileJob,
        verify_integrity: bool,
        run_in_background: bool,
        continue_rename: Option<RenameContinuation>,
    ) {
        job.set_integrity_check_enabled(verify_integrity);
        job.set_run_in_background(run_in_background);
        job.start();
        self.pending_transfers.push(PendingTransfer {
            job,
            refresh: [true, true],
            continue_rename,
        });
    }

    /// Подтверждение диалога переноса: разрешить путь и запустить
    /// `CopyJob`/`MoveJob`; при неверном пути показать `invalid_path`.
    fn accept_transfer(&mut self, mut dialog: Box<TransferDialog>, ctx: &egui::Context) {
        let index = self.active_panel.index();
        let other = self.active_panel.other().index();
        let active_folder = self.panel_folder(index);
        let inactive_folder = self.panel_folder(other);
        let resolved = dialogs::resolve_destination_path(
            &self.vfs,
            dialog.text(),
            active_folder.as_ref(),
            inactive_folder.as_ref(),
            dialog.files().files().len(),
            &self.translator,
        );
        let dest = match resolved {
            Ok(dest) => dest,
            Err(message) => {
                dialog.set_error(message);
                self.dialog = Some(ActiveDialog::Transfer(dialog));
                return;
            }
        };
        let new_name = if dest.destination_type() == mc_vfs::DestinationType::ExistingFolder {
            None
        } else {
            Some(dest.destination_file().name().to_owned())
        };
        let options = self.job_options(dialog.skip_errors(), ctx);
        let job = if dialog.kind() == TransferKind::Move {
            MoveJob::new(
                dialog.files().clone(),
                dest.destination_folder().clone(),
                new_name.as_deref(),
                false,
                dialog.file_exists_action(),
                options,
            )
            .into_job()
        } else {
            CopyJob::new(
                dialog.files().clone(),
                dest.destination_folder().clone(),
                new_name.as_deref(),
                CopyMode::Copy,
                dialog.file_exists_action(),
                options,
            )
            .into_job()
        };
        self.start_job(job, dialog.verify_integrity(), dialog.run_in_background(), None);
    }

    /// Подтверждение удаления: запустить `DeleteJob`.
    fn accept_delete(&mut self, dialog: &DeleteDialog, ctx: &egui::Context) {
        let options = self.job_options(false, ctx);
        let job = DeleteJob::new(dialog.files().clone(), options).into_job();
        self.start_job(job, false, false, None);
    }

    /// Подтверждение диалога нового имени при коллизии: ответ задания
    /// (`FileCollisionRenameDialog.getUserInput`).
    fn accept_rename(dialog: &RenameDialog, responder: Responder) {
        responder.answer(DialogReply::Name(Some(dialog.text().to_owned())));
    }

    /// Завершение правки имени в ячейке таблицы (`FileTable.FilenameEditor.rename`):
    /// `MoveJob` в режиме переименования; при `Tab` (`consecutiveRename`) —
    /// продолжить правку следующей строки после задания, а если имя не
    /// изменилось — сразу.
    fn apply_filename_rename(
        &mut self,
        index: usize,
        rename: &FilenameRename,
        ctx: &egui::Context,
    ) {
        let file = rename.file().clone();
        let name = rename.new_name().to_owned();
        let next_file = rename.next_file().cloned();
        if name == file.name() {
            if let Some(next) = next_file
                && self.tables[index].select_file(&next)
            {
                self.tables[index].begin_filename_edit();
            }
            return;
        }
        let Some(parent) = file.parent() else {
            return;
        };
        let mut set = mc_vfs::FileSet::new(Some(parent.clone()));
        set.add_all(&[file]);
        let options = self.job_options(false, ctx);
        let job = MoveJob::new(set, parent, Some(&name), true, FileCollisionAction::Ask, options)
            .into_job();
        let continuation =
            next_file.map(|next| RenameContinuation { panel: index, next_file: Some(next) });
        self.start_job(job, false, false, continuation);
    }

    /// Выполнить команду пользователя (`OpenWith_<alias>`): `ProcessRunner`
    /// запускается отдельным потоком и завершается вместе с процессом (R2).
    fn perform_command(&self, alias: &str) -> bool {
        let Some(command) = self.actions.command(alias).cloned() else {
            return false;
        };
        let index = self.active_panel.index();
        let table = &self.tables[index];
        let files = table.selected_files();
        if command.has_selected_file_keyword() && files.is_empty() {
            return false;
        }
        let cwd = table.folder_url().map_or_else(String::new, crate::vfs::display_location);
        let argv = command.tokens_for_files(&files, &cwd);
        if argv.is_empty() {
            return false;
        }
        let base = table.folder().cloned();
        match ProcessRunner::execute_async(&argv, base.as_ref(), &ProcessOptions::default()) {
            Ok(process) => {
                std::thread::spawn(move || {
                    let _ = process.wait();
                });
                true
            }
            Err(error) => {
                tracing::debug!(target: "mc_gui::action", %error, "command failed");
                false
            }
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
        let status_font = self.theme_cache.font(theme_fonts::STATUS_BAR_FONT).font_id();
        let status_color = if self.quick_search_found() == Some(false) {
            self.theme_cache.foreground(true, false, cache_index::MARKED).to_color32()
        } else {
            palette.text
        };
        ui.painter().text(
            Pos2::new(rect.min.x + PADDING, rect.center().y),
            Align2::LEFT_CENTER,
            self.status_text(),
            status_font.clone(),
            if status_color == palette.text { palette.status_bar_text } else { status_color },
        );
        let button = theme_button_rect(rect);
        let font = status_font;
        let mut volume_left = button.min.x - PADDING;
        let volume = self.volume_text();
        if !volume.is_empty() {
            let volume_color = palette.status_bar_text.gamma_multiply(0.75);
            let galley = ui.painter().layout_no_wrap(volume, font.clone(), volume_color);
            let pos = Pos2::new(
                button.min.x - PADDING - galley.size().x,
                rect.center().y - galley.size().y / 2.0,
            );
            let volume_rect = Rect::from_min_size(pos, galley.size());
            if let Some(tooltip) = self.volume_tooltip() {
                ui.interact(volume_rect, Id::unique("mc-volume-space"), Sense::hover())
                    .on_hover_text(tooltip);
            }
            volume_left = pos.x;
            ui.painter().galley(pos, galley, volume_color);
        }
        let index = self.active_panel.index();
        if let Some(file) = self.tables[index].selected_file() {
            let left_rect = Rect::from_min_max(
                rect.min,
                Pos2::new((volume_left - PADDING).max(rect.min.x), rect.max.y),
            );
            ui.interact(left_rect, Id::unique("mc-status-selected"), Sense::hover())
                .on_hover_text(file.name());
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
            font,
            palette.status_bar_text,
        );
        if response.clicked() {
            self.cycle_theme();
            self.apply_theme(ui.ctx());
        }
    }
}

/// Не дать `egui` перевести клавиатурный фокус по клавише, обработанной как
/// действие таблицы (`Tab`/стрелки/Enter).
///
/// В Java-оригинале меню не входит в цикл обхода фокуса, а `Tab` — акселератор
/// `SwitchActiveTable` на `FileTable`: без этого `Tab` одновременно переключает
/// панель и уводит фокус на кнопку меню, после чего `Enter` открывает и папку,
/// и пункт меню.
fn suppress_focus_navigation(ui: &Ui) {
    ui.ctx().memory_mut(|memory| {
        if let Some(focused) = memory.focused() {
            memory.surrender_focus(focused);
        }
        memory.move_focus(egui::FocusDirection::None);
    });
}

/// Операция над отметками файлов.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarkOp {
    All(bool),
    Invert,
}

/// Колонка сортировки для `SortBy*Action`.
fn sort_column_for_action(id: &str) -> Option<Column> {
    match id {
        "SortByName" => Some(Column::Name),
        "SortBySize" => Some(Column::Size),
        "SortByDate" => Some(Column::Date),
        "SortByExtension" => Some(Column::Extension),
        "SortByPermissions" => Some(Column::Permissions),
        "SortByOwner" => Some(Column::Owner),
        "SortByGroup" => Some(Column::Group),
        _ => None,
    }
}

/// Колонка для `Toggle*ColumnAction`.
fn toggle_column_for_action(id: &str) -> Option<Column> {
    match id {
        "ToggleSizeColumn" => Some(Column::Size),
        "ToggleDateColumn" => Some(Column::Date),
        "ToggleExtensionColumn" => Some(Column::Extension),
        "TogglePermissionsColumn" => Some(Column::Permissions),
        "ToggleOwnerColumn" => Some(Column::Owner),
        "ToggleGroupColumn" => Some(Column::Group),
        _ => None,
    }
}

/// Встроенный английский переводчик; словари вкомпилированы `include_str!` и
/// проверяются тестами `mc-translator`.
#[allow(clippy::expect_used)]
fn bundled_translator() -> Translator {
    // invariant: встроенные словари валидны (см. тесты mc-translator).
    Translator::bundled(&Locale::english()).expect("bundled translator dictionary is valid")
}

/// Идентификатор действия по строке: `OpenWith_<alias>` — команда, остальные —
/// встроенные действия.
fn action_id_for_menu(id: &str) -> ActionId {
    if id.starts_with("OpenWith_") { ActionId::command(id) } else { ActionId::generic(id) }
}

/// Разделить область окна на строку меню и остальную часть.
fn split_menu_bar(area: Rect) -> (Rect, Rect) {
    let height = MENU_BAR_HEIGHT.min(area.height());
    let menu = Rect::from_min_max(area.min, Pos2::new(area.max.x, area.min.y + height));
    let rest = Rect::from_min_max(Pos2::new(area.min.x, menu.max.y), area.max);
    (menu, rest)
}

/// Разделить область окна на верхнюю часть и нижнюю полосу высоты `height`.
fn split_bottom_bar(area: Rect, height: f32) -> (Rect, Rect) {
    let height = height.min(area.height());
    let bottom = Rect::from_min_max(Pos2::new(area.min.x, area.max.y - height), area.max);
    let rest = Rect::from_min_max(area.min, Pos2::new(area.max.x, bottom.min.y));
    (rest, bottom)
}

/// Разделить область окна на панель инструментов и остальную часть.
fn split_toolbar(area: Rect) -> (Rect, Rect) {
    let height = TOOLBAR_HEIGHT.min(area.height());
    let toolbar = Rect::from_min_max(area.min, Pos2::new(area.max.x, area.min.y + height));
    let rest = Rect::from_min_max(Pos2::new(area.min.x, toolbar.max.y), area.max);
    (toolbar, rest)
}

/// Разделить область окна на область панелей и статус-бар.
fn split_status_bar(area: Rect) -> (Rect, Rect) {
    let status_height = STATUS_BAR_HEIGHT.min(area.height());
    let status = Rect::from_min_max(Pos2::new(area.min.x, area.max.y - status_height), area.max);
    let body = Rect::from_min_max(area.min, Pos2::new(area.max.x, status.min.y));
    (body, status)
}

/// Распаковать один файл набора (`UnpackJob.processFile`): каталог обходится
/// рекурсивно, архив распаковывается в `dest` с действием при существующем
/// файле (прогресс и отмена — 11.22).
fn unpack_one(
    file: &mc_vfs::FileHandle,
    dest: &mc_vfs::FileHandle,
    archives: &mc_archive::ArchiveRegistry,
    skip_existing: bool,
) -> Result<(), mc_archive::ArchiveError> {
    if file.is_directory() {
        for child in file.children().map_err(archive_io_error)? {
            unpack_one(&child, dest, archives, skip_existing)?;
        }
        return Ok(());
    }
    let archive = archives.open(file, &mc_archive::OpenOptions::new())?;
    let existing = if skip_existing {
        mc_archive::ExistingFileAction::Skip
    } else {
        mc_archive::ExistingFileAction::Overwrite
    };
    mc_archive::extract_archive_with(
        archive.as_ref(),
        std::path::Path::new(&dest.absolute_path()),
        &mc_archive::ArchiveLimits::default(),
        existing,
    )?;
    Ok(())
}

/// Ошибка файла задания в ошибке архива.
fn archive_io_error(error: mc_vfs::FileError) -> mc_archive::ArchiveError {
    mc_archive::ArchiveError::Io(std::io::Error::other(error))
}

/// Показывать ли полосу вкладок панели (`HideableTabbedPane.showSingleTabHeader`
/// и `FileTableTabs.showSingleTabHeader`): единственная заблокированная
/// вкладка оставляет заголовок, единственная незаблокированная — прячет
/// (умолчание `show_tab_header` = `false`).
fn tab_header_visible(tabs: &Tabs) -> bool {
    tabs.len() != 1 || tabs.tabs()[0].is_locked()
}

/// Разделить прямоугольник панели на полосу вкладок, адресную строку и
/// содержимое (полоса есть всегда).
#[cfg(test)]
fn panel_parts(rect: Rect) -> (Rect, Rect, Rect) {
    panel_parts_for(rect, true)
}

/// Разделить прямоугольник панели с учётом видимости полосы вкладок.
fn panel_parts_for(rect: Rect, show_tab_header: bool) -> (Rect, Rect, Rect) {
    let strip_height = if show_tab_header { TAB_STRIP_HEIGHT.min(rect.height()) } else { 0.0 };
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

/// Ширина вкладки в полосе (`FileTableTabHeader`): подпись + отступы +
/// иконка замка/кнопка закрытия, не меньше [`TAB_MIN_WIDTH`].
fn tab_width(ui: &Ui, tab: &crate::tabs::Tab, has_close: bool) -> f32 {
    let font = FontId::proportional(12.0);
    let text_width = ui.painter().layout_no_wrap(tab.header_title(), font, Color32::WHITE).size().x;
    let lock_width = if tab.is_locked() { TAB_ICON_SIZE + 2.0 } else { 0.0 };
    let close_width = if has_close { TAB_CLOSE_WIDTH } else { 0.0 };
    TAB_MIN_WIDTH.max(PADDING.mul_add(2.0, text_width) + close_width + lock_width)
}

/// Суммарная ширина всех вкладок (для расчёта прокрутки полосы).
fn tab_total_width(ui: &Ui, tabs: &Tabs) -> f32 {
    tabs.tabs()
        .iter()
        .enumerate()
        .map(|(index, tab)| tab_width(ui, tab, tabs.can_close(index)))
        .sum()
}

/// Нарисовать иконку из набора `images/common` по центру `rect`; вернуть
/// `false`, если текстура недоступна.
fn paint_common_icon(
    ui: &Ui,
    rect: Rect,
    name: &'static str,
    icons: &mut IconCache,
    tint: Color32,
) -> bool {
    let extent = rect.width().min(rect.height()).max(0.0);
    if extent <= 0.0 {
        return false;
    }
    let icon_rect = Rect::from_center_size(rect.center(), vec2(extent, extent));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pixels = (extent * ui.ctx().pixels_per_point()).round().max(1.0) as u32;
    let uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
    let Some(texture) = icons.texture(ui.ctx(), name, pixels) else {
        return false;
    };
    ui.painter().image(texture.id(), icon_rect, uv, tint);
    true
}

/// Разложить вкладки в полосе: заголовки с кнопками закрытия и кнопка «+».
///
/// `scroll` — горизонтальный сдвиг полосы (`JTabbedPane.SCROLL_TAB_LAYOUT`);
/// вкладки вне видимой области полосы не раскладываются.
fn tab_hits(ui: &Ui, strip: Rect, tabs: &Tabs, scroll: f32) -> (Vec<TabHit>, Rect) {
    let mut x = strip.min.x + 2.0 - scroll;
    let max_x = (strip.max.x - TAB_ADD_WIDTH - PADDING).max(strip.min.x);
    let mut hits = Vec::new();
    for (index, tab) in tabs.tabs().iter().enumerate() {
        let width = tab_width(ui, tab, tabs.can_close(index));
        let header = Rect::from_min_size(Pos2::new(x, strip.min.y), vec2(width, strip.height()));
        if header.max.x > strip.min.x && header.min.x < max_x {
            let lock = tab.is_locked().then(|| {
                Rect::from_center_size(
                    Pos2::new(header.min.x + PADDING + TAB_ICON_SIZE / 2.0, header.center().y),
                    vec2(TAB_ICON_SIZE, header.height()),
                )
            });
            let close = tabs.can_close(index).then(|| {
                Rect::from_center_size(
                    Pos2::new(
                        header.max.x - PADDING / 2.0 - TAB_CLOSE_WIDTH / 2.0,
                        header.center().y,
                    ),
                    vec2(TAB_CLOSE_WIDTH, header.height()),
                )
            });
            hits.push(TabHit { index, header, close, lock });
        }
        x += width;
    }
    let add_x = x.clamp(strip.min.x, (strip.max.x - TAB_ADD_WIDTH).max(strip.min.x));
    let add_rect =
        Rect::from_min_size(Pos2::new(add_x, strip.min.y), vec2(TAB_ADD_WIDTH, strip.height()));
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

    /// Область панелей: окно минус строка меню, панель инструментов,
    /// статус-бар и панель команд.
    fn test_body() -> Rect {
        let (rest, _) = split_bottom_bar(test_area(), COMMAND_BAR_HEIGHT);
        let (rest, _) = split_status_bar(rest);
        let (_, rest) = split_menu_bar(rest);
        split_toolbar(rest).1
    }

    /// Статус-бар в раскладке окна (над панелью команд).
    fn test_status_rect() -> Rect {
        let (rest, _) = split_bottom_bar(test_area(), COMMAND_BAR_HEIGHT);
        split_status_bar(rest).1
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
        let body = test_body();
        let layout = app.splitter.layout(body);
        let show_header = tab_header_visible(&app.tabs[side.index()]);
        let (strip, _, _) = panel_parts_for(panel_rect(&layout, side), show_header);
        let mut out = None;
        let input = RawInput { screen_rect: Some(area), ..Default::default() };
        ctx.run_ui(input, |ui| {
            out = Some(tab_hits(ui, strip, &app.tabs[side.index()], 0.0));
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
    fn panel_parts_for__hidden_tab_header__no_strip() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0));
        let (strip, location, content) = panel_parts_for(rect, false);
        assert_eq!(strip.height(), 0.0);
        assert_eq!(location.min.y, rect.min.y);
        assert!((location.height() - LOCATION_BAR_HEIGHT).abs() < 0.01);
        assert_eq!(content.min.y, location.max.y);
    }

    #[test]
    fn tab_header_visible__single_unlocked__hidden_locked_or_multiple__shown() {
        let mut app = test_app();
        assert_eq!(app.tabs[0].len(), 1);
        assert!(!tab_header_visible(&app.tabs[0]));
        app.tabs[0].set_active_locked(true);
        assert!(tab_header_visible(&app.tabs[0]));
        app.tabs[0].set_active_locked(false);
        app.tabs[0].add_and_select(file_url(&app, "/other"));
        assert!(tab_header_visible(&app.tabs[0]));
    }

    #[test]
    fn theme_button_rect__normal_status_bar__inside_right_edge() {
        let status = test_status_rect();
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
        let body = test_body();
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
        let status = test_status_rect();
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
        // Одна незаблокированная вкладка прячет полосу заголовков — чтобы
        // проверить кнопку «+», блокируем вкладку (как в Java).
        app.tabs[0].set_active_locked(true);
        frame(&ctx, &mut app, vec![]);
        let (_, add_rect) = tab_hits_probe(&ctx, &app, PanelSide::Left);
        click_at(&ctx, &mut app, add_rect.center());
        assert_eq!(app.tabs[0].len(), 2);
        assert_eq!(app.tabs[0].active_index(), 1);
        assert_eq!(tab_path(&app, 0), app.vfs.home_url().path());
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
        let body = test_body();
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
        let status = test_status_rect();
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
        let body = test_body();
        let layout = app.splitter.layout(body);
        let show_header = tab_header_visible(&app.tabs[0]);
        let (_, _, content) = panel_parts_for(panel_rect(&layout, PanelSide::Left), show_header);
        content
    }

    /// Шаг строки таблицы: высота строки (шрифт/иконка) + `item_spacing`.
    fn row_stride(ctx: &Context, app: &App) -> f32 {
        crate::table_view::table_row_height(
            ctx,
            app.tables[0].settings().icon_size(),
            &FontId::proportional(12.0),
        ) + 4.0
    }

    fn row_height(ctx: &Context, app: &App) -> f32 {
        crate::table_view::table_row_height(
            ctx,
            app.tables[0].settings().icon_size(),
            &FontId::proportional(12.0),
        )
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
        assert_eq!(app.tables[0].file_count(), 4);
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
        let body = test_body();
        let layout = app.splitter.layout(body);
        let show_header = tab_header_visible(&app.tabs[side.index()]);
        let (_, bar, _) = panel_parts_for(panel_rect(&layout, side), show_header);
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
    fn app_quick_search__shift_arrows__mark_and_move_between_matches() {
        let (_left, _right, mut app) = temp_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![Event::Text("txt".to_owned())]);
        let first = app.tables[0].selected_row();
        let first_name = app.tables[0].row(first).expect("row").name().to_owned();
        assert!(
            std::path::Path::new(&first_name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        );
        let shift = Modifiers { shift: true, ..Modifiers::NONE };
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: shift,
            }],
        );
        assert!(app.quick_search[0].is_active());
        assert!(app.tables[0].row_marked(first));
        let second = app.tables[0].selected_row();
        assert_ne!(second, first);
        let second_name = app.tables[0].row(second).expect("row").name().to_owned();
        assert!(
            std::path::Path::new(&second_name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        );
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: shift,
            }],
        );
        assert!(app.tables[0].row_marked(second));
        assert_eq!(app.tables[0].selected_row(), first);
        assert!(app.quick_search[0].is_active());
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
    fn act(id: &str) -> ActionParameters {
        ActionParameters::new(ActionId::generic(id))
    }

    fn loaded_app() -> (mc_testkit::TempDir, mc_testkit::TempDir, App) {
        let (left, right, mut app) = temp_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        (left, right, app)
    }

    #[test]
    fn app_actions__navigation_and_enabled_state() {
        let (_left, _right, mut app) = loaded_app();
        assert!(app.is_action_enabled(&act("GoToParent")));
        assert!(!app.is_action_enabled(&act("GoBack")));
        assert!(!app.is_action_enabled(&act("GoForward")));
        assert!(app.is_action_enabled(&act("GoToHome")));
        assert!(app.is_action_enabled(&act("Refresh")));
        assert!(app.is_action_enabled(&act("Find")));
        assert!(!app.is_action_enabled(&act("PasteClipboardFiles")));
        let start = app.tabs[0].active().location().clone();
        assert!(app.perform_action(&act("GoToParent")));
        assert!(app.is_action_enabled(&act("GoBack")));
        assert_ne!(app.tabs[0].active().location(), &start);
        assert!(app.perform_action(&act("GoBack")));
        assert_eq!(app.tabs[0].active().location(), &start);
        assert!(app.is_action_enabled(&act("GoForward")));
        assert!(app.perform_action(&act("GoForward")));
        assert_ne!(app.tabs[0].active().location(), &start);
        assert!(app.perform_action(&act("GoToRoot")));
        assert_eq!(app.tabs[0].active().location().path(), "/");
        assert!(!app.perform_action(&act("GoToRoot")));
        assert!(!app.is_action_enabled(&act("GoToParent")));
        assert!(app.perform_action(&act("GoToHome")));
        assert_eq!(app.tabs[0].active().location(), &app.vfs.home_url());
        // Заблокированная вкладка не меняет локацию.
        let locked_location = app.tabs[0].active().location().clone();
        app.tabs[0].set_active_locked(true);
        assert!(!app.is_action_enabled(&act("GoToHome")));
        assert!(!app.is_action_enabled(&act("GoToRoot")));
        assert!(!app.is_action_enabled(&act("GoToParent")));
        assert!(!app.perform_action(&act("GoToHome")));
        assert_eq!(app.tabs[0].active().location(), &locked_location);
        assert!(!app.perform_action(&act("GoToParent")));
        assert!(app.perform_action(&act("GoToParentInOtherPanel")));
        let _ = app.perform_action(&act("GoToParentInBothPanels"));
        app.tabs[0].set_active_locked(false);
        app.tabs[0].set_active_location(start);
        // Действия-заглушки не заявлены выполненными.
        assert!(!app.perform_action(&act("Find")));
        assert!(!app.perform_action(&act("GoToWebsite")));
        assert!(!app.perform_action(&act("ShowFileProperties")));
    }

    #[test]
    fn app_actions__tabs_swap_clone_and_switch() {
        let (_left, _right, mut app) = loaded_app();
        assert!(app.perform_action(&act("NewTab")));
        assert_eq!(app.tabs[0].len(), 2);
        assert_eq!(app.tabs[0].active().location(), &app.vfs.home_url());
        assert!(app.is_action_enabled(&act("CloseTab")));
        assert!(app.is_action_enabled(&act("CloseOtherTabs")));
        assert!(app.is_action_enabled(&act("NextTab")));
        assert!(app.is_action_enabled(&act("PreviousTab")));
        assert!(app.perform_action(&act("NextTab")));
        assert!(app.perform_action(&act("PreviousTab")));
        assert!(app.perform_action(&act("ToggleLockTab")));
        assert!(app.tabs[0].active().is_locked());
        assert!(!app.is_action_enabled(&act("CloseTab")));
        assert!(app.perform_action(&act("ToggleLockTab")));
        assert!(app.perform_action(&act("CloseTab")));
        assert_eq!(app.tabs[0].len(), 1);
        assert!(!app.perform_action(&act("CloseTab")));
        assert!(!app.is_action_enabled(&act("CloseOtherTabs")));
        assert!(app.perform_action(&act("DuplicateTab")));
        assert_eq!(app.tabs[0].len(), 2);
        assert!(app.perform_action(&act("CloseOtherTabs")));
        assert_eq!(app.tabs[0].len(), 1);
        app.tabs[0].duplicate_active();
        app.tabs[0].duplicate_active();
        assert!(app.perform_action(&act("CloseDuplicateTabs")));
        assert_eq!(app.tabs[0].len(), 1);
        // SetSameFolder: правая панель получает локацию левой.
        assert!(app.is_action_enabled(&act("SetSameFolder")));
        assert!(app.perform_action(&act("SetSameFolder")));
        assert_eq!(app.tabs[1].active().location(), app.tabs[0].active().location());
        assert!(!app.is_action_enabled(&act("SetSameFolder")));
        assert!(!app.perform_action(&act("SetSameFolder")));
        // SwapFolders меняет локации панелей.
        app.tabs[1].set_active_location(app.vfs.root_url());
        let left_before = app.tabs[0].active().location().clone();
        let right_before = app.tabs[1].active().location().clone();
        assert!(app.perform_action(&act("SwapFolders")));
        assert_eq!(app.tabs[0].active().location(), &right_before);
        assert_eq!(app.tabs[1].active().location(), &left_before);
        // SwitchActiveTable переключает активную панель.
        assert_eq!(app.active_panel, PanelSide::Left);
        assert!(app.perform_action(&act("SwitchActiveTable")));
        assert_eq!(app.active_panel, PanelSide::Right);
        // Действие с обращением к другой панели из правой панели.
        app.tabs[0].set_active_location(app.vfs.parse("/x").expect("url"));
        app.tabs[1].set_active_location(app.vfs.parse("/y").expect("url"));
        assert!(app.perform_action(&act("SetSameFolder")));
        app.active_panel = PanelSide::Left;
        // CloneTabToOtherPanel добавляет вкладку во вторую панель.
        let before = app.tabs[0].len();
        let other_before = app.tabs[1].len();
        assert!(app.perform_action(&act("CloneTabToOtherPanel")));
        assert_eq!(app.tabs[1].len(), other_before + 1);
        assert_eq!(app.tabs[0].len(), before);
        // MoveTabToOtherPanel переносит вкладку.
        assert!(app.perform_action(&act("MoveTabToOtherPanel")));
        assert_eq!(app.tabs[1].len(), other_before + 2);
        // Закрытие окна выставляет флаг и сбрасывается на кадре.
        assert!(app.perform_action(&act("CloseWindow")));
        assert!(app.close_requested);
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        assert!(!app.close_requested);
        assert!(app.perform_action(&act("Quit")));
    }

    #[test]
    fn app_actions__table_sort_columns_toggles_and_clipboard() {
        let (_left, _right, mut app) = loaded_app();
        assert!(app.is_action_enabled(&act("SortBySize")));
        assert!(app.perform_action(&act("SortBySize")));
        assert_eq!(app.tables[0].sort_info().criterion(), Column::Size);
        let ascending = app.tables[0].sort_info().ascending();
        assert!(app.perform_action(&act("ReverseSortOrder")));
        assert_ne!(app.tables[0].sort_info().ascending(), ascending);
        // Скрытие колонки-критерия возвращает сортировку по имени.
        assert!(app.perform_action(&act("ToggleSizeColumn")));
        assert!(!app.tables[0].is_column_visible(Column::Size));
        assert!(!app.is_action_enabled(&act("SortBySize")));
        assert_eq!(app.tables[0].sort_info().criterion(), Column::Name);
        assert!(app.perform_action(&act("ToggleSizeColumn")));
        assert!(app.tables[0].is_column_visible(Column::Size));
        for id in [
            "SortByName",
            "SortByDate",
            "SortByExtension",
            "SortByPermissions",
            "SortByOwner",
            "SortByGroup",
        ] {
            assert!(app.perform_action(&act(id)), "{id}");
        }
        // Видимые Owner/Group включаются и сортируют.
        assert!(app.perform_action(&act("ToggleOwnerColumn")));
        assert!(app.perform_action(&act("ToggleGroupColumn")));
        assert!(app.perform_action(&act("ToggleDateColumn")));
        assert!(app.perform_action(&act("ToggleDateColumn")));
        assert!(app.perform_action(&act("ToggleExtensionColumn")));
        assert!(app.perform_action(&act("ToggleExtensionColumn")));
        assert!(app.perform_action(&act("TogglePermissionsColumn")));
        assert!(app.perform_action(&act("TogglePermissionsColumn")));
        assert!(app.perform_action(&act("ToggleOwnerColumn")));
        assert!(app.perform_action(&act("ToggleGroupColumn")));
        let auto = app.tables[0].auto_size_columns();
        assert!(app.perform_action(&act("ToggleAutoSize")));
        assert_ne!(app.tables[0].auto_size_columns(), auto);
        assert!(app.perform_action(&act("ToggleAutoSize")));
        assert_eq!(app.actions.normal_commands().len(), 0);
        let folders_first = app.tables[0].sort_info().folders_first();
        assert!(app.perform_action(&act("ToggleShowFoldersFirst")));
        assert_ne!(app.tables[0].sort_info().folders_first(), folders_first);
        assert!(app.perform_action(&act("ToggleShowFoldersFirst")));
        let parent_before = app.tables[0].has_parent_folder();
        assert!(app.perform_action(&act("ToggleShowParentFolder")));
        assert_ne!(app.tables[0].has_parent_folder(), parent_before);
        assert!(app.perform_action(&act("ToggleShowParentFolder")));
        assert!(!app.show_hidden_files());
        assert!(app.perform_action(&act("ToggleHiddenFiles")));
        assert!(app.show_hidden_files());
        assert!(app.perform_action(&act("Refresh")));
        assert!(app.is_action_enabled(&act("Refresh")));
        // Выделение и отметки.
        assert!(app.perform_action(&act("MarkAll")));
        assert_eq!(app.tables[0].marked_count(), app.tables[0].file_count());
        assert!(app.is_action_enabled(&act("CopyFileNames")));
        assert!(app.perform_action(&act("UnmarkAll")));
        assert_eq!(app.tables[0].marked_count(), 0);
        assert!(app.perform_action(&act("InvertSelection")));
        assert_eq!(app.tables[0].marked_count(), app.tables[0].file_count());
        assert!(app.perform_action(&act("UnmarkAll")));
        // MarkSelectedFile на строке `..` не отмечает её и уходит на строку 1.
        app.tables[0].select_row(0);
        assert!(app.perform_action(&act("MarkSelectedFile")));
        assert_eq!(app.tables[0].selected_row(), 1);
        assert_eq!(app.tables[0].marked_count(), 0);
        // На обычной строке переключает отметку и уходит дальше.
        assert!(app.perform_action(&act("MarkSelectedFile")));
        assert_eq!(app.tables[0].marked_count(), 1);
        assert_eq!(app.tables[0].selected_row(), 2);
        assert!(app.perform_action(&act("UnmarkAll")));
        assert!(app.is_action_enabled(&act("MarkSelectedFile")));
        // MarkExtension по выбранному a.txt.
        let file_row = (0..app.tables[0].row_count())
            .find(|row| app.tables[0].row(*row).is_some_and(|r| r.name() == "a.txt"))
            .expect("a.txt row");
        app.tables[0].select_row(file_row);
        assert!(app.is_action_enabled(&act("MarkExtension")));
        assert!(app.perform_action(&act("MarkExtension")));
        assert_eq!(app.tables[0].marked_count(), 2);
        let ext_params = act("MarkExtension").with_property("extension", "txt");
        assert!(app.perform_action(&ext_params));
        assert_eq!(app.tables[0].marked_count(), 0);
        let case_params = act("MarkExtension")
            .with_property("extension", "TXT")
            .with_property("case_sensitive", "true");
        assert!(app.perform_action(&case_params));
        let dir_row = (0..app.tables[0].row_count())
            .find(|row| app.tables[0].row(*row).is_some_and(|r| r.name() == "dir"))
            .expect("dir row");
        app.tables[0].select_row(dir_row);
        assert!(!app.perform_action(&act("MarkExtension")));
        // Перемещение выделения.
        assert!(app.perform_action(&act("SelectLastRow")));
        assert_eq!(app.tables[0].selected_row(), app.tables[0].row_count() - 1);
        assert!(app.perform_action(&act("SelectFirstRow")));
        assert_eq!(app.tables[0].selected_row(), 0);
        assert!(app.perform_action(&act("SelectNextRow")));
        assert_eq!(app.tables[0].selected_row(), 1);
        assert!(app.perform_action(&act("SelectPreviousRow")));
        assert_eq!(app.tables[0].selected_row(), 0);
        assert!(app.perform_action(&act("SelectNextBlock")));
        assert!(app.perform_action(&act("SelectPreviousBlock")));
        assert!(app.perform_action(&act("SelectNextPage")));
        assert!(app.perform_action(&act("SelectPreviousPage")));
        // Отметка диапазонов вперёд/назад.
        app.tables[0].select_row(0);
        assert!(app.perform_action(&act("MarkNextRow")));
        assert!(app.perform_action(&act("MarkNextBlock")));
        assert!(app.perform_action(&act("MarkNextPage")));
        assert!(app.perform_action(&act("MarkPreviousRow")));
        assert!(app.perform_action(&act("MarkPreviousBlock")));
        assert!(app.perform_action(&act("MarkPreviousPage")));
        assert!(app.perform_action(&act("MarkToLastRow")));
        assert!(app.perform_action(&act("MarkToFirstRow")));
        // Копирование имён/путей в буфер.
        let row = (0..app.tables[0].row_count())
            .find(|row| app.tables[0].row(*row).is_some_and(|r| r.name() == "b.txt"))
            .expect("b.txt row");
        app.tables[0].select_row(row);
        assert!(app.perform_action(&act("CopyFileNames")));
        assert_eq!(app.clipboard_text(), Some("b.txt"));
        assert!(app.perform_action(&act("CopyFileBaseNames")));
        assert_eq!(app.clipboard_text(), Some("b"));
        assert!(app.perform_action(&act("CopyFilePaths")));
        assert!(
            app.clipboard_text().is_some_and(|text| text.ends_with("b.txt")),
            "{:?}",
            app.clipboard_text()
        );
        assert!(app.perform_action(&act("CopyFilesToClipboard")));
        assert!(
            app.clipboard_text().is_some_and(|text| text.ends_with("b.txt")),
            "{:?}",
            app.clipboard_text()
        );
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        assert!(app.clipboard_text().is_none());
        // Открытие каталога/строки `..` и остальные режимы.
        let dir_row = (0..app.tables[0].row_count())
            .find(|row| app.tables[0].row(*row).is_some_and(|r| r.name() == "dir"))
            .expect("dir row");
        app.tables[0].select_row(dir_row);
        assert!(app.is_action_enabled(&act("Open")));
        assert!(app.is_action_enabled(&act("OpenInNewTab")));
        assert!(app.is_action_enabled(&act("OpenNatively")));
        assert!(app.is_action_enabled(&act("OpenCommandPrompt")));
        assert!(!app.is_action_enabled(&act("OpenAs")));
        assert!(app.perform_action(&act("OpenInNewTab")));
        assert_eq!(app.tabs[0].len(), 2);
        // Open в директиве меняет локацию (новая вкладка для новой локации
        // проверяется на другой панели).
        assert!(app.perform_action(&act("OpenInOtherPanel")));
        let dir_path = app.tables[0].row(dir_row).expect("row").file().url().path().to_owned();
        assert_eq!(app.tabs[1].active().location().path(), dir_path);
        app.tabs[1].set_active_location(app.vfs.root_url());
        assert!(app.perform_action(&act("OpenInBothPanels")));
        // Строка `..` открывает родителя.
        app.tables[0].select_row(0);
        assert!(app.is_action_enabled(&act("Open")));
        assert!(!app.is_action_enabled(&act("OpenAs")));
        assert!(app.perform_action(&act("Open")));
        // Файл: OpenAs доступен, Open — нет.
        let txt_row = (0..app.tables[0].row_count())
            .find(|row| app.tables[0].row(*row).is_some_and(|r| r.name() == "a.txt"))
            .expect("a.txt row");
        app.tables[0].select_row(txt_row);
        assert!(!app.is_action_enabled(&act("Open")));
        assert!(app.is_action_enabled(&act("OpenAs")));
        assert!(!app.perform_action(&act("OpenAs")));
        // Неизвестное действие и пустой выбор.
        assert!(!app.perform_action(&act("NoSuchAction")));
        app.tables[0].select_row(0);
        assert!(!app.perform_action(&act("CopyFileNames")));
    }

    #[test]
    fn app_table__alt_shift_h__toggles_hidden_files() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        let key = Event::Key {
            key: Key::H,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers { alt: true, shift: true, ..Modifiers::NONE },
        };
        frame(
            &ctx,
            &mut app,
            vec![
                Event::ModifiersChanged(Modifiers { alt: true, shift: true, ..Modifiers::NONE }),
                key,
                Event::Text("H".to_owned()),
            ],
        );
        assert!(app.show_hidden_files());
        assert!(app.tables[0].settings().show_hidden_files);
        assert!(app.tables[1].settings().show_hidden_files);
        assert!(!app.quick_search[0].is_active());
        let key = Event::Key {
            key: Key::H,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers { alt: true, shift: true, ..Modifiers::NONE },
        };
        frame(&ctx, &mut app, vec![key]);
        assert!(!app.show_hidden_files());
    }

    #[test]
    fn app_keys__keymap_shortcuts__new_tab_close_tab_and_customization() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        let command = if cfg!(target_os = "macos") {
            Modifiers { mac_cmd: true, ..Modifiers::NONE }
        } else {
            Modifiers { ctrl: true, ..Modifiers::NONE }
        };
        let key = |key: Key, modifiers: Modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.tabs[0].len(), 1);
        assert_eq!(
            app.keymap().action_for_event(Key::W, &command),
            Some(ActionId::generic("CloseTab"))
        );
        frame(&ctx, &mut app, vec![key(Key::T, command)]);
        assert_eq!(app.tabs[0].len(), 2);
        frame(&ctx, &mut app, vec![key(Key::W, command)]);
        assert_eq!(app.tabs[0].len(), 1);
        assert_eq!(app.tabs[0].active_index(), 0);

        // Переназначенная клавиша работает вместо умолчания.
        let new_tab = ActionId::generic("NewTab");
        app.keymap.change_action_accelerators(
            &new_tab,
            Some(crate::keymap::KeyStroke::new(
                crate::keymap::KeyCode::F11,
                crate::keymap::Modifiers::NONE,
            )),
            None,
        );
        frame(&ctx, &mut app, vec![key(Key::F11, Modifiers::NONE)]);
        assert_eq!(app.tabs[0].len(), 2);
        // Старая комбинация больше не срабатывает.
        frame(&ctx, &mut app, vec![key(Key::T, command)]);
        assert_eq!(app.tabs[0].len(), 2);
        assert!(app.keymap().customized_actions().contains(&new_tab));
    }

    #[test]
    fn app_keys__tab_and_tab_switch_shortcuts__switch_panel_and_tabs() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        let key = |key: Key, modifiers: Modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        frame(&ctx, &mut app, vec![]);
        // Tab — `SwitchActiveTable`: активная панель переключается.
        assert_eq!(
            app.keymap().action_for_event(Key::Tab, &Modifiers::NONE),
            Some(ActionId::generic("SwitchActiveTable"))
        );
        assert_eq!(app.active_panel, PanelSide::Left);
        frame(&ctx, &mut app, vec![key(Key::Tab, Modifiers::NONE)]);
        assert_eq!(app.active_panel, PanelSide::Right);
        // Tab не переводит фокус egui на кнопки меню (как в Java: меню вне
        // цикла обхода фокуса, Tab — акселератор `SwitchActiveTable`).
        assert_eq!(ctx.memory(egui::Memory::focused), None);
        frame(&ctx, &mut app, vec![key(Key::Tab, Modifiers::NONE)]);
        assert_eq!(app.active_panel, PanelSide::Left);
        assert_eq!(ctx.memory(egui::Memory::focused), None);

        // NextTab/PreviousTab — Ctrl+PgDn / Ctrl+PgUp (Mac: Cmd+Shift+] / [).
        app.tabs[0].add_and_select(app.vfs.root_url());
        assert_eq!(app.tabs[0].len(), 2);
        assert_eq!(app.tabs[0].active_index(), 1);
        let (next, previous) = if cfg!(target_os = "macos") {
            let command = Modifiers { mac_cmd: true, shift: true, ..Modifiers::NONE };
            (key(Key::CloseBracket, command), key(Key::OpenBracket, command))
        } else {
            let control = Modifiers { ctrl: true, ..Modifiers::NONE };
            (key(Key::PageDown, control), key(Key::PageUp, control))
        };
        frame(&ctx, &mut app, vec![previous]);
        assert_eq!(app.tabs[0].active_index(), 0);
        frame(&ctx, &mut app, vec![next]);
        assert_eq!(app.tabs[0].active_index(), 1);
    }

    #[test]
    fn suppress_focus_navigation__focused_widget__clears_focus_and_direction() {
        let ctx = Context::default();
        let id = egui::Id::unique("probe");
        ctx.memory_mut(|memory| {
            memory.request_focus(id);
            memory.move_focus(egui::FocusDirection::Next);
        });
        assert_eq!(ctx.memory(egui::Memory::focused), Some(id));
        let area = test_area();
        let input = RawInput { screen_rect: Some(area), ..Default::default() };
        ctx.run_ui(input, |ui| suppress_focus_navigation(ui)).drop_without_applying_deltas();
        assert_eq!(ctx.memory(egui::Memory::focused), None);
    }

    #[test]
    fn app_keys__after_button_click__still_work_with_focused_widget() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        // Фокус egui на кнопке (не текстовом поле) не глушит горячие клавиши.
        ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("mc-theme-switch")));
        frame(&ctx, &mut app, vec![]);
        assert!(ctx.memory(|memory| memory.focused().is_some()));
        app.tables[0].select_row(0);
        let key = |key: Key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![key(Key::ArrowDown)]);
        assert_eq!(app.tables[0].selected_row(), 1);
    }

    #[test]
    fn app_menu__checked_and_enabled_ids__reflect_state() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        let checked = app.menu_checked_ids();
        assert!(checked.contains("SortByName"));
        assert!(!checked.contains("SortBySize"));
        assert!(!checked.contains("ToggleHiddenFiles"));
        assert!(checked.contains("ToggleShowFoldersFirst"));
        assert_eq!(
            checked.contains("ToggleExtensionColumn"),
            app.tables[0].is_column_visible(Column::Extension)
        );
        assert!(!checked.contains("SplitVertically"));
        assert_eq!(
            checked.contains("ToggleShowParentFolder"),
            app.tables[0].settings().show_parent_folder
        );
        let enabled = app.menu_enabled_ids();
        assert!(enabled.contains("NewTab"));
        assert!(enabled.contains("Open"));
        // Истории переходов ещё нет — «назад» недоступно.
        assert!(!enabled.contains("GoBack"));
        // Пункты без цели в GUI 11.6 остаются доступными как в Java-меню
        // (диспетчер просто вернёт false).
        assert!(enabled.contains("ToggleTree"));
        assert!(app.perform_action(&act("GoToParent")));
        frame(&ctx, &mut app, vec![]);
        assert!(app.menu_enabled_ids().contains("GoBack"));
        let _ = app.perform_action(&act("ToggleHiddenFiles"));
        frame(&ctx, &mut app, vec![]);
        assert!(app.menu_checked_ids().contains("ToggleHiddenFiles"));
        let _ = app.perform_action(&act("SortBySize"));
        frame(&ctx, &mut app, vec![]);
        let checked = app.menu_checked_ids();
        assert!(checked.contains("SortBySize"));
        assert!(!checked.contains("SortByName"));
    }

    #[test]
    fn app_menu__registration_of_command__appears_in_open_with() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        assert!(!app.menu_enabled_ids().contains("OpenWith_edit"));
        assert!(
            app.register_command(Command::new("edit", "/usr/bin/true").with_display_name("Editor"))
        );
        // Подменю `Open with...` строится при отрисовке, поэтому команда
        // появляется сразу после регистрации (`OpenWithMenu.refresh`).
        assert!(app.menu_enabled_ids().contains("OpenWith_edit"));
        assert!(app.actions().descriptor(&ActionId::command("OpenWith_edit")).is_some());
        frame(&ctx, &mut app, vec![]);
        assert!(app.menu_enabled_ids().contains("OpenWith_edit"));
    }

    #[test]
    fn split_menu_bar__normal_and_short_area__menu_on_top() {
        let area = test_area();
        let (menu, rest) = split_menu_bar(area);
        assert!((menu.height() - MENU_BAR_HEIGHT).abs() < 0.01);
        assert_eq!(menu.min, area.min);
        assert_eq!(rest.min.y, menu.max.y);
        assert_eq!(rest.max, area.max);
        let short = Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, 10.0));
        let (menu, rest) = split_menu_bar(short);
        assert!((menu.height() - 10.0).abs() < 0.01);
        assert_eq!(rest.height(), 0.0);
    }

    #[test]
    fn action_id_for_menu__command_and_generic__kinds() {
        assert_eq!(action_id_for_menu("OpenWith_edit"), ActionId::command("OpenWith_edit"));
        assert_eq!(action_id_for_menu("NewTab"), ActionId::generic("NewTab"));
    }

    #[test]
    fn app_actions__commands_popup_ids_and_commands() {
        let (_left, _right, mut app) = loaded_app();
        assert!(!app.perform_action(&act("OpenWith_missing")));
        assert!(app.register_command(Command::new("t", "/usr/bin/true")));
        assert!(app.register_command(Command::new("echo", "/bin/echo $f")));
        assert!(app.actions().command("t").is_some());
        let enabled = app.popup_enabled_ids(0);
        assert!(enabled.contains("Refresh"));
        assert!(enabled.contains("OpenWith_t"));
        assert!(!enabled.contains("OpenWith_echo"));
        assert!(!enabled.contains("PasteClipboardFiles"));
        // Команде с $f без выбранного файла нечего подставлять.
        app.tables[0].select_row(0);
        assert!(!app.is_action_enabled(&ActionParameters::new(ActionId::command("OpenWith_echo"))));
        assert!(!app.perform_action(&ActionParameters::new(ActionId::command("OpenWith_echo"))));
        assert!(app.perform_action(&ActionParameters::new(ActionId::command("OpenWith_t"))));
        // Дать фоновому потоку команды завершиться до снятия покрытия.
        std::thread::sleep(std::time::Duration::from_millis(50));
        // Выбранный файл позволяет выполнить команду.
        let row = (0..app.tables[0].row_count())
            .find(|row| app.tables[0].row(*row).is_some_and(|r| r.name() == "a.txt"))
            .expect("a.txt row");
        app.tables[0].select_row(row);
        assert!(app.is_action_enabled(&ActionParameters::new(ActionId::command("OpenWith_echo"))));
        assert!(app.perform_action(&ActionParameters::new(ActionId::command("OpenWith_echo"))));
        std::thread::sleep(std::time::Duration::from_millis(50));
        // Несуществующая программа: ошибка запуска — false, без паники.
        assert!(app.register_command(Command::new("missing", "/nonexistent/mc-gui-missing $f")));
        assert!(!app.perform_action(&ActionParameters::new(ActionId::command("OpenWith_missing"))));
        // Пустая команда не выполняется.
        assert!(app.register_command(Command::new("empty", "   ")));
        assert!(!app.perform_action(&ActionParameters::new(ActionId::command("OpenWith_empty"))));
    }

    #[test]
    fn app_context_menu__right_click_row__opens_and_selects() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        let content = left_content_rect(&app);
        let stride = row_stride(&ctx, &app);
        let y = stride.mul_add(2.0, content.min.y + crate::table_view::TABLE_HEADER_HEIGHT)
            + row_height(&ctx, &app) / 2.0;
        let pos = Pos2::new(content.min.x + 40.0, y);
        click_with_modifiers(&ctx, &mut app, pos, PointerButton::Secondary, Modifiers::NONE);
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.tables[0].selected_row(), 2);
        // Строка `..` (0) тоже открывает меню без паники.
        let parent_y =
            content.min.y + crate::table_view::TABLE_HEADER_HEIGHT + row_height(&ctx, &app) / 2.0;
        click_with_modifiers(
            &ctx,
            &mut app,
            Pos2::new(content.min.x + 40.0, parent_y),
            PointerButton::Secondary,
            Modifiers::NONE,
        );
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.tables[0].selected_row(), 0);
    }
    #[test]
    fn app_context_menu__header_and_background__open_menus() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        let content = left_content_rect(&app);
        // Правый клик по заголовку колонки открывает меню колонок и auto-size.
        let header = Pos2::new(
            content.min.x + crate::file_table::RESERVED_NAME_COLUMN_WIDTH + 120.0,
            content.min.y + crate::table_view::TABLE_HEADER_HEIGHT / 2.0,
        );
        click_with_modifiers(&ctx, &mut app, header, PointerButton::Secondary, Modifiers::NONE);
        frame(&ctx, &mut app, vec![]);
        // Правый клик по фону таблицы ниже строк открывает фоновое меню.
        let background = Pos2::new(content.min.x + 40.0, content.max.y - 4.0);
        click_with_modifiers(&ctx, &mut app, background, PointerButton::Secondary, Modifiers::NONE);
        frame(&ctx, &mut app, vec![]);
    }

    #[test]
    fn app_table__keyboard_navigation__moves_selects_opens_and_marks() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        let key = |key: Key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![key(Key::ArrowDown)]);
        assert_eq!(app.tables[0].selected_row(), 1);
        frame(&ctx, &mut app, vec![key(Key::ArrowDown)]);
        assert_eq!(app.tables[0].selected_row(), 2);
        frame(&ctx, &mut app, vec![key(Key::ArrowUp)]);
        assert_eq!(app.tables[0].selected_row(), 1);
        frame(&ctx, &mut app, vec![key(Key::End)]);
        assert_eq!(app.tables[0].selected_row(), app.tables[0].row_count() - 1);
        frame(&ctx, &mut app, vec![key(Key::Home)]);
        assert_eq!(app.tables[0].selected_row(), 0);
        frame(&ctx, &mut app, vec![key(Key::PageDown)]);
        assert!(app.tables[0].selected_row() > 0);
        frame(&ctx, &mut app, vec![key(Key::PageUp)]);
        assert_eq!(app.tables[0].selected_row(), 0);
        // Space/Insert отмечают строку и переходят к следующей.
        let file_row = (0..app.tables[0].row_count())
            .find(|row| app.tables[0].row(*row).is_some_and(|r| r.name() == "dir"))
            .expect("dir row");
        app.tables[0].select_row(file_row);
        frame(&ctx, &mut app, vec![key(Key::Space)]);
        assert_eq!(app.tables[0].marked_count(), 1);
        assert_eq!(app.tables[0].selected_row(), file_row + 1);
        frame(&ctx, &mut app, vec![key(Key::Insert)]);
        assert_eq!(app.tables[0].marked_count(), 2);
        // Enter открывает выбранный каталог, Backspace возвращает наверх.
        let dir_path = app.tables[0].row(file_row).expect("row").file().url().path().to_owned();
        app.tables[0].select_row(file_row);
        frame(&ctx, &mut app, vec![key(Key::Enter)]);
        assert_eq!(app.tabs[0].active().location().path(), dir_path);
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![key(Key::Backspace)]);
        // Ctrl+стрелка — переход на блок (`SelectNextBlock`/`SelectPreviousBlock`).
        app.tables[0].select_row(0);
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers { ctrl: true, ..Modifiers::NONE },
            }],
        );
        let block_end = app.tables[0].selected_row();
        assert_eq!(block_end, app.tables[0].row_count() - 1);
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers { ctrl: true, ..Modifiers::NONE },
            }],
        );
        assert_eq!(app.tables[0].selected_row(), 0);
    }

    #[test]
    fn app_table__double_click_folder__opens_location() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        let content = left_content_rect(&app);
        let stride = row_stride(&ctx, &app);
        let y = stride.mul_add(1.0, content.min.y + crate::table_view::TABLE_HEADER_HEIGHT)
            + row_height(&ctx, &app) / 2.0;
        let pos = Pos2::new(content.min.x + 40.0, y);
        let dir_path = app.tables[0].row(1).expect("row").file().url().path().to_owned();
        for _ in 0..2 {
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
            frame(
                &ctx,
                &mut app,
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        assert_eq!(app.tabs[0].active().location().path(), dir_path);
    }
    #[test]
    fn app_quick_search__found_row_scrolls_into_view() {
        let left = mc_testkit::TempDir::new("gui-app-scroll-l").expect("temp dir");
        for index in 0..300 {
            std::fs::write(left.path().join(format!("file-{index:03}.txt")), b"").expect("write");
        }
        let right = mc_testkit::TempDir::new("gui-app-scroll-r").expect("temp dir");
        let mut app = App::new(
            Instant::now(),
            left.path().to_str().expect("utf8"),
            right.path().to_str().expect("utf8"),
        );
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        let before = app.tables[0].last_visible_rows().expect("visible");
        assert!(before.start < 10);
        frame(&ctx, &mut app, vec![Event::Text("file-299".to_owned())]);
        frame(&ctx, &mut app, vec![]);
        let row = app.tables[0].selected_row();
        assert_eq!(app.tables[0].row(row).expect("row").name(), "file-299.txt");
        let visible = app.tables[0].last_visible_rows().expect("visible");
        assert!(visible.contains(&row), "row {row} not in visible {visible:?}");
    }
    #[test]
    fn app_table__arrow_down_near_bottom__scrolls_smoothly() {
        let left = mc_testkit::TempDir::new("gui-app-scroll-step-l").expect("temp dir");
        for index in 0..300 {
            std::fs::write(left.path().join(format!("file-{index:03}.txt")), b"").expect("write");
        }
        let right = mc_testkit::TempDir::new("gui-app-scroll-step-r").expect("temp dir");
        let mut app = App::new(
            Instant::now(),
            left.path().to_str().expect("utf8"),
            right.path().to_str().expect("utf8"),
        );
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        let mut prev_start = app.tables[0].last_visible_rows().expect("visible").start;
        let down = Event::Key {
            key: Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for _ in 0..40 {
            frame(&ctx, &mut app, vec![down.clone()]);
            let range = app.tables[0].last_visible_rows().expect("visible");
            assert!(
                range.start <= prev_start + 1,
                "прокрутка прыгнула: {prev_start} -> {}",
                range.start
            );
            assert!(range.start >= prev_start);
            prev_start = range.start;
        }
        assert!(prev_start > 0, "таблица должна прокрутиться к низу");
        assert!(prev_start < 20, "прокрутка должна идти по строкам, а не центрировать");
    }

    #[test]
    fn app_quick_search__enter_opens_found_folder_immediately() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        let dir_row = (0..app.tables[0].row_count())
            .find(|row| app.tables[0].row(*row).is_some_and(|r| r.name() == "dir"))
            .expect("dir row");
        let dir_path = app.tables[0].row(dir_row).expect("row").file().url().path().to_owned();
        frame(&ctx, &mut app, vec![Event::Text("dir".to_owned())]);
        assert_eq!(app.tables[0].selected_row(), dir_row);
        assert!(app.quick_search[0].is_active());
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(app.tabs[0].active().location().path(), dir_path);
        assert!(!app.quick_search[0].is_active());
    }
    #[test]
    fn split_bottom_and_toolbar__layout_and_short_area__clamped() {
        let area = test_area();
        let (rest, bottom) = split_bottom_bar(area, COMMAND_BAR_HEIGHT);
        assert!((bottom.height() - COMMAND_BAR_HEIGHT).abs() < 0.01);
        assert_eq!(bottom.max, area.max);
        assert_eq!(rest.max.y, bottom.min.y);
        let (toolbar, body) = split_toolbar(rest);
        assert!((toolbar.height() - TOOLBAR_HEIGHT).abs() < 0.01);
        assert_eq!(toolbar.min, rest.min);
        assert_eq!(body.min.y, toolbar.max.y);
        let tiny = Rect::from_min_size(Pos2::ZERO, vec2(10.0, 5.0));
        let (_, bottom) = split_bottom_bar(tiny, COMMAND_BAR_HEIGHT);
        assert_eq!(bottom.height(), 5.0);
        let (toolbar, body) = split_toolbar(tiny);
        assert_eq!(toolbar.height(), 5.0);
        assert_eq!(body.height(), 0.0);
    }

    #[test]
    fn app_bars__toggle_actions__visibility_and_menu_checked() {
        let mut app = test_app();
        assert!(app.toolbar_visible());
        assert!(app.command_bar_visible());
        assert!(app.status_bar_visible());
        let checked = app.menu_checked_ids();
        assert!(checked.contains("ToggleToolBar"));
        assert!(checked.contains("ToggleCommandBar"));
        assert!(checked.contains("ToggleStatusBar"));
        for action in ["ToggleToolBar", "ToggleCommandBar", "ToggleStatusBar"] {
            assert!(app.perform_action(&ActionParameters::new(ActionId::generic(action))));
        }
        assert!(!app.toolbar_visible());
        assert!(!app.command_bar_visible());
        assert!(!app.status_bar_visible());
        let checked = app.menu_checked_ids();
        assert!(!checked.contains("ToggleToolBar"));
        assert!(!checked.contains("ToggleCommandBar"));
        assert!(!checked.contains("ToggleStatusBar"));
        for action in ["ToggleToolBar", "ToggleCommandBar", "ToggleStatusBar"] {
            assert!(app.perform_action(&ActionParameters::new(ActionId::generic(action))));
        }
        assert!(app.toolbar_visible());
        assert!(app.command_bar_visible());
        assert!(app.status_bar_visible());

        // Кадр со скрытыми панелями рисуется без паники.
        let ctx = Context::default();
        for action in ["ToggleToolBar", "ToggleCommandBar", "ToggleStatusBar"] {
            let _ = app.perform_action(&ActionParameters::new(ActionId::generic(action)));
        }
        frame(&ctx, &mut app, vec![]);
        assert!(app.first_frame_logged);
    }

    #[test]
    fn app_toolbar__click_new_tab__adds_tab() {
        let ctx = Context::default();
        let mut app = test_app();
        frame(&ctx, &mut app, vec![]);
        let (rest, _) = split_bottom_bar(test_area(), COMMAND_BAR_HEIGHT);
        let (rest, _) = split_status_bar(rest);
        let (_, rest) = split_menu_bar(rest);
        let (toolbar, _) = split_toolbar(rest);
        let pos = Pos2::new(toolbar.min.x + 2.0 + 27.0 + 13.0, toolbar.center().y);
        click_at(&ctx, &mut app, pos);
        assert_eq!(app.tabs[0].len(), 2);
        assert_eq!(tab_path(&app, 0), app.vfs.home_url().path());
    }

    #[test]
    fn app_command_bar__click_close_window__requests_close() {
        let ctx = Context::default();
        let mut app = test_app();
        frame(&ctx, &mut app, vec![]);
        let (_, command_bar) = split_bottom_bar(test_area(), COMMAND_BAR_HEIGHT);
        let pos = Pos2::new(command_bar.max.x - 50.0, command_bar.center().y);
        click_at(&ctx, &mut app, pos);
        assert!(app.close_requested);
    }

    #[test]
    fn app_change_theme_action__updates_cache_and_visuals() {
        let ctx = Context::default();
        let mut app = test_app();
        frame(&ctx, &mut app, vec![]);
        assert!(app.perform_action(&ActionParameters::new(ActionId::generic(
            "ChangeTheme:SolarizedDark"
        ))));
        assert_eq!(app.theme_manager().current_theme().name, "SolarizedDark");
        frame(&ctx, &mut app, vec![]);
        assert_eq!(
            app.theme_cache.background(true, cache_index::NORMAL).to_color32(),
            Color32::from_rgb(0x00, 0x2B, 0x36)
        );
        assert_eq!(
            ctx.style_of(egui::Theme::Light).visuals.panel_fill,
            Color32::from_rgb(0x00, 0x2B, 0x36)
        );
        assert!(
            !app.perform_action(&ActionParameters::new(ActionId::generic("ChangeTheme:Missing")))
        );
    }

    #[test]
    fn app_tab_locked__draws_lock_icon_and_scroll_offsets_tabs() {
        let ctx = Context::default();
        let mut app = test_app();
        for index in 0..12 {
            app.tabs[0].add_and_select(file_url(&app, &format!("/left/tab{index}")));
        }
        app.tabs[0].select(0);
        app.tabs[0].set_active_locked(true);
        frame(&ctx, &mut app, vec![]);
        let (hits, _) = tab_hits_probe(&ctx, &app, PanelSide::Left);
        assert!(hits[0].lock.is_some(), "locked tab has lock geometry");
        assert!(app.icons.texture_len() > 0, "lock/close icons loaded");
        assert!(hits.len() < 13, "overflowing tabs are clipped");
        let strip = {
            let body = test_body();
            let layout = app.splitter.layout(body);
            panel_parts(panel_rect(&layout, PanelSide::Left)).0
        };
        let pos = strip.center();
        frame(
            &ctx,
            &mut app,
            vec![
                Event::PointerMoved(pos),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -80.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert!(app.tab_scroll[0] > 0.0, "wheel over tab strip scrolls tabs");
    }

    #[test]
    fn app_theme_switch__with_folder_manager_keeps_native() {
        let ctx = Context::default();
        let mut app = test_app();
        app.set_theme(ThemeKind::MaterialDark);
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.applied_theme, Some(ThemeKind::MaterialDark));
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        assert_eq!(app.theme_manager().current_theme().name, "Native");

        let ctx = Context::default();
        let mut app = test_app().with_theme_manager(ThemeManager::in_memory());
        app.set_theme(ThemeKind::MacOsLight);
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.applied_theme, Some(ThemeKind::MacOsLight));
    }

    #[test]
    fn paint_common_icon__missing_or_zero_rect__returns_false() {
        let ctx = Context::default();
        ctx.run_ui(RawInput::default(), |ui| {
            let mut icons = IconCache::new();
            assert!(!paint_common_icon(
                ui,
                Rect::from_min_size(Pos2::ZERO, vec2(0.0, 0.0)),
                "missing.png",
                &mut icons,
                Color32::WHITE,
            ));
            assert!(!paint_common_icon(
                ui,
                Rect::from_min_size(Pos2::ZERO, vec2(8.0, 8.0)),
                "missing.png",
                &mut icons,
                Color32::WHITE,
            ));
        })
        .drop_without_applying_deltas();
    }

    fn panel_content_rect(app: &App, side: PanelSide) -> Rect {
        let body = test_body();
        let layout = app.splitter.layout(body);
        let show_header = tab_header_visible(&app.tabs[side.index()]);
        let (_, _, content) = panel_parts_for(panel_rect(&layout, side), show_header);
        content
    }

    fn panel_location_rect(app: &App, side: PanelSide) -> Rect {
        let body = test_body();
        let layout = app.splitter.layout(body);
        let show_header = tab_header_visible(&app.tabs[side.index()]);
        let (_, location, _) = panel_parts_for(panel_rect(&layout, side), show_header);
        location
    }

    #[derive(Debug)]
    struct TestDroppedFile(std::path::PathBuf);

    impl egui::DroppedFile for TestDroppedFile {
        fn path(&self) -> &std::path::Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            Ok(Vec::new())
        }
    }

    fn drop_paths(ctx: &Context, app: &mut App, paths: Vec<std::path::PathBuf>, pos: Pos2) {
        let dropped_files = paths
            .into_iter()
            .map(|path| Arc::new(TestDroppedFile(path)) as egui::DroppedFileHandle)
            .collect();
        let input = RawInput {
            screen_rect: Some(test_area()),
            events: vec![Event::PointerMoved(pos)],
            dropped_files,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.show(ui)).drop_without_applying_deltas();
    }

    fn wait_for_row(ctx: &Context, app: &mut App, panel: usize, name: &str) {
        for _ in 0..2000 {
            frame(ctx, app, vec![]);
            if app.tables[panel].rows().iter().any(|row| !row.is_parent() && row.name() == name) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("row {name} did not appear in panel {panel}");
    }

    fn start_internal_drag(
        ctx: &Context,
        app: &mut App,
        panel: usize,
        row_name: &str,
        modifiers: Modifiers,
    ) {
        let row = (0..app.tables[panel].row_count())
            .find(|row| app.tables[panel].row(*row).is_some_and(|r| r.name() == row_name))
            .expect("row");
        let files = dnd::drag_file_set(&app.tables[panel], row).expect("files");
        dnd::start_drag(ctx, files, panel, modifiers);
        let target = panel_content_rect(app, PanelSide::Right).center();
        frame(ctx, app, vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(target)]);
        frame(
            ctx,
            app,
            vec![
                Event::ModifiersChanged(modifiers),
                Event::PointerMoved(target),
                Event::PointerButton {
                    pos: target,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers,
                },
            ],
        );
        frame(
            ctx,
            app,
            vec![
                Event::ModifiersChanged(modifiers),
                Event::PointerMoved(target),
                Event::PointerButton {
                    pos: target,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers,
                },
            ],
        );
    }

    #[test]
    fn app_clipboard_files__copy_and_paste__enables_and_copies() {
        let (_left, _right, mut app) = loaded_app();
        let row = (0..app.tables[0].row_count())
            .find(|row| app.tables[0].row(*row).is_some_and(|r| r.name() == "b.txt"))
            .expect("b.txt row");
        app.tables[0].select_row(row);
        assert!(app.perform_action(&act("CopyFilesToClipboard")));
        assert!(app.paste_enabled());
        assert!(app.file_clipboard.as_ref().is_some_and(|files| files.len() == 1));
        assert!(app.popup_enabled_ids(0).contains("PasteClipboardFiles"));
        assert!(app.perform_action(&act("SwitchActiveTable")));
        assert!(app.is_action_enabled(&act("PasteClipboardFiles")));
        assert!(app.perform_action(&act("PasteClipboardFiles")));
        let ctx = Context::default();
        wait_for_row(&ctx, &mut app, 1, "b.txt");
    }

    #[test]
    fn app_drop__external_file_on_panel__copies_into_folder() {
        let (left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        let source = left.path().join("a.txt");
        let pos = panel_content_rect(&app, PanelSide::Right).center();
        drop_paths(&ctx, &mut app, vec![source], pos);
        wait_for_row(&ctx, &mut app, 1, "a.txt");
    }

    #[test]
    fn app_drop__external_on_location_bar__navigates_and_selects_file() {
        let (left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        let dir = left.path().join("dir");
        let pos = panel_location_rect(&app, PanelSide::Right).center();
        drop_paths(&ctx, &mut app, vec![dir], pos);
        assert!(tab_path(&app, 1).ends_with("/dir"), "tab path: {}", tab_path(&app, 1));
        // Сброс файла на адресную строку переходит в родителя и выделяет файл.
        let file = left.path().join("a.txt");
        drop_paths(&ctx, &mut app, vec![file], pos);
        frame(&ctx, &mut app, vec![]);
        let parent = left.path().to_str().expect("utf8").trim_end_matches('/');
        assert_eq!(tab_path(&app, 1).trim_end_matches('/'), parent);
        assert_eq!(app.tables[1].selected_file().map(|file| file.name()), Some("a.txt"));
        // Неразбираемый путь игнорируется.
        drop_paths(&ctx, &mut app, vec![std::path::PathBuf::from("relative")], pos);
        assert_eq!(tab_path(&app, 1).trim_end_matches('/'), parent);
    }

    #[test]
    fn app_drop__internal_cross_panel__copies_and_moves_with_modifier() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        start_internal_drag(&ctx, &mut app, 0, "a.txt", Modifiers::NONE);
        wait_for_row(&ctx, &mut app, 1, "a.txt");
        // Alt (Meta на macOS) переключает COPY → MOVE.
        let alt = if cfg!(target_os = "macos") {
            Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE }
        } else {
            Modifiers { alt: true, ..Modifiers::NONE }
        };
        start_internal_drag(&ctx, &mut app, 0, "b.txt", alt);
        wait_for_row(&ctx, &mut app, 1, "b.txt");
        frame(&ctx, &mut app, vec![]);
        assert!(
            !app.tables[0].rows().iter().any(|row| !row.is_parent() && row.name() == "b.txt"),
            "moved file must disappear from source panel"
        );
    }

    #[test]
    fn app_drop__hovered_external__highlights_and_ignores_empty() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        let pos = panel_content_rect(&app, PanelSide::Right).center();
        let input = RawInput {
            screen_rect: Some(test_area()),
            events: vec![Event::PointerMoved(pos)],
            hovered_files: vec![egui::HoveredFile {
                path: Some(std::path::PathBuf::from("/tmp/hovered")),
                mime: String::new(),
            }],
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.show(ui)).drop_without_applying_deltas();
        assert_eq!(app.pending_transfers.len(), 0);
        // Внутренний payload без цели (курсор на сплиттере) ничего не делает.
        dnd::start_drag(&ctx, mc_vfs::FileSet::new(None), 0, Modifiers::NONE);
        let splitter_pos = app.splitter.layout(test_body()).handle.center();
        frame(&ctx, &mut app, vec![Event::PointerMoved(splitter_pos)]);
        assert!(egui::DragAndDrop::has_payload_of_type::<DragPayload>(&ctx));
        egui::DragAndDrop::clear_payload(&ctx);
    }

    #[test]
    fn app_apply_drop__edges_and_link__handled() {
        let fresh = test_app();
        assert!(fresh.panel_folder(0).is_some());
        let dropped = TestDroppedFile(std::path::PathBuf::from("/tmp/x"));
        let bytes = egui::DroppedFile::bytes(&dropped).expect("bytes");
        assert_eq!(bytes, Vec::<u8>::new());
        let (_left, _right, mut app) = loaded_app();
        assert!(!app.apply_drop(
            mc_vfs::FileSet::new(None),
            0,
            DropMode::Normal,
            dnd::ACTION_COPY,
            None
        ));
        let dir_row = (0..app.tables[0].row_count())
            .find(|row| app.tables[0].row(*row).is_some_and(|r| r.name() == "dir"))
            .expect("dir row");
        let dir_file = app.tables[0].row(dir_row).expect("row").file().clone();
        let mut files = mc_vfs::FileSet::new(None);
        files.push(dir_file.clone());
        assert!(app.apply_drop(files, 1, DropMode::Normal, dnd::ACTION_LINK, None));
        assert_eq!(tab_path(&app, 1), dir_file.url().path());
        assert!(app.panel_folder(1).is_some());
    }
    #[test]
    fn app_quick_list__parent_folders_action_enter__navigates_and_records_history() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        let dir_row = (0..app.tables[0].row_count())
            .find(|row| app.tables[0].row(*row).is_some_and(|r| r.name() == "dir"))
            .expect("dir row");
        app.tables[0].select_row(dir_row);
        assert!(app.perform_action(&act("Open")));
        let inside = tab_path(&app, 0);
        assert!(inside.ends_with("/dir"));
        let parent = std::path::Path::new(&inside)
            .parent()
            .expect("parent")
            .to_str()
            .expect("utf8")
            .to_owned();
        frame(&ctx, &mut app, vec![]);
        assert!(app.perform_action(&act("ShowParentFoldersQL")));
        let list = app.quick_list.as_ref().expect("quick list opened");
        assert_eq!(list.kind(), QuickListKind::ParentFolders);
        assert_ne!(list.entries().len(), 0);
        // Первый кадр только рисует, второй обрабатывает Enter.
        frame(&ctx, &mut app, vec![]);
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(app.quick_list.is_none());
        let now_path = tab_path(&app, 0);
        assert_eq!(now_path.trim_end_matches('/'), parent.trim_end_matches('/'));
        assert!(app.global_history.contains(&file_url(&app, &now_path)));
    }

    #[test]
    fn app_quick_list__all_kinds_and_targets__build_and_accept() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        frame(&ctx, &mut app, vec![]);
        app.tabs[0].add_and_select(file_url(&app, "/tmp"));
        app.recent_executed_files.add_file(file_url(&app, "/bin/true"));
        for kind in [
            QuickListKind::RecentLocations,
            QuickListKind::RecentExecutedFiles,
            QuickListKind::Bookmarks,
            QuickListKind::Roots,
        ] {
            assert!(app.perform_action(&act(kind.action_id())));
            let list = app.quick_list.as_ref().expect("opened");
            assert_eq!(list.kind(), kind);
            assert_ne!(list.header(), "");
            assert_ne!(list.empty_message(), "");
        }
        // Закладок нет до 11.17 — список пуст.
        assert!(app.perform_action(&act("ShowBookmarksQL")));
        assert!(app.quick_list.as_ref().expect("bookmarks").is_empty());
        // Recent locations: недавние локации из глобальной истории без текущей.
        app.global_history.location_changed(&LocationEvent::new(file_url(&app, "/old")));
        assert!(app.perform_action(&act("ShowRecentLocationsQL")));
        let list = app.quick_list.as_ref().expect("recent");
        assert!(list.entries().iter().any(|entry| entry.label == "/old"));
        // Корни: один локальный корень.
        assert!(app.perform_action(&act("ShowRootFoldersQL")));
        assert_eq!(app.quick_list.as_ref().expect("roots").entries().len(), 1);
        // Вкладки: список не содержит активную вкладку и переключает по выбору.
        app.tabs[0].add_and_select(file_url(&app, "/var"));
        let active = app.tabs[0].active_index();
        assert!(app.perform_action(&act("ShowTabsQL")));
        let list = app.quick_list.as_ref().expect("tabs");
        assert!(list.entries().iter().all(|entry| matches!(entry.target, QuickListTarget::Tab(_))));
        let target = list.selected_entry().expect("tab entry").target.clone();
        assert!(app.accept_quick_list_target(PanelSide::Left, target));
        assert_ne!(app.tabs[0].active_index(), active);
        // Открытие недавно запущенного файла до 11.27 — false.
        assert!(!app.accept_quick_list_target(
            PanelSide::Left,
            QuickListTarget::ExecutedFile(file_url(&app, "/bin/true")),
        ));
        // Закрытие по Esc в открытом попапе.
        assert!(app.perform_action(&act("ShowTabsQL")));
        frame(&ctx, &mut app, vec![]);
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
        assert!(app.quick_list.is_none());
    }

    fn select_by_name(app: &mut App, panel: usize, name: &str) {
        let row = (0..app.tables[panel].row_count())
            .find(|row| app.tables[panel].row(*row).is_some_and(|r| r.name() == name))
            .expect("row");
        app.tables[panel].select_row(row);
    }

    fn key_event(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    /// Дождаться завершения фоновых упаковки/распаковки (`pending_archives`).
    fn wait_for_archives(ctx: &Context, app: &mut App) {
        for _ in 0..2000 {
            frame(ctx, app, vec![]);
            if app.pending_archives.is_empty() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("archive job did not finish");
    }

    fn wait_for_dialog(ctx: &Context, app: &mut App) {
        for _ in 0..2000 {
            frame(ctx, app, vec![]);
            if app.dialog.is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("dialog did not appear");
    }

    fn wait_for_path(ctx: &Context, app: &mut App, path: &std::path::Path, exists: bool) {
        for _ in 0..2000 {
            frame(ctx, app, vec![]);
            if path.exists() == exists {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("path {path:?} exists != {exists}");
    }

    #[test]
    fn app_dialogs__without_selection__actions_disabled() {
        let (_left, _right, mut app) = loaded_app();
        assert_eq!(app.tables[0].selected_file(), None);
        for id in ["Copy", "Move", "LocalCopy", "Delete", "PermanentDelete", "Rename"] {
            assert!(!app.is_action_enabled(&act(id)), "{id} должен быть недоступен");
            assert!(!app.perform_action(&act(id)), "{id} без выделения");
        }
        assert!(app.dialog.is_none());
        // Неизвестное действие — ключ словаря как подпись.
        assert_eq!(app.action_label("NoSuchAction"), app.translator.get("NoSuchAction"));
    }

    #[test]
    fn app_dialogs__copy__opens_dialog_and_copies_after_enter() {
        let (left, right, mut app) = loaded_app();
        let ctx = Context::default();
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.is_action_enabled(&act("Copy")));
        assert!(app.perform_action(&act("Copy")));
        if let Some(ActiveDialog::Transfer(dialog)) = &app.dialog {
            assert_eq!(dialog.kind(), TransferKind::Copy);
            assert_eq!(dialog.title(), "Copy");
            assert!(dialog.text().starts_with(right.path().to_str().expect("utf8")));
            assert!(dialog.text().ends_with("a.txt"), "путь: {}", dialog.text());
        } else {
            panic!("диалог копирования не открыт");
        }
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        assert!(app.dialog.is_none());
        wait_for_row(&ctx, &mut app, 1, "a.txt");
        assert!(right.path().join("a.txt").exists());
        assert!(left.path().join("a.txt").exists());
    }

    #[test]
    fn app_dialogs__move__moves_file_after_confirm() {
        let (left, right, mut app) = loaded_app();
        let ctx = Context::default();
        select_by_name(&mut app, 0, "b.txt");
        assert!(app.perform_action(&act("Move")));
        if let Some(ActiveDialog::Transfer(dialog)) = &app.dialog {
            assert_eq!(dialog.kind(), TransferKind::Move);
            assert_eq!(dialog.title(), "Move");
        } else {
            panic!("диалог перемещения не открыт");
        }
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        wait_for_row(&ctx, &mut app, 1, "b.txt");
        assert!(right.path().join("b.txt").exists());
        assert!(!left.path().join("b.txt").exists());
    }

    #[test]
    fn app_dialogs__local_copy__initial_path_is_file_name() {
        let (_left, _right, mut app) = loaded_app();
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.perform_action(&act("LocalCopy")));
        let Some(ActiveDialog::Transfer(dialog)) = &app.dialog else {
            panic!("диалог локального копирования не открыт");
        };
        assert_eq!(dialog.kind(), TransferKind::LocalCopy);
        assert_eq!(dialog.title(), "Copy");
        assert_eq!(dialog.text(), "a.txt");
        assert_eq!(dialog.selection(), Some((0, 1)));
    }

    #[test]
    fn app_dialogs__invalid_destination__shows_error_and_stays_open() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.perform_action(&act("Copy")));
        if let Some(ActiveDialog::Transfer(dialog)) = &mut app.dialog {
            dialog.set_text("/нет-такого-каталога/file.txt");
        }
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        let Some(ActiveDialog::Transfer(dialog)) = &app.dialog else {
            panic!("диалог должен остаться открытым");
        };
        let error = dialog.error().expect("сообщение invalid_path");
        assert!(error.contains("/нет-такого-каталога/file.txt"), "ошибка: {error}");
        assert_eq!(app.pending_transfers.len(), 0);
        // Escape закрывает диалог.
        frame(&ctx, &mut app, vec![key_event(Key::Escape)]);
        assert!(app.dialog.is_none());
    }

    #[test]
    fn app_dialogs__delete__removes_file_after_confirm() {
        let (left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.perform_action(&act("Delete")));
        let Some(ActiveDialog::Delete(dialog)) = &app.dialog else {
            panic!("диалог удаления не открыт");
        };
        // Без корзины заголовок — как у PermanentDelete (`updateDialog`).
        assert_eq!(dialog.title(), "Delete permanently");
        assert!(!dialog.move_to_trash());
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        wait_for_path(&ctx, &mut app, &left.path().join("a.txt"), false);
        assert!(!left.path().join("a.txt").exists());
    }

    #[test]
    fn app_dialogs__permanent_delete__removes_file() {
        let (left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        select_by_name(&mut app, 0, "b.txt");
        assert!(app.perform_action(&act("PermanentDelete")));
        let Some(ActiveDialog::Delete(dialog)) = &app.dialog else {
            panic!("диалог удаления не открыт");
        };
        assert_eq!(dialog.title(), "Delete permanently");
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        wait_for_path(&ctx, &mut app, &left.path().join("b.txt"), false);
    }

    #[test]
    fn app_dialogs__properties__opens_single_and_multiple() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.is_action_enabled(&act("ShowFileProperties")));
        assert!(app.perform_action(&act("ShowFileProperties")));
        let Some(ActiveDialog::Properties(dialog)) = &app.dialog else {
            panic!("диалог свойств не открыт");
        };
        assert_eq!(dialog.title(), "a.txt Properties");
        assert_eq!(dialog.summary().files, 1);
        assert_eq!(dialog.summary().total_bytes, 1);
        assert!(dialog.rows(&app.translator).iter().any(|row| row.label == "Permissions"));
        frame(&ctx, &mut app, vec![key_event(Key::Escape)]);
        assert!(app.dialog.is_none());

        // Отмечено несколько файлов — заголовок действия «Properties».
        assert!(app.perform_action(&act("MarkAll")));
        assert!(app.perform_action(&act("ShowFileProperties")));
        let Some(ActiveDialog::Properties(dialog)) = &app.dialog else {
            panic!("диалог свойств для группы не открыт");
        };
        assert_eq!(dialog.title(), "Properties");
        assert!(dialog.summary().files > 1);
        assert!(dialog.rows(&app.translator).iter().all(|row| row.label != "Permissions"));
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        assert!(app.dialog.is_none());
    }

    #[test]
    fn app_dialogs__properties__alt_enter_opens_and_stays_open() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        select_by_name(&mut app, 0, "a.txt");
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers { alt: true, ..Modifiers::NONE },
            }],
        );
        let Some(ActiveDialog::Properties(dialog)) = &app.dialog else {
            panic!("Alt+Enter должен открыть диалог свойств");
        };
        assert_eq!(dialog.title(), "a.txt Properties");
        // Следующий кадр без нажатий не закрывает диалог.
        frame(&ctx, &mut app, vec![]);
        assert!(matches!(app.dialog, Some(ActiveDialog::Properties(_))));
        frame(&ctx, &mut app, vec![key_event(Key::Escape)]);
        assert!(app.dialog.is_none());
    }

    #[test]
    fn app_rename__in_table_edit__renames_file_and_cancels() {
        let (left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.perform_action(&act("Rename")));
        assert!(app.dialog.is_none());
        let edit = app.tables[0].filename_edit().expect("правка имени");
        assert_eq!(edit.text(), "a.txt");
        assert_eq!(edit.selection(), Some((0, 1)));
        assert_eq!(edit.row(), app.tables[0].selected_row());
        // То же имя: задание не запускается, правка закрывается.
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        assert!(app.tables[0].filename_edit().is_none());
        assert!(app.pending_transfers.is_empty());
        assert!(left.path().join("a.txt").exists());
        // Esc отменяет правку.
        assert!(app.perform_action(&act("Rename")));
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![key_event(Key::Escape)]);
        assert!(app.tables[0].filename_edit().is_none());
        assert!(left.path().join("a.txt").exists());
        // Новое имя и Enter — MoveJob в режиме переименования.
        assert!(app.perform_action(&act("Rename")));
        frame(&ctx, &mut app, vec![]);
        if let Some(edit) = app.tables[0].filename_edit_mut() {
            edit.set_text("renamed.txt");
        }
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        wait_for_row(&ctx, &mut app, 0, "renamed.txt");
        assert!(left.path().join("renamed.txt").exists());
        assert!(!left.path().join("a.txt").exists());
    }

    #[test]
    fn app_rename__shift_f6__starts_in_table_edit() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        select_by_name(&mut app, 0, "a.txt");
        frame(&ctx, &mut app, vec![]);
        // Акселератор `Rename` по умолчанию (Shift+F6) запускает правку в ячейке.
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::F6,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers { shift: true, ..Modifiers::NONE },
            }],
        );
        assert_eq!(
            app.tables[0].filename_edit().map(crate::file_table::FilenameEdit::text),
            Some("a.txt")
        );
    }

    #[test]
    fn app_rename__tab__renames_and_continues_with_next_row() {
        let (left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.perform_action(&act("Rename")));
        frame(&ctx, &mut app, vec![]);
        if let Some(edit) = app.tables[0].filename_edit_mut() {
            edit.set_text("a2.txt");
        }
        frame(&ctx, &mut app, vec![key_event(Key::Tab)]);
        wait_for_row(&ctx, &mut app, 0, "a2.txt");
        for _ in 0..2000 {
            frame(&ctx, &mut app, vec![]);
            if app.tables[0].filename_edit().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(app.tables[0].filename_edit().is_some(), "правка продолжается на следующей строке");
        assert!(left.path().join("a2.txt").exists());
        assert!(!left.path().join("a.txt").exists());
    }

    #[test]
    fn app_dialogs__collision_request__shows_dialog_and_overwrites() {
        let (_left, right, mut app) = loaded_app();
        let ctx = Context::default();
        std::fs::write(right.path().join("a.txt"), b"x").expect("write");
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.perform_action(&act("Copy")));
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        wait_for_dialog(&ctx, &mut app);
        let pos = {
            let Some(ActiveDialog::Collision { dialog, .. }) = &app.dialog else {
                panic!("ожидался диалог коллизии");
            };
            let date_format = mc_text::CustomDateFormat::from_pattern(
                app.tables[0].settings().date_pattern.clone(),
            );
            let rows = crate::dialogs::collision_detail_rows(dialog, &app.translator, &date_format);
            let choices = dialog.action_choices();
            let overwrite = choices
                .iter()
                .position(|choice| *choice == FileCollisionAction::Overwrite)
                .expect("overwrite");
            let layout = crate::dialogs::collision_layout(
                dialog.description_key().is_some(),
                rows.len(),
                choices.len(),
                dialog.apply_to_all_available(),
            );
            let rect = Rect::from_center_size(test_area().center(), layout.size);
            layout.choices[overwrite].translate(rect.min.to_vec2()).center()
        };
        click_at(&ctx, &mut app, pos);
        for _ in 0..2000 {
            frame(&ctx, &mut app, vec![]);
            if app.pending_transfers.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(std::fs::read(right.path().join("a.txt")).expect("read"), b"a");
    }

    #[test]
    fn app_dialogs__collision_request__escape_interrupts_job() {
        let (_left, right, mut app) = loaded_app();
        let ctx = Context::default();
        std::fs::write(right.path().join("a.txt"), b"x").expect("write");
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.perform_action(&act("Copy")));
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        wait_for_dialog(&ctx, &mut app);
        assert!(matches!(app.dialog, Some(ActiveDialog::Collision { .. })));
        frame(&ctx, &mut app, vec![key_event(Key::Escape)]);
        assert!(app.dialog.is_none());
        for _ in 0..2000 {
            frame(&ctx, &mut app, vec![]);
            if app.pending_transfers.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        // Прежнее содержимое приёмника не изменено.
        assert_eq!(std::fs::read(right.path().join("a.txt")).expect("read"), b"x");
    }

    #[test]
    fn app_dialogs__rename_request__answers_job_thread() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        let requests = std::sync::Arc::clone(&app.dialog_requests);
        let dir = mc_testkit::TempDir::new("gui-rename-req").expect("tempdir");
        std::fs::write(dir.path().join("photo.jpeg"), b"x").expect("write");
        let path = dir.path().join("photo.jpeg").to_string_lossy().into_owned();
        let file = mc_vfs::FileHandle::new(std::sync::Arc::new(
            mc_vfs_local::LocalFile::from_path(&path).expect("local"),
        ));
        let handler = crate::dialogs::GuiDialogHandler::new(requests, ctx.clone());
        let worker = std::thread::spawn(move || {
            mc_job::collision_dialog::CollisionDialogHandler::ask_rename(&handler, &file)
        });
        wait_for_dialog(&ctx, &mut app);
        let Some(ActiveDialog::Rename { dialog, .. }) = &mut app.dialog else {
            panic!("ожидался диалог нового имени");
        };
        assert_eq!(dialog.text(), "photo.jpeg");
        dialog.set_text("renamed.jpeg");
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        assert!(app.dialog.is_none());
        assert_eq!(worker.join().expect("поток задания").as_deref(), Some("renamed.jpeg"));
    }

    /// Упаковать файлы `names` из каталога `folder` в zip `dest`.
    fn make_zip(folder: &std::path::Path, names: &[&str], dest: &std::path::Path) {
        let base = mc_vfs::FileHandle::new(std::sync::Arc::new(
            mc_vfs_local::LocalFile::from_path(folder.to_str().expect("utf8")).expect("local"),
        ));
        let mut set = mc_vfs::FileSet::new(Some(base));
        for name in names {
            let path = folder.join(name);
            set.push(mc_vfs::FileHandle::new(std::sync::Arc::new(
                mc_vfs_local::LocalFile::from_path(path.to_str().expect("utf8")).expect("local"),
            )));
        }
        let dest = mc_vfs::FileHandle::new(std::sync::Arc::new(
            mc_vfs_local::LocalFile::from_path(dest.to_str().expect("utf8")).expect("local"),
        ));
        mc_archive::pack_files(&set, &dest, mc_archive::ArchiverFormat::Zip, None, None)
            .expect("pack");
    }

    #[test]
    fn app_dialogs__pack__creates_archive_after_enter() {
        let (left, right, mut app) = loaded_app();
        let ctx = Context::default();
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.is_action_enabled(&act("Pack")));
        assert!(app.perform_action(&act("Pack")));
        let Some(ActiveDialog::Pack(dialog)) = &app.dialog else {
            panic!("диалог упаковки не открыт");
        };
        assert_eq!(dialog.title(), "Pack files");
        let dest_path = right.path().to_str().expect("utf8");
        assert_eq!(dialog.text(), format!("{dest_path}/a.zip"));
        assert_eq!(dialog.formats(), mc_archive::ArchiverFormat::ALL);
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        assert!(app.dialog.is_none());
        wait_for_archives(&ctx, &mut app);
        let archive = right.path().join("a.zip");
        assert!(archive.exists());
        // Архив читается как zip с одной записью `a.txt`.
        let registry = app.vfs.archives();
        let handle = mc_vfs::FileHandle::new(std::sync::Arc::new(
            mc_vfs_local::LocalFile::from_path(archive.to_str().expect("utf8")).expect("local"),
        ));
        let archive = registry.open(&handle, &mc_archive::OpenOptions::new()).expect("zip открыт");
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(entry.path(), "a.txt");
        assert!(left.path().join("a.txt").exists());
    }

    #[test]
    fn app_dialogs__pack__marked_files_and_password_mismatch() {
        let (_left, _right, mut app) = loaded_app();
        let ctx = Context::default();
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.perform_action(&act("MarkAll")));
        assert!(app.perform_action(&act("Pack")));
        let Some(ActiveDialog::Pack(dialog)) = &mut app.dialog else {
            panic!("диалог упаковки не открыт");
        };
        assert_eq!(dialog.formats(), mc_archive::ArchiverFormat::MANY_ENTRIES);
        dialog.set_passwords("one", "two");
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        let Some(ActiveDialog::Pack(dialog)) = &app.dialog else {
            panic!("диалог должен остаться открытым");
        };
        assert_eq!(dialog.error(), Some("The passwords do not match."));
        assert!(app.pending_archives.is_empty());
        frame(&ctx, &mut app, vec![key_event(Key::Escape)]);
        assert!(app.dialog.is_none());

        // Существующий каталог в качестве назначения упаковки недопустим.
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.perform_action(&act("Pack")));
        let Some(ActiveDialog::Pack(dialog)) = &mut app.dialog else {
            panic!("диалог упаковки не открыт");
        };
        let _ = dialog;
        frame(&ctx, &mut app, vec![key_event(Key::Escape)]);
        select_by_name(&mut app, 0, "a.txt");
        assert!(app.perform_action(&act("Pack")));
        if let Some(ActiveDialog::Pack(dialog)) = &mut app.dialog {
            dialog.set_text(app.tables[0].folder().expect("folder").absolute_path_with(false));
        }
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        let Some(ActiveDialog::Pack(dialog)) = &app.dialog else {
            panic!("диалог должен остаться открытым");
        };
        assert!(dialog.error().is_some_and(|error| error.contains("Invalid path")));
        assert!(app.pending_archives.is_empty());
        frame(&ctx, &mut app, vec![key_event(Key::Escape)]);
    }

    #[test]
    fn app_dialogs__unpack__extracts_archive_after_enter() {
        let (left, right, mut app) = loaded_app();
        let ctx = Context::default();
        std::fs::write(left.path().join("a.txt"), b"packed").expect("write");
        make_zip(left.path(), &["a.txt"], &left.path().join("bundle.zip"));
        assert!(app.perform_action(&act("Refresh")));
        select_by_name(&mut app, 0, "bundle.zip");
        assert!(app.is_action_enabled(&act("Unpack")));
        assert!(app.perform_action(&act("Unpack")));
        let Some(ActiveDialog::Transfer(dialog)) = &app.dialog else {
            panic!("диалог распаковки не открыт");
        };
        assert_eq!(dialog.kind(), TransferKind::Unpack);
        assert_eq!(dialog.title(), "Unpack files");
        assert_eq!(dialog.text(), format!("{}/", right.path().to_str().expect("utf8")));
        assert_eq!(dialog.selection(), Some((0, dialog.text().len())));
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        assert!(app.dialog.is_none());
        wait_for_archives(&ctx, &mut app);
        let extracted = right.path().join("a.txt");
        assert_eq!(std::fs::read(&extracted).expect("read"), b"packed");
    }

    #[test]
    fn app_dialogs__unpack__existing_file_destination__error() {
        let (left, right, mut app) = loaded_app();
        let ctx = Context::default();
        make_zip(left.path(), &["a.txt"], &left.path().join("bundle.zip"));
        assert!(app.perform_action(&act("Refresh")));
        select_by_name(&mut app, 0, "bundle.zip");
        assert!(app.perform_action(&act("Unpack")));
        if let Some(ActiveDialog::Transfer(dialog)) = &mut app.dialog {
            dialog.set_text(right.path().join("right.txt").to_str().expect("utf8"));
        }
        frame(&ctx, &mut app, vec![key_event(Key::Enter)]);
        let Some(ActiveDialog::Transfer(dialog)) = &app.dialog else {
            panic!("диалог должен остаться открытым");
        };
        assert!(dialog.error().is_some_and(|error| error.contains("Invalid path")));
        assert!(app.pending_archives.is_empty());
        frame(&ctx, &mut app, vec![key_event(Key::Escape)]);
        assert!(app.dialog.is_none());
    }

    #[test]
    fn unpack_one__missing_directory__io_error() {
        let left = mc_testkit::TempDir::new("unpack-missing").expect("tempdir");
        let right = mc_testkit::TempDir::new("unpack-missing-dest").expect("tempdir");
        let missing = left.path().join("нет-такого.zip");
        let handle = mc_vfs::FileHandle::new(std::sync::Arc::new(
            mc_vfs_local::LocalFile::from_path(missing.to_str().expect("utf8")).expect("local"),
        ));
        let dest = mc_vfs::FileHandle::new(std::sync::Arc::new(
            mc_vfs_local::LocalFile::from_path(right.path().to_str().expect("utf8"))
                .expect("local"),
        ));
        let registry = mc_archive::ArchiveRegistry::with_builtin_providers();
        // Отсутствующий файл архива — ошибка открытия.
        let error = unpack_one(&handle, &dest, &registry, false).expect_err("ошибка");
        assert!(matches!(error, mc_archive::ArchiveError::Io(_)));
        // Ошибка файла превращается в ошибку архива (`Io`).
        let converted = archive_io_error(mc_vfs::FileError::UnsupportedProtocol("x".to_owned()));
        assert!(matches!(converted, mc_archive::ArchiveError::Io(_)));
    }

    #[test]
    fn app_dialogs__unpack__not_archive__action_disabled() {
        let (_left, _right, mut app) = loaded_app();
        select_by_name(&mut app, 0, "a.txt");
        assert!(!app.is_action_enabled(&act("Unpack")));
        assert!(app.dialog.is_none());
        // Каталог — допустимый вход распаковки (`UnpackAction`-фильтр).
        select_by_name(&mut app, 0, "dir");
        assert!(app.is_action_enabled(&act("Unpack")));
        assert!(app.perform_action(&act("Unpack")));
    }
}
