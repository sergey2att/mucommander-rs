//! `NullableFile`: файл-заглушка для несуществующих локаций.
//!
//! Порт `com.mucommander.core.NullableFile`. Используется `LocationChanger`
//! (`getWorkableLocation`), когда по URL не удалось получить файл: внешние
//! библиотеки в Java возвращают для несуществующих путей `null`, а для
//! отображения такой локации нужен `AbstractFile`.
//!
//! Квирки Java-оригинала воспроизведены и закреплены golden-фикстурой
//! `core/nullable_file.tsv`:
//!
//! - `isFileOperationSupported` возвращает `true` для всех операций: методы
//!   `NullableFile` не помечены `@UnsupportedFileOperation`, поэтому рефлексия
//!   Java считает операции поддерживаемыми;
//! - `getInputStream`/`getOutputStream`/`getRandomAccessInputStream`/
//!   `getRandomAccessOutputStream` бросают `UnsupportedFileOperationException`
//!   с перепутанными операциями (`WRITE_FILE`/`READ_FILE`/`RANDOM_WRITE_FILE`/
//!   `RANDOM_READ_FILE`);
//! - `mkdir` — no-op (пустое тело метода), `getPermissions`/
//!   `getChangeablePermissions` — `null` (в Rust — пустые
//!   [`EMPTY_FILE_PERMISSIONS`]/[`EMPTY_PERMISSION_BITS`]);
//! - `getRoot` в Java разрешает URL через `FileFactory`, то есть для схемы
//!   `file` возвращает настоящий локальный корень `/`, а не `NullableFile`;
//! - `getParent` всегда `null`, `setParent` ничего не делает.
//!
//! Отличие от Java: `getUnderlyingFileObject`/`getCustomExtension` в Rust не
//! портированы (у `File`/`FileHandle` нет такого API — см. `docs/BACKLOG.md`
//! #77).

use std::any::Any;
use std::io::{Read, Write};
use std::sync::Arc;

use mc_io::{RandomAccessRead, RandomAccessWrite};
use mc_vfs::{
    EMPTY_FILE_PERMISSIONS, EMPTY_PERMISSION_BITS, File, FileError, FileHandle, FileOperation,
    FilePermissions, FileUrl, PermissionAccess, PermissionBits, PermissionType, SchemeRegistry,
};
use mc_vfs_local::LocalFile;

/// Файл, представляющий несуществующую локацию (`NullableFile`).
#[derive(Debug)]
pub struct NullableFile {
    url: FileUrl,
}

impl NullableFile {
    /// Создаёт заглушку для URL.
    #[must_use]
    pub const fn new(url: FileUrl) -> Self {
        Self { url }
    }

    /// Создаёт заглушку для URL и оборачивает её в [`FileHandle`].
    #[must_use]
    pub fn handle(url: FileUrl) -> FileHandle {
        FileHandle::new(Arc::new(Self::new(url)))
    }
}

impl File for NullableFile {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn url(&self) -> &FileUrl {
        &self.url
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        Ok(Self::handle(url))
    }

    fn resolve_canonical(&self, canonical_location: &str) -> Result<FileHandle, FileError> {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let mut url = FileUrl::parse(canonical_location, &registry)?;
        url.set_credentials(self.url.credentials().cloned());
        url.import_properties(&self.url);
        self.resolve_url(url)
    }

    /// Корень файловой системы (`getRoot`): как в Java, URL с путём `/`
    /// разрешается фабрикой, поэтому для схемы `file` это настоящий
    /// `LocalFile` `/`, а не заглушка.
    fn root(&self) -> Result<FileHandle, FileError> {
        let mut root_url = self.url.clone();
        root_url.set_path("/");
        if self.url.scheme() == mc_vfs::protocol::FILE {
            return Ok(FileHandle::new(Arc::new(LocalFile::from_url(root_url)?)));
        }
        self.resolve_url(root_url)
    }

