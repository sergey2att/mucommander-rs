//! Прокси-файлы: [`ProxyFile`] и [`CachedFile`] (порт `ProxyFile.java` /
//! `CachedFile.java`).
//!
//! [`ProxyFile`] делегирует все методы [`File`] обёрнутому файлу. В Java
//! `ProxyFile` — абстрактный класс, который наследуют архивы и мониторы; в
//! Rust нет наследования, поэтому [`ProxyFile`] — конкретная обёртка, а
//! специализированные прокси реализуют [`File`] напрямую (как [`CachedFile`]).
//!
//! [`CachedFile`] лениво кэширует результаты геттеров (по одному разу, без
//! инвалидации — как в Java) с потокобезопасными `OnceLock`/`Mutex`;
//! `recurse_instances` оборачивает в `CachedFile` результаты `parent`, `root`,
//! `canonical_file`/`resolve_canonical` и `children`.
//!
//! Отличия от Java-оригинала:
//!
//! - оптимизация `CachedFile` через рефлексию `java.io.FileSystem` для
//!   локальных файлов не портирована: её заменит `LocalFile` (этап 4.5);
//! - `is_file_operation_supported` делегируется проксируемому файлу, а не
//!   выводится рефлексией по аннотациям переопределённых методов;
//! - `getCanonicalFile` реализован через общий [`FileHandle::canonical_file`]:
//!   кэшируются `canonical_path` и результат `resolve_canonical`;
//! - `getPermissions` кэшируется снимком [`SimpleFilePermissions`] (значение и
//!   маска), а не ссылкой на объект Java;
//! - ошибки `root`/`free_space`/`total_space`/`resolve_canonical` не кэшируются
//!   (в Java исключение тоже не заполняло кэш).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use mc_io::{RandomAccessRead, RandomAccessWrite};

use crate::error::FileError;
use crate::file::{File, FileHandle};
use crate::file_url::FileUrl;
use crate::permissions::{
    FilePermissions, PermissionAccess, PermissionBits, PermissionType, SimpleFilePermissions,
};
use crate::stat::FileStat;

/// Прокси-файл (`ProxyFile` Java-оригинала): делегирует все методы [`File`]
/// обёрнутому файлу.
#[derive(Debug)]
pub struct ProxyFile {
    file: FileHandle,
}

impl ProxyFile {
    /// Создаёт прокси вокруг `file` (`new ProxyFile(AbstractFile)`).
    #[must_use]
    pub const fn new(file: FileHandle) -> Self {
        Self { file }
    }

    /// Проксируемый файл (`getProxiedFile`).
    #[must_use]
    pub const fn proxied(&self) -> &FileHandle {
        &self.file
    }
}

impl File for ProxyFile {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn url(&self) -> &FileUrl {
        self.file.url()
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        self.file.resolve_url(url)
    }

    fn resolve_canonical(&self, canonical_location: &str) -> Result<FileHandle, FileError> {
        self.file.resolve_canonical(canonical_location)
    }

    fn proxied_file(&self) -> Option<FileHandle> {
        Some(self.file.clone())
    }

    fn parent_archive(&self) -> Option<FileHandle> {
        self.file.parent_archive()
    }

    fn name(&self) -> &str {
        self.file.name()
    }

    fn extension(&self) -> Option<&str> {
        self.file.extension()
    }

    fn base_name(&self) -> &str {
        self.file.base_name()
    }

    fn absolute_path(&self) -> String {
        self.file.absolute_path()
    }

    fn canonical_path(&self) -> String {
        self.file.canonical_path()
    }

    fn separator(&self) -> &str {
        self.file.separator()
    }

    fn is_hidden(&self) -> bool {
        self.file.is_hidden()
    }

    fn can_read(&self) -> bool {
        self.file.can_read()
    }

    fn root(&self) -> Result<FileHandle, FileError> {
        self.file.root()
    }

    fn is_root(&self) -> bool {
        self.file.is_root()
    }

    fn volume(&self) -> Result<FileHandle, FileError> {
        self.file.volume()
    }

    fn input_stream_at(&self, offset: u64) -> Result<Box<dyn Read + Send>, FileError> {
        self.file.input_stream_at(offset)
    }

    fn copy_stream(
        &self,
        input: &mut dyn Read,
        append: bool,
        length: Option<i64>,
    ) -> Result<u64, FileError> {
        self.file.copy_stream(input, append, length)
    }

    fn is_file_operation_supported(&self, operation: crate::file::FileOperation) -> bool {
        self.file.is_file_operation_supported(operation)
    }

    fn mkfile(&self) -> Result<(), FileError> {
        self.file.mkfile()
    }

    fn post_copy_hook(&self) {
        self.file.post_copy_hook();
    }

    fn supports_millisecond_timestamps(&self) -> bool {
        self.file.supports_millisecond_timestamps()
    }

    fn date(&self) -> i64 {
        self.file.date()
    }

    fn change_date(&self, last_modified_ms: i64) -> Result<(), FileError> {
        self.file.change_date(last_modified_ms)
    }

    fn size(&self) -> i64 {
        self.file.size()
    }

