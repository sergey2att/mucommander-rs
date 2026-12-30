//! Модель темы (`ThemeData`, `Theme`, `ThemeCache` из `ui/theme/*` Java-оригинала).
//!
//! Порт идентификаторов цветов/шрифтов, значений по умолчанию (аналог
//! системных цветов `UIManager`, выведенных из базовой палитры каркаса),
//! сравнения/клонирования данных и кэша производных цветов таблицы.

use egui::Color32;

use crate::theme::Palette;

/// Число известных шрифтов (`ThemeData.FONT_COUNT`).
pub const FONT_COUNT: usize = 8;
/// Число известных цветов (`ThemeData.COLOR_COUNT`).
pub const COLOR_COUNT: usize = 72;

/// Идентификаторы шрифтов темы (`ThemeData.*_FONT`).
pub mod fonts {
    /// Шрифт панелей (`FILE_TABLE_FONT`).
    pub const FILE_TABLE_FONT: usize = 0;
    /// Шрифт терминала (`TERMINAL_FONT`).
    pub const TERMINAL_FONT: usize = 1;
    /// Шрифт редактора/просмотрщика (`EDITOR_FONT`).
    pub const EDITOR_FONT: usize = 2;
    /// Шрифт адресной строки (`LOCATION_BAR_FONT`).
    pub const LOCATION_BAR_FONT: usize = 3;
    /// Шрифт статус-бара (`STATUS_BAR_FONT`).
    pub const STATUS_BAR_FONT: usize = 5;
    /// Шрифт заголовка быстрого списка (`QUICK_LIST_HEADER_FONT`).
    pub const QUICK_LIST_HEADER_FONT: usize = 6;
    /// Шрифт пункта быстрого списка (`QUICK_LIST_ITEM_FONT`).
    pub const QUICK_LIST_ITEM_FONT: usize = 7;
}

