//! Права локального файла (`LocalFile.LocalFilePermissions` и
//! `LocalFile.changePermission` Java-оригинала).
//!
//! На Unix `LocalFilePermissions` отдаёт только пользовательские биты
//! (`rwx------`, маска `0700`): каждый бит проверяется через `access(2)` для
//! текущего процесса. На Windows биты чтения/записи/исполнения берутся из
//! атрибута read-only (см. `mc_sys_fs::access`), маска по-прежнему `0700` (как
//! `MASK` в Java-оригинале), а изменяемым объявлен только бит записи
//! (`CHANGEABLE_PERMISSIONS_WINDOWS = 0200`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use mc_vfs::FileError;
use mc_vfs::permissions::{
    FilePermissions, GroupedPermissionBits, PermissionAccess, PermissionBits, PermissionType,
    SimpleFilePermissions,
};

/// Маска прав `LocalFilePermissions` (`MASK = 0700` в Java-оригинале).
static LOCAL_FILE_PERMISSIONS_MASK: GroupedPermissionBits = GroupedPermissionBits::new(0o700);

/// Изменяемые права на Unix (`CHANGEABLE_PERMISSIONS_NON_WINDOWS = 0700`).
static CHANGEABLE_PERMISSIONS_NON_WINDOWS: GroupedPermissionBits =
    GroupedPermissionBits::new(0o700);

/// Изменяемые права на Windows (`CHANGEABLE_PERMISSIONS_WINDOWS = 0200`).
static CHANGEABLE_PERMISSIONS_WINDOWS: GroupedPermissionBits = GroupedPermissionBits::new(0o200);

/// Переводит права процесса в пользовательские биты `rwx------`.
fn user_bits(access: mc_sys_fs::Access) -> i32 {
    let user = i32::from(access.read) * 4 + i32::from(access.write) * 2 + i32::from(access.execute);
    user << 6
}

/// Снимок прав локального файла по уже полученному доступу: те же значение и
/// маска, что у [`LocalFilePermissions`], но без системных вызовов.
pub fn snapshot_permissions(access: mc_sys_fs::Access) -> SimpleFilePermissions {
    SimpleFilePermissions::with_mask(user_bits(access), LOCAL_FILE_PERMISSIONS_MASK.int_value())
}

/// Права локального файла, вычисляемые по текущему состоянию файловой системы.
#[derive(Debug, Clone)]
pub struct LocalFilePermissions {
    path: PathBuf,
}

impl LocalFilePermissions {
    /// Создаёт снимок-обёртку для пути `path` (`new LocalFilePermissions(file)`).
    pub const fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl PermissionBits for LocalFilePermissions {
    /// `LocalFilePermissions.getIntValue()`: только пользовательские биты,
    /// сдвинутые на 6 (`rwx------`).
    fn int_value(&self) -> i32 {
        user_bits(mc_sys_fs::access(&self.path))
    }

    /// `LocalFilePermissions.getBitValue()`: только `USER`; остальные доступы
    /// всегда `false`.
    fn bit_value(&self, access: PermissionAccess, permission: PermissionType) -> bool {
        if access != PermissionAccess::User {
            return false;
        }
        let bits = mc_sys_fs::access(&self.path);
        match permission {
            PermissionType::Read => bits.read,
            PermissionType::Write => bits.write,
            PermissionType::Execute => bits.execute,
        }
    }
}

impl FilePermissions for LocalFilePermissions {
    fn mask(&self) -> &dyn PermissionBits {
        &LOCAL_FILE_PERMISSIONS_MASK
    }
}

/// Маска изменяемых прав (`getChangeablePermissions`): `0700` на Unix,
/// `0200` (read-only) на Windows.
pub fn changeable_permissions() -> &'static dyn PermissionBits {
    if cfg!(windows) {
        &CHANGEABLE_PERMISSIONS_WINDOWS
    } else {
        &CHANGEABLE_PERMISSIONS_NON_WINDOWS
    }
}

