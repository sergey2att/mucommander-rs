//! Модальные диалоги файловых операций (`ui/dialog/file/*`).
//!
//! Порт Java-оригинала (коммит `cb3d4df`):
//!
//! - `PathFieldContent` — текст поля пути и выделение имени файла
//!   (`selectDestinationFilename`: у каталогов выделяется всё имя, у файлов —
//!   имя без расширения, у приложений macOS `.app` — без расширения);
//! - `TransferDestinationDialog` + `AbstractCopyDialog` + `CopyDialog` +
//!   `MoveDialog` + `LocalCopyDialog` — диалог назначения переноса
//!   ([`TransferDialog`], [`TransferKind`]): поле пути, действие при
//!   существующем файле, флажки «пропускать ошибки», «проверять целостность»,
//!   «выполнить в фоне», кнопка «N файлов», OK/Cancel, проверка назначения
//!   (`isValidDestination`) и сообщение `invalid_path`;
//! - `DeleteDialog` — подтверждение удаления с выбором «в корзину» или
//!   «навсегда» ([`DeleteDialog`]);
//! - `JobDialog` — кнопка раскрытия списка файлов задания (`nb_files`).
//!
//! Отличия от Java: Swing-диалогов нет — рендер в `egui::Modal` по
//! фиксированной геометрии (`layout`), поэтому диалоги проверяются
//! headless-тестами; начальный путь вычисляется синхронно (локальный VFS
//! быстр, фоновых потоков ради спиннера нет — R2); перенос в корзину
//! доступен, если вызывающий передал провайдера корзины (GUI подключает
//! корзину ОС в 11.27, до этого `trash_available = false`); список файлов
//! показывает первые `FILE_DETAILS_ROWS` имён без иконок и прокрутки.

pub mod archive;
pub mod collision;
pub mod delete;
pub mod properties;

use egui::{
    Align2, Color32, Frame, Id, Key, Modal, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    TextEdit, Ui, Vec2, vec2,
};

use mc_job::FileCollisionAction;
use mc_translator::Translator;
use mc_vfs::{DestinationType, FileHandle, FileSet, ResolvedDestination};

use crate::theme::{Palette, ThemeCache};
use crate::vfs::Vfs;

pub use archive::{PackDialog, PackLayout, pack_formats, pack_initial_path, pack_layout};
pub use collision::{
    CollisionLayout, DialogReply, DialogRequest, DialogRequests, GuiDialogHandler, RenameDialog,
    RenameLayout, Responder, collision_detail_rows, collision_layout, rename_layout,
    show_collision_dialog, show_rename_dialog,
};
pub use delete::{DeleteDialog, DeleteLayout};
pub use properties::{
    PropertiesDialog, PropertiesLayout, PropertiesSummary, PropertyRow, PropertyRowLayout,
    properties_layout, summarize_files,
};

/// Ширина диалогов переноса и удаления в логических пикселях.
pub const DIALOG_WIDTH: f32 = 420.0;
/// Высота заголовка диалога.
pub(crate) const TITLE_HEIGHT: f32 = 22.0;
/// Высота строки текста.
pub(crate) const ROW_HEIGHT: f32 = 18.0;
/// Высота поля ввода и комбинированного списка.
pub(crate) const FIELD_HEIGHT: f32 = 22.0;
/// Высота кнопки.
pub(crate) const BUTTON_HEIGHT: f32 = 22.0;
/// Внутренний отступ от краёв диалога.
pub(crate) const PADDING: f32 = 10.0;
/// Промежуток между группами элементов.
pub(crate) const GAP: f32 = 8.0;
/// Высота строки списка файлов задания (`JobDialog` — `FileList`).
pub(crate) const FILE_ROW_HEIGHT: f32 = 16.0;
/// Число видимых строк списка файлов (`JobDialog.NB_FILE_DETAILS_ROWS`).
pub const FILE_DETAILS_ROWS: usize = 10;
/// Ширина содержимого диалога (между отступами).
pub(crate) const CONTENT_WIDTH: f32 = DIALOG_WIDTH - PADDING - PADDING;
/// Размер флажка.
const CHECKBOX_SIZE: f32 = 12.0;
/// Ширина кнопки подтверждения/отмены.
const BUTTON_WIDTH: f32 = 78.0;
/// Цвет сообщения об ошибке (как `InformationDialog` для `invalid_path`).
const ERROR_COLOR: Color32 = Color32::from_rgb(0xD3, 0x2F, 0x2F);

