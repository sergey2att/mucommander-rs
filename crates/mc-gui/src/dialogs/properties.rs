//! Диалог свойств файла (`PropertiesDialog`).
//!
//! Java-оригинал: `ui/dialog/file/PropertiesDialog.java` и
//! `job/impl/PropertiesJob.java`. Диалог показывает число файлов и каталогов
//! (с рекурсивным обходом), общий размер и расположение базового каталога;
//! для одного локального файла добавляются расширенные сведения — права,
//! владелец, группа и дата изменения (в Java их поставляет
//! `DesktopManager.getExtendedFileProperties`, в порте — геттеры `File`).
//!
//! Отличия от Java: подсчёт выполняется синхронно при открытии диалога (R2:
//! без фонового потока и спиннера, для локальной ФС это быстрый обход);
//! заголовок и кнопка подтверждения сразу показывают готовый результат.

use egui::{Frame, Id, Key, Modal, Pos2, Rect, Sense, Stroke, Ui, Vec2, vec2};

use mc_text::{
    CustomDateFormat, DIGITS_FULL, DIGITS_MEDIUM, INCLUDE_SPACE, ROUND_TO_KB, UNIT_LONG,
    format_size,
};
use mc_translator::Translator;
use mc_vfs::{FileHandle, FileSet};

use crate::theme::{Palette, ThemeCache};

use super::{
    BUTTON_HEIGHT, DIALOG_WIDTH, DialogState, GAP, PADDING, ROW_HEIGHT, dialog_button, ok_cancel,
    paint_text, row,
};

/// Высота строки свойств.
const PROPERTY_ROW_HEIGHT: f32 = ROW_HEIGHT + 2.0;
/// Ширина колонки подписей.
const LABEL_WIDTH: f32 = 112.0;

/// Итог обхода набора файлов (`PropertiesJob`): счётчики и общий размер.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PropertiesSummary {
    /// Число обычных файлов (без каталогов).
    pub files: usize,
    /// Число каталогов.
    pub folders: usize,
    /// Суммарный размер в байтах.
    pub total_bytes: i64,
}

/// Посчитать файлы, каталоги и общий размер с рекурсивным обходом каталогов
/// (`PropertiesJob.processFile`).
///
/// Скрытые файлы пропускаются, если `show_hidden_files` выключен; нечитаемые
/// каталоги молча пропускаются.
#[must_use]
pub fn summarize_files(files: &[FileHandle], show_hidden_files: bool) -> PropertiesSummary {
    let mut summary = PropertiesSummary::default();
    for file in files {
        summarize_file(file, show_hidden_files, &mut summary);
    }
    summary
}

fn summarize_file(file: &FileHandle, show_hidden_files: bool, summary: &mut PropertiesSummary) {
    if file.is_hidden() && !show_hidden_files {
        return;
    }
    if file.is_directory() && !file.is_symlink() {
        summary.folders += 1;
        if let Ok(children) = file.children() {
            for child in children {
                summarize_file(&child, show_hidden_files, summary);
            }
        }
    } else {
        summary.files += 1;
        let size = file.size();
        if size > 0 {
            summary.total_bytes += size;
        }
    }
}

/// Дополнительные сведения об одном файле.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileDetails {
    permissions: String,
    owner: Option<String>,
    group: Option<String>,
    date: String,
}

impl FileDetails {
    fn of(file: &FileHandle, date_format: &CustomDateFormat) -> Self {
        Self {
            permissions: file.permissions_string(),
            owner: file.owner().map(str::to_owned),
            group: file.group().map(str::to_owned),
            date: date_format.format(file.date()),
        }
    }
}

/// Строка «подпись — значение» диалога свойств.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyRow {
    /// Подпись строки (`Contents`, `Location`, `Size`, …).
    pub label: String,
    /// Значение строки.
    pub value: String,
}

/// Геометрия строки свойств.
#[derive(Debug, Clone, Copy)]
pub struct PropertyRowLayout {
    /// Колонка подписи.
    pub label: Rect,
    /// Колонка значения.
    pub value: Rect,
}

/// Геометрия диалога свойств (координаты относительно угла диалога).
#[derive(Debug, Clone)]
pub struct PropertiesLayout {
    /// Размер диалога.
    pub size: Vec2,
    /// Заголовок.
    pub title: Rect,
    /// Строки свойств.
    pub rows: Vec<PropertyRowLayout>,
    /// Кнопка подтверждения.
    pub ok: Rect,
}