/// Идентификаторы цветов темы (`ThemeData.*_COLOR`).
pub mod colors {
    /// Рамка панелей (`FILE_TABLE_BORDER_COLOR`).
    pub const FILE_TABLE_BORDER_COLOR: usize = 0;
    /// Фон панелей (`FILE_TABLE_BACKGROUND_COLOR`).
    pub const FILE_TABLE_BACKGROUND_COLOR: usize = 1;
    /// Чередующийся фон панелей (`FILE_TABLE_ALTERNATE_BACKGROUND_COLOR`).
    pub const FILE_TABLE_ALTERNATE_BACKGROUND_COLOR: usize = 2;
    /// Фон неактивной панели (`FILE_TABLE_INACTIVE_BACKGROUND_COLOR`).
    pub const FILE_TABLE_INACTIVE_BACKGROUND_COLOR: usize = 3;
    /// Чередующийся фон неактивной панели (`FILE_TABLE_INACTIVE_ALTERNATE_BACKGROUND_COLOR`).
    pub const FILE_TABLE_INACTIVE_ALTERNATE_BACKGROUND_COLOR: usize = 4;
    /// Фон несовпавшей строки (`FILE_TABLE_UNMATCHED_BACKGROUND_COLOR`).
    pub const FILE_TABLE_UNMATCHED_BACKGROUND_COLOR: usize = 5;
    /// Текст несовпавшей строки (`FILE_TABLE_UNMATCHED_FOREGROUND_COLOR`).
    pub const FILE_TABLE_UNMATCHED_FOREGROUND_COLOR: usize = 6;
    /// Фон выбранной строки (`FILE_TABLE_SELECTED_BACKGROUND_COLOR`).
    pub const FILE_TABLE_SELECTED_BACKGROUND_COLOR: usize = 7;
    /// Фон выбранной строки неактивной панели (`FILE_TABLE_INACTIVE_SELECTED_BACKGROUND_COLOR`).
    pub const FILE_TABLE_INACTIVE_SELECTED_BACKGROUND_COLOR: usize = 8;
    /// Текст скрытого файла (`HIDDEN_FILE_FOREGROUND_COLOR`).
    pub const HIDDEN_FILE_FOREGROUND_COLOR: usize = 9;
    /// Текст скрытого файла неактивной панели (`HIDDEN_FILE_INACTIVE_FOREGROUND_COLOR`).
    pub const HIDDEN_FILE_INACTIVE_FOREGROUND_COLOR: usize = 10;
    /// Текст выбранного скрытого файла (`HIDDEN_FILE_SELECTED_FOREGROUND_COLOR`).
    pub const HIDDEN_FILE_SELECTED_FOREGROUND_COLOR: usize = 11;
    /// Текст выбранного скрытого файла неактивной панели
    /// (`HIDDEN_FILE_INACTIVE_SELECTED_FOREGROUND_COLOR`).
    pub const HIDDEN_FILE_INACTIVE_SELECTED_FOREGROUND_COLOR: usize = 12;
    /// Текст каталога (`FOLDER_FOREGROUND_COLOR`).
    pub const FOLDER_FOREGROUND_COLOR: usize = 13;
    /// Текст каталога неактивной панели (`FOLDER_INACTIVE_FOREGROUND_COLOR`).
    pub const FOLDER_INACTIVE_FOREGROUND_COLOR: usize = 14;
    /// Текст выбранного каталога (`FOLDER_SELECTED_FOREGROUND_COLOR`).
    pub const FOLDER_SELECTED_FOREGROUND_COLOR: usize = 15;
    /// Текст выбранного каталога неактивной панели
    /// (`FOLDER_INACTIVE_SELECTED_FOREGROUND_COLOR`).
    pub const FOLDER_INACTIVE_SELECTED_FOREGROUND_COLOR: usize = 16;
    /// Текст архива (`ARCHIVE_FOREGROUND_COLOR`).
    pub const ARCHIVE_FOREGROUND_COLOR: usize = 17;
    /// Текст архива неактивной панели (`ARCHIVE_INACTIVE_FOREGROUND_COLOR`).
    pub const ARCHIVE_INACTIVE_FOREGROUND_COLOR: usize = 18;
    /// Текст выбранного архива (`ARCHIVE_SELECTED_FOREGROUND_COLOR`).
    pub const ARCHIVE_SELECTED_FOREGROUND_COLOR: usize = 19;
    /// Текст выбранного архива неактивной панели
    /// (`ARCHIVE_INACTIVE_SELECTED_FOREGROUND_COLOR`).
    pub const ARCHIVE_INACTIVE_SELECTED_FOREGROUND_COLOR: usize = 20;
    /// Текст символической ссылки (`SYMLINK_FOREGROUND_COLOR`).
    pub const SYMLINK_FOREGROUND_COLOR: usize = 21;
    /// Текст символической ссылки неактивной панели
    /// (`SYMLINK_INACTIVE_FOREGROUND_COLOR`).
    pub const SYMLINK_INACTIVE_FOREGROUND_COLOR: usize = 22;
    /// Текст выбранной символической ссылки (`SYMLINK_SELECTED_FOREGROUND_COLOR`).
    pub const SYMLINK_SELECTED_FOREGROUND_COLOR: usize = 23;
    /// Текст выбранной символической ссылки неактивной панели
    /// (`SYMLINK_INACTIVE_SELECTED_FOREGROUND_COLOR`).
    pub const SYMLINK_INACTIVE_SELECTED_FOREGROUND_COLOR: usize = 24;
    /// Текст отмеченного файла (`MARKED_FOREGROUND_COLOR`).
    pub const MARKED_FOREGROUND_COLOR: usize = 25;
    /// Текст отмеченного файла неактивной панели (`MARKED_INACTIVE_FOREGROUND_COLOR`).
    pub const MARKED_INACTIVE_FOREGROUND_COLOR: usize = 26;
    /// Текст выбранного отмеченного файла (`MARKED_SELECTED_FOREGROUND_COLOR`).
    pub const MARKED_SELECTED_FOREGROUND_COLOR: usize = 27;
    /// Текст выбранного отмеченного файла неактивной панели
    /// (`MARKED_INACTIVE_SELECTED_FOREGROUND_COLOR`).
    pub const MARKED_INACTIVE_SELECTED_FOREGROUND_COLOR: usize = 28;
    /// Текст обычного файла (`FILE_FOREGROUND_COLOR`).
    pub const FILE_FOREGROUND_COLOR: usize = 29;
    /// Текст обычного файла неактивной панели (`FILE_INACTIVE_FOREGROUND_COLOR`).
    pub const FILE_INACTIVE_FOREGROUND_COLOR: usize = 30;
    /// Текст выбранного обычного файла (`FILE_SELECTED_FOREGROUND_COLOR`).
    pub const FILE_SELECTED_FOREGROUND_COLOR: usize = 31;
    /// Текст выбранного обычного файла неактивной панели
    /// (`FILE_INACTIVE_SELECTED_FOREGROUND_COLOR`).
    pub const FILE_INACTIVE_SELECTED_FOREGROUND_COLOR: usize = 32;
    /// Текст вывода терминала (`TERMINAL_FOREGROUND_COLOR`).
    pub const TERMINAL_FOREGROUND_COLOR: usize = 33;
    /// Фон вывода терминала (`TERMINAL_BACKGROUND_COLOR`).
    pub const TERMINAL_BACKGROUND_COLOR: usize = 34;
    /// Текст выбранного вывода терминала (`TERMINAL_SELECTED_FOREGROUND_COLOR`).
    pub const TERMINAL_SELECTED_FOREGROUND_COLOR: usize = 35;
    /// Фон выбранного вывода терминала (`TERMINAL_SELECTED_BACKGROUND_COLOR`).
    pub const TERMINAL_SELECTED_BACKGROUND_COLOR: usize = 36;
    /// Текст редактора (`EDITOR_FOREGROUND_COLOR`).
    pub const EDITOR_FOREGROUND_COLOR: usize = 41;
    /// Фон редактора (`EDITOR_BACKGROUND_COLOR`).
    pub const EDITOR_BACKGROUND_COLOR: usize = 42;
    /// Текст выбранного текста редактора (`EDITOR_SELECTED_FOREGROUND_COLOR`).
    pub const EDITOR_SELECTED_FOREGROUND_COLOR: usize = 43;
    /// Фон выбранного текста редактора (`EDITOR_SELECTED_BACKGROUND_COLOR`).
    pub const EDITOR_SELECTED_BACKGROUND_COLOR: usize = 44;
    /// Текст адресной строки (`LOCATION_BAR_FOREGROUND_COLOR`).
    pub const LOCATION_BAR_FOREGROUND_COLOR: usize = 45;
    /// Фон адресной строки (`LOCATION_BAR_BACKGROUND_COLOR`).
    pub const LOCATION_BAR_BACKGROUND_COLOR: usize = 46;
    /// Текст выбранного текста адресной строки
    /// (`LOCATION_BAR_SELECTED_FOREGROUND_COLOR`).
    pub const LOCATION_BAR_SELECTED_FOREGROUND_COLOR: usize = 47;
    /// Фон выбранного текста адресной строки (`LOCATION_BAR_SELECTED_BACKGROUND_COLOR`).
    pub const LOCATION_BAR_SELECTED_BACKGROUND_COLOR: usize = 48;
    /// Фон прогресса в адресной строке (`LOCATION_BAR_PROGRESS_COLOR`).
    pub const LOCATION_BAR_PROGRESS_COLOR: usize = 49;
    /// Текст статус-бара (`STATUS_BAR_FOREGROUND_COLOR`).
    pub const STATUS_BAR_FOREGROUND_COLOR: usize = 50;
    /// Фон статус-бара (`STATUS_BAR_BACKGROUND_COLOR`).
    pub const STATUS_BAR_BACKGROUND_COLOR: usize = 51;
    /// Рамка статус-бара (`STATUS_BAR_BORDER_COLOR`).
    pub const STATUS_BAR_BORDER_COLOR: usize = 52;
    /// Индикатор достатка места (`STATUS_BAR_OK_COLOR`).
    pub const STATUS_BAR_OK_COLOR: usize = 53;
    /// Индикатор среднего количества места (`STATUS_BAR_WARNING_COLOR`).
    pub const STATUS_BAR_WARNING_COLOR: usize = 54;
    /// Индикатор нехватки места (`STATUS_BAR_CRITICAL_COLOR`).
    pub const STATUS_BAR_CRITICAL_COLOR: usize = 55;
    /// Рамка неактивной панели (`FILE_TABLE_INACTIVE_BORDER_COLOR`).
    pub const FILE_TABLE_INACTIVE_BORDER_COLOR: usize = 56;
    /// Обводка выбранной строки (`FILE_TABLE_SELECTED_OUTLINE_COLOR`).
    pub const FILE_TABLE_SELECTED_OUTLINE_COLOR: usize = 57;
    /// Обводка выбранной строки неактивной панели
    /// (`FILE_TABLE_INACTIVE_SELECTED_OUTLINE_COLOR`).
    pub const FILE_TABLE_INACTIVE_SELECTED_OUTLINE_COLOR: usize = 58;
    /// Вторичный фон выбранной строки (`FILE_TABLE_SELECTED_SECONDARY_BACKGROUND_COLOR`).
    pub const FILE_TABLE_SELECTED_SECONDARY_BACKGROUND_COLOR: usize = 59;
    /// Вторичный фон выбранной строки неактивной панели
    /// (`FILE_TABLE_INACTIVE_SELECTED_SECONDARY_BACKGROUND_COLOR`).
    pub const FILE_TABLE_INACTIVE_SELECTED_SECONDARY_BACKGROUND_COLOR: usize = 60;
    /// Фон заголовка быстрого списка (`QUICK_LIST_HEADER_BACKGROUND_COLOR`).
    pub const QUICK_LIST_HEADER_BACKGROUND_COLOR: usize = 61;
    /// Вторичный фон заголовка быстрого списка
    /// (`QUICK_LIST_HEADER_SECONDARY_BACKGROUND_COLOR`).
    pub const QUICK_LIST_HEADER_SECONDARY_BACKGROUND_COLOR: usize = 62;
    /// Текст заголовка быстрого списка (`QUICK_LIST_HEADER_FOREGROUND_COLOR`).
    pub const QUICK_LIST_HEADER_FOREGROUND_COLOR: usize = 63;
    /// Фон пункта быстрого списка (`QUICK_LIST_ITEM_BACKGROUND_COLOR`).
    pub const QUICK_LIST_ITEM_BACKGROUND_COLOR: usize = 64;
    /// Текст пункта быстрого списка (`QUICK_LIST_ITEM_FOREGROUND_COLOR`).
    pub const QUICK_LIST_ITEM_FOREGROUND_COLOR: usize = 65;
    /// Фон выбранного пункта быстрого списка
    /// (`QUICK_LIST_SELECTED_ITEM_BACKGROUND_COLOR`).
    pub const QUICK_LIST_SELECTED_ITEM_BACKGROUND_COLOR: usize = 66;
    /// Текст выбранного пункта быстрого списка
    /// (`QUICK_LIST_SELECTED_ITEM_FOREGROUND_COLOR`).
    pub const QUICK_LIST_SELECTED_ITEM_FOREGROUND_COLOR: usize = 67;
    /// Текст файла только для чтения (`READ_ONLY_FOREGROUND_COLOR`).
    pub const READ_ONLY_FOREGROUND_COLOR: usize = 68;
    /// Текст файла только для чтения неактивной панели
    /// (`READ_ONLY_INACTIVE_FOREGROUND_COLOR`).
    pub const READ_ONLY_INACTIVE_FOREGROUND_COLOR: usize = 69;
    /// Текст выбранного файла только для чтения
    /// (`READ_ONLY_SELECTED_FOREGROUND_COLOR`).
    pub const READ_ONLY_SELECTED_FOREGROUND_COLOR: usize = 70;
    /// Текст выбранного файла только для чтения неактивной панели
    /// (`READ_ONLY_INACTIVE_SELECTED_FOREGROUND_COLOR`).
    pub const READ_ONLY_INACTIVE_SELECTED_FOREGROUND_COLOR: usize = 71;
}

