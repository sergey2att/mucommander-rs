//! Модель файловой таблицы: колонки, сортировка, листинг и ячейки.
//!
//! Порт `ui/main/table/Column.java`, `FileTableConfiguration.java`,
//! `FileTableColumnModel.java`, `SortInfo.java` и `FileTableModel.java`
//! (Java-оригинал, коммит `cb3d4df`). Модель не зависит от `egui` и GPU:
//! листинг читается через VFS один раз, все отображаемые строки и ключи
//! сортировки кэшируются, а рендер (`table_view.rs`) рисует только видимые
//! строки.
//!
//! Отличия от Java (подробности — в `docs/BACKLOG.md`):
//!
//! - `FileUrl` вместо строковой локации и явный [`Vfs`](crate::vfs::Vfs)
//!   вместо глобального `FileFactory`;
//! - ширина колонок в логических пикселях (`f32`); авто-ширина считается по
//!   реальным метрикам шрифта, если задан измеритель (`set_text_measurer`,
//!   этап 11.3), иначе — по оценке `CHAR_WIDTH` (без `egui`-контекста);
//! - владелец/группа читаются только когда соответствующие колонки включены
//!   (в Java `fillCellCache` вызывает `getOwner`/`getGroup` всегда);
//! - нет расчёта размеров каталогов по F3, скрытых/системных фильтров,
//!   `SearchFile`-имён и архиваторов (реальный листинг 11.2 — локальные
//!   каталоги);
//! - `FileComparator` сравнивает предсобранные [`FileSortKey`], не обращаясь
//!   к ФС при каждой операции сравнения;
//! - правка имени в ячейке (`FilenameEditor` Java) хранится в модели
//!   ([`FilenameEdit`]) и рисуется рендером `table_view.rs`; завершённая
//!   правка возвращает [`FilenameRename`] для `MoveJob` (`rename`).

use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

use mc_prefs::{MuPreference, Preferences, defaults};
use mc_text::{
    CustomDateFormat, DIGITS_FULL, DIGITS_MEDIUM, INCLUDE_SPACE, ROUND_TO_KB, UNIT_LONG,
    UNIT_SHORT, date_format_string, format_size,
};
use mc_translator::Translator;
use mc_vfs::{
    Criterion, FileComparator, FileHandle, FileSortKey, FileStat, FileUrl, Mode, PermissionBits,
};

use crate::icons::{self, FileIcon};
use crate::vfs::Vfs;

/// Число колонок таблицы (`Column.values().length`).
pub const COLUMN_COUNT: usize = 7;
/// Ширина минимальной колонки в Java (`2 * CellLabel.CELL_BORDER_WIDTH`).
pub const STANDARD_MINIMUM_COLUMN_WIDTH: f32 = 8.0;
/// Горизонтальный отступ ячейки (`CellLabel.CELL_BORDER_WIDTH`).
pub const CELL_BORDER_WIDTH: f32 = 4.0;
/// Вертикальный отступ ячейки (`CellLabel.CELL_BORDER_HEIGHT`).
pub const CELL_BORDER_HEIGHT: f32 = 1.0;
/// Минимальная ширина колонки при автоматической раскладке.
pub const MIN_COLUMN_AUTO_WIDTH: f32 = 20.0;
/// Минимальная ширина колонки с именем при автоматической раскладке.
pub const RESERVED_NAME_COLUMN_WIDTH: f32 = 40.0;
/// Ширина колонки с иконкой при автоматической раскладке (`FileIcons` 16 px).
pub const ICON_COLUMN_WIDTH: f32 = 16.0;
/// Оценка ширины одного символа таблицы без измерителя шрифта (точные
/// метрики даёт `set_text_measurer`).
const CHAR_WIDTH: f32 = 7.0;
/// Размер строки для каталогов (`FileTableModel.DIRECTORY_SIZE_STRING`).
pub const DIRECTORY_SIZE_STRING: &str = "<DIR>";

/// Колонка файловой таблицы (`Column` Java-оригинала) в порядке ординалов.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Column {
    /// Иконка файла (в Java — колонка расширения/типа).
    Extension,
    /// Имя файла.
    Name,
    /// Размер.
    Size,
    /// Дата модификации.
    Date,
    /// Права доступа.
    Permissions,
    /// Владелец.
    Owner,
    /// Группа.
    Group,
}

impl Column {
    /// Все колонки в порядке ординалов `Column.values()`.
    pub const ALL: [Self; COLUMN_COUNT] = [
        Self::Extension,
        Self::Name,
        Self::Size,
        Self::Date,
        Self::Permissions,
        Self::Owner,
        Self::Group,
    ];

    /// Ординал колонки (индекс в [`Self::ALL`]).
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Extension => 0,
            Self::Name => 1,
            Self::Size => 2,
            Self::Date => 3,
            Self::Permissions => 4,
            Self::Owner => 5,
            Self::Group => 6,
        }
    }

    /// Колонка по ординалу; `None` при выходе за диапазон.
    #[must_use]
    pub const fn from_ordinal(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Extension),
            1 => Some(Self::Name),
            2 => Some(Self::Size),
            3 => Some(Self::Date),
            4 => Some(Self::Permissions),
            5 => Some(Self::Owner),
            6 => Some(Self::Group),
            _ => None,
        }
    }

    /// Ключ локализованной подписи в словаре (`Column.getLabel`).
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Extension => "extension",
            Self::Name => "name",
            Self::Size => "size",
            Self::Date => "date",
            Self::Permissions => "permissions",
            Self::Owner => "owner",
            Self::Group => "group",
        }
    }

    /// Локализованная подпись колонки.
    #[must_use]
    pub fn label(self, translator: &Translator) -> String {
        translator.get(self.label_key())
    }

    /// Видима ли колонка по умолчанию (`showByDefault`).
    #[must_use]
    pub const fn show_by_default(self) -> bool {
        !matches!(self, Self::Owner | Self::Group)
    }

    /// Есть ли у колонки минимальная ширина (`hasMinimumWidth`).
    #[must_use]
    pub const fn has_minimum_width(self) -> bool {
        !matches!(self, Self::Name)
    }

    /// Минимальная ширина колонки в логических пикселях.
    #[must_use]
    pub const fn minimum_width(self) -> f32 {
        if self.has_minimum_width() { STANDARD_MINIMUM_COLUMN_WIDTH } else { 0.0 }
    }

    /// Критерий сортировки, соответствующий колонке (`getFileComparatorCriterion`).
    #[must_use]
    pub const fn criterion(self) -> Criterion {
        match self {
            Self::Extension => Criterion::Extension,
            Self::Name => Criterion::Name,
            Self::Size => Criterion::Size,
            Self::Date => Criterion::Date,
            Self::Permissions => Criterion::Permissions,
            Self::Owner => Criterion::Owner,
            Self::Group => Criterion::Group,
        }
    }

    /// Зависит ли отображаемость колонки от возможностей файловой системы
    /// (`isColumnDisplayable` в Java).
    #[must_use]
    pub const fn is_conditional(self) -> bool {
        matches!(self, Self::Owner | Self::Group)
    }
}

/// Начальная конфигурация таблицы (`FileTableConfiguration` Java-оригинала):
/// включённость, ширина и порядок колонок.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FileTableConfiguration {
    enabled: [bool; COLUMN_COUNT],
    width: [f32; COLUMN_COUNT],
    position: [usize; COLUMN_COUNT],
}

impl Default for FileTableConfiguration {
    fn default() -> Self {
        let mut enabled = [false; COLUMN_COUNT];
        let mut position = [0; COLUMN_COUNT];
        for column in Column::ALL {
            enabled[column.index()] = column.show_by_default();
            position[column.index()] = column.index();
        }
        Self { enabled, width: [0.0; COLUMN_COUNT], position }
    }
}

impl FileTableConfiguration {
    /// Включена ли колонка (для `Name` значение игнорируется — она всегда включена).
    #[must_use]
    pub const fn is_enabled(&self, column: Column) -> bool {
        self.enabled[column.index()]
    }

    /// Задать включённость колонки.
    pub const fn set_enabled(&mut self, column: Column, enabled: bool) {
        self.enabled[column.index()] = enabled;
    }

    /// Ширина колонки; `0` — не задана (автоматическая раскладка).
    #[must_use]
    pub const fn width(&self, column: Column) -> f32 {
        self.width[column.index()]
    }

    /// Задать ширину колонки.
    pub const fn set_width(&mut self, column: Column, width: f32) {
        self.width[column.index()] = width;
    }

    /// Позиция колонки при сортировке колонок (`getPosition`).
    #[must_use]
    pub const fn position(&self, column: Column) -> usize {
        self.position[column.index()]
    }

    /// Задать позицию колонки.
    pub const fn set_position(&mut self, column: Column, position: usize) {
        self.position[column.index()] = position;
    }
}

/// Модель колонок (`FileTableColumnModel` Java-оригинала): порядок, видимость,
/// ширины и автораскладка.
#[derive(Debug, Clone)]
pub struct ColumnModel {
    enabled: [bool; COLUMN_COUNT],
    visible: [bool; COLUMN_COUNT],
    widths: [f32; COLUMN_COUNT],
    order: [Column; COLUMN_COUNT],
    sizes_set: bool,
}

impl ColumnModel {
    /// Создать модель по конфигурации (`FileTableColumnModel(conf)`).
    #[must_use]
    pub fn new(configuration: &FileTableConfiguration) -> Self {
        let mut enabled = configuration.enabled;
        enabled[Column::Name.index()] = true;
        let mut widths = configuration.width;
        let mut sizes_set = false;
        for column in Column::ALL {
            let width = widths[column.index()];
            if width > 0.0 {
                widths[column.index()] = width.max(column.minimum_width());
                sizes_set = true;
            }
        }
        let mut order = Column::ALL;
        order.sort_by_key(|column| (configuration.position(*column), column.index()));
        let mut visible = enabled;
        visible[Column::Name.index()] = true;
        Self { enabled, visible, widths, order, sizes_set }
    }

    /// Все колонки в порядке отображения (включая скрытые).
    #[must_use]
    pub const fn order(&self) -> &[Column; COLUMN_COUNT] {
        &self.order
    }

    /// Включена ли колонка (без учёта условной отображаемости).
    #[must_use]
    pub const fn is_enabled(&self, column: Column) -> bool {
        self.enabled[column.index()]
    }

    /// Включить/выключить колонку (`setColumnEnabled`); `Name` всегда включена.
    pub fn set_enabled(&mut self, column: Column, enabled: bool) {
        if column != Column::Name {
            self.enabled[column.index()] = enabled;
        }
    }

    /// Видима ли колонка сейчас (`isColumnVisible`).
    #[must_use]
    pub const fn is_visible(&self, column: Column) -> bool {
        self.visible[column.index()]
    }

    /// Пересчитать видимость по включённости и `displayable`
    /// (`updateColumnsVisibility`): `Name` видима всегда.
    pub fn update_visibility(&mut self, displayable: impl Fn(Column) -> bool) {
        for column in Column::ALL {
            let visible = if column == Column::Name {
                true
            } else {
                self.enabled[column.index()] && displayable(column)
            };
            self.visible[column.index()] = visible;
        }
    }

    /// Видимые колонки в порядке отображения.
    #[must_use]
    pub fn visible_columns(&self) -> Vec<Column> {
        self.order.iter().copied().filter(|column| self.is_visible(*column)).collect()
    }

    /// Переставить колонку `column` на место колонки `target` (перетаскивание
    /// заголовка, `FileTableHeader.getReorderingAllowed`).
    pub fn move_column(&mut self, column: Column, target: Column) {
        if column == target {
            return;
        }
        let mut order: Vec<Column> =
            self.order.iter().copied().filter(|entry| *entry != column).collect();
        let position = order.iter().position(|entry| *entry == target).unwrap_or(order.len());
        order.insert(position, column);
        for (slot, entry) in self.order.iter_mut().zip(order) {
            *slot = entry;
        }
    }

    /// Ширина колонки в логических пикселях.
    #[must_use]
    pub const fn width(&self, column: Column) -> f32 {
        self.widths[column.index()]
    }

