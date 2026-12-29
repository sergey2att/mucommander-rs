//! Платформенные вызовы macOS: перемещение файлов в корзину через
//! `NSFileManager` (`MacFileUtils.moveToTrash` Java-оригинала).
//!
//! Это единственное место с `unsafe` для нужд `mc-os-macos` (R4: `unsafe`
//! допустим только в `mc-sys-*`, с `// SAFETY:`-обоснованием и тестом).
//! Собственных внешних зависимостей нет: Objective-C runtime
//! (`objc_msgSend`/`objc_getClass`) и Foundation линкуются напрямую.
//! На платформах, отличных от macOS, функция возвращает
//! [`std::io::ErrorKind::Unsupported`].
#![deny(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![cfg_attr(test, allow(non_snake_case))]

use std::io;
use std::path::{Path, PathBuf};

/// Перемещает локальный файл или каталог в корзину пользователя
/// (`NSFileManager trashItemAtURL:resultingItemURL:error:`).
///
/// Возвращает путь, под которым элемент оказался в корзине (имя может быть
/// изменено системой при коллизии).
///
/// # Errors
///
/// [`io::ErrorKind::InvalidInput`], если путь не в UTF-8 или содержит NUL;
/// ошибка `NSFileManager` (несуществующий файл, нет прав и т. п.); либо
/// [`io::ErrorKind::Unsupported`] вне macOS.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub fn trash_file(path: &Path) -> io::Result<PathBuf> {
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::ptr;

    // `objc_msgSend` — одна функция, но вызывается с разными сигнатурами
    // (как в Java-оригинале с JNA); линт о redeclare здесь ожидаем.
    #[allow(clashing_extern_declarations)]
    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        #[link_name = "objc_msgSend"]
        fn msg_send_id(receiver: *mut c_void, selector: *mut c_void) -> *mut c_void;
        #[link_name = "objc_msgSend"]
        fn msg_send_id_arg(
            receiver: *mut c_void,
            selector: *mut c_void,
            argument: *mut c_void,
        ) -> *mut c_void;
        #[link_name = "objc_msgSend"]
        fn msg_send_bool_3(
            receiver: *mut c_void,
            selector: *mut c_void,
            first: *mut c_void,
            second: *mut c_void,
            third: *mut c_void,
        ) -> i8;
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {}

    let path_text = path
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path is not valid UTF-8"))?;
    let c_path = CString::new(path_text)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains a NUL byte"))?;

    let trashed = {
        // SAFETY: селекторы и классы Foundation существуют в загруженной
        // платформе; все сообщения отправляются с точными сигнатурами
        // (`objc_msgSend` вызывается через отдельные типизированные
        // объявления), указатели валидны на время вызова, а авторейлиз-пул
        // снимает временные объекты после чтения результата.
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let string_class = objc_getClass(c"NSString".as_ptr());
            let url_class = objc_getClass(c"NSURL".as_ptr());
            let file_manager_class = objc_getClass(c"NSFileManager".as_ptr());
            let ns_path = msg_send_id_arg(
                string_class,
                sel_registerName(c"stringWithUTF8String:".as_ptr()),
                c_path.as_ptr().cast_mut().cast::<c_void>(),
            );
            let url = if ns_path.is_null() {
                ptr::null_mut()
            } else {
                msg_send_id_arg(url_class, sel_registerName(c"fileURLWithPath:".as_ptr()), ns_path)
            };
            let file_manager = if url.is_null() {
                ptr::null_mut()
            } else {
                msg_send_id(file_manager_class, sel_registerName(c"defaultManager".as_ptr()))
            };
            let mut resulting_url: *mut c_void = ptr::null_mut();
            let mut error: *mut c_void = ptr::null_mut();
            let trashed = if file_manager.is_null() {
                None
            } else {
                let success = msg_send_bool_3(
                    file_manager,
                    sel_registerName(c"trashItemAtURL:resultingItemURL:error:".as_ptr()),
                    url,
                    (&raw mut resulting_url).cast::<c_void>(),
                    (&raw mut error).cast::<c_void>(),
                );
                if success == 0 || resulting_url.is_null() {
                    None
                } else {
                    let ns_result_path =
                        msg_send_id(resulting_url, sel_registerName(c"path".as_ptr()));
                    if ns_result_path.is_null() {
                        None
                    } else {
                        let utf8 =
                            msg_send_id(ns_result_path, sel_registerName(c"UTF8String".as_ptr()))
                                .cast::<c_char>();
                        if utf8.is_null() {
                            None
                        } else {
                            Some(PathBuf::from(CStr::from_ptr(utf8).to_string_lossy().into_owned()))
                        }
                    }
                }
            };
            objc_autoreleasePoolPop(pool);
            trashed
        }
    };

    trashed.ok_or_else(|| {
        io::Error::other(format!("NSFileManager failed to move {} to trash", path.display()))
    })
}

/// Перемещает локальный файл или каталог в корзину пользователя.
///
/// # Errors
///
/// [`io::ErrorKind::Unsupported`]: корзина через `NSFileManager` реализована
/// только на macOS.
#[cfg(not(target_os = "macos"))]
pub fn trash_file(_path: &Path) -> io::Result<PathBuf> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "macOS trash is not available"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use mc_testkit::TempDir;

    use super::*;

    #[test]
    fn trash_file__file_on_macos__moves_to_trash_and_reports_path() {
        let result = trash_file(Path::new("/definitely/missing/mc-file"));
        #[cfg(target_os = "macos")]
        {
            use std::ffi::OsStr;
            use std::os::unix::ffi::OsStrExt;

            assert!(result.is_err());
            let dir = TempDir::new("sysmacos-trash").expect("temp dir");
            let file = dir.path().join("mc-sys-macos-test.txt");
            fs::write(&file, b"trash me").expect("write");
            let trashed = trash_file(&file).expect("trash");
            assert!(!file.exists());
            assert!(trashed.exists());
            assert_eq!(fs::read(&trashed).expect("read trashed"), b"trash me");
            // Убираем файл из настоящей корзины пользователя.
            fs::remove_file(&trashed).expect("cleanup trashed");

            let invalid = Path::new(OsStr::from_bytes(b"/tmp/mc-\xff"));
            assert_eq!(
                trash_file(invalid).expect_err("invalid utf-8").kind(),
                io::ErrorKind::InvalidInput
            );
            let nul = Path::new(OsStr::from_bytes(b"/tmp/mc\0bad"));
            assert_eq!(trash_file(nul).expect_err("nul").kind(), io::ErrorKind::InvalidInput);
        }
        #[cfg(not(target_os = "macos"))]
        assert_eq!(result.expect_err("unsupported").kind(), io::ErrorKind::Unsupported);
    }
}
