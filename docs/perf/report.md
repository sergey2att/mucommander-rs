# Perf-gate report

Сгенерирован: 2026-12-29T14:41:46Z командой `scripts/perf-gate.sh`.

- Машина: Darwin 27.3.0 arm64, CPU: Apple M4
- Git: `fa7b84e-dirty`
- Baseline: `docs/perf/baseline.tsv`, пороги: `docs/perf/BUDGETS.md`
- Порог регрессии против baseline: 5% (старт, размер, RSS, бенчи)

| Метрика | Текущее | Базовая | Изменение | Бюджет | Статус |
|---|---:|---:|---:|---:|---|
| Старт до завершения (`mc --version`) | 1.3753 ms | 1.3446 ms | +2.28% | ≤ 120 ms | ok |
| Размер release-бинаря | 6852352 B | 6852352 B | +0.00% | ≤ 15 MiB | ok |
| Пиковая RSS (`mc ls --stats`) | 2288 KiB | 2288 KiB | +0.00% | ≤ 40 MiB | ok |
| Normal-зависимости CLI (`mc-cli`) | 103 | 103 | +0.00% | ≤ 110 | ok |
| Normal-зависимости GUI (`mc-gui`) | 153 | 153 | +0.00% | ≤ 160 | ok |
| Бенч `mc_gui_file_table_frame_10k` | 20856.43 ns | 20629.12 ns | +1.10% | регрессия ≤ 5% | ok |
| Бенч `mc_gui_file_table_load_10k` | 19159381.61 ns | 19106888.40 ns | +0.27% | регрессия ≤ 5% | ok |
| Бенч `mc_io_buffer_pool_64k` | 7.32 ns | 7.28 ns | +0.52% | регрессия ≤ 5% | ok |
| Бенч `mc_io_stream_utils_copy_100mib` | 1949474.11 ns | 1955172.51 ns | -0.29% | регрессия ≤ 5% | ok |
| Бенч `mc_util_non_blank` | 5029.57 ns | 5126.30 ns | -1.89% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_auto` | 626959833.50 ns | 621980062.50 ns | +0.80% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_buffered` | 612459875.00 ns | 604902708.00 ns | +1.25% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_auto` | 187766.53 ns | 188092.64 ns | -0.17% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_buffered` | 651873125.00 ns | 736273667.00 ns | -11.46% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k` | 5593825.20 ns | 5557776.25 ns | +0.65% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k_stat_per_file` | 289339333.00 ns | 292646083.50 ns | -1.13% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k_with_stat` | 7280239.64 ns | 7582244.51 ns | -3.98% | регрессия ≤ 5% | ok |

Результат: **PASS**.
