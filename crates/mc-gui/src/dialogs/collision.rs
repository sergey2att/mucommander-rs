//! Диалоги коллизий имён (`FileCollisionDialog`, `FileCollisionRenameDialog`)
//! и канал запросов диалогов от фоновых заданий к UI-потоку.
//!
//! В Java задания (`CopyJob`, `MoveJob`, `MkdirJob`) показывают Swing-диалоги
//! из своего потока через `UserInputHelper`/`SwingUtilities.invokeAndWait`.
//! Здесь поток задания кладёт [`DialogRequest`] в [`DialogRequests`] и ждёт
//! ответа, а UI-поток (`App`) показывает диалог и отвечает [`DialogReply`].
//! Вызов [`GuiDialogHandler`] блокирует поток задания, пока пользователь не
//! выберет действие, — как и в Java.

use std::collections::VecDeque;
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Frame, Id, Key, Modal, Pos2, Rect, Sense, Stroke, Ui, Vec2, vec2};

use mc_job::CollisionDialog;
use mc_job::collision::FileCollision;
use mc_job::collision_dialog::{CollisionChoice, CollisionDialogHandler};
use mc_text::{CustomDateFormat, DIGITS_FULL, INCLUDE_SPACE, UNIT_LONG, format_size};
use mc_translator::Translator;
use mc_vfs::FileHandle;

use crate::theme::{Palette, ThemeCache};

use super::{
    BUTTON_HEIGHT, DialogState, GAP, PADDING, ROW_HEIGHT, apply_selection, dialog_button,
    dialog_checkbox, dialog_field, field_id, ok_cancel, paint_text, row,
    select_destination_filename,
};

/// Геометрия диалога коллизии имён.
#[derive(Debug, Clone)]
pub struct CollisionLayout {
    /// Размер диалога.
    pub size: Vec2,
    /// Заголовок.
    pub title: Rect,
    /// Описание коллизии (`file_exists_in_destination` и т.п.).
    pub description: Rect,
    /// Строки сведений о файлах: подпись и значение.
    pub rows: Vec<(Rect, Rect)>,
    /// Кнопки выбора действия (`FileCollisionDialog.actionChoices`).
    pub choices: Vec<Rect>,
    /// Флажок «применить ко всем» (`Rect::ZERO`, если недоступен).
    pub apply_to_all: Rect,
}

/// Геометрия диалога коллизии по числу строк сведений, кнопок выбора и
/// наличию описания/флажка «применить ко всем».
#[must_use]
pub fn collision_layout(
    description: bool,
    detail_rows: usize,
    choices: usize,
    apply_to_all: bool,
) -> CollisionLayout {
    let mut y = PADDING;
    let title = row(y, 22.0);
    y += 22.0 + GAP;
    let description_rect = if description {
        let rect = row(y, ROW_HEIGHT);
        y += ROW_HEIGHT + GAP;
        rect
    } else {
        Rect::ZERO
    };
    let mut rows = Vec::with_capacity(detail_rows);
    for _ in 0..detail_rows {
        let label = Rect::from_min_size(Pos2::new(PADDING, y), vec2(78.0, ROW_HEIGHT));
        let value = Rect::from_min_size(
            Pos2::new(PADDING + 80.0, y),
            vec2(super::CONTENT_WIDTH - 80.0, ROW_HEIGHT),
        );
        rows.push((label, value));
        y += ROW_HEIGHT;
    }
    if detail_rows > 0 {
        y += GAP;
    }
    let mut choice_rects = Vec::with_capacity(choices);
    for _ in 0..choices {
        choice_rects.push(row(y, BUTTON_HEIGHT));
        y += BUTTON_HEIGHT;
    }
    if choices > 0 {
        y += GAP;
    }
    let apply_to_all_rect = if apply_to_all {
        let rect = row(y, ROW_HEIGHT);
        y += ROW_HEIGHT + GAP;
        rect
    } else {
        Rect::ZERO
    };
    y += PADDING;
    CollisionLayout {
        size: vec2(super::DIALOG_WIDTH, y),
        title,
        description: description_rect,
        rows,
        choices: choice_rects,
        apply_to_all: apply_to_all_rect,
    }
}