/// Результат модального диалога за кадр.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DialogState {
    /// Диалог открыт и ждёт ввода.
    #[default]
    Open,
    /// Подтверждён (OK или Enter).
    Accepted,
    /// Отменён (Cancel, Esc или клик по затемнению).
    Cancelled,
}

/// Текст поля пути и выделенный диапазон (`PathFieldContent`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathFieldContent {
    path: String,
    selection_start: usize,
    selection_end: usize,
}

impl PathFieldContent {
    /// Всё содержимое выделено (`new PathFieldContent(path)`).
    #[must_use]
    pub fn new(path: impl Into<String>) -> Self {
        let path = path.into();
        let end = path.len();
        Self { path, selection_start: 0, selection_end: end }
    }

    /// Путь с заданным выделением (байтовые смещения от начала пути).
    #[must_use]
    pub fn with_selection(
        path: impl Into<String>,
        selection_start: usize,
        selection_end: usize,
    ) -> Self {
        Self { path: path.into(), selection_start, selection_end }
    }

    /// Текст поля.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Выделенный диапазон (байтовые смещения).
    #[must_use]
    pub const fn selection(&self) -> (usize, usize) {
        (self.selection_start, self.selection_end)
    }
}

/// Выделение имени файла в пути назначения
/// (`AbstractCopyDialog.selectDestinationFilename`): у каталогов (кроме
/// приложений macOS) выделяется всё имя, у файлов — имя без расширения.
#[must_use]
pub fn select_destination_filename(
    file: &FileHandle,
    path: &str,
    filename_start: usize,
) -> PathFieldContent {
    let end = if file.is_directory() && !is_application(file) {
        path.len()
    } else {
        path.rfind('.').filter(|index| *index > filename_start).unwrap_or(path.len())
    };
    PathFieldContent::with_selection(path, filename_start, end)
}

/// `DesktopManager.isApplication`: каталог с расширением `.app` на macOS;
/// на остальных платформах — всегда `false`.
#[must_use]
pub fn is_application(file: &FileHandle) -> bool {
    cfg!(target_os = "macos")
        && file.is_directory()
        && file.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
}

/// Вид диалога переноса.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferKind {
    /// Копирование в каталог другой панели (`CopyDialog`).
    Copy,
    /// Копирование в тот же каталог (`LocalCopyDialog`).
    LocalCopy,
    /// Перемещение или переименование (`MoveDialog`).
    Move,
    /// Распаковка архивов (`UnpackDialog`).
    Unpack,
}

impl TransferKind {
    /// Идентификатор действия для заголовка диалога (`LocalCopyDialog` в Java
    /// наследует заголовок `CopyDialog`).
    #[must_use]
    pub const fn title_action_id(self) -> &'static str {
        match self {
            Self::Copy | Self::LocalCopy => "Copy",
            Self::Move => "Move",
            Self::Unpack => "Unpack",
        }
    }

    /// Ключ словаря подписи поля назначения.
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Copy | Self::LocalCopy => "copy_dialog.destination",
            Self::Move => "move_dialog.move_description",
            Self::Unpack => "unpack_dialog.destination",
        }
    }

    /// Ключ словаря кнопки подтверждения.
    #[must_use]
    pub const fn ok_key(self) -> &'static str {
        match self {
            Self::Copy | Self::LocalCopy => "copy",
            Self::Move => "move",
            Self::Unpack => "unpack",
        }
    }

    /// Ключ словаря заголовка ошибки назначения.
    #[must_use]
    pub const fn error_title_key(self) -> &'static str {
        match self {
            Self::Copy | Self::LocalCopy => "copy_dialog.error_title",
            Self::Move => "move_dialog.error_title",
            Self::Unpack => "unpack_dialog.error_title",
        }
    }

    /// Ключ словаря заголовка прогресса (`getProgressDialogTitle`).
    #[must_use]
    pub const fn progress_title_key(self) -> &'static str {
        match self {
            Self::Copy | Self::LocalCopy => "copy_dialog.copying",
            Self::Move => "move_dialog.moving",
            Self::Unpack => "unpack_dialog.unpacking",
        }
    }
}

