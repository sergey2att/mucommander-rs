//! Листинг каталога вместе с атрибутами: [`list_dir_attrs`].
//!
//! На macOS это `getattrlistbulk(2)`: атрибуты и права всех записей приходят
//! пачками, без `stat`/`access` на каждую. Замер на 10 000 файлов: ~5 мс против
//! ~170 мс у `lstat` + трёх `access`. Ссылки, точки монтирования и записи с
//! неполными атрибутами дозапрашиваются по пути. Firmlink (`/Users`,
//! `/Library`, …) в пакетном ответе неотличим от заглушки, поэтому на томе
//! только для чтения — а firmlink бывают лишь на системном — по пути
//! опрашиваются и все подкаталоги. На остальных платформах все
//! записи опрашиваются по пути.

use std::ffi::OsString;
use std::io;
use std::path::Path;

use crate::{Access, access};

/// Атрибуты цели записи каталога (символические ссылки разыменованы).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetAttrs {
    /// Цель — каталог.
    pub is_directory: bool,
    /// Размер в байтах (`st_size`).
    pub size: u64,
    /// Дата модификации в миллисекундах эпохи.
    pub modified_ms: i64,
    /// Права текущего процесса.
    pub access: Access,
}

/// Запись каталога с атрибутами.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntryAttrs {
    /// Имя без пути.
    pub name: OsString,
    /// Сама запись — символическая ссылка.
    pub is_symlink: bool,
    /// Атрибуты цели; `None`, если цель недоступна (битая ссылка, запись
    /// исчезла, нет прав на `stat`).
    pub target: Option<TargetAttrs>,
}

/// Читает каталог `dir` вместе с атрибутами записей, без `.` и `..`.
/// Порядок записей не определён.
///
/// # Errors
///
/// `dir` не каталог, недоступен или чтение прервано ошибкой ФС.
#[cfg(target_os = "macos")]
pub fn list_dir_attrs(dir: &Path) -> io::Result<Vec<DirEntryAttrs>> {
    macos::list(dir)
}

/// Читает каталог `dir` вместе с атрибутами записей, без `.` и `..`.
/// Порядок записей не определён.
///
/// # Errors
///
/// `dir` не каталог, недоступен или чтение прервано ошибкой ФС.
#[cfg(not(target_os = "macos"))]
pub fn list_dir_attrs(dir: &Path) -> io::Result<Vec<DirEntryAttrs>> {
    std::fs::read_dir(dir)?
        .map(|entry| {
            let entry = entry?;
            Ok(by_path(&entry.path(), entry.file_name()))
        })
        .collect()
}

/// Опрашивает одну запись по пути.
fn by_path(path: &Path, name: OsString) -> DirEntryAttrs {
    let is_symlink =
        std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink());
    let target = std::fs::metadata(path).ok().map(|metadata| TargetAttrs {
        is_directory: metadata.is_dir(),
        size: metadata.len(),
        modified_ms: metadata.modified().map_or(0, epoch_millis),
        access: access(path),
    });
    DirEntryAttrs { name, is_symlink, target }
}

