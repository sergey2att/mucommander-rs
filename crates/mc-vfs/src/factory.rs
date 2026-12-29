//! Фабрика файлов и провайдеры протоколов (`FileFactory`/`ProtocolProvider`
//! Java-оригинала).
//!
//! Глобального статического состояния нет: роль `FileFactory` выполняет
//! [`SchemeRegistry`] — он хранит обработчики схем, провайдеры протоколов и
//! [`CredentialStore`] по умолчанию; [`FileFactory`] — псевдоним этого типа.
//! Провайдеры регистрируются вызывающим кодом (в приложении — `mc-app`).
//!
//! Отличия от Java-оригинала:
//!
//! - нет `FilePool` (weak-reference кэша экземпляров файлов): `FileHandle`
//!   дёшево клонируется, а провайдеры создают новые экземпляры;
//! - `FileFactory.getFile(String|FileURL)` с проглатыванием `IOException` и
//!   возвратом `null` не портированы — ошибки возвращаются как [`FileError`];
//! - `instantiationParams` (`Map<String,Object>`) не передаются: параметры
//!   конкретного провайдера остаются его внутренним делом (`File::resolve_url`);
//! - разбор пути по компонентам и оборачивание архивов (`wrapArchive`,
//!   `ArchiveFormatProvider`) выполнены в 5.1 через [`ArchiveResolver`]: реестр
//!   схем получает обработчик явно (`SchemeRegistry::set_archive_resolver`),
//!   конкретные провайдеры форматов живут в `mc-archive`; кэш промежуточных
//!   файлов (`FilePool`) не портирован (бэклог #41);
//! - `getTemporaryFile` не принимает `deleteOnExit` (в Rust нет хука
//!   завершения JVM; удаление временных файлов — забота вызывающего кода).
//!
//! Аутентификация: как и в Java, [`CredentialStore`] вызывается для схем с
//! типом аутентификации, отличным от [`AuthenticationType::NoAuthentication`],
//! если URL ещё не содержит credentials; для локальной схемы `file`
//! аутентификация не выполняется.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::credentials::{AuthenticationType, CredentialStore};
use crate::error::FileError;
use crate::file::FileHandle;
use crate::file_url::FileUrl;
use crate::protocol;
use crate::scheme::SchemeRegistry;
use crate::util::path_tokenizer::PathTokenizer;
use crate::util::path_utils::{remove_leading_separator_with, remove_trailing_separator_with};

/// Псевдоним [`SchemeRegistry`] в роли `FileFactory` Java-оригинала.
pub type FileFactory = SchemeRegistry;

/// Обработчик архивов для `FileFactory` (`ArchiveFormatProvider` Java-оригинала
/// в роли оборачивания путей): решает, является ли имя архивным, оборачивает
/// файл в архив и разрешает запись внутри архива.
///
/// Реализация живёт в `mc-archive` (реестр форматов), чтобы `mc-vfs` не
/// зависел от конкретных архиваторов; реестр схем получает её явно через
/// [`SchemeRegistry::set_archive_resolver`].
pub trait ArchiveResolver: Send + Sync {
    /// Совпадает ли имя файла с расширением известного архива
    /// (`FileFactory.isArchiveFilename`).
    fn is_archive_filename(&self, filename: &str) -> bool;

    /// Оборачивает файл в архивный, если имя подходит
    /// (`FileFactory.wrapArchive`); иначе возвращает файл как есть.
    ///
    /// # Errors
    ///
    /// Ошибка открытия архива.
    fn wrap_archive(&self, file: FileHandle) -> Result<FileHandle, FileError>;

    /// Файл записи `entry_path` внутри архива; `None`, если провайдер архива
    /// не умеет разрешать записи (тогда путь не оборачивается).
    ///
    /// # Errors
    ///
    /// Ошибка чтения/поиска записи.
    fn archive_entry_file(
        &self,
        archive: &FileHandle,
        entry_path: &str,
    ) -> Result<Option<FileHandle>, FileError>;
}

