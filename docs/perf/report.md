# Perf-gate report

Сгенерирован: 2026-12-28T16:07:30Z командой `scripts/perf-gate.sh`.

- Машина: Darwin 27.3.0 arm64, CPU: Apple M4
- Git: `90e417a-dirty`
- Baseline: `docs/perf/baseline.tsv`, пороги: `docs/perf/BUDGETS.md`
- Порог регрессии против baseline: 5% (старт, размер, RSS, бенчи)

| Метрика | Текущее | Базовая | Изменение | Бюджет | Статус |
|---|---:|---:|---:|---:|---|
| Старт до завершения (`mc --version`) | 1.3265 ms | 1.3125 ms | +1.07% | ≤ 120 ms | ok |
| Размер release-бинаря | 1661472 B | 1661472 B | +0.00% | ≤ 15 MiB | ok |
| Пиковая RSS (`mc ls --stats`) | 2000 KiB | 2000 KiB | +0.00% | ≤ 40 MiB | ok |
| Normal-зависимости (`cargo tree`) | 21 | 21 | +0.00% | ≤ 40 | ok |
| Бенч `mc_io_buffer_pool_64k` | 7.23 ns | 7.44 ns | -2.86% | регрессия ≤ 5% | ok |
| Бенч `mc_io_stream_utils_copy_100mib` | 1910963.64 ns | 1920327.33 ns | -0.49% | регрессия ≤ 5% | ok |
| Бенч `mc_util_non_blank` | 4793.90 ns | 4841.81 ns | -0.99% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_auto` | 596187250.00 ns | 611516187.50 ns | -2.51% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_buffered` | 588024625.00 ns | 582799666.50 ns | +0.90% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_auto` | 183602.51 ns | 184497.67 ns | -0.49% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_buffered` | 668207103.50 ns | 669092875.00 ns | -0.13% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k` | 5502565.89 ns | 5437135.91 ns | +1.20% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k_stat_per_file` | 287456708.50 ns | 288067562.50 ns | -0.21% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k_with_stat` | 7468892.29 ns | 7484667.95 ns | -0.21% | регрессия ≤ 5% | ok |

Результат: **PASS**.
