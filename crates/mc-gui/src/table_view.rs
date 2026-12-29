//! Рендер файловой таблицы на `egui`: заголовок, колонки, строки и
//! виртуализация.
//!
//! Рисуются только видимые строки (`ScrollArea::show_rows`), ячейки берутся
//! из кэша [`FileTable`]. Заголовок показывает критерий/направление сортировки,
//! клик по колонке сортирует (повторный — меняет направление), перетаскивание
//! границы меняет ширину. Правая кнопка по заголовку (меню колонок) и
//! клавиатурные действия отложены к 11.6–11.7 (реестр действий).

use egui::{
    Align, Color32, CursorIcon, FontId, Id, Layout, Painter, Pos2, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, vec2,
};

use mc_translator::Translator;

use crate::file_table::{CELL_BORDER_WIDTH, Column, ColumnSpan, FileRow, FileTable, RowCategory};
use crate::theme::Palette;

/// Высота заголовка таблицы в логических пикселях.
pub const TABLE_HEADER_HEIGHT: f32 = 22.0;
/// Высота строки таблицы в логических пикселях.
pub const TABLE_ROW_HEIGHT: f32 = 20.0;
/// Ширина зоны захвата границы колонки.
pub const RESIZE_HANDLE_WIDTH: f32 = 6.0;
/// Размер шрифта ячеек и заголовка (шрифты темы — 11.3/11.9).
pub const TABLE_FONT_SIZE: f32 = 12.0;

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
}