/// Геометрия диалога переноса (координаты относительно угла диалога).
#[derive(Debug, Clone, Copy)]
pub struct TransferLayout {
    /// Размер диалога.
    pub size: Vec2,
    /// Заголовок.
    pub title: Rect,
    /// Подпись поля пути.
    pub label: Rect,
    /// Поле пути.
    pub path: Rect,
    /// Сообщение об ошибке пути.
    pub error: Rect,
    /// Подпись «действие при существующем файле».
    pub action_label: Rect,
    /// Комбинированный список действий.
    pub action_combo: Rect,
    /// Флажок «пропускать ошибки».
    pub skip_errors: Rect,
    /// Флажок «проверять целостность».
    pub verify_integrity: Rect,
    /// Флажок «выполнить в фоне».
    pub run_in_background: Rect,
    /// Кнопка «N файлов».
    pub files: Rect,
    /// Кнопка подтверждения.
    pub ok: Rect,
    /// Кнопка отмены.
    pub cancel: Rect,
    /// Список файлов задания (раскрытый).
    pub details: Rect,
}

/// Строка диалога шириной `DIALOG_WIDTH - 2 * PADDING` на высоте `y`.
pub(crate) fn row(y: f32, height: f32) -> Rect {
    Rect::from_min_size(Pos2::new(PADDING, y), vec2(CONTENT_WIDTH, height))
}

/// Кнопки OK/Cancel в строке на высоте `y`: OK левее Cancel.
pub(crate) fn ok_cancel(y: f32) -> (Rect, Rect) {
    let cancel = Rect::from_min_size(
        Pos2::new(DIALOG_WIDTH - PADDING - BUTTON_WIDTH, y),
        vec2(BUTTON_WIDTH, BUTTON_HEIGHT),
    );
    let ok = Rect::from_min_size(
        Pos2::new(cancel.min.x - GAP - BUTTON_WIDTH, y),
        vec2(BUTTON_WIDTH, BUTTON_HEIGHT),
    );
    (ok, cancel)
}

/// Геометрия диалога переноса по числу раскрытых строк списка файлов.
#[must_use]
pub fn transfer_layout(details_rows: usize) -> TransferLayout {
    let mut y = PADDING;
    let title = row(y, TITLE_HEIGHT);
    y += TITLE_HEIGHT + GAP;
    let label = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT + 4.0;
    let path = row(y, FIELD_HEIGHT);
    y += FIELD_HEIGHT + 4.0;
    let error = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT + GAP;
    let action_label = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT;
    let action_combo = row(y, FIELD_HEIGHT);
    y += FIELD_HEIGHT + GAP;
    let skip_errors = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT;
    let verify_integrity = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT;
    let run_in_background = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT + GAP;
    let files = Rect::from_min_size(Pos2::new(PADDING, y), vec2(120.0, BUTTON_HEIGHT));
    let (ok, cancel) = ok_cancel(y);
    y += BUTTON_HEIGHT;
    let details = if details_rows == 0 {
        Rect::ZERO
    } else {
        #[allow(clippy::cast_precision_loss)]
        let height = details_rows as f32 * FILE_ROW_HEIGHT;
        let rect = row(y + GAP, height);
        y += GAP + height;
        rect
    };
    y += PADDING;
    TransferLayout {
        size: vec2(DIALOG_WIDTH, y),
        title,
        label,
        path,
        error,
        action_label,
        action_combo,
        skip_errors,
        verify_integrity,
        run_in_background,
        files,
        ok,
        cancel,
        details,
    }
}