    fn change_date(&self, _last_modified_ms: i64) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ChangeDate))
    }

    fn date(&self) -> i64 {
        0
    }

    fn size(&self) -> i64 {
        -1
    }

    fn parent(&self) -> Option<FileHandle> {
        None
    }

    fn set_parent(&self, _parent: Option<FileHandle>) {}

    fn exists(&self) -> bool {
        false
    }

    fn owner(&self) -> Option<&str> {
        None
    }

    fn can_get_owner(&self) -> bool {
        false
    }

    fn group(&self) -> Option<&str> {
        None
    }

    fn can_get_group(&self) -> bool {
        false
    }

    fn permissions(&self) -> &dyn FilePermissions {
        &EMPTY_FILE_PERMISSIONS
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        &EMPTY_PERMISSION_BITS
    }

    fn change_permission(
        &self,
        _access: PermissionAccess,
        _permission: PermissionType,
        _enabled: bool,
    ) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ChangePermission))
    }

    fn is_directory(&self) -> bool {
        false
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
        Err(FileError::UnsupportedOperation(FileOperation::ListChildren))
    }

    /// Квирк Java: `mkdir` — пустой метод (не бросает исключение).
    fn mkdir(&self) -> Result<(), FileError> {
        Ok(())
    }

    /// Квирк Java: бросает `UnsupportedFileOperationException(WRITE_FILE)`.
    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::WriteFile))
    }

    /// Квирк Java: бросает `UnsupportedFileOperationException(READ_FILE)`.
    fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::ReadFile))
    }

    fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::AppendFile))
    }

    /// Квирк Java: бросает `UnsupportedFileOperationException(RANDOM_WRITE_FILE)`.
    fn random_access_input_stream(&self) -> Result<Box<dyn RandomAccessRead + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomWriteFile))
    }

    /// Квирк Java: бросает `UnsupportedFileOperationException(RANDOM_READ_FILE)`.
    fn random_access_output_stream(&self) -> Result<Box<dyn RandomAccessWrite + Send>, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::RandomReadFile))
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
        Err(FileError::UnsupportedOperation(FileOperation::GetFreeSpace))
    }

    fn total_space(&self) -> Result<i64, FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::GetTotalSpace))
    }

    /// Квирк Java: `isFileOperationSupported` возвращает `true` для всех
    /// операций (методы не помечены `@UnsupportedFileOperation`).
    fn is_file_operation_supported(&self, _operation: FileOperation) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_vfs::{DummyFile, protocol};
    use mc_vfs_local::LocalProtocolProvider;

    fn file_url(location: &str) -> FileUrl {
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        LocalProtocolProvider::register(&mut registry);
        FileUrl::parse(location, &registry).expect("url")
    }

    fn missing() -> FileHandle {
        NullableFile::handle(file_url("file:///nonexistent/path/missing.txt"))
    }

    #[test]
    fn basic_getters__file_url__match_java() {
        let file = missing();
        assert_eq!(file.url().to_string(), "file:///nonexistent/path/missing.txt");
        assert_eq!(file.name(), "missing.txt");
        assert_eq!(file.extension(), Some("txt"));
        assert_eq!(file.base_name(), "missing");
        assert_eq!(file.absolute_path(), "file:///nonexistent/path/missing.txt");
        assert_eq!(file.absolute_path_with(false), "file:///nonexistent/path/missing.txt");
        assert_eq!(file.canonical_path(), "file:///nonexistent/path/missing.txt");
        assert_eq!(file.canonical_path_with(false), "file:///nonexistent/path/missing.txt");
        assert!(!file.exists());
        assert!(!file.is_directory());
        assert!(!file.is_symlink());
        assert!(!file.is_archive());
        assert!(!file.is_system());
        assert!(!file.is_hidden());
        assert!(!file.is_browsable());
        assert!(file.can_read());
        assert!(!file.can_get_owner());
        assert!(!file.can_get_group());
        assert_eq!(file.owner(), None);
        assert_eq!(file.group(), None);
        assert_eq!(file.size(), -1);
        assert_eq!(file.date(), 0);
        assert!(file.parent().is_none());
        let parent = FileHandle::new(Arc::new(DummyFile::new(file_url("file:///parent"))));
        file.set_parent(Some(parent));
        assert!(file.parent().is_none());
        assert_eq!(file.permissions().int_value(), EMPTY_FILE_PERMISSIONS.int_value());
        assert_eq!(file.changeable_permissions().int_value(), EMPTY_PERMISSION_BITS.int_value());
    }

    #[test]
    fn constructor__keeps_url__without_registry() {
        let url = file_url("ftp://host/dir/file.zip");
        let file = NullableFile::new(url);
        assert_eq!(file.url().to_string(), "ftp://host/dir/file.zip");
        assert!(file.as_any().is::<NullableFile>());
        assert!(file.parent().is_none());
    }

    #[test]
    fn resolve_url__other_url__nullable_file() {
        let file = NullableFile::new(file_url("ftp://host/a"));
        let resolved = file.resolve_url(file_url("ftp://host/b")).expect("resolved");
        assert_eq!(resolved.url().to_string(), "ftp://host/b");
        assert!(!resolved.exists());
    }

    #[test]
    fn resolve_canonical__keeps_credentials_and_properties__matches_java() {
        let mut registry = SchemeRegistry::with_builtin_handlers("");
        LocalProtocolProvider::register(&mut registry);
        let mut source = FileUrl::parse("http://user:secret@host/old", &registry).expect("url");
        source.set_property("key", Some("value"));
        let file = NullableFile::new(source);
        let resolved = file.resolve_canonical("http://other/new").expect("canonical");
        assert_eq!(resolved.url().host(), Some("other"));
        assert_eq!(resolved.url().login(), Some("user"));
        assert_eq!(resolved.url().password(), Some("secret"));
        assert_eq!(resolved.url().property("key"), Some("value"));
    }

    #[test]
    fn resolve_canonical__malformed__err() {
        let file = NullableFile::new(file_url("file:///a"));
        let error = file.resolve_canonical("not an url").expect_err("error");
        assert!(matches!(error, FileError::Url(_)));
    }

    #[test]
    fn root__local__real_local_root() {
        let root = missing().root().expect("root");
        assert_eq!(root.absolute_path(), "/");
        assert!(root.as_any().is::<LocalFile>());
        assert!(root.is_directory());
    }

    #[test]
    fn root__remote__nullable_file_at_root_url() {
        let file = NullableFile::new(file_url("ftp://host/dir/file.txt"));
        let root = file.root().expect("root");
        assert_eq!(root.url().to_string(), "ftp://host/");
        assert!(root.as_any().is::<NullableFile>());
    }

    #[test]
    fn operations__unsupported__swapped_operations_as_java() {
        let file = missing();
        let dest = missing();
        let cases: [(FileError, &str); 13] = [
            (file.change_date(0).expect_err("change_date"), "CHANGE_DATE"),
            (
                file.change_permission(PermissionAccess::User, PermissionType::Read, true)
                    .expect_err("change_permission"),
                "CHANGE_PERMISSION",
            ),
            (file.children().expect_err("children"), "LIST_CHILDREN"),
            (file.input_stream().err().expect("input"), "WRITE_FILE"),
            (file.output_stream().err().expect("output"), "READ_FILE"),
            (file.append_output_stream().err().expect("append"), "APPEND_FILE"),
            (file.random_access_input_stream().err().expect("random in"), "RANDOM_WRITE_FILE"),
            (file.random_access_output_stream().err().expect("random out"), "RANDOM_READ_FILE"),
            (file.delete().expect_err("delete"), "DELETE"),
            (file.rename_to(&dest).expect_err("rename"), "RENAME"),
            (file.copy_remotely_to(&dest).expect_err("copy"), "COPY_REMOTELY"),
            (file.free_space().expect_err("free"), "GET_FREE_SPACE"),
            (file.total_space().expect_err("total"), "GET_TOTAL_SPACE"),
        ];
        for (error, expected) in cases {
            match error {
                FileError::UnsupportedOperation(operation) => {
                    assert_eq!(operation.as_str(), expected);
                }
                other => panic!("unexpected error {other:?}"),
            }
        }
    }

    #[test]
    fn mkdir__nullable__noop_ok() {
        assert!(missing().mkdir().is_ok());
    }

    #[test]
    fn is_file_operation_supported__every_operation__true_quirk() {
        let file = missing();
        for operation in [
            FileOperation::ReadFile,
            FileOperation::RandomReadFile,
            FileOperation::WriteFile,
            FileOperation::AppendFile,
            FileOperation::RandomWriteFile,
            FileOperation::CreateDirectory,
            FileOperation::ListChildren,
            FileOperation::Delete,
            FileOperation::CopyRemotely,
            FileOperation::Rename,
            FileOperation::ChangeDate,
            FileOperation::ChangePermission,
            FileOperation::GetFreeSpace,
            FileOperation::GetTotalSpace,
        ] {
            assert!(file.is_file_operation_supported(operation), "{}", operation.as_str());
        }
    }

    #[test]
    fn handle__remote_url__nullable_file_inside() {
        let handle = NullableFile::handle(file_url("s3://bucket/key"));
        assert_eq!(handle.url().scheme(), protocol::S3);
        assert!(handle.ancestor_of::<NullableFile>().is_some());
    }
}
