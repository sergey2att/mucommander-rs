//! Разрешение путей из командной строки в файлы VFS и защита от опасных
//! аргументов.

use std::ffi::OsStr;
use std::sync::Arc;

use mc_vfs::FileHandle;
use mc_vfs_local::LocalFile;

/// Превращает аргумент в локальный файл. Имя не интерпретируется: `~`, `?`,
/// `#` — обычные символы (shell уже всё раскрыл), `..` разрешает ОС.
/// Завершающий `/` требует, чтобы путь был существующим каталогом.
pub fn resolve(arg: &OsStr) -> Result<FileHandle, String> {
    // ponytail: URL VFS — это строка, поэтому не-UTF-8 аргументы отклоняются;
    // снимется вместе с переходом `FileUrl` на байтовые пути.
    let text = arg
        .to_str()
        .ok_or_else(|| format!("{}: path is not valid UTF-8", arg.to_string_lossy()))?;
    let file = local_file(text).map_err(|error| format!("'{text}': {error}"))?;
    let file = FileHandle::new(Arc::new(file));
    if text.ends_with('/') && !file.is_directory() {
        return Err(format!("{text}: not a directory"));
    }
    Ok(file)
}

fn local_file(text: &str) -> Result<LocalFile, Box<dyn std::error::Error>> {
    let absolute = std::path::absolute(text)?;
    // Не-UTF-8 здесь может оказаться только текущий каталог.
    let absolute = absolute.to_str().ok_or("path is not valid UTF-8")?;
    Ok(LocalFile::from_path(absolute)?)
}

/// Есть ли запись в ФС: `exists` разыменовывает ссылки и не видит битую.
pub fn entry_exists(file: &FileHandle) -> bool {
    file.exists() || file.is_symlink()
}

/// [`resolve`] для пути, который обязан существовать.
pub fn existing(arg: &OsStr) -> Result<FileHandle, String> {
    let file = resolve(arg)?;
    if entry_exists(&file) {
        Ok(file)
    } else {
        Err(format!("{}: no such file or directory", arg.to_string_lossy()))
    }
}

/// Отклоняет источник `cp`/`mv`/`rm`, указывающий на корень, `.` или `..`:
/// нормализация пути молча превратила бы `dir/.` в `dir`.
pub fn reject_special(arg: &OsStr) -> Result<(), String> {
    let text = arg.to_string_lossy();
    let trimmed = text.trim_end_matches('/');
    if trimmed.is_empty() && !text.is_empty() {
        return Err(format!("{text}: refusing to operate on the root directory"));
    }
    if matches!(trimmed.rsplit('/').next(), Some("." | "..")) {
        return Err(format!("{text}: refusing to operate on '.' or '..'"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;

    #[test]
    fn resolve__special_names__are_literal() {
        let dir = TempDir::new("cli-resolve").expect("temp dir");
        for name in ["~", "a?b", "c#d", "e:f"] {
            let path = dir.path().join(name);
            let file = resolve(path.as_os_str()).expect("resolve");
            assert_eq!(file.name(), name);
        }
    }

    #[test]
    fn local_file__relative_and_empty__absolutizes_or_errors() {
        assert!(local_file("src").expect("relative").path().is_absolute());
        assert!(local_file("").is_err());
    }

    #[test]
    fn resolve__relative__is_based_on_current_directory() {
        let file = resolve(OsStr::new("Cargo.toml")).expect("resolve");
        assert!(file.exists());
    }

    #[test]
    fn resolve__trailing_separator_on_file_and_empty__errors() {
        assert_eq!(
            resolve(OsStr::new("Cargo.toml/")).expect_err("file"),
            "Cargo.toml/: not a directory"
        );
        assert!(resolve(OsStr::new("src/")).is_ok());
        assert!(resolve(OsStr::new("")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn resolve__non_utf8__errors() {
        use std::os::unix::ffi::OsStrExt;

        let error = resolve(OsStr::from_bytes(&[b'/', 0xff])).expect_err("utf-8");
        assert!(error.ends_with("path is not valid UTF-8"));
    }

    #[cfg(unix)]
    #[test]
    fn entry_exists__broken_link__true() {
        let dir = TempDir::new("cli-exists").expect("temp dir");
        let link = dir.path().join("broken");
        std::os::unix::fs::symlink("gone", &link).expect("symlink");
        assert!(entry_exists(&resolve(link.as_os_str()).expect("link")));
        let missing = dir.path().join("gone");
        assert!(!entry_exists(&resolve(missing.as_os_str()).expect("missing")));
    }

    #[test]
    fn existing__missing__errors() {
        assert_eq!(
            existing(OsStr::new("mc-missing")).expect_err("missing"),
            "mc-missing: no such file or directory"
        );
        assert!(existing(OsStr::new("Cargo.toml")).is_ok());
    }

    #[test]
    fn reject_special__root_and_dots__errors() {
        for bad in ["/", "//", ".", "..", "a/.", "a/..", "a/../", "/.."] {
            assert!(reject_special(OsStr::new(bad)).is_err(), "{bad}");
        }
        for good in ["a", "a/", ".hidden", "..a", "/tmp", "a..", ""] {
            assert!(reject_special(OsStr::new(good)).is_ok(), "{good}");
        }
    }
}
