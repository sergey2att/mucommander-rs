//! Платформенные вызовы локальной ФС: права текущего процесса (`access(2)`),
//! свободное/полное место (`statvfs`) и имена владельца/группы
//! (`getpwuid_r`/`getgrgid_r`).
//!
//! Это единственное место с `unsafe` для нужд `mc-vfs-local` (R4: `unsafe`
//! допустим только в `mc-sys-*`, с `// SAFETY:`-обоснованием и тестом).
//! На платформах без POSIX (`cfg(not(unix))`) функции возвращают безопасные
//! значения по умолчанию: `access` — по атрибуту read-only, остальное — `None`
//! или ошибка `Unsupported`.
#![deny(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

use std::io;
use std::path::Path;

/// Права текущего процесса на путь (`access(2)` с `R_OK`/`W_OK`/`X_OK`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Access {
    /// Можно читать (`R_OK`).
    pub read: bool,
    /// Можно писать (`W_OK`).
    pub write: bool,
    /// Можно исполнять (`X_OK`).
    pub execute: bool,
}

/// Свободное и полное место файловой системы (`statvfs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskSpace {
    /// Доступное непривилегированному пользователю место (`f_bavail * f_frsize`).
    pub free: u64,
    /// Полный размер файловой системы (`f_blocks * f_frsize`).
    pub total: u64,
}

/// Проверяет доступ текущего процесса к `path`.
///
/// При ошибке системного вызова или недопустимом пути (внутренний NUL) все
/// биты сбрасываются — как `File.canRead()/canWrite()/canExecute() == false`.
#[must_use]
#[cfg(unix)]
#[allow(unsafe_code)]
pub fn access(path: &Path) -> Access {
    use std::os::unix::ffi::OsStrExt;

    let Ok(c_path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return Access::default();
    };
    // SAFETY: `c_path` — валидная NUL-завершённая строка; `access` не
    // удерживает указатель после возврата.
    let read = unsafe { libc::access(c_path.as_ptr(), libc::R_OK) } == 0;
    // SAFETY: см. выше.
    let write = unsafe { libc::access(c_path.as_ptr(), libc::W_OK) } == 0;
    // SAFETY: см. выше.
    let execute = unsafe { libc::access(c_path.as_ptr(), libc::X_OK) } == 0;
    Access { read, write, execute }
}

/// Проверяет доступ текущего процесса к `path`.
///
/// На не-Unix платформах права определяются по атрибуту read-only: чтение
/// доступно при успешном `metadata`, запись — если файл не read-only,
/// исполнение — для каталогов.
#[must_use]
#[cfg(not(unix))]
pub fn access(path: &Path) -> Access {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return Access::default();
    };
    Access { read: true, write: !metadata.permissions().readonly(), execute: metadata.is_dir() }
}

/// Возвращает свободное и полное место файловой системы, на которой лежит
/// `path` (`statvfs`).
///
/// # Errors
///
/// Ошибка `statvfs` (включая несуществующий путь) или внутренний NUL в пути.
#[cfg(unix)]
#[allow(unsafe_code)]
pub fn disk_space(path: &Path) -> io::Result<DiskSpace> {
    use std::mem::MaybeUninit;

    let c_path = path_to_cstring(path)?;
    let mut raw_stats = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `c_path` валиден; `statvfs` пишет структуру в предоставленный
    // указатель и не удерживает его после возврата.
    let result_code = unsafe { libc::statvfs(c_path.as_ptr(), raw_stats.as_mut_ptr()) };
    if result_code != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: вызов вернул 0, структура полностью инициализирована.
    let stats = unsafe { raw_stats.assume_init() };
    // u128 принимает и u32 (macOS), и u64 (Linux) без `as`-кастов.
    let block_size = u128::from(stats.f_frsize);
    let free = u128::from(stats.f_bavail).saturating_mul(block_size);
    let total = u128::from(stats.f_blocks).saturating_mul(block_size);
    Ok(DiskSpace {
        free: u64::try_from(free).unwrap_or(u64::MAX),
        total: u64::try_from(total).unwrap_or(u64::MAX),
    })
}

/// Возвращает свободное и полное место файловой системы.
///
/// # Errors
///
/// [`io::ErrorKind::Unsupported`]: на не-Unix платформах не реализовано.
#[cfg(not(unix))]
pub fn disk_space(_path: &Path) -> io::Result<DiskSpace> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "statvfs is not available"))
}

/// Возвращает имя пользователя по `uid` (`getpwuid_r`), `None` если запись не
/// найдена.
#[must_use]
#[cfg(unix)]
#[allow(unsafe_code)]
pub fn owner_name(uid: u32) -> Option<String> {
    let mut buffer_len = 1024_usize;
    loop {
        let mut buffer = vec![0_u8; buffer_len];
        // SAFETY: `passwd` — POD-структура C; нулевая инициализация допустима.
        let mut passwd: libc::passwd = unsafe { std::mem::zeroed() };
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: буферы валидны и имеют переданные размеры; `getpwuid_r`
        // пишет в `passwd` и `buffer`, результат — в `result`.
        let result_code = unsafe {
            libc::getpwuid_r(
                uid,
                &raw mut passwd,
                buffer.as_mut_ptr().cast::<libc::c_char>(),
                buffer.len(),
                &raw mut result,
            )
        };
        if result_code == libc::ERANGE && buffer_len < (1 << 20) {
            buffer_len *= 2;
            continue;
        }
        if result_code != 0 || result.is_null() {
            return None;
        }
        // SAFETY: `result` указывает на `passwd.pw_name`, валидную
        // NUL-завершённую строку внутри `buffer`.
        let name = unsafe { CStr::from_ptr(passwd.pw_name) };
        return Some(name.to_string_lossy().into_owned());
    }
}

