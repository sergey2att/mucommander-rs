//! Локальный файл (`LocalFile` Java-оригинала).
//!
//! Путь хранится как [`PathBuf`] (из `OsString`, без потерь для не-UTF-8 имён) и
//! как строка `abs_path` для URL-модели; листинг каталога — один `readdir` без
//! `stat` на каждый элемент (атрибуты читаются лениво, как в Java-оригинале).
//!
//! Отличия от Java-оригинала:
//!
//! - `getUnderlyingFileObject()` (`java.io.File`) заменён
//!   [`LocalFile::path`] (`&Path`);
//! - `ls(FilenameFilter)`/`ls(FileFilter)` заменены `mc_filter::ls`
//!   (этап 4.7) с фильтрацией после `children()`; ранняя фильтрация по имени
//!   до создания `FileHandle` не перенесена (бэклог #55);
//! - `isSystem()` на macOS использует `MacOsSystemFolder` (этап 4.8); на
//!   Windows `Kernel32`/`FILE_ATTRIBUTE_SYSTEM` ещё не портирован (после MVP)
//!   и метод возвращает `false`;
//! - `getVolumes()` возвращает детерминированный список без дубликатов вместо
//!   неупорядоченного `HashSet` Java; на Windows список дисков/UNC-томов
//!   отложен до поддержки Windows (после MVP);
//! - `renameTo` использует `std::fs::rename`: на Unix заменяет существующий
//!   файл (как Java), на Windows замена существующего файла отложена вместе с
//!   `MoveFileEx` (после MVP);
//! - `getCanonicalPath()` при ошибке `canonicalize` возвращает `absPath` (как
//!   Java), а для существующих путей — `std::fs::canonicalize` (разрешает
//!   симлинки);
//! - `getParent()` не принимает предсозданный `File` из `ls()`: дети получают
//!   родителя лениво из URL (равенство `FileHandle` всё равно по URL).

