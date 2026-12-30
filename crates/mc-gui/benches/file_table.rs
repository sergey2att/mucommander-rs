//! Criterion-бенчмарки файловой таблицы (этап 11.2).
//!
//! - `file_table_load_10k` — листинг 10 000 файлов, форматирование ячеек и
//!   сортировка моделью (бюджет R1 на листинг — ≤ 40 мс);
//! - `file_table_frame_10k` — headless-кадр `show_table` с 10 000 строками:
//!   проверяет, что рендер виртуализирован (рисуются только видимые строки) и
//!   укладывается в бюджет отзывчивости UI.
#![forbid(unsafe_code)]
// criterion_group! генерирует pub-элементы без документации.
#![allow(missing_docs)]
#![allow(clippy::expect_used)]

use std::fs;
use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use egui::{Context, Pos2, RawInput, Rect, vec2};
use mc_gui::file_table::{Column, FileTable, TableSettings};
use mc_gui::theme::{self, ThemeCache, ThemeKind};
use mc_gui::vfs::Vfs;
use mc_testkit::TempDir;
use mc_translator::{Locale, Translator};

const FILE_COUNT: usize = 10_000;

fn bench_file_table(c: &mut Criterion) {
    let dir = TempDir::new("bench-file-table").expect("temp dir");
    for index in 0..FILE_COUNT {
        fs::write(dir.path().join(format!("f{index:05}.dat")), b"").expect("create file");
    }
    let vfs = Vfs::new();
    let url = vfs.parse(dir.path().to_str().expect("utf8 path")).expect("url");
    let translator = Translator::bundled(&Locale::english()).expect("translator");
    let settings = TableSettings::default();
    let palette = ThemeKind::MaterialLight.palette();
    let theme_cache = ThemeCache::for_palette(&palette);

    let mut group = c.benchmark_group("mc_gui");
    group.sample_size(20);
    group.bench_function("file_table_load_10k", |b| {
        b.iter(|| {
            let mut table = FileTable::new(settings.clone());
            table.load(&vfs, &url, &translator);
            table.sort_by(Column::Size, true);
            black_box(table.file_count())
        });
    });

    let mut table = FileTable::new(settings);
    table.load(&vfs, &url, &translator);
    table.sort_by(Column::Name, true);
    let ctx = Context::default();
    theme::apply(&ctx, ThemeKind::MaterialLight);
    let area = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
    let mut icons = mc_gui::icons::IconCache::new();
    group.bench_function("file_table_frame_10k", |b| {
        b.iter(|| {
            let input = RawInput { screen_rect: Some(area), ..Default::default() };
            ctx.run_ui(input, |ui| {
                mc_gui::table_view::show_table(
                    ui,
                    area,
                    &mut table,
                    &theme_cache,
                    palette,
                    true,
                    &translator,
                    &mut icons,
                    0,
                    None,
                    None,
                );
            })
            .drop_without_applying_deltas();
            black_box(table.last_visible_rows().map(|range| range.len()))
        });
    });
    group.finish();
}

criterion_group!(benches, bench_file_table);
criterion_main!(benches);
