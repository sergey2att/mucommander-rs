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

mod dir_attrs;

pub use dir_attrs::{DirEntryAttrs, TargetAttrs, list_dir_attrs};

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

/// Копирует данные между открытыми файлами через `copy_file_range(2)`
/// (Linux).
///
/// Копирует не более `length` байт из текущей позиции `src` в текущую
/// позицию `dst`; возвращает фактически скопированное число байт (может быть
/// меньше `length`, в том числе `0` на EOF).
///
/// # Errors
///
/// Ошибка системного вызова (включая `EXDEV`, `EINVAL`, `EOPNOTSUPP`) или
/// [`io::ErrorKind::Unsupported`] на других платформах.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub fn copy_file_range(src: &std::fs::File, dst: &std::fs::File, length: u64) -> io::Result<u64> {
    use std::os::fd::AsRawFd;

    let len = usize::try_from(length).unwrap_or(usize::MAX);
    // SAFETY: `src` и `dst` — открытые файлы с валидными дескрипторами;
    // нулевые указатели смещений означают использование текущих позиций.
    let result = unsafe {
        libc::copy_file_range(
            src.as_raw_fd(),
            std::ptr::null_mut(),
            dst.as_raw_fd(),
            std::ptr::null_mut(),
            len,
            0,
        )
    };
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(u64::try_from(result).unwrap_or(0))
    }
}

/// Копирует данные между открытыми файлами через `copy_file_range(2)`.
///
/// # Errors
///
/// Всегда [`io::ErrorKind::Unsupported`]: вызов есть только на Linux.
#[cfg(not(target_os = "linux"))]
pub fn copy_file_range(
    _src: &std::fs::File,
    _dst: &std::fs::File,
    _length: u64,
) -> io::Result<u64> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "copy_file_range is not available"))
}

/// Создаёт реф-линк (copy-on-write копию) файла `src` в `dst`.
///
/// На macOS используется `clonefile(2)`, на Linux — `ioctl(FICLONE)`. `dst`
/// должен отсутствовать: при ошибке частично созданный файл удаляется.
///
/// # Errors
///
/// Ошибка системного вызова (включая неподдерживаемую ФС) или
/// [`io::ErrorKind::Unsupported`] на других платформах.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub fn clone_file(src: &Path, dst: &Path) -> io::Result<()> {
    let src_c = path_to_cstring(src)?;
    let dst_c = path_to_cstring(dst)?;
    // SAFETY: обе строки NUL-завершены и валидны на время вызова.
    let result = unsafe { libc::clonefile(src_c.as_ptr(), dst_c.as_ptr(), 0) };
    if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Создаёт реф-линк (copy-on-write копию) файла `src` в `dst`.
///
/// На Linux создаёт `dst` и вызывает `ioctl(FICLONE)`; при ошибке созданный
/// файл удаляется.
///
/// # Errors
///
/// Ошибка открытия/создания файла или `ioctl(FICLONE)`.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub fn clone_file(src: &Path, dst: &Path) -> io::Result<()> {
    use std::os::fd::AsRawFd;

    let src_file = std::fs::File::open(src)?;
    let dst_file = std::fs::OpenOptions::new().write(true).create_new(true).open(dst)?;
    // SAFETY: дескрипторы открытых файлов валидны; третий аргумент FICLONE —
    // файловый дескриптор источника, передаваемый по значению.
    let result = unsafe { libc::ioctl(dst_file.as_raw_fd(), libc::FICLONE, src_file.as_raw_fd()) };
    if result == 0 {
        Ok(())
    } else {
        let error = io::Error::last_os_error();
        drop(dst_file);
        let _ = std::fs::remove_file(dst);
        Err(error)
    }
}

/// Создаёт реф-линк файла `src` в `dst`.
///
/// # Errors
///
/// Всегда [`io::ErrorKind::Unsupported`]: реф-линки реализованы только на
/// macOS и Linux.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn clone_file(_src: &Path, _dst: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "reflinks are not available"))
}

/// Копирует файл через `CopyFileExW` (Windows).
///
/// `overwrite == false` передаёт `COPY_FILE_FAIL_IF_EXISTS`. Возвращает
/// размер созданного файла в байтах.
///
/// # Errors
///
/// Ошибка WinAPI или [`io::ErrorKind::Unsupported`] на других платформах.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn copy_file_ex(src: &Path, dst: &Path, overwrite: bool) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        #[allow(clippy::upper_case_acronyms)]
        fn CopyFileExW(
            existing_file_name: *const u16,
            new_file_name: *const u16,
            progress_routine: *const core::ffi::c_void,
            data: *const core::ffi::c_void,
            cancel: *mut i32,
            copy_flags: u32,
        ) -> i32;
    }

    const COPY_FILE_FAIL_IF_EXISTS: u32 = 0x0000_0001;
    let src_wide: Vec<u16> = src.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let dst_wide: Vec<u16> = dst.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let flags = if overwrite { 0 } else { COPY_FILE_FAIL_IF_EXISTS };
    // SAFETY: строки NUL-завершены и живут до возврата вызова; callback и
    // данные не заданы, отмена не запрашивается.
    let result = unsafe {
        CopyFileExW(
            src_wide.as_ptr(),
            dst_wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            flags,
        )
    };
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(std::fs::metadata(dst)?.len())
}