/// Миллисекунды эпохи с отбрасыванием дробной части к нулю.
fn epoch_millis(time: std::time::SystemTime) -> i64 {
    let saturate = |millis: u128| i64::try_from(millis).unwrap_or(i64::MAX);
    match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => saturate(after.as_millis()),
        Err(before) => -saturate(before.duration().as_millis()),
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{OsStr, OsString};
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::Path;

    use super::{DirEntryAttrs, TargetAttrs, by_path};
    use crate::Access;

    /// Размер буфера одной пачки записей.
    const BUFFER_SIZE: usize = 64 * 1024;
    /// Биты `ATTR_CMN_USERACCESS`: значения `R_OK`, `W_OK`, `X_OK`.
    const READ_BIT: u32 = 4;
    const WRITE_BIT: u32 = 2;
    const EXECUTE_BIT: u32 = 1;
    /// `ATTR_CMN_ERROR` из `<sys/attr.h>`; в `libc` отсутствует.
    const ATTR_CMN_ERROR: u32 = 0x2000_0000;
    /// `ATTR_DIR_DATALENGTH` из `<sys/attr.h>`; в `libc` отсутствует.
    const ATTR_DIR_DATALENGTH: u32 = 0x20;
    /// `DIR_MNTSTATUS_MNTPOINT | DIR_MNTSTATUS_TRIGGER` из `<sys/attr.h>`.
    const MOUNT_FLAGS: u32 = 0x1 | 0x2;
    /// `VDIR` и `VLNK` из `<sys/vnode.h>`.
    const OBJECT_DIRECTORY: u32 = 2;
    const OBJECT_SYMLINK: u32 = 5;

    pub(super) fn list(dir: &Path) -> io::Result<Vec<DirEntryAttrs>> {
        // O_DIRECTORY: открытие именованного канала не должно зависать.
        let handle = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY).open(dir)?;
        let mut buffer = vec![0_u8; BUFFER_SIZE];
        let mut entries = Vec::new();
        let stat_directories = on_read_only_volume(&handle)?;
        loop {
            let count = read_batch(&handle, &mut buffer)?;
            if count == 0 {
                return Ok(entries);
            }
            let mut rest = buffer.as_slice();
            for _ in 0..count {
                let (entry, tail) = split_entry(rest).ok_or_else(malformed)?;
                rest = tail;
                let parsed = parse_entry(dir, stat_directories, entry).ok_or_else(malformed)?;
                entries.push(parsed);
            }
        }
    }

    /// Читает очередную пачку записей; `0` — каталог кончился.
    #[allow(unsafe_code)]
    fn read_batch(dir: &File, buffer: &mut [u8]) -> io::Result<usize> {
        use std::os::fd::AsRawFd;

        let mut request = libc::attrlist {
            bitmapcount: libc::ATTR_BIT_MAP_COUNT,
            reserved: 0,
            commonattr: libc::ATTR_CMN_RETURNED_ATTRS
                | ATTR_CMN_ERROR
                | libc::ATTR_CMN_NAME
                | libc::ATTR_CMN_OBJTYPE
                | libc::ATTR_CMN_MODTIME
                | libc::ATTR_CMN_USERACCESS,
            volattr: 0,
            dirattr: libc::ATTR_DIR_MOUNTSTATUS | ATTR_DIR_DATALENGTH,
            fileattr: libc::ATTR_FILE_DATALENGTH,
            forkattr: 0,
        };
        // SAFETY: дескриптор открыт на время вызова; `request` — инициализированная
        // `attrlist`; ядро пишет не более `buffer.len()` байт в `buffer` и не
        // удерживает указатели после возврата.
        let count = unsafe {
            libc::getattrlistbulk(
                dir.as_raw_fd(),
                (&raw mut request).cast(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                0,
            )
        };
        usize::try_from(count).map_err(|_| io::Error::last_os_error())
    }

    /// Смонтирован ли том открытого каталога только для чтения.
    #[allow(unsafe_code)]
    fn on_read_only_volume(dir: &File) -> io::Result<bool> {
        use std::os::fd::AsRawFd;

        let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        // SAFETY: дескриптор открыт на время вызова; `fstatvfs` пишет структуру
        // в предоставленный указатель и не удерживает его.
        if unsafe { libc::fstatvfs(dir.as_raw_fd(), stats.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: вызов вернул 0, структура полностью инициализирована.
        let stats = unsafe { stats.assume_init() };
        Ok(stats.f_flag & libc::ST_RDONLY != 0)
    }

    fn malformed() -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, "malformed getattrlistbulk entry")
    }

    /// Отделяет первую запись: она начинается со своей длины.
    fn split_entry(buffer: &[u8]) -> Option<(&[u8], &[u8])> {
        let length = usize::try_from(Fields { entry: buffer, at: 0 }.u32()?).ok()?;
        if length < 4 {
            return None;
        }
        buffer.split_at_checked(length)
    }

    /// Последовательное чтение полей записи (выравнивание по 4 байта, порядок
    /// байт хоста).
    struct Fields<'a> {
        entry: &'a [u8],
        at: usize,
    }

    impl Fields<'_> {
        fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
            let bytes = self.entry.get(self.at..)?.first_chunk::<N>()?;
            self.at += N;
            Some(*bytes)
        }

        fn u32(&mut self) -> Option<u32> {
            self.bytes().map(u32::from_ne_bytes)
        }

        fn i64(&mut self) -> Option<i64> {
            self.bytes().map(i64::from_ne_bytes)
        }

        /// `attrreference_t`: смещение от начала самой ссылки и длина с NUL.
        fn name(&mut self) -> Option<OsString> {
            let base = self.at;
            let offset = usize::try_from(i32::from_ne_bytes(self.bytes()?)).ok()?;
            let length = usize::try_from(self.u32()?).ok()?;
            let start = base.checked_add(offset)?;
            let bytes = self.entry.get(start..start.checked_add(length)?)?;
            let name = bytes.strip_suffix(&[0]).unwrap_or(bytes);
            Some(OsStr::from_bytes(name).to_owned())
        }
    }

    /// Разбирает запись; `None` — запись повреждена или без имени.
    fn parse_entry(dir: &Path, stat_directories: bool, entry: &[u8]) -> Option<DirEntryAttrs> {
        let mut fields = Fields { entry, at: 4 };
        let common = fields.u32()?;
        let _volume = fields.u32()?;
        let directory = fields.u32()?;
        let file = fields.u32()?;
        let _fork = fields.u32()?;

        let error = if common & ATTR_CMN_ERROR == 0 { 0 } else { fields.u32()? };
        if common & libc::ATTR_CMN_NAME == 0 {
            return None;
        }
        let name = fields.name()?;
        let object = if common & libc::ATTR_CMN_OBJTYPE == 0 { None } else { fields.u32() };
        let modified_ms = if common & libc::ATTR_CMN_MODTIME == 0 {
            None
        } else {
            let seconds = i128::from(fields.i64()?);
            let nanos = i128::from(fields.i64()?);
            i64::try_from((seconds * 1_000_000_000 + nanos) / 1_000_000).ok()
        };
        let bits = if common & libc::ATTR_CMN_USERACCESS == 0 { None } else { fields.u32() };
        let mount = if directory & libc::ATTR_DIR_MOUNTSTATUS == 0 { None } else { fields.u32() };
        let directory_size = if directory & ATTR_DIR_DATALENGTH == 0 { None } else { fields.i64() };
        let file_size = if file & libc::ATTR_FILE_DATALENGTH == 0 { None } else { fields.i64() };

        let is_directory = object == Some(OBJECT_DIRECTORY);
        let size = if is_directory { directory_size } else { file_size };
        // Атрибуты ссылки и точки монтирования описывают не то, что видит `stat`.
        let complete = error == 0
            && object.is_some_and(|object| object != OBJECT_SYMLINK)
            && mount.is_none_or(|flags| flags & MOUNT_FLAGS == 0)
            && !(stat_directories && is_directory);
        match (complete, size.and_then(|size| u64::try_from(size).ok()), modified_ms, bits) {
            (true, Some(size), Some(modified_ms), Some(bits)) => Some(DirEntryAttrs {
                name,
                is_symlink: false,
                target: Some(TargetAttrs {
                    is_directory,
                    size,
                    modified_ms,
                    access: Access {
                        read: bits & READ_BIT != 0,
                        write: bits & WRITE_BIT != 0,
                        execute: bits & EXECUTE_BIT != 0,
                    },
                }),
            }),
            _ => Some(by_path(&dir.join(&name), name)),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use mc_testkit::TempDir;

        /// Собирает запись так, как её укладывает ядро.
        fn entry(common: u32, fields: &[u8]) -> Vec<u8> {
            let mut body = Vec::new();
            for word in [common, 0, 0, 0, 0] {
                body.extend_from_slice(&word.to_ne_bytes());
            }
            body.extend_from_slice(fields);
            let length = u32::try_from(body.len() + 4).expect("length");
            let mut record = length.to_ne_bytes().to_vec();
            record.extend_from_slice(&body);
            record
        }

        #[test]
        fn list__directory__returns_every_entry_across_batches() {
            let dir = TempDir::new("sysfs-bulk").expect("temp dir");
            for index in 0..3000 {
                std::fs::write(dir.path().join(format!("file-{index:05}")), b"x").expect("write");
            }
            let mut names: Vec<_> =
                list(dir.path()).expect("list").into_iter().map(|entry| entry.name).collect();
            names.sort();
            assert_eq!(names.len(), 3000);
            assert_eq!(names[2999], "file-02999");
        }

        #[test]
        fn list__regular_file__errors() {
            let dir = TempDir::new("sysfs-bulk-file").expect("temp dir");
            let path = dir.path().join("f");
            std::fs::write(&path, b"x").expect("write");
            assert!(list(&path).is_err());
        }

        #[test]
        fn read_batch__empty_directory__returns_zero() {
            let dir = TempDir::new("sysfs-bulk-empty").expect("temp dir");
            let handle = File::open(dir.path()).expect("open");
            assert_eq!(read_batch(&handle, &mut [0_u8; 1024]).expect("batch"), 0);
        }

        #[test]
        fn read_batch__not_a_directory__errors() {
            let dir = TempDir::new("sysfs-bulk-not-dir").expect("temp dir");
            let path = dir.path().join("f");
            std::fs::write(&path, b"x").expect("write");
            let handle = File::open(&path).expect("open");
            assert!(read_batch(&handle, &mut [0_u8; 1024]).is_err());
        }

        #[test]
        fn on_read_only_volume__system_and_temp__detects_flag() {
            let dir = TempDir::new("sysfs-bulk-ro").expect("temp dir");
            let temp = File::open(dir.path()).expect("open");
            assert!(!on_read_only_volume(&temp).expect("temp"));
            let system = File::open("/usr").expect("open");
            assert!(on_read_only_volume(&system).expect("system"));
        }

        #[test]
        fn malformed__always__is_invalid_data() {
            assert_eq!(malformed().kind(), io::ErrorKind::InvalidData);
        }

        #[test]
        fn split_entry__truncated_or_short_length__none() {
            assert!(split_entry(&[1, 0]).is_none());
            assert!(split_entry(&2_u32.to_ne_bytes()).is_none());
            assert!(split_entry(&64_u32.to_ne_bytes()).is_none());
            let mut two = entry(0, &[]);
            two.extend_from_slice(b"tail");
            let (first, tail) = split_entry(&two).expect("split");
            assert_eq!((first.len(), tail), (24, &b"tail"[..]));
        }

        #[test]
        fn fields__past_end__none() {
            let mut fields = Fields { entry: &[0; 6], at: 0 };
            assert_eq!(fields.u32(), Some(0));
            assert_eq!(fields.u32(), None);
            assert_eq!(fields.i64(), None);
        }

        #[test]
        fn fields__name_outside_entry__none() {
            let mut reference = 100_i32.to_ne_bytes().to_vec();
            reference.extend_from_slice(&4_u32.to_ne_bytes());
            assert_eq!(Fields { entry: &reference, at: 0 }.name(), None);
        }

        #[test]
        fn parse_entry__without_name__none() {
            assert_eq!(parse_entry(Path::new("/"), false, &entry(0, &[])), None);
        }

        #[test]
        fn parse_entry__entry_error__falls_back_to_path() {
            let dir = TempDir::new("sysfs-bulk-error").expect("temp dir");
            std::fs::write(dir.path().join("f"), b"abc").expect("write");
            let mut fields = 13_u32.to_ne_bytes().to_vec();
            fields.extend_from_slice(&8_i32.to_ne_bytes());
            fields.extend_from_slice(&2_u32.to_ne_bytes());
            fields.extend_from_slice(b"f\0\0\0");
            let record = entry(ATTR_CMN_ERROR | libc::ATTR_CMN_NAME, &fields);
            let parsed = parse_entry(dir.path(), false, &record).expect("entry");
            assert_eq!(parsed.target.map(|target| target.size), Some(3));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::process::Command;
    use std::time::{Duration, UNIX_EPOCH};

    /// Сверяет пакетный листинг с поштучным опросом тех же записей.
    fn assert_matches_by_path(dir: &Path) {
        let entries = list_dir_attrs(dir).expect("list");
        assert_eq!(entries.len(), fs::read_dir(dir).expect("read").count(), "{dir:?}");
        for entry in entries {
            let path = dir.join(&entry.name);
            assert_eq!(entry, by_path(&path, entry.name.clone()), "{path:?}");
        }
    }

    #[test]
    fn list_dir_attrs__mixed_entries__match_per_path_queries() {
        let dir = TempDir::new("sysfs-list").expect("temp dir");
        let root = dir.path();
        fs::create_dir(root.join("sub")).expect("mkdir");
        fs::write(root.join("sub/inner"), b"x").expect("write");
        fs::write(root.join("юникод.txt"), vec![0_u8; 5000]).expect("write");
        symlink("sub", root.join("dir-link")).expect("symlink");
        symlink("юникод.txt", root.join("file-link")).expect("symlink");
        symlink("missing", root.join("broken-link")).expect("symlink");
        for (name, mode) in [("ro", 0o400), ("exec", 0o755), ("locked", 0o000)] {
            fs::write(root.join(name), b"x").expect("write");
            fs::set_permissions(root.join(name), fs::Permissions::from_mode(mode)).expect("chmod");
        }
        let old = fs::File::create(root.join("before-epoch")).expect("create");
        old.set_modified(UNIX_EPOCH - Duration::from_micros(1_234_567)).expect("set time");
        assert!(Command::new("mkfifo").arg(root.join("fifo")).status().expect("mkfifo").success());
        assert_matches_by_path(root);
    }

    #[test]
    fn list_dir_attrs__system_and_mount_directories__match_per_path_queries() {
        for dir in ["/", "/usr", "/usr/bin", "/System/Library", "/Volumes", "/private"] {
            let dir = Path::new(dir);
            if !dir.is_dir() {
                continue;
            }
            assert_matches_by_path(dir);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn list_dir_attrs__immutable_file__is_not_writable() {
        let dir = TempDir::new("sysfs-list-uchg").expect("temp dir");
        let path = dir.path().join("frozen");
        fs::write(&path, b"x").expect("write");
        assert!(
            Command::new("chflags").arg("uchg").arg(&path).status().expect("chflags").success()
        );
        let entries = list_dir_attrs(dir.path());
        let expected = access(&path);
        assert!(
            Command::new("chflags").arg("nouchg").arg(&path).status().expect("chflags").success()
        );
        let target = entries.expect("list")[0].target.expect("target");
        assert_eq!(target.access, expected);
    }

    #[test]
    fn list_dir_attrs__directory_without_search_bit__matches_per_path_queries() {
        let dir = TempDir::new("sysfs-list-noexec").expect("temp dir");
        let listed = dir.path().join("listed");
        fs::create_dir(&listed).expect("mkdir");
        fs::write(listed.join("f"), b"abc").expect("write");
        fs::set_permissions(&listed, fs::Permissions::from_mode(0o400)).expect("chmod");
        let entries = list_dir_attrs(&listed);
        let by_path = by_path(&listed.join("f"), OsString::from("f"));
        fs::set_permissions(&listed, fs::Permissions::from_mode(0o700)).expect("chmod");
        // Без права поиска пакетный вызов может отказать или вернуть то же,
        // что и поштучный опрос, но не больше.
        if let Ok(entries) = entries {
            assert_eq!(entries, [by_path]);
        }
    }

    #[test]
    fn list_dir_attrs__missing_directory__errors() {
        let dir = TempDir::new("sysfs-list-missing").expect("temp dir");
        assert!(list_dir_attrs(&dir.path().join("missing")).is_err());
    }

    #[test]
    fn by_path__missing_entry__has_no_target() {
        let entry = by_path(Path::new("/mc-definitely-missing"), OsString::from("x"));
        assert!(!entry.is_symlink);
        assert_eq!(entry.target, None);
    }

    #[test]
    fn epoch_millis__around_epoch__truncates_toward_zero() {
        assert_eq!(epoch_millis(UNIX_EPOCH + Duration::from_micros(1_999)), 1);
        assert_eq!(epoch_millis(UNIX_EPOCH - Duration::from_micros(1_999)), -1);
    }
}
