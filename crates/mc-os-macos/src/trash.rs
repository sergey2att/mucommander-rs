//! Корзина Finder macOS (`OSXTrash`/`OSXTrashProvider` Java-оригинала).
//!
//! Перемещение файла сначала пробует нативный `NSFileManager`
//! (`MacFileUtils.moveToTrash` в Java, [`mc_sys_macos::trash_file`]); при
//! неудаче (например, SMB-том, где нативный вызов не работает, как в
//! Java-оригинале) используется `AppleScript`
//! `tell application "Finder" to move {posix file ...} to the trash`. Счётчик,
//! открытие и очистка корзины — `AppleScript`-скрипты Java-оригинала.
//!
//! Отличия от Java-оригинала (подробности — в `docs/BACKLOG.md` #80):
//!
//! - нет асинхронной очереди `QueuedTrash` с задержкой 1000 мс и групповым
//!   перемещением: [`OSXTrash::move_to_trash`] синхронен, `moveToTrash` в
//!   Java возвращал `true` уже после постановки в очередь; колбэк
//!   `showErrorDialog` не портирован (ошибка только логируется);
//! - разделение SMB/не-SMB через `FileStore` не нужно: нативный вызов
//!   пробуется для всех файлов, `AppleScript` — фолбэк для всех;
//! - ветка `AppleScript` 1.10 без Unicode (`MacRoman`, macOS 10.4)
//!   не портирована: кодировка всегда UTF-8;
//! - пути в `AppleScript` экранируются (`\` и `"`), в Java подставлялись как
//!   есть.

use std::path::PathBuf;
use std::sync::Arc;

use mc_os_api::{Trash, TrashProvider};
use mc_vfs::FileHandle;
use mc_vfs_local::LocalFile;

use crate::applescript::{escape_string, execute};
use crate::probe::{OsProbe, SystemProbe};

/// `AppleScript`, открывающий корзину в Finder (`REVEAL_TRASH_APPLESCRIPT`).
pub const REVEAL_TRASH_APPLESCRIPT: &str =
    "tell application \"Finder\" to open trash\nactivate application \"Finder\"\n";

/// `AppleScript`, возвращающий число элементов корзины
/// (`COUNT_TRASH_ITEMS_APPLESCRIPT`).
pub const COUNT_TRASH_ITEMS_APPLESCRIPT: &str =
    "tell application \"Finder\" to return count of items in trash";

/// `AppleScript`, очищающий корзину (`EMPTY_TRASH_APPLESCRIPT`).
pub const EMPTY_TRASH_APPLESCRIPT: &str = "tell application \"Finder\" to empty trash";

/// Строит `AppleScript` перемещения файлов в корзину (`moveToTrashViaAppleScript`,
/// UTF-8-ветка `os-macos`).
///
/// Пути экранируются для строкового литерала `AppleScript`.
#[must_use]
pub fn move_to_trash_applescript(paths: &[String]) -> String {
    let items = paths
        .iter()
        .map(|path| format!("posix file \"{}\"", escape_string(path)))
        .collect::<Vec<_>>()
        .join(", ");
    format!("tell application \"Finder\" to move {{{items}}} to the trash")
}

/// Корзина macOS.
#[derive(Clone)]
pub struct OSXTrash {
    probe: Arc<dyn SystemProbe>,
}

impl OSXTrash {
    /// Создаёт корзину поверх заданного опроса окружения.
    #[must_use]
    pub fn new(probe: Arc<dyn SystemProbe>) -> Self {
        Self { probe }
    }

    /// Можно ли переместить файл в корзину (`canMoveToTrash`): только
    /// локальные файлы (верхний предок — [`LocalFile`], не запись архива).
    #[must_use]
    pub fn can_move_to_trash(&self, file: &FileHandle) -> bool {
        local_path(file).is_some()
    }

    /// Перемещает файл в корзину (`moveToTrash`): сначала нативно через
    /// `NSFileManager`, при неудаче — `AppleScript` через Finder.
    #[must_use]
    pub fn move_to_trash(&self, file: &FileHandle) -> bool {
        let Some(path) = local_path(file) else {
            return false;
        };
        if self.probe.trash_file(&path) {
            return true;
        }
        tracing::error!(
            path = %path.display(),
            "failed to move file to trash using NSFileManager, fall back to AppleScript"
        );
        self.move_to_trash_via_applescript(std::slice::from_ref(file))
    }