/// Строки раскрытого списка действий при существующем файле
/// (`FileCollisionAction::ALL` в порядке `TransferDestinationDialog`).
pub fn action_menu_rows(combo: Rect, count: usize) -> Vec<Rect> {
    (0..count)
        .map(|index| {
            #[allow(clippy::cast_precision_loss)]
            let top = (index as f32).mul_add(ROW_HEIGHT, combo.max.y);
            Rect::from_min_size(Pos2::new(combo.min.x, top), vec2(combo.width(), ROW_HEIGHT))
        })
        .collect()
}

/// Диалог назначения переноса (`TransferDestinationDialog` и его подклассы).
#[allow(clippy::struct_excessive_bools)]
pub struct TransferDialog {
    kind: TransferKind,
    files: FileSet,
    title: String,
    text: String,
    selection: Option<(usize, usize)>,
    file_exists_action: FileCollisionAction,
    menu_open: bool,
    skip_errors: bool,
    verify_integrity: bool,
    run_in_background: bool,
    details_expanded: bool,
    error: Option<String>,
}

impl TransferDialog {
    /// Создать диалог с начальным путём (`computeInitialPath`), заголовком
    /// действия `title` (подпись из реестра без `...`) и умолчаниями Java.
    #[must_use]
    pub fn new(
        kind: TransferKind,
        files: FileSet,
        inactive_folder: &FileHandle,
        vfs: &Vfs,
        title: impl Into<String>,
    ) -> Self {
        let initial = compute_initial_path(kind, &files, inactive_folder, vfs);
        Self {
            kind,
            files,
            title: title.into(),
            text: initial.path().to_owned(),
            selection: Some(initial.selection()),
            file_exists_action: FileCollisionAction::Ask,
            menu_open: false,
            skip_errors: false,
            verify_integrity: false,
            run_in_background: false,
            details_expanded: false,
            error: None,
        }
    }

    /// Вид диалога.
    #[must_use]
    pub const fn kind(&self) -> TransferKind {
        self.kind
    }

    /// Файлы задания.
    #[must_use]
    pub const fn files(&self) -> &FileSet {
        &self.files
    }

    /// Заголовок диалога.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Текст поля назначения.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Ожидающее применения выделение поля (снимается при отрисовке).
    #[must_use]
    pub const fn selection(&self) -> Option<(usize, usize)> {
        self.selection
    }

    /// Действие при существующем файле в приёмнике.
    #[must_use]
    pub const fn file_exists_action(&self) -> FileCollisionAction {
        self.file_exists_action
    }

    /// Пропускать ли ошибки (`autoSkipErrors`).
    #[must_use]
    pub const fn skip_errors(&self) -> bool {
        self.skip_errors
    }

    /// Проверять ли целостность (`integrityCheckEnabled`).
    #[must_use]
    pub const fn verify_integrity(&self) -> bool {
        self.verify_integrity
    }

    /// Выполнять ли задание в фоне (`runInBackground`).
    #[must_use]
    pub const fn run_in_background(&self) -> bool {
        self.run_in_background
    }

    /// Раскрыт ли список файлов задания.
    #[must_use]
    pub const fn details_expanded(&self) -> bool {
        self.details_expanded
    }

    /// Раскрыть или свернуть список файлов задания.
    pub const fn set_details_expanded(&mut self, expanded: bool) {
        self.details_expanded = expanded;
    }

