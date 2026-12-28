//! Criterion-бенчмарки `mc-io` (этап 3.1): `BufferPool` и `StreamUtils` на
//! 100 `МиБ`.
#![forbid(unsafe_code)]
// criterion_group! генерирует pub-элементы без документации.
#![allow(missing_docs)]

use std::hint::black_box;
use std::io::{self, Cursor, Read};

use criterion::{Criterion, criterion_group, criterion_main};
use mc_io::{BufferPool, copy_stream};

const HUNDRED_MIB: usize = 100 * 1024 * 1024;

fn bench_buffer_pool(c: &mut Criterion) {
    let pool = BufferPool::new();
    let mut group = c.benchmark_group("mc_io");
    group.bench_function("buffer_pool_64k", |b| {
        b.iter(|| {
            let buffer = pool.get_byte_array();
            black_box(&buffer);
            black_box(pool.release_byte_array(buffer))
        });
    });
    group.finish();
}

fn bench_copy(c: &mut Criterion) {
    let mut scratch = vec![0_u8; HUNDRED_MIB];
    let mut group = c.benchmark_group("mc_io");
    group.sample_size(20);
    group.bench_function("stream_utils_copy_100mib", |b| {
        b.iter(|| {
            let mut input = io::repeat(0xAB).take(u64::try_from(HUNDRED_MIB).unwrap_or(u64::MAX));
            let mut output = Cursor::new(scratch.as_mut_slice());
            let copied = copy_stream(&mut input, &mut output).unwrap_or_default();
            let written = output.into_inner();
            black_box(written[0]);
            black_box(copied)
        });
    });
    group.finish();
}

criterion_group!(benches, bench_buffer_pool, bench_copy);
criterion_main!(benches);