    /// Установить ширину колонки с ограничением по минимуму (`TableColumn.setWidth`).
    /// Возвращает фактическую ширину.
    pub const fn set_width(&mut self, column: Column, width: f32) -> f32 {
        let width = width.max(column.minimum_width());
        self.widths[column.index()] = width;
        self.sizes_set = true;
        width
    }

    /// Задавались ли ширины (конфигурацией, автораскладкой или пользователем).
    #[must_use]
    pub const fn were_column_sizes_set(&self) -> bool {
        self.sizes_set
    }

    /// Снимок текущей конфигурации (`getConfiguration`).
    #[must_use]
    pub fn configuration(&self) -> FileTableConfiguration {
        let mut configuration = FileTableConfiguration::default();
        for (position, column) in self.order.iter().enumerate() {
            configuration.set_position(*column, position);
            configuration.set_enabled(*column, self.enabled[column.index()]);
            configuration.set_width(*column, self.widths[column.index()]);
        }
        configuration
    }

    /// Автоматическая раскладка колонок (`FileTable.doAutoLayout`).
    ///
    /// Если `respect_size` — ширины не выходят за доступное место; иначе
    /// колонки получают естественную ширину (длинное имя всё равно не меньше
    /// [`RESERVED_NAME_COLUMN_WIDTH`]).
    pub fn auto_layout(
        &mut self,
        total_width: f32,
        content_widths: &[f32; COLUMN_COUNT],
        respect_size: bool,
    ) {
        self.auto_layout_with_icon_width(
            total_width,
            content_widths,
            respect_size,
            ICON_COLUMN_WIDTH,
        );
    }

    /// То же, что [`Self::auto_layout`], но колонка-иконка получает ширину
    /// `icon_width` (размер иконки с учётом `file_table.icon_scale`).
    pub fn auto_layout_with_icon_width(
        &mut self,
        total_width: f32,
        content_widths: &[f32; COLUMN_COUNT],
        respect_size: bool,
        icon_width: f32,
    ) {
        let mut remaining = (total_width - RESERVED_NAME_COLUMN_WIDTH).max(0.0);
        for column in self.order {
            if !self.visible[column.index()] || column == Column::Name {
                continue;
            }
            let mut width = if column == Column::Extension {
                icon_width
            } else {
                content_widths[column.index()].max(MIN_COLUMN_AUTO_WIDTH)
            };
            if respect_size {
                width = width.min(remaining);
            }
            width = 2.0_f32.mul_add(CELL_BORDER_WIDTH, width);
            let width = width.max(column.minimum_width());
            self.widths[column.index()] = width;
            remaining = (remaining - width).max(0.0);
        }
        self.widths[Column::Name.index()] = remaining + RESERVED_NAME_COLUMN_WIDTH;
        self.sizes_set = true;
    }

    /// Статическая раскладка (`FileTable.doStaticLayout`): колонка имени
    /// растягивается/сжимается на остаток ширины.
    pub fn static_layout(&mut self, total_width: f32) {
        let total: f32 = Column::ALL
            .iter()
            .filter(|column| self.visible[column.index()])
            .map(|column| self.widths[column.index()])
            .sum();
        let difference = total_width - total;
        if difference == 0.0 {
            return;
        }
        let name_width = self.widths[Column::Name.index()] + difference;
        self.widths[Column::Name.index()] = name_width.max(RESERVED_NAME_COLUMN_WIDTH);
        self.sizes_set = true;
    }
}

/// Описание сортировки таблицы (`SortInfo` Java-оригинала).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortInfo {
    criterion: Column,
    ascending: bool,
    folders_first: bool,
}

impl SortInfo {
    /// Сортировка по имени по возрастанию с заданным `folders_first`.
    #[must_use]
    pub const fn new(folders_first: bool) -> Self {
        Self { criterion: Column::Name, ascending: true, folders_first }
    }

    /// Текущий критерий (`getCriterion`).
    #[must_use]
    pub const fn criterion(self) -> Column {
        self.criterion
    }

    /// По возрастанию ли (`getAscendingOrder`).
    #[must_use]
    pub const fn ascending(self) -> bool {
        self.ascending
    }

    /// Каталоги первыми (`getFoldersFirst`).
    #[must_use]
    pub const fn folders_first(self) -> bool {
        self.folders_first
    }

    /// Задать критерий (`setCriterion`).
    pub const fn set_criterion(&mut self, criterion: Column) {
        self.criterion = criterion;
    }

    /// Задать направление (`setAscendingOrder`).
    pub const fn set_ascending(&mut self, ascending: bool) {
        self.ascending = ascending;
    }

    /// Задать размещение каталогов (`setFoldersFirst`).
    pub const fn set_folders_first(&mut self, folders_first: bool) {
        self.folders_first = folders_first;
    }
}

/// Настройки таблицы, читаемые из `preferences.xml` (умолчания 11.2 — из
/// `mc-prefs::defaults`; загрузка файла настроек — этап 11.16).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq)]
pub struct TableSettings {
    /// Масштаб иконок файлов (`file_table.icon_scale`, `FileIcons.scaleFactor`).
    pub icon_scale: f32,
    /// Показывать каталоги первыми.
    pub show_folders_first: bool,
    /// Показывать строку `..`.
    pub show_parent_folder: bool,
    /// Компактный размер (`1.5 KB` вместо `1,536 bytes`).
    pub compact_sizes: bool,
    /// Лексикографическая сортировка имён (иначе естественная).
    pub lexicographic: bool,
    /// Шаблон даты/времени `SimpleDateFormat`.
    pub date_pattern: String,
    /// Автоматический размер колонок.
    pub auto_size_columns: bool,
    /// Показывать скрытые файлы (`file_table.show_hidden_files`).
    pub show_hidden_files: bool,
    /// Показывать `.DS_Store` (`file_table.show_ds_store_files`).
    pub show_ds_store_files: bool,
    /// Показывать системные папки (`file_table.show_system_folders`).
    pub show_system_folders: bool,
}

impl Default for TableSettings {
    fn default() -> Self {
        Self {
            icon_scale: defaults::TABLE_ICON_SCALE,
            show_folders_first: defaults::SHOW_FOLDERS_FIRST,
            show_parent_folder: defaults::SHOW_PARENT_FOLDER,
            compact_sizes: defaults::DISPLAY_COMPACT_FILE_SIZE,
            lexicographic: defaults::FILES_LEXICOGRAPHIC_ORDER,
            date_pattern: format!("{} {}", defaults::DATE_FORMAT, defaults::TIME_FORMAT),
            auto_size_columns: defaults::AUTO_SIZE_COLUMNS,
            show_hidden_files: defaults::SHOW_HIDDEN_FILES,
            show_ds_store_files: defaults::SHOW_DS_STORE_FILES,
            show_system_folders: defaults::SHOW_SYSTEM_FOLDERS,
        }
    }
}

impl TableSettings {
    /// Прочитать настройки из [`Preferences`].
    #[must_use]
    pub fn from_preferences(preferences: &Preferences) -> Self {
        Self {
            icon_scale: preferences
                .get_float_or(MuPreference::TableIconScale, defaults::TABLE_ICON_SCALE)
                .unwrap_or(defaults::TABLE_ICON_SCALE),
            show_folders_first: preferences
                .get_boolean_or(MuPreference::ShowFoldersFirst, defaults::SHOW_FOLDERS_FIRST),
            show_parent_folder: preferences
                .get_boolean_or(MuPreference::ShowParentFolder, defaults::SHOW_PARENT_FOLDER),
            compact_sizes: preferences.get_boolean_or(
                MuPreference::DisplayCompactFileSize,
                defaults::DISPLAY_COMPACT_FILE_SIZE,
            ),
            lexicographic: preferences.get_boolean_or(
                MuPreference::FileComparatorUseLexicographicSort,
                defaults::FILES_LEXICOGRAPHIC_ORDER,
            ),
            date_pattern: date_format_string(preferences),
            auto_size_columns: preferences
                .get_boolean_or(MuPreference::AutoSizeColumns, defaults::AUTO_SIZE_COLUMNS),
            show_hidden_files: preferences
                .get_boolean_or(MuPreference::ShowHiddenFiles, defaults::SHOW_HIDDEN_FILES),
            show_ds_store_files: preferences
                .get_boolean_or(MuPreference::ShowDsStoreFiles, defaults::SHOW_DS_STORE_FILES),
            show_system_folders: preferences
                .get_boolean_or(MuPreference::ShowSystemFolders, defaults::SHOW_SYSTEM_FOLDERS),
        }
    }

    /// Размер иконки файла в логических пикселях (`FileIcons.getIconDimension`).
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn icon_size(&self) -> f32 {
        icons::icon_dimension(self.icon_scale) as f32
    }

    /// Маска [`format_size`] для колонки размера (`FileTableModel.getSizeFormat`).
    #[must_use]
    pub const fn size_format(&self) -> u32 {
        if self.compact_sizes {
            DIGITS_MEDIUM | UNIT_SHORT | INCLUDE_SPACE
        } else {
            DIGITS_FULL | UNIT_LONG | INCLUDE_SPACE
        }
    }

    /// Маска [`format_size`] для итога выделенных файлов (`StatusBar`).
    #[must_use]
    pub const fn selected_size_format(&self) -> u32 {
        if self.compact_sizes {
            DIGITS_MEDIUM | UNIT_SHORT | ROUND_TO_KB | INCLUDE_SPACE
        } else {
            DIGITS_FULL | UNIT_LONG | INCLUDE_SPACE
        }
    }

    /// Режим сравнения имён (`FileComparator.Mode`).
    #[must_use]
    pub const fn sort_mode(&self) -> Mode {
        Mode::from_lexicographic(self.lexicographic)
    }
}

/// Категория цвета строки (`FileTableCellRenderer.getColorIndex`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowCategory {
    /// Родительская строка `..` или каталог.
    Folder,
    /// Отмеченный файл.
    Marked,
    /// Символическая ссылка.
    Symlink,
    /// Скрытый файл.
    HiddenFile,
    /// Файл только для чтения.
    ReadOnly,
    /// Архив.
    Archive,
    /// Обычный файл.
    PlainFile,
}

/// Строка таблицы с заранее отформатированными ячейками.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone)]
pub struct FileRow {
    file: FileHandle,
    stat: FileStat,
    hidden: bool,
    archive: bool,
    parent: bool,
    icon: FileIcon,
    name: String,
    size_text: String,
    date_text: String,
    permissions_text: String,
    owner_text: String,
    group_text: String,
    sort_key: FileSortKey,
    marked: bool,
}

impl FileRow {
    /// Файл строки (`FileHandle`; для `..` — родительский каталог).
    #[must_use]
    pub const fn file(&self) -> &FileHandle {
        &self.file
    }

    /// Снимок атрибутов файла.
    #[must_use]
    pub const fn stat(&self) -> &FileStat {
        &self.stat
    }

    /// Имя файла (для `..` — `".."`).
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Строка `..` (родительский каталог).
    #[must_use]
    pub const fn is_parent(&self) -> bool {
        self.parent
    }

    /// Каталог ли файл.
    #[must_use]
    pub const fn is_directory(&self) -> bool {
        self.stat.is_directory
    }

    /// Символическая ли ссылка.
    #[must_use]
    pub const fn is_symlink(&self) -> bool {
        self.stat.is_symlink
    }

    /// Скрытый ли файл.
    #[must_use]
    pub const fn is_hidden(&self) -> bool {
        self.hidden
    }

    /// Иконка файла (`FileIcons.getFileIcon`).
    #[must_use]
    pub const fn icon(&self) -> FileIcon {
        self.icon
    }

    /// Является ли архивом (`File::is_archive`).
    #[must_use]
    pub const fn is_archive(&self) -> bool {
        self.archive
    }

    /// Отмечен ли файл (пробел/Insert в Java).
    #[must_use]
    pub const fn is_marked(&self) -> bool {
        self.marked
    }

    /// Права только для чтения (`FileTableCellRenderer.getColorIndex`):
    /// все выставленные биты — только биты чтения (`0444`).
    #[must_use]
    pub fn is_read_only(&self) -> bool {
        let permissions = self.stat.permissions.int_value();
        let read_bits = permissions & 0o444;
        permissions == read_bits && read_bits > 0
    }