/// Цвет темы в формате `java.awt.Color`: RGBA без предумножения.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ThemeColor {
    /// Красный канал.
    pub r: u8,
    /// Зелёный канал.
    pub g: u8,
    /// Синий канал.
    pub b: u8,
    /// Альфа-канал (255 — непрозрачный).
    pub a: u8,
}

impl ThemeColor {
    /// Белый (`Color.WHITE`).
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    /// Чёрный (`Color.BLACK`).
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    /// Красный (`Color.RED`).
    pub const RED: Self = Self::rgb(255, 0, 0);
    /// Серый (`Color.GRAY`).
    pub const GRAY: Self = Self::rgb(128, 128, 128);
    /// Светло-серый (`Color.LIGHT_GRAY`).
    pub const LIGHT_GRAY: Self = Self::rgb(192, 192, 192);

    /// Непрозрачный цвет из компонентов.
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Цвет с альфой.
    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Копия цвета с другой альфой.
    #[must_use]
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Затемнённый цвет (`Color.darker`: каждый канал умножается на 0.7).
    #[must_use]
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn darker(self) -> Self {
        const FACTOR: f32 = 0.7;
        let scale = |value: u8| ((f32::from(value) * FACTOR) as u8).min(value);
        Self::rgba(scale(self.r), scale(self.g), scale(self.b), self.a)
    }

    /// Преобразовать в `egui::Color32`.
    #[must_use]
    pub fn to_color32(self) -> Color32 {
        Color32::from_rgba_unmultiplied(self.r, self.g, self.b, self.a)
    }

    /// Разобрать цвет из значения `color` темы (`RRGGBB` или `AARRGGBB`) и
    /// необязательного атрибута `alpha`.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при нечисловом значении канала/альфы.
    pub fn parse_hex(color: &str, alpha: Option<&str>) -> Result<Self, ThemeError> {
        let value = u32::from_str_radix(color.trim(), 16)
            .map_err(|_| ThemeError::Parse(format!("invalid color: {color}")))?;
        let alpha = match alpha {
            Some(text) => Some(
                u8::from_str_radix(text.trim(), 16)
                    .map_err(|_| ThemeError::Parse(format!("invalid alpha: {text}")))?,
            ),
            None => None,
        };
        let combined = match alpha {
            Some(alpha) => value | (u32::from(alpha) << 24),
            None if value > 0x00FF_FFFF => value,
            None => value | 0xFF00_0000,
        };
        Ok(Self::rgba(
            ((combined >> 16) & 0xFF) as u8,
            ((combined >> 8) & 0xFF) as u8,
            (combined & 0xFF) as u8,
            ((combined >> 24) & 0xFF) as u8,
        ))
    }

    /// Шестнадцатеричная запись `rrggbb` (как `ThemeWriter.getColorAttributes`).
    #[must_use]
    pub fn to_hex(self) -> String {
        format!("{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// Шестнадцатеричная запись альфы `aa`.
    #[must_use]
    pub fn alpha_hex(self) -> String {
        format!("{:02x}", self.a)
    }
}

/// Шрифт темы (`java.awt.Font` в XML-представлении).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeFont {
    /// Семейство шрифта (для доступных семейств — `Inter` или `Hack`).
    pub family: String,
    /// Размер в пунктах.
    pub size: u16,
    /// Жирное начертание.
    pub bold: bool,
    /// Курсивное начертание.
    pub italic: bool,
}

impl ThemeFont {
    /// Шрифт по умолчанию: Inter 12 pt (аналог системного `Dialog 12`).
    #[must_use]
    pub fn proportional(size: u16) -> Self {
        Self { family: "Inter".to_owned(), size, bold: false, italic: false }
    }

    /// Моноширинный шрифт Hack заданного размера.
    #[must_use]
    pub fn monospace(size: u16) -> Self {
        Self { family: "Hack".to_owned(), size, bold: false, italic: false }
    }

    /// Моноширинный ли шрифт.
    #[must_use]
    pub fn is_monospace(&self) -> bool {
        self.family.eq_ignore_ascii_case("Hack")
            || self.family.to_ascii_lowercase().contains("mono")
    }

    /// `FontId` для `egui`.
    ///
    /// Жирное/курсивное начертания хранятся для паритета XML, но `egui`
    /// использует один зарегистрированный наклон/вес семейства (Inter
    /// Regular/Hack) — см. `docs/BACKLOG.md`.
    #[must_use]
    pub fn font_id(&self) -> egui::FontId {
        let family = if self.is_monospace() {
            egui::FontFamily::Monospace
        } else {
            egui::FontFamily::Proportional
        };
        egui::FontId::new(f32::from(self.size), family)
    }

    /// Строковое описание для отладки/подсказок.
    #[must_use]
    pub fn label(&self) -> String {
        format!("{} {} pt", self.family, self.size)
    }
}

/// Системные цвета по умолчанию — аналог `UIManager`-умолчаний Java,
/// выведенных из базовой палитры каркаса (`ThemeKind::palette`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemColors {
    /// Основной текст (`Table.foreground`/`TextArea.foreground`).
    pub foreground: ThemeColor,
    /// Основной фон (`Table.background`/`TextArea.background`).
    pub background: ThemeColor,
    /// Текст выделения (`Table.selectionForeground`).
    pub selection_foreground: ThemeColor,
    /// Фон выделения (`Table.selectionBackground`).
    pub selection_background: ThemeColor,
    /// Текст заголовка внутреннего окна (`MenuHeader.foreground`).
    pub menu_header_foreground: ThemeColor,
    /// Фон заголовка внутреннего окна (`MenuHeader.background`).
    pub menu_header_background: ThemeColor,
    /// Фон статус-бара по умолчанию (из базовой палитры, чтобы тёмная тема
    /// не получала светлую полосу `0xD5D5D5`).
    pub status_bar_background: ThemeColor,
}

impl SystemColors {
    /// Построить системные цвета по палитре каркаса.
    #[must_use]
    pub fn from_palette(palette: &Palette) -> Self {
        Self {
            foreground: ThemeColor::from_color32(palette.text),
            background: ThemeColor::from_color32(palette.panel_bg),
            selection_foreground: if contrast_is_white(palette.accent) {
                ThemeColor::WHITE
            } else {
                ThemeColor::BLACK
            },
            selection_background: ThemeColor::from_color32(palette.accent),
            menu_header_foreground: ThemeColor::from_color32(palette.text),
            menu_header_background: ThemeColor::from_color32(palette.tab_bar_bg),
            status_bar_background: ThemeColor::from_color32(palette.status_bar_bg),
        }
    }
}

impl ThemeColor {
    /// Обратное преобразование из `Color32` (для непрозрачных цветов палитры).
    #[must_use]
    pub const fn from_color32(color: Color32) -> Self {
        let [r, g, b, a] = color.to_array();
        Self { r, g, b, a }
    }
}

/// Тёмный ли фон (для выбора контрастного текста выделения).
fn contrast_is_white(background: Color32) -> bool {
    let [red, green, blue, _] = background.to_array();
    let luminance = 299_u32 * u32::from(red) + 587_u32 * u32::from(green) + 114 * u32::from(blue);
    luminance <= 140_000
}