    fn parent(&self) -> Option<FileHandle> {
        self.file.parent()
    }

    fn set_parent(&self, parent: Option<FileHandle>) {
        self.file.set_parent(parent);
    }

    fn exists(&self) -> bool {
        self.file.exists()
    }

    fn owner(&self) -> Option<&str> {
        self.file.owner()
    }

    fn can_get_owner(&self) -> bool {
        self.file.can_get_owner()
    }

    fn group(&self) -> Option<&str> {
        self.file.group()
    }

    fn can_get_group(&self) -> bool {
        self.file.can_get_group()
    }

    fn permissions(&self) -> &dyn FilePermissions {
        self.file.permissions()
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        self.file.changeable_permissions()
    }

    fn change_permission(
        &self,
        access: PermissionAccess,
        permission: PermissionType,
        enabled: bool,
    ) -> Result<(), FileError> {
        self.file.change_permission(access, permission, enabled)
    }

    fn change_permissions(&self, permissions: i32) -> Result<(), FileError> {
        self.file.change_permissions(permissions)
    }

    fn permissions_string(&self) -> String {
        self.file.permissions_string()
    }

    fn is_directory(&self) -> bool {
        self.file.is_directory()
    }

    fn is_archive(&self) -> bool {
        self.file.is_archive()
    }

    fn is_symlink(&self) -> bool {
        self.file.is_symlink()
    }

    fn supports_symlinks(&self) -> bool {
        self.file.supports_symlinks()
    }

    fn read_link(&self) -> Result<PathBuf, FileError> {
        self.file.read_link()
    }

    fn create_symlink(&self, target: &Path) -> Result<(), FileError> {
        self.file.create_symlink(target)
    }

    fn is_system(&self) -> bool {
        self.file.is_system()
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        self.file.children()
    }

    fn children_with_stat(&self) -> Result<Vec<(FileHandle, FileStat)>, FileError> {
        self.file.children_with_stat()
    }

    fn mkdir(&self) -> Result<(), FileError> {
        self.file.mkdir()
    }

    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
        self.file.input_stream()
    }

    fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        self.file.output_stream()
    }

    fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        self.file.append_output_stream()
    }

    fn random_access_input_stream(&self) -> Result<Box<dyn RandomAccessRead + Send>, FileError> {
        self.file.random_access_input_stream()
    }

    fn random_access_output_stream(&self) -> Result<Box<dyn RandomAccessWrite + Send>, FileError> {
        self.file.random_access_output_stream()
    }

    fn delete(&self) -> Result<(), FileError> {
        self.file.delete()
    }

    fn rename_to(&self, dest: &FileHandle) -> Result<(), FileError> {
        self.file.rename_to(dest)
    }

    fn copy_file_fast(
        &self,
        dest: &FileHandle,
        options: &crate::ops::CopyOptions,
        monitor: &mut dyn crate::ops::CopyMonitor,
    ) -> Option<Result<crate::ops::CopyStats, FileError>> {
        self.file.copy_file_fast(dest, options, monitor)
    }

    fn copy_remotely_to(&self, dest: &FileHandle) -> Result<(), FileError> {
        self.file.copy_remotely_to(dest)
    }

    fn free_space(&self) -> Result<i64, FileError> {
        self.file.free_space()
    }

    fn total_space(&self) -> Result<i64, FileError> {
        self.file.total_space()
    }
}

/// Кэширующий прокси-файл (`CachedFile` Java-оригинала).
///
/// Значения геттеров запрашиваются лениво при первом обращении и затем не
/// меняются (как в Java). Методы изменения и потоки делегируются без кэша.
#[derive(Debug)]
pub struct CachedFile {
    file: FileHandle,
    recurse_instances: bool,
    size: OnceLock<i64>,
    date: OnceLock<i64>,
    is_symlink: OnceLock<bool>,
    is_directory: OnceLock<bool>,
    is_archive: OnceLock<bool>,
    is_hidden: OnceLock<bool>,
    absolute_path: OnceLock<String>,
    canonical_path: OnceLock<String>,
    extension: OnceLock<Option<String>>,
    name: OnceLock<String>,
    free_space: OnceLock<i64>,
    total_space: OnceLock<i64>,
    exists: OnceLock<bool>,
    permissions: OnceLock<SimpleFilePermissions>,
    permissions_string: OnceLock<String>,
    owner: OnceLock<Option<String>>,
    group: OnceLock<Option<String>>,
    is_root: OnceLock<bool>,
    parent: OnceLock<Option<FileHandle>>,
    root: OnceLock<FileHandle>,
    canonical_resolve: Mutex<Option<(String, FileHandle)>>,
}