use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs::{self, File as FsFile, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use mc_vfs::file::{File, FileHandle, FileOperation, check_rename_prerequisites};
use mc_vfs::file_url::FileUrl;
use mc_vfs::monitor::FileMonitor;
use mc_vfs::permissions::{FilePermissions, PermissionAccess, PermissionBits, PermissionType};
use mc_vfs::protocol;
use mc_vfs::scheme::SchemeRegistry;
use mc_vfs::{DEFAULT_SEPARATOR, FileError, FileStat};

use crate::fs_ops::{self, ParentCache};
use crate::local_monitored_file::LocalMonitoredFile;
use crate::permissions::{self, LocalFilePermissions};
use crate::streams::{LocalRandomAccessInput, LocalRandomAccessOutput};

/// Схема локальных файлов (`LocalFile.SCHEMA`).
pub const SCHEMA: &str = protocol::FILE;

/// Разделитель пути текущей ОС (`File.separator`).
pub const SEPARATOR: &str = if cfg!(windows) { "\\" } else { "/" };

/// Известные UNIX-файловые системы (`LocalFile.KNOWN_UNIX_FS`), для отбора
/// точек монтирования из `/proc/mounts`.
pub const KNOWN_UNIX_FS: [&str; 32] = [
    "adfs", "affs", "autofs", "btrfs", "cifs", "coda", "cramfs", "debugfs", "efs", "ext2", "ext3",
    "ext4", "fuseblk", "hfs", "hfsplus", "hpfs", "iso9660", "jfs", "minix", "msdos", "ncpfs",
    "nfs", "nfs4", "ntfs", "qnx4", "reiserfs", "smbfs", "udf", "ufs", "usbfs", "vfat", "xfs",
];

/// Результат выбора тома для [`LocalFile::volume`].
pub enum VolumeSelection {
    /// Файл сам является томом (`getVolume` возвращает `this`).
    This,
    /// Индекс тома с максимальной глубиной пути.
    Volume(usize),
    /// Ни один том не подошёл — вернуть корень.
    Root,
}

/// Локальный файл (`LocalFile` Java-оригинала).
#[derive(Debug)]
pub struct LocalFile {
    url: FileUrl,
    path: PathBuf,
    abs_path: String,
    name: String,
    parent: Mutex<ParentCache>,
    permissions: LocalFilePermissions,
    owner: OnceLock<String>,
    group: OnceLock<String>,
}

impl LocalFile {
    /// Создаёт локальный файл по URL схемы `file`.
    ///
    /// Путь URL должен быть абсолютным (для не-Unix платформ — с буквой диска).
    /// На macOS путь приводится к NFD (`FileUtils.normalizeWithNFD`), как в
    /// Java-оригинале.
    ///
    /// # Errors
    ///
    /// [`FileError::Io`] с `InvalidInput`, если путь URL не абсолютный.
    pub fn from_url(url: FileUrl) -> Result<Self, FileError> {
        let abs_path = normalize_path_from_url(url.path())?;
        let path = path_buf_from_abs(&abs_path);
        Ok(Self::from_parts(url, path, abs_path))
    }

    /// Создаёт локальный файл по абсолютному пути без разбора локации: `~`,
    /// `..`, `?`, `#` и `:` остаются частью имени (нужно для аргументов
    /// командной строки, которые уже раскрыл shell). Повторные и завершающий
    /// разделители убираются, `..` разрешает ОС.
    ///
    /// # Errors
    ///
    /// [`FileError::Io`] с `InvalidInput`, если путь не абсолютный.
    pub fn from_path(abs_path: &str) -> Result<Self, FileError> {
        if !Path::new(abs_path).is_absolute() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "path is not absolute").into());
        }
        let mut url = FileUrl::parse("file:///", builtin_registry())?;
        url.set_path(abs_path);
        Self::from_url(url)
    }

    /// Создаёт локальный файл по абсолютной локации: `.`/`..` разрешаются
    /// лексически, `~` заменяется на домашний каталог, как в Java-оригинале.
    ///
    /// # Errors
    ///
    /// [`FileError::Url`] при ошибке разбора локации или ошибка
    /// [`LocalFile::from_url`].
    pub fn from_absolute_location(location: &str) -> Result<Self, FileError> {
        let url = FileUrl::parse(location, builtin_registry())?;
        Self::from_url(url)
    }

    /// Хендл записи этого каталога по имени из листинга.
    fn entry_handle(&self, file_name: &OsStr) -> FileHandle {
        let name = file_name.to_string_lossy();
        let child_abs = if self.abs_path.is_empty() {
            format!("{SEPARATOR}{name}")
        } else {
            format!("{}{SEPARATOR}{name}", self.abs_path)
        };
        let mut child_url = self.url.clone();
        child_url.set_path(&child_abs);
        let child = Self::from_parts(child_url, self.path.join(file_name), child_abs);
        FileHandle::new(Arc::new(child))
    }

    /// Быстрый конструктор для листинга: путь и строка `abs_path` уже
    /// нормализованы родителем.
    fn from_parts(url: FileUrl, path: PathBuf, abs_path: String) -> Self {
        let name = name_from_abs(&abs_path);
        let permissions = LocalFilePermissions::new(path.clone());
        Self {
            url,
            path,
            abs_path,
            name,
            parent: Mutex::new(ParentCache::new()),
            permissions,
            owner: OnceLock::new(),
            group: OnceLock::new(),
        }
    }

    /// Путь файла в локальной ФС (`getUnderlyingFileObject` Java-оригинала).
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Использует ли локальная ФС корневые диски (`C:\`) вместо корня `/`
    /// (`LocalFile.hasRootDrives`).
    #[must_use]
    pub const fn has_root_drives() -> bool {
        cfg!(windows)
    }

    /// Домашний каталог пользователя (`LocalFile.getUserHome`): `HOME` на Unix,
    /// `USERPROFILE` на Windows; `None`, если переменная не задана, не UTF-8
    /// или путь не абсолютный.
    #[must_use]
    pub fn get_user_home() -> Option<FileHandle> {
        let value = home_env_value()?;
        let location = value.to_str()?;
        Self::home_from_location(location)
    }

    fn home_from_location(location: &str) -> Option<FileHandle> {
        if location.is_empty() {
            return None;
        }
        let file = Self::from_absolute_location(location).ok()?;
        Some(FileHandle::new(Arc::new(file)))
    }

    /// Все локальные тома (`LocalFile.getVolumes`):
    /// - macOS — подкаталоги `/Volumes`;
    /// - прочие Unix — корень `/` и известные точки монтирования из
    ///   `/proc/mounts`;
    /// - плюс домашний каталог и `~/Desktop` (если существует, каталог и
    ///   читается).
    ///
    /// Список не кэшируется (новые тома видны сразу) и не содержит дубликатов;
    /// порядок детерминирован (в Java — `HashSet`).
    #[must_use]
    pub fn get_volumes() -> Vec<FileHandle> {
        let mut volumes = Vec::new();
        #[cfg(target_os = "macos")]
        add_macos_volumes(&mut volumes);
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            add_root_folder(&mut volumes);
            if let Ok(content) = fs::read_to_string("/proc/mounts") {
                for mount_point in parse_mount_points(&content) {
                    push_local_location(&mut volumes, &mount_point);
                }
            }
        }
        #[cfg(windows)]
        {
            // ponytail: список дисков (GetLogicalDrives) и UNC-тома — вместе с
            // поддержкой Windows после MVP; пока только домашний каталог/Desktop.
        }
        let home = Self::get_user_home();
        if let Some(home) = home.as_ref() {
            push_unique(&mut volumes, home.clone());
        }
        add_desktop_entry(&mut volumes, home.as_ref());
        volumes
    }

    /// Эвристика съёмного носителя (`LocalFile.guessRemovableDrive`).
    ///
    /// На Unix корневых дисков нет и всегда `false`. На Windows `GetDriveType`
    /// не портирован (после MVP): используется слабая эвристика Java —
    /// корень диска, недоступный для записи.
    #[must_use]
    pub fn guess_removable_drive(&self) -> bool {
        Self::has_root_drives() && self.is_root() && !mc_sys_fs::access(&self.path).write
    }

    /// Является ли файл именованным каналом (FIFO): открытие такого файла на
    /// чтение блокируется до появления писателя, поэтому `getInputStream` и
    /// `getRandomAccessInputStream` бросают `IOException` (как `LocalFile`).
    fn is_named_pipe(&self) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileTypeExt;

            fs::metadata(&self.path).is_ok_and(|metadata| metadata.file_type().is_fifo())
        }
        #[cfg(not(unix))]
        {
            false
        }
    }
}

impl File for LocalFile {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn url(&self) -> &FileUrl {
        &self.url
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        crate::provider::file_from_url(url)
    }

    fn resolve_canonical(&self, canonical_location: &str) -> Result<FileHandle, FileError> {
        let mut url = self.url.clone();
        url.set_path(canonical_location);
        self.resolve_url(url)
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn absolute_path(&self) -> String {
        if self.is_root() || (self.is_directory() && !self.abs_path.ends_with(SEPARATOR)) {
            format!("{}{SEPARATOR}", self.abs_path)
        } else {
            self.abs_path.clone()
        }
    }

    fn canonical_path(&self) -> String {
        let Ok(canonical) = fs_ops::canonicalize_local(&self.path) else {
            return self.abs_path.clone();
        };
        let mut canonical = canonical.to_string_lossy().into_owned();
        if self.is_directory() && !canonical.ends_with(SEPARATOR) {
            canonical.push_str(SEPARATOR);
        }
        canonical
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

    fn can_read(&self) -> bool {
        mc_sys_fs::access(&self.path).read
    }

    #[cfg(windows)]
    fn root(&self) -> Result<FileHandle, FileError> {
        if self.is_root() {
            return self.resolve_url(self.url.clone());
        }
        let drive = self
            .abs_path
            .get(..2)
            .filter(|drive| drive.as_bytes().get(1) == Some(&b':'))
            .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "local path has no drive")
        })?;
        let mut root_url = self.url.clone();
        root_url.set_path(&format!("/{drive}{SEPARATOR}"));
        self.resolve_url(root_url)
    }

    #[cfg(windows)]
    fn is_root(&self) -> bool {
        let bytes = self.abs_path.as_bytes();
        bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
    }

    fn volume(&self) -> Result<FileHandle, FileError> {
        let mut this_path = self.absolute_path();
        if !this_path.ends_with(SEPARATOR) {
            this_path.push_str(SEPARATOR);
        }
        let volumes = Self::get_volumes();
        match select_volume(&volumes, &this_path) {
            VolumeSelection::This => self.resolve_url(self.url.clone()),
            VolumeSelection::Volume(index) => Ok(volumes[index].clone()),
            VolumeSelection::Root => self.root(),
        }
    }

    fn is_file_operation_supported(&self, operation: FileOperation) -> bool {
        operation != FileOperation::CopyRemotely
    }

    fn monitor(&self) -> Box<dyn FileMonitor> {
        Box::new(LocalMonitoredFile::new(self.path.clone()))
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

    fn exists(&self) -> bool {
        self.path.exists()
    }

    fn owner(&self) -> Option<&str> {
        if let Some(owner) = self.owner.get() {
            return Some(owner.as_str());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;

            let metadata = fs::metadata(&self.path).ok()?;
            let name = mc_sys_fs::owner_name(metadata.uid())?;
            let _ = self.owner.set(name);
            self.owner.get().map(String::as_str)
        }
        #[cfg(not(unix))]
        {
            None
        }
    }

    fn can_get_owner(&self) -> bool {
        if self.owner.get().is_some() {
            return true;
        }
        #[cfg(unix)]
        {
            fs::metadata(&self.path).is_ok()
        }
        #[cfg(not(unix))]
        {
            false
        }
    }

    fn group(&self) -> Option<&str> {
        if let Some(group) = self.group.get() {
            return Some(group.as_str());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;

            let metadata = fs::metadata(&self.path).ok()?;
            let name = mc_sys_fs::group_name(metadata.gid())?;
            let _ = self.group.set(name);
            self.group.get().map(String::as_str)
        }
        #[cfg(not(unix))]
        {
            None
        }
    }

    fn can_get_group(&self) -> bool {
        if self.group.get().is_some() {
            return true;
        }
        #[cfg(unix)]
        {
            fs::metadata(&self.path).is_ok()
        }
        #[cfg(not(unix))]
        {
            false
        }
    }

    fn permissions(&self) -> &dyn FilePermissions {
        &self.permissions
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        permissions::changeable_permissions()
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
        fs::symlink_metadata(&self.path).is_ok_and(|metadata| metadata.file_type().is_symlink())
    }

    fn supports_symlinks(&self) -> bool {
        true
    }

    fn read_link(&self) -> Result<PathBuf, FileError> {
        Ok(fs::read_link(&self.path)?)
    }

    fn create_symlink(&self, target: &Path) -> Result<(), FileError> {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, &self.path)?;
            Ok(())
        }
        #[cfg(windows)]
        {
            let resolved = match self.path.parent() {
                Some(parent) if target.is_relative() => parent.join(target),
                _ => target.to_path_buf(),
            };
            if fs::metadata(resolved).is_ok_and(|metadata| metadata.is_dir()) {
                std::os::windows::fs::symlink_dir(target, &self.path)?;
            } else {
                std::os::windows::fs::symlink_file(target, &self.path)?;
            }
            Ok(())
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = target;
            Err(io::Error::new(io::ErrorKind::Unsupported, "symbolic links are not supported")
                .into())
        }
    }

    fn is_system(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            mc_vfs::mac_os_system_folder::is_system_path(&self.abs_path)
        }
        #[cfg(not(target_os = "macos"))]
        {
            // ponytail: Kernel32 FILE_ATTRIBUTE_SYSTEM для Windows — после MVP.
            false
        }
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        let entries = fs::read_dir(&self.path)?;
        let mut children = Vec::new();
        for entry in entries {
            children.push(self.entry_handle(&entry?.file_name()));
        }
        Ok(children)
    }

    fn children_with_stat(&self) -> Result<Vec<(FileHandle, FileStat)>, FileError> {
        Ok(mc_sys_fs::list_dir_attrs(&self.path)?
            .into_iter()
            .map(|entry| (self.entry_handle(&entry.name), entry_stat(&entry)))
            .collect())
    }

    fn mkdir(&self) -> Result<(), FileError> {
        fs::create_dir(&self.path)?;
        Ok(())
    }

    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
        if self.is_named_pipe() {
            return Err(io::Error::other(format!("{} is a named pipe", self.abs_path)).into());
        }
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
        if self.is_named_pipe() {
            return Err(io::Error::other(format!("{} is a named pipe", self.abs_path)).into());
        }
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
        let dest_local = dest_top.as_any().downcast_ref::<Self>().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "destination is not a local file")
        })?;
        // ponytail: на Windows std::fs::rename не заменяет существующий файл;
        // MoveFileEx (REPLACE_EXISTING) — вместе с поддержкой Windows после MVP.
        fs::rename(&self.path, &dest_local.path)?;
        Ok(())
    }

    fn copy_file_fast(
        &self,
        dest: &FileHandle,
        options: &mc_vfs::ops::CopyOptions,
        monitor: &mut dyn mc_vfs::ops::CopyMonitor,
    ) -> Option<Result<mc_vfs::ops::CopyStats, FileError>> {
        let dest_top = dest.top_ancestor();
        let dest_local = dest_top.as_any().downcast_ref::<Self>()?;
        Some(crate::copy::copy_file(&self.path, &dest_local.path, options, monitor))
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
}

/// Атрибуты записи пакетного листинга в значениях геттеров [`LocalFile`].
fn entry_stat(entry: &mc_sys_fs::DirEntryAttrs) -> FileStat {
    let target = entry.target.as_ref();
    FileStat {
        exists: target.is_some(),
        is_directory: target.is_some_and(|target| target.is_directory),
        is_symlink: entry.is_symlink,
        size: target.map_or(0, |target| i64::try_from(target.size).unwrap_or(i64::MAX)),
        date: target.map_or(0, |target| target.modified_ms),
        permissions: permissions::snapshot_permissions(
            target.map(|target| target.access).unwrap_or_default(),
        ),
    }
}

#[cfg(not(windows))]
fn normalize_path_from_url(url_path: &str) -> Result<String, FileError> {
    #[cfg(target_os = "macos")]
    let raw: Cow<'_, str> = mc_io::normalize_with_nfd(url_path);
    #[cfg(not(target_os = "macos"))]
    let raw: Cow<'_, str> = Cow::Borrowed(url_path);
    if !raw.starts_with('/') {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "path is not absolute").into());
    }
    Ok(strip_separators(&raw))
}

#[cfg(windows)]
fn normalize_path_from_url(url_path: &str) -> Result<String, FileError> {
    let stripped = url_path.strip_prefix('/').unwrap_or(url_path).replace('/', "\\");
    let mut normalized = String::with_capacity(stripped.len());
    let mut previous_separator = false;
    for ch in stripped.chars() {
        if ch == '\\' {
            if !previous_separator {
                normalized.push(ch);
            }
            previous_separator = true;
        } else {
            normalized.push(ch);
            previous_separator = false;
        }
    }
    if normalized.ends_with('\\') {
        normalized.pop();
    }
    let bytes = normalized.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "path is not absolute").into());
    }
    Ok(normalized)
}

#[cfg(not(windows))]
fn strip_separators(path: &str) -> String {
    let mut normalized = String::with_capacity(path.len());
    let mut previous_separator = false;
    for ch in path.chars() {
        if ch == '/' {
            if !previous_separator {
                normalized.push(ch);
            }
            previous_separator = true;
        } else {
            normalized.push(ch);
            previous_separator = false;
        }
    }
    if normalized.ends_with('/') {
        normalized.pop();
    }
    normalized
}

fn path_buf_from_abs(abs_path: &str) -> PathBuf {
    if abs_path.is_empty() { PathBuf::from(SEPARATOR) } else { PathBuf::from(abs_path) }
}

fn name_from_abs(abs_path: &str) -> String {
    if abs_path.is_empty() {
        DEFAULT_SEPARATOR.to_owned()
    } else {
        abs_path.rsplit(SEPARATOR).next().unwrap_or(abs_path).to_owned()
    }
}

fn builtin_registry() -> &'static SchemeRegistry {
    static REGISTRY: OnceLock<SchemeRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let home = home_env_value().unwrap_or_default();
        SchemeRegistry::with_builtin_handlers(&home.to_string_lossy())
    })
}

#[cfg(not(windows))]
fn home_env_value() -> Option<std::ffi::OsString> {
    std::env::var_os("HOME")
}

#[cfg(windows)]
fn home_env_value() -> Option<std::ffi::OsString> {
    std::env::var_os("USERPROFILE")
}

#[cfg(target_os = "macos")]
fn add_macos_volumes(volumes: &mut Vec<FileHandle>) {
    let Ok(entries) = fs::read_dir("/Volumes") else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let location = path.to_string_lossy();
            push_local_location(volumes, &location);
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn add_root_folder(volumes: &mut Vec<FileHandle>) {
    push_local_location(volumes, DEFAULT_SEPARATOR);
}

fn push_local_location(volumes: &mut Vec<FileHandle>, location: &str) {
    if let Ok(file) = LocalFile::from_absolute_location(location) {
        push_unique(volumes, FileHandle::new(Arc::new(file)));
    }
}

fn push_unique(volumes: &mut Vec<FileHandle>, file: FileHandle) {
    if !volumes.contains(&file) {
        volumes.push(file);
    }
}

fn add_desktop_entry(volumes: &mut Vec<FileHandle>, home: Option<&FileHandle>) {
    if let Some(home) = home
        && let Ok(desktop) = home.get_direct_child("Desktop")
        && desktop.exists()
        && desktop.is_directory()
        && desktop.can_read()
    {
        push_unique(volumes, desktop);
    }
}

/// Точки монтирования известных UNIX-ФС из содержимого `/proc/mounts`
/// (`LocalFile.addMountEntries`): `\040` заменяется на пробел, неизвестные
/// типы ФС пропускаются.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn parse_mount_points(content: &str) -> Vec<String> {
    let mut points = Vec::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut tokens = line.split_whitespace();
        let Some(_device) = tokens.next() else {
            continue;
        };
        let Some(mount_point) = tokens.next() else {
            continue;
        };
        let Some(fs_type) = tokens.next() else {
            continue;
        };
        if KNOWN_UNIX_FS.contains(&fs_type) {
            points.push(mount_point.replace("\\040", " "));
        }
    }
    points
}

/// Выбирает том для пути с завершающим разделителем (`LocalFile.getVolume`):
/// `This` при точном совпадении, иначе самый глубокий том-префикс, иначе
/// `Root`.
pub fn select_volume(volumes: &[FileHandle], this_path: &str) -> VolumeSelection {
    let mut best_depth = -1_i32;
    let mut best_index = None;
    for (index, volume) in volumes.iter().enumerate() {
        let volume_path = volume.absolute_path_with(true);
        if this_path == volume_path {
            return VolumeSelection::This;
        }
        if this_path.starts_with(&volume_path) {
            let depth = mc_vfs::util::path_utils::get_depth(&volume_path, volume.separator());
            if depth > best_depth {
                best_depth = depth;
                best_index = Some(index);
            }
        }
    }
    best_index.map_or(VolumeSelection::Root, VolumeSelection::Volume)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;
    use mc_vfs::LOCALHOST;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, UNIX_EPOCH};

    fn registry() -> SchemeRegistry {
        SchemeRegistry::with_builtin_handlers("")
    }

    fn parse(location: &str) -> FileUrl {
        FileUrl::parse(location, &registry()).expect("parse url")
    }

    fn local_handle(path: &str) -> FileHandle {
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(path).expect("local file")))
    }

    fn temp_handle(path: &Path) -> FileHandle {
        local_handle(&path.to_string_lossy())
    }

    fn io_error(error: FileError) -> io::Error {
        match error {
            FileError::Io(error) => error,
            other => panic!("expected io error, got {other:?}"),
        }
    }

    #[test]
    fn from_url__absolute_path__fills_fields() {
        let url = parse("file:///tmp/dir/file.txt");
        let file = LocalFile::from_url(url).expect("local file");
        assert_eq!(file.name(), "file.txt");
        assert_eq!(file.path(), Path::new("/tmp/dir/file.txt"));
        assert_eq!(file.absolute_path(), "/tmp/dir/file.txt");
        assert_eq!(file.separator(), SEPARATOR);
        assert_eq!(file.url().path(), "/tmp/dir/file.txt");
    }

    #[test]
    fn from_url__trailing_and_duplicate_slashes__normalized() {
        let mut url = parse("file:///tmp/dir/");
        url.set_path("/tmp//dir///");
        let file = LocalFile::from_url(url).expect("local file");
        assert_eq!(file.path(), Path::new("/tmp/dir"));
        assert_eq!(file.name(), "dir");
    }

    #[test]
    fn from_url__root_path__has_slash_name_and_empty_abs_path() {
        let url = parse("file:///");
        let file = LocalFile::from_url(url).expect("root");
        let handle = FileHandle::new(Arc::new(file));
        assert!(handle.is_root());
        assert_eq!(handle.name(), "/");
        assert_eq!(handle.absolute_path(), "/");
        assert_eq!(handle.absolute_path_with(false), "/");
        assert_eq!(handle.path(), "/");
        assert!(handle.parent().is_none());
    }

    #[test]
    fn from_url__relative_path__returns_invalid_input() {
        #[cfg(not(windows))]
        {
            let error = normalize_path_from_url("relative/path").expect_err("relative");
            assert_eq!(io_error(error).kind(), io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn from_url__macos_nfd_normalization__applies_to_abs_path() {
        let mut url = parse("file:///tmp/cafe");
        url.set_path("/tmp/caf\u{00E9}");
        let file = LocalFile::from_url(url).expect("local file");
        #[cfg(target_os = "macos")]
        assert_eq!(file.abs_path, "/tmp/cafe\u{0301}");
        #[cfg(not(target_os = "macos"))]
        assert_eq!(file.abs_path, "/tmp/caf\u{00E9}");
    }

    #[test]
    fn from_absolute_location__path__parses_via_builtin_registry() {
        let file = LocalFile::from_absolute_location("/tmp/location-test").expect("file");
        assert_eq!(file.url().scheme(), SCHEMA);
        assert_eq!(file.url().host(), Some(LOCALHOST));
        assert_eq!(file.absolute_path(), "/tmp/location-test");
        assert!(LocalFile::from_absolute_location("relative").is_err());
    }

    #[test]
    fn from_absolute_location__tilde_fragment__expands_to_home() {
        let home = home_env_value().expect("HOME");
        let file = LocalFile::from_absolute_location("/tmp/~").expect("file");
        assert_eq!(file.path(), Path::new("/tmp").join(home.to_string_lossy().trim_matches('/')));
    }

    #[test]
    fn from_path__special_characters__kept_verbatim() {
        for path in ["/tmp/~", "/tmp/a/..", "/tmp/q?x#y", "/tmp/s://t"] {
            let file = LocalFile::from_path(path).expect("file");
            assert_eq!(file.path(), Path::new(&strip_separators(path)));
        }
        assert_eq!(LocalFile::from_path("/tmp//x/").expect("file").path(), Path::new("/tmp/x"));
        assert!(LocalFile::from_path("relative").is_err());
    }

    #[test]
    fn children_with_stat__mixed_directory__matches_getters() {
        let dir = TempDir::new("local-with-stat").expect("temp dir");
        fs::create_dir(dir.path().join("sub")).expect("mkdir");
        fs::write(dir.path().join("file.txt"), b"abc").expect("write");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("sub", dir.path().join("link")).expect("symlink");
            std::os::unix::fs::symlink("gone", dir.path().join("broken")).expect("symlink");
        }
        let root = temp_handle(dir.path());
        let entries = root.children_with_stat().expect("children");
        assert_eq!(entries.len(), root.children().expect("children").len());
        for (child, stat) in entries {
            assert_eq!(stat, FileStat::of(&*child), "{}", child.name());
            assert_eq!(stat.permissions_string(), child.permissions_string());
        }
        assert!(temp_handle(&dir.path().join("file.txt")).children_with_stat().is_err());
    }

    #[test]
    fn entry_stat__without_target__reports_missing_file() {
        let entry =
            mc_sys_fs::DirEntryAttrs { name: "gone".into(), is_symlink: true, target: None };
        let stat = entry_stat(&entry);
        assert!(!stat.exists && !stat.is_directory && stat.is_symlink);
        assert_eq!((stat.size, stat.date), (0, 0));
    }

    #[test]
    fn entry_handle__name__appends_to_directory() {
        let dir = TempDir::new("local-entry").expect("temp dir");
        let file = LocalFile::from_path(&dir.path().to_string_lossy()).expect("file");
        let child = file.entry_handle(OsStr::new("x.txt"));
        assert_eq!(child.url().path(), format!("{}/x.txt", file.url().path()));
    }

    #[test]
    fn strip_separators__duplicates_and_trailing__collapsed() {
        assert_eq!(strip_separators("/tmp//x///"), "/tmp/x");
        assert_eq!(strip_separators("//"), "");
        assert_eq!(strip_separators("/"), "");
        assert_eq!(strip_separators("/tmp/./x"), "/tmp/./x");
    }

    #[test]
    fn path_buf_and_name_from_abs__root_and_nested__match_java() {
        assert_eq!(path_buf_from_abs(""), PathBuf::from("/"));
        assert_eq!(path_buf_from_abs("/tmp/x"), PathBuf::from("/tmp/x"));
        assert_eq!(name_from_abs(""), "/");
        assert_eq!(name_from_abs("/tmp/x"), "x");
        assert_eq!(name_from_abs("/tmp/.."), "..");
    }

    #[test]
    fn resolve_url_and_canonical__create_local_files() {
        let dir = TempDir::new("local-resolve").expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"x").expect("write");
        let source = temp_handle(dir.path());
        let child =
            source.resolve_url(parse(&format!("file://{}", path.display()))).expect("child");
        assert_eq!(child.name(), "file");
        let canonical = source.resolve_canonical(&path.to_string_lossy()).expect("canonical");
        assert_eq!(canonical.name(), "file");
        assert_eq!(canonical.url().scheme(), SCHEMA);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn is_system__mac_os_paths__matches_mac_os_system_folder() {
        assert!(local_handle("/bin").is_system());
        assert!(local_handle("/usr/").is_system());
        assert!(local_handle("/private").is_system());
        assert!(!local_handle("/Volumes").is_system());
        assert!(!local_handle("/usr/local").is_system());
        assert!(!local_handle("/etc/passwd").is_system());
    }

    #[test]
    fn name_extension_and_base_name__use_filename() {
        let file = local_handle("/tmp/report.tar.gz");
        assert_eq!(file.name(), "report.tar.gz");
        assert_eq!(file.extension(), Some("gz"));
        assert_eq!(file.base_name(), "report.tar");
    }

    #[test]
    fn absolute_path__file_dir_and_root__append_separator_for_directories() {
        let dir = TempDir::new("local-abspath").expect("temp dir");
        let subdir = dir.path().join("sub");
        fs::create_dir(&subdir).expect("mkdir");
        let file_path = subdir.join("file.txt");
        fs::write(&file_path, b"x").expect("write");
        let dir_handle = temp_handle(&subdir);
        assert!(dir_handle.absolute_path().ends_with('/'));
        assert_eq!(dir_handle.absolute_path(), format!("{}/", subdir.display()));
        let file_handle = temp_handle(&file_path);
        assert!(!file_handle.absolute_path().ends_with('/'));
        assert_eq!(file_handle.absolute_path(), file_path.to_string_lossy());
        let root = local_handle("/");
        assert_eq!(root.absolute_path(), "/");
    }

    #[test]
    fn canonical_path__file_dir_symlink_and_missing__match_java() {
        let dir = TempDir::new("local-canonical").expect("temp dir");
        let file_path = dir.path().join("file.txt");
        fs::write(&file_path, b"x").expect("write");
        let canonical_dir = fs::canonicalize(dir.path()).expect("canonical dir");
        let file_handle = temp_handle(&file_path);
        assert_eq!(file_handle.canonical_path(), canonical_dir.join("file.txt").to_string_lossy());
        let dir_handle = temp_handle(dir.path());
        assert_eq!(dir_handle.canonical_path(), format!("{}/", canonical_dir.display()));
        let canonical_file = file_handle.canonical_file().expect("canonical file");
        assert_eq!(canonical_file.canonical_path(), file_handle.canonical_path());
        let missing = temp_handle(&dir.path().join("missing"));
        assert_eq!(missing.canonical_path(), canonical_dir.join("missing").to_string_lossy());
        #[cfg(unix)]
        {
            let link = dir.path().join("link.txt");
            std::os::unix::fs::symlink(&file_path, &link).expect("symlink");
            let link_handle = temp_handle(&link);
            assert!(link_handle.is_symlink());
            assert_eq!(
                link_handle.canonical_path(),
                canonical_dir.join("file.txt").to_string_lossy()
            );
        }
    }

    #[test]
    fn is_hidden__dot_name_and_regular_name__detect_dot_files() {
        let dir = TempDir::new("local-hidden").expect("temp dir");
        let hidden = dir.path().join(".hidden");
        let visible = dir.path().join("visible");
        fs::write(&hidden, b"x").expect("write");
        fs::write(&visible, b"x").expect("write");
        assert!(temp_handle(&hidden).is_hidden());
        assert!(!temp_handle(&visible).is_hidden());
    }

    #[test]
    fn can_read__readable_and_locked_files__follow_access_bits() {
        let dir = TempDir::new("local-canread").expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"x").expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("chmod");
        assert!(temp_handle(&path).can_read());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).expect("chmod");
        assert!(!temp_handle(&path).can_read());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("chmod");
        assert!(!local_handle("/tmp/mc-missing-read").can_read());
    }

    #[test]
    fn has_root_drives_and_guess_removable_drive__unix__false() {
        assert_eq!(LocalFile::has_root_drives(), cfg!(windows));
        let dir = TempDir::new("local-removable").expect("temp dir");
        let local =
            LocalFile::from_absolute_location(&dir.path().to_string_lossy()).expect("local file");
        assert!(!local.guess_removable_drive());
    }

    #[test]
    fn date_size_exists_is_directory_and_symlink__reflect_filesystem() {
        let dir = TempDir::new("local-attrs").expect("temp dir");
        let file = dir.path().join("file");
        fs::write(&file, b"12345").expect("write");
        fs_ops::set_file_date(&file, 1_700_000_000_123).expect("date");
        let handle = temp_handle(&file);
        assert!(handle.exists());
        assert!(!handle.is_directory());
        assert!(!handle.is_symlink());
        assert!(!handle.is_archive());
        assert!(!handle.is_system());
        assert_eq!(handle.size(), 5);
        assert_eq!(handle.date(), 1_700_000_000_123);
        assert!(handle.is_file_operation_supported(FileOperation::ReadFile));
        assert!(!handle.is_file_operation_supported(FileOperation::CopyRemotely));
        let missing = local_handle("/tmp/mc-missing-attrs");
        assert!(!missing.exists());
        assert_eq!(missing.size(), 0);
        assert_eq!(missing.date(), 0);
        assert!(!missing.is_symlink());
        let dir_handle = temp_handle(dir.path());
        assert!(dir_handle.is_directory());
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&file, &link).expect("symlink");
            let link_handle = temp_handle(&link);
            assert!(link_handle.is_symlink());
            assert!(link_handle.exists());
            assert!(!link_handle.is_directory());
            assert_eq!(link_handle.size(), 5);
        }
    }

    #[test]
    fn symlinks__read_create_supported_and_errors() {
        let dir = TempDir::new("local-symlink").expect("temp dir");
        let target = dir.path().join("target.txt");
        fs::write(&target, b"hello").expect("write");
        let link_path = dir.path().join("link.txt");
        let link = temp_handle(&link_path);
        assert!(link.supports_symlinks());
        link.create_symlink(Path::new("target.txt")).expect("symlink");
        assert!(link.is_symlink());
        assert_eq!(link.read_link().expect("read link"), PathBuf::from("target.txt"));
        // Повторное создание поверх существующей ссылки — ошибка ввода-вывода.
        assert!(matches!(link.create_symlink(Path::new("other")).err(), Some(FileError::Io(_))));
        let missing = local_handle("/tmp/mc-missing-symlink-read");
        assert!(matches!(missing.read_link().err(), Some(FileError::Io(_))));
    }

    #[test]
    fn change_date__positive_negative_and_missing__sets_mtime_or_errors() {
        let dir = TempDir::new("local-changedate").expect("temp dir");
        let file = dir.path().join("file");
        fs::write(&file, b"x").expect("write");
        let handle = temp_handle(&file);
        handle.change_date(1_700_000_000_000).expect("set date");
        assert_eq!(handle.date(), 1_700_000_000_000);
        handle.change_date(-5).expect("negative date");
        assert_eq!(handle.date(), 0);
        let missing = local_handle("/tmp/mc-missing-changedate");
        assert!(matches!(missing.change_date(1).err(), Some(FileError::Io(_))));
    }

    #[test]
    fn permissions_and_changeable_permissions__report_user_bits() {
        let dir = TempDir::new("local-perms").expect("temp dir");
        let file = dir.path().join("file");
        fs::write(&file, b"x").expect("write");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).expect("chmod");
        let handle = temp_handle(&file);
        let permissions = handle.permissions();
        assert_eq!(permissions.int_value(), 0o600);
        assert_eq!(permissions.mask().int_value(), 0o700);
        assert!(permissions.bit_value(PermissionAccess::User, PermissionType::Read));
        assert!(permissions.bit_value(PermissionAccess::User, PermissionType::Write));
        assert!(!permissions.bit_value(PermissionAccess::Group, PermissionType::Read));
        assert_eq!(handle.changeable_permissions().int_value(), 0o700);
        assert_eq!(handle.permissions_string(), "-rw-");

        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).expect("chmod");
        assert_eq!(handle.permissions_string(), "----");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("chmod");
    }

    #[test]
    fn change_permission__through_file_handle__updates_mode_and_rejects_group() {
        let dir = TempDir::new("local-chperm").expect("temp dir");
        let file = dir.path().join("file");
        fs::write(&file, b"x").expect("write");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).expect("chmod");
        let handle = temp_handle(&file);
        handle
            .change_permission(PermissionAccess::User, PermissionType::Execute, true)
            .expect("set execute");
        assert_eq!(fs::metadata(&file).expect("metadata").permissions().mode() & 0o777, 0o744);
        let error = handle
            .change_permission(PermissionAccess::Group, PermissionType::Write, true)
            .expect_err("group access");
        assert!(matches!(error, FileError::Io(_)));
    }

    #[test]
    fn owner_and_group__existing_and_missing__cached_strings() {
        let dir = TempDir::new("local-owner").expect("temp dir");
        let file = dir.path().join("file");
        fs::write(&file, b"x").expect("write");
        let handle = temp_handle(&file);
        #[cfg(unix)]
        {
            assert!(handle.can_get_owner());
            let owner = handle.owner().map(str::to_owned).expect("owner");
            assert_ne!(owner, "");
            assert_eq!(handle.owner(), Some(owner.as_str()));
            assert!(handle.can_get_group());
            let group = handle.group().map(str::to_owned).expect("group");
            assert_ne!(group, "");
            assert_eq!(handle.group(), Some(group.as_str()));
        }
        let missing = local_handle("/tmp/mc-missing-owner");
        assert!(!missing.can_get_owner());
        assert_eq!(missing.owner(), None);
        assert!(!missing.can_get_group());
        assert_eq!(missing.group(), None);
    }

    #[test]
    fn parent_and_set_parent__lazy_from_url_then_cached() {
        let dir = TempDir::new("local-parent").expect("temp dir");
        let child_path = dir.path().join("child.txt");
        fs::write(&child_path, b"x").expect("write");
        let child = temp_handle(&child_path);
        let parent = child.parent().expect("parent");
        assert_eq!(parent.absolute_path_with(false), dir.path().to_string_lossy());
        // Повторный вызов возвращает закэшированный хэндл.
        assert_eq!(child.parent().map(|handle| handle.url().clone()), Some(parent.url().clone()));
        let override_parent = local_handle("/tmp/override-parent");
        child.set_parent(Some(override_parent.clone()));
        assert_eq!(
            child.parent().map(|handle| handle.url().clone()),
            Some(override_parent.url().clone())
        );
        child.set_parent(None);
        assert!(child.parent().is_none());
    }

    #[test]
    fn children__directory__single_pass_readdir_with_urls_and_paths() {
        let dir = TempDir::new("local-children").expect("temp dir");
        fs::create_dir(dir.path().join("sub")).expect("mkdir");
        fs::write(dir.path().join("a.txt"), b"abc").expect("write");
        let handle = temp_handle(dir.path());
        let mut children = handle.children().expect("children");
        children.sort_by(|left, right| left.name().cmp(right.name()));
        let names: Vec<&str> = children.iter().map(|child| child.name()).collect();
        assert_eq!(names, vec!["a.txt", "sub"]);
        let a = &children[0];
        assert_eq!(a.size(), 3);
        assert!(!a.is_directory());
        assert_eq!(a.absolute_path(), format!("{}/a.txt", dir.path().display()));
        assert_eq!(a.url().path(), format!("{}/a.txt", dir.path().display()));
        assert_eq!(a.parent().map(|parent| parent.url().clone()), Some(handle.url().clone()));
        assert!(children[1].is_directory());

        // Корень: дети получают путь от "/".
        let root = local_handle("/");
        let root_children = root.children().expect("root children");
        assert!(root_children.iter().any(|child| child.absolute_path().starts_with('/')));
    }

    #[test]
    fn children__file_and_missing__return_io_errors() {
        let dir = TempDir::new("local-children-err").expect("temp dir");
        let file = dir.path().join("file");
        fs::write(&file, b"x").expect("write");
        assert!(matches!(temp_handle(&file).children().err(), Some(FileError::Io(_))));
        assert!(matches!(
            local_handle("/tmp/mc-missing-children").children().err(),
            Some(FileError::Io(_))
        ));
    }

    #[test]
    fn mkdir_mkfile_and_delete__create_and_remove_entries() {
        let dir = TempDir::new("local-mkdir").expect("temp dir");
        let subdir = dir.path().join("newdir");
        let subdir_handle = temp_handle(&subdir);
        subdir_handle.mkdir().expect("mkdir");
        assert!(subdir.is_dir());
        assert!(matches!(subdir_handle.mkdir().err(), Some(FileError::Io(_))));

        let file = dir.path().join("new.txt");
        let file_handle = temp_handle(&file);
        file_handle.mkfile().expect("mkfile");
        assert!(file.exists());
        assert!(matches!(file_handle.mkfile().err(), Some(FileError::Io(_))));
        file_handle.delete().expect("delete file");
        assert!(!file.exists());
        subdir_handle.delete().expect("delete empty dir");
        assert!(!subdir.exists());
        assert!(matches!(
            temp_handle(&dir.path().join("missing")).delete().err(),
            Some(FileError::Io(_))
        ));
    }

    #[test]
    fn input_output_and_append_streams__read_write_roundtrip() {
        let dir = TempDir::new("local-streams").expect("temp dir");
        let file = dir.path().join("data.txt");
        let handle = temp_handle(&file);
        {
            let mut output = handle.output_stream().expect("output");
            output.write_all(b"hello").expect("write");
        }
        assert_eq!(fs::read(&file).expect("read file"), b"hello");
        {
            let mut append = handle.append_output_stream().expect("append");
            append.write_all(b" world").expect("append");
        }
        assert_eq!(fs::read(&file).expect("read file"), b"hello world");
        let mut input = handle.input_stream().expect("input");
        let mut content = String::new();
        input.read_to_string(&mut content).expect("read");
        assert_eq!(content, "hello world");

        // output_stream перезаписывает.
        handle.output_stream().expect("truncate").write_all(b"new").expect("write");
        assert_eq!(fs::read(&file).expect("read file"), b"new");

        // random access input.
        let mut random = handle.random_access_input_stream().expect("random input");
        random.seek(1).expect("seek");
        let mut buffer = [0_u8; 2];
        random.read_exact(&mut buffer).expect("read");
        assert_eq!(&buffer, b"ew");
        // random access output.
        let mut random_out = handle.random_access_output_stream().expect("random output");
        random_out.write_all(b"NEW").expect("write");
        assert_eq!(fs::read(&file).expect("read file"), b"NEW");
        // input_stream_at использует random access.
        let mut at = handle.input_stream_at(1).expect("stream at");
        let mut rest = Vec::new();
        at.read_to_end(&mut rest).expect("read rest");
        assert_eq!(rest, b"EW");
    }

    #[test]
    fn streams__missing_file__return_errors() {
        // random_access_output_stream создаёт файл (RandomAccessFile "rw"),
        // поэтому для ошибки открытия нужен несуществующий родитель.
        let dir = TempDir::new("local-stream-missing").expect("temp dir");
        let missing = temp_handle(&dir.path().join("no-such-dir").join("file"));
        assert!(matches!(missing.input_stream().err(), Some(FileError::Io(_))));
        assert!(matches!(missing.random_access_input_stream().err(), Some(FileError::Io(_))));
        assert!(matches!(missing.random_access_output_stream().err(), Some(FileError::Io(_))));
    }

    #[cfg(unix)]
    #[test]
    fn streams__named_pipe__refuse_input_and_random_input() {
        let dir = TempDir::new("local-fifo").expect("temp dir");
        let fifo = dir.path().join("pipe");
        let status = std::process::Command::new("mkfifo").arg(&fifo).status().expect("run mkfifo");
        assert!(status.success());
        let handle = temp_handle(&fifo);
        let error = io_error(handle.input_stream().err().expect("input error"));
        assert!(error.to_string().contains("named pipe"));
        let error = io_error(handle.random_access_input_stream().err().expect("random error"));
        assert!(error.to_string().contains("named pipe"));
        assert!(!handle.is_directory());
    }

    #[test]
    fn monitor__local_file__returns_local_monitor_detecting_changes() {
        let dir = TempDir::new("local-monitor").expect("temp dir");
        let handle = temp_handle(dir.path());
        let mut monitored = handle.to_monitored_file();
        monitored.start_watch();
        assert!(!monitored.is_changed(false));
        fs::write(dir.path().join("new.txt"), b"x").expect("write");
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let mut changed = false;
        while std::time::Instant::now() < deadline {
            if monitored.is_changed(true) {
                changed = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(changed, "monitor should detect a new file in the directory");
        monitored.stop_watch();
    }

    #[test]
    fn rename_to__file_directory_and_replace_existing__moves() {
        let dir = TempDir::new("local-rename").expect("temp dir");
        let source = dir.path().join("source.txt");
        let dest = dir.path().join("dest.txt");
        fs::write(&source, b"data").expect("write");
        temp_handle(&source).rename_to(&temp_handle(&dest)).expect("rename");
        assert!(!source.exists());
        assert_eq!(fs::read(&dest).expect("read"), b"data");

        // Замена существующего файла (на Unix renameTo перезаписывает).
        let replacement = dir.path().join("replacement.txt");
        fs::write(&replacement, b"new").expect("write replacement");
        temp_handle(&replacement).rename_to(&temp_handle(&dest)).expect("replace");
        assert_eq!(fs::read(&dest).expect("read"), b"new");

        // Каталог.
        let source_dir = dir.path().join("sdir");
        let dest_dir = dir.path().join("ddir");
        fs::create_dir(&source_dir).expect("mkdir");
        temp_handle(&source_dir).rename_to(&temp_handle(&dest_dir)).expect("rename dir");
        assert!(dest_dir.is_dir());
    }

    #[test]
    fn rename_to__prerequisites_and_foreign_destination__return_errors() {
        let dir = TempDir::new("local-rename-err").expect("temp dir");
        let source = dir.path().join("source.txt");
        fs::write(&source, b"data").expect("write");
        let source_handle = temp_handle(&source);

        // Идентичный источник и приёмник.
        let error = source_handle.rename_to(&temp_handle(&source)).expect_err("identical rename");
        assert!(matches!(error, FileError::Transfer(_)));

        // Приёмник — не локальный файл (та же схема/host, но другой путь):
        // проверки предусловий проходят, downcast не удаётся.
        let mut dest_url = source_handle.url().clone();
        dest_url.set_path(&format!("{}/foreign-dest", dir.path().display()));
        let foreign = FileHandle::new(Arc::new(mc_vfs::DummyFile::new(dest_url)));
        let error = source_handle.rename_to(&foreign).expect_err("foreign dest");
        assert!(matches!(error, FileError::Io(_)));
        assert!(source.exists());

        // Несуществующий источник.
        let missing = temp_handle(&dir.path().join("missing"));
        let error =
            missing.rename_to(&temp_handle(&dir.path().join("other"))).expect_err("missing source");
        assert!(matches!(error, FileError::Transfer(_)));

        // Другая схема.
        let other_scheme =
            FileHandle::new(Arc::new(mc_vfs::DummyFile::new(parse("ftp://host/dest"))));
        let error = source_handle.rename_to(&other_scheme).expect_err("other scheme");
        assert!(matches!(error, FileError::Io(_)));
    }

    #[test]
    fn copy_remotely_to__always__unsupported() {
        let handle = local_handle("/tmp/x");
        let dest = local_handle("/tmp/y");
        assert!(matches!(
            handle.copy_remotely_to(&dest).err(),
            Some(FileError::UnsupportedOperation(FileOperation::CopyRemotely))
        ));
    }

    #[test]
    fn copy_file_fast__local_destination__copies_and_non_local_returns_none() {
        let dir = TempDir::new("local-copy-fast").expect("temp dir");
        let src = dir.path().join("src");
        let dst = dir.path().join("dst");
        fs::write(&src, b"hello").expect("write");
        let source = temp_handle(&src);
        let target_handle = temp_handle(&dst);
        let mut monitor = mc_vfs::NoopMonitor;
        let stats = source
            .copy_file_fast(&target_handle, &mc_vfs::CopyOptions::default(), &mut monitor)
            .expect("fast path")
            .expect("copy ok");
        assert_eq!(stats.bytes_written, 5);
        assert_eq!(fs::read(&dst).expect("read dst"), b"hello");

        let foreign = FileHandle::new(Arc::new(mc_vfs::DummyFile::new(parse("ftp://host/dst"))));
        assert!(
            source
                .copy_file_fast(&foreign, &mc_vfs::CopyOptions::default(), &mut monitor)
                .is_none()
        );
    }

    #[test]
    fn free_and_total_space__existing_and_missing__positive_or_zero() {
        let dir = TempDir::new("local-space").expect("temp dir");
        let handle = temp_handle(dir.path());
        assert!(handle.total_space().expect("total") > 0);
        assert!(handle.free_space().expect("free") >= 0);
        let missing = local_handle("/tmp/mc-missing-space");
        assert_eq!(missing.free_space().expect("free missing"), 0);
        assert_eq!(missing.total_space().expect("total missing"), 0);
    }

    #[test]
    fn user_home__env_and_locations__handles_missing_and_relative() {
        assert!(LocalFile::home_from_location("").is_none());
        assert!(LocalFile::home_from_location("relative/home").is_none());
        let fixture = LocalFile::home_from_location("/home/fixture").expect("home fixture");
        assert_eq!(fixture.absolute_path_with(false), "/home/fixture");
        let home = LocalFile::get_user_home();
        #[cfg(not(windows))]
        {
            let expected = std::env::var("HOME").expect("HOME set in test environment");
            let home = home.expect("user home");
            assert_eq!(home.absolute_path_with(false), expected.trim_end_matches('/'));
        }
        #[cfg(windows)]
        let _ = home;
    }

    #[test]
    fn parse_mount_points__known_unknown_and_escaped__filtered_and_decoded() {
        let content = "# comment\n\
            /dev/disk1 / ext4 rw 0 0\n\
            /dev/sda2 /home/user\\040folder btrfs rw 0 0\n\
            tmpfs /run tmpfs rw 0 0\n\
            short line\n\
            \n";
        assert_eq!(
            parse_mount_points(content),
            vec!["/".to_owned(), "/home/user folder".to_owned()]
        );
        assert_eq!(parse_mount_points(""), Vec::<String>::new());
    }

    #[test]
    fn select_volume__this_deepest_and_none__match_java() {
        let dir = TempDir::new("local-volumes").expect("temp dir");
        let root_dir = dir.path().join("root");
        let nested_dir = root_dir.join("nested");
        fs::create_dir_all(&nested_dir).expect("mkdirs");
        let volumes = vec![temp_handle(&root_dir), temp_handle(&nested_dir)];
        let root_path = format!("{}/", root_dir.display());
        let nested_path = format!("{}/", nested_dir.display());

        assert!(matches!(select_volume(&volumes, &root_path), VolumeSelection::This));
        let inside = format!("{nested_path}file/");
        match select_volume(&volumes, &inside) {
            VolumeSelection::Volume(index) => assert_eq!(index, 1),
            _ => panic!("expected deepest volume"),
        }
        let outside = format!("{}/other/", dir.path().join("unrelated").display());
        assert!(matches!(select_volume(&volumes, &outside), VolumeSelection::Root));
        assert!(matches!(select_volume(&[], &inside), VolumeSelection::Root));
    }

    #[test]
    fn volume__home_file_and_nested_path__select_volume_or_root() {
        let home = LocalFile::get_user_home().expect("user home in test environment");
        let mut nested_url = home.url().clone();
        nested_url
            .set_path(&format!("{}/mc-volume-test/", home.url().path().trim_end_matches('/')));
        let nested = LocalFile::from_url(nested_url).expect("nested file");
        let handle = FileHandle::new(Arc::new(nested));
        let volume = handle.volume().expect("volume");
        assert_eq!(volume.url(), home.url());
        assert_eq!(home.volume().expect("self volume").url(), home.url());
        let dir = TempDir::new("local-volume-root").expect("temp dir");
        let temp_volume = temp_handle(dir.path()).volume().expect("temp volume");
        assert!(temp_volume.is_directory());
    }

    #[test]
    fn get_volumes__list__contains_home_without_duplicates() {
        let volumes = LocalFile::get_volumes();
        assert_ne!(volumes.len(), 0);
        let mut keys: Vec<String> =
            volumes.iter().map(|volume| volume.url().to_string_with(false, false)).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), volumes.len(), "volumes must not contain duplicates");
        if let Some(home) = LocalFile::get_user_home() {
            assert!(
                volumes.iter().any(|volume| volume.url() == home.url()),
                "home must be present among volumes"
            );
        }
    }

    #[test]
    fn add_desktop_entry__desktop_dir_file_and_missing__only_directory_added() {
        let dir = TempDir::new("local-desktop").expect("temp dir");
        let home = temp_handle(dir.path());
        let mut volumes = Vec::new();
        add_desktop_entry(&mut volumes, Some(&home));
        assert_eq!(volumes.len(), 0);

        let desktop = dir.path().join("Desktop");
        fs::write(&desktop, b"x").expect("write file named Desktop");
        add_desktop_entry(&mut volumes, Some(&home));
        assert_eq!(volumes.len(), 0);

        fs::remove_file(&desktop).expect("remove");
        fs::create_dir(&desktop).expect("mkdir Desktop");
        add_desktop_entry(&mut volumes, Some(&home));
        assert_eq!(volumes.len(), 1);
        assert_eq!(volumes[0].name(), "Desktop");
        // Повторное добавление не дублирует.
        add_desktop_entry(&mut volumes, Some(&home));
        assert_eq!(volumes.len(), 1);
        add_desktop_entry(&mut volumes, None);
        assert_eq!(volumes.len(), 1);
    }

    #[test]
    fn push_unique__same_url__keeps_first() {
        let mut volumes = Vec::new();
        let first = temp_handle(Path::new("/tmp"));
        let second = temp_handle(Path::new("/tmp"));
        push_unique(&mut volumes, first);
        push_unique(&mut volumes, second);
        assert_eq!(volumes.len(), 1);
        push_unique(&mut volumes, temp_handle(Path::new("/var")));
        assert_eq!(volumes.len(), 2);
    }

    #[test]
    fn guess_removable_drive_and_root_methods__unix__no_root_drives() {
        let root = LocalFile::from_absolute_location("/").expect("root");
        assert!(!root.guess_removable_drive());
        let root = local_handle("/");
        assert!(root.is_root());
        assert_eq!(root.separator(), "/");
        #[cfg(not(windows))]
        assert!(!LocalFile::has_root_drives());
    }

    #[test]
    fn supports_millisecond_timestamps__local_file__true() {
        let handle = local_handle("/tmp/x");
        assert!(handle.supports_millisecond_timestamps());
    }

    #[test]
    fn unix_epoch_system_time__conversion__matches() {
        assert_eq!(fs_ops::system_time_to_millis(UNIX_EPOCH), 0);
        assert_eq!(fs_ops::system_time_to_millis(UNIX_EPOCH + Duration::from_millis(42)), 42);
    }
}