    /// Перемещает список файлов одним `AppleScript`-вызовом
    /// (`moveToTrashViaAppleScript`); в Java вызывался из очереди для группы
    /// файлов.
    #[must_use]
    pub fn move_to_trash_via_applescript(&self, files: &[FileHandle]) -> bool {
        if files.is_empty() {
            return true;
        }
        let paths: Vec<String> = files.iter().map(|file| file.absolute_path()).collect();
        execute(self.probe.as_ref(), &move_to_trash_applescript(&paths), None)
    }

    /// Можно ли очистить корзину (`canEmpty`): всегда `true`.
    #[must_use]
    pub const fn can_empty(&self) -> bool {
        true
    }

    /// Очищает корзину (`empty`) через Finder.
    #[must_use]
    pub fn empty(&self) -> bool {
        execute(self.probe.as_ref(), EMPTY_TRASH_APPLESCRIPT, None)
    }

    /// Является ли файл корзиной или её содержимым (`isTrashFile`): только
    /// локальный путь, содержащий `/.Trash/` (для каталога добавляется
    /// завершающий разделитель, как `getAbsolutePath(true)` в Java).
    #[must_use]
    pub fn is_trash_file(&self, file: &FileHandle) -> bool {
        local_path(file).is_some() && file.absolute_path_with(true).contains("/.Trash/")
    }

    /// Число элементов корзины (`getItemCount`) или `-1` при ошибке
    /// получения/разбора ответа Finder.
    #[must_use]
    pub fn item_count(&self) -> i32 {
        let mut output = String::new();
        if !execute(self.probe.as_ref(), COUNT_TRASH_ITEMS_APPLESCRIPT, Some(&mut output)) {
            return -1;
        }
        parse_item_count(&output)
    }

    /// Открывает корзину в Finder (`open`).
    pub fn open(&self) {
        let _ = execute(self.probe.as_ref(), REVEAL_TRASH_APPLESCRIPT, None);
    }

    /// Можно ли открыть корзину (`canOpen`): всегда `true`.
    #[must_use]
    pub const fn can_open(&self) -> bool {
        true
    }

    /// Ждёт завершения отложенных операций (`waitForPendingOperations`):
    /// операции синхронные, ждать нечего.
    pub const fn wait_for_pending_operations(&self) {}
}

impl Default for OSXTrash {
    fn default() -> Self {
        Self::new(Arc::new(OsProbe))
    }
}

fn parse_item_count(output: &str) -> i32 {
    match output.trim().parse::<i32>() {
        Ok(count) => count,
        Err(error) => {
            tracing::debug!(%error, "could not parse trash item count");
            -1
        }
    }
}

fn local_path(file: &FileHandle) -> Option<PathBuf> {
    let top = file.top_ancestor();
    let local = top.as_any().downcast_ref::<LocalFile>()?;
    Some(local.path().to_path_buf())
}

/// Провайдер корзины macOS (`OSXTrashProvider`).
#[derive(Clone)]
pub struct OSXTrashProvider {
    probe: Arc<dyn SystemProbe>,
}

impl OSXTrashProvider {
    /// Создаёт провайдер с заданным опросом окружения.
    #[must_use]
    pub fn new(probe: Arc<dyn SystemProbe>) -> Self {
        Self { probe }
    }
}

impl Default for OSXTrashProvider {
    fn default() -> Self {
        Self::new(Arc::new(OsProbe))
    }
}

impl TrashProvider for OSXTrashProvider {
    fn get_trash(&self) -> Arc<dyn Trash> {
        Arc::new(OSXTrash::new(Arc::clone(&self.probe)))
    }
}

impl Trash for OSXTrash {
    fn can_move_to_trash(&self, file: &FileHandle) -> bool {
        Self::can_move_to_trash(self, file)
    }

    fn move_to_trash(&self, file: &FileHandle) -> bool {
        Self::move_to_trash(self, file)
    }

    fn can_empty(&self) -> bool {
        Self::can_empty(self)
    }

    fn empty(&self) -> bool {
        Self::empty(self)
    }

    fn is_trash_file(&self, file: &FileHandle) -> bool {
        Self::is_trash_file(self, file)
    }

    fn item_count(&self) -> i32 {
        Self::item_count(self)
    }

    fn open(&self) {
        Self::open(self);
    }

    fn can_open(&self) -> bool {
        Self::can_open(self)
    }

    fn wait_for_pending_operations(&self) {
        Self::wait_for_pending_operations(self);
    }
}

