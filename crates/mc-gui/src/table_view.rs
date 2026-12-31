//! Рендер файловой таблицы на `egui`: заголовок, колонки, строки и
//! виртуализация.
//!
//! Рисуются только видимые строки (`ScrollArea::show_rows`), ячейки берутся
//! из кэша [`FileTable`]. Заголовок показывает критерий/направление сортировки,
//! клик по колонке сортирует (повторный — меняет направление), перетаскивание
//! границы меняет ширину. Правая кнопка по заголовку (меню колонок) и
//! клавиатурные действия отложены к 11.6–11.7 (реестр действий).

use std::cell::RefCell;
use std::collections::BTreeSet;

use egui::{
    Align, Color32, Context, CursorIcon, FontId, Frame, Id, Key, Layout, Modifiers, Painter, Pos2,
    Rect, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, vec2,
};

use mc_translator::Translator;

use crate::actions::{ActionId, ActionParameters, ActionRegistry};
use crate::context_menu::{
    ClickedTarget, TablePopupState, build_table_popup_menu, show_popup_menu,
};

use crate::file_table::{
    CELL_BORDER_HEIGHT, CELL_BORDER_WIDTH, COLUMN_COUNT, Column, ColumnSpan, FileRow, FileTable,
    FilenameEdit, RowCategory,
};
use crate::icons::{IconCache, SYMLINK_OVERLAY_ICON};
use crate::quick_search::QuickSearch;
use crate::theme::data::cache_index;
use crate::theme::{Palette, ThemeCache};

/// Высота заголовка таблицы в логических пикселях.
pub const TABLE_HEADER_HEIGHT: f32 = 22.0;
/// Ширина зоны захвата границы колонки.
pub const RESIZE_HANDLE_WIDTH: f32 = 6.0;
/// Высота строки таблицы (`FileTable.setRowHeight`):
/// `2 * CELL_BORDER_HEIGHT + max(высота шрифта, размер иконки)`.
///
/// `font` — шрифт таблицы из `ThemeCache.tableFont` (семейство/размер темы).
#[must_use]
pub fn table_row_height(ctx: &Context, icon_size: f32, font: &FontId) -> f32 {
    let font_height = ctx.fonts_mut(|fonts| fonts.row_height(font));
    2.0_f32.mul_add(CELL_BORDER_HEIGHT, font_height.max(icon_size))
}
/// Ширина стрелки сортировки в заголовке (рисуется фигурой, не глифом:
/// в default-шрифте egui нет `▲`/`▼`).
const SORT_ARROW_WIDTH: f32 = 7.0;
/// Зазор между подписью колонки и стрелкой сортировки.
const SORT_ARROW_GAP: f32 = 4.0;

/// Цвета таблицы, выведенные из палитры темы (`ThemeCache` в Java).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableColors {
    /// Фон заголовка.
    pub header_bg: Color32,
    /// Текст заголовка.
    pub header_text: Color32,
    /// Текст активной колонки сортировки.
    pub header_active_text: Color32,
    /// Разделитель колонок и рамка.
    pub border: Color32,
    /// Фон обычной строки.
    pub row_bg: Color32,
    /// Фон чередующейся строки.
    pub alternate_row_bg: Color32,
    /// Фон строки под курсором (не выбранной).
    pub row_hover_bg: Color32,
    /// Фон выбранной строки активной панели.
    pub selected_bg: Color32,
    /// Фон выбранной строки неактивной панели.
    pub selected_inactive_bg: Color32,
    /// Текст выбранной строки активной панели.
    pub selected_text: Color32,
    /// Текст выбранной строки неактивной панели.
    pub selected_inactive_text: Color32,
    /// Рамка выбранной строки.
    pub selected_outline: Color32,
    /// Цвет каталога/строки `..`.
    pub folder: Color32,
    /// Цвет отмеченного файла.
    pub marked: Color32,
    /// Цвет символической ссылки.
    pub symlink: Color32,
    /// Цвет скрытого файла.
    pub hidden: Color32,
    /// Цвет файла только для чтения.
    pub read_only: Color32,
    /// Цвет архива.
    pub archive: Color32,
    /// Цвет обычного файла.
    pub plain: Color32,
    /// Фон строки, не совпавшей с быстрым поиском.
    pub unmatched_bg: Color32,
    /// Цвет текста строки, не совпавшей с быстрым поиском.
    pub unmatched_fg: Color32,
}

impl TableColors {
    /// Построить цвета таблицы по `ThemeCache` темы (`ThemeCache` Java) и
    /// базовой палитре каркаса (заголовок, наведение).
    #[must_use]
    pub fn from_theme(cache: &ThemeCache, palette: Palette) -> Self {
        use cache_index::{
            ALTERNATE, ARCHIVE, FOLDER, HIDDEN_FILE, MARKED, NORMAL, PLAIN_FILE, READ_ONLY,
            SELECTED, SYMLINK,
        };
        let selected_text = cache.foreground(true, true, PLAIN_FILE).to_color32();
        Self {
            header_bg: palette.tab_bar_bg,
            header_text: palette.text_weak,
            header_active_text: palette.accent,
            border: palette.border,
            row_bg: cache.background(true, NORMAL).to_color32(),
            alternate_row_bg: cache.background(true, ALTERNATE).to_color32(),
            row_hover_bg: palette.tab_active_bg,
            selected_bg: cache.background(true, SELECTED).to_color32(),
            selected_inactive_bg: cache.background(false, SELECTED).to_color32(),
            selected_text,
            selected_inactive_text: cache.foreground(false, true, PLAIN_FILE).to_color32(),
            selected_outline: cache.active_outline_color.to_color32(),
            folder: cache.foreground(true, false, FOLDER).to_color32(),
            marked: cache.foreground(true, false, MARKED).to_color32(),
            symlink: cache.foreground(true, false, SYMLINK).to_color32(),
            hidden: cache.foreground(true, false, HIDDEN_FILE).to_color32(),
            read_only: cache.foreground(true, false, READ_ONLY).to_color32(),
            archive: cache.foreground(true, false, ARCHIVE).to_color32(),
            plain: cache.foreground(true, false, PLAIN_FILE).to_color32(),
            unmatched_bg: cache.unmatched_background.to_color32(),
            unmatched_fg: cache.unmatched_foreground.to_color32(),
        }
    }

