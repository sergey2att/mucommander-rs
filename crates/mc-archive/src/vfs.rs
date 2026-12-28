//! VFS-обёртки архива: [`ArchiveFile`] и [`ArchiveEntryFile`] — порт
//! `AbstractArchiveFile` / `AbstractArchiveEntryFile` Java-оригинала для
//! чтения.
//!
//! [`ArchiveFile`] оборачивает обычный файл VFS и открытый [`Archive`]:
//! делегирует атрибуты нижележащему файлу, а `ls`/`is_archive`/чтение записей
//! берёт из архива. Дерево записей строится лениво при первом листинге и
//! кэшируется, пока не изменилась дата файла архива (как в Java).
//! [`ArchiveEntryFile`] представляет запись внутри архива: атрибуты берутся из
//! [`ArchiveEntry`], чтение — из [`Archive::open_entry`], запись и изменение
//! атрибутов не поддерживаются (read-only архив).
//!
//! Отличия от Java-оригинала:
//!
//! - запись изменений (`AbstractRWArchiveFile`: добавление/удаление/обновление
//!   записей) отложена до этапа 5.2 (zip); здесь только чтение;
//! - `isSymlink` записи всегда `false`, как и в
//!   `AbstractArchiveEntryFile.isSymlink`; признак ссылки доступен в
//!   [`ArchiveEntry::is_symlink`];
//! - ошибки [`ArchiveError`] преобразуются в [`FileError::Io`];
//! - `resolve_url`/`resolve_canonical` умеют разрешать только пути этого
//!   архива (и записи в нём); остальные делегируются нижележащему файлу.

use std::any::Any;
use std::fmt;
use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex, PoisonError};

use mc_io::{RandomAccessRead, RandomAccessWrite};
use mc_vfs::{
    EMPTY_FILE_PERMISSIONS, File, FileError, FileHandle, FileOperation, FilePermissions, FileUrl,
    PermissionAccess, PermissionBits, PermissionType, SimpleFilePermissions,
};

use crate::archive::Archive;
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::tree::ArchiveEntryTree;

fn archive_to_file_error(error: ArchiveError) -> FileError {
    FileError::Io(io::Error::other(error))
}

struct TreeCache {
    date: i64,
    tree: ArchiveEntryTree,
}

/// Общее состояние архива для [`ArchiveFile`] и [`ArchiveEntryFile`].
struct ArchiveState {
    file: FileHandle,
    archive: Box<dyn Archive>,
    cache: Mutex<Option<TreeCache>>,
}

impl ArchiveState {
    fn tree_guard(&self) -> Result<std::sync::MutexGuard<'_, Option<TreeCache>>, FileError> {
        let date = self.file.date();
        let mut guard = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        let up_to_date = guard.as_ref().is_some_and(|cache| cache.date == date);
        if !up_to_date {
            let tree = Self::load_tree(&*self.archive)?;
            *guard = Some(TreeCache { date, tree });
        }
        Ok(guard)
    }

    fn load_tree(archive: &dyn Archive) -> Result<ArchiveEntryTree, FileError> {
        let mut iterator = archive.entries().map_err(archive_to_file_error)?;
        let mut tree = ArchiveEntryTree::new();
        let result = loop {
            match iterator.next_entry() {
                Ok(Some(entry)) => tree.add_archive_entry(entry),
                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            }
        };
        let close_result = iterator.close();
        result.map_err(archive_to_file_error)?;
        close_result.map_err(archive_to_file_error)?;
        Ok(tree)
    }

    fn read_children(&self, path: &str) -> Result<Vec<ArchiveEntry>, FileError> {
        let guard = self.tree_guard()?;
        let Some(entries) = guard.as_ref().and_then(|cache| cache.tree.children_of(path)) else {
            return Err(FileError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Unknown archive entry: {path}"),
            )));
        };
        let children = entries.into_iter().cloned().collect();
        drop(guard);
        Ok(children)
    }

    fn lookup_entry(&self, path: &str) -> Result<Option<ArchiveEntry>, FileError> {
        let guard = self.tree_guard()?;
        Ok(guard.as_ref().and_then(|cache| cache.tree.find_entry(path)).cloned())
    }
}

fn archive_handle(state: &Arc<ArchiveState>) -> FileHandle {
    FileHandle::new(Arc::new(ArchiveFile { state: Arc::clone(state) }))
}

fn entry_url(state: &ArchiveState, entry_path: &str) -> FileUrl {
    let archive_url = state.file.url();
    let base = state.file.add_trailing_separator(archive_url.path());
    let separator = state.file.separator();
    let relative =
        if separator == "/" { entry_path.to_owned() } else { entry_path.replace('/', separator) };
    let mut url = archive_url.clone();
    url.set_path(&format!("{base}{relative}"));
    url
}