    /// Сообщение об ошибке назначения (`invalid_path`).
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Задать текст поля назначения (например, из теста).
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.selection = None;
        self.error = None;
    }

    /// Задать действие при существующем файле.
    pub const fn set_file_exists_action(&mut self, action: FileCollisionAction) {
        self.file_exists_action = action;
    }

    /// Задать сообщение об ошибке назначения.
    pub fn set_error(&mut self, error: impl Into<String>) {
        self.error = Some(error.into());
    }

    /// Число видимых строк списка файлов (`0`, если он свёрнут).
    #[must_use]
    pub fn details_rows(&self) -> usize {
        if self.details_expanded {
            let len = self.files.files().len();
            if len > FILE_DETAILS_ROWS { FILE_DETAILS_ROWS } else { len }
        } else {
            0
        }
    }

    /// Геометрия диалога с учётом раскрытого списка файлов.
    #[must_use]
    pub fn layout(&self) -> TransferLayout {
        transfer_layout(self.details_rows())
    }

    /// Отрисовать диалог и обработать ввод за кадр.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        palette: Palette,
        cache: &ThemeCache,
        translator: &Translator,
    ) -> DialogState {
        let layout = self.layout();
        let font = cache.table_font.font_id();
        let mut state = DialogState::Open;
        let modal = Modal::new(Id::unique("mc-transfer-dialog"))
            .frame(
                Frame::NONE
                    .fill(palette.window_bg)
                    .stroke(Stroke::new(1.0, palette.border))
                    .inner_margin(0.0),
            )
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(layout.size, Sense::hover());
                state = self.contents(ui, rect, &layout, palette, &font, translator);
            });
        if modal.backdrop_response.clicked() {
            return DialogState::Cancelled;
        }
        state
    }

    /// Содержимое диалога: отрисовка и обработка кликов/клавиш.
    #[allow(clippy::too_many_arguments)]
    fn contents(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        layout: &TransferLayout,
        palette: Palette,
        font: &egui::FontId,
        translator: &Translator,
    ) -> DialogState {
        let at = |r: Rect| r.translate(rect.min.to_vec2());

        paint_text(ui, at(layout.title), &self.title, font, palette.text);
        let label = format!("{} :", translator.get(self.kind.label_key()));
        paint_text(ui, at(layout.label), &label, font, palette.text);

        let field_id = field_id("path");
        if let Some((start, end)) = self.selection.take() {
            apply_selection(ui, field_id, &self.text, start, end);
        }
        let _ = dialog_field(ui, at(layout.path), "path", &mut self.text, palette, font);

        if let Some(error) = self.error.clone() {
            paint_text(ui, at(layout.error), &error, font, ERROR_COLOR);
        }

        let action_label = format!("{} :", translator.get("destination_dialog.file_exists_action"));
        paint_text(ui, at(layout.action_label), &action_label, font, palette.text);
        let combo = at(layout.action_combo);
        paint_combo(ui, combo, &self.file_exists_action.action_name(translator), palette, font);
        if ui.interact(combo, Id::unique("mc-dialog-action-combo"), Sense::click()).clicked() {
            self.menu_open = !self.menu_open;
        }

        if dialog_checkbox(
            ui,
            at(layout.skip_errors),
            "skip-errors",
            &translator.get("destination_dialog.skip_errors"),
            self.skip_errors,
            palette,
            font,
        ) {
            self.skip_errors = !self.skip_errors;
        }
        if dialog_checkbox(
            ui,
            at(layout.verify_integrity),
            "verify-integrity",
            &translator.get("destination_dialog.verify_integrity"),
            self.verify_integrity,
            palette,
            font,
        ) {
            self.verify_integrity = !self.verify_integrity;
        }
        if dialog_checkbox(
            ui,
            at(layout.run_in_background),
            "run-in-background",
            &translator.get("destination_dialog.run_in_background"),
            self.run_in_background,
            palette,
            font,
        ) {
            self.run_in_background = !self.run_in_background;
        }

        let files_label =
            translator.get_with_params("nb_files", &[&self.files.files().len().to_string()]);
        if dialog_button(ui, at(layout.files), "files", &files_label, palette, font, false) {
            self.details_expanded = !self.details_expanded;
        }
        let mut state = DialogState::Open;
        if dialog_button(
            ui,
            at(layout.ok),
            "ok",
            &translator.get(self.kind.ok_key()),
            palette,
            font,
            true,
        ) {
            state = DialogState::Accepted;
        } else if dialog_button(
            ui,
            at(layout.cancel),
            "cancel",
            &translator.get("cancel"),
            palette,
            font,
            false,
        ) {
            state = DialogState::Cancelled;
        }

        if self.details_expanded {
            let details = at(layout.details);
            paint_file_list(ui, details, &self.files, palette, font);
        }

        if self.menu_open {
            self.show_action_menu(ui, combo, palette, font, translator);
        }

        if ui.input(|input| input.key_pressed(Key::Escape)) {
            return DialogState::Cancelled;
        }
        if ui.input(|input| input.key_pressed(Key::Enter)) && state == DialogState::Open {
            state = DialogState::Accepted;
        }
        state
    }

    /// Раскрытый список действий при существующем файле: выбор пункта или
    /// клик мимо закрывает его.
    fn show_action_menu(
        &mut self,
        ui: &Ui,
        combo: Rect,
        palette: Palette,
        font: &egui::FontId,
        translator: &Translator,
    ) {
        let rows = action_menu_rows(combo, FileCollisionAction::ALL.len());
        let menu_rect = Rect::from_min_max(
            Pos2::new(combo.min.x, combo.max.y),
            Pos2::new(combo.max.x, rows.last().map_or(combo.max.y, |row| row.max.y)),
        );
        let mut closed = false;
        for (row, action) in rows.into_iter().zip(FileCollisionAction::ALL) {
            let selected = action == self.file_exists_action;
            paint_menu_row(ui, row, &action.action_name(translator), selected, palette, font);
            if ui
                .interact(
                    row,
                    Id::unique(("mc-dialog-action-row", action.action_key())),
                    Sense::click(),
                )
                .clicked()
            {
                self.file_exists_action = action;
                closed = true;
            }
        }
        let clicked_outside = ui.input(|input| input.pointer.any_click())
            && ui
                .input(|input| input.pointer.interact_pos())
                .is_some_and(|pos| !menu_rect.contains(pos) && !combo.contains(pos));
        if closed || clicked_outside {
            self.menu_open = false;
        }
    }
}