    /// Цвет текста строки категории `category`; `selected_active` — строка
    /// выбрана в активной панели.
    #[must_use]
    pub const fn foreground(&self, category: RowCategory, selected_active: bool) -> Color32 {
        if selected_active {
            return match category {
                RowCategory::Marked => self.marked,
                _ => self.selected_text,
            };
        }
        match category {
            RowCategory::Folder => self.folder,
            RowCategory::Marked => self.marked,
            RowCategory::Symlink => self.symlink,
            RowCategory::HiddenFile => self.hidden,
            RowCategory::ReadOnly => self.read_only,
            RowCategory::Archive => self.archive,
            RowCategory::PlainFile => self.plain,
        }
    }

    /// Цвет текста заголовка колонки.
    #[must_use]
    pub const fn header_foreground(&self, active_sort: bool) -> Color32 {
        if active_sort { self.header_active_text } else { self.header_text }
    }
}

/// Обрезать текст посередине с `...`, пока он не поместится по `fits`.
///
/// Повторяет алгоритм `FileTableCellRenderer`: удаляет символы поочерёдно с
/// более длинной стороны, сохраняя начало и конец имени.
#[must_use]
pub(crate) fn truncate_middle(text: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(text) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut left = chars.len() / 2;
    let mut right = chars.len() - left;
    loop {
        let candidate = format!(
            "{}...{}",
            chars[..left].iter().collect::<String>(),
            chars[chars.len() - right..].iter().collect::<String>()
        );
        if fits(&candidate) {
            return candidate;
        }
        if left == 0 && right == 0 {
            return "...".to_owned();
        }
        if left > right {
            left -= 1;
        } else if right > 0 {
            right -= 1;
        } else {
            left -= 1;
        }
    }
}

#[derive(Debug, Clone)]
enum RowAction {
    Select(usize),
    ToggleMark(usize),
    MarkRange(usize),
}

/// Параметры контекстного меню таблицы: реестр действий, доступные действия
/// и внешние возможности (буфер обмена, файловый менеджер ОС, расширения
/// архивов).
pub struct TableMenuContext<'a> {
    /// Реестр действий и команд.
    pub registry: &'a ActionRegistry,
    /// Идентификаторы доступных действий.
    pub enabled: &'a BTreeSet<String>,
    /// Расширения архивов для подменю `Open as...`.
    pub open_as_extensions: &'a [String],
    /// Доступна ли вставка файлов.
    pub paste_enabled: bool,
    /// Доступен ли показ файла в файловом менеджере ОС.
    pub reveal_supported: bool,
}

