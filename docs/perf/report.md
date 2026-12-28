# Perf-gate report

Сгенерирован: 2026-12-28T14:50:13Z командой `scripts/perf-gate.sh`.

- Машина: Darwin 27.3.0 arm64, CPU: Apple M4
- Git: `9a36989-dirty`
- Baseline: `docs/perf/baseline.tsv`, пороги: `docs/perf/BUDGETS.md`
- Порог регрессии против baseline: 5% (старт, размер, RSS, бенчи)

| Метрика | Текущее | Базовая | Изменение | Бюджет | Статус |
|---|---:|---:|---:|---:|---|
| Старт до завершения (`mc --version`) | 1.1578 ms | 1.1613 ms | -0.30% | ≤ 120 ms | ok |
| Размер release-бинаря | 319360 B | 319360 B | +0.00% | ≤ 15 MiB | ok |
| Пиковая RSS (`mc --stats`) | 1584 KiB | 1584 KiB | +0.00% | ≤ 40 MiB | ok |
| Normal-зависимости (`cargo tree`) | 15 | 15 | +0.00% | ≤ 40 | ok |
| Бенч `mc_io_buffer_pool_64k` | 7.21 ns | 7.23 ns | -0.17% | регрессия ≤ 5% | ok |
| Бенч `mc_io_stream_utils_copy_100mib` | 1938283.73 ns | 1932361.42 ns | +0.31% | регрессия ≤ 5% | ok |
| Бенч `mc_util_non_blank` | 4971.52 ns | 4838.37 ns | +2.75% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_auto` | 769973999.50 ns | 787917583.00 ns | -2.28% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_10k_small_buffered` | 568535354.50 ns | 559313000.00 ns | +1.65% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_auto` | 180615.96 ns | 176900.18 ns | +2.10% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_copy_1gib_buffered` | 656533021.00 ns | 663719646.00 ns | -1.08% | регрессия ≤ 5% | ok |
| Бенч `mc_vfs_local_list_dir_10k` | 5545188.47 ns | 5531355.16 ns | +0.25% | регрессия ≤ 5% | ok |

Результат: **PASS**.