/// Начальный путь диалога переноса (`AbstractCopyDialog.computeInitialPath`,
/// `LocalCopyDialog.computeInitialPath`).
///
/// Для одного файла дописывается его имя (кроме каталога, который уже есть в
/// приёмнике), для нескольких — выделяется весь путь приёмника.
#[must_use]
pub fn compute_initial_path(
    kind: TransferKind,
    files: &FileSet,
    inactive_folder: &FileHandle,
    vfs: &Vfs,
) -> PathFieldContent {
    let field_text = inactive_folder.absolute_path_with(true);
    if kind == TransferKind::LocalCopy {
        return files.files().first().map_or_else(
            || PathFieldContent::new(field_text),
            |file| select_destination_filename(file, file.name(), 0),
        );
    }
    if kind == TransferKind::Unpack {
        // `UnpackDialog.computeInitialPath`: каталог неактивной панели целиком.
        return PathFieldContent::new(field_text);
    }
    if files.files().len() == 1 {
        let file = &files.files()[0];
        let start = field_text.len();
        if file.is_directory() && existing_directory(vfs, &field_text, file.name()) {
            return PathFieldContent::with_selection(field_text, start, start);
        }
        let path = format!("{field_text}{}", file.name());
        return select_destination_filename(file, &path, start);
    }
    let end = field_text.len();
    PathFieldContent::with_selection(field_text, 0, end)
}