/// Значение по умолчанию для цвета `id` при заданных системных цветах
/// (порт статического блока `ThemeData`).
#[must_use]
#[allow(clippy::wildcard_imports, clippy::match_same_arms)]
pub fn default_color(id: usize, system: &SystemColors) -> ThemeColor {
    use colors::*;
    let table_foreground = system.foreground;
    let table_background = system.background;
    let table_selected_foreground = system.selection_foreground;
    let table_selected_background = system.selection_background;
    let table_unmatched_foreground = table_foreground.darker();
    let table_unmatched_background = table_background.darker();
    let text_field_progress = table_selected_background.with_alpha(64);
    let status_bar_bg = system.status_bar_background;
    let status_bar_ok = ThemeColor::rgb(0x70, 0xEC, 0x2B);
    let status_bar_warning = ThemeColor::rgb(0xFF, 0x7F, 0x00);
    let red = ThemeColor::RED;
    let gray = ThemeColor::GRAY;

    match id {
        FILE_TABLE_BORDER_COLOR | FILE_TABLE_INACTIVE_BORDER_COLOR | STATUS_BAR_BORDER_COLOR => {
            gray
        }
        FILE_TABLE_BACKGROUND_COLOR
        | FILE_TABLE_INACTIVE_BACKGROUND_COLOR
        | FILE_TABLE_ALTERNATE_BACKGROUND_COLOR
        | FILE_TABLE_INACTIVE_ALTERNATE_BACKGROUND_COLOR => table_background,
        FILE_TABLE_UNMATCHED_BACKGROUND_COLOR => table_unmatched_background,
        FILE_TABLE_UNMATCHED_FOREGROUND_COLOR => table_unmatched_foreground,
        FILE_TABLE_SELECTED_BACKGROUND_COLOR
        | FILE_TABLE_INACTIVE_SELECTED_BACKGROUND_COLOR
        | FILE_TABLE_SELECTED_SECONDARY_BACKGROUND_COLOR
        | FILE_TABLE_SELECTED_OUTLINE_COLOR
        | FILE_TABLE_INACTIVE_SELECTED_SECONDARY_BACKGROUND_COLOR
        | FILE_TABLE_INACTIVE_SELECTED_OUTLINE_COLOR => table_selected_background,
        HIDDEN_FILE_FOREGROUND_COLOR | HIDDEN_FILE_INACTIVE_FOREGROUND_COLOR => gray,
        HIDDEN_FILE_SELECTED_FOREGROUND_COLOR | HIDDEN_FILE_INACTIVE_SELECTED_FOREGROUND_COLOR => {
            table_selected_foreground
        }
        FOLDER_FOREGROUND_COLOR
        | FOLDER_INACTIVE_FOREGROUND_COLOR
        | ARCHIVE_FOREGROUND_COLOR
        | ARCHIVE_INACTIVE_FOREGROUND_COLOR
        | SYMLINK_FOREGROUND_COLOR
        | SYMLINK_INACTIVE_FOREGROUND_COLOR
        | FILE_FOREGROUND_COLOR
        | FILE_INACTIVE_FOREGROUND_COLOR
        | READ_ONLY_FOREGROUND_COLOR
        | READ_ONLY_INACTIVE_FOREGROUND_COLOR => table_foreground,
        FOLDER_SELECTED_FOREGROUND_COLOR
        | FOLDER_INACTIVE_SELECTED_FOREGROUND_COLOR
        | ARCHIVE_SELECTED_FOREGROUND_COLOR
        | ARCHIVE_INACTIVE_SELECTED_FOREGROUND_COLOR
        | SYMLINK_SELECTED_FOREGROUND_COLOR
        | SYMLINK_INACTIVE_SELECTED_FOREGROUND_COLOR
        | FILE_SELECTED_FOREGROUND_COLOR
        | FILE_INACTIVE_SELECTED_FOREGROUND_COLOR
        | READ_ONLY_SELECTED_FOREGROUND_COLOR
        | READ_ONLY_INACTIVE_SELECTED_FOREGROUND_COLOR => table_selected_foreground,
        MARKED_FOREGROUND_COLOR
        | MARKED_INACTIVE_FOREGROUND_COLOR
        | MARKED_SELECTED_FOREGROUND_COLOR
        | MARKED_INACTIVE_SELECTED_FOREGROUND_COLOR => red,
        TERMINAL_FOREGROUND_COLOR | EDITOR_FOREGROUND_COLOR => table_foreground,
        TERMINAL_BACKGROUND_COLOR | EDITOR_BACKGROUND_COLOR => table_background,
        TERMINAL_SELECTED_FOREGROUND_COLOR | EDITOR_SELECTED_FOREGROUND_COLOR => {
            table_selected_foreground
        }
        TERMINAL_SELECTED_BACKGROUND_COLOR | EDITOR_SELECTED_BACKGROUND_COLOR => {
            table_selected_background
        }
        LOCATION_BAR_FOREGROUND_COLOR => table_foreground,
        LOCATION_BAR_BACKGROUND_COLOR => table_background,
        LOCATION_BAR_SELECTED_FOREGROUND_COLOR => table_selected_foreground,
        LOCATION_BAR_SELECTED_BACKGROUND_COLOR => table_selected_background,
        LOCATION_BAR_PROGRESS_COLOR => text_field_progress,
        STATUS_BAR_FOREGROUND_COLOR => table_foreground,
        STATUS_BAR_BACKGROUND_COLOR => status_bar_bg,
        STATUS_BAR_OK_COLOR => status_bar_ok,
        STATUS_BAR_WARNING_COLOR => status_bar_warning,
        STATUS_BAR_CRITICAL_COLOR => red,
        QUICK_LIST_HEADER_BACKGROUND_COLOR | QUICK_LIST_HEADER_SECONDARY_BACKGROUND_COLOR => {
            system.menu_header_background
        }
        QUICK_LIST_HEADER_FOREGROUND_COLOR => system.menu_header_foreground,
        QUICK_LIST_ITEM_BACKGROUND_COLOR => table_background,
        QUICK_LIST_ITEM_FOREGROUND_COLOR => table_foreground,
        QUICK_LIST_SELECTED_ITEM_BACKGROUND_COLOR => table_selected_background,
        QUICK_LIST_SELECTED_ITEM_FOREGROUND_COLOR => table_selected_foreground,
        _ => ThemeColor::LIGHT_GRAY,
    }
}

/// Значение шрифта по умолчанию для `id`.
#[must_use]
#[allow(clippy::wildcard_imports, clippy::match_same_arms)]
pub fn default_font(id: usize) -> ThemeFont {
    use fonts::*;
    match id {
        TERMINAL_FONT | EDITOR_FONT => ThemeFont::proportional(12),
        QUICK_LIST_HEADER_FONT => {
            let mut font = ThemeFont::proportional(12);
            font.bold = true;
            font
        }
        FILE_TABLE_FONT | LOCATION_BAR_FONT | STATUS_BAR_FONT | QUICK_LIST_ITEM_FONT => {
            ThemeFont::proportional(12)
        }
        _ => ThemeFont::proportional(12),
    }
}

/// Набор цветов и шрифтов темы (`ThemeData`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeData {
    colors: [Option<ThemeColor>; COLOR_COUNT],
    fonts: [Option<ThemeFont>; FONT_COUNT],
}

impl Default for ThemeData {
    fn default() -> Self {
        Self::new()
    }
}

impl ThemeData {
    /// Пустой набор: все значения берутся по умолчанию.
    #[must_use]
    pub fn new() -> Self {
        Self { colors: [None; COLOR_COUNT], fonts: std::array::from_fn(|_| None) }
    }

    /// Значение цвета по умолчанию для `id` с системными цветами `system`.
    #[must_use]
    pub fn default_color(id: usize, system: &SystemColors) -> ThemeColor {
        default_color(id, system)
    }

    /// Значение шрифта по умолчанию для `id`.
    #[must_use]
    pub fn default_font(id: usize) -> ThemeFont {
        default_font(id)
    }

    /// Явно ли задан цвет `id`.
    #[must_use]
    pub fn is_color_set(&self, id: usize) -> bool {
        self.colors.get(id).is_some_and(Option::is_some)
    }

    /// Явно ли задан шрифт `id`.
    #[must_use]
    pub fn is_font_set(&self, id: usize) -> bool {
        self.fonts.get(id).is_some_and(Option::is_some)
    }

    /// Значение цвета `id` (явное или по умолчанию).
    #[must_use]
    pub fn get_color(&self, id: usize, system: &SystemColors) -> ThemeColor {
        self.colors.get(id).copied().flatten().unwrap_or_else(|| default_color(id, system))
    }

