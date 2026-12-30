//! Drag-and-drop: порт `com.mucommander.ui.dnd.*` (этап 11.10).
//!
//! Модель переносит `ui/dnd/*` без Swing/AWT:
//!
//! - [`TransferableFileSet`] (`TransferableFileSet`): набор файлов и
//!   поддерживаемые представления (внутренний `FileSet`, file list, строки,
//!   `text/uri-list`), включая правило Java-конструктора для локального
//!   базового каталога;
//! - [`DndContext`] (`DnDContext`): инициатор перетаскивания и модификаторы
//!   жеста;
//! - [`drag_file_set`] (`FileDragSourceListener.dragGestureRecognized`):
//!   какие файлы тащить из строки таблицы (отмеченные или одну строку,
//!   `..` не тащится);
//! - [`can_import_internal`], [`resolve_drop_action`],
//!   [`effective_drop_action`] (`FileDropTransferHandler`): запрет дропа в ту
//!   же панель/каталог и выбор COPY/MOVE по модификаторам и настройке
//!   `set_drop_action_to_copy`;
//! - [`parse_paths`], [`parse_text`] (`TransferableFileSet.getTransferFiles`):
//!   разбор внешних file list/строк путей.
//!
//! Отличия от Java (подробности — `docs/BACKLOG.md` #99):
//! - egui/eframe отдаёт внешние сброшенные файлы только как пути
//!   (`RawInput::dropped_files`), а исходящее перетаскивание в другие
//!   приложения не поддерживает — внутренний drag идёт через
//!   `egui::DragAndDrop`, наружу доступен только текстовый буфер;
//! - `DndContext` не статический синглтон, а значение в [`DragPayload`].

use std::path::{Path, PathBuf};

use egui::Modifiers;
use mc_vfs::{FileHandle, FileSet};

use crate::file_table::FileTable;
use crate::vfs::Vfs;

/// Действие `DnD` `NONE` (`DnDConstants.ACTION_NONE`).
pub const ACTION_NONE: u8 = 0;
/// Действие `DnD` `COPY` (`DnDConstants.ACTION_COPY`).
pub const ACTION_COPY: u8 = 1;
/// Действие `DnD` `MOVE` (`DnDConstants.ACTION_MOVE`).
pub const ACTION_MOVE: u8 = 2;
/// Действие `DnD` `LINK` (`DnDConstants.ACTION_LINK`).
pub const ACTION_LINK: u8 = 4;
/// Набор действий источника по умолчанию
/// (`DnDConstants.ACTION_COPY | ACTION_MOVE | ACTION_LINK`).
pub const SOURCE_ACTIONS: u8 = ACTION_COPY | ACTION_MOVE | ACTION_LINK;

/// Представление данных файлового набора (`DataFlavor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataFlavor {
    /// Внутренний `FileSet` (локальные перетаскивания внутри приложения).
    FileSet,
    /// `javaFileListFlavor`: список абсолютных путей.
    JavaFileList,
    /// `stringFlavor`: пути или имена файлов через `\n`.
    String,
    /// `text/uri-list` (RFC 2483): URI через `\r\n`.
    TextUriList,
}

/// Переносимый набор файлов (`TransferableFileSet`).
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct TransferableFileSet {
    file_set: FileSet,
    file_set_flavor_supported: bool,
    java_file_list_flavor_supported: bool,
    string_flavor_supported: bool,
    text_uri_flavor_supported: bool,
    string_transfers_filename: bool,
    string_transfers_file_base_name: bool,
}

impl TransferableFileSet {
    /// Создаёт переносимый набор (`new TransferableFileSet(FileSet)`).
    ///
    /// Квирк Java сохранён: при локальном базовом каталоге включается только
    /// `javaFileListFlavor`, иначе — все четыре представления.
    #[must_use]
    pub fn new(file_set: FileSet) -> Self {
        let local_base = file_set
            .base_folder()
            .is_some_and(|folder| folder.url().scheme() == mc_vfs::protocol::FILE);
        Self {
            file_set,
            file_set_flavor_supported: !local_base,
            java_file_list_flavor_supported: true,
            string_flavor_supported: !local_base,
            text_uri_flavor_supported: !local_base,
            string_transfers_filename: false,
            string_transfers_file_base_name: false,
        }
    }