    /// Текст ячейки для колонки; для `Extension` — пустая строка (иконка).
    #[must_use]
    pub fn cell_text(&self, column: Column) -> &str {
        match column {
            Column::Extension => "",
            Column::Name => &self.name,
            Column::Size => &self.size_text,
            Column::Date => &self.date_text,
            Column::Permissions => &self.permissions_text,
            Column::Owner => &self.owner_text,
            Column::Group => &self.group_text,
        }
    }

    /// Категория цвета строки (`getColorIndex`).
    #[must_use]
    pub fn category(&self) -> RowCategory {
        if self.parent {
            return RowCategory::Folder;
        }
        if self.marked {
            return RowCategory::Marked;
        }
        if self.stat.is_symlink {
            return RowCategory::Symlink;
        }
        if self.hidden {
            return RowCategory::HiddenFile;
        }
        if self.is_read_only() {
            return RowCategory::ReadOnly;
        }
        if self.stat.is_directory {
            return RowCategory::Folder;
        }
        if self.archive {
            return RowCategory::Archive;
        }
        RowCategory::PlainFile
    }
}

/// Свободное и полное место тома (`StatusBar.VolumeSpaceLabel`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VolumeSpace {
    /// Свободно байт; `None` — недоступно.
    pub free: Option<i64>,
    /// Полный объём байт; `None` — недоступно.
    pub total: Option<i64>,
}

/// Положение и ширина видимой колонки в раскладке таблицы.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnSpan {
    /// Колонка.
    pub column: Column,
    /// X относительно левого края таблицы.
    pub x: f32,
    /// Ширина колонки.
    pub width: f32,
}

/// Правка имени файла в ячейке таблицы (`FileTable.FilenameEditor`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilenameEdit {
    row: usize,
    text: String,
    selection: Option<(usize, usize)>,
}

impl FilenameEdit {
    /// Индекс редактируемой строки (`editingRow`).
    #[must_use]
    pub const fn row(&self) -> usize {
        self.row
    }

    /// Текущий текст поля имени.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Выделение при открытии (байтовые смещения; снимается после первого
    /// кадра — как `PathFieldContent.feedToPathField`).
    #[must_use]
    pub const fn selection(&self) -> Option<(usize, usize)> {
        self.selection
    }

    /// Задать текстовое состояние поля (снимает незапрошенное выделение).
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.selection = None;
    }

    /// Изменяемое содержимое поля (для `TextEdit`).
    pub const fn text_mut(&mut self) -> &mut String {
        &mut self.text
    }

    /// Забрать выделение для применения в поле ввода.
    pub const fn take_selection(&mut self) -> Option<(usize, usize)> {
        self.selection.take()
    }
}

/// Завершённая правка имени: файл и новое имя для `MoveJob` (`rename`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilenameRename {
    file: FileHandle,
    new_name: String,
    next_file: Option<FileHandle>,
}

impl FilenameRename {
    /// Файл, имя которого изменилось.
    #[must_use]
    pub const fn file(&self) -> &FileHandle {
        &self.file
    }

    /// Введённое имя (может совпадать с исходным).
    #[must_use]
    pub fn new_name(&self) -> &str {
        &self.new_name
    }

    /// Файл следующей строки при последовательном переименовании по Tab
    /// (`consecutiveRename` / `fileToBeSelected`).
    #[must_use]
    pub const fn next_file(&self) -> Option<&FileHandle> {
        self.next_file.as_ref()
    }
}

/// Состояние файловой таблицы одной панели (модель + выделение/отметки).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone)]
pub struct FileTable {
    columns: ColumnModel,
    settings: TableSettings,
    sort: SortInfo,
    date_format: CustomDateFormat,
    folder_url: Option<FileUrl>,
    folder: Option<FileHandle>,
    parent: Option<FileRow>,
    rows: Vec<FileRow>,
    selected: usize,
    error: Option<String>,
    volume: Option<VolumeSpace>,
    content_widths: [f32; COLUMN_COUNT],
    can_owner: bool,
    can_group: bool,
    owner_loaded: bool,
    group_loaded: bool,
    marked_count: usize,
    marked_size: i64,
    last_visible_rows: Option<Range<usize>>,
    text_measurer: Option<TextMeasurer>,
    scroll_to_selected: bool,
    quick_filter: Option<(String, Vec<usize>)>,
    filename_edit: Option<FilenameEdit>,
    pending_rename: Option<FilenameRename>,
    remembered_selections: HashMap<FileUrl, FileHandle>,
}

/// Измеритель ширины текста в шрифте таблицы (аналог `FontMetrics` Java).
#[derive(Clone)]
struct TextMeasurer(Arc<dyn Fn(&str) -> f32 + Send + Sync>);

impl std::fmt::Debug for TextMeasurer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("TextMeasurer")
    }
}

impl FileTable {
    /// Создать пустую таблицу с настройками и конфигурацией колонок по умолчанию.
    #[must_use]
    pub fn new(settings: TableSettings) -> Self {
        Self::with_configuration(settings, FileTableConfiguration::default())
    }

    /// Создать пустую таблицу с явной конфигурацией колонок.
    #[must_use]
    pub fn with_configuration(
        settings: TableSettings,
        configuration: FileTableConfiguration,
    ) -> Self {
        let date_format = CustomDateFormat::from_pattern(settings.date_pattern.clone());
        let sort = SortInfo::new(settings.show_folders_first);
        let columns = ColumnModel::new(&configuration);
        Self {
            columns,
            settings,
            sort,
            date_format,
            folder_url: None,
            folder: None,
            parent: None,
            rows: Vec::new(),
            selected: 0,
            error: None,
            volume: None,
            content_widths: [0.0; COLUMN_COUNT],
            can_owner: false,
            can_group: false,
            owner_loaded: false,
            group_loaded: false,
            marked_count: 0,
            marked_size: 0,
            last_visible_rows: None,
            text_measurer: None,
            scroll_to_selected: false,
            quick_filter: None,
            filename_edit: None,
            pending_rename: None,
            remembered_selections: HashMap::new(),
        }
    }

    /// Задать измерение ширины текста в шрифте таблицы (этап 11.3: реальные
    /// метрики шрифта вместо оценки `CHAR_WIDTH`) и пересчитать авто-ширины.
    pub fn set_text_measurer(&mut self, measurer: impl Fn(&str) -> f32 + Send + Sync + 'static) {
        self.text_measurer = Some(TextMeasurer(Arc::new(measurer)));
        self.recompute_content_widths();
    }

    /// Настройки таблицы.
    #[must_use]
    pub const fn settings(&self) -> &TableSettings {
        &self.settings
    }

    /// Модель колонок.
    #[must_use]
    pub const fn columns(&self) -> &ColumnModel {
        &self.columns
    }

    /// Текущая сортировка.
    #[must_use]
    pub const fn sort_info(&self) -> SortInfo {
        self.sort
    }

    /// Текущая локация (после первого `sync_location`/`load`).
    #[must_use]
    pub const fn folder_url(&self) -> Option<&FileUrl> {
        self.folder_url.as_ref()
    }

    /// Текущий каталог.
    #[must_use]
    pub const fn folder(&self) -> Option<&FileHandle> {
        self.folder.as_ref()
    }

    /// Сообщение об ошибке листинга (несуществующий каталог, недоступная схема).
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Место на томе текущего каталога.
    #[must_use]
    pub const fn volume_space(&self) -> Option<VolumeSpace> {
        self.volume
    }

    /// Строка `..`, если она показывается.
    #[must_use]
    pub const fn parent_row(&self) -> Option<&FileRow> {
        self.parent.as_ref()
    }

    /// Дочерние строки в порядке сортировки (без `..`).
    #[must_use]
    pub fn rows(&self) -> &[FileRow] {
        &self.rows
    }

    /// Число дочерних файлов (без `..`, `FileTableModel.getFileCount`).
    #[must_use]
    pub const fn file_count(&self) -> usize {
        self.rows.len()
    }

    /// Есть ли строка `..`.
    #[must_use]
    pub const fn has_parent_folder(&self) -> bool {
        self.parent.is_some()
    }

