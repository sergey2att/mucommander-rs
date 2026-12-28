//! Каталог настроек и пути файлов (порт `PlatformManager` и
//! `UserPreferencesDir` в части путей).
//!
//! Чистые функции принимают ОС, домашний каталог и переменные окружения
//! явно — глобального состояния и чтения переменных окружения нет
//! (`std::env` вызывающий код передаёт сам). Отличия от Java:
//!
//! - каталог создаётся `create_dir_all`, а не `mkdir` (не требует заранее
//!   существующего родителя, например `$XDG_CONFIG_HOME`);
//! - миграция `~/.mucommander` в `$XDG_CONFIG_HOME/mucommander` выполняется,
//!   только если целевой каталог ещё не существует, ошибка переименования
//!   возвращается (в Java `renameTo` и `mkdir` игнорируют результат).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use mc_runtime::Os;

/// Имя файла настроек по умолчанию (`MuPreferencesFile`).
pub const PREFERENCES_FILE_NAME: &str = "preferences.xml";
/// Имя файла снимка по умолчанию (`MuSnapshotFile`).
pub const SNAPSHOT_FILE_NAME: &str = "snapshot.xml";
/// Имя каталога учётных данных внутри каталога настроек (`PlatformManager`).
pub const CREDENTIALS_FOLDER_NAME: &str = ".credentials";

/// Путь к каталогу настроек по умолчанию (`PlatformManager`/`UserPreferencesDir`).
///
/// - macOS: `<home>/Library/Preferences/muCommander`;
/// - Windows: `<appdata>/muCommander`, а без `APPDATA` — `<home>/muCommander`;
/// - остальные ОС: `<xdg_config_home>/mucommander`, если `XDG_CONFIG_HOME`
///   задан и не пуст, иначе `<home>/.mucommander`.
///
/// Пустой `appdata`/`xdg_config_home` считается незаданным. Каталог не
/// создаётся — для этого есть [`prepare_preferences_folder`].
#[must_use]
pub fn default_preferences_folder(
    os: Os,
    home: &Path,
    appdata: Option<&Path>,
    xdg_config_home: Option<&Path>,
) -> PathBuf {
    match os {
        Os::MacOs => home.join("Library/Preferences/muCommander"),
        Os::Windows => non_empty(appdata)
            .map_or_else(|| home.join("muCommander"), |dir| dir.join("muCommander")),
        Os::Linux | Os::Bsd | Os::Other => non_empty(xdg_config_home)
            .map_or_else(|| home.join(".mucommander"), |dir| dir.join("mucommander")),
    }
}

/// Возвращает путь к каталогу настроек и подготавливает его.
///
/// Вычисляет путь [`default_preferences_folder`], при заданном
/// `XDG_CONFIG_HOME` на Unix-подобных ОС переносит существующий
/// `<home>/.mucommander` в целевой каталог (если цели ещё нет), затем
/// создаёт целевой каталог (вместе с родителями).
///
/// # Errors
///
/// Ошибка ввода-вывода при переименовании или создании каталога, а также
/// [`io::ErrorKind::AlreadyExists`], если по целевому пути существует файл.
pub fn prepare_preferences_folder(
    os: Os,
    home: &Path,
    appdata: Option<&Path>,
    xdg_config_home: Option<&Path>,
) -> io::Result<PathBuf> {
    let folder = default_preferences_folder(os, home, appdata, xdg_config_home);
    let uses_xdg =
        matches!(os, Os::Linux | Os::Bsd | Os::Other) && non_empty(xdg_config_home).is_some();
    if uses_xdg {
        let legacy = home.join(".mucommander");
        if legacy.is_dir() && !folder.exists() {
            if let Some(parent) = folder.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::rename(&legacy, &folder)?;
        }
    }
    ensure_folder(&folder)?;
    Ok(folder)
}

/// Создаёт каталог `path` (с родителями), если его нет.
///
/// # Errors
///
/// Ошибка ввода-вывода при создании, либо [`io::ErrorKind::AlreadyExists`],
/// если `path` существует и не является каталогом.
pub fn ensure_folder(path: &Path) -> io::Result<()> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("not a directory: {}", path.display()),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir_all(path),
        Err(error) => Err(error),
    }
}

