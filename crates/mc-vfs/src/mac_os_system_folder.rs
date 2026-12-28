//! Системные каталоги и файлы macOS (`MacOsSystemFolder` Java-оригинала).
//!
//! Список повторяет enum `MacOsSystemFolder`: скрытые Finder'ом каталоги и
//! файлы верхнего уровня macOS и Mac OS 9, а также пользовательские
//! `~/.Trash` и `~/Temporary Items`.
//!
//! Отличия от Java-оригинала:
//!
//! - домашний каталог для `~/.Trash`/`~/Temporary Items` передаётся в
//!   [`MacOsSystemFolder::path`] явно (`user.home` в Java читается один раз
//!   при инициализации класса); [`is_system_path`] кэширует пути для
//!   текущего `HOME`/`USERPROFILE` в `OnceLock`;
//! - `is_system_file` не проверяет текущую ОС: проверка пути совпадает с
//!   Java, а выбор платформы делает вызывающий код (в `LocalFile::isSystem`
//!   Java тоже сначала проверяется `OsFamily.MAC_OS`);
//! - `is_system_path_with_home` — детерминированный вариант для тестов и
//!   фикстур.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use crate::file::FileHandle;
use crate::util::path_utils;

/// Системный каталог/файл macOS (`MacOsSystemFolder` Java-оригинала).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MacOsSystemFolder {
    /// `/.Trashes`.
    Trashes,
    /// `/.vol`.
    Vol,
    /// `/dev`.
    Dev,
    /// `/automount`.
    Automount,
    /// `/bin`.
    Bin,
    /// `/cores`.
    Cores,
    /// `/etc`.
    Etc,
    /// `/lost+found`.
    LostFound,
    /// `/Network`.
    Network,
    /// `/private`.
    Private,
    /// `/sbin`.
    Sbin,
    /// `/tmp`.
    Tmp,
    /// `/usr`.
    Usr,
    /// `/var`.
    Var,
    /// `/mach.sym`.
    MachSym,
    /// `/mach_kernel`.
    MachKernel,
    /// `/mach`.
    Mach,
    /// `/Desktop DB`.
    DesktopDb,
    /// `/Desktop DF`.
    DesktopDf,
    /// `/File Transfer Folder`.
    FileTransferFolder,
    /// `/.hotfiles.btree`.
    HotfilesBtree,
    /// `/.Spotlight-V100`.
    SpotlightV100,
    /// `/.hidden` (Mac OS X до 10.3).
    Hidden,
    /// `~/.Trash`.
    UserTrash,
    /// `/AppleShare PDS`.
    ApplesharePds,
    /// `/Cleanup At Startup`.
    CleanupAtStartup,
    /// `/Desktop Folder`.
    DesktopFolder,
    /// `/Network Trash Folder`.
    NetworkTrashFolder,
    /// `/Shutdown Check`.
    ShutdownCheck,
    /// `/Temporary Items`.
    TemporaryItems,
    /// `~/Temporary Items`.
    UserTemporaryItems,
    /// `/TheFindByContentFolder`.
    TheFindByContentFolder,
    /// `/TheVolumeSettingsFolder`.
    TheVolumeSettingsFolder,
    /// `/Trash`.
    Trash,
    /// `/VM Storage`.
    VmStorage,
}

impl MacOsSystemFolder {
    /// Все элементы в порядке объявления Java-перечисления.
    pub const ALL: [Self; 35] = [
        Self::Trashes,
        Self::Vol,
        Self::Dev,
        Self::Automount,
        Self::Bin,
        Self::Cores,
        Self::Etc,
        Self::LostFound,
        Self::Network,
        Self::Private,
        Self::Sbin,
        Self::Tmp,
        Self::Usr,
        Self::Var,
        Self::MachSym,
        Self::MachKernel,
        Self::Mach,
        Self::DesktopDb,
        Self::DesktopDf,
        Self::FileTransferFolder,
        Self::HotfilesBtree,
        Self::SpotlightV100,
        Self::Hidden,
        Self::UserTrash,
        Self::ApplesharePds,
        Self::CleanupAtStartup,
        Self::DesktopFolder,
        Self::NetworkTrashFolder,
        Self::ShutdownCheck,
        Self::TemporaryItems,
        Self::UserTemporaryItems,
        Self::TheFindByContentFolder,
        Self::TheVolumeSettingsFolder,
        Self::Trash,
        Self::VmStorage,
    ];

