//! Smoke criterion-бенчмарк существующей функциональности (этап 0.4).
//!
//! Операции `mc-io`/`mc-vfs` появятся в фазах 3–4; здесь проверяется, что
//! бенч-харнесс и `scripts/perf-gate.sh` работают от начала до конца.
#![forbid(unsafe_code)]
// criterion_group! генерирует pub-элементы без документации.
#![allow(missing_docs)]

use criterion::{Criterion, criterion_group, criterion_main};
use mc_util::non_blank;
use std::hint::black_box;

fn bench_non_blank(c: &mut Criterion) {
    let labels: Vec<String> = (0..1024).map(|i| format!("  item-{i}.dat  ")).collect();
    c.bench_function("mc_util/non_blank", |b| {
        b.iter(|| {
            let mut total = 0usize;
            for label in &labels {
                total += non_blank(black_box(label)).map_or(0, str::len);
            }
            black_box(total)
        });
    });
}

criterion_group!(benches, bench_non_blank);
criterion_main!(benches);
