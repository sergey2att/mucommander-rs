//! VFS-контекст GUI: реестр схем с локальным провайдером и архивами.
//!
//! С 11.14 к реестру подключён [`ArchiveRegistry`] (`set_archive_resolver`):
//! файлы с расширением архива оборачиваются в `ArchiveFile`, пути вида
//! `…/archive.zip/entry` разрешаются в записи архива (`is_archive`), как в
//! `FileFactory` Java-оригинала. Сетевые протоколы подключаются в фазах 6–7.
//! Разбор и создание файлов идут через явный [`SchemeRegistry`] — глобального
//! `FileFactory` в порте нет.

use std::sync::Arc;

use mc_archive::ArchiveRegistry;
use mc_vfs::{FileError, FileHandle, FileUrl, LOCALHOST, SchemeRegistry, UrlError};
use mc_vfs_local::LocalProtocolProvider;

/// Контекст VFS одной GUI-сессии.
pub struct Vfs {
    registry: Arc<SchemeRegistry>,
    archives: Arc<ArchiveRegistry>,
}

impl Vfs {
    /// Создаёт реестр со встроенными обработчиками схем, локальным провайдером
    /// и архивами.
    pub fn new() -> Self {
        let mut registry = SchemeRegistry::with_builtin_handlers(&home_dir());
        LocalProtocolProvider::register(&mut registry);
        let archives = Arc::new(ArchiveRegistry::with_builtin_providers());
        registry
            .set_archive_resolver(Some(Arc::clone(&archives) as Arc<dyn mc_vfs::ArchiveResolver>));
        Self { registry: Arc::new(registry), archives }
    }

    /// Разделяемый реестр схем (для истории локаций вкладки).
    #[must_use]
    pub fn registry(&self) -> Arc<SchemeRegistry> {
        Arc::clone(&self.registry)
    }

    /// Реестр форматов архивов (для упаковки и распаковки).
    #[must_use]
    pub fn archives(&self) -> Arc<ArchiveRegistry> {
        Arc::clone(&self.archives)
    }

    /// Похоже ли имя файла на архив известного формата
    /// (`FileFactory.isArchiveFilename`).
    #[must_use]
    pub fn is_archive_filename(&self, filename: &str) -> bool {
        self.archives.is_archive_filename(filename)
    }

    /// Разбирает локацию (абсолютный путь или URL) в [`FileUrl`].
    pub fn parse(&self, location: &str) -> Result<FileUrl, UrlError> {
        FileUrl::parse(location, &self.registry)
    }

    /// Создаёт файл для разобранного URL.
    pub fn file(&self, url: &FileUrl) -> Result<FileHandle, FileError> {
        self.registry.get_file(url)
    }

    /// Домашний каталог пользователя (первый существующий из `HOME`/
    /// `USERPROFILE`, иначе корень).
    pub fn home_url(&self) -> FileUrl {
        let home = home_dir();
        if home.is_empty() {
            return self.root_url();
        }
        if let Ok(url) = self.parse(&home) {
            return url;
        }
        self.root_url()
    }

    /// Корневой локальный URL (`file://localhost/`).
    pub fn root_url(&self) -> FileUrl {
        let mut url = FileUrl::with_handler(self.registry.default_handler().clone());
        url.set_scheme(mc_vfs::protocol::FILE);
        url.set_host(Some(LOCALHOST));
        url.set_path("/");
        url
    }

    /// Разбирает локацию; неразбираемая локация заменяется корнем (для
    /// стартовой/запасной локации панели).
    pub fn location_url(&self, location: &str) -> FileUrl {
        self.parse(location).unwrap_or_else(|_| self.root_url())
    }
}

impl Default for Vfs {
    fn default() -> Self {
        Self::new()
    }
}

/// Локальный ли URL (`file://localhost/...`).
pub fn is_local(url: &FileUrl) -> bool {
    url.host() == Some(LOCALHOST)
}

/// Строка локации для заголовка окна: для локальных путей — путь без
/// `file://localhost`, для остальных — URL целиком.
pub fn display_location(url: &FileUrl) -> String {
    if is_local(url) || url.host().is_none() { url.path().to_owned() } else { url.to_string() }
}

fn home_dir() -> String {
    choose_home(std::env::var("HOME").ok(), std::env::var("USERPROFILE").ok())
}

fn choose_home(home: Option<String>, profile: Option<String>) -> String {
    home.or(profile).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;

    #[test]
    fn parse_and_file__local_directory__resolves_content() {
        let dir = TempDir::new("gui-vfs").expect("temp dir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, b"hello").expect("write");
        let vfs = Vfs::new();
        let url = vfs.parse(path.to_str().expect("utf8")).expect("parse");
        assert!(is_local(&url));
        assert_eq!(url.path(), path.to_str().expect("utf8"));
        let file = vfs.file(&url).expect("file");
        assert_eq!(file.name(), "a.txt");
        assert_eq!(file.size(), 5);
    }

    #[test]
    fn parse__relative_location__error_and_location_url_falls_back_to_root() {
        let vfs = Vfs::new();
        assert!(vfs.parse("relative/path").is_err());
        assert_eq!(vfs.location_url("relative/path"), vfs.root_url());
    }

    #[test]
    fn root_url__built__is_local_root() {
        let vfs = Vfs::default();
        let root = vfs.root_url();
        assert_eq!(root.scheme(), "file");
        assert_eq!(root.host(), Some(LOCALHOST));
        assert_eq!(root.path(), "/");
        assert_eq!(display_location(&root), "/");
    }

    #[test]
    fn choose_home__prefers_home_then_profile_then_empty() {
        assert_eq!(choose_home(Some("/home/a".to_owned()), None), "/home/a");
        assert_eq!(choose_home(None, Some("C:/Users/a".to_owned())), "C:/Users/a");
        assert_eq!(choose_home(None, None), "");
        let _ = home_dir();
    }

    #[test]
    fn display_location__local_and_remote__formats() {
        let vfs = Vfs::new();
        let local = vfs.parse("/tmp/work").expect("local");
        assert_eq!(display_location(&local), "/tmp/work");
        let remote = vfs.parse("ftp://host/dir/file.txt").expect("remote");
        assert_eq!(display_location(&remote), "ftp://host/dir/file.txt");
        assert!(!is_local(&remote));
    }

    #[test]
    fn home_url__environment_home_or_root__parses_local_path() {
        let vfs = Vfs::new();
        let home = vfs.home_url();
        assert_eq!(home.scheme(), "file");
        if home_dir().is_empty() {
            assert_eq!(home, vfs.root_url());
        } else {
            assert!(home.path().starts_with('/'));
        }
    }
}