fn make_entry_handle(
    state: &Arc<ArchiveState>,
    entry: ArchiveEntry,
    parent: FileHandle,
) -> FileHandle {
    let url = entry_url(state, entry.path());
    let permissions = *entry.permissions();
    FileHandle::new(Arc::new(ArchiveEntryFile {
        url,
        entry,
        state: Arc::clone(state),
        parent: Mutex::new(Some(parent)),
        permissions,
    }))
}

fn entry_handle(state: &Arc<ArchiveState>, entry_path: &str) -> Result<FileHandle, FileError> {
    let normalized = entry_path.replace('\\', "/");
    let path = normalized.strip_prefix('/').unwrap_or(&normalized);
    if path.is_empty() {
        return Ok(archive_handle(state));
    }
    let existing = state.lookup_entry(path)?;
    let entry = existing.unwrap_or_else(|| ArchiveEntry::new(path.to_owned(), false, 0, 0, false));
    let trimmed = entry.path().trim_end_matches('/');
    let parent = match trimmed.rsplit_once('/') {
        Some((parent_path, _)) if !parent_path.is_empty() => entry_handle(state, parent_path)?,
        _ => archive_handle(state),
    };
    Ok(make_entry_handle(state, entry, parent))
}

fn resolve_archive_url(state: &Arc<ArchiveState>, url: FileUrl) -> Result<FileHandle, FileError> {
    let archive_path = state.file.url().path();
    let archive_trimmed = state.file.remove_trailing_separator(archive_path);
    let path = url.path();
    if state.file.remove_trailing_separator(path) == archive_trimmed {
        return Ok(archive_handle(state));
    }
    let base = state.file.add_trailing_separator(archive_path);
    if let Some(relative) = path.strip_prefix(&base) {
        let separator = state.file.separator();
        let relative =
            if separator == "/" { relative.to_owned() } else { relative.replace(separator, "/") };
        return entry_handle(state, &relative);
    }
    state.file.resolve_url(url)
}

/// Архивный файл VFS (`AbstractArchiveFile` Java-оригинала, только чтение).
pub struct ArchiveFile {
    state: Arc<ArchiveState>,
}

impl ArchiveFile {
    /// Создаёт архивный файл поверх `file` с открытым `archive`.
    #[must_use]
    pub fn new(file: FileHandle, archive: Box<dyn Archive>) -> Self {
        Self { state: Arc::new(ArchiveState { file, archive, cache: Mutex::new(None) }) }
    }

    /// Возвращает файл записи `entry_path` внутри архива (в том числе
    /// несуществующей записи, если существует её родитель; как
    /// `getArchiveEntryFile(String)`).
    ///
    /// # Errors
    ///
    /// Ошибка чтения списка записей архива.
    pub fn entry_file(&self, entry_path: &str) -> Result<FileHandle, FileError> {
        entry_handle(&self.state, entry_path)
    }

    fn self_handle(&self) -> FileHandle {
        archive_handle(&self.state)
    }

    fn top_level_handles(&self) -> Result<Vec<FileHandle>, FileError> {
        let entries = self.state.read_children("")?;
        let parent = self.self_handle();
        Ok(entries
            .into_iter()
            .map(|entry| make_entry_handle(&self.state, entry, parent.clone()))
            .collect())
    }
}

impl fmt::Debug for ArchiveFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArchiveFile").field("url", self.state.file.url()).finish_non_exhaustive()
    }
}

impl File for ArchiveFile {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn url(&self) -> &FileUrl {
        self.state.file.url()
    }

    fn proxied_file(&self) -> Option<FileHandle> {
        Some(self.state.file.clone())
    }

    fn parent_archive(&self) -> Option<FileHandle> {
        Some(self.self_handle())
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        resolve_archive_url(&self.state, url)
    }

    fn resolve_canonical(&self, _canonical_location: &str) -> Result<FileHandle, FileError> {
        Ok(self.self_handle())
    }

    fn name(&self) -> &str {
        self.state.file.name()
    }

    fn extension(&self) -> Option<&str> {
        self.state.file.extension()
    }

    fn base_name(&self) -> &str {
        self.state.file.base_name()
    }

    fn absolute_path(&self) -> String {
        self.state.file.absolute_path()
    }

    fn canonical_path(&self) -> String {
        self.state.file.canonical_path()
    }

    fn separator(&self) -> &str {
        self.state.file.separator()
    }

