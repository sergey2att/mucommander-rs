//! Абстракция архива, провайдер формата и реестр форматов.
//!
//! [`Archive`] — потоковый интерфейс чтения архива: перечисление записей
//! итератором ([`ArchiveEntryIterator`]) и открытие содержимого записи
//! потоком ([`Archive::open_entry`]); содержимое архива никогда не читается
//! целиком. [`ArchiveFormatProvider`] создаёт [`Archive`] для файла VFS,
//! [`ArchiveRegistry`] сопоставляет расширения имён файлов провайдерам и
//! реализует [`mc_vfs::ArchiveResolver`] для оборачивания путей в
//! `FileFactory` (бэклог #42).
//!
//! Глобального статического реестра нет: экземпляр [`ArchiveRegistry`]
//! создаётся вызывающим кодом (как [`mc_vfs::SchemeRegistry`]).

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;

use mc_io::RandomAccessRead;
use mc_vfs::{ArchiveResolver, FileError, FileHandle};

use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::iterator::ArchiveEntryIterator;
use crate::vfs::ArchiveFile;

/// Опции открытия архива.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenOptions {
    password: Option<String>,
}

impl OpenOptions {
    /// Опции без пароля.
    #[must_use]
    pub const fn new() -> Self {
        Self { password: None }
    }

    /// Опции с паролем (пустая строка эквивалентна отсутствию пароля).
    #[must_use]
    pub fn with_password(mut self, password: impl Into<String>) -> Self {
        let password = password.into();
        self.password = if password.is_empty() { None } else { Some(password) };
        self
    }

    /// Пароль архива, если задан.
    #[must_use]
    pub fn password(&self) -> Option<&str> {
        self.password.as_deref()
    }
}

/// Открытый архив (абстракция `AbstractArchiveFile`/`ArchiveEntryIterator`).
///
/// Методы принимают `&self`: реализации могут открывать независимые потоки
/// для каждой записи (zip) или переоткрывать архив (tar). Итератор записей
/// ленивый — записи перечисляются по мере вызова
/// [`ArchiveEntryIterator::next_entry`], содержимое записей читается только
/// через [`Archive::open_entry`].
pub trait Archive: Send + Sync {
    /// Возвращает ленивый итератор всех записей архива в естественном порядке
    /// (`getEntryIterator`).
    ///
    /// # Errors
    ///
    /// Ошибка чтения/разбора архива.
    fn entries(&self) -> Result<Box<dyn ArchiveEntryIterator>, ArchiveError>;

    /// Открывает поток содержимого записи (`getEntryInputStream`).
    ///
    /// # Errors
    ///
    /// Ошибка поиска/чтения записи.
    fn open_entry(&self, entry: &ArchiveEntry) -> Result<Box<dyn Read + Send>, ArchiveError>;

    /// Можно ли изменять архив (`AbstractRWArchiveFile.isWritable`): по
    /// умолчанию архив только для чтения.
    fn is_writable(&self) -> bool {
        false
    }

    /// Сбрасывает внутренний кэш разбора (вызывается после изменения файла
    /// архива); по умолчанию ничего не делает.
    fn invalidate(&self) {}

    /// Содержимое пустого архива для `mkfile` (`ZipArchiveFile.EMPTY_ZIP_BYTES`);
    /// `None` — формат не поддерживает создание пустого архива.
    fn empty_archive_bytes(&self) -> Option<&'static [u8]> {
        None
    }

    /// Добавляет запись (порт `AbstractRWArchiveFile.addEntry`); содержимое
    /// читается из `content` потоково.
    ///
    /// # Errors
    ///
    /// [`ArchiveError::Io`] с `Unsupported`, если архив только для чтения.
    fn add_entry(
        &self,
        _entry: &ArchiveEntry,
        _content: &mut dyn Read,
    ) -> Result<(), ArchiveError> {
        Err(read_only_archive_error())
    }

    /// Заменяет запись с тем же путём или добавляет новую
    /// (`RWArchiveEntryFile.getOutputStream`: удалить существующую и
    /// добавить); по умолчанию — `delete_entry` + `add_entry`.
    ///
    /// # Errors
    ///
    /// Ошибка удаления/добавления.
    fn replace_entry(
        &self,
        entry: &ArchiveEntry,
        content: &mut dyn Read,
    ) -> Result<(), ArchiveError> {
        self.delete_entry(entry.path())?;
        self.add_entry(entry, content)
    }

    /// Удаляет запись по пути (`AbstractRWArchiveFile.deleteEntry`).
    ///
    /// # Errors
    ///
    /// [`ArchiveError::Io`] с `Unsupported`, если архив только для чтения.
    fn delete_entry(&self, _entry_path: &str) -> Result<(), ArchiveError> {
        Err(read_only_archive_error())
    }

    /// Обновляет атрибуты записи (`AbstractRWArchiveFile.updateEntry`).
    ///
    /// # Errors
    ///
    /// [`ArchiveError::Io`] с `Unsupported`, если архив только для чтения.
    fn update_entry(&self, _entry: &ArchiveEntry) -> Result<(), ArchiveError> {
        Err(read_only_archive_error())
    }

    /// Уплотняет архив (`AbstractRWArchiveFile.optimizeArchive`).
    ///
    /// # Errors
    ///
    /// [`ArchiveError::Io`] с `Unsupported`, если архив только для чтения.
    fn optimize(&self) -> Result<(), ArchiveError> {
        Err(read_only_archive_error())
    }
}

