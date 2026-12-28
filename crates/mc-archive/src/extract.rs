//! Безопасная распаковка архива в каталог: защита от zip-slip, архивных бомб,
//! символических ссылок наружу и записи через ранее созданные ссылки.
//!
//! [`extract_archive`] обходит записи потоково через [`Archive`] и
//! [`ArchiveEntryIterator`], проверяя каждый путь и каждый прочитанный байт
//! через [`ExtractionGuard`]. Пути записей нормализуются и отклоняются
//! [`sanitize_entry_path`]; символические ссылки создаются только с
//! относительной целью, не выводящей за пределы каталога назначения, а запись
//! через существующую ссылку (в каталоге или созданную этим архивом)
//! запрещена.
//!
//! Отличия от Java `UnpackJob`:
//!
//! - нет диалогов и выбора действий при коллизиях: обычные файлы
//!   перезаписываются, существующие каталоги переиспользуются, существующая
//!   ссылка на месте файла/каталога считается атакой;
//! - метаданные (права/дата) при распаковке пока не применяются — это
//!   добавляется вместе с форматами на этапе 5.2;
//! - частично записанный файл удаляется при ошибке чтения/лимита, если его
//!   не было до распаковки.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use crate::archive::Archive;
use crate::entry::ArchiveEntry;
use crate::error::ArchiveError;
use crate::limits::{ArchiveLimits, ExtractionGuard, copy_entry_limited, is_drive_prefix};

/// Итог распаковки архива.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExtractionStats {
    /// Число обработанных записей (включая каталоги и ссылки).
    pub entries: u64,
    /// Число обычных файлов.
    pub files: u64,
    /// Число каталогов.
    pub directories: u64,
    /// Число символических ссылок.
    pub symlinks: u64,
    /// Число записанных байт содержимого файлов.
    pub bytes: u64,
}

/// Проверяет цель символической ссылки записи `entry_path`.
///
/// Цель должна быть непустой, относительной (не начинаться с `/` или `\`, не
/// иметь префикс диска Windows) и после разрешения `..` относительно каталога
/// записи не выходить за корень архива.
///
/// # Errors
///
/// [`ArchiveError::UnsafeLinkTarget`] при недопустимой цели.
pub fn validate_symlink_target(entry_path: &str, target: &str) -> Result<(), ArchiveError> {
    let unsafe_target = || ArchiveError::UnsafeLinkTarget {
        path: entry_path.to_owned(),
        target: target.to_owned(),
    };
    if target.is_empty() || target.contains('\0') {
        return Err(unsafe_target());
    }
    let normalized = target.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(unsafe_target());
    }

    let entry_components: Vec<&str> =
        entry_path.split('/').filter(|component| !component.is_empty()).collect();
    let mut stack: Vec<&str> = Vec::new();
    if entry_components.len() > 1 {
        stack.extend_from_slice(&entry_components[..entry_components.len() - 1]);
    }

    for component in normalized.split('/') {
        match component {
            "" | "." => {}
            ".." => {
                if stack.pop().is_none() {
                    return Err(unsafe_target());
                }
            }
            other => {
                if stack.is_empty() && is_drive_prefix(other) {
                    return Err(unsafe_target());
                }
                stack.push(other);
            }
        }
    }
    Ok(())
}

/// Создаёт каталоги компонентов `relative` внутри `root`, не проходя через
/// символические ссылки.
fn create_safe_directories(root: &Path, relative: &str) -> Result<(), ArchiveError> {
    let mut current = root.to_path_buf();
    for component in relative.split('/').filter(|component| !component.is_empty()) {
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(ArchiveError::SymlinkTraversal {
                        path: current.to_string_lossy().into_owned(),
                    });
                }
                if !metadata.is_dir() {
                    return Err(ArchiveError::Io(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        format!("{}: not a directory", current.display()),
                    )));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current)?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn parent_relative(relative: &str) -> &str {
    relative.rsplit_once('/').map_or("", |(parent, _)| parent)
}

#[cfg(unix)]
fn create_symlink(target: &str, path: &Path) -> Result<(), ArchiveError> {
    std::os::unix::fs::symlink(target, path).map_err(Into::into)
}

#[cfg(windows)]
fn create_symlink(target: &str, path: &Path) -> Result<(), ArchiveError> {
    std::os::windows::fs::symlink_file(target, path).map_err(Into::into)
}

#[cfg(not(any(unix, windows)))]
fn create_symlink(_target: &str, _path: &Path) -> Result<(), ArchiveError> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "symlinks are not supported").into())
}