/// Провайдер протокола (`ProtocolProvider` Java-оригинала): создаёт файл по
/// URL своей схемы.
///
/// В отличие от Java `Map<String,Object> instantiationParams`, дополнительных
/// параметров нет: создание файла с особыми атрибутами — метод провайдера или
/// `File::resolve_url`.
pub trait ProtocolProvider: Send + Sync {
    /// Создаёт экземпляр файла для `url`.
    ///
    /// # Errors
    ///
    /// Ошибка провайдера (включая [`FileError::Auth`]).
    fn get_file(&self, url: FileUrl) -> Result<FileHandle, FileError>;
}

impl SchemeRegistry {
    /// Регистрирует (или заменяет) провайдер протокола; имя схемы приводится к
    /// нижнему регистру. Возвращает прежний провайдер, если был
    /// (`FileFactory.registerProtocol`).
    pub fn register_protocol(
        &mut self,
        scheme: &str,
        provider: Arc<dyn ProtocolProvider>,
    ) -> Option<Arc<dyn ProtocolProvider>> {
        self.protocol_providers.insert(scheme.to_lowercase(), provider)
    }

    /// Удаляет провайдер протокола (`FileFactory.unregisterProtocol`).
    pub fn unregister_protocol(&mut self, scheme: &str) -> Option<Arc<dyn ProtocolProvider>> {
        self.protocol_providers.remove(&scheme.to_lowercase())
    }

    /// Провайдер протокола или `None` (`FileFactory.getProtocolProvider`).
    #[must_use]
    pub fn protocol_provider(&self, scheme: &str) -> Option<Arc<dyn ProtocolProvider>> {
        self.protocol_providers.get(&scheme.to_lowercase()).cloned()
    }

    /// Зарегистрирован ли провайдер схемы (`FileFactory.isRegisteredProtocol`).
    #[must_use]
    pub fn is_registered_protocol(&self, scheme: &str) -> bool {
        self.protocol_providers.contains_key(&scheme.to_lowercase())
    }

    /// Имена зарегистрированных протоколов в лексикографическом порядке
    /// (`FileFactory.protocols`; в Java порядок `Hashtable` не определён).
    pub fn protocols(&self) -> impl Iterator<Item = &str> {
        self.protocol_providers.keys().map(String::as_str)
    }

    /// Устанавливает обработчик архивов (`FileFactory`-оборачивание путей);
    /// `None` отключает оборачивание. Возвращает прежний обработчик.
    pub fn set_archive_resolver(
        &mut self,
        resolver: Option<Arc<dyn ArchiveResolver>>,
    ) -> Option<Arc<dyn ArchiveResolver>> {
        std::mem::replace(&mut self.archive_resolver, resolver)
    }

    /// Текущий обработчик архивов, если задан.
    #[must_use]
    pub fn archive_resolver(&self) -> Option<Arc<dyn ArchiveResolver>> {
        self.archive_resolver.clone()
    }

    /// Устанавливает [`CredentialStore`] по умолчанию
    /// (`FileFactory.setDefaultAuthenticator`; `None` — без аутентификации).
    pub fn set_default_authenticator(&mut self, authenticator: Option<Arc<dyn CredentialStore>>) {
        self.default_authenticator = authenticator;
    }

    /// [`CredentialStore`] по умолчанию (`FileFactory.getDefaultAuthenticator`).
    #[must_use]
    pub fn default_authenticator(&self) -> Option<&Arc<dyn CredentialStore>> {
        self.default_authenticator.as_ref()
    }

    /// Создаёт файл для `url` с [`CredentialStore`] по умолчанию
    /// (`FileFactory.getFile(FileURL)`).
    ///
    /// # Errors
    ///
    /// [`FileError::UnsupportedProtocol`] или ошибка провайдера/аутентификации.
    pub fn get_file(&self, url: &FileUrl) -> Result<FileHandle, FileError> {
        let authenticator = self.default_authenticator.as_deref();
        self.get_file_with(url, None, authenticator)
    }

