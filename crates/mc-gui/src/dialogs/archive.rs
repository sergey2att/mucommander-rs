//! Диалог упаковки файлов в архив (`PackDialog` Java-оригинала).
//!
//! Порт `ui/dialog/file/PackDialog.java`: комбинированный список форматов
//! (`Archiver.getFormats`: для нескольких файлов или каталога — только
//! многозаписные), поле назначения с заменой расширения при смене формата,
//! поле комментария (активно только для Zip), пароль и подтверждение
//! (активны только для форматов с шифрованием), проверка совпадения
//! паролей (`pack_dialog.passwords_do_not_match`), флажок «выполнить в фоне»
//! и раскрываемый список файлов (`nb_files`). Подтверждение допустимо только
//! для нового или существующего файла (`PackDialog.isValidDestination`).
//!
//! Отличия от Java: заголовок рисуется внутри окна (как в остальных
//! диалогах `dialogs/`); сообщение об ошибке (несовпадение паролей или
//! `invalid_path`) выводится строкой в диалоге, а не отдельным
//! `InformationDialog`; шрифт и геометрия фиксированные, чтобы диалог
//! проверялся headless-тестами; автодополнения пути нет (см. #94).

use egui::{
    Color32, Frame, Id, Key, Modal, Pos2, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, vec2,
};

use mc_archive::ArchiverFormat;
use mc_translator::Translator;
use mc_vfs::{FileHandle, FileSet};

use super::{
    BUTTON_HEIGHT, DIALOG_WIDTH, DialogState, FIELD_HEIGHT, FILE_DETAILS_ROWS, FILE_ROW_HEIGHT,
    GAP, PADDING, PathFieldContent, ROW_HEIGHT, TITLE_HEIGHT, action_menu_rows, apply_selection,
    dialog_button, dialog_checkbox, dialog_field, field_id, is_application, ok_cancel, paint_text,
    row,
};
use crate::theme::{Palette, ThemeCache};

/// Высота поля комментария (4 строки `JTextArea.setRows(4)`).
const COMMENT_HEIGHT: f32 = ROW_HEIGHT * 4.0;

/// Цвет сообщения об ошибке (как `InformationDialog`).
const ERROR_COLOR: Color32 = Color32::from_rgb(0xD3, 0x2F, 0x2F);

/// Форматы архива, доступные для упаковки набора (`Archiver.getFormats`):
/// для нескольких файлов или единственного каталога — только форматы с
/// несколькими записями.
#[must_use]
pub fn pack_formats(files: &FileSet) -> &'static [ArchiverFormat] {
    let many = files.len() > 1 || files.files().first().is_some_and(|file| file.is_directory());
    if many {
        ArchiverFormat::many_entries_formats()
    } else {
        ArchiverFormat::single_entry_formats()
    }
}

/// Начальный путь диалога упаковки (`PackDialog.computeInitialPath`):
/// `<каталог неактивной панели><имя>.<расширение формата>`.
///
/// Имя — имя единственного файла (без расширения для файла или приложения
/// macOS, полностью для каталога) либо имя базового каталога набора (пусто
/// для корня ФС). Выделяется имя без расширения.
#[must_use]
pub fn pack_initial_path(
    files: &FileSet,
    inactive_folder: &FileHandle,
    format: ArchiverFormat,
) -> PathFieldContent {
    let initial = inactive_folder.absolute_path_with(true);
    let name = if files.len() == 1 {
        let file = &files.files()[0];
        if file.is_directory() && !is_application(file) {
            file.name().to_owned()
        } else {
            file.name_without_extension().to_owned()
        }
    } else {
        match files.base_folder() {
            Some(folder) if folder.is_root() => String::new(),
            Some(folder) if is_application(folder) => folder.name_without_extension().to_owned(),
            Some(folder) => folder.name().to_owned(),
            None => String::new(),
        }
    };
    let path = format!("{initial}{name}.{}", format.extension());
    let start = initial.len();
    PathFieldContent::with_selection(path, start, start + name.len())
}

