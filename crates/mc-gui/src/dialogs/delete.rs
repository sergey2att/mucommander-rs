//! Диалог подтверждения удаления (`DeleteDialog`).
//!
//! Java-оригинал: `ui/dialog/file/DeleteDialog.java`. Диалог позволяет выбрать
//! между перемещением в корзину и безвозвратным удалением, если корзина
//! доступна (`trash != null && !baseFolder.isArchive() && !trash.isTrashFile &&
//! trash.canMoveToTrash`); выбор по умолчанию — «переместить в корзину» для
//! `Delete` и «удалить навсегда» для `PermanentDelete`. Текст подтверждения и
//! заголовок зависят от выбора (`updateDialog`), кнопка подтверждения —
//! «delete», отмена — «cancel», список файлов задания раскрывается кнопкой
//! «N файлов» (`JobDialog`).

use egui::{Frame, Id, Key, Modal, Pos2, Rect, Sense, Stroke, Ui, Vec2, vec2};

use mc_translator::Translator;
use mc_vfs::FileSet;

use crate::theme::{Palette, ThemeCache};

use super::{
    BUTTON_HEIGHT, DialogState, FILE_DETAILS_ROWS, GAP, PADDING, ROW_HEIGHT, dialog_button,
    dialog_checkbox, ok_cancel, paint_text, row,
};

/// Геометрия диалога удаления (координаты относительно угла диалога).
#[derive(Debug, Clone, Copy)]
pub struct DeleteLayout {
    /// Размер диалога.
    pub size: Vec2,
    /// Заголовок.
    pub title: Rect,
    /// Основной текст подтверждения.
    pub message: Rect,
    /// Пояснение под основным текстом.
    pub caption: Rect,
    /// Флажок «переместить в корзину» (`Rect::ZERO`, если корзины нет).
    pub trash: Rect,
    /// Кнопка «N файлов».
    pub files: Rect,
    /// Кнопка подтверждения.
    pub ok: Rect,
    /// Кнопка отмены.
    pub cancel: Rect,
    /// Список файлов задания (раскрытый).
    pub details: Rect,
}

/// Высота строки списка файлов (как в `JobDialog`).
const FILE_ROW_HEIGHT: f32 = 16.0;

/// Геометрия диалога удаления: `trash_option` — показывать ли флажок корзины,
/// `details_rows` — число раскрытых строк списка файлов.
#[must_use]
pub fn delete_layout(trash_option: bool, details_rows: usize) -> DeleteLayout {
    let mut y = PADDING;
    let title = row(y, 22.0);
    y += 22.0 + GAP;
    let message = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT + 4.0;
    let caption = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT + GAP;
    let trash = if trash_option {
        let rect = row(y, ROW_HEIGHT);
        y += ROW_HEIGHT + GAP;
        rect
    } else {
        Rect::ZERO
    };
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
    DeleteLayout {
        size: vec2(super::DIALOG_WIDTH, y),
        title,
        message,
        caption,
        trash,
        files,
        ok,
        cancel,
        details,
    }
}

/// Диалог подтверждения удаления (`DeleteDialog`).
pub struct DeleteDialog {
    files: FileSet,
    move_to_trash: bool,
    trash_available: bool,
    details_expanded: bool,
    title_trash: String,
    title_permanent: String,
}

impl DeleteDialog {
    /// Создать диалог. `delete_permanently` — действие `PermanentDelete`
    /// (`moveToTrash = !deletePermanently`, если корзина доступна);
    /// `title_trash`/`title_permanent` — подписи действий `Delete` и
    /// `PermanentDelete` из реестра.
    #[must_use]
    pub fn new(
        files: FileSet,
        delete_permanently: bool,
        trash_available: bool,
        title_trash: impl Into<String>,
        title_permanent: impl Into<String>,
    ) -> Self {
        Self {
            files,
            move_to_trash: trash_available && !delete_permanently,
            trash_available,
            details_expanded: false,
            title_trash: title_trash.into(),
            title_permanent: title_permanent.into(),
        }
    }

    /// Файлы задания.
    #[must_use]
    pub const fn files(&self) -> &FileSet {
        &self.files
    }

    /// Доступна ли корзина (показывать ли выбор).
    #[must_use]
    pub const fn trash_available(&self) -> bool {
        self.trash_available
    }

    /// Выбран ли перенос в корзину (`moveToTrash`).
    #[must_use]
    pub const fn move_to_trash(&self) -> bool {
        self.move_to_trash
    }