/// Адаптер потока VFS с произвольным доступом (`RandomAccessRead`) под
/// `std::io::Read + Seek` — нужен крейтам, читающим архив через `Seek`
/// (`zip`, `sevenz-rust2`, `unrar-rs`).
pub(crate) struct SeekableRandomAccess {
    inner: Box<dyn RandomAccessRead + Send>,
}

impl SeekableRandomAccess {
    /// Оборачивает поток VFS с произвольным доступом.
    pub(crate) fn new(inner: Box<dyn RandomAccessRead + Send>) -> Self {
        Self { inner }
    }
}

impl Read for SeekableRandomAccess {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Seek for SeekableRandomAccess {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let target = match position {
            SeekFrom::Start(offset) => offset,
            SeekFrom::Current(delta) => seek_target(self.inner.get_offset()?, delta)?,
            SeekFrom::End(delta) => seek_target(self.inner.get_length()?, delta)?,
        };
        self.inner.seek(target)?;
        Ok(target)
    }
}

/// Смещение `base + delta` без ухода в отрицательные значения.
pub(crate) fn seek_target(base: u64, delta: i64) -> io::Result<u64> {
    let target = i128::from(base) + i128::from(delta);
    u64::try_from(target)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "seek before start of file"))
}

/// Открывает поток VFS с произвольным доступом, преобразуя ошибки VFS.
pub(crate) fn open_random_access(
    file: &FileHandle,
) -> Result<Box<dyn RandomAccessRead + Send>, ArchiveError> {
    match file.random_access_input_stream() {
        Ok(stream) => Ok(stream),
        Err(FileError::Io(error)) => Err(ArchiveError::Io(error)),
        Err(other) => Err(ArchiveError::Io(io::Error::other(other))),
    }
}

fn read_only_archive_error() -> ArchiveError {
    ArchiveError::Io(io::Error::new(io::ErrorKind::Unsupported, "archive is read-only"))
}

/// Провайдер формата архива (`ArchiveFormatProvider` Java-оригинала).
///
/// Создаёт [`Archive`] для файла VFS и сообщает имя формата и расширения
/// файлов, как `getFile`/`getExtensions`.
pub trait ArchiveFormatProvider: Send + Sync {
    /// Имя формата (например, `"zip"`, `"tar"`).
    fn name(&self) -> &str;

    /// Расширения имён файлов с ведущей точкой (`.zip`, …), сравнение без
    /// учёта регистра.
    fn extensions(&self) -> &[&str];

    /// Открывает архив на файле `file`.
    ///
    /// # Errors
    ///
    /// Ошибка формата или ввода-вывода.
    fn open(
        &self,
        file: FileHandle,
        options: &OpenOptions,
    ) -> Result<Box<dyn Archive>, ArchiveError>;
}

struct RegisteredFormat {
    name: String,
    provider: Arc<dyn ArchiveFormatProvider>,
}

/// Реестр форматов архивов (аналог статического реестра
/// `FileFactory.registerArchiveFormat`/`getArchiveFormatProvider`).
///
/// Провайдеры перебираются в порядке регистрации; первый подходящий по
/// расширению имени возвращается (как в Java). Имя формата сравнивается без
/// учёта регистра; повторная регистрация заменяет провайдера с тем же именем
/// на месте.
#[derive(Default)]
pub struct ArchiveRegistry {
    formats: Vec<RegisteredFormat>,
}

impl ArchiveRegistry {
    /// Создаёт пустой реестр.
    #[must_use]
    pub const fn new() -> Self {
        Self { formats: Vec::new() }
    }