/// Геометрия диалога упаковки (координаты относительно угла диалога).
#[derive(Debug, Clone, Copy)]
pub struct PackLayout {
    /// Размер диалога.
    pub size: Vec2,
    /// Заголовок.
    pub title: Rect,
    /// Подпись «добавить выбранные файлы в».
    pub label: Rect,
    /// Поле пути.
    pub path: Rect,
    /// Сообщение об ошибке.
    pub error: Rect,
    /// Подпись формата архива.
    pub format_label: Rect,
    /// Комбинированный список форматов.
    pub format_combo: Rect,
    /// Подпись комментария.
    pub comment_label: Rect,
    /// Поле комментария.
    pub comment: Rect,
    /// Подпись пароля.
    pub password_label: Rect,
    /// Поле пароля.
    pub password: Rect,
    /// Подпись подтверждения пароля.
    pub confirm_label: Rect,
    /// Поле подтверждения пароля.
    pub confirm: Rect,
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

/// Геометрия диалога упаковки по числу раскрытых строк списка файлов.
#[must_use]
pub fn pack_layout(details_rows: usize) -> PackLayout {
    let mut y = PADDING;
    let title = row(y, TITLE_HEIGHT);
    y += TITLE_HEIGHT + GAP;
    let label = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT + 4.0;
    let path = row(y, FIELD_HEIGHT);
    y += FIELD_HEIGHT + 4.0;
    let error = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT + GAP;
    let format_label = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT;
    let format_combo = row(y, FIELD_HEIGHT);
    y += FIELD_HEIGHT + GAP;
    let comment_label = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT;
    let comment = row(y, COMMENT_HEIGHT);
    y += COMMENT_HEIGHT + GAP;
    let password_label = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT;
    let password = row(y, FIELD_HEIGHT);
    y += FIELD_HEIGHT + 4.0;
    let confirm_label = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT;
    let confirm = row(y, FIELD_HEIGHT);
    y += FIELD_HEIGHT + GAP;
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
    PackLayout {
        size: vec2(DIALOG_WIDTH, y),
        title,
        label,
        path,
        error,
        format_label,
        format_combo,
        comment_label,
        comment,
        password_label,
        password,
        confirm_label,
        confirm,
        run_in_background,
        files,
        ok,
        cancel,
        details,
    }
}

/// Диалог упаковки выбранных файлов в архив (`PackDialog`).
pub struct PackDialog {
    files: FileSet,
    title: String,
    text: String,
    selection: Option<(usize, usize)>,
    formats: &'static [ArchiverFormat],
    format: ArchiverFormat,
    format_menu_open: bool,
    comment: String,
    password: String,
    confirm_password: String,
    run_in_background: bool,
    details_expanded: bool,
    error: Option<String>,
}

impl PackDialog {
    /// Создать диалог (`PackDialog`): `last_format` — последний выбранный
    /// формат (статическое поле `PackDialog.lastFormat` в Java); если он не
    /// доступен для набора, берётся первый доступный.
    #[must_use]
    pub fn new(
        files: FileSet,
        inactive_folder: &FileHandle,
        last_format: ArchiverFormat,
        title: impl Into<String>,
    ) -> Self {
        let formats = pack_formats(&files);
        let format = if formats.contains(&last_format) { last_format } else { formats[0] };
        let initial = pack_initial_path(&files, inactive_folder, format);
        Self {
            files,
            title: title.into(),
            text: initial.path().to_owned(),
            selection: Some(initial.selection()),
            formats,
            format,
            format_menu_open: false,
            comment: String::new(),
            password: String::new(),
            confirm_password: String::new(),
            run_in_background: false,
            details_expanded: false,
            error: None,
        }
    }

    /// Доступные форматы архива.
    #[must_use]
    pub const fn formats(&self) -> &'static [ArchiverFormat] {
        self.formats
    }

