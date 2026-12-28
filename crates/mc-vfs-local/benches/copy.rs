//! Criterion-бенчмарки копирования локальных файлов (этап 4.6):
//! 1 GiB (быстрый путь `Auto` и буферный fallback) и 10 000 мелких файлов.
#![forbid(unsafe_code)]
// criterion_group! генерирует pub-элементы без документации.
#![allow(missing_docs)]
#![allow(clippy::expect_used)]

use std::fs::{self, File};
use std::hint::black_box;
use std::io::Write;
use std::path::PathBuf;

use criterion::{Criterion, criterion_group, criterion_main};
use mc_testkit::TempDir;
use mc_vfs::NoopMonitor;
use mc_vfs::ops::{CopyOptions, CopyStrategy};
use mc_vfs_local::copy::copy_file;

const GIB: u64 = 1024 * 1024 * 1024;
const SMALL_FILE_COUNT: usize = 10_000;

fn write_large_file(path: &PathBuf, size: u64) {
    let mut file = File::create(path).expect("create large source");
    let chunk = vec![0xA5_u8; 1024 * 1024];
    let mut written = 0_u64;
    while written < size {
        let take = usize::try_from((size - written).min(chunk.len() as u64)).expect("chunk");
        file.write_all(&chunk[..take]).expect("write large source");
        written += take as u64;
    }
    file.flush().expect("flush large source");
}

fn bench_copy_1gib(c: &mut Criterion) {
    let dir = TempDir::new("bench-copy-1gib").expect("temp dir");
    let src = dir.path().join("source.bin");
    write_large_file(&src, GIB);

    let mut group = c.benchmark_group("mc_vfs_local");
    group.sample_size(10);
    for (id, dst_name, strategy) in [
        ("copy_1gib_auto", "dest-auto.bin", CopyStrategy::Auto),
        ("copy_1gib_buffered", "dest-buffered.bin", CopyStrategy::Buffered),
    ] {
        // Отдельный приёмник у каждого бенча: запись поверх реф-линка на APFS
        // включает copy-on-write и искажает замер буферного копирования.
        let dst = dir.path().join(dst_name);
        let options = CopyOptions { strategy, ..CopyOptions::default() };
        group.bench_function(id, |b| {
            b.iter(|| {
                let mut monitor = NoopMonitor;
                let stats = copy_file(&src, &dst, &options, &mut monitor).expect("copy 1gib");
                black_box(stats.bytes_written)
            });
        });
    }
    group.finish();
}

fn bench_copy_10k_small(c: &mut Criterion) {
    let dir = TempDir::new("bench-copy-10k").expect("temp dir");
    let src_dir = dir.path().join("src");
    let dst_dir = dir.path().join("dst");
    fs::create_dir(&src_dir).expect("create src dir");
    fs::create_dir(&dst_dir).expect("create dst dir");
    let mut pairs = Vec::with_capacity(SMALL_FILE_COUNT);
    for index in 0..SMALL_FILE_COUNT {
        let name = format!("file-{index:05}.txt");
        let src = src_dir.join(&name);
        let dst = dst_dir.join(&name);
        fs::write(&src, b"small-payload").expect("write small source");
        pairs.push((src, dst));
    }

    let mut group = c.benchmark_group("mc_vfs_local");
    group.sample_size(10);
    for (id, strategy) in [
        ("copy_10k_small_auto", CopyStrategy::Auto),
        ("copy_10k_small_buffered", CopyStrategy::Buffered),
    ] {
        let options = CopyOptions { strategy, ..CopyOptions::default() };
        group.bench_function(id, |b| {
            b.iter(|| {
                let mut copied = 0_u64;
                for (src, dst) in &pairs {
                    let mut monitor = NoopMonitor;
                    let stats =
                        copy_file(src, dst, &options, &mut monitor).expect("copy small file");
                    copied += stats.bytes_written;
                }
                black_box(copied)
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench_copy_1gib, bench_copy_10k_small);
criterion_main!(benches);
