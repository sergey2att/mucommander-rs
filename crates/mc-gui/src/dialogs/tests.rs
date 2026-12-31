use std::sync::Arc;

use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Ui, vec2};

use mc_job::collision::FileCollision;
use mc_job::collision_dialog::{CollisionChoice, CollisionDialogHandler};
use mc_job::{CollisionDialog, FileCollisionAction};
use mc_testkit::TempDir;
use mc_text::CustomDateFormat;
use mc_translator::{Locale, Translator};
use mc_vfs::FileSet;
use mc_vfs_local::LocalFile;

use super::collision::PendingRequest;
use super::*;
use crate::theme::data::ThemeData;
use crate::theme::{SystemColors, ThemeKind};

/// Экран headless-кадра.
fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))
}

/// Прямоугольник диалога по его размеру (модальное окно центрируется).
fn dialog_rect(size: Vec2) -> Rect {
    Rect::from_center_size(screen().center(), size)
}

/// Прямоугольник элемента диалога в координатах экрана.
fn at(rect: Rect, element: Rect) -> Rect {
    element.translate(rect.min.to_vec2())
}

fn translator() -> Translator {
    Translator::bundled(&Locale::english()).expect("bundled translator")
}

fn palette() -> Palette {
    ThemeKind::MaterialLight.palette()
}

fn cache() -> ThemeCache {
    let kind = ThemeKind::MaterialLight;
    let system = SystemColors::from_palette(&kind.palette());
    let data = ThemeData::new();
    ThemeCache::from_theme(&data, &system)
}

/// Прогнать кадр с событиями и вернуть результат отрисовки.
fn frame<R: Default>(ctx: &Context, events: Vec<Event>, mut f: impl FnMut(&mut Ui) -> R) -> R {
    let input = RawInput { screen_rect: Some(screen()), events, ..Default::default() };
    let mut out = R::default();
    ctx.run_ui(input, |ui| {
        out = f(ui);
    })
    .drop_without_applying_deltas();
    out
}

/// Кликнуть мышью в позицию `pos` (три кадра, как в тестах `app`).
fn click<R: Default>(ctx: &Context, pos: Pos2, mut f: impl FnMut(&mut Ui) -> R) -> R {
    frame(ctx, Vec::new(), &mut f);
    frame(ctx, vec![Event::PointerMoved(pos)], &mut f);
    frame(
        ctx,
        vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
        &mut f,
    );
    frame(
        ctx,
        vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
        &mut f,
    )
}

/// Нажать клавишу.
fn press<R: Default>(ctx: &Context, key: egui::Key, mut f: impl FnMut(&mut Ui) -> R) -> R {
    frame(
        ctx,
        vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        &mut f,
    )
}

fn local(dir: &TempDir, name: &str) -> mc_vfs::FileHandle {
    let path = dir.path().join(name).to_string_lossy().into_owned();
    mc_vfs::FileHandle::new(Arc::new(LocalFile::from_path(&path).expect("local file")))
}

/// Диалог переноса для одного файла `file.txt` в каталоге `dir`, приёмник —
/// каталог `dest`.
fn transfer_dialog(kind: TransferKind) -> (TempDir, TempDir, TransferDialog) {
    let source = TempDir::new("dialog-src").expect("tempdir");
    let dest = TempDir::new("dialog-dest").expect("tempdir");
    std::fs::write(source.path().join("file.txt"), b"data").expect("write");
    let files = FileSet::from_file(Some(local(&source, "")), local(&source, "file.txt"));
    let inactive = local(&dest, "");
    let vfs = Vfs::new();
    let dialog = TransferDialog::new(kind, files, &inactive, &vfs, "Copy");
    (source, dest, dialog)
}

fn test_path_field_content() {
    let dir = TempDir::new("path-field").expect("tempdir");
    let file = local(&dir, "photo.jpeg");
    let content = PathFieldContent::new("/tmp/dir/file.txt");
    assert_eq!(content.path(), "/tmp/dir/file.txt");
    assert_eq!(content.selection(), (0, 17));

    // Файл: выделяется имя без расширения.
    let selected = select_destination_filename(&file, "/dst/photo.jpeg", 5);
    assert_eq!(selected.path(), "/dst/photo.jpeg");
    assert_eq!(selected.selection(), (5, 10));

    // Файл без точки: выделяется всё имя.
    let no_ext = select_destination_filename(&file, "/dst/photo", 5);
    assert_eq!(no_ext.selection(), (5, 10));

    // Точка раньше начала имени (например, в каталоге) не считается расширением.
    let dotted_dir = select_destination_filename(&file, "/tmp.d/photo", 8);
    assert_eq!(dotted_dir.selection(), (8, 12));

    // Каталог: выделяется всё имя целиком.
    let folder = local(&dir, "");
    let folder_selected = select_destination_filename(&folder, "/dst/sub/", 5);
    assert_eq!(folder_selected.selection(), (5, 9));
    assert!(!is_application(&file));
    // Каталог с расширением .app — приложение только на macOS.
    std::fs::create_dir(dir.path().join("Foo.app")).expect("mkdir");
    let app_dir = local(&dir, "Foo.app");
    assert_eq!(is_application(&app_dir), cfg!(target_os = "macos"));
    assert!(!is_application(&local(&dir, "sub.txt")));
}

#[test]
fn transfer_kind__keys__match_java_resources() {
    assert_eq!(TransferKind::Copy.title_action_id(), "Copy");
    assert_eq!(TransferKind::LocalCopy.title_action_id(), "Copy");
    assert_eq!(TransferKind::Move.title_action_id(), "Move");
    assert_eq!(TransferKind::Copy.label_key(), "copy_dialog.destination");
    assert_eq!(TransferKind::LocalCopy.label_key(), "copy_dialog.destination");
    assert_eq!(TransferKind::Move.label_key(), "move_dialog.move_description");
    assert_eq!(TransferKind::Copy.ok_key(), "copy");
    assert_eq!(TransferKind::LocalCopy.ok_key(), "copy");
    assert_eq!(TransferKind::Move.ok_key(), "move");
    assert_eq!(TransferKind::Copy.error_title_key(), "copy_dialog.error_title");
    assert_eq!(TransferKind::LocalCopy.error_title_key(), "copy_dialog.error_title");
    assert_eq!(TransferKind::Move.error_title_key(), "move_dialog.error_title");
    assert_eq!(TransferKind::Copy.progress_title_key(), "copy_dialog.copying");
    assert_eq!(TransferKind::LocalCopy.progress_title_key(), "copy_dialog.copying");
    assert_eq!(TransferKind::Move.progress_title_key(), "move_dialog.moving");
}

