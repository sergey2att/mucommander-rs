# Perf-gate report

Сгенерирован: 2026-12-30T06:42:40Z командой `scripts/perf-gate.sh`.

- Машина: Darwin 27.3.0 arm64, CPU: Apple M4
- Git: `26813dd-dirty`
- Baseline: `docs/perf/baseline.tsv`, пороги: `docs/perf/BUDGETS.md`
- Порог регрессии против baseline: 5% (старт, размер, RSS, бенчи)

| Метрика | Текущее | Базовая | Изменение | Бюджет | Статус |
|---|---:|---:|---:|---:|---|
| Старт до завершения (`mc --version`) | 1.3400 ms | 1.3446 ms | -0.34% | ≤ 120 ms | ok |
| Размер release-бинаря | 6852352 B | 6852352 B | +0.00% | ≤ 15 MiB | ok |
| Пиковая RSS (`mc ls --stats`) | 2288 KiB | 2288 KiB | +0.00% | ≤ 40 MiB | ok |
| Normal-зависимости CLI (`mc-cli`) | 103 | 103 | +0.00% | ≤ 110 | ok |
| Normal-зависимости GUI (`mc-gui`) | 153 | 153 | +0.00% | ≤ 160 | ok |
| Бенч `mc_gui_file_table_frame_10k` | 21207.18 ns | 20629.12 ns | +2.80% | регрессия ≤ 5% | ok |
| Бенч `mc_gui_file_table_load_10k` | 18630145.66 ns | 19106888.40 ns | -2.50% | регрессия ≤ 5% | ok |
| Бенч `mc_io_buffer_pool_64k` | 7.31 ns | 7.28 ns | +0.34% | регрессия ≤ 5% | ok |
| Бенч `mc_io_stream_utils_copy_100mib` | 1949657.89 ns | 1955172.51 ns | -0.28% | регрессия ≤ 5% | ok |
| Бенч `mc_util_non_blank` | 4876.89 ns | 5126.30 ns | -4.87% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_auto` | 619649271.00 ns | 621980062.50 ns | -0.37% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_buffered` | 607956041.50 ns | 604902708.00 ns | +0.50% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_auto` | 187493.59 ns | 188092.64 ns | -0.32% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_buffered` | 724726458.50 ns | 736273667.00 ns | -1.57% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k` | 5618195.74 ns | 5557776.25 ns | +1.09% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k_stat_per_file` | 290132541.50 ns | 292646083.50 ns | -0.86% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k_with_stat` | 7221509.86 ns | 7582244.51 ns | -4.76% | регрессия ≤ 5% | ok |

Результат: **PASS**.