/// Есть ли в приёмнике каталог с таким именем (как `FileFactory.getFile` +
/// `exists` + `isDirectory` в `AbstractCopyDialog`).
fn existing_directory(vfs: &Vfs, folder_text: &str, name: &str) -> bool {
    let path = format!("{folder_text}{name}");
    vfs.parse(&path)
        .ok()
        .and_then(|url| vfs.file(&url).ok())
        .is_some_and(|file| file.exists() && file.is_directory())
}

/// Проверка назначения (`TransferDestinationDialog.isValidDestination`):
/// путь разрешён и, если файлов больше одного, это существующий каталог.
#[must_use]
pub fn is_valid_destination(resolved: Option<&ResolvedDestination>, nb_files: usize) -> bool {
    resolved.is_some_and(|destination| {
        nb_files == 1 || destination.destination_type() == DestinationType::ExistingFolder
    })
}

/// Разрешить и проверить путь назначения. При ошибке возвращается сообщение
/// `invalid_path` для показа в диалоге (`showErrorDialog`).
pub fn resolve_destination_path(
    vfs: &Vfs,
    dest_path: &str,
    active_folder: Option<&FileHandle>,
    inactive_folder: Option<&FileHandle>,
    nb_files: usize,
    translator: &Translator,
) -> Result<ResolvedDestination, String> {
    let resolved = mc_vfs::resolve_destination_with_parent(
        vfs.registry().as_ref(),
        dest_path,
        active_folder,
        inactive_folder,
    );
    if is_valid_destination(resolved.as_ref(), nb_files)
        && let Some(resolved) = resolved
    {
        return Ok(resolved);
    }
    Err(translator.get_with_params("invalid_path", &[dest_path]))
}

/// Идентификатор поля пути диалога.
pub(crate) fn field_id(salt: &str) -> Id {
    Id::unique(("mc-dialog-field", salt))
}

/// Выделить диапазон `[start, end)` (байтовые смещения) в поле с `id`.
pub(crate) fn apply_selection(ui: &Ui, id: Id, text: &str, start: usize, end: usize) {
    let chars = text.chars().count();
    let to_char = |byte: usize| text.get(..byte).map_or(chars, |prefix| prefix.chars().count());
    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
        egui::text::CCursor::new(to_char(start)),
        egui::text::CCursor::new(to_char(end)),
    )));
    TextEdit::store_state(ui.ctx(), id, state);
    ui.ctx().memory_mut(|memory| memory.request_focus(id));
}

/// Нарисовать текст по левому краю прямоугольника с обрезкой.
pub(crate) fn paint_text(ui: &Ui, rect: Rect, text: &str, font: &egui::FontId, color: Color32) {
    ui.painter().with_clip_rect(rect).text(
        Pos2::new(rect.min.x, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font.clone(),
        color,
    );
}

/// Кнопка диалога в заданном прямоугольнике; `true` при клике.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dialog_button(
    ui: &Ui,
    rect: Rect,
    id_salt: &str,
    label: &str,
    palette: Palette,
    font: &egui::FontId,
    primary: bool,
) -> bool {
    let response = ui.interact(rect, Id::unique(("mc-dialog-button", id_salt)), Sense::click());
    let (fill, color) = if primary {
        (palette.accent, palette.window_bg)
    } else if response.hovered() {
        (palette.panel_alt_bg, palette.text)
    } else {
        (palette.panel_bg, palette.text)
    };
    ui.painter().rect_filled(rect, 3.0, fill);
    ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);
    ui.painter().with_clip_rect(rect).text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font.clone(),
        color,
    );
    response.clicked()
}

