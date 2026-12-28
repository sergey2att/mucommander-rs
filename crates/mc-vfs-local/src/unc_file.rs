//! UNC-файл Windows (`UNCFile` Java-оригинала): путь `\\host\share[\...]`.
//!
//! Модель пути платформонезависима (строки с разделителем `\`), чтобы её
//! можно было тестировать на Unix; [`LocalProtocolProvider`](crate::LocalProtocolProvider)
//! создаёт `UncFile` только на Windows для URL с хостом, отличным от
//! `localhost`. Файловые операции используют `std::fs` по построенному пути,
//! поэтому на Unix они работают с относительным именем и обычно завершаются
//! ошибкой (как Java-оригинал, который на Unix бросает `IOException` уже в
//! конструкторе из-за неабсолютного пути).
//!
//! Отличия от Java-оригинала:
//!
//! - `Kernel32.MoveFileEx`/`GetDriveType` не портированы (Windows после MVP):
//!   `renameTo` использует `std::fs::rename`, `guessRemovableDrive` отсутствует;
//! - `isHidden` на Unix проверяет имя по `.` (на Windows — атрибут `HIDDEN`);
//! - `getVolume` использует `LocalFile::get_volumes`/`select_volume`.

use std::fs::{self, File as FsFile, OpenOptions};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use mc_vfs::file::{File, FileHandle, FileOperation, check_rename_prerequisites};
use mc_vfs::file_url::FileUrl;
use mc_vfs::permissions::{
    FilePermissions, GroupedPermissionBits, PermissionAccess, PermissionBits, PermissionType,
};
use mc_vfs::{DEFAULT_SEPARATOR, FileError, LOCALHOST};

use crate::fs_ops::{self, ParentCache};
use crate::local_file::{LocalFile, VolumeSelection, select_volume};
use crate::permissions::{self, LocalFilePermissions};
use crate::streams::{LocalRandomAccessInput, LocalRandomAccessOutput};

/// Разделитель пути UNC (`UNCFile.SEPARATOR`).
pub const SEPARATOR: &str = "\\";

/// Изменяемые права UNC-файла (`CHANGEABLE_PERMISSIONS = 0200`, read-only).
static CHANGEABLE_PERMISSIONS: GroupedPermissionBits = GroupedPermissionBits::new(0o200);

/// UNC-файл Windows (`UNCFile` Java-оригинала).
#[derive(Debug)]
pub struct UncFile {
    url: FileUrl,
    path: PathBuf,
    abs_path: String,
    name: String,
    parent: Mutex<ParentCache>,
    permissions: LocalFilePermissions,
}

impl UncFile {
    /// Создаёт UNC-файл по URL вида `file://host/share[/path]`.
    ///
    /// # Errors
    ///
    /// [`FileError::Io`] с `InvalidInput`, если URL не задаёт хост и share
    /// (или хост равен `localhost` — это локальный, а не UNC-путь).
    pub fn from_url(url: FileUrl) -> Result<Self, FileError> {
        let host = url.host().unwrap_or_default();
        let mut abs_path =
            format!("{SEPARATOR}{SEPARATOR}{host}{}", url.path().replace('/', SEPARATOR));
        if abs_path.ends_with(SEPARATOR) {
            abs_path.pop();
        }
        let parts: Vec<&str> = abs_path.split(SEPARATOR).collect();
        let parsed_host = parts.get(2).copied().unwrap_or_default();
        let share = parts.get(3).copied().unwrap_or_default();
        if parsed_host.is_empty() || parsed_host == LOCALHOST || share.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid UNC path").into());
        }
        let name = unc_name(&abs_path);
        let path = PathBuf::from(&abs_path);
        let permissions = LocalFilePermissions::new(path.clone());
        Ok(Self { url, path, abs_path, name, parent: Mutex::new(ParentCache::new()), permissions })
    }

    /// Путь файла в локальной ФС (на Windows — UNC-путь `\\host\share\...`).
    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

/// Имя UNC-файла: для корня `\\host\share` — весь `abs_path` (как
/// `UNCFile.getName`), иначе последний компонент.
fn unc_name(abs_path: &str) -> String {
    if is_unc_root(abs_path) {
        abs_path.to_owned()
    } else {
        abs_path.rsplit(SEPARATOR).next().unwrap_or(abs_path).to_owned()
    }
}