    /// Общее число строк, включая `..` (`getRowCount`).
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.rows.len() + usize::from(self.parent.is_some())
    }

    /// Строка по индексу с учётом `..` (`getCachedFileAtRow`).
    #[must_use]
    pub fn row(&self, index: usize) -> Option<&FileRow> {
        if self.parent.is_some() {
            if index == 0 {
                return self.parent.as_ref();
            }
            self.rows.get(index - 1)
        } else {
            self.rows.get(index)
        }
    }

    /// Индекс первой отмечаемой строки (`getFirstMarkableRow`).
    #[must_use]
    pub const fn first_markable_row(&self) -> usize {
        if self.parent.is_some() { 1 } else { 0 }
    }

    /// Индекс выбранной строки (`currentRow`).
    #[must_use]
    pub const fn selected_row(&self) -> usize {
        self.selected
    }

    /// Выбранный файл; `None` для `..` или пустой таблицы (`getSelectedFile`).
    #[must_use]
    pub fn selected_file(&self) -> Option<&FileHandle> {
        let row = self.row(self.selected)?;
        (!row.is_parent()).then_some(row.file())
    }

    /// Выбрать строку по индексу; `false`, если индекс вне диапазона.
    pub fn select_row(&mut self, index: usize) -> bool {
        if index < self.row_count() {
            self.selected = index;
            true
        } else {
            false
        }
    }

    /// Выбрать файл по равенству `FileHandle`; индекс сохраняется при неудаче.
    pub fn select_file(&mut self, file: &FileHandle) -> bool {
        let offset = usize::from(self.parent.is_some());
        if self.parent.as_ref().is_some_and(|row| row.file() == file) {
            self.selected = 0;
            return true;
        }
        if let Some(position) = self.rows.iter().position(|row| row.file() == file) {
            self.selected = position + offset;
            true
        } else {
            false
        }
    }

    /// Отмечен ли файл в строке (`isRowMarked`); `..` не отмечается.
    #[must_use]
    pub fn row_marked(&self, index: usize) -> bool {
        self.row(index).is_some_and(|row| !row.is_parent() && row.is_marked())
    }

    /// Отметить/снять отметку строки (`setRowMarked`); `..` игнорируется.
    pub fn set_row_marked(&mut self, index: usize, marked: bool) -> bool {
        let changes = {
            let Some(row) = self.row(index) else {
                return false;
            };
            if row.is_parent() || row.is_marked() == marked {
                return false;
            }
            let size = if row.is_directory() { 0 } else { row.stat.size.max(0) };
            (size, row.is_marked())
        };
        if let Some(row) = self.row_mut(index) {
            row.marked = marked;
        }
        if marked {
            self.marked_count += 1;
            self.marked_size += changes.0;
        } else {
            self.marked_count = self.marked_count.saturating_sub(1);
            self.marked_size -= changes.0;
        }
        true
    }

    /// Переключить отметку строки.
    pub fn toggle_row_marked(&mut self, index: usize) -> bool {
        let marked = self.row_marked(index);
        self.set_row_marked(index, !marked)
    }

    /// Отметить/снять диапазон строк включительно (`setRangeMarked`), в любом
    /// порядке границ.
    pub fn set_range_marked(&mut self, start: usize, end: usize, marked: bool) {
        let range = if start <= end { start..=end } else { end..=start };
        for index in range {
            self.set_row_marked(index, marked);
        }
    }

    fn row_mut(&mut self, index: usize) -> Option<&mut FileRow> {
        if self.parent.is_some() {
            if index == 0 {
                return self.parent.as_mut();
            }
            self.rows.get_mut(index - 1)
        } else {
            self.rows.get_mut(index)
        }
    }

    /// Число отмеченных файлов (`getNbMarkedFiles`).
    #[must_use]
    pub const fn marked_count(&self) -> usize {
        self.marked_count
    }

    /// Суммарный размер отмеченных файлов (`getTotalMarkedSize` без размеров
    /// каталогов).
    #[must_use]
    pub const fn marked_total_size(&self) -> i64 {
        self.marked_size
    }

    /// Отмеченные файлы в порядке строк (`getMarkedFiles`).
    #[must_use]
    pub fn marked_files(&self) -> Vec<FileHandle> {
        self.rows.iter().filter(|row| row.is_marked()).map(|row| row.file().clone()).collect()
    }

    /// Выбранные файлы как в `FileTable.getSelectedFiles`: отмеченные, а если
    /// отметок нет — выбранный файл (без `..`).
    #[must_use]
    pub fn selected_files(&self) -> Vec<FileHandle> {
        let marked = self.marked_files();
        if marked.is_empty() { self.selected_file().cloned().into_iter().collect() } else { marked }
    }

    /// Включить/выключить колонку (`setColumnEnabled`).
    pub fn set_column_enabled(&mut self, column: Column, enabled: bool) {
        self.columns.set_enabled(column, enabled);
        self.update_columns_visibility();
        if enabled {
            self.ensure_owner_group_cells();
        }
        if self.sort.criterion == column && !self.columns.is_visible(column) {
            self.sort.set_criterion(Column::Name);
            self.resort();
        }
    }

    /// Можно ли включить колонку (`isColumnDisplayable`): Owner/Group — только
    /// если ФС их отдаёт.
    #[must_use]
    pub const fn is_column_displayable(&self, column: Column) -> bool {
        match column {
            Column::Owner => self.can_owner,
            Column::Group => self.can_group,
            _ => true,
        }
    }

    /// Переставить колонку в заголовке (перетаскивание, порядок колонок).
    pub fn move_column(&mut self, column: Column, target: Column) {
        self.columns.move_column(column, target);
    }

    /// Показывать ли скрытые файлы (`file_table.show_hidden_files`).
    pub const fn set_show_hidden_files(&mut self, show: bool) {
        self.settings.show_hidden_files = show;
    }

    /// Видима ли колонка (`isColumnVisible`).
    #[must_use]
    pub const fn is_column_visible(&self, column: Column) -> bool {
        self.columns.is_visible(column)
    }

    /// Включена ли колонка (`isColumnEnabled`).
    #[must_use]
    pub const fn is_column_enabled(&self, column: Column) -> bool {
        self.columns.is_enabled(column)
    }

    /// Видимые колонки в порядке отображения.
    #[must_use]
    pub fn visible_columns(&self) -> Vec<Column> {
        self.columns.visible_columns()
    }

    /// Ширина колонки (после последней раскладки/настройки).
    #[must_use]
    pub const fn column_width(&self, column: Column) -> f32 {
        self.columns.width(column)
    }

    /// Задать ширину колонки; возвращает фактическую ширину.
    pub const fn set_column_width(&mut self, column: Column, width: f32) -> f32 {
        self.columns.set_width(column, width)
    }

    /// Включить/выключить автоматическую ширину колонок.
    pub const fn set_auto_size_columns(&mut self, enabled: bool) {
        self.settings.auto_size_columns = enabled;
    }

    /// Включена ли автоматическая ширина колонок.
    #[must_use]
    pub const fn auto_size_columns(&self) -> bool {
        self.settings.auto_size_columns
    }

    /// Сортировать по колонке: повторный выбор того же критерия меняет
    /// направление (`FileTable.sortBy(Column)`).
    pub fn sort_by_column(&mut self, column: Column) {
        if column == self.sort.criterion {
            self.reverse_sort_order();
        } else {
            self.sort_by(column, true);
        }
    }

    /// Сортировать по критерию и направлению, сохранив `folders_first`.
    /// Критерий/направление игнорируются, если колонка не видима.
    pub fn sort_by(&mut self, criterion: Column, ascending: bool) {
        self.sort_by_with_folders_first(criterion, ascending, self.sort.folders_first);
    }

    /// Полная форма `FileTable.sortBy(Column, boolean, boolean)`.
    pub fn sort_by_with_folders_first(
        &mut self,
        criterion: Column,
        ascending: bool,
        folders_first: bool,
    ) {
        if criterion == self.sort.criterion
            && ascending == self.sort.ascending
            && folders_first == self.sort.folders_first
        {
            return;
        }
        self.sort.set_folders_first(folders_first);
        if self.columns.is_visible(criterion) {
            self.sort.set_criterion(criterion);
            self.sort.set_ascending(ascending);
        }
        self.resort();
    }

    /// Включить/выключить сортировку каталогов первыми
    /// (`FileTable.setFoldersFirst`).
    pub fn set_folders_first(&mut self, folders_first: bool) {
        let criterion = self.sort.criterion;
        let ascending = self.sort.ascending;
        self.sort_by_with_folders_first(criterion, ascending, folders_first);
    }

    /// Перечитать текущий каталог (`FileTable` refresh), сохранив локацию.
    pub fn reload(&mut self, vfs: &Vfs, translator: &Translator) {
        if let Some(url) = self.folder_url.clone() {
            self.load(vfs, &url, translator);
        }
    }

    /// Начать правку имени выбранной строки (`FileTable.editCurrentFilename`):
    /// поле заполняется именем файла с выделением имени без расширения
    /// (`selectDestinationFilename`). Для строки `..` и пустой таблицы — `false`.
    pub fn begin_filename_edit(&mut self) -> bool {
        let Some(file) = self.selected_file().cloned() else {
            return false;
        };
        let content = crate::dialogs::select_destination_filename(&file, file.name(), 0);
        self.filename_edit = Some(FilenameEdit {
            row: self.selected,
            text: content.path().to_owned(),
            selection: Some(content.selection()),
        });
        true
    }

    /// Текущая правка имени (`None`, если таблица не редактируется).
    #[must_use]
    pub const fn filename_edit(&self) -> Option<&FilenameEdit> {
        self.filename_edit.as_ref()
    }

    /// Текущая правка имени для изменения текста полем ввода.
    pub const fn filename_edit_mut(&mut self) -> Option<&mut FilenameEdit> {
        self.filename_edit.as_mut()
    }

    /// Прервать правку имени (`cancelCellEditing`): Esc или потеря фокуса.
    pub fn cancel_filename_edit(&mut self) {
        self.filename_edit = None;
    }

    /// Вернуть правку имени в таблицу (после отрисовки поля ввода).
    pub fn set_filename_edit(&mut self, edit: FilenameEdit) {
        self.filename_edit = Some(edit);
    }

    /// Завершить правку имени и запомнить запрос переименования (`rename`).
    ///
    /// `consecutive` — нажата Tab (`consecutiveRename`): запоминается файл
    /// следующей строки, чтобы продолжить правку после задания.
    pub fn commit_filename_edit(&mut self, consecutive: bool) -> bool {
        let Some(edit) = self.filename_edit.take() else {
            return false;
        };
        let Some(row) = self.row(edit.row) else {
            return false;
        };
        if row.is_parent() {
            return false;
        }
        let file = row.file().clone();
        let next_file = if consecutive {
            self.row(edit.row + 1).filter(|row| !row.is_parent()).map(|row| row.file().clone())
        } else {
            None
        };
        self.pending_rename = Some(FilenameRename { file, new_name: edit.text, next_file });
        true
    }

    /// Забрать завершённую правку для запуска `MoveJob` (`rename`).
    pub const fn take_filename_rename(&mut self) -> Option<FilenameRename> {
        self.pending_rename.take()
    }

    /// Включить/выключить показ строки `..` (`ToggleShowParentFolder`).
    pub const fn set_show_parent_folder(&mut self, show: bool) {
        self.settings.show_parent_folder = show;
    }

    /// Поменять направление сортировки (`reverseSortOrder`).
    pub fn reverse_sort_order(&mut self) {
        self.sort.set_ascending(!self.sort.ascending);
        self.resort();
    }

    /// Пересортировать строки, сохранив выбранный файл.
    fn resort(&mut self) {
        let selected_parent = self.parent.is_some() && self.selected == 0;
        let selected_file = if selected_parent {
            None
        } else {
            self.row(self.selected).filter(|row| !row.is_parent()).map(|row| row.file().clone())
        };
        let comparator = FileComparator::new(
            self.sort.criterion.criterion(),
            self.sort.ascending,
            self.sort.folders_first,
        )
        .with_mode(self.settings.sort_mode());
        self.rows
            .sort_by(|first, second| comparator.compare_keys(&first.sort_key, &second.sort_key));
        let offset = usize::from(self.parent.is_some());
        if selected_parent {
            self.selected = 0;
        } else if let Some(file) = selected_file
            && let Some(position) = self.rows.iter().position(|row| row.file() == &file)
        {
            self.selected = position + offset;
        }
        self.selected = self.selected.min(self.row_count().saturating_sub(1));
        self.quick_filter = None;
    }

    /// Загрузить каталог, если локация изменилась или требуется перезагрузка
    /// (включили Owner/Group — ячейки дозаполняются без перезагрузки, поэтому
    /// здесь только смена локации).
    pub fn sync_location(&mut self, vfs: &Vfs, url: &FileUrl, translator: &Translator) {
        if self.folder_url.as_ref() != Some(url) {
            self.load(vfs, url, translator);
        }
    }

    /// Загрузить каталог `url` и пересортировать строки.
    pub fn load(&mut self, vfs: &Vfs, url: &FileUrl, translator: &Translator) {
        // Возврат в ранее открытый каталог сохраняет выбор (в Java при переходе
        // вверх выбирается покинутый каталог).
        let previous_folder = self.folder.clone();
        let same_folder = self.folder_url.as_ref() == Some(url);
        let previous_selected = self.selected;
        if let Some(previous_url) = self.folder_url.clone()
            && let Some(file) = self.selected_file().cloned()
        {
            self.remembered_selections.insert(previous_url, file);
        }
        self.folder_url = Some(url.clone());
        self.error = None;
        self.parent = None;
        self.rows.clear();
        self.selected = 0;
        self.volume = None;
        self.marked_count = 0;
        self.marked_size = 0;
        self.owner_loaded = false;
        self.group_loaded = false;
        self.last_visible_rows = None;
        self.quick_filter = None;
        self.filename_edit = None;
        self.pending_rename = None;

        let folder = match vfs.file(url) {
            Ok(folder) => folder,
            Err(error) => {
                self.folder = None;
                self.can_owner = false;
                self.can_group = false;
                self.update_columns_visibility();
                self.error = Some(error.to_string());
                return;
            }
        };
        self.folder = Some(folder.clone());
        if !folder.exists() {
            self.can_owner = false;
            self.can_group = false;
            self.update_columns_visibility();
            self.error = Some(translator.get("folder_does_not_exist"));
            return;
        }
        let folder_stat = FileStat::of(&*folder);
        if self.settings.show_parent_folder {
            self.parent =
                folder.parent().map(|parent_file| self.build_parent_row(parent_file, &folder_stat));
        }
        let children = match folder.children_with_stat() {
            Ok(children) => children,
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
        let capability_file = children.first().map_or(&folder, |(file, _)| file);
        self.can_owner = capability_file.can_get_owner();
        self.can_group = capability_file.can_get_group();
        self.update_columns_visibility();
        if !self.columns.is_visible(self.sort.criterion) {
            self.sort.set_criterion(Column::Name);
        }
        let include_owner = self.columns.is_enabled(Column::Owner) && self.can_owner;
        let include_group = self.columns.is_enabled(Column::Group) && self.can_group;
        let size_format = self.settings.size_format();
        self.rows.reserve(children.len());
        let show_hidden = self.settings.show_hidden_files;
        let show_ds_store = self.settings.show_ds_store_files;
        let show_system = self.settings.show_system_folders;
        for (file, stat) in children {
            let name = file.name().to_owned();
            let hidden = file.is_hidden();
            // ConfigurableFolderFilter: скрытые, `.DS_Store` и системные папки
            // отфильтровываются по настройкам (умолчания — из `mc-prefs`).
            if !show_hidden && hidden {
                continue;
            }
            if !show_ds_store && name == ".DS_Store" {
                continue;
            }
            if !show_system && file.is_system() {
                continue;
            }
            let extension = file.extension().map(str::to_owned);
            let owner = if include_owner { file.owner().map(str::to_owned) } else { None };
            let group = if include_group { file.group().map(str::to_owned) } else { None };
            let size_text = if stat.is_directory {
                DIRECTORY_SIZE_STRING.to_owned()
            } else {
                format_size(stat.size, size_format, translator)
            };
            let date_text = self.date_format.format(stat.date);
            let permissions_text = stat.permissions_string();
            let icon = icons::file_icon(&file, &stat, false);
            let archive = file.is_archive();
            let sort_key = FileSortKey {
                name: name.clone(),
                is_directory: stat.is_directory,
                size: stat.size,
                date: stat.date,
                extension,
                permissions: stat.permissions.int_value(),
                owner: owner.clone(),
                group: group.clone(),
            };
            self.rows.push(FileRow {
                file,
                stat,
                hidden,
                archive,
                parent: false,
                icon,
                name,
                size_text,
                date_text,
                permissions_text,
                owner_text: owner.unwrap_or_default(),
                group_text: group.unwrap_or_default(),
                sort_key,
                marked: false,
            });
        }
        self.owner_loaded = include_owner;
        self.group_loaded = include_group;
        self.volume =
            Some(VolumeSpace { free: folder.free_space().ok(), total: folder.total_space().ok() });
        self.recompute_content_widths();
        self.resort();
        self.selected = 0;
        let came_from_child = previous_folder
            .filter(|folder| folder.parent().is_some_and(|parent| parent.url() == url));
        if came_from_child.is_some_and(|folder| self.select_file(&folder)) {
            self.scroll_to_selected = true;
        } else if let Some(file) = self.remembered_selections.get(url).cloned()
            && self.select_file(&file)
        {
            self.scroll_to_selected = true;
        } else if same_folder {
            // Перезагрузка того же каталога (после удаления файла): если
            // выбранного файла больше нет, остаёмся на том же индексе
            // (`FolderChangeThread`: `currentRow < rowCount ? currentRow : rowCount - 1`).
            self.selected = previous_selected.min(self.row_count().saturating_sub(1));
        }
    }

    fn build_parent_row(&self, parent_file: FileHandle, folder_stat: &FileStat) -> FileRow {
        let date_text = self.date_format.format(folder_stat.date);
        FileRow {
            file: parent_file,
            stat: FileStat { is_directory: true, ..*folder_stat },
            hidden: false,
            archive: false,
            parent: true,
            icon: FileIcon::PARENT,
            name: "..".to_owned(),
            size_text: DIRECTORY_SIZE_STRING.to_owned(),
            date_text,
            permissions_text: String::new(),
            owner_text: String::new(),
            group_text: String::new(),
            sort_key: FileSortKey {
                name: "..".to_owned(),
                is_directory: true,
                ..FileSortKey::default()
            },
            marked: false,
        }
    }

    fn update_columns_visibility(&mut self) {
        let can_owner = self.can_owner;
        let can_group = self.can_group;
        self.columns.update_visibility(|column| match column {
            Column::Owner => can_owner,
            Column::Group => can_group,
            _ => true,
        });
    }

    fn ensure_owner_group_cells(&mut self) {
        let need_owner =
            self.columns.is_enabled(Column::Owner) && self.can_owner && !self.owner_loaded;
        let need_group =
            self.columns.is_enabled(Column::Group) && self.can_group && !self.group_loaded;
        if !need_owner && !need_group {
            return;
        }
        for row in &mut self.rows {
            if need_owner {
                let owner = row.file().owner().map(str::to_owned);
                row.owner_text = owner.clone().unwrap_or_default();
                row.sort_key.owner = owner;
            }
            if need_group {
                let group = row.file().group().map(str::to_owned);
                row.group_text = group.clone().unwrap_or_default();
                row.sort_key.group = group;
            }
        }
        if need_owner {
            self.owner_loaded = true;
        }
        if need_group {
            self.group_loaded = true;
        }
        self.recompute_content_widths();
    }

    #[allow(clippy::cast_precision_loss)]
    fn recompute_content_widths(&mut self) {
        let mut widths = [0.0_f32; COLUMN_COUNT];
        let mut measure = |row: &FileRow| {
            for column in Column::ALL {
                if column == Column::Extension || column == Column::Name {
                    continue;
                }
                let text = row.cell_text(column);
                let width = self.text_measurer.as_ref().map_or_else(
                    || text.chars().count() as f32 * CHAR_WIDTH,
                    |measurer| (measurer.0)(text),
                );
                let slot = &mut widths[column.index()];
                if width > *slot {
                    *slot = width;
                }
            }
        };
        if let Some(parent) = &self.parent {
            measure(parent);
        }
        for row in &self.rows {
            measure(row);
        }
        self.content_widths = widths;
    }

    /// Разложить видимые колонки по ширине таблицы (`doLayout`/`doAutoLayout`).
    pub fn layout_columns(&mut self, total_width: f32) -> Vec<ColumnSpan> {
        self.layout_columns_with_header_widths(total_width, &[0.0; COLUMN_COUNT])
    }

    /// То же, что [`Self::layout_columns`], но авто-ширина колонок учитывает
    /// ширину их заголовков (подпись + стрелка сортировки), чтобы подписи не
    /// обрезались.
    pub fn layout_columns_with_header_widths(
        &mut self,
        total_width: f32,
        header_widths: &[f32; COLUMN_COUNT],
    ) -> Vec<ColumnSpan> {
        let total_width = total_width.max(0.0);
        let mut content_widths = self.content_widths;
        for (content, header) in content_widths.iter_mut().zip(header_widths) {
            *content = content.max(*header);
        }
        let icon_width = self.settings.icon_size();
        if self.settings.auto_size_columns {
            self.columns.auto_layout_with_icon_width(
                total_width,
                &content_widths,
                true,
                icon_width,
            );
        } else if !self.columns.were_column_sizes_set() {
            self.columns.auto_layout_with_icon_width(
                total_width,
                &content_widths,
                false,
                icon_width,
            );
        } else {
            self.columns.static_layout(total_width);
        }
        let mut spans = Vec::with_capacity(COLUMN_COUNT);
        let mut x = 0.0;
        for column in self.columns.visible_columns() {
            let width = self.columns.width(column);
            spans.push(ColumnSpan { column, x, width });
            x += width;
        }
        spans
    }

    /// Запомнить видимый диапазон строк последнего кадра (для проверки
    /// виртуализации).
    pub const fn set_last_visible_rows(&mut self, rows: Option<Range<usize>>) {
        self.last_visible_rows = rows;
    }

    /// Видимый диапазон строк последнего кадра рендера.
    #[must_use]
    pub fn last_visible_rows(&self) -> Option<Range<usize>> {
        self.last_visible_rows.clone()
    }

    /// Индексы строк, совпавших с запросом быстрого поиска (без `..`).
    /// Результат кэшируется до смены запроса/каталога/сортировки, чтобы не
    /// пересчитывать `to_lowercase` по всем строкам каждый кадр.
    pub fn quick_filter_rows(&mut self, query: &str) -> &[usize] {
        let needs_recompute = self.quick_filter.as_ref().is_none_or(|(cached, _)| cached != query);
        if needs_recompute {
            let needle = query.to_lowercase();
            let rows: Vec<usize> = (0..self.row_count())
                .filter(|index| {
                    self.row(*index).is_some_and(|row| {
                        !row.is_parent() && row.name().to_lowercase().contains(&needle)
                    })
                })
                .collect();
            self.quick_filter = Some((query.to_owned(), rows));
        }
        self.quick_filter.as_ref().map_or(&[], |(_, rows)| rows.as_slice())
    }

    /// Запросить прокрутку к выбранной строке на следующем кадре (быстрый
    /// поиск, клавиатурная навигация — `FileTable.scrollToRow`).
    pub const fn request_scroll_to_selected(&mut self) {
        self.scroll_to_selected = true;
    }

    /// Забрать запрос прокрутки к выбранной строке (один раз).
    pub const fn take_scroll_to_selected(&mut self) -> bool {
        let requested = self.scroll_to_selected;
        self.scroll_to_selected = false;
        requested
    }

    /// Текст левой части статус-бара (`StatusBar.updateSelectedFilesInfo`).
    #[must_use]
    pub fn selected_files_text(&self, translator: &Translator) -> String {
        if self.file_count() == 0 {
            return " ".to_owned();
        }
        let selected_file = self.selected_file();
        let selected_count =
            if self.marked_count == 0 && selected_file.is_some() { 1 } else { self.marked_count };
        let mut text = translator.get_with_params(
            "status_bar.selected_files",
            &[&selected_count.to_string(), &self.file_count().to_string()],
        );
        if self.marked_count > 0 {
            let _ = write!(
                text,
                " - {}",
                format_size(
                    self.marked_total_size(),
                    self.settings.selected_size_format(),
                    translator
                )
            );
        }
        if let Some(file) = selected_file {
            let _ = write!(text, " - {}", file.name());
        }
        text
    }

    /// Текст правой части статус-бара — место на томе (`VolumeSpaceLabel`).
    #[must_use]
    pub fn volume_text(&self, translator: &Translator) -> String {
        let Some(volume) = self.volume else {
            return String::new();
        };
        let format =
            |value: i64| format_size(value, DIGITS_MEDIUM | UNIT_SHORT | INCLUDE_SPACE, translator);
        match (volume.free, volume.total) {
            (Some(free), Some(total)) => {
                let both = format!("{} / {}", format(free), format(total));
                translator.get_with_params("status_bar.volume_free", &[&both])
            }
            (None, Some(total)) => {
                translator.get_with_params("status_bar.volume_capacity", &[&format(total)])
            }
            (Some(free), None) => {
                translator.get_with_params("status_bar.volume_free", &[&format(free)])
            }
            (None, None) => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vfs::Vfs;
    use mc_prefs::Preferences;
    use mc_testkit::TempDir;
    use mc_translator::Locale;

    fn translator() -> Translator {
        Translator::bundled(&Locale::english()).expect("translator")
    }

    fn url(location: &str) -> FileUrl {
        Vfs::new().parse(location).expect("url")
    }

    fn temp_table() -> (TempDir, Vfs, FileUrl) {
        let dir = TempDir::new("gui-table").expect("temp dir");
        std::fs::write(dir.path().join("b.txt"), b"bb").expect("write");
        std::fs::write(dir.path().join("a.txt"), b"a").expect("write");
        std::fs::write(dir.path().join(".hidden"), b"x").expect("write");
        std::fs::create_dir(dir.path().join("folder")).expect("mkdir");
        let vfs = Vfs::new();
        let url = vfs.parse(dir.path().to_str().expect("utf8")).expect("parse");
        (dir, vfs, url)
    }

    fn names(table: &FileTable) -> Vec<&str> {
        table.rows().iter().map(FileRow::name).collect()
    }

    #[test]
    fn column__ordinals_and_labels__match_java_order() {
        assert_eq!(Column::ALL.len(), COLUMN_COUNT);
        for (index, column) in Column::ALL.into_iter().enumerate() {
            assert_eq!(column.index(), index);
            assert_eq!(Column::from_ordinal(index), Some(column));
        }
        assert_eq!(Column::from_ordinal(COLUMN_COUNT), None);
        assert!(Column::Name.label(&translator()).contains("Name"));
        assert!(Column::Extension.label(&translator()).contains("Extension"));
        assert!(Column::Owner.label(&translator()).contains("Owner"));
    }

    #[test]
    fn column__visibility_minimum_and_criterion__match_java() {
        assert!(!Column::Owner.show_by_default());
        assert!(!Column::Group.show_by_default());
        assert!(Column::Name.show_by_default());
        assert!(Column::Extension.show_by_default());
        assert!(!Column::Name.has_minimum_width());
        assert_eq!(Column::Name.minimum_width(), 0.0);
        assert!(Column::Size.has_minimum_width());
        assert_eq!(Column::Size.minimum_width(), STANDARD_MINIMUM_COLUMN_WIDTH);
        assert!(Column::Owner.is_conditional());
        assert!(!Column::Size.is_conditional());
        assert_eq!(Column::Date.criterion(), Criterion::Date);
        assert_eq!(Column::Group.criterion(), Criterion::Group);
    }

    #[test]
    fn configuration__default__enables_java_columns_and_positions() {
        let configuration = FileTableConfiguration::default();
        assert!(configuration.is_enabled(Column::Name));
        assert!(configuration.is_enabled(Column::Extension));
        assert!(!configuration.is_enabled(Column::Owner));
        assert_eq!(configuration.width(Column::Name), 0.0);
        for column in Column::ALL {
            assert_eq!(configuration.position(column), column.index());
        }
        let mut custom = FileTableConfiguration::default();
        custom.set_enabled(Column::Owner, true);
        custom.set_width(Column::Owner, 90.0);
        custom.set_position(Column::Owner, 0);
        assert!(custom.is_enabled(Column::Owner));
        assert_eq!(custom.width(Column::Owner), 90.0);
        assert_eq!(custom.position(Column::Owner), 0);
    }

    #[test]
    fn column_model__new__forces_name_and_sorts_by_position() {
        let mut configuration = FileTableConfiguration::default();
        configuration.set_enabled(Column::Name, false);
        configuration.set_enabled(Column::Owner, true);
        configuration.set_position(Column::Owner, 0);
        configuration.set_position(Column::Size, 1);
        configuration.set_width(Column::Size, 2.0);
        let model = ColumnModel::new(&configuration);
        assert!(model.is_enabled(Column::Name));
        assert!(model.is_visible(Column::Name));
        assert_eq!(model.order()[0], Column::Extension);
        assert_eq!(model.order()[1], Column::Owner);
        assert_eq!(model.order()[2], Column::Name);
        assert_eq!(model.order()[3], Column::Size);
        assert_eq!(model.width(Column::Size), STANDARD_MINIMUM_COLUMN_WIDTH);
        assert!(model.were_column_sizes_set());
        assert_eq!(model.configuration().position(Column::Owner), 1);
    }

    #[test]
    fn column_model__visibility_and_enabled__follow_displayable() {
        let mut model = ColumnModel::new(&FileTableConfiguration::default());
        model.set_enabled(Column::Owner, true);
        model.update_visibility(|column| column != Column::Owner);
        assert!(model.is_enabled(Column::Owner));
        assert!(!model.is_visible(Column::Owner));
        model.update_visibility(|_| true);
        assert!(model.is_visible(Column::Owner));
        model.set_enabled(Column::Name, false);
        assert!(model.is_enabled(Column::Name));
        model.set_enabled(Column::Size, false);
        model.update_visibility(|_| true);
        assert!(!model.is_enabled(Column::Size));
        assert_eq!(
            model.visible_columns(),
            vec![Column::Extension, Column::Name, Column::Date, Column::Permissions, Column::Owner,]
        );
    }

    #[test]
    fn column_model__widths_and_layouts__work() {
        let mut configuration = FileTableConfiguration::default();
        configuration.set_width(Column::Date, 120.0);
        let mut model = ColumnModel::new(&configuration);
        assert!(model.were_column_sizes_set());
        assert_eq!(model.set_width(Column::Extension, 1.0), STANDARD_MINIMUM_COLUMN_WIDTH);
        let snapshot = model.configuration();
        assert_eq!(snapshot.width(Column::Date), 120.0);
        assert_eq!(snapshot.position(Column::Name), 1);

        let mut widths = [0.0; COLUMN_COUNT];
        widths[Column::Size.index()] = 100.0;
        model.auto_layout(500.0, &widths, true);
        assert_eq!(
            model.width(Column::Extension),
            2.0_f32.mul_add(CELL_BORDER_WIDTH, ICON_COLUMN_WIDTH)
        );
        assert_eq!(model.width(Column::Size), 2.0_f32.mul_add(CELL_BORDER_WIDTH, 100.0));
        assert!(model.width(Column::Name) >= RESERVED_NAME_COLUMN_WIDTH);
        let sum: f32 = model.visible_columns().iter().map(|column| model.width(*column)).sum();
        assert!((sum - 500.0).abs() < 0.01);

        model.auto_layout_with_icon_width(500.0, &widths, true, 24.0);
        assert_eq!(model.width(Column::Extension), 2.0_f32.mul_add(CELL_BORDER_WIDTH, 24.0));

        model.auto_layout(200.0, &widths, false);
        assert_eq!(model.width(Column::Name), RESERVED_NAME_COLUMN_WIDTH);

        let mut static_model = ColumnModel::new(&configuration);
        static_model.static_layout(500.0);
        assert!((static_model.width(Column::Name) - 380.0).abs() < 0.01);
        let total: f32 =
            static_model.visible_columns().iter().map(|column| static_model.width(*column)).sum();
        static_model.static_layout(total);
        assert!((static_model.width(Column::Name) - 380.0).abs() < 0.01);

        let mut clamp = FileTableConfiguration::default();
        clamp.set_width(Column::Date, 600.0);
        let mut clamp_model = ColumnModel::new(&clamp);
        clamp_model.static_layout(500.0);
        assert_eq!(clamp_model.width(Column::Name), RESERVED_NAME_COLUMN_WIDTH);
    }

    #[test]
    fn sort_info__setters__update_fields() {
        let mut info = SortInfo::new(true);
        assert_eq!(info.criterion(), Column::Name);
        assert!(info.ascending());
        assert!(info.folders_first());
        info.set_criterion(Column::Size);
        info.set_ascending(false);
        info.set_folders_first(false);
        assert_eq!(info.criterion(), Column::Size);
        assert!(!info.ascending());
        assert!(!info.folders_first());
    }

    #[test]
    fn settings__defaults_and_preferences__read_values() {
        let settings = TableSettings::default();
        assert_eq!(settings.show_folders_first, defaults::SHOW_FOLDERS_FIRST);
        assert_eq!(settings.show_parent_folder, defaults::SHOW_PARENT_FOLDER);
        assert_eq!(settings.compact_sizes, defaults::DISPLAY_COMPACT_FILE_SIZE);
        assert_eq!(settings.lexicographic, defaults::FILES_LEXICOGRAPHIC_ORDER);
        assert_eq!(settings.auto_size_columns, defaults::AUTO_SIZE_COLUMNS);
        assert_eq!(settings.sort_mode(), Mode::Natural);
        assert_eq!(settings.size_format(), DIGITS_MEDIUM | UNIT_SHORT | INCLUDE_SPACE);
        assert_eq!(
            settings.selected_size_format(),
            DIGITS_MEDIUM | UNIT_SHORT | ROUND_TO_KB | INCLUDE_SPACE
        );

        let mut full = settings;
        full.compact_sizes = false;
        assert_eq!(full.size_format(), DIGITS_FULL | UNIT_LONG | INCLUDE_SPACE);
        assert_eq!(full.selected_size_format(), DIGITS_FULL | UNIT_LONG | INCLUDE_SPACE);
        full.lexicographic = true;
        assert_eq!(full.sort_mode(), Mode::Lexicographic);

        let dir = TempDir::new("gui-settings").expect("temp dir");
        let prefs = Preferences::new(dir.path().join("preferences.xml")).expect("prefs");
        prefs.set_boolean(MuPreference::ShowFoldersFirst, false);
        prefs.set_boolean(MuPreference::ShowParentFolder, false);
        prefs.set_boolean(MuPreference::DisplayCompactFileSize, false);
        prefs.set_boolean(MuPreference::FileComparatorUseLexicographicSort, true);
        prefs.set_boolean(MuPreference::AutoSizeColumns, false);
        prefs.set_float(MuPreference::TableIconScale, 1.5);
        let from_prefs = TableSettings::from_preferences(&prefs);
        assert!(!from_prefs.show_folders_first);
        assert!(!from_prefs.show_parent_folder);
        assert!(!from_prefs.compact_sizes);
        assert!(from_prefs.lexicographic);
        assert!(!from_prefs.auto_size_columns);
        assert!((from_prefs.icon_scale - 1.5).abs() < f32::EPSILON);
        assert!((from_prefs.icon_size() - 24.0).abs() < f32::EPSILON);
        assert_eq!(
            from_prefs.date_pattern,
            format!("{} {}", defaults::DATE_FORMAT, defaults::TIME_FORMAT)
        );
    }

    #[test]
    fn file_table__load__lists_sorts_and_formats() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table =
            FileTable::new(TableSettings { show_hidden_files: true, ..TableSettings::default() });
        table.sync_location(&vfs, &url, &tr);
        assert!(table.error().is_none());
        assert_eq!(table.file_count(), 4);
        assert!(table.has_parent_folder());
        assert_eq!(table.row_count(), 5);
        assert_eq!(table.row(0).map(FileRow::name), Some(".."));
        assert_eq!(table.first_markable_row(), 1);
        assert!(table.is_column_enabled(Column::Name));
        assert!(!table.is_column_enabled(Column::Owner));
        assert_eq!(names(&table), ["folder", ".hidden", "a.txt", "b.txt"]);
        let folder_row = table.rows().iter().find(|row| row.name() == "folder").expect("folder");
        assert_eq!(folder_row.cell_text(Column::Size), DIRECTORY_SIZE_STRING);
        assert_eq!(folder_row.cell_text(Column::Permissions), "drwx");
        assert_eq!(folder_row.cell_text(Column::Name), "folder");
        assert_eq!(folder_row.cell_text(Column::Extension), "");
        assert_eq!(folder_row.cell_text(Column::Owner), "");
        assert_eq!(folder_row.category(), RowCategory::Folder);
        let a = table.rows().iter().find(|row| row.name() == "a.txt").expect("a");
        assert_eq!(a.cell_text(Column::Size), "1 B");
        assert_eq!(a.cell_text(Column::Permissions), "-rw-");
        assert_eq!(a.cell_text(Column::Group), "");
        assert!(a.cell_text(Column::Date).contains('/'));
        let hidden = table.rows().iter().find(|row| row.name() == ".hidden").expect("hidden");
        assert!(hidden.is_hidden());
        assert_eq!(hidden.category(), RowCategory::HiddenFile);
        assert_eq!(a.category(), RowCategory::PlainFile);
        assert_eq!(
            table.parent_row().map(|row| row.cell_text(Column::Size)),
            Some(DIRECTORY_SIZE_STRING)
        );
        let parent = table.row(0).expect("parent");
        assert!(parent.is_parent());
        assert_eq!(parent.cell_text(Column::Name), "..");
        assert_eq!(parent.cell_text(Column::Owner), "");
        assert_eq!(parent.category(), RowCategory::Folder);
    }

    #[test]
    fn file_table__sort_by_column_and_reverse__orders_rows() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table =
            FileTable::new(TableSettings { show_hidden_files: true, ..TableSettings::default() });
        table.load(&vfs, &url, &tr);
        table.sort_by_column(Column::Size);
        assert_eq!(table.sort_info().criterion(), Column::Size);
        assert!(table.sort_info().ascending());
        assert_eq!(names(&table), ["folder", ".hidden", "a.txt", "b.txt"]);
        table.sort_by_column(Column::Size);
        assert!(!table.sort_info().ascending());
        assert_eq!(names(&table), ["folder", "b.txt", "a.txt", ".hidden"]);
        table.sort_by(Column::Name, true);
        assert_eq!(table.sort_info().criterion(), Column::Name);
        table.reverse_sort_order();
        assert_eq!(names(&table), ["folder", "b.txt", "a.txt", ".hidden"]);
        table.sort_by_with_folders_first(Column::Size, true, false);
        assert!(!table.sort_info().folders_first());
        assert_eq!(names(&table), ["folder", ".hidden", "a.txt", "b.txt"]);
        let before: Vec<String> = names(&table).into_iter().map(str::to_owned).collect();
        table.sort_by_with_folders_first(Column::Size, true, false);
        assert_eq!(names(&table), before);
    }

    #[test]
    fn file_table__hidden_sort_criterion__falls_back_to_name() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &tr);
        table.sort_by(Column::Date, true);
        assert_eq!(table.sort_info().criterion(), Column::Date);
        table.set_column_enabled(Column::Date, false);
        assert!(!table.is_column_visible(Column::Date));
        assert_eq!(table.sort_info().criterion(), Column::Name);
        table.sort_by(Column::Date, false);
        assert_eq!(table.sort_info().criterion(), Column::Name);
    }

    #[test]
    fn file_table__selection_and_marking__behave_like_java() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table =
            FileTable::new(TableSettings { show_hidden_files: true, ..TableSettings::default() });
        table.load(&vfs, &url, &tr);
        assert!(table.select_row(2));
        assert_eq!(table.selected_row(), 2);
        assert_eq!(
            table.selected_file().map(|file| file.name().to_owned()).as_deref(),
            Some(".hidden")
        );
        assert!(table.select_file(&table.rows()[2].file().clone()));
        assert_eq!(
            table.selected_file().map(|file| file.name().to_owned()).as_deref(),
            Some("a.txt")
        );
        let absent = Vfs::new().parse("/no/such/file").expect("url");
        let absent_file = vfs.file(&absent).expect("file handle");
        assert!(!table.select_file(&absent_file));
        assert!(!table.select_row(99));
        assert!(!table.row_marked(0));
        assert!(!table.set_row_marked(0, true));
        assert!(!table.row_marked(99));
        assert!(!table.set_row_marked(99, true));
        table.select_row(1);
        let folder_file = table.selected_file().expect("folder").clone();
        assert!(table.select_file(&folder_file));
        assert_eq!(table.selected_row(), 1);
        assert!(table.set_row_marked(1, true));
        assert!(table.row_marked(1));
        assert_eq!(table.marked_count(), 1);
        assert_eq!(table.marked_total_size(), 0);
        assert!(!table.set_row_marked(1, true));
        assert!(table.toggle_row_marked(1));
        assert_eq!(table.marked_count(), 0);
        let a_index = table.rows().iter().position(|row| row.name() == "a.txt").expect("a") + 1;
        assert!(table.set_row_marked(a_index, true));
        assert_eq!(table.marked_total_size(), 1);
        assert_eq!(table.marked_files().len(), 1);
        assert_eq!(table.selected_files().len(), 1);
        table.select_row(0);
        assert!(table.selected_file().is_none());
        assert_eq!(table.selected_files().len(), 1);
        table.set_row_marked(a_index, false);
        assert_eq!(table.selected_files().len(), 0);
        table.set_range_marked(3, 1, true);
        assert!(table.marked_count() >= 1);
        table.set_range_marked(1, 3, false);
        assert_eq!(table.marked_count(), 0);
        table.set_range_marked(3, 3, true);
        assert_eq!(table.marked_count(), 1);
        table.select_row(1);
        let selected_name =
            table.selected_file().map(|file| file.name().to_owned()).expect("selected");
        table.sort_by(Column::Name, false);
        assert_eq!(
            table.selected_file().map(|file| file.name().to_owned()).as_deref(),
            Some(selected_name.as_str())
        );
        assert_eq!(table.marked_count(), 1);
        table.select_row(0);
        table.reverse_sort_order();
        assert_eq!(table.selected_row(), 0);
        assert!(!table.toggle_row_marked(0));
    }

    #[test]
    fn file_table__owner_group_columns__filled_on_enable_and_sorted() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &tr);
        assert!(!table.is_column_visible(Column::Owner));
        let a = table.rows().iter().find(|row| row.name() == "a.txt").expect("a");
        assert_eq!(a.cell_text(Column::Owner), "");
        table.set_column_enabled(Column::Owner, true);
        if table.is_column_visible(Column::Owner) {
            assert!(table.is_column_visible(Column::Owner));
            let a = table.rows().iter().find(|row| row.name() == "a.txt").expect("a");
            assert_ne!(a.cell_text(Column::Owner), "");
        }
        table.set_column_enabled(Column::Group, true);
        if table.is_column_visible(Column::Group) {
            let a = table.rows().iter().find(|row| row.name() == "a.txt").expect("a");
            assert_ne!(a.cell_text(Column::Group), "");
        }
        table.sort_by(Column::Owner, true);
        assert_eq!(table.sort_info().criterion(), Column::Owner);
        table.set_column_enabled(Column::Owner, false);
        assert!(!table.is_column_visible(Column::Owner));
    }

    #[test]
    #[allow(clippy::cast_precision_loss)]
    fn file_table__text_measurer__replaces_char_width_estimate() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &tr);
        let before = table
            .layout_columns(800.0)
            .iter()
            .find(|span| span.column == Column::Date)
            .expect("date")
            .width;
        // Широкий шрифт: каждый символ — 30 px.
        table.set_text_measurer(|text| text.chars().count() as f32 * 30.0);
        let after = table
            .layout_columns(800.0)
            .iter()
            .find(|span| span.column == Column::Date)
            .expect("date")
            .width;
        assert!(after > before, "{after} > {before}");
        // `FileTable: Debug` печатает измеритель без содержимого.
        assert!(format!("{table:?}").contains("TextMeasurer"));
    }

    #[test]
    fn file_table__parent_row_can_be_hidden__and_marks_reset_on_load() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let settings = TableSettings {
            show_parent_folder: false,
            show_hidden_files: true,
            ..TableSettings::default()
        };
        let mut table = FileTable::new(settings);
        table.load(&vfs, &url, &tr);
        assert!(!table.has_parent_folder());
        assert_eq!(table.first_markable_row(), 0);
        assert_eq!(table.row_count(), 4);
        table.set_row_marked(0, true);
        assert_eq!(table.marked_count(), 1);
        table.sync_location(&vfs, &url, &tr);
        assert_eq!(table.marked_count(), 1);
        table.select_row(3);
        table.sync_location(&vfs, &url, &tr);
        assert_eq!(table.selected_row(), 3);
        let root_url = vfs.parse("/").expect("root");
        table.load(&vfs, &root_url, &tr);
        assert_eq!(table.marked_count(), 0);
        assert_eq!(table.selected_row(), 0);
    }

    #[test]
    fn file_table__load__restores_selection_on_back_and_up() {
        let (dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &tr);
        let file =
            table.rows().iter().find(|row| row.name() == "b.txt").expect("b.txt").file().clone();
        assert!(table.select_file(&file));
        let folder_url =
            vfs.parse(dir.path().join("folder").to_str().expect("utf8")).expect("folder");
        table.load(&vfs, &folder_url, &tr);
        assert_eq!(table.selected_row(), 0);
        // Переход вверх выбирает покинутый каталог.
        table.load(&vfs, &url, &tr);
        assert_eq!(
            table.selected_file().map(|file| file.name().to_owned()),
            Some("folder".to_owned())
        );
        // Возврат в каталог из несвязанного места восстанавливает выбор.
        let other = TempDir::new("gui-table-other").expect("other dir");
        let other_url = vfs.parse(other.path().to_str().expect("utf8")).expect("other");
        assert!(table.select_file(&file));
        table.load(&vfs, &other_url, &tr);
        table.load(&vfs, &url, &tr);
        assert_eq!(
            table.selected_file().map(|file| file.name().to_owned()),
            Some("b.txt".to_owned())
        );
    }

    #[test]
    fn reload__after_delete__keeps_row_index() {
        let (dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &tr);
        assert!(table.select_row(2));
        let name = table.selected_file().expect("selected").name().to_owned();
        std::fs::remove_file(dir.path().join(&name)).expect("remove");
        table.reload(&vfs, &tr);
        assert_eq!(table.selected_row(), 2);
    }

    #[test]
    fn file_table__layout_columns__auto_static_and_spans() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &tr);
        let spans = table.layout_columns(600.0);
        assert_eq!(
            spans.iter().map(|span| span.column).collect::<Vec<_>>(),
            vec![Column::Extension, Column::Name, Column::Size, Column::Date, Column::Permissions]
        );
        assert_eq!(spans[0].x, 0.0);
        assert_eq!(spans[0].width, 2.0_f32.mul_add(CELL_BORDER_WIDTH, ICON_COLUMN_WIDTH));

        // Масштаб иконок из настроек (`file_table.icon_scale`) расширяет колонку.
        let scaled_settings = TableSettings { icon_scale: 1.5, ..TableSettings::default() };
        let mut scaled = FileTable::new(scaled_settings);
        scaled.load(&vfs, &url, &tr);
        let scaled_spans = scaled.layout_columns(600.0);
        assert_eq!(scaled_spans[0].width, 2.0_f32.mul_add(CELL_BORDER_WIDTH, 24.0));
        assert!(spans.iter().all(|span| span.width > 0.0));
        let sum: f32 = spans.iter().map(|span| span.width).sum();
        assert!((sum - 600.0).abs() < 0.01);

        table.set_auto_size_columns(false);
        table.set_column_width(Column::Size, 77.0);
        let spans = table.layout_columns(500.0);
        assert!(
            spans
                .iter()
                .any(|span| span.column == Column::Size && (span.width - 77.0).abs() < 0.01)
        );
        assert!((spans.iter().map(|span| span.width).sum::<f32>() - 500.0).abs() < 0.01);

        let mut fresh = FileTable::new(TableSettings::default());
        fresh.set_auto_size_columns(false);
        fresh.load(&vfs, &url, &tr);
        let spans = fresh.layout_columns(400.0);
        assert!(spans.iter().any(|span| span.column == Column::Name && span.width >= RESERVED_NAME_COLUMN_WIDTH));
        let _ = fresh.layout_columns(400.0);
    }

    #[test]
    fn file_table__layout_columns_with_header_widths__widens_columns() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &tr);
        let mut headers = [0.0_f32; COLUMN_COUNT];
        headers[Column::Permissions.index()] = 120.0;
        let spans = table.layout_columns_with_header_widths(600.0, &headers);
        let permissions =
            spans.iter().find(|span| span.column == Column::Permissions).expect("permissions span");
        assert!(permissions.width >= 128.0, "{}", permissions.width);
        assert!((spans.iter().map(|span| span.width).sum::<f32>() - 600.0).abs() < 0.01);
    }

    #[test]
    fn file_table__errors__missing_and_unsupported_and_file() {
        let vfs = Vfs::new();
        let tr = translator();
        let mut table = FileTable::new(TableSettings::default());
        let missing = url("/definitely/not/here/mc-gui");
        table.load(&vfs, &missing, &tr);
        assert_eq!(table.error(), Some(tr.get("folder_does_not_exist").as_str()));
        assert_eq!(table.file_count(), 0);
        assert_eq!(table.row_count(), 0);
        assert_eq!(table.selected_files_text(&tr), " ");
        table.sync_location(&vfs, &missing, &tr);
        assert!(table.error().is_some());

        let ftp = vfs.parse("ftp://host/dir").expect("ftp url");
        table.load(&vfs, &ftp, &tr);
        assert!(table.error().is_some());
        assert_eq!(table.folder_url(), Some(&ftp));
        assert!(table.folder().is_none());

        let dir = TempDir::new("gui-table-file").expect("temp dir");
        let path = dir.path().join("file.txt");
        std::fs::write(&path, b"x").expect("write");
        let file_url = vfs.parse(path.to_str().expect("utf8")).expect("parse");
        table.load(&vfs, &file_url, &tr);
        assert!(table.error().is_some());
        assert_eq!(table.parent_row().map(FileRow::name), Some(".."));
    }

    #[test]
    fn file_table__status_texts__selected_marked_volume() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table =
            FileTable::new(TableSettings { show_hidden_files: true, ..TableSettings::default() });
        table.load(&vfs, &url, &tr);
        table.select_row(0);
        assert_eq!(table.selected_files_text(&tr), "0 of 4 selected");
        table.select_row(1);
        assert_eq!(table.selected_files_text(&tr), "1 of 4 selected - folder");
        let a_index = table.rows().iter().position(|row| row.name() == "a.txt").expect("a") + 1;
        let b_index = table.rows().iter().position(|row| row.name() == "b.txt").expect("b") + 1;
        table.set_row_marked(a_index, true);
        assert_eq!(table.selected_files_text(&tr), "1 of 4 selected - 1 KB - folder");
        table.set_row_marked(b_index, true);
        assert_eq!(table.selected_files_text(&tr), "2 of 4 selected - 1 KB - folder");
        let volume = table.volume_space().expect("volume");
        assert!(volume.total.is_some());
        let text = table.volume_text(&tr);
        assert!(text.starts_with("Free: "));
        let mut synthetic = table.clone();
        synthetic.volume = Some(VolumeSpace { free: None, total: Some(1024) });
        assert!(synthetic.volume_text(&tr).starts_with("Capacity: "));
        synthetic.volume = Some(VolumeSpace { free: Some(2048), total: None });
        assert!(synthetic.volume_text(&tr).starts_with("Free: "));
        synthetic.volume = Some(VolumeSpace { free: None, total: None });
        assert_eq!(synthetic.volume_text(&tr), "");
        synthetic.volume = None;
        assert_eq!(synthetic.volume_text(&tr), "");
    }

    #[test]
    fn file_table__row_helpers_and_last_visible_range__work() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &tr);
        let row = table.rows()[0].clone();
        let mut row2 = row.clone();
        assert_eq!(row.file().name(), row.name());
        assert_eq!(row.stat().is_directory, row.is_directory());
        assert!(!row.is_symlink());
        assert!(!row.is_archive());
        assert!(!row.is_marked());
        table.set_last_visible_rows(Some(0..10));
        assert_eq!(table.last_visible_rows(), Some(0..10));
        assert_eq!(table.settings().show_folders_first, defaults::SHOW_FOLDERS_FIRST);
        assert_eq!(table.columns().order().len(), COLUMN_COUNT);
        assert!(table.folder().is_some());
        assert!(table.folder_url().is_some());
        assert!(table.visible_columns().len() >= 5);
        assert_eq!(table.parent_row().map(FileRow::is_directory), Some(true));
        row2.marked = true;
        assert_eq!(row2.category(), RowCategory::Marked);
        row2.marked = false;
        row2.stat.is_symlink = true;
        assert_eq!(row2.category(), RowCategory::Symlink);
        row2.stat.is_symlink = false;
        row2.hidden = true;
        row2.stat.is_directory = false;
        assert_eq!(row2.category(), RowCategory::HiddenFile);
        row2.hidden = false;
        row2.archive = true;
        row2.stat.is_directory = false;
        row2.stat.permissions = mc_vfs::permissions::SimpleFilePermissions::with_mask(0o200, 0o700);
        assert_eq!(row2.category(), RowCategory::Archive);
        row2.archive = false;
        row2.stat.is_directory = true;
        assert_eq!(row2.category(), RowCategory::Folder);
        row2.stat.permissions = mc_vfs::permissions::SimpleFilePermissions::with_mask(0o400, 0o700);
        assert_eq!(row2.category(), RowCategory::ReadOnly);
        assert!(row2.is_read_only());
    }

    #[cfg(unix)]
    #[test]
    fn file_table__listing_fixture__matches_java_listing_and_sorting() {
        let dir = TempDir::new("gui-table-fixture").expect("temp dir");
        let root = dir.path().join("root");
        std::fs::create_dir(&root).expect("root");
        mc_testkit::build_listing_tree(&root).expect("tree");
        let vfs = Vfs::new();
        let url = vfs.parse(root.to_str().expect("utf8")).expect("url");
        let tr = translator();
        let settings = TableSettings {
            show_parent_folder: false,
            show_folders_first: false,
            show_hidden_files: true,
            date_pattern: "yyyy-MM-dd HH:mm:ss".to_owned(),
            ..TableSettings::default()
        };
        let mut table = FileTable::new(settings);
        table.load(&vfs, &url, &tr);
        table.sort_by_with_folders_first(Column::Name, true, false);

        let fixture = std::fs::read_to_string(mc_testkit::fixture_path("listing/listing.tsv"))
            .expect("fixture");
        let date_format = CustomDateFormat::from_pattern("yyyy-MM-dd HH:mm:ss");
        let mut rows = fixture.lines().filter(|line| !line.starts_with('#')).skip(1);
        for line in rows.by_ref() {
            let columns: Vec<&str> = line.split('\t').collect();
            let row = table
                .rows()
                .iter()
                .find(|row| row.name() == columns[0])
                .expect("fixture row present");
            assert_eq!(row.is_directory(), columns[1] == "1", "dir {}", columns[0]);
            assert_eq!(row.is_symlink(), columns[2] == "1", "symlink {}", columns[0]);
            assert_eq!(row.is_hidden(), columns[3] == "1", "hidden {}", columns[0]);
            assert_eq!(row.cell_text(Column::Permissions), columns[7], "perms {}", columns[0]);
            assert_eq!(
                row.cell_text(Column::Date),
                date_format.format(columns[6].parse().expect("date")),
                "date {}",
                columns[0]
            );
            if columns[1] == "1" {
                assert_eq!(row.cell_text(Column::Size), DIRECTORY_SIZE_STRING);
            } else {
                assert_eq!(row.stat().size.to_string(), columns[5], "size {}", columns[0]);
            }
        }
        let expected_order: Vec<&str> = fixture
            .lines()
            .filter(|line| !line.starts_with('#'))
            .skip(1)
            .map(|line| line.split('\t').next().expect("name"))
            .collect();
        let actual_order: Vec<&str> = table.rows().iter().map(FileRow::name).collect();
        assert_eq!(actual_order, expected_order);
    }

    #[test]
    fn set_folders_first_and_show_parent_and_reload__update_state() {
        let dir = TempDir::new("gui-table-toggle").expect("temp dir");
        std::fs::write(dir.path().join("a.txt"), b"a").expect("write");
        std::fs::create_dir(dir.path().join("sub")).expect("mkdir");
        let vfs = Vfs::new();
        let url = vfs.parse(dir.path().to_str().expect("utf8")).expect("parse");
        let translator = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &translator);
        assert!(table.has_parent_folder());
        table.set_folders_first(false);
        assert!(!table.sort_info().folders_first());
        table.set_folders_first(true);
        assert!(table.sort_info().folders_first());
        table.set_show_parent_folder(false);
        assert!(!table.settings().show_parent_folder);
        table.reload(&vfs, &translator);
        assert!(!table.has_parent_folder());
        table.set_show_parent_folder(true);
        table.reload(&vfs, &translator);
        assert!(table.has_parent_folder());
        // reload без загруженной локации — no-op.
        let mut empty = FileTable::new(TableSettings::default());
        empty.reload(&vfs, &translator);
        assert!(empty.folder_url().is_none());
    }
    #[test]
    fn scroll_request__set_and_take_once() {
        let mut table = FileTable::new(TableSettings::default());
        assert!(!table.take_scroll_to_selected());
        table.request_scroll_to_selected();
        assert!(table.take_scroll_to_selected());
        assert!(!table.take_scroll_to_selected());
    }
    #[test]
    fn quick_filter_rows__filters_cached_and_invalidated() {
        let dir = TempDir::new("gui-table-filter").expect("temp dir");
        std::fs::write(dir.path().join("Alpha.txt"), b"a").expect("write");
        std::fs::write(dir.path().join("beta.log"), b"b").expect("write");
        std::fs::create_dir(dir.path().join("alpha-dir")).expect("mkdir");
        let vfs = Vfs::new();
        let url = vfs.parse(dir.path().to_str().expect("utf8")).expect("parse");
        let translator = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &translator);
        let alpha = table.quick_filter_rows("alpha").to_vec();
        assert_eq!(alpha.len(), 2);
        for index in &alpha {
            assert!(table.row(*index).expect("row").name().to_lowercase().contains("alpha"));
        }
        // Кэш возвращает тот же результат; смена запроса пересчитывает.
        assert_eq!(table.quick_filter_rows("alpha"), alpha.as_slice());
        let beta = table.quick_filter_rows("beta").to_vec();
        assert_eq!(beta.len(), 1);
        assert!(table.row(beta[0]).expect("row").name().contains("beta"));
        assert_eq!(table.quick_filter_rows("nothing").len(), 0);
        // Сортировка и перезагрузка сбрасывают кэш.
        table.sort_by(Column::Size, false);
        let sorted_beta = table.quick_filter_rows("beta").to_vec();
        assert_eq!(sorted_beta.len(), 1);
        assert!(table.row(sorted_beta[0]).expect("row").name().contains("beta"));
        table.reload(&vfs, &translator);
        assert_eq!(table.quick_filter_rows("alpha").len(), 2);
    }

    #[test]
    fn file_table__hidden_files__filtered_by_default_and_shown_on_toggle() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &tr);
        assert_eq!(names(&table), ["folder", "a.txt", "b.txt"]);
        table.set_show_hidden_files(true);
        table.reload(&vfs, &tr);
        assert_eq!(names(&table), ["folder", ".hidden", "a.txt", "b.txt"]);
        table.set_show_hidden_files(false);
        table.reload(&vfs, &tr);
        assert_eq!(names(&table), ["folder", "a.txt", "b.txt"]);
    }

    #[test]
    fn file_table__move_column_and_displayable__reorder_model() {
        let mut table = FileTable::new(TableSettings::default());
        assert!(table.is_column_displayable(Column::Name));
        assert!(!table.is_column_displayable(Column::Owner));
        assert!(!table.is_column_displayable(Column::Group));
        table.set_column_enabled(Column::Size, false);
        assert!(!table.is_column_enabled(Column::Size));
        assert!(table.is_column_displayable(Column::Size));
        let before = table.visible_columns();
        table.move_column(Column::Date, Column::Extension);
        let after = table.visible_columns();
        assert_ne!(before, after);
        assert_eq!(after.first(), Some(&Column::Date));
        table.move_column(Column::Date, Column::Date);
        assert_eq!(table.visible_columns(), after);
    }

    #[test]
    fn settings__preferences__read_visibility_filters() {
        let dir = TempDir::new("gui-settings-filters").expect("temp dir");
        let prefs = Preferences::new(dir.path().join("preferences.xml")).expect("prefs");
        prefs.set_boolean(MuPreference::ShowHiddenFiles, true);
        prefs.set_boolean(MuPreference::ShowDsStoreFiles, false);
        prefs.set_boolean(MuPreference::ShowSystemFolders, false);
        let settings = TableSettings::from_preferences(&prefs);
        assert!(settings.show_hidden_files);
        assert!(!settings.show_ds_store_files);
        assert!(!settings.show_system_folders);
    }

    #[test]
    fn filename_edit__begin_commit_cancel__matches_java_editor() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &tr);

        // Строка `..` (индекс 0 при показе родителя) не редактируется.
        assert!(table.has_parent_folder());
        table.select_row(0);
        assert!(!table.begin_filename_edit());
        assert!(table.filename_edit().is_none());

        // Файл: поле — имя, выделение — имя без расширения.
        let row = (0..table.row_count())
            .find(|row| table.row(*row).is_some_and(|r| r.name() == "a.txt"))
            .expect("a.txt");
        table.select_row(row);
        assert!(table.begin_filename_edit());
        let edit = table.filename_edit().expect("правка");
        assert_eq!(edit.row(), row);
        assert_eq!(edit.text(), "a.txt");
        assert_eq!(edit.selection(), Some((0, 1)));
        assert!(table.filename_edit_mut().is_some());
        assert!(table.commit_filename_edit(false));
        let rename = table.take_filename_rename().expect("запрос переименования");
        assert_eq!(rename.file().name(), "a.txt");
        assert_eq!(rename.new_name(), "a.txt");
        assert!(rename.next_file().is_none());
        assert!(table.take_filename_rename().is_none());

        // Tab (`consecutiveRename`): запоминается файл следующей строки.
        assert!(table.begin_filename_edit());
        let edit = table.filename_edit_mut().expect("правка");
        edit.set_text("renamed.txt");
        assert_eq!(edit.text(), "renamed.txt");
        let selection = edit.take_selection();
        assert!(selection.is_none());
        edit.text_mut().push_str(".bak");
        let edit = edit.clone();
        table.set_filename_edit(edit);
        assert!(table.commit_filename_edit(true));
        let rename = table.take_filename_rename().expect("запрос");
        assert_eq!(rename.new_name(), "renamed.txt.bak");
        let next = rename.next_file().expect("следующий файл");
        assert_ne!(next.name(), "a.txt");

        // Отмена правки.
        assert!(table.begin_filename_edit());
        table.cancel_filename_edit();
        assert!(table.filename_edit().is_none());
        assert!(!table.commit_filename_edit(false));

        // Загрузка другого каталога сбрасывает правку и запрос.
        assert!(table.begin_filename_edit());
        table.load(&vfs, &url, &tr);
        assert!(table.filename_edit().is_none());
    }

    #[test]
    fn filename_rename__accessors__expose_values() {
        let (_dir, vfs, url) = temp_table();
        let tr = translator();
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &tr);
        let row = (0..table.row_count())
            .find(|row| table.row(*row).is_some_and(|r| r.name() == "b.txt"))
            .expect("b.txt");
        table.select_row(row);
        assert!(table.begin_filename_edit());
        assert!(table.commit_filename_edit(false));
        let rename = table.take_filename_rename().expect("запрос");
        assert_eq!(rename.file().name(), "b.txt");
        assert_eq!(rename.new_name(), "b.txt");
        assert!(rename.next_file().is_none());
    }
}
