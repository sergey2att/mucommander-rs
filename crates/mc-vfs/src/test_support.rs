//! Общие тестовые заглушки `mc-vfs` (только `cfg(test)`).

use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};

use mc_io::{RandomAccessRead, RandomAccessWrite};

use crate::error::FileError;
use crate::factory::ProtocolProvider;
use crate::file::{File, FileHandle, FileOperation, extension_of};
use crate::file_url::FileUrl;
use crate::permissions::{
    FilePermissions, PermissionAccess, PermissionBits, PermissionType, SimpleFilePermissions,
};
use crate::scheme::SchemeRegistry;

/// Считающий тестовый файл с детерминированными значениями (аналог
/// `CountingFile`/`ProxyProbeFile` из фикстур).
#[allow(clippy::struct_excessive_bools)] // тестовая заглушка с независимыми флагами
#[derive(Debug)]
pub struct CountingFile {
    url: FileUrl,
    name: String,
    canonical_path: String,
    calls: Mutex<BTreeMap<&'static str, usize>>,
    exists: bool,
    fail: bool,
    stored_parent: Mutex<Option<FileHandle>>,
    fixed_parent: Option<FileHandle>,
    fixed_root: Option<FileHandle>,
    fixed_volume: Option<FileHandle>,
    fixed_canonical: Option<FileHandle>,
    fixed_children: Vec<FileHandle>,
    permissions: SimpleFilePermissions,
    changeable: SimpleFilePermissions,
    date: AtomicI64,
    directory: bool,
    archive: bool,
    size: i64,
    owner: Option<String>,
    group: Option<String>,
    absolute_path: Option<String>,
}

impl CountingFile {
    /// Создаёт файл для `url`; `name`/пути выводятся из URL.
    pub fn new(url: FileUrl, exists: bool) -> Self {
        let name = url.filename().or_else(|| url.host()).unwrap_or("").to_owned();
        let path = url.to_string_with(false, false);
        Self {
            url,
            name,
            canonical_path: path,
            calls: Mutex::new(BTreeMap::new()),
            exists,
            fail: false,
            stored_parent: Mutex::new(None),
            fixed_parent: None,
            fixed_root: None,
            fixed_volume: None,
            fixed_canonical: None,
            fixed_children: Vec::new(),
            permissions: SimpleFilePermissions::with_mask(0o750, 0o770),
            changeable: SimpleFilePermissions::with_mask(0o700, 0o700),
            date: AtomicI64::new(1_700_000_000_123),
            directory: true,
            archive: false,
            size: 42,
            owner: Some("owner-name".to_owned()),
            group: Some("group-name".to_owned()),
            absolute_path: None,
        }
    }

    /// Задаёт канонический путь.
    pub fn with_canonical_path(mut self, canonical_path: &str) -> Self {
        self.canonical_path = canonical_path.to_owned();
        self
    }

    /// Задаёт родителя.
    pub fn with_parent(mut self, parent: FileHandle) -> Self {
        self.fixed_parent = Some(parent);
        self
    }

    /// Задаёт корень.
    pub fn with_root(mut self, root: FileHandle) -> Self {
        self.fixed_root = Some(root);
        self
    }

    /// Задаёт том.
    pub fn with_volume(mut self, volume: FileHandle) -> Self {
        self.fixed_volume = Some(volume);
        self
    }

    /// Задаёт результат канонического файла.
    pub fn with_canonical_file(mut self, canonical: FileHandle) -> Self {
        self.fixed_canonical = Some(canonical);
        self
    }

    /// Задаёт детей каталога.
    pub fn with_children(mut self, children: Vec<FileHandle>) -> Self {
        self.fixed_children = children;
        self
    }

    /// Устанавливает дату модификации, возвращаемую `date()`.
    pub fn set_date(&self, date: i64) {
        self.date.store(date, Ordering::Relaxed);
    }

    /// Задаёт флаг каталога для `is_directory()`.
    pub fn with_directory(mut self, directory: bool) -> Self {
        self.directory = directory;
        self
    }

    /// Задаёт флаг архива для `is_archive()`.
    pub fn with_archive(mut self, archive: bool) -> Self {
        self.archive = archive;
        self
    }