/// Строки сведений о файлах коллизии (`FileCollisionDialog.addFileDetails`):
/// имя, расположение, размер, дата и права. При `SAME_SOURCE_AND_DESTINATION`
/// показывается только источник под подписью «name».
#[must_use]
pub fn collision_detail_rows(
    dialog: &CollisionDialog,
    translator: &Translator,
    date_format: &CustomDateFormat,
) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    if dialog.collision() == FileCollision::SameSourceAndDestination {
        if let Some(source) = dialog.source() {
            let name = translator.get("name");
            rows.extend(file_detail_rows(source, &name, translator, date_format));
        }
    } else {
        if let Some(source) = dialog.source() {
            let label = translator.get("source");
            rows.extend(file_detail_rows(source, &label, translator, date_format));
        }
        let label = translator.get("destination");
        rows.extend(file_detail_rows(dialog.dest(), &label, translator, date_format));
    }
    rows
}

/// Сведения об одном файле: 5 строк «подпись — значение».
fn file_detail_rows(
    file: &FileHandle,
    label: &str,
    translator: &Translator,
    date_format: &CustomDateFormat,
) -> Vec<(String, String)> {
    let location = file.parent().map_or_else(
        || file.absolute_path_with(file.is_directory()),
        |parent| parent.absolute_path_with(true),
    );
    vec![
        (format!("{label}:"), file.name().to_owned()),
        (format!("{}:", translator.get("location")), location),
        (
            format!("{}:", translator.get("size")),
            format_size(file.size(), DIGITS_FULL | UNIT_LONG | INCLUDE_SPACE, translator),
        ),
        (format!("{}:", translator.get("date")), date_format.format(file.date())),
        (format!("{}:", translator.get("permissions")), file.permissions_string()),
    ]
}

/// Отрисовать диалог коллизии имён и вернуть выбор пользователя.
///
/// `None` — диалог ещё открыт; `Some(choice)` — пользователь выбрал действие
/// или закрыл диалог (`CollisionChoice::disposed`).
#[allow(clippy::too_many_arguments)]
pub fn show_collision_dialog(
    ui: &mut Ui,
    dialog: &CollisionDialog,
    apply_to_all: &mut bool,
    palette: Palette,
    cache: &ThemeCache,
    translator: &Translator,
    date_format: &CustomDateFormat,
) -> Option<CollisionChoice> {
    let rows = collision_detail_rows(dialog, translator, date_format);
    let choices = dialog.action_choices();
    let layout = collision_layout(
        dialog.description_key().is_some(),
        rows.len(),
        choices.len(),
        dialog.apply_to_all_available(),
    );
    let font = cache.table_font.font_id();
    let mut answer = None;
    let modal = Modal::new(Id::unique("mc-collision-dialog"))
        .frame(
            Frame::NONE
                .fill(palette.window_bg)
                .stroke(Stroke::new(1.0, palette.border))
                .inner_margin(0.0),
        )
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(layout.size, Sense::hover());
            let at = |r: Rect| r.translate(rect.min.to_vec2());
            let title = translator.get("file_collision_dialog.title");
            paint_text(ui, at(layout.title), &title, &font, palette.text);
            if let Some(key) = dialog.description_key() {
                paint_text(ui, at(layout.description), &translator.get(key), &font, palette.text);
            }
            for ((label, value), (label_rect, value_rect)) in rows.iter().zip(&layout.rows) {
                paint_text(ui, at(*label_rect), label, &font, palette.text_weak);
                paint_text(ui, at(*value_rect), value, &font, palette.text);
            }
            for (rect, choice) in layout.choices.iter().zip(choices) {
                if dialog_button(
                    ui,
                    at(*rect),
                    choice.action_key(),
                    &choice.action_name(translator),
                    palette,
                    &font,
                    false,
                ) {
                    answer =
                        Some(CollisionChoice { action: Some(choice), apply_to_all: *apply_to_all });
                }
            }
            if dialog.apply_to_all_available()
                && dialog_checkbox(
                    ui,
                    at(layout.apply_to_all),
                    "apply-to-all",
                    &translator.get("apply_to_all"),
                    *apply_to_all,
                    palette,
                    &font,
                )
            {
                *apply_to_all = !*apply_to_all;
            }
            if ui.input(|input| input.key_pressed(Key::Escape)) {
                answer = Some(CollisionChoice::disposed());
            }
        });
    if answer.is_none() && modal.backdrop_response.clicked() {
        return Some(CollisionChoice::disposed());
    }
    answer
}