    /// Выбранный формат архива.
    #[must_use]
    pub const fn format(&self) -> ArchiverFormat {
        self.format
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

    /// Файлы задания.
    #[must_use]
    pub const fn files(&self) -> &FileSet {
        &self.files
    }

    /// Комментарий архива.
    #[must_use]
    pub fn comment(&self) -> &str {
        &self.comment
    }

    /// Поддерживает ли выбранный формат комментарий.
    #[must_use]
    pub const fn comment_enabled(&self) -> bool {
        self.format.supports_comment()
    }

    /// Поддерживает ли выбранный формат шифрование паролем.
    #[must_use]
    pub const fn password_enabled(&self) -> bool {
        self.format.supports_password()
    }

    /// Пароль, введённый пользователем (пустой — без шифрования).
    #[must_use]
    pub fn password(&self) -> &str {
        &self.password
    }

    /// Подтверждение пароля.
    #[must_use]
    pub fn confirm_password(&self) -> &str {
        &self.confirm_password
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

    /// Сообщение об ошибке (несовпадение паролей или `invalid_path`).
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

    /// Задать выделение поля назначения (байтовые смещения, как из теста).
    pub const fn set_selection(&mut self, selection: (usize, usize)) {
        self.selection = Some(selection);
    }

    /// Задать комментарий архива.
    pub fn set_comment(&mut self, comment: impl Into<String>) {
        self.comment = comment.into();
    }

    /// Задать пароль и его подтверждение.
    pub fn set_passwords(&mut self, password: impl Into<String>, confirm: impl Into<String>) {
        self.password = password.into();
        self.confirm_password = confirm.into();
        self.error = None;
    }

    /// Задать сообщение об ошибке.
    pub fn set_error(&mut self, error: impl Into<String>) {
        self.error = Some(error.into());
    }

    /// Переключить формат архива (`PackDialog.itemStateChanged`): если путь
    /// оканчивается на расширение прежнего формата, расширение заменяется;
    /// выделение остаётся согласованным.
    pub fn select_format(&mut self, format: ArchiverFormat) {
        if format == self.format || !self.formats.contains(&format) {
            return;
        }
        let old_suffix = format!(".{}", self.format.extension());
        let new_suffix = format!(".{}", format.extension());
        if let Some(stem) = self.text.strip_suffix(&old_suffix) {
            let old_len = self.text.len();
            let updated = format!("{stem}{new_suffix}");
            if let Some((start, end)) = self.selection {
                let end = if end == old_len { updated.len() } else { end.min(updated.len()) };
                self.selection = Some((start.min(updated.len()), end));
            }
            self.text = updated;
        }
        self.format = format;
        self.format_menu_open = false;
    }

    /// Проверка полей перед разрешением пути (`PackDialog.validateInput`):
    /// пароли должны совпадать. Возвращает текст ошибки
    /// `pack_dialog.passwords_do_not_match`.
    pub fn validate(&self, translator: &Translator) -> Result<(), String> {
        if !self.format.supports_password() || self.password == self.confirm_password {
            return Ok(());
        }
        Err(translator.get("pack_dialog.passwords_do_not_match"))
    }

    /// Пароль для шифрования архива: `None`, если формат не поддерживает
    /// шифрование или пароль пуст (`validatedPassword` в Java).
    #[must_use]
    pub const fn validated_password(&self) -> Option<&str> {
        if !self.format.supports_password() || self.password.is_empty() {
            None
        } else {
            Some(self.password.as_str())
        }
    }

    /// Комментарий архива для передачи в задание: `None` для форматов без
    /// поддержки комментария.
    #[must_use]
    pub const fn validated_comment(&self) -> Option<&str> {
        if self.format.supports_comment() { Some(self.comment.as_str()) } else { None }
    }

    /// Число видимых строк списка файлов (`0`, если он свёрнут).
    #[must_use]
    pub fn details_rows(&self) -> usize {
        if self.details_expanded { self.files.len().min(FILE_DETAILS_ROWS) } else { 0 }
    }

    /// Геометрия диалога с учётом раскрытого списка файлов.
    #[must_use]
    pub fn layout(&self) -> PackLayout {
        pack_layout(self.details_rows())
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
        let modal = Modal::new(Id::unique("mc-pack-dialog"))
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
        layout: &PackLayout,
        palette: Palette,
        font: &egui::FontId,
        translator: &Translator,
    ) -> DialogState {
        let at = |r: Rect| r.translate(rect.min.to_vec2());

        paint_text(ui, at(layout.title), &self.title, font, palette.text);
        let label = format!("{} :", translator.get("pack_dialog_description"));
        paint_text(ui, at(layout.label), &label, font, palette.text);

        let field_id = field_id("pack-path");
        if let Some((start, end)) = self.selection.take() {
            apply_selection(ui, field_id, &self.text, start, end);
        }
        let _ = dialog_field(ui, at(layout.path), "pack-path", &mut self.text, palette, font);

        if let Some(error) = self.error.clone() {
            paint_text(ui, at(layout.error), &error, font, ERROR_COLOR);
        }

        let format_label = format!("{} :", translator.get("pack_dialog.archive_format"));
        paint_text(ui, at(layout.format_label), &format_label, font, palette.text);
        let combo = at(layout.format_combo);
        paint_combo(ui, combo, self.format.name(), palette, font);
        if ui.interact(combo, Id::unique("mc-pack-format-combo"), Sense::click()).clicked() {
            self.format_menu_open = !self.format_menu_open;
        }

        paint_text(ui, at(layout.comment_label), &translator.get("comment"), font, palette.text);
        if self.format.supports_comment() {
            multiline_field(
                ui,
                at(layout.comment),
                "pack-comment",
                &mut self.comment,
                palette,
                font,
            );
        } else {
            disabled_field(ui, at(layout.comment), palette);
        }

        paint_text(
            ui,
            at(layout.password_label),
            &translator.get("pack_dialog.password"),
            font,
            palette.text,
        );
        if self.format.supports_password() {
            password_field(
                ui,
                at(layout.password),
                "pack-password",
                &mut self.password,
                palette,
                font,
            );
            paint_text(
                ui,
                at(layout.confirm_label),
                &translator.get("pack_dialog.confirm_password"),
                font,
                palette.text,
            );
            password_field(
                ui,
                at(layout.confirm),
                "pack-confirm",
                &mut self.confirm_password,
                palette,
                font,
            );
        } else {
            disabled_field(ui, at(layout.password), palette);
            paint_text(
                ui,
                at(layout.confirm_label),
                &translator.get("pack_dialog.confirm_password"),
                font,
                palette.text,
            );
            disabled_field(ui, at(layout.confirm), palette);
        }

        if dialog_checkbox(
            ui,
            at(layout.run_in_background),
            "pack-run-in-background",
            &translator.get("destination_dialog.run_in_background"),
            self.run_in_background,
            palette,
            font,
        ) {
            self.run_in_background = !self.run_in_background;
        }

        let files_label = translator.get_with_params("nb_files", &[&self.files.len().to_string()]);
        if dialog_button(ui, at(layout.files), "pack-files", &files_label, palette, font, false) {
            self.details_expanded = !self.details_expanded;
        }

        let mut state = DialogState::Open;
        if dialog_button(ui, at(layout.ok), "pack-ok", &translator.get("pack"), palette, font, true)
        {
            state = DialogState::Accepted;
        } else if dialog_button(
            ui,
            at(layout.cancel),
            "pack-cancel",
            &translator.get("cancel"),
            palette,
            font,
            false,
        ) {
            state = DialogState::Cancelled;
        }

        if self.details_expanded {
            paint_file_list(ui, at(layout.details), &self.files, palette, font);
        }
        self.show_format_menu(ui, combo, palette, font);

        if ui.input(|input| input.key_pressed(Key::Escape)) {
            return DialogState::Cancelled;
        }
        if ui.input(|input| input.key_pressed(Key::Enter)) && state == DialogState::Open {
            state = DialogState::Accepted;
        }
        state
    }

    /// Раскрытый список форматов: выбор пункта или клик мимо закрывает его.
    fn show_format_menu(&mut self, ui: &Ui, combo: Rect, palette: Palette, font: &egui::FontId) {
        if !self.format_menu_open {
            return;
        }
        let rows = action_menu_rows(combo, self.formats.len());
        let menu_rect = Rect::from_min_max(
            combo.min,
            Pos2::new(combo.max.x, rows.last().map_or(combo.max.y, |row| row.max.y)),
        );
        let mut selected = None;
        for (row, format) in rows.into_iter().zip(self.formats.iter().copied()) {
            paint_menu_row(ui, row, format.name(), format == self.format, palette, font);
            if ui
                .interact(row, Id::unique(("mc-pack-format-row", format.java_id())), Sense::click())
                .clicked()
            {
                selected = Some(format);
            }
        }
        let clicked_outside = ui.input(|input| input.pointer.any_click())
            && ui
                .input(|input| input.pointer.interact_pos())
                .is_some_and(|pos| !menu_rect.contains(pos) && !combo.contains(pos));
        if let Some(format) = selected {
            self.select_format(format);
        } else if clicked_outside {
            self.format_menu_open = false;
        }
    }
}

/// Поле многострочного ввода (комментарий архива).
fn multiline_field(
    ui: &mut Ui,
    rect: Rect,
    salt: &str,
    text: &mut String,
    palette: Palette,
    font: &egui::FontId,
) {
    ui.painter().rect_filled(rect, 3.0, palette.panel_alt_bg);
    ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);
    let edit_rect = rect.shrink2(vec2(4.0, 2.0));
    ui.put(
        edit_rect,
        TextEdit::multiline(text)
            .id(field_id(salt))
            .frame(Frame::NONE)
            .font(font.clone())
            .text_color(palette.text)
            .desired_width(edit_rect.width()),
    );
}

/// Поле ввода пароля (символы скрыты).
fn password_field(
    ui: &mut Ui,
    rect: Rect,
    salt: &str,
    text: &mut String,
    palette: Palette,
    font: &egui::FontId,
) {
    ui.painter().rect_filled(rect, 3.0, palette.panel_alt_bg);
    ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);
    let edit_rect = rect.shrink2(vec2(4.0, 1.0));
    ui.put(
        edit_rect,
        TextEdit::singleline(text)
            .id(field_id(salt))
            .password(true)
            .frame(Frame::NONE)
            .font(font.clone())
            .text_color(palette.text)
            .desired_width(edit_rect.width()),
    );
}

/// Поле, недоступное для выбранного формата (`setEnabled(false)`).
fn disabled_field(ui: &Ui, rect: Rect, palette: Palette) {
    ui.painter().rect_filled(rect, 3.0, palette.panel_alt_bg);
    ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, palette.border), StrokeKind::Inside);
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

/// Строка раскрытого списка форматов.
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

/// Список файлов задания: имена первых `FILE_DETAILS_ROWS` файлов.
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