#[test]
fn path_field_content__selection_and_accessors() {
    test_path_field_content();
}

#[test]
fn compute_initial_path__single_file__appends_name_and_selects_base() {
    let source = TempDir::new("initial-single").expect("tempdir");
    let dest = TempDir::new("initial-dest").expect("tempdir");
    std::fs::write(source.path().join("file.txt"), b"x").expect("write");
    let files = FileSet::from_file(Some(local(&source, "")), local(&source, "file.txt"));
    let inactive = local(&dest, "");
    let vfs = Vfs::new();
    let folder = inactive.absolute_path_with(true);
    let content = compute_initial_path(TransferKind::Copy, &files, &inactive, &vfs);
    assert_eq!(content.path(), format!("{folder}file.txt"));
    assert_eq!(content.selection(), (folder.len(), folder.len() + 4));
}

#[test]
fn compute_initial_path__directory_existing_in_destination__caret_at_end() {
    let source = TempDir::new("initial-dir").expect("tempdir");
    let dest = TempDir::new("initial-dir-dest").expect("tempdir");
    std::fs::create_dir(source.path().join("sub")).expect("mkdir");
    std::fs::create_dir(dest.path().join("sub")).expect("mkdir");
    let files = FileSet::from_file(Some(local(&source, "")), local(&source, "sub"));
    let inactive = local(&dest, "");
    let vfs = Vfs::new();
    let folder = inactive.absolute_path_with(true);
    let content = compute_initial_path(TransferKind::Copy, &files, &inactive, &vfs);
    assert_eq!(content.path(), folder);
    assert_eq!(content.selection(), (folder.len(), folder.len()));

    // Каталог с тем же именем не существует — дописывается имя целиком.
    std::fs::remove_dir(dest.path().join("sub")).expect("rmdir");
    let content = compute_initial_path(TransferKind::Copy, &files, &inactive, &vfs);
    assert_eq!(content.path(), format!("{folder}sub"));
    assert_eq!(content.selection(), (folder.len(), folder.len() + 3));
}

#[test]
fn compute_initial_path__multiple_files_and_local_copy__select_whole_path() {
    let source = TempDir::new("initial-many").expect("tempdir");
    let dest = TempDir::new("initial-many-dest").expect("tempdir");
    std::fs::write(source.path().join("a.txt"), b"a").expect("write");
    std::fs::write(source.path().join("b.txt"), b"b").expect("write");
    let mut files = FileSet::new(Some(local(&source, "")));
    files.add_all(&[local(&source, "a.txt"), local(&source, "b.txt")]);
    let inactive = local(&dest, "");
    let vfs = Vfs::new();
    let folder = inactive.absolute_path_with(true);
    let content = compute_initial_path(TransferKind::Move, &files, &inactive, &vfs);
    assert_eq!(content.path(), folder);
    assert_eq!(content.selection(), (0, folder.len()));

    // LocalCopy: только имя файла с выделением без расширения.
    let single = FileSet::from_file(Some(local(&source, "")), local(&source, "a.txt"));
    let content = compute_initial_path(TransferKind::LocalCopy, &single, &inactive, &vfs);
    assert_eq!(content.path(), "a.txt");
    assert_eq!(content.selection(), (0, 1));

    // LocalCopy без файлов — путь приёмника целиком.
    let empty = FileSet::new(None);
    let content = compute_initial_path(TransferKind::LocalCopy, &empty, &inactive, &vfs);
    assert_eq!(content.path(), folder);
}

#[test]
fn is_valid_destination__single_and_multiple_files() {
    let dir = TempDir::new("valid-dest").expect("tempdir");
    std::fs::create_dir(dir.path().join("folder")).expect("mkdir");
    std::fs::write(dir.path().join("file.txt"), b"x").expect("write");
    let vfs = Vfs::new();
    let registry = vfs.registry();
    let base = local(&dir, "");
    let folder = mc_vfs::resolve_destination(
        registry.as_ref(),
        &dir.path().join("folder").to_string_lossy(),
        Some(&base),
    );
    let file = mc_vfs::resolve_destination(
        registry.as_ref(),
        &dir.path().join("file.txt").to_string_lossy(),
        Some(&base),
    );
    let new_file = mc_vfs::resolve_destination(
        registry.as_ref(),
        &dir.path().join("new.txt").to_string_lossy(),
        Some(&base),
    );
    assert!(is_valid_destination(folder.as_ref(), 3));
    assert!(is_valid_destination(file.as_ref(), 1));
    assert!(is_valid_destination(new_file.as_ref(), 1));
    assert!(!is_valid_destination(file.as_ref(), 2));
    assert!(!is_valid_destination(new_file.as_ref(), 2));
    assert!(!is_valid_destination(None, 1));
}

#[test]
fn resolve_destination_path__valid_and_invalid__message() {
    let dir = TempDir::new("resolve-path").expect("tempdir");
    std::fs::create_dir(dir.path().join("folder")).expect("mkdir");
    let vfs = Vfs::new();
    let base = local(&dir, "");
    let translator = translator();
    let folder_path = dir.path().join("folder").to_string_lossy().into_owned();
    let resolved = resolve_destination_path(&vfs, &folder_path, Some(&base), None, 2, &translator)
        .expect("folder");
    assert_eq!(resolved.destination_type(), mc_vfs::DestinationType::ExistingFolder);

    let new_path = dir.path().join("new.txt").to_string_lossy().into_owned();
    let error = resolve_destination_path(&vfs, &new_path, Some(&base), None, 2, &translator)
        .expect_err("two files need a folder");
    assert!(error.contains(&new_path));

    let missing = dir.path().join("missing/new.txt").to_string_lossy().into_owned();
    assert!(resolve_destination_path(&vfs, &missing, Some(&base), None, 1, &translator).is_err());
    // Относительный путь без базового каталога не разрешается.
    assert!(resolve_destination_path(&vfs, "rel.txt", None, None, 1, &translator).is_err());
}

#[test]
fn transfer_dialog__new__defaults_and_accessors() {
    let (source, _dest, dialog) = transfer_dialog(TransferKind::Copy);
    assert_eq!(dialog.kind(), TransferKind::Copy);
    assert_eq!(dialog.title(), "Copy");
    assert_eq!(dialog.files().files().len(), 1);
    assert_eq!(dialog.file_exists_action(), FileCollisionAction::Ask);
    assert!(!dialog.skip_errors());
    assert!(!dialog.verify_integrity());
    assert!(!dialog.run_in_background());
    assert!(!dialog.details_expanded());
    assert_eq!(dialog.error(), None);
    assert!(dialog.selection().is_some());
    assert!(dialog.text().ends_with("file.txt"));
    let _ = source;
}