/// Нарисовать таблицу в прямоугольнике `rect`.
///
/// `salt` различает левую и правую панели (идентификаторы строк/заголовков).
/// Возвращает действие, выбранное в контекстном меню (если оно было).
#[allow(clippy::too_many_arguments)]
pub fn show_table(
    ui: &mut Ui,
    rect: Rect,
    table: &mut FileTable,
    theme: &ThemeCache,
    palette: Palette,
    active: bool,
    translator: &Translator,
    icons: &mut IconCache,
    salt: usize,
    quick_search: Option<&QuickSearch>,
    menu: Option<&TableMenuContext<'_>>,
) -> Option<ActionParameters> {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        table.set_last_visible_rows(None);
        return None;
    }
    let colors = TableColors::from_theme(theme, palette);
    let table_font = theme.table_font.font_id();
    let header_height = TABLE_HEADER_HEIGHT.min(rect.height());
    let header_rect = Rect::from_min_size(rect.min, vec2(rect.width(), header_height));
    let body_rect = Rect::from_min_max(Pos2::new(rect.min.x, header_rect.max.y), rect.max);
    let header_widths = header_widths(ui, translator, &table_font);
    let mut spans = table.layout_columns_with_header_widths(rect.width(), &header_widths);

    ui.painter().rect_filled(header_rect, 0.0, colors.header_bg);
    ui.painter().line_segment(
        [header_rect.left_bottom(), header_rect.right_bottom()],
        Stroke::new(1.0, colors.border),
    );

    let mut pending_sort = None;
    let mut pending_resize = None;
    let mut pending_move = None;
    let mut drag_target_cell = None;
    let pending_menu = RefCell::new(None::<ActionParameters>);
    let sort_info = table.sort_info();
    for span in &spans {
        let column = span.column;
        let cell = Rect::from_min_size(
            Pos2::new(header_rect.min.x + span.x, header_rect.min.y),
            vec2(span.width, header_rect.height()),
        );
        // Зоны ручек ресайза по краям ячейки заголовку не принадлежат: иначе
        // соседняя колонка (с `click_and_drag`) перехватывает перетаскивание границы.
        let click_rect = Rect::from_min_max(
            Pos2::new((cell.min.x + RESIZE_HANDLE_WIDTH / 2.0).min(cell.max.x), cell.min.y),
            Pos2::new((cell.max.x - RESIZE_HANDLE_WIDTH / 2.0).max(cell.min.x), cell.max.y),
        );
        let response = ui.interact(
            click_rect,
            Id::unique(("mc-table-header", salt, column.index())),
            Sense::click_and_drag(),
        );
        // Перетаскивание заголовка меняет порядок колонок (`FileTableHeader`).
        let pointer_x = ui.input(|input| input.pointer.interact_pos().map(|pos| pos.x));
        let drop_target = pointer_x
            .and_then(|x| column_at_x(&spans, header_rect, x))
            .filter(|target| *target != column);
        if response.dragged()
            && let Some(target) = drop_target
        {
            let span = spans.iter().find(|span| span.column == target);
            drag_target_cell = span.map(|span| {
                Rect::from_min_size(
                    Pos2::new(header_rect.min.x + span.x, header_rect.min.y),
                    vec2(span.width, header_rect.height()),
                )
            });
        }
        if response.drag_stopped()
            && let Some(target) = drop_target
        {
            pending_move = Some((column, target));
        }
        let mut header_chosen = None;
        response.context_menu(|ui| {
            for candidate in Column::ALL {
                if candidate == Column::Name {
                    continue;
                }
                let selected = table.is_column_enabled(candidate);
                let displayable = table.is_column_displayable(candidate);
                let button = egui::Button::new(candidate.label(translator)).selected(selected);
                if ui.add_enabled(displayable, button).clicked() {
                    header_chosen = Some(ActionParameters::new(ActionId::generic(
                        toggle_column_action_id(candidate),
                    )));
                    ui.close();
                }
            }
            ui.separator();
            let auto = table.auto_size_columns();
            let label = translator.get("ToggleAutoSize.label");
            if ui.add(egui::Button::new(label).selected(auto)).clicked() {
                header_chosen = Some(ActionParameters::new(ActionId::generic("ToggleAutoSize")));
                ui.close();
            }
        });
        if let Some(chosen) = header_chosen {
            *pending_menu.borrow_mut() = Some(chosen);
        }
        if response.hovered() {
            ui.painter().rect_filled(cell, 0.0, palette.tab_active_bg);
        }
        let active_sort = sort_info.criterion() == column;
        // У колонки расширения только иконка — подпись в узкий заголовок не лезет.
        let label = column_label(column, translator);
        let font = table_font.clone();
        let color = colors.header_foreground(active_sort && active);
        let arrow_space = if active_sort { SORT_ARROW_GAP + SORT_ARROW_WIDTH } else { 0.0 };
        let max_width = 2.0_f32.mul_add(-CELL_BORDER_WIDTH, cell.width()).max(0.0) - arrow_space;
        let max_width = max_width.max(0.0);
        let fitted = if text_width(ui, &label, &font) > max_width {
            truncate_middle(&label, |candidate| text_width(ui, candidate, &font) <= max_width)
        } else {
            label
        };
        let galley = ui.painter().layout_no_wrap(fitted, font, color);
        let pos =
            Pos2::new(cell.min.x + CELL_BORDER_WIDTH, cell.center().y - galley.size().y / 2.0);
        let painter = ui.painter().with_clip_rect(cell.intersect(header_rect));
        if active_sort {
            let x = (pos.x + galley.size().x + SORT_ARROW_GAP)
                .min(cell.max.x - CELL_BORDER_WIDTH - SORT_ARROW_WIDTH);
            paint_sort_arrow(&painter, x, cell.center().y, sort_info.ascending(), color);
        }
        painter.galley(pos, galley, color);

        let handle_rect = Rect::from_center_size(
            Pos2::new(cell.max.x, cell.center().y),
            vec2(RESIZE_HANDLE_WIDTH, header_rect.height()),
        );
        let handle = ui
            .interact(
                handle_rect,
                Id::unique(("mc-table-resize", salt, column.index())),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::ResizeHorizontal);
        if handle.dragged() {
            let delta = handle.drag_delta().x;
            if delta != 0.0 {
                pending_resize = Some((column, delta));
            }
        } else if response.clicked() && !handle.hovered() {
            pending_sort = Some(column);
        }
        let right = cell.right_bottom();
        ui.painter().line_segment([cell.right_top(), right], Stroke::new(1.0, colors.border));
        if handle.hovered() || handle.dragged() {
            ui.painter().line_segment(
                [cell.right_top(), cell.right_bottom()],
                Stroke::new(1.0, palette.accent),
            );
        }
    }

    if let Some(cell) = drag_target_cell {
        ui.painter().rect_stroke(cell, 0.0, Stroke::new(1.0, palette.accent), StrokeKind::Inside);
    }
    if let Some(column) = pending_sort {
        table.sort_by_column(column);
    }
    if let Some((column, delta)) = pending_resize {
        table.set_auto_size_columns(false);
        let width = table.column_width(column) + delta;
        table.set_column_width(column, width);
    }
    if let Some((column, target)) = pending_move {
        table.move_column(column, target);
    }
    if pending_sort.is_some() || pending_resize.is_some() || pending_move.is_some() {
        spans = table.layout_columns_with_header_widths(rect.width(), &header_widths);
    }

    if let Some(menu) = menu {
        let background =
            ui.interact(body_rect, Id::unique(("mc-table-background", salt)), Sense::click());
        background.context_menu(|ui| {
            let state = TablePopupState {
                clicked: ClickedTarget::Background,
                marked_count: table.marked_count(),
                paste_enabled: menu.paste_enabled,
                reveal_supported: menu.reveal_supported,
                search_scheme: table.folder_url().is_some_and(|url| url.scheme() == "search"),
                open_as_extensions: menu.open_as_extensions.to_vec(),
            };
            let entries = build_table_popup_menu(&state, menu.registry, translator);
            if let Some(chosen) = show_popup_menu(ui, &entries, menu.enabled) {
                *pending_menu.borrow_mut() = Some(chosen);
            }
        });
    }

    if let Some(error) = table.error().map(str::to_owned) {
        table.set_last_visible_rows(None);
        let painter = ui.painter().with_clip_rect(body_rect);
        let font = table_font.clone();
        let galley = painter.layout_no_wrap(error, font, colors.plain);
        let pos = Pos2::new(
            body_rect.center().x - galley.size().x / 2.0,
            body_rect.center().y - galley.size().y / 2.0,
        );
        painter.galley(pos, galley, colors.plain);
        return None;
    }

    let mut filename_edit = table.filename_edit().cloned();
    let mut edit_end = None;
    let scroll_to_selected = table.take_scroll_to_selected();
    let mut seen_range = None;
    let row_width = rect.width().max(1.0);
    let icon_size = table.settings().icon_size();
    let row_height = table_row_height(ui.ctx(), icon_size, &table_font);
    // Активный быстрый поиск скрывает строки, не совпавшие с запросом
    // (список совпавших строк кэшируется в FileTable).
    let visible_rows: Option<Vec<usize>> = if active {
        quick_search
            .filter(|search| search.is_active() && !search.search_string().is_empty())
            .map(|search| table.quick_filter_rows(search.search_string()).to_vec())
    } else {
        None
    };
    let display_count = visible_rows.as_ref().map_or_else(|| table.row_count(), Vec::len);
    let selected_row = table.selected_row();
    let selected_display = visible_rows.as_ref().map_or(selected_row, |rows| {
        rows.iter().position(|index| *index == selected_row).unwrap_or(0)
    });
    let scroll_offset = if scroll_to_selected {
        let stride = row_height + ui.spacing().item_spacing.y;
        let visible = table.last_visible_rows();
        let already_visible = visible.as_ref().is_some_and(|range| range.contains(&selected_row));
        if already_visible {
            None
        } else {
            #[allow(clippy::cast_precision_loss)]
            let current_top = visible.as_ref().map_or(0.0, |range| range.start as f32 * stride);
            #[allow(clippy::cast_precision_loss)]
            let selected_top = selected_display as f32 * stride;
            let selected_bottom = selected_top + row_height;
            let viewport_bottom = current_top + body_rect.height();
            let offset = if selected_top < current_top {
                selected_top
            } else if visible.as_ref().is_some_and(|range| selected_row == range.end) {
                // Шаг с клавиатуры на следующую строку — сдвигаем ровно на
                // одну строку, а не центрируем выделение в viewport.
                current_top + stride
            } else if selected_bottom > viewport_bottom {
                selected_bottom - body_rect.height()
            } else {
                current_top
            };
            Some(offset.max(0.0))
        }
    } else {
        None
    };
    let actions = ui
        .scope_builder(
            UiBuilder::new().max_rect(body_rect).layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(body_rect);
                let table_ref = &*table;
                let mut scroll = ScrollArea::vertical()
                    .id_salt(("mc-table-scroll", salt))
                    .auto_shrink([false, false]);
                if let Some(offset) = scroll_offset {
                    scroll = scroll.vertical_scroll_offset(offset);
                }
                scroll
                    .show_rows(ui, row_height, display_count, |ui, range| {
                        let mut actions = Vec::new();
                        for display_index in range.clone() {
                            let row_index = visible_rows
                                .as_ref()
                                .map_or(display_index, |rows| rows[display_index]);
                            let Some(row) = table_ref.row(row_index) else {
                                continue;
                            };
                            let (row_rect, response) = ui.allocate_exact_size(
                                vec2(row_width, row_height),
                                Sense::click_and_drag(),
                            );
                            if response.drag_started_by(egui::PointerButton::Primary)
                                && let Some(files) = crate::dnd::drag_file_set(table_ref, row_index)
                            {
                                let modifiers = ui.input(|input| input.modifiers);
                                crate::dnd::start_drag(ui.ctx(), files, salt, modifiers);
                            }
                            let truncated = paint_row(
                                ui,
                                table_ref,
                                row,
                                row_index,
                                row_rect,
                                &spans,
                                body_rect,
                                &colors,
                                active,
                                response.hovered(),
                                icon_size,
                                icons,
                                quick_search,
                                &table_font,
                            );
                            if let Some(edit) = filename_edit.as_mut()
                                && edit.row() == row_index
                                && let Some(end) = show_filename_editor(
                                    ui,
                                    row_rect,
                                    &spans,
                                    edit,
                                    salt,
                                    &table_font,
                                    palette,
                                )
                            {
                                edit_end = Some(end);
                            }
                            let response = if truncated {
                                response.on_hover_text(row.name())
                            } else {
                                response
                            };
                            if response.clicked_by(egui::PointerButton::Middle) {
                                actions.push(RowAction::ToggleMark(row_index));
                            } else if response.clicked() {
                                let modifiers = ui.input(|input| input.modifiers);
                                if modifiers.shift {
                                    actions.push(RowAction::MarkRange(row_index));
                                } else if modifiers.ctrl || modifiers.command {
                                    actions.push(RowAction::ToggleMark(row_index));
                                } else {
                                    actions.push(RowAction::Select(row_index));
                                }
                            } else if response.secondary_clicked() {
                                actions.push(RowAction::Select(row_index));
                            }
                            let plain = ui.input(|input| input.modifiers.is_none());
                            if plain && response.double_clicked_by(egui::PointerButton::Primary) {
                                actions.push(RowAction::Select(row_index));
                                *pending_menu.borrow_mut() =
                                    Some(ActionParameters::new(ActionId::generic("Open")));
                            }
                            if let Some(menu) = menu {
                                let clicked = if row.is_parent() {
                                    ClickedTarget::ParentFolder
                                } else {
                                    ClickedTarget::File { is_directory: row.is_directory() }
                                };
                                response.context_menu(|ui| {
                                    let state = TablePopupState {
                                        clicked,
                                        marked_count: table_ref.marked_count(),
                                        paste_enabled: menu.paste_enabled,
                                        reveal_supported: menu.reveal_supported,
                                        search_scheme: table_ref
                                            .folder_url()
                                            .is_some_and(|url| url.scheme() == "search"),
                                        open_as_extensions: menu.open_as_extensions.to_vec(),
                                    };
                                    let entries =
                                        build_table_popup_menu(&state, menu.registry, translator);
                                    if let Some(chosen) =
                                        show_popup_menu(ui, &entries, menu.enabled)
                                    {
                                        *pending_menu.borrow_mut() = Some(chosen);
                                    }
                                });
                            }
                        }
                        seen_range = Some(match &visible_rows {
                            Some(rows) if !range.is_empty() && range.end <= rows.len() => {
                                rows[range.start]..rows[range.end - 1] + 1
                            }
                            Some(_) => 0..0,
                            None => range,
                        });
                        actions
                    })
                    .inner
            },
        )
        .inner;
    table.set_last_visible_rows(seen_range);
    if let Some(edit) = filename_edit {
        match edit_end {
            Some(FilenameEditEnd::Cancel) => table.cancel_filename_edit(),
            Some(FilenameEditEnd::Commit(consecutive)) => {
                table.set_filename_edit(edit);
                table.commit_filename_edit(consecutive);
            }
            None => table.set_filename_edit(edit),
        }
    }
    let mut chosen = None;
    for action in actions {
        match action {
            RowAction::Select(index) => {
                table.select_row(index);
            }
            RowAction::ToggleMark(index) => {
                table.toggle_row_marked(index);
            }
            RowAction::MarkRange(index) => {
                let start = table.selected_row();
                let marked = !table.row_marked(index);
                table.set_range_marked(start, index, marked);
                table.select_row(index);
            }
        }
    }
    if chosen.is_none() {
        chosen = pending_menu.into_inner();
    }
    chosen
}