    /// Заголовок диалога для текущего выбора (`updateDialog`).
    #[must_use]
    pub fn title(&self) -> &str {
        if self.move_to_trash { &self.title_trash } else { &self.title_permanent }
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

    /// Геометрия диалога.
    #[must_use]
    pub fn layout(&self) -> DeleteLayout {
        delete_layout(self.trash_available, self.details_rows())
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
        let modal = Modal::new(Id::unique("mc-delete-dialog"))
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
    fn contents(
        &mut self,
        ui: &Ui,
        rect: Rect,
        layout: &DeleteLayout,
        palette: Palette,
        font: &egui::FontId,
        translator: &Translator,
    ) -> DialogState {
        let at = |r: Rect| r.translate(rect.min.to_vec2());

        paint_text(ui, at(layout.title), self.title(), font, palette.text);
        let message = translator.get(if self.move_to_trash {
            "delete_dialog.move_to_trash.confirmation"
        } else {
            "delete_dialog.permanently_delete.confirmation"
        });
        let caption = translator.get(if self.move_to_trash {
            "delete_dialog.move_to_trash.confirmation_details"
        } else {
            "this_operation_cannot_be_undone"
        });
        paint_text(ui, at(layout.message), &message, font, palette.text);
        paint_text(ui, at(layout.caption), &caption, font, palette.text_weak);

        if self.trash_available
            && dialog_checkbox(
                ui,
                at(layout.trash),
                "move-to-trash",
                &translator.get("delete_dialog.move_to_trash.option"),
                self.move_to_trash,
                palette,
                font,
            )
        {
            self.move_to_trash = !self.move_to_trash;
        }

        let files_label =
            translator.get_with_params("nb_files", &[&self.files.files().len().to_string()]);
        if dialog_button(ui, at(layout.files), "files", &files_label, palette, font, false) {
            self.details_expanded = !self.details_expanded;
        }
        let mut state = DialogState::Open;
        if dialog_button(ui, at(layout.ok), "ok", &translator.get("delete"), palette, font, true) {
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
            paint_file_list(ui, at(layout.details), &self.files, palette, font);
        }

        if ui.input(|input| input.key_pressed(Key::Escape)) {
            return DialogState::Cancelled;
        }
        if ui.input(|input| input.key_pressed(Key::Enter)) && state == DialogState::Open {
            state = DialogState::Accepted;
        }
        state
    }
}

/// Список файлов задания: имена первых `FILE_DETAILS_ROWS` файлов.
fn paint_file_list(ui: &Ui, rect: Rect, files: &FileSet, palette: Palette, font: &egui::FontId) {
    ui.painter().rect_filled(rect, 0.0, palette.panel_alt_bg);
    ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, palette.border), egui::StrokeKind::Inside);
    for (index, file) in files.files().iter().take(FILE_DETAILS_ROWS).enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let top = (index as f32).mul_add(FILE_ROW_HEIGHT, rect.min.y);
        let row_rect =
            Rect::from_min_size(Pos2::new(rect.min.x, top), vec2(rect.width(), FILE_ROW_HEIGHT));
        paint_text(ui, row_rect.shrink2(vec2(4.0, 0.0)), file.name(), font, palette.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_layout__trash_and_details__sizes_match_blocks() {
        let plain = delete_layout(false, 0);
        assert_eq!(plain.trash, Rect::ZERO);
        assert_eq!(plain.details, Rect::ZERO);
        let with_trash = delete_layout(true, 0);
        assert_ne!(with_trash.trash, Rect::ZERO);
        assert!(with_trash.size.y > plain.size.y);
        let with_details = delete_layout(false, 3);
        assert!(with_details.size.y > plain.size.y);
        assert!(
            (with_details.details.height() - 3.0_f32.mul_add(FILE_ROW_HEIGHT, 0.0)).abs()
                < f32::EPSILON
        );
        assert!(with_details.details.min.y > with_details.files.max.y);
    }

    #[test]
    fn new__trash_availability__sets_default_choice() {
        let set = FileSet::new(None);
        let delete = DeleteDialog::new(set.clone(), false, true, "Delete", "Permanent");
        assert!(delete.move_to_trash());
        assert_eq!(delete.title(), "Delete");
        let permanent = DeleteDialog::new(set.clone(), true, true, "Delete", "Permanent");
        assert!(!permanent.move_to_trash());
        assert_eq!(permanent.title(), "Permanent");
        let no_trash = DeleteDialog::new(set, false, false, "Delete", "Permanent");
        assert!(!no_trash.move_to_trash());
        assert!(!no_trash.trash_available());
        assert_eq!(no_trash.files().files().len(), 0);
    }
}