    /// Значение шрифта `id` (явное или по умолчанию).
    #[must_use]
    pub fn get_font(&self, id: usize) -> ThemeFont {
        self.fonts.get(id).cloned().flatten().unwrap_or_else(|| default_font(id))
    }

    /// Явно заданное значение цвета `id` (даже если совпадает с умолчанием).
    #[must_use]
    pub fn explicit_color(&self, id: usize) -> Option<ThemeColor> {
        self.colors.get(id).copied().flatten()
    }

    /// Явно заданный шрифт `id`.
    #[must_use]
    pub fn explicit_font(&self, id: usize) -> Option<&ThemeFont> {
        self.fonts.get(id).and_then(Option::as_ref)
    }

    /// Задать цвет `id` (`None` — вернуть значение по умолчанию).
    ///
    /// Возвращает `true`, если явное значение изменилось.
    pub fn set_color(&mut self, id: usize, color: Option<ThemeColor>) -> bool {
        let Some(slot) = self.colors.get_mut(id) else {
            return false;
        };
        let changed = *slot != color;
        *slot = color;
        changed
    }

    /// Задать шрифт `id` (`None` — вернуть значение по умолчанию).
    pub fn set_font(&mut self, id: usize, font: Option<ThemeFont>) -> bool {
        let Some(slot) = self.fonts.get_mut(id) else {
            return false;
        };
        let changed = *slot != font;
        *slot = font;
        changed
    }

    /// Клонировать данные; `freeze_defaults` материализует умолчания как явные.
    #[must_use]
    pub fn clone_data(&self, freeze_defaults: bool, system: &SystemColors) -> Self {
        let mut data = Self::new();
        for id in 0..COLOR_COUNT {
            data.colors[id] =
                if freeze_defaults { Some(self.get_color(id, system)) } else { self.colors[id] };
        }
        for id in 0..FONT_COUNT {
            if freeze_defaults {
                data.fonts[id] = Some(self.get_font(id));
            } else {
                data.fonts[id].clone_from(&self.fonts[id]);
            }
        }
        data
    }

    /// Импортировать данные с перезаписью всех значений.
    pub fn import_data(&mut self, data: &Self) {
        self.colors = data.colors;
        self.fonts.clone_from(&data.fonts);
    }

    /// Идентичны ли данные (`ignore_defaults` игнорирует значения по умолчанию).
    #[must_use]
    pub fn is_identical(&self, other: &Self, ignore_defaults: bool, system: &SystemColors) -> bool {
        for (id, color) in other.colors.iter().copied().enumerate() {
            if self.is_color_different(id, color, ignore_defaults, system) {
                return false;
            }
        }
        for (id, font) in other.fonts.iter().enumerate() {
            if self.is_font_different(id, font.as_ref(), ignore_defaults) {
                return false;
            }
        }
        true
    }

    /// Отличается ли цвет `id` от `color` (с учётом умолчаний, как в Java).
    #[must_use]
    pub fn is_color_different(
        &self,
        id: usize,
        color: Option<ThemeColor>,
        ignore_defaults: bool,
        system: &SystemColors,
    ) -> bool {
        let Some(slot) = self.colors.get(id).copied() else {
            return false;
        };
        match (slot, color) {
            (None, None) => false,
            (None, Some(candidate)) => ignore_defaults || default_color(id, system) != candidate,
            (Some(_), None) => true,
            (Some(current), Some(candidate)) => current != candidate,
        }
    }

    /// Отличается ли шрифт `id` от `font`.
    #[must_use]
    pub fn is_font_different(
        &self,
        id: usize,
        font: Option<&ThemeFont>,
        ignore_defaults: bool,
    ) -> bool {
        let Some(slot) = self.fonts.get(id) else {
            return false;
        };
        match (slot, font) {
            (None, None) => false,
            (None, Some(candidate)) => ignore_defaults || &default_font(id) != candidate,
            (Some(_), None) => true,
            (Some(current), Some(candidate)) => current != candidate,
        }
    }
}

/// Тип темы (`Theme.ThemeType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeType {
    /// Пользовательская тема (изменяемая).
    User,
    /// Встроенная тема.
    Predefined,
    /// Пользовательская тема из каталога `themes`.
    Custom,
}

impl ThemeType {
    /// Метка типа в конфигурации (`user`/`predefined`/`custom`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Predefined => "predefined",
            Self::Custom => "custom",
        }
    }

    /// Разобрать метку из конфигурации.
    ///
    /// # Errors
    ///
    /// Возвращает [`ThemeError::InvalidThemeType`] для неизвестной метки.
    pub fn from_label(label: &str) -> Result<Self, ThemeError> {
        match label {
            "user" => Ok(Self::User),
            "predefined" => Ok(Self::Predefined),
            "custom" => Ok(Self::Custom),
            other => Err(ThemeError::InvalidThemeType(other.to_owned())),
        }
    }
}

/// Тема: данные, имя и тип (`Theme`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// Данные темы.
    pub data: ThemeData,
    /// Имя темы (имя файла для пользовательских/пользовательской темы — метка).
    pub name: String,
    /// Тип темы.
    pub kind: ThemeType,
}

impl Theme {
    /// Создать тему.
    #[must_use]
    pub fn new(name: impl Into<String>, kind: ThemeType, data: ThemeData) -> Self {
        Self { name: name.into(), kind, data }
    }

    /// Можно ли изменять тему (только пользовательскую).
    #[must_use]
    pub const fn can_modify(&self) -> bool {
        matches!(self.kind, ThemeType::User)
    }

    /// Задать цвет в теме.
    ///
    /// # Errors
    ///
    /// [`ThemeError::NotModifiable`] для встроенной/дополнительной темы.
    pub fn set_color(&mut self, id: usize, color: Option<ThemeColor>) -> Result<bool, ThemeError> {
        if !self.can_modify() {
            return Err(ThemeError::NotModifiable);
        }
        Ok(self.data.set_color(id, color))
    }

    /// Задать шрифт в теме.
    ///
    /// # Errors
    ///
    /// [`ThemeError::NotModifiable`] для встроенной/дополнительной темы.
    pub fn set_font(&mut self, id: usize, font: Option<ThemeFont>) -> Result<bool, ThemeError> {
        if !self.can_modify() {
            return Err(ThemeError::NotModifiable);
        }
        Ok(self.data.set_font(id, font))
    }
}

/// Индексы состояний в `ThemeCache` (`NORMAL`/`SELECTED`/...).
pub mod cache_index {
    /// Обычная строка/фон.
    pub const NORMAL: usize = 0;
    /// Выбранная строка.
    pub const SELECTED: usize = 1;
    /// Чередующаяся строка.
    pub const ALTERNATE: usize = 2;
    /// Вторичный фон выделения.
    pub const SECONDARY: usize = 3;
    /// Неактивная панель.
    pub const INACTIVE: usize = 0;
    /// Активная панель.
    pub const ACTIVE: usize = 1;
    /// Скрытый файл.
    pub const HIDDEN_FILE: usize = 0;
    /// Каталог.
    pub const FOLDER: usize = 1;
    /// Архив.
    pub const ARCHIVE: usize = 2;
    /// Символическая ссылка.
    pub const SYMLINK: usize = 3;
    /// Отмеченный файл.
    pub const MARKED: usize = 4;
    /// Обычный файл.
    pub const PLAIN_FILE: usize = 5;
    /// Файл только для чтения.
    pub const READ_ONLY: usize = 6;
}

/// Кэш производных цветов и шрифтов текущей темы (`ThemeCache`).
///
/// В Java это статический кэш с подпиской на события темы; в immediate-mode
/// GUI пересобирается из `ThemeData` при смене темы (события не нужны).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeCache {
    /// Цвета текста: `[неактивная/активная][обычная/выбранная][категория]`.
    pub foreground_colors: [[[ThemeColor; 7]; 2]; 2],
    /// Фоны: `[неактивная/активная][NORMAL/SELECTED/ALTERNATE/SECONDARY]`.
    pub background_colors: [[ThemeColor; 4]; 2],
    /// Цвет текста несовпавшей строки.
    pub unmatched_foreground: ThemeColor,
    /// Фон несовпавшей строки.
    pub unmatched_background: ThemeColor,
    /// Обводка выбранной строки активной панели.
    pub active_outline_color: ThemeColor,
    /// Обводка выбранной строки неактивной панели.
    pub inactive_outline_color: ThemeColor,
    /// Шрифт таблицы (`ThemeCache.tableFont`).
    pub table_font: ThemeFont,
    /// Все шрифты темы по идентификаторам.
    pub fonts: [ThemeFont; FONT_COUNT],
}