    /// Задаёт размер для `size()`.
    pub fn with_size(mut self, size: i64) -> Self {
        self.size = size;
        self
    }

    /// Задаёт владельца для `owner()`.
    pub fn with_owner(mut self, owner: Option<&str>) -> Self {
        self.owner = owner.map(str::to_owned);
        self
    }

    /// Задаёт группу для `group()`.
    pub fn with_group(mut self, group: Option<&str>) -> Self {
        self.group = group.map(str::to_owned);
        self
    }

    /// Задаёт права для `permissions()`.
    pub fn with_permissions(mut self, permissions: SimpleFilePermissions) -> Self {
        self.permissions = permissions;
        self
    }

    /// Задаёт результат `absolute_path()`.
    pub fn with_absolute_path(mut self, absolute_path: &str) -> Self {
        self.absolute_path = Some(absolute_path.to_owned());
        self
    }

    /// Включает ошибки I/O в `root`/`free_space`/`total_space`/`resolve_canonical`.
    pub fn with_failing(mut self) -> Self {
        self.fail = true;
        self
    }

    /// Число обращений к методу `name`.
    pub fn hits(&self, name: &str) -> usize {
        self.calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(name)
            .copied()
            .unwrap_or(0)
    }

    fn hit(&self, name: &'static str) {
        *self
            .calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(name)
            .or_insert(0) += 1;
    }

    fn clone_for_url(&self, url: &FileUrl) -> Self {
        let mut clone = Self::new(url.clone(), self.exists);
        clone.fail = self.fail;
        clone.permissions = self.permissions;
        clone.changeable = self.changeable;
        clone.directory = self.directory;
        clone.archive = self.archive;
        clone.size = self.size;
        clone.owner.clone_from(&self.owner);
        clone.group.clone_from(&self.group);
        clone.absolute_path.clone_from(&self.absolute_path);
        clone.canonical_path = url.to_string_with(false, false);
        clone
    }

    fn check_fail(&self, message: &'static str) -> Result<(), FileError> {
        if self.fail { Err(io::Error::other(message).into()) } else { Ok(()) }
    }
}

impl File for CountingFile {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn url(&self) -> &FileUrl {
        &self.url
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        self.hit("resolve_url");
        Ok(FileHandle::new(Arc::new(self.clone_for_url(&url))))
    }

    fn resolve_canonical(&self, canonical_location: &str) -> Result<FileHandle, FileError> {
        self.hit("getCanonicalFile");
        if self.fail {
            return Err(io::Error::other("canonical failure").into());
        }
        if let Some(canonical) = &self.fixed_canonical {
            return Ok(canonical.clone());
        }
        let registry = SchemeRegistry::with_builtin_handlers("");
        let url = FileUrl::parse(canonical_location, &registry)?;
        Ok(FileHandle::new(Arc::new(self.clone_for_url(&url))))
    }

    fn name(&self) -> &str {
        self.hit("getName");
        &self.name
    }

    fn extension(&self) -> Option<&str> {
        self.hit("getExtension");
        extension_of(&self.name)
    }

    fn absolute_path(&self) -> String {
        self.hit("getAbsolutePath");
        self.absolute_path.clone().unwrap_or_else(|| self.url.to_string_with(false, false))
    }

    fn canonical_path(&self) -> String {
        self.hit("getCanonicalPath");
        self.canonical_path.clone()
    }

    fn is_hidden(&self) -> bool {
        self.hit("isHidden");
        true
    }

    fn root(&self) -> Result<FileHandle, FileError> {
        self.hit("getRoot");
        self.check_fail("root failure")?;
        if let Some(root) = &self.fixed_root {
            return Ok(root.clone());
        }
        let mut root_url = self.url.clone();
        root_url.set_path("/");
        self.resolve_url(root_url)
    }

    fn is_root(&self) -> bool {
        self.hit("isRoot");
        false
    }

    fn volume(&self) -> Result<FileHandle, FileError> {
        self.hit("getVolume");
        self.check_fail("volume failure")?;
        if let Some(volume) = &self.fixed_volume {
            return Ok(volume.clone());
        }
        let mut root_url = self.url.clone();
        root_url.set_path("/");
        self.resolve_url(root_url)
    }