/// Геометрия диалога нового имени (`FileCollisionRenameDialog`).
#[derive(Debug, Clone, Copy)]
pub struct RenameLayout {
    /// Размер диалога.
    pub size: Vec2,
    /// Заголовок.
    pub title: Rect,
    /// Подпись поля нового имени.
    pub label: Rect,
    /// Поле нового имени.
    pub field: Rect,
    /// Кнопка подтверждения.
    pub ok: Rect,
    /// Кнопка отмены.
    pub cancel: Rect,
}

/// Геометрия диалога нового имени.
#[must_use]
pub fn rename_layout() -> RenameLayout {
    let mut y = PADDING;
    let title = row(y, 22.0);
    y += 22.0 + GAP;
    let label = row(y, ROW_HEIGHT);
    y += ROW_HEIGHT + 4.0;
    let field = row(y, 22.0);
    y += 22.0 + GAP;
    let (ok, cancel) = ok_cancel(y);
    y += BUTTON_HEIGHT + PADDING;
    RenameLayout { size: vec2(super::DIALOG_WIDTH, y), title, label, field, ok, cancel }
}

/// Диалог ввода нового имени (`FileCollisionRenameDialog`): показывается по
/// запросу задания при коллизии (действие `Rename` правит имя в ячейке
/// таблицы, как `FileTable.editCurrentFilename` в Java).
pub struct RenameDialog {
    file: FileHandle,
    text: String,
    selection: Option<(usize, usize)>,
}

impl RenameDialog {
    /// Создать диалог: поле заполнено именем файла с выделением имени без
    /// расширения (`AbstractCopyDialog.selectDestinationFilename`).
    #[must_use]
    pub fn new(file: FileHandle) -> Self {
        let content = select_destination_filename(&file, file.name(), 0);
        Self { file, text: content.path().to_owned(), selection: Some(content.selection()) }
    }

    /// Файл, для которого вводится имя.
    #[must_use]
    pub const fn file(&self) -> &FileHandle {
        &self.file
    }

    /// Текст поля нового имени.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Выделение имени при открытии диалога (снимается после отрисовки).
    #[must_use]
    pub const fn selection(&self) -> Option<(usize, usize)> {
        self.selection
    }

    /// Задать текст поля (например, из теста).
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.selection = None;
    }

    /// Отрисовать диалог и обработать ввод за кадр.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        palette: Palette,
        cache: &ThemeCache,
        translator: &Translator,
    ) -> DialogState {
        show_rename_dialog(ui, self, palette, &cache.table_font.font_id(), translator)
    }
}

/// Отрисовать диалог нового имени (`FileCollisionRenameDialog`).
pub fn show_rename_dialog(
    ui: &mut Ui,
    dialog: &mut RenameDialog,
    palette: Palette,
    font: &egui::FontId,
    translator: &Translator,
) -> DialogState {
    let layout = rename_layout();
    let mut state = DialogState::Open;
    let modal = Modal::new(Id::unique("mc-rename-dialog"))
        .frame(
            Frame::NONE
                .fill(palette.window_bg)
                .stroke(Stroke::new(1.0, palette.border))
                .inner_margin(0.0),
        )
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(layout.size, Sense::hover());
            let at = |r: Rect| r.translate(rect.min.to_vec2());
            paint_text(ui, at(layout.title), &translator.get("rename"), font, palette.text);
            let label = format!("{} :", translator.get("rename_dialog.new_name"));
            paint_text(ui, at(layout.label), &label, font, palette.text);
            let id = field_id("rename");
            if let Some((start, end)) = dialog.selection.take() {
                apply_selection(ui, id, &dialog.text, start, end);
            }
            let _ = dialog_field(ui, at(layout.field), "rename", &mut dialog.text, palette, font);
            if dialog_button(
                ui,
                at(layout.ok),
                "rename-ok",
                &translator.get("rename"),
                palette,
                font,
                true,
            ) {
                state = DialogState::Accepted;
            }
            if dialog_button(
                ui,
                at(layout.cancel),
                "rename-cancel",
                &translator.get("cancel"),
                palette,
                font,
                false,
            ) {
                state = DialogState::Cancelled;
            }
            if ui.input(|input| input.key_pressed(Key::Escape)) {
                state = DialogState::Cancelled;
            }
            if ui.input(|input| input.key_pressed(Key::Enter)) && state == DialogState::Open {
                state = DialogState::Accepted;
            }
        });
    if modal.backdrop_response.clicked() {
        return DialogState::Cancelled;
    }
    state
}

