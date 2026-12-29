//! Разрешение путей из командной строки в файлы VFS и защита от опасных
//! аргументов.

use std::ffi::OsStr;
use std::sync::Arc;

use mc_archive::ArchiveRegistry;
use mc_vfs::{FileHandle, FileUrl, SchemeRegistry};
use mc_vfs_local::{LocalFile, LocalProtocolProvider};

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
    if text.ends_with('/') && !file.is_directory() {
        return Err(format!("{text}: not a directory"));
    }
    Ok(file)
}

fn local_file(text: &str) -> Result<FileHandle, Box<dyn std::error::Error>> {
    let absolute = std::path::absolute(text)?;
    // Не-UTF-8 здесь может оказаться только текущий каталог.
    let absolute = absolute.to_str().ok_or("path is not valid UTF-8")?;
    let raw = FileHandle::new(Arc::new(LocalFile::from_path(absolute)?));
    let builtins = ArchiveRegistry::with_builtin_providers();
    if (raw.exists() || raw.is_symlink()) && !builtins.is_archive_filename(raw.name()) {
        return Ok(raw);
    }
    Ok(resolve_through_archives(absolute, raw, builtins))
}

/// Строит реестр VFS со встроенными архивами (этап 5.2) и разрешает путь
/// вида `archive.zip/dir/file`, если обычного файла по этому пути нет.
fn resolve_through_archives(
    absolute: &str,
    raw: FileHandle,
    archives: ArchiveRegistry,
) -> FileHandle {
    let mut registry = SchemeRegistry::with_builtin_handlers("");
    LocalProtocolProvider::register(&mut registry);
    registry.set_archive_resolver(Some(Arc::new(archives)));
    let Ok(mut url) = FileUrl::parse("file:///", &registry) else {
        return raw;
    };
    url.set_path(absolute);
    registry.get_file(&url).unwrap_or(raw)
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
        assert!(local_file("src").expect("relative").absolute_path().starts_with('/'));
        assert!(local_file("").is_err());
    }

    #[test]
    fn resolve__archive_paths__navigates_entries() {
        let dir = TempDir::new("cli-paths-archive").expect("temp dir");
        let source = mc_testkit::fixture_path("archives/sample.zip");
        let archive = dir.path().join("sample.zip");
        std::fs::copy(&source, &archive).expect("copy fixture");

        let root = resolve(archive.as_os_str()).expect("archive");
        assert!(root.is_archive());
        assert_eq!(root.children().expect("children").len(), 2);

        let entry_path = format!("{}/dir/hello.txt", archive.display());
        let entry = resolve(OsStr::new(&entry_path)).expect("entry");
        assert_eq!(entry.name(), "hello.txt");
        let mut content = String::new();
        std::io::Read::read_to_string(&mut entry.input_stream().expect("stream"), &mut content)
            .expect("read");
        assert_eq!(content, "hello world");

        let nested_path = format!("{}/dir", archive.display());
        let nested_dir = resolve(OsStr::new(&nested_path)).expect("dir");
        assert!(nested_dir.is_directory());
        assert_eq!(nested_dir.children().expect("children").len(), 3);

        let missing_path = format!("{}/missing/child", archive.display());
        let missing = resolve(OsStr::new(&missing_path)).expect("missing entry");
        assert!(!missing.exists());
    }

    #[test]
    fn resolve__nested_tar_gz__navigates_inner_entries() {
        use mc_archive::{
            ArchiveEntry, ArchiverFormat, create_archive_writer, write_archive_entry,
        };
        use std::io::Cursor;

        let dir = TempDir::new("cli-paths-targz").expect("temp dir");
        let archive_path = dir.path().join("bundle.tar.gz");
        let handle = FileHandle::new(Arc::new(
            LocalFile::from_path(archive_path.to_str().expect("path")).expect("local"),
        ));
        let mut writer =
            create_archive_writer(&handle, ArchiverFormat::TarGzip, None).expect("writer");
        let entry = ArchiveEntry::new("inner/hello.txt", false, 0, 5, true);
        write_archive_entry(&mut *writer, &entry, &mut Cursor::new(b"hello")).expect("write");
        writer.close().expect("close");

        let outer = resolve(archive_path.as_os_str()).expect("outer");
        assert!(outer.is_archive());
        let inner_path = format!("{}/bundle.tar", archive_path.display());
        let inner = resolve(OsStr::new(&inner_path)).expect("inner tar");
        assert!(inner.is_archive());
        let dir_path = format!("{}/bundle.tar/inner", archive_path.display());
        let inner_dir = resolve(OsStr::new(&dir_path)).expect("inner dir");
        assert!(inner_dir.is_directory());
        assert_eq!(inner_dir.children().expect("children").len(), 1);
        let file_path = format!("{}/bundle.tar/inner/hello.txt", archive_path.display());
        let file = resolve(OsStr::new(&file_path)).expect("file");
        let mut content = String::new();
        std::io::Read::read_to_string(&mut file.input_stream().expect("stream"), &mut content)
            .expect("read");
        assert_eq!(content, "hello");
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
