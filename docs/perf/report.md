# Perf-gate report

Сгенерирован: 2026-12-29T13:44:25Z командой `scripts/perf-gate.sh`.

- Машина: Darwin 27.3.0 arm64, CPU: Apple M4
- Git: `d3562dd-dirty`
- Baseline: `docs/perf/baseline.tsv`, пороги: `docs/perf/BUDGETS.md`
- Порог регрессии против baseline: 5% (старт, размер, RSS, бенчи)

| Метрика | Текущее | Базовая | Изменение | Бюджет | Статус |
|---|---:|---:|---:|---:|---|
| Старт до завершения (`mc --version`) | 1.3446 ms | 1.3125 ms | +2.45% | ≤ 120 ms | ok |
| Размер release-бинаря | 6852352 B | 1661472 B | +312.43% | ≤ 15 MiB | ok |
| Пиковая RSS (`mc ls --stats`) | 2288 KiB | 2000 KiB | +14.40% | ≤ 40 MiB | ok |
| Normal-зависимости CLI (`mc-cli`) | 103 | 21 | +390.48% | ≤ 110 | ok |
| Normal-зависимости GUI (`mc-gui`) | 139 | — | — | ≤ 150 | ok |
| Бенч `mc_io_buffer_pool_64k` | 7.28 ns | 7.44 ns | -2.16% | регрессия ≤ 5% | ok |
| Бенч `mc_io_stream_utils_copy_100mib` | 1955172.51 ns | 1920327.33 ns | +1.81% | регрессия ≤ 5% | ok |
| Бенч `mc_util_non_blank` | 5126.30 ns | 4841.81 ns | +5.88% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_auto` | 621980062.50 ns | 611516187.50 ns | +1.71% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_buffered` | 604902708.00 ns | 582799666.50 ns | +3.79% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_auto` | 188092.64 ns | 184497.67 ns | +1.95% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_buffered` | 736273667.00 ns | 669092875.00 ns | +10.04% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k` | 5557776.25 ns | 5437135.91 ns | +2.22% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k_stat_per_file` | 292646083.50 ns | 288067562.50 ns | +1.59% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k_with_stat` | 7582244.51 ns | 7484667.95 ns | +1.30% | регрессия ≤ 5% | ok |

Результат: **PASS**.
