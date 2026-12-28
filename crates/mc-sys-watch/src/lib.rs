//! Платформенное слежение за изменениями каталога.
//!
//! - Linux — `inotify` (`inotify_init1` + `inotify_add_watch`, неблокирующее
//!   чтение событий);
//! - macOS/BSD — `kqueue` (`EVFILT_VNODE` на дескрипторе каталога, нулевой
//!   таймаут опроса);
//! - остальные платформы (включая Windows до этапа поддержки Windows) —
//!   [`DirWatcher::watch`] возвращает `Unsupported`, и вызывающий код
//!   откатывается на сравнение даты модификации (`ponytail:` Windows
//!   `ReadDirectoryChangesW` появится вместе с поддержкой Windows — после MVP).
//!
//! Это единственное место с `unsafe` для наблюдения за ФС (R4: `unsafe`
//! допустим только в `mc-sys-*`, с `// SAFETY:`-обоснованием и тестом).
#![deny(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

#[cfg(target_os = "linux")]
mod imp {
    use std::ffi::CString;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    /// Наблюдатель за изменениями одного каталога (`inotify`).
    #[derive(Debug)]
    pub struct DirWatcher {
        fd: OwnedFd,
    }

    impl DirWatcher {
        /// Создаёт наблюдатель для каталога `path` (события create/delete/
        /// modify/attrib/move).
        ///
        /// # Errors
        ///
        /// [`io::ErrorKind::InvalidInput`] при внутреннем NUL в пути или ошибка
        /// `inotify_init1`/`inotify_add_watch` (нет каталога, нет прав, лимит
        /// наблюдений).
        pub fn watch(path: &Path) -> io::Result<Self> {
            let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidInput, "path contains a NUL byte")
            })?;
            let fd = init_inotify()?;
            let mask = libc::IN_CREATE
                | libc::IN_DELETE
                | libc::IN_MODIFY
                | libc::IN_ATTRIB
                | libc::IN_MOVED_FROM
                | libc::IN_MOVED_TO
                | libc::IN_DELETE_SELF
                | libc::IN_MOVE_SELF;
            let _watch_descriptor = add_watch(&fd, &c_path, mask)?;
            Ok(Self { fd })
        }

        /// Неблокирующе проверяет, были ли изменения с прошлого вызова;
        /// вычитывает все накопленные события.
        ///
        /// # Errors
        ///
        /// Ошибка `read` на дескрипторе `inotify`.
        pub fn poll_change(&mut self) -> io::Result<bool> {
            let mut changed = false;
            let mut buffer = [0_u8; 4096];
            loop {
                let read = read_events(&self.fd, &mut buffer)?;
                if read == 0 {
                    break;
                }
                changed = true;
            }
            Ok(changed)
        }
    }

    #[allow(unsafe_code)]
    fn init_inotify() -> io::Result<OwnedFd> {
        // SAFETY: `inotify_init1` не имеет предусловий и возвращает новый
        // дескриптор или `-1`.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: дескриптор только что создан и больше никому не принадлежит.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    #[allow(unsafe_code)]
    fn add_watch(fd: &OwnedFd, path: &CString, mask: u32) -> io::Result<i32> {
        // SAFETY: `fd` валиден, `path` — валидная NUL-завершённая строка.
        let watch_descriptor =
            unsafe { libc::inotify_add_watch(fd.as_raw_fd(), path.as_ptr(), mask) };
        if watch_descriptor < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(watch_descriptor)
    }

    #[allow(unsafe_code)]
    fn read_events(fd: &OwnedFd, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            // SAFETY: `fd` валиден, буфер валиден и имеет длину `buffer.len()`.
            let read = unsafe {
                libc::read(fd.as_raw_fd(), buffer.as_mut_ptr().cast::<libc::c_void>(), buffer.len())
            };
            if read < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                if error.kind() == io::ErrorKind::WouldBlock {
                    return Ok(0);
                }
                return Err(error);
            }
            return Ok(usize::try_from(read).unwrap_or(0));
        }
    }
}

#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "dragonfly"
))]
mod imp {
    use std::ffi::CString;
    use std::io;
    use std::mem::MaybeUninit;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr;

    /// Наблюдатель за изменениями одного каталога (`kqueue`, `EVFILT_VNODE`).
    #[derive(Debug)]
    pub struct DirWatcher {
        kq: OwnedFd,
        _dir: OwnedFd,
    }