/// Итог правки имени в ячейке за кадр (`FileTable.FilenameEditor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FilenameEditEnd {
    /// Отмена: Esc или потеря фокуса (`cancelCellEditing`).
    Cancel,
    /// Подтверждение: Enter (`false`) или Tab с продолжением на следующей
    /// строке (`true`, `consecutiveRename`).
    Commit(bool),
}

/// Нарисовать поле правки имени в ячейке колонки `Name` и обработать
/// Enter/Tab/Esc/потерю фокуса (`FileTable.FilenameEditor`).
#[allow(clippy::too_many_arguments)]
fn show_filename_editor(
    ui: &mut Ui,
    row_rect: Rect,
    spans: &[ColumnSpan],
    edit: &mut FilenameEdit,
    salt: usize,
    font: &FontId,
    palette: Palette,
) -> Option<FilenameEditEnd> {
    let span = spans.iter().find(|span| span.column == Column::Name)?;
    let cell = Rect::from_min_size(
        Pos2::new(row_rect.min.x + span.x, row_rect.min.y),
        vec2(span.width.max(1.0), row_rect.height()),
    );
    let id = Id::unique(("mc-table-rename", salt));
    if let Some((start, end)) = edit.take_selection() {
        crate::dialogs::apply_selection(ui, id, edit.text(), start, end);
    }
    // Цвета как у полей ввода диалогов (`panel_alt_bg`/`text`), а не цвета
    // выбранной строки: иначе текст сливается с фоном ячейки.
    ui.painter().rect_filled(cell, 0.0, palette.panel_alt_bg);
    ui.painter().rect_stroke(cell, 0.0, Stroke::new(1.0, palette.accent), StrokeKind::Inside);
    let edit_rect = cell.shrink2(vec2(CELL_BORDER_WIDTH, CELL_BORDER_HEIGHT));
    let response = ui.put(
        edit_rect,
        TextEdit::singleline(edit.text_mut())
            .id(id)
            .frame(Frame::NONE)
            .font(font.clone())
            .text_color(palette.text)
            .desired_width(edit_rect.width()),
    );
    let enter = ui.input(|input| input.key_pressed(Key::Enter));
    let escape = ui.input(|input| input.key_pressed(Key::Escape));
    let tab = ui.input(|input| input.key_pressed(Key::Tab));
    if escape {
        ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        return Some(FilenameEditEnd::Cancel);
    }
    if tab {
        ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Tab));
        return Some(FilenameEditEnd::Commit(true));
    }
    if enter {
        ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
        return Some(FilenameEditEnd::Commit(false));
    }
    if response.lost_focus() {
        return Some(FilenameEditEnd::Cancel);
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn paint_row(
    ui: &Ui,
    table: &FileTable,
    row: &FileRow,
    row_index: usize,
    row_rect: Rect,
    spans: &[ColumnSpan],
    body_rect: Rect,
    colors: &TableColors,
    active: bool,
    hovered: bool,
    icon_size: f32,
    icons: &mut IconCache,
    quick_search: Option<&QuickSearch>,
    font: &FontId,
) -> bool {
    let selected = row_index == table.selected_row();
    let search_active = active && quick_search.is_some_and(QuickSearch::is_active);
    let matches = !search_active || quick_search.is_some_and(|search| search.matches(row.name()));
    let background = if selected {
        if active { colors.selected_bg } else { colors.selected_inactive_bg }
    } else if hovered {
        colors.row_hover_bg
    } else if search_active {
        if matches { colors.row_bg } else { colors.unmatched_bg }
    } else if row_index % 2 == 1 {
        colors.alternate_row_bg
    } else {
        colors.row_bg
    };
    let painter = ui.painter().with_clip_rect(row_rect.intersect(body_rect));
    painter.rect_filled(row_rect, 0.0, background);
    if selected && active {
        painter.rect_stroke(
            row_rect,
            0.0,
            Stroke::new(1.0, colors.selected_outline),
            StrokeKind::Inside,
        );
    }
    let category = row.category();
    let foreground = if selected || matches {
        colors.foreground(category, selected && active)
    } else {
        colors.unmatched_fg
    };
    let mut truncated_name = false;
    for span in spans {
        let cell_rect = Rect::from_min_size(
            Pos2::new(row_rect.min.x + span.x, row_rect.min.y),
            vec2(span.width, row_rect.height()),
        );
        if cell_rect.max.x <= row_rect.min.x || cell_rect.min.x >= row_rect.max.x {
            continue;
        }
        let cell_painter = painter.with_clip_rect(cell_rect.intersect(row_rect));
        if span.column == Column::Extension {
            paint_icon(ui.ctx(), &cell_painter, cell_rect, row, icon_size, icons);
        } else {
            let truncated = paint_cell_text(
                &cell_painter,
                cell_rect,
                row.cell_text(span.column),
                span.column,
                foreground,
                font,
            );
            if span.column == Column::Name && truncated {
                truncated_name = true;
            }
        }
    }
    truncated_name
}

/// Колонка под курсором в заголовке (перетаскивание порядка колонок).
fn column_at_x(spans: &[ColumnSpan], header_rect: Rect, x: f32) -> Option<Column> {
    let relative = x - header_rect.min.x;
    spans
        .iter()
        .find(|span| relative >= span.x && relative < span.x + span.width)
        .map(|span| span.column)
}

fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE).size().x
}