    /// Реестр со встроенными провайдерами этапов 5.2–5.4: `zip`, `tar`,
    /// `gzip`, `bzip2`, `xz`, `iso`, `ar`, `cpio`, `rpm`, `lst` (порядок
    /// регистрации — как у форматов оригинала; `.tar.gz`/`.tgz` и др.
    /// обслуживает провайдер сжатия, вложенный `.tar` открывается при обходе
    /// записи).
    #[must_use]
    pub fn with_builtin_providers() -> Self {
        let mut registry = Self::new();
        registry.register(Arc::new(crate::zip::ZipFormatProvider));
        registry.register(Arc::new(crate::tar::TarFormatProvider));
        registry.register(Arc::new(crate::compressed::GzipFormatProvider));
        registry.register(Arc::new(crate::compressed::Bzip2FormatProvider));
        registry.register(Arc::new(crate::compressed::XzFormatProvider));
        registry.register(Arc::new(crate::iso::IsoFormatProvider));
        registry.register(Arc::new(crate::ar::ArFormatProvider));
        registry.register(Arc::new(crate::cpio::CpioFormatProvider));
        registry.register(Arc::new(crate::rpm::RpmFormatProvider));
        registry.register(Arc::new(crate::lst::LstFormatProvider));
        registry.register(Arc::new(crate::sevenz::SevenZipFormatProvider));
        registry.register(Arc::new(crate::rar::RarFormatProvider));
        registry
    }

    /// Регистрирует провайдер, заменяя прежний с тем же именем
    /// (`registerArchiveFormat`). Возвращает заменённый провайдер.
    pub fn register(
        &mut self,
        provider: Arc<dyn ArchiveFormatProvider>,
    ) -> Option<Arc<dyn ArchiveFormatProvider>> {
        let key = provider.name().to_lowercase();
        if let Some(index) =
            self.formats.iter().position(|format| format.name.eq_ignore_ascii_case(&key))
        {
            let previous = std::mem::replace(&mut self.formats[index].provider, provider);
            return Some(previous);
        }
        self.formats.push(RegisteredFormat { name: key, provider });
        None
    }

    /// Удаляет провайдер по имени формата (`unregisterArchiveFormat`).
    pub fn unregister(&mut self, name: &str) -> Option<Arc<dyn ArchiveFormatProvider>> {
        let key = name.to_lowercase();
        let index =
            self.formats.iter().position(|format| format.name.eq_ignore_ascii_case(&key))?;
        Some(self.formats.remove(index).provider)
    }

    /// Провайдер формата по имени (без учёта регистра).
    #[must_use]
    pub fn provider(&self, name: &str) -> Option<Arc<dyn ArchiveFormatProvider>> {
        let key = name.to_lowercase();
        self.formats
            .iter()
            .find(|format| format.name.eq_ignore_ascii_case(&key))
            .map(|format| Arc::clone(&format.provider))
    }

    /// Имена зарегистрированных форматов в порядке регистрации.
    pub fn format_names(&self) -> impl Iterator<Item = &str> {
        self.formats.iter().map(|format| format.name.as_str())
    }

    /// Находит первый провайдер, чьё расширение подходит к имени файла
    /// (`FileFactory.getArchiveFormatProvider`).
    #[must_use]
    pub fn provider_for_filename(&self, filename: &str) -> Option<Arc<dyn ArchiveFormatProvider>> {
        if !filename.contains('.') {
            return None;
        }
        let lower = filename.to_lowercase();
        self.formats
            .iter()
            .find(|format| {
                format
                    .provider
                    .extensions()
                    .iter()
                    .any(|extension| lower.ends_with(&extension.to_lowercase()))
            })
            .map(|format| Arc::clone(&format.provider))
    }

    /// Является ли имя файла именем архива известного формата
    /// (`FileFactory.isArchiveFilename`).
    #[must_use]
    pub fn is_archive_filename(&self, filename: &str) -> bool {
        self.provider_for_filename(filename).is_some()
    }

    /// Открывает архив по провайдеру, выбранному по имени файла.
    ///
    /// # Errors
    ///
    /// [`ArchiveError::UnknownFormat`] или ошибка провайдера.
    pub fn open(
        &self,
        file: &FileHandle,
        options: &OpenOptions,
    ) -> Result<Box<dyn Archive>, ArchiveError> {
        let provider = self
            .provider_for_filename(file.name())
            .ok_or_else(|| ArchiveError::UnknownFormat(file.name().to_owned()))?;
        provider.open(file.clone(), options)
    }