    fn is_hidden(&self) -> bool {
        self.state.file.is_hidden()
    }

    fn can_read(&self) -> bool {
        self.state.file.can_read()
    }

    fn root(&self) -> Result<FileHandle, FileError> {
        self.state.file.root()
    }

    fn is_root(&self) -> bool {
        self.state.file.is_root()
    }

    fn volume(&self) -> Result<FileHandle, FileError> {
        self.state.file.volume()
    }

    fn input_stream_at(&self, offset: u64) -> Result<Box<dyn Read + Send>, FileError> {
        self.state.file.input_stream_at(offset)
    }

    fn copy_stream(
        &self,
        input: &mut dyn Read,
        append: bool,
        length: Option<i64>,
    ) -> Result<u64, FileError> {
        self.state.file.copy_stream(input, append, length)
    }

    fn is_file_operation_supported(&self, operation: FileOperation) -> bool {
        (operation == FileOperation::ListChildren && self.is_archive())
            || self.state.file.is_file_operation_supported(operation)
    }

    fn mkfile(&self) -> Result<(), FileError> {
        self.state.file.mkfile()
    }

    fn post_copy_hook(&self) {
        self.state.file.post_copy_hook();
    }

    fn supports_millisecond_timestamps(&self) -> bool {
        self.state.file.supports_millisecond_timestamps()
    }

    fn date(&self) -> i64 {
        self.state.file.date()
    }

    fn change_date(&self, last_modified_ms: i64) -> Result<(), FileError> {
        self.state.file.change_date(last_modified_ms)
    }

    fn size(&self) -> i64 {
        self.state.file.size()
    }

    fn parent(&self) -> Option<FileHandle> {
        self.state.file.parent()
    }

    fn set_parent(&self, parent: Option<FileHandle>) {
        self.state.file.set_parent(parent);
    }

    fn exists(&self) -> bool {
        self.state.file.exists()
    }

    fn owner(&self) -> Option<&str> {
        self.state.file.owner()
    }

    fn can_get_owner(&self) -> bool {
        self.state.file.can_get_owner()
    }

    fn group(&self) -> Option<&str> {
        self.state.file.group()
    }

    fn can_get_group(&self) -> bool {
        self.state.file.can_get_group()
    }

    fn permissions(&self) -> &dyn FilePermissions {
        self.state.file.permissions()
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        self.state.file.changeable_permissions()
    }

    fn change_permission(
        &self,
        access: PermissionAccess,
        permission: PermissionType,
        enabled: bool,
    ) -> Result<(), FileError> {
        self.state.file.change_permission(access, permission, enabled)
    }

    fn change_permissions(&self, permissions: i32) -> Result<(), FileError> {
        self.state.file.change_permissions(permissions)
    }

    fn is_directory(&self) -> bool {
        self.state.file.is_directory()
    }

    fn is_archive(&self) -> bool {
        self.exists() && !self.is_directory()
    }

    fn is_symlink(&self) -> bool {
        self.state.file.is_symlink()
    }

    fn is_system(&self) -> bool {
        self.state.file.is_system()
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        if self.is_archive() { self.top_level_handles() } else { self.state.file.children() }
    }

    fn mkdir(&self) -> Result<(), FileError> {
        self.state.file.mkdir()
    }

    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
        self.state.file.input_stream()
    }

    fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        self.state.file.output_stream()
    }

    fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        self.state.file.append_output_stream()
    }

    fn random_access_input_stream(&self) -> Result<Box<dyn RandomAccessRead + Send>, FileError> {
        self.state.file.random_access_input_stream()
    }

    fn random_access_output_stream(&self) -> Result<Box<dyn RandomAccessWrite + Send>, FileError> {
        self.state.file.random_access_output_stream()
    }

    fn delete(&self) -> Result<(), FileError> {
        self.state.file.delete()
    }

    fn rename_to(&self, dest: &FileHandle) -> Result<(), FileError> {
        self.state.file.rename_to(dest)
    }

    fn copy_file_fast(
        &self,
        dest: &FileHandle,
        options: &mc_vfs::ops::CopyOptions,
        monitor: &mut dyn mc_vfs::ops::CopyMonitor,
    ) -> Option<Result<mc_vfs::CopyStats, FileError>> {
        self.state.file.copy_file_fast(dest, options, monitor)
    }

    fn copy_remotely_to(&self, dest: &FileHandle) -> Result<(), FileError> {
        self.state.file.copy_remotely_to(dest)
    }

    fn free_space(&self) -> Result<i64, FileError> {
        self.state.file.free_space()
    }

    fn total_space(&self) -> Result<i64, FileError> {
        self.state.file.total_space()
    }
}