/// Путь к `preferences.xml` в каталоге настроек `folder`.
#[must_use]
pub fn preferences_file(folder: &Path) -> PathBuf {
    folder.join(PREFERENCES_FILE_NAME)
}

/// Путь к `snapshot.xml` в каталоге настроек `folder`.
#[must_use]
pub fn snapshot_file(folder: &Path) -> PathBuf {
    folder.join(SNAPSHOT_FILE_NAME)
}

/// Путь к каталогу учётных данных `.credentials` в каталоге настроек `folder`.
#[must_use]
pub fn credentials_folder(folder: &Path) -> PathBuf {
    folder.join(CREDENTIALS_FOLDER_NAME)
}

/// Создаёт каталог учётных данных `.credentials` и возвращает его путь
/// (порт `PlatformManager.getCredentialsFolder`).
///
/// # Errors
///
/// Ошибка ввода-вывода при создании каталога.
pub fn ensure_credentials_folder(folder: &Path) -> io::Result<PathBuf> {
    let path = credentials_folder(folder);
    ensure_folder(&path)?;
    Ok(path)
}

fn non_empty(value: Option<&Path>) -> Option<&Path> {
    value.filter(|path| !path.as_os_str().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;

    #[test]
    fn default_folder__macos__library_preferences() {
        assert_eq!(
            default_preferences_folder(Os::MacOs, Path::new("/home/u"), None, None),
            PathBuf::from("/home/u/Library/Preferences/muCommander")
        );
        assert_eq!(
            default_preferences_folder(
                Os::MacOs,
                Path::new("/home/u"),
                Some(Path::new("/appdata")),
                Some(Path::new("/xdg"))
            ),
            PathBuf::from("/home/u/Library/Preferences/muCommander")
        );
    }

    #[test]
    fn default_folder__windows__appdata_or_home() {
        assert_eq!(
            default_preferences_folder(
                Os::Windows,
                Path::new("/home/u"),
                Some(Path::new("/appdata")),
                None
            ),
            PathBuf::from("/appdata/muCommander")
        );
        assert_eq!(
            default_preferences_folder(Os::Windows, Path::new("/home/u"), None, None),
            PathBuf::from("/home/u/muCommander")
        );
        assert_eq!(
            default_preferences_folder(
                Os::Windows,
                Path::new("/home/u"),
                Some(Path::new("")),
                None
            ),
            PathBuf::from("/home/u/muCommander")
        );
    }

    #[test]
    fn default_folder__unix__xdg_or_home() {
        for os in [Os::Linux, Os::Bsd, Os::Other] {
            assert_eq!(
                default_preferences_folder(os, Path::new("/home/u"), None, None),
                PathBuf::from("/home/u/.mucommander")
            );
            assert_eq!(
                default_preferences_folder(os, Path::new("/home/u"), None, Some(Path::new("/xdg"))),
                PathBuf::from("/xdg/mucommander")
            );
            assert_eq!(
                default_preferences_folder(os, Path::new("/home/u"), None, Some(Path::new(""))),
                PathBuf::from("/home/u/.mucommander")
            );
        }
    }

    #[test]
    fn prepare_folder__creates_and_returns_path() {
        let dir = TempDir::new("prefs-folder").expect("temp");
        let path = prepare_preferences_folder(Os::Linux, dir.path(), None, None).expect("prepare");
        assert_eq!(path, dir.path().join(".mucommander"));
        assert!(path.is_dir());
        // Повторный вызов на существующем каталоге — успех.
        assert_eq!(
            prepare_preferences_folder(Os::Linux, dir.path(), None, None).expect("again"),
            path
        );
    }

    #[test]
    fn prepare_folder__file_in_place__already_exists_error() {
        let dir = TempDir::new("prefs-file-in-place").expect("temp");
        let file = dir.path().join(".mucommander");
        fs::write(&file, b"x").expect("seed");
        let error = prepare_preferences_folder(Os::Linux, dir.path(), None, None)
            .expect_err("file blocks folder");
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert!(error.to_string().starts_with("not a directory: "));
    }

    #[test]
    fn prepare_folder__xdg__creates_missing_parents() {
        let dir = TempDir::new("prefs-xdg").expect("temp");
        let xdg = dir.path().join("xdg");
        let path =
            prepare_preferences_folder(Os::Linux, dir.path(), None, Some(&xdg)).expect("prepare");
        assert_eq!(path, xdg.join("mucommander"));
        assert!(path.is_dir());
    }

    #[test]
    fn prepare_folder__xdg_with_legacy__migrates_directory() {
        let dir = TempDir::new("prefs-xdg-migrate").expect("temp");
        let legacy = dir.path().join(".mucommander");
        fs::create_dir(&legacy).expect("legacy");
        fs::write(legacy.join("preferences.xml"), b"<preferences/>").expect("prefs");
        let xdg = dir.path().join("xdg");
        let path =
            prepare_preferences_folder(Os::Linux, dir.path(), None, Some(&xdg)).expect("prepare");
        assert_eq!(path, xdg.join("mucommander"));
        assert!(!legacy.exists());
        assert_eq!(
            fs::read(path.join("preferences.xml")).expect("migrated file"),
            b"<preferences/>"
        );
    }

    #[test]
    fn prepare_folder__xdg_with_existing_target__keeps_legacy() {
        let dir = TempDir::new("prefs-xdg-existing").expect("temp");
        let legacy = dir.path().join(".mucommander");
        fs::create_dir(&legacy).expect("legacy");
        let target = dir.path().join("xdg/mucommander");
        fs::create_dir_all(&target).expect("target");
        let path =
            prepare_preferences_folder(Os::Linux, dir.path(), None, Some(&dir.path().join("xdg")))
                .expect("prepare");
        assert_eq!(path, target);
        assert!(legacy.is_dir());
    }

    #[test]
    fn prepare_folder__legacy_is_file__ignored() {
        let dir = TempDir::new("prefs-legacy-file").expect("temp");
        fs::write(dir.path().join(".mucommander"), b"x").expect("legacy file");
        let xdg = dir.path().join("xdg");
        let path =
            prepare_preferences_folder(Os::Linux, dir.path(), None, Some(&xdg)).expect("prepare");
        assert_eq!(path, xdg.join("mucommander"));
        assert!(dir.path().join(".mucommander").is_file());
    }

    #[test]
    fn ensure_folder__existing_directory__ok() {
        let dir = TempDir::new("ensure-dir").expect("temp");
        ensure_folder(dir.path()).expect("existing dir");
    }

    #[test]
    fn ensure_folder__metadata_error_other_than_not_found__propagates() {
        let dir = TempDir::new("ensure-meta-err").expect("temp");
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, b"x").expect("file");
        // `file/child` даёт ENOTDIR при metadata.
        let error = ensure_folder(&blocked.join("child")).expect_err("ENOTDIR");
        assert!(matches!(error.kind(), io::ErrorKind::NotADirectory | io::ErrorKind::Other));
    }

    #[test]
    fn file_helpers__names_and_credentials_folder() {
        let folder = Path::new("/conf");
        assert_eq!(preferences_file(folder), PathBuf::from("/conf/preferences.xml"));
        assert_eq!(snapshot_file(folder), PathBuf::from("/conf/snapshot.xml"));
        assert_eq!(credentials_folder(folder), PathBuf::from("/conf/.credentials"));
        assert_eq!(PREFERENCES_FILE_NAME, "preferences.xml");
        assert_eq!(SNAPSHOT_FILE_NAME, "snapshot.xml");
        assert_eq!(CREDENTIALS_FOLDER_NAME, ".credentials");
    }

    #[test]
    fn ensure_credentials_folder__creates_folder() {
        let dir = TempDir::new("credentials").expect("temp");
        let path = ensure_credentials_folder(dir.path()).expect("create");
        assert_eq!(path, dir.path().join(".credentials"));
        assert!(path.is_dir());
        assert_eq!(ensure_credentials_folder(dir.path()).expect("again"), path);
    }
}