    /// Оборачивает файл в [`ArchiveFile`], если имя подходит под
    /// зарегистрированный формат и файл существует и не является каталогом;
    /// иначе возвращает исходный файл (`FileFactory.wrapArchive`).
    ///
    /// Отличие от Java: обёртка создаётся только для существующего
    /// обычного файла — несуществующий/каталог с расширением архива остаётся
    /// обычным файлом (в Java обёртка создаётся лениво и ведёт себя как
    /// обычный файл, пока не станет архивом).
    ///
    /// # Errors
    ///
    /// Ошибка провайдера при открытии существующего файла.
    pub fn wrap_archive(
        &self,
        file: FileHandle,
        options: &OpenOptions,
    ) -> Result<FileHandle, ArchiveError> {
        if !self.is_archive_filename(file.name()) || !file.exists() || file.is_directory() {
            return Ok(file);
        }
        let archive = self.open(&file, options)?;
        Ok(FileHandle::new(Arc::new(ArchiveFile::new(file, archive))))
    }
}

impl From<ArchiveError> for FileError {
    fn from(error: ArchiveError) -> Self {
        Self::Io(io::Error::other(error))
    }
}

impl ArchiveResolver for ArchiveRegistry {
    fn is_archive_filename(&self, filename: &str) -> bool {
        Self::is_archive_filename(self, filename)
    }

    fn wrap_archive(&self, file: FileHandle) -> Result<FileHandle, FileError> {
        Ok(Self::wrap_archive(self, file, &OpenOptions::new())?)
    }