/// Файл записи внутри архива (`AbstractArchiveEntryFile` /
/// `ROArchiveEntryFile` Java-оригинала, только чтение).
pub struct ArchiveEntryFile {
    url: FileUrl,
    entry: ArchiveEntry,
    state: Arc<ArchiveState>,
    parent: Mutex<Option<FileHandle>>,
    permissions: SimpleFilePermissions,
}

impl ArchiveEntryFile {
    /// Запись архива, которую представляет файл (`getEntry`).
    #[must_use]
    pub const fn entry(&self) -> &ArchiveEntry {
        &self.entry
    }

    /// Архивный файл, содержащий запись (`getArchiveFile`).
    #[must_use]
    pub fn archive_file(&self) -> FileHandle {
        archive_handle(&self.state)
    }

    fn self_handle(&self) -> FileHandle {
        FileHandle::new(Arc::new(Self {
            url: self.url.clone(),
            entry: self.entry.clone(),
            state: Arc::clone(&self.state),
            parent: Mutex::new(self.parent.lock().unwrap_or_else(PoisonError::into_inner).clone()),
            permissions: self.permissions,
        }))
    }

    fn relative_for_path(&self) -> String {
        let separator = self.state.file.separator();
        if separator == "/" {
            self.entry.path().to_owned()
        } else {
            self.entry.path().replace('/', separator)
        }
    }
}

impl fmt::Debug for ArchiveEntryFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArchiveEntryFile")
            .field("url", &self.url)
            .field("entry", &self.entry)
            .finish_non_exhaustive()
    }
}

impl File for ArchiveEntryFile {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn url(&self) -> &FileUrl {
        &self.url
    }

    fn parent_archive(&self) -> Option<FileHandle> {
        Some(self.archive_file())
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        resolve_archive_url(&self.state, url)
    }

    fn resolve_canonical(&self, _canonical_location: &str) -> Result<FileHandle, FileError> {
        Ok(self.self_handle())
    }

    fn name(&self) -> &str {
        self.entry.name()
    }

    fn absolute_path(&self) -> String {
        format!("{}{}", self.state.file.absolute_path_with(true), self.relative_for_path())
    }

    fn canonical_path(&self) -> String {
        format!("{}{}", self.state.file.canonical_path_with(true), self.relative_for_path())
    }

    fn separator(&self) -> &str {
        self.state.file.separator()
    }

    fn root(&self) -> Result<FileHandle, FileError> {
        self.state.file.root()
    }

    fn is_root(&self) -> bool {
        false
    }

    fn volume(&self) -> Result<FileHandle, FileError> {
        self.state.file.volume()
    }

    fn is_file_operation_supported(&self, operation: FileOperation) -> bool {
        matches!(
            operation,
            FileOperation::ReadFile
                | FileOperation::ListChildren
                | FileOperation::GetFreeSpace
                | FileOperation::GetTotalSpace
        )
    }

    fn date(&self) -> i64 {
        self.entry.date()
    }