impl ThemeCache {
    /// Построить кэш по данным темы и системным цветам.
    #[must_use]
    #[allow(clippy::wildcard_imports)]
    pub fn from_theme(data: &ThemeData, system: &SystemColors) -> Self {
        use cache_index::*;
        use colors::*;

        let mut foreground_colors = [[[ThemeColor::BLACK; 7]; 2]; 2];
        let set_fg = |fg: &mut [[[ThemeColor; 7]; 2]; 2],
                      active: usize,
                      selected: usize,
                      category: usize,
                      id: usize| {
            fg[active][selected][category] = data.get_color(id, system);
        };
        set_fg(&mut foreground_colors, ACTIVE, NORMAL, HIDDEN_FILE, HIDDEN_FILE_FOREGROUND_COLOR);
        set_fg(&mut foreground_colors, ACTIVE, NORMAL, READ_ONLY, READ_ONLY_FOREGROUND_COLOR);
        set_fg(&mut foreground_colors, ACTIVE, NORMAL, FOLDER, FOLDER_FOREGROUND_COLOR);
        set_fg(&mut foreground_colors, ACTIVE, NORMAL, ARCHIVE, ARCHIVE_FOREGROUND_COLOR);
        set_fg(&mut foreground_colors, ACTIVE, NORMAL, SYMLINK, SYMLINK_FOREGROUND_COLOR);
        set_fg(&mut foreground_colors, ACTIVE, NORMAL, MARKED, MARKED_FOREGROUND_COLOR);
        set_fg(&mut foreground_colors, ACTIVE, NORMAL, PLAIN_FILE, FILE_FOREGROUND_COLOR);

        set_fg(
            &mut foreground_colors,
            INACTIVE,
            NORMAL,
            HIDDEN_FILE,
            HIDDEN_FILE_INACTIVE_FOREGROUND_COLOR,
        );
        set_fg(
            &mut foreground_colors,
            INACTIVE,
            NORMAL,
            READ_ONLY,
            READ_ONLY_INACTIVE_FOREGROUND_COLOR,
        );
        set_fg(&mut foreground_colors, INACTIVE, NORMAL, FOLDER, FOLDER_INACTIVE_FOREGROUND_COLOR);
        set_fg(
            &mut foreground_colors,
            INACTIVE,
            NORMAL,
            ARCHIVE,
            ARCHIVE_INACTIVE_FOREGROUND_COLOR,
        );
        set_fg(
            &mut foreground_colors,
            INACTIVE,
            NORMAL,
            SYMLINK,
            SYMLINK_INACTIVE_FOREGROUND_COLOR,
        );
        set_fg(&mut foreground_colors, INACTIVE, NORMAL, MARKED, MARKED_INACTIVE_FOREGROUND_COLOR);
        set_fg(
            &mut foreground_colors,
            INACTIVE,
            NORMAL,
            PLAIN_FILE,
            FILE_INACTIVE_FOREGROUND_COLOR,
        );

        set_fg(
            &mut foreground_colors,
            ACTIVE,
            SELECTED,
            HIDDEN_FILE,
            HIDDEN_FILE_SELECTED_FOREGROUND_COLOR,
        );
        set_fg(
            &mut foreground_colors,
            ACTIVE,
            SELECTED,
            READ_ONLY,
            READ_ONLY_SELECTED_FOREGROUND_COLOR,
        );
        set_fg(&mut foreground_colors, ACTIVE, SELECTED, FOLDER, FOLDER_SELECTED_FOREGROUND_COLOR);
        set_fg(
            &mut foreground_colors,
            ACTIVE,
            SELECTED,
            ARCHIVE,
            ARCHIVE_SELECTED_FOREGROUND_COLOR,
        );
        set_fg(
            &mut foreground_colors,
            ACTIVE,
            SELECTED,
            SYMLINK,
            SYMLINK_SELECTED_FOREGROUND_COLOR,
        );
        set_fg(&mut foreground_colors, ACTIVE, SELECTED, MARKED, MARKED_SELECTED_FOREGROUND_COLOR);
        set_fg(
            &mut foreground_colors,
            ACTIVE,
            SELECTED,
            PLAIN_FILE,
            FILE_SELECTED_FOREGROUND_COLOR,
        );

        set_fg(
            &mut foreground_colors,
            INACTIVE,
            SELECTED,
            HIDDEN_FILE,
            HIDDEN_FILE_INACTIVE_SELECTED_FOREGROUND_COLOR,
        );
        set_fg(
            &mut foreground_colors,
            INACTIVE,
            SELECTED,
            READ_ONLY,
            READ_ONLY_INACTIVE_SELECTED_FOREGROUND_COLOR,
        );
        set_fg(
            &mut foreground_colors,
            INACTIVE,
            SELECTED,
            FOLDER,
            FOLDER_INACTIVE_SELECTED_FOREGROUND_COLOR,
        );
        set_fg(
            &mut foreground_colors,
            INACTIVE,
            SELECTED,
            ARCHIVE,
            ARCHIVE_INACTIVE_SELECTED_FOREGROUND_COLOR,
        );
        set_fg(
            &mut foreground_colors,
            INACTIVE,
            SELECTED,
            SYMLINK,
            SYMLINK_INACTIVE_SELECTED_FOREGROUND_COLOR,
        );
        set_fg(
            &mut foreground_colors,
            INACTIVE,
            SELECTED,
            MARKED,
            MARKED_INACTIVE_SELECTED_FOREGROUND_COLOR,
        );
        set_fg(
            &mut foreground_colors,
            INACTIVE,
            SELECTED,
            PLAIN_FILE,
            FILE_INACTIVE_SELECTED_FOREGROUND_COLOR,
        );

        let mut background_colors = [[ThemeColor::BLACK; 4]; 2];
        background_colors[ACTIVE][NORMAL] = data.get_color(FILE_TABLE_BACKGROUND_COLOR, system);
        background_colors[ACTIVE][SELECTED] =
            data.get_color(FILE_TABLE_SELECTED_BACKGROUND_COLOR, system);
        background_colors[ACTIVE][ALTERNATE] =
            data.get_color(FILE_TABLE_ALTERNATE_BACKGROUND_COLOR, system);
        background_colors[ACTIVE][SECONDARY] =
            data.get_color(FILE_TABLE_SELECTED_SECONDARY_BACKGROUND_COLOR, system);
        background_colors[INACTIVE][NORMAL] =
            data.get_color(FILE_TABLE_INACTIVE_BACKGROUND_COLOR, system);
        background_colors[INACTIVE][SELECTED] =
            data.get_color(FILE_TABLE_INACTIVE_SELECTED_BACKGROUND_COLOR, system);
        background_colors[INACTIVE][ALTERNATE] =
            data.get_color(FILE_TABLE_INACTIVE_ALTERNATE_BACKGROUND_COLOR, system);
        background_colors[INACTIVE][SECONDARY] =
            data.get_color(FILE_TABLE_INACTIVE_SELECTED_SECONDARY_BACKGROUND_COLOR, system);

        let fonts: [ThemeFont; FONT_COUNT] = std::array::from_fn(|id| data.get_font(id));

        Self {
            foreground_colors,
            background_colors,
            unmatched_foreground: data.get_color(FILE_TABLE_UNMATCHED_FOREGROUND_COLOR, system),
            unmatched_background: data.get_color(FILE_TABLE_UNMATCHED_BACKGROUND_COLOR, system),
            active_outline_color: data.get_color(FILE_TABLE_SELECTED_OUTLINE_COLOR, system),
            inactive_outline_color: data
                .get_color(FILE_TABLE_INACTIVE_SELECTED_OUTLINE_COLOR, system),
            table_font: data.get_font(fonts::FILE_TABLE_FONT),
            fonts,
        }
    }