/// Меняет один бит прав локального файла (`LocalFile.changePermission`).
///
/// Поддерживается только доступ `USER` (`IOException` для остальных). Как и
/// Java `File.setReadable/setWritable/setExecutable(boolean)`, бит
/// выставляется/снимается сразу для владельца, группы и остальных
/// (`0444`/`0222`/`0111`).
///
/// # Errors
///
/// [`FileError::Io`] для недоступного файла или доступа не `USER`.
pub fn change_permission(
    path: &Path,
    access: PermissionAccess,
    permission: PermissionType,
    enabled: bool,
) -> Result<(), FileError> {
    if access != PermissionAccess::User {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "only user permissions can be changed",
        )
        .into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let metadata = fs::metadata(path)?;
        let mode = metadata.permissions().mode();
        // Java File.setReadable/setWritable/setExecutable(boolean) меняет
        // только бит владельца (ownerOnly = true в однопараметрических
        // перегрузках).
        let mask = match permission {
            PermissionType::Read => 0o400,
            PermissionType::Write => 0o200,
            PermissionType::Execute => 0o100,
        };
        let new_mode = if enabled { mode | mask } else { mode & !mask };
        fs::set_permissions(path, fs::Permissions::from_mode(new_mode))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        match permission {
            PermissionType::Write => {
                let metadata = fs::metadata(path)?;
                let mut permissions = metadata.permissions();
                permissions.set_readonly(!enabled);
                fs::set_permissions(path, permissions)?;
                Ok(())
            }
            PermissionType::Read | PermissionType::Execute => {
                Err(FileError::UnsupportedOperation(mc_vfs::file::FileOperation::ChangePermission))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn local_file_permissions__int_value__reports_user_bits() {
        let dir = TempDir::new("local-perm-int").expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"x").expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod");
        assert_eq!(LocalFilePermissions::new(path.clone()).int_value(), 0o600);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
        assert_eq!(LocalFilePermissions::new(path).int_value(), 0o700);
    }

    #[test]
    fn local_file_permissions__bit_value__only_user_access_is_reflected() {
        let dir = TempDir::new("local-perm-bits").expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"x").expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).expect("chmod");
        let permissions = LocalFilePermissions::new(path);
        assert!(permissions.bit_value(PermissionAccess::User, PermissionType::Read));
        assert!(permissions.bit_value(PermissionAccess::User, PermissionType::Write));
        assert!(!permissions.bit_value(PermissionAccess::User, PermissionType::Execute));
        for access in [PermissionAccess::Group, PermissionAccess::Other] {
            for permission in PermissionType::values() {
                assert!(!permissions.bit_value(access, permission));
            }
        }
    }

    #[test]
    fn local_file_permissions__mask__is_0700() {
        let permissions = LocalFilePermissions::new(PathBuf::from("/nonexistent"));
        assert_eq!(permissions.mask().int_value(), 0o700);
        assert_eq!(permissions.int_value(), 0);
    }

    #[test]
    fn changeable_permissions__platform__matches_java_constant() {
        let expected = if cfg!(windows) { 0o200 } else { 0o700 };
        assert_eq!(changeable_permissions().int_value(), expected);
    }

    #[test]
    #[cfg(unix)]
    fn change_permission__user_bits__toggle_all_access_groups() {
        let dir = TempDir::new("local-perm-change").expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"x").expect("write");
        let mode = |path: &Path| fs::metadata(path).expect("metadata").permissions().mode() & 0o777;

        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod");
        change_permission(&path, PermissionAccess::User, PermissionType::Write, false)
            .expect("clear write");
        assert_eq!(mode(&path), 0o444);
        change_permission(&path, PermissionAccess::User, PermissionType::Write, true)
            .expect("set write");
        assert_eq!(mode(&path), 0o644);
        change_permission(&path, PermissionAccess::User, PermissionType::Read, false)
            .expect("clear read");
        assert_eq!(mode(&path), 0o244);
        change_permission(&path, PermissionAccess::User, PermissionType::Read, true)
            .expect("set read");
        assert_eq!(mode(&path), 0o644);
        change_permission(&path, PermissionAccess::User, PermissionType::Execute, true)
            .expect("set exec");
        assert_eq!(mode(&path), 0o744);
        change_permission(&path, PermissionAccess::User, PermissionType::Execute, false)
            .expect("clear exec");
        assert_eq!(mode(&path), 0o644);
    }

    #[test]
    fn change_permission__non_user_access__returns_error() {
        let dir = TempDir::new("local-perm-access").expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"x").expect("write");
        for access in [PermissionAccess::Group, PermissionAccess::Other] {
            let error = change_permission(&path, access, PermissionType::Write, true)
                .expect_err("non-user access");
            assert!(matches!(error, FileError::Io(_)));
        }
    }

    #[test]
    fn change_permission__missing_file__returns_io_error() {
        let dir = TempDir::new("local-perm-missing").expect("temp dir");
        let error = change_permission(
            &dir.path().join("missing"),
            PermissionAccess::User,
            PermissionType::Write,
            true,
        )
        .expect_err("missing file");
        assert!(matches!(error, FileError::Io(_)));
    }

    #[test]
    fn user_bits__each_flag__maps_to_owner_triple() {
        let access = mc_sys_fs::Access { read: true, write: false, execute: true };
        assert_eq!(user_bits(access), 0o500);
        assert_eq!(user_bits(mc_sys_fs::Access::default()), 0);
    }

    #[test]
    fn snapshot_permissions__access__matches_live_permissions_shape() {
        let access = mc_sys_fs::Access { read: true, write: true, execute: false };
        let snapshot = snapshot_permissions(access);
        assert_eq!(snapshot.int_value(), 0o600);
        assert_eq!(snapshot.mask().int_value(), 0o700);
    }
}