    /// Путь-суффикс элемента: абсолютный путь либо путь относительно
    /// домашнего каталога для `UserTrash`/`UserTemporaryItems`.
    #[must_use]
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Trashes => "/.Trashes",
            Self::Vol => "/.vol",
            Self::Dev => "/dev",
            Self::Automount => "/automount",
            Self::Bin => "/bin",
            Self::Cores => "/cores",
            Self::Etc => "/etc",
            Self::LostFound => "/lost+found",
            Self::Network => "/Network",
            Self::Private => "/private",
            Self::Sbin => "/sbin",
            Self::Tmp => "/tmp",
            Self::Usr => "/usr",
            Self::Var => "/var",
            Self::MachSym => "/mach.sym",
            Self::MachKernel => "/mach_kernel",
            Self::Mach => "/mach",
            Self::DesktopDb => "/Desktop DB",
            Self::DesktopDf => "/Desktop DF",
            Self::FileTransferFolder => "/File Transfer Folder",
            Self::HotfilesBtree => "/.hotfiles.btree",
            Self::SpotlightV100 => "/.Spotlight-V100",
            Self::Hidden => "/.hidden",
            Self::UserTrash => "/.Trash",
            Self::ApplesharePds => "/AppleShare PDS",
            Self::CleanupAtStartup => "/Cleanup At Startup",
            Self::DesktopFolder => "/Desktop Folder",
            Self::NetworkTrashFolder => "/Network Trash Folder",
            Self::ShutdownCheck => "/Shutdown Check",
            Self::TemporaryItems | Self::UserTemporaryItems => "/Temporary Items",
            Self::TheFindByContentFolder => "/TheFindByContentFolder",
            Self::TheVolumeSettingsFolder => "/TheVolumeSettingsFolder",
            Self::Trash => "/Trash",
            Self::VmStorage => "/VM Storage",
        }
    }

    /// Находится ли элемент в домашнем каталоге пользователя
    /// (`USER_TRASH`/`USER_TEMPORARY_ITEMS` Java-оригинала).
    #[must_use]
    pub const fn is_in_user_home(self) -> bool {
        matches!(self, Self::UserTrash | Self::UserTemporaryItems)
    }

    /// Полный путь элемента: для пользовательских элементов требуется
    /// `home` (`None`, если домашний каталог неизвестен).
    #[must_use]
    pub fn path(self, home: Option<&str>) -> Option<String> {
        if self.is_in_user_home() {
            home.map(|home| format!("{home}{}", self.suffix()))
        } else {
            Some(self.suffix().to_owned())
        }
    }
}

/// Проверяет, является ли абсолютный путь системным файлом macOS
/// (`MacOsSystemFolder.isSystemFile` без привязки к текущей ОС).
///
/// Завершающий разделитель (`/` или `\`) не учитывается, как в Java
/// (`PathUtils.removeTrailingSeparator`).
#[must_use]
pub fn is_system_file(file: &FileHandle) -> bool {
    is_system_path(&file.absolute_path())
}

/// Проверяет путь по списку системных путей macOS с домашним каталогом из
/// окружения (`HOME` на Unix, `USERPROFILE` на Windows).
#[must_use]
pub fn is_system_path(path: &str) -> bool {
    default_paths().contains(path_utils::remove_trailing_separator(path))
}

/// Детерминированный вариант [`is_system_path`] с явным домашним каталогом.
#[must_use]
pub fn is_system_path_with_home(path: &str, home: Option<&str>) -> bool {
    system_paths(home).contains(path_utils::remove_trailing_separator(path))
}

fn system_paths(home: Option<&str>) -> BTreeSet<String> {
    MacOsSystemFolder::ALL.iter().filter_map(|folder| folder.path(home)).collect()
}

fn default_paths() -> &'static BTreeSet<String> {
    static PATHS: OnceLock<BTreeSet<String>> = OnceLock::new();
    PATHS.get_or_init(|| system_paths(default_user_home().as_deref()))
}