    impl DirWatcher {
        /// Создаёт наблюдатель для каталога `path` (запись/удаление/переименование/
        /// изменение атрибутов).
        ///
        /// # Errors
        ///
        /// [`io::ErrorKind::InvalidInput`] при внутреннем NUL в пути или ошибка
        /// `open`/`kqueue`/`kevent` (нет каталога, нет прав, лимит дескрипторов).
        pub fn watch(path: &Path) -> io::Result<Self> {
            let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidInput, "path contains a NUL byte")
            })?;
            let dir = open_dir(&c_path)?;
            let kq = create_kqueue()?;
            register_vnode(&kq, &dir)?;
            Ok(Self { kq, _dir: dir })
        }

        /// Неблокирующе проверяет, были ли изменения с прошлого вызова;
        /// вычитывает все накопленные события.
        ///
        /// # Errors
        ///
        /// Ошибка `kevent` при опросе.
        #[allow(unsafe_code)]
        pub fn poll_change(&mut self) -> io::Result<bool> {
            let mut event = MaybeUninit::<libc::kevent>::uninit();
            let timeout = libc::timespec { tv_sec: 0, tv_nsec: 0 };
            let mut changed = false;
            loop {
                // SAFETY: `self.kq` валиден; список изменений пуст; `event`
                // указывает на достаточный для одной записи буфер; `timeout`
                // валиден на время вызова.
                let count = unsafe {
                    libc::kevent(
                        self.kq.as_raw_fd(),
                        ptr::null(),
                        0,
                        event.as_mut_ptr(),
                        1,
                        &raw const timeout,
                    )
                };
                if count < 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    return Err(error);
                }
                if count == 0 {
                    break;
                }
                changed = true;
            }
            Ok(changed)
        }
    }

    #[allow(unsafe_code)]
    fn open_dir(path: &CString) -> io::Result<OwnedFd> {
        // SAFETY: `path` валиден; `open` не удерживает указатель после возврата.
        let fd = unsafe { libc::open(path.as_ptr(), libc::O_EVTONLY | libc::O_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: дескриптор только что создан и больше никому не принадлежит.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    #[allow(unsafe_code)]
    fn create_kqueue() -> io::Result<OwnedFd> {
        // SAFETY: `kqueue` не имеет предусловий и возвращает новый дескриптор
        // или `-1`.
        let fd = unsafe { libc::kqueue() };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: дескриптор только что создан и больше никому не принадлежит.
        let kq = unsafe { OwnedFd::from_raw_fd(fd) };
        // SAFETY: `kq` валиден; `fcntl(F_SETFD)` не удерживает указатели.
        let status = unsafe { libc::fcntl(kq.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
        if status < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(kq)
    }

    #[allow(unsafe_code)]
    fn register_vnode(kq: &OwnedFd, dir: &OwnedFd) -> io::Result<()> {
        let event = libc::kevent {
            ident: usize::try_from(dir.as_raw_fd()).unwrap_or_default() as libc::uintptr_t,
            filter: libc::EVFILT_VNODE,
            flags: libc::EV_ADD | libc::EV_CLEAR,
            fflags: libc::NOTE_WRITE
                | libc::NOTE_DELETE
                | libc::NOTE_RENAME
                | libc::NOTE_EXTEND
                | libc::NOTE_ATTRIB
                | libc::NOTE_REVOKE,
            data: 0,
            udata: ptr::null_mut(),
        };
        // SAFETY: `kq` и `dir` валидны; `kevent` читает структуру события на
        // время вызова и не удерживает указатель.
        let status = unsafe {
            libc::kevent(kq.as_raw_fd(), &raw const event, 1, ptr::null_mut(), 0, ptr::null())
        };
        if status < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "dragonfly"
)))]
mod imp {
    use std::io;
    use std::path::Path;

    /// Заглушка наблюдателя на платформах без `inotify`/`kqueue`.
    #[derive(Debug)]
    pub struct DirWatcher {
        _private: (),
    }

    impl DirWatcher {
        /// Всегда возвращает `Unsupported`: вызывающий код откатывается на
        /// сравнение даты модификации.
        ///
        /// # Errors
        ///
        /// [`io::ErrorKind::Unsupported`]: платформа не поддерживается.
        pub fn watch(_path: &Path) -> io::Result<Self> {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "directory watching is not supported on this platform",
            ))
        }

        /// Всегда сообщает об отсутствии изменений.
        ///
        /// # Errors
        ///
        /// Никогда.
        pub const fn poll_change(&mut self) -> io::Result<bool> {
            Ok(false)
        }
    }
}