/// Геометрия диалога свойств по числу строк.
#[must_use]
pub fn properties_layout(row_count: usize) -> PropertiesLayout {
    let mut y = PADDING;
    let title = row(y, 22.0);
    y += 22.0 + GAP;
    let rows = (0..row_count)
        .map(|_| {
            let label =
                Rect::from_min_size(Pos2::new(PADDING, y), vec2(LABEL_WIDTH, PROPERTY_ROW_HEIGHT));
            let value = Rect::from_min_size(
                Pos2::new(PADDING + LABEL_WIDTH, y),
                vec2(super::CONTENT_WIDTH - LABEL_WIDTH, PROPERTY_ROW_HEIGHT),
            );
            y += PROPERTY_ROW_HEIGHT;
            PropertyRowLayout { label, value }
        })
        .collect();
    y += GAP;
    let (ok, _) = ok_cancel(y);
    y += BUTTON_HEIGHT + PADDING;
    PropertiesLayout { size: vec2(DIALOG_WIDTH, y), title, rows, ok }
}

/// Диалог свойств файла или группы файлов (`PropertiesDialog`).
pub struct PropertiesDialog {
    files: FileSet,
    title: String,
    summary: PropertiesSummary,
    location: String,
    single: Option<FileDetails>,
}

impl PropertiesDialog {
    /// Создать диалог, посчитав счётчики и размер синхронно.
    #[must_use]
    pub fn new(
        files: FileSet,
        show_hidden_files: bool,
        title: impl Into<String>,
        date_format: &CustomDateFormat,
    ) -> Self {
        let summary = summarize_files(files.files(), show_hidden_files);
        let location = files.base_folder().map(|folder| folder.absolute_path()).unwrap_or_default();
        let single = if files.len() == 1 {
            files.files().first().map(|file| FileDetails::of(file, date_format))
        } else {
            None
        };
        Self { files, title: title.into(), summary, location, single }
    }

    /// Файлы, для которых открыт диалог.
    #[must_use]
    pub const fn files(&self) -> &FileSet {
        &self.files
    }

    /// Заголовок диалога.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Итог обхода файлов.
    #[must_use]
    pub const fn summary(&self) -> PropertiesSummary {
        self.summary
    }

    /// Путь базового каталога (`Location`).
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    /// Строка «Contents»: файлы и каталоги через запятую (как в Java).
    #[must_use]
    pub fn contents_text(&self, translator: &Translator) -> String {
        let files = if self.summary.files > 0 {
            translator.get_with_params("nb_files", &[&self.summary.files.to_string()])
        } else {
            String::new()
        };
        let folders = if self.summary.folders > 0 {
            translator.get_with_params("nb_folders", &[&self.summary.folders.to_string()])
        } else {
            String::new()
        };
        if !files.is_empty() && !folders.is_empty() {
            format!("{files}, {folders}")
        } else {
            format!("{files}{folders}")
        }
    }

    /// Строка «Size»: молучастый и полный формат (`SizeFormat` Java).
    #[must_use]
    pub fn size_text(&self, translator: &Translator) -> String {
        let brief = format_size(
            self.summary.total_bytes,
            DIGITS_MEDIUM | UNIT_LONG | INCLUDE_SPACE | ROUND_TO_KB,
            translator,
        );
        let full = format_size(
            self.summary.total_bytes,
            DIGITS_FULL | UNIT_LONG | INCLUDE_SPACE,
            translator,
        );
        format!("{brief} ({full})")
    }

    /// Строки диалога: содержимое, расположение, размер и (для одного файла)
    /// права, владелец, группа и дата.
    #[must_use]
    pub fn rows(&self, translator: &Translator) -> Vec<PropertyRow> {
        let mut rows = vec![
            PropertyRow {
                label: translator.get("properties_dialog.contents"),
                value: self.contents_text(translator),
            },
            PropertyRow { label: translator.get("location"), value: self.location.clone() },
            PropertyRow { label: translator.get("size"), value: self.size_text(translator) },
        ];
        if let Some(details) = &self.single {
            rows.push(PropertyRow {
                label: translator.get("permissions"),
                value: details.permissions.clone(),
            });
            if let Some(owner) = &details.owner {
                rows.push(PropertyRow { label: translator.get("owner"), value: owner.clone() });
            }
            if let Some(group) = &details.group {
                rows.push(PropertyRow { label: translator.get("group"), value: group.clone() });
            }
            rows.push(PropertyRow { label: translator.get("date"), value: details.date.clone() });
        }
        rows
    }

    /// Геометрия диалога для текущего числа строк.
    #[must_use]
    pub fn layout(&self, translator: &Translator) -> PropertiesLayout {
        properties_layout(self.rows(translator).len())
    }

