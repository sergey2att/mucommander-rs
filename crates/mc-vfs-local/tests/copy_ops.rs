//! Интеграционные проверки копирования/перемещения локальных файлов через
//! `mc_vfs::ops` (этап 4.6): быстрый путь `LocalFile::copy_file_fast`,
//! прогресс, сохранение метаданных и рекурсивное `FileHandle::copy_to`.
#![forbid(unsafe_code)]
#![allow(non_snake_case)]
#![allow(clippy::expect_used)]

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use mc_testkit::TempDir;
use mc_vfs::file::FileHandle;
use mc_vfs::ops::{CopyMethod, CopyMonitor, CopyOptions, copy_file, move_file};
use mc_vfs_local::LocalFile;

fn local_handle(path: &Path) -> FileHandle {
    let location = path.to_str().expect("utf-8 path");
    FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
}

#[derive(Debug, Default)]
struct Recorder {
    last: Option<(u64, Option<u64>)>,
}

impl CopyMonitor for Recorder {
    fn on_progress(&mut self, processed: u64, total: Option<u64>) {
        self.last = Some((processed, total));
    }
}

#[test]
fn copy_file__local_fast_path__copies_content_progress_and_metadata() {
    let dir = TempDir::new("copy-ops-local").expect("temp dir");
    let src = dir.path().join("source.bin");
    let dst_path = dir.path().join("dest.bin");
    fs::write(&src, b"local fast path payload").expect("write source");
    let mtime = UNIX_EPOCH + Duration::from_millis(1_700_000_000_500);
    fs::File::open(&src)
        .expect("open source")
        .set_times(fs::FileTimes::new().set_modified(mtime))
        .expect("set mtime");

    let source = local_handle(&src);
    let dest_handle = local_handle(&dst_path);
    let mut monitor = Recorder::default();
    let stats =
        copy_file(&source, &dest_handle, &CopyOptions::default(), &mut monitor).expect("copy");
    assert_eq!(stats.bytes_written, 23);
    assert_eq!(fs::read(&dst_path).expect("read dest"), b"local fast path payload");
    assert_eq!(monitor.last, Some((23, Some(23))));
    assert_eq!(dest_handle.date(), source.date());
    assert!(matches!(
        stats.method,
        CopyMethod::Reflink
            | CopyMethod::Fcopyfile
            | CopyMethod::CopyFileRange
            | CopyMethod::CopyFileEx
            | CopyMethod::Buffered
    ));
}

#[test]
fn copy_file__local_strategies_and_append__produce_identical_content() {
    let dir = TempDir::new("copy-ops-strategies").expect("temp dir");
    let src = dir.path().join("source.bin");
    let dst_path = dir.path().join("dest.bin");
    fs::write(&src, b"0123456789").expect("write source");
    let source = local_handle(&src);

    for strategy in [mc_vfs::ops::CopyStrategy::Auto, mc_vfs::ops::CopyStrategy::Buffered] {
        let dest_handle = local_handle(&dst_path);
        let options = CopyOptions { strategy, ..CopyOptions::default() };
        let mut monitor = Recorder::default();
        copy_file(&source, &dest_handle, &options, &mut monitor).expect("copy");
        assert_eq!(fs::read(&dst_path).expect("read dest"), b"0123456789");
    }

    fs::write(&dst_path, b"01234").expect("write partial dest");
    let dest_handle = local_handle(&dst_path);
    let options = CopyOptions { append: true, ..CopyOptions::default() };
    let mut monitor = Recorder::default();
    let stats = copy_file(&source, &dest_handle, &options, &mut monitor).expect("append");
    assert_eq!(stats.bytes_skipped, 5);
    assert_eq!(stats.bytes_written, 5);
    assert_eq!(fs::read(&dst_path).expect("read dest"), b"0123456789");
}

#[test]
fn move_file__local__renames_and_removes_source() {
    let dir = TempDir::new("move-ops-local").expect("temp dir");
    let src = dir.path().join("source.bin");
    let dst_path = dir.path().join("dest.bin");
    fs::write(&src, b"move me").expect("write source");
    let source = local_handle(&src);
    let dest_handle = local_handle(&dst_path);
    let mut monitor = Recorder::default();
    let stats =
        move_file(&source, &dest_handle, &CopyOptions::default(), &mut monitor).expect("move");
    assert_eq!(stats.method, CopyMethod::Rename);
    assert!(!src.exists());
    assert_eq!(fs::read(&dst_path).expect("read dest"), b"move me");
}

#[test]
fn copy_to__local_directory_tree__copies_recursively_via_ops() {
    let dir = TempDir::new("copy-ops-tree").expect("temp dir");
    let src_dir = dir.path().join("src");
    let dst_dir = dir.path().join("dst");
    fs::create_dir_all(src_dir.join("sub")).expect("mkdir tree");
    fs::write(src_dir.join("a.txt"), b"alpha").expect("write a");
    fs::write(src_dir.join("sub/b.txt"), b"beta").expect("write b");

    let source = local_handle(&src_dir);
    let dest_handle = local_handle(&dst_dir);
    source.copy_to(&dest_handle).expect("recursive copy");
    assert_eq!(fs::read(dst_dir.join("a.txt")).expect("read a"), b"alpha");
    assert_eq!(fs::read(dst_dir.join("sub/b.txt")).expect("read b"), b"beta");
}