    /// Кэш для пустых данных темы с системными цветами палитры.
    #[must_use]
    pub fn for_palette(palette: &Palette) -> Self {
        Self::from_theme(&ThemeData::new(), &SystemColors::from_palette(palette))
    }

    /// Цвет текста категории `category` для панели.
    #[must_use]
    pub fn foreground(&self, active: bool, selected: bool, category: usize) -> ThemeColor {
        let active_index = usize::from(active);
        let selected_index = usize::from(selected);
        self.foreground_colors[active_index][selected_index][category]
    }

    /// Фон панели для состояния.
    #[must_use]
    pub fn background(&self, active: bool, state: usize) -> ThemeColor {
        self.background_colors[usize::from(active)][state]
    }

    /// Шрифт по идентификатору темы.
    #[must_use]
    pub fn font(&self, id: usize) -> ThemeFont {
        self.fonts.get(id).cloned().unwrap_or_else(|| default_font(id))
    }
}

/// Ошибка темы.
#[derive(Debug)]
pub enum ThemeError {
    /// Ошибка разбора XML/значения.
    Parse(String),
    /// Ошибка ввода-вывода.
    Io(std::io::Error),
    /// Попытка изменить неизменяемую тему.
    NotModifiable,
    /// Неизвестный тип темы в конфигурации.
    InvalidThemeType(String),
    /// Нельзя удалить текущую тему.
    CannotDeleteCurrent,
    /// Операция применима только к дополнительной теме.
    NotCustomTheme,
    /// Тема не найдена.
    NotFound(String),
}

impl std::fmt::Display for ThemeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(message) => write!(formatter, "{message}"),
            Self::Io(error) => write!(formatter, "{error}"),
            Self::NotModifiable => write!(formatter, "theme is not modifiable"),
            Self::InvalidThemeType(label) => write!(formatter, "unknown theme type: {label}"),
            Self::CannotDeleteCurrent => write!(formatter, "cannot delete current theme"),
            Self::NotCustomTheme => write!(formatter, "operation requires a custom theme"),
            Self::NotFound(name) => write!(formatter, "theme not found: {name}"),
        }
    }
}