/// Флажок с подписью; `true`, если состояние изменилось в этом кадре.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dialog_checkbox(
    ui: &Ui,
    rect: Rect,
    id_salt: &str,
    label: &str,
    checked: bool,
    palette: Palette,
    font: &egui::FontId,
) -> bool {
    let response = ui.interact(rect, Id::unique(("mc-dialog-checkbox", id_salt)), Sense::click());
    let box_rect = Rect::from_min_size(
        Pos2::new(rect.min.x, rect.center().y - CHECKBOX_SIZE / 2.0),
        Vec2::splat(CHECKBOX_SIZE),
    );
    ui.painter().rect_filled(box_rect, 2.0, palette.panel_alt_bg);
    ui.painter().rect_stroke(box_rect, 2.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);
    if checked {
        let mid = box_rect.center() + vec2(-1.0, 3.0);
        ui.painter().line_segment(
            [box_rect.left_center() + vec2(2.0, 0.0), mid],
            Stroke::new(1.5, palette.accent),
        );
        ui.painter().line_segment(
            [mid, box_rect.right_top() + vec2(-2.0, 3.0)],
            Stroke::new(1.5, palette.accent),
        );
    }
    let text_rect = Rect::from_min_max(Pos2::new(box_rect.max.x + 6.0, rect.min.y), rect.max);
    paint_text(ui, text_rect, label, font, palette.text);
    response.clicked()
}

/// Поле ввода диалога в заданном прямоугольнике.
pub(crate) fn dialog_field(
    ui: &mut Ui,
    rect: Rect,
    salt: &str,
    text: &mut String,
    palette: Palette,
    font: &egui::FontId,
) -> Response {
    ui.painter().rect_filled(rect, 3.0, palette.panel_alt_bg);
    ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);
    let edit_rect = rect.shrink2(vec2(4.0, 1.0));
    ui.put(
        edit_rect,
        TextEdit::singleline(text)
            .id(field_id(salt))
            .frame(Frame::NONE)
            .font(font.clone())
            .text_color(palette.text)
            .desired_width(edit_rect.width()),
    )
}

/// Комбинированный список: текущее значение и стрелка раскрытия.
fn paint_combo(ui: &Ui, rect: Rect, value: &str, palette: Palette, font: &egui::FontId) {
    ui.painter().rect_filled(rect, 3.0, palette.panel_alt_bg);
    ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);
    let text_rect =
        Rect::from_min_max(rect.min + vec2(4.0, 0.0), Pos2::new(rect.max.x - 18.0, rect.max.y));
    paint_text(ui, text_rect, value, font, palette.text);
    let arrow = Pos2::new(rect.max.x - 10.0, rect.center().y);
    ui.painter().line_segment(
        [arrow + vec2(-4.0, -2.0), arrow + vec2(0.0, 2.0)],
        Stroke::new(1.2, palette.text),
    );
    ui.painter().line_segment(
        [arrow + vec2(0.0, 2.0), arrow + vec2(4.0, -2.0)],
        Stroke::new(1.2, palette.text),
    );
}

/// Строка раскрытого списка действий.
fn paint_menu_row(
    ui: &Ui,
    rect: Rect,
    label: &str,
    selected: bool,
    palette: Palette,
    font: &egui::FontId,
) {
    let fill = if selected { palette.accent } else { palette.panel_alt_bg };
    let color = if selected { palette.window_bg } else { palette.text };
    ui.painter().rect_filled(rect, 0.0, fill);
    paint_text(ui, rect.shrink2(vec2(4.0, 0.0)), label, font, color);
}

/// Список файлов задания (`JobDialog.createFileDetailsPanel`): имена
/// первых `FILE_DETAILS_ROWS` файлов построчно.
fn paint_file_list(ui: &Ui, rect: Rect, files: &FileSet, palette: Palette, font: &egui::FontId) {
    ui.painter().rect_filled(rect, 0.0, palette.panel_alt_bg);
    ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);
    for (index, file) in files.files().iter().take(FILE_DETAILS_ROWS).enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let top = (index as f32).mul_add(FILE_ROW_HEIGHT, rect.min.y);
        let row_rect =
            Rect::from_min_size(Pos2::new(rect.min.x, top), vec2(rect.width(), FILE_ROW_HEIGHT));
        paint_text(ui, row_rect.shrink2(vec2(4.0, 0.0)), file.name(), font, palette.text);
    }
}

#[cfg(test)]
mod tests;
