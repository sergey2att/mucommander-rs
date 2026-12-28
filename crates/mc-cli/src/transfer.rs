//! Команды `cp`, `mv` и `rm` поверх операций VFS.
//!
//! VFS повторяет Java-оригинал и при копировании молча пропускает
//! символические ссылки. Команды этого не скрывают: `cp` сообщает о пропуске и
//! завершается с ошибкой, `mv` на другой том не начинает перенос, чтобы не
//! удалить то, что не скопировал.

use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::time::Instant;

use mc_vfs::{CopyOptions, FileError, FileHandle, NoopMonitor, copy_file};
use mc_vfs_local::LocalFile;

use crate::paths;
use crate::report;

/// Записи дерева, которые копирование не перенесёт без потерь.
#[derive(Debug, Default)]
struct Unsupported {
    /// Символические ссылки: будут пропущены.
    links: Vec<String>,
    /// Имена не в UTF-8: в VFS имя передаётся строкой и может совпасть с
    /// соседним.
    names: Vec<String>,
}

fn scan(root: &FileHandle) -> Result<Unsupported, String> {
    let mut found = Unsupported::default();
    let mut pending = vec![root.clone()];
    while let Some(directory) = pending.pop() {
        let children = directory
            .children_with_stat()
            .map_err(|error| format!("cannot list {}: {error}", directory.absolute_path()))?;
        for (child, stat) in children {
            if !has_utf8_name(&child) {
                found.names.push(child.absolute_path());
            }
            if stat.is_symlink {
                found.links.push(child.absolute_path_with(false));
            } else if stat.is_directory {
                pending.push(child);
            }
        }
    }
    found.links.sort();
    Ok(found)
}

fn has_utf8_name(file: &FileHandle) -> bool {
    file.as_any()
        .downcast_ref::<LocalFile>()
        .and_then(|local| local.path().file_name())
        .is_none_or(|name| name.to_str().is_some())
}

/// Приёмник `cp`/`mv`: внутрь существующего каталога — под именем источника.
fn destination(source: &FileHandle, dest: &OsStr) -> Result<FileHandle, String> {
    let target = paths::resolve(dest)?;
    // Равные канонические пути — тот же каталог: переименование регистра на
    // нечувствительной к нему ФС либо ошибка «источник и приёмник совпадают».
    if !target.is_directory()
        || (!source.is_symlink() && source.canonical_path() == target.canonical_path())
    {
        return Ok(target);
    }
    target.get_direct_child(source.name()).map_err(into_message)
}

#[allow(clippy::needless_pass_by_value)] // сигнатура для `map_err`
fn into_message(error: FileError) -> String {
    error.to_string()
}

fn describe(action: &str, source: &OsStr, error: &FileError) -> String {
    format!("cannot {action} {}: {error}", source.to_string_lossy())
}