impl TableColors {
    /// Построить цвета таблицы по палитре темы.
    #[must_use]
    pub const fn from_palette(palette: Palette) -> Self {
        let (marked, symlink, hidden, read_only, archive) = if palette.is_dark {
            (
                Color32::from_rgb(0xFF, 0x6B, 0x6B),
                Color32::from_rgb(0x6B, 0x9E, 0xFF),
                Color32::from_rgb(0x98, 0x98, 0x9D),
                Color32::from_rgb(0xD0, 0xA0, 0x50),
                Color32::from_rgb(0x60, 0xC0, 0xD0),
            )
        } else {
            (
                Color32::from_rgb(0xCC, 0x00, 0x00),
                Color32::from_rgb(0x00, 0x00, 0xEE),
                Color32::from_rgb(0x66, 0x66, 0x66),
                Color32::from_rgb(0x80, 0x50, 0x00),
                Color32::from_rgb(0x00, 0x60, 0x80),
            )
        };
        let selected_text = contrast_text(palette.accent);
        Self {
            header_bg: palette.tab_bar_bg,
            header_text: palette.text_weak,
            header_active_text: palette.accent,
            border: palette.border,
            row_bg: palette.panel_bg,
            alternate_row_bg: palette.panel_alt_bg,
            selected_bg: palette.accent,
            selected_inactive_bg: palette.tab_active_bg,
            selected_text,
            selected_inactive_text: palette.text,
            selected_outline: palette.accent,
            folder: palette.text,
            marked,
            symlink,
            hidden,
            read_only,
            archive,
            plain: palette.text,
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

/// Контрастный цвет текста на фоне `background` (чёрный/белый).
const fn contrast_text(background: Color32) -> Color32 {
    let [red, green, blue, _] = background.to_array();
    let luminance = 299_u32 * red as u32 + 587_u32 * green as u32 + 114_u32 * blue as u32;
    if luminance > 140_000 { Color32::BLACK } else { Color32::WHITE }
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

#[derive(Debug, Clone, Copy)]
enum RowAction {
    Select(usize),
    ToggleMark(usize),
    MarkRange(usize),
}

/// Нарисовать таблицу в прямоугольнике `rect`.
///
/// `salt` различает левую и правую панели (идентификаторы строк/заголовков).
pub fn show_table(
    ui: &mut Ui,
    rect: Rect,
    table: &mut FileTable,
    palette: Palette,
    active: bool,
    translator: &Translator,
    salt: usize,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        table.set_last_visible_rows(None);
        return;
    }
    let colors = TableColors::from_palette(palette);
    let header_height = TABLE_HEADER_HEIGHT.min(rect.height());
    let header_rect = Rect::from_min_size(rect.min, vec2(rect.width(), header_height));
    let body_rect = Rect::from_min_max(Pos2::new(rect.min.x, header_rect.max.y), rect.max);
    let mut spans = table.layout_columns(rect.width());

    ui.painter().rect_filled(header_rect, 0.0, colors.header_bg);
    ui.painter().line_segment(
        [header_rect.left_bottom(), header_rect.right_bottom()],
        Stroke::new(1.0, colors.border),
    );

    let mut pending_sort = None;
    let mut pending_resize = None;
    let sort_info = table.sort_info();
    for span in &spans {
        let column = span.column;
        let cell = Rect::from_min_size(
            Pos2::new(header_rect.min.x + span.x, header_rect.min.y),
            vec2(span.width, header_rect.height()),
        );
        let click_rect = Rect::from_min_max(
            cell.min,
            Pos2::new((cell.max.x - RESIZE_HANDLE_WIDTH / 2.0).max(cell.min.x), cell.max.y),
        );
        let response = ui.interact(
            click_rect,
            Id::unique(("mc-table-header", salt, column.index())),
            Sense::click(),
        );
        if response.hovered() {
            ui.painter().rect_filled(cell, 0.0, palette.tab_active_bg);
        }
        let active_sort = sort_info.criterion() == column;
        let label = column.label(translator);
        let text = match active_sort {
            true if sort_info.ascending() => format!("{label} ▲"),
            true => format!("{label} ▼"),
            false => label,
        };
        let font = FontId::proportional(TABLE_FONT_SIZE);
        let color = colors.header_foreground(active_sort && active);
        let max_width = 2.0_f32.mul_add(-CELL_BORDER_WIDTH, cell.width()).max(0.0);
        let fitted = if text_width(ui, &text, &font) > max_width {
            truncate_middle(&text, |candidate| text_width(ui, candidate, &font) <= max_width)
        } else {
            text
        };
        let galley = ui.painter().layout_no_wrap(fitted, font, color);
        let pos =
            Pos2::new(cell.min.x + CELL_BORDER_WIDTH, cell.center().y - galley.size().y / 2.0);
        let painter = ui.painter().with_clip_rect(cell.intersect(header_rect));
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
        if handle.hovered() || handle.dragged() {
            ui.painter().line_segment(
                [cell.right_top(), cell.right_bottom()],
                Stroke::new(1.0, palette.accent),
            );
        }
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
    }

    if let Some(column) = pending_sort {
        table.sort_by_column(column);
    }
    if let Some((column, delta)) = pending_resize {
        table.set_auto_size_columns(false);
        let width = table.column_width(column) + delta;
        table.set_column_width(column, width);
    }
    if pending_sort.is_some() || pending_resize.is_some() {
        spans = table.layout_columns(rect.width());
    }

    if let Some(error) = table.error().map(str::to_owned) {
        table.set_last_visible_rows(None);
        let painter = ui.painter().with_clip_rect(body_rect);
        let font = FontId::proportional(TABLE_FONT_SIZE);
        let galley = painter.layout_no_wrap(error, font, colors.plain);
        let pos = Pos2::new(
            body_rect.center().x - galley.size().x / 2.0,
            body_rect.center().y - galley.size().y / 2.0,
        );
        painter.galley(pos, galley, colors.plain);
        return;
    }

    let mut seen_range = None;
    let row_width = rect.width().max(1.0);
    let row_height = TABLE_ROW_HEIGHT;
    let actions = ui
        .scope_builder(
            UiBuilder::new().max_rect(body_rect).layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(body_rect);
                let table_ref = &*table;
                ScrollArea::vertical()
                    .id_salt(("mc-table-scroll", salt))
                    .auto_shrink([false, false])
                    .show_rows(ui, row_height, table_ref.row_count(), |ui, range| {
                        let mut actions = Vec::new();
                        for row_index in range.clone() {
                            let Some(row) = table_ref.row(row_index) else {
                                continue;
                            };
                            let (row_rect, response) =
                                ui.allocate_exact_size(vec2(row_width, row_height), Sense::click());
                            paint_row(
                                ui, table_ref, row, row_index, row_rect, &spans, body_rect,
                                &colors, active,
                            );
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
                        }
                        seen_range = Some(range);
                        actions
                    })
                    .inner
            },
        )
        .inner;
    table.set_last_visible_rows(seen_range);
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
) {
    let selected = row_index == table.selected_row();
    let background = if selected {
        if active { colors.selected_bg } else { colors.selected_inactive_bg }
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
    let foreground = colors.foreground(category, selected && active);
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
            paint_icon(&cell_painter, cell_rect, row, foreground);
        } else {
            paint_cell_text(
                &cell_painter,
                cell_rect,
                row.cell_text(span.column),
                span.column,
                foreground,
            );
        }
    }
}

fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE).size().x
}