impl CachedFile {
    /// Создаёт кэширующий прокси вокруг `file`; `recurse_instances` оборачивает
    /// возвращаемые файлы в такие же `CachedFile` (`new CachedFile(AbstractFile, boolean)`).
    #[must_use]
    pub const fn new(file: FileHandle, recurse_instances: bool) -> Self {
        Self {
            file,
            recurse_instances,
            size: OnceLock::new(),
            date: OnceLock::new(),
            is_symlink: OnceLock::new(),
            is_directory: OnceLock::new(),
            is_archive: OnceLock::new(),
            is_hidden: OnceLock::new(),
            absolute_path: OnceLock::new(),
            canonical_path: OnceLock::new(),
            extension: OnceLock::new(),
            name: OnceLock::new(),
            free_space: OnceLock::new(),
            total_space: OnceLock::new(),
            exists: OnceLock::new(),
            permissions: OnceLock::new(),
            permissions_string: OnceLock::new(),
            owner: OnceLock::new(),
            group: OnceLock::new(),
            is_root: OnceLock::new(),
            parent: OnceLock::new(),
            root: OnceLock::new(),
            canonical_resolve: Mutex::new(None),
        }
    }

    /// Проксируемый файл (`getProxiedFile`).
    #[must_use]
    pub const fn proxied(&self) -> &FileHandle {
        &self.file
    }

    /// Включена ли рекурсивная обёртка возвращаемых файлов.
    #[must_use]
    pub const fn recurse_instances(&self) -> bool {
        self.recurse_instances
    }

    fn wrap_child(&self, child: FileHandle) -> FileHandle {
        if self.recurse_instances {
            FileHandle::new(Arc::new(Self::new(child, true)))
        } else {
            child
        }
    }
}

impl File for CachedFile {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn url(&self) -> &FileUrl {
        self.file.url()
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        self.file.resolve_url(url)
    }

    fn resolve_canonical(&self, canonical_location: &str) -> Result<FileHandle, FileError> {
        {
            let cached = self.canonical_resolve.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((location, handle)) = cached.as_ref()
                && location == canonical_location
            {
                return Ok(handle.clone());
            }
        }
        let handle = self.wrap_child(self.file.resolve_canonical(canonical_location)?);
        let mut cached = self.canonical_resolve.lock().unwrap_or_else(PoisonError::into_inner);
        *cached = Some((canonical_location.to_owned(), handle.clone()));
        drop(cached);
        Ok(handle)
    }

    fn proxied_file(&self) -> Option<FileHandle> {
        Some(self.file.clone())
    }

    fn parent_archive(&self) -> Option<FileHandle> {
        self.file.parent_archive()
    }

    fn name(&self) -> &str {
        self.name.get_or_init(|| self.file.name().to_owned()).as_str()
    }

    fn extension(&self) -> Option<&str> {
        self.extension.get_or_init(|| self.file.extension().map(str::to_owned)).as_deref()
    }

    fn base_name(&self) -> &str {
        self.file.base_name()
    }

    fn absolute_path(&self) -> String {
        self.absolute_path.get_or_init(|| self.file.absolute_path()).clone()
    }

    fn canonical_path(&self) -> String {
        self.canonical_path.get_or_init(|| self.file.canonical_path()).clone()
    }

    fn separator(&self) -> &str {
        self.file.separator()
    }

    fn is_hidden(&self) -> bool {
        *self.is_hidden.get_or_init(|| self.file.is_hidden())
    }

    fn can_read(&self) -> bool {
        self.file.can_read()
    }

    fn root(&self) -> Result<FileHandle, FileError> {
        if let Some(root) = self.root.get() {
            return Ok(root.clone());
        }
        let root = self.wrap_child(self.file.root()?);
        let _ = self.root.set(root.clone());
        Ok(root)
    }

    fn is_root(&self) -> bool {
        *self.is_root.get_or_init(|| self.file.is_root())
    }

    fn volume(&self) -> Result<FileHandle, FileError> {
        self.file.volume()
    }

    fn input_stream_at(&self, offset: u64) -> Result<Box<dyn Read + Send>, FileError> {
        self.file.input_stream_at(offset)
    }

    fn copy_stream(
        &self,
        input: &mut dyn Read,
        append: bool,
        length: Option<i64>,
    ) -> Result<u64, FileError> {
        self.file.copy_stream(input, append, length)
    }

    fn is_file_operation_supported(&self, operation: crate::file::FileOperation) -> bool {
        self.file.is_file_operation_supported(operation)
    }

    fn mkfile(&self) -> Result<(), FileError> {
        self.file.mkfile()
    }

    fn post_copy_hook(&self) {
        self.file.post_copy_hook();
    }

    fn supports_millisecond_timestamps(&self) -> bool {
        self.file.supports_millisecond_timestamps()
    }

    fn date(&self) -> i64 {
        *self.date.get_or_init(|| self.file.date())
    }

    fn change_date(&self, last_modified_ms: i64) -> Result<(), FileError> {
        self.file.change_date(last_modified_ms)
    }

    fn size(&self) -> i64 {
        *self.size.get_or_init(|| self.file.size())
    }

    fn parent(&self) -> Option<FileHandle> {
        self.parent.get_or_init(|| self.file.parent().map(|parent| self.wrap_child(parent))).clone()
    }

    fn set_parent(&self, parent: Option<FileHandle>) {
        self.file.set_parent(parent);
    }

    fn exists(&self) -> bool {
        *self.exists.get_or_init(|| self.file.exists())
    }