/// Корень UNC-шары: не больше трёх разделителей (`UNCFile.isRoot`).
fn is_unc_root(abs_path: &str) -> bool {
    abs_path.matches(SEPARATOR).count() <= 3
}

impl File for UncFile {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn url(&self) -> &FileUrl {
        &self.url
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        Ok(FileHandle::new(Arc::new(Self::from_url(url)?)))
    }

    fn resolve_canonical(&self, canonical_location: &str) -> Result<FileHandle, FileError> {
        #[cfg(windows)]
        {
            let registry = mc_vfs::scheme::SchemeRegistry::with_builtin_handlers("");
            let mut url = FileUrl::parse(canonical_location, &registry)?;
            url.set_credentials(self.url.credentials().cloned());
            url.import_properties(&self.url);
            self.resolve_url(url)
        }
        #[cfg(not(windows))]
        {
            let mut url = self.url.clone();
            url.set_path(canonical_location);
            self.resolve_url(url)
        }
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn absolute_path(&self) -> String {
        if self.is_directory() && !self.abs_path.ends_with(SEPARATOR) {
            format!("{}{SEPARATOR}", self.abs_path)
        } else {
            self.abs_path.clone()
        }
    }

    fn canonical_path(&self) -> String {
        fs_ops::canonicalize_local(&self.path).map_or_else(
            |_| self.abs_path.clone(),
            |canonical| {
                let mut canonical = canonical.to_string_lossy().into_owned();
                if self.is_directory() && !canonical.ends_with(SEPARATOR) {
                    canonical.push_str(SEPARATOR);
                }
                canonical
            },
        )
    }

    fn separator(&self) -> &str {
        SEPARATOR
    }

    fn is_hidden(&self) -> bool {
        #[cfg(unix)]
        {
            self.name.starts_with('.')
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;

            const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
            fs::metadata(&self.path)
                .map(|metadata| metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
                .unwrap_or(false)
        }
    }

    fn parent(&self) -> Option<FileHandle> {
        let mut cached = self.parent.lock().unwrap_or_else(PoisonError::into_inner);
        let is_root = self.is_root();
        let url = self.url.clone();
        cached.resolve(|| {
            if is_root {
                None
            } else {
                url.parent().and_then(|parent_url| self.resolve_url(parent_url).ok())
            }
        })
    }

    fn set_parent(&self, parent: Option<FileHandle>) {
        self.parent.lock().unwrap_or_else(PoisonError::into_inner).set(parent);
    }

    fn volume(&self) -> Result<FileHandle, FileError> {
        let mut this_path = self.absolute_path();
        if !this_path.ends_with(SEPARATOR) {
            this_path.push_str(SEPARATOR);
        }
        let volumes = LocalFile::get_volumes();
        match select_volume(&volumes, &this_path) {
            VolumeSelection::This => self.resolve_url(self.url.clone()),
            VolumeSelection::Volume(index) => Ok(volumes[index].clone()),
            VolumeSelection::Root => self.root(),
        }
    }

    fn is_file_operation_supported(&self, operation: FileOperation) -> bool {
        operation != FileOperation::CopyRemotely
    }

    fn date(&self) -> i64 {
        fs_ops::file_date(&self.path)
    }

    fn change_date(&self, last_modified_ms: i64) -> Result<(), FileError> {
        fs_ops::set_file_date(&self.path, last_modified_ms)
    }

    fn size(&self) -> i64 {
        fs_ops::file_size(&self.path)
    }

    fn exists(&self) -> bool {
        self.path.exists()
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
        &self.permissions
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        &CHANGEABLE_PERMISSIONS
    }

    fn change_permission(
        &self,
        access: PermissionAccess,
        permission: PermissionType,
        enabled: bool,
    ) -> Result<(), FileError> {
        permissions::change_permission(&self.path, access, permission, enabled)
    }

    fn is_directory(&self) -> bool {
        self.path.is_dir()
    }

    fn is_archive(&self) -> bool {
        false
    }

    fn is_symlink(&self) -> bool {
        // Java-оригинал: NTFS junction/симлинки под UNC не поддерживаются.
        false
    }

    fn is_system(&self) -> bool {
        false
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        let entries = fs::read_dir(&self.path)?;
        let base_path = if self.url.path().ends_with(DEFAULT_SEPARATOR) {
            self.url.path().to_owned()
        } else {
            format!("{}{DEFAULT_SEPARATOR}", self.url.path())
        };
        let mut children = Vec::new();
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let mut child_url = self.url.clone();
            child_url.set_path(&format!("{base_path}{name}"));
            let child = Self::from_url(child_url)?;
            children.push(FileHandle::new(Arc::new(child)));
        }
        Ok(children)
    }

    fn mkdir(&self) -> Result<(), FileError> {
        fs::create_dir(&self.path)?;
        Ok(())
    }

    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
        Ok(Box::new(FsFile::open(&self.path)?))
    }

    fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        Ok(Box::new(FsFile::create(&self.path)?))
    }

    fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        let file = OpenOptions::new().append(true).create(true).open(&self.path)?;
        Ok(Box::new(file))
    }

    fn random_access_input_stream(
        &self,
    ) -> Result<Box<dyn mc_io::RandomAccessRead + Send>, FileError> {
        Ok(Box::new(LocalRandomAccessInput::open(&self.path)?))
    }

    fn random_access_output_stream(
        &self,
    ) -> Result<Box<dyn mc_io::RandomAccessWrite + Send>, FileError> {
        Ok(Box::new(LocalRandomAccessOutput::open(&self.path)?))
    }

    fn delete(&self) -> Result<(), FileError> {
        fs_ops::delete_path(&self.path)
    }

    fn rename_to(&self, dest: &FileHandle) -> Result<(), FileError> {
        check_rename_prerequisites(self, dest, true, false)?;
        let dest_top = dest.top_ancestor();
        let dest_unc = dest_top.as_any().downcast_ref::<Self>().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "destination is not a UNC file")
        })?;
        if self.root()? != dest_unc.root()? {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "different UNC roots").into());
        }
        // ponytail: на Windows нужен Kernel32.MoveFileEx(REPLACE_EXISTING); до
        // поддержки Windows используется std::fs::rename.
        fs::rename(&self.path, &dest_unc.path)?;
        Ok(())
    }

    fn copy_remotely_to(&self, _dest: &FileHandle) -> Result<(), FileError> {
        Err(FileError::UnsupportedOperation(FileOperation::CopyRemotely))
    }

    fn free_space(&self) -> Result<i64, FileError> {
        Ok(mc_sys_fs::disk_space(&self.path)
            .map_or(0, |space| i64::try_from(space.free).unwrap_or(i64::MAX)))
    }

    fn total_space(&self) -> Result<i64, FileError> {
        Ok(mc_sys_fs::disk_space(&self.path)
            .map_or(0, |space| i64::try_from(space.total).unwrap_or(i64::MAX)))
    }

    fn root(&self) -> Result<FileHandle, FileError> {
        if self.is_root() {
            return self.resolve_url(self.url.clone());
        }
        let parts: Vec<&str> = self.abs_path.split(SEPARATOR).collect();
        let Some(share) = parts.get(3).copied() else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "UNC path has no share").into());
        };
        let mut root_url = self.url.clone();
        root_url.set_path(&format!("/{share}"));
        self.resolve_url(root_url)
    }

    fn is_root(&self) -> bool {
        is_unc_root(&self.abs_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;
    use mc_vfs::scheme::SchemeRegistry;

    fn registry() -> SchemeRegistry {
        SchemeRegistry::with_builtin_handlers("")
    }

    fn unc(location: &str) -> FileHandle {
        let url = FileUrl::parse(location, &registry()).expect("parse url");
        FileHandle::new(Arc::new(UncFile::from_url(url).expect("unc file")))
    }

    #[test]
    fn from_url__valid_unc__builds_windows_path() {
        let url = FileUrl::parse("file://server/share/dir/file.txt", &registry()).expect("url");
        let raw = UncFile::from_url(url).expect("unc file");
        assert_eq!(raw.path(), std::path::Path::new("\\\\server\\share\\dir\\file.txt"));
        let file = FileHandle::new(Arc::new(raw));
        assert!(file.as_any().downcast_ref::<UncFile>().is_some());
        assert_eq!(file.name(), "file.txt");
        assert_eq!(file.separator(), "\\");
        assert_eq!(file.url().host(), Some("server"));
        assert!(!file.is_root());
        assert!(!file.is_symlink());
        assert!(!file.is_archive());
        assert!(!file.is_system());
        assert!(!file.is_hidden());
    }

    #[test]
    fn from_url__root_share__name_and_is_root() {
        let file = unc("file://server/share");
        assert!(file.is_root());
        assert_eq!(file.name(), "\\\\server\\share");
        let nested = unc("file://server/share/");
        assert!(nested.is_root());
        assert_eq!(nested.name(), "\\\\server\\share");
    }

    #[test]
    fn from_url__trailing_separator__stripped() {
        let file = unc("file://server/share/dir/");
        assert_eq!(file.absolute_path_with(false), "\\\\server\\share\\dir");
        assert_eq!(file.name(), "dir");
    }

    #[test]
    fn from_url__invalid_host_or_share__returns_error() {
        for location in ["file://localhost/share", "file://server/", "file://server"] {
            let url = FileUrl::parse(location, &registry()).expect("parse");
            let error = UncFile::from_url(url).expect_err("invalid unc");
            assert!(matches!(error, FileError::Io(_)), "{location}");
        }
        let mut url = FileUrl::parse("file://server/share", &registry()).expect("parse");
        url.set_host(None);
        let error = UncFile::from_url(url).expect_err("missing host");
        assert!(matches!(error, FileError::Io(_)));
    }

    #[test]
    fn root_and_parent__nested_file__points_to_share_root() {
        let nested = unc("file://server/share/dir/file.txt");
        let root = nested.root().expect("root");
        assert!(root.is_root());
        assert_eq!(root.absolute_path(), "\\\\server\\share");
        assert_eq!(root.url().path(), "/share");
        assert!(root.parent().is_none());

        let parent = nested.parent().expect("parent");
        assert_eq!(parent.url().path(), "/share/dir/");
        assert_eq!(parent.name(), "dir");
        assert_eq!(parent.parent().expect("dir parent").name(), "\\\\server\\share");
        assert!(nested.root().expect("root again").root().expect("self root").is_root());
    }

    #[test]
    fn absolute_path__non_directory_and_missing__equals_abs_path() {
        let file = unc("file://server/share/dir");
        assert_eq!(file.absolute_path_with(false), "\\\\server\\share\\dir");
        assert_eq!(file.absolute_path_with(true), "\\\\server\\share\\dir\\");
        let root = unc("file://server/share");
        assert_eq!(root.absolute_path_with(false), "\\\\server\\share");
        assert!(root.absolute_path_with(true).ends_with('\\'));
    }

    #[test]
    fn canonical_path__missing_path_on_unix__falls_back_to_abs_path() {
        let file = unc("file://server/share/dir");
        #[cfg(not(windows))]
        assert_eq!(file.canonical_path(), "\\\\server\\share\\dir");
        let _ = file;
    }

    #[test]
    fn filesystem_state__missing_unc_path__reports_absent() {
        let file = unc("file://nowhere-mc/share/missing-file");
        assert!(!file.exists());
        assert!(!file.is_directory());
        assert_eq!(file.date(), 0);
        assert_eq!(file.size(), 0);
        assert!(file.can_read(), "UNCFile doesn't override canRead: default true");
        assert_eq!(file.free_space().expect("free"), 0);
        assert_eq!(file.total_space().expect("total"), 0);
    }

    fn temp_unc(path: &std::path::Path, abs_path: &str, location: &str) -> FileHandle {
        let url = FileUrl::parse(location, &registry()).expect("url");
        let unc = UncFile {
            url,
            path: path.to_path_buf(),
            abs_path: abs_path.to_owned(),
            name: unc_name(abs_path),
            parent: std::sync::Mutex::new(ParentCache::new()),
            permissions: crate::permissions::LocalFilePermissions::new(path.to_path_buf()),
        };
        FileHandle::new(Arc::new(unc))
    }

    #[test]
    fn owner_group_and_permissions__match_java_defaults() {
        let file = unc("file://server/share/dir");
        assert_eq!(file.owner(), None);
        assert!(!file.can_get_owner());
        assert_eq!(file.group(), None);
        assert!(!file.can_get_group());
        assert_eq!(file.changeable_permissions().int_value(), 0o200);
        assert_eq!(file.permissions().mask().int_value(), 0o700);
        assert_eq!(file.permissions().int_value(), 0);
        assert!(!file.permissions().bit_value(PermissionAccess::User, PermissionType::Read));
    }

    #[test]
    fn change_permission__non_user_access__returns_error() {
        let file = unc("file://server/share/dir");
        let error = file
            .change_permission(PermissionAccess::Group, PermissionType::Write, true)
            .expect_err("group access");
        assert!(matches!(error, FileError::Io(_)));
        // USER на несуществующем пути — ошибка файловой системы.
        let error = file
            .change_permission(PermissionAccess::User, PermissionType::Write, true)
            .expect_err("missing path");
        assert!(matches!(error, FileError::Io(_)));
    }

    #[test]
    fn rename_to__foreign_destination__returns_io_error() {
        let dir = TempDir::new("unc-rename-foreign").expect("temp dir");
        let source_path = dir.path().join("source.txt");
        fs::write(&source_path, b"x").expect("write");
        let source = temp_unc(
            &source_path,
            "\\\\server\\share\\source.txt",
            "file://server/share/source.txt",
        );
        let mut dest_url = source.url().clone();
        dest_url.set_path("/share/foreign-dest");
        let dest = FileHandle::new(Arc::new(mc_vfs::DummyFile::new(dest_url)));
        let error = source.rename_to(&dest).expect_err("foreign dest");
        assert!(matches!(error, FileError::Io(_)));
    }

    #[test]
    fn read_operations__missing_unc_path__return_errors() {
        let file = unc("file://nowhere-mc/share/missing-file");
        assert!(matches!(file.input_stream().err(), Some(FileError::Io(_))));
        assert!(matches!(file.random_access_input_stream().err(), Some(FileError::Io(_))));
        assert!(matches!(file.children().err(), Some(FileError::Io(_))));
        assert!(matches!(file.delete().err(), Some(FileError::Io(_))));
        assert!(matches!(file.change_date(1).err(), Some(FileError::Io(_))));
    }

    #[test]
    fn file_operations__temp_files__write_read_mkdir_delete_and_permissions() {
        let dir = TempDir::new("unc-ops").expect("temp dir");
        let file_path = dir.path().join("file.txt");
        let handle =
            temp_unc(&file_path, "\\\\server\\share\\file.txt", "file://server/share/file.txt");
        {
            let mut output = handle.output_stream().expect("output");
            output.write_all(b"hello").expect("write");
        }
        assert_eq!(fs::read(&file_path).expect("read"), b"hello");
        {
            let mut append = handle.append_output_stream().expect("append");
            append.write_all(b" world").expect("append");
        }
        assert_eq!(fs::read(&file_path).expect("read"), b"hello world");
        let mut input = handle.input_stream().expect("input");
        let mut content = String::new();
        input.read_to_string(&mut content).expect("read");
        assert_eq!(content, "hello world");

        let mut random_in = handle.random_access_input_stream().expect("random in");
        random_in.seek(6).expect("seek");
        let mut rest = String::new();
        random_in.read_to_string(&mut rest).expect("read rest");
        assert_eq!(rest, "world");
        let mut random_out = handle.random_access_output_stream().expect("random out");
        random_out.seek(0).expect("seek zero");
        random_out.write_all(b"HELLO").expect("write");
        assert_eq!(fs::read(&file_path).expect("read"), b"HELLO world");

        assert!(handle.total_space().expect("total") > 0);
        assert!(handle.free_space().expect("free") >= 0);
        handle.change_date(1_700_000_000_321).expect("change date");
        assert_eq!(handle.date(), 1_700_000_000_321);
        assert_eq!(handle.size(), 11);
        assert!(handle.exists());
        assert!(handle.canonical_path().ends_with("file.txt"));
        assert!(!handle.is_hidden());

        handle
            .change_permission(PermissionAccess::User, PermissionType::Write, false)
            .expect("clear write");
        assert!(!handle.permissions().bit_value(PermissionAccess::User, PermissionType::Write));
        handle
            .change_permission(PermissionAccess::User, PermissionType::Write, true)
            .expect("set write");
        let error = handle
            .change_permission(PermissionAccess::Other, PermissionType::Write, true)
            .expect_err("non-user access");
        assert!(matches!(error, FileError::Io(_)));

        let canonical_dir = fs::canonicalize(dir.path()).expect("canonical dir");
        let sub_path = dir.path().join("sub");
        let sub = temp_unc(&sub_path, "\\\\server\\share\\sub", "file://server/share/sub");
        sub.mkdir().expect("mkdir");
        assert!(sub_path.is_dir());
        assert!(sub.is_directory());
        assert!(sub.exists());
        assert_eq!(sub.absolute_path_with(false), "\\\\server\\share\\sub");
        assert_eq!(sub.absolute_path_with(true), "\\\\server\\share\\sub\\");
        let canonical = sub.canonical_path();
        assert!(canonical.ends_with('\\'), "{canonical}");
        assert!(
            canonical.contains(&canonical_dir.file_name().unwrap().to_string_lossy().to_string())
        );
        sub.delete().expect("delete subdir");
        assert!(!sub_path.exists());

        handle.delete().expect("delete file");
        assert!(!file_path.exists());
        assert!(matches!(handle.delete().err(), Some(FileError::Io(_))));
    }

    #[test]
    fn operations_support__all_but_copy_remotely__supported() {
        let file = unc("file://server/share/dir");
        assert!(file.is_file_operation_supported(FileOperation::ReadFile));
        assert!(file.is_file_operation_supported(FileOperation::Rename));
        assert!(!file.is_file_operation_supported(FileOperation::CopyRemotely));
        let dest = unc("file://server/share/other");
        assert!(matches!(
            file.copy_remotely_to(&dest).err(),
            Some(FileError::UnsupportedOperation(FileOperation::CopyRemotely))
        ));
    }

    #[test]
    fn rename_to__missing_source__returns_transfer_error() {
        let source = unc("file://server/share/missing");
        let dest = unc("file://server/share/dest");
        let error = source.rename_to(&dest).expect_err("missing source");
        assert!(matches!(error, FileError::Transfer(_)));
    }

    #[test]
    fn volume__unc_path__falls_back_to_root_when_no_local_volume_matches() {
        let file = unc("file://server/share/dir");
        let volume = file.volume().expect("volume");
        // На Unix локальные тома не начинаются с "\\", поэтому том — корень UNC.
        #[cfg(not(windows))]
        assert_eq!(volume.url().path(), "/share");
    }

    #[test]
    fn resolve_url_and_canonical__construct_unc_files() {
        let file = unc("file://server/share/dir");
        let child = file
            .resolve_url(FileUrl::parse("file://server/share/other", &registry()).expect("url"))
            .expect("child");
        assert_eq!(child.name(), "other");
        #[cfg(not(windows))]
        {
            let canonical = FileHandle::new(Arc::new(
                UncFile::from_url(
                    FileUrl::parse("file://server/share/dir", &registry()).expect("url"),
                )
                .expect("unc"),
            ));
            let resolved = canonical.resolve_canonical("/share/other").expect("resolved");
            assert_eq!(resolved.name(), "other");
        }
    }

    #[test]
    fn set_parent__overrides_lazy_parent() {
        let file = unc("file://server/share/dir/file");
        let override_parent = unc("file://server/share/override");
        file.set_parent(Some(override_parent.clone()));
        assert_eq!(
            file.parent().map(|parent| parent.url().clone()),
            Some(override_parent.url().clone())
        );
        file.set_parent(None);
        assert!(file.parent().is_none());
    }

    #[test]
    fn absolute_path_and_root__root_handle_returns_itself() {
        let root = unc("file://server/share");
        assert_eq!(root.root().expect("root").url().path(), "/share");
        assert_eq!(root.absolute_path_with(false), "\\\\server\\share");
    }
}