/// Действие включения/выключения колонки (`Column.getToggleColumnActionId`).
const fn toggle_column_action_id(column: Column) -> &'static str {
    match column {
        Column::Name | Column::Extension => "ToggleExtensionColumn",
        Column::Size => "ToggleSizeColumn",
        Column::Date => "ToggleDateColumn",
        Column::Permissions => "TogglePermissionsColumn",
        Column::Owner => "ToggleOwnerColumn",
        Column::Group => "ToggleGroupColumn",
    }
}

/// Подпись заголовка колонки; у колонки-иконки подписи нет.
fn column_label(column: Column, translator: &Translator) -> String {
    if column == Column::Extension { String::new() } else { column.label(translator) }
}

/// Минимальные ширины заголовков колонок (подпись + стрелка + отступы),
/// чтобы подписи не обрезались при авто-раскладке.
fn header_widths(ui: &Ui, translator: &Translator, font: &FontId) -> [f32; COLUMN_COUNT] {
    let font = font.clone();
    let mut widths = [0.0_f32; COLUMN_COUNT];
    for column in Column::ALL {
        if column == Column::Extension {
            continue;
        }
        let label = column.label(translator);
        widths[column.index()] = 2.0_f32.mul_add(
            CELL_BORDER_WIDTH,
            text_width(ui, &label, &font) + SORT_ARROW_GAP + SORT_ARROW_WIDTH,
        );
    }
    widths
}