    /// Включает/выключает внутреннее представление `FileSet`.
    pub const fn set_file_set_flavor_supported(&mut self, supported: bool) {
        self.file_set_flavor_supported = supported;
    }

    /// Включает/выключает список файлов (`javaFileListFlavor`).
    pub const fn set_java_file_list_flavor_supported(&mut self, supported: bool) {
        self.java_file_list_flavor_supported = supported;
    }

    /// Включает/выключает строковое представление.
    pub const fn set_string_flavor_supported(&mut self, supported: bool) {
        self.string_flavor_supported = supported;
    }

    /// Включает/выключает `text/uri-list`.
    pub const fn set_text_uri_flavor_supported(&mut self, supported: bool) {
        self.text_uri_flavor_supported = supported;
    }

    /// Строковое представление отдаёт имена файлов вместо путей
    /// (`setStringDataFlavourTransfersFilename`).
    pub const fn set_string_transfers_filename(&mut self, filename: bool) {
        self.string_transfers_filename = filename;
    }

    /// Имя без расширения вместо полного имени
    /// (`setStringDataFlavourTransfersFileBaseName`).
    pub const fn set_string_transfers_file_base_name(&mut self, base_name: bool) {
        self.string_transfers_file_base_name = base_name;
    }

    /// Поддерживается ли представление (`isDataFlavorSupported`).
    #[must_use]
    pub const fn supports(&self, flavor: DataFlavor) -> bool {
        match flavor {
            DataFlavor::FileSet => self.file_set_flavor_supported,
            DataFlavor::JavaFileList => self.java_file_list_flavor_supported,
            DataFlavor::String => self.string_flavor_supported,
            DataFlavor::TextUriList => self.text_uri_flavor_supported,
        }
    }

    /// Список поддерживаемых представлений в порядке Java
    /// (`getTransferDataFlavors`).
    #[must_use]
    pub fn flavors(&self) -> Vec<DataFlavor> {
        let mut flavors = Vec::new();
        if self.file_set_flavor_supported {
            flavors.push(DataFlavor::FileSet);
        }
        if self.java_file_list_flavor_supported {
            flavors.push(DataFlavor::JavaFileList);
        }
        if self.string_flavor_supported {
            flavors.push(DataFlavor::String);
        }
        if self.text_uri_flavor_supported {
            flavors.push(DataFlavor::TextUriList);
        }
        flavors
    }

    /// Исходный набор файлов.
    #[must_use]
    pub const fn file_set(&self) -> &FileSet {
        &self.file_set
    }

    /// Список абсолютных путей для `javaFileListFlavor`; `None`, если
    /// представление отключено.
    #[must_use]
    pub fn file_list_paths(&self) -> Option<Vec<PathBuf>> {
        if !self.java_file_list_flavor_supported {
            return None;
        }
        Some(self.file_set.iter().map(|file| PathBuf::from(file.absolute_path())).collect())
    }

    /// Строковое представление (`stringFlavor`) или `None`, если отключено.
    #[must_use]
    pub fn string_data(&self) -> Option<String> {
        if !self.string_flavor_supported {
            return None;
        }
        let lines: Vec<String> = self
            .file_set
            .iter()
            .map(|file| {
                if self.string_transfers_filename {
                    if self.string_transfers_file_base_name {
                        file.name_without_extension().to_owned()
                    } else {
                        file.name().to_owned()
                    }
                } else {
                    file.absolute_path()
                }
            })
            .collect();
        Some(lines.join("\n"))
    }

    /// Представление `text/uri-list` (RFC 2483) или `None`, если отключено.
    #[must_use]
    pub fn text_uri_data(&self) -> Option<String> {
        if !self.text_uri_flavor_supported {
            return None;
        }
        let uris: Vec<String> = self.file_set.iter().map(file_uri).collect();
        Some(uris.join("\r\n"))
    }
}