/// Копирует файл через `CopyFileExW`.
///
/// # Errors
///
/// Всегда [`io::ErrorKind::Unsupported`]: вызов есть только на Windows.
#[cfg(not(windows))]
pub fn copy_file_ex(_src: &Path, _dst: &Path, _overwrite: bool) -> io::Result<u64> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "CopyFileEx is not available"))
}

#[cfg(unix)]
/// Читает расширенный атрибут файла (`getxattr(2)`).
///
/// Пустой атрибут возвращается как пустой `Vec`; отсутствующий атрибут —
/// ошибкой системы.
///
/// # Errors
///
/// Ошибка `getxattr` (например, отсутствующий атрибут), внутренний NUL в
/// пути или имени, либо [`io::ErrorKind::Unsupported`] вне macOS.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub fn get_xattr(path: &Path, name: &str) -> io::Result<Vec<u8>> {
    use std::ffi::CString;

    let c_path = path_to_cstring(path)?;
    let c_name = CString::new(name)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "name contains a NUL byte"))?;
    // SAFETY: `c_path` и `c_name` — валидные NUL-завершённые строки;
    // нулевой буфер при size=0 запрашивает только длину значения.
    let length =
        unsafe { libc::getxattr(c_path.as_ptr(), c_name.as_ptr(), std::ptr::null_mut(), 0, 0, 0) };
    if length < 0 {
        return Err(io::Error::last_os_error());
    }
    let length = usize::try_from(length).unwrap_or(0);
    if length == 0 {
        return Ok(Vec::new());
    }
    let mut value = vec![0_u8; length];
    // SAFETY: буфер `value` валиден и имеет размер `length`, совпадающий
    // с запрошенной длиной атрибута.
    let read = unsafe {
        libc::getxattr(
            c_path.as_ptr(),
            c_name.as_ptr(),
            value.as_mut_ptr().cast::<std::ffi::c_void>(),
            value.len(),
            0,
            0,
        )
    };
    if read < 0 {
        return Err(io::Error::last_os_error());
    }
    value.truncate(usize::try_from(read).unwrap_or(0));
    Ok(value)
}

/// Читает расширенный атрибут файла.
///
/// # Errors
///
/// [`io::ErrorKind::Unsupported`]: расширенные атрибуты реализованы только на
/// macOS.
#[cfg(not(target_os = "macos"))]
pub fn get_xattr(_path: &Path, _name: &str) -> io::Result<Vec<u8>> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "extended attributes are not available"))
}

/// Записывает расширенный атрибут файла (`setxattr(2)`).
///
/// # Errors
///
/// Ошибка `setxattr`, внутренний NUL в пути или имени, либо
/// [`io::ErrorKind::Unsupported`] вне macOS.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub fn set_xattr(path: &Path, name: &str, value: &[u8]) -> io::Result<()> {
    use std::ffi::CString;

    let c_path = path_to_cstring(path)?;
    let c_name = CString::new(name)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "name contains a NUL byte"))?;
    // SAFETY: `c_path` и `c_name` валидны; буфер `value` живёт на время
    // вызова, его длина передана явно (пустой срез — нулевой указатель).
    let result = unsafe {
        libc::setxattr(
            c_path.as_ptr(),
            c_name.as_ptr(),
            value.as_ptr().cast::<std::ffi::c_void>(),
            value.len(),
            0,
            0,
        )
    };
    if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Записывает расширенный атрибут файла.