/// Нарисовать треугольник-стрелку сортировки (заменяет отсутствующие в шрифте
/// глифы `▲`/`▼`).
fn paint_sort_arrow(painter: &Painter, x: f32, center_y: f32, ascending: bool, color: Color32) {
    let width = SORT_ARROW_WIDTH;
    let height = 4.0;
    let points = if ascending {
        vec![
            Pos2::new(x, center_y + height / 2.0),
            Pos2::new(x + width, center_y + height / 2.0),
            Pos2::new(x + width / 2.0, center_y - height / 2.0),
        ]
    } else {
        vec![
            Pos2::new(x, center_y - height / 2.0),
            Pos2::new(x + width, center_y - height / 2.0),
            Pos2::new(x + width / 2.0, center_y + height / 2.0),
        ]
    };
    painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
}

fn paint_cell_text(
    painter: &Painter,
    rect: Rect,
    text: &str,
    column: Column,
    color: Color32,
    font: &FontId,
) -> bool {
    if text.is_empty() {
        return false;
    }
    let max_width = 2.0_f32.mul_add(-CELL_BORDER_WIDTH, rect.width()).max(0.0);
    if max_width <= 0.0 {
        return false;
    }
    let font = font.clone();
    let mut galley = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    let mut truncated = false;
    if galley.size().x > max_width {
        truncated = true;
        let fitted = truncate_middle(text, |candidate| {
            painter.layout_no_wrap(candidate.to_owned(), font.clone(), color).size().x <= max_width
        });
        galley = painter.layout_no_wrap(fitted, font, color);
    }
    let size = galley.size();
    let x = match column {
        Column::Size | Column::Date => rect.max.x - CELL_BORDER_WIDTH - size.x,
        Column::Extension => rect.center().x - size.x / 2.0,
        _ => rect.min.x + CELL_BORDER_WIDTH,
    };
    let pos = Pos2::new(x, rect.center().y - size.y / 2.0);
    painter.galley(pos, galley, color);
    truncated
}