    fn owner(&self) -> Option<&str> {
        self.owner.get_or_init(|| self.file.owner().map(str::to_owned)).as_deref()
    }

    fn can_get_owner(&self) -> bool {
        self.file.can_get_owner()
    }

    fn group(&self) -> Option<&str> {
        self.group.get_or_init(|| self.file.group().map(str::to_owned)).as_deref()
    }

    fn can_get_group(&self) -> bool {
        self.file.can_get_group()
    }

    fn permissions(&self) -> &dyn FilePermissions {
        self.permissions
            .get_or_init(|| SimpleFilePermissions::from_permissions(self.file.permissions()))
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        self.file.changeable_permissions()
    }

    fn change_permission(
        &self,
        access: PermissionAccess,
        permission: PermissionType,
        enabled: bool,
    ) -> Result<(), FileError> {
        self.file.change_permission(access, permission, enabled)
    }

    fn change_permissions(&self, permissions: i32) -> Result<(), FileError> {
        self.file.change_permissions(permissions)
    }

    fn permissions_string(&self) -> String {
        self.permissions_string.get_or_init(|| self.file.permissions_string()).clone()
    }

    fn is_directory(&self) -> bool {
        *self.is_directory.get_or_init(|| self.file.is_directory())
    }

    fn is_archive(&self) -> bool {
        *self.is_archive.get_or_init(|| self.file.is_archive())
    }

    fn is_symlink(&self) -> bool {
        *self.is_symlink.get_or_init(|| self.file.is_symlink())
    }

    fn supports_symlinks(&self) -> bool {
        self.file.supports_symlinks()
    }

    fn read_link(&self) -> Result<PathBuf, FileError> {
        self.file.read_link()
    }

    fn create_symlink(&self, target: &Path) -> Result<(), FileError> {
        self.file.create_symlink(target)
    }

    fn is_system(&self) -> bool {
        self.file.is_system()
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        let children = self.file.children()?;
        Ok(children.into_iter().map(|child| self.wrap_child(child)).collect())
    }

