# Perf-gate report

Сгенерирован: 2026-12-30T07:07:46Z командой `scripts/perf-gate.sh`.

- Машина: Darwin 27.3.0 arm64, CPU: Apple M4
- Git: `71a0b8e-dirty`
- Baseline: `docs/perf/baseline.tsv`, пороги: `docs/perf/BUDGETS.md`
- Порог регрессии против baseline: 5% (старт, размер, RSS, бенчи)

| Метрика | Текущее | Базовая | Изменение | Бюджет | Статус |
|---|---:|---:|---:|---:|---|
| Старт до завершения (`mc --version`) | 1.3597 ms | 1.3400 ms | +1.47% | ≤ 120 ms | ok |
| Размер release-бинаря | 6852352 B | 6852352 B | +0.00% | ≤ 15 MiB | ok |
| Пиковая RSS (`mc ls --stats`) | 2288 KiB | 2288 KiB | +0.00% | ≤ 40 MiB | ok |
| Normal-зависимости CLI (`mc-cli`) | 103 | 103 | +0.00% | ≤ 110 | ok |
| Normal-зависимости GUI (`mc-gui`) | 161 | 153 | +5.23% | ≤ 170 | ok |
| Бенч `mc_gui_file_table_frame_10k` | 21045.05 ns | 21207.18 ns | -0.76% | регрессия ≤ 5% | ok |
| Бенч `mc_gui_file_table_load_10k` | 19225586.77 ns | 18630145.66 ns | +3.20% | регрессия ≤ 5% | ok |
| Бенч `mc_io_buffer_pool_64k` | 11.73 ns | 7.31 ns | +60.61% | регрессия ≤ 5% | ok |
| Бенч `mc_io_stream_utils_copy_100mib` | 1954730.68 ns | 1949657.89 ns | +0.26% | регрессия ≤ 5% | ok |
| Бенч `mc_util_non_blank` | 5042.64 ns | 4876.89 ns | +3.40% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_auto` | 619686916.50 ns | 619649271.00 ns | +0.01% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_buffered` | 603254375.50 ns | 607956041.50 ns | -0.77% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_auto` | 187730.46 ns | 187493.59 ns | +0.13% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_buffered` | 660068062.50 ns | 724726458.50 ns | -8.92% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k` | 5446039.01 ns | 5618195.74 ns | -3.06% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k_stat_per_file` | 290831333.50 ns | 290132541.50 ns | +0.24% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k_with_stat` | 7388168.82 ns | 7221509.86 ns | +2.31% | регрессия ≤ 5% | ok |

Результат: **PASS**.
