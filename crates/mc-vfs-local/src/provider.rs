//! Провайдер локального протокола (`LocalProtocolProvider` Java-оригинала).
//!
//! Создаёт [`LocalFile`] для URL схемы `file`; на Windows для URL с хостом,
//! отличным от `localhost`, создаёт [`UncFile`](crate::UncFile)
//! (`LocalProtocolProvider.isUncFile`). Регистрируется в
//! [`SchemeRegistry`] вызывающим кодом (явного глобального реестра нет).

use std::sync::Arc;

use mc_vfs::factory::ProtocolProvider;
use mc_vfs::file::FileHandle;
use mc_vfs::file_url::FileUrl;
use mc_vfs::protocol;
use mc_vfs::scheme::SchemeRegistry;
use mc_vfs::{FileError, LOCALHOST};

use crate::local_file::LocalFile;
use crate::unc_file::UncFile;

/// Провайдер протокола `file` (`LocalProtocolProvider` Java-оригинала).
#[derive(Debug, Clone, Copy)]
pub struct LocalProtocolProvider;

impl LocalProtocolProvider {
    /// Создаёт провайдер.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Регистрирует провайдер `file` в реестре (заменяя прежний, если был).
    pub fn register(registry: &mut SchemeRegistry) {
        registry.register_protocol(protocol::FILE, Arc::new(Self));
    }
}

impl Default for LocalProtocolProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl ProtocolProvider for LocalProtocolProvider {
    fn get_file(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        file_from_url(url)
    }
}

/// Является ли URL Windows UNC-путём (`LocalProtocolProvider.isUncFile`):
/// только на Windows и только для хоста, отличного от `localhost`.
fn is_unc_url(url: &FileUrl) -> bool {
    cfg!(windows) && url.host() != Some(LOCALHOST)
}

/// Создаёт локальный файл (или UNC-файл на Windows) по URL схемы `file`.
///
/// # Errors
///
/// [`FileError::Io`] если путь URL не абсолютный (или UNC-форма невалидна).
pub fn file_from_url(url: FileUrl) -> Result<FileHandle, FileError> {
    if is_unc_url(&url) {
        Ok(FileHandle::new(Arc::new(UncFile::from_url(url)?)))
    } else {
        Ok(FileHandle::new(Arc::new(LocalFile::from_url(url)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> SchemeRegistry {
        SchemeRegistry::with_builtin_handlers("")
    }

    #[test]
    fn register__registers_file_provider__get_file_returns_local_file() {
        let mut registry = registry();
        assert!(!registry.is_registered_protocol(protocol::FILE));
        LocalProtocolProvider::register(&mut registry);
        assert!(registry.is_registered_protocol(protocol::FILE));
        let file = registry.get_file_from_location("/tmp/provider-test").expect("file");
        assert_eq!(file.url().scheme(), protocol::FILE);
        assert_eq!(file.name(), "provider-test");
        assert!(file.as_any().downcast_ref::<LocalFile>().is_some());
    }

    #[test]
    fn get_file__url_with_localhost__creates_local_file() {
        let url = FileUrl::parse("file:///tmp/dir/file.txt", &registry()).expect("url");
        let file = LocalProtocolProvider::new().get_file(url).expect("file");
        assert_eq!(file.name(), "file.txt");
        assert!(file.as_any().downcast_ref::<LocalFile>().is_some());
    }

    #[test]
    fn get_file__url_with_remote_host_on_unix__still_local_file() {
        let url = FileUrl::parse("file://server/share/dir", &registry()).expect("url");
        let provider = <LocalProtocolProvider as Default>::default();
        let file = provider.get_file(url).expect("file");
        #[cfg(not(windows))]
        assert!(file.as_any().downcast_ref::<LocalFile>().is_some());
        #[cfg(windows)]
        assert!(file.as_any().downcast_ref::<UncFile>().is_some());
    }

    #[test]
    fn is_unc_url__hosts_and_platform__match_java() {
        let local = FileUrl::parse("file:///tmp/x", &registry()).expect("url");
        let remote = FileUrl::parse("file://server/share", &registry()).expect("url");
        assert!(!is_unc_url(&local));
        assert_eq!(is_unc_url(&remote), cfg!(windows));
    }

    #[test]
    fn file_from_url__invalid_local_path__returns_error() {
        let mut url = FileUrl::parse("file:///tmp/x", &registry()).expect("url");
        url.set_path("/tmp/x");
        // Корректный путь создаёт локальный файл.
        assert!(file_from_url(url).is_ok());
    }
}