    fn mkdir(&self) -> Result<(), FileError> {
        self.file.mkdir()
    }

    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
        self.file.input_stream()
    }

    fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        self.file.output_stream()
    }

    fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        self.file.append_output_stream()
    }

    fn random_access_input_stream(&self) -> Result<Box<dyn RandomAccessRead + Send>, FileError> {
        self.file.random_access_input_stream()
    }

    fn random_access_output_stream(&self) -> Result<Box<dyn RandomAccessWrite + Send>, FileError> {
        self.file.random_access_output_stream()
    }

    fn delete(&self) -> Result<(), FileError> {
        self.file.delete()
    }

    fn rename_to(&self, dest: &FileHandle) -> Result<(), FileError> {
        self.file.rename_to(dest)
    }

    fn copy_file_fast(
        &self,
        dest: &FileHandle,
        options: &crate::ops::CopyOptions,
        monitor: &mut dyn crate::ops::CopyMonitor,
    ) -> Option<Result<crate::ops::CopyStats, FileError>> {
        self.file.copy_file_fast(dest, options, monitor)
    }

    fn copy_remotely_to(&self, dest: &FileHandle) -> Result<(), FileError> {
        self.file.copy_remotely_to(dest)
    }

    fn free_space(&self) -> Result<i64, FileError> {
        if let Some(value) = self.free_space.get() {
            return Ok(*value);
        }
        let value = self.file.free_space()?;
        let _ = self.free_space.set(value);
        Ok(value)
    }

    fn total_space(&self) -> Result<i64, FileError> {
        if let Some(value) = self.total_space.get() {
            return Ok(*value);
        }
        let value = self.file.total_space()?;
        let _ = self.total_space.set(value);
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{DummyFile, FileOperation};
    use crate::scheme::SchemeRegistry;
    use crate::test_support::CountingFile;
    use std::io::Cursor;

    fn registry() -> SchemeRegistry {
        SchemeRegistry::with_builtin_handlers("/home/fixture")
    }

    fn url(location: &str) -> FileUrl {
        FileUrl::parse(location, &registry()).expect("parse url")
    }

    fn dummy(location: &str) -> FileHandle {
        FileHandle::new(Arc::new(DummyFile::new(url(location))))
    }

    fn rich_counting() -> (Arc<CountingFile>, FileHandle) {
        let counting = Arc::new(
            CountingFile::new(url("http://host/dir/counted.txt"), true)
                .with_canonical_path("http://host/real/counted.txt")
                .with_parent(dummy("http://host/dir"))
                .with_root(dummy("http://host/rootdir"))
                .with_volume(dummy("http://host/volumedir"))
                .with_canonical_file(dummy("http://host/real/counted.txt"))
                .with_children(vec![
                    dummy("http://host/dir/a.txt"),
                    dummy("http://host/dir/b.txt"),
                ]),
        );
        let file: Arc<dyn File> = counting.clone();
        (counting, FileHandle::new(file))
    }

    fn cached_file(counting: Arc<CountingFile>, recurse: bool) -> (FileHandle, Arc<dyn File>) {
        let underlying: Arc<dyn File> = counting;
        let inner = FileHandle::new(underlying.clone());
        let cached = FileHandle::new(Arc::new(CachedFile::new(inner, recurse)));
        (cached, underlying)
    }

    fn error_of<T>(result: Result<T, FileError>) -> FileError {
        match result {
            Err(error) => error,
            Ok(_) => panic!("expected error"),
        }
    }

    fn unsupported(error: FileError) -> FileOperation {
        match error {
            FileError::UnsupportedOperation(operation) => operation,
            other => panic!("expected UnsupportedOperation, got {other:?}"),
        }
    }

    #[test]
    fn children_with_stat__proxy_and_cached__pair_children_with_getters() {
        let (counting, underlying) = rich_counting();
        let proxy = FileHandle::new(Arc::new(ProxyFile::new(underlying.clone())));
        let (cached, _keep) = cached_file(counting, true);
        for file in [underlying, proxy, cached] {
            let entries = file.children_with_stat().expect("children");
            assert_eq!(entries.len(), 2);
            for (child, stat) in entries {
                assert_eq!(stat, FileStat::of(&*child));
            }
        }
    }

    #[test]
    fn proxy_file__delegates_all_methods__matches_underlying() {
        let (_counting, underlying) = rich_counting();
        let proxy = FileHandle::new(Arc::new(ProxyFile::new(underlying.clone())));
        let proxy_impl = ProxyFile::new(underlying.clone());
        assert_eq!(proxy_impl.proxied().url(), underlying.url());

        assert_eq!(proxy.url(), underlying.url());
        assert_eq!(proxy.name(), "counted.txt");
        assert_eq!(proxy.extension(), Some("txt"));
        assert_eq!(proxy.base_name(), "counted");
        assert_eq!(proxy.absolute_path(), "http://host/dir/counted.txt");
        assert_eq!(proxy.canonical_path(), "http://host/real/counted.txt");
        assert_eq!(proxy.separator(), "/");
        assert!(proxy.is_hidden());
        assert!(proxy.can_read());
        assert_eq!(proxy.root().expect("root").url().path(), "/rootdir");
        assert!(!proxy.is_root());
        assert_eq!(proxy.volume().expect("volume").url().path(), "/volumedir");
        assert!(matches!(
            error_of(proxy.input_stream_at(3)),
            FileError::UnsupportedOperation(FileOperation::ReadFile)
        ));
        let mut input = Cursor::new(vec![1_u8, 2, 3]);
        assert!(matches!(
            proxy.copy_stream(&mut input, false, Some(3)).expect_err("copy error"),
            FileError::Transfer(_)
        ));
        assert!(proxy.is_file_operation_supported(FileOperation::ReadFile));
        assert!(!proxy.is_file_operation_supported(FileOperation::Rename));
        assert!(proxy.mkfile().is_err());
        proxy.post_copy_hook();
        assert!(proxy.supports_millisecond_timestamps());
        assert_eq!(proxy.date(), 1_700_000_000_123);
        assert!(proxy.change_date(5).is_ok());
        assert_eq!(proxy.size(), 42);
        let parent = proxy.parent().expect("parent");
        assert_eq!(parent.url().path(), "/dir");
        let new_parent = dummy("http://host/otherdir");
        proxy.set_parent(Some(new_parent.clone()));
        assert_eq!(
            proxy.parent().map(|handle| handle.url().clone()),
            Some(new_parent.url().clone())
        );
        assert!(proxy.exists());
        assert_eq!(proxy.owner(), Some("owner-name"));
        assert!(proxy.can_get_owner());
        assert_eq!(proxy.group(), Some("group-name"));
        assert!(proxy.can_get_group());
        assert_eq!(proxy.permissions().int_value(), 0o750);
        assert_eq!(proxy.permissions().mask().int_value(), 0o770);
        assert_eq!(proxy.changeable_permissions().int_value(), 0o700);
        assert!(
            proxy.change_permission(PermissionAccess::User, PermissionType::Write, true).is_ok()
        );
        assert!(proxy.change_permissions(0o700).is_ok());
        assert_eq!(proxy.permissions_string(), "cached-perms");
        assert!(proxy.is_directory());
        assert!(!proxy.is_archive());
        assert!(!proxy.is_symlink());
        assert!(!proxy.supports_symlinks());
        assert!(proxy.read_link().is_err());
        assert!(proxy.create_symlink(Path::new("t")).is_err());
        assert!(!proxy.is_system());
        assert_eq!(proxy.children().expect("children").len(), 2);
        assert!(proxy.mkdir().is_ok());
        assert_eq!(unsupported(error_of(proxy.input_stream())), FileOperation::ReadFile);
        assert_eq!(unsupported(error_of(proxy.output_stream())), FileOperation::WriteFile);
        assert_eq!(unsupported(error_of(proxy.append_output_stream())), FileOperation::AppendFile);
        assert_eq!(
            unsupported(error_of(proxy.random_access_input_stream())),
            FileOperation::RandomReadFile
        );
        assert_eq!(
            unsupported(error_of(proxy.random_access_output_stream())),
            FileOperation::RandomWriteFile
        );
        assert!(proxy.delete().is_ok());
        assert!(proxy.rename_to(&underlying).is_ok());
        let mut monitor = crate::ops::NoopMonitor;
        assert!(
            proxy
                .copy_file_fast(&underlying, &crate::ops::CopyOptions::default(), &mut monitor)
                .is_none()
        );
        assert!(proxy.copy_remotely_to(&underlying).is_ok());
        assert_eq!(proxy.free_space().expect("free"), 1000);
        assert_eq!(proxy.total_space().expect("total"), 2000);
        let resolved = proxy.resolve_url(url("http://host/other")).expect("resolve");
        assert_eq!(resolved.url().path(), "/other");
        let canonical = proxy.resolve_canonical("http://host/real/counted.txt").expect("canonical");
        assert_eq!(canonical.url().path(), "/real/counted.txt");

        assert!(proxy.proxied_file().is_some());
        assert!(proxy.has_ancestor());
        assert_eq!(proxy.ancestor().url(), underlying.url());
        assert_eq!(proxy.top_ancestor().url(), underlying.url());
        assert!(proxy.ancestor_of::<ProxyFile>().is_some());
        assert!(proxy.ancestor_of::<CountingFile>().is_some());
        assert!(!proxy.has_ancestor_of::<DummyFile>());
        assert!(proxy.as_any().is::<ProxyFile>());
    }

    #[test]
    fn proxy_file__chain__ancestors_walk_to_top() {
        let (_counting, underlying) = rich_counting();
        let middle = FileHandle::new(Arc::new(ProxyFile::new(underlying.clone())));
        let top = FileHandle::new(Arc::new(ProxyFile::new(middle.clone())));
        assert!(top.has_ancestor());
        assert_eq!(top.ancestor().url(), middle.url());
        assert_eq!(top.top_ancestor().url(), underlying.url());
        assert!(top.ancestor_of::<ProxyFile>().is_some());
        assert!(top.ancestor_of::<CountingFile>().is_some());
        assert_eq!(middle.ancestor().url(), underlying.url());
        assert_eq!(middle.top_ancestor().url(), underlying.url());
    }

    #[test]
    fn cached_file__caches_getters_and_value_semantics() {
        // size/date/booleans/strings/permissions/root/parent caching.
        let methods: Vec<(&str, usize, usize)> = vec![
            ("getSize", 1, 1),
            ("getDate", 1, 1),
            ("isSymlink", 1, 1),
            ("isDirectory", 1, 1),
            ("isArchive", 1, 1),
            ("isHidden", 1, 1),
            ("getName", 1, 1),
            ("getExtension", 1, 1),
            ("getAbsolutePath", 1, 1),
            ("getCanonicalPath", 1, 1),
            ("getFreeSpace", 1, 1),
            ("getTotalSpace", 1, 1),
            ("exists", 1, 1),
            ("getPermissions", 1, 1),
            ("getPermissionsString", 1, 1),
            ("getOwner", 1, 1),
            ("getGroup", 1, 1),
            ("isRoot", 1, 1),
            ("getParent", 1, 1),
            ("getRoot", 1, 1),
            ("getCanonicalFile", 1, 1),
            ("getVolume", 1, 2),
            ("getBaseName", 1, 2),
            ("getChangeablePermissions", 1, 2),
        ];
        for (method, first_expected, second_expected) in methods {
            let (counting, _) = rich_counting();
            let (cached, _) = cached_file(counting.clone(), false);
            let value_first = read_cached_value(&cached, method);
            let first = counting.hits(counter_key(method));
            let value_second = read_cached_value(&cached, method);
            let second = counting.hits(counter_key(method));
            assert_eq!(value_first, value_second, "{method}");
            assert_eq!(first, first_expected, "{method} first");
            assert_eq!(second, second_expected, "{method} second");
        }
        let (_counting, underlying) = rich_counting();
        let (cached_arc, _) = cached_file(
            Arc::new(
                CountingFile::new(url("http://host/dir/counted.txt"), true)
                    .with_canonical_path("http://host/real/counted.txt")
                    .with_parent(dummy("http://host/dir"))
                    .with_root(dummy("http://host/rootdir"))
                    .with_volume(dummy("http://host/volumedir"))
                    .with_canonical_file(dummy("http://host/real/counted.txt"))
                    .with_children(vec![dummy("http://host/dir/a.txt")]),
            ),
            false,
        );
        let cached_impl = CachedFile::new(underlying, false);
        assert!(!cached_impl.recurse_instances());
        assert_eq!(cached_impl.proxied().url().path(), "/dir/counted.txt");
        assert!(cached_arc.as_any().is::<CachedFile>());
        let plain_counting = Arc::new(CountingFile::new(url("http://host/dir/counted.txt"), true));
        let (plain_cached, _) = cached_file(plain_counting, false);
        assert_eq!(read_cached_value(&plain_cached, "getParent"), "-");
    }

    fn counter_key(method: &str) -> &str {
        if method == "getBaseName" { "getName" } else { method }
    }

    fn read_cached_value(cached: &FileHandle, method: &str) -> String {
        match method {
            "getSize" => cached.size().to_string(),
            "getDate" => cached.date().to_string(),
            "isSymlink" => flag(cached.is_symlink()),
            "isDirectory" => flag(cached.is_directory()),
            "isArchive" => flag(cached.is_archive()),
            "isHidden" => flag(cached.is_hidden()),
            "getName" => cached.name().to_owned(),
            "getExtension" => cached.extension().unwrap_or("-").to_owned(),
            "getAbsolutePath" => cached.absolute_path(),
            "getCanonicalPath" => cached.canonical_path(),
            "getFreeSpace" => cached.free_space().expect("free").to_string(),
            "getTotalSpace" => cached.total_space().expect("total").to_string(),
            "exists" => flag(cached.exists()),
            "getPermissions" => {
                let permissions = cached.permissions();
                format!("{}/{}", permissions.int_value(), permissions.mask().int_value())
            }
            "getPermissionsString" => cached.permissions_string(),
            "getOwner" => cached.owner().unwrap_or("-").to_owned(),
            "getGroup" => cached.group().unwrap_or("-").to_owned(),
            "isRoot" => flag(cached.is_root()),
            "getParent" => cached.parent().map_or_else(|| "-".to_owned(), |p| p.absolute_path()),
            "getRoot" => cached.root().expect("root").absolute_path(),
            "getCanonicalFile" => cached.canonical_file().expect("canonical").absolute_path(),
            "getVolume" => cached.volume().expect("volume").absolute_path(),
            "getBaseName" => cached.base_name().to_owned(),
            "getChangeablePermissions" => cached.changeable_permissions().int_value().to_string(),
            other => panic!("unknown cached method {other}"),
        }
    }

    fn flag(value: bool) -> String {
        if value { "1".to_owned() } else { "0".to_owned() }
    }

    #[test]
    fn cached_file__recursive_and_non_recursive__wraps_returned_files() {
        for recurse in [true, false] {
            let (counting, _) = rich_counting();
            let (cached, _) = cached_file(counting.clone(), recurse);
            let parent = cached.parent().expect("parent");
            let root = cached.root().expect("root");
            let canonical = cached.canonical_file().expect("canonical");
            let children = cached.children().expect("children");
            assert_eq!(parent.has_ancestor(), recurse);
            assert_eq!(root.has_ancestor(), recurse);
            assert_eq!(canonical.has_ancestor(), recurse);
            assert!(children.iter().all(|child| child.has_ancestor() == recurse));
            assert_eq!(counting.hits("getParent"), 1);
            assert_eq!(counting.hits("getRoot"), 1);
            assert_eq!(counting.hits("getCanonicalFile"), 1);
            assert_eq!(counting.hits("ls"), 1);
            // Второе обращение к parent/root/canonical не бьёт по underlying.
            let _ = cached.parent();
            let _ = cached.root();
            let _ = cached.canonical_file();
            let _ = cached.children();
            assert_eq!(counting.hits("getParent"), 1);
            assert_eq!(counting.hits("getRoot"), 1);
            assert_eq!(counting.hits("getCanonicalFile"), 1);
            assert_eq!(counting.hits("ls"), 2);
        }
        let (counting, _) = rich_counting();
        let (cached, _) = cached_file(counting, true);
        assert!(cached.has_ancestor());
        assert!(cached.ancestor_of::<CachedFile>().is_some());
        assert!(cached.ancestor_of::<CountingFile>().is_some());
        assert_eq!(cached.top_ancestor().url().path(), "/dir/counted.txt");
    }

    #[test]
    fn cached_file__delegates_uncached_methods() {
        let (counting, underlying) = rich_counting();
        let (cached, _) = cached_file(counting, false);
        assert_eq!(cached.url(), underlying.url());
        assert_eq!(cached.separator(), "/");
        assert!(cached.can_read());
        assert!(cached.can_get_owner());
        assert!(cached.can_get_group());
        assert!(!cached.is_system());
        assert!(cached.is_file_operation_supported(FileOperation::ReadFile));
        assert!(!cached.is_file_operation_supported(FileOperation::Rename));
        assert!(cached.change_date(1).is_ok());
        assert!(
            cached.change_permission(PermissionAccess::User, PermissionType::Write, true).is_ok()
        );
        assert!(cached.change_permissions(0o700).is_ok());
        cached.post_copy_hook();
        assert!(cached.supports_millisecond_timestamps());
        assert!(cached.mkfile().is_err());
        assert!(cached.mkdir().is_ok());
        assert_eq!(unsupported(error_of(cached.input_stream())), FileOperation::ReadFile);
        assert_eq!(unsupported(error_of(cached.output_stream())), FileOperation::WriteFile);
        assert_eq!(unsupported(error_of(cached.append_output_stream())), FileOperation::AppendFile);
        assert_eq!(
            unsupported(error_of(cached.random_access_input_stream())),
            FileOperation::RandomReadFile
        );
        assert_eq!(
            unsupported(error_of(cached.random_access_output_stream())),
            FileOperation::RandomWriteFile
        );
        assert!(matches!(
            error_of(cached.input_stream_at(1)),
            FileError::UnsupportedOperation(FileOperation::ReadFile)
        ));
        let mut input = Cursor::new(vec![1_u8, 2]);
        assert!(matches!(
            cached.copy_stream(&mut input, false, Some(2)).expect_err("err"),
            FileError::Transfer(_)
        ));
        assert!(cached.delete().is_ok());
        assert!(cached.rename_to(&underlying).is_ok());
        let mut monitor = crate::ops::NoopMonitor;
        assert!(
            cached
                .copy_file_fast(&underlying, &crate::ops::CopyOptions::default(), &mut monitor)
                .is_none()
        );
        assert!(cached.copy_remotely_to(&underlying).is_ok());
        let resolved = cached.resolve_url(url("http://host/other")).expect("resolve");
        assert_eq!(resolved.url().path(), "/other");
    }

    #[test]
    fn cached_file__errors_are_not_cached() {
        let counting = Arc::new(
            CountingFile::new(url("http://host/dir/counted.txt"), true)
                .with_canonical_path("http://host/real/counted.txt")
                .with_failing(),
        );
        let (cached, _) = cached_file(counting.clone(), false);
        assert!(cached.root().is_err());
        assert!(cached.root().is_err());
        assert_eq!(counting.hits("getRoot"), 2);
        assert!(cached.free_space().is_err());
        assert!(cached.free_space().is_err());
        assert_eq!(counting.hits("getFreeSpace"), 2);
        assert!(cached.total_space().is_err());
        assert!(cached.total_space().is_err());
        assert_eq!(counting.hits("getTotalSpace"), 2);
        assert!(cached.canonical_file().is_err());
        assert!(cached.canonical_file().is_err());
        assert_eq!(counting.hits("getCanonicalFile"), 2);
        assert!(cached.children().is_err());
        assert!(cached.children().is_err());
        assert_eq!(counting.hits("ls"), 2);
        assert!(cached.mkdir().is_err());
        assert!(cached.resolve_canonical("http://host/other").is_err());
    }

    #[test]
    fn cached_file__canonical_resolve_caches_by_location() {
        let counting = Arc::new(
            CountingFile::new(url("http://host/dir/counted.txt"), true)
                .with_canonical_path("http://host/real/counted.txt")
                .with_canonical_file(dummy("http://host/real/counted.txt")),
        );
        let (cached, _) = cached_file(counting.clone(), false);
        let first = cached.resolve_canonical("http://host/real/counted.txt").expect("first");
        let second = cached.resolve_canonical("http://host/real/counted.txt").expect("second");
        assert_eq!(first.url(), second.url());
        assert_eq!(counting.hits("getCanonicalFile"), 1);
        // Другая локация не использует кэш первого вызова.
        let _ = cached.resolve_canonical("http://host/other").expect("other");
        assert_eq!(counting.hits("getCanonicalFile"), 2);
    }

    #[test]
    fn parent_archive__plain_proxy_and_cached__none() {
        let handle =
            FileHandle::new(Arc::new(CountingFile::new(url("http://host/dir/plain.txt"), true)));
        assert!(handle.parent_archive().is_none());
        let proxy = FileHandle::new(Arc::new(ProxyFile::new(handle.clone())));
        assert!(proxy.parent_archive().is_none());
        let cached = FileHandle::new(Arc::new(CachedFile::new(handle, false)));
        assert!(cached.parent_archive().is_none());
        assert!(!cached.supports_symlinks());
        assert!(cached.read_link().is_err());
        assert!(cached.create_symlink(Path::new("t")).is_err());
        assert_eq!(
            cached.resolve_url(url("http://host/dir/other")).expect("url").url().path(),
            "/dir/other"
        );
    }

    #[test]
    fn counting_file__default_root_volume_and_canonical__resolve() {
        let counting = CountingFile::new(url("http://host/dir/file.txt"), false);
        let handle = FileHandle::new(Arc::new(counting));
        assert_eq!(handle.root().expect("root").url().path(), "/");
        assert_eq!(handle.volume().expect("volume").url().path(), "/");
        let canonical = handle.resolve_canonical("http://host/real/file.txt").expect("canonical");
        assert_eq!(canonical.url().path(), "/real/file.txt");
        assert!(!handle.exists());
        assert!(!handle.is_root());
        assert!(handle.is_hidden());
        assert!(handle.is_directory());
        assert!(!handle.is_archive());
        assert!(!handle.is_symlink());
        assert!(!handle.supports_symlinks());
        assert!(handle.read_link().is_err());
        assert!(handle.create_symlink(Path::new("t")).is_err());
        assert!(!handle.is_system());
        assert_eq!(handle.owner(), Some("owner-name"));
        assert_eq!(handle.group(), Some("group-name"));
        assert_eq!(handle.permissions_string(), "cached-perms");
        assert!(!handle.has_ancestor());
        assert_eq!(handle.ancestor(), handle);
        assert_eq!(handle.top_ancestor(), handle);
        assert!(handle.has_ancestor_of::<CountingFile>());
    }
}
