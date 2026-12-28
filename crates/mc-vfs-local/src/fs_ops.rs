//! Общие файловые операции `LocalFile`/`UNCFile`: дата, размер, удаление,
//! канонизация пути.

use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mc_vfs::FileError;
use mc_vfs::file::FileHandle;

/// Кэш лениво вычисляемого родителя: отличает «ещё не вычисляли» от
/// «родителя нет» (`parentValueSet`/`parent` в Java-оригинале).
#[derive(Debug)]
pub enum ParentCache {
    /// Родитель ещё не запрашивался.
    Unset,
    /// Родитель вычислен или задан (`None` — корень/ошибка).
    Known(Option<FileHandle>),
}

impl ParentCache {
    /// Начальное состояние `Unset`.
    #[must_use]
    pub const fn new() -> Self {
        Self::Unset
    }

    /// Возвращает закэшированного родителя или вычисляет его `resolver` и
    /// запоминает результат.
    pub fn resolve(&mut self, resolver: impl FnOnce() -> Option<FileHandle>) -> Option<FileHandle> {
        if let Self::Known(parent) = self {
            return parent.clone();
        }
        let parent = resolver();
        *self = Self::Known(parent.clone());
        parent
    }

    /// Запоминает родителя (`setParent`).
    pub fn set(&mut self, parent: Option<FileHandle>) {
        *self = Self::Known(parent);
    }
}

impl Default for ParentCache {
    fn default() -> Self {
        Self::new()
    }
}

/// Переводит [`SystemTime`] в миллисекунды эпохи Unix (может быть отрицательным
/// для дат до 1970 года).
pub fn system_time_to_millis(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()).unwrap_or(i64::MAX),
        Err(error) => -i64::try_from(error.duration().as_millis()).unwrap_or(i64::MAX),
    }
}

/// Дата модификации файла в миллисекундах (`File.lastModified`); `0` для
/// несуществующего файла или ошибки (симлинки разыменовываются).
pub fn file_date(path: &Path) -> i64 {
    fs::metadata(path)
        .ok()
        .and_then(|metadata| metadata.modified().ok())
        .map_or(0, system_time_to_millis)
}

/// Размер файла в байтах (`File.length`); `0` для несуществующего файла.
pub fn file_size(path: &Path) -> i64 {
    fs::metadata(path).map_or(0, |metadata| i64::try_from(metadata.len()).unwrap_or(i64::MAX))
}

/// Меняет дату модификации (`File.setLastModified`): отрицательное значение
/// заменяется на `0` (эпоха Unix), как в Java-оригинале.
///
/// # Errors
///
/// [`FileError::Io`] при ошибке открытия файла или установки времени.
pub fn set_file_date(path: &Path, last_modified_ms: i64) -> Result<(), FileError> {
    let millis =
        if last_modified_ms < 0 { 0 } else { u64::try_from(last_modified_ms).unwrap_or(0) };
    let time = UNIX_EPOCH + Duration::from_millis(millis);
    let file = File::open(path)?;
    file.set_times(FileTimes::new().set_modified(time))?;
    Ok(())
}