/// Контекст текущего перетаскивания (`DnDContext`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DndContext {
    initiated_by_mucommander: bool,
    initiator: Option<usize>,
    gesture_modifiers: Modifiers,
}

impl DndContext {
    /// Пустой контекст (перетаскивание не идёт).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            initiated_by_mucommander: false,
            initiator: None,
            gesture_modifiers: Modifiers::NONE,
        }
    }

    /// Контекст внутреннего перетаскивания из панели `initiator`.
    #[must_use]
    pub const fn internal(initiator: usize, modifiers: Modifiers) -> Self {
        Self {
            initiated_by_mucommander: true,
            initiator: Some(initiator),
            gesture_modifiers: modifiers,
        }
    }

    /// Перетаскивание начато muCommander (`isDragInitiatedByMucommander`).
    #[must_use]
    pub const fn is_drag_initiated_by_mucommander(&self) -> bool {
        self.initiated_by_mucommander
    }

    /// Панель-инициатор (`getDragInitiator`), если перетаскивание внутреннее.
    #[must_use]
    pub const fn drag_initiator(&self) -> Option<usize> {
        self.initiator
    }

    /// Модификаторы жеста (`getDragGestureModifiersEx`).
    #[must_use]
    pub const fn drag_gesture_modifiers(&self) -> Modifiers {
        self.gesture_modifiers
    }

    /// Сбросить контекст (`setDragInitiatedByMucommander(false)` и т. д.).
    pub const fn clear(&mut self) {
        *self = Self::new();
    }

    /// Обновить модификаторы жеста.
    pub const fn update_modifiers(&mut self, modifiers: Modifiers) {
        self.gesture_modifiers = modifiers;
    }
}

/// Модификатор, включающий MOVE (`MOVE_ACTION_MODIFIERS_EX`):
/// Meta на macOS, Alt на остальных платформах.
#[must_use]
pub const fn is_move_action_modifier(modifiers: Modifiers, macos: bool) -> bool {
    if macos { modifiers.mac_cmd } else { modifiers.alt }
}

/// Указывает ли перетаскивание в ту же панель или каталог
/// (`isPointToTargetFolder`).
#[must_use]
pub fn is_point_to_target_folder(
    initiator: usize,
    initiator_folder: Option<&FileHandle>,
    target_panel: usize,
    target_folder: &FileHandle,
) -> bool {
    initiator == target_panel
        || initiator_folder.is_some_and(|folder| folder.equals_canonical(target_folder))
}

/// Можно ли принять внутреннее перетаскивание в панель `target_panel`
/// (`canImport`: отказ при том же инициаторе/каталоге).
#[must_use]
pub fn can_import_internal(
    context: &DndContext,
    source: &FileSet,
    target_panel: usize,
    target_folder: &FileHandle,
) -> bool {
    if !context.is_drag_initiated_by_mucommander() {
        return true;
    }
    let Some(initiator) = context.drag_initiator() else {
        return true;
    };
    !is_point_to_target_folder(initiator, source.base_folder(), target_panel, target_folder)
}

/// Разрешает действие дропа (`resolveDropAction`).
///
/// При включённой настройке `set_drop_action_to_copy` внутренний MOVE без
/// MOVE-модификатора превращается в COPY, а внешний MOVE/COPY меняется на
/// противоположное действие, если источник его поддерживает (квирк Java).
#[must_use]
pub const fn resolve_drop_action(
    drop_action: u8,
    source_actions: u8,
    override_to_default: bool,
    context: &DndContext,
    macos: bool,
) -> u8 {
    if !override_to_default {
        return drop_action;
    }
    if context.is_drag_initiated_by_mucommander() {
        let modifiers = context.drag_gesture_modifiers();
        if drop_action == ACTION_MOVE
            && !is_move_action_modifier(modifiers, macos)
            && (source_actions & ACTION_COPY) != 0
        {
            return ACTION_COPY;
        }
    } else {
        if drop_action == ACTION_MOVE && (source_actions & ACTION_COPY) != 0 {
            return ACTION_COPY;
        }
        if drop_action == ACTION_COPY && (source_actions & ACTION_MOVE) != 0 {
            return ACTION_MOVE;
        }
    }
    drop_action
}