/// Запрос диалога от фонового задания к UI-потоку.
#[derive(Debug)]
pub enum DialogRequest {
    /// Диалог коллизии имён (`FileCollisionDialog`).
    Collision(Box<CollisionDialog>),
    /// Новое имя для файла в приёмнике (`FileCollisionRenameDialog`).
    Rename(FileHandle),
}

/// Ответ UI-потока фоновому заданию.
#[derive(Debug)]
pub enum DialogReply {
    /// Выбор в диалоге коллизии.
    Choice(CollisionChoice),
    /// Новое имя или отмена.
    Name(Option<String>),
}

/// Ожидающий ответа запрос диалога.
pub struct PendingRequest {
    request: DialogRequest,
    reply: SyncSender<DialogReply>,
}

impl PendingRequest {
    /// Запрос диалога.
    #[must_use]
    pub const fn request(&self) -> &DialogRequest {
        &self.request
    }

    /// Забрать запрос и ответчик.
    #[must_use]
    pub fn into_parts(self) -> (DialogRequest, Responder) {
        (self.request, Responder(self.reply))
    }
}

/// Ответчик на запрос диалога: отправляет выбор в поток задания.
pub struct Responder(SyncSender<DialogReply>);

impl Responder {
    /// Отправить ответ; ошибка отправки означает, что задание уже завершено.
    pub fn answer(self, reply: DialogReply) {
        let _ = self.0.send(reply);
    }
}

/// Очередь запросов диалогов от фоновых заданий (`FileJob`) к UI-потоку.
#[derive(Default)]
pub struct DialogRequests {
    pending: Mutex<VecDeque<PendingRequest>>,
}

impl DialogRequests {
    /// Создать пустую очередь.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Отправить запрос и ждать ответа UI-потока (вызывается из потока
    /// задания; `None` — UI закрыл очередь, не ответив).
    fn ask(&self, request: DialogRequest, ctx: &egui::Context) -> Option<DialogReply> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(PendingRequest { request, reply });
        ctx.request_repaint();
        receiver.recv().ok()
    }

    /// Забрать самый старый запрос (вызывается UI-потоком на кадре).
    pub fn take(&self) -> Option<PendingRequest> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner).pop_front()
    }

    /// Число ожидающих запросов.
    #[must_use]
    pub fn len(&self) -> usize {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    /// Пуста ли очередь.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Обработчик диалогов задания (`CollisionDialogHandler`), показывающий их
/// через очередь UI-потока (замена Swing-диалогов `FileCollisionDialog` и
/// `FileCollisionRenameDialog`).
pub struct GuiDialogHandler {
    requests: Arc<DialogRequests>,
    ctx: egui::Context,
}

impl GuiDialogHandler {
    /// Создать обработчик для очереди `requests` и контекста `ctx`.
    #[must_use]
    pub const fn new(requests: Arc<DialogRequests>, ctx: egui::Context) -> Self {
        Self { requests, ctx }
    }
}

impl CollisionDialogHandler for GuiDialogHandler {
    fn show_collision_dialog(&self, dialog: &CollisionDialog) -> CollisionChoice {
        match self.requests.ask(DialogRequest::Collision(Box::new(dialog.clone())), &self.ctx) {
            Some(DialogReply::Choice(choice)) => choice,
            _ => CollisionChoice::disposed(),
        }
    }

    fn ask_rename(&self, dest_file: &FileHandle) -> Option<String> {
        match self.requests.ask(DialogRequest::Rename(dest_file.clone()), &self.ctx) {
            Some(DialogReply::Name(name)) => name,
            _ => None,
        }
    }
}