#[test]
fn transfer_dialog__layout__grows_with_expanded_details() {
    let (_source, _dest, dialog) = transfer_dialog(TransferKind::Copy);
    let collapsed = dialog.layout();
    assert_eq!(collapsed.details, Rect::ZERO);
    assert_eq!(collapsed.size.x, DIALOG_WIDTH);
    assert!(collapsed.ok.max.x <= collapsed.cancel.min.x);
    assert!(collapsed.cancel.max.x <= DIALOG_WIDTH);
    assert!(collapsed.title.min.y < collapsed.path.min.y);
    assert_eq!(collapsed.error.min.y, collapsed.path.max.y + 4.0);
}

#[test]
fn transfer_dialog__row_and_action_menu_geometry() {
    let row_rect = row(4.0, 10.0);
    assert_eq!(row_rect.min, Pos2::new(PADDING, 4.0));
    assert_eq!(row_rect.width(), CONTENT_WIDTH);
    let (ok, cancel) = ok_cancel(0.0);
    assert!(ok.max.x < cancel.min.x);
    let rows = action_menu_rows(row_rect, 3);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].min.y, row_rect.max.y);
    assert_eq!(rows[1].min.y, row_rect.max.y + ROW_HEIGHT);
    assert_eq!(rows[2].min.y, ROW_HEIGHT.mul_add(2.0, row_rect.max.y));
}

#[test]
fn transfer_dialog__show_and_enter_escape__accept_cancel() {
    let (_source, _dest, mut dialog) = transfer_dialog(TransferKind::Copy);
    let ctx = Context::default();
    let cache = cache();
    let palette = palette();
    let tr = translator();
    let rect = dialog_rect(dialog.layout().size);

    let state = frame(&ctx, Vec::new(), |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Open);

    let ok_pos = at(rect, dialog.layout().ok).center();
    let state = click(&ctx, ok_pos, |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Accepted);

    let cancel_pos = at(rect, dialog.layout().cancel).center();
    let state = click(&ctx, cancel_pos, |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Cancelled);

    let state = press(&ctx, egui::Key::Enter, |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Accepted);

    let state = press(&ctx, egui::Key::Escape, |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Cancelled);

    // Клик по затемнению закрывает диалог.
    let backdrop = Pos2::new(2.0, 2.0);
    let state = click(&ctx, backdrop, |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Cancelled);
}