///
/// # Errors
///
/// [`io::ErrorKind::Unsupported`]: расширенные атрибуты реализованы только на
/// macOS.
#[cfg(not(target_os = "macos"))]
pub fn set_xattr(_path: &Path, _name: &str, _value: &[u8]) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "extended attributes are not available"))
}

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

    #[test]
    fn copy_file_range__non_linux__returns_unsupported() {
        let dir = TempDir::new("sysfs-cfr-stub").expect("temp dir");
        let src_path = dir.path().join("src");
        let dst_path = dir.path().join("dst");
        fs::write(&src_path, b"abc").expect("write");
        fs::write(&dst_path, b"").expect("write dst");
        let src = fs::File::open(&src_path).expect("open src");
        let dst = fs::File::open(&dst_path).expect("open dst");
        let result = copy_file_range(&src, &dst, 3);
        #[cfg(target_os = "linux")]
        assert_eq!(result.expect("copy"), 3);
        #[cfg(not(target_os = "linux"))]
        assert_eq!(result.expect_err("unsupported").kind(), io::ErrorKind::Unsupported);
    }

    #[test]
    fn copy_file_range__linux__copies_and_reports_errors() {
        #[cfg(target_os = "linux")]
        {
            let dir = TempDir::new("sysfs-cfr").expect("temp dir");
            let src_path = dir.path().join("src");
            let dst_path = dir.path().join("dst");
            fs::write(&src_path, b"abcdef").expect("write");
            let src = fs::File::open(&src_path).expect("open src");
            let dst = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&dst_path)
                .expect("open dst");
            assert_eq!(copy_file_range(&src, &dst, 3).expect("first"), 3);
            assert_eq!(copy_file_range(&src, &dst, 100).expect("rest"), 3);
            assert_eq!(fs::read(&dst_path).expect("read"), b"abcdef");
            let read_only = fs::File::open(&src_path).expect("open src");
            assert!(copy_file_range(&src, &read_only, 1).is_err());
        }
        #[cfg(not(target_os = "linux"))]
        {
            let dir = TempDir::new("sysfs-cfr-linux-only").expect("temp dir");
            let path = dir.path().join("f");
            fs::write(&path, b"x").expect("write");
            let file = fs::File::open(&path).expect("open");
            assert_eq!(
                copy_file_range(&file, &file, 1).expect_err("unsupported").kind(),
                io::ErrorKind::Unsupported
            );
        }
    }

    #[test]
    fn clone_file__supported_fs__creates_independent_copy_and_errors() {
        let dir = TempDir::new("sysfs-clone").expect("temp dir");
        let src_path = dir.path().join("src");
        let dst_path = dir.path().join("dst");
        fs::write(&src_path, b"reflink-data").expect("write src");
        let result = clone_file(&src_path, &dst_path);
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            match result {
                Ok(()) => {
                    assert_eq!(fs::read(&dst_path).expect("read dst"), b"reflink-data");
                    fs::write(&dst_path, b"changed").expect("write dst");
                    assert_eq!(fs::read(&src_path).expect("read src"), b"reflink-data");
                }
                Err(error) => {
                    // Некоторые ФС (tmpfs/overlayfs и т. п.) не поддерживают
                    // реф-линки: контракт — вернуть ошибку, не оставляя файл.
                    assert!(matches!(
                        error.kind(),
                        io::ErrorKind::Unsupported
                            | io::ErrorKind::InvalidInput
                            | io::ErrorKind::Other
                    ));
                    assert!(!dst_path.exists());
                }
            }
            assert!(clone_file(&dir.path().join("missing"), &dir.path().join("x")).is_err());
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        assert_eq!(result.expect_err("unsupported").kind(), io::ErrorKind::Unsupported);
    }

    #[test]
    fn xattr__roundtrip_and_errors__follow_contract() {
        let dir = TempDir::new("sysfs-xattr").expect("temp dir");
        let path = dir.path().join("file");
        fs::write(&path, b"x").expect("write");
        let result = set_xattr(&path, "com.mucommander.test.attr", b"value");
        #[cfg(target_os = "macos")]
        {
            result.expect("set xattr");
            assert_eq!(get_xattr(&path, "com.mucommander.test.attr").expect("get"), b"value");
            set_xattr(&path, "com.mucommander.test.empty", b"").expect("set empty");
            assert_eq!(
                get_xattr(&path, "com.mucommander.test.empty").expect("get empty"),
                Vec::<u8>::new()
            );
            assert!(get_xattr(&path, "com.mucommander.test.missing").is_err());
            assert!(
                set_xattr(&dir.path().join("missing"), "com.mucommander.test.attr", b"v").is_err()
            );
            let nul = Path::new(OsStr::from_bytes(b"/tmp/mc\0bad"));
            assert_eq!(
                get_xattr(nul, "com.mucommander.test.attr").expect_err("nul").kind(),
                io::ErrorKind::InvalidInput
            );
            assert_eq!(
                get_xattr(&path, "bad\0name").expect_err("nul name").kind(),
                io::ErrorKind::InvalidInput
            );
            assert_eq!(
                set_xattr(&path, "bad\0name", b"v").expect_err("nul name").kind(),
                io::ErrorKind::InvalidInput
            );
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(result.expect_err("unsupported").kind(), io::ErrorKind::Unsupported);
            assert_eq!(
                get_xattr(&path, "attr").expect_err("unsupported").kind(),
                io::ErrorKind::Unsupported
            );
        }
    }

    #[test]
    fn copy_file_ex__non_windows__returns_unsupported() {
        let dir = TempDir::new("sysfs-copyfileex").expect("temp dir");
        let src = dir.path().join("src");
        let dst = dir.path().join("dst");
        fs::write(&src, b"x").expect("write src");
        let result = copy_file_ex(&src, &dst, true);
        #[cfg(windows)]
        {
            result.expect("copy");
            assert_eq!(fs::read(&dst).expect("read"), b"x");
            assert!(copy_file_ex(&src, &dst, false).is_err());
        }
        #[cfg(not(windows))]
        assert_eq!(result.expect_err("unsupported").kind(), io::ErrorKind::Unsupported);
    }
}