    fn is_file_operation_supported(&self, operation: FileOperation) -> bool {
        matches!(
            operation,
            FileOperation::ReadFile | FileOperation::GetFreeSpace | FileOperation::GetTotalSpace
        )
    }

    fn date(&self) -> i64 {
        self.hit("getDate");
        self.date.load(Ordering::Relaxed)
    }

    fn change_date(&self, _last_modified_ms: i64) -> Result<(), FileError> {
        Ok(())
    }

    fn size(&self) -> i64 {
        self.hit("getSize");
        self.size
    }

    fn parent(&self) -> Option<FileHandle> {
        self.hit("getParent");
        self.stored_parent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .or_else(|| self.fixed_parent.clone())
    }

    fn set_parent(&self, parent: Option<FileHandle>) {
        *self.stored_parent.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = parent;
    }

    fn exists(&self) -> bool {
        self.hit("exists");
        self.exists
    }

    fn owner(&self) -> Option<&str> {
        self.hit("getOwner");
        self.owner.as_deref()
    }

    fn can_get_owner(&self) -> bool {
        true
    }

    fn group(&self) -> Option<&str> {
        self.hit("getGroup");
        self.group.as_deref()
    }

    fn can_get_group(&self) -> bool {
        true
    }

    fn permissions(&self) -> &dyn FilePermissions {
        self.hit("getPermissions");
        &self.permissions
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        self.hit("getChangeablePermissions");
        &self.changeable
    }

    fn change_permission(
        &self,
        _access: PermissionAccess,
        _permission: PermissionType,
        _enabled: bool,
    ) -> Result<(), FileError> {
        Ok(())
    }

    fn permissions_string(&self) -> String {
        self.hit("getPermissionsString");
        "cached-perms".to_owned()
    }

    fn is_directory(&self) -> bool {
        self.hit("isDirectory");
        self.directory
    }

    fn is_archive(&self) -> bool {
        self.hit("isArchive");
        self.archive
    }

    fn is_symlink(&self) -> bool {
        self.hit("isSymlink");
        false
    }

    fn is_system(&self) -> bool {
        self.hit("isSystem");
        false
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        self.hit("ls");
        self.check_fail("children failure")?;
        Ok(self.fixed_children.clone())
    }

    fn mkdir(&self) -> Result<(), FileError> {
        self.check_fail("mkdir failure")
    }

    fn input_stream(&self) -> Result<Box<dyn std::io::Read + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ReadFile))
    }

    fn output_stream(&self) -> Result<Box<dyn std::io::Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::WriteFile))
    }

    fn append_output_stream(&self) -> Result<Box<dyn std::io::Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::AppendFile))
    }

    fn random_access_input_stream(&self) -> Result<Box<dyn RandomAccessRead + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomReadFile))
    }

    fn random_access_output_stream(&self) -> Result<Box<dyn RandomAccessWrite + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomWriteFile))
    }

    fn delete(&self) -> Result<(), FileError> {
        Ok(())
    }

    fn rename_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Ok(())
    }

    fn copy_remotely_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Ok(())
    }

    fn free_space(&self) -> Result<i64, FileError> {
        self.hit("getFreeSpace");
        self.check_fail("free space failure")?;
        Ok(1000)
    }

    fn total_space(&self) -> Result<i64, FileError> {
        self.hit("getTotalSpace");
        self.check_fail("total space failure")?;
        Ok(2000)
    }
}

/// Тестовый провайдер: считает вызовы и возвращает [`CountingFile`].
pub struct TestProvider {
    calls: AtomicUsize,
    exists: AtomicBool,
}

impl TestProvider {
    /// Провайдер с `exists = false`.
    pub fn new() -> Self {
        Self { calls: AtomicUsize::new(0), exists: AtomicBool::new(false) }
    }

    /// Число вызовов `get_file`.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::Relaxed)
    }

    /// Управляет результатом `exists()` у создаваемых файлов.
    pub fn set_exists(&self, exists: bool) {
        self.exists.store(exists, Ordering::Relaxed);
    }
}

impl ProtocolProvider for TestProvider {
    fn get_file(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let exists = self.exists.load(Ordering::Relaxed);
        Ok(FileHandle::new(Arc::new(CountingFile::new(url, exists))))
    }
}