pub use imp::DirWatcher;

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;
    use std::ffi::OsStr;
    use std::fs;
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn poll_until_change(watcher: &mut DirWatcher) -> bool {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if watcher.poll_change().expect("poll change") {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn nul_path() -> PathBuf {
        Path::new(OsStr::from_bytes(b"/tmp/mc\0bad")).to_path_buf()
    }

    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn watch__missing_path__returns_error() {
        let dir = TempDir::new("watch-missing").expect("temp dir");
        let error = DirWatcher::watch(&dir.path().join("missing")).expect_err("missing dir");
        assert!(error.raw_os_error().is_some());
    }

    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn watch__path_with_nul__returns_invalid_input() {
        let error = DirWatcher::watch(&nul_path()).expect_err("nul path");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn poll_change__fresh_watch__reports_no_changes() {
        let dir = TempDir::new("watch-fresh").expect("temp dir");
        let mut watcher = DirWatcher::watch(dir.path()).expect("watch dir");
        assert!(!watcher.poll_change().expect("poll"));
    }

    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn poll_change__file_created_and_deleted__reports_changes() {
        let dir = TempDir::new("watch-create").expect("temp dir");
        let mut watcher = DirWatcher::watch(dir.path()).expect("watch dir");
        let file = dir.path().join("new.txt");
        fs::write(&file, b"data").expect("create file");
        assert!(poll_until_change(&mut watcher), "create event expected");
        // Вычитать оставшиеся события создания, чтобы следующий шаг был чистым.
        std::thread::sleep(Duration::from_millis(50));
        let _ = watcher.poll_change().expect("drain");
        fs::remove_file(&file).expect("remove file");
        assert!(poll_until_change(&mut watcher), "delete event expected");
    }

    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn poll_change__directory_entry_replaced__reports_change() {
        let dir = TempDir::new("watch-modify").expect("temp dir");
        let file = dir.path().join("file.txt");
        fs::write(&file, b"initial").expect("create file");
        let mut watcher = DirWatcher::watch(dir.path()).expect("watch dir");
        std::thread::sleep(Duration::from_millis(50));
        let _ = watcher.poll_change().expect("drain");
        // Атомарная замена файла меняет запись каталога: kqueue на macOS
        // реагирует на изменение каталога, а не содержимого файла.
        let replacement = dir.path().join("replacement.tmp");
        fs::write(&replacement, b"modified content").expect("write replacement");
        fs::rename(&replacement, &file).expect("replace file");
        assert!(poll_until_change(&mut watcher), "modify event expected");
    }

    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn poll_change__watched_directory_removed__reports_change() {
        let dir = TempDir::new("watch-remove-dir").expect("temp dir");
        let path = dir.path().join("content");
        fs::create_dir(&path).expect("create dir");
        let mut watcher = DirWatcher::watch(&path).expect("watch dir");
        fs::remove_dir(&path).expect("remove watched dir");
        assert!(poll_until_change(&mut watcher), "delete-self event expected");
    }

    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn poll_change__after_drain__reports_no_changes() {
        let dir = TempDir::new("watch-drain").expect("temp dir");
        let mut watcher = DirWatcher::watch(dir.path()).expect("watch dir");
        fs::write(dir.path().join("a.txt"), b"a").expect("create file");
        assert!(poll_until_change(&mut watcher));
        // Дать событиям накопиться и вычитать их.
        std::thread::sleep(Duration::from_millis(50));
        let _ = watcher.poll_change().expect("drain");
        assert!(!watcher.poll_change().expect("poll after drain"));
    }

    #[test]
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn watch__unsupported_platform__returns_unsupported() {
        let dir = TempDir::new("watch-unsupported").expect("temp dir");
        let error = DirWatcher::watch(dir.path()).expect_err("unsupported");
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        let mut watcher = DirWatcher { _private: () };
        assert!(!watcher.poll_change().expect("poll"));
    }
}