fn default_user_home() -> Option<String> {
    #[cfg(windows)]
    {
        std::env::var("USERPROFILE").ok()
    }
    #[cfg(not(windows))]
    {
        std::env::var("HOME").ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_url::FileUrl;
    use crate::scheme::SchemeRegistry;
    use crate::test_support::CountingFile;
    use std::sync::Arc;

    #[test]
    fn all__contains_all_35_java_constants__with_unique_paths() {
        assert_eq!(MacOsSystemFolder::ALL.len(), 35);
        let home = Some("/Users/fixture");
        let paths: BTreeSet<String> =
            MacOsSystemFolder::ALL.iter().filter_map(|folder| folder.path(home)).collect();
        assert_eq!(paths.len(), 35);
        assert!(paths.contains("/.Trashes"));
        assert!(paths.contains("/usr"));
        assert!(paths.contains("/Temporary Items"));
        assert!(paths.contains("/Users/fixture/.Trash"));
        assert!(paths.contains("/Users/fixture/Temporary Items"));
        assert!(paths.contains("/VM Storage"));
    }

    #[test]
    fn path__fixed_and_user_home_variants__require_home_only_for_user_paths() {
        assert_eq!(MacOsSystemFolder::Bin.path(None), Some("/bin".to_owned()));
        assert_eq!(MacOsSystemFolder::UserTrash.path(None), None);
        assert_eq!(
            MacOsSystemFolder::UserTrash.path(Some("/home/u")),
            Some("/home/u/.Trash".to_owned())
        );
        assert_eq!(
            MacOsSystemFolder::UserTemporaryItems.path(Some("/home/u")),
            Some("/home/u/Temporary Items".to_owned())
        );
        assert!(MacOsSystemFolder::UserTrash.is_in_user_home());
        assert!(MacOsSystemFolder::UserTemporaryItems.is_in_user_home());
        assert!(!MacOsSystemFolder::Trash.is_in_user_home());
        assert_eq!(MacOsSystemFolder::Trash.suffix(), "/Trash");
    }

    #[test]
    fn is_system_path_with_home__trailing_separator_and_known_paths__match_java() {
        let home = Some("/Users/fixture");
        assert!(is_system_path_with_home("/bin", home));
        assert!(is_system_path_with_home("/bin/", home));
        assert!(is_system_path_with_home("/Network", home));
        assert!(is_system_path_with_home("/Users/fixture/.Trash", home));
        assert!(is_system_path_with_home("/Users/fixture/Temporary Items", home));
        assert!(!is_system_path_with_home("/Volumes", home));
        assert!(!is_system_path_with_home("/etc/passwd", home));
        assert!(!is_system_path_with_home("/usr/local", home));
        assert!(!is_system_path_with_home("/Users/fixture", home));
        assert!(!is_system_path_with_home("/home/other/.Trash", home));
        assert!(!is_system_path_with_home("", home));
    }

    #[test]
    fn is_system_path__fixed_path__independent_from_environment_home() {
        assert!(is_system_path("/bin"));
        assert!(is_system_path("/usr/"));
        assert!(!is_system_path("/usr/local"));
    }

    #[test]
    fn is_system_file__absolute_path__strips_trailing_separator() {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse("file:///bin", &registry).expect("url");
        let file = CountingFile::new(url, true).with_absolute_path("/bin");
        assert!(is_system_file(&FileHandle::new(Arc::new(file))));
        let url = FileUrl::parse("file:///tmp", &registry).expect("url");
        let file = CountingFile::new(url, true).with_absolute_path("/tmp/");
        assert!(is_system_file(&FileHandle::new(Arc::new(file))));
        let url = FileUrl::parse("file:///Volumes", &registry).expect("url");
        let file = CountingFile::new(url, true).with_absolute_path("/Volumes");
        assert!(!is_system_file(&FileHandle::new(Arc::new(file))));
    }

    #[test]
    fn system_paths__without_home__skips_user_entries() {
        let paths = system_paths(None);
        assert_eq!(paths.len(), 33);
        assert!(paths.contains("/bin"));
        assert!(!paths.contains("/.Trash"));
    }
}