impl mc_job::Trash for OSXTrash {
    fn move_to_trash(&self, file: &FileHandle) {
        if !Self::move_to_trash(self, file) {
            tracing::debug!(file = file.absolute_path(), "trash operation returned failure");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mc_vfs::{DummyFile, FileUrl, SchemeRegistry};

    use super::*;
    use crate::probe::ScriptResult;
    use crate::test_support::MockProbe;

    fn local(path: &Path) -> FileHandle {
        FileHandle::new(Arc::new(
            LocalFile::from_path(path.to_str().expect("utf-8")).expect("local"),
        ))
    }

    fn dummy(location: &str) -> FileHandle {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(location, &registry).expect("url");
        FileHandle::new(Arc::new(DummyFile::new(url)))
    }

    #[test]
    fn local_path__local_and_non_local__returns_only_local_path() {
        let path = Path::new("/tmp/some-file.txt");
        assert_eq!(local_path(&local(path)).as_deref(), Some(path));
        assert_eq!(local_path(&dummy("unknown://host/file")), None);
    }

    #[test]
    fn move_to_trash_applescript__paths__formats_like_java_and_escapes() {
        assert_eq!(
            move_to_trash_applescript(&["/tmp/a file.txt".to_owned(), "/tmp/b".to_owned()]),
            "tell application \"Finder\" to move {posix file \"/tmp/a file.txt\", posix file \"/tmp/b\"} to the trash"
        );
        assert_eq!(
            move_to_trash_applescript(&["/tmp/a\"b".to_owned()]),
            "tell application \"Finder\" to move {posix file \"/tmp/a\\\"b\"} to the trash"
        );
        assert_eq!(
            move_to_trash_applescript(&[]),
            "tell application \"Finder\" to move {} to the trash"
        );
    }

    #[test]
    fn can_move_to_trash__local_only__matches_java() {
        let probe = Arc::new(MockProbe::default());
        let trash = OSXTrash::new(probe);
        assert!(trash.can_move_to_trash(&local(Path::new("/tmp/file"))));
        assert!(!trash.can_move_to_trash(&dummy("unknown://host/file")));
        assert!(trash.can_empty());
        assert!(trash.can_open());
        trash.wait_for_pending_operations();
    }

    #[test]
    fn is_trash_file__local_trash_paths__matches_substring_rule() {
        let trash = OSXTrash::new(Arc::new(MockProbe::default()));
        assert!(trash.is_trash_file(&local(Path::new("/Users/fixture/.Trash"))));
        assert!(trash.is_trash_file(&local(Path::new("/Users/fixture/.Trash/file.txt"))));
        assert!(trash.is_trash_file(&local(Path::new("/tmp/.Trash/"))));
        assert!(!trash.is_trash_file(&local(Path::new("/Users/fixture/Documents/file.txt"))));
        assert!(!trash.is_trash_file(&local(Path::new("/Users/fixture/.TrashFile"))));
        assert!(!trash.is_trash_file(&dummy("unknown://host/.Trash/file")));
    }

    #[test]
    fn item_count__output_and_errors__parses_or_returns_minus_one() {
        let count_script = COUNT_TRASH_ITEMS_APPLESCRIPT;
        let ok_probe =
            MockProbe::default().apple_script(count_script, Some(ScriptResult::ok(" 3 ")));
        assert_eq!(OSXTrash::new(Arc::new(ok_probe)).item_count(), 3);

        let nan_probe =
            MockProbe::default().apple_script(count_script, Some(ScriptResult::ok("three")));
        assert_eq!(OSXTrash::new(Arc::new(nan_probe)).item_count(), -1);

        let empty_probe =
            MockProbe::default().apple_script(count_script, Some(ScriptResult::ok("")));
        assert_eq!(OSXTrash::new(Arc::new(empty_probe)).item_count(), -1);

        let failed_probe =
            MockProbe::default().apple_script(count_script, Some(ScriptResult::failure("error")));
        assert_eq!(OSXTrash::new(Arc::new(failed_probe)).item_count(), -1);

        let missing_probe = MockProbe::default().apple_script(count_script, None);
        assert_eq!(OSXTrash::new(Arc::new(missing_probe)).item_count(), -1);
    }

    #[test]
    fn empty_and_open__scripts__execute_and_report_result() {
        let ok = Arc::new(
            MockProbe::default()
                .apple_script(EMPTY_TRASH_APPLESCRIPT, Some(ScriptResult::ok("")))
                .apple_script(REVEAL_TRASH_APPLESCRIPT, Some(ScriptResult::ok(""))),
        );
        let trash = OSXTrash::new(ok.clone());
        assert!(trash.empty());
        trash.open();
        assert_eq!(
            ok.apple_calls(),
            vec![
                (EMPTY_TRASH_APPLESCRIPT.to_owned(), false),
                (REVEAL_TRASH_APPLESCRIPT.to_owned(), false),
            ]
        );

        let failed = Arc::new(
            MockProbe::default()
                .apple_script(EMPTY_TRASH_APPLESCRIPT, Some(ScriptResult::failure("nope")))
                .apple_script(REVEAL_TRASH_APPLESCRIPT, Some(ScriptResult::failure("nope"))),
        );
        let trash = OSXTrash::new(failed);
        assert!(!trash.empty());
        trash.open();
    }

    #[test]
    fn move_to_trash__native_then_applescript_fallback__matches_java() {
        let dir = mc_testkit::TempDir::new("os-macos-trash-move").expect("temp dir");
        let file_path = dir.path().join("a file.txt");
        let file = local(&file_path);
        let expected_script = move_to_trash_applescript(&[file.absolute_path()]);

        // Нативный путь.
        let native = Arc::new(MockProbe::default().trash_result(true));
        let trash = OSXTrash::new(native.clone());
        assert!(trash.move_to_trash(&file));
        assert_eq!(native.trash_calls(), vec![file_path.clone()]);
        assert!(native.apple_calls().is_empty(), "native path must not run AppleScript");

        // Нативный путь не сработал — AppleScript через Finder.
        let fallback = Arc::new(
            MockProbe::default()
                .trash_result(false)
                .apple_script(&expected_script, Some(ScriptResult::ok(""))),
        );
        let trash = OSXTrash::new(fallback.clone());
        assert!(trash.move_to_trash(&file));
        assert_eq!(fallback.trash_calls(), vec![file_path]);
        assert_eq!(fallback.apple_calls(), vec![(expected_script.clone(), false)]);

        // Оба пути не сработали.
        let failing = Arc::new(
            MockProbe::default()
                .trash_result(false)
                .apple_script(&expected_script, Some(ScriptResult::failure("finder error"))),
        );
        let trash = OSXTrash::new(failing);
        assert!(!trash.move_to_trash(&file));

        // Нелокальный файл отклоняется до любых вызовов.
        let non_local = Arc::new(MockProbe::default().trash_result(true));
        let trash = OSXTrash::new(non_local.clone());
        assert!(!trash.move_to_trash(&dummy("unknown://host/file")));
        assert!(non_local.trash_calls().is_empty(), "non-local must not touch native trash");
        assert!(non_local.apple_calls().is_empty(), "non-local must not run AppleScript");
    }

    #[test]
    fn move_to_trash_via_applescript__group_paths__uses_single_script() {
        let file_a = local(Path::new("/tmp/work/a file.txt"));
        let file_b = local(Path::new("/tmp/work/b.txt"));
        let script = move_to_trash_applescript(&[
            "/tmp/work/a file.txt".to_owned(),
            "/tmp/work/b.txt".to_owned(),
        ]);
        let probe =
            Arc::new(MockProbe::default().apple_script(&script, Some(ScriptResult::ok(""))));
        let trash = OSXTrash::new(probe.clone());
        assert!(trash.move_to_trash_via_applescript(&[file_a, file_b]));
        assert_eq!(probe.apple_calls(), vec![(script, false)]);
        assert!(trash.move_to_trash_via_applescript(&[]));
        assert_eq!(probe.apple_calls().len(), 1);
    }

    #[test]
    fn trash_provider__returns_working_trash_and_traits_delegate() {
        let provider = OSXTrashProvider::new(Arc::new(
            MockProbe::default()
                .trash_result(true)
                .apple_script(COUNT_TRASH_ITEMS_APPLESCRIPT, Some(ScriptResult::ok("2")))
                .apple_script(EMPTY_TRASH_APPLESCRIPT, Some(ScriptResult::ok("")))
                .apple_script(REVEAL_TRASH_APPLESCRIPT, Some(ScriptResult::ok(""))),
        ));
        assert_eq!(provider.get_trash().item_count(), 2);
        let trash: Arc<dyn Trash> = provider.get_trash();
        let dir = mc_testkit::TempDir::new("os-macos-trash-trait").expect("temp dir");
        let file = local(&dir.path().join("f"));
        assert!(trash.can_move_to_trash(&file));
        assert!(trash.move_to_trash(&file));
        assert!(trash.can_empty());
        assert!(trash.empty());
        assert!(!trash.is_trash_file(&file));
        trash.open();
        assert!(trash.can_open());
        trash.wait_for_pending_operations();

        let job_trash: &dyn mc_job::Trash = &OSXTrash::default();
        job_trash.move_to_trash(&file);
        job_trash.wait_for_pending_operations();
        let _ = OSXTrashProvider::default().get_trash();
        // Ветка неуспеха в mc_job::Trash: файл не перемещается.
        let failing = OSXTrash::new(Arc::new(MockProbe::default()));
        let failing_job: &dyn mc_job::Trash = &failing;
        failing_job.move_to_trash(&dummy("unknown://host/file"));
    }
}