/// Итоговое действие дропа для GUI: платформенное действие по умолчанию —
/// MOVE, настройка `set_drop_action_to_copy` и модификатор дают COPY/MOVE.
#[must_use]
pub const fn effective_drop_action(
    context: &DndContext,
    override_to_default: bool,
    modifiers: Modifiers,
    macos: bool,
) -> u8 {
    if !context.is_drag_initiated_by_mucommander() && is_move_action_modifier(modifiers, macos) {
        return ACTION_MOVE;
    }
    resolve_drop_action(ACTION_MOVE, SOURCE_ACTIONS, override_to_default, context, macos)
}

/// Файлы для перетаскивания из строки `clicked_row`
/// (`FileDragSourceListener.dragGestureRecognized`).
///
/// Строка `..` не тащится; если есть отметки и нажатая строка отмечена —
/// тащатся все отмеченные файлы, иначе только нажатый файл.
#[must_use]
pub fn drag_file_set(table: &FileTable, clicked_row: usize) -> Option<FileSet> {
    let row = table.row(clicked_row)?;
    if row.is_parent() {
        return None;
    }
    let base = table.folder().cloned();
    if table.marked_count() > 0 && table.row_marked(clicked_row) {
        let mut set = FileSet::new(base);
        set.add_all(&table.marked_files());
        Some(set)
    } else {
        Some(FileSet::from_file(base, row.file().clone()))
    }
}

/// Полезная нагрузка `egui::DragAndDrop` для внутреннего перетаскивания.
#[derive(Debug, Clone)]
pub struct DragPayload {
    /// Перетаскиваемый набор файлов.
    pub files: FileSet,
    /// Контекст инициатора и модификаторов жеста.
    pub context: DndContext,
}

/// Запустить внутреннее перетаскивание (`startDrag` + `DndContext`).
pub fn start_drag(ctx: &egui::Context, files: FileSet, initiator: usize, modifiers: Modifiers) {
    let context = DndContext::internal(initiator, modifiers);
    egui::DragAndDrop::set_payload(ctx, DragPayload { files, context });
}

/// Преобразовать внешний file list в набор файлов
/// (`TransferableFileSet.getTransferFiles` для `javaFileListFlavor`).
///
/// Неразбираемые пути пропускаются (как `FileFactory.getFile(path) == null`).
#[must_use]
pub fn parse_paths(paths: &[PathBuf], vfs: &Vfs) -> FileSet {
    let mut set = FileSet::new(None);
    for path in paths {
        let Some(text) = path.to_str() else {
            continue;
        };
        if let Ok(url) = vfs.parse(text)
            && let Ok(file) = vfs.file(&url)
        {
            set.push(file);
        }
    }
    set
}

/// Разобрать текст со списком путей (по строке на путь) как набор файлов
/// (`TransferableFileSet.getTransferFiles` для `stringFlavor`).
///
/// Возвращает `None`, если хотя бы одна строка не разбирается как путь
/// (защита от случайно сброшенного текста), и пустой набор для пустого текста.
#[must_use]
pub fn parse_text(text: &str, vfs: &Vfs) -> Option<FileSet> {
    let mut set = FileSet::new(None);
    for line in text.lines() {
        let url = vfs.parse(line).ok()?;
        let file = vfs.file(&url).ok()?;
        set.push(file);
    }
    Some(set)
}

/// URI файла для `text/uri-list`: локальный путь как `file://` с
/// percent-кодированием, остальные — абсолютный путь URL.
fn file_uri(file: &FileHandle) -> String {
    if file.url().scheme() == mc_vfs::protocol::FILE {
        format!("file://{}", percent_encode_path(&file.absolute_path()))
    } else {
        file.absolute_path()
    }
}