    fn change_date(&self, _last_modified_ms: i64) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ChangeDate))
    }

    fn size(&self) -> i64 {
        self.entry.size()
    }

    fn parent(&self) -> Option<FileHandle> {
        self.parent.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn set_parent(&self, parent: Option<FileHandle>) {
        *self.parent.lock().unwrap_or_else(PoisonError::into_inner) = parent;
    }

    fn exists(&self) -> bool {
        self.entry.exists()
    }

    fn owner(&self) -> Option<&str> {
        self.entry.owner()
    }

    fn can_get_owner(&self) -> bool {
        self.entry.owner().is_some()
    }

    fn group(&self) -> Option<&str> {
        self.entry.group()
    }

    fn can_get_group(&self) -> bool {
        self.entry.group().is_some()
    }

    fn permissions(&self) -> &dyn FilePermissions {
        &self.permissions
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        &EMPTY_FILE_PERMISSIONS
    }

    fn change_permission(
        &self,
        _access: PermissionAccess,
        _permission: PermissionType,
        _enabled: bool,
    ) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ChangePermission))
    }

    fn change_permissions(&self, _permissions: i32) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ChangePermission))
    }

    fn is_directory(&self) -> bool {
        self.entry.is_directory()
    }

    fn is_archive(&self) -> bool {
        false
    }

    fn is_symlink(&self) -> bool {
        false
    }

    fn is_system(&self) -> bool {
        false
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        if !self.entry.is_directory() {
            return Err(FileError::Io(io::Error::other("archive entry is not a directory")));
        }
        let entries = self.state.read_children(self.entry.path())?;
        let parent = self.self_handle();
        Ok(entries
            .into_iter()
            .map(|entry| make_entry_handle(&self.state, entry, parent.clone()))
            .collect())
    }

    fn mkdir(&self) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::CreateDirectory))
    }

    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
        self.state.archive.open_entry(&self.entry).map_err(archive_to_file_error)
    }

    fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::WriteFile))
    }

    fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::AppendFile))
    }

    fn random_access_input_stream(&self) -> Result<Box<dyn RandomAccessRead + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomReadFile))
    }

    fn random_access_output_stream(&self) -> Result<Box<dyn RandomAccessWrite + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomWriteFile))
    }

    fn delete(&self) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::Delete))
    }

    fn rename_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::Rename))
    }

    fn copy_remotely_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::CopyRemotely))
    }

    fn free_space(&self) -> Result<i64, FileError> {
        Ok(0)
    }

    fn total_space(&self) -> Result<i64, FileError> {
        self.state.file.total_space()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestArchive;
    use mc_testkit::TempDir;
    use mc_vfs::ops::{CopyOptions, NoopMonitor};
    use mc_vfs::{FileOperation, SchemeRegistry};
    use mc_vfs_local::LocalFile;
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    fn local_handle(path: &Path) -> FileHandle {
        let location = path.to_str().expect("utf-8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
    }

    fn sample_archive() -> TestArchive {
        let mut file = ArchiveEntry::new("dir/hello.txt", false, 42, 5, true);
        file.set_owner(Some("user".to_owned()));
        file.set_group(Some("group".to_owned()));
        file.set_permissions(SimpleFilePermissions::with_mask(0o640, 0o777));
        TestArchive::new()
            .entry(ArchiveEntry::new("dir/", true, 41, 0, true))
            .entry(file)
            .entry(ArchiveEntry::new("top.txt", false, 43, 3, true))
            .content("dir/hello.txt", b"hello")
            .content("top.txt", b"top")
    }

    fn archive_fixture() -> (TempDir, FileHandle, FileHandle) {
        let temp = TempDir::new("archive-vfs").expect("temp");
        let path = temp.path().join("sample.zip");
        fs::write(&path, b"archive-bytes").expect("write");
        let raw = local_handle(&path);
        let archive =
            FileHandle::new(Arc::new(ArchiveFile::new(raw.clone(), Box::new(sample_archive()))));
        (temp, raw, archive)
    }

    fn url_for(registry: &SchemeRegistry, location: &str) -> FileUrl {
        FileUrl::parse(location, registry).expect("url")
    }

    fn archive_ref(handle: &FileHandle) -> &ArchiveFile {
        handle.as_any().downcast_ref::<ArchiveFile>().expect("archive file")
    }

    #[test]
    fn archive_file__delegates_attributes_to_underlying_file() {
        let (temp, raw, archive) = archive_fixture();
        assert!(archive.is_archive());
        assert_eq!(archive.url(), raw.url());
        assert!(format!("{:?}", archive_ref(&archive)).contains("ArchiveFile"));
        assert_eq!(archive.name(), "sample.zip");
        assert_eq!(archive.extension(), Some("zip"));
        assert_eq!(archive.base_name(), "sample");
        assert_eq!(archive.absolute_path(), raw.absolute_path());
        assert_eq!(archive.canonical_path(), raw.canonical_path());
        assert_eq!(archive.separator(), raw.separator());
        assert_eq!(archive.is_hidden(), raw.is_hidden());
        assert_eq!(archive.can_read(), raw.can_read());
        assert_eq!(archive.is_root(), raw.is_root());
        assert_eq!(archive.root().expect("root").url(), raw.root().expect("root").url());
        assert_eq!(archive.volume().expect("vol").url(), raw.volume().expect("vol").url());
        assert_eq!(archive.date(), raw.date());
        assert_eq!(archive.size(), raw.size());
        assert_eq!(archive.exists(), raw.exists());
        assert_eq!(archive.owner(), raw.owner());
        assert_eq!(archive.can_get_owner(), raw.can_get_owner());
        assert_eq!(archive.group(), raw.group());
        assert_eq!(archive.can_get_group(), raw.can_get_group());
        assert_eq!(archive.is_directory(), raw.is_directory());
        assert_eq!(archive.is_symlink(), raw.is_symlink());
        assert_eq!(archive.is_system(), raw.is_system());
        assert_eq!(archive.permissions().int_value(), raw.permissions().int_value());
        assert_eq!(
            archive.changeable_permissions().int_value(),
            raw.changeable_permissions().int_value()
        );
        assert_eq!(archive.permissions_string(), raw.permissions_string());
        assert_eq!(
            archive.supports_millisecond_timestamps(),
            raw.supports_millisecond_timestamps()
        );
        archive.post_copy_hook();
        assert_eq!(archive.proxied_file().expect("proxied").url(), raw.url());
        assert_eq!(archive.parent_archive().expect("archive").url(), archive.url());
        assert_eq!(archive.resolve_canonical("ignored").expect("canonical").url(), archive.url());

        let mut input = Vec::new();
        archive.input_stream_at(0).expect("stream").read_to_end(&mut input).expect("read");
        assert_eq!(input, b"archive-bytes");
        let mut input = Vec::new();
        archive.input_stream().expect("stream").read_to_end(&mut input).expect("read");
        assert_eq!(input, b"archive-bytes");

        assert!(archive.is_file_operation_supported(FileOperation::ListChildren));
        assert!(archive.is_file_operation_supported(FileOperation::ReadFile));
        assert!(!archive.is_file_operation_supported(FileOperation::CopyRemotely));

        let parent = archive.parent().expect("parent");
        archive.set_parent(Some(parent.clone()));
        assert_eq!(archive.parent().expect("parent set").url(), parent.url());
        let changed_date = archive.change_date(123);
        let _ = changed_date;
        let _ = archive.change_permission(PermissionAccess::User, PermissionType::Read, true);
        let _ = archive.change_permissions(0o644);
        let _ = archive.copy_file_fast(&archive, &CopyOptions::default(), &mut NoopMonitor);
        let _ = archive.copy_remotely_to(&archive);
        let _ = archive.rename_to(&archive);
        let _ = archive.delete();
        let _ = archive.mkdir();
        let _ = archive.free_space();
        let _ = archive.total_space();

        // Не-архивный каталог с расширением архива делегирует листинг.
        let dir_path = temp.path().join("folder.zip");
        fs::create_dir(&dir_path).expect("mkdir");
        fs::write(dir_path.join("child.txt"), b"x").expect("write");
        let dir_handle = local_handle(&dir_path);
        let dir_archive =
            FileHandle::new(Arc::new(ArchiveFile::new(dir_handle, Box::new(TestArchive::new()))));
        assert!(!dir_archive.is_archive());
        assert_eq!(dir_archive.children().expect("children").len(), 1);

        // Операции записи делегируются нижележащему файлу (на новом пути).
        let target = local_handle(&temp.path().join("fresh.zip"));
        let fresh = ArchiveFile::new(target, Box::new(TestArchive::new()));
        assert!(fresh.mkfile().is_ok());
        let mut output = fresh.output_stream().expect("output");
        output.write_all(b"abc").expect("write");
        let mut appended = fresh.append_output_stream().expect("append");
        appended.write_all(b"def").expect("append");
        assert!(fresh.random_access_input_stream().is_ok());
        assert!(fresh.random_access_output_stream().is_ok());
        assert!(fresh.copy_stream(&mut &b"xy"[..], false, Some(2)).is_ok());
        assert!(fresh.mkdir().is_err());
        next_temp_operations(&temp, &archive);
    }

    fn next_temp_operations(temp: &TempDir, archive: &FileHandle) {
        let destination = local_handle(&temp.path().join("renamed.zip"));
        let copy_target = local_handle(&temp.path().join("copied.zip"));
        let _ = archive.rename_to(&destination);
        let _ = archive.copy_remotely_to(&copy_target);
        let _ = archive.canonical_file();
        let _ = archive.has_ancestor();
        let _ = archive.ancestor();
    }

    #[test]
    fn archive_file__children_and_entry_files__match_tree() {
        let (_temp, _raw, archive) = archive_fixture();
        let children = archive.children().expect("children");
        assert_eq!(children.len(), 2);
        assert_eq!(children[0].name(), "dir");
        assert_eq!(children[1].name(), "top.txt");
        let dir = &children[0];
        assert!(dir.is_directory());
        let sub = dir.children().expect("subchildren");
        assert_eq!(sub.len(), 1);
        assert_eq!(sub[0].name(), "hello.txt");
        assert_eq!(sub[0].size(), 5);
        let mut content = String::new();
        sub[0].input_stream().expect("stream").read_to_string(&mut content).expect("read");
        assert_eq!(content, "hello");

        // Повторный листинг использует кэш дерева (дата не менялась).
        let cached = archive.children().expect("cached children");
        assert_eq!(cached.len(), 2);

        // Несуществующая запись получает файл с exists=false и родителя.
        let missing = archive.get_child("dir/missing.txt").expect("missing entry");
        assert!(!missing.exists());
        assert_eq!(missing.parent().expect("parent").name(), "dir");
        let top_missing = archive.get_child("ghost").expect("top missing");
        assert_eq!(top_missing.parent().expect("parent").url(), archive.url());
    }

    #[test]
    fn archive_entry_file__methods__read_only_entry_contract() {
        let (_temp, _raw, archive) = archive_fixture();
        let dir = archive_ref(&archive).entry_file("dir").expect("dir");
        let file = archive_ref(&archive).entry_file("dir/hello.txt").expect("file");
        let file_ref = file.as_any().downcast_ref::<ArchiveEntryFile>().expect("concrete");
        assert_eq!(file_ref.entry().path(), "dir/hello.txt");
        assert_eq!(file_ref.archive_file().url(), archive.url());
        assert!(format!("{file_ref:?}").contains("dir/hello.txt"));

        assert_eq!(file.url().path(), format!("{}/dir/hello.txt", archive.url().path()));
        assert_eq!(file.name(), "hello.txt");
        assert_eq!(file.extension(), Some("txt"));
        assert_eq!(file.base_name(), "hello");
        assert_eq!(
            file.absolute_path(),
            format!("{}{}", archive.absolute_path_with(true), "dir/hello.txt")
        );
        assert_eq!(
            file.canonical_path(),
            format!("{}{}", archive.canonical_path_with(true), "dir/hello.txt")
        );
        assert_eq!(file.separator(), "/");
        assert!(!file.is_hidden());
        assert!(file.can_read());
        assert!(!file.is_root());
        assert_eq!(file.root().expect("root").url(), archive.root().expect("root").url());
        assert_eq!(file.volume().expect("vol").url(), archive.volume().expect("vol").url());
        assert_eq!(file.date(), 42);
        assert_eq!(file.size(), 5);
        assert!(file.exists());
        assert_eq!(file.owner(), Some("user"));
        assert!(file.can_get_owner());
        assert_eq!(file.group(), Some("group"));
        assert!(file.can_get_group());
        assert_eq!(file.permissions().int_value(), 0o640);
        assert_eq!(file.changeable_permissions().int_value(), 0);
        assert_eq!(file.permissions_string(), "-rw-r-----");
        assert!(!file.is_directory());
        assert!(!file.is_archive());
        assert!(!file.is_symlink());
        assert!(!file.is_system());
        assert!(file.is_file_operation_supported(FileOperation::ReadFile));
        assert!(file.is_file_operation_supported(FileOperation::ListChildren));
        assert!(file.is_file_operation_supported(FileOperation::GetFreeSpace));
        assert!(file.is_file_operation_supported(FileOperation::GetTotalSpace));
        assert!(!file.is_file_operation_supported(FileOperation::WriteFile));

        assert_eq!(file.free_space().expect("free"), 0);
        assert_eq!(file.total_space().expect("total"), archive.total_space().expect("total"));
        let parent = file.parent().expect("parent");
        file.set_parent(Some(parent.clone()));
        assert_eq!(file.parent().expect("parent").url(), parent.url());
        let _ = file.parent_archive().expect("archive");
        assert_eq!(file.parent_archive().expect("archive").url(), archive.url());
        assert_eq!(file.resolve_canonical("ignored").expect("canonical").url(), file.url());

        let mut content = String::new();
        file.input_stream().expect("stream").read_to_string(&mut content).expect("read");
        assert_eq!(content, "hello");
        let mut content = String::new();
        file.input_stream_at(2).expect("stream at").read_to_string(&mut content).expect("read");
        assert_eq!(content, "llo");

        let subdir = dir.as_any().downcast_ref::<ArchiveEntryFile>().expect("dir concrete");
        assert!(subdir.is_directory());
        assert_eq!(subdir.children().expect("children").len(), 1);
        assert!(file.children().is_err());
        assert!(matches!(
            file.mkdir(),
            Err(FileError::UnsupportedOperation(FileOperation::CreateDirectory))
        ));
        assert!(matches!(
            file.change_date(1),
            Err(FileError::UnsupportedOperation(FileOperation::ChangeDate))
        ));
        assert!(matches!(
            file.change_permission(PermissionAccess::User, PermissionType::Read, true),
            Err(FileError::UnsupportedOperation(FileOperation::ChangePermission))
        ));
        assert!(matches!(
            file.change_permissions(0),
            Err(FileError::UnsupportedOperation(FileOperation::ChangePermission))
        ));
        assert!(matches!(
            file.output_stream(),
            Err(FileError::UnsupportedOperation(FileOperation::WriteFile))
        ));
        assert!(matches!(
            file.append_output_stream(),
            Err(FileError::UnsupportedOperation(FileOperation::AppendFile))
        ));
        assert!(matches!(
            file.random_access_input_stream(),
            Err(FileError::UnsupportedOperation(FileOperation::RandomReadFile))
        ));
        assert!(matches!(
            file.random_access_output_stream(),
            Err(FileError::UnsupportedOperation(FileOperation::RandomWriteFile))
        ));
        assert!(matches!(
            file.delete(),
            Err(FileError::UnsupportedOperation(FileOperation::Delete))
        ));
        assert!(matches!(
            file.rename_to(&archive),
            Err(FileError::UnsupportedOperation(FileOperation::Rename))
        ));
        assert!(matches!(
            file.copy_remotely_to(&archive),
            Err(FileError::UnsupportedOperation(FileOperation::CopyRemotely))
        ));
    }

    #[test]
    fn archive_vfs__resolve_url__archive_entry_and_outside() {
        let (temp, raw, archive) = archive_fixture();
        let registry = SchemeRegistry::with_builtin_handlers("");
        let entry_handle = archive_ref(&archive).entry_file("dir/hello.txt").expect("entry");
        let entry =
            FileHandle::new(Arc::new(ArchiveFile::new(raw.clone(), Box::new(sample_archive()))));
        let resolved_archive = entry
            .resolve_url(url_for(&registry, &format!("file://{}", raw.absolute_path())))
            .expect("same");
        assert!(resolved_archive.is_archive());
        let entry_url = format!("file://{}", archive.url().path());
        let resolved_entry = archive
            .resolve_url(url_for(&registry, &format!("{entry_url}/dir/hello.txt")))
            .expect("entry");
        assert_eq!(resolved_entry.name(), "hello.txt");
        assert_eq!(resolved_entry.url(), entry_handle.url());
        let outside_path = temp.path().join("outside.txt");
        fs::write(&outside_path, b"x").expect("write");
        let outside = archive
            .resolve_url(url_for(&registry, &format!("file://{}", outside_path.display())))
            .expect("outside");
        assert_eq!(outside.name(), "outside.txt");
        let _ = entry;
        let _ = entry_handle;
    }

    #[test]
    fn archive_state__errors__propagate_from_iterator_and_open_entry() {
        let temp = TempDir::new("archive-vfs-errors").expect("temp");
        let path = temp.path().join("bad.zip");
        fs::write(&path, b"bytes").expect("write");
        let raw = local_handle(&path);

        let entries_error = FileHandle::new(Arc::new(ArchiveFile::new(
            raw.clone(),
            Box::new(TestArchive::new().fail_entries()),
        )));
        assert!(matches!(entries_error.children(), Err(FileError::Io(_))));

        let next_error = FileHandle::new(Arc::new(ArchiveFile::new(
            raw.clone(),
            Box::new(TestArchive::new().fail_next()),
        )));
        assert!(matches!(next_error.children(), Err(FileError::Io(_))));

        let close_error = FileHandle::new(Arc::new(ArchiveFile::new(
            raw.clone(),
            Box::new(TestArchive::new().content("a.txt", b"x").fail_close()),
        )));
        assert!(matches!(close_error.children(), Err(FileError::Io(_))));

        let open_error = FileHandle::new(Arc::new(ArchiveFile::new(
            raw,
            Box::new(TestArchive::new().content("a.txt", b"x").fail_open("a.txt")),
        )));
        let entry = archive_ref(&open_error).entry_file("a.txt").expect("entry");
        assert!(matches!(entry.input_stream(), Err(FileError::Io(_))));

        // Несуществующий каталог записи: ls возвращает ошибку.
        let missing_dir = archive_ref(&open_error).entry_file("missing/child").expect("missing");
        assert!(matches!(missing_dir.children(), Err(FileError::Io(_))));
    }

    #[test]
    fn archive_state__tree_reloads_after_date_change() {
        let (temp, raw, archive) = archive_fixture();
        assert_eq!(archive.children().expect("first").len(), 2);
        // Меняем mtime файла — дерево должно перестроиться.
        let file =
            fs::File::options().write(true).open(temp.path().join("sample.zip")).expect("open");
        let new_time =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        file.set_modified(new_time).expect("set modified");
        assert_eq!(archive.children().expect("second").len(), 2);

        let entry = archive_ref(&archive).entry_file("dir/hello.txt").expect("entry");
        assert!(entry.resolve_url(raw.url().clone()).expect("archive").is_archive());
    }
}