fn extract_symlink(
    destination: &Path,
    relative: &str,
    entry: &ArchiveEntry,
    stats: &mut ExtractionStats,
) -> Result<(), ArchiveError> {
    let target = entry.link_target().filter(|target| !target.is_empty()).ok_or_else(|| {
        ArchiveError::UnsafeLinkTarget { path: relative.to_owned(), target: String::new() }
    })?;
    validate_symlink_target(relative, target)?;
    create_safe_directories(destination, parent_relative(relative))?;
    let path = destination.join(relative);
    if fs::symlink_metadata(&path).is_ok() {
        return Err(ArchiveError::Io(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists", path.display()),
        )));
    }
    create_symlink(target, &path)?;
    stats.symlinks = stats.symlinks.saturating_add(1);
    Ok(())
}

fn extract_file<A: Archive + ?Sized>(
    archive: &A,
    destination: &Path,
    relative: &str,
    entry: &ArchiveEntry,
    guard: &mut ExtractionGuard,
    stats: &mut ExtractionStats,
) -> Result<(), ArchiveError> {
    create_safe_directories(destination, parent_relative(relative))?;
    let path = destination.join(relative);
    let existed = match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(ArchiveError::SymlinkTraversal {
                    path: path.to_string_lossy().into_owned(),
                });
            }
            if metadata.is_dir() {
                return Err(ArchiveError::Io(io::Error::new(
                    io::ErrorKind::IsADirectory,
                    format!("{} is a directory", path.display()),
                )));
            }
            true
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };

    let result = (|| -> Result<u64, ArchiveError> {
        let mut input = archive.open_entry(entry)?;
        let mut output = fs::File::create(&path)?;
        let copied = copy_entry_limited(&mut *input, &mut output, guard)?;
        output.flush()?;
        Ok(copied)
    })();

    match result {
        Ok(copied) => {
            stats.files = stats.files.saturating_add(1);
            stats.bytes = stats.bytes.saturating_add(copied);
            Ok(())
        }
        Err(error) => {
            if !existed {
                let _ = fs::remove_file(&path);
            }
            Err(error)
        }
    }
}

fn extract_entry<A: Archive + ?Sized>(
    archive: &A,
    destination: &Path,
    entry: &ArchiveEntry,
    guard: &mut ExtractionGuard,
    stats: &mut ExtractionStats,
) -> Result<(), ArchiveError> {
    let path = entry.path();
    let relative = path.strip_suffix('/').unwrap_or(path);
    if entry.is_symlink() {
        extract_symlink(destination, relative, entry, stats)
    } else if entry.is_directory() {
        create_safe_directories(destination, relative)?;
        stats.directories = stats.directories.saturating_add(1);
        Ok(())
    } else {
        extract_file(archive, destination, relative, entry, guard, stats)
    }
}

fn extract_entries<A: Archive + ?Sized>(
    archive: &A,
    destination: &Path,
    guard: &mut ExtractionGuard,
    stats: &mut ExtractionStats,
) -> Result<(), ArchiveError> {
    let mut iterator = archive.entries()?;
    let result = (|| -> Result<(), ArchiveError> {
        while let Some(raw_entry) = iterator.next_entry()? {
            let entry = guard.check_entry(raw_entry)?;
            extract_entry(archive, destination, &entry, guard, stats)?;
        }
        Ok(())
    })();
    let close_result = iterator.close();
    result?;
    close_result?;
    Ok(())
}

