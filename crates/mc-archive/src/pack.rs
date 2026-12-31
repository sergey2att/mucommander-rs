//! Упаковка файлов в архив (`ArchiveJob` Java-оригинала).
//!
//! [`pack_files`] повторяет `ArchiveJob.processFile`: файлы набора
//! добавляются рекурсивно, путь записи относителен базового каталога набора
//! (при корне ФС — тоже), каталоги пишутся записью-каталогом и обходятся
//! вглубь, символьные ссылки сохраняются ссылками с целью (`ZipArchiver`
//! пишет цель содержимым, `TarArchiver` — `LF_SYMLINK`, как в оригинале).
//! Комментарий архива передаётся в писатель (его игнорируют форматы, не
//! поддерживающие комментарий), пароль проверяется
//! [`create_archive_writer`](crate::writer::create_archive_writer).
//!
//! Отличия от Java-оригинала:
//!
//! - нет диалога коллизий задания (`FileCollisionDialog` при существующем
//!   архиве): файл назначения перезаписывается, как `Overwrite`;
//! - обход дерева рекурсивный (как `processFile` в Java) без счётчиков
//!   прогресса — прогресс появится с `ProgressDialog` в 11.22.

use std::io;

use mc_vfs::{
    DEFAULT_DIRECTORY_PERMISSIONS, DEFAULT_FILE_PERMISSIONS, FileError, FileHandle, FileSet,
    SimpleFilePermissions,
};

use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::format::ArchiverFormat;
use crate::writer::{ArchiveWriter, create_archive_writer, write_archive_entry};

/// Итог упаковки файлов в архив.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PackStats {
    /// Число добавленных файлов и символических ссылок.
    pub files: u64,
    /// Число добавленных каталогов.
    pub directories: u64,
}

/// Упаковывает файлы набора `files` в новый архив `dest` формата `format`
/// (`ArchiveJob`).
///
/// `comment` записывается, если формат поддерживает комментарий
/// (`Archiver.formatSupportsComment`); `password` — только для Zip
/// ([`ArchiveError::UnsupportedPassword`] для остальных форматов, как
/// `Archiver.checkPasswordSupported`).
///
/// # Errors
///
/// Ошибка открытия/записи архива, чтения исходного файла или листинга
/// каталога — [`ArchiveError::Io`]/[`ArchiveError::UnsupportedPassword`].
pub fn pack_files(
    files: &FileSet,
    dest: &FileHandle,
    format: ArchiverFormat,
    comment: Option<&str>,
    password: Option<&str>,
) -> Result<PackStats, ArchiveError> {
    let mut writer = create_archive_writer(dest, format, password)?;
    if let Some(comment) = comment {
        writer.set_comment(comment);
    }
    let mut stats = PackStats::default();
    let base = files.base_folder().map(|folder| folder.absolute_path_with(true));
    for file in files.files() {
        let entry_path = entry_path(file, base.as_deref());
        add_entry(writer.as_mut(), file, &entry_path, &mut stats)?;
    }
    writer.close()?;
    Ok(stats)
}

/// Путь записи относительно базового каталога набора
/// (`ArchiveJob.getEntryRelativePath`).
fn entry_path(file: &FileHandle, base: Option<&str>) -> String {
    let absolute = file.absolute_path_with(false);
    base.and_then(|base| absolute.strip_prefix(base))
        .filter(|relative| !relative.is_empty())
        .unwrap_or_else(|| file.name())
        .to_owned()
}

/// Запись архива по атрибутам файла (`Archiver.createEntry` +
/// `AbstractArchiveFile`-атрибуты).
fn archive_entry(file: &FileHandle, path: &str, directory: bool) -> ArchiveEntry {
    let mut entry = ArchiveEntry::new(path, directory, file.date(), file.size(), file.exists());
    let defaults =
        if directory { &DEFAULT_DIRECTORY_PERMISSIONS } else { &DEFAULT_FILE_PERMISSIONS };
    entry.set_permissions(SimpleFilePermissions::pad_permissions(file.permissions(), defaults));
    if file.is_symlink()
        && let Ok(target) = file.read_link()
    {
        entry.set_symlink(true);
        entry.set_link_target(Some(target.to_string_lossy().into_owned()));
    }
    entry
}

