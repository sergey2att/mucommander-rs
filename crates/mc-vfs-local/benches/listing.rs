//! Criterion-бенчмарк горячего пути листинга локального каталога на 10 000
//! файлов: `children()` — один `readdir` без `stat` на элемент (этап 4.5);
//! `children_with_stat()` — пакетные атрибуты (бюджет R1, этап 4.9);
//! `children()` с поштучными геттерами — база сравнения.
#![forbid(unsafe_code)]
// criterion_group! генерирует pub-элементы без документации.
#![allow(missing_docs)]
#![allow(clippy::expect_used)]

use std::fs;
use std::hint::black_box;
use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use mc_testkit::TempDir;
use mc_vfs::{FileHandle, FileStat};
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
    group.bench_function("list_dir_10k_with_stat", |b| {
        b.iter(|| black_box(handle.children_with_stat().expect("children").len()));
    });
    group.bench_function("list_dir_10k_stat_per_file", |b| {
        b.iter(|| {
            let children = handle.children().expect("children");
            for child in &children {
                black_box(FileStat::of(&**child));
            }
        });
    });
    group.finish();
}

criterion_group!(benches, bench_listing);
criterion_main!(benches);
