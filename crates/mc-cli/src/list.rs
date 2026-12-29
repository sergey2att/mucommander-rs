//! Команды `ls` и `stat`.

use std::ffi::OsStr;
use std::io::Write;
use std::time::Instant;

use mc_vfs::file::java_string_compare;
use mc_vfs::permissions::{FilePermissions, PermissionBits};
use mc_vfs::{FileHandle, FileStat};

use crate::paths;
use crate::report;

/// `mc ls`: имена по одному в строке, порядок — как в таблице файлов
/// Java-оригинала (`String.compareTo`). С `long` — строки
/// `права<TAB>размер<TAB>дата_мс<TAB>имя`, размер каталога — `-`. С `stats`
/// вместо имён печатаются замеры листинга с атрибутами.
pub fn ls(path: &OsStr, long: bool, stats: bool, out: &mut dyn Write) -> Result<(), String> {
    let file = paths::existing(path)?;
    let fail = |error| format!("cannot list {}: {error}", path.to_string_lossy());
    if stats {
        let started = Instant::now();
        let count = file.children_with_stat().map_err(fail)?.len();
        report::stats(out, "list_dir", started.elapsed())?;
        return report::line(out, format_args!("entries={count}"));
    }
    if long {
        let mut entries = if file.is_directory() || file.is_archive() {
            file.children_with_stat().map_err(fail)?
        } else {
            let stat = FileStat::of(&*file);
            vec![(file, stat)]
        };
        entries.sort_by(|(left, _), (right, _)| java_string_compare(left.name(), right.name()));
        for (entry, stat) in entries {
            report::line(out, long_line(entry.name(), &stat))?;
        }
    } else {
        let mut entries = if file.is_directory() || file.is_archive() {
            file.children().map_err(fail)?
        } else {
            vec![file]
        };
        entries.sort_by(|left, right| java_string_compare(left.name(), right.name()));
        for entry in entries {
            report::line(out, entry.name())?;
        }
    }
    Ok(())
}

fn long_line(name: &str, stat: &FileStat) -> String {
    let size = if stat.is_directory { "-".to_owned() } else { stat.size.to_string() };
    format!("{}\t{size}\t{}\t{name}", stat.permissions_string(), stat.date)
}

/// `mc stat`: атрибуты файла строками `key=value`; имена ключей — как колонки
/// golden-фикстур `local.tsv` и `listing.tsv`.
pub fn stat(path: &OsStr, out: &mut dyn Write) -> Result<(), String> {
    let file = paths::existing(path)?;
    for text in stat_lines(&file) {
        report::line(out, text)?;
    }
    Ok(())
}