/// `mc cp`. Ссылки внутри дерева пропускаются с предупреждением (`Ok(false)`).
pub fn copy(
    source: &OsStr,
    dest: &OsStr,
    recursive: bool,
    stats: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<bool, String> {
    paths::reject_special(source)?;
    let file = paths::existing(source)?;
    let name = source.to_string_lossy();
    if file.is_symlink() {
        return Err(format!("{name}: symbolic links are not copied"));
    }
    if file.is_directory() && !recursive {
        return Err(format!("{name}: is a directory (use -r)"));
    }
    let target = destination(&file, dest)?;
    let started = Instant::now();
    let mut complete = true;
    let copied = if file.is_directory() {
        let skipped = scan(&file)?;
        if let Some(path) = skipped.names.first() {
            return Err(format!("{path}: file name is not valid UTF-8"));
        }
        file.copy_to(&target).map_err(|error| describe("copy", source, &error))?;
        for link in &skipped.links {
            report::warn(err, format_args!("warning: skipped symbolic link {link}"));
        }
        complete = skipped.links.is_empty();
        None
    } else {
        let done = copy_file(&file, &target, &CopyOptions::default(), &mut NoopMonitor)
            .map_err(|error| describe("copy", source, &error))?;
        Some(done)
    };
    if stats {
        report::stats(out, "copy", started.elapsed())?;
        if let Some(done) = copied {
            report::line(out, format_args!("bytes={}", done.bytes_written))?;
            report::line(out, format_args!("method={:?}", done.method))?;
        }
    }
    Ok(complete)
}

/// `mc mv`: переименование, между томами — копирование с удалением источника.
pub fn rename(source: &OsStr, dest: &OsStr) -> Result<(), String> {
    paths::reject_special(source)?;
    let file = paths::existing(source)?;
    let target = destination(&file, dest)?;
    match file.rename_to(&target) {
        Ok(()) => Ok(()),
        Err(FileError::Io(error)) if error.kind() == io::ErrorKind::CrossesDevices => {
            move_across(&file, &target, source)
        }
        Err(error) => Err(describe("move", source, &error)),
    }
}

/// Перенос на другой том. Начинается, только если всё дерево копируемо.
fn move_across(file: &FileHandle, target: &FileHandle, source: &OsStr) -> Result<(), String> {
    let refuse = |path: &str, why: &str| Err(format!("cannot move across volumes: {path} {why}"));
    if file.is_symlink() {
        return refuse(&file.absolute_path_with(false), "is a symbolic link");
    }
    if file.is_directory() {
        let found = scan(file)?;
        if let Some(path) = found.links.first() {
            return refuse(path, "is a symbolic link");
        }
        if let Some(path) = found.names.first() {
            return refuse(path, "has a name that is not valid UTF-8");
        }
    }
    file.move_to(target).map_err(|error| describe("move", source, &error))
}

/// `mc rm`: каждый путь удаляется независимо; `Ok(false)` — часть не удалена.
/// Ссылка удаляется сама, без цели.
pub fn remove(targets: &[OsString], recursive: bool, err: &mut dyn Write) -> bool {
    let mut complete = true;
    for target in targets {
        if let Err(message) = remove_one(target, recursive) {
            report::warn(err, format_args!("error: {message}"));
            complete = false;
        }
    }
    complete
}

fn remove_one(target: &OsStr, recursive: bool) -> Result<(), String> {
    paths::reject_special(target)?;
    let file = paths::existing(target)?;
    let result = if file.is_directory() && !file.is_symlink() {
        if !recursive {
            return Err(format!("{}: is a directory (use -r)", target.to_string_lossy()));
        }
        file.delete_recursively()
    } else {
        file.delete()
    };
    result.map_err(|error| describe("remove", target, &error))
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use mc_testkit::TempDir;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    fn tree() -> TempDir {
        let dir = TempDir::new("cli-transfer").expect("temp dir");
        fs::create_dir_all(dir.path().join("src/sub")).expect("mkdir");
        fs::write(dir.path().join("src/sub/a.txt"), b"alpha").expect("write");
        fs::write(dir.path().join("file"), b"data").expect("write");
        dir
    }

    fn arg(dir: &TempDir, path: &str) -> OsString {
        let mut full = dir.path().as_os_str().to_owned();
        full.push("/");
        full.push(path);
        full
    }

    fn handle(dir: &TempDir, path: &str) -> FileHandle {
        paths::resolve(&arg(dir, path)).expect("resolve")
    }

    fn cp(dir: &TempDir, source: &str, dest: &str, recursive: bool) -> Result<bool, String> {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        copy(&arg(dir, source), &arg(dir, dest), recursive, false, &mut out, &mut err)
    }

    fn read(dir: &TempDir, path: &str) -> String {
        fs::read_to_string(dir.path().join(path)).expect("read")
    }

    fn present(dir: &TempDir, path: &str) -> bool {
        fs::symlink_metadata(dir.path().join(path)).is_ok()
    }

    #[test]
    fn scan__tree__collects_links_without_following_them() {
        let dir = tree();
        symlink("..", dir.path().join("src/sub/up")).expect("symlink");
        let found = scan(&handle(&dir, "src")).expect("scan");
        assert_eq!(found.links.len(), 1);
        assert!(found.links[0].ends_with("src/sub/up"));
        assert_eq!(found.names, Vec::<String>::new());
        assert!(scan(&handle(&dir, "file")).is_err());
    }

    #[test]
    fn has_utf8_name__local_file__true() {
        let dir = tree();
        assert!(has_utf8_name(&handle(&dir, "file")));
    }

    #[test]
    fn destination__directory_file_and_self__picks_target() {
        let dir = tree();
        let file = handle(&dir, "file");
        let inside = destination(&file, &arg(&dir, "src")).expect("inside");
        assert!(inside.absolute_path().ends_with("src/file"));
        let plain = destination(&file, &arg(&dir, "new")).expect("plain");
        assert_eq!(plain.name(), "new");
        let source = handle(&dir, "src");
        let same = destination(&source, &arg(&dir, "src")).expect("same");
        assert_eq!(same.name(), "src");
    }

    #[test]
    fn into_message__error__is_its_display_text() {
        let error = FileError::from(io::Error::other("boom"));
        let expected = error.to_string();
        assert_eq!(into_message(error), expected);
    }

    #[test]
    fn describe__error__names_action_and_source() {
        let error = FileError::from(io::Error::other("boom"));
        assert_eq!(describe("copy", OsStr::new("x"), &error), format!("cannot copy x: {error}"));
    }

    #[test]
    fn copy__file__writes_into_directory_and_reports_stats() {
        let dir = tree();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let done = copy(&arg(&dir, "file"), &arg(&dir, "src"), false, true, &mut out, &mut err);
        assert_eq!(done, Ok(true));
        assert_eq!(read(&dir, "src/file"), "data");
        let out = String::from_utf8(out).expect("utf-8");
        assert!(out.starts_with("operation=copy\n"));
        assert!(out.contains("bytes=4\nmethod="));
    }

    #[test]
    fn copy__directory__copies_tree_and_warns_about_links() {
        let dir = tree();
        symlink("sub/a.txt", dir.path().join("src/link")).expect("symlink");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let done = copy(&arg(&dir, "src"), &arg(&dir, "copy"), true, true, &mut out, &mut err);
        assert_eq!(done, Ok(false));
        assert_eq!(read(&dir, "copy/sub/a.txt"), "alpha");
        assert!(!present(&dir, "copy/link"));
        assert!(String::from_utf8(err).expect("utf-8").contains("skipped symbolic link"));
        assert!(!String::from_utf8(out).expect("utf-8").contains("bytes="));
    }

    #[test]
    fn copy__unsafe_requests__fail_without_changes() {
        let dir = tree();
        symlink("file", dir.path().join("link")).expect("symlink");
        symlink("src", dir.path().join("into")).expect("symlink");
        fs::hard_link(dir.path().join("file"), dir.path().join("hard")).expect("hard link");
        for (source, dest, recursive, message) in [
            ("src", "copy", false, "is a directory"),
            ("link", "copy", false, "symbolic links are not copied"),
            ("missing", "copy", false, "no such file"),
            ("src/.", "copy", true, "'.' or '..'"),
            ("file", "file", false, "SOURCE_AND_DESTINATION_IDENTICAL"),
            ("file", "hard", false, "SOURCE_AND_DESTINATION_IDENTICAL"),
            ("file", "link", false, "SOURCE_AND_DESTINATION_IDENTICAL"),
            ("src", "src", true, "SOURCE_AND_DESTINATION_IDENTICAL"),
            ("src", "src/sub", true, "SOURCE_PARENT_OF_DESTINATION"),
            ("src", "src/new", true, "SOURCE_PARENT_OF_DESTINATION"),
            ("src", "into/new", true, "SOURCE_PARENT_OF_DESTINATION"),
        ] {
            let error = cp(&dir, source, dest, recursive).expect_err(source);
            assert!(error.contains(message), "{source} -> {dest}: {error}");
        }
        assert_eq!(read(&dir, "file"), "data");
        assert_eq!(read(&dir, "src/sub/a.txt"), "alpha");
        assert!(!present(&dir, "copy"));
        assert!(!present(&dir, "src/new"));
    }

    #[test]
    fn rename__file_directory_and_links__moves_entry_itself() {
        let dir = tree();
        symlink("file", dir.path().join("link")).expect("symlink");
        symlink("gone", dir.path().join("broken")).expect("symlink");
        rename(&arg(&dir, "link"), &arg(&dir, "src")).expect("link");
        assert!(fs::symlink_metadata(dir.path().join("src/link")).expect("meta").is_symlink());
        // Как в Java: `renameTo` требует существующую цель ссылки.
        let error = rename(&arg(&dir, "broken"), &arg(&dir, "broken2")).expect_err("broken");
        assert!(error.contains("FILE_NOT_FOUND"), "{error}");
        rename(&arg(&dir, "file"), &arg(&dir, "moved")).expect("file");
        rename(&arg(&dir, "src"), &arg(&dir, "dest")).expect("directory");
        assert_eq!(read(&dir, "moved"), "data");
        assert_eq!(read(&dir, "dest/sub/a.txt"), "alpha");
        assert!(!present(&dir, "src"));
    }

    #[test]
    fn rename__case_only__renames_in_place() {
        let dir = tree();
        for (from, to) in [("file", "FILE"), ("src", "Src")] {
            rename(&arg(&dir, from), &arg(&dir, to)).expect(from);
            let names: Vec<_> = fs::read_dir(dir.path())
                .expect("read")
                .map(|entry| entry.expect("entry").file_name())
                .collect();
            assert!(names.iter().any(|name| name == to), "{names:?}");
        }
    }

    #[test]
    fn rename__unsafe_requests__fail_without_changes() {
        let dir = tree();
        for (source, dest) in [("src", "src"), ("src", "src/sub"), ("missing", "x"), ("..", "x")] {
            assert!(rename(&arg(&dir, source), &arg(&dir, dest)).is_err(), "{source} -> {dest}");
        }
        assert_eq!(read(&dir, "src/sub/a.txt"), "alpha");
    }

    #[test]
    fn move_across__tree_with_link__refuses_and_keeps_source() {
        let dir = tree();
        symlink("sub", dir.path().join("src/link")).expect("symlink");
        symlink("file", dir.path().join("top")).expect("symlink");
        for source in ["src", "top"] {
            let error =
                move_across(&handle(&dir, source), &handle(&dir, "out"), OsStr::new(source))
                    .expect_err(source);
            assert!(error.contains("symbolic link"), "{error}");
        }
        assert!(present(&dir, "src/link") && present(&dir, "top") && !present(&dir, "out"));
    }

    #[test]
    fn move_across__plain_tree__moves_everything() {
        let dir = tree();
        move_across(&handle(&dir, "src"), &handle(&dir, "out"), OsStr::new("src")).expect("move");
        assert_eq!(read(&dir, "out/sub/a.txt"), "alpha");
        assert!(!present(&dir, "src"));
    }

    #[test]
    fn move_across__destination_inside_source__reports_error() {
        let dir = tree();
        let error =
            move_across(&handle(&dir, "src"), &handle(&dir, "src/sub/in"), OsStr::new("src"))
                .expect_err("inside");
        assert!(error.contains("SOURCE_PARENT_OF_DESTINATION"), "{error}");
        assert_eq!(read(&dir, "src/sub/a.txt"), "alpha");
    }

    #[test]
    fn remove_one__read_only_parent__reports_error() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tree();
        let parent = dir.path().join("src/sub");
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o500)).expect("chmod");
        let result = remove_one(&arg(&dir, "src/sub/a.txt"), false);
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).expect("chmod");
        assert!(result.expect_err("read-only").starts_with("cannot remove "));
        assert_eq!(read(&dir, "src/sub/a.txt"), "alpha");
    }

    #[test]
    fn remove__several_targets__continues_after_failure() {
        let dir = tree();
        let targets = [arg(&dir, "missing"), arg(&dir, "file")];
        let mut err = Vec::new();
        assert!(!remove(&targets, false, &mut err));
        assert!(String::from_utf8(err).expect("utf-8").contains("no such file"));
        assert!(!present(&dir, "file"));
    }

    #[test]
    fn remove_one__directory_link__keeps_target() {
        let dir = tree();
        symlink("src", dir.path().join("link")).expect("symlink");
        remove_one(&arg(&dir, "link/"), true).expect("link");
        assert!(!present(&dir, "link"));
        assert_eq!(read(&dir, "src/sub/a.txt"), "alpha");
    }

    #[test]
    fn remove_one__directory__needs_recursive() {
        let dir = tree();
        let error = remove_one(&arg(&dir, "src"), false).expect_err("directory");
        assert!(error.ends_with("is a directory (use -r)"));
        for bad in [".", "src/..", "src/."] {
            assert!(remove_one(&arg(&dir, bad), true).is_err(), "{bad}");
        }
        assert!(remove_one(OsStr::new("/"), true).is_err());
        assert!(present(&dir, "src/sub/a.txt"));
        remove_one(&arg(&dir, "src"), true).expect("recursive");
        assert!(!present(&dir, "src"));
        assert!(Path::new(&arg(&dir, "file")).exists());
    }
}