/// Добавляет файл/каталог и его детей в архив (`ArchiveJob.processFile`).
fn add_entry(
    writer: &mut dyn ArchiveWriter,
    file: &FileHandle,
    path: &str,
    stats: &mut PackStats,
) -> Result<(), ArchiveError> {
    let directory = file.is_directory() && !file.is_symlink();
    let entry = archive_entry(file, path, directory);
    if directory {
        let mut empty = io::empty();
        write_archive_entry(writer, &entry, &mut empty)?;
        stats.directories = stats.directories.saturating_add(1);
        for child in file.children().map_err(file_error)? {
            let child_path = format!("{}/{}", path.trim_end_matches('/'), child.name());
            add_entry(writer, &child, &child_path, stats)?;
        }
    } else {
        let mut input = file.input_stream().map_err(file_error)?;
        write_archive_entry(writer, &entry, &mut input)?;
        stats.files = stats.files.saturating_add(1);
    }
    Ok(())
}

fn file_error(error: FileError) -> ArchiveError {
    match error {
        FileError::Io(error) => ArchiveError::Io(error),
        other => ArchiveError::Io(io::Error::other(other)),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::sync::Arc;

    use mc_testkit::TempDir;
    use mc_vfs::FileHandle;
    use mc_vfs_local::LocalFile;

    use super::*;
    use crate::archive::ArchiveRegistry;

    fn local_handle(path: &std::path::Path) -> FileHandle {
        let location = path.to_str().expect("utf-8 path");
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local")))
    }

    fn file_set(folder: &std::path::Path, names: &[&str]) -> FileSet {
        let base = local_handle(folder);
        let mut set = FileSet::new(Some(base));
        for name in names {
            set.push(local_handle(&folder.join(name)));
        }
        set
    }

    fn entry_names(archive: &dyn crate::archive::Archive) -> Vec<(String, bool)> {
        let mut iterator = archive.entries().expect("entries");
        let mut names = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            names.push((entry.path().to_owned(), entry.is_directory()));
        }
        iterator.close().expect("close");
        names
    }

    #[test]
    fn pack_files__files_and_directories__writes_relative_entries() {
        let temp = TempDir::new("pack-zip").expect("temp");
        let source = temp.path().join("src");
        std::fs::create_dir_all(source.join("dir/sub")).expect("mkdir");
        std::fs::write(source.join("a.txt"), b"hello").expect("write");
        std::fs::write(source.join("dir/b.bin"), [1, 2, 3]).expect("write");
        std::fs::write(source.join("dir/sub/c.txt"), b"deep").expect("write");
        let dest_path = temp.path().join("out.zip");
        let dest = local_handle(&dest_path);
        let files = file_set(&source, &["a.txt", "dir"]);
        let stats =
            pack_files(&files, &dest, ArchiverFormat::Zip, Some("comment"), None).expect("pack");
        assert_eq!(stats, PackStats { files: 3, directories: 2 });

        let registry = ArchiveRegistry::with_builtin_providers();
        let archive = registry.open(&dest, &crate::archive::OpenOptions::new()).expect("open");
        let names = entry_names(archive.as_ref());
        assert_eq!(
            names,
            vec![
                ("a.txt".to_owned(), false),
                ("dir/".to_owned(), true),
                ("dir/b.bin".to_owned(), false),
                ("dir/sub/".to_owned(), true),
                ("dir/sub/c.txt".to_owned(), false),
            ]
        );
        let mut iterator = archive.entries().expect("entries");
        let mut content = Vec::new();
        while let Some(entry) = iterator.next_entry().expect("next") {
            if entry.path() == "dir/b.bin" {
                archive
                    .open_entry(&entry)
                    .expect("stream")
                    .read_to_end(&mut content)
                    .expect("read");
            }
        }
        assert_eq!(content, [1, 2, 3]);
    }

    #[test]
    fn pack_files__single_file_and_password__creates_encrypted_zip() {
        let temp = TempDir::new("pack-encrypted").expect("temp");
        let source = temp.path().join("src");
        std::fs::create_dir_all(&source).expect("mkdir");
        std::fs::write(source.join("secret.txt"), b"top secret").expect("write");
        let dest_path = temp.path().join("secret.zip");
        let dest = local_handle(&dest_path);
        let files = file_set(&source, &["secret.txt"]);
        let stats = pack_files(&files, &dest, ArchiverFormat::Zip, None, Some("pw")).expect("pack");
        assert_eq!(stats, PackStats { files: 1, directories: 0 });

        let registry = ArchiveRegistry::with_builtin_providers();
        let options = crate::archive::OpenOptions::new().with_password("pw");
        let archive = registry.open(&dest, &options).expect("open");
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        let mut content = Vec::new();
        archive.open_entry(&entry).expect("stream").read_to_end(&mut content).expect("read");
        assert_eq!(content, b"top secret");
    }

    #[test]
    fn pack_files__tar_gzip__writes_valid_archive() {
        let temp = TempDir::new("pack-tar").expect("temp");
        let source = temp.path().join("src");
        std::fs::create_dir_all(&source).expect("mkdir");
        std::fs::write(source.join("a.txt"), b"hello").expect("write");
        let dest_path = temp.path().join("out.tar.gz");
        let dest = local_handle(&dest_path);
        let files = file_set(&source, &["a.txt"]);
        pack_files(&files, &dest, ArchiverFormat::TarGzip, None, None).expect("pack");
        let registry = ArchiveRegistry::with_builtin_providers();
        let archive = registry.open(&dest, &crate::archive::OpenOptions::new()).expect("open");
        // Внешний gzip хранит одну запись `/out.tar` (как `GzipArchiveFile` в Java).
        assert_eq!(entry_names(archive.as_ref()), vec![("/out.tar".to_owned(), false)]);
        let mut content = Vec::new();
        let mut iterator = archive.entries().expect("entries");
        let entry = iterator.next_entry().expect("next").expect("entry");
        archive.open_entry(&entry).expect("stream").read_to_end(&mut content).expect("read");
        assert!(content.starts_with(b"a.txt"));
    }

    #[test]
    fn pack_files__password_for_non_zip__unsupported_password() {
        let temp = TempDir::new("pack-bad-password").expect("temp");
        let source = temp.path().join("src");
        std::fs::create_dir_all(&source).expect("mkdir");
        std::fs::write(source.join("a.txt"), b"hello").expect("write");
        let dest = local_handle(&temp.path().join("out.tar"));
        let files = file_set(&source, &["a.txt"]);
        let error =
            pack_files(&files, &dest, ArchiverFormat::Tar, None, Some("pw")).expect_err("password");
        assert!(matches!(error, ArchiveError::UnsupportedPassword(ArchiverFormat::Tar)));
        assert!(!temp.path().join("out.tar").exists());
    }

    #[test]
    fn pack_files__missing_file__propagates_io_error() {
        let temp = TempDir::new("pack-missing").expect("temp");
        let source = temp.path().join("src");
        std::fs::create_dir_all(&source).expect("mkdir");
        let dest = local_handle(&temp.path().join("out.zip"));
        let files = file_set(&source, &["missing.txt"]);
        let error =
            pack_files(&files, &dest, ArchiverFormat::Zip, None, None).expect_err("missing source");
        assert!(matches!(error, ArchiveError::Io(_)));
    }

    #[test]
    fn pack_files__without_base_folder__uses_file_name() {
        let temp = TempDir::new("pack-no-base").expect("temp");
        let source = temp.path().join("src");
        std::fs::create_dir_all(&source).expect("mkdir");
        std::fs::write(source.join("a.txt"), b"hello").expect("write");
        let dest = local_handle(&temp.path().join("out.zip"));
        let mut files = FileSet::new(None);
        files.push(local_handle(&source.join("a.txt")));
        let stats = pack_files(&files, &dest, ArchiverFormat::Zip, None, None).expect("pack");
        assert_eq!(stats, PackStats { files: 1, directories: 0 });
        let registry = ArchiveRegistry::with_builtin_providers();
        let archive = registry.open(&dest, &crate::archive::OpenOptions::new()).expect("open");
        assert_eq!(entry_names(archive.as_ref()), vec![("a.txt".to_owned(), false)]);
    }

    #[test]
    fn file_error__non_io_variant__wrapped_into_io() {
        let error = file_error(FileError::UnsupportedProtocol("x".to_owned()));
        assert!(matches!(error, ArchiveError::Io(_)));
        assert!(error.to_string().contains("Unsupported file protocol: x"));
    }

    #[test]
    fn pack_files__symlink__stores_link_target() {
        #[cfg(unix)]
        {
            let temp = TempDir::new("pack-symlink").expect("temp");
            let source = temp.path().join("src");
            std::fs::create_dir_all(&source).expect("mkdir");
            std::fs::write(source.join("target.txt"), b"data").expect("write");
            std::os::unix::fs::symlink("target.txt", source.join("link.txt")).expect("symlink");
            let dest = local_handle(&temp.path().join("out.zip"));
            let files = file_set(&source, &["link.txt"]);
            let stats = pack_files(&files, &dest, ArchiverFormat::Zip, None, None).expect("pack");
            assert_eq!(stats, PackStats { files: 1, directories: 0 });
            let registry = ArchiveRegistry::with_builtin_providers();
            let archive = registry.open(&dest, &crate::archive::OpenOptions::new()).expect("open");
            let mut iterator = archive.entries().expect("entries");
            let entry = iterator.next_entry().expect("next").expect("entry");
            assert!(entry.is_symlink());
            assert_eq!(entry.link_target(), Some("target.txt"));
        }
    }
}