fn paint_cell_text(painter: &Painter, rect: Rect, text: &str, column: Column, color: Color32) {
    if text.is_empty() {
        return;
    }
    let max_width = 2.0_f32.mul_add(-CELL_BORDER_WIDTH, rect.width()).max(0.0);
    if max_width <= 0.0 {
        return;
    }
    let font = FontId::proportional(TABLE_FONT_SIZE);
    let mut galley = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if galley.size().x > max_width {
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
}

fn paint_icon(painter: &Painter, rect: Rect, row: &FileRow, color: Color32) {
    let center = rect.center();
    let size = 10.0_f32;
    let icon = Rect::from_center_size(center, vec2(size, size));
    if row.is_directory() {
        let tab =
            Rect::from_min_size(Pos2::new(icon.min.x, icon.min.y - 1.5), vec2(size * 0.45, 2.5));
        painter.rect_filled(tab, 0.5, color);
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(icon.min.x, icon.min.y), vec2(size, size - 1.5)),
            1.0,
            color,
        );
    } else if row.is_symlink() {
        painter.rect_stroke(icon, 1.0, Stroke::new(1.0, color), StrokeKind::Inside);
        painter.line_segment(
            [icon.left_bottom() + vec2(2.0, -2.0), icon.right_top() + vec2(-2.0, 2.0)],
            Stroke::new(1.5, color),
        );
    } else {
        painter.rect_stroke(icon, 1.0, Stroke::new(1.0, color), StrokeKind::Inside);
        painter.line_segment(
            [
                Pos2::new(icon.min.x + 2.0, icon.center().y),
                Pos2::new(icon.max.x - 2.0, icon.center().y),
            ],
            Stroke::new(1.0, color),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeKind;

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
    fn table_colors__from_palette__light_and_dark_categories() {
        let light = TableColors::from_palette(ThemeKind::MaterialLight.palette());
        assert_eq!(light.selected_bg, ThemeKind::MaterialLight.palette().accent);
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

        let dark = TableColors::from_palette(ThemeKind::MaterialDark.palette());
        assert_eq!(dark.selected_text, Color32::BLACK);
        assert_ne!(dark.marked, light.marked);
        assert_ne!(dark.symlink, light.symlink);
        assert_ne!(dark.hidden, light.hidden);
        assert_ne!(dark.read_only, light.read_only);
        assert_ne!(dark.archive, light.archive);
    }

    #[test]
    fn show_table__empty_rect_and_error__paint_without_panics() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, ThemeKind::MaterialLight);
        let palette = ThemeKind::MaterialLight.palette();
        let translator = Translator::bundled(&mc_translator::Locale::english()).expect("tr");
        let mut table = FileTable::new(crate::file_table::TableSettings::default());
        let area = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0));
        let mut ran = false;
        ctx.run_ui(egui::RawInput { screen_rect: Some(area), ..Default::default() }, |ui| {
            show_table(
                ui,
                Rect::from_min_size(Pos2::ZERO, vec2(0.0, 0.0)),
                &mut table,
                palette,
                true,
                &translator,
                0,
            );
            show_table(ui, area, &mut table, palette, true, &translator, 0);
            ran = true;
        })
        .drop_without_applying_deltas();
        assert!(ran);
        assert!(table.last_visible_rows().is_some());
    }
}