    /// Создаёт файл для `url` с родителем `parent` и [`CredentialStore`] по
    /// умолчанию (`FileFactory.getFile(FileURL, AbstractFile)`).
    ///
    /// # Errors
    ///
    /// [`FileError::UnsupportedProtocol`] или ошибка провайдера/аутентификации.
    pub fn get_file_with_parent(
        &self,
        url: &FileUrl,
        parent: Option<&FileHandle>,
    ) -> Result<FileHandle, FileError> {
        let authenticator = self.default_authenticator.as_deref();
        self.get_file_with(url, parent, authenticator)
    }

    /// Полная форма `FileFactory.getFile(FileURL, AbstractFile, Authenticator, Map)`:
    /// `authenticator == None` отключает аутентификацию (включая значение по
    /// умолчанию, как явный `null` в Java).
    ///
    /// `url` не изменяется аутентификатором: credentials/properties попадают в
    /// URL созданного файла (в Java `FileURL` изменялся бы на месте).
    ///
    /// # Errors
    ///
    /// [`FileError::UnsupportedProtocol`] или ошибка провайдера/аутентификации.
    pub fn get_file_with(
        &self,
        url: &FileUrl,
        parent: Option<&FileHandle>,
        authenticator: Option<&dyn CredentialStore>,
    ) -> Result<FileHandle, FileError> {
        let file = self.resolve_file_with_archives(url, authenticator)?;
        if let Some(parent) = parent {
            file.set_parent(Some(parent.clone()));
        }
        Ok(file)
    }

    fn resolve_file_with_archives(
        &self,
        url: &FileUrl,
        authenticator: Option<&dyn CredentialStore>,
    ) -> Result<FileHandle, FileError> {
        let Some(resolver) = self.archive_resolver.clone() else {
            return self.create_raw_file(url.clone(), authenticator);
        };
        resolve_archives(self, resolver.as_ref(), url, authenticator)
    }

    /// Разбирает строковую локацию и создаёт файл с [`CredentialStore`] по
    /// умолчанию (`FileFactory.getFile(String, boolean)` без проглатывания
    /// ошибок).
    ///
    /// # Errors
    ///
    /// [`FileError::Url`] при ошибке разбора локации, иначе как
    /// [`SchemeRegistry::get_file`].
    pub fn get_file_from_location(&self, location: &str) -> Result<FileHandle, FileError> {
        let url = FileUrl::parse(location, self)?;
        self.get_file(&url)
    }

    /// Временный каталог (`FileFactory.getTemporaryFolder`).
    ///
    /// # Errors
    ///
    /// Ошибка создания локального файла (нужен зарегистрированный провайдер
    /// схемы `file`).
    pub fn get_temporary_folder(&self) -> Result<FileHandle, FileError> {
        let path = std::env::temp_dir();
        self.get_file_from_location(&path.to_string_lossy())
    }

    /// Временный файл в [`Self::get_temporary_folder`]
    /// (`FileFactory.getTemporaryFile(String, boolean)`).
    ///
    /// Пустое/отсутствующее имя заменяется на `temp`; если такой файл уже
    /// существует, к имени перед расширением добавляется псевдоуникальный
    /// суффикс.
    ///
    /// # Errors
    ///
    /// Ошибка [`Self::get_temporary_folder`] или [`FileHandle::get_direct_child`].
    pub fn get_temporary_file(
        &self,
        desired_filename: Option<&str>,
    ) -> Result<FileHandle, FileError> {
        let folder = self.get_temporary_folder()?;
        let filename = match desired_filename {
            Some(name) if !name.is_empty() => name,
            _ => "temp",
        };
        let candidate = folder.get_direct_child(filename)?;
        if !candidate.exists() {
            return Ok(candidate);
        }
        folder.get_direct_child(&filename_variation(filename))
    }