/// Нарисовать иконку файла (`FileIcons.getFileIcon`) из набора `images/file`;
/// для символической ссылки поверх иконки цели рисуется `link.png`.
fn paint_icon(
    ctx: &Context,
    painter: &Painter,
    rect: Rect,
    row: &FileRow,
    size: f32,
    icons: &mut IconCache,
) {
    let icon = row.icon();
    let extent = size.min(rect.width()).min(rect.height()).max(0.0);
    if extent <= 0.0 {
        return;
    }
    let icon_rect = Rect::from_center_size(rect.center(), vec2(extent, extent));
    // На HiDPI-экране берём текстуру в физических пикселях, как масштаб
    // иконок в Java учитывает DPI ОС.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pixels = (extent * ctx.pixels_per_point()).round().max(1.0) as u32;
    let uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
    if let Some(texture) = icons.texture(ctx, icon.name, pixels) {
        painter.image(texture.id(), icon_rect, uv, Color32::WHITE);
    }
    if icon.symlink
        && let Some(overlay) = icons.texture(ctx, SYMLINK_OVERLAY_ICON, pixels)
    {
        painter.image(overlay.id(), icon_rect, uv, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeKind;

    #[allow(clippy::too_many_arguments)]
    fn run_table_frame(
        ctx: &egui::Context,
        area: Rect,
        table: &mut FileTable,
        theme_cache: &ThemeCache,
        palette: Palette,
        translator: &Translator,
        icons: &mut IconCache,
        events: Vec<egui::Event>,
    ) {
        ctx.run_ui(
            egui::RawInput { screen_rect: Some(area), events, ..Default::default() },
            |ui| {
                show_table(
                    ui,
                    area,
                    table,
                    theme_cache,
                    palette,
                    true,
                    translator,
                    icons,
                    0,
                    None,
                    None,
                );
            },
        )
        .drop_without_applying_deltas();
    }

    #[test]
    fn toggle_column_action_id__non_name_columns__match_registry_ids() {
        assert_eq!(toggle_column_action_id(Column::Extension), "ToggleExtensionColumn");
        assert_eq!(toggle_column_action_id(Column::Size), "ToggleSizeColumn");
        assert_eq!(toggle_column_action_id(Column::Date), "ToggleDateColumn");
        assert_eq!(toggle_column_action_id(Column::Permissions), "TogglePermissionsColumn");
        assert_eq!(toggle_column_action_id(Column::Owner), "ToggleOwnerColumn");
        assert_eq!(toggle_column_action_id(Column::Group), "ToggleGroupColumn");
    }

    #[test]
    fn truncate_middle__fits_or_shortens_center() {
        let fits_five = |text: &str| text.chars().count() <= 5;
        assert_eq!(truncate_middle("abcde", fits_five), "abcde");
        let shortened = truncate_middle("abcdefghij", fits_five);
        assert!(fits_five(&shortened), "{shortened}");
        assert!(shortened.contains("..."));
        assert!(shortened.starts_with('a'));
        assert!(shortened.ends_with('j'));
        let tight = truncate_middle("abcdef", |text| text == "...");
        assert_eq!(tight, "...");
        let impossible = truncate_middle("abcdef", |_| false);
        assert_eq!(impossible, "...");
        let one = truncate_middle("a", |text| text == "...");
        assert_eq!(one, "...");
        let even = truncate_middle("abcd", |text| text.chars().count() <= 4);
        assert_eq!(even, "abcd");
        let odd = truncate_middle("abc", |text| text.chars().count() <= 2);
        assert_eq!(odd, "...");
    }

    #[test]
    fn table_colors__from_theme__categories_and_outline() {
        let palette = ThemeKind::MaterialLight.palette();
        let cache = ThemeCache::for_palette(&palette);
        let light = TableColors::from_theme(&cache, palette);
        assert_eq!(light.selected_bg, palette.accent);
        assert_eq!(light.selected_text, Color32::WHITE);
        assert_eq!(light.foreground(RowCategory::Folder, false), light.folder);
        assert_eq!(light.foreground(RowCategory::Marked, false), light.marked);
        assert_eq!(light.foreground(RowCategory::Symlink, false), light.symlink);
        assert_eq!(light.foreground(RowCategory::HiddenFile, false), light.hidden);
        assert_eq!(light.foreground(RowCategory::ReadOnly, false), light.read_only);
        assert_eq!(light.foreground(RowCategory::Archive, false), light.archive);
        assert_eq!(light.foreground(RowCategory::PlainFile, false), light.plain);
        assert_eq!(light.foreground(RowCategory::Folder, true), light.selected_text);
        assert_eq!(light.foreground(RowCategory::Marked, true), light.marked);
        assert_eq!(light.header_foreground(true), light.header_active_text);
        assert_eq!(light.header_foreground(false), light.header_text);
        assert_eq!(light.selected_outline, cache.active_outline_color.to_color32());

        let dark_palette = ThemeKind::MaterialDark.palette();
        let dark_cache = ThemeCache::for_palette(&dark_palette);
        let dark = TableColors::from_theme(&dark_cache, dark_palette);
        assert_eq!(dark.selected_text, Color32::BLACK);
        assert_eq!(dark.row_bg, dark_palette.panel_bg);
    }

    #[test]
    fn show_table__empty_rect_and_error__paint_without_panics() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, ThemeKind::MaterialLight);
        let palette = ThemeKind::MaterialLight.palette();
        let theme_cache = ThemeCache::for_palette(&palette);
        let translator = Translator::bundled(&mc_translator::Locale::english()).expect("tr");
        let mut table = FileTable::new(crate::file_table::TableSettings::default());
        let mut icons = IconCache::new();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0));
        let mut ran = false;
        ctx.run_ui(egui::RawInput { screen_rect: Some(area), ..Default::default() }, |ui| {
            show_table(
                ui,
                Rect::from_min_size(Pos2::ZERO, vec2(0.0, 0.0)),
                &mut table,
                &theme_cache,
                palette,
                true,
                &translator,
                &mut icons,
                0,
                None,
                None,
            );
            show_table(
                ui,
                area,
                &mut table,
                &theme_cache,
                palette,
                true,
                &translator,
                &mut icons,
                0,
                None,
                None,
            );
            ran = true;
        })
        .drop_without_applying_deltas();
        assert!(ran);
        assert!(table.last_visible_rows().is_some());
    }

    #[test]
    fn table_row_height__depends_on_font_and_icon_size() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |_| {}).drop_without_applying_deltas();
        let font = egui::FontId::proportional(12.0);
        let small = table_row_height(&ctx, 16.0, &font);
        let large = table_row_height(&ctx, 32.0, &font);
        assert!(small >= 2.0_f32.mul_add(CELL_BORDER_HEIGHT, 16.0));
        assert!(large >= 2.0_f32.mul_add(CELL_BORDER_HEIGHT, 32.0));
        assert!(large > small);
    }

    #[test]
    fn show_table__rows_with_icons__paint_textures() {
        use mc_testkit::TempDir;

        use crate::file_table::TableSettings;
        use crate::vfs::Vfs;

        let dir = TempDir::new("gui-table-icons").expect("temp dir");
        std::fs::create_dir(dir.path().join("sub")).expect("mkdir");
        std::fs::write(dir.path().join("note.txt"), b"x").expect("write");
        let vfs = Vfs::new();
        let url = vfs.parse(dir.path().to_str().expect("utf8")).expect("url");
        let translator = Translator::bundled(&mc_translator::Locale::english()).expect("tr");
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &translator);
        let folder_row = table.row(1).expect("folder row");
        assert_eq!(folder_row.icon().name, crate::icons::FOLDER_ICON);
        assert_eq!(table.row(0).expect("parent").icon(), crate::icons::FileIcon::PARENT);
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, ThemeKind::MaterialLight);
        let palette = ThemeKind::MaterialLight.palette();
        let theme_cache = ThemeCache::for_palette(&palette);
        let mut icons = IconCache::new();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0));
        ctx.run_ui(egui::RawInput { screen_rect: Some(area), ..Default::default() }, |ui| {
            show_table(
                ui,
                area,
                &mut table,
                &theme_cache,
                palette,
                true,
                &translator,
                &mut icons,
                0,
                None,
                None,
            );
        })
        .drop_without_applying_deltas();
        assert!(icons.texture_len() > 0);
    }

    #[test]
    fn column_at_x__spans__returns_column_or_none() {
        let header = Rect::from_min_size(Pos2::new(10.0, 0.0), vec2(100.0, 20.0));
        let spans = vec![
            ColumnSpan { column: Column::Name, x: 0.0, width: 40.0 },
            ColumnSpan { column: Column::Size, x: 40.0, width: 60.0 },
        ];
        assert_eq!(column_at_x(&spans, header, 15.0), Some(Column::Name));
        assert_eq!(column_at_x(&spans, header, 49.9), Some(Column::Name));
        assert_eq!(column_at_x(&spans, header, 50.0), Some(Column::Size));
        assert_eq!(column_at_x(&spans, header, 55.0), Some(Column::Size));
        assert_eq!(column_at_x(&spans, header, 5.0), None);
        assert_eq!(column_at_x(&spans, header, 115.0), None);
    }

    #[test]
    fn show_table__header_drag__reorders_columns() {
        use egui::{Event, Modifiers, PointerButton};
        use mc_testkit::TempDir;

        use crate::file_table::TableSettings;
        use crate::vfs::Vfs;

        let dir = TempDir::new("gui-table-reorder").expect("temp dir");
        std::fs::write(dir.path().join("note.txt"), b"x").expect("write");
        let vfs = Vfs::new();
        let url = vfs.parse(dir.path().to_str().expect("utf8")).expect("url");
        let translator = Translator::bundled(&mc_translator::Locale::english()).expect("tr");
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &translator);
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, ThemeKind::MaterialLight);
        let palette = ThemeKind::MaterialLight.palette();
        let theme_cache = ThemeCache::for_palette(&palette);
        let mut icons = IconCache::new();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(500.0, 200.0));
        run_table_frame(
            &ctx,
            area,
            &mut table,
            &theme_cache,
            palette,
            &translator,
            &mut icons,
            Vec::new(),
        );
        let visible = table.visible_columns();
        assert!(visible.len() >= 2);
        let first = visible[0];
        let last = *visible.last().expect("column");
        let mut x = 0.0;
        let mut start = None;
        let mut end = None;
        for column in &visible {
            let width = table.column_width(*column);
            if *column == first {
                start = Some(x + width / 2.0);
            }
            if *column == last {
                end = Some(x + width / 2.0);
            }
            x += width;
        }
        let start = Pos2::new(start.expect("start"), TABLE_HEADER_HEIGHT / 2.0);
        let end = Pos2::new(end.expect("end"), TABLE_HEADER_HEIGHT / 2.0);
        let mut frame = |events| {
            run_table_frame(
                &ctx,
                area,
                &mut table,
                &theme_cache,
                palette,
                &translator,
                &mut icons,
                events,
            );
        };
        frame(vec![Event::PointerMoved(start)]);
        frame(vec![Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        frame(vec![Event::PointerMoved(end)]);
        frame(vec![Event::PointerMoved(end)]);
        frame(vec![Event::PointerButton {
            pos: end,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        drop(frame);
        let after = table.visible_columns();
        assert_ne!(after[0], first, "dragged column moved from first position");
        assert!(after.contains(&first));
    }

    #[test]
    fn table_colors_from_theme__custom_theme__uses_theme_values() {
        use crate::theme::SystemColors;
        use crate::theme::ThemeColor;
        use crate::theme::ThemeData;
        use crate::theme::ThemeFont;
        use crate::theme::data::colors;
        let palette = ThemeKind::MaterialLight.palette();
        let system = SystemColors::from_palette(&palette);
        let mut data = ThemeData::new();
        data.set_color(colors::FILE_TABLE_BACKGROUND_COLOR, Some(ThemeColor::rgb(1, 2, 3)));
        data.set_color(colors::FILE_FOREGROUND_COLOR, Some(ThemeColor::rgb(4, 5, 6)));
        data.set_color(
            colors::FILE_TABLE_SELECTED_BACKGROUND_COLOR,
            Some(ThemeColor::rgb(7, 8, 9)),
        );
        data.set_color(colors::FOLDER_FOREGROUND_COLOR, Some(ThemeColor::rgb(10, 11, 12)));
        data.set_color(colors::MARKED_FOREGROUND_COLOR, Some(ThemeColor::rgb(13, 14, 15)));
        let cache = ThemeCache::from_theme(&data, &system);
        let colors = TableColors::from_theme(&cache, palette);
        assert_eq!(colors.row_bg, Color32::from_rgb(1, 2, 3));
        assert_eq!(colors.plain, Color32::from_rgb(4, 5, 6));
        assert_eq!(colors.selected_bg, Color32::from_rgb(7, 8, 9));
        assert_eq!(colors.folder, Color32::from_rgb(10, 11, 12));
        assert_eq!(colors.marked, Color32::from_rgb(13, 14, 15));
        assert_eq!(cache.table_font, ThemeFont::proportional(12));
    }

    #[test]
    fn show_table__row_drag__starts_file_payload() {
        use egui::{Event, Modifiers, PointerButton};
        use mc_testkit::TempDir;

        use crate::file_table::TableSettings;
        use crate::vfs::Vfs;

        let dir = TempDir::new("gui-table-drag").expect("temp dir");
        std::fs::write(dir.path().join("note.txt"), b"x").expect("write");
        let vfs = Vfs::new();
        let url = vfs.parse(dir.path().to_str().expect("utf8")).expect("url");
        let translator = Translator::bundled(&mc_translator::Locale::english()).expect("tr");
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &translator);
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, ThemeKind::MaterialLight);
        let palette = ThemeKind::MaterialLight.palette();
        let theme_cache = ThemeCache::for_palette(&palette);
        let mut icons = IconCache::new();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(500.0, 200.0));
        run_table_frame(
            &ctx,
            area,
            &mut table,
            &theme_cache,
            palette,
            &translator,
            &mut icons,
            Vec::new(),
        );
        let font = theme_cache.table_font.font_id();
        let row_height = table_row_height(&ctx, table.settings().icon_size(), &font);
        let stride = row_height + 4.0;
        let start = Pos2::new(40.0, TABLE_HEADER_HEIGHT + stride + row_height / 2.0);
        let end = Pos2::new(80.0, start.y);
        let mut frame = |events| {
            run_table_frame(
                &ctx,
                area,
                &mut table,
                &theme_cache,
                palette,
                &translator,
                &mut icons,
                events,
            );
        };
        frame(vec![Event::PointerMoved(start)]);
        frame(vec![Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        frame(vec![Event::PointerMoved(end)]);
        drop(frame);
        let payload =
            egui::DragAndDrop::payload::<crate::dnd::DragPayload>(&ctx).expect("row drag payload");
        assert_eq!(payload.files.len(), 1);
        assert_eq!(payload.files[0].name(), "note.txt");
        assert_eq!(payload.context.drag_initiator(), Some(0));
        egui::DragAndDrop::clear_payload(&ctx);
    }
}