/// Распаковывает архив в каталог `destination` с проверкой лимитов и
/// безопасности путей.
///
/// Каталог назначения создаётся, если его нет. Записи обходятся один раз в
/// порядке итератора; содержимое файлов копируется потоково (64 `КиБ`) с
/// подсчётом фактически прочитанных байт.
///
/// # Errors
///
/// [`ArchiveError::UnsafePath`], [`ArchiveError::UnsafeLinkTarget`],
/// [`ArchiveError::SymlinkTraversal`], [`ArchiveError::LimitExceeded`],
/// [`ArchiveError::Io`] или ошибка [`Archive::entries`].
pub fn extract_archive<A: Archive + ?Sized>(
    archive: &A,
    destination: &Path,
    limits: &ArchiveLimits,
) -> Result<ExtractionStats, ArchiveError> {
    fs::create_dir_all(destination)?;
    let mut guard = ExtractionGuard::new(*limits);
    let mut stats = ExtractionStats::default();
    extract_entries(archive, destination, &mut guard, &mut stats)?;
    stats.entries = guard.entries();
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestArchive;
    use mc_testkit::TempDir;

    #[test]
    fn validate_symlink_target__relative_inside__allowed() {
        assert!(validate_symlink_target("dir/link", "target.txt").is_ok());
        assert!(validate_symlink_target("dir/link", "../other.txt").is_ok());
        assert!(validate_symlink_target("dir/sub/link", "../../top.txt").is_ok());
        assert!(validate_symlink_target("link", "dir/file").is_ok());
        assert!(validate_symlink_target("dir/link", ".").is_ok());
        assert!(validate_symlink_target("dir/link", "../").is_ok());
    }

    #[test]
    fn validate_symlink_target__escapes_and_absolute__rejected() {
        for target in [
            "",
            "/etc/passwd",
            "\\etc\\passwd",
            "../outside",
            "dir/../../outside",
            "C:\\Windows\\system32",
            "a\0b",
        ] {
            let error = validate_symlink_target("link", target).expect_err(target);
            assert!(
                matches!(&error, ArchiveError::UnsafeLinkTarget { path, .. } if path == "link"),
                "target {target:?}: {error}"
            );
        }
        let error = validate_symlink_target("dir/link", "../../outside").expect_err("escape");
        assert!(matches!(error, ArchiveError::UnsafeLinkTarget { .. }));
    }

    #[test]
    fn extract_archive__files_dirs_and_symlinks__extracts_content() {
        let temp = TempDir::new("archive-extract").expect("temp");
        let archive = TestArchive::new()
            .entry(ArchiveEntry::new("dir/", true, 0, 0, true))
            .entry(ArchiveEntry::new("dir/hello.txt", false, 0, 5, true))
            .content("dir/hello.txt", b"hello")
            .entry(ArchiveEntry::new("dir/empty.txt", false, 0, 0, true))
            .entry(ArchiveEntry::new("top.bin", false, 0, 3, true))
            .content("top.bin", &[0, 1, 2])
            .symlink("dir/link", "hello.txt");
        let stats = extract_archive(&archive, temp.path(), &ArchiveLimits::default()).expect("ok");
        assert_eq!(stats.entries, 5);
        assert_eq!(stats.files, 3);
        assert_eq!(stats.directories, 1);
        assert_eq!(stats.symlinks, 1);
        assert_eq!(stats.bytes, 8);
        assert_eq!(fs::read(temp.path().join("dir/hello.txt")).expect("read"), b"hello");
        assert_eq!(fs::read(temp.path().join("dir/empty.txt")).expect("read"), b"");
        assert_eq!(fs::read(temp.path().join("top.bin")).expect("read"), [0, 1, 2]);
        let target = fs::read_link(temp.path().join("dir/link")).expect("link");
        assert_eq!(target.to_string_lossy(), "hello.txt");
        assert_eq!(fs::read(temp.path().join("dir/link")).expect("follow link"), b"hello");
    }

    #[test]
    fn extract_archive__child_before_parent__creates_parent_dirs() {
        let temp = TempDir::new("archive-extract-order").expect("temp");
        let archive = TestArchive::new()
            .entry(ArchiveEntry::new("a/b/c.txt", false, 0, 2, true))
            .content("a/b/c.txt", b"ok");
        let stats = extract_archive(&archive, temp.path(), &ArchiveLimits::default()).expect("ok");
        assert_eq!(stats.files, 1);
        assert_eq!(fs::read(temp.path().join("a/b/c.txt")).expect("read"), b"ok");
    }

    #[test]
    fn extract_archive__zip_slip_paths__rejected_without_writing_outside() {
        for path in ["../evil.txt", "dir/../../evil.txt", "/tmp/evil.txt", "C:\\evil.txt"] {
            let temp = TempDir::new("archive-slip").expect("temp");
            let archive = TestArchive::new()
                .entry(ArchiveEntry::new(path, false, 0, 4, true))
                .content(path, b"evil");
            let error =
                extract_archive(&archive, temp.path(), &ArchiveLimits::default()).expect_err(path);
            assert!(matches!(error, ArchiveError::UnsafePath { .. }), "path {path}: {error}");
            let outside = temp.path().parent().expect("parent").join("evil.txt");
            assert!(!outside.exists());
            assert!(!temp.path().join("evil.txt").exists());
        }
    }

    #[test]
    fn extract_archive__entry_count_limit__rejected_before_extract() {
        let temp = TempDir::new("archive-count").expect("temp");
        let archive = TestArchive::new()
            .entry(ArchiveEntry::new("a.txt", false, 0, 1, true))
            .entry(ArchiveEntry::new("b.txt", false, 0, 1, true))
            .content("a.txt", b"a")
            .content("b.txt", b"b");
        let limits = ArchiveLimits { max_entries: 1, ..ArchiveLimits::default() };
        let error = extract_archive(&archive, temp.path(), &limits).expect_err("limit");
        assert!(matches!(
            error,
            ArchiveError::LimitExceeded { kind: crate::error::LimitKind::Entries, .. }
        ));
        assert!(temp.path().join("a.txt").exists());
        assert!(!temp.path().join("b.txt").exists());
    }

    #[test]
    fn extract_archive__bomb_with_lying_size__stops_and_removes_partial_file() {
        let temp = TempDir::new("archive-bomb").expect("temp");
        let archive = TestArchive::new()
            .entry(ArchiveEntry::new("bomb.bin", false, 0, 1, true))
            .content("bomb.bin", &vec![0_u8; 1024]);
        let limits = ArchiveLimits {
            max_entries: 10,
            max_entry_size: 10,
            max_total_size: 100,
            max_depth: 10,
        };
        let error = extract_archive(&archive, temp.path(), &limits).expect_err("bomb");
        assert!(matches!(
            error,
            ArchiveError::LimitExceeded { kind: crate::error::LimitKind::EntrySize, .. }
        ));
        assert!(!temp.path().join("bomb.bin").exists());
    }

    #[test]
    fn extract_archive__total_size_limit__rejected() {
        let temp = TempDir::new("archive-total").expect("temp");
        let archive = TestArchive::new()
            .entry(ArchiveEntry::new("a.bin", false, 0, -1, true))
            .content("a.bin", &[1; 8])
            .entry(ArchiveEntry::new("b.bin", false, 0, -1, true))
            .content("b.bin", &[2; 8]);
        let limits = ArchiveLimits {
            max_entries: 10,
            max_entry_size: 100,
            max_total_size: 10,
            max_depth: 10,
        };
        let error = extract_archive(&archive, temp.path(), &limits).expect_err("total");
        assert!(matches!(
            error,
            ArchiveError::LimitExceeded { kind: crate::error::LimitKind::TotalSize, .. }
        ));
        assert!(temp.path().join("a.bin").exists());
        assert!(!temp.path().join("b.bin").exists());
    }

    #[test]
    fn extract_archive__symlink_escape_and_missing_target__rejected() {
        let temp = TempDir::new("archive-link").expect("temp");
        let archive = TestArchive::new().symlink("link", "../outside");
        let error =
            extract_archive(&archive, temp.path(), &ArchiveLimits::default()).expect_err("escape");
        assert!(matches!(error, ArchiveError::UnsafeLinkTarget { .. }));
        assert!(fs::symlink_metadata(temp.path().join("link")).is_err());

        let archive = TestArchive::new().symlink("link", "");
        let error = extract_archive(&archive, temp.path(), &ArchiveLimits::default())
            .expect_err("empty target");
        assert!(matches!(error, ArchiveError::UnsafeLinkTarget { .. }));
    }

    #[test]
    fn extract_archive__write_through_created_symlink__rejected() {
        let temp = TempDir::new("archive-link-trav").expect("temp");
        let archive = TestArchive::new()
            .symlink("dir/link", "..")
            .entry(ArchiveEntry::new("dir/link/evil.txt", false, 0, 4, true))
            .content("dir/link/evil.txt", b"evil");
        let error = extract_archive(&archive, temp.path(), &ArchiveLimits::default())
            .expect_err("traverse");
        assert!(matches!(error, ArchiveError::SymlinkTraversal { .. }));
        assert!(!temp.path().join("evil.txt").exists());
    }

    #[cfg(unix)]
    #[test]
    fn extract_archive__pre_existing_symlink_dir__rejected() {
        let temp = TempDir::new("archive-preexisting").expect("temp");
        let outside = TempDir::new("archive-outside").expect("outside");
        std::os::unix::fs::symlink(outside.path(), temp.path().join("sub")).expect("symlink");
        let archive = TestArchive::new()
            .entry(ArchiveEntry::new("sub/evil.txt", false, 0, 4, true))
            .content("sub/evil.txt", b"evil");
        let error = extract_archive(&archive, temp.path(), &ArchiveLimits::default())
            .expect_err("traverse");
        assert!(matches!(error, ArchiveError::SymlinkTraversal { .. }));
        assert!(!outside.path().join("evil.txt").exists());
    }

    #[test]
    fn extract_archive__existing_file_and_directory__overwrite_and_reuse() {
        let temp = TempDir::new("archive-collision").expect("temp");
        fs::create_dir(temp.path().join("dir")).expect("mkdir");
        fs::write(temp.path().join("file.txt"), b"old").expect("write");
        let archive = TestArchive::new()
            .entry(ArchiveEntry::new("dir/", true, 0, 0, true))
            .entry(ArchiveEntry::new("dir/new.txt", false, 0, 3, true))
            .content("dir/new.txt", b"new")
            .entry(ArchiveEntry::new("file.txt", false, 0, 5, true))
            .content("file.txt", b"fresh");
        let stats = extract_archive(&archive, temp.path(), &ArchiveLimits::default()).expect("ok");
        assert_eq!(stats.files, 2);
        assert_eq!(stats.directories, 1);
        assert_eq!(fs::read(temp.path().join("file.txt")).expect("read"), b"fresh");
        assert_eq!(fs::read(temp.path().join("dir/new.txt")).expect("read"), b"new");
    }

    #[test]
    fn extract_archive__open_failure_and_target_conflicts__error() {
        let temp = TempDir::new("archive-open-fail").expect("temp");
        let archive = TestArchive::new()
            .entry(ArchiveEntry::new("a.txt", false, 0, 1, true))
            .content("a.txt", b"x")
            .fail_open("a.txt");
        let error = extract_archive(&archive, temp.path(), &ArchiveLimits::default())
            .expect_err("open entry");
        assert!(matches!(error, ArchiveError::Io(_)));
        assert!(!temp.path().join("a.txt").exists());

        let temp = TempDir::new("archive-target-dir").expect("temp");
        fs::create_dir(temp.path().join("target")).expect("mkdir");
        let archive = TestArchive::new()
            .entry(ArchiveEntry::new("target", false, 0, 1, true))
            .content("target", b"x");
        let error = extract_archive(&archive, temp.path(), &ArchiveLimits::default())
            .expect_err("file over dir");
        assert!(matches!(error, ArchiveError::Io(_)));

        let temp = TempDir::new("archive-target-link").expect("temp");
        fs::write(temp.path().join("outside.txt"), b"safe").expect("write");
        #[cfg(unix)]
        std::os::unix::fs::symlink("outside.txt", temp.path().join("link")).expect("symlink");
        let archive = TestArchive::new()
            .entry(ArchiveEntry::new("link", false, 0, 1, true))
            .content("link", b"evil");
        #[cfg(unix)]
        {
            let error = extract_archive(&archive, temp.path(), &ArchiveLimits::default())
                .expect_err("file over symlink");
            assert!(matches!(error, ArchiveError::SymlinkTraversal { .. }));
            assert_eq!(fs::read(temp.path().join("outside.txt")).expect("read"), b"safe");
        }
        #[cfg(not(unix))]
        let _ = archive;
    }

    #[test]
    fn extract_archive__errors__entry_conflict_symlink_target_and_close() {
        let temp = TempDir::new("archive-errors").expect("temp");
        fs::write(temp.path().join("sub"), b"file").expect("write");
        let archive =
            TestArchive::new().entry(ArchiveEntry::new("sub/child.txt", false, 0, 1, true));
        let error =
            extract_archive(&archive, temp.path(), &ArchiveLimits::default()).expect_err("not dir");
        assert!(matches!(error, ArchiveError::Io(_)));

        let temp = TempDir::new("archive-errors2").expect("temp");
        fs::create_dir(temp.path().join("dir")).expect("mkdir");
        fs::write(temp.path().join("dir/file.txt"), b"x").expect("write");
        let archive = TestArchive::new()
            .entry(ArchiveEntry::new("dir/file.txt", false, 0, 1, true))
            .content("dir/file.txt", b"y")
            .symlink("link", "target");
        fs::write(temp.path().join("link"), b"existing").expect("write");
        let error = extract_archive(&archive, temp.path(), &ArchiveLimits::default())
            .expect_err("existing link entry");
        assert!(matches!(error, ArchiveError::Io(_)));

        let temp = TempDir::new("archive-errors3").expect("temp");
        fs::write(temp.path().join("conflict"), b"x").expect("write");
        let archive = TestArchive::new().entry(ArchiveEntry::new("conflict", true, 0, 0, true));
        let error = extract_archive(&archive, temp.path(), &ArchiveLimits::default())
            .expect_err("dir over file");
        assert!(matches!(error, ArchiveError::Io(_)));

        let temp = TempDir::new("archive-errors4").expect("temp");
        let archive = TestArchive::new()
            .entry(ArchiveEntry::new("f.txt", false, 0, 1, true))
            .content("f.txt", b"z")
            .fail_close();
        let error = extract_archive(&archive, temp.path(), &ArchiveLimits::default())
            .expect_err("iterator close error");
        assert!(matches!(error, ArchiveError::Io(_)));
    }
}
