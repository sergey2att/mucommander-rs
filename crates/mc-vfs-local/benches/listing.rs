//! Criterion-бенчмарк горячего пути листинга локального каталога (этап 4.5):
//! `LocalFile::children()` на 10 000 файлов — один `readdir` без `stat` на
//! каждый элемент.
#![forbid(unsafe_code)]
// criterion_group! генерирует pub-элементы без документации.
#![allow(missing_docs)]
#![allow(clippy::expect_used)]

use std::fs;
use std::hint::black_box;
use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use mc_testkit::TempDir;
use mc_vfs::FileHandle;
use mc_vfs_local::LocalFile;

const FILE_COUNT: usize = 10_000;

fn bench_listing(c: &mut Criterion) {
    let dir = TempDir::new("bench-listing").expect("temp dir");
    for index in 0..FILE_COUNT {
        fs::write(dir.path().join(format!("file-{index:05}.txt")), b"").expect("create file");
    }
    let location = dir.path().to_str().expect("utf-8 path");
    let handle =
        FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")));

    let mut group = c.benchmark_group("mc_vfs_local");
    group.sample_size(30);
    group.bench_function("list_dir_10k", |b| {
        b.iter(|| {
            let children = handle.children().expect("children");
            black_box(children.len())
        });
    });
    group.finish();
}

criterion_group!(benches, bench_listing);
criterion_main!(benches);