fn stat_lines(file: &FileHandle) -> [String; 12] {
    let stat = FileStat::of(&**file);
    let flag = |value: bool| u8::from(value);
    [
        format!("name={}", file.name()),
        format!("absolute_path={}", file.absolute_path()),
        format!("canonical_path={}", file.canonical_path()),
        format!("is_directory={}", flag(stat.is_directory)),
        format!("is_symlink={}", flag(stat.is_symlink)),
        format!("is_hidden={}", flag(file.is_hidden())),
        format!("exists={}", flag(stat.exists)),
        format!("size={}", stat.size),
        format!("date_ms={}", stat.date),
        format!("perms={}", stat.permissions_string()),
        format!("perm_int={:04o}", stat.permissions.int_value()),
        format!("perm_mask={:04o}", stat.permissions.mask().int_value()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::tests::FailingWriter;
    use mc_testkit::TempDir;

    fn tree() -> TempDir {
        let dir = TempDir::new("cli-list").expect("temp dir");
        std::fs::write(dir.path().join("b.txt"), b"bb").expect("write");
        std::fs::write(dir.path().join("C.txt"), b"").expect("write");
        std::fs::create_dir(dir.path().join("a")).expect("mkdir");
        dir
    }

    fn text(out: Vec<u8>) -> String {
        String::from_utf8(out).expect("utf-8")
    }

    #[test]
    fn ls__archive_and_entries__lists_archive_children() {
        let dir = TempDir::new("cli-list-archive").expect("temp dir");
        let source = mc_testkit::fixture_path("archives/sample.zip");
        let archive = dir.path().join("sample.zip");
        std::fs::copy(&source, &archive).expect("copy fixture");
        let mut out = Vec::new();
        ls(archive.as_os_str(), false, false, &mut out).expect("ls archive");
        assert_eq!(text(out), "dir\ntop.txt\n");
        let mut out = Vec::new();
        let entry = format!("{}/dir", archive.display());
        ls(std::ffi::OsStr::new(&entry), false, false, &mut out).expect("ls entry dir");
        assert_eq!(text(out), "data.bin\nempty.txt\nhello.txt\n");
        let mut out = Vec::new();
        ls(archive.as_os_str(), true, false, &mut out).expect("ls long archive");
        let out = text(out);
        let names: Vec<&str> =
            out.lines().map(|line| line.split('\t').nth(3).expect("name")).collect();
        assert_eq!(names, vec!["dir", "top.txt"]);
        let mut out = Vec::new();
        stat(std::ffi::OsStr::new(&format!("{}/top.txt", archive.display())), &mut out)
            .expect("stat entry");
        assert!(text(out).contains("name=top.txt"));
    }

    #[test]
    fn ls__iso_archive_and_entries__lists_children() {
        let dir = TempDir::new("cli-list-iso").expect("temp dir");
        let source = mc_testkit::fixture_path("archives/iso-cases/plain.iso");
        let image = dir.path().join("plain.iso");
        std::fs::copy(&source, &image).expect("copy fixture");
        let mut out = Vec::new();
        ls(image.as_os_str(), false, false, &mut out).expect("ls iso");
        assert_eq!(text(out), "DATA.BIN\nDOCS\nEMPTY\n");
        let mut out = Vec::new();
        let entry = format!("{}/DOCS", image.display());
        ls(std::ffi::OsStr::new(&entry), false, false, &mut out).expect("ls iso dir");
        assert_eq!(text(out), "README.TXT\nSUB\n");
    }

    #[test]
    fn ls__ar_and_rpm_archives__list_entries() {
        let dir = TempDir::new("cli-list-ar-rpm").expect("temp dir");
        let source = mc_testkit::fixture_path("archives/ar-cases/plain.ar");
        let archive = dir.path().join("plain.ar");
        std::fs::copy(&source, &archive).expect("copy ar fixture");
        let mut out = Vec::new();
        ls(archive.as_os_str(), false, false, &mut out).expect("ls ar");
        assert_eq!(text(out), "empty.txt\nhello.txt\nnested.txt\n");

        let source = mc_testkit::fixture_path("archives/rpm-cases/basic.rpm");
        let package = dir.path().join("basic.rpm");
        std::fs::copy(&source, &package).expect("copy rpm fixture");
        let mut out = Vec::new();
        ls(package.as_os_str(), false, false, &mut out).expect("ls rpm");
        assert_eq!(text(out), "fixture-pkg-1.0-1.x86_64.cpio.gz\n");
        let entry = format!("{}/fixture-pkg-1.0-1.x86_64.cpio.gz", package.display());
        let mut out = Vec::new();
        stat(std::ffi::OsStr::new(&entry), &mut out).expect("stat rpm payload");
        assert!(text(out).contains("size=768\n"));
    }

    #[test]
    fn ls__sevenzip_and_rar_archives__list_entries() {
        let dir = TempDir::new("cli-list-sevenzip-rar").expect("temp dir");
        let source = mc_testkit::fixture_path("archives/sevenz-cases/plain.7z");
        let archive = dir.path().join("plain.7z");
        std::fs::copy(&source, &archive).expect("copy 7z fixture");
        let mut out = Vec::new();
        ls(archive.as_os_str(), false, false, &mut out).expect("ls 7z");
        assert_eq!(text(out), "dir\nempty.txt\nhello.txt\nпапка\n");
        let entry = format!("{}/папка", archive.display());
        let mut out = Vec::new();
        ls(std::ffi::OsStr::new(&entry), false, false, &mut out).expect("ls 7z entry dir");
        assert_eq!(text(out), "файл.txt\n");
        let entry = format!("{}/hello.txt", archive.display());
        let mut out = Vec::new();
        stat(std::ffi::OsStr::new(&entry), &mut out).expect("stat 7z entry");
        let stat_out = text(out);
        assert!(stat_out.contains("name=hello.txt\n"));
        assert!(stat_out.contains("size=9\n"));

        let source = mc_testkit::fixture_path("archives/rar-cases/rar5_store.rar");
        let archive = dir.path().join("rar5_store.rar");
        std::fs::copy(&source, &archive).expect("copy rar fixture");
        let mut out = Vec::new();
        ls(archive.as_os_str(), false, false, &mut out).expect("ls rar");
        assert_eq!(text(out), "dir\nempty.txt\nhello.txt\nпапка\n");
        let entry = format!("{}/dir", archive.display());
        let mut out = Vec::new();
        ls(std::ffi::OsStr::new(&entry), false, false, &mut out).expect("ls rar entry dir");
        assert_eq!(text(out), "nested.txt\n");

        // Многотомный 7z: пути внутри `.7z.001` открываются через оба тома.
        let source = mc_testkit::fixture_path("archives/sevenz-cases/split.7z.001");
        let first = dir.path().join("split.7z.001");
        std::fs::copy(&source, &first).expect("copy 7z volume 1");
        let second_source = mc_testkit::fixture_path("archives/sevenz-cases/split.7z.002");
        std::fs::copy(&second_source, dir.path().join("split.7z.002")).expect("copy volume 2");
        let entry = format!("{}/dir", first.display());
        let mut out = Vec::new();
        ls(std::ffi::OsStr::new(&entry), false, false, &mut out).expect("ls split 7z entry");
        assert_eq!(text(out), "nested.txt\n");
    }

    #[test]
    fn ls__directory__sorts_like_java() {
        let dir = tree();
        let mut out = Vec::new();
        ls(dir.path().as_os_str(), false, false, &mut out).expect("ls");
        assert_eq!(text(out), "C.txt\na\nb.txt\n");
    }

    #[test]
    fn ls__long__prints_attributes_and_dash_for_directory() {
        let dir = tree();
        let mut out = Vec::new();
        ls(dir.path().as_os_str(), true, false, &mut out).expect("ls");
        let out = text(out);
        let rows: Vec<Vec<&str>> = out.lines().map(|row| row.split('\t').collect()).collect();
        assert_eq!(rows.len(), 3);
        assert_eq!((rows[1][1], rows[1][3]), ("-", "a"));
        assert_eq!((rows[2][1], rows[2][3]), ("2", "b.txt"));
    }

    #[test]
    fn ls__single_file__prints_it() {
        let dir = tree();
        let file = dir.path().join("b.txt");
        for long in [false, true] {
            let mut out = Vec::new();
            ls(file.as_os_str(), long, false, &mut out).expect("ls");
            assert!(text(out).ends_with("b.txt\n"));
        }
    }

    #[test]
    fn ls__stats__reports_entry_count() {
        let dir = tree();
        let mut out = Vec::new();
        ls(dir.path().as_os_str(), false, true, &mut out).expect("ls");
        let out = text(out);
        assert!(out.starts_with("operation=list_dir\n"));
        assert!(out.ends_with("entries=3\n"));
    }

    #[test]
    fn ls__missing_and_stats_of_file__errors() {
        let dir = tree();
        let mut out = Vec::new();
        assert!(ls(dir.path().join("no").as_os_str(), false, false, &mut out).is_err());
        let error = ls(dir.path().join("b.txt").as_os_str(), false, true, &mut out)
            .expect_err("not a directory");
        assert!(error.starts_with("cannot list "), "{error}");
        assert!(ls(dir.path().as_os_str(), false, false, &mut FailingWriter).is_err());
    }

    #[test]
    fn long_line__directory_and_file__formats_columns() {
        let dir = tree();
        let file = paths::resolve(dir.path().join("b.txt").as_os_str()).expect("file");
        let mut stat = FileStat::of(&*file);
        stat.date = 5;
        assert_eq!(long_line("b.txt", &stat), "-rw-\t2\t5\tb.txt");
        stat.is_directory = true;
        assert_eq!(long_line("x", &stat), "drw-\t-\t5\tx");
    }

    #[test]
    fn stat__file__prints_every_key() {
        let dir = tree();
        let path = dir.path().join("b.txt");
        let mut out = Vec::new();
        stat(path.as_os_str(), &mut out).expect("stat");
        let out = text(out);
        assert_eq!(out.lines().count(), 12);
        assert!(out.contains("name=b.txt\n"));
        assert!(out.contains("size=2\n"));
        assert!(stat(dir.path().join("no").as_os_str(), &mut Vec::new()).is_err());
        assert!(stat(path.as_os_str(), &mut FailingWriter).is_err());
    }

    #[test]
    fn stat_lines__directory__marks_directory() {
        let dir = tree();
        let file = paths::resolve(dir.path().join("a").as_os_str()).expect("dir");
        let lines = stat_lines(&file);
        assert_eq!(lines[3], "is_directory=1");
        assert_eq!(lines[11], "perm_mask=0700");
    }
}