    /// Отрисовать диалог и обработать ввод за кадр.
    pub fn show(
        &self,
        ui: &mut Ui,
        palette: Palette,
        cache: &ThemeCache,
        translator: &Translator,
    ) -> DialogState {
        let rows = self.rows(translator);
        let layout = properties_layout(rows.len());
        let font = cache.table_font.font_id();
        let mut state = DialogState::Open;
        let modal = Modal::new(Id::unique("mc-properties-dialog"))
            .frame(
                Frame::NONE
                    .fill(palette.window_bg)
                    .stroke(Stroke::new(1.0, palette.border))
                    .inner_margin(0.0),
            )
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(layout.size, Sense::hover());
                let at = |r: Rect| r.translate(rect.min.to_vec2());
                paint_text(ui, at(layout.title), &self.title, &font, palette.text);
                for (row, rects) in rows.iter().zip(&layout.rows) {
                    let label = format!("{} :", row.label);
                    paint_text(ui, at(rects.label), &label, &font, palette.text_weak);
                    paint_text(ui, at(rects.value), &row.value, &font, palette.text);
                }
                if dialog_button(
                    ui,
                    at(layout.ok),
                    "properties-ok",
                    &translator.get("ok"),
                    palette,
                    &font,
                    true,
                ) {
                    state = DialogState::Accepted;
                }
                if ui.input(|input| input.key_pressed(Key::Escape)) {
                    state = DialogState::Cancelled;
                } else if ui.input(|input| input.key_pressed(Key::Enter))
                    && state == DialogState::Open
                {
                    state = DialogState::Accepted;
                }
            });
        if modal.backdrop_response.clicked() {
            return DialogState::Cancelled;
        }
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{SystemColors, ThemeKind};
    use egui::Context;
    use mc_testkit::TempDir;
    use std::sync::Arc;

    fn local(dir: &TempDir, name: &str) -> FileHandle {
        let path = dir.path().join(name).to_string_lossy().into_owned();
        FileHandle::new(Arc::new(mc_vfs_local::LocalFile::from_path(&path).expect("local file")))
    }

    #[test]
    fn summarize_files__nested_tree_and_hidden__counts_files_folders_bytes() {
        let dir = TempDir::new("props-summary").expect("tempdir");
        std::fs::create_dir(dir.path().join("sub")).expect("mkdir");
        std::fs::write(dir.path().join("a.txt"), b"12345").expect("write");
        std::fs::write(dir.path().join("sub").join("b.txt"), b"123").expect("write");
        std::fs::write(dir.path().join(".hidden"), b"9999999").expect("write");
        let files = vec![local(&dir, "")];
        let visible = summarize_files(&files, false);
        assert_eq!(visible, PropertiesSummary { files: 2, folders: 2, total_bytes: 8 });
        let all = summarize_files(&files, true);
        assert_eq!(all, PropertiesSummary { files: 3, folders: 2, total_bytes: 15 });
    }

    #[test]
    fn summarize_files__symlink_directory__counted_as_file() {
        let dir = TempDir::new("props-link").expect("tempdir");
        std::fs::create_dir(dir.path().join("target")).expect("mkdir");
        std::fs::write(dir.path().join("target").join("inside.txt"), b"abc").expect("write");
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path().join("target"), dir.path().join("link"))
            .expect("symlink");
        #[cfg(not(unix))]
        std::fs::create_dir(dir.path().join("link")).expect("mkdir");
        let link = local(&dir, "link");
        let summary = summarize_files(std::slice::from_ref(&link), false);
        // На Unix ссылка не обходится и считается файлом; на не-Unix — каталог.
        if cfg!(unix) {
            assert_eq!(summary.folders, 0);
            assert_eq!(summary.files, 1);
        } else {
            assert_eq!(summary.folders, 1);
        }
        // Несуществующий путь не паникует и считается файлом (как в Java).
        let missing = local(&dir, "missing");
        assert_eq!(
            summarize_files(&[missing], false),
            PropertiesSummary { files: 1, folders: 0, total_bytes: 0 }
        );
    }

    #[test]
    fn properties_dialog__rows_and_texts_for_single_file() {
        let dir = TempDir::new("props-single").expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), b"abcdef").expect("write");
        let files = FileSet::from_file(Some(local(&dir, "")), local(&dir, "a.txt"));
        let date_format = CustomDateFormat::from_pattern("yyyy-MM-dd HH:mm:ss");
        let dialog = PropertiesDialog::new(files, false, "a.txt Properties", &date_format);
        let tr = Translator::bundled(&mc_translator::Locale::english()).expect("translator");
        assert_eq!(dialog.title(), "a.txt Properties");
        assert_eq!(dialog.files().len(), 1);
        assert_eq!(dialog.summary().files, 1);
        assert_eq!(dialog.summary().total_bytes, 6);
        assert_eq!(dialog.location(), format!("{}/", dir.path().display()));
        assert_eq!(dialog.contents_text(&tr), "1 file(s)");
        assert_eq!(dialog.size_text(&tr), "1 KB (6 bytes)");
        let rows = dialog.rows(&tr);
        assert_eq!(rows[0].label, "Contents");
        assert_eq!(rows[1].label, "Location");
        assert_eq!(rows[2].label, "Size");
        assert_eq!(rows[2].value, "1 KB (6 bytes)");
        assert_eq!(rows[3].label, "Permissions");
        assert!(rows[3].value.starts_with('-'));
        // Дата и владелец/группа присутствуют на Unix-хосте.
        assert!(rows.iter().any(|row| row.label == "Date"));
        assert_eq!(dialog.layout(&tr).rows.len(), rows.len());
        assert!(dialog.layout(&tr).size.y > DIALOG_WIDTH / 2.0);
    }

    #[test]
    fn properties_dialog__multiple_files_and_empty_summary() {
        let dir = TempDir::new("props-multi").expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), b"x").expect("write");
        std::fs::write(dir.path().join("b.txt"), b"y").expect("write");
        let mut files = FileSet::new(Some(local(&dir, "")));
        let a = local(&dir, "a.txt");
        let b = local(&dir, "b.txt");
        files.add_all(&[a, b]);
        let date_format = CustomDateFormat::from_pattern("yyyy-MM-dd HH:mm");
        let dialog = PropertiesDialog::new(files, false, "Properties", &date_format);
        let tr = Translator::bundled(&mc_translator::Locale::english()).expect("translator");
        assert_eq!(dialog.summary(), PropertiesSummary { files: 2, folders: 0, total_bytes: 2 });
        let rows = dialog.rows(&tr);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].value, "2 file(s)");
        // Каталог с файлом: обе части строки Contents через запятую.
        let folder_dialog = PropertiesDialog::new(
            FileSet::from_file(Some(local(&dir, "")), local(&dir, "")),
            false,
            "Properties",
            &date_format,
        );
        assert_eq!(folder_dialog.contents_text(&tr), "2 file(s), 1 folder(s)");
        // Пустой набор — пустая строка содержимого.
        let empty = PropertiesDialog::new(FileSet::new(None), false, "Properties", &date_format);
        assert_eq!(empty.contents_text(&tr), "");
        assert_eq!(empty.location(), "");
        assert_eq!(empty.summary(), PropertiesSummary::default());
    }

    #[test]
    fn properties_dialog__show__accept_cancel_and_escape() {
        let dir = TempDir::new("props-show").expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), b"hi").expect("write");
        let files = FileSet::from_file(Some(local(&dir, "")), local(&dir, "a.txt"));
        let date_format = CustomDateFormat::from_pattern("yyyy-MM-dd HH:mm:ss");
        let dialog = PropertiesDialog::new(files, false, "Properties", &date_format);
        let tr = Translator::bundled(&mc_translator::Locale::english()).expect("translator");
        let ctx = Context::default();
        let kind = ThemeKind::MaterialLight;
        let system = SystemColors::from_palette(&kind.palette());
        let cache = ThemeCache::from_theme(&crate::theme::data::ThemeData::new(), &system);
        let palette = kind.palette();
        let layout = dialog.layout(&tr);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let rect = Rect::from_center_size(screen.center(), layout.size);
        let show = |ui: &mut Ui| dialog.show(ui, palette, &cache, &tr);
        let state = run(&ctx, Vec::new(), show);
        assert_eq!(state, DialogState::Open);
        // Enter и OK подтверждают.
        let state = run(
            &ctx,
            vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            show,
        );
        assert_eq!(state, DialogState::Accepted);
        let ok = layout.ok.translate(rect.min.to_vec2()).center();
        let state = click(&ctx, ok, show);
        assert_eq!(state, DialogState::Accepted);
        // Escape и клик по затемнению отменяют.
        let state = run(
            &ctx,
            vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            show,
        );
        assert_eq!(state, DialogState::Cancelled);
        let state = click(&ctx, Pos2::new(1.0, 1.0), show);
        assert_eq!(state, DialogState::Cancelled);
    }

    fn run<R: Default>(
        ctx: &Context,
        events: Vec<egui::Event>,
        mut f: impl FnMut(&mut Ui) -> R,
    ) -> R {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut out = R::default();
        ctx.run_ui(input, |ui| out = f(ui)).drop_without_applying_deltas();
        out
    }

    fn click(ctx: &Context, pos: Pos2, mut f: impl FnMut(&mut Ui) -> DialogState) -> DialogState {
        run(ctx, Vec::new(), &mut f);
        run(ctx, vec![egui::Event::PointerMoved(pos)], &mut f);
        run(
            ctx,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut f,
        );
        run(
            ctx,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut f,
        )
    }
}