/// Возвращает имя пользователя по `uid`.
///
/// На не-Unix платформах всегда `None`.
#[must_use]
#[cfg(not(unix))]
pub const fn owner_name(_uid: u32) -> Option<String> {
    None
}

/// Возвращает имя группы по `gid` (`getgrgid_r`), `None` если запись не
/// найдена.
#[must_use]
#[cfg(unix)]
#[allow(unsafe_code)]
pub fn group_name(gid: u32) -> Option<String> {
    let mut buffer_len = 1024_usize;
    loop {
        let mut buffer = vec![0_u8; buffer_len];
        // SAFETY: `group` — POD-структура C; нулевая инициализация допустима.
        let mut group: libc::group = unsafe { std::mem::zeroed() };
        let mut result: *mut libc::group = std::ptr::null_mut();
        // SAFETY: буферы валидны и имеют переданные размеры; `getgrgid_r`
        // пишет в `group` и `buffer`, результат — в `result`.
        let result_code = unsafe {
            libc::getgrgid_r(
                gid,
                &raw mut group,
                buffer.as_mut_ptr().cast::<libc::c_char>(),
                buffer.len(),
                &raw mut result,
            )
        };
        if result_code == libc::ERANGE && buffer_len < (1 << 20) {
            buffer_len *= 2;
            continue;
        }
        if result_code != 0 || result.is_null() {
            return None;
        }
        // SAFETY: `result` указывает на `group.gr_name`, валидную
        // NUL-завершённую строку внутри `buffer`.
        let name = unsafe { CStr::from_ptr(group.gr_name) };
        return Some(name.to_string_lossy().into_owned());
    }
}

/// Возвращает имя группы по `gid`.
///
/// На не-Unix платформах всегда `None`.
#[must_use]
#[cfg(not(unix))]
pub const fn group_name(_gid: u32) -> Option<String> {
    None
}

#[cfg(unix)]
fn path_to_cstring(path: &Path) -> io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;

    std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains a NUL byte"))
}

#[cfg(unix)]
use std::ffi::CStr;

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn access__readable_writable_file__reports_read_and_write_without_execute() {
        let dir = TempDir::new("sysfs-access").expect("temp dir");
        let path = dir.path().join("rw.txt");
        fs::write(&path, b"x").expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod");
        let bits = access(&path);
        assert!(bits.read);
        assert!(bits.write);
        assert!(!bits.execute);
    }

    #[test]
    fn access__executable_and_read_only_files__reports_bits() {
        let dir = TempDir::new("sysfs-access-modes").expect("temp dir");
        let exec = dir.path().join("run.sh");
        fs::write(&exec, b"#!/bin/sh").expect("write");
        fs::set_permissions(&exec, fs::Permissions::from_mode(0o755)).expect("chmod");
        let bits = access(&exec);
        assert!(bits.read && bits.write && bits.execute);

        let read_only = dir.path().join("ro.txt");
        fs::write(&read_only, b"x").expect("write");
        fs::set_permissions(&read_only, fs::Permissions::from_mode(0o444)).expect("chmod");
        let bits = access(&read_only);
        assert!(bits.read);
        assert!(!bits.write);
        assert!(!bits.execute);
    }

    #[test]
    fn access__locked_and_missing_files__reports_nothing() {
        let dir = TempDir::new("sysfs-access-locked").expect("temp dir");
        let locked = dir.path().join("locked");
        fs::write(&locked, b"x").expect("write");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
        assert_eq!(access(&locked), Access::default());
        assert_eq!(access(&dir.path().join("missing")), Access::default());
        // Восстановить права, чтобы TempDir смог удалить файл.
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o600)).expect("chmod");
    }

    #[test]
    fn access__path_with_nul__returns_default() {
        let path = Path::new(OsStr::from_bytes(b"/tmp/mc\0bad"));
        assert_eq!(access(path), Access::default());
    }

    #[test]
    fn disk_space__temp_dir__reports_positive_total_and_free_not_above_total() {
        let dir = TempDir::new("sysfs-space").expect("temp dir");
        let space = disk_space(dir.path()).expect("disk space");
        assert!(space.total > 0);
        assert!(space.free <= space.total);
    }

    #[test]
    fn disk_space__missing_path_and_nul__return_errors() {
        let dir = TempDir::new("sysfs-space-err").expect("temp dir");
        let error = disk_space(&dir.path().join("missing")).expect_err("missing path");
        assert!(error.raw_os_error().is_some());
        let nul = Path::new(OsStr::from_bytes(b"/tmp/mc\0bad"));
        let error = disk_space(nul).expect_err("nul path");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn owner_name__current_file_owner__returns_nonempty_name() {
        use std::os::unix::fs::MetadataExt;

        let dir = TempDir::new("sysfs-owner").expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"x").expect("write");
        let metadata = fs::metadata(&path).expect("metadata");
        let name = owner_name(metadata.uid()).expect("owner name");
        assert_ne!(name, "");
        assert_eq!(owner_name(u32::MAX), None);
    }

    #[test]
    fn group_name__current_file_group__returns_nonempty_name() {
        use std::os::unix::fs::MetadataExt;

        let dir = TempDir::new("sysfs-group").expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"x").expect("write");
        let metadata = fs::metadata(&path).expect("metadata");
        let name = group_name(metadata.gid()).expect("group name");
        assert_ne!(name, "");
        // `u32::MAX` на macOS отображается в «nogroup», поэтому берём gid,
        // которого заведомо нет в базе.
        assert_eq!(group_name(4_000_000_000), None);
    }
}
