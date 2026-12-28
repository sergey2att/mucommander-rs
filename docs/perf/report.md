# Perf-gate report

Сгенерирован: 2026-12-28T15:01:53Z командой `scripts/perf-gate.sh`.

- Машина: Darwin 27.3.0 arm64, CPU: Apple M4
- Git: `8d2eff0-dirty`
- Baseline: `docs/perf/baseline.tsv`, пороги: `docs/perf/BUDGETS.md`
- Порог регрессии против baseline: 5% (старт, размер, RSS, бенчи)

| Метрика | Текущее | Базовая | Изменение | Бюджет | Статус |
|---|---:|---:|---:|---:|---|
| Старт до завершения (`mc --version`) | 1.1792 ms | 1.1578 ms | +1.85% | ≤ 120 ms | ok |
| Размер release-бинаря | 319360 B | 319360 B | +0.00% | ≤ 15 MiB | ok |
| Пиковая RSS (`mc --stats`) | 1584 KiB | 1584 KiB | +0.00% | ≤ 40 MiB | ok |
| Normal-зависимости (`cargo tree`) | 21 | 15 | +40.00% | ≤ 40 | ok |
| Бенч `mc_io_buffer_pool_64k` | 7.36 ns | 7.21 ns | +2.02% | регрессия ≤ 5% | ok |
| Бенч `mc_io_stream_utils_copy_100mib` | 1965558.38 ns | 1938283.73 ns | +1.41% | регрессия ≤ 5% | ok |
| Бенч `mc_util_non_blank` | 5010.75 ns | 4971.52 ns | +0.79% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_auto` | 787145000.00 ns | 769973999.50 ns | +2.23% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_buffered` | 559437187.50 ns | 568535354.50 ns | -1.60% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_auto` | 182024.70 ns | 180615.96 ns | +0.78% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_buffered` | 678581208.50 ns | 656533021.00 ns | +3.36% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k` | 5379456.26 ns | 5545188.47 ns | -2.99% | регрессия ≤ 5% | ok |

Результат: **PASS**.