/// Удаляет файл или пустой каталог (`File.delete`: каталог — `rmdir`, всё
/// остальное, включая симлинки, — `unlink`).
///
/// # Errors
///
/// [`FileError::Io`] если путь не существует, каталог не пуст или удалить не
/// удалось.
pub fn delete_path(path: &Path) -> Result<(), FileError> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() {
        fs::remove_dir(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Канонизирует путь (`File.getCanonicalPath`): разыменовывает симлинки.
///
/// Как в Java, путь может не существовать: канонизируется самый длинный
/// существующий префикс, остаток дописывается как есть. Без этого проверка
/// «приёмник внутри источника» не видит симлинк на пути к новому файлу.
///
/// На Windows отбрасывает префикс `\\?\`, добавляемый `canonicalize`.
///
/// # Errors
///
/// [`std::io::Error`] если не существует ни путь, ни один из его предков
/// (возможно только для относительного пути).
pub fn canonicalize_local(path: &Path) -> std::io::Result<PathBuf> {
    let canonical = fs::canonicalize(path).or_else(|error| {
        path.ancestors()
            .skip(1)
            .find_map(|ancestor| {
                let prefix = fs::canonicalize(ancestor).ok()?;
                Some(prefix.join(path.strip_prefix(ancestor).ok()?))
            })
            .ok_or(error)
    })?;
    #[cfg(windows)]
    {
        if let Some(without_prefix) = canonical.to_string_lossy().strip_prefix(r"\\?\") {
            return Ok(PathBuf::from(without_prefix));
        }
    }
    Ok(canonical)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;

    fn resolve_none() -> Option<FileHandle> {
        None
    }

    #[test]
    fn parent_cache__unset_resolves_once_and_set_overrides() {
        let dir = TempDir::new("fsops-parent-cache").expect("temp dir");
        let handle = mc_vfs::FileHandle::new(std::sync::Arc::new(mc_vfs::DummyFile::new(
            mc_vfs::FileUrl::parse(
                &format!("file://{}", dir.path().display()),
                &mc_vfs::SchemeRegistry::with_builtin_handlers(""),
            )
            .expect("url"),
        )));
        let mut cache = ParentCache::new();
        assert!(matches!(cache, ParentCache::Unset));
        assert!(cache.resolve(resolve_none).is_none());
        assert!(matches!(cache, ParentCache::Known(None)));
        // Повторный вызов не перезаписывает закэшированное значение.
        assert!(cache.resolve(resolve_none).is_none());
        cache.set(Some(handle.clone()));
        assert_eq!(cache.resolve(resolve_none), Some(handle));
        assert!(matches!(ParentCache::default(), ParentCache::Unset));
    }

    #[test]
    fn system_time_to_millis__after_and_before_epoch__keeps_sign() {
        assert_eq!(system_time_to_millis(UNIX_EPOCH + Duration::from_millis(1234)), 1234);
        assert_eq!(system_time_to_millis(UNIX_EPOCH - Duration::from_millis(1500)), -1500);
        assert_eq!(system_time_to_millis(UNIX_EPOCH), 0);
    }

    #[test]
    fn file_date__existing_and_missing__returns_millis_or_zero() {
        let dir = TempDir::new("fsops-date").expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"x").expect("write");
        set_file_date(&path, 1_700_000_000_500).expect("set date");
        assert_eq!(file_date(&path), 1_700_000_000_500);
        assert_eq!(file_date(&dir.path().join("missing")), 0);
    }

    #[test]
    fn set_file_date__negative_and_missing__clamps_to_epoch_and_errors() {
        let dir = TempDir::new("fsops-set-date").expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"x").expect("write");
        set_file_date(&path, -42).expect("negative date");
        assert_eq!(file_date(&path), 0);
        assert!(matches!(
            set_file_date(&dir.path().join("missing"), 10).err(),
            Some(FileError::Io(_))
        ));
    }

    #[test]
    fn file_size__file_and_missing__returns_len_or_zero() {
        let dir = TempDir::new("fsops-size").expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"12345").expect("write");
        assert_eq!(file_size(&path), 5);
        assert_eq!(file_size(&dir.path().join("missing")), 0);
    }

    #[test]
    fn delete_path__file_empty_dir_and_non_empty_dir__deletes_or_errors() {
        let dir = TempDir::new("fsops-delete").expect("temp dir");
        let file = dir.path().join("file");
        fs::write(&file, b"x").expect("write");
        delete_path(&file).expect("delete file");
        assert!(!file.exists());

        let empty = dir.path().join("empty");
        fs::create_dir(&empty).expect("create dir");
        delete_path(&empty).expect("delete empty dir");
        assert!(!empty.exists());

        let full = dir.path().join("full");
        fs::create_dir(&full).expect("create dir");
        fs::write(full.join("child"), b"x").expect("write child");
        assert!(matches!(delete_path(&full).err(), Some(FileError::Io(_))));
        assert!(matches!(delete_path(&dir.path().join("missing")).err(), Some(FileError::Io(_))));
    }

    #[test]
    fn canonicalize_local__directory_and_symlink__resolves_target() {
        let dir = TempDir::new("fsops-canonical").expect("temp dir");
        let target = dir.path().join("target.txt");
        fs::write(&target, b"x").expect("write");
        let canonical = canonicalize_local(&target).expect("canonical");
        assert!(canonical.is_absolute());
        assert!(canonical.ends_with("target.txt"));
        #[cfg(unix)]
        {
            let link = dir.path().join("link.txt");
            std::os::unix::fs::symlink(&target, &link).expect("symlink");
            assert_eq!(canonicalize_local(&link).expect("canonical link"), canonical);
        }
        assert!(canonicalize_local(Path::new("mc-missing-relative/x")).is_err());
    }

    #[test]
    fn canonicalize_local__missing_tail__resolves_existing_prefix() {
        let dir = TempDir::new("fsops-missing").expect("temp dir");
        let real = fs::canonicalize(dir.path()).expect("canonical");
        fs::create_dir(dir.path().join("target")).expect("mkdir");
        #[cfg(unix)]
        std::os::unix::fs::symlink("target", dir.path().join("link")).expect("symlink");
        let through = if cfg!(unix) { "link" } else { "target" };
        let missing = dir.path().join(through).join("a").join("b");
        assert_eq!(
            canonicalize_local(&missing).expect("prefix"),
            real.join("target").join("a").join("b")
        );
    }
}