    fn archive_entry_file(
        &self,
        archive: &FileHandle,
        entry_path: &str,
    ) -> Result<Option<FileHandle>, FileError> {
        let Some(archive_handle) = archive.ancestor_of::<ArchiveFile>() else {
            return Ok(None);
        };
        let Some(archive_ref) = archive_handle.as_any().downcast_ref::<ArchiveFile>() else {
            return Ok(None);
        };
        let entry_file = archive_ref.entry_file(entry_path)?;
        let wrapped = Self::wrap_archive(self, entry_file, &OpenOptions::new())?;
        Ok(Some(wrapped))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::ArchiveEntry;
    use crate::test_support::TestArchive;
    use mc_testkit::TempDir;
    use mc_vfs::{ArchiveResolver, SchemeRegistry};
    use mc_vfs_local::{LocalFile, LocalProtocolProvider};
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Debug)]
    struct TestProvider {
        name: &'static str,
        extensions: &'static [&'static str],
        archive: TestArchive,
        fail: bool,
        opens: AtomicUsize,
    }

    impl TestProvider {
        fn new(
            name: &'static str,
            extensions: &'static [&'static str],
            archive: TestArchive,
        ) -> Self {
            Self { name, extensions, archive, fail: false, opens: AtomicUsize::new(0) }
        }

        fn failing(name: &'static str, extensions: &'static [&'static str]) -> Self {
            Self {
                name,
                extensions,
                archive: TestArchive::new(),
                fail: true,
                opens: AtomicUsize::new(0),
            }
        }
    }

    impl ArchiveFormatProvider for TestProvider {
        fn name(&self) -> &str {
            self.name
        }

        fn extensions(&self) -> &[&str] {
            self.extensions
        }

        fn open(
            &self,
            _file: FileHandle,
            _options: &OpenOptions,
        ) -> Result<Box<dyn Archive>, ArchiveError> {
            self.opens.fetch_add(1, Ordering::Relaxed);
            if self.fail {
                return Err(io::Error::other("open failed").into());
            }
            Ok(Box::new(self.archive.clone()))
        }
    }

    fn local_handle(path: &Path) -> FileHandle {
        let location = path.to_str().expect("utf-8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
    }

    fn sample_archive() -> TestArchive {
        TestArchive::new()
            .entry(ArchiveEntry::new("dir/", true, 0, 0, true))
            .entry(ArchiveEntry::new("dir/hello.txt", false, 0, 5, true))
            .content("dir/hello.txt", b"hello")
    }

    fn registry_with_zip() -> ArchiveRegistry {
        let mut registry = ArchiveRegistry::new();
        registry.register(Arc::new(TestProvider::new("zip", &[".zip"], sample_archive())));
        registry
    }

    fn temp_zip_file(content: &[u8]) -> (TempDir, FileHandle) {
        let temp = TempDir::new("archive-registry").expect("temp");
        let path = temp.path().join("sample.zip");
        fs::write(&path, content).expect("write zip");
        let handle = local_handle(&path);
        (temp, handle)
    }

    #[test]
    fn archive_defaults__read_only_operations__return_errors_and_false() {
        let archive = TestArchive::new();
        assert!(!archive.is_writable());
        archive.invalidate();
        assert_eq!(archive.empty_archive_bytes(), None);
        let entry = ArchiveEntry::new("a", false, 0, 0, true);
        assert!(archive.add_entry(&entry, &mut io::empty()).is_err());
        assert!(archive.replace_entry(&entry, &mut io::empty()).is_err());
        assert!(archive.delete_entry("a").is_err());
        assert!(archive.update_entry(&entry).is_err());
        assert!(archive.optimize().is_err());
    }

    #[test]
    fn open_options__password__normalizes_empty_and_exposes() {
        let options = OpenOptions::new();
        assert_eq!(options.password(), None);
        let options = options.with_password("secret");
        assert_eq!(options.password(), Some("secret"));
        let empty = OpenOptions::default().with_password("");
        assert_eq!(empty.password(), None);
    }

    #[test]
    fn register__replace_unregister_and_names__preserve_order() {
        let mut registry = ArchiveRegistry::new();
        let zip = Arc::new(TestProvider::new("zip", &[".zip"], TestArchive::new()));
        let tar = Arc::new(TestProvider::new("Tar", &[".tar"], TestArchive::new()));
        assert!(registry.register(zip).is_none());
        assert!(registry.register(tar).is_none());
        assert_eq!(registry.format_names().collect::<Vec<_>>(), vec!["zip", "tar"]);
        assert!(registry.provider("ZIP").is_some());
        assert!(registry.provider("missing").is_none());
        let replacement = Arc::new(TestProvider::new("zip", &[".jar"], TestArchive::new()));
        let previous = registry.register(replacement).expect("previous");
        assert_eq!(previous.name(), "zip");
        assert_eq!(registry.format_names().collect::<Vec<_>>(), vec!["zip", "tar"]);
        let removed = registry.unregister("TAR").expect("removed");
        assert_eq!(removed.name(), "Tar");
        assert!(registry.unregister("tar").is_none());
    }

    #[test]
    fn provider_for_filename__extensions_case_insensitive_and_first_match() {
        let mut registry = ArchiveRegistry::new();
        registry.register(Arc::new(TestProvider::new("first", &[".gz"], TestArchive::new())));
        registry.register(Arc::new(TestProvider::new("second", &[".tar.gz"], TestArchive::new())));
        assert_eq!(
            registry.provider_for_filename("archive.TAR.GZ").expect("match").name(),
            "first"
        );
        assert!(registry.provider_for_filename("archive.zip").is_none());
        assert!(registry.provider_for_filename("README").is_none());
        assert!(registry.provider_for_filename("file.").is_none());
        assert!(registry.is_archive_filename("x.GZ"));
        assert!(!registry.is_archive_filename("x.txt"));
    }

    #[test]
    fn open__known_and_unknown__returns_archive_or_error() {
        let registry = registry_with_zip();
        let (_temp, file) = temp_zip_file(b"bytes");
        let archive = registry.open(&file, &OpenOptions::new()).expect("open");
        let mut iterator = archive.entries().expect("entries");
        let first = iterator.next_entry().expect("next").expect("entry");
        assert_eq!(first.path(), "dir/");
        let entry = iterator.next_entry().expect("next").expect("entry");
        let mut content = String::new();
        archive.open_entry(&entry).expect("stream").read_to_string(&mut content).expect("read");
        assert_eq!(content, "hello");

        let missing = ArchiveRegistry::new();
        let error = missing.open(&file, &OpenOptions::new()).err().expect("unknown");
        assert!(matches!(error, ArchiveError::UnknownFormat(name) if name == "sample.zip"));
    }

    #[test]
    fn archive_resolver__provider_failure_and_default_registry__map_error() {
        let mut registry = ArchiveRegistry::default();
        registry.register(Arc::new(TestProvider::failing("broken", &[".broken"])));
        let temp = TempDir::new("archive-resolver-fail").expect("temp");
        let path = temp.path().join("a.broken");
        fs::write(&path, b"x").expect("write");
        let resolver: Arc<dyn ArchiveResolver> = Arc::new(registry);
        let error = resolver.wrap_archive(local_handle(&path)).expect_err("error");
        assert!(matches!(error, FileError::Io(_)));
    }

    #[test]
    fn provider_open__failure__propagated() {
        let mut registry = ArchiveRegistry::new();
        registry.register(Arc::new(TestProvider::failing("broken", &[".broken"])));
        let temp = TempDir::new("archive-open-fail").expect("temp");
        let path = temp.path().join("a.broken");
        fs::write(&path, b"x").expect("write");
        let error = registry.open(&local_handle(&path), &OpenOptions::new()).err().expect("fail");
        assert!(matches!(error, ArchiveError::Io(_)));
    }

    #[test]
    fn wrap_archive__matching_nonexistent_directory_and_nonmatching__handled() {
        let registry = registry_with_zip();
        let temp = TempDir::new("archive-wrap").expect("temp");
        let missing = local_handle(&temp.path().join("missing.zip"));
        let wrapped = registry.wrap_archive(missing.clone(), &OpenOptions::new()).expect("missing");
        assert_eq!(wrapped.url(), missing.url());

        let dir_path = temp.path().join("dir.zip");
        fs::create_dir(&dir_path).expect("mkdir");
        let dir_handle = local_handle(&dir_path);
        let wrapped_dir =
            registry.wrap_archive(dir_handle.clone(), &OpenOptions::new()).expect("dir");
        assert_eq!(wrapped_dir.url(), dir_handle.url());

        let txt_path = temp.path().join("plain.txt");
        fs::write(&txt_path, b"x").expect("write");
        let txt = local_handle(&txt_path);
        let wrapped_txt = registry.wrap_archive(txt.clone(), &OpenOptions::new()).expect("txt");
        assert_eq!(wrapped_txt.url(), txt.url());

        let zip_path = temp.path().join("real.zip");
        fs::write(&zip_path, b"bytes").expect("write");
        let wrapped_zip =
            registry.wrap_archive(local_handle(&zip_path), &OpenOptions::new()).expect("zip");
        assert!(wrapped_zip.is_archive());
        assert_eq!(wrapped_zip.name(), "real.zip");
    }

    #[test]
    fn archive_resolver__methods_and_scheme_registry_integration() {
        let mut registry = ArchiveRegistry::new();
        registry.register(Arc::new(TestProvider::new("zip", &[".zip"], sample_archive())));
        let resolver: Arc<dyn ArchiveResolver> = Arc::new(registry);
        assert!(resolver.is_archive_filename("sample.zip"));
        assert!(!resolver.is_archive_filename("sample.tar"));

        let temp = TempDir::new("archive-resolver").expect("temp");
        let zip_path = temp.path().join("sample.zip");
        fs::write(&zip_path, b"bytes").expect("write");
        let zip_file = local_handle(&zip_path);
        let wrapped = resolver.wrap_archive(zip_file).expect("wrap");
        assert!(wrapped.is_archive());
        let entry =
            resolver.archive_entry_file(&wrapped, "dir/hello.txt").expect("entry").expect("some");
        assert_eq!(entry.name(), "hello.txt");
        assert_eq!(entry.parent_archive().expect("archive").url(), wrapped.url());
        assert_eq!(
            resolver.archive_entry_file(&zip_path_as_handle(&temp), "x").expect("none"),
            None
        );

        let mut scheme_registry = SchemeRegistry::with_builtin_handlers("");
        LocalProtocolProvider::register(&mut scheme_registry);
        scheme_registry.set_archive_resolver(Some(Arc::clone(&resolver)));
        assert!(scheme_registry.archive_resolver().is_some());
        let location = format!("{}/dir/hello.txt", zip_path.display());
        let file = scheme_registry.get_file_from_location(&location).expect("entry file");
        assert_eq!(file.name(), "hello.txt");
        assert_eq!(file.parent().expect("parent").name(), "dir");
        assert_eq!(file.parent_archive().expect("archive").name(), "sample.zip");
        let mut content = String::new();
        file.input_stream().expect("stream").read_to_string(&mut content).expect("read");
        assert_eq!(content, "hello");

        let plain_path = temp.path().join("plain.txt");
        fs::write(&plain_path, b"plain").expect("write");
        let plain = scheme_registry
            .get_file_from_location(&plain_path.display().to_string())
            .expect("plain");
        assert_eq!(plain.name(), "plain.txt");
        assert!(scheme_registry.set_archive_resolver(None).is_some());
        assert!(scheme_registry.archive_resolver().is_none());
    }

    fn zip_path_as_handle(temp: &TempDir) -> FileHandle {
        let path = temp.path().join("other.bin");
        fs::write(&path, b"x").expect("write");
        local_handle(&path)
    }
}