#[test]
fn transfer_dialog__checkboxes_and_files_button__toggle() {
    let (_source, _dest, mut dialog) = transfer_dialog(TransferKind::Copy);
    let ctx = Context::default();
    let cache = cache();
    let palette = palette();
    let tr = translator();
    let rect = dialog_rect(dialog.layout().size);

    let skip = at(rect, dialog.layout().skip_errors).center();
    click(&ctx, skip, |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(dialog.skip_errors());

    let verify = at(rect, dialog.layout().verify_integrity).center();
    click(&ctx, verify, |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(dialog.verify_integrity());

    let background = at(rect, dialog.layout().run_in_background).center();
    click(&ctx, background, |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(dialog.run_in_background());

    // Повторный клик снимает флажок.
    click(&ctx, skip, |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(!dialog.skip_errors());

    // Кнопка «N files» раскрывает список файлов (1 строка).
    let files = at(rect, dialog.layout().files).center();
    click(&ctx, files, |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(dialog.details_expanded());
    assert_eq!(dialog.details_rows(), 1);
    let expanded = dialog.layout();
    assert!(expanded.details.height() > 0.0);

    // Повторный клик сворачивает список.
    let files = at(dialog_rect(dialog.layout().size), dialog.layout().files).center();
    click(&ctx, files, |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(!dialog.details_expanded());
    assert_eq!(dialog.details_rows(), 0);
}

#[test]
fn transfer_dialog__details_rows_capped_by_visible_rows() {
    let source = TempDir::new("details-many").expect("tempdir");
    let dest = TempDir::new("details-many-dest").expect("tempdir");
    let mut files = FileSet::new(Some(local(&source, "")));
    let mut handles = Vec::new();
    for index in 0..12 {
        let name = format!("f{index}.txt");
        std::fs::write(source.path().join(&name), b"x").expect("write");
        handles.push(local(&source, &name));
    }
    files.add_all(&handles);
    let inactive = local(&dest, "");
    let mut dialog = TransferDialog::new(TransferKind::Copy, files, &inactive, &Vfs::new(), "Copy");
    assert_eq!(dialog.details_rows(), 0);
    dialog.set_details_expanded(true);
    assert_eq!(dialog.details_rows(), FILE_DETAILS_ROWS);
    assert_eq!(dialog.layout().details.height(), 160.0);
}

#[test]
fn transfer_dialog__set_text_and_action_and_error__updates_state() {
    let (_source, _dest, mut dialog) = transfer_dialog(TransferKind::Move);
    dialog.set_text("/tmp/other");
    assert_eq!(dialog.text(), "/tmp/other");
    assert!(dialog.selection().is_none());
    dialog.set_file_exists_action(FileCollisionAction::Overwrite);
    assert_eq!(dialog.file_exists_action(), FileCollisionAction::Overwrite);
    dialog.set_error("invalid path");
    assert_eq!(dialog.error(), Some("invalid path"));
    dialog.set_text("/tmp/other");
    assert_eq!(dialog.error(), None);
    assert_eq!(dialog.title(), "Copy");
}

#[test]
fn transfer_dialog__action_menu__open_select_and_close() {
    let (_source, _dest, mut dialog) = transfer_dialog(TransferKind::Copy);
    let ctx = Context::default();
    let cache = cache();
    let palette = palette();
    let tr = translator();
    let rect = dialog_rect(dialog.layout().size);
    let combo = at(rect, dialog.layout().action_combo);
    let rows = action_menu_rows(combo, FileCollisionAction::ALL.len());

    click(&ctx, combo.center(), |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(dialog.menu_open);

    // Клик мимо меню закрывает список, не меняя действие.
    click(&ctx, Pos2::new(2.0, 2.0), |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(!dialog.menu_open);
    assert_eq!(dialog.file_exists_action(), FileCollisionAction::Ask);

    // Открыть заново и выбрать «overwrite» (третий пункт).
    click(&ctx, combo.center(), |ui| dialog.show(ui, palette, &cache, &tr));
    click(&ctx, rows[3].center(), |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(dialog.file_exists_action(), FileCollisionAction::Overwrite);
    assert!(!dialog.menu_open);

    // Повторный клик по комбобоксу закрывает открытый список.
    click(&ctx, combo.center(), |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(dialog.menu_open);
    click(&ctx, combo.center(), |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(!dialog.menu_open);
}

#[test]
fn transfer_dialog__text_field__selection_applied_and_edited() {
    let (_source, _dest, mut dialog) = transfer_dialog(TransferKind::Copy);
    let ctx = Context::default();
    let cache = cache();
    let palette = palette();
    let tr = translator();
    let rect = dialog_rect(dialog.layout().size);
    let field = at(rect, dialog.layout().path);
    // Фокус и выделение применяются в первом кадре.
    let _ = frame(&ctx, Vec::new(), |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(dialog.selection().is_none());
    // Клик по полю и ввод текста.
    click(&ctx, field.center(), |ui| dialog.show(ui, palette, &cache, &tr));
    frame(&ctx, vec![Event::Text("X".to_owned())], |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(dialog.text().contains('X'));
    assert_ne!(dialog.text(), "/tmp/file.txt");
}

#[test]
fn transfer_dialog__long_path_and_error__render_without_panic() {
    let (_source, _dest, mut dialog) = transfer_dialog(TransferKind::Copy);
    dialog.set_text("/very/long/path/".repeat(10));
    dialog.set_error("invalid path: очень длинное сообщение ".repeat(4));
    let ctx = Context::default();
    let cache = cache();
    let palette = palette();
    let tr = translator();
    let state = frame(&ctx, Vec::new(), |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Open);
}

#[test]
fn delete_dialog__new_and_title__trash_choice() {
    let source = TempDir::new("delete-new").expect("tempdir");
    std::fs::write(source.path().join("a.txt"), b"x").expect("write");
    let files = FileSet::from_file(Some(local(&source, "")), local(&source, "a.txt"));
    let dialog = DeleteDialog::new(files.clone(), false, true, "Delete", "Permanent Delete");
    assert!(dialog.move_to_trash());
    assert!(dialog.trash_available());
    assert_eq!(dialog.title(), "Delete");
    assert_eq!(dialog.files().files().len(), 1);
    assert!(!dialog.details_expanded());
    assert_eq!(dialog.details_rows(), 0);

    let permanent = DeleteDialog::new(files.clone(), true, true, "Delete", "Permanent Delete");
    assert!(!permanent.move_to_trash());
    assert_eq!(permanent.title(), "Permanent Delete");

    let no_trash = DeleteDialog::new(files, false, false, "Delete", "Permanent Delete");
    assert!(!no_trash.move_to_trash());
    assert!(!no_trash.trash_available());
    assert_eq!(no_trash.title(), "Permanent Delete");
    assert_eq!(no_trash.layout().trash, Rect::ZERO);
}

#[test]
fn delete_dialog__details_rows_capped() {
    let source = TempDir::new("delete-many").expect("tempdir");
    let mut files = FileSet::new(Some(local(&source, "")));
    let mut handles = Vec::new();
    for index in 0..11 {
        let name = format!("f{index}.txt");
        std::fs::write(source.path().join(&name), b"x").expect("write");
        handles.push(local(&source, &name));
    }
    files.add_all(&handles);
    let mut dialog = DeleteDialog::new(files, false, true, "Delete", "Permanent");
    dialog.set_details_expanded(true);
    assert_eq!(dialog.details_rows(), FILE_DETAILS_ROWS);
    assert!(dialog.layout().details.height() > 0.0);
}

#[test]
fn delete_dialog__show__click_toggles_details_and_confirms() {
    let source = TempDir::new("delete-show").expect("tempdir");
    std::fs::write(source.path().join("a.txt"), b"x").expect("write");
    let files = FileSet::from_file(Some(local(&source, "")), local(&source, "a.txt"));
    let mut dialog = DeleteDialog::new(files, false, true, "Delete", "Permanent");
    let ctx = Context::default();
    let cache = cache();
    let palette = palette();
    let tr = translator();
    let rect = dialog_rect(dialog.layout().size);

    let state = frame(&ctx, Vec::new(), |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Open);

    // Флажок «переместить в корзину» переключается на безвозвратное удаление.
    let trash = at(rect, dialog.layout().trash).center();
    click(&ctx, trash, |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(!dialog.move_to_trash());
    assert_eq!(dialog.title(), "Permanent");
    click(&ctx, trash, |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(dialog.move_to_trash());

    // Кнопка «N files» раскрывает список.
    let files_button = at(rect, dialog.layout().files).center();
    click(&ctx, files_button, |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(dialog.details_expanded());

    // OK подтверждает.
    let expanded = dialog_rect(dialog.layout().size);
    let ok = at(expanded, dialog.layout().ok).center();
    let state = click(&ctx, ok, |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Accepted);

    // Cancel отменяет.
    let cancel = at(expanded, dialog.layout().cancel).center();
    let state = click(&ctx, cancel, |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Cancelled);

    let state = press(&ctx, egui::Key::Enter, |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Accepted);
    let state = press(&ctx, egui::Key::Escape, |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Cancelled);

    // Клик по затемнению.
    let state = click(&ctx, Pos2::new(1.0, 1.0), |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Cancelled);
}

#[test]
fn delete_dialog__without_trash__hide_checkbox_and_render() {
    let source = TempDir::new("delete-no-trash").expect("tempdir");
    std::fs::write(source.path().join("a.txt"), b"x").expect("write");
    let files = FileSet::from_file(Some(local(&source, "")), local(&source, "a.txt"));
    let mut dialog = DeleteDialog::new(files, false, false, "Delete", "Permanent");
    let ctx = Context::default();
    let cache = cache();
    let palette = palette();
    let tr = translator();
    let state = frame(&ctx, Vec::new(), |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(state, DialogState::Open);
    assert!(!dialog.move_to_trash());
}

fn collision_dialog(same: bool) -> (TempDir, CollisionDialog) {
    let dir = TempDir::new("collision-gui").expect("tempdir");
    std::fs::write(dir.path().join("source.bin"), b"123456").expect("write");
    std::fs::write(dir.path().join("dest.bin"), b"123").expect("write");
    let source = local(&dir, "source.bin");
    let dest = local(&dir, "dest.bin");
    let dialog = CollisionDialog::new(
        if same {
            FileCollision::SameSourceAndDestination
        } else {
            FileCollision::DestinationFileAlreadyExists
        },
        Some(source),
        dest,
        true,
        true,
    );
    (dir, dialog)
}

#[test]
fn collision_detail_rows__source_and_destination__five_rows_each() {
    let (_dir, dialog) = collision_dialog(false);
    let tr = translator();
    let date_format = CustomDateFormat::from_pattern("yyyy-MM-dd HH:mm:ss");
    let rows = collision_detail_rows(&dialog, &tr, &date_format);
    assert_eq!(rows.len(), 10);
    assert_eq!(rows[0].0, "Source:");
    assert_eq!(rows[0].1, "source.bin");
    assert_eq!(rows[5].0, "Destination:");
    assert_eq!(rows[5].1, "dest.bin");
    assert!(rows.iter().any(|(label, _)| label == "Size:"));
    assert!(rows.iter().any(|(label, _)| label == "Permissions:"));
}

#[test]
fn collision_detail_rows__same_source_and_destination__only_source() {
    let (_dir, dialog) = collision_dialog(true);
    let tr = translator();
    let date_format = CustomDateFormat::from_pattern("yyyy-MM-dd HH:mm:ss");
    let rows = collision_detail_rows(&dialog, &tr, &date_format);
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0].0, "Name:");

    // Корень без родителя: расположение — собственный путь.
    let root = mc_vfs::FileHandle::new(Arc::new(LocalFile::from_path("/").expect("root")));
    let with_root =
        CollisionDialog::new(FileCollision::DestinationFileAlreadyExists, None, root, false, false);
    let root_rows = collision_detail_rows(&with_root, &tr, &date_format);
    assert_eq!(root_rows.len(), 5);

    // Без источника: только приёмник.
    let (_dir, base) = collision_dialog(false);
    let dest = base.dest().clone();
    let no_source =
        CollisionDialog::new(FileCollision::DestinationFileAlreadyExists, None, dest, false, false);
    let rows = collision_detail_rows(&no_source, &tr, &date_format);
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0].0, "Destination:");
}

#[test]
fn collision_layout__combinations__sizes() {
    let bare = collision_layout(false, 0, 1, false);
    assert_eq!(bare.description, Rect::ZERO);
    assert_eq!(bare.apply_to_all, Rect::ZERO);
    assert_eq!(bare.rows.len(), 0);
    assert_eq!(bare.choices.len(), 1);
    let full = collision_layout(true, 5, 7, true);
    assert_ne!(full.description, Rect::ZERO);
    assert_ne!(full.apply_to_all, Rect::ZERO);
    assert_eq!(full.rows.len(), 5);
    assert_eq!(full.choices.len(), 7);
    assert!(full.size.y > bare.size.y);
    let no_choices = collision_layout(false, 0, 0, false);
    assert_eq!(no_choices.choices.len(), 0);
}

#[test]
fn collision_dialog__show__choice_apply_to_all_escape_backdrop() {
    let (_dir, dialog) = collision_dialog(false);
    let mut apply_to_all = false;
    let ctx = Context::default();
    let cache = cache();
    let palette = palette();
    let tr = translator();
    let date_format = CustomDateFormat::from_pattern("yyyy-MM-dd HH:mm:ss");
    let rows = collision_detail_rows(&dialog, &tr, &date_format);
    let choices = dialog.action_choices();
    let layout = collision_layout(
        dialog.description_key().is_some(),
        rows.len(),
        choices.len(),
        dialog.apply_to_all_available(),
    );
    let rect = dialog_rect(layout.size);

    let answer = frame(&ctx, Vec::new(), |ui| {
        show_collision_dialog(ui, &dialog, &mut apply_to_all, palette, &cache, &tr, &date_format)
    });
    assert!(answer.is_none());

    // Флажок «применить ко всем».
    let checkbox = at(rect, layout.apply_to_all).center();
    click(&ctx, checkbox, |ui| {
        show_collision_dialog(ui, &dialog, &mut apply_to_all, palette, &cache, &tr, &date_format)
    });
    assert!(apply_to_all);

    // Выбор «overwrite» (третий пункт при multiple=true: cancel, skip, overwrite).
    let overwrite = at(rect, layout.choices[2]).center();
    let answer = click(&ctx, overwrite, |ui| {
        show_collision_dialog(ui, &dialog, &mut apply_to_all, palette, &cache, &tr, &date_format)
    });
    let choice = answer.expect("выбор сделан");
    assert_eq!(choice.action, Some(FileCollisionAction::Overwrite));
    assert!(choice.apply_to_all);

    let answer = press(&ctx, egui::Key::Escape, |ui| {
        show_collision_dialog(ui, &dialog, &mut apply_to_all, palette, &cache, &tr, &date_format)
    });
    assert_eq!(answer.map(|choice| choice.action), Some(None));

    let answer = click(&ctx, Pos2::new(1.0, 1.0), |ui| {
        show_collision_dialog(ui, &dialog, &mut apply_to_all, palette, &cache, &tr, &date_format)
    });
    assert_eq!(answer.map(|choice| choice.action), Some(None));
}

#[test]
fn collision_dialog__no_description_no_apply__renders() {
    let dir = TempDir::new("collision-min").expect("tempdir");
    std::fs::write(dir.path().join("dest.bin"), b"1").expect("write");
    let dest = local(&dir, "dest.bin");
    let dialog = CollisionDialog::new(FileCollision::None, None, dest, false, false);
    let mut apply_to_all = false;
    let ctx = Context::default();
    let cache = cache();
    let palette = palette();
    let tr = translator();
    let date_format = CustomDateFormat::from_pattern("yyyy-MM-dd HH:mm:ss");
    let answer = frame(&ctx, Vec::new(), |ui| {
        show_collision_dialog(ui, &dialog, &mut apply_to_all, palette, &cache, &tr, &date_format)
    });
    assert!(answer.is_none());
    assert!(!apply_to_all);
}

#[test]
fn rename_dialog__new__selects_name_without_extension() {
    let dir = TempDir::new("rename-dialog").expect("tempdir");
    std::fs::write(dir.path().join("photo.jpeg"), b"x").expect("write");
    let file = local(&dir, "photo.jpeg");
    let dialog = RenameDialog::new(file.clone());
    assert_eq!(dialog.file(), &file);
    assert_eq!(dialog.text(), "photo.jpeg");
    assert_eq!(dialog.selection(), Some((0, 5)));
    let layout = rename_layout();
    assert_eq!(layout.size.x, DIALOG_WIDTH);
    assert!(layout.field.min.y > layout.label.min.y);
    assert!(layout.ok.max.x < layout.cancel.min.x);
}

#[test]
fn rename_dialog__show__accept_cancel_and_keys() {
    let dir = TempDir::new("rename-show").expect("tempdir");
    std::fs::write(dir.path().join("photo.jpeg"), b"x").expect("write");
    let mut dialog = RenameDialog::new(local(&dir, "photo.jpeg"));
    dialog.set_text("renamed.txt");
    assert_eq!(dialog.text(), "renamed.txt");
    let ctx = Context::default();
    let cache = cache();
    let palette = palette();
    let tr = translator();
    let font = cache.table_font.font_id();
    let layout = rename_layout();
    let rect = dialog_rect(layout.size);

    let state =
        frame(&ctx, Vec::new(), |ui| show_rename_dialog(ui, &mut dialog, palette, &font, &tr));
    assert_eq!(state, DialogState::Open);

    let ok = at(rect, layout.ok).center();
    let state = click(&ctx, ok, |ui| show_rename_dialog(ui, &mut dialog, palette, &font, &tr));
    assert_eq!(state, DialogState::Accepted);

    let cancel = at(rect, layout.cancel).center();
    let state = click(&ctx, cancel, |ui| show_rename_dialog(ui, &mut dialog, palette, &font, &tr));
    assert_eq!(state, DialogState::Cancelled);

    let state = press(&ctx, egui::Key::Enter, |ui| {
        show_rename_dialog(ui, &mut dialog, palette, &font, &tr)
    });
    assert_eq!(state, DialogState::Accepted);

    let state = press(&ctx, egui::Key::Escape, |ui| {
        show_rename_dialog(ui, &mut dialog, palette, &font, &tr)
    });
    assert_eq!(state, DialogState::Cancelled);

    let state = click(&ctx, Pos2::new(1.0, 1.0), |ui| {
        show_rename_dialog(ui, &mut dialog, palette, &font, &tr)
    });
    assert_eq!(state, DialogState::Cancelled);
}

/// Дождаться запроса диалога от потока задания.
fn wait_request(requests: &DialogRequests) -> PendingRequest {
    for _ in 0..5000 {
        if let Some(request) = requests.take() {
            return request;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("запрос диалога не появился");
}

#[test]
fn dialog_requests__handler_roundtrip__answers_job_thread() {
    let requests = Arc::new(DialogRequests::new());
    let ctx = Context::default();
    assert!(requests.is_empty());
    assert_eq!(requests.len(), 0);
    assert_eq!(DialogRequests::new().len(), 0);

    let (_dir, dialog) = collision_dialog(false);
    let handler = Arc::new(GuiDialogHandler::new(Arc::clone(&requests), ctx));
    let worker_handler = Arc::clone(&handler);
    let worker_dialog = dialog.clone();
    let worker = std::thread::spawn(move || worker_handler.show_collision_dialog(&worker_dialog));

    let pending = wait_request(&requests);
    assert_eq!(requests.len(), 0);
    assert!(matches!(pending.request(), DialogRequest::Collision(_)));
    let (_, responder) = pending.into_parts();
    responder.answer(DialogReply::Choice(CollisionChoice::with_apply_to_all(
        FileCollisionAction::Overwrite,
    )));
    let choice = worker.join().expect("поток задания");
    assert_eq!(choice.action, Some(FileCollisionAction::Overwrite));
    assert!(choice.apply_to_all);

    // Запрос нового имени.
    let file = dialog.dest().clone();
    let worker_handler = Arc::clone(&handler);
    let worker = std::thread::spawn(move || worker_handler.ask_rename(&file));
    let pending = wait_request(&requests);
    assert!(matches!(pending.request(), DialogRequest::Rename(_)));
    let (_, responder) = pending.into_parts();
    responder.answer(DialogReply::Name(Some("new.bin".to_owned())));
    assert_eq!(worker.join().expect("поток задания").as_deref(), Some("new.bin"));
}

#[test]
fn dialog_requests__closed_channel__default_replies() {
    let requests = Arc::new(DialogRequests::new());
    let ctx = Context::default();
    let handler = GuiDialogHandler::new(Arc::clone(&requests), ctx);
    let (_dir, dialog) = collision_dialog(false);
    let worker_handler = Arc::new(handler);
    let worker = std::thread::spawn(move || worker_handler.show_collision_dialog(&dialog));
    // Закрываем запрос без ответа (как при закрытии окна).
    drop(wait_request(&requests));
    let choice = worker.join().expect("поток задания");
    assert_eq!(choice.action, None);

    // Ошибочный ответ для ask_rename также даёт отмену.
    let handler = GuiDialogHandler::new(Arc::clone(&requests), Context::default());
    let dir = TempDir::new("closed-rename").expect("tempdir");
    std::fs::write(dir.path().join("f.txt"), b"x").expect("write");
    let file = local(&dir, "f.txt");
    let worker_handler = Arc::new(handler);
    let worker = std::thread::spawn(move || worker_handler.ask_rename(&file));
    // Неверный вариант ответа трактуется как отмена.
    wait_request(&requests).into_parts().1.answer(DialogReply::Choice(CollisionChoice::disposed()));
    assert_eq!(worker.join().expect("поток задания"), None);
}

#[test]
fn dialog_requests__wrong_reply_variant__defaults() {
    let requests = Arc::new(DialogRequests::new());
    let ctx = Context::default();
    let handler = Arc::new(GuiDialogHandler::new(Arc::clone(&requests), ctx));
    let (_dir, dialog) = collision_dialog(false);
    let worker_handler = Arc::clone(&handler);
    let worker = std::thread::spawn(move || worker_handler.show_collision_dialog(&dialog));
    wait_request(&requests).into_parts().1.answer(DialogReply::Name(None));
    assert_eq!(worker.join().expect("поток").action, None);

    let dir = TempDir::new("wrong-reply").expect("tempdir");
    std::fs::write(dir.path().join("f.txt"), b"x").expect("write");
    let file = local(&dir, "f.txt");
    let worker_handler = Arc::clone(&handler);
    let worker = std::thread::spawn(move || worker_handler.ask_rename(&file));
    wait_request(&requests).into_parts().1.answer(DialogReply::Choice(CollisionChoice::disposed()));
    assert_eq!(worker.join().expect("поток"), None);
}

// --- Диалог упаковки (11.14) ---

use mc_archive::ArchiverFormat;

/// Диалог упаковки набора файлов `names` из исходного каталога в `dest`.
fn pack_dialog(names: &[&str]) -> (TempDir, TempDir, PackDialog) {
    let source = TempDir::new("pack-src").expect("tempdir");
    let dest = TempDir::new("pack-dest").expect("tempdir");
    for name in names {
        std::fs::write(source.path().join(name), b"data").expect("write");
    }
    let mut files = FileSet::new(Some(local(&source, "")));
    for name in names {
        files.push(local(&source, name));
    }
    let inactive = local(&dest, "");
    let dialog = PackDialog::new(files, &inactive, ArchiverFormat::Zip, "Pack");
    (source, dest, dialog)
}

#[test]
fn pack_dialog__new__initial_path_and_formats() {
    let (source, dest, single) = pack_dialog(&["a.txt"]);
    assert_eq!(single.formats(), ArchiverFormat::single_entry_formats());
    assert_eq!(single.format(), ArchiverFormat::Zip);
    assert_eq!(single.title(), "Pack");
    let dest_path = dest.path().to_str().expect("utf8");
    assert_eq!(single.text(), format!("{dest_path}/a.zip"));
    assert_eq!(single.selection(), Some((dest_path.len() + 1, dest_path.len() + 2)));
    assert!(single.comment_enabled());
    assert!(single.password_enabled());
    assert_eq!(single.comment(), "");
    assert_eq!(single.password(), "");
    assert_eq!(single.confirm_password(), "");
    assert!(!single.run_in_background());
    assert!(!single.details_expanded());
    assert!(single.error().is_none());
    assert_eq!(single.details_rows(), 0);
    assert_eq!(single.layout().details, Rect::ZERO);

    // Несколько файлов — только многозаписные форматы, имя по базовому каталогу.
    let (multi_source, _dest, multiple) = pack_dialog(&["a.txt", "b.txt"]);
    assert_eq!(multiple.formats(), ArchiverFormat::many_entries_formats());
    let folder = multi_source.path().file_name().expect("folder").to_str().expect("utf8");
    assert!(multiple.text().ends_with(&format!("{folder}.zip")), "{}", multiple.text());

    // Прошлый формат недоступен для многозаписного набора — берётся первый.
    let source_dir = TempDir::new("pack-dir").expect("tempdir");
    let dest_dir = TempDir::new("pack-dest").expect("tempdir");
    std::fs::create_dir(source_dir.path().join("folder")).expect("mkdir");
    let mut set = FileSet::new(Some(local(&source_dir, "")));
    set.push(local(&source_dir, "folder"));
    let dialog = PackDialog::new(set, &local(&dest_dir, ""), ArchiverFormat::Gzip, "Pack");
    assert_eq!(dialog.format(), ArchiverFormat::Zip);
    assert!(dialog.text().ends_with("folder.zip"), "{}", dialog.text());

    let single_again = PackDialog::new(
        {
            let mut set = FileSet::new(Some(local(&source, "")));
            set.push(local(&source, "a.txt"));
            set
        },
        &local(&dest, ""),
        ArchiverFormat::TarXz,
        "Pack",
    );
    assert_eq!(single_again.format(), ArchiverFormat::TarXz);
    assert!(single_again.text().ends_with("a.tar.xz"));
}

#[test]
fn pack_dialog__select_format__renames_extension_and_keeps_selection() {
    let (_source, _dest, mut dialog) = pack_dialog(&["a.txt"]);
    let before = dialog.text().to_owned();
    let selection = dialog.selection();
    dialog.select_format(ArchiverFormat::TarGzip);
    assert_eq!(dialog.format(), ArchiverFormat::TarGzip);
    assert_eq!(dialog.text(), format!("{}.tar.gz", before.strip_suffix(".zip").expect("zip")));
    assert_eq!(dialog.selection(), selection);
    // Тот же формат и недоступный формат ничего не меняют.
    dialog.set_text("/x/a.tar.gz");
    dialog.select_format(ArchiverFormat::TarGzip);
    assert_eq!(dialog.text(), "/x/a.tar.gz");
    dialog.select_format(ArchiverFormat::Zip);
    assert_eq!(dialog.text(), "/x/a.zip");
    // Путь без расширения прежнего формата не меняется.
    dialog.set_text("/x/a");
    dialog.select_format(ArchiverFormat::Gzip);
    assert_eq!(dialog.text(), "/x/a");
    assert!(!dialog.comment_enabled());
    assert!(!dialog.password_enabled());
    // Выделение до конца пути растёт вместе с расширением.
    dialog.set_text("/x/name.gz");
    dialog.set_selection((3, 10));
    dialog.select_format(ArchiverFormat::TarGzip);
    assert_eq!(dialog.text(), "/x/name.tar.gz");
    assert_eq!(dialog.selection(), Some((3, 14)));
}

#[test]
fn pack_dialog__passwords__validated_and_mismatch_error() {
    let tr = translator();
    let (_source, _dest, mut dialog) = pack_dialog(&["a.txt"]);
    dialog.set_passwords("secret", "other");
    let error = dialog.validate(&tr).expect_err("mismatch");
    assert_eq!(error, "The passwords do not match.");
    assert_eq!(dialog.validated_password(), Some("secret"));
    dialog.set_passwords("secret", "secret");
    assert!(dialog.validate(&tr).is_ok());
    assert_eq!(dialog.validated_password(), Some("secret"));
    dialog.set_passwords("", "");
    assert_eq!(dialog.validated_password(), None);
    dialog.set_comment("комментарий");
    assert_eq!(dialog.validated_comment(), Some("комментарий"));

    // Для форматов без шифрования пароль/комментарий игнорируются.
    dialog.select_format(ArchiverFormat::Tar);
    dialog.set_passwords("secret", "other");
    assert!(dialog.validate(&tr).is_ok());
    assert_eq!(dialog.validated_password(), None);
    assert_eq!(dialog.validated_comment(), None);
    dialog.set_error("invalid_path");
    assert_eq!(dialog.error(), Some("invalid_path"));
    dialog.set_text("/x/a.tar");
    assert!(dialog.error().is_none());
}

#[test]
fn pack_dialog__show__clicks_ok_cancel_format_and_options() {
    let (_source, _dest, mut dialog) = pack_dialog(&["a.txt", "b.txt"]);
    let ctx = Context::default();
    let cache = cache();
    let palette = palette();
    let tr = translator();

    let show = |ctx: &Context, dialog: &mut PackDialog| {
        frame(ctx, Vec::new(), |ui| dialog.show(ui, palette, &cache, &tr))
    };
    assert_eq!(show(&ctx, &mut dialog), DialogState::Open);

    // Раскрываем список форматов и выбираем второй пункт (Gzip недоступен —
    // берём Tar: список для двух файлов — Zip, Tar, Tar/Gzip, Tar/Bzip2, Tar/Xz).
    let rect = dialog_rect(dialog.layout().size);
    let combo = at(rect, dialog.layout().format_combo).center();
    let _ = click(&ctx, combo, |ui| dialog.show(ui, palette, &cache, &tr));
    let rows = action_menu_rows(at(rect, dialog.layout().format_combo), dialog.formats().len());
    let second = rows[1].center();
    let _ = click(&ctx, second, |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(dialog.format(), ArchiverFormat::Tar);
    assert_eq!(std::path::Path::new(dialog.text()).extension(), Some(std::ffi::OsStr::new("tar")));
    // Комментарий и пароль недоступны: клик по ним ничего не вводит.
    let comment = at(rect, dialog.layout().comment).center();
    let _ = click(&ctx, comment, |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(dialog.comment(), "");

    // Возвращаем Zip и вводим пароль/комментарий кликами в поля.
    dialog.select_format(ArchiverFormat::Zip);
    let password = at(rect, dialog.layout().password).center();
    let _ = click(&ctx, password, |ui| dialog.show(ui, palette, &cache, &tr));
    let _ =
        frame(&ctx, vec![Event::Text("pw".to_owned())], |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(dialog.password(), "pw");

    // Флажок «выполнить в фоне».
    let background = at(rect, dialog.layout().run_in_background).center();
    let _ = click(&ctx, background, |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(dialog.run_in_background());

    // Раскрытие списка файлов.
    let files_button = at(rect, dialog.layout().files).center();
    let _ = click(&ctx, files_button, |ui| dialog.show(ui, palette, &cache, &tr));
    assert!(dialog.details_expanded());
    assert_eq!(dialog.details_rows(), 2);
    let expanded_rect = dialog_rect(dialog.layout().size);
    assert_eq!(show(&ctx, &mut dialog), DialogState::Open);

    // Cancel, Esc и Enter.
    let cancel = at(expanded_rect, dialog.layout().cancel).center();
    assert_eq!(
        click(&ctx, cancel, |ui| dialog.show(ui, palette, &cache, &tr)),
        DialogState::Cancelled
    );
    assert_eq!(
        press(&ctx, egui::Key::Escape, |ui| dialog.show(ui, palette, &cache, &tr)),
        DialogState::Cancelled
    );
    let ok = at(expanded_rect, dialog.layout().ok).center();
    assert_eq!(click(&ctx, ok, |ui| dialog.show(ui, palette, &cache, &tr)), DialogState::Accepted);
    assert_eq!(
        press(&ctx, egui::Key::Enter, |ui| dialog.show(ui, palette, &cache, &tr)),
        DialogState::Accepted
    );
    // Клик по затемнению закрывает диалог.
    assert_eq!(
        click(&ctx, Pos2::new(1.0, 1.0), |ui| dialog.show(ui, palette, &cache, &tr)),
        DialogState::Cancelled
    );
}

#[test]
fn pack_dialog__format_menu__click_outside_closes() {
    let (_source, _dest, mut dialog) = pack_dialog(&["a.txt"]);
    let ctx = Context::default();
    let cache = cache();
    let palette = palette();
    let tr = translator();
    dialog.set_details_expanded(true);
    dialog.set_comment("note");
    assert_eq!(
        frame(&ctx, Vec::new(), |ui| dialog.show(ui, palette, &cache, &tr)),
        DialogState::Open
    );
    let rect = dialog_rect(dialog.layout().size);
    let combo = at(rect, dialog.layout().format_combo).center();
    let _ = click(&ctx, combo, |ui| dialog.show(ui, palette, &cache, &tr));
    // Клик мимо списка закрывает его без смены формата.
    let _ = click(&ctx, Pos2::new(1.0, 1.0), |ui| dialog.show(ui, palette, &cache, &tr));
    assert_eq!(dialog.format(), ArchiverFormat::Zip);
    // Меню закрыто — следующий клик по затемнению отменяет диалог.
    assert_eq!(
        click(&ctx, Pos2::new(1.0, 1.0), |ui| dialog.show(ui, palette, &cache, &tr)),
        DialogState::Cancelled
    );
}

#[test]
fn pack_formats__single_file_dir_and_many__matches_java() {
    let dir = TempDir::new("pack-formats").expect("tempdir");
    std::fs::write(dir.path().join("a.txt"), b"x").expect("write");
    std::fs::create_dir(dir.path().join("sub")).expect("mkdir");
    let single = FileSet::from_file(None, local(&dir, "a.txt"));
    assert_eq!(pack_formats(&single), ArchiverFormat::ALL);
    let folder = FileSet::from_file(None, local(&dir, "sub"));
    assert_eq!(pack_formats(&folder), ArchiverFormat::MANY_ENTRIES);
    let empty = FileSet::new(None);
    assert_eq!(pack_formats(&empty), ArchiverFormat::ALL);
}

#[test]
fn pack_initial_path__root_base__no_folder_name() {
    let dest = TempDir::new("pack-root-dest").expect("tempdir");
    let root = mc_vfs::FileHandle::new(Arc::new(LocalFile::from_path("/").expect("root")));
    let mut set = FileSet::new(Some(root));
    set.push(local(&dest, "a.txt"));
    let content = pack_initial_path(&set, &local(&dest, ""), ArchiverFormat::Zip);
    assert_eq!(content.path(), format!("{}/a.zip", dest.path().to_str().expect("utf8")));
    // Несколько файлов с базовым каталогом-корнем — имя пустое.
    let mut many = FileSet::new(Some(mc_vfs::FileHandle::new(Arc::new(
        LocalFile::from_path("/").expect("root"),
    ))));
    many.push(local(&dest, "a.txt"));
    many.push(local(&dest, "a.txt"));
    let many_path = pack_initial_path(&many, &local(&dest, ""), ArchiverFormat::Zip);
    assert_eq!(many_path.path(), format!("{}/.zip", dest.path().to_str().expect("utf8")));
    let empty = pack_initial_path(&FileSet::new(None), &local(&dest, ""), ArchiverFormat::Zip);
    assert_eq!(empty.path(), format!("{}/.zip", dest.path().to_str().expect("utf8")));
}