impl std::error::Error for ThemeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for ThemeError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeKind;

    fn system() -> SystemColors {
        SystemColors::from_palette(&ThemeKind::MaterialLight.palette())
    }

    #[test]
    fn color_parse__rgb_rgba_and_alpha__matches_java() {
        assert_eq!(
            ThemeColor::parse_hex("ff0080", None).expect("rgb"),
            ThemeColor::rgb(0xFF, 0x00, 0x80)
        );
        assert_eq!(
            ThemeColor::parse_hex("80ff0080", None).expect("argb"),
            ThemeColor::rgba(0xFF, 0x00, 0x80, 0x80)
        );
        assert_eq!(
            ThemeColor::parse_hex("ff0080", Some("40")).expect("alpha"),
            ThemeColor::rgba(0xFF, 0x00, 0x80, 0x40)
        );
        assert!(ThemeColor::parse_hex("zz", None).is_err());
        assert!(ThemeColor::parse_hex("000000", Some("xx")).is_err());
    }

    #[test]
    fn color_hex__roundtrip() {
        let color = ThemeColor::rgba(0x12, 0x34, 0x56, 0x78);
        assert_eq!(color.to_hex(), "123456");
        assert_eq!(color.alpha_hex(), "78");
        assert_eq!(color.with_alpha(9).a, 9);
        assert_eq!(color.to_color32(), Color32::from_rgba_unmultiplied(0x12, 0x34, 0x56, 0x78));
    }

    #[test]
    fn color_darker__scales_channels_like_java() {
        assert_eq!(ThemeColor::WHITE.darker(), ThemeColor::rgb(178, 178, 178));
        assert_eq!(ThemeColor::BLACK.darker(), ThemeColor::BLACK);
        assert_eq!(ThemeColor::rgba(200, 100, 50, 128).darker().a, 128);
    }

    #[test]
    fn system_colors__from_palette__contrast_selection_text() {
        let light = system();
        assert_eq!(ThemeData::default(), ThemeData::new());
        assert_eq!(
            ThemeData::default_color(colors::FILE_FOREGROUND_COLOR, &light),
            light.foreground
        );
        assert_eq!(ThemeData::default_font(fonts::FILE_TABLE_FONT), ThemeFont::proportional(12));
        let dark_system = SystemColors::from_palette(&ThemeKind::MaterialDark.palette());
        assert_eq!(dark_system.selection_foreground, ThemeColor::BLACK);
        assert_eq!(
            light.selection_foreground,
            if contrast_is_white(ThemeKind::MaterialLight.palette().accent) {
                ThemeColor::WHITE
            } else {
                ThemeColor::BLACK
            }
        );
        assert_eq!(
            light.background,
            ThemeColor::from_color32(ThemeKind::MaterialLight.palette().panel_bg)
        );
        let dark = SystemColors::from_palette(&ThemeKind::MaterialDark.palette());
        assert_ne!(dark.foreground, light.foreground);
    }

    #[test]
    fn default_color__all_ids__resolved_sanely() {
        let sys = system();
        for id in 0..COLOR_COUNT {
            if (37..=40).contains(&id) {
                continue;
            }
            let color = default_color(id, &sys);
            assert_ne!(color, ThemeColor::LIGHT_GRAY, "unmapped id {id}");
        }
        assert_eq!(default_color(colors::FILE_TABLE_BACKGROUND_COLOR, &sys), sys.background);
        assert_eq!(default_color(colors::FILE_FOREGROUND_COLOR, &sys), sys.foreground);
        assert_eq!(default_color(colors::MARKED_FOREGROUND_COLOR, &sys), ThemeColor::RED);
        assert_eq!(default_color(colors::HIDDEN_FILE_FOREGROUND_COLOR, &sys), ThemeColor::GRAY);
        assert_eq!(
            default_color(colors::FILE_TABLE_UNMATCHED_BACKGROUND_COLOR, &sys),
            sys.background.darker()
        );
        assert_eq!(
            default_color(colors::LOCATION_BAR_PROGRESS_COLOR, &sys),
            sys.selection_background.with_alpha(64)
        );
        assert_eq!(
            default_color(colors::STATUS_BAR_BACKGROUND_COLOR, &sys),
            sys.status_bar_background
        );
        assert_eq!(
            default_color(colors::QUICK_LIST_HEADER_FOREGROUND_COLOR, &sys),
            sys.menu_header_foreground
        );
        assert_eq!(default_color(999, &sys), ThemeColor::LIGHT_GRAY);
    }

    #[test]
    fn default_font__ids__monospace_and_bold_defaults() {
        assert_eq!(default_font(fonts::FILE_TABLE_FONT), ThemeFont::proportional(12));
        assert!(default_font(fonts::QUICK_LIST_HEADER_FONT).bold);
        assert!(!default_font(fonts::TERMINAL_FONT).is_monospace());
        let mut custom = ThemeFont::monospace(14);
        custom.italic = true;
        assert!(custom.is_monospace());
        assert_eq!(custom.label(), "Hack 14 pt");
        assert_eq!(custom.font_id(), egui::FontId::new(14.0, egui::FontFamily::Monospace));
        assert_eq!(
            ThemeFont::proportional(10).font_id(),
            egui::FontId::new(10.0, egui::FontFamily::Proportional)
        );
    }

    #[test]
    fn theme_data__set_get_reset__tracks_explicit_values() {
        let sys = system();
        let mut data = ThemeData::new();
        assert!(!data.is_color_set(colors::FILE_TABLE_BACKGROUND_COLOR));
        assert_eq!(data.get_color(colors::FILE_TABLE_BACKGROUND_COLOR, &sys), sys.background);
        let color = ThemeColor::rgb(1, 2, 3);
        assert!(data.set_color(colors::FILE_TABLE_BACKGROUND_COLOR, Some(color)));
        assert!(!data.set_color(colors::FILE_TABLE_BACKGROUND_COLOR, Some(color)));
        assert!(data.is_color_set(colors::FILE_TABLE_BACKGROUND_COLOR));
        assert_eq!(data.get_color(colors::FILE_TABLE_BACKGROUND_COLOR, &sys), color);
        assert_eq!(data.explicit_color(colors::FILE_TABLE_BACKGROUND_COLOR), Some(color));
        assert!(data.set_color(colors::FILE_TABLE_BACKGROUND_COLOR, None));
        assert!(!data.is_color_set(colors::FILE_TABLE_BACKGROUND_COLOR));
        assert!(!data.set_color(COLOR_COUNT + 2, Some(color)));

        assert!(!data.is_font_set(fonts::FILE_TABLE_FONT));
        let font = ThemeFont::monospace(13);
        assert!(data.set_font(fonts::FILE_TABLE_FONT, Some(font.clone())));
        assert!(!data.set_font(fonts::FILE_TABLE_FONT, Some(font.clone())));
        assert!(data.is_font_set(fonts::FILE_TABLE_FONT));
        assert_eq!(data.get_font(fonts::FILE_TABLE_FONT), font);
        assert_eq!(data.explicit_font(fonts::FILE_TABLE_FONT), Some(&font));
        assert!(!data.set_font(FONT_COUNT + 1, None));
        assert!(data.set_font(fonts::FILE_TABLE_FONT, None));
    }

    #[test]
    fn theme_data__clone_import_compare__match_java_semantics() {
        let sys = system();
        let mut data = ThemeData::new();
        data.set_color(colors::FILE_TABLE_BACKGROUND_COLOR, Some(ThemeColor::rgb(9, 9, 9)));
        let unfrozen = data.clone_data(false, &sys);
        assert_eq!(unfrozen, data);
        let frozen = data.clone_data(true, &sys);
        for id in 0..COLOR_COUNT {
            assert!(frozen.is_color_set(id));
        }
        for id in 0..FONT_COUNT {
            assert!(frozen.is_font_set(id));
        }
        let mut copy = ThemeData::new();
        copy.import_data(&frozen);
        assert_eq!(copy, frozen);
        assert!(data.is_identical(&unfrozen, false, &sys));
        assert!(!data.is_identical(&frozen, true, &sys));
        assert!(data.is_color_different(colors::FILE_TABLE_BACKGROUND_COLOR, None, false, &sys));
        assert!(data.is_color_different(
            colors::FILE_TABLE_BACKGROUND_COLOR,
            Some(ThemeColor::BLACK),
            false,
            &sys
        ));
        assert!(!ThemeData::new().is_color_different(
            colors::FILE_TABLE_BACKGROUND_COLOR,
            Some(sys.background),
            false,
            &sys
        ));
        assert!(ThemeData::new().is_color_different(
            colors::FILE_TABLE_BACKGROUND_COLOR,
            Some(sys.background),
            true,
            &sys
        ));
        assert!(!data.is_color_different(999, Some(ThemeColor::BLACK), false, &sys));
        assert!(!data.is_font_different(fonts::FILE_TABLE_FONT, None, false));
        assert!(data.is_font_different(
            fonts::FILE_TABLE_FONT,
            Some(&ThemeFont::monospace(9)),
            false
        ));
        let mut font_theme = ThemeData::new();
        font_theme.set_font(fonts::FILE_TABLE_FONT, Some(ThemeFont::monospace(9)));
        assert!(font_theme.is_font_different(fonts::FILE_TABLE_FONT, None, false));
        assert!(!data.is_identical(&font_theme, false, &sys));
        assert!(!ThemeData::new().is_font_different(
            fonts::FILE_TABLE_FONT,
            Some(&default_font(fonts::FILE_TABLE_FONT)),
            false
        ));
        assert!(ThemeData::new().is_font_different(
            fonts::FILE_TABLE_FONT,
            Some(&default_font(fonts::FILE_TABLE_FONT)),
            true
        ));
        assert!(!ThemeData::new().is_font_different(999, None, false));
    }

    #[test]
    fn theme__set_color_font__only_user_theme_modifiable() {
        let mut theme = Theme::new("Custom theme", ThemeType::User, ThemeData::new());
        assert!(theme.can_modify());
        assert!(
            theme.set_color(colors::FILE_FOREGROUND_COLOR, Some(ThemeColor::WHITE)).expect("ok")
        );
        assert!(
            theme.set_font(fonts::FILE_TABLE_FONT, Some(ThemeFont::monospace(11))).expect("ok")
        );
        let mut predefined = Theme::new("Native", ThemeType::Predefined, ThemeData::new());
        assert!(!predefined.can_modify());
        assert!(matches!(
            predefined.set_color(colors::FILE_FOREGROUND_COLOR, None),
            Err(ThemeError::NotModifiable)
        ));
        assert!(matches!(
            predefined.set_font(fonts::FILE_TABLE_FONT, None),
            Err(ThemeError::NotModifiable)
        ));
    }

    #[test]
    fn theme_type__label_roundtrip_and_error() {
        for kind in [ThemeType::User, ThemeType::Predefined, ThemeType::Custom] {
            assert_eq!(ThemeType::from_label(kind.label()).expect("label"), kind);
        }
        assert!(matches!(ThemeType::from_label("weird"), Err(ThemeError::InvalidThemeType(_))));
    }

    #[test]
    fn theme_cache__from_theme__fills_foregrounds_backgrounds_and_fonts() {
        let sys = system();
        let mut data = ThemeData::new();
        data.set_color(colors::FILE_FOREGROUND_COLOR, Some(ThemeColor::rgb(1, 2, 3)));
        data.set_color(colors::FILE_TABLE_BACKGROUND_COLOR, Some(ThemeColor::rgb(4, 5, 6)));
        data.set_font(fonts::FILE_TABLE_FONT, Some(ThemeFont::monospace(15)));
        let cache = ThemeCache::from_theme(&data, &sys);
        assert_eq!(
            cache.foreground(true, false, cache_index::PLAIN_FILE),
            ThemeColor::rgb(1, 2, 3)
        );
        assert_eq!(cache.background(true, cache_index::NORMAL), ThemeColor::rgb(4, 5, 6));
        assert_eq!(cache.table_font, ThemeFont::monospace(15));
        assert_eq!(cache.font(fonts::FILE_TABLE_FONT), ThemeFont::monospace(15));
        assert_eq!(cache.font(999), default_font(999));
        assert_eq!(
            cache.unmatched_foreground,
            data.get_color(colors::FILE_TABLE_UNMATCHED_FOREGROUND_COLOR, &sys)
        );
        let by_palette = ThemeCache::for_palette(&ThemeKind::MaterialDark.palette());
        assert_eq!(by_palette.table_font, default_font(fonts::FILE_TABLE_FONT));
    }

    #[test]
    fn theme_error__display_and_source() {
        let io = ThemeError::from(std::io::Error::other("x"));
        assert!(format!("{io}").contains('x'));
        assert!(std::error::Error::source(&io).is_some());
        assert!(std::error::Error::source(&ThemeError::NotModifiable).is_none());
        assert_eq!(format!("{}", ThemeError::NotModifiable), "theme is not modifiable");
        assert_eq!(format!("{}", ThemeError::CannotDeleteCurrent), "cannot delete current theme");
        assert_eq!(format!("{}", ThemeError::NotCustomTheme), "operation requires a custom theme");
        assert_eq!(format!("{}", ThemeError::NotFound("x".to_owned())), "theme not found: x");
        assert_eq!(format!("{}", ThemeError::Parse("bad".to_owned())), "bad");
        assert_eq!(
            format!("{}", ThemeError::InvalidThemeType("z".to_owned())),
            "unknown theme type: z"
        );
    }
}