    fn create_raw_file(
        &self,
        mut file_url: FileUrl,
        authenticator: Option<&dyn CredentialStore>,
    ) -> Result<FileHandle, FileError> {
        let scheme = file_url.scheme().to_lowercase();
        let provider = self
            .protocol_providers
            .get(&scheme)
            .cloned()
            .ok_or_else(|| FileError::UnsupportedProtocol(file_url.scheme().to_owned()))?;
        if scheme != protocol::FILE
            && let Some(authenticator) = authenticator
            && file_url.authentication_type() != AuthenticationType::NoAuthentication
            && !file_url.contains_credentials()
        {
            authenticator.authenticate(&mut file_url);
        }
        provider.get_file(file_url)
    }
}

/// Разбирает путь по компонентам и оборачивает архивные сегменты
/// (`FileFactory.getFile` Java-оригинала). Если ни один сегмент не похож на
/// архив, создаётся обычный файл для полного URL — как в оригинале.
fn resolve_archives(
    registry: &SchemeRegistry,
    resolver: &dyn ArchiveResolver,
    url: &FileUrl,
    authenticator: Option<&dyn CredentialStore>,
) -> Result<FileHandle, FileError> {
    let separator = url.path_separator();
    let path = url.path();
    let mut tokenizer = PathTokenizer::with_options(path, separator, false);
    let mut current_file: Option<FileHandle> = None;
    let mut last_file_resolved = false;

    while tokenizer.has_more_filenames() {
        let Some(filename) = tokenizer.next_filename() else {
            break;
        };
        if !resolver.is_archive_filename(&filename) {
            last_file_resolved = false;
            continue;
        }
        let current_path = remove_trailing_separator_with(tokenizer.current_path(), separator);
        let current_is_archive = current_file.as_ref().is_some_and(|file| file.is_archive());
        if !current_is_archive {
            let mut cloned_url = url.clone();
            cloned_url.set_path(current_path);
            let raw = registry.create_raw_file(cloned_url, authenticator)?;
            current_file = Some(resolver.wrap_archive(raw)?);
            last_file_resolved = true;
        } else if let Some(archive) = current_file.as_ref() {
            let relative = relative_entry_path(archive, current_path, separator);
            let entry = resolver.archive_entry_file(archive, &relative)?;
            if let Some(entry) = entry
                && entry.is_archive()
            {
                current_file = Some(entry);
                last_file_resolved = true;
            } else {
                last_file_resolved = false;
            }
        }
    }

    if !last_file_resolved {
        let current_path = tokenizer.current_path();
        let current_is_archive = current_file.as_ref().is_some_and(|file| file.is_archive());
        if !current_is_archive {
            let mut cloned_url = url.clone();
            cloned_url.set_path(current_path);
            current_file = Some(registry.create_raw_file(cloned_url, authenticator)?);
        } else if let Some(archive) = current_file.as_ref() {
            let relative = relative_entry_path(archive, current_path, separator);
            current_file = resolver.archive_entry_file(archive, &relative)?;
        }
    }

    let Some(file) = current_file else {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no file path").into());
    };
    Ok(file)
}

fn collapse_separators(path: &str, separator: &str) -> String {
    if separator.len() != 1 {
        return path.to_owned();
    }
    let Some(sep) = separator.chars().next() else {
        return path.to_owned();
    };
    let mut out = String::with_capacity(path.len());
    for ch in path.chars() {
        if ch == sep && out.ends_with(sep) {
            continue;
        }
        out.push(ch);
    }
    out
}

fn relative_entry_path(archive: &FileHandle, current_path: &str, separator: &str) -> String {
    let archive_path = collapse_separators(archive.url().path(), separator);
    let current = collapse_separators(current_path, separator);
    let relative = current.strip_prefix(&archive_path).unwrap_or(&current);
    remove_leading_separator_with(relative, separator).to_owned()
}