/// Percent-кодирование пути для `file://` URI (не кодирует `/` и
/// unreserved-символы RFC 3986).
fn percent_encode_path(path: &str) -> String {
    let mut encoded = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            use std::fmt::Write as _;
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// Есть ли путь во внешнем списке (для тестов/диагностики): строковое
/// представление `&Path`.
#[must_use]
pub fn path_display(path: &Path) -> String {
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mc_testkit::TempDir;
    use mc_vfs::{DummyFile, FileUrl, SchemeRegistry};

    use super::*;
    use crate::file_table::TableSettings;
    use crate::vfs::Vfs;

    fn dummy_handle(location: &str) -> FileHandle {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(location, &registry).expect("url");
        FileHandle::new(Arc::new(DummyFile::new(url)))
    }

    fn local_file(dir: &Path, name: &str) -> FileHandle {
        let vfs = Vfs::new();
        let url = vfs.parse(dir.join(name).to_str().expect("utf8")).expect("url");
        vfs.file(&url).expect("file")
    }

    #[test]
    fn transferable_file_set__local_base__only_java_file_list_supported() {
        let dir = TempDir::new("dnd-local").expect("temp");
        let base = local_file(dir.path(), "");
        let set = FileSet::new(Some(base));
        let transfer = TransferableFileSet::new(set);
        assert!(transfer.supports(DataFlavor::JavaFileList));
        assert!(!transfer.supports(DataFlavor::FileSet));
        assert!(!transfer.supports(DataFlavor::String));
        assert!(!transfer.supports(DataFlavor::TextUriList));
        assert_eq!(transfer.flavors(), vec![DataFlavor::JavaFileList]);
        assert!(transfer.string_data().is_none());
        assert!(transfer.text_uri_data().is_none());
        assert_eq!(transfer.file_list_paths(), Some(vec![]));
        assert!(transfer.file_set().is_empty());
    }

    #[test]
    fn transferable_file_set__remote_or_no_base__all_flavors_supported() {
        let remote = dummy_handle("ftp://host/base");
        let set = FileSet::new(Some(remote));
        let transfer = TransferableFileSet::new(set);
        assert_eq!(
            transfer.flavors(),
            vec![
                DataFlavor::FileSet,
                DataFlavor::JavaFileList,
                DataFlavor::String,
                DataFlavor::TextUriList
            ]
        );
        let no_base = TransferableFileSet::new(FileSet::new(None));
        assert!(no_base.supports(DataFlavor::FileSet));
        assert!(no_base.supports(DataFlavor::String));
    }

    #[test]
    fn transferable_file_set__setters__toggle_flavors_and_disable_data() {
        let mut transfer = TransferableFileSet::new(FileSet::new(None));
        transfer.set_file_set_flavor_supported(false);
        transfer.set_java_file_list_flavor_supported(false);
        transfer.set_string_flavor_supported(false);
        transfer.set_text_uri_flavor_supported(false);
        assert!(!transfer.supports(DataFlavor::FileSet));
        assert!(!transfer.supports(DataFlavor::JavaFileList));
        assert!(!transfer.supports(DataFlavor::String));
        assert!(!transfer.supports(DataFlavor::TextUriList));
        assert_eq!(transfer.flavors(), Vec::new());
        assert!(transfer.file_list_paths().is_none());
        assert!(transfer.string_data().is_none());
        assert!(transfer.text_uri_data().is_none());
    }

    #[test]
    fn transferable_file_set__string_modes__names_base_and_paths() {
        let dir = TempDir::new("dnd-string").expect("temp");
        std::fs::write(dir.path().join("note.txt"), b"x").expect("write");
        let file = local_file(dir.path(), "note.txt");
        let mut set = FileSet::new(None);
        set.push(file.clone());
        let mut transfer = TransferableFileSet::new(set);
        assert_eq!(transfer.string_data().as_deref(), Some(file.absolute_path().as_str()));
        transfer.set_string_transfers_filename(true);
        assert_eq!(transfer.string_data().as_deref(), Some("note.txt"));
        transfer.set_string_transfers_file_base_name(true);
        assert_eq!(transfer.string_data().as_deref(), Some("note"));
        let paths = transfer.file_list_paths().expect("paths");
        assert_eq!(paths, vec![PathBuf::from(file.absolute_path())]);
    }

    #[test]
    fn transferable_file_set__uri_list__local_encoded_and_remote_path() {
        let dir = TempDir::new("dnd-uri").expect("temp");
        std::fs::write(dir.path().join("a b.txt"), b"x").expect("write");
        let local = local_file(dir.path(), "a b.txt");
        let mut set = FileSet::new(None);
        set.push(local);
        set.push(dummy_handle("ftp://host/dir/file.txt"));
        let transfer = TransferableFileSet::new(set);
        let data = transfer.text_uri_data().expect("uri");
        let mut parts = data.split("\r\n");
        let local_uri = parts.next().expect("local");
        assert!(local_uri.starts_with("file://"));
        assert!(local_uri.contains("a%20b.txt"), "{local_uri}");
        assert_eq!(parts.next(), Some("ftp://host/dir/file.txt"));
        assert!(parts.next().is_none());
    }

    #[test]
    fn dnd_context__internal_and_clear__updates_state() {
        let mut context = DndContext::new();
        assert!(!context.is_drag_initiated_by_mucommander());
        assert!(context.drag_initiator().is_none());
        assert_eq!(context.drag_gesture_modifiers(), Modifiers::NONE);
        let modifiers = Modifiers { alt: true, ..Modifiers::NONE };
        context = DndContext::internal(1, modifiers);
        assert!(context.is_drag_initiated_by_mucommander());
        assert_eq!(context.drag_initiator(), Some(1));
        assert_eq!(context.drag_gesture_modifiers(), modifiers);
        context.update_modifiers(Modifiers::NONE);
        assert_eq!(context.drag_gesture_modifiers(), Modifiers::NONE);
        context.clear();
        assert_eq!(context, DndContext::new());
    }

    #[test]
    fn is_move_action_modifier__platform__alt_or_meta() {
        let alt = Modifiers { alt: true, ..Modifiers::NONE };
        let meta = Modifiers { mac_cmd: true, ..Modifiers::NONE };
        assert!(is_move_action_modifier(alt, false));
        assert!(!is_move_action_modifier(meta, false));
        assert!(is_move_action_modifier(meta, true));
        assert!(!is_move_action_modifier(alt, true));
    }

    #[test]
    fn is_point_to_target_folder__same_panel_or_canonical_folder__true() {
        let dir = TempDir::new("dnd-target").expect("temp");
        let folder = local_file(dir.path(), "");
        assert!(is_point_to_target_folder(0, None, 0, &folder));
        assert!(is_point_to_target_folder(0, Some(&folder), 1, &folder));
        let other_dir = TempDir::new("dnd-other").expect("temp");
        let other = local_file(other_dir.path(), "");
        assert!(!is_point_to_target_folder(0, Some(&folder), 1, &other));
        assert!(!is_point_to_target_folder(0, None, 1, &other));
    }

    #[test]
    fn can_import_internal__same_panel_or_folder__refused_otherwise_allowed() {
        let dir = TempDir::new("dnd-import").expect("temp");
        let folder = local_file(dir.path(), "");
        let other_dir = TempDir::new("dnd-import-other").expect("temp");
        let other = local_file(other_dir.path(), "");
        let set = FileSet::new(Some(folder.clone()));
        let internal = DndContext::internal(0, Modifiers::NONE);
        assert!(!can_import_internal(&internal, &set, 0, &other));
        assert!(!can_import_internal(&internal, &set, 1, &folder));
        assert!(can_import_internal(&internal, &set, 1, &other));
        let external = DndContext::new();
        assert!(can_import_internal(&external, &set, 0, &folder));
        let broken = DndContext {
            initiated_by_mucommander: true,
            initiator: None,
            gesture_modifiers: Modifiers::NONE,
        };
        assert!(can_import_internal(&broken, &set, 0, &folder));
    }

    #[test]
    fn resolve_drop_action__preference_off__unchanged() {
        let context = DndContext::internal(0, Modifiers::NONE);
        assert_eq!(
            resolve_drop_action(ACTION_MOVE, SOURCE_ACTIONS, false, &context, false),
            ACTION_MOVE
        );
        assert_eq!(
            resolve_drop_action(ACTION_COPY, SOURCE_ACTIONS, false, &context, false),
            ACTION_COPY
        );
    }

    #[test]
    fn resolve_drop_action__internal_move__copy_unless_modifier() {
        let no_modifier = DndContext::internal(0, Modifiers::NONE);
        assert_eq!(
            resolve_drop_action(ACTION_MOVE, SOURCE_ACTIONS, true, &no_modifier, false),
            ACTION_COPY
        );
        let alt = Modifiers { alt: true, ..Modifiers::NONE };
        let with_alt = DndContext::internal(0, alt);
        assert_eq!(
            resolve_drop_action(ACTION_MOVE, SOURCE_ACTIONS, true, &with_alt, false),
            ACTION_MOVE
        );
        let meta = Modifiers { mac_cmd: true, ..Modifiers::NONE };
        let with_meta = DndContext::internal(0, meta);
        assert_eq!(
            resolve_drop_action(ACTION_MOVE, SOURCE_ACTIONS, true, &with_meta, true),
            ACTION_MOVE
        );
        assert_eq!(
            resolve_drop_action(ACTION_MOVE, SOURCE_ACTIONS, true, &with_meta, false),
            ACTION_COPY
        );
        // Источник не поддерживает COPY — MOVE остаётся.
        assert_eq!(
            resolve_drop_action(ACTION_MOVE, ACTION_MOVE, true, &no_modifier, false),
            ACTION_MOVE
        );
    }

    #[test]
    fn resolve_drop_action__external__flips_copy_and_move() {
        let context = DndContext::new();
        assert_eq!(
            resolve_drop_action(ACTION_MOVE, SOURCE_ACTIONS, true, &context, false),
            ACTION_COPY
        );
        assert_eq!(
            resolve_drop_action(ACTION_COPY, SOURCE_ACTIONS, true, &context, false),
            ACTION_MOVE
        );
        assert_eq!(
            resolve_drop_action(ACTION_MOVE, ACTION_MOVE, true, &context, false),
            ACTION_MOVE
        );
        assert_eq!(
            resolve_drop_action(ACTION_LINK, SOURCE_ACTIONS, true, &context, false),
            ACTION_LINK
        );
    }

    #[test]
    fn effective_drop_action__internal_and_external_modifiers__copy_or_move() {
        let internal = DndContext::internal(0, Modifiers::NONE);
        assert_eq!(effective_drop_action(&internal, true, Modifiers::NONE, false), ACTION_COPY);
        let alt = Modifiers { alt: true, ..Modifiers::NONE };
        let internal_alt = DndContext::internal(0, alt);
        assert_eq!(effective_drop_action(&internal_alt, true, alt, false), ACTION_MOVE);
        let external = DndContext::new();
        assert_eq!(effective_drop_action(&external, true, Modifiers::NONE, false), ACTION_COPY);
        assert_eq!(effective_drop_action(&external, true, alt, false), ACTION_MOVE);
        assert_eq!(effective_drop_action(&external, false, Modifiers::NONE, false), ACTION_MOVE);
    }

    #[test]
    fn drag_file_set__parent_row__none() {
        let dir = TempDir::new("dnd-drag").expect("temp");
        std::fs::write(dir.path().join("a.txt"), b"a").expect("write");
        let vfs = Vfs::new();
        let url = vfs.parse(dir.path().to_str().expect("utf8")).expect("url");
        let translator =
            mc_translator::Translator::bundled(&mc_translator::Locale::english()).expect("tr");
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &translator);
        assert!(drag_file_set(&table, 0).is_none());
        assert!(drag_file_set(&table, usize::MAX).is_none());
    }

    #[test]
    fn drag_file_set__unmarked_and_marked__single_or_all_marked() {
        let dir = TempDir::new("dnd-drag-mark").expect("temp");
        std::fs::write(dir.path().join("a.txt"), b"a").expect("write");
        std::fs::write(dir.path().join("b.txt"), b"b").expect("write");
        let vfs = Vfs::new();
        let url = vfs.parse(dir.path().to_str().expect("utf8")).expect("url");
        let translator =
            mc_translator::Translator::bundled(&mc_translator::Locale::english()).expect("tr");
        let mut table = FileTable::new(TableSettings::default());
        table.load(&vfs, &url, &translator);
        let a_row = (0..table.row_count())
            .find(|row| table.row(*row).is_some_and(|r| r.name() == "a.txt"))
            .expect("a row");
        let b_row = (0..table.row_count())
            .find(|row| table.row(*row).is_some_and(|r| r.name() == "b.txt"))
            .expect("b row");
        let single = drag_file_set(&table, a_row).expect("single");
        assert_eq!(single.len(), 1);
        assert_eq!(single[0].name(), "a.txt");
        assert!(single.base_folder().is_some());
        table.set_row_marked(a_row, true);
        table.set_row_marked(b_row, true);
        let marked = drag_file_set(&table, a_row).expect("marked");
        assert_eq!(marked.len(), 2);
        let unmarked_clicked = drag_file_set(&table, b_row);
        assert!(unmarked_clicked.is_some());
        assert_eq!(marked.len(), 2);
        table.set_row_marked(b_row, false);
        let single_again = drag_file_set(&table, b_row).expect("single again");
        assert_eq!(single_again.len(), 1);
        assert_eq!(single_again[0].name(), "b.txt");
    }

    #[test]
    fn start_drag__sets_payload_with_context() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |_| {}).drop_without_applying_deltas();
        let alt = Modifiers { alt: true, ..Modifiers::NONE };
        start_drag(&ctx, FileSet::new(None), 1, alt);
        let payload =
            egui::DragAndDrop::payload::<DragPayload>(&ctx).expect("payload after start_drag");
        assert_eq!(payload.context.drag_initiator(), Some(1));
        assert_eq!(payload.context.drag_gesture_modifiers(), alt);
        egui::DragAndDrop::clear_payload(&ctx);
    }

    #[test]
    fn parse_paths__valid_and_invalid__skips_invalid() {
        let dir = TempDir::new("dnd-paths").expect("temp");
        std::fs::write(dir.path().join("a.txt"), b"a").expect("write");
        let vfs = Vfs::new();
        let set = parse_paths(
            &[
                dir.path().join("a.txt"),
                PathBuf::from("relative-invalid"),
                dir.path().join("missing.txt"),
            ],
            &vfs,
        );
        assert_eq!(set.len(), 2);
        assert!(set.base_folder().is_none());
        assert_eq!(set[0].name(), "a.txt");
    }

    #[test]
    fn parse_text__paths__parses_or_rejects_whole_text() {
        let dir = TempDir::new("dnd-text").expect("temp");
        std::fs::write(dir.path().join("a.txt"), b"a").expect("write");
        let vfs = Vfs::new();
        let path = dir.path().join("a.txt");
        let text = path.to_str().expect("utf8").to_owned();
        let set = parse_text(&text, &vfs).expect("set");
        assert_eq!(set.len(), 1);
        assert_eq!(set[0].name(), "a.txt");
        assert!(parse_text("", &vfs).expect("empty").is_empty());
        assert!(parse_text("not a valid path", &vfs).is_none());
        assert!(parse_text(&format!("{text}\nrelative"), &vfs).is_none());
    }

    #[test]
    fn file_uri_and_percent_encode__paths__encodes_specials() {
        let dir = TempDir::new("dnd-uri-enc").expect("temp");
        let vfs = Vfs::new();
        let path = dir.path().join("a b#c.txt");
        let url = vfs.parse(path.to_str().expect("utf8")).expect("url");
        let file = vfs.file(&url).expect("file");
        let uri = file_uri(&file);
        assert!(uri.starts_with("file://"));
        assert!(uri.contains("a%20b%23c.txt"), "{uri}");
        let remote = dummy_handle("ftp://host/dir/file.txt");
        assert_eq!(file_uri(&remote), remote.absolute_path());
        assert_eq!(percent_encode_path("/a/b c"), "/a/b%20c");
    }

    #[test]
    fn path_display__path__returns_text() {
        assert_eq!(path_display(Path::new("/tmp/a")), "/tmp/a");
    }
}