fn filename_variation(filename: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let millis =
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_millis());
    let suffix = format!("_{millis}{}", COUNTER.fetch_add(1, Ordering::Relaxed) % 10_000);
    filename.rfind('.').map_or_else(
        || format!("{filename}{suffix}"),
        |position| format!("{}{suffix}{}", &filename[..position], &filename[position..]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::Credentials;
    use crate::file::{DummyFile, File};
    use crate::test_support::{CountingFile, TestProvider};
    use std::sync::atomic::AtomicUsize;

    #[derive(Debug, Default)]
    struct TestCredentials {
        calls: AtomicUsize,
    }

    impl CredentialStore for TestCredentials {
        fn authenticate(&self, file_url: &mut FileUrl) {
            self.calls.fetch_add(1, Ordering::Relaxed);
            file_url.set_credentials(Some(Credentials::new("saved-user", "saved-pass")));
            file_url.set_property("authprop", Some("yes"));
        }
    }

    fn registry_with_providers() -> (SchemeRegistry, Arc<TestProvider>) {
        let mut registry = SchemeRegistry::with_builtin_handlers("/home/fixture");
        let provider = Arc::new(TestProvider::new());
        registry.register_protocol("ftp", provider.clone());
        registry.register_protocol("http", provider.clone());
        registry.register_protocol("nfs", provider.clone());
        (registry, provider)
    }

    fn parse(registry: &SchemeRegistry, location: &str) -> FileUrl {
        FileUrl::parse(location, registry).expect("parse url")
    }

    #[test]
    fn register_protocol__case_insensitive__stores_lowercase_and_returns_previous() {
        let mut registry = SchemeRegistry::new();
        let first = Arc::new(TestProvider::new());
        let second = Arc::new(TestProvider::new());
        assert!(registry.register_protocol("FTP", first.clone()).is_none());
        assert!(registry.is_registered_protocol("ftp"));
        assert!(registry.is_registered_protocol("FTP"));
        assert!(Arc::ptr_eq(
            &registry.protocol_provider("FtP").expect("provider"),
            &(first.clone() as Arc<dyn ProtocolProvider>)
        ));
        assert_eq!(registry.protocols().collect::<Vec<_>>(), vec!["ftp"]);
        let previous = registry.register_protocol("ftp", second.clone()).expect("previous");
        assert!(Arc::ptr_eq(&previous, &(first as Arc<dyn ProtocolProvider>)));
        assert!(Arc::ptr_eq(
            &registry.protocol_provider("ftp").expect("provider"),
            &(second as Arc<dyn ProtocolProvider>)
        ));
    }

    #[test]
    fn unregister_protocol__existing_and_missing__returns_previous_or_none() {
        let mut registry = SchemeRegistry::new();
        let provider = Arc::new(TestProvider::new());
        registry.register_protocol("ftp", provider.clone());
        let removed = registry.unregister_protocol("FTP").expect("removed");
        assert!(Arc::ptr_eq(&removed, &(provider as Arc<dyn ProtocolProvider>)));
        assert!(!registry.is_registered_protocol("ftp"));
        assert!(registry.unregister_protocol("ftp").is_none());
        assert_eq!(registry.protocols().count(), 0);
    }

    #[test]
    fn set_default_authenticator__stores_and_clears() {
        let mut registry = SchemeRegistry::new();
        assert!(registry.default_authenticator().is_none());
        let store = Arc::new(TestCredentials::default());
        registry.set_default_authenticator(Some(store.clone()));
        assert!(Arc::ptr_eq(
            registry.default_authenticator().expect("authenticator"),
            &(store as Arc<dyn CredentialStore>)
        ));
        registry.set_default_authenticator(None);
        assert!(registry.default_authenticator().is_none());
    }

    #[test]
    fn get_file__registered_protocol__calls_provider_with_cloned_url() {
        let (registry, provider) = registry_with_providers();
        let url = parse(&registry, "nfs://host/dir/file");
        let file = registry.get_file(&url).expect("get file");
        assert_eq!(file.url().scheme(), "nfs");
        assert_eq!(file.url().host(), Some("host"));
        assert_eq!(provider.calls(), 1);
    }

    #[test]
    fn get_file__unknown_protocol__returns_unsupported_protocol() {
        let registry = SchemeRegistry::with_builtin_handlers("/home/fixture");
        let url = parse(&registry, "nosuch://host/path");
        let error = registry.get_file(&url).expect_err("error");
        assert!(matches!(&error, FileError::UnsupportedProtocol(scheme) if scheme == "nosuch"));
        assert_eq!(error.to_string(), "Unsupported file protocol: nosuch");
    }

    #[test]
    fn get_file_with__authenticator_applied_for_authenticated_schemes__skips_local_and_no_auth() {
        let (mut registry, _provider) = registry_with_providers();
        let store = Arc::new(TestCredentials::default());
        registry.set_default_authenticator(Some(store.clone()));

        let ftp = registry.get_file(&parse(&registry, "ftp://host/required")).expect("ftp");
        assert_eq!(ftp.url().login(), Some("saved-user"));
        assert_eq!(ftp.url().password(), Some("saved-pass"));
        assert_eq!(ftp.url().property("authprop"), Some("yes"));
        assert_eq!(store.calls.load(Ordering::Relaxed), 1);

        let http = registry.get_file(&parse(&registry, "http://host/optional")).expect("http");
        assert_eq!(http.url().login(), Some("saved-user"));
        assert_eq!(store.calls.load(Ordering::Relaxed), 2);

        let nfs = registry.get_file(&parse(&registry, "nfs://host/noauth")).expect("nfs");
        assert_eq!(nfs.url().login(), None);
        assert_eq!(store.calls.load(Ordering::Relaxed), 2);

        let existing =
            registry.get_file(&parse(&registry, "ftp://given:pw@host/existing")).expect("existing");
        assert_eq!(existing.url().login(), Some("given"));
        assert_eq!(existing.url().password(), Some("pw"));
        assert_eq!(store.calls.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn get_file_with__explicit_authenticator_override__none_disables_auth() {
        let (mut registry, _provider) = registry_with_providers();
        let store = Arc::new(TestCredentials::default());
        registry.set_default_authenticator(Some(store.clone()));
        let url = parse(&registry, "ftp://host/path");
        let file = registry.get_file_with(&url, None, None).expect("file");
        assert_eq!(file.url().login(), None);
        assert_eq!(store.calls.load(Ordering::Relaxed), 0);

        let custom = TestCredentials::default();
        let file = registry.get_file_with(&url, None, Some(&custom)).expect("file");
        assert_eq!(file.url().login(), Some("saved-user"));
        assert_eq!(custom.calls.load(Ordering::Relaxed), 1);
        assert_eq!(store.calls.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn get_file_with__local_file_scheme__skips_authentication() {
        use crate::credentials::AuthenticationType;
        use crate::path_canonizer::DefaultPathCanonizer;
        use crate::scheme::{DefaultSchemeHandler, DefaultSchemeParser};

        let mut registry = SchemeRegistry::new();
        registry.register(
            protocol::FILE,
            Arc::new(DefaultSchemeHandler::with_settings(
                Arc::new(DefaultSchemeParser::with_canonizer(
                    Arc::new(DefaultPathCanonizer::new("/", None)),
                    false,
                )),
                -1,
                "/",
                AuthenticationType::AuthenticationRequired,
                None,
            )),
        );
        let provider = Arc::new(TestProvider::new());
        registry.register_protocol(protocol::FILE, provider.clone());
        let store = Arc::new(TestCredentials::default());
        registry.set_default_authenticator(Some(store.clone()));

        let url = parse(&registry, "file:///tmp/factory-local");
        let file = registry.get_file(&url).expect("file");
        assert_eq!(file.url().login(), None);
        assert_eq!(store.calls.load(Ordering::Relaxed), 0);
        assert_eq!(provider.calls(), 1);
    }

    #[test]
    fn get_file_with_parent__sets_parent_on_resolved_file() {
        let (registry, _provider) = registry_with_providers();
        let parent =
            FileHandle::new(Arc::new(DummyFile::new(parse(&registry, "ftp://host/parent"))));
        let url = parse(&registry, "ftp://host/child");
        let file = registry.get_file_with_parent(&url, Some(&parent)).expect("file");
        assert_eq!(file.parent().map(|handle| handle.url().clone()), Some(parent.url().clone()));
    }

    #[test]
    fn get_file_from_location__parses_and_resolves() {
        let (registry, _provider) = registry_with_providers();
        let file = registry.get_file_from_location("ftp://host/dir/file").expect("file");
        assert_eq!(file.url().path(), "/dir/file");
        let error = registry.get_file_from_location("relative").expect_err("error");
        assert!(matches!(error, FileError::Url(_)));
    }

    #[test]
    fn get_temporary_folder_and_file__resolves_through_file_provider() {
        let mut registry = SchemeRegistry::with_builtin_handlers("/home/fixture");
        registry.register_protocol(protocol::FILE, Arc::new(TestProvider::new()));

        let folder = registry.get_temporary_folder().expect("temp folder");
        assert_eq!(folder.url().scheme(), protocol::FILE);
        assert_eq!(folder.url().path(), std::env::temp_dir().to_string_lossy());

        let default_file = registry.get_temporary_file(None).expect("temp file");
        assert_eq!(default_file.url().filename(), Some("temp"));
        assert_eq!(
            default_file.parent().map(|parent| parent.url().path().to_owned()),
            Some(std::env::temp_dir().to_string_lossy().into_owned())
        );

        let empty_file = registry.get_temporary_file(Some("")).expect("empty temp file");
        assert_eq!(empty_file.url().filename(), Some("temp"));

        let named = registry.get_temporary_file(Some("report.txt")).expect("named temp");
        assert_eq!(named.url().filename(), Some("report.txt"));
        assert_eq!(named.extension(), Some("txt"));
    }

    #[test]
    fn get_temporary_file__existing_name__appends_suffix_before_extension() {
        let mut registry = SchemeRegistry::with_builtin_handlers("/home/fixture");
        let provider = Arc::new(TestProvider::new());
        provider.set_exists(true);
        registry.register_protocol(protocol::FILE, provider);

        let existing = registry.get_temporary_file(Some("report.txt")).expect("temp file");
        let name = existing.url().filename().expect("filename");
        assert!(name.starts_with("report_"));
        assert_eq!(existing.extension(), Some("txt"));
        assert_ne!(name, "report.txt");

        let plain = registry.get_temporary_file(Some("report")).expect("plain temp file");
        let plain_name = plain.url().filename().expect("filename");
        assert!(plain_name.starts_with("report_"));
        assert!(!plain_name.contains('.'));
    }

    #[test]
    fn filename_variation__keeps_extension_and_prefix() {
        let dotted = filename_variation("report.txt");
        assert!(dotted.starts_with("report_"));
        assert_eq!(
            std::path::Path::new(&dotted).extension().and_then(|ext| ext.to_str()),
            Some("txt")
        );
        let hidden = filename_variation(".hidden");
        assert!(hidden.starts_with('_'));
        assert!(hidden.ends_with(".hidden"));
        let plain = filename_variation("report");
        assert!(plain.starts_with("report_"));
        assert!(!plain.contains('.'));
        assert_ne!(filename_variation("report.txt"), filename_variation("report.txt"));
    }

    struct MockArchiveResolver;

    impl ArchiveResolver for MockArchiveResolver {
        fn is_archive_filename(&self, filename: &str) -> bool {
            std::path::Path::new(filename)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
        }

        fn wrap_archive(&self, file: FileHandle) -> Result<FileHandle, FileError> {
            Ok(FileHandle::new(Arc::new(
                CountingFile::new(file.url().clone(), true).with_archive(true),
            )))
        }

        fn archive_entry_file(
            &self,
            archive: &FileHandle,
            entry_path: &str,
        ) -> Result<Option<FileHandle>, FileError> {
            if entry_path == "missing.zip" {
                return Ok(None);
            }
            let mut url = archive.url().clone();
            url.set_path(&format!("{}/{}", archive.url().path(), entry_path));
            let is_archive = std::path::Path::new(entry_path)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"));
            Ok(Some(FileHandle::new(Arc::new(
                CountingFile::new(url, true).with_archive(is_archive),
            ))))
        }
    }

    #[test]
    fn archive_resolver__nested_paths_and_missing_entry__resolve_like_java() {
        let (mut registry, provider) = registry_with_providers();
        provider.set_exists(true);
        assert!(registry.archive_resolver().is_none());
        let resolver = Arc::new(MockArchiveResolver);
        registry.set_archive_resolver(Some(resolver));
        assert!(registry.archive_resolver().is_some());

        let archive =
            registry.get_file_from_location("ftp://host/dir/sample.zip").expect("archive");
        assert!(archive.is_archive());

        let entry =
            registry.get_file_from_location("ftp://host/dir/sample.zip/plain.txt").expect("entry");
        assert_eq!(entry.url().path(), "/dir/sample.zip/plain.txt");
        assert!(!entry.is_archive());

        let nested = registry
            .get_file_from_location("ftp://host/dir/sample.zip/inner.zip/deep.txt")
            .expect("nested");
        assert_eq!(nested.url().path(), "/dir/sample.zip/inner.zip/deep.txt");
        assert!(!nested.is_archive());

        let nested_archive = registry
            .get_file_from_location("ftp://host/dir/sample.zip/inner.zip")
            .expect("nested archive");
        assert!(nested_archive.is_archive());

        let skipped = registry
            .get_file_from_location("ftp://host/dir/sample.zip/skip.zip/foo.txt")
            .expect("non-archive entry");
        assert_eq!(skipped.url().path(), "/dir/sample.zip/skip.zip/foo.txt");

        let missing = registry.get_file_from_location("ftp://host/dir/sample.zip/missing.zip");
        assert!(missing.is_err());

        let missing_nested = registry
            .get_file_from_location("ftp://host/dir/sample.zip/missing.zip/foo.txt")
            .expect("final entry");
        assert_eq!(missing_nested.url().path(), "/dir/sample.zip/missing.zip/foo.txt");

        let (mut registry, _provider) = registry_with_providers();
        let provider = Arc::new(TestProvider::new());
        provider.set_exists(true);
        registry.register_protocol("ftp", provider);
        registry.set_archive_resolver(Some(Arc::new(MockArchiveResolver)));
        let first = registry
            .get_file_from_location("ftp://host/dir/sample.zip/inner.zip")
            .expect("archive");
        assert!(first.is_archive());
        let entry_after_archive =
            registry.get_file_from_location("ftp://host/dir/sample.zip/plain.txt").expect("entry");
        assert!(!entry_after_archive.is_archive());
        assert!(registry.set_archive_resolver(None).is_some());
        assert!(registry.archive_resolver().is_none());
    }

    #[test]
    fn test_support__counting_file_defaults__are_usable() {
        // Проверяет, что тестовый файл для фабрики/прокси создаётся и хранит URL.
        let registry = SchemeRegistry::with_builtin_handlers("/home/fixture");
        let url = parse(&registry, "ftp://host/dir/file");
        let file = CountingFile::new(url.clone(), false);
        assert_eq!(file.url(), &url);
    }
}
